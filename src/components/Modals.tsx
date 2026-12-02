import { ReactNode, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { GenOptions, Kind, LogEntry, MediaItem, MoveStatus, Plan, SearchResult, api, displayTitle, displayYear, img, missingParts, moveLine } from "../api";
import { IconAlert, IconCheck, IconChevron, IconSearch, IconSparkles, IconStar, IconX } from "../icons";
import { locale, t } from "../i18n";
import { useEscape, useFocusTrap } from "../focusTrap";

export function Modal({ title, onClose, children, foot, wide }: { title: ReactNode; onClose: () => void; children: ReactNode; foot?: ReactNode; wide?: boolean }) {
  const box = useRef<HTMLDivElement>(null);
  useFocusTrap(box);
  useEscape(box, onClose);
  return (
    <div className="overlay" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div ref={box} className={"modal" + (wide ? " wide" : "")} role="dialog" aria-modal="true">
        <div className="modal-head"><h3>{title}</h3><button className="btn ghost icon" onClick={onClose} title={t("Fermer")}><IconX /></button></div>
        <div className="modal-body">{children}</div>
        {foot && <div className="modal-foot">{foot}</div>}
      </div>
    </div>
  );
}

/* ─────────── Identification manuelle ─────────── */
export function MatchModal({ items, onClose, onDone }: { items: MediaItem[]; onClose: () => void; onDone: (i: MediaItem, n: number) => void }) {
  const item = items[0];
  const many = items.length > 1;
  const [q, setQ] = useState(item.title ?? item.guessTitle);
  const [year, setYear] = useState<string>(String(displayYear(item) ?? ""));
  // type de fiche TMDB cherchée : un fichier de « Films » peut être une série (téléfilm, épisodes…)
  const [kind, setKind] = useState<Kind>(item.tmdbKind ?? item.kind);
  const [res, setRes] = useState<SearchResult[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // seule la dernière recherche compte (Film ↔ Série cliqué vite : une réponse en retard n'écrase pas la nouvelle)
  const lastSearch = useRef(0);
  const search = async () => {
    const n = ++lastSearch.current;
    setBusy(true); setError(null);
    try { const r = await api.searchTmdb(kind, q, year ? Number(year) : null); if (n === lastSearch.current) setRes(r); }
    catch (e) { if (n === lastSearch.current) setError(String(e)); }
    finally { if (n === lastSearch.current) setBusy(false); }
  };
  useEffect(() => { search(); }, [kind]); // eslint-disable-line

  const picking = useRef(false);
  const pick = async (r: SearchResult) => {
    if (picking.current) return;
    picking.current = true;
    lastSearch.current++; // une recherche encore en cours ne doit plus rien changer
    setBusy(true);
    try { onDone(await api.setMatch(items.map((i) => i.id), r.id, r.kind), items.length); }
    catch (e) { setError(String(e)); setBusy(false); picking.current = false; }
  };

  return (
    <Modal title={many ? t("Identifier {n} éléments ensemble", { n: items.length }) : t("Identifier « {title} »", { title: displayTitle(item) })} onClose={onClose}>
      <div className="inline" style={{ marginBottom: 12 }}>
        <div className="seg">
          <button className={kind === "movie" ? "on" : ""} onClick={() => setKind("movie")}>{t("Film")}</button>
          <button className={kind === "tv" ? "on" : ""} onClick={() => setKind("tv")}>{t("Série")}</button>
        </div>
        <span style={{ color: "var(--faint)", fontSize: 12.5 }}>{t("Tu peux aussi coller un lien TMDB")}</span>
      </div>
      <form className="inline" style={{ marginBottom: 16 }} onSubmit={(e) => { e.preventDefault(); search(); }}>
        <div className="search" style={{ flex: 1 }}>
          <IconSearch />
          <input autoFocus value={q} onChange={(e) => setQ(e.target.value)} placeholder={t("Titre, lien TMDB, tv:188 ou film:603")} />
        </div>
        <input className="input" style={{ width: 90 }} value={year} onChange={(e) => setYear(e.target.value.replace(/\D/g, "").slice(0, 4))} placeholder={t("Année")} />
        <button className="btn primary" disabled={busy}>{busy ? <span className="spin" /> : <IconSearch />}{t("Chercher")}</button>
      </form>
      <div className="filepath" style={{ marginBottom: 14 }}>
        {many ? `${t("{n} fichiers :", { n: items.length })} ${items.slice(0, 3).map((i) => i.path.split(/[\\/]/).pop()).join(" · ")}${items.length > 3 ? " …" : ""}` : item.path}
      </div>
      {error && <div className="error-box"><IconAlert width={16} />{error}</div>}
      <div className="results">
        {res?.length === 0 && <p style={{ color: "var(--muted)" }}>{t("Aucun résultat. Essaie sans l'année ou avec le titre original.")}</p>}
        {res?.map((r) => (
          <div key={r.id} className={"res" + (r.id === item.tmdbId ? " current" : "")} onClick={() => !busy && pick(r)}
            role="button" tabIndex={0} onKeyDown={(e) => { if ((e.key === "Enter" || e.key === " ") && e.target === e.currentTarget) { e.preventDefault(); if (!busy) pick(r); } }}>
            {r.posterPath ? <img src={img(r.posterPath, "w154")!} alt="" /> : <div className="noimg" />}
            <div style={{ minWidth: 0 }}>
              <div className="tt">{r.title} <span style={{ color: "var(--faint)", fontWeight: 400 }}>{r.year ?? ""}</span>
                {r.kind !== item.kind && <span className="badge" style={{ marginLeft: 8, fontSize: 10.5 }}>{r.kind === "tv" ? t("Série") : t("Film")}</span>}</div>
              {r.originalTitle !== r.title && <div style={{ color: "var(--muted)", fontSize: 12.5 }}>{r.originalTitle}</div>}
              <div className="ov">{r.overview || t("Pas de résumé.")}</div>
            </div>
            <div className="inline warn-t" style={{ fontSize: 13 }}>
              {r.rating > 0 && <><IconStar />{r.rating.toLocaleString(locale(), { minimumFractionDigits: 1, maximumFractionDigits: 1 })}</>}
              {r.id === item.tmdbId && <span className="badge" style={{ color: "var(--ok)" }}>{t("Actuel")}</span>}
            </div>
          </div>
        ))}
      </div>
    </Modal>
  );
}

/* ─────────── Génération ─────────── */
const OPTS: { key: keyof GenOptions; title: string; text: string }[] = [
  { key: "nfo", title: "Fichiers NFO", text: "Titre, résumé, note, genres, casting, réalisateur… lus par Jellyfin, Plex, Kodi et Emby." },
  { key: "images", title: "Affiche, fanart & logo", text: "Film-poster.jpg, Film-fanart.jpg, Film-clearlogo.png, affiches de saisons." },
  { key: "thumbs", title: "Miniatures", text: "Film-landscape.jpg et vignettes d'épisodes (TMDB, ou capture de la vidéo avec ffmpeg)." },
  { key: "subtitles", title: "Sous-titres", text: "Téléchargés depuis OpenSubtitles dans tes langues." },
  { key: "trailers", title: "Bandes-annonces", text: "Film-trailer.mp4 à côté du film, dossier « trailers » pour une série. Environ 30 à 80 Mo chacune." },
];

export function GenerateModal({ count, onClose, onRun, hasSubs, items }: { count: number; onClose: () => void; onRun: (o: GenOptions) => void; hasSubs: boolean; items?: MediaItem[] }) {
  // seules les cases de ce qui manque vraiment sont cochées (tout, s'il ne manque rien : « Regénérer »)
  const [o, setO] = useState<GenOptions>(() => {
    const miss = (items ?? []).flatMap((i) => missingParts(i, hasSubs));
    // bande-annonce absente (et pas déjà cherchée en vain sur TMDB) : cochée aussi
    const trailers = (items ?? []).some((i) => i.tmdbId && !i.status.trailer && !(i.unavailable ?? []).includes("trailer"));
    if (!miss.length) return { nfo: true, images: true, thumbs: true, subtitles: hasSubs, trailers };
    // les libellés sont traduits : on compare au mot français, à sa traduction et au début des libellés « … {ok}/{n} ép. »
    const forms = (w: string) => [w, t(w), t(`${w} {ok}/{n} ép.`).split(" {")[0]];
    const has = (...w: string[]) => miss.some((m) => w.flatMap(forms).some((x) => m.startsWith(x)));
    return { nfo: has("NFO", "NFO de la série", "Identification"), images: has("Affiche", "Fanart"), thumbs: has("Miniature", "Vignettes"), subtitles: hasSubs && has("Sous-titres"), trailers };
  });
  // l'appli prépare son outil de bandes-annonces la première fois
  const [ytdlp, setYtdlp] = useState<boolean | null>(null);
  useEffect(() => { api.ytdlpAvailable().then(setYtdlp).catch(() => setYtdlp(false)); }, []);
  const run = () => onRun({ ...o, subtitles: o.subtitles && hasSubs, trailers: !!o.trailers });
  return (
    <Modal title={t("Générer pour {n} élément(s)", { n: count })} onClose={onClose}
      foot={<>
        <span style={{ color: "var(--faint)", fontSize: 12.5, marginRight: "auto" }}>{t("Les fichiers existants sont conservés (modifiable dans Réglages).")}</span>
        <button className="btn" onClick={onClose}>{t("Annuler")}</button>
        <button className="btn primary" onClick={run} disabled={!Object.values(o).some(Boolean)}><IconSparkles />{t("Lancer")}</button>
      </>}>
      <div className="opts">
        {OPTS.map((x) => {
          const off = x.key === "subtitles" && !hasSubs;
          return (
            <div key={x.key} className={"opt" + (o[x.key] && !off ? " on" : "")} style={off ? { opacity: 0.5, cursor: "not-allowed" } : undefined}
              onClick={() => !off && setO({ ...o, [x.key]: !o[x.key] })}>
              <div className="box">{o[x.key] && !off && <IconCheck width={13} height={13} strokeWidth={3} />}</div>
              <div><b>{t(x.title)}</b><span>{t(x.text)}</span></div>
            </div>
          );
        })}
      </div>
      {o.trailers && ytdlp === false && (
        <div className="hint" style={{ marginTop: 10 }}>
          {t("La première fois, l'appli prépare toute seule son outil de bandes-annonces (environ 18 Mo, téléchargé depuis sa page officielle et vérifié).")}
        </div>
      )}
      {!hasSubs && (
        <div className="error-box" style={{ marginTop: 14, marginBottom: 0 }}>
          <IconAlert width={16} />{t("Sous-titres indisponibles : colle ta clé API OpenSubtitles dans Réglages.")}
        </div>
      )}
    </Modal>
  );
}

/* ─────────── Renommage ─────────── */
export function RenameModal({ ids, load, title = t("Aperçu du renommage"), confirm, cancel, label, onClose, onApplied, onNothing, onBackground }: {
  ids?: string[];
  /** texte du bouton qui ferme sans rien faire (« Annuler » par défaut, « Plus tard » pour une proposition) */
  cancel?: string;
  label?: string;
  load?: () => Promise<Plan[]>;
  title?: string;
  confirm?: string;
  onClose: () => void;
  onApplied: (msg: string, ok: boolean, doneIds: string[]) => void;
  /** éléments pour lesquels il n'y a finalement rien à faire (déjà en ordre) : ils quittent la liste */
  onNothing?: (ids: string[]) => void;
  /** fenêtre fermée pendant le déplacement : il continue en arrière-plan (onApplied est appelé à la fin) */
  onBackground?: () => void;
}) {
  const [plans, setPlans] = useState<Plan[] | null>(null);
  const [skip, setSkip] = useState<Set<string>>(new Set());
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // vraie phase envoyée par l'appli (attente d'une autre tâche, copie entre deux espaces du NAS)
  const [move, setMove] = useState<MoveStatus | null>(null);
  const [stopping, setStopping] = useState(false);
  const copyStart = useRef<number | null>(null);
  const background = useRef(false);
  useEffect(() => {
    if (!busy) { setMove(null); copyStart.current = null; return; }
    const un = listen<MoveStatus>("move-progress", (e) => {
      const s = e.payload;
      if (s.phase === "copying" && (copyStart.current === null || s.done === 0)) copyStart.current = Date.now();
      setMove(s.phase === "done" || s.phase === "started" ? null : s);
    });
    return () => { un.then((f) => f()).catch(() => {}); };
  }, [busy]);

  useEffect(() => {
    (load ? load() : api.previewRename(ids ?? [])).then((ps) => {
      setPlans(ps);
      const withPlan = new Set(ps.map((p) => p.itemId));
      const nothing = (ids ?? []).filter((id) => !withPlan.has(id));
      if (nothing.length) onNothing?.(nothing);
    }).catch((e) => setError(String(e)));
  }, [ids]); // eslint-disable-line

  const chosen = (plans ?? []).filter((p) => !skip.has(p.itemId) && !p.conflict);
  const apply = async () => {
    if (busy) return;
    setBusy(true);
    setStopping(false);
    try {
      const r = await api.applyRename(chosen, label);
      const one = chosen.length === 1 ? chosen[0].title : null;
      const msg = r.cancelled
        ? (r.moved ? t("Déplacement arrêté : {n} élément(s) déjà déplacé(s), le reste n'a pas bougé", { n: r.moved }) : t("Déplacement arrêté : rien n'a changé"))
        : r.errors.length ? t("{moved} traité(s), {errors} erreur(s) — voir le journal", { moved: r.moved, errors: r.errors.length })
        : background.current && one ? t("« {title} » déplacé", { title: one })
        : t("Terminé : {n} élément(s) déplacé(s)/renommé(s)", { n: r.moved });
      onApplied(msg, r.cancelled ? true : r.errors.length === 0, chosen.map((p) => p.itemId));
    } catch (e) {
      if (background.current) onApplied(t("Déplacement impossible : {e}", { e: String(e) }), false, []);
      else { setError(String(e)); setBusy(false); }
    }
  };
  // fermée pendant le déplacement : il continue, l'appli prévient à la fin
  const close = () => {
    if (!busy) { onClose(); return; }
    background.current = true;
    (onBackground ?? onClose)();
  };
  const stop = () => { setStopping(true); api.cancelMove().catch(() => {}); };
  const pct = move && move.phase === "copying" && move.total > 0 ? Math.min(100, (move.done / move.total) * 100) : 0;

  return (
    <Modal wide title={title} onClose={close}
      foot={<>
        <span style={{ color: "var(--faint)", fontSize: 12.5, marginRight: "auto" }}>
          {busy && move ? t("Tu peux fermer cette fenêtre : le déplacement continue.") : t("Les sous-titres, NFO et images suivent automatiquement. Annulable ensuite.")}
        </span>
        {busy && move?.phase === "copying"
          ? <button className="btn" onClick={stop} disabled={stopping}>{stopping ? <span className="spin" /> : <IconX />}{t("Arrêter le déplacement")}</button>
          : <button className="btn" onClick={onClose} disabled={busy}>{cancel ?? t("Annuler")}</button>}
        <button className="btn primary" onClick={apply} disabled={busy || chosen.length === 0}>
          {busy ? <span className="spin" /> : <IconCheck />}{confirm ?? t("Renommer {n} élément(s)", { n: chosen.length })}
        </button>
      </>}>
      {error && <div className="error-box"><IconAlert width={16} />{error}</div>}
      {busy && move?.phase === "waiting" && (
        <div className="note info" style={{ marginBottom: 12 }}>
          <span className="inline"><span className="spin" />{t("En attente de la fin de : {task}…", { task: move.waitingFor || t("une autre tâche") })}</span>
          <div style={{ marginTop: 4, color: "var(--faint)" }}>{t("Le déplacement démarre juste après ; tu peux fermer cette fenêtre.")}</div>
        </div>
      )}
      {busy && move?.phase === "copying" && (
        <div className="note info" style={{ marginBottom: 12 }}>
          <div>{stopping ? t("Arrêt du déplacement…") : t("Copie entre deux espaces du NAS : {line}", { line: moveLine(move, copyStart.current) })}</div>
          <div className="bar"><i style={{ width: `${pct}%` }} /></div>
        </div>
      )}
      {!plans && !error && <div className="inline"><span className="spin" />{t("Calcul des nouveaux noms…")}</div>}
      {plans?.length === 0 && <p style={{ color: "var(--muted)" }}>{t("Tout est déjà correctement nommé (ou rien n'est identifié).")} 🎉</p>}
      {plans?.map((p) => (
        <div key={p.itemId} className={"rn" + (p.conflict ? " conflict" : "")} style={{ opacity: skip.has(p.itemId) ? 0.45 : 1 }}>
          <div className="rn-head">
            <b>{p.title}</b>
            {p.conflict
              ? <span className="badge err">{p.conflict}</span>
              : <label className="toggle" style={{ padding: 0 }}>
                  <input type="checkbox" checked={!skip.has(p.itemId)} onChange={() => { const s = new Set(skip); s.has(p.itemId) ? s.delete(p.itemId) : s.add(p.itemId); setSkip(s); }} />
                  <span className="sw" />
                </label>}
          </div>
          {p.warnings?.map((w) => (
            <div key={w} className="note warn" style={{ margin: "0 0 8px" }}>⚠ {w}</div>
          ))}
          {p.changes.slice(0, 12).map((c, i) => (
            <div key={i} className="rn-line"><span className="from">{c.from}</span><IconChevron width={16} /><span className="to">{c.to}</span></div>
          ))}
          {p.changes.length > 12 && <div style={{ color: "var(--faint)", fontSize: 12 }}>{t("… et {n} autre(s)", { n: p.changes.length - 12 })}</div>}
        </div>
      ))}
    </Modal>
  );
}

/* ─────────── Journal ─────────── */
export function LogModal({ logs, onClose, onClear }: { logs: LogEntry[]; onClose: () => void; onClear: () => void }) {
  return (
    <Modal wide title={t("Journal d'activité")} onClose={onClose} foot={<button className="btn" onClick={onClear}>{t("Vider")}</button>}>
      {logs.length === 0 && <p style={{ color: "var(--muted)" }}>{t("Rien pour l'instant.")}</p>}
      <div className="log">
        {[...logs].reverse().map((l, i) => (
          <div key={i} className={l.level}>
            <time>{new Date(l.time ?? 0).toLocaleTimeString(locale())}</time>
            <span>{l.message}</span>
          </div>
        ))}
      </div>
    </Modal>
  );
}
