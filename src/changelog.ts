/**
 * Nouveautés de chaque version, affichées dans Réglages → Nouveautés et juste après une mise à jour.
 * À compléter à chaque publication (la plus récente en premier).
 * La 1.0.0 est la première version officielle : elle résume tout le développement.
 * `label` : titre montré à la place du numéro (facultatif), en français et en anglais.
 */
export interface Change { fr: string; en: string }
export interface Release { version: string; label?: Change; date: string; items: Change[] }

export const CHANGELOG: Release[] = [
  {
    version: "1.2.2", date: "2026-12-01", items: [
      { fr: "Un film posé dans ton dossier à trier (« a_trier », « Téléchargements »…) : après la génération et le renommage, l'appli te propose de le déplacer à sa place, par exemple « films › Action » (films enfants pour un dessin animé). « Plus tard » ne le repropose plus avant le prochain démarrage.", en: "A movie dropped in your to-sort folder (“a_trier”, “Downloads”…): after generating and renaming, the app offers to move it where it belongs, for example “films › Action” (the kids library for a cartoon). “Later” won't offer it again until the next start." },
      { fr: "Ces films apparaissent dans « À ranger » avec leur destination, et « Tout ranger » les déplace tous d'un coup, toujours après un aperçu.", en: "These movies show up in “To organize” with their destination, and “Organize all” moves them all at once, always after a preview." },
      { fr: "Réglages → Dossiers : nouvelle case « Dossier à trier », cochée d'office pour les dossiers au nom évident.", en: "Settings → Folders: new “To-sort folder” box, ticked automatically for folders with an obvious name." },
    ],
  },
  {
    version: "1.2.1", date: "2026-12-01", items: [
      { fr: "Déplacer un film vers un autre espace du NAS est beaucoup plus rapide : le NAS fait la copie lui-même quand il le peut, au lieu de tout faire passer par ton PC.", en: "Moving a movie to another area of your NAS is much faster: the NAS does the copy itself when it can, instead of sending everything through your PC." },
      { fr: "Pendant une copie, tu vois où elle en est (« 6,1 / 16 Go · environ 9 min ») et tu peux l'arrêter : la copie partielle est effacée, le film reste à sa place.", en: "During a copy you see how far along it is (“6.1 / 16 GB · about 9 min”) and you can stop it: the partial copy is deleted, the movie stays where it was." },
      { fr: "Tu peux fermer la fenêtre du déplacement : il continue en arrière-plan et l'appli te prévient à la fin. Fermer l'appli pendant une copie te demande maintenant d'attendre ou d'arrêter.", en: "You can close the move window: the move keeps going in the background and the app tells you when it is done. Closing the app during a copy now asks you to wait or stop." },
      { fr: "Plus jamais de film tronqué : une copie coupée net n'a jamais le nom du film et elle est effacée au démarrage suivant. Elle n'est plus prise pour un doublon.", en: "No more truncated movies: an interrupted copy never has the movie's name and it is deleted on the next start. It is no longer taken for a duplicate." },
      { fr: "L'aperçu prévient quand un déplacement demande une copie complète, et « En attente de… » n'apparaît plus que si une autre tâche est vraiment en cours (avec son nom).", en: "The preview tells you when a move needs a full copy, and “Waiting for…” only shows when another task is really running (with its name)." },
    ],
  },
  {
    version: "1.2.0", date: "2026-11-30", items: [
      { fr: "« Signaler un problème » marche de nouveau : ton message arrive directement, sans passer par GitHub.", en: "“Report a problem” works again: your message arrives directly, without going through GitHub." },
    ],
  },
  {
    version: "1.0.0", label: { fr: "1.0.0 — Première version officielle", en: "1.0.0 — First official release" }, date: "2026-11-30", items: [
      { fr: "Bibliothèque : tes films, séries et animés reconnus tout seuls sur ton PC ou ton NAS, affichés comme sur une plateforme de streaming (grandes affiches, rangées par genre, badges 4K / HDR / Dolby Vision).", en: "Library: your movies, TV shows and anime recognized automatically on your PC or NAS, shown like a streaming service (big posters, rows by genre, 4K / HDR / Dolby Vision badges)." },
      { fr: "Aucune clé ni compte à créer : MediaManager a ses propres clés TMDB et Fanart.tv (ta clé perso reste possible).", en: "No key or account to create: MediaManager has its own TMDB and Fanart.tv keys (your personal key is still possible)." },
      { fr: "Fiches complètes pour Jellyfin, Plex, Kodi et Emby : NFO, affiches, fonds, logos, miniatures d'épisodes, sous-titres dans ta langue, notes IMDb, Rotten Tomatoes et Metacritic, bandes-annonces lues en plein écran dans l'appli, même sans Internet. Les titres d'épisodes déjà dans tes fiches sont gardés.", en: "Complete details for Jellyfin, Plex, Kodi and Emby: NFO files, posters, backdrops, logos, episode thumbnails, subtitles in your language, IMDb, Rotten Tomatoes and Metacritic ratings, trailers played full screen in the app, even offline. Episode titles already in your files are kept." },
      { fr: "Rangement à ton goût (par genre, un dossier par film, ou rien) et « Tout faire » en un clic, toujours après un aperçu. Déplace un film où tu veux, même vers un autre disque ou partage réseau, avec des propositions logiques.", en: "Organizing your way (by genre, one folder per movie, or nothing) and “Do it all” in one click, always after a preview. Move a movie anywhere, even to another drive or network share, with sensible suggestions." },
      { fr: "Entretien : sagas à compléter, films et épisodes manquants (tu peux cacher ceux que tu ne veux pas), doublons en gardant la meilleure copie, films à remplacer par une meilleure qualité.", en: "Maintenance: collections to complete, missing movies and episodes (hide the ones you don't want), duplicates keeping the best copy, movies to upgrade to a better quality." },
      { fr: "Sécurité de tes fichiers : tout s'annule depuis l'Historique, corbeille de 7 jours, aucun écrasement, retour en arrière automatique si un déplacement est interrompu.", en: "File safety: everything can be undone from History, 7-day trash, nothing ever overwritten, automatic rollback if a move is interrupted." },
      { fr: "Mon lecteur : Jellyfin, Plex, Emby et Kodi (bêta) prévenus après chaque changement, connexion en un clic.", en: "My player: Jellyfin, Plex, Emby and Kodi (beta) notified after every change, one-click sign-in." },
      { fr: "Installation en 1 minute : l'installateur vérifie que ton PC a tout ce qu'il faut et l'installe si besoin. Mises à jour automatiques et signées.", en: "Installed in 1 minute: the installer checks that your PC has everything it needs and installs it if needed. Automatic, signed updates." },
      { fr: "Thème clair ou sombre selon Windows, français et anglais, sauvegarde des réglages (sans tes mots de passe), « Signaler un problème » directement dans l'appli et compteur anonyme que tu peux couper.", en: "Light or dark theme following Windows, French and English, settings backup (without your passwords), “Report a problem” right inside the app and an anonymous counter you can turn off." },
    ],
  },
];
