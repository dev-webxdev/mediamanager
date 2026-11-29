//! Client TheMovieDB (API v3). Accepte la clé API v3 ou le jeton de lecture v4.
use crate::models::{Kind, SearchResult};
use crate::parse::similarity;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::time::Duration;

pub const IMG: &str = "https://image.tmdb.org/t/p/original";

#[derive(Clone)]
enum Auth {
    Bearer(String),
    Key(String),
}

/// Clé TMDB de l'appli (lecture seule), donnée au moment de la compilation. Absente : clé perso obligatoire.
const BUILTIN: Option<&str> = option_env!("MM_TMDB_TOKEN");

#[derive(Clone)]
pub struct Tmdb {
    http: reqwest::Client,
    auth: Auth,
}

pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("MediaManager/0.1")
        .timeout(Duration::from_secs(60))
        // NAS / PC hors ligne : on n'attend pas la minute entière pour se connecter
        .connect_timeout(Duration::from_secs(15))
        .pool_max_idle_per_host(16)
        .build()
        .expect("client http")
}

/// Chaîne non vide d'un champ JSON.
pub fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(|x| x.as_str()).map(|x| x.trim().to_string()).filter(|x| !x.is_empty())
}

pub fn year_of(date: Option<String>) -> Option<u32> {
    date.and_then(|d| d.get(0..4).and_then(|y| y.parse().ok()))
}

impl Tmdb {
    /// L'appli a-t-elle sa propre clé TMDB ? (alors la clé perso est facultative)
    pub fn has_builtin() -> bool {
        BUILTIN.map(|t| !t.trim().is_empty()).unwrap_or(false)
    }

    pub fn new(http: reqwest::Client, token: &str) -> Result<Self> {
        // pas de clé perso : celle de l'appli, ajoutée à la compilation (secret GitHub MM_TMDB_TOKEN)
        let t = if token.trim().is_empty() { BUILTIN.unwrap_or("").trim() } else { token.trim() };
        if t.is_empty() {
            bail!("{}", tr!("Clé TMDB manquante : ajoute-la dans Réglages.", "TMDB key missing: add it in Settings."));
        }
        let auth = if t.len() == 32 && !t.contains('.') { Auth::Key(t.into()) } else { Auth::Bearer(t.into()) };
        Ok(Self { http, auth })
    }

