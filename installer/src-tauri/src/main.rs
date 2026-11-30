// Installateur moderne de MediaManager : interface sur mesure, installation silencieuse en arrière-plan.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Serialize;
use std::path::PathBuf;
use std::process::Command;

static SETUP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/setup.exe"));
const VERSION: &str = env!("MM_VERSION");
const NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Dossier d'installation par défaut (installation silencieuse « utilisateur courant »).
fn install_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("MediaManager")
}

/// Dossier où l'appli est vraiment installée : celui noté par l'installateur d'origine dans le registre
/// (une ancienne installation a pu choisir un autre dossier, que l'installation silencieuse réutilise),
/// sinon le dossier par défaut.
fn app_dir() -> PathBuf {
    reg_get("InstallLocation")
        .map(|v| PathBuf::from(v.trim().trim_matches('"')))
        .filter(|p| p.is_absolute() && p.join(APP_EXE).is_file())
        .unwrap_or_else(install_dir)
}

const APP_EXE: &str = "mediamanager.exe";
const UNINSTALLER: &str = "Desinstaller MediaManager.exe";

fn installed_exe() -> PathBuf {
    app_dir().join(APP_EXE)
}

/// Notre désinstalleur (cet exécutable, copié à côté de l'appli) : même style que l'installateur.
fn uninstaller_exe() -> PathBuf {
    app_dir().join(UNINSTALLER)
}

/// Fichiers posés par l'installation (NSIS : l'appli + uninstall.exe ; mise à jour directe : .old/.new).
/// Notre désinstalleur n'y est pas : encore ouvert, il s'efface lui-même à la fermeture.
const KNOWN_FILES: [&str; 4] = [APP_EXE, "uninstall.exe", "mediamanager.exe.old", "mediamanager.exe.new"];

/// Restes à effacer après la désinstallation : seulement nos fichiers connus, dans un dossier complet
/// (jamais un dossier relatif ni la racine d'un disque). Le dossier n'est jamais vidé en entier.
fn leftovers(dir: &std::path::Path) -> Vec<PathBuf> {
    if !dir.is_absolute() || dir.parent().is_none() {
        return vec![];
    }
    KNOWN_FILES.iter().map(|f| dir.join(f)).collect()
}

/// Nom de dossier temporaire tiré au hasard (clés aléatoires du hachage de la bibliothèque standard).
fn random_name(prefix: &str) -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.write_u32(std::process::id());
    format!("{prefix}-{:016x}", h.finish())
}

/// Nouveau dossier temporaire, nom au hasard, créé par nous (échec s'il existe déjà : jamais un dossier préparé par un autre).
fn fresh_temp_dir(prefix: &str) -> std::io::Result<PathBuf> {
    let mut last = None;
    for _ in 0..8 {
        let dir = std::env::temp_dir().join(random_name(prefix));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("dossier temporaire")))
}

const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\MediaManager";

/// Valeur texte de notre clé de désinstallation (sortie de « reg query »).
fn reg_get(name: &str) -> Option<String> {
    let o = hidden("reg").args(["query", UNINSTALL_KEY, "/v", name]).output().ok()?;
    parse_reg_value(&String::from_utf8_lossy(&o.stdout), name)
}

/// « ␣␣␣␣InstallLocation␣␣␣␣REG_SZ␣␣␣␣C:\…\MediaManager » → « C:\…\MediaManager »
fn parse_reg_value(out: &str, name: &str) -> Option<String> {
    out.lines().find_map(|l| {
        let l = l.trim_start();
        let rest = l.strip_prefix(name)?;
        let (_, v) = rest.split_once("REG_SZ").or_else(|| rest.split_once("REG_EXPAND_SZ"))?;
        Some(v.trim().to_string()).filter(|v| !v.is_empty())
    })
}

fn hidden(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(program);
    #[cfg(windows)]
    c.creation_flags(NO_WINDOW);
    c
}

fn reg_set(name: &str, value: &str) {
    let _ = hidden("reg").args(["add", UNINSTALL_KEY, "/v", name, "/t", "REG_SZ", "/d", value, "/f"]).output();
}

/// Lancé avec « --uninstall » (depuis Paramètres → Applications de Windows) ?
fn uninstall_mode() -> bool {
    std::env::args().any(|a| a.eq_ignore_ascii_case("--uninstall"))
}

