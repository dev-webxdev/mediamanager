//! Sous-titres via l'API REST d'OpenSubtitles.com
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const UA: &str = "MediaManager v0.1.0";

pub struct OpenSubs {
    http: reqwest::Client,
    api_key: String,
    token: Option<String>,
    base: String,
    pub exhausted: AtomicBool,
    anon_exhausted: AtomicBool,
    user_exhausted: AtomicBool,
    pub quota_seen: AtomicBool,
    pub auth_refused: AtomicBool,
    last_call: tokio::sync::Mutex<std::time::Instant>,
}

pub enum Target {
    Movie { tmdb_id: u64 },
    Episode { show_tmdb_id: u64, season: u32, episode: u32 },
}

/// Hash OpenSubtitles : taille + somme des 64 premiers et derniers Ko.
pub fn movie_hash(path: &Path) -> Result<String> {
    const CHUNK: u64 = 65536;
    let mut f = std::fs::File::open(path)?;
    let size = f.metadata()?.len();
    if size < CHUNK * 2 {
        bail!("{}", tr!("fichier trop petit", "file too small"));
    }
    let mut hash = size;
    let mut buf = vec![0u8; CHUNK as usize];
    for off in [0, size - CHUNK] {
        f.seek(SeekFrom::Start(off))?;
        f.read_exact(&mut buf)?;
        for c in buf.chunks_exact(8) {
            hash = hash.wrapping_add(u64::from_le_bytes(c.try_into().unwrap()));
        }
    }
    Ok(format!("{hash:016x}"))
}

