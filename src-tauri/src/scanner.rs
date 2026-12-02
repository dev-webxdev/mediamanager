//! Parcours des dossiers et détection de ce qui existe déjà sur le disque.
use crate::models::{Episode, Kind, Library, MediaItem, Status};
use crate::parse;
use crate::util::LockExt;
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn id_for(p: &Path) -> String {
    let mut h = DefaultHasher::new();
    p.to_string_lossy().to_lowercase().hash(&mut h);
    format!("{:016x}", h.finish())
}

thread_local! {
    /// Contenu des dossiers relevé pendant le parcours : évite de relire chaque dossier
    /// (une fois par épisode) sur le NAS pendant un scan.
    static DIR_CACHE: std::cell::RefCell<Option<HashMap<String, Vec<String>>>> = const { std::cell::RefCell::new(None) };
    /// true pendant un scan : le cache contient TOUS les dossiers de la bibliothèque
    static CACHE_COMPLETE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn dir_key(p: &Path) -> String {
    p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()
}

/// Contenu d'un dossier : (nom, est un dossier, taille)
pub type Entry = (String, bool, u64);
/// Mémoire des dossiers entre deux scans : clé -> (date de modification du dossier, contenu)
pub type DirMemo = HashMap<String, (u64, Vec<Entry>)>;

const SCAN_THREADS: usize = 12;

fn mtime_of(p: &Path) -> Option<u64> {
    meta_mtime(&std::fs::metadata(p).ok()?)
}

fn meta_mtime(m: &std::fs::Metadata) -> Option<u64> {
    let t = m.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as u64)
}

/// Le fichier vidéo a-t-il été remplacé depuis le dernier scan ? (même nom, autre contenu)
/// Taille différente, ou date de modification différente quand les deux dates sont connues
/// (0 / None = date inconnue : ancienne bibliothèque ou fichier illisible, seule la taille compte).
pub fn file_changed(stored_size: u64, stored_mtime: u64, cur_size: u64, cur_mtime: Option<u64>) -> bool {
    if stored_size != cur_size {
        return true;
    }
    match cur_mtime {
        Some(m) if stored_mtime != 0 && m != 0 => m != stored_mtime,
        _ => false,
    }
}

/// Vidéo trouvée par le parcours : chemin, taille, date de modification (nanosecondes, si lue)
pub type Video = (PathBuf, u64, Option<u64>);

/// Dossier lu : contenu, date du dossier, dates des fichiers (None = contenu repris de la mémoire)
type Listed = (Vec<Entry>, Option<u64>, Option<HashMap<String, u64>>);

/// Liste un dossier, ou réutilise la mémoire si le dossier n'a pas changé depuis le dernier scan.
/// (Ajouter, supprimer ou renommer un fichier change la date du dossier qui le contient ;
/// remplacer un fichier par un autre du même nom, souvent pas : voir walk_videos.)
fn list_dir(p: &Path, old: Option<&DirMemo>) -> Option<Listed> {
    let mt = mtime_of(p);
    if let (Some(old), Some(mt)) = (old, mt) {
        if let Some((m, entries)) = old.get(&dir_key(p)) {
            if *m == mt {
                return Some((entries.clone(), Some(mt), None));
            }
        }
    }
    let mut mtimes = HashMap::new();
    // erreur de lecture (coupure réseau…) : None, surtout pas « dossier vide »
    let entries = std::fs::read_dir(p)
        .ok()
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let ft = e.file_type().ok()?;
                    // lien (ou jonction Windows) vers un dossier parent : on ne le suit pas (boucle sans fin)
                    if ft.is_symlink() && e.path().is_dir() && link_loops_back(&e.path()) {
                        return None;
                    }
                    let is_dir = ft.is_dir() || (ft.is_symlink() && e.path().is_dir());
                    let name = e.file_name().to_string_lossy().to_string();
                    // copie en cours (« Film.mkv.mm-part ») : ni film, ni fichier compagnon
                    if !is_dir && crate::util::is_part_name(&name) {
                        return None;
                    }
                    let size = if is_dir {
                        0
                    } else {
                        // sous Windows, taille et date viennent de la lecture du dossier (aucune requête en plus)
                        let m = e.metadata().ok();
                        if let Some(t) = m.as_ref().and_then(meta_mtime) {
                            mtimes.insert(name.clone(), t);
                        }
                        m.map(|m| m.len()).unwrap_or(0)
                    };
                    Some((name, is_dir, size))
                })
                .collect()
        })?;
    Some((entries, mt, Some(mtimes)))
}

/// Le lien pointe-t-il vers le dossier qui le contient ou un de ses parents ? (illisible : on ne le suit pas)
fn link_loops_back(link: &Path) -> bool {
    let (Ok(target), Some(Ok(here))) = (std::fs::canonicalize(link), link.parent().map(std::fs::canonicalize)) else { return true };
    here.starts_with(&target)
}

/// Applique `f` à chaque élément sur plusieurs fils (le réseau est le facteur limitant, pas le processeur).
pub fn parallel_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let idx = std::sync::atomic::AtomicUsize::new(0);
    let out = std::sync::Mutex::new(Vec::with_capacity(items.len()));
    std::thread::scope(|s| {
        for _ in 0..SCAN_THREADS.min(items.len()).max(1) {
            s.spawn(|| loop {
                let i = idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= items.len() {
                    break;
                }
                let r = f(&items[i]);
                out.locked().push((i, r));
            });
        }
    });
    let mut v = out.into_inner().unwrap();
    v.sort_by_key(|(i, _)| *i);
    v.into_iter().map(|(_, r)| r).collect()
}

