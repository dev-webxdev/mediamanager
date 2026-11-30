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

/// Dossier qu'on peut vider sans risque après la désinstallation : chemin complet, nommé « MediaManager »,
/// et jamais un dossier de premier niveau (« C:\MediaManager » passe, « C:\ » ou un dossier relatif jamais).
fn safe_to_empty(dir: &std::path::Path) -> bool {
    dir.is_absolute()
        && dir.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("MediaManager"))
        && dir.parent().is_some()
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

fn hidden(program: &str) -> Command {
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
    let mut c = Command::new("tasklist");
    c.args(["/FI", "IMAGENAME eq mediamanager.exe", "/NH"]);
    #[cfg(windows)]
    c.creation_flags(NO_WINDOW);
    c.output().map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains("mediamanager.exe")).unwrap_or(false)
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
        let dir = std::env::temp_dir().join(format!("mediamanager-setup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let setup = dir.join("MediaManager-setup.exe");
        std::fs::write(&setup, SETUP).map_err(|e| format!("Écriture impossible : {e}"))?;
        let mut c = Command::new(&setup);
        c.arg("/S");
        #[cfg(windows)]
        c.creation_flags(NO_WINDOW);
        let status = c.status().map_err(|e| format!("Lancement impossible : {e}"));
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
            let mut c = hidden(&nsis.to_string_lossy());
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
        // restes du dossier de l'appli (sauf ce désinstalleur, encore ouvert), seulement si c'est bien
        // un dossier « MediaManager » (jamais un dossier choisi à la main qui contiendrait autre chose)
        if !safe_to_empty(&dir) {
            return Ok(());
        }
        let me = std::env::current_exe().ok();
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = e.path();
            if me.as_ref().is_some_and(|m| m.eq(&p)) {
                continue;
            }
            let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
        }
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
    let cmd = format!("ping 127.0.0.1 -n 3 > nul & del /f /q \"{}\" & rmdir \"{}\"", me.display(), dir.display());
    let _ = hidden("cmd").args(["/C", &cmd]).spawn();
}

#[tauri::command]
fn launch() -> Result<(), String> {
    Command::new(installed_exe()).spawn().map(|_| ()).map_err(|e| format!("Impossible d'ouvrir MediaManager : {e}"))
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

/// Télécharge l'installateur officiel de WebView2 (curl est intégré à Windows 10 et 11, PowerShell en secours).
fn download_webview2() -> Option<PathBuf> {
    let dest = std::env::temp_dir().join("MicrosoftEdgeWebview2Setup.exe");
    let _ = std::fs::remove_file(&dest);
    let ok = hidden("curl.exe").args(["-L", "-s", "-f", "-o"]).arg(&dest).arg(WEBVIEW2_URL).status().is_ok_and(|s| s.success());
    if !ok {
        let ps = format!("[Net.ServicePointManager]::SecurityProtocol='Tls12'; Invoke-WebRequest -UseBasicParsing -Uri '{WEBVIEW2_URL}' -OutFile '{}'", dest.display());
        let _ = hidden("powershell").args(["-NoProfile", "-Command", &ps]).status();
    }
    dest.metadata().is_ok_and(|m| m.len() > 100_000).then_some(dest)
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
        Some(setup) => {
            let _ = Command::new(&setup).arg("/install").status();
            let _ = std::fs::remove_file(&setup);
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
    fn only_a_mediamanager_folder_is_emptied() {
        assert!(safe_to_empty(std::path::Path::new(r"C:\Users\a\AppData\Local\MediaManager")));
        assert!(safe_to_empty(std::path::Path::new(r"D:\mediamanager")));
        assert!(!safe_to_empty(std::path::Path::new("MediaManager")), "chemin relatif");
        assert!(!safe_to_empty(std::path::Path::new(r"C:\Users\a\Desktop")));
        assert!(!safe_to_empty(std::path::Path::new(r"C:\")));
    }
}
