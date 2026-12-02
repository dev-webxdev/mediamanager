import { openUrl } from "@tauri-apps/plugin-opener";
import { ReportModal } from "./ReportModal";
import { exportSettingsFile, restoreSettingsAndReload } from "../backup";
import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Kind, Library, Settings, api, builtin, ORGANIZE } from "../api";
import { IconCheck, IconFilm, IconFolder, IconPlus, IconTrash, IconTv, IconAlert, IconDownload, IconUndo } from "../icons";
import { setUiLang, t, uiLang, UiLang } from "../i18n";
import { ThemeChoice, setThemeChoice, themeChoice } from "../theme";

/** « Ajouter un dossier » : choix d'un ou plusieurs dossiers, ajoutés à la bibliothèque (Dossiers et premier démarrage). */
export async function addLibraryFolders(kind: Kind, libraries: Library[], setLibraries: (l: Library[]) => void, notify: (m: string, ok?: boolean) => void) {
  const dir = await open({ directory: true, multiple: true, title: kind === "movie" ? t("Dossier de films") : t("Dossier de séries") });
  if (!dir) return;
  let libs = libraries;
  for (const d of Array.isArray(dir) ? dir : [dir]) {
    try { libs = await api.addLibrary(d, kind); } catch (e) { notify(String(e), false); }
  }
  setLibraries(libs);
}

/* ─────────── Bibliothèques ─────────── */
export function LibrariesPage({ libraries, setLibraries, onScan, notify, onInboxChange }: {
  libraries: Library[]; setLibraries: (l: Library[]) => void; onScan: () => void; notify: (m: string, ok?: boolean) => void;
  /** case « Dossier à trier » changée : ce qui est « À ranger » est recalculé */
  onInboxChange?: () => void;
}) {
  const add = (kind: Kind) => addLibraryFolders(kind, libraries, setLibraries, notify);
  // dossiers à trier (case cochée, ou nom reconnu : « a_trier », « Téléchargements »…)
  const [inbox, setInbox] = useState<Set<string>>(new Set());
  useEffect(() => { api.inboxLibraries().then((ids) => setInbox(new Set(ids))).catch(() => {}); }, [libraries]);
  const setInboxFor = async (l: Library, on: boolean) => {
    try {
      setLibraries(await api.setLibraryInbox(l.id, on));
      onInboxChange?.();
    } catch (e) { notify(String(e), false); }
  };
  const remove = async (l: Library) => {
    if (!window.confirm(t("Retirer « {path} » de MediaManager ?\n\nTes fichiers ne sont PAS supprimés, mais les identifications faites dans l'appli pour ce dossier seront oubliées.", { path: l.path }))) return;
    try { setLibraries(await api.removeLibrary(l.id)); } catch (e) { notify(String(e), false); }
  };

  const block = (kind: Kind, title: string, text: string) => {
    const list = libraries.filter((l) => l.kind === kind);
    const Icon = kind === "movie" ? IconFilm : IconTv;
    return (
      <div className="section">
        <div className="inline" style={{ marginBottom: 4 }}>
          <h3 style={{ flex: 1 }}>{title}</h3>
          <button className="btn sm" onClick={() => add(kind)}><IconPlus width={16} />{t("Ajouter un dossier")}</button>
        </div>
        <p>{text}</p>
        {list.length === 0 && <div className="lib" style={{ color: "var(--faint)" }}>{t("Aucun dossier pour l'instant.")}</div>}
        {list.map((l) => (
          <div className="lib" key={l.id}>
            <div className="ic"><Icon /></div>
            <div className="p"><b title={l.path}>{l.path.split(/[\\/]/).filter(Boolean).pop()}</b><span>{l.path}</span>
              {kind === "movie" && (
                <label className="inbox-box">
                  <input type="checkbox" checked={inbox.has(l.id)} onChange={(e) => setInboxFor(l, e.target.checked)} />
                  {t("Dossier à trier (les films qui y arrivent sont proposés au rangement)")}
                </label>
              )}
            </div>
            <button className="btn ghost sm danger" onClick={() => remove(l)}><IconTrash width={16} />{t("Retirer")}</button>
          </div>
        ))}
      </div>
    );
  };

  return (
    <div className="page">
      {block("movie", t("Films"), t("Chaque dossier est parcouru avec tous ses sous-dossiers. Un film peut être seul dans son dossier ou mélangé avec d'autres."))}
      {block("tv", t("Séries"), t("Un sous-dossier par série (ex : Séries\\Breaking Bad\\Saison 1\\…). Les épisodes sont détectés via S01E02, 1x02 ou le dossier « Saison 1 »."))}
      <button className="btn primary" onClick={onScan} disabled={libraries.length === 0}><IconFolder />{t("Scanner maintenant")}</button>
    </div>
  );
}

/* ─────────── Réglages ─────────── */
export const LANGS = [
  ["fr-FR", "Français (France)"], ["fr-CA", "Français (Canada)"], ["en-US", "Anglais (US)"], ["en-GB", "Anglais (UK)"],
  ["es-ES", "Espagnol"], ["de-DE", "Allemand"], ["it-IT", "Italien"], ["pt-BR", "Portugais (Brésil)"], ["ja-JP", "Japonais"],
];

