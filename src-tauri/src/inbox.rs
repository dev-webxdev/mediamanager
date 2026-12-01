//! « Dossier à trier » : bibliothèque d'arrivée où l'on pose les nouveaux films (« a_trier »,
//! « Téléchargements », « Inbox »…). Ses films ne sont pas à leur place : l'appli propose de les
//! déplacer vers la bonne bibliothèque (films enfants pour un dessin animé, sinon la bibliothèque
//! principale), dans le dossier de leur genre principal. Le déplacement passe par l'aperçu habituel
//! (moteur de « Déplacer vers… ») et s'annule depuis l'Historique.
use crate::models::{Kind, Library, MediaItem};
use crate::move_to::{library_of, targets};
use crate::parse::{normalize, sanitize};
use crate::rename::Plan;
use crate::scanner::same_path;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Mots (ou suites de mots) qui désignent un dossier d'arrivée, une fois le nom normalisé
/// (minuscules, sans accents, « _ » et « - » comme des espaces, article de tête retiré : « a_trier » → « trier »).
const NAMES: &[&str] = &[
    "a trier", "trier", "a ranger", "ranger", "a classer", "classer", "inbox", "entrant", "entrants", "entrees",
    "telechargement", "telechargements", "download", "downloads", "nouveau", "nouveaux", "nouveautes",
    "incoming", "unsorted", "to sort", "tosort",
];

fn words(s: &str) -> Vec<String> {
    normalize(s).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Le nom du dossier fait-il penser à un dossier d'arrivée ? (« a_trier », « À trier », « Downloads »…)
pub fn is_inbox_name(name: &str) -> bool {
    let w = words(name);
    NAMES.iter().any(|k| {
        let k: Vec<&str> = k.split(' ').collect();
        w.windows(k.len()).any(|win| win.iter().zip(&k).all(|(a, b)| a == b))
    })
}

/// Nom court d'une bibliothèque : son dossier.
fn folder_name(l: &Library) -> String {
    Path::new(&l.path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| l.path.clone())
}

/// Bibliothèque de films marquée « Dossier à trier » (case des Réglages), sinon devinée d'après son nom.
pub fn is_inbox(l: &Library) -> bool {
    l.kind == Kind::Movie && l.inbox.unwrap_or_else(|| is_inbox_name(&folder_name(l)))
}

/// Film d'un dossier à trier à ranger, avec sa destination proposée.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxItem {
    pub id: String,
    /// dossier de destination (chemin complet)
    pub dir: String,
    /// « films › Action », lisible
    pub label: String,
}

/// Meilleure destination d'un film posé dans un dossier à trier (None : il n'y est pas, ou rien à proposer).
/// Même choix que la meilleure proposition de « Déplacer vers… » : dossier de sa saga, bibliothèque
/// des enfants pour un dessin animé ou un film familial, sinon bibliothèque principale, dans le dossier
/// de son genre principal. Pas de dossier pour ce genre : il est créé si le rangement par genre est
/// choisi, sinon le film va à la racine de la bibliothèque.
pub fn destination(item: &MediaItem, libs: &[Library], all: &[MediaItem], organize: &str) -> Option<(PathBuf, String)> {
    if item.kind != Kind::Movie || item.tmdb_id.is_none() || item.tmdb_kind == Some(Kind::Tv) {
        return None;
    }
    let lib = library_of(Path::new(&item.path), libs)?;
    if !is_inbox(lib) {
        return None;
    }
    let best = targets(item, libs, all).into_iter().find(|t| t.best)?;
    let dir = PathBuf::from(&best.dir);
    if organize == "genre" {
        if let (Some(l), Some(g)) = (libs.iter().find(|l| same_path(&dir, Path::new(&l.path))), item.genres.first()) {
            let d = dir.join(sanitize(g));
            return Some((d, format!("{} › {}", folder_name(l), sanitize(g))));
        }
    }
    Some((dir, best.label))
}