    pub async fn get(&self, path: &str, params: &[(&str, String)]) -> Result<Value> {
        let url = format!("https://api.themoviedb.org/3{path}");
        for attempt in 0..5u64 {
            let mut req = self.http.get(&url).query(params);
            req = match &self.auth {
                Auth::Bearer(t) => req.bearer_auth(t),
                Auth::Key(k) => req.query(&[("api_key", k)]),
            };
            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) if attempt < 3 => {
                    tokio::time::sleep(Duration::from_millis(500 * (attempt + 1))).await;
                    let _ = e;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            let status = resp.status();
            if status.as_u16() == 429 || status.is_server_error() {
                if attempt < 4 {
                    // délai demandé par TMDB (Retry-After, en secondes), borné à 10 s
                    let asked = resp.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok());
                    let wait = asked.map(|s| s.clamp(1, 10) * 1000).unwrap_or(1000 * (attempt + 1));
                    tokio::time::sleep(Duration::from_millis(wait)).await;
                }
                continue;
            }
            if status.as_u16() == 401 {
                bail!("{}", tr!("TMDB refuse la clé (401). Vérifie la clé dans Réglages.", "TMDB rejected the key (401). Check the key in Settings."));
            }
            if status.as_u16() == 404 {
                bail!("{}", tr!("Introuvable sur TMDB ({path})", "Not found on TMDB ({path})"));
            }
            if !status.is_success() {
                bail!("{}", tr!("TMDB a répondu {status}", "TMDB responded {status}"));
            }
            return Ok(resp.json().await?);
        }
        Err(anyhow!("{}", tr!("TMDB ne répond pas (trop de requêtes), réessaie plus tard", "TMDB is not responding (too many requests), try again later")))
    }

    pub async fn search(&self, kind: Kind, query: &str, year: Option<u32>, lang: &str) -> Result<Vec<SearchResult>> {
        let (path, yk) = match kind {
            Kind::Movie => ("/search/movie", "year"),
            Kind::Tv => ("/search/tv", "first_air_date_year"),
        };
        let mut params = vec![("query", query.to_string()), ("language", lang.to_string()), ("include_adult", "false".into())];
        if let Some(y) = year {
            params.push((yk, y.to_string()));
        }
        let v = self.get(path, &params).await?;
        Ok(v["results"].as_array().map(|a| a.iter().map(|r| to_result(r)).collect()).unwrap_or_default())
    }

    pub async fn details(&self, kind: Kind, id: u64, lang: &str) -> Result<Value> {
        let short = lang.split('-').next().unwrap_or("fr");
        let (path, append) = match kind {
            Kind::Movie => (format!("/movie/{id}"), "credits,release_dates,external_ids,images,videos"),
            Kind::Tv => (format!("/tv/{id}"), "credits,content_ratings,external_ids,images,videos"),
        };
        self.get(
            &path,
            &[
                ("language", lang.to_string()),
                ("append_to_response", append.into()),
                ("include_image_language", format!("{short},en,null")),
                ("include_video_language", format!("{short},en,null")),
            ],
        )
        .await
    }

    pub async fn basic(&self, kind: Kind, id: u64, lang: &str) -> Result<Value> {
        let path = match kind {
            Kind::Movie => format!("/movie/{id}"),
            Kind::Tv => format!("/tv/{id}"),
        };
        self.get(&path, &[("language", lang.to_string())]).await
    }

    /// Saga complète (liste de tous ses films).
    pub async fn collection(&self, id: u64, lang: &str) -> Result<Value> {
        self.get(&format!("/collection/{id}"), &[("language", lang.to_string())]).await
    }

    pub async fn season(&self, id: u64, season: u32, lang: &str) -> Result<Value> {
        self.get(&format!("/tv/{id}/season/{season}"), &[("language", lang.to_string())]).await
    }

    /// Cherche le meilleur résultat pour un titre deviné. Renvoie (résultat, confiance).
    pub async fn best_match(&self, kind: Kind, title: &str, year: Option<u32>, lang: &str) -> Result<Option<(SearchResult, f32)>> {
        let mut results = self.search(kind, title, year, lang).await?;
        if results.is_empty() && year.is_some() {
            results = self.search(kind, title, None, lang).await?;
        }
        if results.is_empty() {
            // dernier essai : sans les sous-titres "Titre - Sous-titre"
            if let Some((head, _)) = title.split_once(" - ") {
                results = self.search(kind, head, year, lang).await?;
            }
        }
        let best = results
            .into_iter()
            .take(8)
            .enumerate()
            .map(|(i, r)| {
                let sim = similarity(title, &r.title).max(similarity(title, &r.original_title));
                let ybonus = match (year, r.year) {
                    (Some(a), Some(b)) if a == b => 0.25,
                    (Some(a), Some(b)) if a.abs_diff(b) == 1 => 0.15,
                    (Some(_), Some(_)) => -0.1,
                    _ => 0.0,
                };
                let score = sim * 0.75 + ybonus - i as f32 * 0.02;
                (r, score)
            })
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        Ok(best.map(|(r, sc)| {
            let conf = if year.is_none() { (sc / 0.75).min(1.0) * 0.9 } else { sc.clamp(0.0, 1.0) };
            (r, conf.clamp(0.0, 1.0))
        }))
    }
}

pub fn to_result(r: &Value) -> SearchResult {
    let title = s(r, "title").or_else(|| s(r, "name")).unwrap_or_default();
    SearchResult {
        id: r["id"].as_u64().unwrap_or(0),
        kind: if r.get("title").is_none() && r.get("name").is_some() { Kind::Tv } else { Kind::Movie },
        original_title: s(r, "original_title").or_else(|| s(r, "original_name")).unwrap_or_else(|| title.clone()),
        title,
        year: year_of(s(r, "release_date").or_else(|| s(r, "first_air_date"))),
        overview: s(r, "overview").unwrap_or_default(),
        poster_path: s(r, "poster_path"),
        backdrop_path: s(r, "backdrop_path"),
        rating: r["vote_average"].as_f64().unwrap_or(0.0) as f32,
    }
}

/// Meilleure image d'une liste TMDB (posters / backdrops / logos) par ordre de langue.
pub fn pick_image(details: &Value, key: &str, langs: &[Option<&str>]) -> Option<String> {
    let arr = details["images"][key].as_array()?;
    for lang in langs {
        let mut cands: Vec<&Value> = arr.iter().filter(|i| i["iso_639_1"].as_str() == *lang).collect();
        cands.sort_by(|a, b| {
            let va = a["vote_average"].as_f64().unwrap_or(0.0) + a["vote_count"].as_f64().unwrap_or(0.0) * 0.01;
            let vb = b["vote_average"].as_f64().unwrap_or(0.0) + b["vote_count"].as_f64().unwrap_or(0.0) * 0.01;
            vb.partial_cmp(&va).unwrap_or(std::cmp::Ordering::Equal)
        });
        if let Some(c) = cands.first() {
            if let Some(p) = s(c, "file_path") {
                return Some(p);
            }
        }
    }
    None
}
