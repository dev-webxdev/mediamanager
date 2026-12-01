//! Déduction titre / année / saison / épisode à partir des noms de fichiers.
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

pub const VIDEO_EXT: &[&str] = &[
    "mkv", "mp4", "avi", "m4v", "mov", "wmv", "ts", "m2ts", "webm", "mpg", "mpeg", "flv", "vob", "divx",
];
pub const SUB_EXT: &[&str] = &["srt", "ass", "ssa", "sub", "vtt", "idx", "sup"];

const IGNORED_DIRS: &[&str] = &[
    "extras", "extra", "featurettes", "behind the scenes", "deleted scenes", "trailers", "trailer",
    "samples", "sample", "bonus", "interviews", "shorts", "scenes", "@eadir", "$recycle.bin",
    "system volume information", ".actors",
];

static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b((?:19|20)\d{2})\b").unwrap());
static JUNK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(2160p|1080p|1080i|720p|576p|480p|4k|uhd|hdr10\+?|hdr|dv|dolby ?vision|bluray|blu-ray|bdrip|brrip|bdremux|remux|webrip|web-dl|webdl|web|hdtv|hdrip|dvdrip|dvdscr|dvd|tvrip|x264|x265|h ?264|h ?265|hevc|avc|xvid|divx|10bit|8bit|aac|ac3|eac3|dd5|ddp5|dts|truehd|atmos|french|truefrench|vostfr|vost|multi|multi ?vf2?|vff|vfq|vfi|vf2?|subfrench|fansub|proper|repack|extended|remastered|unrated|uncut|imax|limited|internal|complete|integrale|intégrale|director'?s ?cut|custom|hc|nf|amzn|dsnp|hmax|atvp)\b",
    )
    .unwrap()
});
static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]*\]|\{[^}]*\}").unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
// groupe final répété : « S01E01E02E03 » garde le DERNIER épisode comme fin
// « S01E01-02 » (fin sans « E ») accepté aussi ; « S01E01-720p » n'est pas une fin d'épisode
static SXE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bs(\d{1,2})[ ._-]?e(\d{1,3})(?:[ ._-]?-?[ ._-]?e(\d{1,3}))*(?:-(\d{1,3})\b)?").unwrap()
});
static NXN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(\d{1,2})x(\d{2,3})\b").unwrap());
static SEASON_DIR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:season|saison|series|s)[ ._-]*(\d{1,2})\b").unwrap());
static SPECIALS_DIR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(specials?|sp[ée]ciaux)$").unwrap());
static EP_ONLY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:\b|_)(?:e|ep|episode|épisode)[ ._-]?(\d{1,3})\b").unwrap());
static LEAD_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{1,3})(?:[ ._-]|$)").unwrap());
// Anime : « [SubsPlease] Titre - 12 (1080p) [A1B2C3D4] », « Titre - 1071 », « Titre - 12v2 », « Titre - 05 VOSTFR ».
// Groupes de release en tête retirés ; n° de 1 à 4 chiffres, jamais une année (1950-2099).
static LEAD_TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:\[[^\]]*\]\s*)+").unwrap());
static PARENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\([^)]*\)").unwrap());
static ANIME_EP: LazyLock<Regex> = LazyLock::new(|| {
    let n = r"(?:\d{1,3}|0\d{3}|1[0-8]\d{2}|19[0-4]\d|2[1-9]\d{2}|[3-9]\d{3})";
    Regex::new(&format!(r"(?i)^(.*?\S)\s+-\s+(?:ep?\s?)?({n})(?:v\d)?(?:\s*-\s*({n})(?:v\d)?)?(?:\s|$)")).unwrap()
});
// saison écrite juste avant le n° : « Titre S2 - 05 », « Titre Season 2 - 05 », « Titre 2nd Season - 05 »
static SEASON_TAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|\s)(?:s(\d{1,2})|(?:season|saison)\s*(\d{1,2})|(\d{1,2})(?:st|nd|rd|th|e|ème|eme)\s+(?:season|saison))$").unwrap()
});

