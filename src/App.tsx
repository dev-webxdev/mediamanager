import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { AppData, GenOptions, InboxItem, Kind, Library as LibraryFolder, LogEntry, MediaItem, MoveStatus, Progress, Settings, api, displayTitle, displayYear, formatSize, isCollected, isComplete, moveLine, needsReview } from "./api";
import { Filter, Layout, Library } from "./components/Library";
import { Detail } from "./components/Detail";
import { GenerateModal, LogModal, MatchModal, Modal, RenameModal } from "./components/Modals";
import { MoveModal } from "./components/MoveModal";
import { LibrariesPage, SettingsPage } from "./components/Pages";
import { SagasPage, sagaLoader } from "./components/Sagas";
import { MissingPage } from "./components/Missing";
import { EpisodesPage } from "./components/Episodes";
import { DuplicatesPage, SagaDupsModal } from "./components/Duplicates";
import { DeleteModal } from "./components/DeleteModal";
import { Welcome } from "./components/Welcome";
import { WhatsNewPage } from "./components/WhatsNew";
import { genreName, setUiLang, t, uiLang, uiLangChosen } from "./i18n";
import { TopNav } from "./components/TopNav";
import { Hero, PosterCard, Row, WideCard } from "./components/Rows";
import { NewsCard, ProgressToast, type News } from "./components/Activity";
import { HistoryPage } from "./components/History";
import { ReplacePage } from "./components/Replace";
import { Dashboard } from "./components/Dashboard";
import { downloadUpdate, findUpdate, restartToUpdate, type UpdateInfo } from "./updater";
import { getVersion } from "@tauri-apps/api/app";
import { IconAlert, IconCheck, IconInfo, IconRename, IconScan, IconSearch, IconSparkles, IconTrash, IconUndo, IconWand, IconX } from "./icons";
import type { Saga, SagaCompletion, ShowCompletion } from "./api";
import { hasTmdb, loadBuiltin, showMissing, withoutHiddenFilms, withoutIgnored } from "./api";

type View = "movie" | "tv" | "sagas" | "missing" | "episodes" | "dups" | "replace" | "home" | "libraries" | "settings" | "history" | "news";
type Sort = "title" | "year" | "rating" | "size" | "added";

/** Saisie en cours (champ texte, liste…) : les raccourcis clavier ne s'y appliquent pas. */
const isTyping = (el: EventTarget | null) =>
  el instanceof HTMLElement && (el.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName));

// après un redémarrage automatique de mise à jour : on revient au même endroit
// (lu une seule fois au chargement, et non à chaque rendu)
const resumed = (() => {
  try {
    const r = JSON.parse(localStorage.getItem("mm-resume") ?? "null");
    localStorage.removeItem("mm-resume");
    return r && Date.now() - r.at < 120000 ? (r as { view: View; filter: Filter }) : null;
  } catch { return null; }
})();

