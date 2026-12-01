use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Movie,
    Tv,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Library {
    pub id: String,
    pub path: String,
    pub kind: Kind,
    /// « Dossier à trier » : les films qui y arrivent sont proposés au rangement.
    /// Absent : deviné d'après le nom du dossier (« a_trier », « Téléchargements »…).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inbox: Option<bool>,
}

/// Ce qui existe déjà sur le disque pour un élément.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Status {
    pub nfo: bool,
    pub poster: bool,
    pub fanart: bool,
    pub thumb: bool,
    pub subtitles: bool,
    /// bande-annonce téléchargée (film : « Film-trailer.mp4 » ; série : dossier « trailers »)
    pub trailer: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Episode {
    pub path: String,
    pub season: u32,
    pub episode: u32,
    pub episode_end: Option<u32>,
    pub title: Option<String>,
    pub overview: Option<String>,
    pub still_path: Option<String>,
    pub size: u64,
    /// date de modification du fichier vidéo (nanosecondes Unix) au dernier scan ; 0 = inconnue (ancienne bibliothèque)
    #[serde(default)]
    pub file_mtime: u64,
    pub status: Status,
    /// dernière recherche de sous-titres sans résultat (pas de nouvel essai avant 14 jours)
    pub subs_not_found_at: u64,
    /// ce qui n'existe nulle part pour cet épisode (« thumb », « subtitles ») : pas compté comme manquant
    pub unavailable: Vec<String>,
    /// saison absente du nom du fichier (anime « Titre - 1071 », dossier « Season 2 ») : numéros lus
    /// (saison supposée, épisode, fin). season / episode sont alors ceux de TMDB une fois la
    /// numérotation absolue convertie (génération des fiches) ; le fichier n'est pas renommé.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_number: Option<(u32, u32, Option<u32>)>,
}