/// Plans de déplacement des films des dossiers à trier (tous, ou seulement `ids`), avec leur destination.
pub fn plans(libs: &[Library], all: &[MediaItem], organize: &str, ids: Option<&[String]>) -> Vec<(Plan, InboxItem)> {
    if !libs.iter().any(is_inbox) {
        return vec![];
    }
    all.iter()
        .filter(|i| ids.map(|ids| ids.contains(&i.id)).unwrap_or(true))
        .filter_map(|i| {
            let (dir, label) = destination(i, libs, all, organize)?;
            let p = crate::move_to::plan(i, &dir, libs, all)?;
            Some((p, InboxItem { id: i.id.clone(), dir: dir.to_string_lossy().into(), label }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn recognizes_arrival_folders_by_name() {
        for n in ["a_trier", "À trier", "A trier", "trier", "Inbox", "Entrant", "Téléchargements", "Downloads", "Nouveaux", "nouveaux-films", "A_RANGER"] {
            assert!(is_inbox_name(n), "{n}");
        }
        for n in ["films", "films_enfants", "Series", "Triangle", "Animation", "Entreprise", "Nouvelle Vague"] {
            assert!(!is_inbox_name(n), "{n}");
        }
    }

    #[test]
    fn the_box_in_settings_wins_over_the_name() {
        let mut l = Library { id: "x".into(), path: r"Z:\a_trier".into(), kind: Kind::Movie, inbox: None };
        assert!(is_inbox(&l));
        l.inbox = Some(false);
        assert!(!is_inbox(&l));
        let mut f = Library { id: "y".into(), path: r"Z:\films".into(), kind: Kind::Movie, inbox: None };
        assert!(!is_inbox(&f));
        f.inbox = Some(true);
        assert!(is_inbox(&f));
        // une bibliothèque de séries n'est jamais un dossier à trier (le rangement ne gère que les films)
        let s = Library { id: "s".into(), path: r"Z:\a_trier_series".into(), kind: Kind::Tv, inbox: Some(true) };
        assert!(!is_inbox(&s));
    }

    fn lib(id: &str, p: &Path) -> Library {
        Library { id: id.into(), path: p.to_string_lossy().into(), kind: Kind::Movie, inbox: None }
    }
    fn movie(id: &str, path: &Path, genres: &[&str]) -> MediaItem {
        MediaItem {
            id: id.into(),
            kind: Kind::Movie,
            path: path.to_string_lossy().into(),
            title: Some(id.into()),
            tmdb_id: Some(1),
            genres: genres.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn chooses_main_library_genre_folder_or_kids_library() {
        let base = std::env::temp_dir().join(format!("mm-inbox-a-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (films, kids, inbox) = (base.join("films"), base.join("films_enfants"), base.join("a_trier"));
        for d in [films.join("Action"), films.join("Comédie"), kids.join("Animation"), inbox.clone()] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(inbox.join("Street Fighter (2026).mkv"), b"v").unwrap();
        fs::write(inbox.join("Street Fighter (2026).nfo"), b"n").unwrap();
        fs::write(inbox.join("Cars (2006).mkv"), b"v").unwrap();
        fs::write(inbox.join("Drame (2020).mkv"), b"v").unwrap();
        // ordre volontairement mélangé : la bibliothèque à trier n'est jamais une destination
        let libs = vec![lib("i", &inbox), lib("k", &kids), lib("f", &films)];
        crate::scanner::set_library_roots(&base, &libs);
        let sf = movie("sf", &inbox.join("Street Fighter (2026).mkv"), &["Action", "Aventure"]);
        let cars = movie("cars", &inbox.join("Cars (2006).mkv"), &["Animation", "Familial"]);
        let drame = movie("drame", &inbox.join("Drame (2020).mkv"), &["Drame"]);
        let all = vec![sf.clone(), cars.clone(), drame.clone()];

        let (d, label) = destination(&sf, &libs, &all, "").unwrap();
        assert!(same_path(&d, &films.join("Action")), "{d:?}");
        assert_eq!(label, "films › Action");
        let (d, _) = destination(&cars, &libs, &all, "").unwrap();
        assert!(same_path(&d, &kids.join("Animation")), "dessin animé : bibliothèque des enfants ({d:?})");
        // aucun dossier « Drame » : racine de la bibliothèque, ou dossier créé si le rangement par genre est choisi
        let (d, _) = destination(&drame, &libs, &all, "").unwrap();
        assert!(same_path(&d, &films), "{d:?}");
        let (d, label) = destination(&drame, &libs, &all, "genre").unwrap();
        assert!(same_path(&d, &films.join("Drame")), "{d:?}");
        assert_eq!(label, "films › Drame");

        // les plans déplacent la vidéo et ses fichiers, avec une copie annoncée (autre bibliothèque)
        let ps = plans(&libs, &all, "", Some(&["sf".to_string()]));
        assert_eq!(ps.len(), 1);
        let (p, it) = &ps[0];
        assert!(p.conflict.is_none(), "{p:?}");
        assert_eq!(p.ops.iter().filter(|o| matches!(o, crate::rename::Op::Move { .. })).count(), 2, "{:?}", p.ops);
        assert!(p.changes[0].to.contains("Action"), "{:?}", p.changes);
        assert_eq!(it.label, "films › Action");

        // un film déjà rangé dans « films » n'est pas concerné
        let placed = movie("placed", &films.join("Action").join("X (2020).mkv"), &["Action"]);
        assert!(destination(&placed, &libs, &all, "").is_none());
        // case décochée : plus rien à ranger
        let mut off = libs.clone();
        off[0].inbox = Some(false);
        assert!(plans(&off, &all, "", None).is_empty());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn without_kids_library_a_cartoon_goes_to_the_main_library() {
        let base = std::env::temp_dir().join(format!("mm-inbox-b-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (films, inbox) = (base.join("films"), base.join("Downloads"));
        fs::create_dir_all(films.join("Animation")).unwrap();
        fs::create_dir_all(&inbox).unwrap();
        fs::write(inbox.join("Cars (2006).mkv"), b"v").unwrap();
        let libs = vec![lib("f", &films), lib("i", &inbox)];
        crate::scanner::set_library_roots(&base, &libs);
        let cars = movie("cars", &inbox.join("Cars (2006).mkv"), &["Animation"]);
        let (d, _) = destination(&cars, &libs, &[cars.clone()], "").unwrap();
        assert!(same_path(&d, &films.join("Animation")), "{d:?}");
        let _ = fs::remove_dir_all(&base);
    }
}
