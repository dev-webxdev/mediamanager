import { useMemo, useState } from "react";
import { MediaItem, displayTitle, formatSize, langLabel } from "../api";
import { IconAlert, IconCheck, IconFolder, IconRename, IconSparkles } from "../icons";
import { genreName, locale, t } from "../i18n";

export interface TodoCounts { review: number; incomplete: number; rename: number; genre: number }

/** Page d'accueil : ce qu'il reste à faire, puis l'état de la bibliothèque et du NAS en un coup d'œil. */
export function Dashboard({ items, roots, todo, ideas, disk, lastScan, busy, trash, onEmptyTrash, onTodo, onEverything, onOpen, onIdea, top, middle, bottom }: {
  /** grande bannière en haut, rangées sous « À faire », rangées en bas */
  top?: React.ReactNode;
  middle?: React.ReactNode;
  bottom?: React.ReactNode;
  items: MediaItem[];
  roots: Record<string, string>;
  todo: TodoCounts;
  ideas: { replace: number; missing: number; episodes: number };
  disk: { free: number; total: number } | null;
  lastScan: number | null;
  busy: boolean;
  trash: number;
  onEmptyTrash: () => void;
  onTodo: (f: keyof TodoCounts) => void;
  onEverything: () => void;
  onOpen: (id: string) => void;
  onIdea: (v: "replace" | "missing" | "episodes") => void;
}) {
  const s = useMemo(() => {
    const films = items.filter((i) => i.kind === "movie");
    const shows = items.filter((i) => i.kind === "tv");
    const episodes = shows.reduce((a, i) => a + i.episodes.length, 0);
    const size = items.reduce((a, i) => a + i.size, 0);
    const minutes = films.reduce((a, i) => a + (i.runtime || i.media?.durationMin || 0), 0) + shows.reduce((a, i) => a + i.episodes.length * (i.media?.durationMin || 42), 0);
    const an = items.filter((i) => i.media);
    const res = (r: string[]) => an.filter((i) => r.includes(i.media!.resolution)).length;
    const genres = new Map<string, { n: number; size: number }>();
    for (const i of films) {
      const rel = i.path.slice((roots[i.libraryId] ?? "").length).replace(/^[\\/]+/, "").split(/[\\/]/);
      if (rel.length < 2) continue;
      const v = genres.get(rel[0]) ?? { n: 0, size: 0 };
      genres.set(rel[0], { n: v.n + 1, size: v.size + i.size });
    }
    const top = (l: MediaItem[]) => [...l].sort((a, b) => b.size - a.size).slice(0, 6);
    return {
      films: films.length, shows: shows.length, episodes, size, hours: Math.round(minutes / 60), analysed: an.length,
      k4: res(["4K"]), hd: res(["1080p"]), low: res(["720p", "SD"]), hdr: an.filter((i) => i.media!.hdr).length,
      fr: an.filter((i) => ["VF", "MULTI"].includes(langLabel(i.media!)) || i.audioOverride === "fr").length,
      genres: [...genres.entries()].filter(([, v]) => v.n >= 2).sort((a, b) => b[1].size - a[1].size).slice(0, 8),
      nGenres: [...genres.values()].filter((v) => v.n >= 2).length,
      bigFilms: top(films), bigShows: top(shows),
    };
  }, [items, roots]);
  const [confirmEmpty, setConfirmEmpty] = useState(false);
  const pct = (n: number) => (s.analysed ? Math.round((n / s.analysed) * 100) : 0);
  const qTotal = Math.max(1, s.k4 + s.hd + s.low);
  const a4 = (s.k4 / qTotal) * 100, a10 = (s.hd / qTotal) * 100;
  const maxG = Math.max(1, ...s.genres.map(([, v]) => v.size));
  const used = disk ? Math.round(((disk.total - disk.free) / disk.total) * 100) : 0;
  const full = used >= 90;
  const day = new Date().toLocaleDateString(locale(), { weekday: "long", day: "numeric", month: "long" });
  const ago = lastScan ? Math.max(0, Math.round((Date.now() - lastScan) / 60000)) : null;
  const anyTodo = todo.review + todo.incomplete + todo.rename + todo.genre > 0;

  return (
    <div className="dash">
      {top}
      <div className="dash-rows">

      {anyTodo ? (
        <div className="todo">
          <div><div className="todo-t">{t("À faire")}</div><div className="todo-s">{t("L'appli s'occupe de tout, tu vérifies avant.")}</div></div>
          <div className="todo-steps">
            {todo.review > 0 && <button className="todo-step" onClick={() => onTodo("review")}><i className="c-r"><IconAlert width={15} /></i><b>{todo.review}</b>{t("à vérifier")}</button>}
            {todo.incomplete > 0 && <button className="todo-step" onClick={() => onTodo("incomplete")}><i className="c-v"><IconSparkles width={15} /></i><b>{todo.incomplete}</b>{t("à compléter")}</button>}
            {todo.rename > 0 && <button className="todo-step" onClick={() => onTodo("rename")}><i className="c-p"><IconRename width={15} /></i><b>{todo.rename}</b>{t("à renommer")}</button>}
            {todo.genre > 0 && <button className="todo-step" onClick={() => onTodo("genre")}><i className="c-y"><IconFolder width={15} /></i><b>{todo.genre}</b>{t("à ranger par genre")}</button>}
          </div>
          {todo.incomplete + todo.rename + todo.genre > 0 && <button className="btn primary lg todo-go" onClick={onEverything} disabled={busy}><IconCheck />{t("Tout faire")}</button>}
        </div>
      ) : (
        <div className="allgood"><IconCheck width={16} />{t("Tout est en ordre")}</div>
      )}
      {middle}

      <div className="dash-top">
        <div><h2 className="lib-title">{t("Ta bibliothèque")}</h2><div className="dash-day">{day[0].toUpperCase() + day.slice(1)}</div></div>
        <div className="dash-live"><i />{t("Dossiers surveillés")}{ago !== null && ` · ${ago === 0 ? t("dernier scan à l'instant") : t("dernier scan il y a {n} min", { n: ago })}`}</div>
      </div>
      <div className="dash-grid">
        <div className="dcard c3"><h3>{t("Films")}</h3><b className="big">{s.films}</b><span>{s.nGenres ? t("dans {n} genres", { n: s.nGenres }) : " "}</span></div>
        <div className="dcard c3"><h3>{t("Séries")}</h3><b className="big">{s.shows}</b><span>{t("{n} épisodes", { n: s.episodes.toLocaleString(locale()) })}</span></div>
        <div className="dcard c3"><h3>{t("À regarder")}</h3><b className="big">{s.hours.toLocaleString(locale())} h</b><span>{t("≈ {n} jours non-stop", { n: Math.round(s.hours / 24) })}</span></div>
        <div className="dcard c3"><h3>{t("Place utilisée")}</h3><b className="big">{formatSize(s.size)}</b><span>{t("films et séries")}</span></div>

        <div className="dcard c4">
          <h3>{t("Espace disque")} {disk && <em className={full ? "bad" : "ok"}>{full ? t("Presque plein") : "OK"}</em>}</h3>
          {disk ? (<>
            <b className="big">{formatSize(disk.free)} <small>{t("libres")}</small></b>
            <div className="disk"><i style={{ width: `${used}%` }} className={full ? "full" : ""} /></div>
            <span>{t("{used} % utilisés sur {total} · garder au moins 10 % libres", { used, total: formatSize(disk.total) })}</span>
            {trash > 0 && (
              <div className="trash-row">
                <span>{t("Corbeille de l'appli :")} <b>{formatSize(trash)}</b> {t("(vidée toute seule après 7 jours)")}</span>
                <button className={"btn sm" + (confirmEmpty ? " danger-fill" : "")} disabled={busy} onClick={() => { if (confirmEmpty) { setConfirmEmpty(false); onEmptyTrash(); } else setConfirmEmpty(true); }}>{confirmEmpty ? t("Confirmer") : t("Vider")}</button>
              </div>
            )}
          </>) : <span>{t("Espace inconnu (disque injoignable ?)")}</span>}
        </div>

        <div className="dcard c4 dq">
          <div className="ring" style={{ background: `conic-gradient(#fbbf24 0 ${a4}%, #8b5cf6 ${a4}% ${a4 + a10}%, #f87171 ${a4 + a10}% 100%)` }}><span>{pct(s.k4)} %<small>{t("en 4K")}</small></span></div>
          <div className="legend">
            <div><i style={{ background: "#fbbf24" }} />4K<b>{s.k4}</b></div>
            <div><i style={{ background: "#8b5cf6" }} />1080p<b>{s.hd}</b></div>
            <div><i style={{ background: "#f87171" }} />{t("720p et moins")}<b>{s.low}</b></div>
            <div className="muted">{t("HDR / Dolby Vision : {n} %", { n: pct(s.hdr) })}</div>
          </div>
        </div>

        <div className="dcard c4">
          <h3>{t("Entretien")}</h3>
          <div className="ideas">
            <button onClick={() => onIdea("replace")}><b className="i-r">{ideas.replace}</b><span>{t("à remplacer (720p et moins)")}</span></button>
            <button onClick={() => onIdea("missing")}><b className="i-v">{ideas.missing}</b><span>{t("films manquants dans tes sagas")}</span></button>
            <button onClick={() => onIdea("episodes")}><b className="i-y">{ideas.episodes}</b><span>{t("épisodes manquants")}</span></button>
          </div>
          <span>{t("Avec le français : {n} % de tes fichiers", { n: pct(s.fr) })}</span>
        </div>

        <div className="dcard c4">
          <h3>{t("Place par genre")}</h3>
          {s.genres.map(([g, v]) => (
            <div key={g} className="bar-row">
              <span className="bar-l">{genreName(g)}</span>
              <span className="bar"><i style={{ width: `${(v.size / maxG) * 100}%` }} /></span>
              <span className="bar-v">{formatSize(v.size)} · {v.n}</span>
            </div>
          ))}
        </div>
        <div className="dcard c4">
          <h3>{t("Les plus gros films")}</h3>
          {s.bigFilms.map((i) => (
            <button key={i.id} className="big-row" onClick={() => onOpen(i.id)}><span>{displayTitle(i)}</span><em>{i.media?.resolution}</em><b>{formatSize(i.size)}</b></button>
          ))}
        </div>
        <div className="dcard c4">
          <h3>{t("Les plus grosses séries")}</h3>
          {s.bigShows.map((i) => (
            <button key={i.id} className="big-row" onClick={() => onOpen(i.id)}><span>{displayTitle(i)}</span><em>{t("{n} ép.", { n: i.episodes.length })}</em><b>{formatSize(i.size)}</b></button>
          ))}
        </div>
      </div>
      {bottom}
      </div>
    </div>
  );
}
