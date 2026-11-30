//! Comparaison de chemins Windows (sans casse, « \ » ou « / », « \ » final ignoré) et identité
//! des fichiers (le même fichier vu par deux chemins : « Z:\Films » et « \\NAS\video\Films »).
use std::path::Path;

/// Forme comparable d'un chemin : minuscules, « \ » partout, sans « \ » final.
pub fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// Même chemin écrit autrement (majuscules, « / », « \ » final).
pub fn same(a: &Path, b: &Path) -> bool {
    norm(a) == norm(b)
}

/// `p` est `dir` lui-même ou se trouve dessous.
pub fn is_under(p: &Path, dir: &Path) -> bool {
    let (p, d) = (norm(p), norm(dir));
    !d.is_empty() && (p == d || p.starts_with(&format!("{d}\\")))
}

/// `p` est strictement sous le dossier `dir` (jamais `dir` lui-même).
pub fn is_inside(p: &Path, dir: &Path) -> bool {
    let (p, d) = (norm(p), norm(dir));
    !d.is_empty() && p.starts_with(&format!("{d}\\"))
}

/// Identité physique d'un fichier ou d'un dossier : (n° de volume, n° de fichier).
/// None : inconnue (fichier absent, système qui ne la donne pas).
#[cfg(windows)]
pub fn file_id(p: &Path) -> Option<(u32, u64)> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS};
    // lecture des attributs seulement (aucun accès au contenu), dossiers compris, sans bloquer les autres programmes
    let f = std::fs::OpenOptions::new().access_mode(0).share_mode(7).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(p).ok()?;
    // SAFETY : structure de données simple remplie par Windows, poignée valide tant que `f` existe
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) };
    let index = ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64;
    // n° nul : le partage réseau ne le donne pas, pas d'identité fiable
    (ok != 0 && index != 0).then_some((info.dwVolumeSerialNumber, index))
}

#[cfg(not(windows))]
pub fn file_id(p: &Path) -> Option<(u32, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(p).ok()?;
    Some((m.dev() as u32, m.ino()))
}

/// Même fichier physique : même chemin, ou même identité sur le disque (deux chemins vers le même NAS).
pub fn same_file(a: &Path, b: &Path) -> bool {
    if same(a, b) {
        return true;
    }
    matches!((file_id(a), file_id(b)), (Some(x), Some(y)) if x == y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparisons() {
        assert!(same(Path::new(r"Z:\Films\"), Path::new("z:/films")));
        assert!(is_under(Path::new(r"Z:\Films\A\b.mkv"), Path::new(r"z:\films")));
        assert!(is_under(Path::new(r"Z:\Films"), Path::new(r"z:\films\")));
        assert!(!is_under(Path::new(r"Z:\Films 2\a.mkv"), Path::new(r"Z:\Films")));
        assert!(is_inside(Path::new("Z:/Films/a.mkv"), Path::new(r"Z:\Films")));
        assert!(!is_inside(Path::new(r"Z:\Films"), Path::new(r"Z:\Films")));
        assert!(!is_under(Path::new(r"Z:\a"), Path::new("")));
    }

    #[test]
    fn same_physical_file_through_two_paths() {
        let dir = std::env::temp_dir().join(format!("mm-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Films")).unwrap();
        std::fs::write(dir.join("Films").join("a.mkv"), b"x").unwrap();
        std::fs::write(dir.join("Films").join("b.mkv"), b"x").unwrap();
        // « Films\..\Films » : autre écriture, même dossier sur le disque
        let other = dir.join("Films").join("..").join("Films");
        assert!(!same(&other, &dir.join("Films")));
        assert!(same_file(&other, &dir.join("Films")));
        assert!(same_file(&other.join("a.mkv"), &dir.join("Films").join("a.mkv")));
        assert!(!same_file(&dir.join("Films").join("a.mkv"), &dir.join("Films").join("b.mkv")));
        assert!(!same_file(&dir.join("absent1"), &dir.join("absent2")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
