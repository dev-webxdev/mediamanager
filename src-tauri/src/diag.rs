//! Journal technique (fichier `journal.log` à côté des données de l'appli) : tout ce que l'appli
//! affiche dans son Journal, plus les détails utiles pour comprendre un bug (enregistrement des
//! données, raisons d'un « À renommer »…). Limité à ~2 Mo : l'ancien passe dans `journal.old.log`.
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static FILE: OnceLock<PathBuf> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());
const MAX: u64 = 2 * 1024 * 1024;

pub fn init(dir: &std::path::Path, version: &str) {
    let _ = FILE.set(dir.join("journal.log"));
    write("info", &format!("— démarrage de MediaManager {version} —"));
}

pub fn path() -> Option<PathBuf> {
    FILE.get().cloned()
}

/// Date et heure UTC lisibles, sans dépendance (algorithme « days from civil »).
fn now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rem) = (secs / 86400, secs % 86400);
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC", rem / 3600, rem % 3600 / 60, rem % 60)
}

pub fn write(level: &str, msg: &str) {
    let Some(p) = FILE.get() else { return };
    let _g = LOCK.lock();
    if std::fs::metadata(p).map(|m| m.len() > MAX).unwrap_or(false) {
        let _ = std::fs::rename(p, p.with_file_name("journal.old.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{} [{level}] {msg}", now());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn date_format() {
        let s = super::now();
        assert_eq!(s.len(), 23, "{s}");
        assert!(s.starts_with("20"));
    }
}