/// Infos modifiées à la main : elles remplacent celles de TMDB à chaque génération.
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Edits {
    pub title: Option<String>,
    pub original_title: Option<String>,
    pub year: Option<u32>,
    pub tagline: Option<String>,
    pub overview: Option<String>,
    pub genres: Option<Vec<String>>,
    pub rating: Option<f32>,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MediaItem {
    pub id: String,
    pub library_id: String,
    pub kind: Kind,
    /// Film : chemin du fichier vidéo. Série : dossier de la série.
    pub path: String,
    pub guess_title: String,
    pub guess_year: Option<u32>,
    pub tmdb_id: Option<u64>,
    /// type de la fiche TMDB quand il diffère de `kind` (ex : « film » rangé dans Films mais qui est une série TMDB)
    pub tmdb_kind: Option<Kind>,
    /// 0..1 — fiabilité de l'identification automatique (1 = manuelle).
    pub confidence: f32,
    pub title: Option<String>,
    pub original_title: Option<String>,
    pub year: Option<u32>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    pub rating: Option<f32>,
    pub runtime: Option<u32>,
    pub genres: Vec<String>,
    /// Saga TMDB (belongs_to_collection)
    pub collection_id: Option<u64>,
    pub collection_name: Option<String>,
    pub collection_poster: Option<String>,
    /// true quand l'info de saga a été récupérée (même si le film n'en a pas)
    pub collection_checked: bool,
    /// date de détection (secondes Unix) ; 0 = présent avant cette fonctionnalité
    pub added_at: u64,
    /// dernière recherche de sous-titres sans résultat (secondes Unix) : pas de nouvel essai avant 14 jours
    pub subs_not_found_at: u64,
    /// ce qui n'existe nulle part (« poster », « fanart », « thumb », « subtitles ») : pas compté comme manquant
    pub unavailable: Vec<String>,
    /// langue audio indiquée à la main quand le fichier ne la précise pas (ex : « fr »)
    pub audio_override: Option<String>,
    /// qualité du fichier (ffprobe) ; séries : premier épisode
    pub media: Option<crate::media::MediaInfo>,
    pub size: u64,
    /// date de modification du fichier vidéo (nanosecondes Unix) au dernier scan ; films seulement
    /// (séries : voir chaque épisode). 0 = inconnue (ancienne bibliothèque)
    #[serde(default)]
    pub file_mtime: u64,
    pub status: Status,
    pub episodes: Vec<Episode>,
    pub last_error: Option<String>,
    /// infos modifiées à la main (gardées à chaque génération)
    pub edits: Option<Edits>,
    /// images choisies à la main : "poster" / "fanart" / "clearlogo" / "landscape" → chemin TMDB ou adresse
    pub art: std::collections::BTreeMap<String, String>,
    /// notes IMDb / Rotten Tomatoes / Metacritic (OMDb)
    pub ext_ratings: Option<crate::extra::ExtRatings>,
    /// bande-annonce YouTube officielle trouvée sur TMDB (clé de la vidéo)
    pub trailer_key: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub tmdb_token: String,
    pub os_api_key: String,
    pub os_username: String,
    pub os_password: String,
    pub language: String,
    pub fallback_language: String,
    pub subtitle_languages: String,
    /// Ranger chaque film dans son propre dossier (sinon : renommage du fichier sur place).
    pub movie_create_folder: bool,
    /// rangement des films : "genre" (dossiers de genre, créés si la bibliothèque n'en a aucun), "folder"
    /// (un dossier par film, pas de genre), "none" (rien ne bouge) ; "" = pas encore choisi (dossiers de genre existants seulement)
    pub organize: String,
    pub movie_folder_template: String,
    pub movie_file_template: String,
    pub tv_folder_template: String,
    pub season_folder_template: String,
    pub episode_file_template: String,
    pub overwrite: bool,
    pub capture_fallback: bool,
    pub concurrency: usize,
    /// Scan + sagas + films manquants à chaque ouverture de l'appli
    pub check_on_startup: bool,
    /// compteur anonyme d'utilisation (une fois par jour : seulement la version de l'appli), désactivable
    pub usage_ping: bool,
    /// Ancien jeton GitHub des mises à jour : plus utilisé, gardé pour relire les anciens réglages,
    /// jamais exporté.
    pub github_token: String,
    /// Film/série déjà dans la langue des sous-titres (piste audio) : sous-titres non nécessaires
    pub subs_skip_if_audio: bool,
    /// épisodes manquants ignorés par l'utilisateur (« tmdbId-saison-épisode »), ex : un spécial compté par TMDB
    pub ignored_episodes: Vec<String>,
    /// films manquants cachés par l'utilisateur (id TMDB) : il ne veut pas les avoir, la saga compte comme complète
    pub ignored_films: Vec<u64>,
    /// clé personnelle Fanart.tv (facultative) : plus de choix d'images (logos, affiches sans texte…)
    pub fanart_key: String,
    /// langue de l'interface (« fr » ou « en ») : celle des messages du journal et des erreurs
    pub ui_language: String,
    /// clé OMDb (facultative, gratuite) : notes IMDb, Rotten Tomatoes et Metacritic
    pub omdb_key: String,
    /// « Mon lecteur » à prévenir après un changement : "" (aucun), "jellyfin", "emby", "plex" ou "kodi"
    pub player_kind: String,
    pub player_url: String,
    /// clé API (Jellyfin, Emby) ou jeton (Plex)
    pub player_key: String,
    /// Kodi : nom d'utilisateur et mot de passe du contrôle à distance
    pub player_user: String,
    pub player_pass: String,
    /// réglages mis de côté pour chaque lecteur (« jellyfin », « plex »…) : changer de lecteur ne mélange pas les adresses et clés
    pub player_saved: std::collections::HashMap<String, PlayerConn>,
}

impl Settings {
    /// Copie pour un fichier de sauvegarde : les clés API restent (voulu : la sauvegarde sert à tout
    /// retrouver sur un autre PC), les mots de passe et le jeton GitHub sont retirés.
    pub fn for_export(&self) -> Settings {
        let mut s = self.clone();
        s.os_password.clear();
        s.player_pass.clear();
        s.github_token.clear();
        for c in s.player_saved.values_mut() {
            c.pass.clear();
        }
        s
    }

    /// Après lecture d'une sauvegarde : un mot de passe absent du fichier garde celui déjà enregistré
    /// sur ce PC (au lieu de l'effacer).
    pub fn keep_secrets_from(&mut self, current: &Settings) {
        let keep = |new: &mut String, old: &String| {
            if new.is_empty() {
                new.clone_from(old);
            }
        };
        keep(&mut self.os_password, &current.os_password);
        keep(&mut self.player_pass, &current.player_pass);
        keep(&mut self.github_token, &current.github_token);
        for (k, c) in self.player_saved.iter_mut() {
            if let Some(old) = current.player_saved.get(k) {
                keep(&mut c.pass, &old.pass);
            }
        }
    }
}

/// Adresse et accès d'un lecteur, gardés quand on passe à un autre.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayerConn {
    /// prévenu après chaque changement (plusieurs lecteurs possibles : Jellyfin et Plex ensemble)
    pub enabled: bool,
    pub url: String,
    pub key: String,
    pub user: String,
    pub pass: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            tmdb_token: String::new(),
            os_api_key: String::new(),
            os_username: String::new(),
            os_password: String::new(),
            language: "fr-FR".into(),
            fallback_language: "en-US".into(),
            subtitle_languages: "fr".into(),
            movie_create_folder: false,
            organize: String::new(),
            movie_folder_template: "{title} ({year})".into(),
            movie_file_template: "{title} ({year})".into(),
            tv_folder_template: "{show} ({year})".into(),
            season_folder_template: "Season {season:02}".into(),
            episode_file_template: "{show} - S{season:02}E{episode:02} - {episode_title}".into(),
            overwrite: false,
            capture_fallback: true,
            concurrency: 6,
            check_on_startup: true,
            usage_ping: true,
            github_token: String::new(),
            subs_skip_if_audio: true,
            ignored_episodes: vec![],
            ignored_films: vec![],
            fanart_key: String::new(),
            ui_language: "fr".into(),
            omdb_key: String::new(),
            player_kind: String::new(),
            player_url: String::new(),
            player_key: String::new(),
            player_user: String::new(),
            player_pass: String::new(),
            player_saved: Default::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenOptions {
    pub nfo: bool,
    pub images: bool,
    pub thumbs: bool,
    pub subtitles: bool,
    /// télécharger la bande-annonce à côté du film (yt-dlp)
    #[serde(default)]
    pub trailers: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub task: String,
    pub current: usize,
    pub total: usize,
    pub label: String,
    pub done: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub level: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub id: u64,
    /// film ou série
    pub kind: Kind,
    pub title: String,
    pub original_title: String,
    pub year: Option<u32>,
    pub overview: String,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    pub rating: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backups_keep_keys_but_never_passwords() {
        let mut s = Settings { tmdb_token: "tmdb".into(), os_api_key: "os".into(), os_password: "secret".into(), player_key: "jf".into(), player_pass: "kodi".into(), github_token: "ghp".into(), ..Default::default() };
        s.player_saved.insert("kodi".into(), PlayerConn { key: "k".into(), pass: "p".into(), ..Default::default() });
        let e = s.for_export();
        let json = serde_json::to_string(&e).unwrap();
        assert!(!json.contains("secret") && !json.contains("\"kodi\":\"kodi\"") && !json.contains("ghp") && !json.contains("\"pass\":\"p\""), "{json}");
        assert_eq!((e.tmdb_token.as_str(), e.os_api_key.as_str(), e.player_key.as_str(), e.player_saved["kodi"].key.as_str()), ("tmdb", "os", "jf", "k"));
        // restauration sur ce PC : les mots de passe déjà enregistrés restent
        let mut back = e.clone();
        back.keep_secrets_from(&s);
        assert_eq!((back.os_password.as_str(), back.player_pass.as_str(), back.player_saved["kodi"].pass.as_str()), ("secret", "kodi", "p"));
        // nouveau PC : rien à garder, rien d'inventé
        let mut fresh = e.clone();
        fresh.keep_secrets_from(&Settings::default());
        assert!(fresh.os_password.is_empty() && fresh.player_saved["kodi"].pass.is_empty());
    }
}
