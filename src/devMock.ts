// Données factices pour prévisualiser l'interface dans un navigateur (npm run dev), hors Tauri.
import { mockIPC } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import type { AppData, MediaItem } from "./api";

const st = (n: boolean, p: boolean, f: boolean, t: boolean, s: boolean) => ({ nfo: n, poster: p, fanart: f, thumb: t, subtitles: s });
const m = (id: string, title: string, year: number, poster: string, backdrop: string, rating: number, extra: Partial<MediaItem> = {}): MediaItem => ({
  id, libraryId: "l1", kind: "movie", path: `D:\\Films\\${title} (${year})\\${title} (${year}).mkv`, guessTitle: title, guessYear: year,
  tmdbId: 1, confidence: 0.95, title, originalTitle: title, year, overview: "Un résumé de démonstration pour vérifier la mise en page de la fiche détaillée, avec plusieurs lignes de texte.",
  tagline: null, addedAt: 0, media: null, tmdbKind: null, posterPath: poster, backdropPath: backdrop, rating, runtime: 128, genres: ["Science-Fiction", "Action"], size: 8.4e9,
  status: st(true, true, true, false, false), episodes: [], lastError: null, ...extra,
});

const mi = (resolution: "4K" | "1080p" | "720p", hdr: string, langs: string[], subs: string[] = []) => ({
  width: resolution === "4K" ? 3840 : resolution === "1080p" ? 1920 : 1280, height: resolution === "4K" ? 1600 : resolution === "1080p" ? 800 : 536,
  resolution, videoCodec: "HEVC", hdr, durationMin: 148, size: 1,
  audio: langs.map((l) => ({ lang: l, codec: "EAC3", channels: 6, title: l === "fr" ? "VFF" : "" })),
  subs: subs.map((l) => ({ lang: l, forced: false, title: "" })),
});

const data: AppData = {
  settings: {
    fanartKey: "",
    tmdbToken: "demo", osApiKey: "", osUsername: "", osPassword: "", language: "fr-FR", fallbackLanguage: "en-US", subtitleLanguages: "fr",
    movieCreateFolder: false, movieFolderTemplate: "{title} ({year})", movieFileTemplate: "{title} ({year})", tvFolderTemplate: "{show} ({year})",
    seasonFolderTemplate: "Season {season:02}", episodeFileTemplate: "{show} - S{season:02}E{episode:02} - {episode_title}",
    overwrite: false, captureFallback: true, concurrency: 6, checkOnStartup: true, githubToken: "", subsSkipIfAudio: true, ignoredEpisodes: [], ignoredFilms: [], organize: "",
  },
  // « a_trier » : dossier d'arrivée (reconnu par son nom) où vient d'être posé Street Fighter
  libraries: [{ id: "l1", path: "D:\\Films", kind: "movie" }, { id: "l2", path: "D:\\Séries", kind: "tv" }, { id: "l3", path: "D:\\a_trier", kind: "movie" }],
  items: [
    m("a", "Matrix", 1999, "/f89U3ADr1oiB1s9GkdPOEpXUk5H.jpg", "/fNG7i7RqMErkcqhohV2a6cV1Ehy.jpg", 8.2, { media: mi("720p", "", ["fr"]) }),
    m("b", "Inception", 2010, "/oYuLEt3zVCKq57qu2F8dT7NIa6f.jpg", "/s3TBrRGB1iav7gFOCNx3H31MoES.jpg", 8.4, { status: st(true, true, true, true, true), addedAt: Math.floor(Date.now() / 1000), extRatings: { imdb: 8.8, imdbVotes: 2600000, rotten: 87, metacritic: 74 }, media: mi("4K", "Dolby Vision", ["fr", "en"], ["fr"]) }),
    m("c", "Interstellar", 2014, "/gEU2QniE6E77NI6lCU6MxlNBvIx.jpg", "/xJHokMbljvjADYdit5fK5VQsXEG.jpg", 8.5, { media: mi("1080p", "HDR10", ["en"]) }),
    m("d", "Dune", 2021, "/d5NXSklXo0qyIYkgV94XAgMIckC.jpg", "/jYEW5xZkZk2WTrdbMGAPFuBqbDc.jpg", 7.8, { confidence: 0.4 }),
    m("e", "film.inconnu.2003.x264", 2003, "", "", 0, { tmdbId: null, title: null, posterPath: null, guessTitle: "film inconnu", status: st(false, false, false, false, false), lastError: "Aucun résultat sur TMDB" }),
    m("f", "Le Fabuleux Destin d'Amélie Poulain", 2001, "/nSxDa3M9aMvGVLoItzWTepQ5h5d.jpg", "", 7.9, { status: st(false, false, false, false, false) }),
    {
      ...m("t1", "Breaking Bad", 2008, "/ztkUQFLlC19CCMYHW9o1zWhJRNq.jpg", "/tsRy63Mu5cu8etL1X7ZLyf7UP1M.jpg", 8.9),
      kind: "tv", libraryId: "l2", path: "D:\\Séries\\Breaking Bad",
      episodes: [1, 2, 3].map((e) => ({ path: `D:\\Séries\\Breaking Bad\\Saison 1\\Breaking.Bad.S01E0${e}.mkv`, season: 1, episode: e, episodeEnd: null, title: ["Chute libre", "Le Choix", "Dérapage"][e - 1], overview: null, stillPath: null, size: 1e9, status: st(e < 3, false, false, e === 1, false) })),
    },
  ],
};

