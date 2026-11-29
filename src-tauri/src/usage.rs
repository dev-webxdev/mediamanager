//! Compteur anonyme d'utilisation (GoatCounter) : une fois par jour au plus, l'appli envoie seulement
//! « MediaManager version X ouvert », la langue de l'appli (fr/en) et le ou les lecteurs prévenus
//! (Jellyfin, Plex, Emby, Kodi ou aucun). Aucun nom, aucun fichier, aucun film, aucun identifiant ;
//! désactivable dans Réglages (« Envoyer un signal anonyme d'utilisation »).

use std::path::Path;
use std::time::Duration;

/// Code du site GoatCounter (https://<code>.goatcounter.com). Vide : compteur désactivé pour tout le monde.
const GOATCOUNTER: &str = "mediamanager";

/// Jour (UTC) au format AAAA-MM-JJ.
fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let z = (secs / 86400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

/// Faut-il envoyer le signal aujourd'hui ? (`last` : contenu du fichier « dernier envoi »)
fn due(enabled: bool, last: Option<&str>, today: &str) -> bool {
    enabled && !GOATCOUNTER.is_empty() && last.map(|l| l.trim() != today).unwrap_or(true)
}

/// Lecteurs prévenus, pour le compteur : « jellyfin-plex » (triés), ou « aucun ».
pub fn players_label(enabled: &[String]) -> String {
    let known = ["emby", "jellyfin", "kodi", "plex"];
    let mut v: Vec<&str> = known.iter().copied().filter(|k| enabled.iter().any(|e| e.eq_ignore_ascii_case(k))).collect();
    v.dedup();
    if v.is_empty() { "aucun".into() } else { v.join("-") }
}

/// Adresse appelée : la version, la langue et les lecteurs (« installation » la toute première fois).
fn url(version: &str, first: bool, lang: &str, players: &str) -> String {
    let lang = if lang == "en" { "en" } else { "fr" };
    let page = format!("/{}/{version}/{lang}/{players}", if first { "installation" } else { "app" });
    format!("https://{GOATCOUNTER}.goatcounter.com/count?p={}&t=MediaManager&b=0", page.replace('/', "%2F"))
}

/// À appeler au démarrage (en arrière-plan) : envoie le signal du jour s'il n'est pas déjà parti.
pub async fn ping(data_dir: &Path, enabled: bool, version: &str, lang: &str, players: &str) {
    let mark = data_dir.join("compteur-anonyme.txt");
    let last = std::fs::read_to_string(&mark).ok();
    let day = today();
    if !due(enabled, last.as_deref(), &day) {
        return;
    }
    let client = match reqwest::Client::builder()
        // navigateur générique + nom de l'appli : sinon GoatCounter le prendrait pour un robot et ne le compterait pas
        .user_agent(format!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) MediaManager/{version}"))
        .timeout(Duration::from_secs(10))
        .build()
    {
        Ok(c) => c,
        Err(_) => return,
    };
    if client.get(url(version, last.is_none(), lang, players)).send().await.is_ok_and(|r| r.status().is_success()) {
        let _ = std::fs::write(&mark, &day);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_most_once_a_day_and_never_when_disabled() {
        assert!(due(true, None, "2026-11-24"), "premier lancement");
        assert!(due(true, Some("2026-11-23"), "2026-11-24"));
        assert!(!due(true, Some("2026-11-24\n"), "2026-11-24"), "déjà envoyé aujourd'hui");
        assert!(!due(false, None, "2026-11-24"), "désactivé dans Réglages");
    }

    #[test]
    fn only_the_version_is_sent() {
        let u = url("1.0.1", false, "fr", "jellyfin-plex");
        assert!(u.starts_with("https://") && u.contains("p=%2Fapp%2F1.0.1%2Ffr%2Fjellyfin-plex"), "{u}");
        assert!(url("1.0.1", true, "en", "aucun").contains("%2Finstallation%2F1.0.1%2Fen%2Faucun"));
        assert!(url("1.0.1", false, "xx", "aucun").contains("%2Ffr%2F"), "langue inconnue : fr");
        assert_eq!(players_label(&["plex".into(), "jellyfin".into()]), "jellyfin-plex");
        assert_eq!(players_label(&[]), "aucun");
        assert_eq!(players_label(&["autre".into()]), "aucun", "rien d'inventé");
        assert_eq!(today().len(), 10);
    }
}