fn close_app() {
    if is_running() {
        let _ = hidden("taskkill").args(["/IM", "mediamanager.exe", "/F"]).output();
        std::thread::sleep(std::time::Duration::from_millis(800));
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Info {
    version: String,
    /// "install" ou "uninstall"
    mode: String,
    installed: bool,
    size_mb: f64,
    running: bool,
}

fn is_running() -> bool {
    hidden("tasklist")
        .args(["/FI", "IMAGENAME eq mediamanager.exe", "/NH"])
        .output().map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains("mediamanager.exe")).unwrap_or(false)
}

#[tauri::command]
fn info() -> Info {
    Info { version: VERSION.into(), mode: if uninstall_mode() { "uninstall".into() } else { "install".into() }, installed: installed_exe().exists(), size_mb: (SETUP.len() as f64 / 1e5).round() / 10.0, running: is_running() }
}

/// Ferme MediaManager s'il est ouvert, puis lance l'installateur intégré en mode silencieux.
#[tauri::command]
async fn install() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(|| {
        close_app();
        let dir = fresh_temp_dir("mediamanager-setup").map_err(|e| e.to_string())?;
        let setup = dir.join("MediaManager-setup.exe");
        if let Err(e) = std::fs::write(&setup, SETUP) {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(format!("Écriture impossible : {e}"));
        }
        let status = hidden(&setup).arg("/S").status().map_err(|e| format!("Lancement impossible : {e}"));
        let _ = std::fs::remove_dir_all(&dir);
        let status = status?;
        if status.success() && installed_exe().exists() {
            // Windows (Paramètres → Applications) ouvrira notre désinstalleur, au même style que l'installateur
            if let Ok(me) = std::env::current_exe() {
                if std::fs::copy(&me, uninstaller_exe()).is_ok() {
                    reg_set("UninstallString", &format!("\"{}\" --uninstall", uninstaller_exe().display()));
                }
            }
            reg_set("DisplayVersion", VERSION);
            reg_set("Publisher", "MediaManager");
            Ok(())
        } else {
            Err(format!("L'installation n'a pas abouti (code {}).", status.code().unwrap_or(-1)))
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Désinstalle : ferme l'appli, lance le désinstalleur d'origine sans fenêtre, efface au besoin les réglages
/// et la bibliothèque de l'appli (jamais les films), puis se supprime lui-même à la fermeture.
#[tauri::command]
async fn uninstall(delete_data: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        close_app();
        let dir = app_dir();
        let nsis = dir.join("uninstall.exe");
        if nsis.exists() {
            // « _?= » : s'exécute sur place et attend la fin (sinon il se relance ailleurs et rend la main tout de suite)
            let mut c = hidden(&nsis);
            // « _?= » doit être écrit tel quel (sans guillemets ajoutés), en dernier
            #[cfg(windows)]
            c.raw_arg(format!("/S _?={}", dir.display()));
            let st = c.status().map_err(|e| e.to_string())?;
            if !st.success() {
                return Err(format!("La désinstallation n'a pas abouti · Uninstall failed ({})", st.code().unwrap_or(-1)));
            }
        }
        let _ = hidden("reg").args(["delete", UNINSTALL_KEY, "/f"]).output();
        if delete_data {
            for base in ["APPDATA", "LOCALAPPDATA"] {
                // variable absente ou vide : jamais un dossier relatif au dossier courant
                if let Some(b) = std::env::var_os(base).map(PathBuf::from).filter(|b| b.is_absolute()) {
                    let _ = std::fs::remove_dir_all(b.join("com.mediamanager.desktop"));
                }
            }
        }
        // restes de l'appli : seulement nos fichiers (jamais ce qu'un dossier choisi à la main contiendrait d'autre),
        // puis le dossier s'il est vide (sinon il reste, avec ce qu'il contient)
        for p in leftovers(&dir) {
            let _ = std::fs::remove_file(&p);
        }
        let _ = std::fs::remove_dir(&dir);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Le désinstalleur se supprime une fois fermé (un programme ouvert ne peut pas s'effacer lui-même).
fn remove_self_later() {
    let Ok(me) = std::env::current_exe() else { return };
    // seulement la copie « Desinstaller MediaManager.exe » posée à côté de l'appli (jamais l'installateur téléchargé)
    if !me.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(UNINSTALLER)) {
        return;
    }
    let Some(dir) = me.parent().map(PathBuf::from) else { return };
    let mut c = hidden("cmd");
    // écrit tel quel : cmd.exe ne comprend pas les \" qu'ajouterait args()
    #[cfg(windows)]
    c.raw_arg(format!("/C ping 127.0.0.1 -n 3 > nul & del /f /q \"{}\" & rmdir \"{}\"", me.display(), dir.display()));
    let _ = c.spawn();
}

#[tauri::command]
fn launch() -> Result<(), String> {
    hidden(installed_exe()).spawn().map(|_| ()).map_err(|e| format!("Impossible d'ouvrir MediaManager : {e}"))
}

// ───────────── WebView2 : le moteur d'affichage de Microsoft (Edge) ─────────────
// Présent d'office sur Windows 11 et sur presque tous les Windows 10 à jour. L'installateur et l'appli
// en ont besoin pour afficher leur fenêtre : s'il manque, on l'installe AVANT d'ouvrir la fenêtre.

/// Identifiant de WebView2 chez Microsoft (même valeur pour tous les PC).
const WEBVIEW2_ID: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
/// Petit installateur officiel de Microsoft (~2 Mo), qui télécharge la bonne version pour le PC.
const WEBVIEW2_URL: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

/// Version de WebView2 lue dans une sortie de « reg query … /v pv » : absente, vide ou « 0.0.0.0 » = pas installé.
fn webview2_version(out: &str) -> Option<String> {
    parse_reg_value(out, "pv").filter(|v| !v.is_empty() && v != "0.0.0.0")
}

fn webview2_installed() -> bool {
    [
        format!(r"HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_ID}"),
        format!(r"HKLM\SOFTWARE\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_ID}"),
        format!(r"HKCU\Software\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_ID}"),
    ]
    .iter()
    .any(|key| {
        hidden("reg").args(["query", key, "/v", "pv"]).output().ok().and_then(|o| webview2_version(&String::from_utf8_lossy(&o.stdout))).is_some()
    })
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, kind: u32) -> i32;
}

/// Petite fenêtre Windows classique (elle marche même sans WebView2). Renvoie true si OK est choisi.
fn message(text: &str, ok_cancel: bool, error: bool) -> bool {
    #[cfg(windows)]
    {
        let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let kind = if ok_cancel { 0x1 } else { 0x0 } | if error { 0x10 } else { 0x40 };
        // 1 = OK
        unsafe { MessageBoxW(0, w(text).as_ptr(), w("Installer MediaManager").as_ptr(), kind) == 1 }
    }
    #[cfg(not(windows))]
    {
        let _ = (text, ok_cancel, error);
        true
    }
}

/// Télécharge l'installateur officiel de WebView2 (curl est intégré à Windows 10 et 11, PowerShell en secours)
/// dans un dossier neuf au nom tiré au hasard. Renvoie (dossier, installateur).
fn download_webview2() -> Option<(PathBuf, PathBuf)> {
    let dir = fresh_temp_dir("mediamanager-webview2").ok()?;
    let dest = dir.join("MicrosoftEdgeWebview2Setup.exe");
    let ok = hidden("curl.exe").args(["-L", "-s", "-f", "-o"]).arg(&dest).arg(WEBVIEW2_URL).status().is_ok_and(|s| s.success());
    if !ok {
        // chemin et adresse passés par variables d'environnement : aucun guillemet à échapper
        let ps = "[Net.ServicePointManager]::SecurityProtocol='Tls12'; Invoke-WebRequest -UseBasicParsing -Uri $env:MM_URL -OutFile $env:MM_FILE";
        let _ = hidden("powershell").args(["-NoProfile", "-Command", ps]).env("MM_URL", WEBVIEW2_URL).env("MM_FILE", &dest).status();
    }
    if dest.metadata().is_ok_and(|m| m.len() > 100_000) && signed_by_microsoft(&dest) {
        return Some((dir, dest));
    }
    let _ = std::fs::remove_dir_all(&dir);
    None
}

/// Signature Authenticode valide, au nom de Microsoft Corporation : rien d'autre n'est lancé.
fn signed_by_microsoft(file: &std::path::Path) -> bool {
    let ps = "$s = Get-AuthenticodeSignature -LiteralPath $env:MM_FILE; if ($s.Status -eq 'Valid' -and $s.SignerCertificate.Subject -like '*Microsoft Corporation*') { exit 0 } else { exit 1 }";
    hidden("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", ps]).env("MM_FILE", file).status().is_ok_and(|s| s.success())
}

/// Vérifie WebView2 avant d'ouvrir la fenêtre. false : impossible de continuer (message déjà affiché).
fn ensure_webview2() -> bool {
    if webview2_installed() {
        return true;
    }
    if !message(
        "MediaManager a besoin d'un composant gratuit de Microsoft qui manque sur ce PC : WebView2 (le moteur d'affichage d'Edge).\n\nIl va être téléchargé et installé maintenant (environ 1 minute). Windows peut te demander une autorisation.",
        true,
        false,
    ) {
        return false;
    }
    match download_webview2() {
        // « /install » : installation avec la petite fenêtre de progression de Microsoft
        Some((dir, setup)) => {
            let _ = Command::new(&setup).arg("/install").status();
            let _ = std::fs::remove_dir_all(&dir);
        }
        None => {
            message("Le téléchargement de WebView2 n'a pas abouti. Vérifie ta connexion Internet, puis relance l'installateur.\n\nTu peux aussi l'installer toi-même : cherche « WebView2 Microsoft » sur Internet.", false, true);
            return false;
        }
    }
    if webview2_installed() {
        return true;
    }
    message("WebView2 n'a pas pu être installé. Relance l'installateur, ou installe WebView2 depuis le site de Microsoft (cherche « WebView2 Microsoft »).", false, true);
    false
}

fn main() {
    // la désinstallation ne vérifie rien : l'appli installée avait forcément ce qu'il faut
    if !uninstall_mode() && !ensure_webview2() {
        return;
    }
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![info, install, uninstall, launch])
        .build(tauri::generate_context!())
        .expect("erreur au lancement de l'installateur")
        .run(|_, e| {
            if let tauri::RunEvent::Exit = e {
                // « rmdir » sans /s : le dossier n'est enlevé que s'il est vide
                if uninstall_mode() && !installed_exe().exists() {
                    remove_self_later();
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webview2_is_detected_from_the_registry() {
        let ok = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}\r\n    pv    REG_SZ    131.0.2903.70\r\n\r\n";
        assert_eq!(webview2_version(ok).as_deref(), Some("131.0.2903.70"));
        assert_eq!(webview2_version(&ok.replace("131.0.2903.70", "0.0.0.0")), None, "désinstallé : Microsoft laisse 0.0.0.0");
        assert_eq!(webview2_version("ERREUR : clé introuvable"), None);
    }

    #[test]
    fn registry_value_is_read() {
        let out = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\MediaManager\r\n    InstallLocation    REG_SZ    \"D:\\Apps\\MediaManager\"\r\n\r\n";
        assert_eq!(parse_reg_value(out, "InstallLocation").as_deref(), Some(r#""D:\Apps\MediaManager""#));
        assert_eq!(parse_reg_value(out, "DisplayVersion"), None);
        assert_eq!(parse_reg_value("ERREUR : valeur introuvable", "InstallLocation"), None);
    }

    #[test]
    fn only_known_files_are_removed() {
        let dir = std::path::Path::new(r"C:\Users\a\AppData\Local\MediaManager");
        let files = leftovers(dir);
        assert!(files.contains(&dir.join("mediamanager.exe")));
        assert!(files.contains(&dir.join("uninstall.exe")));
        assert!(files.iter().all(|f| f.parent() == Some(dir)), "jamais hors du dossier");
        assert!(!files.contains(&dir.join(UNINSTALLER)), "le désinstalleur ouvert s'efface lui-même");
        // un dossier choisi à la main garde tout le reste
        assert!(leftovers(std::path::Path::new(r"C:\Users\a\Desktop")).iter().all(|f| KNOWN_FILES.iter().any(|k| f.ends_with(k))));
        assert!(leftovers(std::path::Path::new("MediaManager")).is_empty(), "chemin relatif");
        assert!(leftovers(std::path::Path::new(r"C:\")).is_empty(), "racine d'un disque");
    }

    #[test]
    fn temp_dirs_are_fresh_and_random() {
        let a = fresh_temp_dir("mm-test").unwrap();
        let b = fresh_temp_dir("mm-test").unwrap();
        assert_ne!(a, b);
        assert!(std::fs::create_dir(&a).is_err(), "déjà créé : refusé");
        let _ = std::fs::remove_dir(&a);
        let _ = std::fs::remove_dir(&b);
    }
}