impl OpenSubs {
    pub async fn connect(http: reqwest::Client, api_key: &str, user: &str, pass: &str) -> Result<Self> {
        if api_key.trim().is_empty() {
            bail!("{}", tr!("Clé API OpenSubtitles manquante (Réglages).", "OpenSubtitles API key missing (Settings)."));
        }
        let mut me = Self {
            http,
            api_key: api_key.trim().to_string(),
            token: None,
            base: "https://api.opensubtitles.com/api/v1".into(),
            exhausted: AtomicBool::new(false),
            anon_exhausted: AtomicBool::new(false),
            user_exhausted: AtomicBool::new(false),
            quota_seen: AtomicBool::new(false),
            auth_refused: AtomicBool::new(false),
            last_call: tokio::sync::Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1)),
        };
        if !user.trim().is_empty() {
            let r = me
                .http
                .post(format!("{}/login", me.base))
                .header("Api-Key", &me.api_key)
                .header("User-Agent", UA)
                .header("Accept", "application/json")
                .json(&json!({ "username": user.trim(), "password": pass }))
                .send()
                .await?;
            if !r.status().is_success() {
                bail!("{}", tr!("Connexion OpenSubtitles refusée ({}). Vérifie identifiant / mot de passe / clé.", "OpenSubtitles login refused ({}). Check username / password / key.", r.status()));
            }
            let v: Value = r.json().await?;
            me.token = v["token"].as_str().map(String::from);
            // le jeton du compte n'est envoyé qu'à un serveur d'OpenSubtitles
            if let Some(b) = v["base_url"].as_str().map(str::trim).filter(|b| valid_host(b)) {
                me.base = format!("https://{b}/api/v1");
            }
        }
        Ok(me)
    }

    /// Vérifie réellement la clé API auprès d'OpenSubtitles.
    pub async fn ping(&self) -> Result<()> {
        let r = self.req(self.http.get(format!("{}/infos/formats", self.base))).send().await?;
        match r.status().as_u16() {
            200..=299 => Ok(()),
            401 | 403 => bail!("{}", tr!("Clé API OpenSubtitles refusée : vérifie-la sur opensubtitles.com → API consumers.", "OpenSubtitles API key refused: check it on opensubtitles.com → API consumers.")),
            s => bail!("{}", tr!("OpenSubtitles a répondu {s}", "OpenSubtitles responded {s}")),
        }
    }

    fn req(&self, rb: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let rb = rb.header("Api-Key", &self.api_key).header("User-Agent", UA).header("Accept", "application/json");
        match &self.token {
            Some(t) => rb.bearer_auth(t),
            None => rb,
        }
    }

    /// Cherche et télécharge le meilleur sous-titre. Renvoie le contenu.
    pub async fn fetch(&self, video: &Path, target: &Target, lang: &str) -> Result<Option<Vec<u8>>> {
        if self.exhausted.load(Ordering::Relaxed) {
            if self.auth_refused.load(Ordering::Relaxed) && !self.quota_seen.load(Ordering::Relaxed) {
                bail!("{}", auth_msg());
            }
            bail!("{}", quota_msg());
        }
        // paramètres triés alphabétiquement (recommandé par l'API)
        let mut params: Vec<(&str, String)> = vec![("languages", lang.to_string())];
        if let Ok(h) = movie_hash(video) {
            params.push(("moviehash", h));
        }
        match target {
            Target::Movie { tmdb_id } => params.push(("tmdb_id", tmdb_id.to_string())),
            Target::Episode { show_tmdb_id, season, episode } => {
                params.push(("episode_number", episode.to_string()));
                params.push(("parent_tmdb_id", show_tmdb_id.to_string()));
                params.push(("season_number", season.to_string()));
            }
        }
        params.sort_by(|a, b| a.0.cmp(b.0));
        let mut tries = 0;
        let r = loop {
            self.throttle().await;
            let r = self.req(self.http.get(format!("{}/subtitles", self.base)).query(&params)).send().await?;
            if r.status().as_u16() == 429 && tries < 5 {
                tries += 1;
                tokio::time::sleep(std::time::Duration::from_millis(1500 * tries)).await;
                continue;
            }
            break r;
        };
        if !r.status().is_success() {
            bail!("{}", tr!("recherche OpenSubtitles : {}", "OpenSubtitles search: {}", r.status()));
        }
        let v: Value = r.json().await?;
        let mut cands: Vec<&Value> = v["data"]
            .as_array()
            .map(|a| a.iter().map(|d| &d["attributes"]).collect())
            .unwrap_or_default();
        cands.retain(|a| {
            a["language"].as_str().map(|l| l.eq_ignore_ascii_case(lang) || l.starts_with(&format!("{lang}-"))).unwrap_or(false)
                && !a["ai_translated"].as_bool().unwrap_or(false)
                && !a["machine_translated"].as_bool().unwrap_or(false)
                && a["files"].as_array().map(|f| !f.is_empty()).unwrap_or(false)
        });
        cands.sort_by_key(|a| {
            (
                std::cmp::Reverse(a["moviehash_match"].as_bool().unwrap_or(false)),
                a["hearing_impaired"].as_bool().unwrap_or(false),
                std::cmp::Reverse(a["download_count"].as_u64().unwrap_or(0)),
            )
        });
        let Some(best) = cands.first() else { return Ok(None) };
        let file_id = best["files"][0]["file_id"].as_u64().ok_or_else(|| anyhow!("{}", tr!("file_id manquant", "file_id missing")))?;

        let mut quota_hit = false;
        // 1) sans connexion (quota de la clé « Under dev » : 100/jour), 2) avec le compte en secours
        let mut modes = vec![];
        if !self.anon_exhausted.load(Ordering::Relaxed) {
            modes.push(false);
        }
        if self.token.is_some() && !self.user_exhausted.load(Ordering::Relaxed) {
            modes.push(true);
        }
        for use_account in modes {
            let base = if use_account { self.base.clone() } else { ANON_BASE.to_string() };
            let mut tries = 0;
            let r = loop {
                self.throttle().await;
                let mut rb = self
                    .http
                    .post(format!("{base}/download"))
                    .header("Api-Key", &self.api_key)
                    .header("User-Agent", UA)
                    .header("Accept", "application/json")
                    .json(&json!({ "file_id": file_id, "sub_format": "srt" }));
                if use_account {
                    rb = rb.bearer_auth(self.token.as_deref().unwrap_or_default());
                }
                let r = rb.send().await?;
                // 429 = trop de requêtes par seconde (pas le quota du jour) : on patiente et on réessaie
                if r.status().as_u16() == 429 && tries < 5 {
                    tries += 1;
                    tokio::time::sleep(std::time::Duration::from_millis(1500 * tries)).await;
                    continue;
                }
                break r;
            };
            let flag = if use_account { &self.user_exhausted } else { &self.anon_exhausted };
            match r.status().as_u16() {
                // quota du jour atteint
                406 | 429 => {
                    flag.store(true, Ordering::Relaxed);
                    quota_hit = true;
                    continue;
                }
                // refus d'accès : anonyme non autorisé pour cette clé, ou session du compte expirée
                401 | 403 => {
                    flag.store(true, Ordering::Relaxed);
                    continue;
                }
                s if !(200..300).contains(&s) => bail!("{}", tr!("téléchargement OpenSubtitles : {s}", "OpenSubtitles download: {s}")),
                _ => {}
            }
            let v: Value = r.json().await?;
            if v["remaining"].as_i64() == Some(0) {
                flag.store(true, Ordering::Relaxed);
            }
            let link = v["link"].as_str().ok_or_else(|| anyhow!("{}", tr!("lien de téléchargement absent", "download link missing")))?;
            let bytes = self.http.get(link).header("User-Agent", UA).send().await?.error_for_status()?.bytes().await?;
            return Ok(Some(bytes.to_vec()));
        }
        // plus aucun mode utilisable : quota, ou accès refusé (clé / compte)
        self.exhausted.store(true, Ordering::Relaxed);
        if quota_hit || self.quota_seen.load(Ordering::Relaxed) {
            self.quota_seen.store(true, Ordering::Relaxed);
            bail!("{}", quota_msg())
        }
        self.auth_refused.store(true, Ordering::Relaxed);
        bail!("{}", auth_msg())
    }

    /// Espace les appels (OpenSubtitles limite à 5 requêtes/seconde).
    async fn throttle(&self) {
        let mut last = self.last_call.lock().await;
        let min = std::time::Duration::from_millis(350);
        let elapsed = last.elapsed();
        if elapsed < min {
            tokio::time::sleep(min - elapsed).await;
        }
        *last = std::time::Instant::now();
    }
}

