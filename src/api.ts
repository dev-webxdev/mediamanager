import { invoke } from "@tauri-apps/api/core";
import { locale, t } from "./i18n";

export type Kind = "movie" | "tv";

export interface Status {
  nfo: boolean;
  poster: boolean;
  fanart: boolean;
  thumb: boolean;
  subtitles: boolean;
  /** bande-annonce téléchargée */
  trailer?: boolean;
}

export interface Episode {
  path: string;
  season: number;
  episode: number;
  episodeEnd: number | null;
  title: string | null;
  overview: string | null;
  stillPath: string | null;
  size: number;
  status: Status;
  unavailable?: string[];
}

export interface AudioTrack { lang: string; codec: string; channels: number; title: string }
export interface SubTrack { lang: string; forced: boolean; title: string }
export interface MediaInfo {
  width: number;
  height: number;
  resolution: "4K" | "1080p" | "720p" | "SD" | "";
  videoCodec: string;
  hdr: string;
  durationMin: number;
  audio: AudioTrack[];
  subs: SubTrack[];
  size: number;
}

/** "VF", "VO", "MULTI" ou "" */
export const langLabel = (m: MediaInfo) => {
  const fr = m.audio.some((a) => a.lang === "fr");
  const other = m.audio.some((a) => a.lang && a.lang !== "fr");
  return fr && other ? "MULTI" : fr ? "VF" : other ? "VO" : "";
};

/** Noms affichés des langues (traduits à la lecture). */
export const LANG_NAMES: Record<string, string> = {
  get fr() { return t("Français"); }, get en() { return t("Anglais"); }, get es() { return t("Espagnol"); },
  get de() { return t("Allemand"); }, get it() { return t("Italien"); }, get ja() { return t("Japonais"); },
  get ko() { return t("Coréen"); }, get pt() { return t("Portugais"); },
};

export interface MediaItem {
  id: string;
  libraryId: string;
  kind: Kind;
  path: string;
  guessTitle: string;
  guessYear: number | null;
  tmdbId: number | null;
  tmdbKind: Kind | null;
  confidence: number;
  title: string | null;
  originalTitle: string | null;
  year: number | null;
  overview: string | null;
  tagline: string | null;
  posterPath: string | null;
  backdropPath: string | null;
  rating: number | null;
  runtime: number | null;
  genres: string[];
  addedAt: number;
  media: MediaInfo | null;
  unavailable?: string[];
  audioOverride?: string | null;
  size: number;
  status: Status;
  episodes: Episode[];
  lastError: string | null;
  /** infos modifiées à la main */
  edits?: Edits | null;
  /** images choisies à la main (type → chemin TMDB ou adresse) */
  art?: Record<string, string>;
  /** notes IMDb / Rotten Tomatoes / Metacritic */
  extRatings?: { imdb?: number | null; imdbVotes?: number | null; rotten?: number | null; metacritic?: number | null } | null;
}

export interface Edits {
  title?: string | null;
  originalTitle?: string | null;
  year?: number | null;
  tagline?: string | null;
  overview?: string | null;
  genres?: string[] | null;
  rating?: number | null;
  tags?: string[];
}

export interface ImageChoice { kind: "poster" | "fanart" | "clearlogo" | "landscape"; value: string; preview: string; source: string; lang: string | null; width: number; height: number; score: number }

export interface Library {
  id: string;
  path: string;
  kind: Kind;
  /** « Dossier à trier » coché ou décoché à la main (absent : deviné d'après le nom du dossier) */
  inbox?: boolean;
}

