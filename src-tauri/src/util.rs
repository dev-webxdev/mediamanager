//! Petits outils partagés : écriture sûre d'un fichier, programmes lancés sans fenêtre,
//! déplacement entre deux disques, verrous, dates.
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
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

/// Suffixe des copies en cours : le fichier (ou le dossier) n'a son vrai nom qu'une fois complet.
pub const PART_EXT: &str = ".mm-part";

/// Nom d'une copie en cours (ou d'une écriture sûre inachevée) : jamais lu comme un film.
pub fn is_part_name(name: &str) -> bool {
    name.len() >= PART_EXT.len() && name.is_char_boundary(name.len() - PART_EXT.len()) && name[name.len() - PART_EXT.len()..].eq_ignore_ascii_case(PART_EXT)
}

/// Suivi d'un déplacement : arrêt demandé par l'utilisateur et avancement de la copie
/// (octets copiés, octets à copier). Rien n'est appelé pour un simple renommage.
#[derive(Default, Clone, Copy)]
pub struct MoveCtl<'a> {
    pub cancel: Option<&'a AtomicBool>,
    pub progress: Option<&'a (dyn Fn(u64, u64) + Sync)>,
}

impl MoveCtl<'_> {
    pub fn cancelled(&self) -> bool {
        self.cancel.is_some_and(|c| c.load(Ordering::SeqCst))
    }
    /// Même suivi d'avancement, mais plus d'arrêt possible (fin d'un film déjà copié, retour en arrière).
    pub fn without_cancel(&self) -> Self {
        Self { cancel: None, progress: self.progress }
    }
}

/// Comment le déplacement s'est fait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    /// même disque : renommage instantané
    Renamed,
    /// autre disque ou partage : copie complète puis effacement de la source
    Copied,
}

/// Erreur renvoyée quand l'utilisateur arrête la copie.
pub fn is_cancelled(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::Interrupted
}

pub fn cancelled_error() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, tr!("déplacement arrêté (rien n'a changé)", "move stopped (nothing changed)"))
}

/// Erreur « autre disque / autre partage » renvoyée par `rename`.
fn cross_device(e: &io::Error) -> bool {
    // Windows : ERROR_NOT_SAME_DEVICE (17) ; Linux / macOS : EXDEV (18)
    let code = if cfg!(windows) { 17 } else { 18 };
    e.raw_os_error() == Some(code) || e.kind() == io::ErrorKind::CrossesDevices
}

fn exists_error() -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists, tr!("la destination existe déjà (rien n'a été écrasé)", "the destination already exists (nothing was overwritten)"))
}

/// Renomme `from` en `to` sans jamais écraser ; entre deux disques ou partages, copie puis efface la source.
pub fn move_path(from: &Path, to: &Path) -> io::Result<()> {
    move_path_ctl(from, to, &MoveCtl::default()).map(|_| ())
}

/// `move_path` avec suivi de la copie et arrêt possible.
pub fn move_path_ctl(from: &Path, to: &Path, ctl: &MoveCtl) -> io::Result<Moved> {
    move_path_with(from, to, ctl, &|a, b| std::fs::rename(a, b), &copy_file_native)
}

/// Copie d'un fichier : (source, destination, avancement en octets → false pour arrêter).
type CopyFileFn<'a> = dyn Fn(&Path, &Path, &mut dyn FnMut(u64) -> bool) -> io::Result<()> + 'a;

fn move_path_with(from: &Path, to: &Path, ctl: &MoveCtl, rename: &dyn Fn(&Path, &Path) -> io::Result<()>, copy_file: &CopyFileFn) -> io::Result<Moved> {
    if to.symlink_metadata().is_ok() {
        return Err(exists_error());
    }
    match rename(from, to) {
        Ok(()) => Ok(Moved::Renamed),
        Err(e) if cross_device(&e) => copy_then_remove_with(from, to, ctl, copy_file).map(|_| Moved::Copied),
        Err(e) => Err(e),
    }
}

