//! Mise à jour automatique depuis le dépôt GitHub officiel (public), versions signées.
//! Les fichiers de mise à jour sont dans une branche à part (« mises-a-jour ») : la page des versions
//! ne montre que l'installateur. Aucun jeton n'est nécessaire.
use crate::models::Settings;
use anyhow::{anyhow, Result};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Branche des fichiers de mise à jour : latest.json, mediamanager.exe et sa signature, installateur classique.
const UPDATES_RAW: &str = "https://raw.githubusercontent.com/dev-webxdev/mediamanager/mises-a-jour/";

/// Client réseau avec délais : une connexion bloquée ne fige jamais la mise à jour.
fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .unwrap_or_default()
}
const UA: &str = "MediaManager-updater";

/// Mise à jour trouvée, en attente d'installation
#[derive(Default)]
pub struct Pending(pub Mutex<Option<Update>>);

/// Installateur déjà téléchargé (en mémoire), prêt à être appliqué à la fermeture
#[derive(Default)]
pub struct Ready(pub Mutex<Option<(Update, Vec<u8>)>>);

/// Nouvel exe publié avec la version (remplacement direct, sans installateur) :
/// Smart App Control bloque souvent l'installateur téléchargé, jamais l'appli elle-même.
#[derive(Clone)]
struct ExeAsset {
    url: String,
    sig_url: String,
    token: String,
    pubkey: String,
}
static EXE: Mutex<Option<ExeAsset>> = Mutex::new(None);
static EXE_BYTES: Mutex<Option<Vec<u8>>> = Mutex::new(None);

async fn fetch(http: &reqwest::Client, url: &str, token: &str) -> Result<Vec<u8>> {
    let mut req = http.get(url);
    if !token.is_empty() {
        req = req.bearer_auth(token);
    }
    Ok(req
        .header("User-Agent", UA)
        .header("Accept", "application/octet-stream")
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?
        .to_vec())
}

/// Vérifie la signature (même clé et même format que les mises à jour Tauri).
fn verify(data: &[u8], sig_b64: &str, pubkey_b64: &str) -> Result<()> {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let pk = String::from_utf8(b64.decode(pubkey_b64.trim())?)?;
    let pk = minisign_verify::PublicKey::decode(&pk).map_err(|e| anyhow!("{}", tr!("clé publique : {e}", "public key: {e}")))?;
    let sig = String::from_utf8(b64.decode(sig_b64.trim())?)?;
    let sig = minisign_verify::Signature::decode(&sig).map_err(|e| anyhow!("{}", tr!("signature : {e}", "signature: {e}")))?;
    pk.verify(data, &sig, true).map_err(|e| anyhow!("{}", tr!("signature invalide : {e}", "invalid signature: {e}")))?;
    Ok(())
}

async fn download_exe(a: &ExeAsset) -> Result<Vec<u8>> {
    let http = http_client();
    let sig = String::from_utf8(fetch(&http, &a.sig_url, &a.token).await?)?;
    let bytes = fetch(&http, &a.url, &a.token).await?;
    verify(&bytes, &sig, &a.pubkey)?;
    Ok(bytes)
}

/// Télécharge la mise à jour trouvée, en arrière-plan, sans rien interrompre.
pub async fn download(pending: &Pending, ready: &Ready) -> Result<()> {
    let u = pending.0.lock().unwrap().take().ok_or_else(|| anyhow!("{}", tr!("aucune mise à jour en attente", "no pending update")))?;
    let asset = EXE.lock().unwrap().clone();
    if let Some(a) = asset {
        if let Ok(bytes) = download_exe(&a).await {
            *EXE_BYTES.lock().unwrap() = Some(bytes);
            *ready.0.lock().unwrap() = Some((u, vec![]));
            return Ok(());
        }
    }
    match u.download(|_, _| {}, || {}).await {
        Ok(bytes) => {
            // un ancien exe téléchargé ne doit pas passer avant cet installateur
            *EXE_BYTES.lock().unwrap() = None;
            *ready.0.lock().unwrap() = Some((u, bytes));
            Ok(())
        }
        Err(e) => {
            // téléchargement raté (réseau) : la mise à jour reste en attente pour un nouvel essai
            pending.0.lock().unwrap().get_or_insert(u);
            Err(e.into())
        }
    }
}

/// Remplace l'exe en cours d'exécution (Windows autorise à renommer un exe lancé).
fn swap_exe(bytes: &[u8]) -> Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    let new = exe.with_extension("exe.new");
    let old = exe.with_extension("exe.old");
    std::fs::write(&new, bytes)?;
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old)?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(e.into());
    }
    Ok(exe)
}

/// Relance l'appli une seconde après sa fermeture.
fn spawn_delayed(exe: &std::path::Path) {
    let exe = exe.to_string_lossy().replace('\'', "''");
    let script = format!("Start-Sleep -Milliseconds 1200; Start-Process -FilePath '{exe}'");
    let mut c = std::process::Command::new("powershell");
    c.args(["-NoProfile", "-WindowStyle", "Hidden", "-ExecutionPolicy", "Bypass", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000 | 0x0000_0200);
    }
    let _ = c.spawn();
}

