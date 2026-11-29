//! Rangement par genre : un film qui n'est dans aucun dossier de genre (ex : posé à la racine de
//! « Films ») est déplacé dans le dossier de son genre principal TMDB, parmi les dossiers de genre
//! qui existent déjà dans la bibliothèque. Les films déjà rangés dans un genre ne bougent jamais.
use crate::models::{Kind, MediaItem};
use crate::parse::normalize;
use crate::rename::{check_conflicts, rel, sidecars, Change, Op, Plan};
use crate::scanner::{is_alone, same_path, stem_of};
use std::path::{Path, PathBuf};

/// Genres TMDB (français) et noms de dossiers courants qui désignent la même chose.
const SYNONYMS: &[(&str, &[&str])] = &[
    ("action", &["action"]),
    ("aventure", &["aventure", "aventures"]),
    ("animation", &["animation", "dessin anime", "dessins animes"]),
    ("comedie", &["comedie", "comedies", "humour"]),
    ("crime", &["crime", "policier", "thriller"]),
    ("documentaire", &["documentaire", "documentaires"]),
    ("drame", &["drame", "drames"]),
    ("familial", &["familial", "famille", "enfants"]),
    ("fantastique", &["fantastique", "fantasy"]),
    ("histoire", &["histoire", "historique"]),
    ("horreur", &["horreur", "epouvante"]),
    ("musique", &["musique", "musical"]),
    ("mystere", &["mystere", "thriller", "policier"]),
    ("romance", &["romance", "romantique"]),
    ("science-fiction", &["science-fiction", "science fiction", "sf", "sci-fi"]),
    ("thriller", &["thriller", "policier"]),
    ("guerre", &["guerre"]),
    ("western", &["western"]),
];