/// Parcours du disque niveau par niveau, en parallèle : vidéos + contenu de chaque dossier.
/// `old` : mémoire du scan précédent (None = tout relire) ; `new` reçoit la mémoire à jour.
fn walk_videos(root: &Path, old: Option<&DirMemo>, new: &std::sync::Mutex<DirMemo>) -> Option<Vec<Video>> {
    let mut videos = vec![];
    let mut dirs: HashMap<String, Vec<String>> = HashMap::new();
    let mut frontier = vec![root.to_path_buf()];
    while !frontier.is_empty() {
        // un dossier illisible : le scan de cette bibliothèque est abandonné
        let mut listed = parallel_map(&frontier, |p| list_dir(p, old)).into_iter().collect::<Option<Vec<Listed>>>()?;
        // dossier repris de la mémoire : un fichier remplacé par un autre du même nom ne change
        // souvent pas la date du dossier (NTFS / NAS). Taille et date de chaque vidéo sont relues
        // (une seule requête par vidéo, en parallèle), sans relire le contenu du dossier.
        let to_stat: Vec<(usize, usize, PathBuf)> = listed
            .iter()
            .enumerate()
            .filter(|(_, (_, _, mtimes))| mtimes.is_none())
            .flat_map(|(d, (entries, _, _))| {
                let dir = &frontier[d];
                entries
                    .iter()
                    .enumerate()
                    .filter(|(_, (name, is_dir, _))| !is_dir && parse::is_video(Path::new(name)))
                    .map(move |(k, (name, _, _))| (d, k, dir.join(name)))
            })
            .collect();
        let stats = parallel_map(&to_stat, |(_, _, p)| std::fs::metadata(p).ok().map(|m| (m.len(), meta_mtime(&m))));
        for ((d, k, _), st) in to_stat.iter().zip(stats) {
            let (entries, _, mtimes) = &mut listed[*d];
            let Some((size, mt)) = st else { continue }; // illisible : on garde ce que la mémoire disait
            entries[*k].2 = size;
            if let Some(t) = mt {
                mtimes.get_or_insert_with(HashMap::new).insert(entries[*k].0.clone(), t);
            }
        }
        let mut next = vec![];
        for (dir, (entries, mt, mtimes)) in frontier.iter().zip(listed) {
            let mut files = vec![];
            for (name, is_dir, size) in &entries {
                let child = dir.join(name);
                if *is_dir {
                    if !parse::is_ignored_dir(name) {
                        next.push(child);
                    }
                } else {
                    files.push(name.clone());
                    if parse::is_video(&child) && !parse::is_sample(&child, *size) {
                        let t = mtimes.as_ref().and_then(|m| m.get(name).copied());
                        videos.push((child, *size, t));
                    }
                }
            }
            // vidéo renommée à la main : sa fiche, sa miniature et ses sous-titres suivent
            let fixed = crate::orphans::reattach(dir, &files);
            for (from, to) in &fixed {
                crate::diag::write("info", &format!("Fichier rattaché à sa vidéo : {} → {to}", dir.join(from).display()));
                if let Some(f) = files.iter_mut().find(|f| *f == from) {
                    *f = to.clone();
                }
            }
            dirs.insert(dir_key(dir), files);
            // dossier modifié : il sera relu au prochain scan
            if let (Some(mt), true) = (mt, fixed.is_empty()) {
                new.locked().insert(dir_key(dir), (mt, entries));
            }
        }
        frontier = next;
    }
    videos.sort();
    DIR_CACHE.with(|c| *c.borrow_mut() = Some(dirs));
    CACHE_COMPLETE.with(|c| c.set(true));
    Some(videos)
}

fn clear_dir_cache() {
    DIR_CACHE.with(|c| *c.borrow_mut() = None);
    CACHE_COMPLETE.with(|c| c.set(false));
}

/// Vide le cache des dossiers en sortie de portée, même après une panique : le fil (réutilisé par
/// tokio) ne doit pas garder une vue périmée des dossiers pour les opérations suivantes.
struct CacheGuard(bool);
impl Drop for CacheGuard {
    fn drop(&mut self) {
        if self.0 {
            clear_dir_cache();
        }
    }
}

pub fn dir_files(dir: &Path) -> Vec<String> {
    if let Some(hit) = DIR_CACHE.with(|c| c.borrow().as_ref().and_then(|m| m.get(&dir_key(dir)).cloned())) {
        return hit;
    }
    let files: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| !crate::util::is_part_name(n))
                .collect()
        })
        .unwrap_or_default();
    // cache « paresseux » actif (voir with_dir_cache) : on retient le résultat
    DIR_CACHE.with(|c| {
        if let Some(m) = c.borrow_mut().as_mut() {
            m.insert(dir_key(dir), files.clone());
        }
    });
    files
}

/// Exécute `f` avec un cache des dossiers (chaque dossier n'est lu qu'une fois),
/// sauf si un cache est déjà actif (pendant un scan).
pub fn with_dir_cache<R>(f: impl FnOnce() -> R) -> R {
    let mine = DIR_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = Some(HashMap::new());
            true
        } else {
            false
        }
    });
    let _guard = CacheGuard(mine);
    f()
}

/// Bande-annonce / extrait (reconnu au nom seul, sans lire la taille)
fn is_sample_name(name: &str) -> bool {
    // même règle que le parcours (« Trailer Park Boys S01E01 » est un vrai épisode)
    parse::is_extra_name(&stem_of(Path::new(name)))
}

/// Une vidéo existe-t-elle dans un sous-dossier (ex : dossier de saga « Gladiator » contenant « Gladiator II/ ») ?
fn has_video_below(dir: &Path) -> bool {
    let prefix = format!("{}\\", dir_key(dir));
    // calculé une fois (et non pour chaque dossier du cache : appelé pour chaque film d'un scan)
    let prefix_slash = prefix.replace('\\', "/");
    let cached = DIR_CACHE.with(|c| {
        c.borrow().as_ref().map(|m| {
            m.iter().any(|(k, files)| {
                // bandes-annonces exclues, comme dans la lecture directe ci-dessous (sinon is_alone
                // donnerait un résultat différent pendant le scan et après)
                (k.starts_with(&prefix) || k.starts_with(&prefix_slash))
                    && files.iter().any(|f| parse::is_video(Path::new(f)) && !is_sample_name(f))
            })
        })
    });
    if let Some(found) = cached {
        if found || CACHE_COMPLETE.with(|c| c.get()) {
            return found;
        }
    }
    // sous-dossiers (2 niveaux) lus directement sur le disque
    fn sub_dirs(d: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(d)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                    .filter(|e| !parse::is_ignored_dir(&e.file_name().to_string_lossy()))
                    .map(|e| e.path())
                    .collect()
            })
            .unwrap_or_default()
    }
    for sub in sub_dirs(dir) {
        if dir_files(&sub).iter().any(|f| parse::is_video(Path::new(f)) && !is_sample_name(f)) {
            return true;
        }
        for sub2 in sub_dirs(&sub) {
            if dir_files(&sub2).iter().any(|f| parse::is_video(Path::new(f)) && !is_sample_name(f)) {
                return true;
            }
        }
    }
    false
}