// film fraîchement détecté dans le dossier à trier : à générer, puis renommer, puis ranger (Films › Action)
data.items.push(m("sf", "Street Fighter", 2026, "/d5NXSklXo0qyIYkgV94XAgMIckC.jpg", "/xJHokMbljvjADYdit5fK5VQsXEG.jpg", 6.9, {
  libraryId: "l3", path: "D:\\a_trier\\street.fighter.2026.1080p.WEB.mkv", guessTitle: "street fighter", genres: ["Action", "Aventure"],
  addedAt: Math.floor(Date.now() / 1000) + 60, confidence: 1, status: st(false, false, false, false, false),
}));
/** parcours du film du dossier à trier : renommé ? déplacé ? (« Plus tard » : rien ne change) */
const sf = { renamed: false, moved: false };
const inboxLibs = () => data.libraries.filter((l) => l.kind === "movie" && (l.inbox ?? /trier|inbox|download|telecharg/i.test(l.path.normalize("NFD").replace(/[\u0300-\u036f]/g, "")))).map((l) => l.id);
const sfItem = () => data.items.find((x) => x.id === "sf")!;
const sfFile = () => (sf.renamed ? "Street Fighter (2026).mkv" : "street.fighter.2026.1080p.WEB.mkv");

// beaucoup d'éléments pour tester le défilement
for (let n = 0; n < 40; n++) data.items.push({ ...data.items[n % 4], id: `dup${n}` });

// « localStorage.mm-mock-fresh = 1 » : simule un premier démarrage (pas de clé, pas de dossier)
try { if (localStorage.getItem("mm-mock-fresh")) { data.settings.tmdbToken = ""; data.libraries = []; } } catch { /* rien */ }

