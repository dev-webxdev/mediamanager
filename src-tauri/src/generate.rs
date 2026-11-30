//! Génération : NFO, affiches, fanart, logos, miniatures, sous-titres.
use crate::models::{Episode, GenOptions, Kind, LogEntry, MediaItem, Settings};
use crate::scanner::{dir_files, is_alone, refresh_status, stem_of};
use crate::subtitles::{OpenSubs, Target};
use crate::tmdb::{pick_image, s, year_of, Tmdb};
use crate::nfo;
use crate::util::{cmd, LockExt};
use anyhow::{anyhow, Result};
use futures::StreamExt;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

pub struct Ctx {
    pub app: Option<AppHandle>,
    pub settings: Settings,
    pub tmdb: Tmdb,
    pub http: reqwest::Client,
    pub subs: Option<OpenSubs>,
    pub opts: GenOptions,
    pub quota_logged: std::sync::atomic::AtomicBool,
    /// vidéos pour lesquelles aucun sous-titre n'a été trouvé pendant cette génération
    pub subs_not_found: std::sync::Mutex<std::collections::HashSet<String>>,
    /// ce qui s'est révélé introuvable, par chemin (film, dossier de série ou épisode)
    pub unavail: std::sync::Mutex<std::collections::HashMap<String, Vec<String>>>,
    /// ffmpeg présent (assemblage image + son des bandes-annonces)
    pub ffmpeg: bool,
    /// outil des bandes-annonces (téléchargé par l'appli si besoin)
    pub ytdlp: Option<PathBuf>,
    /// avancement de la génération (éléments terminés, total) : affiché pendant les étapes longues
    pub counts: (std::sync::atomic::AtomicUsize, std::sync::atomic::AtomicUsize),
}

impl Ctx {
    pub fn log(&self, level: &str, message: impl Into<String>) {
        let entry = LogEntry { level: level.into(), message: message.into() };
        match &self.app {
            Some(app) => {
                let _ = app.emit("log", entry);
            }
            None => eprintln!("[{}] {}", entry.level, entry.message),
        }
    }
    /// Note qu'une ressource n'existe nulle part pour ce chemin (ne sera pas comptée comme manquante).
    fn mark(&self, path: &str, key: &str) {
        let mut m = self.unavail.locked();
        let v = m.entry(path.to_string()).or_default();
        if !v.iter().any(|k| k == key) {
            v.push(key.to_string());
        }
    }

    fn unavailable_for(&self, path: &str) -> Vec<String> {
        self.unavail.locked().get(path).cloned().unwrap_or_default()
    }

    /// Erreur de sous-titres : le quota n'est signalé qu'une fois pour toute la génération.
    fn sub_error(&self, video: &Path, e: anyhow::Error) {
        let msg = e.to_string();
        if msg.contains("quota") || msg.contains("refuse le téléchargement") || msg.contains("refused the download") {
            if !self.quota_logged.swap(true, std::sync::atomic::Ordering::SeqCst) {
                self.log("warn", tr!("Sous-titres : {msg}", "Subtitles: {msg}"));
            }
        } else {
            self.log("warn", tr!("Sous-titres {} : {msg}", "Subtitles {}: {msg}", file_name(video)));
        }
    }

    fn lang_short(&self) -> &str {
        self.settings.language.split('-').next().unwrap_or("fr")
    }
    fn country(&self) -> &str {
        self.settings.language.split('-').nth(1).unwrap_or("FR")
    }
    fn should_write(&self, p: &Path) -> bool {
        self.settings.overwrite || !p.exists()
    }

    async fn write_text(&self, p: &Path, content: &str) -> Result<bool> {
        if !self.should_write(p) {
            return Ok(false);
        }
        write_file(p, content.as_bytes()).await?;
        Ok(true)
    }

    async fn download(&self, tmdb_path: Option<String>, dest: &Path) -> Result<bool> {
        let Some(tp) = tmdb_path else { return Ok(false) };
        if !self.should_write(dest) {
            return Ok(false);
        }
        let bytes = self.http.get(crate::custom::full_url(&tp)).send().await?.error_for_status()?.bytes().await?;
        write_file(dest, &bytes).await?;
        Ok(true)
    }