pub fn is_video(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| VIDEO_EXT.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn is_ignored_dir(name: &str) -> bool {
    let n = name.to_lowercase();
    // « Film (2000).mm-part » : dossier en cours de copie par l'appli, jamais lu
    n.starts_with('.') || IGNORED_DIRS.contains(&n.as_str()) || crate::util::is_part_name(&n)
}

/// Dossier de saison (« Season 01 », « Saison 2 », « S03 », « Specials »).
pub fn is_season_dir(name: &str) -> bool {
    SEASON_DIR.is_match(name) || SPECIALS_DIR.is_match(name)
}

pub fn is_sample(p: &Path, size: u64) -> bool {
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
    (is_extra_name(&stem) && size < 400 * 1024 * 1024) || stem.ends_with("-trailer")
}

/// Nom d'extrait / de bande-annonce (« Film-sample », « Film (2010) Trailer »…). Le mot doit venir
/// APRÈS le titre : « Trailer Park Boys S01E01 » ou « The Sample (2020) » sont de vrais fichiers.
pub fn is_extra_name(stem: &str) -> bool {
    let l = stem.to_lowercase();
    // dernière occurrence : « Trailer.Park.Boys.S01E02.sample » est bien un extrait
    let Some(pos) = ["sample", "trailer", "bande-annonce"].iter().filter_map(|k| l.rfind(k)).max() else { return false };
    // séparateurs ASCII remplacés par un espace : les positions ne bougent pas
    let s = l.replace(['_', '.'], " ");
    let marker = SXE
        .find(&s)
        .or_else(|| NXN.find(&s))
        .map(|m| m.start())
        .or_else(|| YEAR.find_iter(&s).filter(|m| m.start() > 0).last().map(|m| m.start()));
    !marker.is_some_and(|m| pos < m)
}

/// Année au-delà de laquelle un nombre n'est pas une date de sortie (« Blade Runner 2049 » sans année)
fn max_year() -> u32 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    (1970 + now / 31_556_952) as u32 + 3
}

/// Termes techniques qui sont aussi des mots courants de titres (« The French Dispatch »,
/// « The Complete Works ») : ils ne coupent le titre que s'ils sont suivis d'un autre terme
/// technique, de l'année ou de la fin du nom.
fn ambiguous_junk(w: &str) -> bool {
    matches!(
        w.to_lowercase().as_str(),
        "french" | "web" | "complete" | "limited" | "internal" | "proper" | "extended" | "remastered" | "unrated" | "uncut"
            | "custom" | "imax" | "hc" | "dv" | "nf" | "multi" | "integrale" | "intégrale"
    )
}

/// "The.Matrix.1999.1080p.BluRay.x264" -> ("The Matrix", Some(1999))
pub fn clean_title(raw: &str) -> (String, Option<u32>) {
    // [1080p] / [YTS] sont retirés, mais « The Walking Dead [Daryl Dixon] » garde le nom du spin-off :
    // contenu gardé s'il contient plusieurs mots et aucun terme technique
    let mut s = BRACKETS
        .replace_all(raw, |c: &regex::Captures| {
            let inner = c[0][1..c[0].len() - 1].trim().to_string();
            if inner.contains(' ') && !JUNK.is_match(&inner) && !YEAR.is_match(&inner) && inner.chars().any(|ch| ch.is_alphabetic()) {
                format!(" {inner} ")
            } else {
                " ".to_string()
            }
        })
        .to_string();
    // remplace les séparateurs, sauf les points d'acronymes du type "S.W.A.T"
    s = s.replace(['_', '.'], " ");
    let mut cut = s.len();
    let mut year = None;
    // Dernière année plausible qui n'est pas au tout début (ex: "2012 (2009)")
    for m in YEAR.captures_iter(&s) {
        let g = m.get(1).unwrap();
        if g.start() == 0 {
            continue;
        }
        if let Ok(y) = g.as_str().parse::<u32>() {
            if (1900..=max_year()).contains(&y) {
                year = Some(y);
                cut = g.start();
            }
        }
    }
    let junk: Vec<regex::Match> = JUNK.find_iter(&s).collect();
    for (i, m) in junk.iter().enumerate() {
        if m.start() >= cut {
            break;
        }
        if m.start() == 0 {
            continue;
        }
        if ambiguous_junk(m.as_str()) {
            // suivi seulement de séparateurs, puis d'un terme technique / de l'année / de la fin ?
            let rest = &s[m.end()..];
            let after = m.end() + rest.len() - rest.trim_start_matches(|c: char| c.is_whitespace() || "-()[],+".contains(c)).len();
            let next_junk = junk.get(i + 1).is_some_and(|n| n.start() == after);
            if after < cut && !next_junk {
                continue;
            }
        }
        cut = m.start();
        break;
    }
    let mut t = s[..cut].to_string();
    t = t.replace(['(', ')', '[', ']'], " ");
    let t = SPACES.replace_all(&t, " ");
    let t = t.trim_matches(|c: char| c.is_whitespace() || c == '-' || c == ',' || c == '+');
    (t.to_string(), year)
}

