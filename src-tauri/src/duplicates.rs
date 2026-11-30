//! Doublons : le même film en plusieurs fichiers (même fiche TMDB) ou le même épisode en
//! plusieurs fichiers. La meilleure version est proposée « à garder » (définition, HDR, taille).
use crate::models::{Kind, MediaItem};
use crate::scanner::{belongs_to, dir_files, stem_of};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DupFile {
    pub item_id: String,
    pub path: String,
    pub size: u64,
    pub resolution: String,
    pub hdr: String,
    /// « WEBRip », « WEB-DL », « BluRay », « Remux » (d'après le nom du fichier) ou ""
    pub source: String,
    /// proposé à garder (le meilleur du groupe)
    pub keep: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DupGroup {
    pub key: String,
    pub title: String,
    /// « S01E02 » pour un épisode
    pub label: Option<String>,
    pub year: Option<u32>,
    pub poster_path: Option<String>,
    pub kind: Kind,
    pub files: Vec<DupFile>,
}

/// Définition inconnue (pas encore analysée, ou épisode jamais analysé) : avant une SD connue
/// (sinon un vieux .avi marqué « SD » serait gardé à la place du .mkv du même épisode).
fn rank(res: &str) -> u64 {
    match res {
        "4K" => 5,
        "1080p" => 4,
        "720p" => 3,
        "SD" => 1,
        _ => 2,
    }
}

/// Source d'après le nom du fichier : WEBRip < WEB-DL < BluRay < Remux.
pub fn source_of(path: &str) -> &'static str {
    let n = Path::new(path).file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default();
    let has = |w: &[&str]| w.iter().any(|x| n.contains(x));
    if has(&["remux"]) {
        "Remux"
    } else if has(&["bluray", "blu-ray", "bdrip", "brrip", "bd-rip"]) {
        "BluRay"
    } else if has(&["web-dl", "webdl"]) {
        "WEB-DL"
    } else if has(&["webrip", "web-rip"]) {
        "WEBRip"
    } else if has(&[".web.", " web ", "-web-", "_web_"]) {
        "WEB-DL"
    } else {
        ""
    }
}

fn source_rank(s: &str) -> u64 {
    match s {
        "WEBRip" => 1,
        "WEB-DL" => 2,
        "BluRay" => 3,
        "Remux" => 4,
        _ => 0,
    }
}

/// Du plus faible au meilleur : définition, puis source (720p WEBRip < … < 4K Remux), puis HDR, puis taille.
fn score(f: &DupFile) -> (u64, u64, u64, u64) {
    (rank(&f.resolution), source_rank(&f.source), (!f.hdr.is_empty()) as u64, f.size)
}

/// Le même fichier listé deux fois (deux bibliothèques qui se chevauchent, chemin écrit avec d'autres
/// majuscules, ou le même NAS par deux chemins « Z:\Films » et « \\NAS\video\Films ») n'est pas une
/// deuxième copie : sinon « supprimer l'une » effacerait la seule.
fn dedup_paths(files: &mut Vec<DupFile>) {
    let mut seen_paths = HashSet::new();
    let mut seen_ids = HashSet::new();
    files.retain(|f| {
        let p = Path::new(&f.path);
        let new_path = seen_paths.insert(crate::paths::norm(p));
        let new_id = crate::paths::file_id(p).is_none_or(|id| seen_ids.insert(id));
        new_path && new_id
    });
}

fn mark_best(files: &mut [DupFile]) {
    if let Some(best) = files.iter().enumerate().max_by_key(|(_, f)| score(f)).map(|(i, _)| i) {
        for (i, f) in files.iter_mut().enumerate() {
            f.keep = i == best;
        }
    }
}