    /// Capture d'une image de la vidéo avec ffmpeg (à ~25 % de la durée).
    async fn capture(&self, video: &Path, dest: &Path) -> Result<bool> {
        if !self.settings.capture_fallback || !self.should_write(dest) {
            return Ok(false);
        }
        let duration = ffprobe_duration(video).await.unwrap_or(600.0);
        let at = (duration * 0.25).max(1.0);
        let mut c = cmd(&crate::extra::tool("ffmpeg"));
        c.args(["-y", "-loglevel", "error", "-ss", &format!("{at:.0}"), "-i"])
            .arg(video)
            .args(["-frames:v", "1", "-vf", "scale=1280:-2", "-q:v", "3"])
            .arg(dest);
        // trop long : ffmpeg est arrêté (kill_on_drop), une image à moitié écrite est retirée
        let out = match tokio::time::timeout(std::time::Duration::from_secs(CAPTURE_SECS), c.output()).await {
            Ok(r) => r.map_err(|_| anyhow!("{}", tr!("ffmpeg introuvable (installe ffmpeg pour les captures)", "ffmpeg not found (install ffmpeg to capture frames)")))?,
            Err(_) => {
                let _ = tokio::fs::remove_file(dest).await;
                self.log("warn", tr!("Capture d'image trop longue pour {}, abandonnée", "Frame capture took too long for {}, gave up", file_name(video)));
                return Ok(false);
            }
        };
        Ok(out.status.success() && dest.exists())
    }

    async fn subtitles(&self, video: &Path, target: Target, embedded: Option<&crate::media::MediaInfo>) -> Result<usize> {
        let Some(os) = &self.subs else { return Ok(0) };
        let dir = video.parent().unwrap_or(Path::new("."));
        let stem = stem_of(video);
        let files = dir_files(dir);
        let mut got = 0;
        let langs: Vec<String> = self.settings.subtitle_languages.split(',').map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect();
        for (i, lang) in langs.iter().enumerate() {
            // un sous-titre existant n'est jamais retéléchargé (même avec « Écraser ») : préserve le quota
            // et les sous-titres choisis à la main
            if crate::scanner::has_sub_lang(&files, &stem, lang, i == 0) {
                continue;
            }
            // déjà présent dans le fichier vidéo (piste intégrée complète) : inutile d'utiliser le quota
            if embedded.map(|m| crate::scanner::lang_covered(m, lang)).unwrap_or(false) {
                continue;
            }
            match os.fetch(video, &target, lang).await? {
                Some(bytes) => {
                    write_file(&dir.join(format!("{stem}.{lang}.srt")), &bytes).await?;
                    got += 1;
                }
                None => {
                    self.subs_not_found.locked().insert(video.to_string_lossy().to_string());
                    self.log("warn", tr!("Aucun sous-titre « {lang} » trouvé pour {} (nouvel essai dans 14 jours)", "No \"{lang}\" subtitles found for {} (will retry in 14 days)", file_name(video)));
                }
            }
        }
        Ok(got)
    }
}