export interface Settings {
  ignoredEpisodes: string[];
  ignoredFilms: number[];
  tmdbToken: string;
  fanartKey: string;
  /** clé OMDb : notes IMDb, Rotten Tomatoes et Metacritic */
  omdbKey?: string;
  /** « Mon lecteur » prévenu après un changement : "" (aucun), "jellyfin", "emby", "plex", "kodi" */
  playerKind?: string;
  playerUrl?: string;
  playerKey?: string;
  playerUser?: string;
  playerPass?: string;
  /** adresse et accès gardés pour chaque lecteur */
  playerSaved?: Record<string, { enabled?: boolean; url: string; key: string; user: string; pass: string }>;
  /** langue de l'interface, transmise au cœur de l'appli pour ses messages */
  uiLanguage?: string;
  osApiKey: string;
  osUsername: string;
  osPassword: string;
  language: string;
  fallbackLanguage: string;
  subtitleLanguages: string;
  movieCreateFolder: boolean;
  /** rangement des films : "genre", "folder", "none" ("" = pas encore choisi) */
  organize: string;
  movieFolderTemplate: string;
  movieFileTemplate: string;
  tvFolderTemplate: string;
  seasonFolderTemplate: string;
  episodeFileTemplate: string;
  overwrite: boolean;
  captureFallback: boolean;
  concurrency: number;
  checkOnStartup: boolean;
  /** compteur anonyme d'utilisation (une fois par jour : seulement la version) */
  usagePing?: boolean;
  githubToken: string;
  subsSkipIfAudio: boolean;
}

export interface AppData {
  settings: Settings;
  libraries: Library[];
  items: MediaItem[];
}

export interface SearchResult {
  id: number;
  kind: Kind;
  title: string;
  originalTitle: string;
  year: number | null;
  overview: string;
  posterPath: string | null;
  backdropPath: string | null;
  rating: number;
}

export interface GenOptions {
  nfo: boolean;
  images: boolean;
  thumbs: boolean;
  subtitles: boolean;
  /** télécharger la bande-annonce à côté du film (yt-dlp) */
  trailers?: boolean;
}

export interface Change {
  from: string;
  to: string;
}

export interface Plan {
  itemId: string;
  title: string;
  kind: Kind;
  changes: Change[];
  ops: unknown[];
  conflict: string | null;
  newItemPath: string | null;
  warnings?: string[];
}

export interface SagaMember {
  itemId: string;
  title: string;
  year: number | null;
  posterPath: string | null;
  path: string;
  folder: string;
}

export interface SagaTarget {
  path: string;
  label: string;
  isNew: boolean;
}

export interface Saga {
  id: number;
  libraryId: string;
  name: string;
  posterPath: string | null;
  status: "ok" | "mixed" | "scattered";
  members: SagaMember[];
  targets: SagaTarget[];
  suggested: string;
}

/** Destination proposée par « Déplacer vers… » */
export interface MoveTarget { dir: string; label: string; why: string; best: boolean }
/** Film d'un dossier à trier, avec sa destination proposée (« films › Action »). */
export interface InboxItem { id: string; dir: string; label: string }

export interface SagaPart {
  tmdbId: number;
  title: string;
  year: number | null;
  releaseDate: string | null;
  posterPath: string | null;
  overview: string | null;
  rating: number | null;
  itemId: string | null;
}

export interface SagaCompletion {
  id: number;
  name: string;
  posterPath: string | null;
  backdropPath: string | null;
  owned: SagaPart[];
  missing: SagaPart[];
  upcoming: SagaPart[];
}

export interface Ep { season: number; episode: number; title: string; airDate: string | null }
export interface SeasonGap { season: number; aired: number; owned: number; whole: boolean; missing: Ep[] }
export interface ShowCompletion {
  itemId: string;
  tmdbId: number;
  name: string;
  posterPath: string | null;
  status: string;
  owned: number;
  aired: number;
  gaps: SeasonGap[];
  next: Ep | null;
}
export const showMissing = (s: ShowCompletion) => s.gaps.reduce((n, g) => n + g.missing.length, 0);

export interface Progress {
  task: string;
  current: number;
  total: number;
  label: string;
  done: boolean;
}

export interface LogEntry {
  level: "info" | "warn" | "error" | "success";
  message: string;
  time?: number;
}