pub fn is_ready(ready: &Ready) -> bool {
    ready.0.lock().unwrap().is_some()
}

/// Installe la mise à jour téléchargée, en silence (pas de fenêtre d'installation).
/// Sous Windows l'appli se ferme ; `restart` la relance automatiquement une fois l'installation finie.
pub fn apply(ready: &Ready, restart: bool) -> Result<()> {
    let Some((u, bytes)) = ready.0.lock().unwrap().take() else { return Ok(()) };
    let exe_bytes = EXE_BYTES.lock().unwrap().take();
    if let Some(new) = exe_bytes {
        let exe = swap_exe(&new)?;
        if restart {
            spawn_delayed(&exe);
        }
        std::process::exit(0);
    }
    if bytes.is_empty() {
        // rien à installer (exe déjà appliqué ou perdu) : jamais un installateur vide
        return Err(anyhow!("{}", tr!("mise à jour à télécharger de nouveau", "update must be downloaded again")));
    }
    if restart {
        spawn_relauncher();
    }
    u.install(bytes)?;
    Ok(())
}

/// Petit programme invisible qui attend que l'installateur ait remplacé l'appli, puis la relance.
fn spawn_relauncher() {
    let Ok(exe) = std::env::current_exe() else { return };
    let exe = exe.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$exe='{exe}'; $t0=(Get-Item -LiteralPath $exe).LastWriteTime; for($i=0;$i -lt 180;$i++){{ Start-Sleep -Milliseconds 700; try {{ if ((Get-Item -LiteralPath $exe).LastWriteTime -ne $t0) {{ Start-Sleep 2; Start-Process -FilePath $exe; break }} }} catch {{}} }}"
    );
    let mut c = std::process::Command::new("powershell");
    c.args(["-NoProfile", "-WindowStyle", "Hidden", "-ExecutionPolicy", "Bypass", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP : survit à la fermeture de l'appli
        c.creation_flags(0x0800_0000 | 0x0000_0200);
    }
    let _ = c.spawn();
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateMeta {
    pub version: String,
    pub current: String,
    pub notes: String,
}

fn gh_token() -> Option<String> {
    let candidates = [r"C:\Program Files\GitHub CLI\gh.exe", "gh"];
    for exe in candidates {
        let mut c = std::process::Command::new(exe);
        c.args(["auth", "token"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        if let Ok(out) = c.output() {
            let t = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if out.status.success() && !t.is_empty() {
                return Some(t);
            }
        }
    }
    None
}

/// Jeton GitHub facultatif (Réglages, ou connexion GitHub CLI du PC) : vide sinon.
pub fn token(st: &Settings) -> String {
    let t = st.github_token.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    gh_token().unwrap_or_default()
}

/// L'appli a été installée par le Microsoft Store (paquet MSIX, dossier « WindowsApps ») :
/// c'est le Store qui la met à jour, elle ne doit pas se remplacer elle-même.
pub fn from_store() -> bool {
    std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase().contains(r"\windowsapps\")).unwrap_or(false)
}

pub async fn check(app: &AppHandle, st: &Settings, pending: &Pending) -> Result<Option<UpdateMeta>> {
    if from_store() {
        return Ok(None);
    }
    // « gh auth token » lance un programme : hors du fil asynchrone
    let st2 = st.clone();
    let token = tauri::async_runtime::spawn_blocking(move || token(&st2)).await.unwrap_or_default();
    // ancien exe gardé par la dernière mise à jour : plus utile
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("exe.old"));
    }
    let url = format!("{UPDATES_RAW}latest.json");
    let pubkey = app.config().plugins.0.get("updater").and_then(|u| u["pubkey"].as_str()).unwrap_or_default().to_string();
    *EXE.lock().unwrap() = (!pubkey.is_empty()).then(|| ExeAsset {
        url: format!("{UPDATES_RAW}mediamanager.exe"),
        sig_url: format!("{UPDATES_RAW}mediamanager.exe.sig"),
        token: token.clone(),
        pubkey,
    });
    // les mêmes en-têtes servent à lire latest.json ET à télécharger l'installateur 
    let mut builder = app.updater_builder().endpoints(vec![Url::parse(&url)?])?;
    if !token.is_empty() {
        builder = builder.header("Authorization", format!("Bearer {token}"))?;
    }
    let updater = builder
        .header("Accept", "application/octet-stream")?
        .header("User-Agent", UA)?
        .build()?;
    let Some(u) = updater.check().await? else { return Ok(None) };
    let meta = UpdateMeta { version: u.version.clone(), current: u.current_version.clone(), notes: u.body.clone().unwrap_or_default() };
    *pending.0.lock().unwrap() = Some(u);
    Ok(Some(meta))
}