/// Dossiers de genre de la bibliothèque : sous-dossiers directs de la racine dont le nom
/// correspond à un genre connu.
pub fn genre_folders(root: &Path) -> Vec<String> {
    let known: Vec<String> = SYNONYMS.iter().flat_map(|(_, v)| v.iter().map(|s| s.to_string())).collect();
    std::fs::read_dir(root)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| known.contains(&normalize(n).trim().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// Dossier de genre (existant) pour les genres TMDB du film, dans l'ordre des genres.
pub fn folder_for(genres: &[String], folders: &[String]) -> Option<String> {
    for g in genres {
        let g = normalize(g).trim().to_string();
        let names: Vec<&str> = SYNONYMS.iter().find(|(k, _)| *k == g).map(|(_, v)| v.to_vec()).unwrap_or_else(|| vec![g.as_str()]);
        for n in names {
            if let Some(f) = folders.iter().find(|f| normalize(f).trim() == n) {
                return Some(f.clone());
            }
        }
    }
    None
}

/// Le film est-il déjà dans un dossier de genre (à n'importe quelle profondeur sous ce dossier) ?
pub fn in_genre_folder(video: &Path, root: &Path, folders: &[String]) -> bool {
    let rel = video.strip_prefix(root).unwrap_or(video);
    let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().to_string());
    rel.components().count() > 1 && first.map(|f| folders.iter().any(|g| g.eq_ignore_ascii_case(&f))).unwrap_or(false)
}

/// Nom de dossier d'une saga : « Chasse gardée - Saga » → « Chasse gardée ».
/// Même règle que la détection des sagas (sinon deux dossiers différents pour la même saga).
fn saga_folder(name: &str) -> String {
    crate::sagas::folder_name(name)
}

/// Plan de rangement d'un film. `all` : tous les éléments (pour retrouver le dossier d'une saga déjà
/// commencée dans le genre). None : rien à faire (déjà rangé, pas identifié, aucun dossier de genre).
pub fn plan(item: &MediaItem, root: &Path, folders: &[String], all: &[MediaItem]) -> Option<Plan> {
    if item.kind != Kind::Movie || item.tmdb_id.is_none() || item.tmdb_kind == Some(Kind::Tv) || folders.is_empty() {
        return None;
    }
    let video = PathBuf::from(&item.path);
    // film d'une bibliothèque imbriquée (« Films\Kids ») : il ne sort jamais de sa bibliothèque
    if crate::scanner::in_nested_library(&video, root) {
        return None;
    }
    if in_genre_folder(&video, root, folders) {
        return None;
    }
    let genre = folder_for(&item.genres, folders)?;
    let genre_dir = root.join(&genre);
    // saga : dossier déjà utilisé par un autre film de la même saga dans ce genre, sinon dossier
    // créé quand au moins un autre film de la saga est dans la bibliothèque
    let mut target = genre_dir.clone();
    if let (Some(cid), Some(cname)) = (item.collection_id, &item.collection_name) {
        let mates: Vec<&MediaItem> = all.iter().filter(|o| o.id != item.id && o.collection_id == Some(cid) && o.library_id == item.library_id).collect();
        let existing = mates.iter().find_map(|o| {
            let p = PathBuf::from(&o.path);
            let r = p.strip_prefix(&genre_dir).ok()?;
            if r.components().count() < 2 {
                return None;
            }
            Some(genre_dir.join(r.components().next()?.as_os_str()))
        });
        if let Some(dir) = existing {
            target = dir;
        } else if !mates.is_empty() {
            target = genre_dir.join(saga_folder(cname));
        }
    }
    let dir = video.parent()?.to_path_buf();
    let stem = stem_of(&video);
    let mut ops = vec![];
    let final_video;
    if same_path(&target, &genre_dir) && is_alone(&video, root) {
        // film seul dans son propre dossier, sans saga : le dossier entier va dans le genre
        let name = dir.file_name()?.to_os_string();
        let to = target.join(&name);
        if same_path(&dir, &to) {
            return None;
        }
        ops.push(Op::Move { from: dir.to_string_lossy().into(), to: to.to_string_lossy().into() });
        final_video = to.join(video.file_name()?);
    } else {
        // film d'une saga (ou mélangé avec d'autres) : seuls ses fichiers partent dans le dossier cible.
        // Film seul dans son dossier : poster.jpg, fanart.jpg, movie.nfo… le suivent, renommés à son nom
        // (dans le dossier partagé, ils seraient attribués aux autres films)
        if is_alone(&video, root) {
            crate::sagas::generic_moves(&dir, &stem, &target, &mut ops);
        }
        for f in sidecars(&dir, &stem) {
            ops.push(Op::Move { from: dir.join(&f).to_string_lossy().into(), to: target.join(&f).to_string_lossy().into() });
        }
        // dossier de saga qui ne contenait qu'un film : ses fichiers génériques prennent le nom de ce film
        if !same_path(&target, &genre_dir) {
            crate::sagas::shared_target_moves(&target, all.iter().filter(|o| o.collection_id == item.collection_id).map(|o| o.path.as_str()), &mut ops);
        }
        if !same_path(&dir, root) {
            ops.push(Op::RemoveDirIfEmpty { path: dir.to_string_lossy().into() });
        }
        final_video = target.join(video.file_name()?);
    }
    if !ops.iter().any(|o| matches!(o, Op::Move { .. })) {
        return None;
    }
    let mut p = Plan {
        item_id: item.id.clone(),
        title: item.title.clone().unwrap_or_default(),
        kind: Kind::Movie,
        changes: vec![Change { from: rel(&video, root), to: rel(&final_video, root) }],
        ops,
        conflict: None,
        new_item_path: None,
        warnings: vec![],
    };
    check_conflicts(&mut p);
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_tmdb_genres_to_existing_folders() {
        let folders: Vec<String> = ["Action", "Comédie", "Familial", "Science-Fiction", "Thriller"].iter().map(|s| s.to_string()).collect();
        let g = |v: &[&str]| folder_for(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &folders);
        assert_eq!(g(&["Comédie", "Drame"]).as_deref(), Some("Comédie"));
        assert_eq!(g(&["Science-Fiction", "Action"]).as_deref(), Some("Science-Fiction"));
        assert_eq!(g(&["Crime"]).as_deref(), Some("Thriller"), "crime → thriller quand il n'y a pas de dossier Crime");
        assert_eq!(g(&["Drame", "Action"]).as_deref(), Some("Action"), "pas de dossier Drame : genre suivant");
        assert_eq!(g(&["Western"]), None);
        let kids: Vec<String> = vec!["Famille".into(), "Aventure".into()];
        assert_eq!(folder_for(&["Familial".to_string()], &kids).as_deref(), Some("Famille"));
    }

    #[test]
    fn saga_folder_names() {
        assert_eq!(saga_folder("Chasse gardée - Saga"), "Chasse gardée");
        assert_eq!(saga_folder("Saga Astérix"), "Astérix");
    }

    #[test]
    fn saga_film_goes_into_existing_saga_folder_without_nesting() {
        let root = std::env::temp_dir().join("mm-genre-test");
        let _ = std::fs::remove_dir_all(&root);
        let saga = root.join("Aventure").join("Jumanji");
        std::fs::create_dir_all(&saga).unwrap();
        std::fs::create_dir_all(root.join("Jumanji")).unwrap();
        std::fs::write(saga.join("Jumanji (1995).mkv"), b"x").unwrap();
        let v = root.join("Jumanji").join("Jumanji - Next Level (2019).mkv");
        std::fs::write(&v, b"x").unwrap();
        std::fs::write(root.join("Jumanji").join("Jumanji - Next Level (2019).nfo"), b"x").unwrap();
        let mk = |id: &str, path: &Path| MediaItem {
            id: id.into(),
            library_id: "l".into(),
            kind: Kind::Movie,
            tmdb_id: Some(1),
            title: Some("Jumanji".into()),
            genres: vec!["Aventure".into()],
            collection_id: Some(495527),
            collection_name: Some("Jumanji - Saga".into()),
            path: path.to_string_lossy().into(),
            ..Default::default()
        };
        let all = vec![mk("a", &saga.join("Jumanji (1995).mkv")), mk("b", &v)];
        let folders = genre_folders(&root);
        assert_eq!(folders, vec!["Aventure".to_string()]);
        let p = plan(&all[1], &root, &folders, &all).expect("à ranger");
        let targets: Vec<String> = p.ops.iter().filter_map(|o| match o { Op::Move { to, .. } => Some(to.clone()), _ => None }).collect();
        assert!(targets.iter().all(|t| Path::new(t).parent() == Some(saga.as_path())), "fichiers directement dans le dossier de la saga : {targets:?}");
        assert_eq!(targets.len(), 2, "vidéo + NFO");
        assert!(plan(&all[0], &root, &folders, &all).is_none(), "déjà rangé");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn generic_images_follow_their_movie_into_saga_folder() {
        let root = std::env::temp_dir().join(format!("mm-genre-gen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let saga = root.join("Aventure").join("Jumanji");
        let solo = root.join("Jumanji 2");
        std::fs::create_dir_all(&saga).unwrap();
        std::fs::create_dir_all(&solo).unwrap();
        for f in ["Jumanji (1995).mkv", "poster.jpg"] {
            std::fs::write(saga.join(f), b"x").unwrap();
        }
        for f in ["Jumanji - Next Level (2019).mkv", "poster.jpg", "movie.nfo"] {
            std::fs::write(solo.join(f), b"x").unwrap();
        }
        let mk = |id: &str, path: PathBuf| MediaItem {
            id: id.into(), library_id: "l".into(), kind: Kind::Movie, tmdb_id: Some(1), genres: vec!["Aventure".into()],
            collection_id: Some(7), collection_name: Some("Jumanji (Saga)".into()), path: path.to_string_lossy().into(), ..Default::default()
        };
        let all = vec![mk("a", saga.join("Jumanji (1995).mkv")), mk("b", solo.join("Jumanji - Next Level (2019).mkv"))];
        let p = plan(&all[1], &root, &genre_folders(&root), &all).expect("à ranger");
        assert!(p.conflict.is_none(), "{p:#?}");
        let (_, errors, _) = crate::rename::apply(&[p]);
        assert!(errors.is_empty(), "{errors:?}");
        for f in ["Jumanji - Next Level (2019).mkv", "Jumanji - Next Level (2019)-poster.jpg", "Jumanji - Next Level (2019).nfo", "Jumanji (1995)-poster.jpg"] {
            assert!(saga.join(f).exists(), "{f}");
        }
        assert!(!saga.join("poster.jpg").exists(), "plus d'affiche ambiguë dans le dossier partagé");
        assert!(!solo.exists(), "ancien dossier vide supprimé");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn already_in_genre_folder() {
        let root = Path::new(r"Y:\Films");
        let f: Vec<String> = vec!["Comédie".into(), "Action".into()];
        assert!(in_genre_folder(Path::new(r"Y:\Films\Comédie\Chasse gardée\Chasse Gardée (2023).mkv"), root, &f));
        assert!(in_genre_folder(Path::new(r"Y:\Films\comédie\X (2020).mkv"), root, &f));
        assert!(!in_genre_folder(Path::new(r"Y:\Films\Chasse gardée (2023).mkv"), root, &f));
        assert!(!in_genre_folder(Path::new(r"Y:\Films\Divers\X (2020).mkv"), root, &f));
    }
}
