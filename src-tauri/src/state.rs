use crate::models::{Library, MediaItem, Settings};
use crate::util::LockExt;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Data {
    pub settings: Settings,
    pub libraries: Vec<Library>,
    pub items: Vec<MediaItem>,
}

pub struct AppState {
    pub dir: PathBuf,
    pub data: Mutex<Data>,
    busy: AtomicBool,
    /// nom de la tâche qui tient le verrou (« scan », « analyse »…), montré à qui attend
    busy_label: Mutex<String>,
    /// arrêt demandé du déplacement en cours (bouton « Arrêter le déplacement »)
    pub move_cancel: AtomicBool,
    /// avancement de la copie en cours (montré si l'utilisateur veut fermer l'appli)
    pub move_status: Mutex<Option<MoveStatus>>,
    /// fermeture acceptée malgré un déplacement (« Arrêter et fermer ») : laisse passer la suivante
    pub close_ok: AtomicBool,
    /// fichiers en cours de déplacement ou de suppression (corbeille, renommage, annulation) :
    /// la fenêtre attend la fin avant de fermer l'appli
    moving: AtomicUsize,
    /// une seule écriture de data.json à la fois
    save_lock: Mutex<()>,
}

/// Avancement d'un déplacement qui copie (événement « move-progress »).
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveStatus {
    /// "waiting" (une autre tâche tient le verrou), "copying" (copie entre deux disques/espaces), "done"
    pub phase: String,
    /// titre du film (ou nombre d'éléments)
    pub file: String,
    pub done: u64,
    pub total: u64,
    /// phase "waiting" : tâche attendue (« scan », « analyse »…)
    pub waiting_for: Option<String>,
}

