<div align="center">

<img src="docs/img/logo.png" alt="Logo MediaManager" width="96" height="96">

# MediaManager

**Ta bibliothèque de films et séries, rangée et complète — automatiquement.**<br>
Faite pour **Jellyfin**, **Plex**, **Kodi** et **Emby**. Gratuite, pour Windows.

[![Dernière version](https://img.shields.io/github/v/release/dev-webxdev/mediamanager?style=for-the-badge&color=f0435b&label=version)](https://github.com/dev-webxdev/mediamanager/releases/latest)
[![Téléchargements](https://img.shields.io/github/downloads/dev-webxdev/mediamanager/total?style=for-the-badge&color=2a2a2a&label=t%C3%A9l%C3%A9chargements)](https://github.com/dev-webxdev/mediamanager/releases)
[![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-2a2a2a?style=for-the-badge)](#-installation)
[![Gratuit](https://img.shields.io/badge/prix-gratuit-3fcf6e?style=for-the-badge)](#-questions-fréquentes)

[**⬇ Télécharger**](https://github.com/dev-webxdev/mediamanager/releases/latest) &nbsp;·&nbsp;
[Nouveautés](https://github.com/dev-webxdev/mediamanager/releases) &nbsp;·&nbsp;
[Signaler un bug](https://github.com/dev-webxdev/mediamanager/issues/new/choose) &nbsp;·&nbsp;
[Site web](https://mediamanager.webxdev.cloud) &nbsp;·&nbsp;
[🇬🇧 English version](README.md)

<br>

<img src="docs/img/accueil-fr.jpg" alt="Écran d'accueil de MediaManager" width="900">

</div>

---

## ✨ Pourquoi MediaManager ?

Jellyfin et Plex ne sont bons que si tes fichiers le sont. Des films mal nommés sont mal reconnus, les affiches manquent, les épisodes sont dans le désordre, les sous-titres introuvables.

**MediaManager règle tout ça en un clic** — et te montre tout avant de toucher au moindre fichier.

<table>
<tr>
<td width="50%" valign="top">

### 🎬 Comme une plateforme de streaming
Grande affiche, rangées par genre, fiches détaillées avec notes IMDb, Rotten Tomatoes et Metacritic, bandes-annonces. Grandes affiches, petites affiches ou liste.

### 🧾 Des fiches complètes pour ton lecteur
Fiches NFO, affiches, fonds, logos, miniatures d'épisodes et sous-titres dans ta langue : Jellyfin, Plex, Kodi et Emby affichent tout, sans chercher eux-mêmes.

### 🗂️ Bien rangé, avec un aperçu
Renommage propre, rangement par genre et par saga. Tu vois toujours un aperçu, et **chaque action s'annule**, même longtemps après.

</td>
<td width="50%" valign="top">

### 🧹 L'entretien en automatique
Sagas à compléter, films et épisodes manquants (et ceux qui vont sortir), doublons (en gardant toujours la meilleure copie), films à remplacer par une meilleure qualité.

### 🔔 Ton lecteur à jour tout de suite
Après chaque changement, MediaManager demande à **Jellyfin, Emby, Plex ou Kodi** d'actualiser sa bibliothèque. Connexion en un clic pour Jellyfin et Plex : l'appli ne voit jamais ton mot de passe.

### 🛡️ Tes fichiers en sécurité
Les vidéos ne sont jamais modifiées. Une suppression passe par une corbeille annulable pendant 7 jours, rien n'est jamais écrasé, et un déplacement interrompu est remis en place tout seul.

</td>
</tr>
</table>

**Et aussi :** déplacer un film où tu veux avec des propositions logiques, les badges 4K / HDR / Dolby Vision, les bandes-annonces en plein écran dans l'appli (même sans Internet), les animés à numérotation continue (`[Groupe] Titre - 1071`), la détection automatique des nouveaux fichiers sur ton NAS, la modification d'une fiche à la main et le choix des images, un thème clair ou sombre qui suit Windows, le français et l'anglais, les mises à jour automatiques.

## 🆕 Version 1.0

La première version officielle. Tout ce qui est décrit plus haut, et en plus : **aucune clé ni compte à créer** (MediaManager a ses propres clés TMDB et Fanart.tv), tu **choisis comment ranger tes films** (par genre, un dossier par film, ou rien), **Jellyfin, Plex, Emby et Kodi** (bêta) prévenus après chaque changement, la **sauvegarde des réglages** et un bouton **« Signaler un problème »**.

<sub>L'appli se met à jour toute seule. Historique : [Versions](https://github.com/dev-webxdev/mediamanager/releases) · [site web](https://mediamanager.webxdev.cloud/nouveautes).</sub>

## 📸 Captures

<table>
<tr>
<td><img src="docs/img/films-fr.jpg" alt="Films par genre"><p align="center"><sub><b>Tes films, rangés par genre</b></sub></p></td>
<td><img src="docs/img/fiche-zoom-fr.jpg" alt="Fiche d'un film"><p align="center"><sub><b>Fiche détaillée : notes, qualité, bande-annonce</b></sub></p></td>
</tr>
<tr>
<td><img src="docs/img/tableau-fr.jpg" alt="Tableau de bord"><p align="center"><sub><b>Ta bibliothèque d'un coup d'œil</b></sub></p></td>
<td><img src="docs/img/clair-fr.jpg" alt="Thème clair"><p align="center"><sub><b>Thème clair (ou sombre, comme Windows)</b></sub></p></td>
</tr>
</table>

## 📥 Installation

1. **Télécharge** `MediaManager-Installer_x.y.z.exe` dans la [dernière version](https://github.com/dev-webxdev/mediamanager/releases/latest).
2. **Lance-le.** Si Windows affiche *« Windows a protégé votre ordinateur »*, clique sur **Informations complémentaires** → **Exécuter quand même**. <br><sub>Cet avertissement vient du fait que l'appli est nouvelle et pas encore signée numériquement : ce n'est pas le signe d'un problème.</sub>
3. **Laisse-toi guider.** Au premier lancement, MediaManager règle tout avec toi : langue, ta clé TheMovieDB gratuite, noms de fichiers, ton lecteur (Jellyfin, Emby, Plex ou Kodi) et tes dossiers. Puis il analyse ta bibliothèque.

**Il te faut :** Windows 10 ou 11 (64 bits) · un compte gratuit [TheMovieDB](https://www.themoviedb.org/) · tes films et séries sur ton PC, un disque externe ou un NAS.

Les mises à jour s'installent toutes seules. Pour désinstaller : *Paramètres Windows → Applications → MediaManager* (tes films ne sont jamais touchés).

## 🚀 Premiers pas

| | |
|---|---|
| **1. Ajoute tes dossiers** | Indique tes dossiers Films et Séries (sur le PC, un disque externe ou un NAS). |
| **2. Vérifie le plan** | L'appli reconnaît tout et te montre ce qu'elle va nommer, compléter et ranger — rien ne bouge sans ton accord. |
| **3. Clique sur « Tout faire »** | Fiches NFO, images, sous-titres et noms propres. Ton lecteur affiche tout tout de suite. |

## 🔌 Compatible avec

| Lecteur | Comment |
|---|---|
| **Jellyfin** | Lit directement les fiches NFO et les images · actualisé tout seul après chaque changement |
| **Plex** | Utilise les noms propres et les images · actualisé tout seul après chaque changement |
| **Kodi** | Lit directement les fiches NFO et les images · actualisé tout seul après chaque changement |
| **Emby** | Lit directement les fiches NFO et les images · actualisé tout seul après chaque changement |

## ⚖️ MediaManager ou tinyMediaManager ?

| | MediaManager | tinyMediaManager |
|---|---|---|
| **Prix** | Gratuit, tout inclus | Version complète 12 € / an (gratuite limitée à TMDB, sans sous-titres) |
| **« Tout faire » en un clic** | ✅ | À régler soi-même (options automatiques ou ligne de commande) |
| **Annulation** | ✅ chaque action, même longtemps après | Dernier renommage seulement (expérimental) |
| **Bandes-annonces plein écran dans l'appli** | ✅ | Ouvre un lecteur externe |
| **Lecteur prévenu après un changement** | ✅ Jellyfin, Emby, Plex, Kodi | Kodi seulement |
| **Mac / Linux** | ❌ Windows seulement | ✅ |

<sub>Comparatif fait d'après la documentation officielle de tinyMediaManager (v5.3), novembre 2026.</sub>

## 🔒 Confidentialité

Rien de personnel ne quitte ton PC : pas de compte, pas de publicité, pas de serveur à nous. Tes réglages, tes clés et la liste de tes films restent sur ton ordinateur.

Pour compléter ta bibliothèque, l'appli contacte directement (avec tes propres clés) TheMovieDB, et si tu le choisis OpenSubtitles, OMDb, Fanart.tv, YouTube (bandes-annonces) et ton propre serveur (Jellyfin, Emby, Plex ou Kodi). Elle vérifie les mises à jour sur GitHub et envoie une fois par jour un **signal anonyme d'utilisation** (seulement la version de l'appli : aucun nom, aucun fichier, aucun film), que tu peux couper dans *Réglages → Au démarrage*.

## ❓ Questions fréquentes

<details>
<summary><b>C'est vraiment gratuit ?</b></summary>
<br>Oui. Tout est compris, sans publicité et sans version payante.
</details>

<details>
<summary><b>Est-ce que ça peut abîmer mes fichiers ?</b></summary>
<br>Non. Les vidéos ne sont jamais modifiées : seuls leurs noms et dossiers changent, toujours après un aperçu. Chaque action s'annule depuis l'Historique, une suppression passe d'abord par une corbeille (7 jours), et si un déplacement est interrompu, tout est remis en place.
</details>

<details>
<summary><b>Ça marche avec mon NAS ?</b></summary>
<br>Oui, avec tout dossier réseau accessible depuis Windows (Synology, QNAP, partage Windows…). Les nouveaux fichiers sont même détectés tout seuls.
</details>

<details>
<summary><b>Pourquoi Windows affiche un avertissement à l'installation ?</b></summary>
<br>L'appli est nouvelle et pas encore signée numériquement, Windows SmartScreen ne la connaît donc pas encore. Clique sur <b>Informations complémentaires</b> → <b>Exécuter quand même</b>.
</details>

<details>
<summary><b>Il faut une clé TheMovieDB ?</b></summary>
<br>Oui, elle est gratuite : crée un compte sur themoviedb.org et demande une clé API (usage personnel). L'accueil guidé te montre exactement où cliquer. Les clés pour les sous-titres, les notes et les images en plus sont facultatives.
</details>

<details>
<summary><b>Mac ou Linux ?</b></summary>
<br>Windows seulement pour l'instant.
</details>

<details>
<summary><b>J'ai trouvé un bug / j'ai une idée</b></summary>
<br><a href="https://github.com/dev-webxdev/mediamanager/issues/new/choose">Ouvre un ticket</a> : un petit formulaire te guide. Pas de compte GitHub ? Utilise le formulaire du [site web](https://mediamanager.webxdev.cloud/#avis). Pour un bug, <i>Réglages → « Un bug ? Ouvrir le journal technique »</i> te donne un fichier à joindre.
</details>

## 🙏 Crédits

<img src="https://www.themoviedb.org/assets/2/v4/logos/v2/blue_short-8e7b30f73a4020692ccca9c88bafe5dcb6f8a62a4c6bc55cd9ba82bb2cd95f6c.svg" alt="TMDB" height="14">&nbsp; Ce produit utilise l'API de TMDB mais n'est ni approuvé ni certifié par TMDB.

Sous-titres par [OpenSubtitles.com](https://www.opensubtitles.com) · notes par [OMDb](https://www.omdbapi.com) · images en plus par [Fanart.tv](https://fanart.tv). Jellyfin, Plex, Kodi et Emby sont des marques de leurs propriétaires respectifs ; MediaManager n'a aucun lien avec eux.

<div align="center"><br><sub>Ce dépôt héberge les versions officielles de MediaManager.</sub></div>