export default function App() {
  const [data, setData] = useState<AppData | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [view, setView] = useState<View>((resumed?.view as string) && (resumed?.view as string) !== "stats" ? resumed!.view : "home");
  const [filter, setFilter] = useState<Filter>(resumed?.filter ?? "all");
  const [sort, setSort] = useState<Sort>("title");
  const [layout, setLayout] = useState<Layout>("genre");
  const [genreIds, setGenreIds] = useState<string[] | null>(null);
  const [deleteIds, setDeleteIds] = useState<string[] | null>(null);
  const [undoDel, setUndoDel] = useState<string | null>(null);
  const [trash, setTrash] = useState(0);
  const refreshTrash = useCallback(() => { api.trashInfo().then(setTrash).catch(() => {}); }, []);
  const flowRef = useRef<("generate" | "rename" | "genre" | "inbox")[]>([]);
  /** « Compléter » sur un seul film : le parcours (générer, renommer, ranger) ne concerne que lui */
  const flowScope = useRef<Set<string> | null>(null);
  const [query, setQuery] = useState("");
  /** accueil guidé du premier démarrage (null : pas encore décidé) */
  const [welcome, setWelcome] = useState<boolean | null>(null);
  // menu du haut : transparent sur la grande image, noir dès qu'on fait défiler
  const [scrolled, setScrolled] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [detailId, setDetailId] = useState<string | null>(null);
  const [matchItems, setMatchItems] = useState<MediaItem[] | null>(null);
  const [genIds, setGenIds] = useState<string[] | null>(null);
  const [renameIds, setRenameIds] = useState<string[] | null>(null);
  // « Déplacer vers… » : film choisi, puis dossier choisi (aperçu)
  const [moveId, setMoveId] = useState<string | null>(null);
  const [moveDir, setMoveDir] = useState<string | null>(null);
  const [showLog, setShowLog] = useState(false);
  const [lowDisk, setLowDisk] = useState<{ free: number; total: number } | null>(null);
  const [disk, setDisk] = useState<{ free: number; total: number } | null>(null);
  const [lastScan, setLastScan] = useState<number | null>(null);
  const [lowDiskHidden, setLowDiskHidden] = useState(false);
  /** NAS presque plein (moins de 10 % libres) : tout ralentit, Jellyfin peut planter → on prévient. */
  const checkDisk = useCallback(() => {
    api.diskSpace().then((list) => {
      const tightest = [...list].sort((a, b) => a.free / a.total - b.free / b.total)[0];
      setDisk(tightest ? { free: tightest.free, total: tightest.total } : null);
      setLowDisk(tightest && tightest.free / tightest.total < 0.1 ? { free: tightest.free, total: tightest.total } : null);
    }).catch(() => {});
  }, []);
  const lastErr = useRef<{ msg: string; at: number }>({ msg: "", at: 0 });
  const [progress, setProgress] = useState<Progress | null>(null);
  // déplacement qui copie (autre espace du NAS) : suivi même fenêtre fermée ; fermeture de l'appli demandée pendant ce temps
  const [moveBg, setMoveBg] = useState<MoveStatus | null>(null);
  const moveStart = useRef<number | null>(null);
  const [closeAsk, setCloseAsk] = useState<MoveStatus | null>(null);
  const [closing, setClosing] = useState(false);
  // compteur (et non simple oui/non) : plusieurs tâches peuvent être en file
  const [busyCount, setBusyCount] = useState(0);
  const busy = busyCount > 0;
  const setBusy = useCallback((b: boolean) => setBusyCount((c) => Math.max(0, c + (b ? 1 : -1))), []);
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [flash, setFlash] = useState<{ msg: string; ok: boolean; id: number } | null>(null);
  const [canUndo, setCanUndo] = useState(false);
  const [sagas, setSagas] = useState<Saga[] | null>(null);
  const [sagaMove, setSagaMove] = useState<{ saga: Saga; target: string } | null>(null);
  // « Ranger ici » : d'abord la vérification des doublons de la saga, puis le rangement
  const [sagaDups, setSagaDups] = useState<{ saga: Saga; target: string } | null>(null);
  const [missing, setMissing] = useState<SagaCompletion[] | null>(null);
  const [episodes, setEpisodes] = useState<ShowCompletion[] | null>(null);
  const lastClick = useRef<string | null>(null);
  const busyRef = useRef(false);
  // derniers réglages connus : plusieurs clics rapides s'additionnent au lieu de s'écraser
  const settingsRef = useRef<Settings | null>(null);
  const viewRef = useRef<View>("movie");
  const filterRef = useRef<Filter>("all");
  const startupRan = useRef(false);
  const [news, setNews] = useState<News | null>(null);
  const [toRename, setToRename] = useState<Set<string>>(new Set());
  const [toGenre, setToGenre] = useState<Set<string>>(new Set());
  // films posés dans un dossier à trier (« a_trier »…), avec leur destination proposée
  const [toInbox, setToInbox] = useState<Map<string, InboxItem>>(new Map());
  const setInboxList = useCallback((l: InboxItem[]) => setToInbox(new Map(l.map((x) => [x.id, x]))), []);
  // « À ranger » = rangement par genre + films des dossiers à trier
  const toPlace = useMemo(() => new Set([...toGenre, ...toInbox.keys()]), [toGenre, toInbox]);
  // proposition « Déplacer … vers … ? » ouverte ; films remis à plus tard (pas reproposés pendant la session)
  const [inboxAsk, setInboxAsk] = useState<InboxItem[] | null>(null);
  const later = useRef<Set<string>>(new Set());
  const [dupCount, setDupCount] = useState(0);
  const [dupKinds, setDupKinds] = useState<Kind[]>([]);
  const refreshRename = useCallback(() => {
    api.needsRename().then((ids) => setToRename(new Set(ids))).catch((e) => console.error("needs_rename", e));
    api.needsGenre().then((ids) => setToGenre(new Set(ids))).catch((e) => console.error("needs_genre", e));
    api.needsInbox().then(setInboxList).catch((e) => console.error("needs_inbox", e));
    // les doublons comptent aussi dans le point rouge « Entretien »
    api.findDuplicates().then((g) => { setDupCount(g.length); setDupKinds(g.map((x) => x.kind)); }).catch((e) => console.error("find_duplicates", e));
  }, [setInboxList]);
  /** Après un renommage / rangement : les éléments traités quittent tout de suite « À renommer » / « À ranger »,
   *  puis tout est recalculé quand le NAS a fini de mettre à jour ses listes de fichiers. */
  /** « Mon lecteur » : prévenu une seule fois, 4 s après la dernière modification (plusieurs actions d'affilée = un seul appel). */
  const playerTimer = useRef<number | undefined>(undefined);
  const pingPlayer = useCallback(() => {
    window.clearTimeout(playerTimer.current);
    playerTimer.current = window.setTimeout(() => { api.notifyPlayer().catch(() => {}); }, 4000);
  }, []);
  const afterMove = useCallback((done: string[]) => {
    pingPlayer();
    const gone = new Set(done);
    setToRename((s) => new Set([...s].filter((id) => !gone.has(id))));
    setToGenre((s) => new Set([...s].filter((id) => !gone.has(id))));
    setToInbox((m) => new Map([...m].filter(([id]) => !gone.has(id))));
    setTimeout(refreshRename, 12000);
  }, [refreshRename, pingPlayer]);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [updateReady, setUpdateReady] = useState(false);
  const [updateHidden, setUpdateHidden] = useState(false);
  const [readyAt, setReadyAt] = useState(0);
  const [updatePhase, setUpdatePhase] = useState<"downloading" | "ready" | "restarting" | null>(null);
  const [updatedTo, setUpdatedTo] = useState<{ version: string; notes: string } | null>(null);
  const [appVersion, setAppVersion] = useState<string | null>(null);
  /** recherche de mise à jour (aussi lancée par le bouton de la page Nouveautés) */
  const checkUpdateRef = useRef<(() => Promise<boolean>) | null>(null);
  // version dont les nouveautés ont été vues (pastille sur « Nouveautés » sinon)
  const [newsSeen, setNewsSeen] = useState<string | null>(() => { try { return localStorage.getItem("mm-news-seen"); } catch { return null; } });
  useEffect(() => {
    if (view !== "news" || !appVersion) return;
    setNewsSeen(appVersion);
    try { localStorage.setItem("mm-news-seen", appVersion); } catch { /* rien */ }
  }, [view, appVersion]);
  const startedAt = useRef(Date.now());
  const restarting = useRef(false);
  /** version de la mise à jour déjà téléchargée */
  const readyVersion = useRef<string | null>(null);

  const notify = useCallback((msg: string, ok = true) => {
    const id = Date.now();
    setFlash({ msg, ok, id });
    setTimeout(() => setFlash((f) => (f?.id === id ? null : f)), ok ? 3500 : 7000);
  }, []);

  /** Après un scan : un film prêt (complet, bien nommé) resté dans un dossier à trier est proposé au rangement
   *  (jamais pendant un parcours ou une fenêtre ouverte, jamais de nouveau après « Plus tard »). */
  const quiet = useRef(true);
  const proposeArrivals = async (fresh: MediaItem[]) => {
    if (flowRef.current.length || !quiet.current) return;
    try {
      const [list, ren] = await Promise.all([api.needsInbox(), api.needsRename()]);
      setInboxList(list);
      const byId = new Map(fresh.map((i) => [i.id, i]));
      const rn = new Set(ren);
      const subs = !!settingsRef.current?.osApiKey;
      const ask = list.filter((x) => { const i = byId.get(x.id); return i && !later.current.has(x.id) && !rn.has(x.id) && isComplete(i, subs); });
      if (ask.length && !flowRef.current.length && quiet.current) setInboxAsk(ask);
    } catch (e) { console.error("needs_inbox", e); }
  };
  const proposeRef = useRef(proposeArrivals);
  proposeRef.current = proposeArrivals;

  /** Un fichier vient d'arriver (ou de partir) sur le NAS, appli ouverte : scan rapide automatique. */
  const autoPending = useRef(false);
  const autoCheck = async () => {
    if (busyRef.current || restarting.current) { autoPending.current = true; return; }
    autoPending.current = false;
    busyRef.current = true; // tout de suite : deux signaux du NAS coup sur coup ne lancent pas deux scans
    setBusy(true);
    try {
      const d0 = await api.getState();
      const before = new Set(d0.items.map((i) => i.id));
      const beforeEps = new Set(d0.items.flatMap((i) => i.episodes.map((e) => e.path.toLowerCase())));
      await api.scan(false);
      setLastScan(Date.now());
      await api.analyzeQuality(false).catch(() => {});
      await api.fillGenres().catch(() => 0); // genres des films reconnus tout seuls (rangées, rangement, conseils)
      const after = await api.getState();
      setData(after);
      refreshRename();
      proposeRef.current(after.items);
      const added = after.items.filter((i) => !before.has(i.id));
      const addedEps = after.items
        .filter((i) => i.kind === "tv" && before.has(i.id))
        .map((i) => ({ title: displayTitle(i), n: i.episodes.filter((e) => !beforeEps.has(e.path.toLowerCase())).length }))
        .filter((x) => x.n > 0);
      if (added.length || addedEps.length) {
        refreshIdeasRef.current();
        setNews({ movies: added.filter((i) => i.kind === "movie").length, shows: added.filter((i) => i.kind === "tv").length, released: [], newMissing: 0, toArrange: 0, newEpisodes: 0, addedEps });
      }
    } catch (e) {
      notify(String(e), false);
    } finally {
      setBusy(false);
      checkDisk();
      refreshTrash();
    }
  };
  const refreshIdeasRef = useRef<() => void>(() => {});
  const autoCheckRef = useRef(autoCheck);
  autoCheckRef.current = autoCheck;

  /** Au démarrage : derniers résultats tout de suite, puis vérification des nouveautés en arrière-plan. */
  const startupCheck = async (d: AppData) => {
    if (startupRan.current) return;
    startupRan.current = true;
    const [cs, cm, ce] = await Promise.all([
      api.getCache<Saga[]>("sagas").catch(() => null),
      api.getCache<SagaCompletion[]>("missing").catch(() => null),
      api.getCache<ShowCompletion[]>("episodes").catch(() => null),
    ]);
    if (cs) setSagas(cs);
    if (cm) setMissing(cm);
    if (ce) setEpisodes(ce);
    checkDisk();
    refreshTrash();
    api.canUndoDelete().then((ok) => ok && setUndoDel(t("Dernière mise à la corbeille"))).catch(() => {});
    if (!d.settings.checkOnStartup || !hasTmdb(d.settings) || d.libraries.length === 0) return;
    setBusy(true);
    try {
      const before = new Set(d.items.map((i) => i.id));
      const beforeEps = new Set(d.items.flatMap((i) => i.episodes.map((e) => e.path.toLowerCase())));
      await api.scan(false); // scan rapide : seuls les dossiers modifiés sont relus
      setLastScan(Date.now());
      await api.analyzeQuality(false).catch(() => {}); // qualité des nouveaux fichiers seulement
      await api.fillGenres().catch(() => 0); // genres des films reconnus tout seuls (rangées, rangement, conseils)
      const after = await api.getState();
      setData(after);
      const added = after.items.filter((i) => !before.has(i.id));
      // nouveaux épisodes ajoutés à des séries déjà connues
      const addedEps = after.items
        .filter((i) => i.kind === "tv" && before.has(i.id))
        .map((i) => ({ title: displayTitle(i), n: i.episodes.filter((e) => !beforeEps.has(e.path.toLowerCase())).length }))
        .filter((x) => x.n > 0);
      refreshRename();
      proposeRef.current(after.items);
      // analyses lourdes (TMDB + lecture de dossiers sur le NAS) : au plus toutes les 12 h ;
      // sinon les derniers résultats (déjà affichés) suffisent, la détection automatique fait le reste
      let lastIdeas = 0;
      try { lastIdeas = Number(localStorage.getItem("mm-last-ideas") ?? 0); } catch { /* stockage indisponible */ }
      const fresh = cs && cm && ce && Date.now() - lastIdeas < 12 * 3600 * 1000;
      if (fresh) {
        const n: News = { movies: added.filter((i) => i.kind === "movie").length, shows: added.filter((i) => i.kind === "tv").length, released: [], newMissing: 0, toArrange: 0, newEpisodes: 0, addedEps };
        if (n.movies || n.shows || n.addedEps.length) setNews(n);
        else notify(t("Bibliothèque vérifiée : rien de nouveau"));
        return;
      }
      try { localStorage.setItem("mm-last-ideas", String(Date.now())); } catch { /* stockage indisponible */ }
      const sg = await api.analyzeSagas(); // n'interroge TMDB que pour les nouveaux films
      setSagas(sg);
      const ms = await api.missingFilms(false); // sagas TMDB en mémoire 7 jours
      setMissing(ms);
      const es = await api.missingEpisodes(false).catch(() => null); // séries TMDB en mémoire 3 jours
      if (es) setEpisodes(es);
      const key = (s: ShowCompletion, e: { season: number; episode: number }) => `${s.tmdbId}-${e.season}-${e.episode}`;
      const prevEp = new Set((ce ?? []).flatMap((s) => s.gaps.flatMap((g) => g.missing.map((e) => key(s, e)))));
      const newEpisodes = ce && es ? es.flatMap((s) => s.gaps.flatMap((g) => g.missing.filter((e) => !prevEp.has(key(s, e))))).length : 0;
      const prevMissing = new Set((cm ?? []).flatMap((s) => s.missing.map((p) => p.tmdbId)));
      const prevUpcoming = new Set((cm ?? []).flatMap((s) => s.upcoming.map((p) => p.tmdbId)));
      const released = ms.filter(isCollected).flatMap((s) => s.missing.filter((p) => prevUpcoming.has(p.tmdbId)));
      const newMissing = cm ? ms.filter(isCollected).flatMap((s) => s.missing.filter((p) => !prevMissing.has(p.tmdbId) && !prevUpcoming.has(p.tmdbId))) : [];
      const n: News = {
        movies: added.filter((i) => i.kind === "movie").length,
        shows: added.filter((i) => i.kind === "tv").length,
        released: released.map((p) => p.title),
        newMissing: newMissing.length,
        toArrange: sg.filter((s) => s.status !== "ok").length,
        newEpisodes,
        addedEps,
      };
      if (n.movies || n.shows || n.released.length || n.newMissing || n.toArrange || n.newEpisodes || n.addedEps.length) setNews(n);
      else notify(t("Bibliothèque vérifiée : rien de nouveau"));
    } catch (e) {
      notify(String(e), false);
    } finally {
      setBusy(false);
      setProgress(null);
    }
  };

  useEffect(() => {
    // mode strict (dev) : l'effet est lancé deux fois, seul le dernier montage agit
    let alive = true;
    let updTimer: ReturnType<typeof setInterval> | undefined;
    Promise.all([api.getState(), loadBuiltin()]).then(([d]) => {
      if (!alive) return;
      setData(d);
      // premier démarrage : l'accueil guidé reste ouvert jusqu'à « Lancer le premier scan »
      setWelcome(!hasTmdb(d.settings) || d.libraries.length === 0);
      // déjà configurée (avant le choix de langue) : on reste en français sans rien demander
      if (hasTmdb(d.settings) && d.libraries.length > 0 && !uiLangChosen()) setUiLang("fr", false);
      // le cœur de l'appli écrit ses messages (journal, erreurs) dans la langue de l'interface
      if ((d.settings.uiLanguage ?? "fr") !== uiLang()) {
        const s2 = { ...d.settings, uiLanguage: uiLang() };
        api.saveSettings(s2).then(() => setData((x) => (x ? { ...x, settings: s2 } : x))).catch(() => {});
      }
      startupCheck(d);
      // nouvelle version : téléchargée en arrière-plan, installée en silence à la fermeture
      const lookForUpdate = async (): Promise<boolean> => {
        if (restarting.current) return true;
        const u = await findUpdate();
        if (!u) return false;
        // déjà téléchargée : inutile de tout recommencer toutes les 2 h
        if (readyVersion.current === u.version) return true;
        setUpdate(u);
        setUpdatePhase("downloading");
        try { localStorage.setItem("mm-update-notes", JSON.stringify({ version: u.version, notes: u.notes })); } catch { /* ignore */ }
        if (await downloadUpdate()) {
          readyVersion.current = u.version;
          setUpdateReady(true);
          setUpdatePhase("ready");
          setReadyAt(Date.now());
        } else setUpdatePhase(null);
        return true;
      };
      checkUpdateRef.current = lookForUpdate;
      lookForUpdate();
      updTimer = setInterval(lookForUpdate, 2 * 3600 * 1000);
      // juste après une mise à jour : on l'annonce, avec les nouveautés
      getVersion().then((v) => {
        setAppVersion(v);
        try {
          const prev = localStorage.getItem("mm-version");
          localStorage.setItem("mm-version", v);
          const n = JSON.parse(localStorage.getItem("mm-update-notes") ?? "null");
          // juste mis à jour : la page Nouveautés s'ouvre pour expliquer ce qui change
          if (prev && v && prev !== v) { setUpdatedTo({ version: v, notes: n?.version === v ? n.notes : "" }); setView("news"); }
        } catch { /* ignore */ }
      }).catch(() => {});
    }).catch((e) => { if (alive) setLoadError(String(e)); });
    api.canUndo().then(setCanUndo).catch(() => {});
    const un = [
      listen<MediaItem[]>("items", (e) => setData((d) => (d ? { ...d, items: e.payload } : d))),
      listen<MediaItem>("item-updated", (e) =>
        setData((d) => (d ? { ...d, items: d.items.map((i) => (i.id === e.payload.id ? e.payload : i)) } : d))),
      listen<Progress>("progress", (e) => setProgress(e.payload.done ? null : e.payload)),
      listen<MoveStatus>("move-progress", (e) => {
        const s = e.payload;
        if (s.phase === "copying" && (moveStart.current === null || s.done === 0)) moveStart.current = Date.now();
        if (s.phase === "done") { moveStart.current = null; setCloseAsk(null); }
        setMoveBg(s.phase === "done" || s.phase === "started" ? null : s);
      }),
      listen<MoveStatus>("close-blocked", (e) => setCloseAsk(e.payload)),
      listen("library-changed", () => { autoCheckRef.current(); }),
      listen<LogEntry>("log", (e) => {
        setLogs((l) => [...l.slice(-499), { ...e.payload, time: Date.now() }]);
        // une erreur ne reste pas cachée dans le Journal (au plus une alerte toutes les 8 s)
        if (e.payload.level === "error") {
          const now = Date.now();
          if (now - lastErr.current.at > 8000 || lastErr.current.msg !== e.payload.message) {
            lastErr.current = { msg: e.payload.message, at: now };
            notify(e.payload.message, false);
          }
        }
      }),
    ];
    return () => {
      alive = false;
      if (updTimer) clearInterval(updTimer);
      un.forEach((p) => p.then((f) => f()).catch(() => {}));
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  busyRef.current = busy;
  // aucune fenêtre ouverte : une proposition peut s'afficher sans rien interrompre
  quiet.current = !(genIds || renameIds || genreIds || inboxAsk || moveId || matchItems || deleteIds || sagaMove || sagaDups || welcome);
  // raccourcis : Ctrl+F = rechercher, Échap = revenir à la bibliothèque depuis une tâche
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
        const input = document.querySelector<HTMLInputElement>(".lib-head .search input");
        if (input) { e.preventDefault(); input.focus(); input.select(); }
      } else if (e.key === "Escape" && !e.defaultPrevented && !isTyping(e.target) && !document.querySelector(".overlay, .nf-wrap, .wz") && filterRef.current !== "all") {
        setFilter("all");
        setSelected(new Set());
      }
    };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, []);
  // un changement arrivé pendant une tâche : vérifié dès qu'elle se termine
  useEffect(() => {
    if (!busy && autoPending.current) { const t = setTimeout(() => autoCheckRef.current(), 1500); return () => clearTimeout(t); }
  }, [busy]);
  viewRef.current = view;
  filterRef.current = filter;
  useEffect(() => {
    // une tâche en cours : l'effet repart dès qu'elle se termine (sinon le redémarrage n'arrivait jamais)
    if (!updateReady || restarting.current || busy) return;
    const go = (onlyIfAway = false) => {
      if (restarting.current || busyRef.current) return;
      if (onlyIfAway && !document.hidden && document.hasFocus()) return; // revenu entre-temps : on attend // jamais pendant un scan, une génération, un renommage…
      restarting.current = true;
      setUpdatePhase("restarting");
      try { localStorage.setItem("mm-resume", JSON.stringify({ view: viewRef.current, filter: filterRef.current, at: Date.now() })); } catch { /* ignore */ }
      setTimeout(() => restartToUpdate().catch(() => { restarting.current = false; setUpdatePhase("ready"); }), 1800);
    };
    // trouvée juste après l'ouverture : on redémarre tout de suite (quelques secondes)
    if (readyAt - startedAt.current < 90000) { const tm = setTimeout(go, 1500); return () => clearTimeout(tm); }
    // sinon : dès que l'appli n'est plus utilisée (fenêtre réduite ou en arrière-plan)
    let away: ReturnType<typeof setTimeout> | undefined;
    const onHide = () => {
      if (!document.hidden && document.hasFocus()) return;
      clearTimeout(away);
      away = setTimeout(() => go(true), 20000);
    };
    window.addEventListener("blur", onHide);
    document.addEventListener("visibilitychange", onHide);
    if (!document.hasFocus()) onHide();
    return () => { clearTimeout(away); window.removeEventListener("blur", onHide); document.removeEventListener("visibilitychange", onHide); };
  }, [updateReady, readyAt, busy]);

  useEffect(() => { if (data?.settings) settingsRef.current = data.settings; }, [data?.settings]);

  const items = useMemo(() => data?.items ?? [], [data?.items]);
  const kind: Kind = view === "tv" ? "tv" : "movie";
  const ofKind = useMemo(() => items.filter((i) => i.kind === kind), [items, kind]);
  const requireSubs = !!data?.settings.osApiKey;
  // « complet » calculé une seule fois par élément (et non à chaque rendu, ni pour chaque compteur)
  const doneIds = useMemo(() => new Set(items.filter((i) => isComplete(i, requireSubs)).map((i) => i.id)), [items, requireSubs]);
  const done = useCallback((i: MediaItem) => doneIds.has(i.id), [doneIds]);
  const counts = useMemo(() => ({
    all: ofKind.length,
    review: ofKind.filter(needsReview).length,
    // « Incomplets » = tout ce qui manque, sous-titres compris (le détail est affiché sur chaque carte)
    incomplete: ofKind.filter((i) => !done(i)).length,
    rename: ofKind.filter((i) => toRename.has(i.id)).length,
    complete: ofKind.filter(done).length,
    genre: ofKind.filter((i) => toPlace.has(i.id)).length,
  }), [ofKind, done, toRename, toPlace]);

  const visible = useMemo(() => {
    const q = query.trim().toLowerCase();
    let list = ofKind.filter((i) => {
      if (filter === "review" && !needsReview(i)) return false;
      if (filter === "incomplete" && done(i)) return false;
      if (filter === "rename" && !toRename.has(i.id)) return false;
      if (filter === "complete" && !done(i)) return false;
      if (filter === "genre" && !toPlace.has(i.id)) return false;
      if (!q) return true;
      return [i.title, i.originalTitle, i.guessTitle, i.path, ...(i.genres ?? [])].some((x) => x?.toLowerCase().includes(q));
    });
    const by: Record<Sort, (a: MediaItem, b: MediaItem) => number> = {
      title: (a, b) => displayTitle(a).localeCompare(displayTitle(b), "fr", { sensitivity: "base" }),
      year: (a, b) => (displayYear(b) ?? 0) - (displayYear(a) ?? 0),
      rating: (a, b) => (b.rating ?? 0) - (a.rating ?? 0),
      size: (a, b) => b.size - a.size,
      added: (a, b) => (b.addedAt ?? 0) - (a.addedAt ?? 0) || displayTitle(a).localeCompare(displayTitle(b), "fr"),
    };
    return [...list].sort(by[sort]);
  }, [ofKind, filter, query, sort, done, toRename, toPlace]);

  const allTodo = useMemo(() => ({
    review: items.filter(needsReview).length,
    incomplete: items.filter((i) => !done(i)).length,
    rename: items.filter((i) => toRename.has(i.id)).length,
    genre: items.filter((i) => toPlace.has(i.id)).length,
  }), [items, done, toRename, toPlace]);
  const targets = useMemo(() => (selected.size ? [...selected] : visible.map((i) => i.id)), [selected, visible]);
  // Boutons proposés selon l'endroit où l'on est (filtre actif)
  type Action = "identify" | "confirm" | "rename" | "generate" | "undo" | "genre";
  const ACTIONS: Record<Filter, Action[]> = {
    all: ["identify", "confirm", "rename", "generate", "undo"],
    review: ["identify", "confirm"],
    incomplete: ["generate"],
    rename: ["rename", "undo"],
    complete: ["identify"],
    genre: ["genre"],
  };
  const can = (a: Action) => ACTIONS[filter].includes(a);
  const selectedNeedReview = selected.size > 0 && items.some((x) => selected.has(x.id) && x.tmdbId && needsReview(x));
  const detail = detailId ? items.find((i) => i.id === detailId) ?? null : null;

  const toggle = useCallback((id: string, shift: boolean) => {
    setSelected((prev) => {
      const s = new Set(prev);
      if (shift && lastClick.current) {
        const ids = visible.map((i) => i.id);
        const [a, b] = [ids.indexOf(lastClick.current), ids.indexOf(id)].sort((x, y) => x - y);
        if (a >= 0) ids.slice(a, b + 1).forEach((x) => s.add(x));
      } else if (s.has(id)) s.delete(id);
      else s.add(id);
      lastClick.current = id;
      return s;
    });
  }, [visible]);
  /** ouvrir la fiche : fonction stable, pour que les affiches (mémorisées) ne soient pas redessinées à chaque progression */
  const open = useCallback((id: string) => setDetailId(id), []);

  // ---- dérivés lourds, recalculés seulement quand la bibliothèque change ----
  const roots = useMemo(() => Object.fromEntries((data?.libraries ?? []).map((l) => [l.id, l.path])), [data?.libraries]);
  const genreOf = useCallback((i: MediaItem) => {
    const root = roots[i.libraryId] ?? "";
    const rel = i.path.slice(root.length).replace(/^[\\/]+/, "");
    const parts = rel.split(/[\\/]/);
    return parts.length > 1 ? parts[0] : "";
  }, [roots]);
  // dossiers de genre = premiers dossiers qui regroupent au moins 3 films ; le reste : « À ranger » / « Autres »
  const folderCount = useMemo(() => ofKind.reduce<Record<string, number>>((acc, i) => { const g = genreOf(i); if (g) acc[g] = (acc[g] ?? 0) + 1; return acc; }, {}), [ofKind, genreOf]);
  const groupOf = useCallback((i: MediaItem) => {
    if (toPlace.has(i.id)) return "À ranger";
    const g = genreOf(i);
    return g && folderCount[g] >= 3 ? g : "Autres";
  }, [toPlace, genreOf, folderCount]);
  const attention = useCallback((i: MediaItem) => needsReview(i) || !done(i) || toRename.has(i.id) || toPlace.has(i.id), [done, toRename, toPlace]);
  // ---- style « Écran noir » : grande bannière et rangées d'affiches ----
  const byAdded = useMemo(() => [...items].sort((a, b) => (b.addedAt ?? 0) - (a.addedAt ?? 0)), [items]);
  const home = useMemo(() => {
    const films = items.filter((i) => i.kind === "movie");
    const by = new Map<string, MediaItem[]>();
    // genres TMDB (le premier de chaque film) : fiable quel que soit le rangement des dossiers
    for (const f of films) { const g = f.genres?.[0]; if (g) { const l = by.get(g); if (l) l.push(f); else by.set(g, [f]); } }
    return {
      genres: [...by.entries()].filter(([, l]) => l.length >= 3).sort((a, b) => b[1].length - a[1].length).slice(0, 8),
      toComplete: items.filter((i) => i.tmdbId && !done(i)),
      toRename: items.filter((i) => toRename.has(i.id)),
      shows: items.filter((i) => i.kind === "tv"),
      lowRes: items.filter((i) => i.media && (i.media.resolution === "720p" || i.media.resolution === "SD")).length,
    };
  }, [items, done, toRename]);
  const shownEpisodes = useMemo(() => withoutIgnored(episodes, data?.settings.ignoredEpisodes ?? []), [episodes, data?.settings.ignoredEpisodes]);
  // bandeau « … mis à la corbeille · Annuler » : part tout seul après 20 s (l'Historique permet encore d'annuler pendant 7 jours)
  useEffect(() => {
    if (!undoDel) return;
    const tm = window.setTimeout(() => setUndoDel(null), 20000);
    return () => window.clearTimeout(tm);
  }, [undoDel]);
  const ignoredFilms = data?.settings.ignoredFilms;
  const hiddenFilms = useMemo(() => ignoredFilms ?? [], [ignoredFilms]);
  const shownMissing = useMemo(() => withoutHiddenFilms(missing, hiddenFilms), [missing, hiddenFilms]);
  const ideaCounts = useMemo(() => ({
    sagas: sagas ? sagas.filter((s) => s.status !== "ok").length : 0,
    missing: shownMissing ? shownMissing.filter(isCollected).reduce((a, s) => a + s.missing.length, 0) : 0,
    episodes: shownEpisodes ? shownEpisodes.reduce((a, s) => a + showMissing(s), 0) : 0,
  }), [sagas, shownMissing, shownEpisodes]);
  const logError = useMemo(() => logs.some((l) => l.level === "error"), [logs]);

  const run = async <T,>(fn: () => Promise<T>, done?: (r: T) => string | void) => {
    setBusy(true);
    try {
      const r = await fn();
      const m = done?.(r);
      if (m) notify(m);
    } catch (e) {
      notify(String(e), false);
    } finally {
      setBusy(false);
      setProgress(null);
    }
  };

  // rapide par défaut : seuls les dossiers modifiés depuis le dernier scan sont relus sur le NAS.
  // Maj + clic : scan complet (tout est relu).
  /** Après un scan : sagas, films et épisodes manquants remis à jour en arrière-plan (sans bloquer l'appli). */
  const refreshIdeas = () => {
    try { localStorage.setItem("mm-last-ideas", String(Date.now())); } catch { /* stockage indisponible */ }
    (async () => {
      setSagas(await api.analyzeSagas());
      setMissing(await api.missingFilms(false));
      setEpisodes(await api.missingEpisodes(false));
    })().catch((e) => console.error("analyses", e));
  };
  refreshIdeasRef.current = refreshIdeas;
  // après le scan : qualité et langues audio des nouveaux fichiers (sinon un film en français réclame des sous-titres)
  const scan = (full = false) => run(async () => {
    const n = await api.scan(full);
    await api.analyzeQuality(false).catch(() => {});
    await api.fillGenres().catch(() => 0); // genres des films reconnus tout seuls (rangées, rangement, conseils)
    const st = await api.getState();
    setData(st);
    proposeRef.current(st.items);
    return n;
  }, (n) => { refreshRename(); setLastScan(Date.now()); refreshIdeas(); return full ? t("Scan complet terminé : {n} élément(s)", { n }) : t("Scan terminé : {n} élément(s)", { n }); });
  const matchAgain = () => run(() => api.matchItems(targets), () => t("Identification terminée"));
  const generate = (ids: string[], o: GenOptions, rewrite = false) => {
    setGenIds(null);
    if (busy) notify(t("Génération ajoutée : elle démarre dès que la tâche en cours est terminée"));
    run(() => api.generate(ids, o, rewrite), (r) => {
      refreshRename();
      if (r.ok) pingPlayer();
      if (flowRef.current.length) setTimeout(goNextStep, 1200);
      const base = r.failed ? t("{ok} OK, {failed} en erreur (voir le Journal)", { ok: r.ok, failed: r.failed }) : t("Génération terminée : {n} élément(s) ✨", { n: r.ok });
      if (r.subtitlesQuota) {
        notify(t("{base} — ⚠️ Quota de sous-titres du jour atteint : les sous-titres manquants seront téléchargés en relançant après 01:00.", { base }), false);
        return;
      }
      if (r.subtitlesUnavailable) {
        notify(t("{base} — ⚠️ Sous-titres impossibles : vérifie ta clé OpenSubtitles dans Réglages (détail dans le Journal).", { base }), false);
        return;
      }
      return t("{base} (détail dans le Journal)", { base });
    });
  };
  const analyzeSagas = () => run(api.analyzeSagas, (r) => {
    setSagas(r);
    const n = r.filter((s) => s.status !== "ok").length;
    return n ? t("{n} saga(s) à ranger sur {total}", { n, total: r.length }) : t("{total} saga(s), toutes bien rangées ✨", { total: r.length });
  });
  const findMissing = () => run(() => api.missingFilms(true), (r) => {
    setMissing(r);
    const kept = r.filter(isCollected);
    const n = kept.reduce((a, s) => a + s.missing.length, 0);
    return n ? t("{n} film(s) manquant(s) dans {s} saga(s)", { n, s: kept.filter((s) => s.missing.length).length }) : t("Toutes tes sagas sont complètes ✨");
  });
  const findEpisodes = () => run(() => api.missingEpisodes(true), (r) => {
    setEpisodes(r);
    const n = r.reduce((a, s) => a + showMissing(s), 0);
    return n ? t("{n} épisode(s) manquant(s) dans {s} série(s)", { n, s: r.filter((s) => s.gaps.length).length }) : t("Toutes tes séries sont complètes ✨");
  });
  /** « Tout faire » : compléter, puis renommer, puis ranger par genre, puis sortir les films des
   *  dossiers à trier (aperçu à chaque étape). « Compléter » sur un film : les mêmes étapes, pour lui seul. */
  const flowAll = useRef(false);
  const flowItems = () => (flowAll.current ? items : ofKind).filter((i) => !flowScope.current || flowScope.current.has(i.id));
  const idsFor = (f: Filter) => flowItems().filter((i) => (f === "incomplete" ? i.tmdbId && !done(i) : f === "rename" ? toRename.has(i.id) : toGenre.has(i.id))).map((i) => i.id);
  const nextStep = () => {
    const step = flowRef.current.shift();
    if (!step) { flowScope.current = null; return; }
    if (step === "generate") { const ids = idsFor("incomplete"); if (ids.length) setGenIds(ids); else nextStep(); }
    else if (step === "rename") {
      // recalculé maintenant : la génération qui vient d'avoir lieu peut changer le nom attendu
      const scope = new Set(flowItems().map((i) => i.id));
      api.needsRename()
        .then((all) => {
          setToRename(new Set(all));
          const ids = all.filter((id) => scope.has(id));
          if (ids.length) setRenameIds(ids); else nextStepRef.current();
        })
        .catch(() => { const ids = idsFor("rename"); if (ids.length) setRenameIds(ids); else nextStepRef.current(); });
    }
    else if (step === "inbox") {
      // film posé dans un dossier à trier : « Déplacer « … » vers films › Action ? » (sauf « Plus tard »)
      const scope = new Set(flowItems().map((i) => i.id));
      api.needsInbox()
        .then((all) => {
          setInboxList(all);
          const ask = all.filter((x) => scope.has(x.id) && !later.current.has(x.id));
          if (ask.length) setInboxAsk(ask); else nextStepRef.current();
        })
        .catch(() => nextStepRef.current());
    }
    else if (step === "genre") {
      // recalculé maintenant : le renommage qui vient d'avoir lieu change ce qui reste à ranger
      // (sinon un film renommé à l'instant n'apparaissait qu'au « Tout faire » suivant)
      const scope = new Set(flowItems().map((i) => i.id));
      api.needsGenre()
        .then((all) => {
          setToGenre(new Set(all));
          const ids = all.filter((id) => scope.has(id));
          if (ids.length) setGenreIds(ids); else nextStepRef.current();
        })
        .catch(() => setGenreIds(idsFor("genre")));
    }
  };
  const nextStepRef = useRef(nextStep);
  nextStepRef.current = nextStep;
  const goNextStep = useCallback(() => nextStepRef.current(), []);
  const doEverything = (all = false) => {
    flowAll.current = all;
    flowScope.current = null;
    const c = all ? allTodo : counts;
    flowRef.current = [
      ...(c.incomplete ? ["generate" as const] : []),
      ...(c.rename ? ["rename" as const] : []),
      // après un renommage, un film peut avoir besoin d'être rangé : l'étape est vérifiée à ce moment-là
      ...(c.genre || c.rename ? ["genre" as const] : []),
      // dernière étape, vérifiée à ce moment-là : films des dossiers à trier
      "inbox" as const,
    ];
    nextStep();
  };
  /** Nouveau film : générer, juste après renommer, juste après le déplacer à sa place (s'il est dans un dossier à trier). */
  const completeFilm = (id: string) => {
    flowAll.current = true;
    flowScope.current = new Set([id]);
    flowRef.current = ["generate", "rename", "inbox"];
    nextStep();
  };

  const undo = () => run(api.undoRename, (r) => {
    pingPlayer();
    setCanUndo(false);
    if (sagas) api.analyzeSagas().then(setSagas).catch(() => {});
    return t("Annulé : {n} déplacement(s)", { n: r.moved });
  });
  const setLibraries = useCallback((l: LibraryFolder[]) => setData((d) => (d ? { ...d, libraries: l } : d)), []);
  const saveSettings = async (s: Settings) => {
    settingsRef.current = s;
    await api.saveSettings(s);
    setData((d) => (d ? { ...d, settings: settingsRef.current ?? s } : d));
  };

  if (!data) return <div className="app">{loadError && <div className="activity"><div className="flash err"><IconAlert width={16} />{loadError}</div></div>}</div>;
  const s = data.settings;
  const needsSetup = !hasTmdb(s) || data.libraries.length === 0;
  const hasSubs = !!s.osApiKey;
  const isGrid = view === "movie" || view === "tv";
  const isIdeas = view === "sagas" || view === "missing" || view === "episodes" || view === "dups" || view === "replace";
  const ideasCount = ideaCounts.sagas + ideaCounts.missing + ideaCounts.episodes + dupCount;
  const lastIdea: View = isIdeas ? view : "sagas";
  const featuredOf = (list: MediaItem[]) => list.find((i) => i.backdropPath && i.overview) ?? list.find((i) => i.backdropPath) ?? list[0] ?? null;
  const featured = featuredOf(byAdded);
  const featuredKind = featuredOf(byAdded.filter((i) => i.kind === kind));
  const heroActions = (i: MediaItem | null) => i && (<>
    {i.tmdbId && !done(i)
      ? <button className="btn w lg" onClick={() => completeFilm(i.id)}><IconSparkles />{t("Compléter")}</button>
      : <button className="btn w lg" onClick={() => open(i.id)}><IconCheck />{t("Tout est prêt")}</button>}
    <button className="btn grey lg" onClick={() => open(i.id)}><IconInfo />{t("Plus d'infos")}</button>
  </>);
  const homeGenres = home.genres;
  const posterRow = (list: MediaItem[]) =>
    list.slice(0, 40).map((i) => <PosterCard key={i.id} item={i} onOpen={open} attention={attention(i)} />);
  const goTask = (f: Filter, k: Kind) => { setView(k === "tv" ? "tv" : "movie"); setFilter(f); setSelected(new Set()); };
  const navSolid = scrolled || !(view === "home" || (isGrid && filter === "all" && !query.trim()));

  return (
    <div className="app">
      <TopNav active={view === "home" ? "home" : view === "movie" ? "movie" : view === "tv" ? "tv" : view === "news" ? "news" : isIdeas ? "ideas" : "settings"}
        newsDot={!!appVersion && newsSeen !== appVersion && view !== "news"} version={appVersion}
        ideasDot={ideasCount > 0} logError={logError} solid={navSolid} query={query}
        scanning={busy && progress?.task === "scan"} canScan={!busy && data.libraries.length > 0}
        onGo={(sec) => { setSelected(new Set()); setFilter("all"); setView(sec === "ideas" ? lastIdea : sec); }}
        onPage={(pg) => setView(pg)}
        onSearch={(q) => { setQuery(q); if (q && !isGrid) setView("movie"); }}
        onLog={() => setShowLog(true)}
        onScan={(full) => scan(full)} />

      <main className="main">
        {!isGrid && view !== "home" && (
          <div className="topbar">
            <h2>{isIdeas ? t("Entretien") : view === "news" ? t("Nouveautés") : t("Réglages")}</h2>
            {view !== "news" && <div className="seg">
              {(isIdeas
                ? ([["sagas", t("Sagas à ranger"), ideaCounts.sagas], ["missing", t("Films manquants"), ideaCounts.missing], ["episodes", t("Épisodes manquants"), ideaCounts.episodes], ["dups", t("Doublons"), dupCount], ["replace", t("À remplacer"), 0]] as [View, string, number][])
                : ([["settings", t("Réglages"), 0], ["libraries", t("Dossiers"), 0], ["history", t("Historique"), 0]] as [View, string, number][])
              ).map(([v, label, n]) => (
                <button key={v} className={view === v ? "on" : ""} onClick={() => setView(v)}>{label}{n > 0 && <span className="n">{n}</span>}</button>
              ))}
            </div>}
            {view === "sagas" && canUndo && <><span className="spacer" /><button className="btn" onClick={undo} disabled={busy}><IconUndo />{t("Annuler le dernier déplacement")}</button></>}
          </div>
        )}
        <div className={"content" + (selected.size ? " selecting" : "") + (isGrid ? " cine" : "") + (view === "home" ? " home" : "")} onScroll={(e) => setScrolled(e.currentTarget.scrollTop > 30)}>
          {view === "replace" && <ReplacePage items={items} onOpen={open} notify={notify} />}
          {view === "home" && (
            <Dashboard
              top={<Hero item={featured} actions={heroActions(featured)} />}
              middle={<>
                {byAdded.length > 0 && <Row title={t("Ajouts récents")} onMore={() => { setView("movie"); setLayout("recent"); setSort("added"); }}>
                  {byAdded.slice(0, 20).map((i) => <WideCard key={i.id} item={i} onOpen={open} sub={i.kind === "tv" ? t("Série") : undefined} />)}
                </Row>}
                {home.toComplete.length > 0 && <Row title={t("Continuer à compléter")} count={t("{n} à compléter", { n: home.toComplete.length })} onMore={() => goTask("incomplete", home.toComplete.some((i) => i.kind === "movie") ? "movie" : "tv")}>
                  {posterRow(home.toComplete)}
                </Row>}
                {toRename.size > 0 && <Row title={t("À renommer")} count={t("{n} élément(s)", { n: toRename.size })} onMore={() => goTask("rename", home.toRename.some((i) => i.kind === "movie") ? "movie" : "tv")}>
                  {posterRow(home.toRename)}
                </Row>}
              </>}
              bottom={<>
                {homeGenres.slice(0, 3).map(([g, l]) => <Row key={g} title={genreName(g)} count={t("{n} films", { n: l.length })} onMore={() => { setView("movie"); setLayout("genre"); }}>{posterRow(l)}</Row>)}
                {home.shows.length > 0 && <Row title={t("Séries")} count={t("{n} séries", { n: home.shows.length })} onMore={() => setView("tv")}>{posterRow(home.shows)}</Row>}
                {homeGenres.slice(3).map(([g, l]) => <Row key={g} title={genreName(g)} count={t("{n} films", { n: l.length })} onMore={() => { setView("movie"); setLayout("genre"); }}>{posterRow(l)}</Row>)}
              </>}
              items={items} roots={roots} todo={allTodo} disk={disk} lastScan={lastScan} busy={busy} trash={trash}
              onEmptyTrash={() => run(api.emptyTrash, (n) => { setUndoDel(null); refreshTrash(); checkDisk(); return t("Corbeille vidée : {size} libérés", { size: formatSize(n) }); })}
              ideas={{ replace: home.lowRes, missing: ideaCounts.missing, episodes: ideaCounts.episodes }}
              onTodo={(f) => {
                const has = (k: Kind) => items.some((i) => i.kind === k && (f === "review" ? needsReview(i) : f === "incomplete" ? !done(i) : f === "rename" ? toRename.has(i.id) : toPlace.has(i.id)));
                setView(has("movie") ? "movie" : "tv"); setFilter(f); setSelected(new Set());
              }}
              onEverything={() => doEverything(true)}
              onOpen={open}
              onIdea={(v) => setView(v)} />
          )}
          {view === "dups" && <DuplicatesPage busy={busy} notify={notify} onDone={() => { refreshRename(); checkDisk(); pingPlayer(); refreshTrash(); setUndoDel(t("Doublons mis à la corbeille")); }} />}
          {view === "news" && <WhatsNewPage current={appVersion} phase={updatePhase} newVersion={update?.version ?? null}
            onCheck={async () => (checkUpdateRef.current ? checkUpdateRef.current() : false)} />}
          {view === "history" && <HistoryPage busy={busy} notify={notify} onUndone={() => { pingPlayer(); refreshRename(); refreshTrash(); api.canUndo().then(setCanUndo).catch(() => {}); api.canUndoDelete().then((ok) => { if (!ok) setUndoDel(null); }).catch(() => {}); }} />}
          {view === "settings" && <SettingsPage settings={s} onSave={saveSettings} notify={notify}
            onDiag={() => api.diagPath().then((p) => { if (p) return revealItemInDir(p); }).catch((e) => notify(String(e), false))}
            identified={items.filter((i) => i.tmdbId).length} busy={busy}
            onRatingsAll={() => generate(items.filter((i) => i.tmdbId).map((i) => i.id), { nfo: true, images: false, thumbs: false, subtitles: false }, true)} />}
          {view === "episodes" && (
            <EpisodesPage data={shownEpisodes} busy={busy} onAnalyze={findEpisodes} onOpenItem={open} notify={notify}
              onIgnore={(keys) => { const cur = settingsRef.current ?? s; return saveSettings({ ...cur, ignoredEpisodes: [...new Set([...(cur.ignoredEpisodes ?? []), ...keys])] }).then(() => notify(t("{n} épisode(s) ignoré(s)", { n: keys.length }))).catch((e) => notify(String(e), false)); }} />
          )}
          {view === "missing" && (
            <MissingPage data={shownMissing} all={missing} hidden={hiddenFilms} busy={busy} onAnalyze={findMissing} onOpenItem={open} notify={notify}
              onHide={(ids, hide) => {
                const base = settingsRef.current ?? s;
                const cur = base.ignoredFilms ?? [];
                const next = hide ? [...new Set([...cur, ...ids])] : cur.filter((x) => !ids.includes(x));
                saveSettings({ ...base, ignoredFilms: next })
                  .then(() => notify(hide ? t("Film caché : il ne compte plus comme manquant") : t("Film remis dans les manquants")))
                  .catch((e) => notify(String(e), false));
              }} />
          )}
          {view === "sagas" && (
            <SagasPage sagas={sagas} busy={busy} onAnalyze={analyzeSagas} onMove={(saga, target) => setSagaDups({ saga, target })} />
          )}
          {view === "libraries" && (
            <LibrariesPage libraries={data.libraries} notify={notify} onInboxChange={refreshRename}
              setLibraries={setLibraries}
              onScan={() => { setView("movie"); scan(); }} />
          )}
          {isGrid && !needsSetup && ofKind.length === 0 && (
            <div className="empty">
              <h3>{t("Rien ici pour l'instant")}</h3>
              <p>{kind === "movie" ? t("Lance un scan pour découvrir tes films.") : t("Lance un scan pour découvrir tes séries.")}</p>
              <button className="btn primary" onClick={() => scan()} disabled={busy}><IconScan />{t("Scanner mes dossiers")}</button>
            </div>
          )}
          {isGrid && !needsSetup && ofKind.length > 0 && (
            <Library hero={filter === "all" && !query.trim() ? <Hero item={featuredKind} short actions={heroActions(featuredKind)} /> : null}
              renderRow={(title, list, group) => <Row key={group} title={title} count={t("{n} films", { n: list.length })}>{posterRow(list)}</Row>}
              kind={kind} filter={filter} setFilter={setFilter} layout={layout} setLayout={(l) => { setLayout(l); setSort(l === "recent" ? "added" : "title"); }}
              query={query} setQuery={setQuery} counts={counts} busy={busy} visible={visible} targets={targets} selected={selected}
              clearSelection={() => setSelected(new Set())} canUndo={canUndo} groupOf={groupOf} attention={attention}
              onEverything={() => doEverything(false)}
              dups={dupKinds.filter((k) => k === kind).length} onDups={() => setView("dups")}
              onFix={() => { const ids = new Set(targets); const l = items.filter((x) => ids.has(x.id)); if (l.length) setMatchItems(l); }}
              onConfirmAll={() => { const ids = new Set(targets); run(() => api.confirmMatch(items.filter((x) => ids.has(x.id) && x.tmdbId).map((x) => x.id)), (n) => t("{n} identification(s) validée(s)", { n })); }}
              places={toInbox}
              onGenerate={() => setGenIds(targets)} onRename={() => setRenameIds(targets)} onGenre={() => setGenreIds(targets)}
              onUndo={undo} onOpen={open} onToggle={toggle} />
          )}
        </div>
      </main>

      {selected.size > 0 && isGrid && (
        <div className="selbar">
          <b>{t("{n} sélectionné(s)", { n: selected.size })}</b>
          <button className="btn sm danger" onClick={() => setDeleteIds([...selected])} disabled={busy}><IconTrash width={16} />{t("Supprimer")}</button>
          {can("identify") && <button className="btn sm" onClick={matchAgain} disabled={busy}><IconWand width={16} />{t("Ré-identifier")}</button>}
          {can("identify") && <button className="btn sm" onClick={() => setMatchItems(items.filter((x) => selected.has(x.id)))}><IconSearch width={16} />{t("Identifier ensemble")}</button>}
          {can("confirm") && selectedNeedReview && <button className={"btn sm" + (filter === "review" ? " primary" : "")} disabled={busy} onClick={() => run(() => api.confirmMatch([...selected]), (n) => { setSelected(new Set()); return t("{n} identification(s) validée(s)", { n }); })}><IconCheck width={16} />{t("C'est bon")}</button>}
          {can("rename") && <button className={"btn sm" + (filter === "rename" ? " primary" : "")} onClick={() => setRenameIds([...selected])} disabled={busy}><IconRename width={16} />{t("Renommer")}</button>}
          {can("generate") && <button className="btn sm primary" onClick={() => setGenIds([...selected])}><IconSparkles width={16} />{t("Générer")}</button>}
          <button className="btn sm ghost icon" onClick={() => setSelected(new Set())}><IconX width={16} /></button>
        </div>
      )}

      <div className="activity" style={selected.size > 0 && isGrid ? { bottom: 92 } : undefined}>
        {update && updatePhase === "downloading" && (
          <div className="updpill"><span className="spin" /><span>{t("Téléchargement de la mise à jour {v}…", { v: update.version })}</span></div>
        )}
        {update && updatePhase === "ready" && !updateHidden && (
          <div className="updpill">
            <IconSparkles width={14} />
            <span>{t("Mise à jour {v} prête — l'appli redémarre toute seule dès que tu ne l'utilises pas", { v: update.version })}</span>
            <button className="btn primary sm" onClick={() => { restarting.current = true; setUpdatePhase("restarting"); setTimeout(() => restartToUpdate().catch((e) => { restarting.current = false; setUpdatePhase("ready"); notify(t("Mise à jour impossible : {e}", { e: String(e) }), false); }), 1200); }}>{t("Maintenant")}</button>
            <button className="btn ghost sm icon" title={t("Masquer")} onClick={() => setUpdateHidden(true)}><IconX width={13} /></button>
          </div>
        )}
        {undoDel && (
          <div className="updpill">
            <IconTrash width={14} />
            <span>{undoDel}</span>
            <button className="btn primary sm" disabled={busy} onClick={() => run(api.undoDelete, (n) => { pingPlayer(); setUndoDel(null); refreshRename(); refreshTrash(); return t("{n} élément(s) remis en place", { n }); })}><IconUndo width={14} />{(uiLang() === "en" ? "Undo" : "Annuler")}</button>
            <button className="btn ghost sm icon" title={t("Masquer")} onClick={() => setUndoDel(null)}><IconX width={13} /></button>
          </div>
        )}
        {lowDisk && !lowDiskHidden && (
          <div className="toast warnbox">
            <div className="tl"><IconAlert width={16} /><span><b>{t("Le disque est presque plein")}</b></span>
              <button className="btn ghost sm icon" title={t("Masquer")} onClick={() => setLowDiskHidden(true)}><IconX width={14} /></button></div>
            <div className="upd-notes">
              {t("{free} libres sur {total} ({pct} %). Sous 10 %, les scans, les copies et ton lecteur (Jellyfin, Plex, Kodi…) ralentissent beaucoup : libère de la place (onglet Doublons, corbeille du NAS).", { free: formatSize(lowDisk.free), total: formatSize(lowDisk.total), pct: Math.max(0, Math.round((lowDisk.free / lowDisk.total) * 100)) })}
            </div>
          </div>
        )}
        {updatedTo && (
          <div className="toast news">
            <div className="tl"><IconSparkles width={16} /><span><b>{t("MediaManager est à jour ({v})", { v: updatedTo.version })}</b></span>
              <button className="btn ghost sm icon" onClick={() => setUpdatedTo(null)}><IconX width={14} /></button></div>
            {view !== "news" && <button className="btn sm" style={{ marginTop: 8 }} onClick={() => { setView("news"); setUpdatedTo(null); }}>{t("Voir les nouveautés")}</button>}
          </div>
        )}
        {news && (
          <NewsCard news={news} onClose={() => setNews(null)} onGo={(g) => {
            setNews(null);
            if (g === "movies" || g === "shows") { setView(g === "movies" ? "movie" : "tv"); setSort("added"); setFilter("all"); }
            else if (g === "episodes-added") { setView("tv"); setFilter("rename"); }
            else setView(g);
          }} />
        )}
        {moveBg && !(genreIds || (moveId && moveDir) || renameIds || sagaMove || inboxAsk) && (
          <div className="updpill">
            <span className="spin" />
            <span>{moveBg.phase === "waiting"
              ? t("« {title} » : en attente de la fin de : {task}…", { title: moveBg.file, task: moveBg.waitingFor || t("une autre tâche") })
              : t("« {title} » : copie {line}", { title: moveBg.file, line: moveLine(moveBg, moveStart.current) })}</span>
            {moveBg.phase === "copying" && <button className="btn sm" onClick={() => api.cancelMove().catch(() => {})}>{t("Arrêter")}</button>}
          </div>
        )}
        {progress && <ProgressToast progress={progress} />}
        {flash && (
          <div className={"flash " + (flash.ok ? "ok" : "err")} onClick={() => setFlash(null)}>
            {flash.ok ? <IconCheck width={16} /> : <IconAlert width={16} />}{flash.msg}
          </div>
        )}
      </div>

      {(welcome ?? needsSetup) && (
        <Welcome settings={s} libraries={data.libraries} notify={notify} onSaveSettings={saveSettings}
          setLibraries={setLibraries}
          onDone={() => { setWelcome(false); setView("home"); scan(); }} />
      )}

      {updatePhase === "restarting" && (
        <div className="updscreen">
          <div className="brand-logo" style={{ width: 64, height: 64, borderRadius: 18 }}><span className="spin" style={{ width: 26, height: 26, borderWidth: 3 }} /></div>
          <h3>{t("Mise à jour vers {v}…", { v: update?.version })}</h3>
          <p>{t("MediaManager redémarre, ça ne prend que quelques secondes.")}</p>
        </div>
      )}
      {detail && (
        <Detail item={detail} busy={busy} requireSubs={requireSubs} notify={notify} toRename={toRename.has(detail.id)} onAudio={(lang) => run(() => api.setAudioLang([detail.id], lang), () => (lang ? t("Audio indiqué : français") : t("Langue audio retirée")))} onClose={() => setDetailId(null)}
          onFix={() => setMatchItems([detail])}
          onConfirm={() => run(() => api.confirmMatch([detail.id]), () => t("Identification validée"))}
          onGenerate={() => setGenIds([detail.id])}
          onRename={() => setRenameIds([detail.id])}
          onMove={() => setMoveId(detail.id)}
          onDelete={() => setDeleteIds([detail.id])} />
      )}
      {matchItems && matchItems.length > 0 && (
        <MatchModal items={matchItems} onClose={() => setMatchItems(null)}
          onDone={(i, n) => { setMatchItems(null); setSelected(new Set()); notify(n > 1 ? t("{n} éléments identifiés : {title}", { n, title: displayTitle(i) }) : t("Identifié : {title}", { title: displayTitle(i) })); }} />
      )}
      {genIds && <GenerateModal count={genIds.length} hasSubs={hasSubs} items={items.filter((i) => genIds.includes(i.id))} onClose={() => { setGenIds(null); flowRef.current = []; flowScope.current = null; }} onRun={(o) => generate(genIds, o)} />}
      {deleteIds && (
        <DeleteModal list={items.filter((i) => deleteIds.includes(i.id))} notify={notify} onClose={() => setDeleteIds(null)}
          onDone={(undoLabel) => { pingPlayer(); if (undoLabel) setUndoDel(undoLabel); setDeleteIds(null); setDetailId(null); setSelected(new Set()); refreshRename(); setTimeout(refreshRename, 12000); checkDisk(); refreshTrash(); }} />
      )}
      {genreIds && (() => {
        // films des dossiers à trier : vers leur bibliothèque ; les autres : dans le dossier de leur genre
        const inb = genreIds.filter((id) => toInbox.has(id));
        const gen = genreIds.filter((id) => !toInbox.has(id));
        const load = () => Promise.all([gen.length ? api.previewGenre(gen) : [], inb.length ? api.previewInbox(inb) : []]).then(([a, b]) => [...a, ...b]);
        return (
        <RenameModal ids={genreIds} load={load} onNothing={(x) => { setToGenre((s) => new Set([...s].filter((id) => !x.includes(id)))); setToInbox((m) => new Map([...m].filter(([id]) => !x.includes(id)))); }}
          title={inb.length ? t("Ranger les films") : t("Ranger par genre")} label={inb.length ? t("Rangement") : t("Rangement par genre")}
          confirm={inb.length && !gen.length ? t("Déplacer les films") : t("Ranger {n} film(s)", { n: genreIds.length })}
          onClose={() => { setGenreIds(null); flowRef.current = []; flowScope.current = null; }}
          onApplied={(m, ok, done) => { setGenreIds(null); setSelected(new Set()); notify(m, ok); api.canUndo().then(setCanUndo).catch(() => {}); afterMove(done); if (flowRef.current.length) setTimeout(goNextStep, 800); }} />
        );
      })()}
      {inboxAsk && (() => {
        // 3e proposition : « Déplacer « Street Fighter (2026) » vers films › Action ? »
        const one = inboxAsk.length === 1 ? inboxAsk[0] : null;
        const it = one ? items.find((x) => x.id === one.id) : null;
        const ids = inboxAsk.map((x) => x.id);
        const title = one && it
          ? t("Déplacer « {title} » vers {dest} ?", { title: `${displayTitle(it)}${displayYear(it) ? ` (${displayYear(it)})` : ""}`, dest: one.label })
          : t("Ranger {n} film(s) du dossier à trier ?", { n: inboxAsk.length });
        return (
          <RenameModal key={ids.join(",")} ids={ids} load={() => api.previewInbox(ids)} title={title} label={t("Rangement du dossier à trier")}
            confirm={one ? t("Déplacer") : t("Déplacer les films")} cancel={t("Plus tard")}
            onNothing={(x) => setToInbox((m) => new Map([...m].filter(([id]) => !x.includes(id))))}
            // « Plus tard » : le film reste dans « À ranger », mais n'est plus proposé pendant cette session
            onClose={() => { ids.forEach((id) => later.current.add(id)); setInboxAsk(null); flowRef.current = []; flowScope.current = null; }}
            onBackground={() => { setInboxAsk(null); flowRef.current = []; flowScope.current = null; }}
            onApplied={(m, ok, done) => { setInboxAsk(null); setSelected(new Set()); notify(m, ok); api.canUndo().then(setCanUndo).catch(() => {}); afterMove(done); if (flowRef.current.length) setTimeout(goNextStep, 800); else flowScope.current = null; }} />
        );
      })()}
      {moveId && !moveDir && (() => {
        const it = items.find((x) => x.id === moveId);
        return it ? <MoveModal id={moveId} title={displayTitle(it)} libraryRoot={data.libraries.find((l) => l.id === it.libraryId)?.path ?? null}
          onClose={() => setMoveId(null)} onPick={setMoveDir} /> : null;
      })()}
      {moveId && moveDir && (
        <RenameModal key={moveDir} load={() => api.previewMove(moveId, moveDir).then((p) => [p])} title={t("Aperçu du déplacement")} confirm={t("Déplacer")} label={t("Déplacement")}
          onClose={() => setMoveDir(null)}
          onBackground={() => { setMoveId(null); setMoveDir(null); }}
          onApplied={(m, ok, done) => { setMoveId((cur) => (cur === moveId ? null : cur)); setMoveDir((cur) => (cur === moveDir ? null : cur)); notify(m, ok); api.canUndo().then(setCanUndo).catch(() => {}); afterMove(done); }} />
      )}
      {renameIds && (
        <RenameModal ids={renameIds} onNothing={(x) => setToRename((s) => new Set([...s].filter((id) => !x.includes(id))))} onClose={() => { setRenameIds(null); flowRef.current = []; flowScope.current = null; }}
          onApplied={(m, ok, done) => { setRenameIds(null); setSelected(new Set()); notify(m, ok); api.canUndo().then(setCanUndo).catch(() => {}); afterMove(done); if (flowRef.current.length) setTimeout(goNextStep, 800); }} />
      )}
      {sagaDups && (
        <SagaDupsModal itemIds={sagaDups.saga.members.map((m) => m.itemId)} notify={notify} onCancel={() => setSagaDups(null)}
          onContinue={async (deleted) => {
            const { saga, target } = sagaDups;
            setSagaDups(null);
            if (!deleted) { setSagaMove({ saga, target }); return; }
            pingPlayer(); refreshRename(); checkDisk(); refreshTrash(); setUndoDel(t("Doublons mis à la corbeille"));
            // doublons supprimés : la saga est relue avant le rangement
            const fresh = await api.analyzeSagas().catch(() => null);
            if (!fresh) return;
            setSagas(fresh);
            const s = fresh.find((x) => x.id === saga.id && x.libraryId === saga.libraryId);
            if (s && s.status !== "ok") setSagaMove({ saga: s, target: s.targets.some((x) => x.path === target) ? target : s.suggested });
            else notify(t("Saga « {name} » bien rangée ✨", { name: saga.name }));
          }} />
      )}
      {sagaMove && (
        <RenameModal
          title={t("Ranger la saga « {name} »", { name: sagaMove.saga.name })}
          load={sagaLoader(sagaMove.saga, sagaMove.target)}
          label={t("Saga « {name} »", { name: sagaMove.saga.name })}
          confirm={t("Déplacer les films")}
          onClose={() => setSagaMove(null)}
          onApplied={(m, ok, done) => {
            setSagaMove(null);
            notify(m, ok);
            afterMove(done);
            api.canUndo().then(setCanUndo).catch(() => {});
            api.analyzeSagas().then(setSagas).catch(() => {});
          }}
        />
      )}
      {closeAsk && (
        <Modal title={t("Un déplacement est en cours")} onClose={() => { if (!closing) setCloseAsk(null); }}
          foot={<>
            <button className="btn" disabled={closing} onClick={() => setCloseAsk(null)}>{t("Attendre")}</button>
            <button className="btn danger" disabled={closing} onClick={() => { setClosing(true); api.stopAndClose().catch((e) => { setClosing(false); notify(String(e), false); }); }}>
              {closing ? <span className="spin" /> : <IconX />}{t("Arrêter et fermer")}
            </button>
          </>}>
          <p style={{ marginTop: 0 }}>
            {(moveBg ?? closeAsk).phase === "copying" && (moveBg ?? closeAsk).total > 0
              ? t("« {title} » est en train d'être copié ({line}).", { title: (moveBg ?? closeAsk).file, line: moveLine(moveBg ?? closeAsk, moveStart.current) })
              : t("Des fichiers sont en train d'être déplacés.")}
          </p>
          <p style={{ color: "var(--muted)", marginBottom: 0 }}>
            {closing ? t("Arrêt du déplacement et remise en ordre…") : t("Attendre : le déplacement continue, tu pourras fermer l'appli ensuite. Arrêter et fermer : la copie partielle est effacée, le film reste à sa place d'origine, puis l'appli se ferme.")}
          </p>
        </Modal>
      )}
      {showLog &&<LogModal logs={logs} onClose={() => setShowLog(false)} onClear={() => setLogs([])} />}
    </div>
  );
}