/// Libère le verrou "tâche en cours" quand il sort du scope.
pub struct BusyGuard<'a>(&'a AtomicBool);
impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Tant qu'il existe, l'appli ne se ferme pas (voir `AppState::moving_files`).
pub struct MovingGuard<'a>(&'a AtomicUsize);
impl Drop for MovingGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl AppState {
    /// À prendre pendant que des fichiers bougent ET jusqu'à ce que l'historique soit écrit :
    /// fermer l'appli entre les deux laisserait des fichiers dans la corbeille sans moyen de les remettre.
    pub fn moving_files(&self) -> MovingGuard<'_> {
        self.moving.fetch_add(1, Ordering::SeqCst);
        MovingGuard(&self.moving)
    }

    pub fn is_moving(&self) -> bool {
        self.moving.load(Ordering::SeqCst) > 0
    }

    pub fn load(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        // fichier principal « library.json » (data.json était remis à une ancienne version
        // par un programme extérieur) ; les anciens fichiers restent lus pour la reprise
        let main = dir.join("library.json");
        let bak = dir.join("library.json.bak");
        let old_main = dir.join("data.json");
        let old_bak = dir.join("data.json.bak");
        let read = |p: &std::path::Path| std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str::<Data>(&s).ok());
        let tmp = dir.join("library.json.tmp");
        let mtime = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        // la version lisible la plus récente parmi library.json, sa copie de secours et une écriture
        // inachevée (library.json.tmp complet mais pas encore renommé) : rien de récent n'est perdu
        let newest = |paths: &[&PathBuf]| {
            let mut best: Option<(std::time::SystemTime, Data)> = None;
            for p in paths {
                if let (Some(t), Some(d)) = (mtime(p), read(p)) {
                    if best.as_ref().map(|(bt, _)| t > *bt).unwrap_or(true) {
                        best = Some((t, d));
                    }
                }
            }
            best
        };
        // les anciens data.json ne servent qu'à la reprise : un programme extérieur qui les réécrit
        // (date récente, contenu ancien) ne doit jamais l'emporter sur library.json
        let best = newest(&[&main, &bak, &tmp]).or_else(|| newest(&[&old_main, &old_bak]));
        if main.exists() && read(&main).is_none() {
            // fichier illisible : on le met de côté (jamais écrasé)
            let _ = std::fs::copy(&main, dir.join(format!("library.json.illisible-{}", crate::scanner::now_secs())));
        }
        let data = best.map(|(_, d)| d).unwrap_or_default();
        crate::scanner::set_library_roots(&dir, &data.libraries);
        Self {
            dir,
            data: Mutex::new(data),
            busy: AtomicBool::new(false),
            busy_label: Mutex::new(String::new()),
            move_cancel: AtomicBool::new(false),
            move_status: Mutex::new(None),
            close_ok: AtomicBool::new(false),
            moving: AtomicUsize::new(0), save_lock: Mutex::new(()) }
    }

    pub fn save(&self) {
        let _guard = self.save_lock.locked();
        let json = {
            let d = self.data.locked();
            // bibliothèque ajoutée ou retirée : racines à jour pour les bibliothèques imbriquées
            crate::scanner::set_library_roots(&self.dir, &d.libraries);
            match serde_json::to_string(&*d) {
                Ok(j) => j,
                Err(e) => {
                    // jamais un fichier vide à la place de la bibliothèque
                    crate::diag::write("error", &format!("enregistrement : conversion impossible ({e}), fichier inchangé"));
                    return;
                }
            }
        };
        let main = self.dir.join("library.json");
        // garde la version précédente en secours
        if main.exists() {
            if let Err(e) = std::fs::copy(&main, self.dir.join("library.json.bak")) {
                crate::diag::write("warn", &format!("enregistrement : copie de secours impossible ({e})"));
            }
        }
        // « library.json.tmp » puis remplacement ; impossible (fichier tenu par un autre programme) : écriture directe
        if let Err(e) = crate::util::write_atomic_with(&main, json.as_bytes(), ".tmp") {
            crate::diag::write("warn", &format!("enregistrement : remplacement de library.json refusé ({e}), écriture directe"));
            if let Err(e2) = std::fs::write(&main, &json) {
                crate::diag::write("error", &format!("enregistrement : écriture directe impossible ({e2})"));
            }
        }
    }

    /// Attend que la tâche en cours se termine au lieu de refuser (file d'attente).
    /// `label` : nom de cette tâche, montré à celles qui l'attendront. `on_wait` n'est appelé que si
    /// le verrou est vraiment pris par une autre tâche, avec le nom de celle-ci (une seule fois).
    pub async fn wait_busy(&self, label: impl Into<String>, mut on_wait: impl FnMut(&str)) -> BusyGuard<'_> {
        let mut notified = false;
        while self.busy.swap(true, Ordering::SeqCst) {
            if !notified {
                let holder = self.busy_label.locked().clone();
                on_wait(&holder);
                notified = true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        *self.busy_label.locked() = label.into();
        BusyGuard(&self.busy)
    }

    /// Prend le verrou « tâche en cours » seulement s'il est libre (sans attendre).
    pub fn try_busy(&self, label: &str) -> Option<BusyGuard<'_>> {
        let g = (!self.busy.swap(true, Ordering::SeqCst)).then(|| BusyGuard(&self.busy))?;
        *self.busy_label.locked() = label.to_string();
        Some(g)
    }


    /// Attend (en bloquant, au plus `max`) qu'aucune tâche ne tourne et qu'aucun fichier ne bouge,
    /// puis garde le verrou « tâche en cours » : rien de nouveau ne démarre. None : toujours occupé.
    pub fn wait_idle_blocking(&self, label: &str, max: std::time::Duration) -> Option<BusyGuard<'_>> {
        let start = std::time::Instant::now();
        loop {
            if !self.is_moving() {
                if let Some(g) = self.try_busy(label) {
                    // les déplacements démarrent sous le verrou : plus rien ne peut commencer
                    if !self.is_moving() {
                        return Some(g);
                    }
                }
            }
            if start.elapsed() >= max {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }

    pub fn snapshot(&self) -> Data {
        self.data.locked().clone()
    }

    pub fn settings(&self) -> Settings {
        self.data.locked().settings.clone()
    }

    pub fn put_item(&self, item: MediaItem) {
        let mut d = self.data.locked();
        if let Some(slot) = d.items.iter_mut().find(|i| i.id == item.id) {
            *slot = item;
        }
    }

    /// Modifie l'élément tel qu'il est maintenant (et non une copie ancienne) : une tâche lancée
    /// en parallèle ne perd pas ses changements. Renvoie false si l'élément n'existe plus.
    pub fn update_item(&self, id: &str, f: impl FnOnce(&mut MediaItem)) -> bool {
        let mut d = self.data.locked();
        match d.items.iter_mut().find(|i| i.id == id) {
            Some(it) => {
                f(it);
                true
            }
            None => false,
        }
    }

    /// Bibliothèques seules (sans copier tous les éléments)
    pub fn libraries(&self) -> Vec<Library> {
        self.data.locked().libraries.clone()
    }

    pub fn get_items(&self, ids: &[String]) -> Vec<MediaItem> {
        let d = self.data.locked();
        d.items.iter().filter(|i| ids.contains(&i.id)).cloned().collect()
    }

    pub fn library_root(&self, library_id: &str) -> Option<PathBuf> {
        let d = self.data.locked();
        d.libraries.iter().find(|l| l.id == library_id).map(|l| PathBuf::from(&l.path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_at(p: &std::path::Path, d: &Data, age_secs: u64) {
        std::fs::write(p, serde_json::to_string(d).unwrap()).unwrap();
        let t = std::time::SystemTime::now() - std::time::Duration::from_secs(age_secs);
        std::fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
    }

    fn lib(id: &str) -> Data {
        Data { libraries: vec![Library { id: id.into(), ..Default::default() }], ..Default::default() }
    }

    #[test]
    fn old_data_json_never_wins_over_library_json() {
        let dir = std::env::temp_dir().join(format!("mm-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // data.json réécrit récemment par un autre programme (contenu ancien)
        write_at(&dir.join("library.json"), &lib("actuel"), 3600);
        write_at(&dir.join("data.json"), &lib("ancien"), 0);
        assert_eq!(AppState::load(dir.clone()).snapshot().libraries[0].id, "actuel");
        // sans library.json lisible : reprise depuis data.json
        std::fs::remove_file(dir.join("library.json")).unwrap();
        assert_eq!(AppState::load(dir.clone()).snapshot().libraries[0].id, "ancien");
        // écriture inachevée plus récente que library.json : elle est reprise
        write_at(&dir.join("library.json"), &lib("actuel"), 3600);
        write_at(&dir.join("library.json.tmp"), &lib("plus récent"), 10);
        let st = AppState::load(dir.clone());
        assert_eq!(st.snapshot().libraries[0].id, "plus récent");
        // enregistrement puis relecture
        st.save();
        assert_eq!(AppState::load(dir.clone()).snapshot().libraries[0].id, "plus récent");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn moving_guard_counts() {
        let st = AppState::load(std::env::temp_dir().join(format!("mm-state-mv-{}", std::process::id())));
        assert!(!st.is_moving());
        {
            let _a = st.moving_files();
            let _b = st.moving_files();
            assert!(st.is_moving());
        }
        assert!(!st.is_moving());
        // au repos : verrou pris tout de suite ; occupé : refus au bout du délai
        let g = st.wait_idle_blocking("test", std::time::Duration::from_millis(10)).expect("au repos");
        assert!(st.try_busy("test").is_none());
        assert!(st.wait_idle_blocking("test", std::time::Duration::from_millis(10)).is_none());
        drop(g);
        let _m = st.moving_files();
        assert!(st.wait_idle_blocking("test", std::time::Duration::from_millis(10)).is_none(), "fichiers en cours de déplacement");
        drop(_m);
        assert!(st.try_busy("test").is_some());
        let _ = std::fs::remove_dir_all(&st.dir);
    }
}
