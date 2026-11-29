//! Sources en plus de TMDB : notes IMDb / Rotten Tomatoes / Metacritic (OMDb) et bandes-annonces.
use crate::tmdb::s;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Notes d'autres sites, affichées dans la fiche et écrites dans la NFO.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ExtRatings {
    pub imdb: Option<f32>,
    pub imdb_votes: Option<u64>,
    /// Rotten Tomatoes, en %
    pub rotten: Option<u32>,
    /// Metacritic, sur 100
    pub metacritic: Option<u32>,
}

/// Identifiant IMDb d'un film ou d'une série (détails TMDB).
pub fn imdb_id(d: &Value) -> Option<String> {
    s(d, "imdb_id").or_else(|| s(&d["external_ids"], "imdb_id")).filter(|x| x.starts_with("tt"))
}

/// Lit la réponse OMDb (« 8.8 », « 2,345,678 », « 87% », « 74/100 »).
pub fn parse_omdb(v: &Value) -> Option<ExtRatings> {
    if v["Response"].as_str() != Some("True") {
        return None;
    }
    let num = |x: Option<String>| x.and_then(|t| t.replace(',', "").parse::<f64>().ok());
    let mut r = ExtRatings {
        imdb: num(s(v, "imdbRating")).map(|x| x as f32),
        imdb_votes: num(s(v, "imdbVotes")).map(|x| x as u64),
        ..Default::default()
    };
    for e in v["Ratings"].as_array().into_iter().flatten() {
        let val = s(e, "Value").unwrap_or_default();
        match e["Source"].as_str() {
            Some("Rotten Tomatoes") => r.rotten = val.trim_end_matches('%').parse().ok(),
            Some("Metacritic") => r.metacritic = val.split('/').next().and_then(|x| x.parse().ok()),
            _ => {}
        }
    }
    (r != ExtRatings::default()).then_some(r)
}

/// Notes OMDb (clé gratuite sur omdbapi.com). `None` si pas de clé, pas d'IMDb ou rien trouvé.
pub async fn omdb(http: &reqwest::Client, key: &str, imdb: &str) -> Option<ExtRatings> {
    if key.trim().is_empty() {
        return None;
    }
    let v: Value = http.get("https://www.omdbapi.com/").query(&[("i", imdb), ("apikey", key.trim())]).send().await.ok()?.json().await.ok()?;
    parse_omdb(&v)
}

/// Ajoute les notes aux détails (lues ensuite par la génération de la NFO).
pub fn put_ratings(d: &mut Value, r: &ExtRatings) {
    d["mm_ratings"] = json!(r);
}

/// Meilleure bande-annonce YouTube des détails TMDB (`append_to_response=videos`) : clé de la vidéo.
pub fn best_trailer(d: &Value, lang: &str) -> Option<String> {
    let vids = d["videos"]["results"].as_array()?;
    let score = |v: &Value| -> i32 {
        let mut sc = 0;
        if v["type"].as_str() == Some("Trailer") { sc += 100 } else if v["type"].as_str() == Some("Teaser") { sc += 40 } else { return -1 }
        match v["iso_639_1"].as_str() {
            Some(l) if l == lang => sc += 30,
            Some("en") => sc += 15,
            _ => {}
        }
        if v["official"].as_bool() == Some(true) { sc += 10 }
        sc
    };
    vids.iter()
        .filter(|v| v["site"].as_str() == Some("YouTube") && s(v, "key").is_some_and(|k| valid_key(&k)))
        .map(|v| (score(v), v))
        .filter(|(sc, _)| *sc >= 0)
        .max_by_key(|(sc, _)| *sc)
        .and_then(|(_, v)| s(v, "key"))
}

