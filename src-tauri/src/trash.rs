//! Corbeille de MediaManager : un film ou une série « supprimé » est d'abord déplacé dans
//! `<bibliothèque>\.corbeille-mediamanager\<date>\…` (même disque : instantané, rien n'est recopié).
//! La dernière suppression peut être annulée ; la corbeille se vide toute seule après 7 jours.
use crate::models::{Kind, MediaItem};
use crate::paths::{is_under, same};
use crate::scanner::{dir_files, is_alone};
use std::path::{Path, PathBuf};

pub const DIR: &str = ".corbeille-mediamanager";
pub const KEEP_DAYS: u64 = 7;

pub fn trash_root(root: &Path) -> PathBuf {
    root.join(DIR)
}

/// `dir` est (ou contient) la racine d'une autre bibliothèque (bibliothèques imbriquées) :
/// jamais déplacé ni effacé en entier avec un film ou une série.
pub fn holds_library(dir: &Path, others: &[PathBuf]) -> bool {
    others.iter().any(|r| is_under(r, dir))
}

/// Déplace `p` (fichier ou dossier) dans la corbeille, en gardant son chemin relatif.
fn move_one(p: &Path, root: &Path, stamp: &str, moves: &mut Vec<(String, String)>) -> Result<(), String> {
    if same(p, root) || !p.starts_with(root) || p.starts_with(trash_root(root)) {
        return Err(tr!("refusé : {} n'est pas dans la bibliothèque", "refused: {} is not in the library", p.display()));
    }
    let rel = p.strip_prefix(root).map_err(|e| e.to_string())?;
    // jamais par-dessus un fichier déjà dans la corbeille (même nom, même seconde) : sous Windows,
    // `rename` remplacerait l'ancien sans rien dire
    let mut to = trash_root(root).join(stamp).join(rel);
    let mut n = 2;
    while to.symlink_metadata().is_ok() {
        to = trash_root(root).join(format!("{stamp}-{n}")).join(rel);
        n += 1;
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{} : {e}", parent.display()))?;
    }
    // autre disque ou partage (dossier monté dans la bibliothèque) : copie vérifiée puis effacement
    crate::util::move_path(p, &to).map_err(|e| format!("{} : {e}", p.display()))?;
    moves.push((p.to_string_lossy().into(), to.to_string_lossy().into()));
    Ok(())
}

/// Fichiers au nom générique d'un dossier de film (« poster.jpg », « movie.nfo »…) : ils appartiennent
/// au film quand il est seul dans son dossier.
pub const FOLDER_FILES: [&str; 11] =
    ["poster.jpg", "fanart.jpg", "folder.jpg", "cover.jpg", "landscape.jpg", "clearlogo.png", "logo.png", "banner.jpg", "movie.nfo", "Thumbs.db", "desktop.ini"];

/// Les fichiers de FOLDER_FILES présents dans `dir` (avec leur vrai nom, majuscules comprises).
pub fn folder_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    rd.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| FOLDER_FILES.iter().any(|f| e.file_name().to_string_lossy().eq_ignore_ascii_case(f)))
        .map(|e| e.path())
        .collect()
}

/// Une vidéo et tout ce qui porte son nom (NFO, images, sous-titres).
fn move_video(video: &Path, root: &Path, stamp: &str, moves: &mut Vec<(String, String)>) -> Result<(), String> {
    let dir = video.parent().ok_or_else(|| tr!("chemin invalide", "invalid path"))?;
    // sans l'autre copie au même nom (« Film.mp4 » à côté de « Film.mkv ») ni les fichiers qu'elles partagent
    let files = dir_files(dir);
    if video.exists() {
        move_one(video, root, stamp, moves)?;
    }
    for f in crate::duplicates::sidecars(video, &files) {
        let p = dir.join(f);
        if p.exists() {
            move_one(&p, root, stamp, moves)?;
        }
    }
    Ok(())
}

/// Met une seule vidéo (un doublon) et les fichiers à son nom à la corbeille. Tout ou rien :
/// en cas d'échec, ce qui a déjà été déplacé est remis en place.
pub fn move_one_video(video: &Path, root: &Path, stamp: &str) -> Result<Vec<(String, String)>, String> {
    let mut moves = vec![];
    if let Err(e) = move_video(video, root, stamp, &mut moves) {
        restore(&moves);
        return Err(e);
    }
    Ok(moves)
}

