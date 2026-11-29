//! « Mon lecteur » : après un changement fait par l'appli, on demande au lecteur (Jellyfin, Emby,
//! Plex ou Kodi) d'actualiser sa bibliothèque tout de suite, au lieu d'attendre son prochain scan.
//! Facultatif : sans réglage, rien n'est envoyé.

use crate::models::Settings;
use std::time::Duration;

/// Le lecteur choisi dans Réglages, prêt à être appelé.
pub struct Player {
    kind: Kind,
    url: String,
    key: String,
    user: String,
    pass: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Jellyfin,
    Emby,
    Plex,
    Kodi,
}

/// Adresse tapée par l'utilisateur → base propre : « 192.168.1.20:8096/ » → « http://192.168.1.20:8096 ».
pub fn base_url(raw: &str) -> String {
    let s = raw.trim().trim_end_matches('/');
    let s = s.strip_suffix("/web/index.html").or_else(|| s.strip_suffix("/web")).unwrap_or(s);
    if s.is_empty() || s.starts_with("http://") || s.starts_with("https://") { s.to_string() } else { format!("http://{s}") }
}

impl Player {
    /// Un lecteur à partir de ses réglages (`None` si incomplets).
    pub fn from_conn(kind: &str, c: &crate::models::PlayerConn) -> Option<Self> {
        let kind = match kind {
            "jellyfin" => Kind::Jellyfin,
            "emby" => Kind::Emby,
            "plex" => Kind::Plex,
            "kodi" => Kind::Kodi,
            _ => return None,
        };
        let url = base_url(&c.url);
        if url.is_empty() || (kind != Kind::Kodi && c.key.trim().is_empty()) {
            return None;
        }
        Some(Self { kind, url, key: c.key.trim().to_string(), user: c.user.trim().to_string(), pass: c.pass.clone() })
    }

    /// Tous les lecteurs activés (Jellyfin et Plex peuvent l'être ensemble).
    pub fn all(s: &Settings) -> Vec<Self> {
        let mut kinds: Vec<&String> = s.player_saved.keys().collect();
        kinds.sort();
        let mut out: Vec<Self> = kinds.into_iter().filter(|k| s.player_saved[*k].enabled).filter_map(|k| Self::from_conn(k, &s.player_saved[k])).collect();
        // ancien réglage (un seul lecteur) : seulement s'il n'y a encore aucun réglage par lecteur
        // (sinon un lecteur désactivé par l'utilisateur serait quand même prévenu)
        if s.player_saved.is_empty() {
            out.extend(Self::from_settings(s));
        }
        out
    }

    /// Ancien réglage à un seul lecteur (`None` : aucun lecteur réglé ou réglage incomplet).
    pub fn from_settings(s: &Settings) -> Option<Self> {
        let kind = match s.player_kind.as_str() {
            "jellyfin" => Kind::Jellyfin,
            "emby" => Kind::Emby,
            "plex" => Kind::Plex,
            "kodi" => Kind::Kodi,
            _ => return None,
        };
        let url = base_url(&s.player_url);
        if url.is_empty() || (kind != Kind::Kodi && s.player_key.trim().is_empty()) {
            return None;
        }
        Some(Self { kind, url, key: s.player_key.trim().to_string(), user: s.player_user.trim().to_string(), pass: s.player_pass.clone() })
    }

