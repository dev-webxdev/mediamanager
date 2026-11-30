//! Personnalisation d'une fiche : infos modifiées à la main (gardées à chaque régénération)
//! et images choisies (TMDB ou Fanart.tv).
use crate::models::{Edits, Kind, MediaItem};
use crate::scanner::{is_alone, stem_of};
use crate::tmdb::{s, Tmdb, IMG};
use anyhow::{anyhow, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Applique les modifications de l'utilisateur aux détails TMDB (avant d'écrire la NFO).
pub fn apply(d: &mut Value, movie: bool, e: &Edits) {
    let (tk, otk, dk) = if movie { ("title", "original_title", "release_date") } else { ("name", "original_name", "first_air_date") };
    let txt = |v: &Option<String>| v.as_ref().map(|x| x.trim().to_string()).filter(|x| !x.is_empty());
    if let Some(t) = txt(&e.title) {
        d[tk] = t.into();
    }
    if let Some(t) = txt(&e.original_title) {
        d[otk] = t.into();
    }
    if let Some(y) = e.year {
        // `get` : pas de panique si la date contient autre chose que des chiffres ASCII
        let date = s(d, dk).filter(|x| x.len() >= 10).and_then(|x| x.get(4..).map(|rest| format!("{y}{rest}"))).unwrap_or_else(|| format!("{y}-01-01"));
        d[dk] = date.into();
    }
    if let Some(t) = txt(&e.tagline) {
        d["tagline"] = t.into();
    }
    if let Some(t) = txt(&e.overview) {
        d["overview"] = t.into();
    }
    if let Some(g) = &e.genres {
        d["genres"] = json!(g.iter().filter(|x| !x.trim().is_empty()).map(|n| json!({ "name": n.trim() })).collect::<Vec<_>>());
    }
    if let Some(r) = e.rating {
        d["vote_average"] = json!(r.clamp(0.0, 10.0));
    }
    if !e.tags.is_empty() {
        d["mm_tags"] = json!(e.tags);
    }
}

/// Une image proposée.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageChoice {
    /// "poster", "fanart", "clearlogo" ou "landscape"
    pub kind: String,
    /// chemin TMDB ("/abc.jpg") ou adresse complète (Fanart.tv)
    pub value: String,
    pub preview: String,
    pub source: String,
    pub lang: Option<String>,
    pub width: u64,
    pub height: u64,
    pub score: f64,
}