/// Met un film ou une série à la corbeille. Renvoie les déplacements faits (pour annuler).
#[cfg(test)]
pub fn move_item(item: &MediaItem, root: &Path, stamp: &str) -> Result<Vec<(String, String)>, String> {
    move_item_except(item, root, stamp, &[])
}

/// Comme `move_item`, sans jamais emporter un dossier qui contient l'une des bibliothèques `others`.
pub fn move_item_except(item: &MediaItem, root: &Path, stamp: &str, others: &[PathBuf]) -> Result<Vec<(String, String)>, String> {
    let mut moves = vec![];
    match move_item_inner(item, root, stamp, others, &mut moves) {
        Ok(()) => Ok(moves),
        // échec en cours de route (ex : vidéo ouverte ailleurs) : ce qui est déjà parti revient à sa place,
        // sinon ces fichiers resteraient dans la corbeille sans historique et seraient effacés au bout de 7 jours
        Err(e) => {
            let left = restore(&moves);
            if left.is_empty() {
                Err(e)
            } else {
                Err(format!("{e} — {}", left.join(" ; ")))
            }
        }
    }
}

fn move_item_inner(item: &MediaItem, root: &Path, stamp: &str, others: &[PathBuf], moves: &mut Vec<(String, String)>) -> Result<(), String> {
    match item.kind {
        Kind::Movie => {
            let video = PathBuf::from(&item.path);
            let dir = video.parent().map(Path::to_path_buf).ok_or_else(|| tr!("chemin invalide", "invalid path"))?;
            let alone = is_alone(&video, root) && !same(&dir, root) && !holds_library(&dir, others);
            // seulement les fichiers du film (vidéo, NFO, images, sous-titres, bande-annonce) : jamais
            // les autres fichiers posés dans son dossier
            move_video(&video, root, stamp, moves)?;
            if alone {
                // film seul dans son dossier : ses images au nom générique aussi, puis le dossier s'il est vide
                for p in folder_files(&dir) {
                    move_one(&p, root, stamp, moves)?;
                }
                let _ = std::fs::remove_dir(&dir);
            }
        }
        Kind::Tv => {
            let sd = PathBuf::from(&item.path);
            if holds_library(&sd, others) {
                return Err(tr!("refusé : {} contient une autre bibliothèque", "refused: {} contains another library", sd.display()));
            }
            // la racine d'une bibliothèque (ou un dossier en dehors) n'est jamais une série
            if sd.is_dir() && !crate::paths::is_inside(&sd, root) {
                return Err(tr!("refusé : {} n'est pas dans la bibliothèque", "refused: {} is not in the library", sd.display()));
            }
            // dossier qui regroupe plusieurs séries : seulement les fichiers des épisodes
            if sd.is_dir() && !crate::scanner::is_show_container(&sd) {
                move_one(&sd, root, stamp, moves)?;
            } else {
                for e in &item.episodes {
                    move_video(Path::new(&e.path), root, stamp, moves)?;
                }
            }
        }
    }
    Ok(())
}

/// Remet en place (dans l'ordre inverse). Ne remplace jamais un fichier qui serait revenu entre-temps.
pub fn restore(moves: &[(String, String)]) -> Vec<String> {
    let mut errors = vec![];
    for (from, to) in moves.iter().rev() {
        let (from, to) = (Path::new(from), Path::new(to));
        if from.exists() {
            errors.push(tr!("{} existe déjà : laissé dans la corbeille", "{} already exists: left in the trash", from.display()));
            continue;
        }
        if let Some(p) = from.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        if let Err(e) = crate::util::move_path(to, from) {
            errors.push(format!("{} : {e}", from.display()));
            continue;
        }
        prune_empty(to);
    }
    errors
}

/// Après une remise en place : enlève les dossiers devenus vides dans la corbeille
/// (sous-dossiers, dossier de la suppression, puis la corbeille elle-même si elle est vide).
fn prune_empty(moved: &Path) {
    // ne travaille que dans la corbeille
    if !moved.ancestors().any(|a| a.file_name().is_some_and(|n| n == DIR)) {
        return;
    }
    let mut dir = moved.parent();
    while let Some(d) = dir {
        // remove_dir échoue si le dossier n'est pas vide : on s'arrête là
        if std::fs::remove_dir(d).is_err() || d.file_name().is_some_and(|n| n == DIR) {
            break;
        }
        dir = d.parent();
    }
}

