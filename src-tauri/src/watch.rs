//! Surveillance des dossiers de la bibliothèque : le NAS prévient Windows quand un fichier
//! apparaît, disparaît ou est renommé (aucune relecture des dossiers). Après un moment calme
//! (copie terminée), l'interface reçoit « library-changed » et lance un scan rapide.
use notify::event::ModifyKind;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

/// Délai sans nouveau changement avant de prévenir l'interface (une copie de film envoie
/// des changements de taille tant qu'elle n'est pas finie).
const QUIET_SECS: u64 = 45;

#[derive(Default)]
pub struct Watchers(pub Mutex<Vec<RecommendedWatcher>>);

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Fichiers qui ne sont jamais des dossiers (compagnons écrits par l'appli, fichiers temporaires de copie) :
/// reconnus au nom seul, sans interroger le NAS.
const NOT_DIR_EXT: &[&str] = &[
    "nfo", "jpg", "jpeg", "png", "webp", "gif", "bmp", "tbn", "txt", "xml", "json", "ini", "db", "log", "url", "lnk",
    "tmp", "part", "partial", "crdownload", "!qb",
];

/// Un changement qui compte : une vidéo (ajout, suppression, renommage, copie en cours)
/// ou un dossier ajouté / supprimé / renommé. Les NFO, images et sous-titres écrits par l'appli
/// elle-même sont ignorés, tout comme les corbeilles et dossiers techniques du NAS.
fn relevant(ev: &Event, root: &Path) -> bool {
    let kind_ok = matches!(
        ev.kind,
        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_)) | EventKind::Modify(ModifyKind::Data(_)) | EventKind::Modify(ModifyKind::Any)
    );
    let data_change = matches!(ev.kind, EventKind::Modify(ModifyKind::Data(_)));
    kind_ok
        && ev.paths.iter().any(|p| {
            let s = p.to_string_lossy().to_lowercase();
            if s.contains("#recycle") || s.contains("@eadir") || s.contains(".deletedbytmm") || s.contains("#snapshot") || s.contains(".corbeille-mediamanager") {
                return false;
            }
            let rel = p.strip_prefix(root).unwrap_or(p);
            // chemin disparu (suppression, ancien nom) : None
            path_relevant(rel, data_change, || std::fs::metadata(p).ok().map(|m| m.is_dir()))
        })
}

/// Décide si un chemin (relatif à la bibliothèque) compte pour le scan automatique.
/// Un point dans un nom de dossier (« Mr. Robot (2015) », « S.W.A.T ») n'en fait pas un fichier :
/// seuls les dossiers cachés (nom commençant par « . ») et les dossiers ignorés par le scan
/// (extras, @eaDir…) sont écartés. `is_dir` n'est appelé (une requête au NAS) que si le nom ne suffit pas.
pub(crate) fn path_relevant(rel: &Path, data_change: bool, is_dir: impl FnOnce() -> Option<bool>) -> bool {
    let names: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(n) => Some(n.to_string_lossy().to_string()),
            _ => None,
        })
        .collect();
    let Some((last, parents)) = names.split_last() else { return false };
    // dans un dossier que le scan ne parcourt pas : rien à voir
    // copie en cours de l'appli (« .mm-part ») : seul le renommage final, vers le vrai nom, compte
    if parents.iter().any(|d| crate::parse::is_ignored_dir(d)) || last.starts_with('.') || crate::util::is_part_name(last) {
        return false;
    }
    if crate::parse::is_video(Path::new(last)) {
        return true;
    }
    // simple écriture dans un fichier qui n'est pas une vidéo (NFO, image…)
    if data_change {
        return false;
    }
    let ext = Path::new(last).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if crate::parse::SUB_EXT.contains(&ext.as_str()) || NOT_DIR_EXT.contains(&ext.as_str()) {
        return false;
    }
    match is_dir() {
        Some(true) => !crate::parse::is_ignored_dir(last),
        Some(false) => false,
        // disparu : un dossier supprimé ou renommé (les fichiers connus ont été écartés plus haut)
        None => !crate::parse::is_ignored_dir(last),
    }
}