/// Racines des bibliothèques de l'appli (par dossier de données : une seule appli en vrai, plusieurs
/// pendant les tests). Sert aux bibliothèques imbriquées (« Films\Kids » est aussi une bibliothèque) :
/// le dossier d'une bibliothèque n'est jamais « le dossier d'un film », et ce qu'elle contient
/// n'est jamais déplacé par la bibliothèque qui l'englobe.
static LIBRARY_ROOTS: std::sync::Mutex<BTreeMap<PathBuf, Vec<String>>> = std::sync::Mutex::new(BTreeMap::new());

use crate::paths::norm as root_key;

/// Mis à jour par AppState (chargement, enregistrement) : `owner` = dossier de données.
pub fn set_library_roots(owner: &Path, libs: &[Library]) {
    let roots = libs.iter().map(|l| root_key(Path::new(&l.path))).filter(|r| !r.is_empty()).collect();
    LIBRARY_ROOTS.lock().unwrap_or_else(|e| e.into_inner()).insert(owner.to_path_buf(), roots);
}

fn library_roots() -> Vec<String> {
    LIBRARY_ROOTS.lock().unwrap_or_else(|e| e.into_inner()).values().flatten().cloned().collect()
}

/// `dir` est-il la racine d'une bibliothèque ?
pub fn is_library_root(dir: &Path) -> bool {
    let d = root_key(dir);
    library_roots().iter().any(|r| *r == d)
}

/// `p` est-il dans une autre bibliothèque imbriquée sous `root` ? (c'est alors à elle de le gérer)
pub fn in_nested_library(p: &Path, root: &Path) -> bool {
    let (p, r) = (root_key(p), root_key(root));
    library_roots().iter().any(|o| *o != r && o.starts_with(&format!("{r}\\")) && (p == *o || p.starts_with(&format!("{o}\\"))))
}

/// `dir` est (ou contient) la racine d'une bibliothèque autre que `root`.
pub fn holds_other_library(dir: &Path, root: &Path) -> bool {
    let (d, r) = (root_key(dir), root_key(root));
    library_roots().iter().any(|o| *o != r && (*o == d || o.starts_with(&format!("{d}\\"))))
}

/// Dossier qui regroupe plusieurs séries (« Animés\Série A », « Animés\Série B ») ou racine d'une
/// bibliothèque : jamais effacé ni mis à la corbeille en entier, seulement les fichiers des épisodes.
pub fn is_show_container(dir: &Path) -> bool {
    if is_library_root(dir) {
        return true;
    }
    let subdirs = |d: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(d)
            .map(|rd| rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect())
            .unwrap_or_default()
    };
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    // sous-dossier qui a des vidéos ou des dossiers de saison : une série à part entière
    let holds_show = |d: &Path| {
        dir_files(d).iter().any(|f| parse::is_video(Path::new(f)) && !is_sample_name(f)) || subdirs(d).iter().any(|s| parse::is_season_dir(&name(s)))
    };
    subdirs(dir)
        .iter()
        .filter(|s| {
            let n = name(s);
            !parse::is_ignored_dir(&n) && !parse::is_season_dir(&n)
        })
        .filter(|s| holds_show(s))
        .count()
        > 1
}

/// Film seul dans son propre dossier -> poster.jpg / fanart.jpg possibles, dossier renommable.
/// Une seule définition, utilisée partout (scan, génération, renommage, sagas) :
/// une seule vidéo (bandes-annonces exclues) et aucun autre film dans un sous-dossier.
pub fn is_alone(video: &Path, root: &Path) -> bool {
    let Some(dir) = video.parent() else { return false };
    // dossier d'une bibliothèque (la sienne, ou une autre imbriquée) : jamais le dossier d'un film
    if same_path(dir, root) || is_library_root(dir) {
        return false;
    }
    let vids = dir_files(dir).iter().filter(|f| parse::is_video(Path::new(f)) && !is_sample_name(f)).count();
    vids == 1 && !has_video_below(dir)
}

/// Le fichier `file` accompagne-t-il la vidéo `stem` ? ("stem.fr.srt", "stem-poster.jpg"…)
/// Exclut ceux d'une autre vidéo du dossier au nom plus long ("Cars.2.fr.srt" pour "Cars").
pub fn belongs_to(file: &str, stem: &str, dir_files: &[String]) -> bool {
    let (l, s) = (file.to_lowercase(), stem.to_lowercase());
    if !l.starts_with(&s) || !is_sidecar_suffix(&l[s.len()..]) {
        return false;
    }
    !dir_files.iter().any(|other| {
        let o = other.to_lowercase();
        // le fichier lui-même (ex : « Film-trailer.mp4 », une vidéo) n'est pas « une autre vidéo »
        if o == l || !parse::is_video(Path::new(&o)) {
            return false;
        }
        let os = Path::new(&o).file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        os.len() > s.len() && os.starts_with(&s) && l.starts_with(&os) && matches!(l[os.len()..].chars().next(), Some('.') | Some('-'))
    })
}

/// Partie du nom `file` qui suit le nom de vidéo `stem` (comparaison sans casse) : "Film.fr.srt" -> ".fr.srt".
/// Ne coupe jamais au milieu d'un caractère (certaines lettres changent de longueur en minuscules).
pub fn after_stem<'a>(file: &'a str, stem: &str) -> &'a str {
    let s = stem.to_lowercase();
    if let (Some(head), Some(rest)) = (file.get(..stem.len()), file.get(stem.len()..)) {
        if head.to_lowercase() == s {
            return rest;
        }
    }
    file.char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(file.len()))
        .find(|&i| file[..i].to_lowercase() == s)
        .map(|i| &file[i..])
        .unwrap_or("")
}

