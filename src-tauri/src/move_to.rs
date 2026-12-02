//! « Déplacer vers… » : un film va où l'utilisateur veut, avec des propositions logiques
//! (dossier de sa saga, dossier de son genre, autre bibliothèque comme « Films enfants »…).
//! Les sous-titres, NFO et images suivent ; le déplacement passe par l'aperçu et s'annule
//! depuis l'Historique comme un renommage.
use crate::genre::{folder_for, genre_folders};
use crate::models::{Kind, Library, MediaItem};
use crate::parse::{is_video, normalize};
use crate::rename::{check_conflicts, rel, sidecars, Change, Op, Plan};
use crate::scanner::{dir_files, is_alone, same_path, stem_of};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveTarget {
    /// dossier de destination (chemin complet)
    pub dir: String,
    /// « Films › Comédie », lisible
    pub label: String,
    /// pourquoi c'est proposé (« Genre principal du film »…)
    pub why: String,
    /// proposition mise en avant
    pub best: bool,
}

/// Bibliothèque la plus profonde qui contient `p` (les bibliothèques peuvent être imbriquées).
pub fn library_of<'a>(p: &Path, libs: &'a [Library]) -> Option<&'a Library> {
    libs.iter().filter(|l| crate::paths::is_under(p, Path::new(&l.path))).max_by_key(|l| l.path.len())
}

/// Nom court d'une bibliothèque : son dossier (« films_enfants »).
fn lib_name(l: &Library) -> String {
    Path::new(&l.path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| l.path.clone())
}

fn label_for(dir: &Path, libs: &[Library]) -> String {
    match library_of(dir, libs) {
        Some(l) => {
            let r = rel(dir, Path::new(&l.path));
            let parts: Vec<String> = std::iter::once(lib_name(l)).chain(r.split(['\\', '/']).filter(|s| !s.is_empty()).map(String::from)).collect();
            parts.join(" › ")
        }
        None => dir.to_string_lossy().to_string(),
    }
}

/// Bibliothèque pensée pour les enfants, d'après son nom.
fn is_kids_library(l: &Library) -> bool {
    let n = normalize(&lib_name(l));
    ["enfant", "kid", "jeunesse", "famil", "anim", "dessin"].iter().any(|k| n.contains(k))
}

fn is_kids_movie(item: &MediaItem) -> bool {
    item.genres.iter().any(|g| matches!(normalize(g).trim(), "animation" | "familial"))
}

/// Plan pour déplacer le film dans `target`. None : il y est déjà (ou rien à déplacer).
pub fn plan(item: &MediaItem, target: &Path, libs: &[Library], all: &[MediaItem]) -> Option<Plan> {
    if item.kind != Kind::Movie {
        return None;
    }
    let video = PathBuf::from(&item.path);
    let from_lib = library_of(&video, libs)?;
    let to_lib = library_of(target, libs)?;
    let (root, to_root) = (PathBuf::from(&from_lib.path), PathBuf::from(&to_lib.path));
    let dir = video.parent()?.to_path_buf();
    if same_path(&dir, target) {
        return None;
    }
    let stem = stem_of(&video);
    let alone = is_alone(&video, &root);
    // dossier où vivent déjà d'autres films (dossier de saga, racine…) : seuls les fichiers du film y vont
    let shared = same_path(target, &to_root) || dir_files(target).iter().any(|f| is_video(Path::new(f)));
    let mut ops = vec![];
    let final_video;
    if alone && !shared {
        // film seul dans son dossier : le dossier entier part (impossible de le mettre dans lui-même)
        if crate::paths::is_inside(target, &dir) {
            return None;
        }
        let to = target.join(dir.file_name()?);
        if same_path(&dir, &to) {
            return None;
        }
        ops.push(Op::Move { from: dir.to_string_lossy().into(), to: to.to_string_lossy().into() });
        final_video = to.join(video.file_name()?);
    } else {
        if alone {
            // poster.jpg, movie.nfo… prennent le nom du film (dans un dossier partagé ils iraient aux autres)
            crate::sagas::generic_moves(&dir, &stem, target, &mut ops);
        }
        for f in sidecars(&dir, &stem) {
            ops.push(Op::Move { from: dir.join(&f).to_string_lossy().into(), to: target.join(&f).to_string_lossy().into() });
        }
        if let Some(cid) = item.collection_id {
            if !same_path(target, &to_root) {
                crate::sagas::shared_target_moves(target, all.iter().filter(|o| o.collection_id == Some(cid)).map(|o| o.path.as_str()), &mut ops);
            }
        }
        if !same_path(&dir, &root) {
            ops.push(Op::RemoveDirIfEmpty { path: dir.to_string_lossy().into() });
        }
        final_video = target.join(video.file_name()?);
    }
    if !ops.iter().any(|o| matches!(o, Op::Move { .. })) {
        return None;
    }
    // autre bibliothèque ou autre volume : Windows ne peut pas simplement renommer, tout est copié
    // (deux espaces ZFS d'un même partage TrueNAS, par exemple) ; prévenu dans l'aperçu
    let mut warnings = vec![];
    if needs_copy(&dir, target, from_lib.id != to_lib.id) {
        let size: u64 = ops.iter().filter_map(|o| if let Op::Move { from, .. } = o { Some(crate::util::tree_size(Path::new(from))) } else { None }).sum();
        warnings.push(tr!(
            "Ce déplacement demande une copie complète ({}) : ça peut prendre quelques minutes.",
            "This move needs a full copy ({}): it may take a few minutes.",
            size_label(size)
        ));
    }
    let show = |p: &Path, r: &Path, l: &Library| if same_path(r, &root) && from_lib.id == to_lib.id { rel(p, r) } else { format!("{} › {}", lib_name(l), rel(p, r)) };
    let mut p = Plan {
        item_id: item.id.clone(),
        title: item.title.clone().unwrap_or_default(),
        kind: Kind::Movie,
        changes: vec![Change { from: show(&video, &root, from_lib), to: show(&final_video, &to_root, to_lib) }],
        ops,
        conflict: None,
        new_item_path: None,
        warnings,
    };
    check_conflicts(&mut p);
    Some(p)
}