/// Adresse complète d'une image (chemin TMDB ou adresse Fanart.tv).
/// Le contenu téléchargé est-il bien une image (JPEG, PNG ou WebP, d'après ses premiers octets) ?
/// Une page d'erreur HTML ne remplace jamais une affiche.
pub fn is_image(b: &[u8]) -> bool {
    b.starts_with(&[0xFF, 0xD8, 0xFF]) || b.starts_with(b"\x89PNG\r\n\x1a\n") || (b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP")
}

pub fn full_url(v: &str) -> String {
    if v.starts_with("https://") || v.starts_with("http://") { v.to_string() } else { format!("{IMG}{v}") }
}

fn tmdb_list(arr: &Value, kind: &str, out: &mut Vec<ImageChoice>) {
    for i in arr.as_array().into_iter().flatten() {
        let Some(p) = s(i, "file_path") else { continue };
        out.push(ImageChoice {
            kind: kind.into(),
            preview: format!("https://image.tmdb.org/t/p/{}{p}", if kind == "poster" { "w342" } else { "w500" }),
            value: p,
            source: "TMDB".into(),
            lang: s(i, "iso_639_1"),
            width: i["width"].as_u64().unwrap_or(0),
            height: i["height"].as_u64().unwrap_or(0),
            score: i["vote_average"].as_f64().unwrap_or(0.0) + i["vote_count"].as_f64().unwrap_or(0.0) * 0.01,
        });
    }
}

fn fanart_list(v: &Value, key: &str, kind: &str, out: &mut Vec<ImageChoice>) {
    for i in v[key].as_array().into_iter().flatten() {
        let Some(url) = s(i, "url") else { continue };
        let lang = s(i, "lang").filter(|l| l != "00");
        out.push(ImageChoice {
            kind: kind.into(),
            preview: url.replacen("/fanart/", "/preview/", 1),
            value: url,
            source: "Fanart.tv".into(),
            lang,
            width: 0,
            height: 0,
            score: s(i, "likes").and_then(|l| l.parse().ok()).unwrap_or(0.0),
        });
    }
}

/// Clé de projet Fanart.tv de l'appli, donnée à la compilation (secret GitHub MM_FANART_KEY).
const FANART_BUILTIN: Option<&str> = option_env!("MM_FANART_KEY");

/// Fanart.tv utilisable sans clé perso ?
pub fn fanart_builtin() -> bool {
    FANART_BUILTIN.map(|k| !k.trim().is_empty()).unwrap_or(false)
}

/// Toutes les images proposées pour un film ou une série, de la langue choisie d'abord.
pub async fn choices(tmdb: &Tmdb, http: &reqwest::Client, fanart_key: &str, item: &MediaItem, lang: &str) -> Result<Vec<ImageChoice>> {
    let id = item.tmdb_id.ok_or_else(|| anyhow!(tr!("pas encore identifié sur TMDB", "not identified on TMDB yet")))?;
    let tv = item.tmdb_kind.unwrap_or(item.kind) == Kind::Tv;
    let path = if tv { format!("/tv/{id}/images") } else { format!("/movie/{id}/images") };
    let short = lang.split('-').next().unwrap_or("fr").to_string();
    let v = tmdb.get(&path, &[("include_image_language", format!("{short},en,null"))]).await?;
    let mut out = vec![];
    tmdb_list(&v["posters"], "poster", &mut out);
    tmdb_list(&v["backdrops"], "fanart", &mut out);
    tmdb_list(&v["backdrops"], "landscape", &mut out);
    tmdb_list(&v["logos"], "clearlogo", &mut out);
    // Fanart.tv : clé de projet de l'appli (ajoutée à la compilation) ; la clé perso, facultative,
    // s'ajoute en « client_key » (nouvelles images plus tôt). Sans clé de l'appli, la clé perso sert seule.
    let builtin = FANART_BUILTIN.map(str::trim).filter(|k| !k.is_empty());
    let mine = Some(fanart_key.trim()).filter(|k| !k.is_empty());
    let mut fq: Vec<(&str, &str)> = vec![];
    match (builtin, mine) {
        (Some(p), Some(c)) => { fq.push(("api_key", p)); fq.push(("client_key", c)); }
        (Some(k), None) | (None, Some(k)) => fq.push(("api_key", k)),
        (None, None) => {}
    }
    if !fq.is_empty() {
        let url = if tv {
            let ext = tmdb.get(&format!("/tv/{id}/external_ids"), &[]).await.unwrap_or(Value::Null);
            ext["tvdb_id"].as_u64().map(|t| format!("https://webservice.fanart.tv/v3/tv/{t}"))
        } else {
            Some(format!("https://webservice.fanart.tv/v3/movies/{id}"))
        };
        if let Some(url) = url {
            if let Ok(r) = http.get(url).query(&fq).send().await {
                if let Ok(f) = r.json::<Value>().await {
                    let keys: &[(&str, &str)] = if tv {
                        &[("tvposter", "poster"), ("showbackground", "fanart"), ("hdtvlogo", "clearlogo"), ("clearlogo", "clearlogo"), ("tvthumb", "landscape")]
                    } else {
                        &[("movieposter", "poster"), ("moviebackground", "fanart"), ("hdmovielogo", "clearlogo"), ("movielogo", "clearlogo"), ("moviethumb", "landscape")]
                    };
                    for (k, kind) in keys {
                        fanart_list(&f, k, kind, &mut out);
                    }
                }
            }
        }
    }
    // langue de l'appli, puis sans texte / anglais, puis le reste ; les mieux notées d'abord
    let rank = |c: &ImageChoice| match c.lang.as_deref() {
        Some(l) if l == short => 0,
        None => 1,
        Some("en") => 2,
        _ => 3,
    };
    out.sort_by(|a, b| rank(a).cmp(&rank(b)).then(b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal)));
    Ok(out)
}