/// ".mkv", ".fr.srt", ".fr.forced.srt", ".nfo", "-poster.jpg"… mais pas ".romulus.mkv" (autre film).
fn is_sidecar_suffix(rest: &str) -> bool {
    const KNOWN: &[&str] = &["nfo", "jpg", "jpeg", "png", "webp", "txt"];
    const IMG: &[&str] = &["poster", "fanart", "landscape", "logo", "thumb", "banner", "clearart", "disc", "clearlogo", "trailer"];
    if let Some(r) = rest.strip_prefix('-') {
        return r.split_once('.').map(|(n, _)| IMG.contains(&n)).unwrap_or(false);
    }
    let Some(r) = rest.strip_prefix('.') else { return false };
    let parts: Vec<&str> = r.split('.').collect();
    let ext = *parts.last().unwrap_or(&"");
    let ext_ok = parse::VIDEO_EXT.contains(&ext) || parse::SUB_EXT.contains(&ext) || KNOWN.contains(&ext);
    if !ext_ok || parts.len() > 4 {
        return false;
    }
    // une autre vidéo dont le nom commence pareil n'est pas un compagnon
    if parts.len() > 1 && parse::VIDEO_EXT.contains(&ext) {
        return false;
    }
    // « Film.english.srt », « Film.portuguese.forced.srt » : noms de langue en toutes lettres (plus de 6 lettres)
    const LANG_WORDS: &[&str] = &[
        "english", "français", "francais", "spanish", "español", "espanol", "italian", "italiano", "portuguese", "portugues",
        "português", "japanese", "chinese", "russian", "deutsch", "swedish", "turkish", "arabic", "hebrew", "catalan",
        "norwegian", "finnish", "hungarian", "romanian", "ukrainian", "vietnamese", "brazilian",
    ];
    parts[..parts.len() - 1].iter().all(|p| !p.is_empty() && (p.len() <= 6 || LANG_WORDS.contains(p)))
}

static SUB_LANGS: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

/// Langues de sous-titres demandées (Réglages) : le statut « sous-titres » les exige toutes.
static SKIP_IF_AUDIO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Langue couverte sans .srt : sous-titres complets intégrés, ou film déjà dans cette langue (option).
pub fn lang_covered(m: &crate::media::MediaInfo, lang: &str) -> bool {
    m.has_full_sub(lang) || (SKIP_IF_AUDIO.load(std::sync::atomic::Ordering::Relaxed) && m.audio.iter().any(|a| a.lang == lang))
}

/// Qualité du fichier, complétée par la langue audio indiquée à la main (fichier sans langue).
pub fn effective_media(item: &MediaItem) -> Option<crate::media::MediaInfo> {
    let mut m = item.media.clone();
    if let Some(lang) = &item.audio_override {
        let mm = m.get_or_insert_with(Default::default);
        if !mm.audio.iter().any(|a| &a.lang == lang) {
            mm.audio.push(crate::media::AudioTrack { lang: lang.clone(), ..Default::default() });
        }
    }
    m
}

pub fn set_sub_langs_options(skip_if_audio: bool) {
    SKIP_IF_AUDIO.store(skip_if_audio, std::sync::atomic::Ordering::Relaxed);
}

pub fn set_sub_langs(langs: &str) {
    let v = langs.split(',').map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect();
    *SUB_LANGS.write().unwrap() = v;
}

/// Sous-titre dans la langue `lang` pour cette vidéo ? Un ".srt" sans langue compte pour la 1re langue.
pub fn has_sub_lang(files: &[String], stem: &str, lang: &str, first: bool) -> bool {
    files.iter().any(|f| {
        let l = f.to_lowercase();
        if !belongs_to(f, stem, files) || !parse::SUB_EXT.iter().any(|e| l.ends_with(&format!(".{e}"))) {
            return false;
        }
        // belongs_to garantit que `l` commence par le nom en minuscules (même longueur en octets)
        let rest = l.get(stem.to_lowercase().len()..).unwrap_or("");
        rest.contains(&format!(".{lang}.")) || rest.contains(&format!(".{lang}-")) || (first && rest.matches('.').count() == 1)
    })
}

pub use crate::paths::same as same_path;

pub fn stem_of(p: &Path) -> String {
    p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string()
}

fn has(files: &[String], names: &[String]) -> bool {
    files.iter().any(|f| names.iter().any(|n| f.eq_ignore_ascii_case(n)))
}

fn img_names(base: &str) -> Vec<String> {
    ["jpg", "jpeg", "png", "webp"].iter().map(|e| format!("{base}.{e}")).collect()
}

pub fn has_subtitles(files: &[String], stem: &str) -> bool {
    let langs = SUB_LANGS.read().unwrap().clone();
    if langs.is_empty() {
        return files.iter().any(|f| {
            let l = f.to_lowercase();
            belongs_to(f, stem, files) && parse::SUB_EXT.iter().any(|e| l.ends_with(&format!(".{e}")))
        });
    }
    langs.iter().enumerate().all(|(i, lang)| has_sub_lang(files, stem, lang, i == 0))
}

pub fn movie_status(video: &Path, alone: bool) -> Status {
    let dir = video.parent().unwrap_or(Path::new("."));
    let files = dir_files(dir);
    let stem = stem_of(video);
    let pick = |suffix: &str, generic: &[&str]| {
        let mut names = img_names(&format!("{stem}-{suffix}"));
        if alone {
            for g in generic {
                names.extend(img_names(g));
            }
        }
        has(&files, &names)
    };
    Status {
        nfo: has(&files, &[format!("{stem}.nfo")]) || (alone && has(&files, &["movie.nfo".into()])),
        poster: pick("poster", &["poster", "folder", "cover"]),
        fanart: pick("fanart", &["fanart", "backdrop", "background"]),
        thumb: pick("landscape", &["landscape", "thumb"]),
        subtitles: has_subtitles(&files, &stem),
        trailer: crate::extra::has_trailer(dir, &stem, &files),
    }
}

pub fn episode_status(video: &Path) -> Status {
    let dir = video.parent().unwrap_or(Path::new("."));
    let files = dir_files(dir);
    let stem = stem_of(video);
    Status {
        nfo: has(&files, &[format!("{stem}.nfo")]),
        poster: false,
        fanart: false,
        thumb: has(&files, &img_names(&format!("{stem}-thumb"))),
        subtitles: has_subtitles(&files, &stem),
        trailer: false,
    }
}