/** « localStorage.mm-mock-rich = 1 » : vraie bibliothèque variée des maquettes (captures du site). */
async function loadRich() {
  try { if (!localStorage.getItem("mm-mock-rich")) return; } catch { return; }
  await new Promise<void>((ok) => { const sc = document.createElement("script"); sc.src = "/mockups/data.js"; sc.onload = () => ok(); sc.onerror = () => ok(); document.head.appendChild(sc); });
  type F = { t: string; y: number; p: string; b: string; r: number; res: string; hdr: string; ov: string; g: string[]; eps: number; kind: "movie" | "tv"; added: number };
  const mm = (window as unknown as { MM?: { films: F[]; shows?: F[] } }).MM;
  const films = [...(mm?.films ?? []), ...(mm?.shows ?? []).map((s) => ({ ...s, kind: "tv" as const }))].filter((f) => f.p && f.b);
  if (!films.length) return;
  const now = Math.floor(Date.now() / 1000);
  data.items = films.map((f, i) => {
    const tv = f.kind === "tv";
    const genre = f.g[0] ?? "Autres";
    const it = m(`r${i}`, f.t, f.y, f.p, f.b, f.r, {
      kind: f.kind, libraryId: tv ? "l2" : "l1", overview: f.ov, genres: f.g,
      path: tv ? `D:\\Séries\\${f.t} (${f.y})` : `D:\\Films\\${genre}\\${f.t} (${f.y})\\${f.t} (${f.y}).mkv`,
      confidence: 1, addedAt: now - i * 3600 * 9, size: (tv ? 12 : 3) * 1e9 + ((i * 7919) % 13) * 1e9,
      status: st(true, true, true, i % 5 !== 0, i % 4 !== 0),
      media: mi((f.res || "1080p") as "4K" | "1080p" | "720p", f.hdr, i % 3 ? ["fr", "en"] : ["fr"], ["fr"]),
      extRatings: f.r ? { imdb: Math.min(9.3, Math.round((f.r + 0.3) * 10) / 10), imdbVotes: 100000 + i * 1371, rotten: 40 + ((i * 37) % 58), metacritic: 35 + ((i * 29) % 60) } : null,
      runtime: 95 + ((i * 13) % 60),
    });
    if (tv) it.episodes = Array.from({ length: Math.max(1, Math.min(f.eps || 8, 10)) }, (_, e) => ({ path: `D:\\Séries\\${f.t}\\Season 01\\${f.t} - S01E${String(e + 1).padStart(2, "0")}.mkv`, season: 1, episode: e + 1, episodeEnd: null, title: `Épisode ${e + 1}`, overview: null, stillPath: null, size: 1e9, status: st(true, true, true, true, true) }));
    return it;
  });
  // « mm-mock-big = 5000 » : très grosse bibliothèque (test de fluidité), copies des films de démonstration
  try {
    const big = Number(localStorage.getItem("mm-mock-big") ?? 0);
    const base = data.items.filter((x) => x.kind === "movie");
    for (let k = 0; big > 0 && data.items.length < big && base.length; k++) {
      const b = base[k % base.length];
      data.items.push({ ...b, id: `big${k}`, title: `${b.title} ${Math.floor(k / base.length) + 2}`, path: b.path.replace(".mkv", ` ${k}.mkv`), addedAt: b.addedAt - k * 60 });
    }
  } catch { /* rien */ }
  // « mm-mock-hero » : ce titre devient le dernier ajout (grande bannière)
  try { const h = localStorage.getItem("mm-mock-hero"); const it = data.items.find((x) => x.title === h); if (it) it.addedAt = now + 60; } catch { /* rien */ }
}