/// Le déplacement de `from` vers `to` sera-t-il une copie (et non un renommage instantané) ?
/// Autre bibliothèque (souvent un autre espace du NAS) ou autre volume connu.
fn needs_copy(from: &Path, to: &Path, other_library: bool) -> bool {
    if other_library {
        return true;
    }
    matches!((crate::paths::file_id(from), crate::paths::file_id(to)), (Some((a, _)), Some((b, _))) if a != b)
}

/// « 16 Go », « 1,4 Go », « 700 Mo » (comme l'interface : 1 Go = 1 000 000 000 octets).
pub fn size_label(bytes: u64) -> String {
    let g = bytes as f64 / 1e9;
    if g >= 10.0 {
        tr!("{:.0} Go", "{:.0} GB", g)
    } else if g >= 1.0 {
        let s = format!("{g:.1}");
        if crate::i18n::en() { format!("{s} GB") } else { format!("{} Go", s.replace('.', ",")) }
    } else {
        tr!("{} Mo", "{} MB", (bytes as f64 / 1e6).ceil() as u64)
    }
}

/// Propositions logiques, la meilleure d'abord. Seules celles qui déplacent vraiment le film sont gardées.
pub fn targets(item: &MediaItem, libs: &[Library], all: &[MediaItem]) -> Vec<MoveTarget> {
    let mut out: Vec<(PathBuf, String, bool)> = vec![];
    if item.kind != Kind::Movie {
        return vec![];
    }
    let video = PathBuf::from(&item.path);
    let Some(lib) = library_of(&video, libs) else { return vec![] };
    let root = PathBuf::from(&lib.path);
    let folders = genre_folders(&root);
    // 1. avec les autres films de sa saga (là où ils sont déjà rangés ensemble)
    if let (Some(cid), Some(cname)) = (item.collection_id, &item.collection_name) {
        for o in all.iter().filter(|o| o.id != item.id && o.collection_id == Some(cid) && o.kind == Kind::Movie) {
            if let Some(d) = Path::new(&o.path).parent() {
                if library_of(d, libs).map(|l| !crate::inbox::is_inbox(l) && !same_path(d, Path::new(&l.path))).unwrap_or(false) {
                    out.push((d.to_path_buf(), tr!("Avec les autres films de la saga « {} »", "With the other movies of the “{}” collection", crate::sagas::folder_name(cname)), true));
                }
            }
        }
    }
    // 2. bibliothèque pour enfants, pour un dessin animé ou un film familial
    let kids = is_kids_movie(item);
    // film posé dans un dossier à trier : sa place est dans une « vraie » bibliothèque (jamais un
    // autre dossier à trier) ; celle des enfants pour un dessin animé, sinon la principale
    let from_inbox = crate::inbox::is_inbox(lib);
    let others: Vec<&Library> = libs.iter().filter(|l| l.kind == Kind::Movie && l.id != lib.id && !crate::inbox::is_inbox(l)).collect();
    let kids_lib = if kids { others.iter().find(|l| is_kids_library(l)).map(|l| l.id.clone()) } else { None };
    let main_lib = others.iter().find(|l| !is_kids_library(l)).or(others.first()).map(|l| l.id.clone());
    for l in others {
        let lr = PathBuf::from(&l.path);
        let dest = folder_for(&item.genres, &genre_folders(&lr)).map(|g| lr.join(g)).unwrap_or(lr.clone());
        let fit = kids && is_kids_library(l);
        let home = from_inbox && Some(&l.id) == kids_lib.as_ref().or(main_lib.as_ref());
        let why = if fit {
            tr!("Film pour enfants : bibliothèque des enfants", "Kids movie: the kids library")
        } else if home {
            tr!("Sa place, hors du dossier à trier", "Its place, out of the to-sort folder")
        } else {
            tr!("Autre bibliothèque de films", "Another movie library")
        };
        out.push((dest, why, fit || home));
    }
    // 3. dossiers de genre de sa bibliothèque, dans l'ordre de ses genres TMDB
    for (n, g) in item.genres.iter().enumerate() {
        if let Some(f) = folder_for(std::slice::from_ref(g), &folders) {
            let why = if n == 0 {
                tr!("Genre principal du film", "The movie's main genre")
            } else {
                tr!("Autre genre du film ({g})", "Another genre of the movie ({g})")
            };
            out.push((root.join(f), why, n == 0));
        }
    }
    // 4. racine de la bibliothèque
    out.push((root.clone(), tr!("Racine de la bibliothèque", "Library root"), false));
    // 5. tous les autres dossiers de genre
    for f in &folders {
        out.push((root.join(f), tr!("Dossier de genre", "Genre folder"), false));
    }
    // sans doublon ni proposition qui ne déplace rien ; une seule « meilleure » proposition
    let mut seen = std::collections::HashSet::new();
    let mut res: Vec<MoveTarget> = vec![];
    for (d, why, best) in out {
        let k = d.to_string_lossy().to_lowercase();
        if !seen.insert(k) || plan(item, &d, libs, all).is_none() {
            continue;
        }
        res.push(MoveTarget { label: label_for(&d, libs), dir: d.to_string_lossy().into(), why, best });
    }
    let first_best = res.iter().position(|t| t.best);
    for (i, t) in res.iter_mut().enumerate() {
        t.best = Some(i) == first_best;
    }
    if let Some(i) = first_best {
        let t = res.remove(i);
        res.insert(0, t);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn lib(id: &str, p: &Path) -> Library {
        Library { id: id.into(), path: p.to_string_lossy().into(), kind: Kind::Movie, inbox: None }
    }
    fn movie(id: &str, path: &Path, genres: &[&str]) -> MediaItem {
        let mut m = MediaItem::default();
        m.id = id.into();
        m.kind = Kind::Movie;
        m.path = path.to_string_lossy().into();
        m.title = Some(id.into());
        m.tmdb_id = Some(1);
        m.genres = genres.iter().map(|s| s.to_string()).collect();
        m
    }

    #[test]
    fn proposes_the_kids_library_for_a_cartoon_and_moves_the_whole_folder() {
        let base = std::env::temp_dir().join(format!("mm-move-a-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (films, kids) = (base.join("films"), base.join("films_enfants"));
        let own = films.join("Cars (2006)");
        fs::create_dir_all(&own).unwrap();
        fs::create_dir_all(films.join("Comédie")).unwrap();
        fs::create_dir_all(kids.join("Animation")).unwrap();
        fs::write(own.join("Cars (2006).mkv"), b"v").unwrap();
        fs::write(own.join("Cars (2006).nfo"), b"n").unwrap();
        let libs = vec![lib("a", &films), lib("b", &kids)];
        crate::scanner::set_library_roots(&base, &libs);
        let m = movie("cars", &own.join("Cars (2006).mkv"), &["Animation", "Comédie"]);
        let all = vec![m.clone()];
        let ts = targets(&m, &libs, &all);
        assert!(ts[0].best && ts[0].dir.ends_with("Animation"), "{ts:?}");
        assert!(ts.iter().any(|x| x.dir.ends_with("Comédie")));
        let p = plan(&m, Path::new(&ts[0].dir), &libs, &all).unwrap();
        assert!(p.conflict.is_none());
        assert!(matches!(&p.ops[0], Op::Move { to, .. } if to.ends_with("Cars (2006)")), "le dossier entier part : {:?}", p.ops);
        // autre bibliothèque : l'aperçu prévient que tout sera copié
        assert_eq!(p.warnings.len(), 1, "{:?}", p.warnings);
        assert!(p.warnings[0].contains("copie complète"), "{:?}", p.warnings);
    }

    #[test]
    fn sizes_are_readable() {
        assert_eq!(size_label(16_100_000_000), "16 Go");
        assert_eq!(size_label(1_500_000_000), "1,5 Go");
        assert_eq!(size_label(700_000_000), "700 Mo");
    }

    #[test]
    fn a_movie_at_the_root_moves_with_its_files_only() {
        let base = std::env::temp_dir().join(format!("mm-move-b-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let films = base.join("films");
        fs::create_dir_all(films.join("Drame")).unwrap();
        fs::write(films.join("Film (2020).mkv"), b"v").unwrap();
        fs::write(films.join("Film (2020).fr.srt"), b"s").unwrap();
        fs::write(films.join("Autre (2019).mkv"), b"v").unwrap();
        let libs = vec![lib("a", &films)];
        crate::scanner::set_library_roots(&base, &libs);
        let m = movie("f", &films.join("Film (2020).mkv"), &["Drame"]);
        let p = plan(&m, &films.join("Drame"), &libs, &[m.clone()]).unwrap();
        let moved: Vec<String> = p.ops.iter().filter_map(|o| if let Op::Move { from, .. } = o { Some(from.clone()) } else { None }).collect();
        assert_eq!(moved.len(), 2, "{moved:?}");
        // même bibliothèque, même disque : simple renommage, aucune note
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        assert!(!moved.iter().any(|f| f.contains("Autre")));
        // déjà à la racine : la racine n'est pas proposée
        assert!(!targets(&m, &libs, &[m.clone()]).iter().any(|x| same_path(Path::new(&x.dir), &films)));
    }
}