/// Un film qui contient déjà des sous-titres complets intégrés (MKV) dans toutes les langues
/// demandées n'a pas besoin de .srt : il compte comme « sous-titré ».
/// Film en français (ou sous-titres intégrés) : pas besoin de .srt, l'élément compte comme sous-titré.
/// Séries : la piste audio du 1er épisode vaut pour toute la série.
pub fn apply_embedded_subs(item: &mut MediaItem) {
    let langs = SUB_LANGS.read().unwrap().clone();
    let eff = effective_media(item);
    let Some(m) = &eff else { return };
    if langs.is_empty() {
        return;
    }
    match item.kind {
        Kind::Movie => {
            if !item.status.subtitles && langs.iter().all(|l| lang_covered(m, l)) {
                item.status.subtitles = true;
            }
        }
        Kind::Tv => {
            let audio_ok = SKIP_IF_AUDIO.load(std::sync::atomic::Ordering::Relaxed) && langs.iter().all(|l| m.audio.iter().any(|a| &a.lang == l));
            if audio_ok {
                for e in item.episodes.iter_mut() {
                    e.status.subtitles = true;
                }
                item.status.subtitles = !item.episodes.is_empty();
            }
        }
    }
}

pub fn refresh_status(item: &mut MediaItem, root: &Path) {
    with_dir_cache(|| refresh_status_inner(item, root))
}

fn refresh_status_inner(item: &mut MediaItem, root: &Path) {
    match item.kind {
        Kind::Movie => {
            let v = PathBuf::from(&item.path);
            item.status = movie_status(&v, is_alone(&v, root));
            apply_embedded_subs(item);
        }
        Kind::Tv => {
            for ep in item.episodes.iter_mut() {
                ep.status = episode_status(Path::new(&ep.path));
            }
            let sd = PathBuf::from(&item.path);
            let files = dir_files(&sd);
            let all = |f: fn(&Status) -> bool| !item.episodes.is_empty() && item.episodes.iter().all(|e| f(&e.status));
            item.status = Status {
                nfo: has(&files, &["tvshow.nfo".into()]) && all(|s| s.nfo),
                poster: has(&files, &img_names("poster")) || has(&files, &img_names("folder")),
                fanart: has(&files, &img_names("fanart")) || has(&files, &img_names("backdrop")),
                thumb: all(|s| s.thumb),
                subtitles: all(|s| s.subtitles),
                trailer: false,
            };
            item.status.trailer = crate::extra::item_trailer(item).is_some();
        }
    }
    if item.kind == Kind::Tv {
        apply_embedded_subs(item);
    }
}

/// Le titre deviné a changé (analyse des noms améliorée, dossier renommé à la main…) :
/// une identification AUTOMATIQUE est refaite ; une identification manuelle (confiance 1) est conservée.
fn update_guess(item: &mut MediaItem, title: String, year: Option<u32>) {
    if item.guess_title == title && item.guess_year == year {
        return;
    }
    item.guess_title = title;
    item.guess_year = year;
    if item.tmdb_id.is_some() && item.confidence < 0.999 {
        item.tmdb_id = None;
        item.tmdb_kind = None;
        item.confidence = 0.0;
        item.title = None;
        item.original_title = None;
        item.poster_path = None;
        item.backdrop_path = None;
        item.overview = None;
        item.collection_id = None;
        item.collection_name = None;
        item.collection_poster = None;
        item.collection_checked = false;
        item.last_error = None;
        for e in item.episodes.iter_mut() {
            e.title = None;
            e.overview = None;
            e.still_path = None;
        }
    }
}

/// Scanne une bibliothèque. `previous` permet de garder les identifications déjà faites.
pub fn scan_library(lib: &Library, previous: &HashMap<String, MediaItem>) -> Vec<MediaItem> {
    scan_library_with(lib, previous, None, &std::sync::Mutex::new(DirMemo::new())).unwrap_or_default()
}