/// Fichiers où écrire l'image choisie : ceux qui existent déjà sous un des noms connus,
/// sinon le nom habituel de l'appli.
pub fn targets(item: &MediaItem, root: &Path, kind: &str) -> Vec<PathBuf> {
    let (dir, prefixed, generic): (PathBuf, Vec<String>, Vec<&str>) = match item.kind {
        Kind::Tv => {
            let generic: Vec<&str> = match kind {
                "poster" => vec!["poster.jpg", "folder.jpg"],
                "fanart" => vec!["fanart.jpg", "backdrop.jpg"],
                "clearlogo" => vec!["clearlogo.png", "logo.png"],
                _ => vec!["landscape.jpg", "thumb.jpg"],
            };
            (PathBuf::from(&item.path), vec![], generic)
        }
        Kind::Movie => {
            let video = PathBuf::from(&item.path);
            let dir = video.parent().map(Path::to_path_buf).unwrap_or_default();
            let stem = stem_of(&video);
            let names: Vec<&str> = match kind {
                "poster" => vec!["poster.jpg", "folder.jpg", "cover.jpg"],
                "fanart" => vec!["fanart.jpg", "backdrop.jpg"],
                "clearlogo" => vec!["clearlogo.png", "logo.png"],
                _ => vec!["landscape.jpg", "thumb.jpg"],
            };
            let prefixed = names.iter().map(|n| format!("{stem}-{n}")).collect();
            let generic = if is_alone(&video, root) { names } else { vec![] };
            (dir, prefixed, generic)
        }
    };
    // chemin sans dossier : jamais d'écriture dans le dossier courant de l'appli
    if dir.as_os_str().is_empty() {
        return vec![];
    }
    let all: Vec<PathBuf> = prefixed.iter().map(|n| dir.join(n)).chain(generic.iter().map(|n| dir.join(n))).collect();
    let existing: Vec<PathBuf> = all.iter().filter(|p| p.exists()).cloned().collect();
    if !existing.is_empty() {
        return existing;
    }
    // rien encore : nom de l'appli (« Film-poster.jpg » ; « poster.jpg » pour une série)
    all.into_iter().take(1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_are_applied_to_details() {
        let mut d = json!({ "title": "Old", "release_date": "1999-03-31", "overview": "x", "genres": [{ "name": "Action" }], "vote_average": 6.0 });
        let e = Edits { title: Some("Matrix".into()), year: Some(2000), genres: Some(vec!["SF".into(), " ".into()]), rating: Some(9.5), tags: vec!["Culte".into()], overview: Some("  ".into()), ..Default::default() };
        apply(&mut d, true, &e);
        assert_eq!(d["title"], "Matrix");
        assert_eq!(d["release_date"], "2000-03-31");
        assert_eq!(d["overview"], "x", "un champ vide garde la valeur TMDB");
        assert_eq!(d["genres"], json!([{ "name": "SF" }]));
        assert_eq!(d["vote_average"], json!(9.5));
        // date bizarre (caractères non ASCII) : pas de panique
        let mut odd = json!({ "release_date": "１９９９-03-31" });
        apply(&mut odd, true, &Edits { year: Some(2001), ..Default::default() });
        assert!(odd["release_date"].as_str().unwrap().starts_with("2001"));
        assert_eq!(full_url("/abc.jpg"), format!("{IMG}/abc.jpg"));
        assert!(is_image(&[0xFF, 0xD8, 0xFF, 0xE0]) && is_image(b"\x89PNG\r\n\x1a\n...") && is_image(b"RIFF\0\0\0\0WEBPVP8 "));
        assert!(!is_image(b"<!DOCTYPE html>") && !is_image(b"") && !is_image(b"RIFF\0\0\0\0WAVE"));
        assert_eq!(targets(&MediaItem { kind: Kind::Movie, path: "x.mkv".into(), ..Default::default() }, Path::new("."), "poster"), Vec::<PathBuf>::new());
        let nfo = crate::nfo::movie(&d, "FR");
        assert!(nfo.contains("<title>Matrix</title>") && nfo.contains("<tag>Culte</tag>") && nfo.contains("<year>2000</year>"));
    }

    #[test]
    fn image_targets_for_a_movie() {
        let root = std::env::temp_dir().join(format!("mm-art-{}", std::process::id()));
        let dir = root.join("Heat (1995)");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Heat (1995).mkv"), b"x").unwrap();
        let item = MediaItem { kind: Kind::Movie, path: dir.join("Heat (1995).mkv").to_string_lossy().into(), ..Default::default() };
        assert_eq!(targets(&item, &root, "poster"), vec![dir.join("Heat (1995)-poster.jpg")]);
        std::fs::write(dir.join("poster.jpg"), b"x").unwrap();
        assert_eq!(targets(&item, &root, "poster"), vec![dir.join("poster.jpg")]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