/// Copie (dossiers en entier), vérifie les tailles, puis efface la source. En cas d'échec de la
/// copie, la copie partielle est effacée et la source reste intacte. Jamais d'écrasement.
#[cfg(test)]
pub fn copy_then_remove(from: &Path, to: &Path) -> io::Result<()> {
    copy_then_remove_with(from, to, &MoveCtl::default(), &copy_file_native)
}

/// `<to>.mm-part`, à côté de la destination.
fn part_path(to: &Path) -> PathBuf {
    PathBuf::from(format!("{}{PART_EXT}", to.to_string_lossy()))
}

fn remove_any(p: &Path) -> io::Result<()> {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(p),
        Ok(_) => std::fs::remove_file(p),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Taille totale d'un fichier ou d'un dossier (pour l'avancement).
pub fn tree_size(p: &Path) -> u64 {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => std::fs::read_dir(p).map(|rd| rd.flatten().map(|e| tree_size(&e.path())).sum()).unwrap_or(0),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

fn copy_then_remove_with(from: &Path, to: &Path, ctl: &MoveCtl, copy_file: &CopyFileFn) -> io::Result<()> {
    // jamais par-dessus quelque chose qui existe (et donc jamais effacé en cas d'échec)
    if to.symlink_metadata().is_ok() {
        return Err(exists_error());
    }
    let is_dir = std::fs::symlink_metadata(from)?.is_dir();
    // tout est copié sous « <nom>.mm-part » puis renommé (même dossier : instantané) : une copie
    // coupée (appli arrêtée, NAS débranché) ne laisse jamais un film tronqué sous son vrai nom
    let part = part_path(to);
    if part.symlink_metadata().is_ok() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, tr!("une copie inachevée existe déjà : {}", "an unfinished copy already exists: {}", part.display())));
    }
    parts_register(&part);
    let total = tree_size(from);
    let mut done = 0u64;
    if let Some(p) = ctl.progress {
        p(0, total);
    }
    let copied = copy_tree(from, &part, ctl, copy_file, &mut done, total).and_then(|_| rename_no_replace(&part, to));
    if let Err(e) = copied {
        // `part` n'existait pas avant : tout ce qui s'y trouve vient de cette copie
        let _ = remove_any(&part);
        parts_unregister(&part);
        return Err(e);
    }
    parts_unregister(&part);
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

/// Renomme sans jamais remplacer un fichier existant (std::fs::rename remplace sous Windows).
fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    if to.symlink_metadata().is_ok() {
        return Err(exists_error());
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
        let (a, b) = (wide(from), wide(to));
        // drapeaux 0 : échoue si la destination existe, jamais de copie cachée
        if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(from, to)
    }
}

fn copy_tree(from: &Path, to: &Path, ctl: &MoveCtl, copy_file: &CopyFileFn, done: &mut u64, total: u64) -> io::Result<()> {
    if ctl.cancelled() {
        return Err(cancelled_error());
    }
    let meta = std::fs::symlink_metadata(from)?;
    if meta.is_dir() {
        std::fs::create_dir(to)?; // échoue si la destination existe
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_tree(&e.path(), &to.join(e.file_name()), ctl, copy_file, done, total)?;
        }
        return Ok(());
    }
    if to.symlink_metadata().is_ok() {
        return Err(exists_error());
    }
    let base = *done;
    let len = meta.len();
    let mut on_chunk = |n: u64| {
        if let Some(p) = ctl.progress {
            p(base + n.min(len), total);
        }
        !ctl.cancelled()
    };
    let r = copy_file(from, to, &mut on_chunk);
    if ctl.cancelled() {
        return Err(cancelled_error());
    }
    r?;
    // même date de modification que l'original (Jellyfin, Plex… s'en servent pour « ajouté le »)
    if let Ok(t) = meta.modified() {
        if let Ok(f) = std::fs::File::options().write(true).open(to) {
            let _ = f.set_modified(t);
        }
    }
    if std::fs::metadata(to)?.len() != len {
        return Err(io::Error::other(tr!("copie incomplète : {}", "incomplete copy: {}", to.display())));
    }
    *done = base + len;
    if let Some(p) = ctl.progress {
        p(*done, total);
    }
    Ok(())
}