/// Scan avec mémoire des dossiers : `old` = mémoire du scan précédent (None = scan complet).
/// Renvoie None si un dossier n'a pas pu être lu (NAS déconnecté…) : l'appelant garde alors l'existant.
pub fn scan_library_with(
    lib: &Library,
    previous: &HashMap<String, MediaItem>,
    old: Option<&DirMemo>,
    new: &std::sync::Mutex<DirMemo>,
) -> Option<Vec<MediaItem>> {
    let root = PathBuf::from(&lib.path);
    if !root.is_dir() {
        return None;
    }
    let t_walk = std::time::Instant::now();
    // le cache rempli par le parcours est vidé à la fin, quoi qu'il arrive (panique comprise)
    let _guard = CacheGuard(true);
    let videos = walk_videos(&root, old, new)?;
    if std::env::var("MM_TIMING").is_ok() {
        eprintln!("TIMING walk {} : {:.2} s", lib.path, t_walk.elapsed().as_secs_f32());
    }
    let mut out = Vec::new();
    match lib.kind {
        Kind::Movie => {
            // épisodes d'une série laissés parmi les films (« Série - Episode 02 », 3 ou plus dans le même dossier) :
            // ce ne sont pas des films, l'appli ne les identifie pas et ne les renomme pas
            let ep_key = |v: &Path| parse::loose_episode(v).map(|(n, _)| (dir_key(v.parent().unwrap_or(v)), n));
            let mut ep_groups: HashMap<(String, String), usize> = HashMap::new();
            for (v, _, _) in &videos {
                if let Some(k) = ep_key(v) {
                    *ep_groups.entry(k).or_default() += 1;
                }
            }
            let videos: Vec<Video> = videos.into_iter().filter(|(v, _, _)| ep_key(v).map(|k| ep_groups[&k] < 3).unwrap_or(true)).collect();
            for (v, size, mtime) in videos {
                let alone = is_alone(&v, &root);
                let key = v.to_string_lossy().to_lowercase();
                let mut item = match previous.get(&key) {
                    Some(p) => {
                        let mut it = p.clone();
                        let (t, y) = parse::guess_movie(&v, alone);
                        update_guess(&mut it, t, y);
                        if file_changed(p.size, p.file_mtime, size, mtime) {
                            // fichier remplacé (même nom) : traité comme un nouveau fichier
                            crate::diag::write("info", &format!("Fichier remplacé, qualité à réanalyser : {}", v.display()));
                            it.media = None;
                            it.subs_not_found_at = 0;
                        }
                        it
                    }
                    None => {
                        let (t, y) = parse::guess_movie(&v, alone);
                        MediaItem {
                            id: id_for(&v),
                            kind: Kind::Movie,
                            path: v.to_string_lossy().to_string(),
                            guess_title: t,
                            guess_year: y,
                            added_at: now_secs(),
                            ..Default::default()
                        }
                    }
                };
                item.library_id = lib.id.clone();
                item.size = size;
                if let Some(t) = mtime {
                    item.file_mtime = t;
                }
                item.status = movie_status(&v, alone);
                apply_embedded_subs(&mut item);
                out.push(item);
            }
        }
        Kind::Tv => {
            // clé = dossier de série (premier niveau sous la racine)
            let mut groups: BTreeMap<String, (PathBuf, Vec<Video>)> = BTreeMap::new();
            for (v, size, mtime) in videos {
                let rel = v.strip_prefix(&root).unwrap_or(&v);
                let series_dir = if rel.components().count() > 1 {
                    root.join(rel.components().next().unwrap())
                } else {
                    // épisode en vrac à la racine : dossier "virtuel" qui sera créé au renommage.
                    // Nom de série introuvable (« S01E01.mkv ») : nom du fichier, jamais la racine elle-même
                    // (sinon le renommage déplacerait toute la bibliothèque)
                    let show = parse::sanitize(&parse::show_from_filename(&v));
                    let show = if show.is_empty() { parse::sanitize(&stem_of(&v)) } else { show };
                    if show.is_empty() {
                        continue;
                    }
                    root.join(show)
                };
                let key = series_dir.to_string_lossy().to_lowercase();
                groups.entry(key).or_insert_with(|| (series_dir.clone(), vec![])).1.push((v, size, mtime));
            }
            for (key, (sd, files)) in groups {
                let prev = previous.get(&key);
                // un épisode déjà connu a été remplacé (même nom) : la qualité de la série est réanalysée
                let mut replaced = false;
                let mut episodes: Vec<Episode> = files
                    .into_iter()
                    .filter_map(|(v, size, mtime)| {
                        let num = parse::parse_episode_info(&v)?;
                        let (mut s, mut e, mut end) = (num.season, num.episode, num.end);
                        let file_number = num.implicit().then_some((s, e, end));
                        let same_file = prev.and_then(|p| p.episodes.iter().find(|x| x.path.eq_ignore_ascii_case(&v.to_string_lossy())));
                        // numérotation absolue déjà convertie en saison TMDB (génération des fiches) :
                        // gardée tant que le nom du fichier et l'identification de la série ne changent pas
                        if let Some(o) = same_file.filter(|o| file_number.is_some() && o.file_number == file_number && prev.is_some_and(|p| p.tmdb_id.is_some())) {
                            (s, e, end) = (o.season, o.episode, o.episode_end);
                        }
                        let changed = same_file.map(|o| file_changed(o.size, o.file_mtime, size, mtime)).unwrap_or(false);
                        if changed {
                            crate::diag::write("info", &format!("Fichier remplacé, qualité à réanalyser : {}", v.display()));
                            replaced = true;
                        }
                        // même fichier, sinon même épisode (fichier renommé hors de l'appli) : on garde titre, résumé et image
                        let old = same_file.or_else(|| prev.and_then(|p| p.episodes.iter().find(|x| x.season == s && x.episode == e)));
                        Some(Episode {
                            path: v.to_string_lossy().to_string(),
                            season: s,
                            episode: e,
                            episode_end: end,
                            title: old.and_then(|o| o.title.clone()),
                            overview: old.and_then(|o| o.overview.clone()),
                            still_path: old.and_then(|o| o.still_path.clone()),
                            size,
                            // date illisible : on garde l'ancienne si c'est le même fichier
                            file_mtime: mtime.or(same_file.map(|o| o.file_mtime)).unwrap_or(0),
                            status: episode_status(&v),
                            subs_not_found_at: if changed { 0 } else { old.map(|o| o.subs_not_found_at).unwrap_or(0) },
                            unavailable: old.map(|o| o.unavailable.clone()).unwrap_or_default(),
                            file_number,
                        })
                    })
                    .collect();
                if episodes.is_empty() {
                    continue;
                }
                episodes.sort_by_key(|e| (e.season, e.episode));
                let mut item = match prev {
                    Some(p) => {
                        let mut it = p.clone();
                        let name = sd.file_name().and_then(|s| s.to_str()).unwrap_or("");
                        let (t, y) = parse::clean_title(name);
                        update_guess(&mut it, if t.is_empty() { name.to_string() } else { t }, y);
                        if replaced {
                            it.media = None;
                        }
                        it
                    }
                    None => {
                        let name = sd.file_name().and_then(|s| s.to_str()).unwrap_or("");
                        let (t, y) = parse::clean_title(name);
                        MediaItem {
                            id: id_for(&sd),
                            kind: Kind::Tv,
                            path: sd.to_string_lossy().to_string(),
                            guess_title: if t.is_empty() { name.to_string() } else { t },
                            guess_year: y,
                            added_at: now_secs(),
                            ..Default::default()
                        }
                    }
                };
                item.library_id = lib.id.clone();
                item.size = episodes.iter().map(|e| e.size).sum();
                item.episodes = episodes;
                if item.tmdb_id.is_none() {
                    // série à (ré)identifier : les titres d'épisodes de l'ancienne identification ne valent plus
                    for e in item.episodes.iter_mut() {
                        e.title = None;
                        e.overview = None;
                        e.still_path = None;
                        // conversion de numérotation absolue propre à l'ancienne série : numéros du fichier
                        if let Some((fs, fe, fend)) = e.file_number {
                            (e.season, e.episode, e.episode_end) = (fs, fe, fend);
                        }
                    }
                    item.episodes.sort_by_key(|e| (e.season, e.episode));
                }
                refresh_status(&mut item, &root);
                out.push(item);
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod real {
    /// Lecture seule : `MM_DATA=...data.json cargo test real_scan_timing -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_scan_timing() {
        let data: crate::state::Data = serde_json::from_str(&std::fs::read_to_string(std::env::var("MM_DATA").unwrap()).unwrap()).unwrap();
        let prev: std::collections::HashMap<String, crate::models::MediaItem> =
            data.items.iter().map(|i| (i.path.to_lowercase(), i.clone())).collect();
        for lib in &data.libraries {
            let memo = std::sync::Mutex::new(super::DirMemo::new());
            let t = std::time::Instant::now();
            let items = super::scan_library_with(lib, &prev, None, &memo).unwrap();
            let full = t.elapsed().as_secs_f32();
            let memo = memo.into_inner().unwrap();
            let t = std::time::Instant::now();
            let items2 = super::scan_library_with(lib, &prev, Some(&memo), &std::sync::Mutex::new(super::DirMemo::new())).unwrap();
            let fast = t.elapsed().as_secs_f32();
            assert_eq!(items.len(), items2.len());
            eprintln!("SCAN {} : {} éléments | complet (parallèle) {:.1} s | rapide (mémoire) {:.1} s", lib.path, items.len(), full, fast);
        }
    }
}

#[cfg(test)]
mod subs_tests {
    use super::*;
    use crate::media::{AudioTrack, MediaInfo};

    #[test]
    fn french_audio_needs_no_french_subtitles() {
        set_sub_langs("fr");
        set_sub_langs_options(true);
        let vf = MediaInfo { audio: vec![AudioTrack { lang: "fr".into(), ..Default::default() }], ..Default::default() };
        let vo = MediaInfo { audio: vec![AudioTrack { lang: "en".into(), ..Default::default() }], ..Default::default() };
        let mut film = MediaItem { kind: Kind::Movie, media: Some(vf.clone()), ..Default::default() };
        apply_embedded_subs(&mut film);
        assert!(film.status.subtitles, "film en VF : pas besoin de sous-titres FR");
        let mut film_vo = MediaItem { kind: Kind::Movie, media: Some(vo), ..Default::default() };
        apply_embedded_subs(&mut film_vo);
        assert!(!film_vo.status.subtitles, "film en VO : sous-titres FR nécessaires");
        let mut serie = MediaItem { kind: Kind::Tv, media: Some(vf), episodes: vec![Default::default(), Default::default()], ..Default::default() };
        apply_embedded_subs(&mut serie);
        assert!(serie.status.subtitles && serie.episodes.iter().all(|e| e.status.subtitles));
        // fichier sans langue audio (« und ») : « Audio en français » indiqué à la main
        let und = MediaInfo { audio: vec![AudioTrack { lang: String::new(), ..Default::default() }], ..Default::default() };
        let mut sans = MediaItem { kind: Kind::Tv, media: Some(und), episodes: vec![Default::default()], ..Default::default() };
        apply_embedded_subs(&mut sans);
        assert!(!sans.status.subtitles, "langue inconnue : sous-titres nécessaires");
        sans.audio_override = Some("fr".into());
        apply_embedded_subs(&mut sans);
        assert!(sans.status.subtitles, "audio indiqué en français : pas besoin de sous-titres");
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    #[test]
    fn suffix_after_stem_never_panics() {
        assert_eq!(after_stem("Film.fr.srt", "Film"), ".fr.srt");
        assert_eq!(after_stem("FILM.fr.srt", "Film"), ".fr.srt");
        assert_eq!(after_stem("Amélie-poster.jpg", "AMÉLIE"), "-poster.jpg");
        // signe Kelvin (3 octets) dont la minuscule « k » n'en fait qu'un
        assert_eq!(after_stem("kelvin.fr.srt", "\u{212A}elvin"), ".fr.srt");
        let files = vec!["kelvin.mkv".to_string(), "kelvin.fr.srt".to_string()];
        assert!(has_sub_lang(&files, "\u{212A}elvin", "fr", true) || !belongs_to("kelvin.fr.srt", "\u{212A}elvin", &files));
    }

    #[test]
    fn loose_episode_without_show_name_never_targets_library_root() {
        let root = std::env::temp_dir().join(format!("mm-loose-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("S01E01.mkv"), b"x").unwrap();
        let lib = Library { id: "t".into(), path: root.to_string_lossy().into(), kind: Kind::Tv, inbox: None };
        let items = scan_library(&lib, &HashMap::new());
        assert_eq!(items.len(), 1);
        assert!(!same_path(Path::new(&items[0].path), &root), "{}", items[0].path);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn replaced_file_is_detected() {
        // même taille, même date : inchangé
        assert!(!file_changed(100, 5, 100, Some(5)));
        // autre taille ou autre date : remplacé
        assert!(file_changed(100, 5, 200, Some(5)));
        assert!(file_changed(100, 5, 100, Some(6)));
        // ancienne bibliothèque (date inconnue) : seule la taille compte
        assert!(!file_changed(100, 0, 100, Some(6)));
        assert!(file_changed(100, 0, 200, Some(6)));
        // date illisible : seule la taille compte
        assert!(!file_changed(100, 5, 100, None));
        assert!(file_changed(100, 5, 101, None));
    }

    #[test]
    fn quick_scan_sees_file_replaced_under_same_name() {
        let root = std::env::temp_dir().join(format!("mm-replaced-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let film_dir = root.join("films").join("Film (2020)");
        let ep_dir = root.join("series").join("Mr. Robot (2015)").join("Season 1");
        std::fs::create_dir_all(&film_dir).unwrap();
        std::fs::create_dir_all(&ep_dir).unwrap();
        let film = film_dir.join("Film (2020).mkv");
        let ep1 = ep_dir.join("Mr. Robot - S01E01.mkv");
        let ep2 = ep_dir.join("Mr. Robot - S01E02.mkv");
        std::fs::write(&film, b"old").unwrap();
        std::fs::write(&ep1, b"old").unwrap();
        std::fs::write(&ep2, b"old").unwrap();
        let movies = Library { id: "m".into(), path: root.join("films").to_string_lossy().into(), kind: Kind::Movie, inbox: None };
        let shows = Library { id: "s".into(), path: root.join("series").to_string_lossy().into(), kind: Kind::Tv, inbox: None };
        let scan = |lib: &Library, prev: &HashMap<String, MediaItem>, old: Option<&DirMemo>| {
            let memo = std::sync::Mutex::new(DirMemo::new());
            let items = scan_library_with(lib, prev, old, &memo).unwrap();
            (items, memo.into_inner().unwrap())
        };
        let analysed = |mut items: Vec<MediaItem>| {
            for i in items.iter_mut() {
                i.media = Some(crate::media::MediaInfo { size: i.size, ..Default::default() });
            }
            items.into_iter().map(|i| (i.path.to_lowercase(), i)).collect::<HashMap<_, _>>()
        };
        // scan complet : mémoire des dossiers + qualité analysée
        let (m1, memo_m) = scan(&movies, &HashMap::new(), None);
        let (s1, memo_s) = scan(&shows, &HashMap::new(), None);
        assert!(m1[0].file_mtime > 0 && s1[0].episodes.iter().all(|e| e.file_mtime > 0));
        let (prev_m, prev_s) = (analysed(m1), analysed(s1));
        // scan rapide sans changement : rien n'est invalidé
        let (m2, _) = scan(&movies, &prev_m, Some(&memo_m));
        let (s2, _) = scan(&shows, &prev_s, Some(&memo_s));
        assert!(m2[0].media.is_some() && s2[0].media.is_some());
        // le film et un épisode sont remplacés par un autre fichier du même nom
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::write(&film, b"better copy").unwrap();
        std::fs::write(&ep2, b"new").unwrap(); // même taille : seule la date change
        let (m3, _) = scan(&movies, &prev_m, Some(&memo_m));
        let (s3, _) = scan(&shows, &prev_s, Some(&memo_s));
        assert_eq!(m3[0].size, 11, "taille relue malgré la mémoire du dossier");
        assert!(m3[0].media.is_none(), "qualité du film à réanalyser");
        assert!(s3[0].media.is_none(), "qualité de la série à réanalyser");
        let e2 = s3[0].episodes.iter().find(|e| e.episode == 2).unwrap();
        let old_e2 = prev_s.values().next().unwrap().episodes.iter().find(|e| e.episode == 2).unwrap();
        assert_ne!(e2.file_mtime, old_e2.file_mtime);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn subtitles_named_with_full_language_follow_the_video() {
        let files: Vec<String> =
            ["Film.mkv", "Film.english.srt", "Film.portuguese.forced.srt", "Film.Romulus.srt", "Film.fr.srt"].iter().map(|s| s.to_string()).collect();
        assert!(belongs_to("Film.english.srt", "Film", &files));
        assert!(belongs_to("Film.portuguese.forced.srt", "Film", &files));
        assert!(belongs_to("Film.fr.srt", "Film", &files));
        assert!(!belongs_to("Film.Romulus.srt", "Film", &files), "mot inconnu de plus de 6 lettres : autre film");
    }

    #[test]
    fn trailer_park_boys_episodes_are_scanned() {
        let root = std::env::temp_dir().join(format!("mm-tpb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let s1 = root.join("Trailer Park Boys").join("Season 1");
        std::fs::create_dir_all(&s1).unwrap();
        std::fs::write(s1.join("Trailer.Park.Boys.S01E01.avi"), b"x").unwrap();
        std::fs::write(s1.join("Trailer.Park.Boys.S01E02.avi"), b"x").unwrap();
        std::fs::write(s1.join("Trailer.Park.Boys.S01E02.sample.avi"), b"x").unwrap();
        let lib = Library { id: "t".into(), path: root.to_string_lossy().into(), kind: Kind::Tv, inbox: None };
        let items = scan_library(&lib, &HashMap::new());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].episodes.len(), 2, "{:?}", items[0].episodes.iter().map(|e| &e.path).collect::<Vec<_>>());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dir_cache_is_cleared_after_panic() {
        let r = std::panic::catch_unwind(|| with_dir_cache(|| panic!("boom")));
        assert!(r.is_err());
        assert!(DIR_CACHE.with(|c| c.borrow().is_none()), "cache vidé malgré la panique");
    }
}

#[cfg(test)]
mod trailer_tests {
    use super::belongs_to;

    #[test]
    fn trailer_follows_its_movie() {
        let files: Vec<String> = ["Film (2010).mkv", "Film (2010)-trailer.mp4", "Film (2010).nfo", "Film 2 (2012).mkv"].iter().map(|s| s.to_string()).collect();
        assert!(belongs_to("Film (2010)-trailer.mp4", "Film (2010)", &files));
        assert!(belongs_to("Film (2010).nfo", "Film (2010)", &files));
        assert!(!belongs_to("Film 2 (2012).mkv", "Film (2010)", &files));
    }
}

#[cfg(test)]
mod partial_copy_tests {
    use crate::models::{Kind, Library};
    use std::collections::HashMap;

    /// Une copie en cours (« .mm-part », fichier ou dossier entier) n'est ni un film, ni un doublon,
    /// ni un fichier compagnon.
    #[test]
    fn mm_part_is_never_listed() {
        let root = std::env::temp_dir().join(format!("mm-scan-part-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Drame").join("Quasimodo (1939)")).unwrap();
        std::fs::create_dir_all(root.join("Drame").join("Autre (2001).mm-part")).unwrap();
        std::fs::write(root.join("Drame").join("Quasimodo (1939)").join("Quasimodo (1939).mkv"), vec![0u8; 10]).unwrap();
        // même film en cours de copie à côté (tronqué) : jamais vu comme un doublon
        std::fs::write(root.join("Drame").join("Quasimodo (1939)").join("Quasimodo (1939).mkv.mm-part"), vec![0u8; 3]).unwrap();
        std::fs::write(root.join("Drame").join("Autre (2001).mm-part").join("Autre (2001).mkv"), vec![0u8; 10]).unwrap();
        let lib = Library { id: "l".into(), path: root.to_string_lossy().into(), kind: Kind::Movie, inbox: None };
        let items = super::scan_library(&lib, &HashMap::new());
        let paths: Vec<&str> = items.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(items.len(), 1, "{paths:?}");
        assert!(paths[0].ends_with("Quasimodo (1939).mkv"));
        assert!(crate::duplicates::find(&items).is_empty());
        let files = super::dir_files(&root.join("Drame").join("Quasimodo (1939)"));
        assert_eq!(files, vec!["Quasimodo (1939).mkv".to_string()]);
        assert!(crate::rename::sidecars(&root.join("Drame").join("Quasimodo (1939)"), "Quasimodo (1939)").iter().all(|f| !f.ends_with(".mm-part")));
        let _ = std::fs::remove_dir_all(&root);
    }
}