/// Écrit dans un fichier temporaire puis renomme : une coupure réseau en cours d'écriture ne laisse
/// pas un NFO / une image tronqué(e), que la génération suivante croirait complet(e) et garderait.
/// Remplace le fichier existant (option « Écraser »).
pub async fn write_file(p: &Path, bytes: &[u8]) -> Result<()> {
    Ok(crate::util::write_atomic_async(p, bytes).await?)
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

/// Durées maximales : un fichier illisible ou un NAS qui ne répond plus ne bloque pas la génération.
const PROBE_SECS: u64 = 60;
const CAPTURE_SECS: u64 = 120;

async fn ffprobe_duration(video: &Path) -> Option<f64> {
    let mut c = cmd(&crate::extra::tool("ffprobe"));
    c.args(["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1"]).arg(video);
    let out = crate::util::output_within(c, PROBE_SECS).await?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

fn fill_item(item: &mut MediaItem, d: &Value) {
    let kind = item.kind;
    let title = if kind == Kind::Movie { s(d, "title") } else { s(d, "name") };
    item.title = title.or(item.title.take());
    item.original_title = if kind == Kind::Movie { s(d, "original_title") } else { s(d, "original_name") };
    item.year = year_of(if kind == Kind::Movie { s(d, "release_date") } else { s(d, "first_air_date") }).or(item.year);
    item.overview = s(d, "overview").or(item.overview.take());
    item.tagline = s(d, "tagline");
    item.poster_path = s(d, "poster_path").or(item.poster_path.take());
    item.backdrop_path = s(d, "backdrop_path").or(item.backdrop_path.take());
    item.rating = d["vote_average"].as_f64().map(|r| r as f32);
    item.runtime = d["runtime"]
        .as_u64()
        .or_else(|| d["episode_run_time"].as_array().and_then(|a| a.first()).and_then(|x| x.as_u64()))
        .map(|r| r as u32);
    let g: Vec<String> = d["genres"].as_array().map(|a| a.iter().filter_map(|x| s(x, "name")).collect()).unwrap_or_default();
    if !g.is_empty() {
        item.genres = g;
    }
    if kind == Kind::Movie {
        set_collection(item, d);
    }
}

/// Mémorise la saga TMDB d'un film à partir de ses détails.
pub fn set_collection(item: &mut MediaItem, d: &Value) {
    let c = &d["belongs_to_collection"];
    item.collection_id = c["id"].as_u64();
    item.collection_name = s(c, "name");
    item.collection_poster = s(c, "poster_path");
    item.collection_checked = true;
}

/// Ajoute ce qui s'est révélé introuvable (garde ce qui l'était déjà : une génération partielle
/// ne revérifie pas tout). Si la ressource apparaît plus tard, le fichier existe et elle n'est plus « manquante ».
fn merge_unavailable(dst: &mut Vec<String>, new: Vec<String>) {
    for k in new {
        if !dst.contains(&k) {
            dst.push(k);
        }
    }
}

/// Fiche de série présentée comme un film (fichier rangé dans Films mais identifié comme série TMDB).
pub fn tv_as_movie(mut d: Value) -> Value {
    let pick = |d: &Value, k: &str| d.get(k).cloned().unwrap_or(Value::Null);
    d["title"] = pick(&d, "name");
    d["original_title"] = pick(&d, "original_name");
    d["release_date"] = pick(&d, "first_air_date");
    d["runtime"] = d["episode_run_time"].as_array().and_then(|a| a.first().cloned()).unwrap_or(Value::Null);
    d["production_companies"] = pick(&d, "networks");
    d["belongs_to_collection"] = Value::Null;
    d
}

/// Détails dans la langue choisie, avec résumé de secours dans la langue 2.
pub async fn details_with_fallback(ctx: &Ctx, kind: Kind, id: u64) -> Result<Value> {
    let mut d = ctx.tmdb.details(kind, id, &ctx.settings.language).await?;
    if s(&d, "overview").is_none() && !ctx.settings.fallback_language.is_empty() {
        if let Ok(en) = ctx.tmdb.basic(kind, id, &ctx.settings.fallback_language).await {
            d["overview"] = en["overview"].clone();
            if s(&d, "tagline").is_none() {
                d["tagline"] = en["tagline"].clone();
            }
        }
    }
    Ok(d)
}

pub async fn generate_item(ctx: &Ctx, item: &mut MediaItem, root: &Path) -> Result<Vec<String>> {
    let id = item.tmdb_id.ok_or_else(|| anyhow!("{}", tr!("pas encore identifié sur TMDB", "not identified on TMDB yet")))?;
    let eff = item.tmdb_kind.unwrap_or(item.kind);
    let mut d = details_with_fallback(ctx, eff, id).await?;
    if item.kind == Kind::Movie && eff == Kind::Tv {
        d = tv_as_movie(d);
    }
    if let Some(e) = &item.edits {
        crate::custom::apply(&mut d, item.kind == Kind::Movie, e);
    }
    // bande-annonce (lien dans la NFO) et notes d'autres sites
    if let Some(key) = crate::extra::best_trailer(&d, ctx.lang_short()) {
        d["mm_trailer_key"] = key.clone().into();
        item.trailer_key = Some(key.clone());
        d["mm_trailer"] = crate::extra::trailer_link(&key).into();
    }
    if let Some(imdb) = crate::extra::imdb_id(&d) {
        if let Some(r) = crate::extra::omdb(&ctx.http, &ctx.settings.omdb_key, &imdb).await {
            crate::extra::put_ratings(&mut d, &r);
            item.ext_ratings = Some(r);
        }
    }
    fill_item(item, &d);
    let done = match item.kind {
        Kind::Movie => {
            let r = gen_movie(ctx, item, &d, root).await?;
            if ctx.opts.subtitles {
                let missed = ctx.subs_not_found.locked().contains(&item.path);
                item.subs_not_found_at = if missed { crate::scanner::now_secs() } else { item.subs_not_found_at };
                let recent = item.subs_not_found_at > 0 && crate::scanner::now_secs().saturating_sub(item.subs_not_found_at) < 14 * 24 * 3600;
                if recent {
                    ctx.mark(&item.path, "subtitles");
                }
            }
            merge_unavailable(&mut item.unavailable, ctx.unavailable_for(&item.path));
            r
        }
        Kind::Tv => {
            let mut r = gen_tv(ctx, item, &d, root).await?;
            // bande-annonce de la série : dans son sous-dossier « trailers »
            if ctx.opts.trailers && !crate::scanner::same_path(Path::new(&item.path), root) {
                match (s(&d, "mm_trailer_key"), crate::extra::trailer_target(item)) {
                    (Some(key), Some((dir, stem))) if crate::extra::item_trailer(item).is_none() => {
                        let tool = ctx.ytdlp.clone().unwrap_or_else(|| PathBuf::from("yt-dlp"));
                        match crate::extra::download_trailer(&tool, &key, &dir, &stem, ctx.ffmpeg).await {
                            Ok(_) => r.push(tr!("bande-annonce", "trailer")),
                            Err(e) => ctx.log("warn", tr!("{stem} : bande-annonce non téléchargée ({e})", "{stem}: trailer not downloaded ({e})")),
                        }
                    }
                    (None, _) => ctx.mark(&item.path, "trailer"),
                    _ => {}
                }
            }
            merge_unavailable(&mut item.unavailable, ctx.unavailable_for(&item.path));
            for ep in item.episodes.iter_mut() {
                merge_unavailable(&mut ep.unavailable, ctx.unavailable_for(&ep.path));
            }
            r
        }
    };
    refresh_status(item, root);
    Ok(done)
}

async fn gen_movie(ctx: &Ctx, item: &MediaItem, d: &Value, root: &Path) -> Result<Vec<String>> {
    let video = PathBuf::from(&item.path);
    let dir = video.parent().ok_or_else(|| anyhow!("{}", tr!("chemin invalide", "invalid path")))?.to_path_buf();
    let stem = stem_of(&video);
    let alone = is_alone(&video, root);
    // Convention : tout est préfixé par le nom de la vidéo
    // "Film (2006).nfo", "Film (2006)-poster.jpg", "-fanart.jpg", "-clearlogo.png", "-landscape.jpg"
    let name = |suffix: &str, ext: &str| -> PathBuf { dir.join(format!("{stem}-{suffix}.{ext}")) };
    // fiches d'un autre film (identification corrigée depuis) : refaites
    if stale(&dir.join(format!("{stem}.nfo")), item.tmdb_id.unwrap_or(0)) {
        ctx.log("info", tr!("{} : fiches d'un autre film trouvées, elles sont remplacées", "{}: files from another movie found, replacing them", file_name(&video)));
        let mut old = vec![dir.join(format!("{stem}.nfo"))];
        old.extend(["poster", "fanart", "landscape"].iter().map(|n| name(*n, "jpg")));
        old.extend(["clearlogo", "logo"].iter().map(|n| name(*n, "png")));
        if alone {
            old.extend(["poster.jpg", "fanart.jpg", "clearlogo.png", "landscape.jpg"].iter().map(|f| dir.join(f)));
        }
        remove_all(old);
    }
    // Image déjà présente sous un autre nom (poster.jpg, folder.jpg, -logo.png…) : on ne crée pas de doublon
    let files: Vec<String> = dir_files(&dir).into_iter().map(|f| f.to_lowercase()).collect();
    let exists = |names: &[&str]| -> bool {
        !ctx.settings.overwrite
            && names.iter().any(|n| {
                let prefixed = format!("{}-{n}.", stem.to_lowercase());
                let generic = format!("{n}.");
                files.iter().any(|f| f.starts_with(&prefixed) || (alone && f.starts_with(&generic)))
            })
    };
    let lang = ctx.lang_short().to_string();
    let mut done = vec![];
    if ctx.opts.nfo && ctx.write_text(&dir.join(format!("{stem}.nfo")), &nfo::movie(d, ctx.country())).await? {
        done.push("NFO".into());
    }
    if ctx.opts.images {
        if !exists(&["poster", "folder", "cover"]) {
            let poster = item.art.get("poster").cloned().or_else(|| pick_image(d, "posters", &[Some(&lang), Some("en"), None])).or_else(|| s(d, "poster_path"));
            if poster.is_none() {
                ctx.mark(&item.path, "poster");
            }
            if ctx.download(poster, &name("poster", "jpg")).await? {
                done.push(tr!("affiche", "poster"));
            }
        }
        if !exists(&["fanart", "backdrop", "background"]) {
            let fanart = item.art.get("fanart").cloned().or_else(|| pick_image(d, "backdrops", &[None, Some(&lang), Some("en")])).or_else(|| s(d, "backdrop_path"));
            if fanart.is_none() {
                ctx.mark(&item.path, "fanart");
            }
            if ctx.download(fanart, &name("fanart", "jpg")).await? {
                done.push(tr!("fanart", "backdrop"));
            }
        }
        if !exists(&["clearlogo", "logo"]) {
            let logo = item.art.get("clearlogo").cloned().or_else(|| pick_image(d, "logos", &[Some(&lang), Some("en")]));
            if ctx.download(logo, &name("clearlogo", "png")).await? {
                done.push("logo".into());
            }
        }
    }
    if ctx.opts.thumbs && !exists(&["landscape", "thumb"]) {
        let dest = name("landscape", "jpg");
        let land = item.art.get("landscape").cloned().or_else(|| pick_image(d, "backdrops", &[Some(&lang), Some("en")])).or_else(|| s(d, "backdrop_path"));
        if ctx.download(land, &dest).await? || ctx.capture(&video, &dest).await? {
            done.push(tr!("miniature", "thumbnail"));
        } else {
            ctx.mark(&item.path, "thumb");
            ctx.log("warn", tr!("{} : aucune miniature disponible (ni TMDB, ni capture vidéo)", "{}: no thumbnail available (neither TMDB nor video capture)", file_name(&video)));
        }
    }
    if ctx.opts.trailers {
        if let Some(key) = s(d, "mm_trailer_key") {
            if !crate::extra::has_trailer(&dir, &stem, &dir_files(&dir)) {
                let tool = ctx.ytdlp.clone().unwrap_or_else(|| PathBuf::from("yt-dlp"));
                if let Some(app) = &ctx.app {
                    use std::sync::atomic::Ordering::Relaxed;
                    let title = item.title.clone().unwrap_or_else(|| item.guess_title.clone());
                    let _ = app.emit("progress", crate::models::Progress {
                        task: "generate".into(),
                        current: ctx.counts.0.load(Relaxed),
                        total: ctx.counts.1.load(Relaxed),
                        label: tr!("Bande-annonce de « {title} »…", "Trailer for \"{title}\"…"),
                        done: false,
                    });
                }
                match crate::extra::download_trailer(&tool, &key, &dir, &stem, ctx.ffmpeg).await {
                    Ok(_) => done.push(tr!("bande-annonce", "trailer")),
                    Err(e) => ctx.log("warn", tr!("{} : bande-annonce non téléchargée ({e})", "{}: trailer not downloaded ({e})", file_name(&video))),
                }
            }
        } else {
            // TMDB n'a aucune bande-annonce : inutile de la redemander à chaque fois
            ctx.mark(&item.path, "trailer");
        }
    }
    if ctx.opts.subtitles {
        // déjà cherché récemment sans résultat : on ne réinterroge pas OpenSubtitles avant 14 jours
        let recently_missed = item.subs_not_found_at > 0 && crate::scanner::now_secs().saturating_sub(item.subs_not_found_at) < 14 * 24 * 3600;
        let res = if recently_missed { Ok(0) } else { ctx.subtitles(&video, Target::Movie { tmdb_id: item.tmdb_id.unwrap_or(0) }, crate::scanner::effective_media(item).as_ref()).await };
        match res {
            Ok(n) if n > 0 => done.push(tr!("{n} sous-titre(s)", "{n} subtitle(s)")),
            Ok(_) => {}
            Err(e) => ctx.sub_error(&video, e),
        }
    }
    Ok(done)
}

/// Identifiant TMDB écrit dans un NFO existant (None : absent ou illisible).
pub fn nfo_tmdb_id(p: &Path) -> Option<u64> {
    let t = std::fs::read_to_string(p).ok()?;
    let rest = &t[t.find("<uniqueid type=\"tmdb\"")?..];
    let rest = &rest[rest.find('>')? + 1..];
    rest[..rest.find('<')?].trim().parse().ok()
}

/// NFO écrit pour une autre fiche TMDB (ancienne identification) : ses fichiers sont à refaire.
fn stale(p: &Path, tmdb_id: u64) -> bool {
    tmdb_id > 0 && nfo_tmdb_id(p).map(|id| id != tmdb_id).unwrap_or(false)
}

fn remove_all(paths: impl IntoIterator<Item = PathBuf>) {
    for p in paths {
        let _ = std::fs::remove_file(p);
    }
}

async fn gen_tv(ctx: &Ctx, item: &mut MediaItem, d: &Value, root: &Path) -> Result<Vec<String>> {
    let show_id = item.tmdb_id.unwrap_or(0);
    let sd = PathBuf::from(&item.path);
    // jamais de tvshow.nfo / poster.jpg à la racine de la bibliothèque (épisodes en vrac)
    let has_dir = sd.is_dir() && !crate::scanner::same_path(&sd, root);
    let lang = ctx.lang_short().to_string();
    let show_title = s(d, "name").unwrap_or_default();
    let mut done = vec![];
    // fiches d'une autre série (identification corrigée depuis) : tout est refait,
    // sinon Jellyfin/Plex voient le même identifiant et fusionnent les séries
    if has_dir && stale(&sd.join("tvshow.nfo"), show_id) {
        ctx.log("info", tr!("{show_title} : fiches d'une autre série trouvées, elles sont remplacées", "{show_title}: files from another TV show found, replacing them"));
        let mut old: Vec<PathBuf> = ["tvshow.nfo", "poster.jpg", "fanart.jpg", "clearlogo.png", "logo.png", "landscape.jpg"].iter().map(|f| sd.join(f)).collect();
        old.extend(dir_files(&sd).into_iter().filter(|f| f.to_lowercase().starts_with("season") && f.to_lowercase().ends_with("-poster.jpg")).map(|f| sd.join(f)));
        for ep in &item.episodes {
            let v = PathBuf::from(&ep.path);
            if let Some(dir) = v.parent() {
                let stem = stem_of(&v);
                old.push(dir.join(format!("{stem}.nfo")));
                old.push(dir.join(format!("{stem}-thumb.jpg")));
            }
        }
        remove_all(old);
    }
    if has_dir {
        if ctx.opts.nfo && ctx.write_text(&sd.join("tvshow.nfo"), &nfo::tvshow(d, ctx.country())).await? {
            done.push(tr!("NFO série", "TV show NFO"));
        }
        if ctx.opts.images {
            let poster = item.art.get("poster").cloned().or_else(|| pick_image(d, "posters", &[Some(&lang), Some("en"), None])).or_else(|| s(d, "poster_path"));
            if poster.is_none() {
                ctx.mark(&item.path, "poster");
            }
            ctx.download(poster, &sd.join("poster.jpg")).await?;
            let fanart = item.art.get("fanart").cloned().or_else(|| pick_image(d, "backdrops", &[None, Some(&lang), Some("en")])).or_else(|| s(d, "backdrop_path"));
            if fanart.is_none() {
                ctx.mark(&item.path, "fanart");
            }
            ctx.download(fanart, &sd.join("fanart.jpg")).await?;
            let logo = item.art.get("clearlogo").cloned().or_else(|| pick_image(d, "logos", &[Some(&lang), Some("en")]));
            if !sd.join("logo.png").exists() {
                ctx.download(logo, &sd.join("clearlogo.png")).await?;
            }
            let land = item.art.get("landscape").cloned().or_else(|| pick_image(d, "backdrops", &[Some(&lang), Some("en")]));
            ctx.download(land, &sd.join("landscape.jpg")).await?;
            done.push(tr!("images série", "TV show images"));
        }
    } else {
        ctx.log("info", tr!("{show_title} : épisodes en vrac, renomme la série pour créer son dossier et ses images.", "{show_title}: loose episodes, rename the TV show to create its folder and images."));
    }

    // pistes audio de la série (1er épisode) : une série en français n'a pas besoin de sous-titres français
    let show_media = crate::scanner::effective_media(item);
    // numérotation absolue (anime « Titre - 1071 », dossier « Season 2 » numéroté 13-24) :
    // rangée dans les saisons TMDB avant tout le reste (NFO, vignettes, ordres alternatifs, renommage)
    let abs = crate::episodes::remap_absolute(d, &mut item.episodes);
    if abs > 0 {
        item.episodes.sort_by_key(|e| (e.season, e.episode));
        ctx.log("info", tr!("{show_title} : {abs} épisode(s) en numérotation absolue rangé(s) dans les saisons TMDB", "{show_title}: {abs} absolute-numbered episode(s) placed in TMDB seasons"));
    }
    let seasons: BTreeSet<u32> = item.episodes.iter().map(|e| e.season).collect();
    let remap = alt_order(ctx, item, d, show_id, &show_title).await;
    let mut ep_count = 0usize;
    for season in seasons {
        let remapped = remap.get(&season).cloned();
        let sj = match remapped.clone() {
            Some(v) => v,
            None => match ctx.tmdb.season(show_id, season, &ctx.settings.language).await {
                Ok(v) => v,
                Err(e) => {
                    ctx.log("warn", tr!("{show_title} saison {season} : {e}", "{show_title} season {season}: {e}"));
                    Value::Null
                }
            },
        };
        // résumé de secours si des épisodes n'ont pas de résumé dans la langue choisie
        let needs_fb = remapped.is_none() && sj["episodes"].as_array().map(|a| a.iter().any(|e| s(e, "overview").is_none())).unwrap_or(false);
        let fb = if needs_fb && !ctx.settings.fallback_language.is_empty() {
            ctx.tmdb.season(show_id, season, &ctx.settings.fallback_language).await.ok()
        } else {
            None
        };
        if has_dir && ctx.opts.images {
            let name = if season == 0 { "season-specials-poster.jpg".to_string() } else { format!("season{season:02}-poster.jpg") };
            let _ = ctx.download(s(&sj, "poster_path"), &sd.join(name)).await;
        }
        // futures construites dans une boucle (pas de closure) : évite les soucis de durée de vie
        let mut futs = Vec::new();
        for ep in item.episodes.iter_mut().filter(|e| e.season == season) {
            futs.push(episode_task(ctx, ep, &sj, fb.as_ref(), &show_title, show_id, show_media.as_ref()));
        }
        let results: Vec<usize> = futures::stream::iter(futs).buffer_unordered(4).collect().await;
        ep_count += results.iter().sum::<usize>();
    }
    done.push(tr!("{ep_count} épisode(s)", "{ep_count} episode(s)"));
    Ok(done)
}

/// Fichiers numérotés autrement que TMDB (ex : parties Netflix de La casa de papel) :
/// cherche parmi les ordres alternatifs TMDB celui qui correspond aux fichiers.
async fn alt_order(ctx: &Ctx, item: &MediaItem, d: &Value, show_id: u64, show_title: &str) -> std::collections::BTreeMap<u32, Value> {
    let mut files = std::collections::BTreeMap::<u32, u32>::new();
    for e in item.episodes.iter().filter(|e| e.season > 0) {
        let m = files.entry(e.season).or_default();
        *m = (*m).max(e.episode_end.unwrap_or(e.episode));
    }
    if !crate::episodes::numbering_mismatch(d, &files) {
        return Default::default();
    }
    let Ok(list) = ctx.tmdb.get(&format!("/tv/{show_id}/episode_groups"), &[]).await else { return Default::default() };
    let mut best: Option<(u32, String, std::collections::BTreeMap<u32, Value>)> = None;
    for g in list["results"].as_array().cloned().unwrap_or_default() {
        let Some(gid) = g["id"].as_str() else { continue };
        let Ok(det) = ctx.tmdb.get(&format!("/tv/episode_group/{gid}"), &[("language", ctx.settings.language.clone())]).await else { continue };
        if let Some(found) = crate::episodes::group_seasons(&det, &files) {
            if best.as_ref().map(|b| found.0 < b.0).unwrap_or(true) {
                best = Some(found);
            }
        }
    }
    match best {
        Some((_, name, m)) => {
            ctx.log("info", tr!("{show_title} : numérotation des fichiers différente de TMDB, ordre « {name} » utilisé", "{show_title}: file numbering differs from TMDB, using the \"{name}\" order"));
            m
        }
        None => Default::default(),
    }
}

async fn episode_task(ctx: &Ctx, ep: &mut Episode, sj: &Value, fb: Option<&Value>, show: &str, show_id: u64, media: Option<&crate::media::MediaInfo>) -> usize {
    match gen_episode(ctx, ep, sj, fb, show, show_id, media).await {
        Ok(_) => 1,
        Err(e) => {
            ctx.log("warn", tr!("{show} S{:02}E{:02} : {e}", "{show} S{:02}E{:02}: {e}", ep.season, ep.episode));
            0
        }
    }
}

/// Seules les pistes audio du 1er épisode valent pour les autres (pas ses sous-titres intégrés).
fn audio_only(m: &crate::media::MediaInfo) -> crate::media::MediaInfo {
    crate::media::MediaInfo { audio: m.audio.clone(), ..Default::default() }
}

fn find_ep<'a>(season: &'a Value, n: u32) -> Option<&'a Value> {
    season["episodes"].as_array()?.iter().find(|e| e["episode_number"].as_u64() == Some(n as u64))
}