/// Chemin Windows en UTF-16 terminé par 0 (préfixe « \\?\ » pour les chemins longs).
#[cfg(windows)]
fn wide(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    let raw = p.to_string_lossy();
    let mut v: Vec<u16> = if raw.len() >= 240 && !raw.starts_with(r"\\?\") {
        let prefixed = if let Some(unc) = raw.strip_prefix(r"\\") { format!(r"\\?\UNC\{unc}") } else { format!(r"\\?\{raw}") };
        std::ffi::OsStr::new(&prefixed).encode_wide().collect()
    } else {
        p.as_os_str().encode_wide().collect()
    };
    v.push(0);
    v
}

/// Copie d'un fichier par Windows (CopyFileExW) : sur un partage réseau, le NAS copie lui-même
/// (copie côté serveur SMB, clonage de blocs ZFS) au lieu de faire passer le film par le PC.
#[cfg(windows)]
fn copy_file_native(from: &Path, to: &Path, on_chunk: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::{CopyFileExW, COPY_FILE_FAIL_IF_EXISTS, PROGRESS_CANCEL, PROGRESS_CONTINUE};
    #[allow(clippy::too_many_arguments)]
    unsafe extern "system" fn routine(
        _total: i64,
        transferred: i64,
        _stream_size: i64,
        _stream_transferred: i64,
        _stream: u32,
        _reason: u32,
        _src: HANDLE,
        _dst: HANDLE,
        data: *const core::ffi::c_void,
    ) -> u32 {
        // SAFETY : `data` pointe vers le `&mut dyn FnMut` de l'appelant, vivant pendant tout l'appel
        let f = unsafe { &mut *(data as *mut &mut dyn FnMut(u64) -> bool) };
        if f(transferred.max(0) as u64) {
            PROGRESS_CONTINUE
        } else {
            PROGRESS_CANCEL
        }
    }
    let (a, b) = (wide(from), wide(to));
    let mut cb: &mut dyn FnMut(u64) -> bool = on_chunk;
    let data = &mut cb as *mut &mut dyn FnMut(u64) -> bool as *const core::ffi::c_void;
    let ok = unsafe { CopyFileExW(a.as_ptr(), b.as_ptr(), Some(routine), data, std::ptr::null_mut(), COPY_FILE_FAIL_IF_EXISTS) };
    if ok == 0 {
        let e = io::Error::last_os_error();
        // ERROR_REQUEST_ABORTED : arrêt demandé (Windows efface déjà la copie partielle)
        if e.raw_os_error() == Some(1235) {
            return Err(cancelled_error());
        }
        return Err(e);
    }
    Ok(())
}

/// Ailleurs que sous Windows : copie simple (l'avancement n'arrive qu'à la fin).
#[cfg(not(windows))]
fn copy_file_native(from: &Path, to: &Path, on_chunk: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
    if !on_chunk(0) {
        return Err(cancelled_error());
    }
    if to.symlink_metadata().is_ok() {
        return Err(exists_error());
    }
    let n = std::fs::copy(from, to)?;
    on_chunk(n);
    Ok(())
}

// ───────────── Copies inachevées ─────────────

/// Liste des « .mm-part » en cours d'écriture (dans le dossier de l'appli) : si l'appli est
/// arrêtée en pleine copie, ils sont effacés au démarrage suivant, sans parcourir les bibliothèques.
static PARTS_LOG: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
static PARTS_LOCK: Mutex<()> = Mutex::new(());

