#[macro_use]
mod i18n;
mod custom;
mod diag;
mod duplicates;
#[cfg(test)] mod e2e_tests;
mod extra;
mod episodes;
mod generate;
mod genre;
mod inbox;
mod history;
mod media;
mod missing;
mod move_to;
mod models;
mod nfo;
mod notify;
mod usage;
mod util;
mod paths;
mod orphans;
mod parse;
mod rename;
mod sagas;
mod scanner;
mod state;
mod subtitles;
mod tmdb;
mod trash;
mod update;
mod watch;

use futures::StreamExt;
use models::*;
use rename::Plan;
use serde::Serialize;
use state::{AppState, Data};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager, State};
use tmdb::{s, year_of, Tmdb};
use util::LockExt;

type Res<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn progress(app: &AppHandle, task: &str, current: usize, total: usize, label: impl Into<String>, done: bool) {
    let _ = app.emit("progress", Progress { task: task.into(), current, total, label: label.into(), done });
}

/// Avancement visible pendant le téléchargement d'un outil (bandes-annonces, ffmpeg).
fn tool_progress(app: &AppHandle, name: String) -> impl Fn(u64, Option<u64>) + Send + Sync {
    let app = app.clone();
    move |got, total| {
        let label = match total {
            Some(t) if t > 0 => tr!("{name} : {got} / {t} Mo (une seule fois)", "{name}: {got} / {t} MB (one time only)"),
            _ => tr!("{name} : {got} Mo (une seule fois)", "{name}: {got} MB (one time only)"),
        };
        progress(&app, "tools", got as usize, total.unwrap_or(0) as usize, label, false);
    }
}

fn log(app: &AppHandle, level: &str, message: impl Into<String>) {
    let message = message.into();
    diag::write(level, &message);
    let _ = app.emit("log", LogEntry { level: level.into(), message });
}