/// Clé de vidéo YouTube plausible (« dQw4w9WgXcQ ») : rien d'autre n'est mis dans l'adresse donnée à yt-dlp.
fn valid_key(k: &str) -> bool {
    (1..=64).contains(&k.len()) && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Lien de bande-annonce compris par Kodi, Jellyfin et Emby.
pub fn trailer_link(key: &str) -> String {
    format!("plugin://plugin.video.youtube/play/?video_id={key}")
}

fn cmd(program: &str) -> tokio::process::Command {
    #[allow(unused_mut)]
    let mut c = tokio::process::Command::new(program);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c.kill_on_drop(true);
    c
}

/// Lance un programme et attend sa fin, au plus `secs` secondes (sinon il est arrêté : `kill_on_drop`).
async fn output_within(mut c: tokio::process::Command, secs: u64) -> Option<std::process::Output> {
    tokio::time::timeout(std::time::Duration::from_secs(secs), c.output()).await.ok()?.ok()
}

/// « yt-dlp » installé sur le PC répond-il ?
async fn ytdlp_on_path() -> bool {
    let mut c = cmd("yt-dlp");
    c.arg("--version");
    output_within(c, 20).await.is_some_and(|o| o.status.success())
}

/// Progression d'un téléchargement : (Mo reçus, Mo au total si connu).
pub type OnProgress<'a> = &'a (dyn Fn(u64, Option<u64>) + Send + Sync);

/// Taille maximale acceptée pour un outil téléchargé (ffmpeg « essentials » ≈ 100 Mo, yt-dlp ≈ 20 Mo).
const MAX_DOWNLOAD: u64 = 400 * 1_048_576;

/// Télécharge en signalant l'avancement (environ tous les Mo).
async fn download(http: &reqwest::Client, url: &str, timeout_s: u64, on: OnProgress<'_>) -> anyhow::Result<Vec<u8>> {
    let mut resp = http.get(url).timeout(std::time::Duration::from_secs(timeout_s)).send().await?.error_for_status()?;
    let total = resp.content_length();
    let too_big = || anyhow::anyhow!("{}", tr!("fichier téléchargé trop gros : refusé", "downloaded file too large: rejected"));
    if total.is_some_and(|t| t > MAX_DOWNLOAD) {
        return Err(too_big());
    }
    // taille annoncée par le serveur : seulement une indication (jamais plus que la limite)
    let mut out = Vec::with_capacity(total.unwrap_or(0).min(MAX_DOWNLOAD) as usize);
    let mut last = 0u64;
    on(0, total.map(|t| t / 1_048_576));
    while let Some(chunk) = resp.chunk().await? {
        if (out.len() + chunk.len()) as u64 > MAX_DOWNLOAD {
            return Err(too_big());
        }
        out.extend_from_slice(&chunk);
        let mb = out.len() as u64 / 1_048_576;
        if mb > last {
            last = mb;
            on(mb, total.map(|t| t / 1_048_576));
        }
    }
    Ok(out)
}

const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const YTDLP_SUMS: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS";
/// l'outil est retéléchargé quand il a plus de 30 jours (YouTube change souvent)
const YTDLP_MAX_AGE: u64 = 30 * 24 * 3600;

/// Dossier des outils de l'appli (à côté de ses données).
fn tools_dir() -> Option<PathBuf> {
    crate::diag::path().and_then(|p| p.parent().map(|d| d.join("tools")))
}

fn ytdlp_local() -> Option<PathBuf> {
    tools_dir().map(|d| d.join("yt-dlp.exe"))
}

fn fresh(p: &Path) -> bool {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).map(|a| a.as_secs() < YTDLP_MAX_AGE).unwrap_or(false)
}

/// L'outil des bandes-annonces est-il déjà prêt (installé sur le PC ou téléchargé par l'appli) ?
pub async fn ytdlp_available() -> bool {
    ytdlp_local().is_some_and(|p| p.exists()) || ytdlp_on_path().await
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// L'empreinte de « yt-dlp.exe » dans le fichier SHA2-256SUMS publié avec la version.
fn expected_sum(sums: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let (h, f) = (it.next()?, it.next()?);
        (f.trim_start_matches('*') == "yt-dlp.exe").then(|| h.to_lowercase())
    })
}