fn parts_read(f: &Path) -> Vec<String> {
    std::fs::read_to_string(f).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn parts_write(f: &Path, list: &[String]) {
    if list.is_empty() {
        let _ = std::fs::remove_file(f);
    } else if let Ok(j) = serde_json::to_string(list) {
        let _ = write_atomic_with(f, j.as_bytes(), ".tmp");
    }
}

fn parts_register(p: &Path) {
    let Some(f) = PARTS_LOG.get() else { return };
    let _g = PARTS_LOCK.locked();
    let mut l = parts_read(f);
    l.push(p.to_string_lossy().to_string());
    parts_write(f, &l);
}

fn parts_unregister(p: &Path) {
    let Some(f) = PARTS_LOG.get() else { return };
    let _g = PARTS_LOCK.locked();
    let s = p.to_string_lossy();
    let l: Vec<String> = parts_read(f).into_iter().filter(|x| *x != s).collect();
    parts_write(f, &l);
}

/// Au démarrage : retient où noter les copies en cours (dossier de l'appli).
pub fn parts_init(app_dir: &Path) {
    let _ = PARTS_LOG.set(app_dir.join("copies-en-cours.json"));
}

/// Efface les copies inachevées qu'un arrêt brutal a laissées (seulement celles notées : aucune
/// bibliothèque n'est parcourue). Une copie impossible à effacer (NAS éteint) reste notée pour la
/// prochaine fois. Bloquant (accès au NAS) : à lancer hors du fil de l'interface.
pub fn parts_clean() -> usize {
    PARTS_LOG.get().map(|f| clean_parts_in(f)).unwrap_or(0)
}

fn clean_parts_in(f: &Path) -> usize {
    let _g = PARTS_LOCK.locked();
    let mut kept = vec![];
    let mut cleaned = 0;
    for p in parts_read(f) {
        let path = Path::new(&p);
        // seulement nos propres copies (nom en « .mm-part ») : jamais autre chose
        if !path.file_name().is_some_and(|n| is_part_name(&n.to_string_lossy())) {
            continue;
        }
        match remove_any(path) {
            Ok(()) => {
                cleaned += 1;
                crate::diag::write("info", &format!("copie inachevée effacée : {}", path.display()));
            }
            Err(_) => kept.push(p),
        }
    }
    parts_write(f, &kept);
    cleaned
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

    // ───── Copie entre deux espaces (rename refusé : « autre disque ») ─────

    fn base(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mm-util-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// `rename` qui échoue comme entre deux espaces ZFS d'un même partage SMB.
    fn cross(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::from_raw_os_error(if cfg!(windows) { 17 } else { 18 }))
    }

    fn std_copy(from: &Path, to: &Path, on: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
        let n = std::fs::copy(from, to)?;
        on(n);
        Ok(())
    }

    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
        v.sort();
        v
    }

    #[test]
    fn part_names() {
        assert!(is_part_name("Film (2000).mkv.mm-part"));
        assert!(is_part_name("Film (2000).MM-PART"));
        assert!(!is_part_name("Film (2000).mkv"));
        assert!(!is_part_name("part"));
        assert!(!is_part_name("é"));
    }

    #[test]
    fn copy_goes_through_mm_part_then_final_name() {
        let b = base("part");
        let (a, z) = (b.join("a_trier"), b.join("films"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&z).unwrap();
        let src = a.join("Quasimodo (1939).mkv");
        std::fs::write(&src, vec![7u8; 100_000]).unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400 * 30);
        std::fs::File::options().write(true).open(&src).unwrap().set_modified(old).unwrap();
        let dst = z.join("Quasimodo (1939).mkv");
        let seen = std::sync::Mutex::new(vec![]);
        // pendant la copie : seul le « .mm-part » existe, jamais le vrai nom
        let copy = |f: &Path, t: &Path, on: &mut dyn FnMut(u64) -> bool| {
            seen.lock().unwrap().push(t.to_path_buf());
            assert!(t.to_string_lossy().ends_with(".mkv.mm-part"));
            assert!(!dst.exists());
            std_copy(f, t, on)
        };
        let prog = std::sync::Mutex::new(vec![]);
        let on_prog = |d: u64, t: u64| prog.lock().unwrap().push((d, t));
        let ctl = MoveCtl { cancel: None, progress: Some(&on_prog) };
        assert_eq!(move_path_with(&src, &dst, &ctl, &cross, &copy).unwrap(), Moved::Copied);
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert!(!src.exists(), "source effacée après la copie complète");
        assert_eq!(std::fs::read(&dst).unwrap().len(), 100_000);
        assert_eq!(names(&z), vec!["Quasimodo (1939).mkv"], "aucun reste");
        // date de modification gardée
        let got = std::fs::metadata(&dst).unwrap().modified().unwrap();
        let diff = got.duration_since(old).unwrap_or_else(|e| e.duration());
        assert!(diff < std::time::Duration::from_secs(3));
        // avancement : de 0 à tout
        let p = prog.lock().unwrap();
        assert_eq!(p.first(), Some(&(0, 100_000)));
        assert_eq!(p.last(), Some(&(100_000, 100_000)));
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn whole_folder_is_copied_under_mm_part_then_renamed() {
        let b = base("dir");
        let (a, z) = (b.join("a_trier"), b.join("films"));
        std::fs::create_dir_all(a.join("Film (2000)").join("extras")).unwrap();
        std::fs::create_dir_all(&z).unwrap();
        std::fs::write(a.join("Film (2000)").join("Film (2000).mkv"), b"video").unwrap();
        std::fs::write(a.join("Film (2000)").join("extras").join("x.txt"), b"x").unwrap();
        let copy = |f: &Path, t: &Path, on: &mut dyn FnMut(u64) -> bool| {
            assert!(t.ancestors().any(|p| p.to_string_lossy().ends_with("Film (2000).mm-part")));
            std_copy(f, t, on)
        };
        move_path_with(&a.join("Film (2000)"), &z.join("Film (2000)"), &MoveCtl::default(), &cross, &copy).unwrap();
        assert!(!a.join("Film (2000)").exists());
        assert_eq!(std::fs::read(z.join("Film (2000)").join("Film (2000).mkv")).unwrap(), b"video");
        assert!(z.join("Film (2000)").join("extras").join("x.txt").exists());
        assert_eq!(names(&z), vec!["Film (2000)"]);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn cancel_removes_partial_copy_and_keeps_source() {
        let b = base("cancel");
        let (a, z) = (b.join("a"), b.join("z"));
        std::fs::create_dir_all(a.join("Film (2000)")).unwrap();
        std::fs::create_dir_all(&z).unwrap();
        std::fs::write(a.join("Film (2000)").join("1.mkv"), vec![1u8; 5000]).unwrap();
        std::fs::write(a.join("Film (2000)").join("2.srt"), vec![2u8; 5000]).unwrap();
        let cancel = AtomicBool::new(false);
        // arrêt demandé dès que le premier fichier est copié
        let on_prog = |d: u64, _t: u64| {
            if d >= 5000 {
                cancel.store(true, Ordering::SeqCst);
            }
        };
        let ctl = MoveCtl { cancel: Some(&cancel), progress: Some(&on_prog) };
        let e = move_path_with(&a.join("Film (2000)"), &z.join("Film (2000)"), &ctl, &cross, &std_copy).unwrap_err();
        assert!(is_cancelled(&e), "{e}");
        assert!(names(&z).is_empty(), "copie partielle effacée : {:?}", names(&z));
        assert_eq!(names(&a.join("Film (2000)")), vec!["1.mkv", "2.srt"], "source intacte");
        // arrêt pendant la copie d'un seul fichier (copie de Windows) : idem
        cancel.store(false, Ordering::SeqCst);
        std::fs::write(a.join("seul.mkv"), vec![3u8; 4 * 1024 * 1024]).unwrap();
        let stop_now = |d: u64, _: u64| {
            if d > 0 {
                cancel.store(true, Ordering::SeqCst);
            }
        };
        let ctl = MoveCtl { cancel: Some(&cancel), progress: Some(&stop_now) };
        let e = move_path_with(&a.join("seul.mkv"), &z.join("seul.mkv"), &ctl, &cross, &copy_file_native).unwrap_err();
        assert!(is_cancelled(&e), "{e}");
        assert!(names(&z).is_empty());
        assert_eq!(std::fs::metadata(a.join("seul.mkv")).unwrap().len(), 4 * 1024 * 1024);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn error_in_the_middle_keeps_source_and_leaves_nothing() {
        let b = base("err");
        let (a, z) = (b.join("a"), b.join("z"));
        std::fs::create_dir_all(a.join("Film (2000)")).unwrap();
        std::fs::create_dir_all(&z).unwrap();
        std::fs::write(a.join("Film (2000)").join("1.mkv"), b"un").unwrap();
        std::fs::write(a.join("Film (2000)").join("2.nfo"), b"deux").unwrap();
        let n = std::sync::atomic::AtomicUsize::new(0);
        // le 2e fichier : coupure réseau au milieu (fichier à moitié écrit)
        let flaky = |f: &Path, t: &Path, on: &mut dyn FnMut(u64) -> bool| {
            if n.fetch_add(1, Ordering::SeqCst) == 1 {
                std::fs::write(t, b"d")?;
                return Err(io::Error::other("réseau coupé"));
            }
            std_copy(f, t, on)
        };
        assert!(move_path_with(&a.join("Film (2000)"), &z.join("Film (2000)"), &MoveCtl::default(), &cross, &flaky).is_err());
        assert!(names(&z).is_empty(), "rien de laissé : {:?}", names(&z));
        assert_eq!(names(&a.join("Film (2000)")), vec!["1.mkv", "2.nfo"]);
        // fichier seul tronqué (taille différente) : refusé, source gardée
        std::fs::write(a.join("f.mkv"), b"0123456789").unwrap();
        let short = |_: &Path, t: &Path, _: &mut dyn FnMut(u64) -> bool| std::fs::write(t, b"0123");
        assert!(move_path_with(&a.join("f.mkv"), &z.join("f.mkv"), &MoveCtl::default(), &cross, &short).is_err());
        assert!(names(&z).is_empty());
        assert!(a.join("f.mkv").exists());
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn same_volume_stays_a_rename() {
        let b = base("same");
        std::fs::write(b.join("a.mkv"), b"x").unwrap();
        let called = std::sync::atomic::AtomicUsize::new(0);
        let on_prog = |_: u64, _: u64| {
            called.fetch_add(1, Ordering::SeqCst);
        };
        let never = |_: &Path, _: &Path, _: &mut dyn FnMut(u64) -> bool| -> io::Result<()> { panic!("pas de copie sur le même volume") };
        let ctl = MoveCtl { cancel: None, progress: Some(&on_prog) };
        let r = move_path_with(&b.join("a.mkv"), &b.join("b.mkv"), &ctl, &|x, y| std::fs::rename(x, y), &never).unwrap();
        assert_eq!(r, Moved::Renamed);
        assert_eq!(called.load(Ordering::SeqCst), 0, "rien d'affiché pour un renommage");
        assert_eq!(move_path_ctl(&b.join("b.mkv"), &b.join("c.mkv"), &ctl).unwrap(), Moved::Renamed);
        assert_eq!(names(&b), vec!["c.mkv"]);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn native_copy_reports_progress_and_keeps_date() {
        let b = base("native");
        let src = b.join("a.mkv");
        std::fs::write(&src, vec![9u8; 3 * 1024 * 1024 + 17]).unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400);
        std::fs::File::options().write(true).open(&src).unwrap().set_modified(old).unwrap();
        let last = std::sync::Mutex::new((0u64, 0u64));
        let on_prog = |d: u64, t: u64| *last.lock().unwrap() = (d, t);
        let ctl = MoveCtl { cancel: None, progress: Some(&on_prog) };
        std::fs::create_dir_all(b.join("z")).unwrap();
        move_path_with(&src, &b.join("z").join("a.mkv"), &ctl, &cross, &copy_file_native).unwrap();
        let len = 3 * 1024 * 1024 + 17;
        assert_eq!(*last.lock().unwrap(), (len, len));
        let m = std::fs::metadata(b.join("z").join("a.mkv")).unwrap();
        assert_eq!(m.len(), len);
        let diff = m.modified().unwrap().duration_since(old).unwrap_or_else(|e| e.duration());
        assert!(diff < std::time::Duration::from_secs(3));
        assert!(!src.exists());
        // jamais par-dessus un fichier existant
        std::fs::write(&src, b"autre").unwrap();
        assert!(move_path_with(&src, &b.join("z").join("a.mkv"), &ctl, &cross, &copy_file_native).is_err());
        assert_eq!(std::fs::metadata(b.join("z").join("a.mkv")).unwrap().len(), len);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn leftover_parts_are_cleaned_from_the_list_only() {
        let b = base("clean");
        let lib = b.join("films");
        std::fs::create_dir_all(lib.join("Film (2000).mm-part")).unwrap();
        std::fs::write(lib.join("Film (2000).mm-part").join("Film (2000).mkv"), b"x").unwrap();
        std::fs::write(lib.join("B.mkv.mm-part"), b"x").unwrap();
        std::fs::write(lib.join("C.mkv"), b"x").unwrap();
        std::fs::write(lib.join("D.mkv.mm-part"), b"pas dans la liste").unwrap();
        let list = b.join("copies-en-cours.json");
        let entries = vec![
            lib.join("Film (2000).mm-part").to_string_lossy().to_string(),
            lib.join("B.mkv.mm-part").to_string_lossy().to_string(),
            // jamais autre chose qu'un « .mm-part », même noté
            lib.join("C.mkv").to_string_lossy().to_string(),
        ];
        std::fs::write(&list, serde_json::to_string(&entries).unwrap()).unwrap();
        assert_eq!(clean_parts_in(&list), 2);
        assert_eq!(names(&lib), vec!["C.mkv", "D.mkv.mm-part"]);
        assert!(!list.exists(), "liste vidée");
        let _ = std::fs::remove_dir_all(&b);
    }

    /// Essai réel de la copie de Windows sur un gros fichier (~200 Mo), avancement et arrêt :
    /// `MM_COPY_TEST=<dossier> cargo test real_copy -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_copy() {
        let Ok(dir) = std::env::var("MM_COPY_TEST") else { return };
        let b = PathBuf::from(dir);
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(b.join("source")).unwrap();
        std::fs::create_dir_all(b.join("dest")).unwrap();
        let src = b.join("source").join("Film test (2000).mkv");
        let len: u64 = 200 * 1024 * 1024;
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&src).unwrap();
            let chunk: Vec<u8> = (0..1024 * 1024).map(|i| (i % 251) as u8).collect();
            for _ in 0..200 {
                f.write_all(&chunk).unwrap();
            }
        }
        // 1. copie complète
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let on_prog = |d: u64, t: u64| {
            if calls.fetch_add(1, Ordering::SeqCst).is_multiple_of(20) {
                println!("avancement : {d} / {t}");
            }
        };
        let ctl = MoveCtl { cancel: None, progress: Some(&on_prog) };
        let t = std::time::Instant::now();
        let r = move_path_with(&src, &b.join("dest").join("Film test (2000).mkv"), &ctl, &cross, &copy_file_native).unwrap();
        println!("copie complète : {r:?} en {:?}, {} rappels d'avancement", t.elapsed(), calls.load(Ordering::SeqCst));
        assert_eq!(std::fs::metadata(b.join("dest").join("Film test (2000).mkv")).unwrap().len(), len);
        assert!(!src.exists());
        assert_eq!(names(&b.join("dest")), vec!["Film test (2000).mkv"]);
        // 2. retour, arrêté vers 30 %
        let cancel = AtomicBool::new(false);
        let on_prog = |d: u64, t: u64| {
            if d * 10 >= t * 3 && !cancel.swap(true, Ordering::SeqCst) {
                println!("arrêt demandé à {d} / {t}");
            }
        };
        let ctl = MoveCtl { cancel: Some(&cancel), progress: Some(&on_prog) };
        let e = move_path_with(&b.join("dest").join("Film test (2000).mkv"), &src, &ctl, &cross, &copy_file_native).unwrap_err();
        println!("arrêt : {e}");
        assert!(is_cancelled(&e));
        assert!(names(&b.join("source")).is_empty(), "copie partielle effacée");
        assert_eq!(std::fs::metadata(b.join("dest").join("Film test (2000).mkv")).unwrap().len(), len, "source intacte");
        let _ = std::fs::remove_dir_all(&b);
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
