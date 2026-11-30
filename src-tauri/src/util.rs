//! Petits outils partagés : écriture sûre d'un fichier, programmes lancés sans fenêtre,
//! déplacement entre deux disques, verrous, dates.
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

// ───────────── Verrous ─────────────

/// Verrou repris même si une tâche a paniqué en le tenant (les données restent utilisables).
pub trait LockExt<T> {
    fn locked(&self) -> MutexGuard<'_, T>;
}

impl<T> LockExt<T> for Mutex<T> {
    fn locked(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(|e| e.into_inner())
    }
}

// ───────────── Écriture sûre ─────────────

/// Écrit dans `<fichier><tmp_ext>` puis renomme : une coupure en pleine écriture ne laisse jamais
/// un fichier tronqué. Remplace le fichier existant. En cas d'échec, le fichier temporaire est effacé.
pub fn write_atomic_with(p: &Path, bytes: &[u8], tmp_ext: &str) -> io::Result<()> {
    let tmp = PathBuf::from(format!("{}{tmp_ext}", p.to_string_lossy()));
    let r = std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, p));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// `write_atomic_with` avec le suffixe habituel « .mm-part ».
pub fn write_atomic(p: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_with(p, bytes, ".mm-part")
}

/// Version asynchrone (hors du fil de l'interface).
pub async fn write_atomic_async(p: &Path, bytes: &[u8]) -> io::Result<()> {
    let (p, b) = (p.to_path_buf(), bytes.to_vec());
    tokio::task::spawn_blocking(move || write_atomic(&p, &b)).await.map_err(io::Error::other)?
}

// ───────────── Programmes externes ─────────────

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Lance le programme sans fenêtre noire qui clignote.
pub trait NoWindow {
    fn no_window(&mut self) -> &mut Self;
}

impl NoWindow for std::process::Command {
    fn no_window(&mut self) -> &mut Self {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            self.creation_flags(CREATE_NO_WINDOW);
        }
        self
    }
}

impl NoWindow for tokio::process::Command {
    fn no_window(&mut self) -> &mut Self {
        #[cfg(windows)]
        self.creation_flags(CREATE_NO_WINDOW);
        self
    }
}

/// Commande asynchrone sans fenêtre, arrêtée si on cesse de l'attendre.
pub fn cmd(program: &str) -> tokio::process::Command {
    let mut c = tokio::process::Command::new(program);
    c.no_window().kill_on_drop(true);
    c
}

/// Lance un programme et attend sa fin, au plus `secs` secondes (sinon il est arrêté : `kill_on_drop`).
pub async fn output_within(mut c: tokio::process::Command, secs: u64) -> Option<std::process::Output> {
    c.kill_on_drop(true);
    tokio::time::timeout(std::time::Duration::from_secs(secs), c.output()).await.ok()?.ok()
}

/// Même chose, bloquant (hors du fil asynchrone) : le programme est arrêté s'il dépasse `secs` secondes.
pub fn output_within_blocking(c: &mut std::process::Command, secs: u64) -> Option<std::process::Output> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    // lu à part : un programme qui écrit beaucoup ne reste pas bloqué sur un tuyau plein
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = vec![];
        let _ = out.read_to_end(&mut buf);
        buf
    });
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if start.elapsed() < std::time::Duration::from_secs(secs) => std::thread::sleep(std::time::Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let stdout = reader.join().unwrap_or_default();
    Some(std::process::Output { status: status?, stdout, stderr: vec![] })
}

// ───────────── Déplacement entre deux disques ─────────────

/// Erreur « autre disque / autre partage » renvoyée par `rename`.
fn cross_device(e: &io::Error) -> bool {
    // Windows : ERROR_NOT_SAME_DEVICE (17) ; Linux / macOS : EXDEV (18)
    let code = if cfg!(windows) { 17 } else { 18 };
    e.raw_os_error() == Some(code) || e.kind() == io::ErrorKind::CrossesDevices
}

/// Renomme `from` en `to` sans jamais écraser ; entre deux disques ou partages, copie puis efface la source.
pub fn move_path(from: &Path, to: &Path) -> io::Result<()> {
    if to.symlink_metadata().is_ok() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, tr!("la destination existe déjà (rien n'a été écrasé)", "the destination already exists (nothing was overwritten)")));
    }
    match std::fs::rename(from, to) {
        Err(e) if cross_device(&e) => copy_then_remove(from, to),
        r => r,
    }
}

