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
    /// signature fournie par latest.json (« mm_exe ») ; sinon lue à côté de l'exe (anciennes versions)
    sig: Option<String>,
    sig_url: String,
    /// nom de fichier attendu dans la signature (« file:… ») : jamais l'exe d'une autre version
    file: String,
    /// version attendue dans la signature (« version:… »), vide = pas vérifiée
    version: String,
    pubkey: String,
}
static EXE: Mutex<Option<ExeAsset>> = Mutex::new(None);
static EXE_BYTES: Mutex<Option<Vec<u8>>> = Mutex::new(None);

async fn fetch(http: &reqwest::Client, url: &str) -> Result<Vec<u8>> {
    Ok(http
        .get(url)
        .header("User-Agent", UA)
        .header("Accept", "application/octet-stream")
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?
        .to_vec())
}

/// Valeur d'un champ du commentaire signé : « timestamp:…<TAB>file:NOM<TAB>version:X ».
fn comment_field<'a>(comment: &'a str, key: &str) -> Option<&'a str> {
    comment.split('\t').find_map(|p| p.trim().strip_prefix(key)?.strip_prefix(':'))
}

/// Le fichier signé est bien celui attendu (nom, et version si la signature en porte une).
fn check_comment(comment: &str, file: &str, version: &str) -> Result<()> {
    if !comment_field(comment, "file").is_some_and(|f| f.eq_ignore_ascii_case(file)) {
        return Err(anyhow!("{}", tr!("fichier signé inattendu (attendu : {file})", "unexpected signed file (expected: {file})")));
    }
    if let Some(v) = comment_field(comment, "version") {
        if !version.is_empty() && v != version {
            return Err(anyhow!("{}", tr!("version signée inattendue : {v}", "unexpected signed version: {v}")));
        }
    }
    Ok(())
}

/// Vérifie la signature (même clé et même format que les mises à jour Tauri), puis le nom du fichier
/// signé : un exe d'une autre version (cache, retour en arrière) est refusé.
fn verify(data: &[u8], sig_b64: &str, pubkey_b64: &str, file: &str, version: &str) -> Result<()> {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let pk = String::from_utf8(b64.decode(pubkey_b64.trim())?)?;
    let pk = minisign_verify::PublicKey::decode(&pk).map_err(|e| anyhow!("{}", tr!("clé publique : {e}", "public key: {e}")))?;
    let sig = String::from_utf8(b64.decode(sig_b64.trim())?)?;
    let sig = minisign_verify::Signature::decode(&sig).map_err(|e| anyhow!("{}", tr!("signature : {e}", "signature: {e}")))?;
    pk.verify(data, &sig, true).map_err(|e| anyhow!("{}", tr!("signature invalide : {e}", "invalid signature: {e}")))?;
    check_comment(sig.trusted_comment(), file, version)
}

async fn download_exe(a: &ExeAsset) -> Result<Vec<u8>> {
    let http = http_client();
    let sig = match &a.sig {
        Some(s) => s.clone(),
        None => String::from_utf8(fetch(&http, &a.sig_url).await?)?,
    };
    let bytes = fetch(&http, &a.url).await?;
    verify(&bytes, &sig, &a.pubkey, &a.file, &a.version)?;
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
/// En cas d'échec, l'exe d'origine reste en place et le « .exe.new » est effacé.
fn swap_exe(bytes: &[u8]) -> Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    let new = exe.with_extension("exe.new");
    let old = exe.with_extension("exe.old");
    let res = (|| -> Result<()> {
        std::fs::write(&new, bytes)?;
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&exe, &old)?;
        if let Err(e) = std::fs::rename(&new, &exe) {
            let _ = std::fs::rename(&old, &exe);
            return Err(e.into());
        }
        Ok(())
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_file(&new);
        return Err(e);
    }
    Ok(exe)
}

/// Commande sans fenêtre ; `detached` : elle survit à la fermeture de l'appli.
fn hidden(program: &str, detached: bool) -> std::process::Command {
    let mut c = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW (+ CREATE_NEW_PROCESS_GROUP)
        c.creation_flags(if detached { 0x0800_0000 | 0x0000_0200 } else { 0x0800_0000 });
    }
    #[cfg(not(windows))]
    let _ = detached;
    c
}

/// Lance un petit script PowerShell invisible, détaché de l'appli.
fn spawn_powershell(script: &str) {
    let _ = hidden("powershell", true)
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-ExecutionPolicy", "Bypass", "-Command", script])
        .spawn();
}

/// Relance l'appli une seconde après sa fermeture.
fn spawn_delayed(exe: &std::path::Path) {
    let exe = exe.to_string_lossy().replace('\'', "''");
    spawn_powershell(&format!("Start-Sleep -Milliseconds 1200; Start-Process -FilePath '{exe}'"));
}

/// Paramètres → Applications affiche la bonne version après un remplacement direct de l'exe
/// (seulement si l'appli est installée : jamais de clé créée pour une copie portable).
fn set_display_version(version: &str) {
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\MediaManager";
    let installed = hidden("reg", false).args(["query", KEY]).output().is_ok_and(|o| o.status.success());
    if installed {
        let _ = hidden("reg", false).args(["add", KEY, "/v", "DisplayVersion", "/t", "REG_SZ", "/d", version, "/f"]).output();
    }
}

pub fn is_ready(ready: &Ready) -> bool {
    ready.0.lock().unwrap().is_some()
}