/** Clés de l'appli (TMDB, Fanart.tv) présentes dans cette version : les clés perso deviennent facultatives. */
export const builtin = { tmdb: false, fanart: false };
export const loadBuiltin = () => invoke<{ tmdb: boolean; fanart: boolean }>("builtin_keys").then((b) => Object.assign(builtin, b)).catch(() => builtin);
/** TMDB utilisable : clé perso ou clé de l'appli */
export const hasTmdb = (s: { tmdbToken: string }) => !!s.tmdbToken || builtin.tmdb;

/** Styles de rangement des films proposés au démarrage et dans les Réglages. */
export const ORGANIZE: { id: "genre" | "folder" | "none"; label: string; hint: string; example: string; createFolder: boolean }[] = [
  { id: "genre", label: "Par genre", hint: "Un dossier par genre (créé s'il n'existe pas), puis un dossier par film.", example: "Comédie\\Intouchables (2011)\\Intouchables (2011).mkv", createFolder: true },
  { id: "folder", label: "Un dossier par film", hint: "Chaque film dans son dossier, sans dossier de genre.", example: "Intouchables (2011)\\Intouchables (2011).mkv", createFolder: true },
  { id: "none", label: "Ne rien déplacer", hint: "Les fichiers sont seulement renommés, là où ils sont.", example: "Intouchables (2011).mkv", createFolder: false },
];