/// Chemin de yt-dlp à utiliser. Sans rien demander à l'utilisateur : celui de l'appli, téléchargé
/// depuis la page officielle et vérifié (empreinte SHA-256), mis à jour tous les 30 jours ;
/// sinon celui installé sur le PC.
pub async fn ensure_ytdlp(http: &reqwest::Client, on: OnProgress<'_>) -> anyhow::Result<PathBuf> {
    let local = ytdlp_local().ok_or_else(|| anyhow::anyhow!("{}", tr!("dossier de l'appli introuvable", "app folder not found")))?;
    // un seul téléchargement à la fois (bande-annonce demandée pendant une génération) : sinon les deux
    // écrivaient le même « yt-dlp.exe.new » et l'un pouvait mettre en place un fichier à moitié écrit
    static ONE: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    let _one = ONE.get_or_init(|| tokio::sync::Mutex::new(())).lock().await;
    if local.exists() && fresh(&local) {
        return Ok(local);
    }
    let fetched: anyhow::Result<PathBuf> = async {
        let sums = http.get(YTDLP_SUMS).send().await?.error_for_status()?.text().await?;
        let want = expected_sum(&sums).ok_or_else(|| anyhow::anyhow!("{}", tr!("empreinte de yt-dlp introuvable", "yt-dlp checksum not found")))?;
        let bytes = download(http, YTDLP_URL, 600, on).await?;
        if sha256_hex(&bytes) != want {
            anyhow::bail!("{}", tr!("yt-dlp téléchargé mais son empreinte ne correspond pas : fichier refusé", "yt-dlp downloaded but its checksum does not match: file rejected"));
        }
        if let Some(d) = local.parent() {
            tokio::fs::create_dir_all(d).await?;
        }
        let tmp = local.with_extension("exe.new");
        let written = async {
            tokio::fs::write(&tmp, &bytes).await?;
            // échoue si yt-dlp.exe est en cours d'utilisation : l'ancienne version reste
            tokio::fs::rename(&tmp, &local).await
        }
        .await;
        if written.is_err() {
            let _ = tokio::fs::remove_file(&tmp).await;
        }
        written?;
        Ok(local.clone())
    }
    .await;
    match fetched {
        Ok(p) => Ok(p),
        // pas d'Internet ou GitHub injoignable : l'ancienne version de l'appli, ou celle du PC
        Err(_) if local.exists() => Ok(local),
        Err(_) if ytdlp_on_path().await => Ok(PathBuf::from("yt-dlp")),
        Err(e) => Err(e),
    }
}

/// Fichier bande-annonce d'un film (« Film-trailer.mp4 »…), s'il existe.
/// Où va la bande-annonce d'un élément : film → à côté de la vidéo (« Film-trailer.mp4 ») ;
/// série → sous-dossier « trailers » de la série (reconnu par Jellyfin, Plex et Emby).
pub fn trailer_target(item: &crate::models::MediaItem) -> Option<(PathBuf, String)> {
    let p = Path::new(&item.path);
    match item.kind {
        crate::models::Kind::Movie => Some((p.parent()?.to_path_buf(), crate::scanner::stem_of(p))),
        crate::models::Kind::Tv => {
            let name = p.file_name()?.to_string_lossy().to_string();
            p.is_dir().then(|| (p.join("trailers"), name))
        }
    }
}

/// La bande-annonce déjà téléchargée d'un élément (film ou série).
pub fn item_trailer(item: &crate::models::MediaItem) -> Option<PathBuf> {
    let (dir, stem) = trailer_target(item)?;
    let files = crate::scanner::dir_files(&dir);
    let hit = files.iter().find(|f| is_trailer_of(f, &stem)).or_else(|| {
        // série : toute vidéo complète posée dans « trailers » compte
        (item.kind == crate::models::Kind::Tv).then(|| files.iter().find(|f| crate::parse::is_video(Path::new(f)) && !f.to_lowercase().ends_with(".part"))).flatten()
    });
    hit.map(|f| dir.join(f))
}