/// Corbeille du NAS (Synology `#recycle`, QNAP `@Recycle`…) : un fichier effacé par le réseau
/// y est souvent déplacé au lieu d'être effacé, et la place n'est donc pas libérée.
const NAS_BINS: [&str; 3] = ["#recycle", "@Recycle", "#Recycle"];

/// Efface aussi la copie que le NAS a gardée du fichier `deleted` dans sa propre corbeille
/// (même chemin, sous `<partage>\#recycle\`). Seulement ce fichier exact : jamais un dossier
/// (la corbeille du NAS peut y garder des fichiers d'autres utilisateurs).
pub fn purge_nas_copy(deleted: &Path) {
    for a in deleted.ancestors().skip(1) {
        for bin in NAS_BINS {
            let b = a.join(bin);
            if !b.is_dir() {
                continue;
            }
            let Ok(rel) = deleted.strip_prefix(a) else { return };
            let copy = b.join(rel);
            if copy.is_file() && std::fs::remove_file(&copy).is_ok() {
                // dossiers devenus vides dans la corbeille du NAS (jamais la corbeille elle-même)
                let mut d = copy.parent();
                while let Some(x) = d {
                    if x == b.as_path() || std::fs::remove_dir(x).is_err() {
                        break;
                    }
                    d = x.parent();
                }
            }
            return;
        }
    }
}

/// Tous les fichiers sous `dir` (à noter AVANT de l'effacer, pour purger leurs copies du NAS une à une).
pub fn files_below(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => out.push(e.path()),
                _ => {}
            }
        }
    }
    out
}

/// Efface `dir` en entier, puis les copies que le NAS a gardées de ses fichiers (et seulement d'eux).
pub fn remove_dir_and_purge(dir: &Path) -> std::io::Result<()> {
    // pas de corbeille du NAS au-dessus : rien à purger (évite de relire chaque dossier)
    let has_bin = dir.ancestors().skip(1).any(|a| NAS_BINS.iter().any(|b| a.join(b).is_dir()));
    let files = if has_bin { files_below(dir) } else { vec![] };
    std::fs::remove_dir_all(dir)?;
    for f in files {
        purge_nas_copy(&f);
    }
    Ok(())
}

fn dir_size(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else { return 0 };
    rd.filter_map(|e| e.ok())
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            _ => e.metadata().map(|m| m.len()).unwrap_or(0),
        })
        .sum()
}

pub fn size(root: &Path) -> u64 {
    dir_size(&trash_root(root))
}

/// Âge en secondes d'un dossier de suppression nommé d'après sa date (secondes Unix).
fn stamp_age(name: &str) -> Option<u64> {
    let secs: u64 = name.split('-').next()?.parse().ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    // date dans le futur (horloge changée) : on se fie à la date du dossier
    now.checked_sub(secs)
}