/// Image locale d'un épisode (`<vidéo>-thumb.jpg`), pour l'afficher quand l'appli n'a pas l'image TMDB.
#[tauri::command]
async fn episode_thumb(path: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        use base64::Engine;
        let v = PathBuf::from(&path);
        let (dir, stem) = (v.parent()?, v.file_stem()?.to_string_lossy().to_string());
        for (ext, mime) in [("jpg", "jpeg"), ("png", "png")] {
            if let Ok(b) = std::fs::read(dir.join(format!("{stem}-thumb.{ext}"))) {
                return Some(format!("data:image/{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(b)));
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
}

/// Bande-annonce d'un film ou d'une série : fichier à côté du film, et/ou vidéo YouTube officielle (TMDB).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct TrailerInfo {
    local: Option<String>,
    youtube: Option<String>,
}

/// Clé YouTube de la bande-annonce : celle mémorisée, sinon demandée à TMDB.
async fn trailer_key(state: &AppState, item: &MediaItem) -> Option<String> {
    if let Some(k) = &item.trailer_key {
        return Some(k.clone());
    }
    let id = item.tmdb_id?;
    let st = state.settings();
    let tmdb = Tmdb::new(tmdb::http_client(), &st.tmdb_token).ok()?;
    let d = tmdb.details(item.tmdb_kind.unwrap_or(item.kind), id, &st.language).await.ok()?;
    let short = st.language.split('-').next().unwrap_or("fr").to_string();
    let key = extra::best_trailer(&d, &short)?;
    // seulement la clé, sur l'élément actuel : une copie ancienne écraserait une tâche en cours
    state.update_item(&item.id, |it| it.trailer_key = Some(key.clone()));
    Some(key)
}

#[tauri::command]
async fn trailer_info(state: State<'_, AppState>, id: String) -> Res<TrailerInfo> {
    let item = state.get_items(&[id]).into_iter().next().ok_or_else(|| tr!("Élément introuvable", "Item not found"))?;
    let local = extra::item_trailer(&item).map(|p| p.to_string_lossy().to_string());
    let youtube = trailer_key(&state, &item).await.map(|k| format!("https://www.youtube.com/watch?v={k}"));
    Ok(TrailerInfo { local, youtube })
}

/// Lecteur de l'appli : autorise la page à lire CE fichier bande-annonce (et rien d'autre du disque),
/// puis renvoie son chemin. `None` : pas de bande-annonce téléchargée pour cet élément.
#[tauri::command(async)]
fn allow_trailer(app: AppHandle, state: State<'_, AppState>, id: String) -> Res<Option<String>> {
    let item = state.get_items(&[id]).into_iter().next().ok_or_else(|| tr!("Élément introuvable", "Item not found"))?;
    let Some(path) = extra::item_trailer(&item) else { return Ok(None) };
    app.asset_protocol_scope().allow_file(&path).map_err(err)?;
    Ok(Some(path.to_string_lossy().to_string()))
}

/// Ouvre la bande-annonce d'un élément avec le lecteur vidéo de Windows. Le chemin est retrouvé ici
/// (comme allow_trailer) : la page ne peut pas faire ouvrir n'importe quel fichier du disque.
#[tauri::command]
fn play_file(state: State<'_, AppState>, id: String) -> Res<()> {
    let item = state.get_items(&[id]).into_iter().next().ok_or_else(|| tr!("Élément introuvable", "Item not found"))?;
    let path = extra::item_trailer(&item).ok_or_else(|| tr!("Aucune bande-annonce téléchargée pour cet élément.", "No downloaded trailer for this item."))?;
    tauri_plugin_opener::open_path(&path, None::<&str>).map_err(err)
}

/// Télécharge tout de suite la bande-annonce d'un film (à côté du film).
#[tauri::command]
async fn download_trailer(app: AppHandle, state: State<'_, AppState>, id: String) -> Res<String> {
    let item = state.get_items(&[id]).into_iter().next().ok_or_else(|| tr!("Élément introuvable", "Item not found"))?;
    let (dir, stem) = extra::trailer_target(&item).ok_or_else(|| tr!("Range d'abord la série dans son propre dossier.", "Put the TV show in its own folder first."))?;
    let key = trailer_key(&state, &item).await.ok_or_else(|| tr!("Aucune bande-annonce trouvée sur TheMovieDB pour ce titre.", "No trailer found on TheMovieDB for this title."))?;
    let http = tmdb::http_client();
    if !extra::ytdlp_available().await {
        log(&app, "info", tr!("Préparation de l'outil des bandes-annonces (une seule fois)…", "Getting the trailer tool ready (one time only)…"));
    }
    let on = tool_progress(&app, tr!("Préparation de l'outil des bandes-annonces", "Getting the trailer tool ready"));
    let tool = extra::ensure_ytdlp(&http, &on).await;
    progress(&app, "tools", 0, 0, "", true);
    let tool = tool.map_err(err)?;
    let title = item.title.clone().unwrap_or_else(|| item.guess_title.clone());
    log(&app, "info", tr!("« {title} » : téléchargement de la bande-annonce…", "\"{title}\": downloading the trailer…"));
    let path = extra::download_trailer(&tool, &key, &dir, &stem, ffmpeg_available()).await.map_err(err)?;
    log(&app, "success", tr!("« {title} » : bande-annonce téléchargée", "\"{title}\": trailer downloaded"));
    Ok(path.to_string_lossy().to_string())
}

/// yt-dlp est-il installé (téléchargement des bandes-annonces) ?
#[tauri::command]
async fn ytdlp_available() -> bool {
    extra::ytdlp_available().await
}

/// Chemin du journal technique (pour l'ouvrir depuis les Réglages).
#[tauri::command]
fn diag_path() -> Option<String> {
    diag::path().map(|p| p.to_string_lossy().into())
}

/// Fin du journal technique sans rien de privé (chemins, adresses, clés) : jointe à un signalement.
fn anonymize_log(text: &str, max_chars: usize) -> String {
    let rules = [
        // clés et jetons dans une adresse ou un message (api_key=…, token=…, Bearer …)
        (r#"(?i)(api_key|client_key|token|apikey|x-plex-token|password|pass)([=:]\s*)[^\s&"']+"#, "$1$2***"),
        (r"(?i)bearer\s+[A-Za-z0-9._-]+", "Bearer ***"),
        // titres et noms cités dans les messages (« Heat », "Heat")
        (r"«[^»\r\n]*»", "« … »"),
        (r#""[^"\r\n]*""#, "\"…\""),
        // serveur d'une adresse (http://nas.local:8096/… → http://<hôte>/…), le protocole reste
        (r#"(?i)\b([a-z][a-z0-9+.-]*://)[^/\s:"'«»]+(:\d+)?"#, "${1}<hôte>"),
        // chemins Windows et réseau (noms de dossiers, de films, d'utilisateur)
        // (noms avec espaces : jusqu'à la dernière extension de la ligne, sinon jusqu'au bout de la ligne)
        (r#"\\\\[^"'«»|<>\r\n]*\.[A-Za-z0-9]{2,4}\b"#, "<réseau>"),
        (r#"\\\\[^"'«»|<>\r\n]*"#, "<réseau>"),
        (r#"(?i)\b[a-z]:\\[^"'«»|<>\r\n]*\.[a-z0-9]{2,4}\b"#, "<chemin>"),
        (r#"(?i)\b[a-z]:\\[^"'«»|<>\r\n]*"#, "<chemin>"),
        // même chose écrit avec « / » (C:/Users/…)
        (r#"(?i)\b[a-z]:/[^"'«»|<>\r\n]*\.[a-z0-9]{2,4}\b"#, "<chemin>"),
        (r#"(?i)\b[a-z]:/[^"'«»|<>\r\n]*"#, "<chemin>"),
        // adresses IP et e-mails
        (r"\b\d{1,3}(\.\d{1,3}){3}(:\d+)?\b", "<ip>"),
        (r"[\w.+-]+@[\w-]+\.[\w.]+", "<e-mail>"),
    ];
    let mut s = text.to_string();
    for (re, by) in rules {
        if let Ok(r) = regex::Regex::new(re) {
            s = r.replace_all(&s, by).into_owned();
        }
    }
    // les dernières lignes seulement (le lien du signalement a une longueur limitée)
    let mut out: Vec<&str> = vec![];
    let mut n = 0;
    for l in s.lines().rev() {
        n += l.chars().count() + 1;
        if n > max_chars {
            break;
        }
        out.push(l);
    }
    out.reverse();
    out.join("\n")
}

/// Infos d'un signalement : version, Windows, fin du journal anonymisée.
#[tauri::command]
async fn report_info(app: AppHandle) -> serde_json::Value {
    let version = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let log = diag::path().and_then(|p| std::fs::read(p).ok()).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        serde_json::json!({ "version": version, "os": windows_version(), "log": anonymize_log(&log, 2500) })
    })
    .await
    .unwrap_or_default()
}

/// « Microsoft Windows [version 10.0.26100.1] », sans fenêtre noire qui clignote.
fn windows_version() -> String {
    use util::NoWindow;
    let mut cmd = std::process::Command::new("cmd");
    cmd.args(["/C", "ver"]).no_window();
    cmd.output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// Les signalements arrivent dans la boîte de réception de l'admin du site MediaManager
/// (même format que le formulaire « Un bug ? Une idée ? » du site).
const CONTACT_API: &str = "https://mediamanager.webxdev.cloud/avis";

/// « Signaler un problème » depuis l'appli : envoyé seulement quand l'utilisateur clique sur Envoyer,
/// avec exactement ce qu'il a vu dans la fenêtre (le journal est déjà anonymisé et peut être retiré).
#[tauri::command]
async fn send_report(app: AppHandle, kind: String, title: String, message: String, email: String, log: Option<String>, elapsed: f64) -> Res<()> {
    let version = app.package_info().version.to_string();
    let (title, message, email) = (title.trim().to_string(), message.trim().to_string(), email.trim().to_string());
    if title.is_empty() && message.is_empty() {
        return Err(tr!("Écris au moins une phrase avant d'envoyer.", "Write at least one sentence before sending."));
    }
    let mut body = message;
    if let Some(log) = log.filter(|l| !l.trim().is_empty()) {
        body.push_str(&format!("\n\n— Envoyé depuis l'appli —\n{}\n\n{}", windows_version(), log));
    } else {
        body.push_str(&format!("\n\n— Envoyé depuis l'appli —\n{}", windows_version()));
    }
    let payload = serde_json::json!({
        "site": "MediaManager", "app": "MediaManager", "version": version,
        "type": if kind == "idee" { "Idée" } else { "Bug" },
        "title": title, "message": body, "email": email, "website": "", "elapsed": elapsed,
    });
    let client = reqwest::Client::builder()
        .user_agent(format!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) MediaManager/{version}"))
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let res = client.post(CONTACT_API).json(&payload).send().await.map_err(|_| tr!("Pas de connexion au service d'envoi.", "Can't reach the sending service."))?;
    let status = res.status();
    let ok = res.json::<serde_json::Value>().await.ok().and_then(|j| j.get("ok").and_then(|v| v.as_bool())).unwrap_or(false);
    if status.is_success() && ok {
        diag::write("info", "signalement envoyé depuis l'appli");
        Ok(())
    } else if status.as_u16() == 429 {
        Err(tr!("Trop de messages d'un coup : réessaie dans quelques minutes.", "Too many messages at once: try again in a few minutes."))
    } else {
        diag::write("warn", &format!("signalement refusé par le service d'envoi (HTTP {})", status.as_u16()));
        Err(tr!("Le service d'envoi ne répond pas pour le moment.", "The sending service isn't answering right now."))
    }
}

#[cfg(test)]
mod report_tests {
    #[test]
    fn the_shared_log_hides_paths_addresses_and_keys() {
        let l = "info scan Z:\\films\\Mon Film (2020)\\Mon Film (2020).mkv ok\nerror http://192.168.1.50:8096/Library/Refresh?api_key=abcd1234 refused\nwarn \\\\NAS\\jellyfin\\films introuvable\nmail moi@exemple.fr\nping 10.0.0.7 perdu";
        let a = super::anonymize_log(l, 10_000);
        assert!(!a.contains("Mon Film") && !a.contains("192.168") && !a.contains("abcd1234") && !a.contains("NAS") && !a.contains("moi@") && !a.contains("10.0.0.7"), "{a}");
        assert!(a.contains("<chemin>") && a.contains("<ip>") && a.contains("***") && a.contains("<réseau>") && a.contains("http://<hôte>/Library"), "{a}");
        // nom d'hôte, titres cités, chemins avec « / »
        let l = "warn https://jellyfin.maison.lan:8920/Items refusé\nsuccess « Le Secret de Marie » : NFO écrit\nsuccess \"Mon Film\": done\nerror C:/Users/alice/Videos/film perso.mkv absent\ninfo file:///D:/Films/x.mkv";
        let a = super::anonymize_log(l, 10_000);
        assert!(!a.contains("maison") && !a.contains("Secret") && !a.contains("Mon Film") && !a.contains("alice") && !a.contains("Films/x"), "{a}");
        assert!(a.contains("https://<hôte>/Items") && a.contains("« … »") && a.contains("\"…\"") && a.contains("<chemin>"), "{a}");
    }
}

fn emit_items(app: &AppHandle) {
    let items = app.state::<AppState>().data.locked().items.clone();
    let _ = app.emit("items", items);
}

// ───────────────────────── Réglages & bibliothèques ─────────────────────────

#[tauri::command]
fn get_state(state: State<'_, AppState>) -> Data {
    state.snapshot()
}

#[tauri::command]
fn save_settings(state: State<'_, AppState>, settings: Settings) -> Res<()> {
    i18n::set(&settings.ui_language);
    scanner::set_sub_langs(&settings.subtitle_languages);
    scanner::set_sub_langs_options(settings.subs_skip_if_audio);
    {
        // l'option « film déjà en français » s'applique tout de suite aux statuts
        let mut d = state.data.locked();
        d.settings = settings;
        for it in d.items.iter_mut() {
            scanner::apply_embedded_subs(it);
        }
    }
    state.save();
    Ok(())
}

/// (Re)lance la surveillance des dossiers (en arrière-plan : le NAS peut être lent à répondre).
fn rewatch(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        // une relance à la fois, avec la liste des bibliothèques lue au moment de la relance :
        // une relance plus ancienne ne remet jamais une liste dépassée
        static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let paths: Vec<String> = app.state::<AppState>().libraries().into_iter().map(|l| l.path).collect();
        watch::restart(&app, &app.state::<watch::Watchers>(), paths);
    });
}

/// Sauvegarde des réglages (clés, lecteurs, choix) et des bibliothèques dans un fichier : nouveau PC,
/// réinstallation. Les clés API y sont (voulu) ; les mots de passe (OpenSubtitles, Kodi) et le jeton
/// GitHub n'y sont jamais.
#[tauri::command]
fn export_settings(app: AppHandle, state: State<'_, AppState>, path: String) -> Res<()> {
    let (settings, libraries) = {
        let d = state.data.locked();
        (d.settings.for_export(), d.libraries.clone())
    };
    let v = serde_json::json!({
        "app": "MediaManager",
        "kind": "reglages",
        "version": app.package_info().version.to_string(),
        "settings": settings,
        "libraries": libraries,
    });
    std::fs::write(&path, serde_json::to_vec_pretty(&v).map_err(err)?).map_err(err)?;
    log(&app, "success", tr!("Réglages sauvegardés dans {path}", "Settings saved to {path}"));
    Ok(())
}

/// Restaure une sauvegarde : réglages remplacés, bibliothèques ajoutées si leur dossier existe sur ce PC.
/// Renvoie (bibliothèques ajoutées, bibliothèques introuvables).
#[tauri::command]
async fn import_settings(app: AppHandle, state: State<'_, AppState>, path: String) -> Res<(usize, Vec<String>)> {
    let raw = std::fs::read(&path).map_err(err)?;
    let v: serde_json::Value = serde_json::from_slice(&raw).map_err(|_| tr!("Ce fichier n'est pas une sauvegarde de MediaManager.", "This file is not a MediaManager backup."))?;
    if v["app"] != "MediaManager" || v["kind"] != "reglages" {
        return Err(tr!("Ce fichier n'est pas une sauvegarde de MediaManager.", "This file is not a MediaManager backup."));
    }
    let mut settings: Settings = serde_json::from_value(v["settings"].clone()).map_err(err)?;
    // la langue de l'interface reste celle de ce PC, et les mots de passe absents de la sauvegarde aussi
    let current = state.settings();
    settings.ui_language = current.ui_language.clone();
    settings.keep_secrets_from(&current);
    let libs: Vec<Library> = serde_json::from_value(v["libraries"].clone()).unwrap_or_default();
    let checks = tauri::async_runtime::spawn_blocking(move || libs.into_iter().map(|l| { let ok = Path::new(&l.path).is_dir(); (l, ok) }).collect::<Vec<_>>())
        .await
        .map_err(err)?;
    let (mut added, mut missing) = (0, vec![]);
    {
        let mut d = state.data.locked();
        d.settings = settings.clone();
        for (l, ok) in checks {
            if !ok {
                missing.push(l.path);
            } else if !d.libraries.iter().any(|x| paths::same(Path::new(&x.path), Path::new(&l.path))) {
                d.libraries.push(l);
                added += 1;
            }
        }
    }
    i18n::set(&settings.ui_language);
    scanner::set_sub_langs(&settings.subtitle_languages);
    scanner::set_sub_langs_options(settings.subs_skip_if_audio);
    state.save();
    rewatch(&app);
    log(&app, "success", tr!("Réglages restaurés ({added} bibliothèque(s) ajoutée(s))", "Settings restored ({added} library(ies) added)"));
    Ok((added, missing))
}

#[tauri::command]
async fn add_library(app: AppHandle, state: State<'_, AppState>, path: String, kind: Kind) -> Res<Vec<Library>> {
    // NAS éteint : la vérification peut être longue, plus sur le fil de l'interface
    let p = path.clone();
    let existing: Vec<String> = state.libraries().into_iter().map(|l| l.path).collect();
    // même dossier par un autre chemin (« Z:\Films » et « \\NAS\video\Films ») : ses fichiers
    // passeraient pour des doublons, et « supprimer les doublons » effacerait la seule copie
    let (is_dir, twin) = tauri::async_runtime::spawn_blocking(move || {
        let is_dir = Path::new(&p).is_dir();
        let twin = existing.into_iter().find(|e| !paths::same(Path::new(e), Path::new(&p)) && paths::same_file(Path::new(e), Path::new(&p)));
        (is_dir, twin)
    })
    .await
    .unwrap_or((false, None));
    if !is_dir {
        return Err(tr!("Ce dossier n'existe pas.", "This folder does not exist."));
    }
    if let Some(t) = twin {
        return Err(tr!("Ce dossier est déjà dans tes bibliothèques, sous un autre chemin : {t}", "This folder is already in your libraries, under another path: {t}"));
    }
    let libs = {
        let mut d = state.data.locked();
        // même dossier écrit autrement (majuscules accentuées, « \ » final)
        if d.libraries.iter().any(|l| paths::same(Path::new(&l.path), Path::new(&path))) {
            return Err(tr!("Ce dossier est déjà dans tes bibliothèques.", "This folder is already in your libraries."));
        }
        let id = scanner::id_for(&PathBuf::from(format!("{path}|{kind:?}")));
        d.libraries.push(Library { id, path, kind, inbox: None });
        d.libraries.clone()
    };
    state.save();
    rewatch(&app);
    Ok(libs)
}

#[tauri::command]
async fn remove_library(app: AppHandle, state: State<'_, AppState>, id: String) -> Res<Vec<Library>> {
    // attend la fin d'un scan en cours (sinon il remettrait les éléments de cette bibliothèque)
    let _busy = state.wait_busy(tr!("retrait d'une bibliothèque", "removing a library"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    let libs = {
        let mut d = state.data.locked();
        d.libraries.retain(|l| l.id != id);
        d.items.retain(|i| i.library_id != id);
        d.libraries.clone()
    };
    state.save();
    emit_items(&app);
    rewatch(&app);
    Ok(libs)
}

// ───────────────────────── Scan & identification ─────────────────────────

/// Bandes-annonces restées à la racine d'une bibliothèque de films avec l'ancien nom de leur film
/// (rangé ailleurs par une ancienne version) : remises à côté du film. Jamais d'écrasement.
fn reattach_lost_trailers(app: &AppHandle, root: &Path, items: &mut [MediaItem]) {
    let Ok(rd) = std::fs::read_dir(root) else { return };
    let files: Vec<String> = rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())).map(|e| e.file_name().to_string_lossy().to_string()).collect();
    if !files.iter().any(|f| f.to_lowercase().contains("-trailer.")) {
        return;
    }
    let plan = {
        let movies: Vec<&MediaItem> = items.iter().collect();
        orphans::lost_trailers(&files, &movies)
    };
    for (file, to) in plan {
        if to.exists() || !to.parent().is_some_and(|d| d.is_dir()) {
            continue;
        }
        if std::fs::rename(root.join(&file), &to).is_err() {
            continue;
        }
        let video_stem = scanner::stem_of(&to).trim_end_matches("-trailer").to_string();
        if let Some(it) = items.iter_mut().find(|i| Path::new(&i.path).parent() == to.parent() && scanner::stem_of(Path::new(&i.path)) == video_stem) {
            it.status.trailer = true;
            let title = it.title.clone().unwrap_or_else(|| it.guess_title.clone());
            log(app, "success", tr!("Bande-annonce rattachée à « {title} »", "Trailer reattached to “{title}”"));
        }
    }
}

#[tauri::command]
async fn scan(app: AppHandle, state: State<'_, AppState>, full: Option<bool>) -> Res<usize> {
    let _busy = state.wait_busy(tr!("scan", "scan"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    let a = app.clone();
    let full = full.unwrap_or(true);
    let count = tauri::async_runtime::spawn_blocking(move || {
        let st = a.state::<AppState>();
        // mémoire des dossiers : seuls les dossiers modifiés depuis le dernier scan sont relus
        let memo_file = st.dir.join("cache-dirs.json");
        let old: Option<scanner::DirMemo> = if full {
            None
        } else {
            std::fs::read_to_string(&memo_file).ok().and_then(|s| serde_json::from_str(&s).ok())
        };
        let new = std::sync::Mutex::new(scanner::DirMemo::new());
        let started = std::time::Instant::now();
        let snap = st.snapshot();
        let previous: HashMap<String, MediaItem> = snap.items.into_iter().map(|i| (i.path.to_lowercase(), i)).collect();
        let total = snap.libraries.len();
        let mut all = vec![];
        for (i, lib) in snap.libraries.iter().enumerate() {
            progress(&a, "scan", i, total, tr!("Analyse de {}", "Scanning {}", lib.path), false);
            if !Path::new(&lib.path).is_dir() {
                log(&a, "error", tr!("Dossier inaccessible : {}", "Folder unreachable: {}", lib.path));
                // on garde les éléments connus si le disque est débranché
                all.extend(previous.values().filter(|p| p.library_id == lib.id).cloned());
                continue;
            }
            match scanner::scan_library_with(lib, &previous, old.as_ref(), &new) {
                Some(mut items) => {
                    if lib.kind == Kind::Movie {
                        reattach_lost_trailers(&a, Path::new(&lib.path), &mut items);
                    }
                    all.extend(items)
                }
                None => {
                    // un dossier n'a pas pu être lu (coupure réseau…) : on ne touche à rien pour cette bibliothèque
                    log(&a, "error", tr!("Lecture interrompue dans {} : bibliothèque conservée telle quelle, relance un scan.", "Reading interrupted in {}: library kept as is, run a scan again.", lib.path));
                    all.extend(previous.values().filter(|p| p.library_id == lib.id).cloned());
                    // sa mémoire de dossiers n'est pas fiable : elle sera reconstruite au prochain scan
                    new.locked().retain(|k, _| !k.starts_with(&lib.path.to_lowercase()));
                }
            }
        }
        if let Ok(json) = serde_json::to_string(&new.into_inner().unwrap_or_default()) {
            let _ = std::fs::write(&memo_file, json);
        }
        log(
            &a,
            "info",
            if full {
                tr!("Scan complet en {:.1} s", "Full scan in {:.1} s", started.elapsed().as_secs_f32())
            } else {
                tr!("Scan rapide en {:.1} s", "Quick scan in {:.1} s", started.elapsed().as_secs_f32())
            },
        );
        all.sort_by(|a, b| {
            let ta = a.title.clone().unwrap_or_else(|| a.guess_title.clone()).to_lowercase();
            let tb = b.title.clone().unwrap_or_else(|| b.guess_title.clone()).to_lowercase();
            ta.cmp(&tb)
        });
        let n = all.len();
        st.data.locked().items = all;
        st.save();
        progress(&a, "scan", total, total, tr!("{n} élément(s) trouvés", "{n} item(s) found"), true);
        n
    })
    .await
    .map_err(err)?;
    emit_items(&app);
    // identification automatique de ce qui est nouveau
    // seulement les éléments jamais essayés ou en erreur passagère (pas les « Aucun résultat » définitifs)
    let unmatched: Vec<String> = state
        .data
        .locked()
        .items
        .iter()
        .filter(|i| i.tmdb_id.is_none() && i.last_error.as_deref() != Some(NO_RESULT))
        .map(|i| i.id.clone())
        .collect();
    if !unmatched.is_empty() {
        match_inner(&app, &state, unmatched).await?;
    }
    // le NAS a pu redémarrer depuis le dernier scan : la surveillance des dossiers est relancée
    rewatch(&app);
    Ok(count)
}

const NO_RESULT: &str = "Aucun résultat sur TMDB";

/// Le film/la série change : on oublie ce qui dépendait de l'ancienne identification.
fn reset_identity(item: &mut MediaItem) {
    item.tmdb_kind = None;
    item.collection_id = None;
    item.collection_name = None;
    item.collection_poster = None;
    item.collection_checked = false;
    item.genres.clear();
    item.tagline = None;
    item.runtime = None;
    // autre film / série : les modifications et images choisies ne valent plus
    item.edits = None;
    item.art.clear();
    for e in item.episodes.iter_mut() {
        e.title = None;
        e.overview = None;
        e.still_path = None;
    }
}

async fn match_inner(app: &AppHandle, state: &AppState, ids: Vec<String>) -> Res<()> {
    let settings = state.settings();
    let tmdb = Tmdb::new(tmdb::http_client(), &settings.tmdb_token).map_err(err)?;
    let items = state.get_items(&ids);
    let total = items.len();
    let mut done = 0;
    let mut stream = futures::stream::iter(items)
        .map(|mut item| {
            let tmdb = tmdb.clone();
            let lang = settings.language.clone();
            async move {
                // un fichier de Films sans aucun film correspondant peut être une série (téléfilm, épisode…)
                let mut found = tmdb.best_match(item.kind, &item.guess_title, item.guess_year, &lang).await;
                let mut kind_found = item.kind;
                if item.kind == Kind::Movie && matches!(found, Ok(None)) {
                    if let Ok(Some(r)) = tmdb.best_match(Kind::Tv, &item.guess_title, item.guess_year, &lang).await {
                        found = Ok(Some(r));
                        kind_found = Kind::Tv;
                    }
                }
                match found {
                    Ok(Some((r, conf))) => {
                        let new_kind = (kind_found != item.kind).then_some(kind_found);
                        if item.tmdb_id != Some(r.id) || item.tmdb_kind != new_kind {
                            reset_identity(&mut item);
                        }
                        item.tmdb_kind = new_kind;
                        item.tmdb_id = Some(r.id);
                        item.confidence = conf;
                        item.title = Some(r.title);
                        item.original_title = Some(r.original_title);
                        item.year = r.year;
                        item.overview = Some(r.overview).filter(|o| !o.is_empty());
                        item.poster_path = r.poster_path;
                        item.backdrop_path = r.backdrop_path;
                        item.rating = Some(r.rating);
                        item.last_error = None;
                    }
                    Ok(None) => item.last_error = Some(NO_RESULT.into()),
                    Err(e) => item.last_error = Some(e.to_string()),
                }
                item
            }
        })
        .buffer_unordered(settings.concurrency.clamp(1, 12));
    while let Some(item) = stream.next().await {
        done += 1;
        progress(app, "match", done, total, tr!("Identification : {}", "Identifying: {}", item.title.clone().unwrap_or(item.guess_title.clone())), done == total);
        if let Some(e) = &item.last_error {
            if e.contains("401") || e.contains("Clé TMDB") || e.contains("TMDB key") {
                state.put_item(item.clone());
                let _ = app.emit("item-updated", &item);
                // les identifications déjà faites sont enregistrées
                state.save();
                return Err(e.clone());
            }
        }
        state.put_item(item.clone());
        let _ = app.emit("item-updated", &item);
    }
    state.save();
    Ok(())
}

#[tauri::command]
async fn match_items(app: AppHandle, state: State<'_, AppState>, ids: Vec<String>) -> Res<()> {
    let _busy = state.wait_busy(tr!("identification", "identification"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    match_inner(&app, &state, ids).await
}

#[tauri::command]
async fn search_tmdb(state: State<'_, AppState>, kind: Kind, query: String, year: Option<u32>) -> Res<Vec<SearchResult>> {
    let st = state.settings();
    let tmdb = Tmdb::new(tmdb::http_client(), &st.tmdb_token).map_err(err)?;
    // identifiant direct : lien TMDB, « tv:188 », « film:603 » ou « tmdb:603 » (« 1917 », « 300 » restent des titres)
    if let Some((k, id)) = parse_tmdb_ref(query.trim(), kind) {
        let v = tmdb.basic(k, id, &st.language).await.map_err(err)?;
        let mut r = tmdb::to_result(&v);
        r.kind = k;
        return Ok(vec![r]);
    }
    tmdb.search(kind, query.trim(), year, &st.language).await.map_err(err)
}

/// « https://www.themoviedb.org/tv/188-… », « tv:188 », « serie:188 », « film:603 », « movie:603 », « tmdb:603 »
fn parse_tmdb_ref(q: &str, default: Kind) -> Option<(Kind, u64)> {
    let l = q.to_lowercase();
    if l.contains("themoviedb.org") {
        let re = regex::Regex::new(r"/(movie|tv)/(\d+)").ok()?;
        let c = re.captures(&l)?;
        let k = if &c[1] == "tv" { Kind::Tv } else { Kind::Movie };
        return Some((k, c[2].parse().ok()?));
    }
    let (prefix, id) = l.split_once(':')?;
    let id = id.trim().parse::<u64>().ok()?;
    match prefix.trim() {
        "tv" | "serie" | "série" => Some((Kind::Tv, id)),
        "film" | "movie" => Some((Kind::Movie, id)),
        "tmdb" => Some((default, id)),
        _ => None,
    }
}

#[cfg(test)]
mod delete_tests {
    use super::*;

    #[test]
    fn deletes_film_with_everything_and_never_the_library() {
        let root = std::env::temp_dir().join(format!("mm-del-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // film seul dans son dossier, avec ses fichiers et des images au nom générique
        let alone = root.join("Action").join("Heat (1995)");
        std::fs::create_dir_all(&alone).unwrap();
        for f in ["Heat (1995).mkv", "Heat (1995).nfo", "Heat (1995).fr.srt", "Heat (1995)-poster.jpg", "poster.jpg", "fanart.jpg"] {
            std::fs::write(alone.join(f), b"x").unwrap();
        }
        // deux films dans le même dossier : seul le premier part
        let shared = root.join("Comédie");
        std::fs::create_dir_all(&shared).unwrap();
        for f in ["Cars (2006).mkv", "Cars (2006).nfo", "Cars 2 (2011).mkv", "Cars 2 (2011).nfo"] {
            std::fs::write(shared.join(f), b"x").unwrap();
        }
        // série complète
        let show = root.join("Séries").join("Lupin (2021)");
        std::fs::create_dir_all(show.join("Season 01")).unwrap();
        std::fs::write(show.join("Season 01").join("Lupin - S01E01.mkv"), b"x").unwrap();
        std::fs::write(show.join("tvshow.nfo"), b"x").unwrap();

        let film = |p: PathBuf| MediaItem { kind: Kind::Movie, path: p.to_string_lossy().into(), ..Default::default() };
        delete_item_files(&film(alone.join("Heat (1995).mkv")), &root, &[]).unwrap();
        assert!(!alone.exists(), "dossier du film supprimé avec tout ce qu'il contenait");
        delete_item_files(&film(shared.join("Cars (2006).mkv")), &root, &[]).unwrap();
        assert!(!shared.join("Cars (2006).nfo").exists());
        assert!(shared.join("Cars 2 (2011).mkv").exists() && shared.join("Cars 2 (2011).nfo").exists(), "l'autre film ne bouge pas");
        let serie = MediaItem { kind: Kind::Tv, path: show.to_string_lossy().into(), ..Default::default() };
        delete_item_files(&serie, &root, &[]).unwrap();
        assert!(!show.exists());
        // la racine d'une bibliothèque n'est jamais supprimée
        let bad = MediaItem { kind: Kind::Tv, path: root.to_string_lossy().into(), ..Default::default() };
        assert!(delete_item_files(&bad, &root, &[]).is_err());
        assert!(root.exists());
        // bibliothèques imbriquées : une série dont le dossier contient une autre bibliothèque n'est jamais effacée
        let nested = root.join("Séries").join("Dessins animés");
        std::fs::create_dir_all(nested.join("Kids")).unwrap();
        std::fs::write(nested.join("Kids").join("Bluey - S01E01.mkv"), b"x").unwrap();
        let serie = MediaItem { kind: Kind::Tv, path: nested.to_string_lossy().into(), ..Default::default() };
        assert!(delete_item_files(&serie, &root, &[nested.join("Kids")]).is_err());
        assert!(nested.join("Kids").join("Bluey - S01E01.mkv").exists());
        // dossier qui regroupe plusieurs séries : seuls les épisodes connus sont effacés, jamais le dossier
        let anime = root.join("Animés");
        std::fs::create_dir_all(anime.join("One Piece").join("Season 01")).unwrap();
        std::fs::create_dir_all(anime.join("Naruto")).unwrap();
        let ep1 = anime.join("One Piece").join("Season 01").join("One Piece - S01E01.mkv");
        std::fs::write(&ep1, b"x").unwrap();
        std::fs::write(anime.join("Naruto").join("Naruto - S01E01.mkv"), b"x").unwrap();
        std::fs::write(anime.join("Naruto").join("Naruto - S01E02.mkv"), b"x").unwrap();
        let ep = Episode { path: ep1.to_string_lossy().into(), season: 1, episode: 1, ..Default::default() };
        let serie = MediaItem { kind: Kind::Tv, path: anime.to_string_lossy().into(), episodes: vec![ep], ..Default::default() };
        delete_item_files(&serie, &root, &[]).unwrap();
        assert!(!ep1.exists());
        assert!(anime.join("Naruto").join("Naruto - S01E02.mkv").exists(), "les autres séries du dossier restent");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod undo_tests {
    use super::*;

    #[test]
    fn failed_trash_restore_stays_undoable() {
        let root = std::env::temp_dir().join(format!("mm-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("corbeille")).unwrap();
        let s = |p: PathBuf| p.to_string_lossy().to_string();
        // a : remis en place ; b : déjà présent à son ancien emplacement, il reste dans la corbeille
        std::fs::write(root.join("corbeille").join("a.mkv"), b"x").unwrap();
        std::fs::write(root.join("corbeille").join("b.mkv"), b"x").unwrap();
        std::fs::write(root.join("b.mkv"), b"autre").unwrap();
        let moves = vec![
            (s(root.join("a.mkv")), s(root.join("corbeille").join("a.mkv"))),
            (s(root.join("b.mkv")), s(root.join("corbeille").join("b.mkv"))),
        ];
        let errors = trash::restore(&moves);
        assert_eq!(errors.len(), 1);
        assert_eq!(not_restored(&moves), vec![moves[1].clone()]);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod ref_tests {
    use super::*;
    #[test]
    fn tmdb_refs() {
        assert_eq!(parse_tmdb_ref("https://www.themoviedb.org/tv/188-the-animals-of-farthing-wood", Kind::Movie), Some((Kind::Tv, 188)));
        assert_eq!(parse_tmdb_ref("themoviedb.org/movie/603-the-matrix?language=fr", Kind::Tv), Some((Kind::Movie, 603)));
        assert_eq!(parse_tmdb_ref("tv:188", Kind::Movie), Some((Kind::Tv, 188)));
        assert_eq!(parse_tmdb_ref("film:603", Kind::Tv), Some((Kind::Movie, 603)));
        assert_eq!(parse_tmdb_ref("tmdb:603", Kind::Movie), Some((Kind::Movie, 603)));
        assert_eq!(parse_tmdb_ref("1917", Kind::Movie), None);
        assert_eq!(parse_tmdb_ref("Mission: Impossible", Kind::Movie), None);
    }
}

#[tauri::command]
async fn set_match(app: AppHandle, state: State<'_, AppState>, item_ids: Vec<String>, tmdb_id: u64, kind: Option<Kind>) -> Res<MediaItem> {
    // attend un scan/une génération en cours, sinon ils écraseraient cette correction en se terminant
    let _busy = state.wait_busy(tr!("identification", "identification"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    let st = state.settings();
    let tmdb = Tmdb::new(tmdb::http_client(), &st.tmdb_token).map_err(err)?;
    let items = state.get_items(&item_ids);
    let first_kind = items.first().ok_or_else(|| tr!("Élément introuvable", "Item not found"))?.kind;
    let eff = kind.unwrap_or(first_kind);
    // une seule requête TMDB, appliquée à tous les éléments choisis
    let d = tmdb.basic(eff, tmdb_id, &st.language).await.map_err(err)?;
    let mut first = None;
    for mut item in items {
        apply_match(&mut item, &d, tmdb_id, eff);
        state.put_item(item.clone());
        let _ = app.emit("item-updated", &item);
        first.get_or_insert(item);
    }
    state.save();
    first.ok_or_else(|| tr!("Élément introuvable", "Item not found"))
}

/// Applique une fiche TMDB (choisie à la main) à un élément.
fn apply_match(item: &mut MediaItem, d: &serde_json::Value, tmdb_id: u64, eff: Kind) {
    let r = tmdb::to_result(d);
    let new_kind = (eff != item.kind).then_some(eff);
    if item.tmdb_id != Some(tmdb_id) || item.tmdb_kind != new_kind {
        reset_identity(item);
    }
    item.tmdb_kind = new_kind;
    item.tmdb_id = Some(tmdb_id);
    item.confidence = 1.0;
    item.title = Some(r.title);
    item.original_title = Some(r.original_title);
    item.year = r.year;
    item.overview = Some(r.overview).filter(|o| !o.is_empty());
    item.poster_path = r.poster_path;
    item.backdrop_path = r.backdrop_path;
    item.rating = Some(r.rating);
    item.tagline = s(d, "tagline");
    item.genres = d["genres"].as_array().map(|a| a.iter().filter_map(|g| s(g, "name")).collect()).unwrap_or_default();
    if item.kind == Kind::Movie && eff == Kind::Movie {
        generate::set_collection(item, d);
    } else {
        item.collection_checked = true; // une série n'a pas de saga de films
    }
    item.last_error = None;
}

/// « Audio en français » : langue audio indiquée à la main (fichiers sans langue), ou None pour retirer.
#[tauri::command]
async fn set_audio_lang(app: AppHandle, state: State<'_, AppState>, ids: Vec<String>, lang: Option<String>) -> Res<()> {
    let _busy = state.wait_busy(tr!("langue audio", "audio language"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    for mut item in state.get_items(&ids) {
        item.audio_override = lang.clone().filter(|l| !l.is_empty());
        if let Some(root) = state.library_root(&item.library_id) {
            scanner::refresh_status(&mut item, &root);
        }
        scanner::apply_embedded_subs(&mut item);
        state.put_item(item.clone());
        let _ = app.emit("item-updated", &item);
    }
    state.save();
    Ok(())
}

/// Contexte de génération « NFO seulement, en remplaçant l'existant » (après une modification à la main).
fn nfo_ctx(app: &AppHandle, state: &AppState) -> Res<generate::Ctx> {
    let mut settings = state.settings();
    settings.overwrite = true;
    let http = tmdb::http_client();
    let tmdb = Tmdb::new(http.clone(), &settings.tmdb_token).map_err(err)?;
    let opts = GenOptions { nfo: true, images: false, thumbs: false, subtitles: false, trailers: false };
    Ok(generate::Ctx { app: Some(app.clone()), settings, tmdb, http, subs: None, opts, quota_logged: Default::default(), subs_not_found: Default::default(), unavail: Default::default(), ffmpeg: ffmpeg_available(), ytdlp: None, counts: Default::default() })
}

/// Modifie les infos d'un film ou d'une série (None = revenir aux infos TMDB), puis réécrit sa fiche NFO.
#[tauri::command]
async fn save_edits(app: AppHandle, state: State<'_, AppState>, id: String, edits: Option<models::Edits>) -> Res<MediaItem> {
    let _busy = state.wait_busy(tr!("enregistrement de la fiche", "saving details"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    let mut item = state.get_items(&[id]).into_iter().next().ok_or_else(|| tr!("Élément introuvable", "Item not found"))?;
    item.edits = edits.filter(|e| *e != models::Edits::default());
    let root = state.library_root(&item.library_id).unwrap_or_default();
    if item.tmdb_id.is_some() {
        let ctx = nfo_ctx(&app, &state)?;
        generate::generate_item(&ctx, &mut item, &root).await.map_err(err)?;
    } else if let Some(e) = &item.edits {
        // pas identifié : seules les infos de l'appli changent
        item.title = e.title.clone().or(item.title.take());
        item.year = e.year.or(item.year);
    }
    let title = item.title.clone().unwrap_or_else(|| item.guess_title.clone());
    log(&app, "success", if item.edits.is_some() { tr!("« {title} » : infos modifiées, fiche NFO réécrite", "\"{title}\": info edited, NFO file rewritten") } else { tr!("« {title} » : infos TMDB remises", "\"{title}\": TMDB info restored") });
    state.put_item(item.clone());
    state.save();
    let _ = app.emit("item-updated", &item);
    Ok(item)
}

/// Images proposées pour un film ou une série (TMDB, et Fanart.tv si une clé est indiquée).
#[tauri::command]
async fn image_choices(state: State<'_, AppState>, id: String) -> Res<Vec<custom::ImageChoice>> {
    let item = state.get_items(&[id]).into_iter().next().ok_or_else(|| tr!("Élément introuvable", "Item not found"))?;
    let settings = state.settings();
    let http = tmdb::http_client();
    let tmdb = Tmdb::new(http.clone(), &settings.tmdb_token).map_err(err)?;
    custom::choices(&tmdb, &http, &settings.fanart_key, &item, &settings.language).await.map_err(err)
}

/// Remplace une image (affiche, fond, logo, miniature) par celle choisie, et la retient pour les générations suivantes.
#[tauri::command]
async fn set_image(app: AppHandle, state: State<'_, AppState>, id: String, kind: String, value: String, preview: String) -> Res<MediaItem> {
    if !["poster", "fanart", "clearlogo", "landscape"].contains(&kind.as_str()) {
        return Err(tr!("Type d'image inconnu", "Unknown image type"));
    }
    // attend une génération/un scan en cours : en se terminant ils remettraient l'ancienne image
    let _busy = state.wait_busy(tr!("images", "images"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    let mut item = state.get_items(&[id]).into_iter().next().ok_or_else(|| tr!("Élément introuvable", "Item not found"))?;
    let root = state.library_root(&item.library_id).ok_or_else(|| tr!("Bibliothèque introuvable", "Library not found"))?;
    let bytes = tmdb::http_client().get(custom::full_url(&value)).send().await.map_err(err)?.error_for_status().map_err(err)?.bytes().await.map_err(err)?;
    if !custom::is_image(&bytes) {
        return Err(tr!("Le fichier reçu n'est pas une image : rien n'a été remplacé.", "The downloaded file is not an image: nothing was replaced."));
    }
    let targets = custom::targets(&item, &root, &kind);
    for t in &targets {
        // écriture sûre : une coupure ne laisse jamais une image à moitié écrite
        util::write_atomic_async(t, &bytes).await.map_err(|e| tr!("{} : {e}", "{}: {e}", t.display()))?;
    }
    item.art.insert(kind.clone(), value.clone());
    // l'appli affiche aussi la nouvelle image
    let shown = if value.starts_with('/') { value.clone() } else { preview };
    match kind.as_str() {
        "poster" => item.poster_path = Some(shown),
        "fanart" => item.backdrop_path = Some(shown),
        _ => {}
    }
    scanner::refresh_status(&mut item, &root);
    let label = match kind.as_str() {
        "poster" => tr!("affiche", "poster"),
        "fanart" => tr!("image de fond", "backdrop"),
        "clearlogo" => tr!("logo", "logo"),
        _ => tr!("miniature", "thumbnail"),
    };
    log(&app, "success", tr!("« {} » : nouvelle {label} ({} fichier(s))", "\"{}\": new {label} ({} file(s))", item.title.clone().unwrap_or_else(|| item.guess_title.clone()), targets.len()));
    state.put_item(item.clone());
    state.save();
    let _ = app.emit("item-updated", &item);
    Ok(item)
}

/// « C'est bon » : confirme les identifications automatiques choisies (elles quittent « À vérifier »).
#[tauri::command]
async fn confirm_match(app: AppHandle, state: State<'_, AppState>, ids: Vec<String>) -> Res<usize> {
    let _busy = state.wait_busy(tr!("identification", "identification"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    let mut n = 0;
    for mut item in state.get_items(&ids).into_iter().filter(|i| i.tmdb_id.is_some()) {
        item.confidence = 1.0;
        state.put_item(item.clone());
        let _ = app.emit("item-updated", &item);
        n += 1;
    }
    state.save();
    Ok(n)
}

#[tauri::command]
async fn unmatch(app: AppHandle, state: State<'_, AppState>, ids: Vec<String>) -> Res<()> {
    let _busy = state.wait_busy(tr!("identification", "identification"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    for mut item in state.get_items(&ids) {
        reset_identity(&mut item);
        item.tmdb_id = None;
        item.confidence = 0.0;
        item.title = None;
        item.poster_path = None;
        item.backdrop_path = None;
        state.put_item(item.clone());
        let _ = app.emit("item-updated", &item);
    }
    state.save();
    Ok(())
}

// ───────────────────────── Génération ─────────────────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GenSummary {
    ok: usize,
    failed: usize,
    /// quota de sous-titres du jour épuisé pendant (ou avant) la génération
    subtitles_quota: bool,
    /// les sous-titres étaient demandés mais OpenSubtitles est inutilisable (clé manquante, connexion…)
    subtitles_unavailable: bool,
}

async fn gen_task(ctx: &generate::Ctx, mut item: MediaItem, root: PathBuf) -> (MediaItem, anyhow::Result<Vec<String>>) {
    let res = generate::generate_item(ctx, &mut item, &root).await;
    (item, res)
}

#[tauri::command]
async fn generate(app: AppHandle, state: State<'_, AppState>, ids: Vec<String>, options: GenOptions, rewrite: Option<bool>) -> Res<GenSummary> {
    let _busy = state.wait_busy(tr!("génération (NFO, images, sous-titres)", "generation (NFO, images, subtitles)"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    let mut settings = state.settings();
    // « réécrire » : les fichiers choisis sont refaits même s'ils existent (ex : ajouter les notes IMDb aux NFO)
    if rewrite == Some(true) {
        settings.overwrite = true;
    }
    let http = tmdb::http_client();
    let tmdb = Tmdb::new(http.clone(), &settings.tmdb_token).map_err(err)?;
    let subs = if options.subtitles {
        match subtitles::OpenSubs::connect(http.clone(), &settings.os_api_key, &settings.os_username, &settings.os_password).await {
            Ok(s) => Some(s),
            Err(e) => {
                log(&app, "error", tr!("Sous-titres désactivés : {e}", "Subtitles disabled: {e}"));
                None
            }
        }
    } else {
        None
    };
    // bandes-annonces : l'appli prépare elle-même son outil (téléchargé et vérifié la première fois)
    let ytdlp = if options.trailers {
        if !extra::ytdlp_available().await {
            log(&app, "info", tr!("Préparation de l'outil des bandes-annonces (une seule fois)…", "Getting the trailer tool ready (one time only)…"));
        }
        let on = tool_progress(&app, tr!("Préparation de l'outil des bandes-annonces", "Getting the trailer tool ready"));
        let r = extra::ensure_ytdlp(&http, &on).await;
        progress(&app, "generate", 0, 0, tr!("Préparation…", "Preparing…"), false);
        match r {
            Ok(p) => Some(p),
            Err(e) => {
                log(&app, "error", tr!("Bandes-annonces désactivées : {e}", "Trailers disabled: {e}"));
                None
            }
        }
    } else {
        None
    };
    let options = GenOptions { trailers: options.trailers && ytdlp.is_some(), ..options };
    let concurrency = settings.concurrency.clamp(1, 12);
    let ctx = generate::Ctx { app: Some(app.clone()), settings, tmdb, http, subs, opts: options, quota_logged: Default::default(), subs_not_found: Default::default(), unavail: Default::default(), ffmpeg: ffmpeg_available(), ytdlp, counts: Default::default() };
    let items: Vec<MediaItem> = state.get_items(&ids);
    let (matched, skipped): (Vec<_>, Vec<_>) = items.into_iter().partition(|i| i.tmdb_id.is_some());
    for i in &skipped {
        log(&app, "warn", tr!("{} : ignoré, pas encore identifié", "{}: skipped, not identified yet", i.guess_title));
    }
    let total = matched.len();
    let (mut ok, mut failed, mut n) = (0, 0, 0);
    ctx.counts.1.store(total, std::sync::atomic::Ordering::Relaxed);
    progress(&app, "generate", 0, total, tr!("Préparation…", "Preparing…"), total == 0);
    let st_ref: &AppState = &state;
    let mut futs = Vec::new();
    for item in matched {
        let root = st_ref.library_root(&item.library_id).unwrap_or_default();
        futs.push(gen_task(&ctx, item, root));
    }
    let mut stream = futures::stream::iter(futs).buffer_unordered(concurrency);
    while let Some((mut item, res)) = stream.next().await {
        n += 1;
        ctx.counts.0.store(n, std::sync::atomic::Ordering::Relaxed);
        let name = item.title.clone().unwrap_or(item.guess_title.clone());
        match res {
            Ok(done) => {
                ok += 1;
                item.last_error = None;
                let what = if done.is_empty() { tr!("déjà à jour", "already up to date") } else { done.join(", ") };
                log(&app, "success", tr!("{name} : {what}", "{name}: {what}"));
            }
            Err(e) => {
                failed += 1;
                item.last_error = Some(e.to_string());
                log(&app, "error", tr!("{name} : {e}", "{name}: {e}"));
            }
        }
        progress(&app, "generate", n, total, tr!("Génération : {name}", "Generating: {name}"), n == total);
        st_ref.put_item(item.clone());
        let _ = app.emit("item-updated", &item);
    }
    drop(stream);
    state.save();
    use std::sync::atomic::Ordering::Relaxed;
    let subtitles_quota = ctx.subs.as_ref().map(|s| s.quota_seen.load(Relaxed)).unwrap_or(false);
    let subtitles_unavailable = ctx.opts.subtitles
        && (ctx.subs.is_none() || ctx.subs.as_ref().map(|s| s.auth_refused.load(Relaxed) && !s.quota_seen.load(Relaxed)).unwrap_or(false));
    Ok(GenSummary { ok, failed, subtitles_quota, subtitles_unavailable })
}

// ───────────────────────── Renommage ─────────────────────────

/// Récupère les titres d'épisodes manquants (utile pour {episode_title}).
async fn fill_episode_titles(state: &AppState, items: &mut [MediaItem]) {
    let st = state.settings();
    let Ok(tmdb) = Tmdb::new(tmdb::http_client(), &st.tmdb_token) else { return };
    for item in items.iter_mut().filter(|i| i.kind == Kind::Tv && i.tmdb_id.is_some()) {
        // le titre déjà écrit dans la fiche NFO de l'épisode passe avant TMDB (qui peut avoir changé depuis :
        // « Chapitre 6 » chez Netflix, « Chapitre 1 » sur TMDB) : rien n'est renommé sans raison
        let paths: Vec<(usize, PathBuf)> = item.episodes.iter().enumerate().filter(|(_, e)| e.title.is_none()).map(|(i, e)| (i, PathBuf::from(&e.path))).collect();
        let from_nfo = tauri::async_runtime::spawn_blocking(move || paths.into_iter().filter_map(|(i, p)| Some((i, rename::nfo_title(&p)?))).collect::<Vec<_>>()).await.unwrap_or_default();
        for (i, t) in from_nfo {
            item.episodes[i].title = Some(t);
        }
        let mut seasons: Vec<u32> = item.episodes.iter().filter(|e| e.title.is_none()).map(|e| e.season).collect();
        // épisodes pas forcément triés : une seule requête par saison
        seasons.sort_unstable();
        seasons.dedup();
        if seasons.is_empty() {
            continue;
        }
        if item.year.is_none() {
            if let Ok(d) = tmdb.basic(Kind::Tv, item.tmdb_id.unwrap(), &st.language).await {
                item.year = year_of(s(&d, "first_air_date"));
            }
        }
        for season in seasons {
            let Ok(sj) = tmdb.season(item.tmdb_id.unwrap(), season, &st.language).await else { continue };
            for ep in item.episodes.iter_mut().filter(|e| e.season == season && e.title.is_none()) {
                let last = ep.episode_end.unwrap_or(ep.episode);
                let names: Vec<String> = sj["episodes"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter(|e| e["episode_number"].as_u64().map(|n| n as u32 >= ep.episode && n as u32 <= last).unwrap_or(false))
                            .filter_map(|e| s(e, "name"))
                            .collect()
                    })
                    .unwrap_or_default();
                if !names.is_empty() {
                    ep.title = Some(names.join(" + "));
                }
            }
        }
        // seulement l'année et les titres trouvés, sur l'élément actuel (une copie ancienne écraserait le reste)
        let year = item.year;
        let titles: HashMap<String, String> = item.episodes.iter().filter_map(|e| Some((e.path.clone(), e.title.clone()?))).collect();
        state.update_item(&item.id, |it| {
            if it.year.is_none() {
                it.year = year;
            }
            for ep in it.episodes.iter_mut().filter(|e| e.title.is_none()) {
                if let Some(t) = titles.get(&ep.path) {
                    ep.title = Some(t.clone());
                }
            }
        });
    }
}

#[tauri::command]
async fn preview_rename(state: State<'_, AppState>, ids: Vec<String>) -> Res<Vec<Plan>> {
    let mut items = state.get_items(&ids);
    let st = state.settings();
    if st.episode_file_template.contains("{episode_title}") {
        fill_episode_titles(&state, &mut items).await;
    }
    let roots: HashMap<String, PathBuf> = state.libraries().into_iter().map(|l| (l.id, PathBuf::from(l.path))).collect();
    // lectures de dossiers sur le NAS : hors du fil asynchrone
    tauri::async_runtime::spawn_blocking(move || {
        let mut plans = vec![];
        for item in &items {
            let Some(root) = roots.get(&item.library_id) else { continue };
            let p = match item.kind {
                Kind::Movie => rename::plan_movie(item, root, &st),
                Kind::Tv => rename::plan_tv(item, root, &st),
            };
            plans.extend(p);
        }
        plans
    })
    .await
    .map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiskSpace {
    path: String,
    free: u64,
    total: u64,
}

#[cfg(windows)]
fn disk_free(path: &str) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free_to_caller: *mut u64, total: *mut u64, total_free: *mut u64) -> i32;
    }
    let wide: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().chain(std::iter::once(0)).collect();
    let (mut free, mut total, mut tfree) = (0u64, 0u64, 0u64);
    // SAFETY : chaîne terminée par 0 et pointeurs valides pendant l'appel
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, &mut tfree) };
    (ok != 0 && total > 0).then_some((free, total))
}

#[cfg(not(windows))]
fn disk_free(_path: &str) -> Option<(u64, u64)> {
    None
}

/// Place libre de chaque bibliothèque (une par disque / partage réseau).
#[tauri::command]
async fn disk_space(state: State<'_, AppState>) -> Res<Vec<DiskSpace>> {
    let paths: Vec<String> = state.libraries().into_iter().map(|l| l.path).collect();
    let r = tauri::async_runtime::spawn_blocking(move || {
        let mut seen = std::collections::HashSet::new();
        paths
            .into_iter()
            .filter_map(|p| {
                let (free, total) = disk_free(&p)?;
                // plusieurs bibliothèques sur le même partage : une seule ligne
                seen.insert((free / (1 << 30), total)).then_some(DiskSpace { path: p, free, total })
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(err)?;
    Ok(r)
}

/// Supprime du NAS un film (vidéo + NFO, images, sous-titres) ou une série entière (son dossier).
fn delete_item_files(item: &MediaItem, root: &Path, others: &[PathBuf]) -> Result<u64, String> {
    let guard = |p: &Path| -> Result<(), String> {
        // jamais la racine d'une bibliothèque ni un dossier en dehors
        if paths::same(p, root) || !p.starts_with(root) {
            return Err(tr!("refusé : {} n'est pas dans la bibliothèque", "refused: {} is not inside the library", p.display()));
        }
        // ni un dossier qui contient une autre bibliothèque (bibliothèques imbriquées)
        if trash::holds_library(p, others) {
            return Err(tr!("refusé : {} contient une autre bibliothèque", "refused: {} contains another library", p.display()));
        }
        Ok(())
    };
    match item.kind {
        Kind::Movie => {
            let video = PathBuf::from(&item.path);
            guard(&video)?;
            let alone = scanner::is_alone(&video, root);
            let dir = video.parent().map(Path::to_path_buf);
            let freed = duplicates::delete_with_sidecars(&video).map_err(|e| tr!("{} : {e}", "{}: {e}", video.display()))?;
            // film seul dans son dossier : images au nom générique, puis le dossier s'il est vide
            if let (true, Some(dir)) = (alone && !dir.as_deref().is_some_and(|d| trash::holds_library(d, others)), dir) {
                for f in trash::folder_files(&dir) {
                    if std::fs::remove_file(&f).is_ok() {
                        trash::purge_nas_copy(&f);
                    }
                }
                if !paths::same(&dir, root) {
                    let _ = std::fs::remove_dir(&dir);
                }
            }
            Ok(freed)
        }
        Kind::Tv => {
            let sd = PathBuf::from(&item.path);
            if sd.is_dir() {
                guard(&sd)?;
            }
            // dossier qui regroupe plusieurs séries (« Animés ») : jamais effacé en entier
            if sd.is_dir() && !scanner::is_show_container(&sd) {
                trash::remove_dir_and_purge(&sd).map_err(|e| tr!("{} : {e}", "{}: {e}", sd.display()))?;
                Ok(item.size)
            } else {
                // épisodes en vrac ou dossier commun à plusieurs séries : seulement leurs fichiers
                let mut freed = 0;
                for e in &item.episodes {
                    let v = PathBuf::from(&e.path);
                    guard(&v)?;
                    freed += duplicates::delete_with_sidecars(&v).map_err(|er| tr!("{} : {er}", "{}: {er}", v.display()))?;
                }
                Ok(freed)
            }
        }
    }
}

/// Supprime définitivement des films / séries choisis par l'utilisateur (avec confirmation dans l'appli).
#[tauri::command]
async fn delete_items(app: AppHandle, state: State<'_, AppState>, ids: Vec<String>, permanent: Option<bool>) -> Res<DeleteResult> {
    let _busy = state.wait_busy(tr!("suppression", "deletion"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    let _moving = state.moving_files();
    let permanent = permanent.unwrap_or(false);
    let snap = state.snapshot();
    let roots: HashMap<String, PathBuf> = snap.libraries.iter().map(|l| (l.id.clone(), PathBuf::from(&l.path))).collect();
    let todo: Vec<(MediaItem, PathBuf)> = snap.items.into_iter().filter(|i| ids.contains(&i.id)).filter_map(|i| roots.get(&i.library_id).cloned().map(|r| (i, r))).collect();
    let all_roots: Vec<PathBuf> = roots.values().cloned().collect();
    let stamp = format!("{}", scanner::now_secs());
    let (done, freed, errors, moves) = tauri::async_runtime::spawn_blocking(move || {
        let (mut done, mut freed, mut errors, mut moves) = (vec![], 0u64, vec![], vec![]);
        for (item, root) in &todo {
            // les autres bibliothèques (imbriquées dans celle-ci ou l'inverse) ne partent jamais avec un élément
            let others: Vec<PathBuf> = all_roots.iter().filter(|r| !paths::same(r, root)).cloned().collect();
            let r = if permanent {
                delete_item_files(item, root, &others)
            } else {
                // corbeille : rien n'est effacé, la place n'est libérée qu'au vidage
                trash::move_item_except(item, root, &stamp, &others).map(|m| {
                    moves.extend(m);
                    item.size
                })
            };
            match r {
                Ok(n) => {
                    freed += n;
                    done.push(item.clone());
                }
                Err(e) => errors.push(e),
            }
        }
        (done, freed, errors, moves)
    })
    .await
    .map_err(err)?;
    let done_ids: Vec<String> = done.iter().map(|i| i.id.clone()).collect();
    state.data.locked().items.retain(|i| !done_ids.contains(&i.id));
    if !permanent && !done.is_empty() {
        let label = match done.as_slice() {
            [one] => tr!("Corbeille : « {} »", "Trash: \"{}\"", one.title.clone().unwrap_or_else(|| one.guess_title.clone())),
            many => tr!("Corbeille : {} éléments", "Trash: {} items", many.len()),
        };
        history::push(&state.dir, "delete", label, moves, done.clone());
    }
    for e in &errors {
        log(&app, "error", tr!("Suppression impossible : {e}", "Could not delete: {e}"));
    }
    if permanent {
        log(&app, "success", tr!("{} élément(s) supprimé(s) définitivement, {:.1} Go libérés", "{} item(s) permanently deleted, {:.1} GB freed", done.len(), freed as f64 / 1e9));
    } else {
        log(&app, "success", tr!("{} élément(s) mis à la corbeille (annulable, vidée après {} jours)", "{} item(s) moved to the trash (can be undone, emptied after {} days)", done.len(), trash::KEEP_DAYS));
    }
    state.save();
    emit_items(&app);
    Ok(DeleteResult { deleted: done.len(), freed, errors })
}


/// Annule la dernière mise à la corbeille : fichiers remis en place, fiches de l'appli restaurées.
#[tauri::command]
async fn undo_delete(app: AppHandle, state: State<'_, AppState>) -> Res<usize> {
    let e = history::last_open(&state.dir, "delete").ok_or_else(|| tr!("Rien à annuler", "Nothing to undo"))?;
    Ok(undo_entry_inner(&app, &state, e.id).await?.moved)
}

#[tauri::command]
fn can_undo_delete(state: State<'_, AppState>) -> bool {
    history::last_open(&state.dir, "delete").is_some()
}

/// Place prise par la corbeille de MediaManager (toutes bibliothèques).
#[tauri::command]
async fn trash_info(state: State<'_, AppState>) -> Res<u64> {
    let roots: Vec<PathBuf> = state.libraries().iter().map(|l| PathBuf::from(&l.path)).collect();
    tauri::async_runtime::spawn_blocking(move || roots.iter().map(|r| trash::size(r)).sum()).await.map_err(err)
}

/// Vide la corbeille maintenant (la dernière suppression ne peut plus être annulée).
#[tauri::command]
async fn empty_trash(app: AppHandle, state: State<'_, AppState>) -> Res<u64> {
    let _busy = state.wait_busy(tr!("vidage de la corbeille", "emptying the trash"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    let roots: Vec<PathBuf> = state.libraries().iter().map(|l| PathBuf::from(&l.path)).collect();
    let freed = tauri::async_runtime::spawn_blocking(move || roots.iter().map(|r| trash::empty(r, None)).sum::<u64>()).await.map_err(err)?;
    history::close_deletes(&state.dir);
    log(&app, "success", tr!("Corbeille vidée : {:.1} Go libérés", "Trash emptied: {:.1} GB freed", freed as f64 / 1e9));
    Ok(freed)
}

/// Films en double et épisodes présents en plusieurs fichiers.
#[tauri::command]
fn find_duplicates(state: State<'_, AppState>) -> Vec<duplicates::DupGroup> {
    duplicates::find(&state.snapshot().items)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DeleteResult {
    deleted: usize,
    freed: u64,
    errors: Vec<String>,
}

/// Supprime les copies choisies (jamais toutes les copies d'un même film ou épisode).
#[tauri::command]
async fn delete_duplicates(app: AppHandle, state: State<'_, AppState>, paths: Vec<String>) -> Res<DeleteResult> {
    let _busy = state.wait_busy(tr!("suppression des doublons", "duplicate removal"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    let _moving = state.moving_files();
    let snap = state.snapshot();
    let groups = duplicates::find(&snap.items);
    let ok = duplicates::safe_to_delete(&groups, &paths);
    // corbeille de la bibliothèque qui contient le fichier (la plus profonde, si elles sont imbriquées)
    let roots: Vec<PathBuf> = snap.libraries.iter().map(|l| PathBuf::from(&l.path)).collect();
    let stamp = format!("{}", scanner::now_secs());
    let (done, freed, errors, moves) = tauri::async_runtime::spawn_blocking(move || {
        let (mut done, mut freed, mut errors, mut moves) = (vec![], 0u64, vec![], vec![]);
        for p in ok {
            let video = PathBuf::from(&p);
            let Some(root) = roots.iter().filter(|r| video.starts_with(r)).max_by_key(|r| r.as_os_str().len()) else {
                errors.push(tr!("{p} : hors des bibliothèques", "{p}: outside the libraries"));
                continue;
            };
            let size = std::fs::metadata(&video).map(|m| m.len()).unwrap_or(0);
            match trash::move_one_video(&video, root, &stamp) {
                Ok(m) => {
                    moves.extend(m);
                    freed += size;
                    done.push(p);
                }
                Err(e) => errors.push(e),
            }
        }
        (done, freed, errors, moves)
    })
    .await
    .map_err(err)?;
    let gone: std::collections::HashSet<String> = done.iter().map(|p| p.to_lowercase()).collect();
    // films retirés de la liste : remis par « Annuler » (un épisode revient au prochain scan, le fichier est remis en place)
    let removed: Vec<MediaItem> = snap.items.iter().filter(|i| i.kind == Kind::Movie && gone.contains(&i.path.to_lowercase())).cloned().collect();
    if !done.is_empty() {
        history::push(&state.dir, "delete", tr!("Doublons : {} fichier(s) à la corbeille", "Duplicates: {} file(s) to the trash", done.len()), moves, removed);
    }
    {
        let mut d = state.data.locked();
        d.items.retain(|i| !(i.kind == Kind::Movie && gone.contains(&i.path.to_lowercase())));
        for i in d.items.iter_mut() {
            i.episodes.retain(|e| !gone.contains(&e.path.to_lowercase()));
        }
    }
    for e in &errors {
        log(&app, "error", tr!("Suppression impossible : {e}", "Could not delete: {e}"));
    }
    log(&app, "success", tr!("{} doublon(s) mis à la corbeille ({:.1} Go, annulable, vidée après {} jours)", "{} duplicate(s) moved to the trash ({:.1} GB, can be undone, emptied after {} days)", done.len(), freed as f64 / 1e9, trash::KEEP_DAYS));
    state.save();
    emit_items(&app);
    Ok(DeleteResult { deleted: done.len(), freed, errors })
}

/// Films posés hors des dossiers de genre (ex : à la racine de « Films ») : à ranger.
fn genre_plans(snap: state::Data, ids: Option<Vec<String>>) -> Vec<Plan> {
    // « un dossier par film » ou « ne rien ranger » : pas de rangement par genre
    if matches!(snap.settings.organize.as_str(), "folder" | "none") {
        return vec![];
    }
    let mut folders: HashMap<String, (PathBuf, Vec<String>)> = HashMap::new();
    // dossier à trier : ses films partent dans une autre bibliothèque (needs_inbox), pas dans un genre sur place
    for l in snap.libraries.iter().filter(|l| l.kind == Kind::Movie && !inbox::is_inbox(l)) {
        let root = PathBuf::from(&l.path);
        let f = genre::genre_folders(&root);
        folders.insert(l.id.clone(), (root, f));
    }
    scanner::with_dir_cache(|| {
        snap.items
            .iter()
            .filter(|i| ids.as_ref().map(|ids| ids.contains(&i.id)).unwrap_or(true))
            .filter_map(|i| {
                let (root, f) = folders.get(&i.library_id)?;
                // rangement par genre choisi : le dossier du genre principal est créé s'il n'existe pas
                if snap.settings.organize == "genre" && genre::folder_for(&i.genres, f).is_none() {
                    let mut more = f.clone();
                    more.push(parse::sanitize(i.genres.first()?));
                    return genre::plan(i, root, &more, &snap.items);
                }
                genre::plan(i, root, f, &snap.items)
            })
            .collect()
    })
}

#[tauri::command]
async fn needs_genre(state: State<'_, AppState>) -> Res<Vec<String>> {
    // lectures de dossiers sur le NAS : hors du fil principal pour ne rien bloquer
    let snap = state.snapshot();
    let plans = tauri::async_runtime::spawn_blocking(move || genre_plans(snap, None)).await.map_err(err)?;
    Ok(plans.into_iter().filter(|p| p.conflict.is_none()).map(|p| p.item_id).collect())
}

#[tauri::command]
async fn preview_genre(state: State<'_, AppState>, ids: Vec<String>) -> Res<Vec<Plan>> {
    let snap = state.snapshot();
    tauri::async_runtime::spawn_blocking(move || genre_plans(snap, Some(ids))).await.map_err(err)
}

/// Films posés dans un dossier à trier, avec leur destination proposée (filtre « À ranger »).
#[tauri::command]
async fn needs_inbox(state: State<'_, AppState>) -> Res<Vec<inbox::InboxItem>> {
    let snap = state.snapshot();
    let plans = tauri::async_runtime::spawn_blocking(move || scanner::with_dir_cache(|| inbox::plans(&snap.libraries, &snap.items, &snap.settings.organize, None)))
        .await
        .map_err(err)?;
    Ok(plans.into_iter().filter(|(p, _)| p.conflict.is_none()).map(|(_, i)| i).collect())
}

/// Aperçu du déplacement des films d'un dossier à trier vers leur place (moteur de « Déplacer vers… »).
#[tauri::command]
async fn preview_inbox(state: State<'_, AppState>, ids: Vec<String>) -> Res<Vec<Plan>> {
    let snap = state.snapshot();
    tauri::async_runtime::spawn_blocking(move || scanner::with_dir_cache(|| inbox::plans(&snap.libraries, &snap.items, &snap.settings.organize, Some(&ids))))
        .await
        .map_err(err)
        .map(|v| v.into_iter().map(|(p, _)| p).collect())
}

/// Bibliothèques considérées comme « Dossier à trier » (case cochée, ou nom reconnu).
#[tauri::command]
fn inbox_libraries(state: State<'_, AppState>) -> Vec<String> {
    state.libraries().iter().filter(|l| inbox::is_inbox(l)).map(|l| l.id.clone()).collect()
}

/// Case « Dossier à trier » d'une bibliothèque de films (Réglages → Dossiers).
#[tauri::command]
fn set_library_inbox(state: State<'_, AppState>, id: String, inbox: bool) -> Res<Vec<Library>> {
    let libs = {
        let mut d = state.data.locked();
        let l = d.libraries.iter_mut().find(|l| l.id == id).ok_or_else(|| tr!("Bibliothèque introuvable", "Library not found"))?;
        l.inbox = Some(inbox);
        d.libraries.clone()
    };
    state.save();
    Ok(libs)
}

/// Genres manquants : un élément reconnu tout seul (recherche TMDB) n'a pas ses genres tant qu'il
/// n'est pas complété ; sans eux, pas de rangées par genre, de rangement par genre ni de conseil
/// pour « Déplacer vers… ». Récupérés ici en arrière-plan (fiche TMDB de base, 6 à la fois).
#[tauri::command]
async fn fill_genres(app: AppHandle, state: State<'_, AppState>) -> Res<usize> {
    use futures::StreamExt;
    let st = state.settings();
    if st.tmdb_token.is_empty() && !Tmdb::has_builtin() {
        return Ok(0);
    }
    let todo: Vec<(String, Kind, u64)> = state
        .snapshot()
        .items
        .iter()
        .filter(|i| i.genres.is_empty() && i.edits.as_ref().and_then(|e| e.genres.as_ref()).is_none())
        .filter_map(|i| Some((i.id.clone(), i.tmdb_kind.unwrap_or(i.kind), i.tmdb_id?)))
        .collect();
    if todo.is_empty() {
        return Ok(0);
    }
    let tmdb = Tmdb::new(tmdb::http_client(), &st.tmdb_token).map_err(err)?;
    let lang = st.language.clone();
    let found: Vec<(String, serde_json::Value)> = futures::stream::iter(todo)
        .map(|(id, kind, tid)| {
            let (tmdb, lang) = (&tmdb, &lang);
            async move { tmdb.basic(kind, tid, lang).await.ok().map(|d| (id, d)) }
        })
        .buffer_unordered(6)
        .filter_map(|x| async move { x })
        .collect()
        .await;
    let mut n = 0;
    {
        let mut d = state.data.locked();
        for (id, v) in &found {
            if let Some(it) = d.items.iter_mut().find(|i| &i.id == id) {
                let g: Vec<String> = v["genres"].as_array().map(|a| a.iter().filter_map(|x| s(x, "name")).collect()).unwrap_or_default();
                if !g.is_empty() && it.genres.is_empty() {
                    it.genres = g;
                    n += 1;
                }
                if it.kind == Kind::Movie && it.tmdb_kind.is_none() && !it.collection_checked {
                    generate::set_collection(it, v);
                }
            }
        }
    }
    if n > 0 {
        state.save();
        emit_items(&app);
        log(&app, "info", tr!("Genres récupérés pour {n} élément(s)", "Genres fetched for {n} item(s)"));
    }
    Ok(n)
}

/// « Déplacer vers… » : propositions logiques pour un film (saga, genre, bibliothèque des enfants…).
#[tauri::command]
async fn move_targets(state: State<'_, AppState>, id: String) -> Res<Vec<move_to::MoveTarget>> {
    let snap = state.snapshot();
    tauri::async_runtime::spawn_blocking(move || {
        let item = snap.items.iter().find(|i| i.id == id)?;
        Some(scanner::with_dir_cache(|| move_to::targets(item, &snap.libraries, &snap.items)))
    })
    .await
    .map_err(err)
    .map(|r| r.unwrap_or_default())
}

/// Aperçu du déplacement d'un film dans `dir` (proposé ou choisi à la main, dans une bibliothèque).
#[tauri::command]
async fn preview_move(state: State<'_, AppState>, id: String, dir: String) -> Res<Plan> {
    let snap = state.snapshot();
    tauri::async_runtime::spawn_blocking(move || {
        let item = snap.items.iter().find(|i| i.id == id).ok_or_else(|| tr!("Film introuvable", "Movie not found"))?;
        let target = PathBuf::from(&dir);
        if move_to::library_of(&target, &snap.libraries).is_none() {
            return Err(tr!(
                "Choisis un dossier dans une de tes bibliothèques (sinon l'appli ne verrait plus ce film).",
                "Pick a folder inside one of your libraries (otherwise the app would lose track of this movie)."
            ));
        }
        move_to::plan(item, &target, &snap.libraries, &snap.items).ok_or_else(|| tr!("Le film est déjà dans ce dossier.", "The movie is already in this folder."))
    })
    .await
    .map_err(err)?
}

/// Éléments dont les fichiers ne suivent pas encore le modèle de renommage (filtre « À renommer »).
/// Aucune requête TMDB : seulement la comparaison des noms (les titres d'épisodes connus sont utilisés).
#[tauri::command]
async fn needs_rename(state: State<'_, AppState>) -> Res<Vec<String>> {
    let snap = state.snapshot();
    let roots: HashMap<String, PathBuf> = snap.libraries.iter().map(|l| (l.id.clone(), PathBuf::from(&l.path))).collect();
    let st = snap.settings.clone();
    let items = snap.items;
    tauri::async_runtime::spawn_blocking(move || {
        let flagged: Vec<(String, String)> = scanner::with_dir_cache(|| {
            items
                .iter()
                .filter(|i| i.tmdb_id.is_some())
                .filter_map(|i| {
                    let root = roots.get(&i.library_id)?;
                    // un renommage impossible (nom déjà pris) n'est pas proposé : rien à faire pour l'utilisateur
                    let plan = match i.kind {
                        Kind::Movie => rename::plan_movie(i, root, &st),
                        Kind::Tv => rename::plan_tv(i, root, &st),
                    }?;
                    if plan.conflict.is_some() {
                        return None;
                    }
                    // seulement des majuscules différentes (« Chasse Gardée » → « Chasse gardée ») : aucun lecteur
                    // n'y fait attention, ce n'est pas proposé
                    if !plan.changes.is_empty() && plan.changes.iter().all(|c| c.from.to_lowercase() == c.to.to_lowercase()) {
                        return None;
                    }
                    let why = plan.changes.first().map(|c| format!("{} → {}", c.from, c.to)).unwrap_or_default();
                    Some((i.id.clone(), format!("{} : {why}", plan.title)))
                })
                .collect()
        });
        // journal technique : seulement les éléments qui viennent d'apparaître dans « À renommer »
        static LAST: std::sync::Mutex<Option<std::collections::HashSet<String>>> = std::sync::Mutex::new(None);
        let mut last = LAST.locked();
        if let Some(prev) = last.as_ref() {
            for (id, why) in flagged.iter().filter(|(id, _)| !prev.contains(id)).take(20) {
                diag::write("debug", &format!("à renommer (nouveau) {id} : {why}"));
            }
        }
        *last = Some(flagged.iter().map(|(id, _)| id.clone()).collect());
        flagged.into_iter().map(|(id, _)| id).collect::<Vec<String>>()
    })
    .await
    .map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RenameResult {
    moved: usize,
    errors: Vec<String>,
    /// déplacement arrêté par l'utilisateur
    #[serde(default)]
    cancelled: bool,
}

/// Déplacements d'une mise à la corbeille pas remis en place (fichier toujours dans la corbeille) :
/// gardés dans l'historique pour réessayer.
fn not_restored(moves: &[(String, String)]) -> Vec<(String, String)> {
    moves.iter().filter(|(_, to)| Path::new(to).exists()).cloned().collect()
}

/// Met à jour les chemins des éléments après des déplacements (`new_paths` : nouveau chemin
/// principal donné par un plan de renommage), puis relit leur état sur le disque.
/// Les lectures du NAS se font sans tenir le verrou des données (l'interface reste fluide).
async fn remap_items(state: &AppState, moves: &[(String, String)], new_paths: &HashMap<String, String>) {
    let all_libs = state.libraries();
    let libs: HashMap<String, PathBuf> = all_libs.iter().map(|l| (l.id.clone(), PathBuf::from(&l.path))).collect();
    let changed: Vec<(MediaItem, PathBuf)> = {
        let mut d = state.data.locked();
        let mut out = vec![];
        for item in d.items.iter_mut() {
            let before = item.path.clone();
            item.path = rename::map_path(&item.path, moves);
            if let Some(np) = new_paths.get(&item.id) {
                item.path = np.clone();
            }
            let mut changed = before != item.path;
            // déplacé dans une autre bibliothèque (« Déplacer vers… » films → films_enfants) : il en fait partie
            // (seulement s'il est sorti de la sienne : bibliothèques imbriquées « Films\Kids »)
            let outside = |root: &PathBuf| !paths::is_inside(Path::new(&item.path), root);
            if changed && item.kind == Kind::Movie && libs.get(&item.library_id).map(outside).unwrap_or(false) {
                if let Some(l) = move_to::library_of(Path::new(&item.path), &all_libs) {
                    if l.id != item.library_id && l.kind == Kind::Movie {
                        item.library_id = l.id.clone();
                    }
                }
            }
            for ep in item.episodes.iter_mut() {
                let np = rename::map_path(&ep.path, moves);
                changed |= np != ep.path;
                ep.path = np;
            }
            if changed {
                if let Some(root) = libs.get(&item.library_id) {
                    out.push((item.clone(), root.clone()));
                }
            }
        }
        out
    };
    if changed.is_empty() {
        return;
    }
    let refreshed = tauri::async_runtime::spawn_blocking(move || {
        changed
            .into_iter()
            .map(|(mut item, root)| {
                scanner::refresh_status(&mut item, &root);
                item
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    // seuls les états relus sont repris, si les chemins n'ont pas changé entre-temps
    let mut d = state.data.locked();
    for new in refreshed {
        if let Some(it) = d.items.iter_mut().find(|i| i.id == new.id && i.path == new.path) {
            it.status = new.status;
            for (ep, nep) in it.episodes.iter_mut().zip(new.episodes) {
                if ep.path == nep.path {
                    ep.status = nep.status;
                }
            }
        }
    }
}

/// Tous les chemins du plan (sources, destinations, dossiers à retirer) sont strictement dans une
/// bibliothèque (jamais sa racine elle-même).
fn plan_inside_libraries(plan: &Plan, roots: &[PathBuf]) -> bool {
    // « ..\ » refusé : il ferait sortir de la bibliothèque un chemin qui semble dedans
    let inside = |p: &str| {
        let p = Path::new(p);
        !p.components().any(|c| matches!(c, std::path::Component::ParentDir)) && roots.iter().any(|r| paths::is_inside(p, r))
    };
    plan.ops.iter().all(|op| match op {
        rename::Op::Move { from, to } => inside(from) && inside(to),
        rename::Op::RemoveDirIfEmpty { path } => inside(path),
    }) && plan.new_item_path.as_deref().is_none_or(inside)
}

#[cfg(test)]
mod rename_guard_tests {
    use super::*;

    #[test]
    fn plans_outside_libraries_are_refused() {
        let roots = vec![PathBuf::from(r"Z:\Films"), PathBuf::from(r"\\NAS\video\Séries")];
        let plan = |ops: Vec<rename::Op>| Plan { item_id: "x".into(), title: "T".into(), kind: Kind::Movie, changes: vec![], ops, conflict: None, new_item_path: None, warnings: vec![] };
        let mv = |f: &str, t: &str| rename::Op::Move { from: f.into(), to: t.into() };
        assert!(plan_inside_libraries(&plan(vec![mv(r"Z:\Films\a.mkv", r"z:/films/A (2000)/A (2000).mkv")]), &roots));
        assert!(plan_inside_libraries(&plan(vec![mv(r"\\nas\VIDEO\Séries\Dark", r"\\NAS\video\Séries\Dark (2017)")]), &roots));
        assert!(!plan_inside_libraries(&plan(vec![mv(r"C:\Windows\System32\x.dll", r"Z:\Films\x.dll")]), &roots));
        assert!(!plan_inside_libraries(&plan(vec![mv(r"Z:\Films\a.mkv", r"Z:\Films 2\a.mkv")]), &roots));
        assert!(!plan_inside_libraries(&plan(vec![mv(r"Z:\Films", r"Z:\Autre")]), &roots), "jamais la racine");
        assert!(!plan_inside_libraries(&plan(vec![rename::Op::RemoveDirIfEmpty { path: r"C:\Users".into() }]), &roots));
        assert!(!plan_inside_libraries(&plan(vec![mv(r"Z:\Films\a.mkv", r"Z:\Films\..\Windows\a.mkv")]), &roots));
    }
}

/// Envoie l'avancement d'un déplacement à la page (et le garde pour la boîte de fermeture).
fn move_status(app: &AppHandle, st: state::MoveStatus) {
    let state = app.state::<AppState>();
    *state.move_status.locked() = (st.phase != "done").then(|| st.clone());
    let _ = app.emit("move-progress", st);
}

/// Arrête le déplacement en cours (bouton « Arrêter le déplacement ») : la copie partielle est
/// effacée, la source reste intacte et rien n'est noté comme fait dans l'historique.
#[tauri::command]
fn cancel_move(state: State<'_, AppState>) {
    state.move_cancel.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// « Arrêter et fermer » : arrête le déplacement, attend que tout soit remis en ordre
/// (copie partielle effacée, historique écrit), puis ferme vraiment l'appli.
#[tauri::command]
async fn stop_and_close(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    state.move_cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    while state.is_moving() {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
    state.close_ok.store(true, std::sync::atomic::Ordering::SeqCst);
    let ready = app.state::<update::Ready>();
    if update::is_ready(&ready) {
        let _ = update::apply(&ready, false);
    }
    app.exit(0);
    Ok(())
}

#[tauri::command]
async fn apply_rename(app: AppHandle, state: State<'_, AppState>, plans: Vec<Plan>, label: Option<String>) -> Res<RenameResult> {
    let what = match plans.as_slice() {
        [one] => one.title.clone(),
        many => tr!("{} éléments", "{} items", many.len()),
    };
    let mut waited = false;
    let _busy = state
        .wait_busy(tr!("déplacement / renommage", "move / rename"), |h| {
            waited = true;
            log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"));
            move_status(&app, state::MoveStatus { phase: "waiting".into(), file: what.clone(), waiting_for: Some(h.to_string()), ..Default::default() });
        })
        .await;
    let _moving = state.moving_files();
    if waited {
        // l'attente est finie : la page n'affiche plus « En attente de… »
        move_status(&app, state::MoveStatus { phase: "started".into(), file: what.clone(), ..Default::default() });
    }
    state.move_cancel.store(false, std::sync::atomic::Ordering::SeqCst);
    // chaque déplacement doit partir d'une bibliothèque et y arriver (les plans viennent de la page)
    let roots: Vec<PathBuf> = state.libraries().iter().map(|l| PathBuf::from(&l.path)).collect();
    let (plans, refused): (Vec<Plan>, Vec<Plan>) = plans.into_iter().partition(|p| plan_inside_libraries(p, &roots));
    let plans2 = plans.clone();
    let app2 = app.clone();
    let (moves, mut errors, ok_items) = tauri::async_runtime::spawn_blocking(move || {
        let state = app2.state::<AppState>();
        let current = std::sync::Mutex::new(String::new());
        let last = std::sync::Mutex::new((std::time::Instant::now() - std::time::Duration::from_secs(1), 0u64));
        // au plus 4 envois par seconde (plus le début et la fin de chaque fichier)
        let on_progress = |done: u64, total: u64| {
            let mut l = last.locked();
            if done == 0 || done >= total || l.0.elapsed() >= std::time::Duration::from_millis(250) {
                *l = (std::time::Instant::now(), done);
                drop(l);
                let file = current.locked().clone();
                move_status(&app2, state::MoveStatus { phase: "copying".into(), file, done, total, waiting_for: None });
            }
        };
        let ctl = util::MoveCtl { cancel: Some(&state.move_cancel), progress: Some(&on_progress) };
        rename::apply_ctl(&plans2, &ctl, &|p| *current.locked() = p.title.clone())
    })
    .await
    .map_err(err)?;
    let cancelled = state.move_cancel.swap(false, std::sync::atomic::Ordering::SeqCst);
    for p in &refused {
        errors.push(tr!("{} : refusé, un chemin est en dehors de tes bibliothèques", "{}: refused, a path is outside your libraries", p.title));
    }
    // nouveau chemin de chaque élément renommé, puis état relu sur le disque avec ce chemin
    let new_paths: HashMap<String, String> =
        plans.iter().filter(|p| ok_items.contains(&p.item_id)).filter_map(|p| Some((p.item_id.clone(), p.new_item_path.clone()?))).collect();
    remap_items(&state, &moves, &new_paths).await;
    {
        let titles: Vec<&str> = plans.iter().filter(|p| ok_items.contains(&p.item_id)).map(|p| p.title.as_str()).collect();
        let what = match titles.as_slice() {
            [one] => tr!("« {one} »", "\"{one}\""),
            many => tr!("{} éléments", "{} items", many.len()),
        };
        let label = tr!("{} : {what}", "{}: {what}", label.unwrap_or_else(|| tr!("Renommage", "Rename")));
        // déplacement arrêté avant d'avoir rien changé : rien à noter dans l'historique
        if !(cancelled && moves.is_empty()) {
            history::push(&state.dir, "rename", label, moves.clone(), vec![]);
        }
    }
    for e in &errors {
        log(&app, "error", e);
    }
    if cancelled {
        log(&app, "info", tr!("Déplacement arrêté : la copie partielle est effacée, les fichiers sont restés à leur place", "Move stopped: the partial copy was deleted, the files stayed where they were"));
    } else {
        log(&app, "success", tr!("Renommage terminé : {} élément(s)", "Rename done: {} item(s)", ok_items.len()));
    }
    state.save();
    emit_items(&app);
    move_status(&app, state::MoveStatus { phase: "done".into(), file: what, ..Default::default() });
    Ok(RenameResult { moved: ok_items.len(), errors, cancelled })
}

#[tauri::command]
fn can_undo(state: State<'_, AppState>) -> bool {
    history::last_open(&state.dir, "rename").is_some()
}

#[tauri::command]
async fn undo_rename(app: AppHandle, state: State<'_, AppState>) -> Res<RenameResult> {
    let e = history::last_open(&state.dir, "rename").ok_or_else(|| tr!("Rien à annuler", "Nothing to undo"))?;
    undo_entry_inner(&app, &state, e.id).await
}

/// Annule n'importe quelle action de l'historique (renommage, rangement ou corbeille).
#[tauri::command]
async fn undo_entry(app: AppHandle, state: State<'_, AppState>, id: String) -> Res<RenameResult> {
    undo_entry_inner(&app, &state, id).await
}

async fn undo_entry_inner(app: &AppHandle, state: &AppState, id: String) -> Res<RenameResult> {
    let app = app.clone();
    let _busy = state.wait_busy(tr!("annulation", "undo"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    let _moving = state.moving_files();
    let e = history::load(&state.dir).into_iter().find(|e| e.id == id).ok_or_else(|| tr!("Action introuvable dans l'historique", "Action not found in history"))?;
    if e.undone {
        return Err(tr!("Cette action est déjà annulée", "This action has already been undone"));
    }
    if history::expired(&e, scanner::now_secs()) {
        return Err(tr!("La corbeille a été vidée depuis : cette suppression ne peut plus être annulée", "The trash has been emptied since: this deletion can no longer be undone"));
    }
    let (moved, errors) = if e.kind == "delete" {
        let moves = e.moves.clone();
        let (errors, remaining) = tauri::async_runtime::spawn_blocking(move || {
            let errors = trash::restore(&moves);
            (errors, not_restored(&moves))
        })
        .await
        .map_err(err)?;
        {
            let mut d = state.data.locked();
            for it in &e.items {
                if !d.items.iter().any(|i| i.id == it.id) {
                    d.items.push(it.clone());
                }
            }
        }
        // ce qui est resté dans la corbeille reste annulable (sinon effacé au vidage sans retour possible)
        history::mark(&state.dir, &e.id, remaining);
        (e.items.len(), errors)
    } else {
        let moves = e.moves.clone();
        state.move_cancel.store(false, std::sync::atomic::Ordering::SeqCst);
        let app2 = app.clone();
        let title = e.label.clone();
        let (done, errors, remaining) = tauri::async_runtime::spawn_blocking(move || {
            let state = app2.state::<AppState>();
            let last = std::sync::Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1));
            let on_progress = |done: u64, total: u64| {
                let mut l = last.locked();
                if done == 0 || done >= total || l.elapsed() >= std::time::Duration::from_millis(250) {
                    *l = std::time::Instant::now();
                    drop(l);
                    move_status(&app2, state::MoveStatus { phase: "copying".into(), file: title.clone(), done, total, waiting_for: None });
                }
            };
            let ctl = util::MoveCtl { cancel: Some(&state.move_cancel), progress: Some(&on_progress) };
            rename::undo_ctl(&moves, &ctl)
        })
        .await
        .map_err(err)?;
        state.move_cancel.store(false, std::sync::atomic::Ordering::SeqCst);
        move_status(&app, state::MoveStatus { phase: "done".into(), file: e.label.clone(), ..Default::default() });
        remap_items(state, &done, &HashMap::new()).await;
        // ce qui n'a pas pu être annulé reste dans l'historique : on pourra réessayer
        history::mark(&state.dir, &e.id, remaining);
        (done.len(), errors)
    };
    for er in &errors {
        log(&app, "error", tr!("Annulation : {er}", "Undo: {er}"));
    }
    log(&app, "success", tr!("Annulé : {}", "Undone: {}", e.label));
    state.save();
    emit_items(&app);
    Ok(RenameResult { moved, errors, cancelled: false })
}

/// L'historique, du plus récent au plus ancien.
#[tauri::command]
fn history_list(state: State<'_, AppState>) -> Vec<history::Summary> {
    history::summaries(&state.dir)
}

/// Efface l'historique (les fichiers ne bougent pas), sauf les mises à la corbeille encore annulables.
#[tauri::command]
fn history_clear(app: AppHandle, state: State<'_, AppState>) {
    history::clear(&state.dir);
    log(&app, "info", tr!("Historique effacé (les mises à la corbeille restent annulables)", "History cleared (trash actions can still be undone)"));
}

// ───────────────────────── Mise à jour de l'appli ─────────────────────────

#[tauri::command]
async fn check_update(app: AppHandle, state: State<'_, AppState>, pending: State<'_, update::Pending>) -> Res<Option<update::UpdateMeta>> {
    update::check(&app, &state.settings(), &pending).await.map_err(err)
}

/// Télécharge en arrière-plan la mise à jour trouvée par check_update.
#[tauri::command]
async fn download_update(app: AppHandle, pending: State<'_, update::Pending>, ready: State<'_, update::Ready>) -> Res<()> {
    update::download(&pending, &ready).await.map_err(err)?;
    let _ = app.emit("update-ready", ());
    Ok(())
}

/// Applique la mise à jour téléchargée maintenant (et relance l'appli si restart).
/// Synchrone (update::apply ne doit pas tourner sur le fil asynchrone) : attend d'abord, au plus
/// 30 s, qu'aucun fichier ne soit en train de bouger, sinon l'appli quitterait en plein déplacement.
#[tauri::command(async)]
fn apply_update(state: State<'_, AppState>, ready: State<'_, update::Ready>, restart: bool) -> Res<()> {
    let _busy = state.wait_idle_blocking(&tr!("mise à jour", "update"), std::time::Duration::from_secs(30)).ok_or_else(|| {
        tr!(
            "Une tâche est en cours (fichiers en train d'être déplacés ou analysés) : la mise à jour s'installera quand elle sera finie. Réessaie dans un moment.",
            "A task is running (files being moved or analyzed): the update will install once it is done. Try again in a moment."
        )
    })?;
    update::apply(&ready, restart).map_err(err)
}

#[tauri::command]
async fn install_update(app: AppHandle, pending: State<'_, update::Pending>) -> Res<()> {
    let u = pending.0.locked().take().ok_or_else(|| tr!("Aucune mise à jour en attente", "No pending update"))?;
    let a = app.clone();
    let mut got: u64 = 0;
    u.download_and_install(
        move |chunk, total| {
            got += chunk as u64;
            if let Some(t) = total {
                let _ = a.emit("update-progress", (got * 100 / t.max(1)) as u32);
            }
        },
        || {},
    )
    .await
    .map_err(err)?;
    app.restart();
}

// ───────────────────────── Qualité des fichiers ─────────────────────────

/// Analyse ffprobe des fichiers nouveaux ou modifiés (full = tout réanalyser).
/// Séries : seul le premier épisode est analysé (représentatif, et 59 analyses au lieu de 2 700).
#[tauri::command]
async fn analyze_quality(app: AppHandle, state: State<'_, AppState>, full: Option<bool>) -> Res<usize> {
    let _busy = state.wait_busy(tr!("analyse de la qualité", "quality analysis"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    if !ffmpeg_available() {
        return Err(tr!("L'outil vidéo ffmpeg n'est pas encore prêt : l'appli le prépare toute seule au démarrage (environ 120 Mo). Réessaie dans quelques minutes.", "The ffmpeg video tool is not ready yet: the app sets it up by itself at startup (about 120 MB). Try again in a few minutes."));
    }
    let full = full.unwrap_or(false);
    let todo: Vec<(String, PathBuf, u64)> = state
        .snapshot()
        .items
        .iter()
        .filter_map(|i| {
            let (path, size) = match i.kind {
                Kind::Movie => (PathBuf::from(&i.path), i.size),
                Kind::Tv => {
                    let ep = i.episodes.iter().filter(|e| e.season > 0).min_by_key(|e| (e.season, e.episode)).or(i.episodes.first())?;
                    (PathBuf::from(&ep.path), ep.size)
                }
            };
            let stale = i.media.as_ref().map(|m| m.size != size).unwrap_or(true);
            (full || stale).then(|| (i.id.clone(), path, size))
        })
        .collect();
    if todo.is_empty() {
        return Ok(0);
    }
    let total = todo.len();
    let a = app.clone();
    let results = tauri::async_runtime::spawn_blocking(move || {
        let n = std::sync::atomic::AtomicUsize::new(0);
        scanner::parallel_map(&todo, |(id, path, size)| {
            let r = media::probe(path, *size);
            let k = n.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            let name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            progress(&a, "quality", k, total, tr!("Qualité : {name}", "Quality: {name}"), k == total);
            (id.clone(), r)
        })
    })
    .await
    .map_err(err)?;
    let mut ok = 0;
    {
        let mut d = state.data.locked();
        for (id, info) in results {
            let Some(info) = info else { continue };
            if let Some(it) = d.items.iter_mut().find(|i| i.id == id) {
                it.media = Some(info);
                scanner::apply_embedded_subs(it);
                ok += 1;
            }
        }
    }
    if ok < total {
        log(&app, "warn", tr!("Qualité : {} fichier(s) n'ont pas pu être analysés", "Quality: {} file(s) could not be analyzed", total - ok));
    }
    state.save();
    emit_items(&app);
    Ok(ok)
}

// ───────────────────────── Épisodes manquants ─────────────────────────

/// id TMDB -> (date de téléchargement, fiche série, détail des saisons)
type ShowCache = HashMap<u64, (u64, serde_json::Value, std::collections::BTreeMap<u32, serde_json::Value>)>;
const SHOW_TTL: u64 = 3 * 24 * 3600;

#[allow(clippy::too_many_arguments)]
async fn show_task(
    tmdb: &Tmdb,
    item_id: String,
    tmdb_id: u64,
    owned: std::collections::HashSet<(u32, u32)>,
    cached: Option<(u64, serde_json::Value, std::collections::BTreeMap<u32, serde_json::Value>)>,
    force: bool,
    lang: &str,
    today: &str,
) -> (u64, Option<(u64, serde_json::Value, std::collections::BTreeMap<u32, serde_json::Value>)>, Option<episodes::ShowCompletion>) {
    let now = scanner::now_secs();
    let fresh = cached.as_ref().map(|(t, _, _)| now.saturating_sub(*t) < SHOW_TTL).unwrap_or(false) && !force;
    let (mut time, show, mut seasons) = match cached {
        Some(c) if fresh => c,
        _ => match tmdb.basic(Kind::Tv, tmdb_id, lang).await {
            Ok(v) => (now, v, Default::default()),
            Err(_) => return (tmdb_id, None, None),
        },
    };
    if !fresh {
        seasons.clear();
        time = now;
    }
    for n in episodes::seasons_to_fetch(&show, &owned, today) {
        if !seasons.contains_key(&n) {
            if let Ok(v) = tmdb.season(tmdb_id, n, lang).await {
                seasons.insert(n, v);
            }
        }
    }
    let r = episodes::compare(&item_id, &show, &seasons, &owned, today);
    (tmdb_id, Some((time, show, seasons)), Some(r))
}

/// Pour chaque série identifiée : épisodes et saisons déjà diffusés mais absents, prochain épisode.
#[tauri::command]
async fn missing_episodes(app: AppHandle, state: State<'_, AppState>, force: Option<bool>) -> Res<Vec<episodes::ShowCompletion>> {
    let _busy = state.wait_busy(tr!("épisodes manquants", "missing episodes"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    let st = state.settings();
    let tmdb = Tmdb::new(tmdb::http_client(), &st.tmdb_token).map_err(err)?;
    let cache_file = state.dir.join("cache-shows.json");
    let mut cache: ShowCache = std::fs::read_to_string(&cache_file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let today = missing::today();
    let shows: Vec<MediaItem> = state.data.locked().items.iter().filter(|i| i.kind == Kind::Tv && i.tmdb_id.is_some()).cloned().collect();
    let total = shows.len();
    let mut futs = Vec::new();
    for sh in &shows {
        let owned: std::collections::HashSet<(u32, u32)> =
            sh.episodes.iter().flat_map(|e| (e.episode..=e.episode_end.unwrap_or(e.episode)).map(move |n| (e.season, n))).collect();
        let id = sh.tmdb_id.unwrap();
        futs.push(show_task(&tmdb, sh.id.clone(), id, owned, cache.get(&id).cloned(), force.unwrap_or(false), &st.language, &today));
    }
    let mut stream = futures::stream::iter(futs).buffer_unordered(st.concurrency.clamp(1, 8));
    let (mut n, mut out) = (0, vec![]);
    while let Some((id, entry, res)) = stream.next().await {
        n += 1;
        progress(&app, "episodes", n, total, tr!("Comparaison avec les saisons TMDB…", "Comparing with TMDB seasons…"), n == total);
        if let Some(e) = entry {
            cache.insert(id, e);
        }
        out.extend(res);
    }
    drop(stream);
    let _ = std::fs::write(&cache_file, serde_json::to_string(&cache).unwrap_or_default());
    let missing_count = |s: &episodes::ShowCompletion| s.gaps.iter().map(|g| g.missing.len()).sum::<usize>();
    out.sort_by(|a, b| missing_count(b).cmp(&missing_count(a)).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    write_cache(&state, "episodes", &out);
    Ok(out)
}

// ───────────────────────── Sagas ─────────────────────────

async fn fetch_collection(tmdb: &Tmdb, mut item: MediaItem, lang: &str) -> MediaItem {
    if let Some(id) = item.tmdb_id {
        if let Ok(d) = tmdb.basic(Kind::Movie, id, lang).await {
            generate::set_collection(&mut item, &d);
        }
    }
    item
}

fn library_roots(state: &AppState) -> std::collections::BTreeMap<String, PathBuf> {
    state.libraries().into_iter().map(|l| (l.id, PathBuf::from(l.path))).collect()
}

/// Récupère la saga TMDB des films qui ne l'ont pas encore, puis détecte les sagas mal rangées.
#[tauri::command]
async fn analyze_sagas(app: AppHandle, state: State<'_, AppState>) -> Res<Vec<sagas::Saga>> {
    let _busy = state.wait_busy(tr!("sagas", "collections"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    ensure_collections(&app, &state).await?;
    let snap = state.snapshot();
    let roots = library_roots(&state);
    // lectures de dossiers sur le NAS : hors du fil asynchrone
    let found = tauri::async_runtime::spawn_blocking(move || scanner::with_dir_cache(|| sagas::detect(&snap.items, &roots))).await.map_err(err)?;
    progress(&app, "sagas", 1, 1, tr!("{} saga(s) trouvée(s)", "{} collection(s) found", found.len()), true);
    write_cache(&state, "sagas", &found);
    Ok(found)
}

/// Résultats mémorisés (affichés immédiatement au démarrage).
fn write_cache<T: Serialize>(state: &AppState, name: &str, value: &T) {
    if let Ok(json) = serde_json::to_string(value) {
        let _ = std::fs::write(state.dir.join(format!("cache-{name}.json")), json);
    }
}

#[tauri::command]
fn get_cache(state: State<'_, AppState>, name: String) -> Option<serde_json::Value> {
    if !["sagas", "missing", "episodes"].contains(&name.as_str()) {
        return None;
    }
    std::fs::read_to_string(state.dir.join(format!("cache-{name}.json"))).ok().and_then(|s| serde_json::from_str(&s).ok())
}

async fn fetch_full_collection(tmdb: &Tmdb, id: u64, lang: &str) -> (u64, Option<serde_json::Value>) {
    (id, tmdb.collection(id, lang).await.ok())
}

/// Sagas TMDB déjà téléchargées : id -> (date de téléchargement, contenu)
type CollectionCache = HashMap<u64, (u64, serde_json::Value)>;
const COLLECTION_TTL: u64 = 7 * 24 * 3600;

/// Pour chaque saga dont au moins un film est possédé : films possédés, manquants et à venir.
#[tauri::command]
async fn missing_films(app: AppHandle, state: State<'_, AppState>, force: Option<bool>) -> Res<Vec<missing::SagaCompletion>> {
    let _busy = state.wait_busy(tr!("films manquants", "missing movies"), |h| log(&app, "info", tr!("En attente de la fin de : {h}…", "Waiting for this to finish: {h}…"))).await;
    ensure_collections(&app, &state).await?;
    let st = state.settings();
    let tmdb = Tmdb::new(tmdb::http_client(), &st.tmdb_token).map_err(err)?;
    let items = state.snapshot().items;
    // toutes bibliothèques confondues : identifiant TMDB -> élément
    let owned: HashMap<u64, String> =
        items.iter().filter(|i| i.kind == Kind::Movie && i.tmdb_kind.is_none()).filter_map(|i| i.tmdb_id.map(|t| (t, i.id.clone()))).collect();
    let mut ids: Vec<u64> = items.iter().filter(|i| i.kind == Kind::Movie).filter_map(|i| i.collection_id).collect();
    ids.sort_unstable();
    ids.dedup();
    // seules les sagas nouvelles ou vieilles de plus de 7 jours sont redemandées à TMDB
    let cache_file = state.dir.join("cache-collections.json");
    let mut cache: CollectionCache =
        std::fs::read_to_string(&cache_file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let now = scanner::now_secs();
    let force = force.unwrap_or(false);
    let stale: Vec<u64> = ids
        .iter()
        .copied()
        .filter(|id| force || cache.get(id).map(|(t, _)| now.saturating_sub(*t) > COLLECTION_TTL).unwrap_or(true))
        .collect();
    let total = stale.len();
    if total > 0 {
        let mut futs = Vec::new();
        for id in stale {
            futs.push(fetch_full_collection(&tmdb, id, &st.language));
        }
        let mut stream = futures::stream::iter(futs).buffer_unordered(st.concurrency.clamp(1, 12));
        let mut n = 0;
        while let Some((id, c)) = stream.next().await {
            n += 1;
            progress(&app, "missing", n, total, tr!("Mise à jour des sagas TMDB…", "Updating TMDB collections…"), n == total);
            if let Some(c) = c {
                cache.insert(id, (now, c));
            }
        }
        drop(stream);
        let _ = std::fs::write(&cache_file, serde_json::to_string(&cache).unwrap_or_default());
    }
    let today = missing::today();
    let mut out: Vec<missing::SagaCompletion> =
        ids.iter().filter_map(|id| cache.get(id)).map(|(_, c)| missing::compare(c, &owned, &today)).collect();
    out.sort_by(|a, b| b.missing.len().cmp(&a.missing.len()).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    write_cache(&state, "missing", &out);
    Ok(out)
}

/// Récupère la saga TMDB des films qui ne l'ont pas encore.
async fn ensure_collections(app: &AppHandle, state: &AppState) -> Res<()> {
    let st = state.settings();
    let todo: Vec<MediaItem> = state
        .snapshot()
        .items
        .into_iter()
        .filter(|i| i.kind == Kind::Movie && i.tmdb_kind.is_none() && i.tmdb_id.is_some() && !i.collection_checked)
        .collect();
    if !todo.is_empty() {
        let tmdb = Tmdb::new(tmdb::http_client(), &st.tmdb_token).map_err(err)?;
        let total = todo.len();
        let mut futs = Vec::new();
        for it in todo {
            futs.push(fetch_collection(&tmdb, it, &st.language));
        }
        let mut stream = futures::stream::iter(futs).buffer_unordered(st.concurrency.clamp(1, 12));
        let mut n = 0;
        while let Some(item) = stream.next().await {
            n += 1;
            progress(app, "sagas", n, total, tr!("Recherche des sagas : {}", "Looking up collections: {}", item.title.clone().unwrap_or_default()), n == total);
            state.put_item(item);
        }
        drop(stream);
        state.save();
    }
    Ok(())
}

/// Plan de déplacement d'une saga vers un dossier.
#[tauri::command]
async fn saga_plan(state: State<'_, AppState>, saga_id: u64, library_id: String, target: String) -> Res<Vec<Plan>> {
    let roots = library_roots(&state);
    let root = roots.get(&library_id).cloned().ok_or_else(|| tr!("Bibliothèque introuvable", "Library not found"))?;
    let target = PathBuf::from(&target);
    if !target.starts_with(&root) {
        return Err(tr!("Le dossier cible doit être dans la même bibliothèque.", "The target folder must be in the same library."));
    }
    let snap = state.snapshot();
    // lectures de dossiers sur le NAS : plus sur le fil de l'interface (commande autrefois synchrone)
    tauri::async_runtime::spawn_blocking(move || {
        let saga = scanner::with_dir_cache(|| sagas::detect(&snap.items, &roots))
            .into_iter()
            .find(|s| s.id == saga_id && s.library_id == library_id)
            .ok_or_else(|| tr!("Saga introuvable (relance l'analyse)", "Collection not found (run the analysis again)"))?;
        Ok(sagas::plan(&saga, &root, &target).into_iter().collect())
    })
    .await
    .map_err(err)?
}

// ───────────────────────── Tests de connexion ─────────────────────────

/// Clés de l'appli présentes (TMDB, Fanart.tv) : les clés perso correspondantes deviennent facultatives.
#[tauri::command]
fn builtin_keys() -> serde_json::Value {
    serde_json::json!({ "tmdb": Tmdb::has_builtin(), "fanart": custom::fanart_builtin() })
}

#[tauri::command]
async fn test_tmdb(token: String) -> Res<String> {
    let t = Tmdb::new(tmdb::http_client(), &token).map_err(err)?;
    let r = t.search(Kind::Movie, "Inception", Some(2010), "fr-FR").await.map_err(err)?;
    Ok(match r.first() {
        Some(m) => tr!("Connexion OK — test : « {} » trouvé", "Connection OK — test: \"{}\" found", m.title),
        None => tr!("Connexion OK", "Connection OK"),
    })
}

/// Vérifie une clé OMDb (notes IMDb…) sur un film connu.
#[tauri::command]
async fn test_omdb(key: String) -> Res<String> {
    let v: serde_json::Value = tmdb::http_client()
        .get("https://www.omdbapi.com/")
        .query(&[("i", "tt1375666"), ("apikey", key.trim())])
        .send().await.map_err(err)?
        .json().await.map_err(|_| tr!("OMDb ne répond pas correctement, réessaie plus tard", "OMDb did not answer properly, try again later"))?;
    if v["Response"].as_str() == Some("True") {
        return Ok(tr!("Clé OMDb OK — test : « {} », note IMDb {}", "OMDb key OK — test: \"{}\", IMDb rating {}",
            v["Title"].as_str().unwrap_or("Inception"), v["imdbRating"].as_str().unwrap_or("?")));
    }
    let e = v["Error"].as_str().unwrap_or("").to_lowercase();
    Err(if e.contains("invalid") || e.contains("no api key") {
        tr!("Clé refusée par OMDb. As-tu cliqué sur le lien d'activation de l'e-mail ? Vérifie aussi qu'il n'y a pas d'espace ou de point en trop.", "Key rejected by OMDb. Did you click the activation link in the email? Also check there is no extra space or dot.")
    } else if e.contains("limit") {
        tr!("Limite du jour atteinte pour cette clé OMDb (1 000 demandes) : réessaie demain.", "Daily limit reached for this OMDb key (1,000 requests): try again tomorrow.")
    } else {
        tr!("OMDb a répondu : {}", "OMDb answered: {}", v["Error"].as_str().unwrap_or("?"))
    })
}

/// Connexion à Jellyfin : identifiant + mot de passe → clé API créée par l'appli (mot de passe jamais enregistré).
#[tauri::command]
async fn jellyfin_login(url: String, user: String, pass: String) -> Res<notify::JellyfinLogin> {
    notify::jellyfin_login(&url, &user, &pass).await
}

/// Connexion rapide Jellyfin : code à valider dans la page Jellyfin (aucun mot de passe dans l'appli).
#[tauri::command]
async fn jellyfin_qc_start(url: String) -> Res<notify::QuickConnect> {
    notify::jellyfin_qc_start(&url).await
}

#[tauri::command]
async fn jellyfin_qc_check(url: String, secret: String) -> Res<Option<notify::JellyfinLogin>> {
    notify::jellyfin_qc_check(&url, &secret).await
}

/// Connexion à Plex : code PIN officiel (page plex.tv), puis jeton et serveurs du compte.
#[tauri::command]
async fn plex_pin_start(client_id: String) -> Res<notify::PlexPin> {
    notify::plex_pin_start(&client_id).await
}

#[tauri::command]
async fn plex_pin_check(client_id: String, id: u64) -> Res<Option<String>> {
    notify::plex_pin_check(&client_id, id).await
}

#[tauri::command]
async fn plex_servers(client_id: String, token: String) -> Res<Vec<notify::PlexServer>> {
    notify::plex_servers(&client_id, &token).await
}

/// « Mon lecteur » : vérifie l'adresse et la clé du lecteur saisies dans Réglages.
#[tauri::command]
async fn test_player(kind: String, conn: PlayerConn) -> Res<String> {
    let p = notify::Player::from_conn(&kind, &conn).ok_or_else(|| tr!("Choisis ton lecteur et indique son adresse (et sa clé).", "Choose your player and enter its address (and key)."))?;
    p.test().await
}

/// « Mon lecteur » : demande au lecteur d'actualiser sa bibliothèque (après un changement fait par l'appli).
#[tauri::command]
async fn notify_player(app: AppHandle, state: State<'_, AppState>) -> Res<bool> {
    let mut any = false;
    for p in notify::Player::all(&state.settings()) {
        match p.refresh().await {
            Ok(()) => { any = true; log(&app, "info", tr!("{} : actualisation de la bibliothèque demandée", "{}: library refresh requested", p.name())); }
            Err(e) => log(&app, "warn", tr!("{} n'a pas pu être prévenu : {e}", "{} could not be notified: {e}", p.name())),
        }
    }
    Ok(any)
}

/// Vérifie une clé Fanart.tv (images en plus) sur un film connu.
#[tauri::command]
async fn test_fanart(key: String) -> Res<String> {
    let r = tmdb::http_client()
        .get("https://webservice.fanart.tv/v3/movies/27205")
        .query(&[("api_key", key.trim())])
        .send().await.map_err(err)?;
    let status = r.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(tr!("Clé refusée par Fanart.tv : vérifie qu'elle est bien copiée (page « API key » de ton compte).", "Key rejected by Fanart.tv: check it is copied correctly (“API key” page of your account)."));
    }
    if !status.is_success() {
        return Err(tr!("Fanart.tv a répondu {}", "Fanart.tv answered {}", status));
    }
    let v: serde_json::Value = r.json().await.map_err(err)?;
    let n: usize = v.as_object().map(|o| o.values().filter_map(|x| x.as_array()).map(|a| a.len()).sum()).unwrap_or(0);
    Ok(tr!("Clé Fanart.tv OK — test : {} images trouvées pour « Inception »", "Fanart.tv key OK — test: {} images found for \"Inception\"", n))
}

#[tauri::command]
async fn test_opensubtitles(api_key: String, username: String, password: String) -> Res<String> {
    let os = subtitles::OpenSubs::connect(tmdb::http_client(), &api_key, &username, &password).await.map_err(err)?;
    os.ping().await.map_err(err)?;
    Ok(if username.trim().is_empty() {
        tr!("Clé OK (téléchargements sans compte si « Under dev » ou « anonymous » est coché sur opensubtitles.com)", "Key OK (downloads without an account if \"Under dev\" or \"anonymous\" is checked on opensubtitles.com)")
    } else {
        tr!("Connexion OpenSubtitles OK", "OpenSubtitles connection OK")
    })
}

#[tauri::command]
fn ffmpeg_available() -> bool {
    extra::ffmpeg_ready()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            let _ = std::fs::create_dir_all(&dir);
            diag::init(&dir, &app.package_info().version.to_string());
            let st = AppState::load(dir.clone());
            // compteur anonyme (désactivable dans Réglages) : une fois par jour au plus, la version, la langue et les lecteurs
            {
                let s = st.settings();
                let (enabled, version, lang) = (s.usage_ping, app.package_info().version.to_string(), s.ui_language.clone());
                let mut on: Vec<String> = s.player_saved.iter().filter(|(_, c)| c.enabled).map(|(k, _)| k.clone()).collect();
                if !s.player_kind.is_empty() { on.push(s.player_kind.clone()); }
                let players = usage::players_label(&on);
                tauri::async_runtime::spawn(async move { usage::ping(&dir, enabled, &version, &lang, &players).await });
            }
            scanner::set_sub_langs(&st.settings().subtitle_languages);
            i18n::set(&st.settings().ui_language);
            // ffmpeg (qualité des fichiers, captures) : préparé par l'appli si le PC ne l'a pas
            let h = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if extra::ffmpeg_ready() {
                    return;
                }
                log(&h, "info", tr!("Préparation de l'outil vidéo ffmpeg (une seule fois, environ 120 Mo)…", "Getting the ffmpeg video tool ready (one time only, about 120 MB)…"));
                let on = tool_progress(&h, tr!("Préparation de l'outil vidéo ffmpeg", "Getting the ffmpeg video tool ready"));
                let r = extra::ensure_ffmpeg(&tmdb::http_client(), &on).await;
                progress(&h, "tools", 0, 0, "", true);
                match r {
                    Ok(_) => log(&h, "success", tr!("Outil vidéo ffmpeg prêt : la qualité des fichiers peut être analysée", "ffmpeg video tool ready: file quality can now be analyzed")),
                    Err(e) => log(&h, "warn", tr!("Outil vidéo ffmpeg non préparé ({e}) : réessai au prochain démarrage", "ffmpeg video tool not ready ({e}): will retry on next start")),
                }
            });
            scanner::set_sub_langs_options(st.settings().subs_skip_if_audio);
            app.manage(st);
            app.manage(update::Pending::default());
            app.manage(update::Ready::default());
            app.manage(watch::Watchers::default());
            rewatch(app.handle());
            // copies coupées net (appli arrêtée en plein déplacement) : effacées en arrière-plan
            util::parts_init(&app.state::<AppState>().dir);
            std::thread::spawn(util::parts_clean);
            // corbeille : ce qui a plus de 7 jours est effacé pour de bon (en arrière-plan)
            let roots: Vec<PathBuf> = app.state::<AppState>().snapshot().libraries.iter().map(|l| PathBuf::from(&l.path)).collect();
            std::thread::spawn(move || {
                for r in roots {
                    trash::empty(&r, Some(trash::KEEP_DAYS));
                }
            });
            Ok(())
        })
        // à la fermeture : une mise à jour déjà téléchargée s'installe en silence
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // des fichiers sont en train de bouger (corbeille, renommage, copie vers un autre espace du NAS) :
                // la page affiche « Attendre / Arrêter et fermer » ; « Arrêter et fermer » arrête proprement
                // le déplacement puis ferme l'appli (stop_and_close)
                let st = window.state::<AppState>();
                if st.is_moving() && !st.close_ok.load(std::sync::atomic::Ordering::SeqCst) {
                    api.prevent_close();
                    let status = st.move_status.locked().clone().unwrap_or_default();
                    let _ = window.app_handle().emit("close-blocked", status);
                    return;
                }
                let ready = window.state::<update::Ready>();
                if update::is_ready(&ready) {
                    let _ = update::apply(&ready, false);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            save_settings,
            add_library,
            remove_library,
            scan,
            match_items,
            search_tmdb,
            set_match,
            confirm_match,
            set_audio_lang,
            unmatch,
            generate,
            preview_rename,
            needs_rename,
            apply_rename,
            cancel_move,
            stop_and_close,
            can_undo,
            undo_rename,
            analyze_sagas,
            saga_plan,
            missing_films,
            get_cache,
            analyze_quality,
            check_update,
            install_update,
            download_update,
            apply_update,
            needs_genre,
            needs_inbox,
            preview_inbox,
            inbox_libraries,
            set_library_inbox,
            find_duplicates,
            undo_entry,
            history_list,
            history_clear,
            diag_path,
            ytdlp_available,
            trailer_info,
            allow_trailer,
            test_player,
            plex_pin_start,
            jellyfin_login,
            jellyfin_qc_start,
            jellyfin_qc_check,
            plex_pin_check,
            plex_servers,
            notify_player,
            play_file,
            download_trailer,
            save_edits,
            image_choices,
            set_image,
            episode_thumb,
            undo_delete,
            can_undo_delete,
            trash_info,
            empty_trash,
            delete_items,
            disk_space,
            delete_duplicates,
            preview_genre,
            move_targets,
            fill_genres,
            preview_move,
            missing_episodes,
            test_tmdb,
            builtin_keys,
            report_info,
            send_report,
            export_settings,
            import_settings,
            test_omdb,
            test_fanart,
            test_opensubtitles,
            ffmpeg_available
        ])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de MediaManager");
}