// ───────────── ffmpeg / ffprobe (qualité des fichiers, captures d'image) ─────────────

const FFMPEG_ZIP: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
const FFMPEG_SUM: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip.sha256";

/// « C:\Windows\System32\tar.exe » s'il existe, sinon « tar ».
fn system_tar() -> String {
    std::env::var_os("SystemRoot")
        .map(|r| PathBuf::from(r).join("System32").join("tar.exe"))
        .filter(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "tar".into())
}

fn ffmpeg_dir() -> Option<PathBuf> {
    tools_dir().map(|d| d.join("ffmpeg"))
}

/// Programme à lancer : celui préparé par l'appli s'il existe, sinon celui installé sur le PC.
pub fn tool(name: &str) -> String {
    ffmpeg_dir().map(|d| d.join(format!("{name}.exe"))).filter(|p| p.exists()).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| name.to_string())
}

fn works(program: &str) -> bool {
    let mut c = std::process::Command::new(program);
    c.arg("-version").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let Ok(mut child) = c.spawn() else { return false };
    // jamais bloqué par un programme qui ne répond pas : 15 s au plus
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return st.success(),
            Ok(None) if start.elapsed() < std::time::Duration::from_secs(15) => std::thread::sleep(std::time::Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// ffmpeg et ffprobe sont-ils utilisables (préparés par l'appli ou installés sur le PC) ?
pub fn ffmpeg_ready() -> bool {
    works(&tool("ffmpeg")) && works(&tool("ffprobe"))
}

/// Prépare ffmpeg sans rien demander : version officielle « essentials » de gyan.dev (lien donné
/// par ffmpeg.org), vérifiée par son empreinte SHA-256, extraite dans le dossier de l'appli.
pub async fn ensure_ffmpeg(http: &reqwest::Client, on: OnProgress<'_>) -> anyhow::Result<bool> {
    if ffmpeg_ready() {
        return Ok(false);
    }
    let dir = ffmpeg_dir().ok_or_else(|| anyhow::anyhow!("{}", tr!("dossier de l'appli introuvable", "app folder not found")))?;
    let base = dir.parent().map(Path::to_path_buf).unwrap_or_else(|| dir.clone());
    tokio::fs::create_dir_all(&base).await?;
    let want = http.get(FFMPEG_SUM).send().await?.error_for_status()?.text().await?;
    let want = want.split_whitespace().next().unwrap_or("").to_lowercase();
    let bytes = download(http, FFMPEG_ZIP, 1800, on).await?;
    if want.len() != 64 || sha256_hex(&bytes) != want {
        anyhow::bail!("{}", tr!("ffmpeg téléchargé mais son empreinte ne correspond pas : fichier refusé", "ffmpeg downloaded but its checksum does not match: file rejected"));
    }
    let zip = base.join("ffmpeg.zip");
    let tmp = base.join("ffmpeg-tmp");
    let _ = tokio::fs::remove_dir_all(&tmp).await;
    tokio::fs::create_dir_all(&tmp).await?;
    tokio::fs::write(&zip, &bytes).await?;
    drop(bytes);
    // tar.exe est fourni avec Windows 10 et 11 et sait ouvrir les .zip ; celui de Windows d'abord
    // (pas un autre « tar » trouvé dans le PATH), 10 min au plus
    let mut c = cmd(&system_tar());
    c.arg("-xf").arg(&zip).arg("-C").arg(&tmp);
    let o = output_within(c, 600).await;
    let _ = tokio::fs::remove_file(&zip).await;
    if !o.is_some_and(|o| o.status.success()) {
        let _ = tokio::fs::remove_dir_all(&tmp).await;
        anyhow::bail!("{}", tr!("impossible d'extraire ffmpeg", "could not extract ffmpeg"));
    }
    // …/ffmpeg-x.y-essentials_build/bin/ffmpeg.exe
    let mut found = None;
    let mut stack = vec![tmp.clone()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("ffprobe.exe")) {
                found = p.parent().map(Path::to_path_buf);
            }
        }
    }
    let bin = found.ok_or_else(|| anyhow::anyhow!("{}", tr!("ffmpeg introuvable dans l'archive", "ffmpeg not found in the archive")))?;
    let _ = tokio::fs::remove_dir_all(&dir).await;
    tokio::fs::create_dir_all(&dir).await?;
    for n in ["ffmpeg.exe", "ffprobe.exe"] {
        tokio::fs::rename(bin.join(n), dir.join(n)).await?;
    }
    let _ = tokio::fs::remove_dir_all(&tmp).await;
    Ok(true)
}