pub fn find(items: &[MediaItem]) -> Vec<DupGroup> {
    let mut out = vec![];
    // films : même identifiant TMDB
    let mut by_id: HashMap<u64, Vec<&MediaItem>> = HashMap::new();
    for i in items.iter().filter(|i| i.kind == Kind::Movie && i.tmdb_kind != Some(Kind::Tv)) {
        if let Some(id) = i.tmdb_id {
            by_id.entry(id).or_default().push(i);
        }
    }
    for (id, list) in by_id.into_iter().filter(|(_, l)| l.len() > 1) {
        let mut files: Vec<DupFile> = list
            .iter()
            .map(|i| DupFile {
                item_id: i.id.clone(),
                path: i.path.clone(),
                size: i.size,
                resolution: i.media.as_ref().map(|m| m.resolution.clone()).unwrap_or_default(),
                hdr: i.media.as_ref().map(|m| m.hdr.clone()).unwrap_or_default(),
                source: source_of(&i.path).into(),
                keep: false,
            })
            .collect();
        dedup_paths(&mut files);
        if files.len() < 2 {
            continue;
        }
        mark_best(&mut files);
        let first = list[0];
        out.push(DupGroup {
            key: format!("m{id}"),
            title: first.title.clone().unwrap_or_else(|| first.guess_title.clone()),
            label: None,
            year: first.year,
            poster_path: first.poster_path.clone(),
            kind: Kind::Movie,
            files,
        });
    }
    // épisodes : même saison et même numéro dans une série
    for s in items.iter().filter(|i| i.kind == Kind::Tv) {
        let mut by_ep: HashMap<(u32, u32), Vec<&crate::models::Episode>> = HashMap::new();
        for e in &s.episodes {
            by_ep.entry((e.season, e.episode)).or_default().push(e);
        }
        for ((sn, en), eps) in by_ep.into_iter().filter(|(_, l)| l.len() > 1) {
            let mut files: Vec<DupFile> = eps
                .iter()
                .map(|e| {
                    let ext = Path::new(&e.path).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                    DupFile {
                        item_id: s.id.clone(),
                        path: e.path.clone(),
                        size: e.size,
                        // pas d'analyse par épisode : l'ancien format .avi passe après
                        resolution: if ext == "avi" { "SD".into() } else { String::new() },
                        hdr: String::new(),
                        source: source_of(&e.path).into(),
                        keep: false,
                    }
                })
                .collect();
            dedup_paths(&mut files);
            if files.len() < 2 {
                continue;
            }
            mark_best(&mut files);
            out.push(DupGroup {
                key: format!("e{}-{sn}-{en}", s.id),
                title: s.title.clone().unwrap_or_else(|| s.guess_title.clone()),
                label: Some(format!("S{sn:02}E{en:02}")),
                year: s.year,
                poster_path: s.poster_path.clone(),
                kind: Kind::Tv,
                files,
            });
        }
    }
    // les plus gros gains d'abord
    out.sort_by_key(|g| std::cmp::Reverse(g.files.iter().filter(|f| !f.keep).map(|f| f.size).sum::<u64>()));
    out
}

/// Chemins réellement supprimables : jamais toutes les copies d'un même groupe, et seulement
/// si au moins une copie gardée est encore bien sur le disque (sinon on effacerait la seule restante).
pub fn safe_to_delete(groups: &[DupGroup], wanted: &[String]) -> Vec<String> {
    safe_to_delete_with(groups, wanted, |p| Path::new(p).is_file(), |a, b| crate::paths::same_file(Path::new(a), Path::new(b)))
}

/// `same(a, b)` : même fichier physique (une copie gardée qui est en fait le fichier effacé ne compte pas).
fn safe_to_delete_with(groups: &[DupGroup], wanted: &[String], exists: impl Fn(&str) -> bool, same: impl Fn(&str, &str) -> bool) -> Vec<String> {
    let want: HashSet<String> = wanted.iter().map(|p| p.to_lowercase()).collect();
    let mut ok = vec![];
    for g in groups {
        let chosen: Vec<&DupFile> = g.files.iter().filter(|f| want.contains(&f.path.to_lowercase())).collect();
        let kept_on_disk = g
            .files
            .iter()
            .any(|f| !want.contains(&f.path.to_lowercase()) && exists(&f.path) && !chosen.iter().any(|c| same(&c.path, &f.path)));
        if !chosen.is_empty() && chosen.len() < g.files.len() && kept_on_disk {
            ok.extend(chosen.iter().map(|f| f.path.clone()));
        }
    }
    ok
}

