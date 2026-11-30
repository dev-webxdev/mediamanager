//! Fichiers « orphelins » : une vidéo renommée à la main (Explorateur…) laisse derrière elle sa fiche NFO,
//! sa miniature et ses sous-titres avec l'ancien nom. On les renomme pour qu'ils suivent la vidéo.
//! Prudent : un orphelin n'est rattaché que s'il n'y a qu'une vidéo possible (même épisode SxxEyy,
//! ou seul film du dossier avec un titre proche), et rien n'est jamais écrasé.
use crate::parse;
use crate::scanner::belongs_to;
use std::collections::HashSet;
use std::path::Path;

const IMG: &[&str] = &["poster", "fanart", "landscape", "logo", "thumb", "banner", "clearart", "disc", "clearlogo", "trailer"];
const KNOWN: &[&str] = &["nfo", "jpg", "jpeg", "png", "webp"];
const FLAGS: &[&str] = &["forced", "sdh", "cc", "hi", "default", "full"];
const GENERIC: &[&str] = &["movie", "poster", "fanart", "folder", "cover", "landscape", "clearlogo", "logo", "banner", "tvshow", "thumb", "disc", "clearart", "backdrop", "thumbs"];

/// "Nom - S01E01-thumb.jpg" → ("Nom - S01E01", "-thumb.jpg") ; "Nom.fr.forced.srt" → ("Nom", ".fr.forced.srt").
fn split(file: &str) -> Option<(String, String)> {
    let (rest, ext) = file.rsplit_once('.')?;
    let ext_l = ext.to_lowercase();
    let sub = parse::SUB_EXT.contains(&ext_l.as_str());
    if !sub && !KNOWN.contains(&ext_l.as_str()) {
        return None;
    }
    if let Some((b, img)) = rest.rsplit_once('-') {
        if IMG.contains(&img.to_lowercase().as_str()) && !b.is_empty() {
            return Some((b.to_string(), file[b.len()..].to_string()));
        }
    }
    let mut base = rest;
    if sub {
        // langue et options : ".fr", ".fre", ".forced"… (au plus 3)
        for _ in 0..3 {
            match base.rsplit_once('.') {
                Some((b, p)) if !b.is_empty() && ((p.len() <= 3 && p.chars().all(|c| c.is_ascii_alphabetic())) || FLAGS.contains(&p.to_lowercase().as_str())) => base = b,
                _ => break,
            }
        }
    }
    Some((base.to_string(), file[base.len()..].to_string()))
}

fn generic(base: &str) -> bool {
    let b = base.to_lowercase();
    GENERIC.contains(&b.as_str()) || b.starts_with("season") || b.starts_with("specials")
}

fn episode_of(name: &str) -> Option<(u32, u32)> {
    parse::parse_episode(Path::new(&format!("{name}.mkv"))).map(|(s, e, _)| (s, e))
}

/// Renommages à faire dans un dossier (ancien nom → nouveau nom), d'après la liste de ses fichiers.
pub fn plan(files: &[String]) -> Vec<(String, String)> {
    let videos: Vec<&String> = files.iter().filter(|f| parse::is_video(Path::new(f.as_str()))).collect();
    if videos.is_empty() {
        return vec![];
    }
    let stems: Vec<String> = videos.iter().map(|v| Path::new(v.as_str()).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()).collect();
    let taken: HashSet<String> = files.iter().map(|f| f.to_lowercase()).collect();
    let mut used = HashSet::new();
    let mut out = vec![];
    for f in files {
        if parse::is_video(Path::new(f.as_str())) || stems.iter().any(|s| belongs_to(f, s, files)) {
            continue;
        }
        let Some((base, suffix)) = split(f) else { continue };
        if generic(&base) {
            continue;
        }
        let target_stem = match episode_of(&base) {
            Some(code) => {
                let hits: Vec<&String> = stems.iter().filter(|s| episode_of(s) == Some(code)).collect();
                match hits.as_slice() {
                    [one] => (*one).clone(),
                    _ => continue,
                }
            }
            None => {
                // film : seule vidéo du dossier, pas un épisode, et même film (titre proche ou même année)
                let [one] = stems.as_slice() else { continue };
                if episode_of(one).is_some() {
                    continue;
                }
                let (ta, ya) = parse::clean_title(&base);
                let (tb, yb) = parse::clean_title(one);
                let same_year = ya.is_some() && ya == yb;
                // deux années différentes : un autre film (« Cars 2 (2011).nfo » à côté de « Cars (2006).mkv »)
                if ya.is_some() && yb.is_some() && ya != yb {
                    continue;
                }
                if !(parse::similarity(&ta, &tb) >= 0.6 || (same_year && parse::similarity(&ta, &tb) >= 0.3)) {
                    continue;
                }
                one.clone()
            }
        };
        let to = format!("{target_stem}{suffix}");
        let key = to.to_lowercase();
        if taken.contains(&key) || !used.insert(key) {
            continue;
        }
        out.push((f.clone(), to));
    }
    out
}