/// Une bande-annonce existe déjà pour cette vidéo (« Film-trailer.mp4 », « Film-trailer.mkv »…) ?
pub fn has_trailer(dir: &Path, stem: &str, files: &[String]) -> bool {
    let _ = dir;
    files.iter().any(|f| is_trailer_of(f, stem))
}

/// « Film-trailer.mp4 » est la bande-annonce de « Film » ; pas un reste de téléchargement interrompu
/// (« Film-trailer.mp4.part », « Film-trailer.f137.mp4 »…).
fn is_trailer_of(file: &str, stem: &str) -> bool {
    let (f, p) = (file.to_lowercase(), format!("{}-trailer.", stem.to_lowercase()));
    f.starts_with(&p) && !is_partial(&f[p.len()..])
}

/// Reste de yt-dlp après le préfixe « …-trailer. » : « mp4.part », « temp.mp4 », « f137.mp4 », « mp4.ytdl ».
fn is_partial(rest: &str) -> bool {
    let rest = rest.to_lowercase();
    let fmt = rest.split('.').next().is_some_and(|x| x.len() > 1 && x.starts_with('f') && x[1..].chars().all(|c| c.is_ascii_digit()));
    rest.ends_with(".part") || rest.ends_with(".ytdl") || rest.contains(".part-frag") || rest.starts_with("temp.") || fmt
}

/// Efface les restes d'un téléchargement de bande-annonce interrompu (jamais une bande-annonce complète).
fn remove_partials(dir: &Path, stem: &str) {
    let p = format!("{}-trailer.", stem.to_lowercase());
    for f in crate::scanner::dir_files(dir) {
        let l = f.to_lowercase();
        if l.starts_with(&p) && is_partial(&l[p.len()..]) {
            let _ = std::fs::remove_file(dir.join(&f));
        }
    }
}