export const api = {
  getState: () => invoke<AppData>("get_state"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  addLibrary: (path: string, kind: Kind) => invoke<Library[]>("add_library", { path, kind }),
  removeLibrary: (id: string) => invoke<Library[]>("remove_library", { id }),
  /** full=false : scan rapide (seuls les dossiers modifiés sont relus) */
  scan: (full = true) => invoke<number>("scan", { full }),
  matchItems: (ids: string[]) => invoke<void>("match_items", { ids }),
  searchTmdb: (kind: Kind, query: string, year: number | null) => invoke<SearchResult[]>("search_tmdb", { kind, query, year }),
  /** Applique la même fiche TMDB à un ou plusieurs éléments. kind : type de la fiche (film / série). */
  setMatch: (itemIds: string[], tmdbId: number, kind?: Kind) => invoke<MediaItem>("set_match", { itemIds, tmdbId, kind }),
  /** « C'est bon » : confirme les identifications automatiques. */
  /** Langue audio indiquée à la main (fichiers sans langue), null pour retirer */
  setAudioLang: (ids: string[], lang: string | null) => invoke<void>("set_audio_lang", { ids, lang }),
  confirmMatch: (ids: string[]) => invoke<number>("confirm_match", { ids }),
  /** `rewrite` : refaire les fichiers choisis même s'ils existent déjà */
  generate: (ids: string[], options: GenOptions, rewrite = false) =>
    invoke<{ ok: number; failed: number; subtitlesQuota: boolean; subtitlesUnavailable: boolean }>("generate", { ids, options, rewrite }),
  /** ids des éléments pas encore renommés selon le modèle */
  needsRename: () => invoke<string[]>("needs_rename"),
  needsGenre: () => invoke<string[]>("needs_genre"),
  findDuplicates: () => invoke<DupGroup[]>("find_duplicates"),
  deleteItems: (ids: string[], permanent = false) => invoke<{ deleted: number; freed: number; errors: string[] }>("delete_items", { ids, permanent }),
  undoDelete: () => invoke<number>("undo_delete"),
  canUndoDelete: () => invoke<boolean>("can_undo_delete"),
  trashInfo: () => invoke<number>("trash_info"),
  emptyTrash: () => invoke<number>("empty_trash"),
  diskSpace: () => invoke<{ path: string; free: number; total: number }[]>("disk_space"),
  deleteDuplicates: (paths: string[]) => invoke<{ deleted: number; freed: number; errors: string[] }>("delete_duplicates", { paths }),
  previewGenre: (ids: string[]) => invoke<Plan[]>("preview_genre", { ids }),
  /** Films des dossiers à trier, avec leur destination proposée. */
  needsInbox: () => invoke<InboxItem[]>("needs_inbox"),
  previewInbox: (ids: string[]) => invoke<Plan[]>("preview_inbox", { ids }),
  /** Bibliothèques traitées comme « Dossier à trier » (case cochée ou nom reconnu). */
  inboxLibraries: () => invoke<string[]>("inbox_libraries"),
  setLibraryInbox: (id: string, inbox: boolean) => invoke<Library[]>("set_library_inbox", { id, inbox }),
  moveTargets: (id: string) => invoke<MoveTarget[]>("move_targets", { id }),
  previewMove: (id: string, dir: string) => invoke<Plan>("preview_move", { id, dir }),
  previewRename: (ids: string[]) => invoke<Plan[]>("preview_rename", { ids }),
  applyRename: (plans: Plan[], label?: string) => invoke<{ moved: number; errors: string[]; cancelled?: boolean }>("apply_rename", { plans, label }),
  /** Arrête le déplacement en cours (copie partielle effacée, source intacte). */
  cancelMove: () => invoke<void>("cancel_move"),
  /** Arrête le déplacement en cours puis ferme l'appli. */
  stopAndClose: () => invoke<void>("stop_and_close"),
  historyList: () => invoke<HistoryEntry[]>("history_list"),
  undoEntry: (id: string) => invoke<{ moved: number; errors: string[] }>("undo_entry", { id }),
  diagPath: () => invoke<string | null>("diag_path"),
  exportSettings: (path: string) => invoke<void>("export_settings", { path }),
  importSettings: (path: string) => invoke<[number, string[]]>("import_settings", { path }),
  reportInfo: () => invoke<{ version: string; os: string; log: string }>("report_info"),
  sendReport: (r: { kind: "bug" | "idee"; title: string; message: string; email: string; log: string | null; elapsed: number }) => invoke<void>("send_report", r),
  historyClear: () => invoke<void>("history_clear"),
  saveEdits: (id: string, edits: Edits | null) => invoke<MediaItem>("save_edits", { id, edits }),
  imageChoices: (id: string) => invoke<ImageChoice[]>("image_choices", { id }),
  setImage: (id: string, kind: string, value: string, preview: string) => invoke<MediaItem>("set_image", { id, kind, value, preview }),
  episodeThumb: (path: string) => invoke<string | null>("episode_thumb", { path }),
  canUndo: () => invoke<boolean>("can_undo"),
  undoRename: () => invoke<{ moved: number; errors: string[] }>("undo_rename"),
  missingEpisodes: (force = false) => invoke<ShowCompletion[]>("missing_episodes", { force }),
  analyzeQuality: (full = false) => invoke<number>("analyze_quality", { full }),
  fillGenres: () => invoke<number>("fill_genres"),
  missingFilms: (force = false) => invoke<SagaCompletion[]>("missing_films", { force }),
  getCache: <T,>(name: "sagas" | "missing" | "episodes") => invoke<T | null>("get_cache", { name }),
  analyzeSagas: () => invoke<Saga[]>("analyze_sagas"),
  sagaPlan: (sagaId: number, libraryId: string, target: string) => invoke<Plan[]>("saga_plan", { sagaId, libraryId, target }),
  testTmdb: (token: string) => invoke<string>("test_tmdb", { token }),
  testOmdb: (key: string) => invoke<string>("test_omdb", { key }),
  testPlayer: (kind: string, conn: { enabled: boolean; url: string; key: string; user: string; pass: string }) => invoke<string>("test_player", { kind, conn }),
  notifyPlayer: () => invoke<boolean>("notify_player"),
  jellyfinQcStart: (url: string) => invoke<{ code: string; secret: string; page: string }>("jellyfin_qc_start", { url }),
  jellyfinQcCheck: (url: string, secret: string) => invoke<{ url: string; key: string; server: string } | null>("jellyfin_qc_check", { url, secret }),
  jellyfinLogin: (url: string, user: string, pass: string) => invoke<{ url: string; key: string; server: string }>("jellyfin_login", { url, user, pass }),
  plexPinStart: (clientId: string) => invoke<{ id: number; url: string }>("plex_pin_start", { clientId }),
  plexPinCheck: (clientId: string, id: number) => invoke<string | null>("plex_pin_check", { clientId, id }),
  plexServers: (clientId: string, token: string) => invoke<{ name: string; url: string; token: string }[]>("plex_servers", { clientId, token }),
  testFanart: (key: string) => invoke<string>("test_fanart", { key }),
  testOpenSubtitles: (apiKey: string, username: string, password: string) =>
    invoke<string>("test_opensubtitles", { apiKey, username, password }),
  ffmpegAvailable: () => invoke<boolean>("ffmpeg_available"),
  ytdlpAvailable: () => invoke<boolean>("ytdlp_available"),
  allowTrailer: (id: string) => invoke<string | null>("allow_trailer", { id }),
  trailerInfo: (id: string) => invoke<{ local: string | null; youtube: string | null }>("trailer_info", { id }),
  /** lit la bande-annonce locale du film dans le lecteur de Windows (le chemin est retrouvé côté Rust) */
  playFile: (id: string) => invoke<void>("play_file", { id }),
  downloadTrailer: (id: string) => invoke<string>("download_trailer", { id }),
};

export const img = (path: string | null | undefined, size = "w342") =>
  !path ? null : path.startsWith("http") ? path : `https://image.tmdb.org/t/p/${size}${path}`;

export const displayTitle = (i: MediaItem) => i.title || i.guessTitle;
export const displayYear = (i: MediaItem) => i.year ?? i.guessYear;

/**
 * Ce qui manque pour qu'un élément soit complet, en clair.
 * Séries : compte par épisode (ex : « Sous-titres 12/64 ép. »).
 */
/** Présent sur le disque OU introuvable partout (TMDB / OpenSubtitles) : ne compte pas comme manquant. */
const okI = (i: MediaItem, key: keyof Status) => i.status[key] || (i.unavailable ?? []).includes(key);
const okE = (e: Episode, key: keyof Status) => e.status[key] || (e.unavailable ?? []).includes(key);

/** Ce qui n'existe nulle part, en clair (affiché en gris dans la fiche). */
export function unavailableLabels(i: MediaItem): string[] {
  const names: Record<string, string> = { poster: t("affiche (absente de TMDB)"), fanart: t("fanart (absent de TMDB)"), thumb: t("miniature"), subtitles: t("sous-titres (aucun sur OpenSubtitles)") };
  const keys = new Set([...(i.unavailable ?? []), ...i.episodes.flatMap((e) => e.unavailable ?? [])]);
  return [...keys].filter((k) => !(i.status as unknown as Record<string, boolean>)[k]).map((k) => names[k] ?? k);
}

export function missingParts(i: MediaItem, requireSubs: boolean): string[] {
  if (!i.tmdbId) return [t("Identification")];
  const out: string[] = [];
  const s = i.status;
  if (i.kind === "tv" && i.episodes.length) {
    const n = i.episodes.length;
    const count = (f: (e: Episode) => boolean) => i.episodes.filter(f).length;
    const nfoOk = count((e) => e.status.nfo);
    const thumbOk = count((e) => okE(e, "thumb"));
    const subOk = count((e) => okE(e, "subtitles"));
    if (!s.nfo) out.push(nfoOk < n ? t("NFO {ok}/{n} ép.", { ok: nfoOk, n }) : t("NFO de la série"));
    if (!okI(i, "poster")) out.push(t("Affiche"));
    if (!okI(i, "fanart")) out.push("Fanart");
    if (thumbOk < n) out.push(t("Vignettes {ok}/{n} ép.", { ok: thumbOk, n }));
    if (requireSubs && subOk < n) out.push(t("Sous-titres {ok}/{n} ép.", { ok: subOk, n }));
    return out;
  }
  if (!s.nfo) out.push("NFO");
  if (!okI(i, "poster")) out.push(t("Affiche"));
  if (!okI(i, "fanart")) out.push("Fanart");
  if (!okI(i, "thumb")) out.push(t("Miniature"));
  if (requireSubs && !okI(i, "subtitles")) out.push(t("Sous-titres"));
  return out;
}

/** « Saison 1 : ép. 21, 22, 23 · Saison 2 : ép. 1 » */
function episodeList(eps: Episode[]): string {
  const bySeason = new Map<number, number[]>();
  for (const e of eps) bySeason.set(e.season, [...(bySeason.get(e.season) ?? []), e.episode]);
  return [...bySeason.entries()]
    .sort((a, b) => a[0] - b[0])
    .map(([s, list]) => {
      const sorted = list.sort((a, b) => a - b);
      const shown = sorted.length > 25 ? `${sorted.slice(0, 25).join(", ")}… (+${sorted.length - 25})` : sorted.join(", ");
      return t("{season} : ép. {list}", { season: s === 0 ? t("Spéciaux") : t("Saison {n}", { n: s }), list: shown });
    })
    .join(" · ");
}

/** Détail de ce qui manque, une ligne par élément : { libellé, détail (épisodes concernés) }. */
export function missingDetails(i: MediaItem, requireSubs: boolean): { label: string; detail?: string }[] {
  if (!i.tmdbId) return [{ label: t("Identification") }];
  const s = i.status;
  const out: { label: string; detail?: string }[] = [];
  if (i.kind === "tv" && i.episodes.length) {
    const lacking = (f: (e: Episode) => boolean) => i.episodes.filter((e) => !f(e));
    const nfo = lacking((e) => e.status.nfo);
    if (!s.nfo && nfo.length === 0) out.push({ label: t("NFO de la série") });
    if (nfo.length) out.push({ label: "NFO", detail: episodeList(nfo) });
    if (!okI(i, "poster")) out.push({ label: t("Affiche") });
    if (!okI(i, "fanart")) out.push({ label: "Fanart" });
    const th = lacking((e) => okE(e, "thumb"));
    if (th.length) out.push({ label: t("Vignettes"), detail: episodeList(th) });
    const st = lacking((e) => okE(e, "subtitles"));
    if (requireSubs && st.length) out.push({ label: t("Sous-titres"), detail: episodeList(st) });
    return out;
  }
  if (!s.nfo) out.push({ label: "NFO" });
  if (!okI(i, "poster")) out.push({ label: t("Affiche") });
  if (!okI(i, "fanart")) out.push({ label: "Fanart" });
  if (!okI(i, "thumb")) out.push({ label: t("Miniature") });
  if (requireSubs && !okI(i, "subtitles")) out.push({ label: t("Sous-titres") });
  return out;
}

/** Saga « collectionnée » : au moins 2 films possédés (un spin-off seul, comme Prey, ne compte pas). */
export const isCollected = (s: SagaCompletion) => s.owned.length >= 2;

/** Ajouté il y a moins de 7 jours */
export const isNew = (i: MediaItem) => !!i.addedAt && Date.now() / 1000 - i.addedAt < 7 * 24 * 3600;

export const needsReview = (i: MediaItem) => !i.tmdbId || i.confidence < 0.6;
/** Complet = NFO + affiche + fanart + miniature (+ sous-titres si une clé OpenSubtitles est configurée). */
export const isComplete = (i: MediaItem, requireSubs: boolean) => missingParts(i, requireSubs).length === 0;

/** « 8,4 Go », « 1,25 To », « 350 Mo » (virgule à la française) */
export const formatSize = (b: number) => {
  const f = (n: number, d: number) => n.toLocaleString(locale(), { minimumFractionDigits: d, maximumFractionDigits: d });
  if (b > 1e12) return f(b / 1e12, 2) + " " + t("To");
  if (b > 1e9) return f(b / 1e9, 1) + " " + t("Go");
  return f(b / 1e6, 0) + " " + t("Mo");
};

/** Avancement d'un déplacement (événement « move-progress ») : « waiting » = une autre tâche tient
 * le verrou, « started » = attente finie, « copying » = copie entre deux disques ou espaces du NAS. */
export interface MoveStatus { phase: "waiting" | "started" | "copying" | "done"; file: string; done: number; total: number; waitingFor?: string | null }

/** « 6,1 / 16 Go · environ 9 min » d'après l'avancement et le temps déjà passé. */
export const moveLine = (s: MoveStatus, startedAt: number | null) => {
  // les deux nombres dans l'unité du total (« 0,4 / 16 Go », pas « 400 Mo / 16 Go »)
  const big = s.total > 1e9;
  const f = (n: number) => (n / (big ? 1e9 : 1e6)).toLocaleString(locale(), { minimumFractionDigits: big ? 1 : 0, maximumFractionDigits: big ? 1 : 0 });
  const sizes = `${f(s.done)} / ${f(s.total)} ${t(big ? "Go" : "Mo")}`;
  if (!startedAt || s.done <= 0 || s.total <= 0 || s.done >= s.total) return sizes;
  const elapsed = (Date.now() - startedAt) / 1000;
  if (elapsed < 3) return sizes;
  const left = (elapsed * (s.total - s.done)) / s.done;
  const eta = left < 60 ? t("moins d'une minute") : t("environ {n} min", { n: Math.ceil(left / 60) });
  return `${sizes} · ${eta}`;
};

export interface DupFile { itemId: string; path: string; size: number; resolution: string; hdr: string; source: string; keep: boolean }
export interface DupGroup { key: string; title: string; label: string | null; year: number | null; posterPath: string | null; kind: Kind; files: DupFile[] }

/** Source d'après le nom du fichier : WEBRip < WEB-DL < BluRay < Remux ("" si inconnue). */
export const sourceOf = (path: string): "" | "WEBRip" | "WEB-DL" | "BluRay" | "Remux" => {
  const n = (path.split(/[\\/]/).pop() ?? "").toLowerCase(); // chemins Windows (\) et réseau (/)
  if (/remux/.test(n)) return "Remux";
  if (/blu-?ray|bdrip|brrip|bd-?rip|bdremux/.test(n)) return "BluRay";
  if (/web-?dl|webdl/.test(n)) return "WEB-DL";
  if (/web-?rip/.test(n)) return "WEBRip";
  if (/[ ._-]web[ ._-]/.test(n)) return "WEB-DL";
  return "";
};

/** Rang de qualité : du plus faible (SD WEBRip) au meilleur (4K Remux). */
export const qualityRank = (i: MediaItem) => {
  const res = { SD: 0, "720p": 1, "1080p": 2, "4K": 3, "": -1 }[i.media?.resolution ?? ""] ?? -1;
  const src = { "": 0, WEBRip: 1, "WEB-DL": 2, BluRay: 3, Remux: 4 }[sourceOf(i.path)];
  return res * 10 + src;
};

export interface HistoryEntry { id: string; at: number; kind: "rename" | "delete"; label: string; count: number; undone: boolean; expired: boolean }

/** Retire les films manquants que l'utilisateur a cachés (il ne veut pas les avoir) : la saga peut devenir complète. */
export const withoutHiddenFilms = (data: SagaCompletion[] | null, hidden: number[]): SagaCompletion[] | null => {
  if (!data || !hidden.length) return data;
  const set = new Set(hidden);
  return data.map((s) => ({ ...s, missing: s.missing.filter((p) => !set.has(p.tmdbId)) }));
};

/** Retire les épisodes manquants que l'utilisateur a choisi d'ignorer (ex : un spécial compté par TMDB). */
export const withoutIgnored = (data: ShowCompletion[] | null, ignored: string[]): ShowCompletion[] | null => {
  if (!data || !ignored.length) return data;
  const set = new Set(ignored);
  return data.map((s) => {
    const gaps = s.gaps
      .map((g) => ({ ...g, missing: g.missing.filter((e) => !set.has(`${s.tmdbId}-${e.season}-${e.episode}`)) }))
      .filter((g) => g.missing.length > 0);
    return { ...s, gaps };
  });
};