const exampleVars: Record<string, string> = {
  "{title}": "Le Seigneur des anneaux : La Communauté de l'anneau", "{original_title}": "The Lord of the Rings",
  "{year}": "2001", "{show}": "Breaking Bad", "{season:02}": "01", "{season}": "1", "{episode:02}": "05", "{episode}": "5",
  "{episode_title}": "Gray Matter", "{quality}": "1080p BluRay", "{resolution}": "1080p", "{source}": "BluRay",
};

/** Choix simples pour les noms de fichiers (le modèle reste modifiable à la main en dessous). */
export const MOVIE_PRESETS: [string, string][] = [
  ["Titre (année)", "{title} ({year})"],
  ["Titre (année) - qualité", "{title} ({year}) - {quality}"],
  ["Titre original (année)", "{original_title} ({year})"],
];
export const EPISODE_PRESETS: [string, string][] = [
  ["Série - S01E05 - Titre de l'épisode", "{show} - S{season:02}E{episode:02} - {episode_title}"],
  ["Série - S01E05", "{show} - S{season:02}E{episode:02}"],
  ["Série S01E05 Titre de l'épisode", "{show} S{season:02}E{episode:02} {episode_title}"],
];
export const preview = (tpl: string, tv = false) => {
  let s = tpl;
  for (const [k, v] of Object.entries(exampleVars)) s = s.split(k).join(tv && k === "{year}" ? "2008" : v);
  return s.replace(/: /g, " - ").replace(/[<>"|?*]/g, "").replace(/\s+/g, " ");
};

/** « Mon lecteur » : les lecteurs prévenus après chaque changement (Jellyfin et Plex peuvent l'être ensemble). */
type Conn = { enabled: boolean; url: string; key: string; user: string; pass: string };
const PLAYERS: [string, string][] = [["jellyfin", "Jellyfin"], ["plex", "Plex"], ["emby", "Emby"], ["kodi", "Kodi"]];
const PLAYER_HELP: Record<string, { url: string; key: string }> = {
  jellyfin: { url: "http://192.168.1.20:8096", key: "Jellyfin → Tableau de bord → Clés API → « + », donne un nom (MediaManager) et copie la clé." },
  emby: { url: "http://192.168.1.20:8096", key: "Emby → Paramètres du serveur → Clés API → « Nouvelle clé API », puis copie-la." },
  plex: { url: "http://192.168.1.20:32400", key: "Dans Plex (navigateur), ouvre un film → « … » → « Obtenir des infos » → « Afficher le XML » : le jeton est la fin de l'adresse, après « X-Plex-Token= »." },
  kodi: { url: "http://192.168.1.30:8080", key: "Kodi → Paramètres → Services → Contrôle : active « Autoriser le contrôle à distance via HTTP » et choisis un nom d'utilisateur et un mot de passe." },
};
/** Identifiant de cette installation auprès de plex.tv (même valeur à chaque connexion). */
function plexClientId() {
  try {
    let id = localStorage.getItem("mm-plex-client");
    if (!id) { id = "mediamanager-" + Math.random().toString(36).slice(2) + Date.now().toString(36); localStorage.setItem("mm-plex-client", id); }
    return id;
  } catch { return "mediamanager-desktop"; }
}

export function PlayerSection({ s, set }: { s: Settings; set: <K extends keyof Settings>(k: K, v: Settings[K]) => void }) {
  const props = s;
  // réglages d'un lecteur ; l'ancien réglage à un seul lecteur (0.1.47 à 0.1.50) est repris tel quel
  const conn = (k: string, s: Settings = props): Conn => {
    const c = s.playerSaved?.[k];
    if (c) return { enabled: !!c.enabled, url: c.url ?? "", key: c.key ?? "", user: c.user ?? "", pass: c.pass ?? "" };
    if (s.playerKind === k) return { enabled: true, url: s.playerUrl ?? "", key: s.playerKey ?? "", user: s.playerUser ?? "", pass: s.playerPass ?? "" };
    return { enabled: false, url: "", key: "", user: "", pass: "" };
  };
  // dernière version des réglages : une connexion Plex / Jellyfin qui se termine après 1 min d'attente
  // ne doit pas écraser ce qui a été modifié entre-temps (closure figée au clic)
  const sRef = useRef(s);
  sRef.current = s;
  const update = (k: string, patch: Partial<Conn>) => {
    const cur = sRef.current;
    const all: Record<string, Conn> = {};
    for (const [p] of PLAYERS) all[p] = conn(p, cur);
    all[k] = { ...all[k], ...patch };
    const next = { ...(cur.playerSaved ?? {}), ...all };
    sRef.current = { ...cur, playerSaved: next, ...(cur.playerKind ? { playerKind: "", playerUrl: "", playerKey: "" } : {}) };
    set("playerSaved", next);
    if (cur.playerKind) { set("playerKind", ""); set("playerUrl", ""); set("playerKey", ""); } // ancien réglage : remplacé
  };
  return (
    <div className="section">
      <h3>{t("Mon lecteur")}</h3>
      <p>{t("Facultatif. Après un renommage, une génération ou une suppression, l'appli prévient Jellyfin et/ou Plex : ils actualisent leur bibliothèque tout de suite au lieu d'attendre leur prochain scan.")}</p>
      <div className="players">
        {PLAYERS.map(([k, name]) => <PlayerCard key={k} kind={k} name={name} c={conn(k)} update={(p) => update(k, p)} />)}
      </div>
    </div>
  );
}

function PlayerCard({ kind, name, c, update }: { kind: string; name: string; c: Conn; update: (p: Partial<Conn>) => void }) {
  const [msg, setMsg] = useState<[string, boolean] | null>(null);
  const [testing, setTesting] = useState(false);
  const [plexWait, setPlexWait] = useState(false);
  const [servers, setServers] = useState<{ name: string; url: string; token: string }[] | null>(null);
  // attente Plex / Jellyfin en cours : arrêtée si on quitte les Réglages, si on décoche le lecteur ou si on relance
  const run = useRef(0);
  useEffect(() => () => { run.current++; }, []);
  useEffect(() => {
    if (c.enabled) return;
    run.current++;
    setPlexWait(false); setQc(null); setServers(null); setQcStarting(false);
  }, [c.enabled]);
  // « Se connecter à Jellyfin » : identifiant et mot de passe gardés seulement dans cette fenêtre, le temps de créer la clé
  const [jf, setJf] = useState<{ open: boolean; user: string; pass: string; busy: boolean }>({ open: false, user: "", pass: "", busy: false });
  const jellyfinLogin = async () => {
    if (jf.busy) return; // Entrée pendant la connexion
    setMsg(null); setJf((x) => ({ ...x, busy: true }));
    try {
      const r = await api.jellyfinLogin(c.url, jf.user, jf.pass);
      update({ enabled: true, url: r.url, key: r.key });
      setJf({ open: false, user: "", pass: "", busy: false }); // le mot de passe est oublié tout de suite
      setMsg([t("Connecté à Jellyfin « {name} » : clé « MediaManager » créée et enregistrée.", { name: r.server }), true]);
    } catch (e) { setMsg([String(e), false]); setJf((x) => ({ ...x, pass: "", busy: false })); }
  };
  // connexion rapide (Quick Connect) : code à valider dans la page Jellyfin, comme le bouton Plex
  const [qc, setQc] = useState<{ code: string; page: string } | null>(null);
  const [qcStarting, setQcStarting] = useState(false);
  const jellyfinQuick = async () => {
    const my = ++run.current;
    const stale = () => run.current !== my;
    setMsg(null); setJf((x) => ({ ...x, open: false })); setQcStarting(true);
    try {
      const s0 = await api.jellyfinQcStart(c.url);
      if (stale()) { setQcStarting(false); return; }
      setQc({ code: s0.code, page: s0.page });
      setQcStarting(false);
      await openUrl(s0.page);
      for (let k = 0; k < 100; k++) {
        await new Promise((r) => setTimeout(r, 3000));
        if (stale()) return;
        const r = await api.jellyfinQcCheck(c.url, s0.secret);
        if (stale()) return;
        if (r) {
          update({ enabled: true, url: r.url, key: r.key });
          setMsg([t("Connecté à Jellyfin « {name} » : clé « MediaManager » créée et enregistrée.", { name: r.server }), true]);
          setQc(null);
          return;
        }
      }
      setMsg([t("Le code n'a pas été validé à temps : recommence."), false]);
    } catch (e) {
      if (stale()) return;
      // connexion rapide désactivée sur ce serveur : identifiant et mot de passe à la place
      if (/rapide|Quick Connect/i.test(String(e))) setJf((x) => ({ ...x, open: true }));
      setMsg([String(e), false]);
    }
    setQc(null); setQcStarting(false);
  };
  const help = PLAYER_HELP[kind];
  const test = async (x: Conn = c) => {
    setTesting(true); setMsg(null);
    try { setMsg([await api.testPlayer(kind, x), true]); } catch (e) { setMsg([String(e), false]); }
    setTesting(false);
  };
  const usePlexServer = async (x: { name: string; url: string; token: string }) => {
    update({ enabled: true, url: x.url, key: x.token }); setServers(null);
    await test({ ...c, enabled: true, url: x.url, key: x.token });
  };
  // « Se connecter à Plex » : page officielle plex.tv, on attend le clic sur « Autoriser » (3 min au plus)
  const plexLogin = async () => {
    const cid = plexClientId();
    const my = ++run.current;
    const stale = () => run.current !== my;
    setMsg(null); setServers(null); setPlexWait(true);
    try {
      const pin = await api.plexPinStart(cid);
      if (stale()) return;
      await openUrl(pin.url);
      let token: string | null = null;
      for (let k = 0; k < 90 && !token; k++) {
        await new Promise((r) => setTimeout(r, 2000));
        if (stale()) return;
        token = await api.plexPinCheck(cid, pin.id);
      }
      if (stale()) return;
      if (!token) { setMsg([t("Connexion à Plex non terminée : recommence et clique sur « Autoriser » dans la page Plex."), false]); return; }
      const list = await api.plexServers(cid, token);
      if (stale()) return;
      if (!list.length) { setMsg([t("Connecté, mais aucun serveur Plex trouvé sur ce compte."), false]); return; }
      if (list.length === 1) await usePlexServer(list[0]); else setServers(list);
    } catch (e) { if (!stale()) setMsg([String(e), false]); }
    finally { if (!stale()) setPlexWait(false); }
  };
  return (
    <div className={"player" + (c.enabled ? " on" : "")}>
      <label className="toggle"><input type="checkbox" checked={c.enabled} onChange={(e) => { update({ enabled: e.target.checked }); setMsg(null); }} /><span className="sw" />
        <span className="t"><span style={{ display: "flex", alignItems: "center", gap: 8 }}><b>{t("Prévenir {name}", { name })}</b>{(kind === "emby" || kind === "kodi") && <span className="badge warn" title={t("Pas encore testé avec un vrai serveur : dis-nous si ça marche chez toi (Réglages → Signaler un problème).")}>{t("bêta")}</span>}</span></span></label>
      {c.enabled && (
        <div className="stack">
          {kind === "plex" && (
            <div>
              <button className="btn primary" onClick={plexLogin} disabled={plexWait}>{plexWait ? <span className="spin" /> : null}{plexWait ? t("En attente de ton accord dans la page Plex…") : t("Se connecter à Plex")}</button>
              <span className="hint" style={{ display: "block", marginTop: 6 }}>{t("Une page Plex officielle s'ouvre : connecte-toi et clique sur « Autoriser ». L'adresse et le jeton se remplissent tout seuls. Ton mot de passe est tapé seulement sur le site de Plex : l'appli ne le voit jamais.")}</span>
              {servers && (
                <div className="stack" style={{ marginTop: 10 }}>
                  <span className="hint">{t("Plusieurs serveurs sur ce compte : lequel ?")}</span>
                  {servers.map((x) => <button key={x.url} className="btn" onClick={() => usePlexServer(x)}>{x.name} — {x.url}</button>)}
                </div>
              )}
            </div>
          )}
          <div className="field"><label>{t("Adresse du serveur")}</label>
            <input className="input" value={c.url} onChange={(e) => update({ url: e.target.value.trim() })} placeholder={help.url} />
            <span className="hint">{t("L'adresse que tu tapes dans ton navigateur pour ouvrir {name}, avec le port.", { name })}</span></div>
          {kind === "jellyfin" && (
            <div className="jf-login">
              {qc ? (
                <div className="qc">
                  <span>{t("Dans la page Jellyfin qui vient de s'ouvrir, tape ce code puis valide :")}</span>
                  <b className="qc-code">{qc.code}</b>
                  <span className="hint"><span className="spin" /> {t("En attente de ta validation dans Jellyfin…")} <button className="link" onClick={() => openUrl(qc.page).catch((e) => setMsg([String(e), false]))}>{t("Rouvrir la page")}</button></span>
                </div>
              ) : !jf.open ? (
                <div className="inline">
                  <button className="btn primary" onClick={jellyfinQuick} disabled={!c.url || qcStarting}>{qcStarting ? <span className="spin" /> : null}{t("Se connecter à Jellyfin")}</button>
                  <button className="link" onClick={() => setJf((x) => ({ ...x, open: true }))} disabled={!c.url}>{t("ou avec identifiant et mot de passe")}</button>
                </div>
              ) : (
                <div className="stack">
                  <div className="row">
                    <div className="field"><label>{t("Identifiant Jellyfin")}</label><input className="input" autoComplete="off" value={jf.user} onChange={(e) => setJf((x) => ({ ...x, user: e.target.value }))} /></div>
                    <div className="field"><label>{t("Mot de passe")}</label><input className="input" type="password" autoComplete="off" value={jf.pass} onChange={(e) => setJf((x) => ({ ...x, pass: e.target.value }))} onKeyDown={(e) => e.key === "Enter" && jf.user && jellyfinLogin()} /></div>
                  </div>
                  <div className="inline">
                    <button className="btn primary" onClick={jellyfinLogin} disabled={jf.busy || !jf.user}>{jf.busy ? <span className="spin" /> : null}{t("Se connecter et créer la clé")}</button>
                    <button className="btn ghost" onClick={() => setJf({ open: false, user: "", pass: "", busy: false })}>{t("Annuler")}</button>
                  </div>
                </div>
              )}
              <span className="hint safe">{jf.open
                ? t("Connecte-toi avec ton compte administrateur Jellyfin : l'appli crée elle-même une clé « MediaManager ». Ton mot de passe sert uniquement à ça : il est envoyé seulement à ton serveur Jellyfin, n'est jamais enregistré et est oublié tout de suite. Seule la clé est gardée, et tu peux la supprimer quand tu veux dans Jellyfin (Tableau de bord → Clés API).")
                : t("Ta page Jellyfin s'ouvre : tu y tapes le code affiché ici (connexion rapide), avec ton compte administrateur. L'appli ne voit jamais ton mot de passe : elle crée juste une clé « MediaManager », que tu peux supprimer quand tu veux dans Jellyfin (Tableau de bord → Clés API).")}</span>
              {!c.url && <span className="hint">{t("Indique d'abord l'adresse de Jellyfin ci-dessus.")}</span>}
            </div>
          )}
          {kind === "kodi" ? (
            <div className="row">
              <div className="field"><label>{t("Identifiant")}</label><input className="input" value={c.user} onChange={(e) => update({ user: e.target.value })} /></div>
              <div className="field"><label>{t("Mot de passe")}</label><input className="input" type="password" value={c.pass} onChange={(e) => update({ pass: e.target.value })} /></div>
            </div>
          ) : (
            <div className="field"><label>{kind === "plex" ? t("Jeton Plex") : t("Clé API")}</label>
              <input className="input" type="password" value={c.key} onChange={(e) => update({ key: e.target.value.trim() })} /></div>
          )}
          <span className="hint">{t("Ou à la main : {how}", { how: t(help.key) })}</span>
          <div><button className="btn" onClick={() => test()} disabled={testing || !c.url}>{testing ? <span className="spin" /> : null}{t("Tester")}</button></div>
          {msg && <div className={"note " + (msg[1] ? "ok" : "err")}>{msg[0]}</div>}
        </div>
      )}
    </div>
  );
}

export function SettingsPage({ settings, onSave, notify, identified, busy, onRatingsAll, onDiag }: {
  /** ouvre le dossier du journal technique (pour signaler un bug) */
  onDiag: () => void;
  settings: Settings; onSave: (s: Settings) => Promise<void>; notify: (m: string, ok?: boolean) => void;
  /** nombre de films/séries identifiés, et réécriture des NFO de toute la bibliothèque (notes IMDb) */
  identified: number; busy: boolean; onRatingsAll: () => void;
}) {
  const [theme, setTheme] = useState<ThemeChoice>(themeChoice);
  const [reporting, setReporting] = useState(false);
  // « Ajouter les notes à toute ma bibliothèque » : proposé une seule fois
  const [ratingsDone, setRatingsDone] = useState(() => { try { return localStorage.getItem("mm-ratings-done") === "1"; } catch { return false; } });
  const [s, setS] = useState(settings);
  const [tmdbMsg, setTmdbMsg] = useState<[string, boolean] | null>(null);
  const [osMsg, setOsMsg] = useState<[string, boolean] | null>(null);
  const [ffmpeg, setFfmpeg] = useState<boolean | null>(null);
  const [saved, setSaved] = useState(false);
  useEffect(() => { api.ffmpegAvailable().then(setFfmpeg).catch(() => setFfmpeg(false)); }, []);
  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => setS((prev) => ({ ...prev, [k]: v }));
  const dirty = JSON.stringify(s) !== JSON.stringify(settings);
  // Enregistrement automatique, ~0,6 s après la dernière modification
  // modification pas encore enregistrée : écrite quand même si on quitte les Réglages avant les 0,6 s
  const pending = useRef<Settings | null>(null);
  const saveRef = useRef({ onSave, notify });
  saveRef.current = { onSave, notify };
  const savedTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => {
    if (!dirty) return;
    setSaved(false);
    pending.current = s;
    const timer = setTimeout(() => {
      pending.current = null;
      onSave(s).then(() => {
        setSaved(true);
        clearTimeout(savedTimer.current);
        savedTimer.current = setTimeout(() => setSaved(false), 2000);
      }).catch((e) => notify(String(e), false));
    }, 600);
    return () => clearTimeout(timer);
  }, [s]); // eslint-disable-line
  useEffect(() => () => {
    clearTimeout(savedTimer.current);
    const p = pending.current;
    pending.current = null;
    if (p) saveRef.current.onSave(p).catch((e) => saveRef.current.notify(String(e), false));
  }, []);
  // changer de langue recharge la page : la modification en attente est d'abord enregistrée
  const changeLang = async (l: UiLang) => {
    const p = pending.current;
    pending.current = null;
    if (p) { try { await onSave(p); } catch (e) { notify(String(e), false); } }
    setUiLang(l);
  };

  const testTmdb = async () => {
    setTmdbMsg([t("Test en cours…"), true]);
    try { setTmdbMsg([await api.testTmdb(s.tmdbToken), true]); } catch (e) { setTmdbMsg([String(e), false]); }
  };
  const testOs = async () => {
    setOsMsg([t("Test en cours…"), true]);
    try { setOsMsg([await api.testOpenSubtitles(s.osApiKey, s.osUsername, s.osPassword), true]); } catch (e) { setOsMsg([String(e), false]); }
  };

  return (
    <div className="page">
      <div className="section">
        <h3>{t("Langue de l'application")}</h3>
        <div className="field">
          <select className="input" value={uiLang()} onChange={(e) => changeLang(e.target.value as UiLang)}>
            <option value="fr">Français</option>
            <option value="en">English</option>
          </select>
        </div>
      </div>

      <div className="section">
        <h3>{t("Apparence")}</h3>
        <div className="seg theme-seg">
          {([["auto", "Automatique (comme Windows)"], ["light", "Clair"], ["dark", "Sombre"]] as [ThemeChoice, string][]).map(([v, l]) => (
            <button key={v} className={theme === v ? "on" : ""} onClick={() => { setThemeChoice(v); setTheme(v); }}>{t(l)}</button>
          ))}
        </div>
      </div>

      <div className="section">
        <h3>TheMovieDB</h3>
        <p className="hint" style={{ marginTop: -6 }}>{t("Ce produit utilise l'API TMDB mais n'est ni approuvé ni certifié par TMDB.")}</p>
        {builtin.tmdb && <div className="note ok" style={{ marginBottom: 10 }}>{t("MediaManager a sa propre clé TMDB : la tienne est facultative (elle ne sert que si tu veux utiliser ton propre compte).")}</div>}
        <p>{t("Colle le")} <b>{t("jeton d'accès en lecture")}</b> {t("(commence par « eyJ… ») ou la clé API v3, depuis themoviedb.org → Paramètres → API. Stocké uniquement sur ce PC.")}</p>
        <div className="stack">
          <div className="field">
            <label>{t("Jeton / clé TMDB")}</label>
            <div className="inline">
              <input className="input" type="password" value={s.tmdbToken} onChange={(e) => set("tmdbToken", e.target.value.trim())} placeholder="eyJhbGciOi…" />
              <button className="btn" onClick={testTmdb} disabled={!s.tmdbToken}>{t("Tester")}</button>
            </div>
            {tmdbMsg && <div className={"note " + (tmdbMsg[1] ? "ok" : "err")}>{tmdbMsg[0]}</div>}
          </div>
          <KeyField label={t("Clé Fanart.tv (facultative)")} value={s.fanartKey ?? ""} placeholder={t("Pour plus de choix d'images")}
            hint={builtin.fanart ? t("Déjà incluse dans l'appli : les images Fanart.tv sont proposées sans rien faire. Ta clé perso (fanart.tv → API key) fait juste arriver les toutes nouvelles images plus tôt.") : t("Gratuite sur fanart.tv (compte → API key). Ajoute des logos, affiches sans texte et fonds en plus de ceux de TMDB, dans « Images » d'une fiche.")}
            test={api.testFanart} onSave={(v) => set("fanartKey", v)} />
          <KeyField label={t("Clé OMDb (facultative)")} value={s.omdbKey ?? ""} placeholder={t("Pour les notes IMDb, Rotten Tomatoes et Metacritic")}
            hint={t("Gratuite sur omdbapi.com (« API Key », 1 000 demandes par jour). À la prochaine génération, les notes IMDb, Rotten Tomatoes et Metacritic sont ajoutées aux fiches NFO ; IMDb devient la note principale dans Jellyfin, Kodi et Emby.")}
            test={api.testOmdb} onSave={(v) => set("omdbKey", v)} />
          {!!s.omdbKey && !ratingsDone && (
            <div className="ratings-all">
              <div><b>{t("Et maintenant ?")}</b><span>{t("Ajoute les notes à tes {n} films et séries : seules les fiches NFO sont réécrites (images, sous-titres et noms de fichiers ne bougent pas). Les nouveaux films les auront automatiquement.", { n: identified })}</span></div>
              <button className="btn primary" disabled={busy || !identified} onClick={() => { onRatingsAll(); setRatingsDone(true); try { localStorage.setItem("mm-ratings-done", "1"); } catch { /* rien */ } }}>{t("Ajouter les notes à toute ma bibliothèque")}</button>
            </div>
          )}
          <div className="row">
            <div className="field"><label>{t("Langue des métadonnées")}</label>
              <select className="input" value={s.language} onChange={(e) => set("language", e.target.value)}>
                {LANGS.map(([v, l]) => <option key={v} value={v}>{t(l)}</option>)}
              </select></div>
            <div className="field"><label>{t("Langue de secours (résumé manquant)")}</label>
              <select className="input" value={s.fallbackLanguage} onChange={(e) => set("fallbackLanguage", e.target.value)}>
                <option value="">{t("Aucune")}</option>
                {LANGS.map(([v, l]) => <option key={v} value={v}>{t(l)}</option>)}
              </select></div>
          </div>
        </div>
      </div>

      <PlayerSection s={s} set={set} />

      <div className="section">
        <h3>OpenSubtitles</h3>
        <p>{t("Crée une clé API gratuite sur opensubtitles.com (Profil → API consumers) en cochant « Under dev » : 100 sous-titres par jour sans compte. L'identifiant et le mot de passe sont facultatifs.")}</p>
        <div className="stack">
          <div className="field"><label>{t("Clé API")}</label>
            <input className="input" type="password" value={s.osApiKey} onChange={(e) => set("osApiKey", e.target.value.trim())} placeholder={t("Colle ici la clé affichée sur opensubtitles.com → API consumers")} />
            {!s.osApiKey && <span className="hint" style={{ color: "var(--warn)" }}>{t("Sans clé, aucun sous-titre ne peut être téléchargé.")}</span>}</div>
          <div className="row">
            <div className="field"><label>{t("Identifiant")}</label><input className="input" value={s.osUsername} onChange={(e) => set("osUsername", e.target.value)} /></div>
            <div className="field"><label>{t("Mot de passe")}</label><input className="input" type="password" value={s.osPassword} onChange={(e) => set("osPassword", e.target.value)} /></div>
          </div>
          <div className="row">
            <div className="field"><label>{t("Langues des sous-titres")}</label>
              <input className="input" value={s.subtitleLanguages} onChange={(e) => set("subtitleLanguages", e.target.value)} placeholder="fr,en" />
              <span className="hint">{t("Codes séparés par des virgules : fr, en, es, de…")}</span></div>
            <div className="field"><label>&nbsp;</label><button className="btn" onClick={testOs} disabled={!s.osApiKey}>{t("Tester la connexion")}</button></div>
          </div>
          {osMsg && <div className={"note " + (osMsg[1] ? "ok" : "err")}>{osMsg[0]}</div>}
          <label className="toggle"><input type="checkbox" checked={s.subsSkipIfAudio} onChange={(e) => set("subsSkipIfAudio", e.target.checked)} /><span className="sw" />
            <span className="t">{t("Pas de sous-titres pour les films déjà en français")}
              <small>{t("Un film ou une série avec une piste audio française n'a pas besoin de sous-titres français : il n'est ni cherché, ni compté comme incomplet.")}</small></span></label>
        </div>
      </div>

      <div className="section">
        <h3>{t("Renommage")}</h3>
        <div className="stack">
          <div className="presets">
            <span className="presets-l">{t("Rangement des films")}</span>
            {ORGANIZE.map((o) => (
              <button key={o.id} className={"preset" + ((s.organize || "genre") === o.id ? " on" : "")} title={t(o.hint)}
                onClick={() => setS((prev) => ({ ...prev, organize: o.id, movieCreateFolder: o.createFolder }))}>
                <b>{t(o.label)}</b><code>{o.example}</code>
              </button>
            ))}
          </div>
          <p className="hint" style={{ marginTop: -4 }}>{t(ORGANIZE.find((o) => o.id === (s.organize || "genre"))!.hint)}</p>
          <div className="presets">
            <span className="presets-l">{t("Nom des films")}</span>
            {MOVIE_PRESETS.map(([label, tpl]) => (
              <button key={tpl} className={"preset" + (s.movieFileTemplate === tpl ? " on" : "")} onClick={() => set("movieFileTemplate", tpl)}>
                <b>{t(label)}</b><code>{preview(tpl)}.mkv</code>
              </button>
            ))}
          </div>
          <div className="presets">
            <span className="presets-l">{t("Nom des épisodes")}</span>
            {EPISODE_PRESETS.map(([label, tpl]) => (
              <button key={tpl} className={"preset" + (s.episodeFileTemplate === tpl ? " on" : "")} onClick={() => set("episodeFileTemplate", tpl)}>
                <b>{t(label)}</b><code>{preview(tpl, true)}.mkv</code>
              </button>
            ))}
          </div>
          <details className="adv">
            <summary>{t("Réglage avancé : écrire le modèle soi-même")}</summary>
            <p className="hint">{t("Variables :")} {"{title} {original_title} {year} {quality} {resolution} {source} {show} {season:02} {episode:02} {episode_title}"} — {"{quality}"} {t("donne « 1080p BluRay », lu dans le fichier.")}</p>
          <label className="toggle"><input type="checkbox" checked={s.movieCreateFolder} onChange={(e) => set("movieCreateFolder", e.target.checked)} /><span className="sw" />
            <span className="t">{t("Créer un dossier par film")}
              <small>{s.movieCreateFolder ? t("Chaque film est rangé dans son propre dossier.") : t("Seul le fichier est renommé, là où il se trouve. Aucun dossier n'est créé ni renommé.")}</small></span></label>
          <div className="row">
            {s.movieCreateFolder && <div className="field"><label>{t("Dossier film")}</label><input className="input" value={s.movieFolderTemplate} onChange={(e) => set("movieFolderTemplate", e.target.value)} /></div>}
            <div className="field"><label>{t("Fichier film")}</label><input className="input" value={s.movieFileTemplate} onChange={(e) => set("movieFileTemplate", e.target.value)} /></div>
          </div>
          <div className="preview-path">{s.movieCreateFolder ? `${preview(s.movieFolderTemplate)}\\` : ""}{preview(s.movieFileTemplate)}.mkv</div>
          <div className="row3">
            <div className="field"><label>{t("Dossier série")}</label><input className="input" value={s.tvFolderTemplate} onChange={(e) => set("tvFolderTemplate", e.target.value)} /></div>
            <div className="field"><label>{t("Dossier saison")}</label><input className="input" value={s.seasonFolderTemplate} onChange={(e) => set("seasonFolderTemplate", e.target.value)} /></div>
            <div className="field"><label>{t("Fichier épisode")}</label><input className="input" value={s.episodeFileTemplate} onChange={(e) => set("episodeFileTemplate", e.target.value)} /></div>
          </div>
          <div className="preview-path">{preview(s.tvFolderTemplate, true)}\{preview(s.seasonFolderTemplate)}\{preview(s.episodeFileTemplate, true)}.mkv</div>
          </details>
        </div>
      </div>

      <div className="section">
        <h3>{t("Au démarrage")}</h3>
        <label className="toggle"><input type="checkbox" checked={s.checkOnStartup} onChange={(e) => set("checkOnStartup", e.target.checked)} /><span className="sw" />
          <span className="t">{t("Vérifier les nouveautés à l'ouverture")}
            <small>{t("Repère les nouveaux films et séries, met à jour les sagas et les films manquants. Seul ce qui est nouveau est traité.")}</small></span></label>
        <label className="toggle"><input type="checkbox" checked={s.usagePing !== false} onChange={(e) => set("usagePing", e.target.checked)} /><span className="sw" />
          <span className="t">{t("Envoyer un signal anonyme d'utilisation")}
            <small>{t("Une fois par jour, l'appli envoie seulement sa version (« une appli version X est ouverte »), pour compter combien de personnes l'utilisent. Aucun nom, aucun fichier, aucun film. Tu peux le couper.")}</small></span></label>
      </div>

      <div className="section">
        <h3>{t("Mises à jour de l'appli")}</h3>
        <p>{t("Les nouvelles versions s'installent toute seules. Pour vérifier tout de suite, va dans Nouveautés → « Rechercher une mise à jour ».")}</p>
      </div>

      <div className="section">
        <h3>{t("Génération")}</h3>
        <label className="toggle"><input type="checkbox" checked={s.overwrite} onChange={(e) => set("overwrite", e.target.checked)} /><span className="sw" />
          <span className="t">{t("Écraser les fichiers existants")}<small>{t("Sinon, les NFO / images déjà présents sont conservés.")}</small></span></label>
        <label className="toggle"><input type="checkbox" checked={s.captureFallback} onChange={(e) => set("captureFallback", e.target.checked)} /><span className="sw" />
          <span className="t">{t("Capture vidéo si aucune miniature TMDB")}
            <small>{ffmpeg === null ? t("Vérification de ffmpeg…") : ffmpeg ? t("ffmpeg détecté ✓") : t("ffmpeg pas encore prêt : l'appli le prépare toute seule au démarrage (environ 120 Mo, une seule fois).")}</small></span></label>
        <div className="field" style={{ marginTop: 10 }}>
          <label>{t("Traitements en parallèle : {n}", { n: s.concurrency })}</label>
          <input type="range" min={1} max={12} value={s.concurrency} onChange={(e) => set("concurrency", Number(e.target.value))} />
          <span className="hint">{t("Plus haut = plus rapide. Baisse si ton disque réseau / NAS sature.")}</span>
        </div>
      </div>

      {(dirty || saved) && (
        <div className="savepill">
          {dirty ? <><span className="spin" />{t("Enregistrement…")}</> : <>✓ {t("Enregistré")}</>}
        </div>
      )}
      <div className="report-box">
        <div><b>{t("Sauvegarde des réglages")}</b><span>{t("Clés, lecteurs, langues, noms de fichiers et bibliothèques dans un seul fichier, pour un nouveau PC ou une réinstallation. Il contient tes clés : garde-le pour toi.")}</span></div>
        <button className="btn" onClick={() => exportSettingsFile().then((ok) => ok && notify(t("Réglages sauvegardés"))).catch((e) => notify(String(e), false))}><IconDownload width={16} />{t("Sauvegarder")}</button>
        <button className="btn" onClick={() => restoreSettingsAndReload(notify)}><IconUndo width={16} />{t("Restaurer")}</button>
      </div>
      <div className="report-box">
        <div><b>{t("Un problème ? Une idée ?")}</b><span>{t("Écris-le directement ici, sans compte à créer. La version, Windows et la fin du journal (sans tes chemins, adresses ni clés) peuvent être joints : tu vois tout avant d'envoyer.")}</span></div>
        <button className="btn" onClick={() => setReporting(true)}><IconAlert width={16} />{t("Signaler un problème")}</button>
      </div>
      {reporting && <ReportModal onClose={() => setReporting(false)} />}
      <p className="diag-link"><button onClick={onDiag}>{t("Ouvrir le journal technique complet")}</button></p>
    </div>
  );
}

/** Clé facultative (OMDb, Fanart.tv) : « Vérifier » la teste en direct et ne l'enregistre que si elle marche. */
export function KeyField({ label, value, placeholder, hint, test, onSave }: {
  label: string; value: string; placeholder: string; hint: string;
  test: (key: string) => Promise<string>; onSave: (key: string) => void;
}) {
  const [draft, setDraft] = useState(value);
  const [msg, setMsg] = useState<[string, boolean] | null>(null);
  // le message de réussite s'efface tout seul ; une clé enregistrée garde juste « ✓ enregistrée » à côté du titre
  useEffect(() => {
    if (!msg || !msg[1]) return;
    const timer = setTimeout(() => setMsg(null), 5000);
    return () => clearTimeout(timer);
  }, [msg]);
  const [busy, setBusy] = useState(false);
  const changed = draft.trim() !== value;
  const check = async () => {
    if (busy) return; // Entrée pendant un test en cours
    const k = draft.trim();
    if (!k) { onSave(""); setMsg([t("Clé retirée"), true]); return; }
    setBusy(true);
    setMsg([t("Test en cours…"), true]);
    try {
      const r = await test(k);
      onSave(k);
      setDraft(k);
      setMsg([`${r} · ${t("enregistrée")}`, true]);
    } catch (e) {
      setMsg([String(e), false]);
    }
    setBusy(false);
  };
  return (
    <div className="field">
      <label>{label}{value && !changed && <span className="key-ok"> ✓ {t("enregistrée")}</span>}</label>
      <div className="inline">
        <input className="input" type="password" value={draft} placeholder={placeholder}
          onChange={(e) => { setDraft(e.target.value); setMsg(null); }} onKeyDown={(e) => e.key === "Enter" && check()} />
        <button className={"btn" + (changed ? " primary" : "")} onClick={check} disabled={busy || (!changed && !draft)}>
          {busy ? <span className="spin" /> : <IconCheck width={16} />}{changed && !draft.trim() ? t("Retirer") : t("Vérifier")}
        </button>
      </div>
      {msg ? <div className={"note " + (msg[1] ? "ok" : "err")}>{msg[0]}</div>
        : changed && <div className="note">{t("Pas encore enregistrée : clique sur « Vérifier ».")}</div>}
      <span className="hint">{hint}</span>
    </div>
  );
}
