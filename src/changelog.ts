/**
 * Nouveautés de chaque version, affichées dans Réglages → Nouveautés et juste après une mise à jour.
 * À compléter à chaque publication (la plus récente en premier).
 * La 1.0.0 est la première version officielle : elle résume tout le développement.
 */
export interface Change { fr: string; en: string }
export interface Release { version: string; date: string; items: Change[] }

export const CHANGELOG: Release[] = [
  {
    version: "1.0.4", date: "2026-11-30", items: [
      { fr: "Plus sûr pour tes fichiers : une mise à jour attend la fin d'un déplacement, la corbeille ne prend plus que les fichiers du film, et un même dossier ajouté deux fois (lettre et adresse réseau) n'est plus vu comme des doublons.", en: "Safer for your files: an update waits for a move to finish, the trash only takes the movie's own files, and the same folder added twice (drive letter and network path) is no longer seen as duplicates." },
      { fr: "Déplacer un film vers un autre disque ou partage réseau fonctionne maintenant.", en: "Moving a movie to another drive or network share now works." },
      { fr: "La sauvegarde des réglages ne contient plus tes mots de passe, et le signalement d'un problème masque aussi les noms de serveurs et de films.", en: "The settings backup no longer contains your passwords, and problem reports also hide server and movie names." },
      { fr: "Mises à jour et installateur renforcés, nombreuses petites corrections.", en: "Hardened updates and installer, many small fixes." },
    ],
  },
  {
    version: "1.0.3", date: "2026-11-30", items: [
      { fr: "L'installateur vérifie que ton PC a tout ce qu'il faut : s'il manque le composant WebView2 de Microsoft (rare, vieux Windows 10), il l'installe tout seul avant de continuer.", en: "The installer checks that your PC has everything it needs: if Microsoft's WebView2 component is missing (rare, old Windows 10), it installs it automatically before continuing." },
    ],
  },
  {
    version: "1.0.2", date: "2026-11-30", items: [
      { fr: "« Signaler un problème » s'ouvre tout de suite dans l'appli : plus besoin de compte GitHub, tu vois exactement ce qui part avant d'envoyer.", en: "“Report a problem” opens instantly inside the app: no GitHub account needed, and you see exactly what is sent before sending." },
    ],
  },
  {
    version: "1.0.1", date: "2026-11-30", items: [
      { fr: "Séries : les titres d'épisodes de tes fiches NFO sont gardés (même après une réinstallation) et un titre inconnu n'est plus jamais effacé du nom.", en: "TV shows: episode titles from your NFO files are kept (even after a reinstall) and an unknown title is never erased from the name." },
      { fr: "Le compteur anonyme indique aussi la langue de l'appli et le lecteur prévenu (toujours désactivable dans les Réglages).", en: "The anonymous counter also reports the app language and the notified player (still can be turned off in Settings)." },
    ],
  },
  {
    version: "1.0.0", date: "2026-11-30", items: [
      { fr: "Bibliothèque : tes films, séries et animés reconnus tout seuls sur ton PC ou ton NAS, affichés comme sur une plateforme de streaming (grandes affiches, rangées par genre, badges 4K / HDR / Dolby Vision).", en: "Library: your movies, TV shows and anime recognized automatically on your PC or NAS, shown like a streaming service (big posters, rows by genre, 4K / HDR / Dolby Vision badges)." },
      { fr: "Aucune clé ni compte à créer : MediaManager a ses propres clés TMDB et Fanart.tv (ta clé perso reste possible).", en: "No key or account to create: MediaManager has its own TMDB and Fanart.tv keys (your personal key is still possible)." },
      { fr: "Fiches complètes pour Jellyfin, Plex, Kodi et Emby : NFO, affiches, fonds, logos, miniatures d'épisodes, sous-titres dans ta langue, notes IMDb, Rotten Tomatoes et Metacritic, bandes-annonces lues en plein écran dans l'appli, même sans Internet.", en: "Complete details for Jellyfin, Plex, Kodi and Emby: NFO files, posters, backdrops, logos, episode thumbnails, subtitles in your language, IMDb, Rotten Tomatoes and Metacritic ratings, trailers played full screen in the app, even offline." },
      { fr: "Rangement à ton goût (par genre, un dossier par film, ou rien) et « Tout faire » en un clic, toujours après un aperçu. Déplace un film où tu veux, avec des propositions logiques.", en: "Organizing your way (by genre, one folder per movie, or nothing) and “Do it all” in one click, always after a preview. Move a movie anywhere, with sensible suggestions." },
      { fr: "Entretien : sagas à compléter, films et épisodes manquants (tu peux cacher ceux que tu ne veux pas), doublons en gardant la meilleure copie, films à remplacer par une meilleure qualité.", en: "Maintenance: collections to complete, missing movies and episodes (hide the ones you don't want), duplicates keeping the best copy, movies to upgrade to a better quality." },
      { fr: "Sécurité de tes fichiers : tout s'annule depuis l'Historique, corbeille de 7 jours, aucun écrasement, retour en arrière automatique si un déplacement est interrompu.", en: "File safety: everything can be undone from History, 7-day trash, nothing ever overwritten, automatic rollback if a move is interrupted." },
      { fr: "Mon lecteur : Jellyfin, Plex, Emby et Kodi (bêta) prévenus après chaque changement, connexion en un clic.", en: "My player: Jellyfin, Plex, Emby and Kodi (beta) notified after every change, one-click sign-in." },
      { fr: "Thème clair ou sombre selon Windows, français et anglais, sauvegarde des réglages, « Signaler un problème », mises à jour automatiques et compteur anonyme que tu peux couper.", en: "Light or dark theme following Windows, French and English, settings backup, “Report a problem”, automatic updates and an anonymous counter you can turn off." },
    ],
  },
];