    pub fn name(&self) -> &'static str {
        match self.kind {
            Kind::Jellyfin => "Jellyfin",
            Kind::Emby => "Emby",
            Kind::Plex => "Plex",
            Kind::Kodi => "Kodi",
        }
    }

    fn client() -> reqwest::Client {
        reqwest::Client::builder()
            .user_agent("MediaManager")
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(6))
            .build()
            .expect("client http")
    }

    fn kodi(&self, method: &str) -> reqwest::RequestBuilder {
        let r = Self::client().post(format!("{}/jsonrpc", self.url)).json(&serde_json::json!({ "jsonrpc": "2.0", "method": method, "id": 1 }));
        if self.user.is_empty() { r } else { r.basic_auth(&self.user, Some(&self.pass)) }
    }

    /// Jellyfin 10.11 et plus n'acceptent plus « X-Emby-Token » par défaut : on envoie aussi l'en-tête officiel
    /// « Authorization: MediaBrowser Token=… » (compris par Jellyfin et Emby).
    fn authed(&self, r: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        r.header("Authorization", format!(r#"MediaBrowser Client="MediaManager", Device="PC", DeviceId="mediamanager", Version="1", Token="{}""#, self.key))
            .header("X-Emby-Token", &self.key)
    }

    fn emby_path(&self, p: &str) -> String {
        // Emby range ses adresses sous « /emby » ; Jellyfin à la racine
        if self.kind == Kind::Emby { format!("{}/emby{p}", self.url) } else { format!("{}{p}", self.url) }
    }

    /// Vérifie l'adresse et la clé ; renvoie un message clair à afficher.
    pub async fn test(&self) -> Result<String, String> {
        let unreachable = |e: reqwest::Error| {
            tr!("{} ne répond pas à cette adresse ({e}). Vérifie l'adresse, le port et que le serveur est allumé.", "{} does not answer at this address ({e}). Check the address, the port and that the server is on.", self.name())
        };
        match self.kind {
            Kind::Jellyfin | Kind::Emby => {
                let r = self.authed(Self::client().get(self.emby_path("/System/Info"))).send().await.map_err(unreachable)?;
                check_status(r.status().as_u16(), self.name())?;
                let v: serde_json::Value = r.json().await.map_err(|_| tr!("Réponse inattendue : est-ce bien un serveur {} ?", "Unexpected answer: is this really a {} server?", self.name()))?;
                let server = v["ServerName"].as_str().unwrap_or("?").to_string();
                let version = v["Version"].as_str().unwrap_or("").to_string();
                Ok(tr!("Connecté à {} « {server} » {version}", "Connected to {} \"{server}\" {version}", self.name()))
            }
            Kind::Plex => {
                let r = Self::client().get(format!("{}/library/sections", self.url)).header("Accept", "application/json").header("X-Plex-Token", &self.key).send().await.map_err(unreachable)?;
                check_status(r.status().as_u16(), "Plex")?;
                let v: serde_json::Value = r.json().await.map_err(|_| tr!("Réponse inattendue : est-ce bien un serveur Plex ?", "Unexpected answer: is this really a Plex server?"))?;
                let n = v["MediaContainer"]["Directory"].as_array().map(|a| a.len()).unwrap_or(0);
                Ok(tr!("Connecté à Plex : {n} bibliothèque(s)", "Connected to Plex: {n} library(ies)"))
            }
            Kind::Kodi => {
                let r = self.kodi("JSONRPC.Ping").send().await.map_err(unreachable)?;
                check_status(r.status().as_u16(), "Kodi")?;
                let v: serde_json::Value = r.json().await.map_err(|_| tr!("Réponse inattendue : active « Autoriser le contrôle à distance via HTTP » dans Kodi.", "Unexpected answer: enable “Allow remote control via HTTP” in Kodi."))?;
                if v["result"].as_str() == Some("pong") { Ok(tr!("Connecté à Kodi", "Connected to Kodi")) } else { Err(tr!("Kodi a répondu, mais pas comme prévu.", "Kodi answered, but not as expected.")) }
            }
        }
    }

    /// Demande au lecteur d'actualiser toute sa bibliothèque.
    pub async fn refresh(&self) -> Result<(), String> {
        let r = match self.kind {
            Kind::Jellyfin | Kind::Emby => self.authed(Self::client().post(self.emby_path("/Library/Refresh"))).send().await,
            Kind::Plex => Self::client().get(format!("{}/library/sections/all/refresh", self.url)).header("X-Plex-Token", &self.key).send().await,
            Kind::Kodi => self.kodi("VideoLibrary.Scan").send().await,
        }
        .map_err(|e| e.to_string())?;
        check_status(r.status().as_u16(), self.name())
    }
}

fn check_status(code: u16, name: &str) -> Result<(), String> {
    match code {
        200..=299 => Ok(()),
        401 | 403 => Err(match name {
            "Kodi" => tr!("Kodi refuse l'accès : vérifie le nom d'utilisateur et le mot de passe.", "Kodi denies access: check the user name and password."),
            "Plex" | "plex.tv" => tr!("Plex refuse le jeton : reconnecte-toi avec « Se connecter à Plex ».", "Plex rejects the token: sign in again with “Sign in to Plex”."),
            _ => tr!("{name} refuse la clé : vérifie qu'elle est copiée en entier, sans espace.", "{name} rejects the key: check it is copied in full, with no space."),
        }),
        404 => Err(tr!("Adresse trouvée, mais ce n'est pas {name} (ou pas le bon port).", "Address found, but it is not {name} (or not the right port).")),
        c => Err(tr!("{name} a répondu {c}", "{name} answered {c}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_cleaned() {
        assert_eq!(base_url("192.168.1.20:8096/"), "http://192.168.1.20:8096");
        assert_eq!(base_url(" https://media.local:8920 "), "https://media.local:8920");
        assert_eq!(base_url("http://nas:8096/web/index.html"), "http://nas:8096");
        assert_eq!(base_url(""), "");
    }

    #[test]
    fn nothing_is_sent_without_settings() {
        let mut s = Settings::default();
        assert!(Player::from_settings(&s).is_none());
        s.player_kind = "jellyfin".into();
        s.player_url = "nas:8096".into();
        assert!(Player::from_settings(&s).is_none(), "clé manquante");
        s.player_key = "abc".into();
        assert_eq!(Player::from_settings(&s).unwrap().name(), "Jellyfin");
        s.player_kind = "kodi".into();
        s.player_key.clear();
        assert!(Player::from_settings(&s).is_some(), "Kodi peut se passer de clé");
    }

    #[test]
    fn disabled_players_are_never_notified() {
        let mut s = Settings { player_kind: "jellyfin".into(), player_url: "nas:8096".into(), player_key: "abc".into(), ..Default::default() };
        assert_eq!(Player::all(&s).len(), 1, "ancien réglage encore repris");
        // réglages par lecteur présents mais tous désactivés : l'ancien réglage ne doit pas reprendre la main
        s.player_saved.insert("jellyfin".into(), crate::models::PlayerConn { enabled: false, url: "nas:8096".into(), key: "abc".into(), ..Default::default() });
        assert!(Player::all(&s).is_empty());
        s.player_saved.get_mut("jellyfin").unwrap().enabled = true;
        s.player_saved.insert("plex".into(), crate::models::PlayerConn { enabled: true, url: "nas:32400".into(), key: "tok".into(), ..Default::default() });
        let names: Vec<&str> = Player::all(&s).iter().map(|p| p.name()).collect();
        assert_eq!(names, vec!["Jellyfin", "Plex"]);
    }
}

// ───────────── Connexion à Plex sans copier de jeton (code PIN officiel de plex.tv) ─────────────

fn plex_tv(client_id: &str) -> impl Fn(reqwest::RequestBuilder) -> reqwest::RequestBuilder + '_ {
    move |r| r.header("Accept", "application/json").header("X-Plex-Product", "MediaManager").header("X-Plex-Client-Identifier", client_id)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlexPin {
    pub id: u64,
    /// page plex.tv où l'utilisateur clique sur « Autoriser »
    pub url: String,
}

/// 1. Demande un code à plex.tv et renvoie la page de connexion à ouvrir dans le navigateur.
pub async fn plex_pin_start(client_id: &str) -> Result<PlexPin, String> {
    let h = plex_tv(client_id);
    let r = h(Player::client().post("https://plex.tv/api/v2/pins").query(&[("strong", "true")])).send().await
        .map_err(|e| tr!("plex.tv ne répond pas ({e})", "plex.tv does not answer ({e})"))?;
    check_status(r.status().as_u16(), "plex.tv")?;
    let v: serde_json::Value = r.json().await.map_err(|_| tr!("Réponse inattendue de plex.tv", "Unexpected answer from plex.tv"))?;
    let (Some(id), Some(code)) = (v["id"].as_u64(), v["code"].as_str()) else {
        return Err(tr!("Réponse inattendue de plex.tv", "Unexpected answer from plex.tv"));
    };
    let url = format!(
        "https://app.plex.tv/auth#?clientID={}&code={}&context%5Bdevice%5D%5Bproduct%5D=MediaManager",
        urlencode(client_id), urlencode(code)
    );
    Ok(PlexPin { id, url })
}

/// 2. Le jeton, une fois que l'utilisateur a cliqué sur « Autoriser » (sinon `None` : réessayer un peu plus tard).
pub async fn plex_pin_check(client_id: &str, id: u64) -> Result<Option<String>, String> {
    let h = plex_tv(client_id);
    let r = h(Player::client().get(format!("https://plex.tv/api/v2/pins/{id}"))).send().await.map_err(|e| e.to_string())?;
    match r.status().as_u16() {
        404 => return Err(tr!("Le code de connexion a expiré : recommence.", "The sign-in code expired: start again.")),
        // trop de demandes ou plex.tv en difficulté : on réessaiera au prochain passage
        429 | 500..=599 => return Ok(None),
        c => check_status(c, "plex.tv")?,
    }
    let v: serde_json::Value = r.json().await.map_err(|e| e.to_string())?;
    Ok(v["authToken"].as_str().filter(|t| !t.is_empty()).map(String::from))
}

#[derive(serde::Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlexServer {
    pub name: String,
    pub url: String,
    pub token: String,
}

/// 3. Les serveurs Plex du compte, avec l'adresse locale à utiliser (réseau de la maison d'abord).
pub async fn plex_servers(client_id: &str, token: &str) -> Result<Vec<PlexServer>, String> {
    let h = plex_tv(client_id);
    let r = h(Player::client().get("https://plex.tv/api/v2/resources").query(&[("includeHttps", "1"), ("includeRelay", "0")]))
        .header("X-Plex-Token", token).send().await.map_err(|e| e.to_string())?;
    check_status(r.status().as_u16(), "plex.tv")?;
    let v: serde_json::Value = r.json().await.map_err(|e| e.to_string())?;
    Ok(parse_servers(&v, token))
}

/// Serveurs (pas les lecteurs) ; adresse : connexion locale en http (sans certificat à vérifier), sinon la première.
fn parse_servers(v: &serde_json::Value, token: &str) -> Vec<PlexServer> {
    let mut out = vec![];
    for r in v.as_array().into_iter().flatten() {
        if !r["provides"].as_str().unwrap_or("").split(',').any(|p| p == "server") {
            continue;
        }
        let conns: Vec<&serde_json::Value> = r["connections"].as_array().into_iter().flatten().filter(|c| !c["relay"].as_bool().unwrap_or(false)).collect();
        let is_local = |c: &&&serde_json::Value| c["local"].as_bool().unwrap_or(false);
        let is_v6 = |c: &&&serde_json::Value| c["IPv6"].as_bool().unwrap_or(false) || c["address"].as_str().is_some_and(|a| a.contains(':'));
        // adresse locale IPv4 d'abord (la plus sûre à joindre sur le réseau de la maison)
        let local = conns.iter().find(|c| is_local(c) && !is_v6(c)).or_else(|| conns.iter().find(|c| is_local(c)));
        let url = match local.or(conns.first()) {
            Some(c) if c["local"].as_bool().unwrap_or(false) => match (c["address"].as_str(), c["port"].as_u64()) {
                // IPv6 : entre crochets dans une adresse web
                (Some(a), Some(p)) if a.contains(':') => format!("http://[{a}]:{p}"),
                (Some(a), Some(p)) => format!("http://{a}:{p}"),
                _ => c["uri"].as_str().unwrap_or("").to_string(),
            },
            Some(c) => c["uri"].as_str().unwrap_or("").to_string(),
            None => continue,
        };
        if url.is_empty() {
            continue;
        }
        let tok = r["accessToken"].as_str().filter(|t| !t.is_empty()).unwrap_or(token).to_string();
        // les serveurs à toi d'abord (ceux qu'on t'a partagés ne peuvent souvent pas être actualisés)
        let owned = r["owned"].as_bool().unwrap_or(false);
        let s = PlexServer { name: r["name"].as_str().unwrap_or("Plex").to_string(), url, token: tok };
        if owned { out.insert(0, s) } else { out.push(s) }
    }
    out
}

fn urlencode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod plex_tests {
    use super::*;

    #[test]
    fn local_server_address_is_chosen() {
        let v = serde_json::json!([
            { "name": "iPhone", "provides": "client,player", "connections": [] },
            { "name": "Ami", "provides": "server", "owned": false, "accessToken": "partage",
              "connections": [{ "uri": "https://1-2-3-4.abc.plex.direct:32400", "address": "1.2.3.4", "port": 32400, "local": false, "relay": false }] },
            { "name": "Salon", "provides": "server", "owned": true, "accessToken": "srv",
              "connections": [
                { "uri": "https://88-1-2-3.abc.plex.direct:32400", "address": "88.1.2.3", "port": 32400, "local": false, "relay": false },
                { "uri": "https://192-168-1-20.abc.plex.direct:32400", "address": "192.168.1.20", "port": 32400, "local": true, "relay": false }
              ] }
        ]);
        let s = parse_servers(&v, "compte");
        assert_eq!(s[0], PlexServer { name: "Salon".into(), url: "http://192.168.1.20:32400".into(), token: "srv".into() });
        assert_eq!(s[1].url, "https://1-2-3-4.abc.plex.direct:32400");
        assert_eq!(s.len(), 2);

        // IPv6 locale proposée avant l'IPv4 : l'IPv4 est choisie ; IPv6 seule : entre crochets
        let v = serde_json::json!([
            { "name": "A", "provides": "server", "owned": true, "connections": [
                { "uri": "https://x.plex.direct:32400", "address": "fe80::1", "port": 32400, "local": true, "IPv6": true },
                { "uri": "https://y.plex.direct:32400", "address": "192.168.1.5", "port": 32400, "local": true } ] },
            { "name": "B", "provides": "server", "owned": true, "connections": [
                { "uri": "https://z.plex.direct:32400", "address": "fd00::5", "port": 32400, "local": true } ] }
        ]);
        let s = parse_servers(&v, "compte");
        let urls: Vec<&str> = s.iter().map(|x| x.url.as_str()).collect();
        assert!(urls.contains(&"http://192.168.1.5:32400") && urls.contains(&"http://[fd00::5]:32400"), "{urls:?}");
        assert!(s.iter().all(|x| x.token == "compte"), "sans jeton du serveur : celui du compte");
    }

    #[test]
    fn codes_are_url_safe() {
        assert_eq!(urlencode("ab c/1"), "ab%20c%2F1");
    }
}

// ───────────── Connexion à Jellyfin : identifiant + mot de passe → clé API « MediaManager » créée par l'appli ─────────────

const JF_AUTH: &str = r#"MediaBrowser Client="MediaManager", Device="PC", DeviceId="mediamanager", Version="1""#;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JellyfinLogin {
    pub url: String,
    pub key: String,
    pub server: String,
}

/// Se connecte avec le compte (administrateur), crée une clé API « MediaManager » et la renvoie.
/// Le mot de passe sert seulement à cette connexion : il n'est jamais enregistré, et la session est fermée ensuite.
pub async fn jellyfin_login(raw_url: &str, user: &str, pass: &str) -> Result<JellyfinLogin, String> {
    let url = base_url(raw_url);
    if url.is_empty() {
        return Err(tr!("Indique d'abord l'adresse de Jellyfin.", "Enter the Jellyfin address first."));
    }
    let c = Player::client();
    let unreachable = |e: reqwest::Error| tr!("Jellyfin ne répond pas à cette adresse ({e}). Vérifie l'adresse et le port (souvent 8096).", "Jellyfin does not answer at this address ({e}). Check the address and port (often 8096).");
    let r = c.post(format!("{url}/Users/AuthenticateByName")).header("Authorization", JF_AUTH)
        .json(&serde_json::json!({ "Username": user.trim(), "Pw": pass })).send().await.map_err(unreachable)?;
    match r.status().as_u16() {
        200..=299 => {}
        401 | 403 => return Err(tr!("Identifiant ou mot de passe refusé par Jellyfin.", "User name or password rejected by Jellyfin.")),
        404 => return Err(tr!("Adresse trouvée, mais ce n'est pas Jellyfin (ou pas le bon port).", "Address found, but it is not Jellyfin (or not the right port).")),
        s => return Err(tr!("Jellyfin a répondu {s}", "Jellyfin answered {s}")),
    }
    let v: serde_json::Value = r.json().await.map_err(|e| e.to_string())?;
    key_from_session(&c, url, &v).await
}

/// Session Jellyfin ouverte (mot de passe ou connexion rapide) → clé API « MediaManager » réutilisée ou créée,
/// puis la session est fermée : seule la clé reste.
async fn key_from_session(c: &reqwest::Client, url: String, v: &serde_json::Value) -> Result<JellyfinLogin, String> {
    let session = v["AccessToken"].as_str().unwrap_or("").to_string();
    if session.is_empty() {
        return Err(tr!("Réponse inattendue de Jellyfin", "Unexpected answer from Jellyfin"));
    }
    let admin = v["User"]["Policy"]["IsAdministrator"].as_bool().unwrap_or(false);
    let auth = format!(r#"{JF_AUTH}, Token="{session}""#);
    let res = if admin {
        api_key(c, &url, &auth).await
    } else {
        Err(tr!("Ce compte n'est pas administrateur : connecte-toi avec le compte qui gère Jellyfin.", "This account is not an administrator: sign in with the account that manages Jellyfin."))
    };
    // la session ouverte pour l'occasion est toujours fermée, même après une erreur : seule la clé reste
    let _ = c.post(format!("{url}/Sessions/Logout")).header("Authorization", &auth).send().await;
    let (key, server) = res?;
    Ok(JellyfinLogin { url, key, server })
}

/// Clé « MediaManager » déjà créée (une connexion précédente) : réutilisée ; sinon créée. Renvoie aussi le nom du serveur.
async fn api_key(c: &reqwest::Client, url: &str, auth: &str) -> Result<(String, String), String> {
    let list = || async {
        let r = c.get(format!("{url}/Auth/Keys")).header("Authorization", auth).send().await.map_err(|e| e.to_string())?;
        check_status(r.status().as_u16(), "Jellyfin")?;
        let v: serde_json::Value = r.json().await.map_err(|_| tr!("Réponse inattendue de Jellyfin", "Unexpected answer from Jellyfin"))?;
        Ok::<Option<String>, String>(pick_key(&v))
    };
    let mut key = list().await?;
    if key.is_none() {
        let r = c.post(format!("{url}/Auth/Keys")).query(&[("app", "MediaManager")]).header("Authorization", auth).send().await.map_err(|e| e.to_string())?;
        if !r.status().is_success() {
            return Err(tr!("Jellyfin n'a pas voulu créer la clé ({}).", "Jellyfin refused to create the key ({}).", r.status().as_u16()));
        }
        key = list().await?;
    }
    let key = key.ok_or_else(|| tr!("Clé créée, mais introuvable : réessaie ou colle-la à la main.", "Key created but not found: try again or paste it by hand."))?;
    let server = match c.get(format!("{url}/System/Info/Public")).send().await {
        Ok(r) => r.json::<serde_json::Value>().await.ok().and_then(|v| v["ServerName"].as_str().map(String::from)),
        Err(_) => None,
    };
    Ok((key, server.unwrap_or_else(|| "Jellyfin".into())))
}

/// Connexion rapide Jellyfin (Quick Connect), comme pour Plex : l'appli affiche un code, l'utilisateur le valide
/// dans sa page Jellyfin (déjà connecté) ; aucun mot de passe ne passe par l'appli.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickConnect {
    pub code: String,
    pub secret: String,
    /// page Jellyfin où taper le code
    pub page: String,
}

pub async fn jellyfin_qc_start(raw_url: &str) -> Result<QuickConnect, String> {
    let url = base_url(raw_url);
    if url.is_empty() {
        return Err(tr!("Indique d'abord l'adresse de Jellyfin.", "Enter the Jellyfin address first."));
    }
    let c = Player::client();
    let enabled = c.get(format!("{url}/QuickConnect/Enabled")).send().await
        .map_err(|e| tr!("Jellyfin ne répond pas à cette adresse ({e}). Vérifie l'adresse et le port (souvent 8096).", "Jellyfin does not answer at this address ({e}). Check the address and port (often 8096)."))?
        .text().await.unwrap_or_default();
    if enabled.trim() != "true" {
        return Err(tr!("La connexion rapide est désactivée sur ce Jellyfin : active-la (Tableau de bord → Général → « Activer la connexion rapide ») ou utilise l'identifiant et le mot de passe.", "Quick Connect is disabled on this Jellyfin: enable it (Dashboard → General → “Enable Quick Connect”) or use the user name and password."));
    }
    let mut r = c.post(format!("{url}/QuickConnect/Initiate")).header("Authorization", JF_AUTH).send().await.map_err(|e| e.to_string())?;
    // Jellyfin 10.8 : « Initiate » s'appelle en GET
    if matches!(r.status().as_u16(), 404 | 405) {
        r = c.get(format!("{url}/QuickConnect/Initiate")).header("Authorization", JF_AUTH).send().await.map_err(|e| e.to_string())?;
    }
    if !r.status().is_success() {
        return Err(tr!("Jellyfin a répondu {}", "Jellyfin answered {}", r.status().as_u16()));
    }
    let v: serde_json::Value = r.json().await.map_err(|e| e.to_string())?;
    let (Some(code), Some(secret)) = (v["Code"].as_str(), v["Secret"].as_str()) else {
        return Err(tr!("Réponse inattendue de Jellyfin", "Unexpected answer from Jellyfin"));
    };
    Ok(QuickConnect { code: code.into(), secret: secret.into(), page: format!("{url}/web/#/quickconnect") })
}

/// `None` tant que le code n'a pas été validé dans Jellyfin ; ensuite la clé « MediaManager ».
pub async fn jellyfin_qc_check(raw_url: &str, secret: &str) -> Result<Option<JellyfinLogin>, String> {
    let url = base_url(raw_url);
    let c = Player::client();
    let r = c.get(format!("{url}/QuickConnect/Connect")).query(&[("secret", secret)]).send().await.map_err(|e| e.to_string())?;
    if r.status().as_u16() == 404 {
        return Err(tr!("Le code a expiré : recommence.", "The code expired: start again."));
    }
    match r.status().as_u16() {
        // trop de demandes ou serveur occupé : on réessaiera au prochain passage
        429 | 500..=599 => return Ok(None),
        c => check_status(c, "Jellyfin")?,
    }
    let v: serde_json::Value = r.json().await.map_err(|e| e.to_string())?;
    if !v["Authenticated"].as_bool().unwrap_or(false) {
        return Ok(None);
    }
    let r = c.post(format!("{url}/Users/AuthenticateWithQuickConnect")).header("Authorization", JF_AUTH)
        .json(&serde_json::json!({ "Secret": secret })).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(tr!("Jellyfin a répondu {}", "Jellyfin answered {}", r.status().as_u16()));
    }
    let v: serde_json::Value = r.json().await.map_err(|e| e.to_string())?;
    key_from_session(&c, url, &v).await.map(Some)
}

/// La clé nommée « MediaManager » la plus récente dans la liste des clés API de Jellyfin.
fn pick_key(v: &serde_json::Value) -> Option<String> {
    let items = v["Items"].as_array()?;
    items.iter()
        .filter(|k| k["AppName"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("MediaManager")) && k["DateRevoked"].is_null())
        .max_by_key(|k| k["DateCreated"].as_str().unwrap_or("").to_string())
        .and_then(|k| k["AccessToken"].as_str().map(String::from))
}

#[cfg(test)]
mod jellyfin_tests {
    use super::*;

    #[test]
    fn mediamanager_key_is_found() {
        let v = serde_json::json!({ "Items": [
            { "AccessToken": "seerr", "AppName": "Seerr", "DateCreated": "2026-11-15T22:02:00Z" },
            { "AccessToken": "ancienne", "AppName": "MediaManager", "DateCreated": "2026-11-20T10:00:00Z" },
            { "AccessToken": "nouvelle", "AppName": "mediamanager", "DateCreated": "2026-11-24T17:09:00Z" }
        ]});
        assert_eq!(pick_key(&v).as_deref(), Some("nouvelle"));
        assert_eq!(pick_key(&serde_json::json!({ "Items": [] })), None);
    }
}