export async function installMock() {
  await loadRich();
  mockIPC((cmd, args) => {
    switch (cmd) {
      case "search_tmdb": return (args as { kind: string }).kind === "tv"
        ? [{ id: 188, kind: "tv", title: "Les Animaux du Bois de Quat'sous", originalTitle: "The Animals of Farthing Wood", year: 1993, overview: "Les animaux du bois menaient jadis une vie paisible…", posterPath: null, backdropPath: null, rating: 8.2 }]
        : [];
      case "needs_rename": return ["a", "c", ...(sf.renamed ? [] : ["sf"])];
      case "inbox_libraries": return inboxLibs();
      case "set_library_inbox": { const a = args as { id: string; inbox: boolean }; const l = data.libraries.find((x) => x.id === a.id); if (l) l.inbox = a.inbox; return [...data.libraries]; }
      case "needs_inbox": return !sf.moved && inboxLibs().includes("l3") ? [{ id: "sf", dir: "D:\\Films\\Action", label: "Films › Action" }] : [];
      case "preview_inbox": return (args as { ids: string[] }).ids.includes("sf") && !sf.moved ? [{ itemId: "sf", title: "Street Fighter", kind: "movie", ops: [], conflict: null, newItemPath: null,
        warnings: ["Ce déplacement demande une copie complète (4,2 Go) : ça peut prendre quelques minutes."],
        changes: [{ from: `a_trier › ${sfFile()}`, to: `Films › Action\\${sfFile()}` }] }] : [];
      case "generate": {
        const ids = (args as { ids: string[] }).ids;
        if (ids.includes("sf")) { const it = sfItem(); it.status = { ...st(true, true, true, true, true), trailer: true }; emit("item-updated", it); }
        return { ok: ids.length, failed: 0, subtitlesQuota: false, subtitlesUnavailable: false };
      }
      case "apply_rename": {
        const a = args as { plans: { itemId: string; changes: { from: string }[] }[] };
        if (a.plans.some((x) => x.itemId === "sf")) {
          const it = sfItem();
          // aperçu du dossier à trier : « a_trier › … » ; renommage : nom du fichier seul
          if (a.plans.some((x) => x.itemId === "sf" && x.changes[0]?.from.startsWith("a_trier"))) { sf.moved = true; it.libraryId = "l1"; } else sf.renamed = true;
          it.path = `${sf.moved ? "D:\\Films\\Action" : "D:\\a_trier"}\\${sfFile()}`;
          emit("item-updated", it);
        }
        return { moved: a.plans.length, errors: [] };
      }
      case "needs_genre": return ["b"];
      case "disk_space": return [{ path: "Y:\\", free: 75e9, total: 7.3e12 }];
      case "find_duplicates": return [{ key: "m1", title: "Chasse gardée", label: null, year: 2023, posterPath: null, kind: "movie", files: [
        { itemId: "a", path: "Y:\Films\Comédie\Chasse gardée\Chasse Gardée (2023).mkv", size: 9170720266, resolution: "1080p", hdr: "", source: "BluRay", keep: true },
        { itemId: "b", path: "Y:\Films\Chasse gardée (2023).mkv", size: 2100000000, resolution: "720p", hdr: "", source: "WEB-DL", keep: false }] },
        { key: "e1", title: "The 100", label: "S04E06", year: 2014, posterPath: null, kind: "tv", files: [
        { itemId: "c", path: "Y:\Séries\The 100\Season 04\The 100 - S04E06.mkv", size: 1200000000, resolution: "", hdr: "", keep: true },
        { itemId: "c", path: "Y:\Séries\The 100\Season 04\The 100 - S04E06.avi", size: 350000000, resolution: "SD", hdr: "", source: "", keep: false }] }];
      case "delete_duplicates": return { deleted: 2, freed: 2450000000, errors: [] };
      case "delete_items": return { deleted: 1, freed: 8400000000, errors: [] };
      case "report_info": return { version: "1.0.1", os: "Microsoft Windows [version 10.0.26300.1]", log: "2026-11-30 08:15 info — démarrage de MediaManager 1.0.1 —\n2026-11-30 08:15 info scan <chemin> : 281 films\n2026-11-30 08:16 warn Jellyfin <ip> : pas de réponse" };
      case "send_report": return null;
      case "undo_delete": return 1;
      case "history_list": return [
        { id: "3", at: Date.now() / 1000 - 600, kind: "delete", label: "Corbeille : « Inception »", count: 1, undone: false, expired: false },
        { id: "2", at: Date.now() / 1000 - 4000, kind: "rename", label: "Rangement par genre : « Jumanji »", count: 6, undone: false, expired: false },
        { id: "1", at: Date.now() / 1000 - 90000, kind: "rename", label: "Renommage : 3 éléments", count: 14, undone: true, expired: false }];
      case "undo_entry": return { moved: 6, errors: [] };
      case "diag_path": return null;
      case "plugin:dialog|open": return "D:\\Films";
      case "ytdlp_available": return false;
      case "trailer_info": return { local: null, youtube: "https://www.youtube.com/watch?v=YoHD9XEInc0" };
      case "download_trailer": return "D:\\Films\\Inception (2010)\\Inception (2010)-trailer.mp4";
      case "history_clear": return null;
      case "test_tmdb": return "Connexion TMDB OK";
      case "builtin_keys": return { tmdb: true, fanart: true };
      case "report_info": return { version: "1.0.6", os: "Windows 11", log: "info scan <chemin> ok" };
      case "test_omdb": if ((args as { key: string }).key === "bad") throw "Clé refusée par OMDb. As-tu cliqué sur le lien d'activation de l'e-mail ?"; return "Clé OMDb OK — test : « Inception », note IMDb 8.8";
      case "test_fanart": return "Clé Fanart.tv OK — test : 112 images trouvées pour « Inception »";
      case "add_library": data.libraries.push({ id: `l${data.libraries.length + 1}`, path: "D:\Films", kind: (args as { kind: "movie" }).kind }); return [...data.libraries];
      case "save_edits": return null;
      case "set_image": return null;
      case "image_choices": return [
        { kind: "poster", value: "/qJ2tW6WMUDux911r6m7haRef0WH.jpg", preview: "https://image.tmdb.org/t/p/w342/qJ2tW6WMUDux911r6m7haRef0WH.jpg", source: "TMDB", lang: "fr", width: 2000, height: 3000, score: 6 },
        { kind: "poster", value: "/1hRoyzDtpgMU7Dz4JF22RANzQO7.jpg", preview: "https://image.tmdb.org/t/p/w342/1hRoyzDtpgMU7Dz4JF22RANzQO7.jpg", source: "TMDB", lang: "en", width: 2000, height: 3000, score: 5 },
        { kind: "fanart", value: "/nMKdUUepR0i5zn0y1T4CsSB5chy.jpg", preview: "https://image.tmdb.org/t/p/w500/nMKdUUepR0i5zn0y1T4CsSB5chy.jpg", source: "TMDB", lang: null, width: 3840, height: 2160, score: 5 },
      ];
      case "episode_thumb": return null;
      // connexion rapide Jellyfin / Plex : jamais validée (pour tester l'arrêt de l'attente)
      case "jellyfin_qc_start": return { code: "123456", secret: "demo", page: "about:blank" };
      case "jellyfin_qc_check": (window as unknown as { __mmPolls: number }).__mmPolls = ((window as unknown as { __mmPolls?: number }).__mmPolls ?? 0) + 1; return null;
      case "plex_pin_start": return { id: 1, url: "about:blank" };
      case "plex_pin_check": (window as unknown as { __mmPolls: number }).__mmPolls = ((window as unknown as { __mmPolls?: number }).__mmPolls ?? 0) + 1; return null;
      case "can_undo_delete": return false;
      case "trash_info": return 12400000000;
      case "empty_trash": return 12400000000;
      case "preview_genre": return (args as { ids: string[] }).ids.includes("b") ? [{ itemId: "b", title: "Inception", kind: "movie", ops: [], conflict: null, newItemPath: null, warnings: [],
        changes: [{ from: "Inception (2010)\\Inception (2010).mkv", to: "Science-Fiction\\Inception (2010)\\Inception (2010).mkv" }] }] : [];
      case "move_targets": return [
        { dir: "Z:/films_enfants/Animation", label: "films_enfants › Animation", why: "Film pour enfants : bibliothèque des enfants", best: true },
        { dir: "Z:/films/Comédie", label: "films › Comédie", why: "Genre principal du film", best: false },
        { dir: "Z:/films", label: "films", why: "Racine de la bibliothèque", best: false },
        { dir: "Z:/films/Action", label: "films › Action", why: "Dossier de genre", best: false },
      ];
      case "preview_move": return { itemId: "x", title: "Démo", kind: "movie", changes: [{ from: "Démo (2020)/Démo (2020).mkv", to: "films_enfants › Animation/Démo (2020)/Démo (2020).mkv" }], ops: [], conflict: null, newItemPath: null, warnings: [] };
      case "check_update": return null; // pas de fausse mise à jour : elle cachait l'écran de l'aperçu
      case "get_cache":
        // résultat de la veille : Tokyo Drift était « à venir » -> doit apparaître comme sorti
        return (args as { name: string }).name === "missing"
          ? [{ id: 9, name: "Fast & Furious - Saga", posterPath: null, backdropPath: null, owned: [], missing: [],
              upcoming: [{ tmdbId: 3, title: "Fast & Furious : Tokyo Drift", year: 2006, releaseDate: "2006-06-01", posterPath: null, overview: null, rating: null, itemId: null }] }]
          : null;
      case "get_state": return data;
      case "can_undo": return true;
      case "ffmpeg_available": return true;
      case "analyze_sagas": return [
        { id: 1, libraryId: "l1", name: "Gladiator - Saga", posterPath: "/f89U3ADr1oiB1s9GkdPOEpXUk5H.jpg", status: "scattered",
          members: [
            { itemId: "g1", title: "Gladiator", year: 2000, posterPath: null, path: "", folder: "Action\\Gladiator (2000)" },
            { itemId: "g2", title: "Gladiator II", year: 2024, posterPath: null, path: "", folder: "Action" },
          ],
          targets: [{ path: "D:\\Films\\Action\\Gladiator", label: "Action\\Gladiator (nouveau dossier)", isNew: true },
            { path: "D:\\Films\\Action\\Gladiator (2000)", label: "Action\\Gladiator (2000) (1 film(s) déjà dedans)", isNew: false }],
          suggested: "D:\\Films\\Action\\Gladiator" },
        { id: 2, libraryId: "l1", name: "Fast & Furious - Saga", posterPath: "/oYuLEt3zVCKq57qu2F8dT7NIa6f.jpg", status: "mixed",
          members: [1, 2, 3, 4].map((n) => ({ itemId: `f${n}`, title: `Fast & Furious ${n}`, year: 2000 + n, posterPath: null, path: "", folder: "Action" })),
          targets: [{ path: "D:\\Films\\Action\\Fast & Furious", label: "Action\\Fast & Furious (nouveau dossier)", isNew: true }],
          suggested: "D:\\Films\\Action\\Fast & Furious" },
        { id: 3, libraryId: "l1", name: "Dune - Saga", posterPath: "/d5NXSklXo0qyIYkgV94XAgMIckC.jpg", status: "ok",
          members: [{ itemId: "d1", title: "Dune", year: 2021, posterPath: null, path: "", folder: "SF\\Dune" }, { itemId: "d2", title: "Dune : Deuxième partie", year: 2024, posterPath: null, path: "", folder: "SF\\Dune" }],
          targets: [], suggested: "" },
      ];
      case "missing_films": {
        const p = (tmdbId: number, title: string, year: number, poster: string | null, itemId: string | null, future = false) =>
          ({ tmdbId, title, year, releaseDate: future ? `${year}-06-15` : `${year}-03-01`, posterPath: poster, overview: null, rating: 6.8, itemId });
        return [
          { id: 9, name: "Fast & Furious - Saga", posterPath: null, backdropPath: null,
            owned: [p(1, "Fast and Furious", 2001, "/oYuLEt3zVCKq57qu2F8dT7NIa6f.jpg", "a"), p(2, "2 Fast 2 Furious", 2003, "/gEU2QniE6E77NI6lCU6MxlNBvIx.jpg", "b")],
            missing: [p(3, "Fast & Furious : Tokyo Drift", 2006, "/d5NXSklXo0qyIYkgV94XAgMIckC.jpg", null), p(4, "Fast & Furious 4", 2009, null, null)],
            upcoming: [p(5, "Fast X : Partie 2", 2027, "/f89U3ADr1oiB1s9GkdPOEpXUk5H.jpg", null, true)] },
          { id: 11, name: "Predator - Saga", posterPath: null, backdropPath: null,
            owned: [p(20, "Prey", 2022, null, "a")], missing: [p(21, "Predator", 1987, null, null), p(22, "Predator 2", 1990, null, null)], upcoming: [] },
          { id: 10, name: "Gladiator - Saga", posterPath: null, backdropPath: null,
            owned: [p(6, "Gladiator", 2000, "/f89U3ADr1oiB1s9GkdPOEpXUk5H.jpg", "a"), p(7, "Gladiator II", 2024, "/oYuLEt3zVCKq57qu2F8dT7NIa6f.jpg", "b")], missing: [], upcoming: [] },
        ];
      }
      case "missing_episodes": return [
        { itemId: "t1", tmdbId: 1396, name: "Arrow", posterPath: "/gKG5QGz5Ngf8fgWpBsWtlg5L2SF.jpg", status: "Ended", owned: 168, aired: 170, renumbered: false, next: null,
          gaps: [{ season: 3, aired: 23, owned: 21, whole: false, missing: [{ season: 3, episode: 22, title: "Ce qui est fait est fait", airDate: "2015-05-06" }, { season: 3, episode: 23, title: "Mon nom est Oliver Queen", airDate: "2015-05-13" }] }] },
        { itemId: "t1", tmdbId: 71912, name: "The Witcher", posterPath: null, status: "Returning Series", owned: 24, aired: 32, renumbered: false,
          next: { season: 5, episode: 1, title: "", airDate: "2026-12-12" },
          gaps: [{ season: 4, aired: 8, owned: 0, whole: true, missing: Array.from({ length: 8 }, (_, i) => ({ season: 4, episode: i + 1, title: "", airDate: "2025-10-30" })) }] },
      ];
      case "saga_plan": return [{ itemId: "saga-1", title: "Gladiator - Saga → Action\\Gladiator", kind: "movie", ops: [], conflict: null, newItemPath: null,
        changes: [{ from: "Action\\Gladiator (2000)\\Gladiator (2000).mkv", to: "Action\\Gladiator\\Gladiator (2000).mkv" }, { from: "Action\\Gladiator II (2024).mkv", to: "Action\\Gladiator\\Gladiator II (2024).mkv" }] }];
      case "preview_rename": if ((args as { ids: string[] }).ids.includes("sf")) return sf.renamed ? [] : [{ itemId: "sf", title: "Street Fighter", kind: "movie", ops: [], conflict: null, newItemPath: null,
        changes: [{ from: "street.fighter.2026.1080p.WEB.mkv", to: "Street Fighter (2026).mkv" }] }];
        return [{ itemId: "a", title: "Matrix", kind: "movie", ops: [], conflict: null, newItemPath: null,
        changes: [{ from: "matrix.1999.1080p\\The.Matrix.1999.1080p.BluRay.mkv", to: "Matrix (1999)\\Matrix (1999).mkv" }] }];
      default: return null;
    }
  }, { shouldMockEvents: true });
}