pub fn guess_movie(video: &Path, alone_in_folder: bool) -> (String, Option<u32>) {
    let stem = video.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let (ft, fy) = clean_title(stem);
    if alone_in_folder {
        if let Some(folder) = video.parent().and_then(|p| p.file_name()).and_then(|s| s.to_str()) {
            let (dt, dy) = clean_title(folder);
            // Le dossier est souvent plus propre que le fichier
            if !dt.is_empty() && (ft.is_empty() || (dy.is_some() && fy.is_none()) || ft.len() <= 3) {
                return (dt, dy);
            }
        }
    }
    if ft.is_empty() {
        return (stem.to_string(), fy);
    }
    (ft, fy)
}

/// D'où vient la saison d'un épisode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeasonFrom {
    /// écrite dans le nom du fichier (S01E02, 1x02, « Titre S2 - 05 »…)
    Name,
    /// dossier parent « Season 2 » / « Specials »
    Folder,
    /// nulle part : saison 1 supposée (« One Piece - 1071 », « Titre E12 »)
    Default,
}

/// Saison / épisode lus dans un nom de fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EpNum {
    pub season: u32,
    pub episode: u32,
    /// dernier épisode d'un fichier double (S01E01E02)
    pub end: Option<u32>,
    pub from: SeasonFrom,
}

impl EpNum {
    /// saison absente du nom : le n° peut être une numérotation absolue (anime), à convertir avec TMDB
    pub fn implicit(&self) -> bool {
        self.from != SeasonFrom::Name
    }
}

/// Nom d'anime « [Groupe] Titre - 12v2 (1080p) [CRC] » → (titre brut, saison écrite, épisode, fin).
/// Seulement le motif « Titre - NN » : à n'utiliser que pour une bibliothèque de séries.
fn anime_parts(stem: &str) -> Option<(String, Option<u32>, u32, Option<u32>)> {
    let s = LEAD_TAGS.replace(stem, "");
    // [1080p] [CRC32] (1080p) retirés ; « (2019) » gardé pour l'année de la série
    let s = BRACKETS.replace_all(&s, " ");
    let s = PARENS.replace_all(&s, |c: &regex::Captures| if YEAR.is_match(&c[0]) { c[0].to_string() } else { " ".to_string() });
    let s = SPACES.replace_all(s.trim(), " ");
    let c = ANIME_EP.captures(&s)?;
    let e: u32 = c[2].parse().ok()?;
    let end = c.get(3).and_then(|m| m.as_str().parse::<u32>().ok()).filter(|x| *x > e);
    let mut title = c[1].trim().to_string();
    let mut season = None;
    if let Some(sc) = SEASON_TAIL.captures(&title) {
        season = sc.iter().skip(1).flatten().next().and_then(|m| m.as_str().parse::<u32>().ok());
        title = title[..sc.get(0)?.start()].trim().trim_end_matches(['-', ' ']).to_string();
    }
    Some((title, season, e, end))
}