/// Fichiers associés à `video` dans la liste `files` de son dossier (NFO, images, sous-titres,
/// bande-annonce), sans la vidéo elle-même. Si une autre copie porte le même nom avec une autre
/// extension (« Film.mkv » et « Film.mp4 »), ces fichiers sont communs aux deux : aucun n'est renvoyé,
/// et l'autre copie n'est jamais comptée comme compagnon.
pub(crate) fn sidecars(video: &Path, files: &[String]) -> Vec<String> {
    let stem = stem_of(video);
    let name = video.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let twin = files.iter().any(|f| {
        f.to_lowercase() != name && crate::parse::is_video(Path::new(f)) && stem_of(Path::new(f)).to_lowercase() == stem.to_lowercase()
    });
    if twin || stem.is_empty() {
        return vec![];
    }
    files.iter().filter(|f| f.to_lowercase() != name && belongs_to(f, &stem, files)).cloned().collect()
}

/// Supprime une vidéo et ses fichiers associés (NFO, images, sous-titres du même nom).
pub fn delete_with_sidecars(video: &Path) -> std::io::Result<u64> {
    let dir = video.parent().ok_or_else(|| std::io::Error::other(tr!("chemin invalide", "invalid path")))?;
    let files = dir_files(dir);
    let size = std::fs::metadata(video).map(|m| m.len()).unwrap_or(0);
    std::fs::remove_file(video)?;
    crate::trash::purge_nas_copy(video);
    for f in sidecars(video, &files) {
        let p = dir.join(f);
        if std::fs::remove_file(&p).is_ok() {
            crate::trash::purge_nas_copy(&p);
        }
    }
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::MediaInfo;

    fn movie(id: &str, path: &str, size: u64, res: &str) -> MediaItem {
        MediaItem {
            id: id.into(),
            kind: Kind::Movie,
            tmdb_id: Some(42),
            title: Some("Chasse gardée".into()),
            path: path.into(),
            size,
            media: Some(MediaInfo { resolution: res.into(), ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn source_breaks_ties() {
        let items = vec![
            movie("a", r"Y:\Films\Film.2020.1080p.WEB-DL.mkv", 9_000, "1080p"),
            movie("b", r"Y:\Films\Comédie\Film.2020.1080p.BluRay.x264.mkv", 6_000, "1080p"),
            movie("c", r"Y:\Films\Film.2020.720p.BluRay.mkv", 4_000, "720p"),
        ];
        let g = find(&items);
        let keep: Vec<&str> = g[0].files.iter().filter(|f| f.keep).map(|f| f.item_id.as_str()).collect();
        assert_eq!(keep, vec!["b"], "1080p BluRay > 1080p WEB-DL (même plus petit) > 720p BluRay");
        assert_eq!(source_of(r"X\Film.2160p.REMUX.mkv"), "Remux");
        assert_eq!(source_of(r"X\Film.1080p.WEBRip.mkv"), "WEBRip");
        assert_eq!(source_of(r"X\Film (2020).mkv"), "");
    }

    #[test]
    fn deleting_a_copy_keeps_the_twin_and_its_files() {
        let files: Vec<String> = ["Film.mkv", "Film.mp4", "Film.nfo", "Film-poster.jpg", "Film.fr.srt", "Film 2.mkv", "Film 2.nfo"].iter().map(|s| s.to_string()).collect();
        // même nom, autre extension : rien d'autre n'est effacé (ni l'autre copie, ni la NFO commune)
        assert!(sidecars(Path::new(r"Y:\Films\Film.mp4"), &files).is_empty());
        let solo: Vec<String> = ["Film.mkv", "Film.nfo", "Film-trailer.mp4", "Film.fr.srt", "Film 2.mkv", "Film 2.nfo"].iter().map(|s| s.to_string()).collect();
        let mut s = sidecars(Path::new(r"Y:\Films\Film.mkv"), &solo);
        s.sort();
        assert_eq!(s, vec!["Film-trailer.mp4", "Film.fr.srt", "Film.nfo"], "la bande-annonce suit son film");

        let dir = std::env::temp_dir().join(format!("mm-dups-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in &files {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        delete_with_sidecars(&dir.join("Film.mp4")).unwrap();
        assert!(!dir.join("Film.mp4").exists());
        for f in ["Film.mkv", "Film.nfo", "Film-poster.jpg", "Film.fr.srt", "Film 2.mkv"] {
            assert!(dir.join(f).exists(), "{f} gardé");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_best_and_never_all() {
        let items = vec![movie("a", r"Y:\Films\Chasse gardée (2023).mkv", 2_000, "720p"), movie("b", r"Y:\Films\Comédie\CG\Chasse Gardée (2023).mkv", 9_000, "1080p")];
        let g = find(&items);
        assert_eq!(g.len(), 1);
        let keep: Vec<&str> = g[0].files.iter().filter(|f| f.keep).map(|f| f.item_id.as_str()).collect();
        assert_eq!(keep, vec!["b"]);
        let all: Vec<String> = g[0].files.iter().map(|f| f.path.clone()).collect();
        assert!(safe_to_delete_with(&g, &all, |_| true, |a, b| a == b).is_empty(), "jamais toutes les copies");
        let one = [r"Y:\Films\Chasse gardée (2023).mkv".to_string()];
        assert_eq!(safe_to_delete_with(&g, &one, |_| true, |a, b| a == b).len(), 1);
        // la copie gardée a disparu du disque entre-temps : rien n'est effacé
        assert!(safe_to_delete_with(&g, &one, |_| false, |a, b| a == b).is_empty());
    }

    #[test]
    fn same_file_seen_twice_is_not_a_duplicate() {
        // deux bibliothèques qui se chevauchent : le même fichier, écrit avec d'autres majuscules
        let items = vec![movie("a", r"Y:\Films\Heat (1995).mkv", 2_000, "1080p"), movie("b", r"y:\films\HEAT (1995).mkv", 2_000, "1080p")];
        assert!(find(&items).is_empty());
        let mut show = MediaItem { id: "s".into(), kind: Kind::Tv, ..Default::default() };
        for p in [r"Y:\Séries\Lupin\S01E01.mkv", r"Y:\Séries\Lupin\s01e01.mkv"] {
            show.episodes.push(crate::models::Episode { season: 1, episode: 1, path: p.into(), ..Default::default() });
        }
        assert!(find(&[show]).is_empty());
    }

    #[test]
    fn same_physical_file_through_two_paths_is_never_a_duplicate() {
        // « Z:\Films » et « \\NAS\video\Films » : simulé par « Films\..\Films »
        let dir = std::env::temp_dir().join(format!("mm-dups-id-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Films")).unwrap();
        let a = dir.join("Films").join("Heat (1995).mkv");
        std::fs::write(&a, b"x").unwrap();
        let b = dir.join("Films").join("..").join("Films").join("Heat (1995).mkv");
        let items = vec![movie("a", &a.to_string_lossy(), 2_000, "1080p"), movie("b", &b.to_string_lossy(), 2_000, "1080p")];
        assert!(find(&items).is_empty(), "un seul fichier sur le disque");
        // groupe ancien (calculé avant) : la « copie gardée » est le fichier lui-même, rien n'est effacé
        let g = vec![DupGroup {
            key: "m42".into(), title: "Heat".into(), label: None, year: None, poster_path: None, kind: Kind::Movie,
            files: items.iter().map(|i| DupFile { item_id: i.id.clone(), path: i.path.clone(), size: 1, resolution: String::new(), hdr: String::new(), source: String::new(), keep: false }).collect(),
        }];
        assert!(safe_to_delete(&g, &[a.to_string_lossy().to_string()]).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