/// (Re)démarre la surveillance de toutes les bibliothèques.
pub fn restart(app: &AppHandle, watchers: &Watchers, paths: Vec<String>) {
    // deux relances simultanées (ajout d'une bibliothèque + fin d'un scan) : l'une après l'autre,
    // sinon les observateurs gardés et le fil de vérification restant pouvaient ne pas aller ensemble
    // (plus aucun changement signalé) ou surveiller une bibliothèque retirée
    static RESTART: Mutex<()> = Mutex::new(());
    let _serial = RESTART.lock().unwrap_or_else(|e| e.into_inner());
    let last = Arc::new(AtomicU64::new(0));
    let mut list = vec![];
    for p in paths {
        if !Path::new(&p).is_dir() {
            continue;
        }
        let l = last.clone();
        let root = std::path::PathBuf::from(&p);
        let w = notify::recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(ev) = res {
                if relevant(&ev, &root) {
                    l.store(now(), Ordering::SeqCst);
                }
            }
        });
        if let Ok(mut w) = w {
            if w.watch(Path::new(&p), RecursiveMode::Recursive).is_ok() {
                list.push(w);
            }
        }
    }
    // les anciens observateurs s'arrêtent en étant remplacés
    *watchers.0.lock().unwrap_or_else(|e| e.into_inner()) = list;
    // un seul fil de vérification par démarrage : il s'arrête quand une nouvelle surveillance le remplace
    let app = app.clone();
    let generation = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(5));
        if GEN.load(Ordering::SeqCst) != generation {
            break;
        }
        let t = last.load(Ordering::SeqCst);
        if t > 0 && now().saturating_sub(t) >= QUIET_SECS {
            last.store(0, Ordering::SeqCst);
            let _ = app.emit("library-changed", ());
        }
    });
}

static GEN: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
mod tests {
    use super::path_relevant;
    use std::path::Path;

    fn never() -> Option<bool> {
        panic!("le nom suffisait, pas de requête au NAS")
    }

    #[test]
    fn dotted_folders_are_watched() {
        // vidéos dans des dossiers avec un point
        assert!(path_relevant(Path::new("Mr. Robot (2015)/Season 1/Mr. Robot - S01E01.mkv"), false, never));
        assert!(path_relevant(Path::new("S.W.A.T/S01E02.mp4"), true, never), "copie en cours d'une vidéo");
        // dossiers avec un point : ajoutés, ou supprimés / renommés (n'existent plus)
        assert!(path_relevant(Path::new("Mr. Robot (2015)"), false, || Some(true)));
        assert!(path_relevant(Path::new("S.W.A.T"), false, || Some(true)));
        assert!(path_relevant(Path::new("S.W.A.T"), false, || None));
        assert!(path_relevant(Path::new("Mr. Robot (2015)/Season 2"), false, || None));
        // dossier sans point : inchangé
        assert!(path_relevant(Path::new("Heat (1995)"), false, || Some(true)));
    }

    #[test]
    fn hidden_ignored_and_sidecars_are_skipped() {
        assert!(!path_relevant(Path::new(".cache"), false, || Some(true)));
        assert!(!path_relevant(Path::new(".hidden/Film.mkv"), false, never));
        assert!(!path_relevant(Path::new("Film (2020)/.Film.mkv.part"), false, never));
        assert!(!path_relevant(Path::new("Film (2020)/Extras/Making of.mkv"), false, never));
        assert!(!path_relevant(Path::new("Film (2020)/Extras"), false, || Some(true)));
        assert!(!path_relevant(Path::new("Film (2020)/@eaDir"), false, || None));
        // compagnons écrits par l'appli
        assert!(!path_relevant(Path::new("Mr. Robot (2015)/tvshow.nfo"), false, never));
        assert!(!path_relevant(Path::new("Film (2020)/Film (2020).fr.srt"), false, never));
        assert!(!path_relevant(Path::new("Film (2020)/poster.jpg"), false, never));
        assert!(!path_relevant(Path::new("Film (2020)/Film (2020).nfo"), true, never));
        // fichier inconnu qui existe : pas un dossier
        assert!(!path_relevant(Path::new("Film (2020)/README"), false, || Some(false)));
        // copie en cours de l'appli : ignorée (seul le renommage final vers « .mkv » compte)
        assert!(!path_relevant(Path::new("Drame/Film (2020).mkv.mm-part"), false, never));
        assert!(!path_relevant(Path::new("Drame/Film (2020).mm-part"), false, never));
        assert!(!path_relevant(Path::new("Drame/Film (2020).mm-part/Film (2020).mkv"), false, never));
        assert!(path_relevant(Path::new("Drame/Film (2020).mkv"), false, never));
    }
}