/// Saison / épisode / fin d'épisode (double épisode), avec l'origine de la saison.
/// Réservé aux bibliothèques de séries (le motif anime « Titre - 12 » n'est pas cherché dans les films).
pub fn parse_episode_info(video: &Path) -> Option<EpNum> {
    // « The_Walking_Dead_-_S10E17 » : les _ servent de séparateurs (sinon S10E17 n'est pas un mot à part)
    let stem_owned = video.file_stem().and_then(|s| s.to_str()).unwrap_or("").replace('_', " ");
    let stem = stem_owned.as_str();
    let named = |season, episode, end| Some(EpNum { season, episode, end, from: SeasonFrom::Name });
    if let Some(c) = SXE.captures(stem) {
        let s = c[1].parse().ok()?;
        let e = c[2].parse().ok()?;
        let end = c.get(3).and_then(|m| m.as_str().parse::<u32>().ok()).filter(|x| *x > e);
        // « S01E01-02 » : fin sans « E », acceptée seulement si proche (« S01E05-100 Ways » n'en est pas une)
        let end = end.or_else(|| c.get(4).and_then(|m| m.as_str().parse::<u32>().ok()).filter(|x| *x > e && *x <= e + 4));
        return named(s, e, end);
    }
    if let Some(c) = NXN.captures(stem) {
        return named(c[1].parse().ok()?, c[2].parse().ok()?, None);
    }
    let anime = anime_parts(stem);
    if let Some((_, Some(s), e, end)) = anime {
        return named(s, e, end);
    }
    // Saison déduite du dossier parent
    let folder = video.parent().and_then(|p| p.file_name()).and_then(|s| s.to_str()).unwrap_or("");
    let folder_season = if SPECIALS_DIR.is_match(folder) {
        Some(0)
    } else {
        SEASON_DIR.captures(folder).and_then(|c| c[1].parse().ok())
    };
    let (season, from) = match folder_season {
        Some(s) => (s, SeasonFrom::Folder),
        None => (1, SeasonFrom::Default),
    };
    let found = |episode, end| Some(EpNum { season, episode, end, from });
    if let Some((_, None, e, end)) = anime {
        return found(e, end);
    }
    if let Some(c) = EP_ONLY.captures(stem) {
        return found(c[1].parse().ok()?, None);
    }
    // « 04 - Titre » : seulement dans un dossier de saison
    if from == SeasonFrom::Folder {
        if let Some(c) = LEAD_NUM.captures(stem) {
            return found(c[1].parse().ok()?, None);
        }
    }
    None
}

/// Saison / épisode / fin d'épisode (double épisode). Saison écrite dans le nom ou donnée par le dossier :
/// un fichier sans saison nulle part (« Titre - 12 ») n'est pas reconnu ici (voir parse_episode_info).
pub fn parse_episode(video: &Path) -> Option<(u32, u32, Option<u32>)> {
    parse_episode_info(video).filter(|n| n.from != SeasonFrom::Default).map(|n| (n.season, n.episode, n.end))
}

/// « Série - Episode 02 » sans année : épisode d'une série rangé parmi les films.
/// Renvoie (nom de série normalisé, n° d'épisode). Les films « Star Wars Episode 1 (1999) » ont une année : exclus.
pub fn loose_episode(video: &Path) -> Option<(String, u32)> {
    let stem = video.file_stem()?.to_str()?.replace('_', " ");
    if YEAR.is_match(&stem) {
        return None;
    }
    let c = EP_ONLY.captures(&stem)?;
    let name = normalize(&clean_title(&stem[..c.get(0)?.start()]).0);
    if name.is_empty() {
        return None;
    }
    Some((name, c[1].parse().ok()?))
}

/// Nom de série depuis un fichier "Show.Name.S01E02..." (fichiers en vrac).
pub fn show_from_filename(video: &Path) -> String {
    let stem_owned = video.file_stem().and_then(|s| s.to_str()).unwrap_or("").replace('_', " ");
    let stem = stem_owned.as_str();
    let head = SXE.find(stem).or_else(|| NXN.find(stem)).map(|m| &stem[..m.start()]);
    if head.is_none() {
        // anime « [Groupe] Titre - 12 » : le titre avant le n° (saison écrite retirée)
        if let Some((t, ..)) = anime_parts(stem) {
            return clean_title(&t).0;
        }
        // « Titre E12 » / « Titre Episode 12 »
        if let Some(m) = EP_ONLY.find(stem).filter(|m| m.start() > 0) {
            return clean_title(&LEAD_TAGS.replace(&stem[..m.start()], "")).0;
        }
    }
    clean_title(head.unwrap_or(stem)).0
}

