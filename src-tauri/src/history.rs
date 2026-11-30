//! Historique des actions sur les fichiers (renommages, rangements, mises à la corbeille) :
//! chacune peut être annulée, pas seulement la dernière. Les 60 dernières sont gardées, plus les
//! mises à la corbeille encore annulables.
use crate::models::MediaItem;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

const FILE: &str = "history.json";
const KEEP: usize = 60;

/// Lecture-modification-écriture d'history.json une seule à la fois (sinon deux actions
/// simultanées s'écrasent et une annulation peut disparaître).
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub at: u64,
    /// « rename » (renommage, rangement, saga) ou « delete » (corbeille)
    pub kind: String,
    pub label: String,
    pub moves: Vec<(String, String)>,
    /// éléments retirés de l'appli (corbeille) : remis tels quels à l'annulation
    #[serde(default)]
    pub items: Vec<MediaItem>,
    #[serde(default)]
    pub undone: bool,
}

/// Résumé affiché dans l'appli (sans la liste des fichiers)
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub at: u64,
    pub kind: String,
    pub label: String,
    pub count: usize,
    pub undone: bool,
    /// corbeille vidée depuis (plus de 7 jours) : plus annulable
    pub expired: bool,
}

pub fn load(dir: &Path) -> Vec<Entry> {
    std::fs::read_to_string(dir.join(FILE)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Lecture avant modification : un history.json illisible est mis de côté avant d'être remplacé
/// (sinon la prochaine action effacerait tout l'historique, et avec lui les annulations de la corbeille).
fn load_for_write(dir: &Path) -> Vec<Entry> {
    let file = dir.join(FILE);
    let Ok(s) = std::fs::read_to_string(&file) else { return vec![] };
    match serde_json::from_str(&s) {
        Ok(all) => all,
        Err(e) => {
            let keep = dir.join(format!("{FILE}.illisible-{}", crate::scanner::now_secs()));
            let _ = std::fs::copy(&file, &keep);
            crate::diag::write("error", &format!("historique illisible ({e}) : mis de côté dans {}", keep.display()));
            vec![]
        }
    }
}

/// Mise à la corbeille encore annulable : ses fichiers sont dans la corbeille (pas encore vidée).
fn in_trash(e: &Entry, now: u64) -> bool {
    e.kind == "delete" && !e.undone && !expired(e, now)
}

/// Les KEEP dernières actions, plus toutes les mises à la corbeille encore annulables
/// (jamais oubliées : leurs fichiers seraient effacés au vidage sans retour possible).
fn kept(entries: &[Entry], now: u64) -> Vec<Entry> {
    let others = entries.iter().filter(|e| !in_trash(e, now)).count();
    let mut skip = others.saturating_sub(KEEP);
    entries
        .iter()
        .filter(|e| {
            if in_trash(e, now) || skip == 0 {
                return true;
            }
            skip -= 1;
            false
        })
        .cloned()
        .collect()
}

pub fn save(dir: &Path, entries: &[Entry]) {
    if let Ok(json) = serde_json::to_string(&kept(entries, crate::scanner::now_secs())) {
        // fichier temporaire puis remplacement : une coupure en pleine écriture ne vide pas l'historique
        let file = dir.join(FILE);
        if crate::util::write_atomic_with(&file, json.as_bytes(), ".tmp").is_err() {
            if let Err(e) = std::fs::write(&file, json) {
                crate::diag::write("error", &format!("historique : écriture impossible ({e})"));
            }
        }
    }
}

/// Identifiant jamais déjà pris (deux actions dans la même seconde, historique plein…)
fn new_id(all: &[Entry], at: u64) -> String {
    let mut n = all.len();
    loop {
        let id = format!("{at}-{n}");
        if !all.iter().any(|e| e.id == id) {
            return id;
        }
        n += 1;
    }
}

pub fn push(dir: &Path, kind: &str, label: String, moves: Vec<(String, String)>, items: Vec<MediaItem>) {
    if moves.is_empty() {
        return;
    }
    let _g = lock();
    let mut all = load_for_write(dir);
    let at = crate::scanner::now_secs();
    all.push(Entry { id: new_id(&all, at), at, kind: kind.into(), label, moves, items, undone: false });
    save(dir, &all);
}

/// Efface l'historique (les fichiers ne bougent pas). Les mises à la corbeille encore annulables
/// sont gardées : ce qui est dans la corbeille doit toujours pouvoir revenir jusqu'au vidage.
pub fn clear(dir: &Path) {
    let _g = lock();
    let now = crate::scanner::now_secs();
    let all: Vec<Entry> = load_for_write(dir).into_iter().filter(|e| in_trash(e, now)).collect();
    save(dir, &all);
}

pub fn expired(e: &Entry, now: u64) -> bool {
    e.kind == "delete" && now.saturating_sub(e.at) > crate::trash::KEEP_DAYS * 24 * 3600
}

pub fn summaries(dir: &Path) -> Vec<Summary> {
    let now = crate::scanner::now_secs();
    let mut out: Vec<Summary> = load(dir)
        .iter()
        .map(|e| Summary {
            id: e.id.clone(),
            at: e.at,
            kind: e.kind.clone(),
            label: e.label.clone(),
            // (d, d) : dossier créé par un renommage, pas un fichier déplacé
            count: if e.kind == "delete" { e.items.len() } else { e.moves.iter().filter(|(f, t)| f != t).count() },
            undone: e.undone,
            expired: expired(e, now),
        })
        .collect();
    out.reverse();
    out
}

/// Dernière action d'un type, encore annulable
pub fn last_open(dir: &Path, kind: &str) -> Option<Entry> {
    let now = crate::scanner::now_secs();
    load(dir).into_iter().rev().find(|e| e.kind == kind && !e.undone && !expired(e, now))
}

/// Corbeille vidée : les suppressions ne sont plus annulables
pub fn close_deletes(dir: &Path) {
    let _g = lock();
    let mut all = load_for_write(dir);
    for e in all.iter_mut().filter(|e| e.kind == "delete") {
        e.undone = true;
    }
    save(dir, &all);
}

/// Marque une action comme annulée (ou garde ce qui n'a pas pu être annulé pour réessayer)
pub fn mark(dir: &Path, id: &str, remaining: Vec<(String, String)>) {
    let _g = lock();
    let mut all = load_for_write(dir);
    if let Some(e) = all.iter_mut().find(|e| e.id == id) {
        if remaining.is_empty() {
            e.undone = true;
        } else {
            e.moves = remaining;
        }
    }
    save(dir, &all);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_list_and_mark() {
        let dir = std::env::temp_dir().join(format!("mm-hist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        push(&dir, "rename", "Renommage de 1 élément".into(), vec![("a".into(), "b".into())], vec![]);
        push(&dir, "delete", "Corbeille : Cars".into(), vec![("c".into(), "d".into())], vec![MediaItem::default()]);
        push(&dir, "rename", "vide".into(), vec![], vec![]);
        let s = summaries(&dir);
        assert_eq!(s.len(), 2, "une action sans déplacement n'est pas gardée");
        assert_eq!(s[0].kind, "delete", "la plus récente d'abord");
        let r = last_open(&dir, "rename").unwrap();
        mark(&dir, &r.id, vec![]);
        assert!(last_open(&dir, "rename").is_none());
        assert!(summaries(&dir).iter().any(|e| e.undone));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ids_stay_unique_when_history_is_full() {
        let dir = std::env::temp_dir().join(format!("mm-hist-full-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // historique plein : avant, deux actions dans la même seconde recevaient le même identifiant
        for i in 0..KEEP + 3 {
            push(&dir, "rename", format!("action {i}"), vec![("a".into(), "b".into())], vec![]);
        }
        let all = load(&dir);
        assert_eq!(all.len(), KEEP);
        let ids: std::collections::HashSet<_> = all.iter().map(|e| e.id.clone()).collect();
        assert_eq!(ids.len(), all.len(), "identifiants uniques");
        assert!(!dir.join("history.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_trash_entries_are_never_pruned_or_cleared() {
        let dir = std::env::temp_dir().join(format!("mm-hist-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        push(&dir, "delete", "Corbeille : Heat".into(), vec![("a".into(), "t".into())], vec![MediaItem::default()]);
        // mise à la corbeille trop ancienne (corbeille vidée depuis) : peut partir
        let mut all = load(&dir);
        all.insert(0, Entry { id: "old".into(), at: 1, kind: "delete".into(), label: "vieux".into(), moves: vec![("x".into(), "y".into())], items: vec![], undone: false });
        save(&dir, &all);
        for i in 0..KEEP + 5 {
            push(&dir, "rename", format!("action {i}"), vec![("a".into(), "b".into())], vec![]);
        }
        let all = load(&dir);
        assert_eq!(all.len(), KEEP + 1, "60 autres actions + la corbeille encore annulable");
        assert!(all.iter().any(|e| e.kind == "delete" && e.label == "Corbeille : Heat"));
        assert!(!all.iter().any(|e| e.id == "old"));
        assert!(last_open(&dir, "delete").is_some());
        clear(&dir);
        let all = load(&dir);
        assert_eq!(all.len(), 1, "« Effacer » garde la corbeille annulable");
        assert_eq!(all[0].kind, "delete");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_history_is_kept_aside() {
        let dir = std::env::temp_dir().join(format!("mm-hist-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), b"[{\"id\": coupe").unwrap();
        push(&dir, "rename", "nouvelle".into(), vec![("a".into(), "b".into())], vec![]);
        assert_eq!(load(&dir).len(), 1);
        let kept = std::fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("history.json.illisible-"));
        assert!(kept, "l'ancien fichier illisible est gardé");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
