# MediaManager — notes de développement

Application Windows (Tauri + Rust + React) pour organiser une bibliothèque de films et de séries pour **Jellyfin, Plex, Kodi ou Emby** :
scan des dossiers, identification TheMovieDB, NFO, affiches, fanart, logos, miniatures, sous-titres OpenSubtitles et renommage.

## Démarrage rapide

1. **Réglages** → colle ton jeton TMDB (« Jeton d'accès en lecture », commence par `eyJ…`) puis **Tester**.
2. (Optionnel) clé API + compte **OpenSubtitles** pour les sous-titres.
3. **Dossiers** → ajoute tes dossiers Films et Séries (les sous-dossiers sont inclus).
4. **Scanner** : détection et identification automatique.
5. Filtre **À vérifier** → ouvre une fiche → **Corriger l'identification** si besoin (titre ou identifiant TMDB).
6. **Générer** (tout, ou une sélection avec Ctrl/Maj + clic).
7. **Renommer** : aperçu avant/après, puis validation. **Annuler** remet tout comme avant.

## Fichiers produits (format NFO standard : Jellyfin, Emby, Kodi, Plex)

Films (tout est préfixé par le nom de la vidéo, à côté d'elle) :
`Film (2010).nfo`, `Film (2010)-poster.jpg`, `Film (2010)-fanart.jpg`, `Film (2010)-clearlogo.png`, `Film (2010)-landscape.jpg`, `Film (2010).fr.srt`.
Une image déjà présente sous un autre nom (`poster.jpg`, `folder.jpg`…) n'est pas dupliquée.

Séries : `tvshow.nfo`, `poster.jpg`, `fanart.jpg`, `clearlogo.png`, `season01-poster.jpg` dans le dossier de la série ;
pour chaque épisode `Episode.nfo`, `Episode-thumb.jpg` et `Episode.fr.srt`.

Dans Jellyfin, active le lecteur de métadonnées **NFO** pour la bibliothèque afin qu'il utilise ces fichiers.

## Développement

```bash
npm install
npm run tauri dev      # lance l'appli en mode développement
npm run tauri build    # crée l'installateur dans src-tauri/target/release/bundle/nsis
cd src-tauri && cargo test
```

`npm run dev` seul ouvre l'interface dans un navigateur avec des données de démonstration.

Les réglages et la bibliothèque sont stockés dans `%APPDATA%\com.mediamanager.desktop\data.json` (sur ce PC uniquement).