/// Normalisation pour comparer des titres.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.to_lowercase().chars() {
        let c = match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ÿ' | 'ý' => 'y',
            '&' => ' ',
            // « Cœur » (TMDB) = « Coeur » (fichier)
            'œ' => {
                out.push('o');
                'e'
            }
            'æ' => {
                out.push('a');
                'e'
            }
            // accents « décomposés » (NFD, noms venus d'un Mac ou d'un NAS) : la lettre de base suffit
            '\u{0300}'..='\u{036F}' => continue,
            c => c,
        };
        if c.is_alphanumeric() {
            out.push(c);
        } else {
            out.push(' ');
        }
    }
    let mut s = SPACES.replace_all(out.trim(), " ").to_string();
    for art in ["the ", "le ", "la ", "les ", "l ", "a ", "an "] {
        if s.starts_with(art) {
            s = s[art.len()..].to_string();
            break;
        }
    }
    s
}

pub fn similarity(a: &str, b: &str) -> f32 {
    let (a, b) = (normalize(a), normalize(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    let d = prev[b.len()] as f32;
    1.0 - d / a.len().max(b.len()) as f32
}

/// Noms de périphériques réservés par Windows (même suivis d'une extension : « NUL.mkv »)
const RESERVED: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2",
    "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Nom de fichier/dossier valide sous Windows.
pub fn sanitize(name: &str) -> String {
    let s = name
        .replace(": ", " - ")
        .replace(':', "-")
        .replace(['/', '\\', '|'], "-")
        .replace('?', "")
        .replace('*', "")
        .replace('"', "'")
        .replace('<', "")
        .replace('>', "");
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    let s = SPACES.replace_all(&s, " ");
    // point en tête : dossier caché, ignoré au scan suivant (« ...And Justice for All », « .hack//Sign »)
    let s = s.trim().trim_end_matches(['.', ' ']).trim_start_matches(['.', ' ']).to_string();
    let base = s.split('.').next().unwrap_or("").trim_end().to_lowercase();
    if RESERVED.contains(&base.as_str()) {
        return format!("{s}_");
    }
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn loose_episodes_in_movies() {
        let p = |s: &str| super::loose_episode(std::path::Path::new(s));
        assert_eq!(p(r"Y:\Films enfants\Comédie\Le monde merveilleux de mickey - Episode 02.mkv").map(|x| x.1), Some(2));
        assert!(p(r"Y:\Films\Star Wars Episode 1 - La Menace fantome (1999).mkv").is_none(), "film avec année");
        assert!(p(r"Y:\Films\Le Roi Lion (1994).mkv").is_none());
    }

    use super::*;
    use std::path::PathBuf;

    #[test]
    fn titles() {
        assert_eq!(clean_title("The.Matrix.1999.1080p.BluRay.x264"), ("The Matrix".into(), Some(1999)));
        assert_eq!(clean_title("Inception (2010)"), ("Inception".into(), Some(2010)));
        assert_eq!(clean_title("2012.2009.MULTi.1080p"), ("2012".into(), Some(2009)));
        assert_eq!(clean_title("Le Fabuleux Destin d'Amélie Poulain [1080p]"), ("Le Fabuleux Destin d'Amélie Poulain".into(), None));
        assert_eq!(clean_title("Blade.Runner.2049.2017.FRENCH.HDR"), ("Blade Runner 2049".into(), Some(2017)));
        assert_eq!(clean_title("The walking dead [Daryl Dixon]").0, "The walking dead Daryl Dixon");
        assert_eq!(clean_title("The walking dead [The Ones Who Live]").0, "The walking dead The Ones Who Live");
        assert_eq!(clean_title("Film [MULTi 1080p]").0, "Film");
        assert_eq!(clean_title("Film [YTS.MX] 2010").0, "Film");
    }

    #[test]
    fn episodes() {
        assert_eq!(parse_episode(&PathBuf::from("Show/Breaking.Bad.S01E02.720p.mkv")), Some((1, 2, None)));
        assert_eq!(parse_episode(&PathBuf::from("Show/Show.s02e03e04.mkv")), Some((2, 3, Some(4))));
        assert_eq!(parse_episode(&PathBuf::from("Show/Show.S01E01E02E03.mkv")), Some((1, 1, Some(3))), "triple épisode");
        assert_eq!(parse_episode(&PathBuf::from("Show/Show.S01E01-E02.mkv")), Some((1, 1, Some(2))));
        assert_eq!(parse_episode(&PathBuf::from("Show/Specials/Show.S00E05.mkv")), Some((0, 5, None)));
        assert_eq!(parse_episode(&PathBuf::from("Show/Show 1x05.mkv")), Some((1, 5, None)));
        assert_eq!(parse_episode(&PathBuf::from("Show/Saison 3/Episode 7.mkv")), Some((3, 7, None)));
        assert_eq!(parse_episode(&PathBuf::from("Show/Season 2/04 - Titre.mkv")), Some((2, 4, None)));
        assert_eq!(parse_episode(&PathBuf::from("Show/S01E01 720p.mkv")), Some((1, 1, None)));
        assert_eq!(parse_episode(&PathBuf::from("Show/Season 10/The_Walking_Dead_-_S10E17-Wawacity.rent.mkv")), Some((10, 17, None)));
        assert_eq!(parse_episode(&PathBuf::from("Show/The_Walking_Dead_-_S10E22_Final-Wawacity.mkv")), Some((10, 22, None)));
        assert_eq!(show_from_filename(&PathBuf::from("The.Office.US.S01E01.mkv")), "The Office US");
    }

    #[test]
    fn anime_names() {
        // (titre de série, saison, épisode, saison écrite dans le nom ?)
        let cases: &[(&str, &str, u32, u32, bool)] = &[
            ("[SubsPlease] Sousou no Frieren - 12 (1080p) [A1B2C3D4].mkv", "Sousou no Frieren", 1, 12, false),
            ("[Erai-raws] Shingeki no Kyojin - The Final Season - 05 [1080p][Multiple Subtitle].mkv", "Shingeki no Kyojin - The Final Season", 1, 5, false),
            ("One Piece - 1071 [1080p].mkv", "One Piece", 1, 1071, false),
            ("Naruto Shippuden - 012.mkv", "Naruto Shippuden", 1, 12, false),
            ("Title - 12v2.mkv", "Title", 1, 12, false),
            ("Title - 05 VOSTFR.mkv", "Title", 1, 5, false),
            ("Title E12.mkv", "Title", 1, 12, false),
            ("Title S2 - 05.mkv", "Title", 2, 5, true),
            ("Title 2nd Season - 05.mkv", "Title", 2, 5, true),
            ("Title Season 2 - 05.mkv", "Title", 2, 5, true),
            ("[Group] The 100 - 07 [720p].mkv", "The 100", 1, 7, false),
            ("9-1-1 - 03.mkv", "9-1-1", 1, 3, false),
            ("1883 - 04.mkv", "1883", 1, 4, false),
            ("24 - 05.mkv", "24", 1, 5, false),
        ];
        for (name, title, s, e, named) in cases {
            let p = PathBuf::from(format!("Anime/{name}"));
            let n = parse_episode_info(&p).unwrap_or_else(|| panic!("{name}"));
            assert_eq!((n.season, n.episode, n.from == SeasonFrom::Name), (*s, *e, *named), "{name}");
            assert_eq!(show_from_filename(&p), *title, "{name}");
        }
        // dossier « Season 2 » : saison du dossier, n° du fichier (éventuellement absolu : 13-24)
        let n = parse_episode_info(&PathBuf::from("Show/Season 2/[SubsPlease] Show - 13 (1080p).mkv")).unwrap();
        assert_eq!((n.season, n.episode, n.from), (2, 13, SeasonFrom::Folder));
        assert!(n.implicit());
        // saison écrite dans le nom : prioritaire sur le dossier
        assert_eq!(parse_episode_info(&PathBuf::from("Show/Season 1/Show S2 - 05.mkv")).unwrap().season, 2);
        // fichier double, n° qui ressemble à une année refusé
        assert_eq!(parse_episode_info(&PathBuf::from("Show/Show - 12-13 [1080p].mkv")).map(|n| (n.episode, n.end)), Some((12, Some(13))));
        assert!(parse_episode_info(&PathBuf::from("Show/Show - 2019.mkv")).is_none(), "année, pas un épisode");
        // pas de saison nulle part : parse_episode (orphelins) reste strict
        assert_eq!(parse_episode(&PathBuf::from("Anime/One Piece - 1071.mkv")), None);
        assert_eq!(parse_episode(&PathBuf::from("Anime/Season 1/One Piece - 1071.mkv")), Some((1, 1071, None)));
    }

    #[test]
    fn normal_names_unchanged() {
        // explicites : la saison vient du nom
        for (name, s, e) in [("Show/Breaking.Bad.S01E02.720p.mkv", 1, 2), ("Show/Show 1x05.mkv", 1, 5), ("Show/The 100 - S03E07.mkv", 3, 7), ("Show/9-1-1.S05E10.mkv", 5, 10), ("Show/1883.S01E04.1080p.mkv", 1, 4), ("Show/24.S08E03.mkv", 8, 3)] {
            let n = parse_episode_info(&PathBuf::from(name)).unwrap();
            assert_eq!((n.season, n.episode, n.implicit()), (s, e, false), "{name}");
        }
        assert_eq!(show_from_filename(&PathBuf::from("The 100 - S03E07.mkv")), "The 100");
        assert_eq!(show_from_filename(&PathBuf::from("9-1-1.S05E10.mkv")), "9-1-1");
        assert_eq!(show_from_filename(&PathBuf::from("24.S08E03.mkv")), "24");
        // films (jamais analysés comme épisodes, mais rien ne doit y être trouvé non plus)
        for f in ["Films/Blade Runner 2049 (2017).mkv", "Films/1917 (2019).mkv", "Films/The.Matrix.1999.1080p.mkv", "Films/2012 (2009).mkv"] {
            assert!(parse_episode_info(&PathBuf::from(f)).is_none(), "{f}");
        }
        assert_eq!(guess_movie(&PathBuf::from("Films/Blade Runner 2049 (2017).mkv"), false), ("Blade Runner 2049".into(), Some(2017)));
        // films : « Titre - 2 » n'est pas pris pour un épisode
        assert!(loose_episode(&PathBuf::from("Films/Taxi - 2.mkv")).is_none());
        // « 04 - Titre » seulement dans un dossier de saison
        assert!(parse_episode_info(&PathBuf::from("Show/04 - Titre.mkv")).is_none());
        assert_eq!(parse_episode(&PathBuf::from("Show/Season 2/04 - Titre.mkv")), Some((2, 4, None)));
    }

    #[test]
    fn sim() {
        assert!(similarity("Le Seigneur des anneaux", "Le Seigneur des Anneaux") > 0.99);
        assert!(similarity("Amelie", "Amélie") > 0.99);
        assert!(sanitize("Mission: Impossible") == "Mission - Impossible");
    }

    #[test]
    fn decomposed_accents_and_ligatures_compare_equal() {
        // « Amélie » écrit en NFD (e + accent combinant), comme sur un Mac / certains NAS
        assert_eq!(normalize("Ame\u{301}lie"), "amelie");
        assert!(similarity("Le Fabuleux Destin d'Ame\u{301}lie Poulain", "Le Fabuleux Destin d'Amélie Poulain") > 0.99);
        assert_eq!(normalize("Le Cœur des hommes"), normalize("Le Coeur des hommes"));
        assert_eq!(normalize("Ænigma"), "aenigma");
    }

    #[test]
    fn titles_with_common_words_that_are_also_tags() {
        assert_eq!(clean_title("The.French.Dispatch.2021.1080p.WEB-DL"), ("The French Dispatch".into(), Some(2021)));
        assert_eq!(clean_title("The French Connection (1971)"), ("The French Connection".into(), Some(1971)));
        assert_eq!(clean_title("The.French.Dispatch.1080p"), ("The French Dispatch".into(), None));
        assert_eq!(clean_title("The Complete Works of Shakespeare (2020)").0, "The Complete Works of Shakespeare");
        // vrais tags : toujours retirés
        assert_eq!(clean_title("The.Matrix.FRENCH.1999.1080p"), ("The Matrix".into(), Some(1999)));
        assert_eq!(clean_title("Le.Film.FRENCH.DVDRip.XviD"), ("Le Film".into(), None));
        assert_eq!(clean_title("Film.MULTi.1080p.WEB.H264"), ("Film".into(), None));
        assert_eq!(clean_title("Les.Visiteurs.1993.TRUEFRENCH.720p"), ("Les Visiteurs".into(), Some(1993)));
        assert_eq!(clean_title("Film EXTENDED"), ("Film".into(), None));
        // titre qui commence par un tag
        assert_eq!(clean_title("French.Kiss.1080p"), ("French Kiss".into(), None));
    }

    #[test]
    fn future_numbers_are_not_release_years() {
        // sans vraie année, « 2049 » fait partie du titre (sinon TMDB trouverait « Blade Runner » de 1982)
        assert_eq!(clean_title("Blade Runner 2049"), ("Blade Runner 2049".into(), None));
        assert_eq!(clean_title("Blade.Runner.2049.1080p.BluRay"), ("Blade Runner 2049".into(), None));
        assert_eq!(clean_title("Blade Runner 2049 (2017)"), ("Blade Runner 2049".into(), Some(2017)));
    }

    #[test]
    fn samples_and_trailers_vs_titles_containing_those_words() {
        let mb = 1024 * 1024;
        let p = |s: &str| PathBuf::from(s);
        // vrais épisodes / films (petits fichiers XviD) : pas des extraits
        assert!(!is_sample(&p("TV/Trailer Park Boys/Season 1/Trailer.Park.Boys.S01E01.mkv"), 300 * mb));
        assert!(!is_sample(&p("TV/Trailer Park Boys/Trailer Park Boys - 1x02.avi"), 300 * mb));
        assert!(!is_sample(&p("Films/The Sample (2020).mkv"), 350 * mb));
        // extraits
        assert!(is_sample(&p("Films/Film/sample.mkv"), 20 * mb));
        assert!(is_sample(&p("Films/Film/film-sample.mkv"), 20 * mb));
        assert!(is_sample(&p("Films/Film (2010) Trailer.mp4"), 50 * mb));
        assert!(is_sample(&p("Films/Film.2010.1080p.sample.mkv"), 50 * mb));
        assert!(is_sample(&p("TV/Show/Show.S01E01.sample.mkv"), 30 * mb));
        assert!(is_sample(&p("Films/Film (2010)-trailer.mkv"), 900 * mb), "« -trailer » quelle que soit la taille");
        // gros fichier avec « sample » ailleurs : gardé
        assert!(!is_sample(&p("Films/Film.sample.mkv"), 2000 * mb));
    }

    #[test]
    fn double_episode_without_second_e() {
        assert_eq!(parse_episode(&PathBuf::from("Show/Show.S01E01-02.mkv")), Some((1, 1, Some(2))));
        assert_eq!(parse_episode(&PathBuf::from("Show/Show - S02E09-10 - Titre.mkv")), Some((2, 9, Some(10))));
        // qualité collée : pas une fin d'épisode
        assert_eq!(parse_episode(&PathBuf::from("Show/Show.S01E01-720p.mkv")), Some((1, 1, None)));
        assert_eq!(parse_episode(&PathBuf::from("Show/Show.S01E01-1080p.mkv")), Some((1, 1, None)));
        assert_eq!(parse_episode(&PathBuf::from("Show/Show.S01E05-100.Ways.mkv")), Some((1, 5, None)));
        assert_eq!(show_from_filename(&PathBuf::from("Show.Name.S01E01-02.mkv")), "Show Name");
    }

    #[test]
    fn generated_names_are_valid_windows_names() {
        // point en tête : dossier caché (ignoré au scan suivant, invisible pour Plex)
        assert_eq!(sanitize("...And Justice for All (1979)"), "And Justice for All (1979)");
        assert_eq!(sanitize(".hack//Sign (2002)"), "hack--Sign (2002)");
        assert!(!is_ignored_dir(&sanitize(".hack//Sign (2002)")));
        // noms de périphériques réservés
        assert_eq!(sanitize("Con"), "Con_");
        assert_eq!(sanitize("NUL"), "NUL_");
        assert_eq!(sanitize("aux.fr"), "aux.fr_");
        assert_eq!(sanitize("Con Air (1997)"), "Con Air (1997)");
        assert_eq!(sanitize("Com1x"), "Com1x");
        // caractères interdits, points / espaces en fin
        assert_eq!(sanitize("What? <Why> \"Not\" * | Now..."), "What Why 'Not' - Now");
        assert_eq!(sanitize("A\u{7}B\u{0}"), "AB");
    }
}
