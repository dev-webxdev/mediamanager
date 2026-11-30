// Intègre l'installateur MediaManager (NSIS) dans l'exécutable.
// MM_SETUP = chemin de MediaManager_x.y.z_x64-setup.exe ; MM_VERSION = x.y.z (fournis par publier.ps1)
fn main() {
    println!("cargo:rerun-if-env-changed=MM_SETUP");
    println!("cargo:rerun-if-env-changed=MM_VERSION");
    let src = std::env::var("MM_SETUP").expect("MM_SETUP : chemin de l'installateur MediaManager à intégrer");
    println!("cargo:rerun-if-changed={src}");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("setup.exe");
    std::fs::copy(&src, &out).expect("copie de l'installateur impossible");
    let version = std::env::var("MM_VERSION").unwrap_or_else(|_| "0.0.0".into());
    println!("cargo:rustc-env=MM_VERSION={version}");
    // version du fichier (Propriétés → Détails) = MM_VERSION : fusionnée dans tauri.conf.json via TAURI_CONFIG,
    // lu par tauri_build (ressources Windows) et par generate_context! (d'où le rustc-env)
    let semver = version.split('.').count() == 3 && version.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    if semver && std::env::var_os("TAURI_CONFIG").is_none() {
        let conf = format!(r#"{{"version":"{version}"}}"#);
        std::env::set_var("TAURI_CONFIG", &conf);
        println!("cargo:rustc-env=TAURI_CONFIG={conf}");
    }
    tauri_build::build()
}