/// Copie (dossiers en entier), vérifie les tailles, puis efface la source. En cas d'échec de la
/// copie, la copie partielle est effacée et la source reste intacte. Jamais d'écrasement.
pub fn copy_then_remove(from: &Path, to: &Path) -> io::Result<()> {
    // jamais par-dessus quelque chose qui existe (et donc jamais effacé en cas d'échec)
    if to.symlink_metadata().is_ok() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, tr!("la destination existe déjà (rien n'a été écrasé)", "the destination already exists (nothing was overwritten)")));
    }
    let is_dir = std::fs::symlink_metadata(from)?.is_dir();
    if let Err(e) = copy_tree(from, to) {
        // `to` n'existait pas avant : tout ce qui s'y trouve vient de cette copie
        let _ = if is_dir { std::fs::remove_dir_all(to) } else { std::fs::remove_file(to) };
        return Err(e);
    }
    let removed = if is_dir { std::fs::remove_dir_all(from) } else { std::fs::remove_file(from) };
    if let Err(e) = removed {
        if !is_dir {
            // un fichier : la copie part, la source reste (rien n'est en double)
            let _ = std::fs::remove_file(to);
            return Err(e);
        }
        // dossier en partie effacé : la copie complète est gardée (jamais de perte)
        crate::diag::write("warn", &format!("déplacement : copie faite mais {} n'a pas pu être effacé en entier ({e})", from.display()));
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(from)?;
    if meta.is_dir() {
        std::fs::create_dir(to)?; // échoue si la destination existe
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_tree(&e.path(), &to.join(e.file_name()))?;
        }
        return Ok(());
    }
    let mut src = std::fs::File::open(from)?;
    let mut dst = std::fs::OpenOptions::new().write(true).create_new(true).open(to)?;
    let n = io::copy(&mut src, &mut dst)?;
    dst.sync_all()?;
    drop(dst);
    if n != meta.len() || std::fs::metadata(to)?.len() != meta.len() {
        return Err(io::Error::other(tr!("copie incomplète : {}", "incomplete copy: {}", to.display())));
    }
    Ok(())
}

// ───────────── Dates ─────────────

/// (année, mois, jour) d'un nombre de jours depuis le 1er janvier 1970 (algorithme « civil from days », Howard Hinnant).
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y, m, d)
}

/// Date du jour (UTC) au format AAAA-MM-JJ.
pub fn today() -> String {
    let (y, m, d) = civil_from_days((crate::scanner::now_secs() / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(today().len(), 10);
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_temp() {
        let dir = std::env::temp_dir().join(format!("mm-util-w-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.nfo");
        write_atomic(&f, b"1").unwrap();
        write_atomic(&f, b"2").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"2");
        assert!(!dir.join("a.nfo.mm-part").exists());
        // dossier absent : erreur, et rien de laissé
        assert!(write_atomic(&dir.join("absent").join("b.nfo"), b"x").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_fallback_between_two_folders() {
        let base = std::env::temp_dir().join(format!("mm-util-mv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (a, b) = (base.join("disque1"), base.join("disque2"));
        std::fs::create_dir_all(a.join("Film (2000)").join("extras")).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("Film (2000)").join("Film (2000).mkv"), b"video").unwrap();
        std::fs::write(a.join("Film (2000)").join("extras").join("x.txt"), b"x").unwrap();
        std::fs::write(a.join("seul.srt"), b"srt").unwrap();
        // fichier
        copy_then_remove(&a.join("seul.srt"), &b.join("seul.srt")).unwrap();
        assert!(!a.join("seul.srt").exists());
        assert_eq!(std::fs::read(b.join("seul.srt")).unwrap(), b"srt");
        // dossier entier
        copy_then_remove(&a.join("Film (2000)"), &b.join("Film (2000)")).unwrap();
        assert!(!a.join("Film (2000)").exists());
        assert_eq!(std::fs::read(b.join("Film (2000)").join("Film (2000).mkv")).unwrap(), b"video");
        assert!(b.join("Film (2000)").join("extras").join("x.txt").exists());
        // jamais d'écrasement : la source reste, la destination n'est pas touchée
        std::fs::write(a.join("seul.srt"), b"nouveau").unwrap();
        assert!(copy_then_remove(&a.join("seul.srt"), &b.join("seul.srt")).is_err());
        assert!(move_path(&a.join("seul.srt"), &b.join("seul.srt")).is_err());
        assert_eq!(std::fs::read(a.join("seul.srt")).unwrap(), b"nouveau");
        assert_eq!(std::fs::read(b.join("seul.srt")).unwrap(), b"srt");
        // copie impossible (dossier d'arrivée absent) : source gardée, rien de laissé
        std::fs::create_dir_all(a.join("D")).unwrap();
        std::fs::write(a.join("D").join("f.mkv"), b"f").unwrap();
        assert!(copy_then_remove(&a.join("D"), &b.join("absent").join("D")).is_err());
        assert!(a.join("D").join("f.mkv").exists());
        // déplacement normal (même disque)
        move_path(&a.join("D"), &b.join("D")).unwrap();
        assert!(b.join("D").join("f.mkv").exists() && !a.join("D").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn slow_program_is_stopped() {
        #[cfg(windows)]
        let mut c = {
            let mut c = std::process::Command::new("powershell");
            c.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 30"]);
            c
        };
        #[cfg(not(windows))]
        let mut c = {
            let mut c = std::process::Command::new("sleep");
            c.arg("30");
            c
        };
        let t = std::time::Instant::now();
        assert!(output_within_blocking(c.no_window(), 1).is_none());
        assert!(t.elapsed() < std::time::Duration::from_secs(15));
    }
}