/// Vide la corbeille (tout, ou seulement ce qui a plus de `older_than_days` jours). Renvoie la place libérée.
pub fn empty(root: &Path, older_than_days: Option<u64>) -> u64 {
    let t = trash_root(root);
    let Ok(rd) = std::fs::read_dir(&t) else { return 0 };
    let mut freed = 0;
    for e in rd.filter_map(|e| e.ok()) {
        let old_enough = match older_than_days {
            None => true,
            // âge d'après le nom du dossier (« <secondes>» ou « <secondes>-2 ») : la date du dossier
            // change quand une partie est remise en place, ce qui repousserait le vidage
            Some(days) => stamp_age(&e.file_name().to_string_lossy())
                .or_else(|| e.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).map(|a| a.as_secs()))
                .map(|age| age > days * 24 * 3600)
                .unwrap_or(false),
        };
        if old_enough {
            let n = dir_size(&e.path());
            if remove_dir_and_purge(&e.path()).is_ok() {
                freed += n;
            }
        }
    }
    let _ = std::fs::remove_dir(&t); // seulement si elle est vide
    freed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_and_restore_film_and_series() {
        let root = std::env::temp_dir().join(format!("mm-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let shared = root.join("Comédie");
        std::fs::create_dir_all(&shared).unwrap();
        for f in ["Cars (2006).mkv", "Cars (2006).nfo", "Cars (2006).fr.srt", "Cars 2 (2011).mkv"] {
            std::fs::write(shared.join(f), b"x").unwrap();
        }
        let show = root.join("Lupin (2021)").join("Season 01");
        std::fs::create_dir_all(&show).unwrap();
        std::fs::write(show.join("Lupin - S01E01.mkv"), b"x").unwrap();

        let film = MediaItem { kind: Kind::Movie, path: shared.join("Cars (2006).mkv").to_string_lossy().into(), ..Default::default() };
        let serie = MediaItem { kind: Kind::Tv, path: root.join("Lupin (2021)").to_string_lossy().into(), ..Default::default() };
        let mut moves = move_item(&film, &root, "t1").unwrap();
        moves.extend(move_item(&serie, &root, "t1").unwrap());
        assert!(!shared.join("Cars (2006).mkv").exists() && !shared.join("Cars (2006).nfo").exists());
        assert!(shared.join("Cars 2 (2011).mkv").exists(), "l'autre film ne bouge pas");
        assert!(!root.join("Lupin (2021)").exists());
        assert!(trash_root(&root).join("t1").join("Comédie").join("Cars (2006).fr.srt").exists());
        assert!(size(&root) > 0);

        assert!(restore(&moves).is_empty());
        assert!(shared.join("Cars (2006).mkv").exists() && shared.join("Cars (2006).fr.srt").exists());
        assert!(show.join("Lupin - S01E01.mkv").exists());
        assert!(!trash_root(&root).exists(), "plus de dossier vide dans la corbeille après annulation");

        // la racine d'une bibliothèque n'est jamais déplacée
        let bad = MediaItem { kind: Kind::Tv, path: root.to_string_lossy().into(), ..Default::default() };
        assert!(move_item(&bad, &root, "t2").is_err());
        empty(&root, None);
        assert!(!trash_root(&root).exists());

        // copie gardée par la corbeille du NAS : effacée aussi
        let bin = root.join("#recycle").join("Comédie");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("Vieux (1990).mkv"), b"x").unwrap();
        std::fs::write(bin.join("Autre.mkv"), b"x").unwrap();
        purge_nas_copy(&shared.join("Vieux (1990).mkv"));
        assert!(!bin.join("Vieux (1990).mkv").exists());
        assert!(bin.join("Autre.mkv").exists(), "le reste de la corbeille du NAS ne bouge pas");
        // dossier : jamais effacé en entier dans la corbeille du NAS, seulement les fichiers effacés par l'appli
        let show = root.join("Séries").join("Dark");
        std::fs::create_dir_all(&show).unwrap();
        std::fs::write(show.join("S01E01.mkv"), b"x").unwrap();
        let nas_show = root.join("#recycle").join("Séries").join("Dark");
        std::fs::create_dir_all(&nas_show).unwrap();
        std::fs::write(nas_show.join("S01E01.mkv"), b"x").unwrap();
        std::fs::write(nas_show.join("fichier d'un autre.mkv"), b"x").unwrap();
        purge_nas_copy(&show);
        assert!(nas_show.join("S01E01.mkv").exists(), "un dossier n'est jamais purgé");
        remove_dir_and_purge(&show).unwrap();
        assert!(!show.exists() && !nas_show.join("S01E01.mkv").exists());
        assert!(nas_show.join("fichier d'un autre.mkv").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn movie_alone_leaves_unrelated_files_and_undo_works() {
        let root = std::env::temp_dir().join(format!("mm-trash-alone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // film seul, avec un fichier qui n'est pas à lui
        let d = root.join("Heat (1995)");
        std::fs::create_dir_all(&d).unwrap();
        for f in ["Heat (1995).mkv", "Heat (1995).nfo", "Heat (1995).fr.srt", "Heat (1995)-trailer.mp4", "Poster.jpg", "notes perso.txt"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let film = MediaItem { kind: Kind::Movie, path: d.join("Heat (1995).mkv").to_string_lossy().into(), ..Default::default() };
        let moves = move_item(&film, &root, "t1").unwrap();
        assert_eq!(moves.len(), 5, "{moves:?}");
        assert!(d.join("notes perso.txt").exists(), "le fichier qui n'est pas au film reste");
        assert!(!d.join("Heat (1995).mkv").exists() && !d.join("Poster.jpg").exists());
        assert!(restore(&moves).is_empty());
        assert!(d.join("Heat (1995).mkv").exists() && d.join("Poster.jpg").exists() && d.join("Heat (1995)-trailer.mp4").exists());
        // seulement ses fichiers : le dossier vide est retiré, et revient à l'annulation
        std::fs::remove_file(d.join("notes perso.txt")).unwrap();
        let moves = move_item(&film, &root, "t2").unwrap();
        assert!(!d.exists(), "dossier vide retiré");
        assert!(restore(&moves).is_empty());
        assert!(d.join("Heat (1995).nfo").exists());

        // dossier qui regroupe plusieurs séries : seuls les épisodes partent
        let anime = root.join("Animés");
        std::fs::create_dir_all(anime.join("One Piece").join("Season 01")).unwrap();
        std::fs::create_dir_all(anime.join("Naruto")).unwrap();
        let (ep1, ep2) = (anime.join("One Piece").join("Season 01").join("One Piece - S01E01.mkv"), anime.join("Naruto").join("Naruto - S01E01.mkv"));
        std::fs::write(&ep1, b"x").unwrap();
        std::fs::write(&ep2, b"x").unwrap();
        std::fs::write(anime.join("Naruto").join("a garder.txt"), b"x").unwrap();
        assert!(crate::scanner::is_show_container(&anime));
        assert!(!crate::scanner::is_show_container(&anime.join("One Piece")));
        let ep = |p: &Path| crate::models::Episode { path: p.to_string_lossy().into(), season: 1, episode: 1, ..Default::default() };
        let serie = MediaItem { kind: Kind::Tv, path: anime.to_string_lossy().into(), episodes: vec![ep(&ep1), ep(&ep2)], ..Default::default() };
        let moves = move_item(&serie, &root, "t3").unwrap();
        assert_eq!(moves.len(), 2);
        assert!(anime.join("Naruto").join("a garder.txt").exists());
        assert!(restore(&moves).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn same_name_twice_and_twin_copies() {
        let root = std::env::temp_dir().join(format!("mm-trash2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("Films");
        std::fs::create_dir_all(&dir).unwrap();
        let v = dir.join("Film (2000).mkv");
        // deux fois le même nom dans la même seconde : le premier n'est pas écrasé
        std::fs::write(&v, b"1").unwrap();
        let mut moves = vec![];
        move_one(&v, &root, "100", &mut moves).unwrap();
        std::fs::write(&v, b"2").unwrap();
        move_one(&v, &root, "100", &mut moves).unwrap();
        assert_eq!(std::fs::read(&moves[0].1).unwrap(), b"1");
        assert_eq!(std::fs::read(&moves[1].1).unwrap(), b"2");
        assert_eq!(restore(&moves).len(), 1, "le second revient, le premier reste dans la corbeille");
        assert_eq!(std::fs::read(&v).unwrap(), b"2");
        empty(&root, None);

        // deux copies « Film.mkv » / « Film.mp4 » : seule celle choisie part, la NFO commune reste
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Other.mkv"), b"x").unwrap();
        for f in ["Film.mkv", "Film.mp4", "Film.nfo"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let item = MediaItem { kind: Kind::Movie, path: dir.join("Film.mp4").to_string_lossy().into(), ..Default::default() };
        let m = move_item(&item, &root, "200").unwrap();
        assert_eq!(m.len(), 1);
        assert!(dir.join("Film.mkv").exists() && dir.join("Film.nfo").exists() && !dir.join("Film.mp4").exists());
        assert_eq!(stamp_age("0-2").map(|a| a > 1_000_000), Some(true));

        // bibliothèque imbriquée : son dossier ne part jamais avec un film « seul » ni avec une série
        let kids = root.join("Enfants");
        std::fs::create_dir_all(&kids).unwrap();
        std::fs::write(kids.join("Cars (2006).mkv"), b"x").unwrap();
        std::fs::write(kids.join("poster.jpg"), b"x").unwrap();
        let film = MediaItem { kind: Kind::Movie, path: kids.join("Cars (2006).mkv").to_string_lossy().into(), ..Default::default() };
        let m = move_item_except(&film, &root, "300", &[kids.clone()]).unwrap();
        assert_eq!(m.len(), 1, "seulement la vidéo");
        assert!(kids.join("poster.jpg").exists());
        let serie = MediaItem { kind: Kind::Tv, path: kids.to_string_lossy().into(), ..Default::default() };
        let upper = PathBuf::from(kids.to_string_lossy().to_uppercase()).join("Sous");
        assert!(move_item_except(&serie, &root, "301", &[upper]).is_err());
        assert!(kids.is_dir());
        assert!(!holds_library(&root.join("Enf"), &[kids.clone()]), "préfixe de nom, pas un dossier parent");
        assert!(stamp_age("t1").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
