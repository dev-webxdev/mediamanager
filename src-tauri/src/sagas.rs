//! Détection des sagas (collections TMDB) mal rangées et plan de déplacement.
use crate::models::{Kind, MediaItem};
use crate::parse::{is_video, normalize, sanitize};
use crate::rename::{check_conflicts, rel, sidecars, Change, Op, Plan};
use crate::scanner::{dir_files, is_alone, same_path, stem_of};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SagaMember {
    pub item_id: String,
    pub title: String,
    pub year: Option<u32>,
    pub poster_path: Option<String>,
    pub path: String,
    /// dossier relatif à la bibliothèque ("." = racine)
    pub folder: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SagaTarget {
    pub path: String,
    pub label: String,
    pub is_new: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Saga {
    pub id: u64,
    pub library_id: String,
    pub name: String,
    pub poster_path: Option<String>,
    /// "ok" (rangée), "mixed" (même dossier que d'autres films), "scattered" (plusieurs dossiers)
    pub status: String,
    pub members: Vec<SagaMember>,
    pub targets: Vec<SagaTarget>,
    pub suggested: String,
}

/// Fichiers « génériques » d'un film seul dans son dossier, renommés au nom de la vidéo lors d'un déplacement.
const GENERIC: &[(&str, &str)] = &[
    ("poster", "-poster"),
    ("folder", "-poster"),
    ("cover", "-poster"),
    ("fanart", "-fanart"),
    ("backdrop", "-fanart"),
    ("landscape", "-landscape"),
    ("thumb", "-landscape"),
    ("clearlogo", "-clearlogo"),
    ("logo", "-clearlogo"),
    ("banner", "-banner"),
    ("clearart", "-clearart"),
    ("disc", "-disc"),
    ("movie", ""), // movie.nfo -> Film.nfo
];

/// "Gladiator - Saga" -> "Gladiator"
pub fn folder_name(collection: &str) -> String {
    let mut n = collection.trim().to_string();
    let lower = |s: &str| s.to_lowercase();
    for suf in [" - saga", " – saga", " : la saga", " - la saga", " (saga)", " - collection", " – collection", " (collection)", " collection", " saga"] {
        if lower(&n).ends_with(suf) && n.is_char_boundary(n.len() - suf.len()) {
            n.truncate(n.len() - suf.len());
        }
    }
    for pre in ["la saga ", "saga ", "collection "] {
        if lower(&n).starts_with(pre) && n.is_char_boundary(pre.len()) {
            n = n[pre.len()..].to_string();
        }
    }
    sanitize(n.trim())
}

pub(crate) fn videos_in(dir: &Path) -> Vec<String> {
    dir_files(dir).into_iter().filter(|f| is_video(Path::new(f))).map(|f| f.to_lowercase()).collect()
}

fn file_name_lc(p: &Path) -> String {
    p.file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Ancêtre commun le plus profond (au moins la racine).
fn common_ancestor(paths: &[PathBuf], root: &Path) -> PathBuf {
    let mut acc: Option<PathBuf> = None;
    for p in paths {
        acc = Some(match acc {
            None => p.clone(),
            Some(a) => {
                let mut out = PathBuf::new();
                for (x, y) in a.components().zip(p.components()) {
                    if x.as_os_str().to_string_lossy().to_lowercase() != y.as_os_str().to_string_lossy().to_lowercase() {
                        break;
                    }
                    out.push(x.as_os_str());
                }
                out
            }
        });
    }
    let a = acc.unwrap_or_else(|| root.to_path_buf());
    if a.starts_with(root) || same_path(&a, root) {
        a
    } else {
        root.to_path_buf()
    }
}

pub fn detect(items: &[MediaItem], roots: &BTreeMap<String, PathBuf>) -> Vec<Saga> {
    let mut groups: BTreeMap<(String, u64), Vec<&MediaItem>> = BTreeMap::new();
    for it in items.iter().filter(|i| i.kind == Kind::Movie && i.tmdb_id.is_some()) {
        // film d'une bibliothèque imbriquée vu depuis celle qui l'englobe : rangé seulement par la sienne
        if roots.get(&it.library_id).is_some_and(|r| crate::scanner::in_nested_library(Path::new(&it.path), r)) {
            continue;
        }
        if let Some(cid) = it.collection_id {
            groups.entry((it.library_id.clone(), cid)).or_default().push(it);
        }
    }
    // sagas de chaque dossier : un dossier qui contient deux sagas n'est dédié à aucune
    // (table indexée par dossier : évite de reparcourir toute la bibliothèque pour chaque saga)
    let dkey = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    let mut sagas_in_dir: std::collections::HashMap<String, std::collections::HashSet<u64>> = Default::default();
    for it in items.iter().filter(|i| i.kind == Kind::Movie) {
        if let (Some(c), Some(d)) = (it.collection_id, Path::new(&it.path).parent()) {
            sagas_in_dir.entry(dkey(d)).or_default().insert(c);
        }
    }
    let mut out = vec![];
    for ((lib, cid), mut members) in groups {
        if members.len() < 2 {
            continue;
        }
        let Some(root) = roots.get(&lib) else { continue };
        members.sort_by_key(|m| (m.year.unwrap_or(9999), m.title.clone()));
        let member_files: Vec<String> = members.iter().map(|m| file_name_lc(Path::new(&m.path))).collect();
        let mut folders: Vec<PathBuf> = vec![];
        for m in &members {
            let d = Path::new(&m.path).parent().unwrap_or(root).to_path_buf();
            if !folders.iter().any(|f| same_path(f, &d)) {
                folders.push(d);
            }
        }
        let name = members.iter().find_map(|m| m.collection_name.clone()).unwrap_or_else(|| format!("Saga {cid}"));
        // "Le Transporteur - Saga" -> "transporteur" : sert à reconnaître les films apparentés (reboots, spin-offs)
        let key = normalize(&folder_name(&name));
        let related = |file: &str| !key.is_empty() && normalize(Path::new(file).file_stem().map(|s| s.to_string_lossy()).as_deref().unwrap_or("")).contains(&key);
        // un dossier est « dédié » s'il porte le nom de la saga, ou s'il ne contient que des films de la saga
        // ou apparentés (ex : « Jeepers Creepers Reborn », absent de la saga TMDB mais rangé avec)
        let dedicated = |d: &Path| {
            if same_path(d, root) {
                return false;
            }
            // le dossier porte le nom de cette saga : elle en est « propriétaire », même si une autre
            // saga y est mélangée (c'est l'autre qui devra sortir)
            let dir_name = d.file_name().map(|n| normalize(&n.to_string_lossy())).unwrap_or_default();
            let (dir_key, _) = crate::parse::clean_title(&dir_name);
            if !key.is_empty() && (dir_name == key || normalize(&dir_key) == key) {
                return true;
            }
            // un film d'une autre saga dans le même dossier (ex : Spider-Man de Sam Raimi et ceux du MCU)
            if sagas_in_dir.get(&dkey(d)).map(|cs| cs.iter().any(|c| *c != cid)).unwrap_or(false) {
                return false;
            }
            videos_in(d).iter().all(|v| member_files.contains(v) || related(v))
        };
        let count_in = |d: &Path| members.iter().filter(|m| same_path(Path::new(&m.path).parent().unwrap_or(root), d)).count();

        let status = if folders.len() == 1 {
            if dedicated(&folders[0]) { "ok" } else { "mixed" }
        } else {
            "scattered"
        };

        // dossier « conteneur » de chaque film (le parent si le film est seul dans son propre dossier)
        let containers: Vec<PathBuf> = members
            .iter()
            .map(|m| {
                let v = Path::new(&m.path);
                let d = v.parent().unwrap_or(root).to_path_buf();
                if is_alone(v, root) && folders.len() > 1 {
                    d.parent().map(|p| p.to_path_buf()).unwrap_or(d)
                } else {
                    d
                }
            })
            .collect();
        // saga mélangée dans le dossier d'une autre saga (ex : Action\Spider-man) : son dossier va à côté
        // (Action\Spider-Man (MCU)) ; mélangée dans un dossier de genre (ex : Action) : dossier dedans
        let new_dir = match (status, folders.first()) {
            ("mixed", Some(f)) if f.parent().map(|p| !same_path(p, root)).unwrap_or(false) && !same_path(f, root) => {
                f.parent().unwrap_or(root).join(folder_name(&name))
            }
            _ => common_ancestor(&containers, root).join(folder_name(&name)),
        };

        let mut targets: Vec<SagaTarget> = vec![];
        // dossiers existants dédiés à la saga, du plus rempli au moins rempli
        let mut existing: Vec<&PathBuf> = folders.iter().filter(|f| dedicated(f)).collect();
        existing.sort_by_key(|f| std::cmp::Reverse(count_in(f)));
        for f in &existing {
            targets.push(SagaTarget {
                path: f.to_string_lossy().into(),
                label: tr!("{} ({} film(s) déjà dedans)", "{} ({} movie(s) already inside)", rel(f, root), count_in(f)),
                is_new: false,
            });
        }
        // films dans des genres différents : le dossier commun serait créé à la racine, au-dessus des
        // dossiers de genre (ex : un vieux dossier vide) → pas proposé quand un dossier de saga existe déjà
        let above_genres = new_dir.parent().map(|p| same_path(p, root)).unwrap_or(false) && !existing.is_empty();
        if !above_genres && !folders.iter().any(|f| same_path(f, &new_dir)) {
            targets.push(SagaTarget {
                path: new_dir.to_string_lossy().into(),
                label: format!("{}{}", rel(&new_dir, root), if new_dir.is_dir() { tr!(" (dossier existant)", " (existing folder)") } else { tr!(" (nouveau dossier)", " (new folder)") }),
                is_new: !new_dir.is_dir(),
            });
        }
        // le plus rempli des dossiers dédiés, sinon le nouveau dossier de saga
        let suggested = existing
            .first()
            .filter(|f| count_in(f) >= 2 || above_genres)
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| new_dir.to_string_lossy().to_string());

        out.push(Saga {
            id: cid,
            library_id: lib,
            poster_path: members.iter().find_map(|m| m.collection_poster.clone()),
            name,
            status: status.into(),
            members: members
                .iter()
                .map(|m| SagaMember {
                    item_id: m.id.clone(),
                    title: m.title.clone().unwrap_or_else(|| m.guess_title.clone()),
                    year: m.year,
                    poster_path: m.poster_path.clone(),
                    path: m.path.clone(),
                    folder: {
                        let d = Path::new(&m.path).parent().unwrap_or(root);
                        if same_path(d, root) { ".".into() } else { rel(d, root) }
                    },
                })
                .collect(),
            targets,
            suggested,
        });
    }
    // à ranger d'abord
    out.sort_by_key(|s| (s.status == "ok", s.name.to_lowercase()));
    out
}

/// Renomme les fichiers génériques (poster.jpg…) d'un film seul dans son dossier en fichiers à son nom.
pub(crate) fn generic_moves(dir: &Path, stem: &str, dest_dir: &Path, ops: &mut Vec<Op>) {
    let files = dir_files(dir);
    // poster.jpg ET folder.jpg donneraient tous deux « Film-poster.jpg » : le premier gagne,
    // l'autre reste en place (sinon le plan entier serait bloqué par un conflit de noms)
    let mut taken: Vec<String> = vec![];
    for f in &files {
        let p = Path::new(f);
        let base = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let Some((_, suffix)) = GENERIC.iter().find(|(g, _)| *g == base) else { continue };
        if base == "movie" && ext != "nfo" {
            continue;
        }
        if base != "movie" && !["jpg", "jpeg", "png", "webp"].contains(&ext.as_str()) {
            continue;
        }
        let new_name = format!("{stem}{suffix}.{ext}");
        // déjà présent sous le nom du film : on garde celui-là
        if files.iter().any(|x| x.eq_ignore_ascii_case(&new_name)) || taken.contains(&new_name.to_lowercase()) {
            continue;
        }
        taken.push(new_name.to_lowercase());
        ops.push(Op::Move { from: dir.join(f).to_string_lossy().into(), to: dest_dir.join(&new_name).to_string_lossy().into() });
    }
}

/// Le dossier cible va contenir plusieurs films : ses fichiers génériques (poster.jpg…) sont renommés
/// au nom du film qui y était seul (`members` : chemins des vidéos qui peuvent s'y trouver).
pub(crate) fn shared_target_moves<'a>(target: &Path, members: impl IntoIterator<Item = &'a str>, ops: &mut Vec<Op>) {
    if !target.is_dir() {
        return;
    }
    let vids = videos_in(target);
    if vids.len() != 1 {
        return;
    }
    if let Some(m) = members.into_iter().find(|m| file_name_lc(Path::new(m)) == vids[0]) {
        let stem = stem_of(Path::new(m));
        generic_moves(target, &stem, target, ops);
    }
}

pub fn plan(saga: &Saga, root: &Path, target: &Path) -> Option<Plan> {
    let mut ops = vec![];
    let mut changes = vec![];
    let mut cleanup: Vec<PathBuf> = vec![];
    for m in &saga.members {
        let video = PathBuf::from(&m.path);
        let dir = video.parent()?.to_path_buf();
        let stem = stem_of(&video);
        let alone = is_alone(&video, root);
        if same_path(&dir, target) {
            continue;
        }
        if alone {
            generic_moves(&dir, &stem, target, &mut ops);
        }
        for f in sidecars(&dir, &stem) {
            ops.push(Op::Move { from: dir.join(&f).to_string_lossy().into(), to: target.join(&f).to_string_lossy().into() });
        }
        changes.push(Change { from: rel(&video, root), to: rel(&target.join(video.file_name()?), root) });
        if alone && !cleanup.iter().any(|c| same_path(c, &dir)) {
            cleanup.push(dir);
        }
    }
    if changes.is_empty() {
        return None;
    }
    shared_target_moves(target, saga.members.iter().map(|m| m.path.as_str()), &mut ops);
    cleanup.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in cleanup {
        ops.push(Op::RemoveDirIfEmpty { path: d.to_string_lossy().into() });
    }
    let mut plan = Plan {
        item_id: format!("saga-{}", saga.id),
        title: format!("{} → {}", saga.name, rel(target, root)),
        kind: Kind::Movie,
        changes,
        ops,
        conflict: None,
        new_item_path: None,
        warnings: vec![],
    };
    check_conflicts(&mut plan);
    Some(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Library;
    use crate::scanner::scan_library;
    use std::collections::HashMap;
    use std::fs;

    #[test]
    fn names() {
        assert_eq!(folder_name("Gladiator - Saga"), "Gladiator");
        assert_eq!(folder_name("Harry Potter - Collection"), "Harry Potter");
        assert_eq!(folder_name("Saga Fast & Furious"), "Fast & Furious");
        assert_eq!(folder_name("Mission: Impossible - Saga"), "Mission - Impossible");
        assert_eq!(folder_name("Jumanji (Saga)"), "Jumanji");
    }

    #[test]
    fn two_generic_posters_do_not_collide() {
        let dir = std::env::temp_dir().join(format!("mm-saga-gen-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for f in ["Film (2000).mkv", "poster.jpg", "folder.jpg", "fanart.jpg"] {
            fs::write(dir.join(f), b"x").unwrap();
        }
        let mut ops = vec![];
        generic_moves(&dir, "Film (2000)", &dir.join("dest"), &mut ops);
        let mut plan = Plan { item_id: "s".into(), title: "s".into(), kind: Kind::Movie, changes: vec![], ops, conflict: None, new_item_path: None, warnings: vec![] };
        assert_eq!(plan.ops.len(), 2, "{:?}", plan.ops);
        check_conflicts(&mut plan);
        assert!(plan.conflict.is_none(), "{:?}", plan.conflict);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_sagas_in_one_folder_are_mixed() {
        let root = std::env::temp_dir().join(format!("mm-saga-spider-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Action/Spider-man")).unwrap();
        for f in ["Spider-Man (2002).mkv", "Spider-Man 2 (2004).mkv", "Spider-Man - Homecoming (2017).mkv", "Spider-Man - No Way Home (2021).mkv"] {
            fs::write(root.join("Action/Spider-man").join(f), b"x").unwrap();
        }
        let lib = Library { id: "l".into(), path: root.to_string_lossy().into(), kind: Kind::Movie };
        let mut items = scan_library(&lib, &HashMap::new());
        for it in items.iter_mut() {
            it.tmdb_id = Some(1);
            it.title = Some(it.guess_title.clone());
            it.year = it.guess_year;
            let mcu = it.year.unwrap_or(0) > 2010;
            it.collection_id = Some(if mcu { 531241 } else { 556 });
            it.collection_name = Some(if mcu { "Spider-Man (MCU) - Saga" } else { "Spider-Man - Saga" }.into());
        }
        let roots: BTreeMap<String, PathBuf> = [("l".to_string(), root.clone())].into();
        let sagas = detect(&items, &roots);
        assert_eq!(sagas.len(), 2);
        // la trilogie porte le nom du dossier : elle le garde ; le MCU est signalé et va à côté
        let raimi = sagas.iter().find(|s| s.id == 556).unwrap();
        let mcu = sagas.iter().find(|s| s.id == 531241).unwrap();
        assert_eq!(raimi.status, "ok");
        assert_eq!(mcu.status, "mixed");
        assert!(same_path(Path::new(&mcu.suggested), &root.join("Action").join("Spider-Man (MCU)")), "{}", mcu.suggested);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn no_root_folder_above_genres() {
        // Nemo dans Famille, Dory dans Aventure, vieux dossier vide « Le Monde de Nemo » à la racine
        let root = std::env::temp_dir().join(format!("mm-saga-nemo-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Famille/Le Monde de Nemo")).unwrap();
        fs::create_dir_all(root.join("Aventure/Le Monde de Nemo")).unwrap();
        fs::create_dir_all(root.join("Le Monde de Nemo")).unwrap();
        fs::write(root.join("Famille/Le Monde de Nemo/Le Monde de Nemo (2003).mkv"), b"x").unwrap();
        fs::write(root.join("Aventure/Le Monde de Nemo/Le Monde de Dory (2016).mkv"), b"x").unwrap();
        let lib = Library { id: "l".into(), path: root.to_string_lossy().into(), kind: Kind::Movie };
        let mut items = scan_library(&lib, &HashMap::new());
        for it in items.iter_mut() {
            it.tmdb_id = Some(1);
            it.title = Some(it.guess_title.clone());
            it.year = it.guess_year;
            it.collection_id = Some(9);
            it.collection_name = Some("Le Monde de Nemo - Saga".into());
        }
        let roots: BTreeMap<String, PathBuf> = [("l".to_string(), root.clone())].into();
        let sagas = detect(&items, &roots);
        assert_eq!(sagas.len(), 1);
        let s = &sagas[0];
        assert_eq!(s.targets.len(), 2, "seulement les deux dossiers de saga existants : {:?}", s.targets);
        assert!(s.targets.iter().all(|t| !same_path(Path::new(&t.path), &root.join("Le Monde de Nemo"))));
        assert!(s.targets.iter().any(|t| t.path == s.suggested), "la suggestion fait partie des choix");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn detect_and_move() {
        let root = std::env::temp_dir().join(format!("mm-saga-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // Gladiator 1 seul dans son dossier (avec poster.jpg), Gladiator 2 en vrac dans Action avec un autre film
        fs::create_dir_all(root.join("Action/Gladiator (2000)")).unwrap();
        fs::write(root.join("Action/Gladiator (2000)/Gladiator (2000).mkv"), b"x").unwrap();
        fs::write(root.join("Action/Gladiator (2000)/poster.jpg"), b"x").unwrap();
        fs::write(root.join("Action/Gladiator (2000)/Gladiator (2000).fr.srt"), b"x").unwrap();
        fs::write(root.join("Action/Gladiator II (2024).mkv"), b"x").unwrap();
        fs::write(root.join("Action/Gladiator II (2024)-poster.jpg"), b"x").unwrap();
        fs::write(root.join("Action/Heat (1995).mkv"), b"x").unwrap();
        // saga déjà bien rangée
        fs::create_dir_all(root.join("Dune")).unwrap();
        fs::write(root.join("Dune/Dune (2021).mkv"), b"x").unwrap();
        fs::write(root.join("Dune/Dune Deuxième partie (2024).mkv"), b"x").unwrap();
        // saga rangée avec un reboot absent de la collection TMDB
        fs::create_dir_all(root.join("Horreur/Jeepers creepers")).unwrap();
        fs::write(root.join("Horreur/Jeepers creepers/Jeepers Creepers (2001).mkv"), b"x").unwrap();
        fs::write(root.join("Horreur/Jeepers creepers/Jeepers Creepers 2 (2003).mkv"), b"x").unwrap();
        fs::write(root.join("Horreur/Jeepers creepers/Jeepers Creepers Reborn (2022).mkv"), b"x").unwrap();
        // dossier au nom de la saga contenant un film sans rapport dans le titre
        fs::create_dir_all(root.join("Action/Le Transporteur")).unwrap();
        fs::write(root.join("Action/Le Transporteur/Le Transporteur (2002).mkv"), b"x").unwrap();
        fs::write(root.join("Action/Le Transporteur/Le Transporteur 2 (2005).mkv"), b"x").unwrap();
        fs::write(root.join("Action/Le Transporteur/Bonus (2010).mkv"), b"x").unwrap();

        let lib = Library { id: "l".into(), path: root.to_string_lossy().into(), kind: Kind::Movie };
        let mut items = scan_library(&lib, &HashMap::new());
        for it in items.iter_mut() {
            it.tmdb_id = Some(1);
            it.title = Some(it.guess_title.clone());
            it.year = it.guess_year;
            let t = it.guess_title.as_str();
            let (cid, name) = if t.starts_with("Gladiator") {
                (Some(1), "Gladiator - Saga")
            } else if t.starts_with("Dune") {
                (Some(2), "Dune - Saga")
            } else if t.starts_with("Jeepers") && !t.contains("Reborn") {
                (Some(3), "Jeepers Creepers - Saga")
            } else if t.starts_with("Le Transporteur") {
                (Some(4), "Le Transporteur - Saga")
            } else {
                (None, "")
            };
            it.collection_id = cid;
            it.collection_name = cid.map(|_| name.to_string());
        }
        let roots: BTreeMap<String, PathBuf> = [("l".to_string(), root.clone())].into();
        let sagas = detect(&items, &roots);
        assert_eq!(sagas.len(), 4);
        let glad = sagas.iter().find(|s| s.id == 1).unwrap();
        let dune = sagas.iter().find(|s| s.id == 2).unwrap();
        assert_eq!(glad.status, "scattered");
        assert_eq!(dune.status, "ok");
        assert_eq!(sagas.iter().find(|s| s.id == 3).unwrap().status, "ok", "reboot apparenté rangé avec la saga");
        assert_eq!(sagas.iter().find(|s| s.id == 4).unwrap().status, "ok", "dossier au nom de la saga");
        // suggestion : un nouveau dossier de saga "Action/Gladiator" ; le dossier du 1er film reste proposé
        assert!(glad.suggested.ends_with("Gladiator"), "{}", glad.suggested);
        assert!(glad.targets.iter().any(|t| t.path.ends_with("Gladiator") && t.is_new), "{:?}", glad.targets);
        assert!(glad.targets.iter().any(|t| t.path.ends_with("Gladiator (2000)")), "{:?}", glad.targets);

        // déplacement vers un nouveau dossier "Action/Gladiator"
        let target = root.join("Action").join("Gladiator");
        let plan = plan(glad, &root, &target).unwrap();
        assert!(plan.conflict.is_none(), "{plan:#?}");
        let (_moves, errors, _) = crate::rename::apply(&[plan]);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(target.join("Gladiator (2000).mkv").exists());
        assert!(target.join("Gladiator (2000)-poster.jpg").exists(), "poster.jpg renommé au nom du film");
        assert!(target.join("Gladiator (2000).fr.srt").exists());
        assert!(target.join("Gladiator II (2024).mkv").exists());
        assert!(target.join("Gladiator II (2024)-poster.jpg").exists());
        assert!(root.join("Action/Heat (1995).mkv").exists(), "l'autre film ne bouge pas");
        assert!(!root.join("Action/Gladiator (2000)").exists(), "ancien dossier vide supprimé");
        let _ = fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod real {
    /// Lecture seule : `MM_DATA=...data.json cargo test real_sagas -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_sagas() {
        let data: crate::state::Data = serde_json::from_str(&std::fs::read_to_string(std::env::var("MM_DATA").unwrap()).unwrap()).unwrap();
        let roots = data.libraries.iter().map(|l| (l.id.clone(), std::path::PathBuf::from(&l.path))).collect();
        let sagas = super::detect(&data.items, &roots);
        eprintln!("SAGAS: {} au total, {} à ranger", sagas.len(), sagas.iter().filter(|s| s.status != "ok").count());
        for s in sagas.iter().filter(|s| s.status != "ok") {
            eprintln!("SAGA [{}] {} : {:?} -> {}", s.status, s.name, s.members.iter().map(|m| m.folder.clone()).collect::<Vec<_>>(), s.suggested);
        }
    }
}