/// Télécharge la bande-annonce à côté du film : « <nom de la vidéo>-trailer.mp4 » (1080p au plus).
pub async fn download_trailer(tool: &Path, key: &str, dir: &Path, stem: &str, ffmpeg: bool) -> anyhow::Result<PathBuf> {
    if !valid_key(key) {
        anyhow::bail!("{}", tr!("bande-annonce : identifiant YouTube invalide", "trailer: invalid YouTube id"));
    }
    // « % » est spécial dans le modèle de nom de yt-dlp (« 100% Loup (2020) ») : doublé
    let _ = std::fs::create_dir_all(dir);
    let out = format!("{}-trailer.%(ext)s", dir.join(stem).to_string_lossy().replace('%', "%%"));
    // sans ffmpeg, yt-dlp ne peut pas assembler image + son : on prend un fichier tout-en-un
    let format = if ffmpeg { "bv*[height<=1080][ext=mp4]+ba[ext=m4a]/b[height<=1080][ext=mp4]/b[height<=1080]/b" } else { "b[ext=mp4]/b" };
    let mut c = cmd(&tool.to_string_lossy());
    c.args(["--no-playlist", "--quiet", "--no-warnings", "-f", format]);
    if ffmpeg {
        c.args(["--merge-output-format", "mp4"]);
    }
    c.arg("-o").arg(&out).arg(format!("https://www.youtube.com/watch?v={key}"));
    // `kill_on_drop` : yt-dlp est arrêté quand le délai est dépassé
    let res = tokio::time::timeout(std::time::Duration::from_secs(300), c.output()).await;
    let failed = |msg: String| {
        remove_partials(dir, stem);
        anyhow::anyhow!("{msg}")
    };
    let o = match res {
        Ok(Ok(o)) => o,
        Ok(Err(e)) => return Err(failed(e.to_string())),
        Err(_) => return Err(failed(tr!("trop long (plus de 5 min)", "took too long (over 5 min)"))),
    };
    if !o.status.success() {
        let err = String::from_utf8_lossy(&o.stderr);
        let last = err.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("yt-dlp").to_string();
        return Err(failed(last));
    }
    let files = crate::scanner::dir_files(dir);
    files
        .iter()
        .find(|f| is_trailer_of(f, stem))
        .map(|f| dir.join(f))
        .ok_or_else(|| anyhow::anyhow!("{}", tr!("fichier introuvable après le téléchargement", "file not found after download")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_omdb_ratings() {
        let v = json!({ "Response": "True", "imdbRating": "8.8", "imdbVotes": "2,345,678",
            "Ratings": [{ "Source": "Internet Movie Database", "Value": "8.8/10" }, { "Source": "Rotten Tomatoes", "Value": "87%" }, { "Source": "Metacritic", "Value": "74/100" }] });
        let r = parse_omdb(&v).unwrap();
        assert_eq!((r.imdb, r.imdb_votes, r.rotten, r.metacritic), (Some(8.8), Some(2_345_678), Some(87), Some(74)));
        assert!(parse_omdb(&json!({ "Response": "False" })).is_none());
        assert!(parse_omdb(&json!({ "Response": "True", "imdbRating": "N/A" })).is_none());
    }

    #[test]
    fn reads_the_ytdlp_checksum() {
        let sums = "aaa  yt-dlp
BBB  yt-dlp.exe
ccc  yt-dlp_x86.exe
";
        assert_eq!(expected_sum(sums).as_deref(), Some("bbb"));
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn picks_the_best_trailer() {
        let d = json!({ "videos": { "results": [
            { "site": "YouTube", "key": "teaser", "type": "Teaser", "iso_639_1": "fr" },
            { "site": "YouTube", "key": "en", "type": "Trailer", "iso_639_1": "en", "official": true },
            { "site": "YouTube", "key": "fr", "type": "Trailer", "iso_639_1": "fr" },
            { "site": "Vimeo", "key": "x", "type": "Trailer", "iso_639_1": "fr" },
            { "site": "YouTube", "key": "clip", "type": "Clip", "iso_639_1": "fr" } ] } });
        assert_eq!(best_trailer(&d, "fr").as_deref(), Some("fr"));
        assert_eq!(best_trailer(&d, "de").as_deref(), Some("en"));
        assert!(best_trailer(&json!({}), "fr").is_none());
        // clé bizarre venue des données TMDB : jamais passée à yt-dlp
        let bad = json!({ "videos": { "results": [{ "site": "YouTube", "key": "x&list=1 --exec", "type": "Trailer" }] } });
        assert!(best_trailer(&bad, "fr").is_none());
    }

    #[test]
    fn interrupted_trailer_downloads_are_not_trailers() {
        let files: Vec<String> = ["Film.mkv", "Film-trailer.mp4.part", "Film-trailer.f137.mp4", "Film-trailer.temp.mp4"].iter().map(|s| s.to_string()).collect();
        assert!(!has_trailer(Path::new("."), "Film", &files));
        assert!(has_trailer(Path::new("."), "film", &["Film-trailer.mp4".to_string()]));
        assert!(has_trailer(Path::new("."), "Film", &["Film-trailer.flv".to_string()]));
    }
}