/// Contient « quota » dans les deux langues (repéré par `Ctx::sub_error`).
pub fn quota_msg() -> String {
    tr!(
        "quota OpenSubtitles atteint pour aujourd'hui (relance demain : les films déjà sous-titrés seront sautés)",
        "OpenSubtitles daily quota reached (run again tomorrow: movies that already have subtitles will be skipped)"
    )
}
/// « refuse le téléchargement » / « refused the download » : repéré par `Ctx::sub_error`.
pub fn auth_msg() -> String {
    tr!(
        "OpenSubtitles refuse le téléchargement (clé API ou compte) : vérifie-les avec « Tester la connexion » dans Réglages",
        "OpenSubtitles refused the download (API key or account): check them with \"Test connection\" in Settings"
    )
}
const ANON_BASE: &str = "https://api.opensubtitles.com/api/v1";

/// « vip-api.opensubtitles.com » : un nom d'hôte simple d'OpenSubtitles (sans chemin, port ni « @ »).
fn valid_host(b: &str) -> bool {
    let h = b.to_ascii_lowercase();
    !h.is_empty() && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') && (h == "opensubtitles.com" || h.ends_with(".opensubtitles.com"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_base_url_stays_on_opensubtitles() {
        assert!(valid_host("vip-api.opensubtitles.com"));
        assert!(valid_host("api.opensubtitles.com"));
        assert!(!valid_host("evil.com"));
        assert!(!valid_host("api.opensubtitles.com.evil.com"));
        assert!(!valid_host("evil.com/x.opensubtitles.com"));
        assert!(!valid_host("user@api.opensubtitles.com"));
        assert!(!valid_host(""));
    }
}