/// Installe la mise à jour téléchargée, en silence (pas de fenêtre d'installation).
/// Sous Windows l'appli se ferme ; `restart` la relance automatiquement une fois l'installation finie.
pub fn apply(ready: &Ready, restart: bool) -> Result<()> {
    let Some((u, mut bytes)) = ready.0.lock().unwrap().take() else { return Ok(()) };
    let exe_bytes = EXE_BYTES.lock().unwrap().take();
    if let Some(new) = exe_bytes {
        match swap_exe(&new) {
            Ok(exe) => {
                set_display_version(&u.version);
                if restart {
                    spawn_delayed(&exe);
                }
                std::process::exit(0);
            }
            // remplacement impossible (droits, antivirus…) : la mise à jour passe par l'installateur classique
            Err(_) => bytes = tauri::async_runtime::block_on(u.download(|_, _| {}, || {}))?,
        }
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
    spawn_powershell(&format!(
        "$exe='{exe}'; $t0=(Get-Item -LiteralPath $exe).LastWriteTime; for($i=0;$i -lt 180;$i++){{ Start-Sleep -Milliseconds 700; try {{ if ((Get-Item -LiteralPath $exe).LastWriteTime -ne $t0) {{ Start-Sleep 2; Start-Process -FilePath $exe; break }} }} catch {{}} }}"
    ));
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateMeta {
    pub version: String,
    pub current: String,
    pub notes: String,
}

/// L'appli a été installée par le Microsoft Store (paquet MSIX, dossier « WindowsApps ») :
/// c'est le Store qui la met à jour, elle ne doit pas se remplacer elle-même.
pub fn from_store() -> bool {
    std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase().contains(r"\windowsapps\")).unwrap_or(false)
}

/// Exe de la version annoncée : champ « mm_exe » de latest.json (nom versionné, signature incluse),
/// sinon les noms fixes (ceux que lisent aussi les versions 1.0.0 à 1.0.3).
fn exe_asset(raw: &serde_json::Value, version: &str, pubkey: String) -> ExeAsset {
    let mm = &raw["mm_exe"];
    let url = mm["url"].as_str().filter(|u| u.to_ascii_lowercase().starts_with(UPDATES_RAW));
    let sig = mm["signature"].as_str().filter(|s| !s.trim().is_empty());
    match (url, sig) {
        (Some(url), Some(sig)) => ExeAsset {
            url: url.to_string(),
            sig: Some(sig.to_string()),
            sig_url: String::new(),
            file: url.rsplit('/').next().unwrap_or_default().to_string(),
            version: version.to_string(),
            pubkey,
        },
        _ => ExeAsset {
            url: format!("{UPDATES_RAW}mediamanager.exe"),
            sig: None,
            sig_url: format!("{UPDATES_RAW}mediamanager.exe.sig"),
            file: "mediamanager.exe".into(),
            version: String::new(),
            pubkey,
        },
    }
}

/// `_st` : plus utilisé (dépôt public, aucun jeton envoyé), gardé pour l'appelant.
pub async fn check(app: &AppHandle, _st: &Settings, pending: &Pending) -> Result<Option<UpdateMeta>> {
    if from_store() {
        return Ok(None);
    }
    // restes de la dernière mise à jour : plus utiles
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("exe.old"));
        let _ = std::fs::remove_file(exe.with_extension("exe.new"));
    }
    let url = format!("{UPDATES_RAW}latest.json");
    let pubkey = app.config().plugins.0.get("updater").and_then(|u| u["pubkey"].as_str()).unwrap_or_default().to_string();
    let updater = app
        .updater_builder()
        .endpoints(vec![Url::parse(&url)?])?
        .header("Accept", "application/octet-stream")?
        .header("User-Agent", UA)?
        .build()?;
    let Some(u) = updater.check().await? else { return Ok(None) };
    *EXE.lock().unwrap() = (!pubkey.is_empty()).then(|| exe_asset(&u.raw_json, &u.version, pubkey));
    let meta = UpdateMeta { version: u.version.clone(), current: u.current_version.clone(), notes: u.body.clone().unwrap_or_default() };
    *pending.0.lock().unwrap() = Some(u);
    Ok(Some(meta))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_file_name_and_version_are_checked() {
        let c = "timestamp:1796042824\tfile:mediamanager_1.0.4.exe\tversion:1.0.4";
        assert!(check_comment(c, "mediamanager_1.0.4.exe", "1.0.4").is_ok());
        assert!(check_comment(c, "mediamanager_1.0.3.exe", "1.0.4").is_err(), "autre exe");
        assert!(check_comment(c, "mediamanager_1.0.4.exe", "1.0.5").is_err(), "autre version");
        // anciennes signatures : sans version
        assert!(check_comment("timestamp:1\tfile:mediamanager.exe", "mediamanager.exe", "").is_ok());
        assert!(check_comment("timestamp:1", "mediamanager.exe", "").is_err());
    }

    #[test]
    fn exe_falls_back_to_fixed_names() {
        let a = exe_asset(&serde_json::json!({ "version": "1.0.4" }), "1.0.4", "pk".into());
        assert_eq!(a.file, "mediamanager.exe");
        assert!(a.sig.is_none());
        let raw = serde_json::json!({ "mm_exe": { "url": format!("{UPDATES_RAW}mediamanager_1.0.4.exe"), "signature": "abc" } });
        let a = exe_asset(&raw, "1.0.4", "pk".into());
        assert_eq!(a.file, "mediamanager_1.0.4.exe");
        assert_eq!(a.sig.as_deref(), Some("abc"));
        // adresse hors de la branche de mise à jour : ignorée
        let raw = serde_json::json!({ "mm_exe": { "url": "https://exemple.com/mediamanager_1.0.4.exe", "signature": "abc" } });
        assert_eq!(exe_asset(&raw, "1.0.4", "pk".into()).file, "mediamanager.exe");
    }
}