/// Applique `plan` dans `dir`. Renvoie les renommages réussis.
pub fn reattach(dir: &Path, files: &[String]) -> Vec<(String, String)> {
    plan(files)
        .into_iter()
        .filter(|(from, to)| {
            let dest = dir.join(to);
            !dest.exists() && std::fs::rename(dir.join(from), &dest).is_ok()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: &[&str]) -> Vec<String> {
        x.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn episode_renamed_by_hand() {
        let files = v(&[
            "Lupin - S01E01 - Le Collier.mkv",
            "Lupin.S01E01.720p.nfo",
            "Lupin.S01E01.720p-thumb.jpg",
            "Lupin.S01E01.720p.fr.forced.srt",
            "Lupin - S01E02.mkv",
            "Lupin - S01E02.nfo",
            "season01-poster.jpg",
            "tvshow.nfo",
        ]);
        let mut p = plan(&files);
        p.sort();
        assert_eq!(p, vec![
            ("Lupin.S01E01.720p-thumb.jpg".to_string(), "Lupin - S01E01 - Le Collier-thumb.jpg".to_string()),
            ("Lupin.S01E01.720p.fr.forced.srt".to_string(), "Lupin - S01E01 - Le Collier.fr.forced.srt".to_string()),
            ("Lupin.S01E01.720p.nfo".to_string(), "Lupin - S01E01 - Le Collier.nfo".to_string()),
        ]);
    }

    #[test]
    fn movie_renamed_by_hand() {
        let files = v(&["Cars (2006).mkv", "Cars.2006.1080p.BluRay.nfo", "Cars.2006.1080p.BluRay-poster.jpg", "poster.jpg", "movie.nfo"]);
        assert_eq!(plan(&files).len(), 2);
        // autre film, ou déjà une fiche au bon nom : on ne touche à rien
        assert!(plan(&v(&["Cars (2006).mkv", "Titanic (1997).nfo"])).is_empty());
        // titre proche mais autre année : la fiche d'une suite n'est pas rattachée
        assert!(plan(&v(&["Cars (2006).mkv", "Cars 2 (2011).nfo", "Cars 2 (2011)-poster.jpg"])).is_empty());
        assert!(plan(&v(&["Cars (2006).mkv", "Cars (2006).nfo", "Cars.2006.nfo"])).is_empty());
        // deux films dans le dossier : trop incertain
        assert!(plan(&v(&["Cars (2006).mkv", "Cars 2 (2011).mkv", "Cars.2006.nfo"])).is_empty());
    }

    #[test]
    fn renames_on_disk() {
        let dir = std::env::temp_dir().join(format!("mm-orphans-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["Show - S02E03.mkv", "old name S02E03.nfo"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let done = reattach(&dir, &crate::scanner::dir_files(&dir));
        assert_eq!(done.len(), 1);
        assert!(dir.join("Show - S02E03.nfo").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod dry_run {
    /// `MM_DRY=Y:\Films cargo test dry_run -- --ignored --nocapture` : liste sans rien renommer.
    #[test]
    #[ignore]
    fn dry_run() {
        let Ok(root) = std::env::var("MM_DRY") else { return };
        let mut stack = vec![std::path::PathBuf::from(root)];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            let mut files = vec![];
            for e in rd.flatten() {
                if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    if !crate::parse::is_ignored_dir(&e.file_name().to_string_lossy()) {
                        stack.push(e.path());
                    }
                } else {
                    files.push(e.file_name().to_string_lossy().to_string());
                }
            }
            for (a, b) in super::plan(&files) {
                println!("DRY {} :: {a} -> {b}", d.display());
            }
        }
    }
}

// ───────────── Bandes-annonces perdues à la racine d'une bibliothèque de films ─────────────
// Un film rangé (dossier de genre, dossier « Titre (année) ») par une ancienne version laissait parfois sa
// bande-annonce « Ancien nom-trailer.mp4 » à la racine : on la remet à côté de son film, s'il n'y a aucun doute.

/// Première année plausible écrite dans un nom, même collée à des lettres (« Galaxy.2014ity.farm » → 2014).
fn loose_year(name: &str) -> Option<u32> {
    let b = name.as_bytes();
    (0..b.len().saturating_sub(3)).find_map(|i| {
        let prev_digit = i > 0 && b[i - 1].is_ascii_digit();
        let s = std::str::from_utf8(&b[i..i + 4]).ok()?;
        let next_digit = b.get(i + 4).is_some_and(|c| c.is_ascii_digit());
        let y: u32 = s.parse().ok()?;
        (!prev_digit && !next_digit && (1920..=2100).contains(&y)).then_some(y)
    })
}

/// Dernière position de `needle` (ASCII) dans `hay`, sans casse ; toujours une limite de caractère.
fn rfind_ascii_ci(hay: &str, needle: &str) -> Option<usize> {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    (0..=h.len().checked_sub(n.len())?).rev().find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

/// (fichier de la racine, chemin d'arrivée) pour chaque bande-annonce perdue dont le film est sûr.
/// `root_files` : fichiers posés à la racine ; `movies` : les films de cette bibliothèque.
pub fn lost_trailers(root_files: &[String], movies: &[&crate::models::MediaItem]) -> Vec<(String, std::path::PathBuf)> {
    let root_stems: Vec<String> = root_files
        .iter()
        .filter(|f| parse::is_video(Path::new(f.as_str())) && !f.to_lowercase().contains("-trailer."))
        .map(|f| crate::scanner::stem_of(Path::new(f)).to_lowercase())
        .collect();
    let mut out = vec![];
    let mut used = HashSet::new();
    for f in root_files {
        // cherché sans casse dans le nom d'origine : la position sert à le découper (une minuscule
        // peut changer de longueur, « İ » → « i̇ »)
        let Some(pos) = rfind_ascii_ci(f, "-trailer.") else { continue };
        let ext = &f[pos + "-trailer.".len()..];
        if !parse::is_video(Path::new(f.as_str())) || ext.contains('.') {
            continue; // reste de téléchargement (« .mp4.part »…)
        }
        let stem = &f[..pos];
        // son film est encore là, à côté : rien à faire
        if root_stems.iter().any(|s| *s == stem.to_lowercase()) {
            continue;
        }
        let (title, year) = parse::clean_title(stem);
        let year = year.or_else(|| loose_year(stem));
        let mut scored: Vec<(f32, &crate::models::MediaItem)> = movies
            .iter()
            .filter(|m| m.kind == crate::models::Kind::Movie)
            .filter(|m| year.is_none() || m.year.is_none() || m.year == year)
            .map(|m| {
                let s = [m.title.as_deref(), m.original_title.as_deref(), Some(m.guess_title.as_str())]
                    .into_iter()
                    .flatten()
                    .map(|t| parse::similarity(&title, t))
                    .fold(0.0f32, f32::max);
                (s, *m)
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        let need = if year.is_some() { 0.5 } else { 0.8 };
        let Some(&(best, movie)) = scored.first() else { continue };
        // un seul film possible : assez proche, et nettement devant le suivant
        if best < need || scored.get(1).is_some_and(|(s2, _)| best - s2 < 0.15) {
            continue;
        }
        let video = Path::new(&movie.path);
        let Some(dir) = video.parent() else { continue };
        let to = dir.join(format!("{}-trailer.{ext}", crate::scanner::stem_of(video)));
        if used.insert(to.to_string_lossy().to_lowercase()) {
            out.push((f.clone(), to));
        }
    }
    out
}

#[cfg(test)]
mod lost_trailer_tests {
    use super::*;
    use crate::models::{Kind, MediaItem};

    fn movie(title: &str, original: &str, year: u32, path: &str) -> MediaItem {
        MediaItem { kind: Kind::Movie, title: Some(title.into()), original_title: Some(original.into()), year: Some(year), path: path.into(), ..Default::default() }
    }

    #[test]
    fn trailers_left_at_the_root_find_their_movie() {
        let movies = [
            movie("Les Animaux fantastiques : Les Secrets de Dumbledore", "Fantastic Beasts: The Secrets of Dumbledore", 2022, r"Z:\films\Fantastique\Les Animaux fantastiques\Les Animaux fantastiques - Les Secrets de Dumbledore (2022).mkv"),
            movie("Les Gardiens de la Galaxie", "Guardians of the Galaxy", 2014, r"Z:\films\Action\Les Gardiens de la Galaxie\Les Gardiens de la Galaxie (2014).mkv"),
            movie("Les Gardiens de la Galaxie Vol. 2", "Guardians of the Galaxy Vol. 2", 2017, r"Z:\films\Action\Les Gardiens de la Galaxie\Les Gardiens de la Galaxie Vol. 2 (2017).mkv"),
            movie("Les Gardiens de la Galaxie : Volume 3", "Guardians of the Galaxy Vol. 3", 2023, r"Z:\films\Action\Les Gardiens de la Galaxie\Les Gardiens de la Galaxie - Volume 3 (2023).mkv"),
        ];
        let refs: Vec<&MediaItem> = movies.iter().collect();
        let files = vec![
            "Fantastic beasts_The_Secrets_of_Dumbledore_(2022)_MULTi_VFF_2160p_10bit_4KLight_DOLBY_VISION_BluRay_DDP_7.1_x265-Wawacity.surf-trailer.mp4".to_string(),
            "Guardians.of.the.Galaxy.2014ity.farm-trailer.mp4".to_string(),
            "Film inconnu (1999)-trailer.mp4".to_string(),
            "Autre.Film.2020-trailer.mp4.part".to_string(),
        ];
        let got = lost_trailers(&files, &refs);
        let to: Vec<String> = got.iter().map(|(_, p)| p.to_string_lossy().to_string()).collect();
        assert_eq!(to, vec![
            r"Z:\films\Fantastique\Les Animaux fantastiques\Les Animaux fantastiques - Les Secrets de Dumbledore (2022)-trailer.mp4".to_string(),
            r"Z:\films\Action\Les Gardiens de la Galaxie\Les Gardiens de la Galaxie (2014)-trailer.mp4".to_string(),
        ], "{got:?}");
    }

    #[test]
    fn a_trailer_next_to_its_movie_or_ambiguous_is_left_alone() {
        let movies = [
            movie("Dune", "Dune", 1984, r"Z:\films\SF\Dune (1984).mkv"),
            movie("Dune", "Dune", 2021, r"Z:\films\SF\Dune (2021).mkv"),
        ];
        let refs: Vec<&MediaItem> = movies.iter().collect();
        let files = vec!["Heat (1995).mkv".into(), "Heat (1995)-trailer.mp4".into(), "Dune-trailer.mp4".into()];
        assert!(lost_trailers(&files, &refs).is_empty(), "film à côté, ou deux « Dune » sans année : on ne devine pas");
        let one = vec!["Dune.2021.MULTi-trailer.mp4".to_string()];
        assert_eq!(lost_trailers(&one, &refs).len(), 1, "avec l'année, plus de doute");
        assert_eq!(loose_year("Galaxy.2014ity.farm"), Some(2014));
        assert_eq!(loose_year("x265-12345"), None);
    }

    #[test]
    fn letters_that_change_length_in_lowercase_do_not_panic() {
        let movies = [movie("İstanbul", "İstanbul", 2020, r"Z:\films\İstanbul (2020)\İstanbul (2020).mkv")];
        let refs: Vec<&MediaItem> = movies.iter().collect();
        let files = vec!["İİİİ İstanbul (2020)-Trailer.mp4".to_string(), "\u{212A}\u{212A}-trailer.mkv".to_string()];
        let got = lost_trailers(&files, &refs);
        assert!(got.iter().all(|(_, p)| p.to_string_lossy().ends_with("-trailer.mp4")), "{got:?}");
        assert_eq!(rfind_ascii_ci("İİ a-TRAILER.mp4", "-trailer."), Some(6));
        assert_eq!(rfind_ascii_ci("ab", "-trailer."), None);
    }
}