async fn gen_episode(ctx: &Ctx, ep: &mut Episode, sj: &Value, fb: Option<&Value>, show: &str, show_id: u64, media: Option<&crate::media::MediaInfo>) -> Result<()> {
    let video = PathBuf::from(&ep.path);
    let dir = video.parent().ok_or_else(|| anyhow!("{}", tr!("chemin invalide", "invalid path")))?.to_path_buf();
    let stem = stem_of(&video);
    let last = ep.episode_end.unwrap_or(ep.episode);
    let infos: Vec<Value> = (ep.episode..=last)
        .filter_map(|n| {
            let mut e = find_ep(sj, n)?.clone();
            if s(&e, "overview").is_none() {
                if let Some(o) = fb.and_then(|f| find_ep(f, n)).and_then(|f| s(f, "overview")) {
                    e["overview"] = Value::String(o);
                }
            }
            Some(e)
        })
        .collect();
    if let Some(first) = infos.first() {
        let names: Vec<String> = infos.iter().filter_map(|e| s(e, "name")).collect();
        ep.title = Some(names.join(" / ")).filter(|t| !t.is_empty());
        ep.overview = s(first, "overview");
        ep.still_path = s(first, "still_path");
    } else {
        ctx.log("warn", tr!("{show} S{:02}E{:02} introuvable sur TMDB", "{show} S{:02}E{:02} not found on TMDB", ep.season, ep.episode));
    }
    // ordre TMDB alternatif : les fiches écrites avant avec la mauvaise numérotation sont remplacées
    let fix = sj["remapped"].as_bool().unwrap_or(false) && !infos.is_empty();
    if fix {
        if ctx.opts.nfo {
            let _ = tokio::fs::remove_file(dir.join(format!("{stem}.nfo"))).await;
        }
        if ctx.opts.thumbs && ep.still_path.is_some() {
            let _ = tokio::fs::remove_file(dir.join(format!("{stem}-thumb.jpg"))).await;
        }
    }
    if ctx.opts.nfo {
        // introuvable sur TMDB : NFO minimal (saison, épisode) pour que le lecteur le range au bon endroit
        let infos: Vec<Value> = if infos.is_empty() {
            (ep.episode..=last).map(|n| serde_json::json!({ "name": tr!("Épisode {}", "Episode {}", n), "season_number": ep.season, "episode_number": n })).collect()
        } else {
            infos
        };
        let refs: Vec<&Value> = infos.iter().collect();
        ctx.write_text(&dir.join(format!("{stem}.nfo")), &nfo::multi_episode(&refs, show)).await?;
    }
    if ctx.opts.thumbs {
        let dest = dir.join(format!("{stem}-thumb.jpg"));
        if !ctx.download(ep.still_path.clone(), &dest).await? && !ctx.capture(&video, &dest).await? && !dest.exists() {
            ctx.mark(&ep.path, "thumb");
        }
    }
    if ctx.opts.subtitles {
        // déjà cherché récemment sans résultat : pas de nouvel essai avant 14 jours
        let now = crate::scanner::now_secs();
        if ep.subs_not_found_at == 0 || now.saturating_sub(ep.subs_not_found_at) >= 14 * 24 * 3600 {
            if let Err(e) = ctx.subtitles(&video, Target::Episode { show_tmdb_id: show_id, season: ep.season, episode: ep.episode }, media.map(audio_only).as_ref()).await {
                ctx.sub_error(&video, e);
            }
            if ctx.subs_not_found.locked().contains(&ep.path) {
                ep.subs_not_found_at = now;
            }
        }
        if ep.subs_not_found_at > 0 && now.saturating_sub(ep.subs_not_found_at) < 14 * 24 * 3600 {
            ctx.mark(&ep.path, "subtitles");
        }
    }
    Ok(())
}

#[cfg(test)]
mod stale_tests {
    use super::*;
    #[test]
    fn reads_tmdb_id_from_nfo() {
        let dir = std::env::temp_dir().join("mm-stale-test");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("tvshow.nfo");
        std::fs::write(&p, "<tvshow>\n  <title>The Walking Dead</title>\n  <uniqueid type=\"tmdb\" default=\"true\">1402</uniqueid>\n</tvshow>").unwrap();
        assert_eq!(nfo_tmdb_id(&p), Some(1402));
        assert!(stale(&p, 211684));
        assert!(!stale(&p, 1402));
        assert!(!stale(&dir.join("absent.nfo"), 1402));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
