import { Progress } from "../api";
import { IconSparkles, IconX } from "../icons";
import { t } from "../i18n";

export type News = { movies: number; shows: number; released: string[]; newMissing: number; toArrange: number; newEpisodes: number; addedEps: { title: string; n: number }[] };
export type NewsTarget = "movies" | "shows" | "episodes-added" | "missing" | "episodes" | "sagas";

const TASKS: Record<string, string> = { tools: "Préparation (une seule fois)", scan: "Scan", match: "Identification", generate: "Génération", sagas: "Sagas", missing: "Films manquants", episodes: "Épisodes manquants" };

/** Carte « Nouveautés » : chaque ligne mène à l'endroit concerné. */
export function NewsCard({ news, onGo, onClose }: { news: News; onGo: (t: NewsTarget) => void; onClose: () => void }) {
  return (
    <div className="toast news">
      <div className="tl"><IconSparkles width={16} /><span><b>{t("Nouveautés")}</b></span>
        <button className="btn ghost sm icon" onClick={onClose} title={t("Fermer")} aria-label={t("Fermer")}><IconX width={14} /></button></div>
      <div className="news-lines">
        {news.movies > 0 && <button onClick={() => onGo("movies")}>🎬 {t("{n} nouveau(x) film(s) ajouté(s)", { n: news.movies })}</button>}
        {news.addedEps.length > 0 && <button onClick={() => onGo("episodes-added")}>🎞 {t("{n} nouvel(s) épisode(s) :", { n: news.addedEps.reduce((a, x) => a + x.n, 0) })} {news.addedEps.slice(0, 3).map((x) => `${x.title} (${x.n})`).join(", ")}{news.addedEps.length > 3 ? "…" : ""}</button>}
        {news.shows > 0 && <button onClick={() => onGo("shows")}>📺 {t("{n} nouvelle(s) série(s) ajoutée(s)", { n: news.shows })}</button>}
        {news.released.length > 0 && <button onClick={() => onGo("missing")}>🍿 {t("Sorti(s) dans tes sagas :")} {news.released.slice(0, 3).join(", ")}{news.released.length > 3 ? "…" : ""}</button>}
        {news.newMissing > 0 && <button onClick={() => onGo("missing")}>🧩 {t("{n} film(s) manquant(s) en plus dans tes sagas", { n: news.newMissing })}</button>}
        {news.newEpisodes > 0 && <button onClick={() => onGo("episodes")}>📺 {t("{n} nouvel(s) épisode(s) sorti(s) dans tes séries", { n: news.newEpisodes })}</button>}
        {news.toArrange > 0 && <button onClick={() => onGo("sagas")}>📁 {t("{n} saga(s) à ranger", { n: news.toArrange })}</button>}
      </div>
    </div>
  );
}

/** Tâche en cours (scan, génération…) avec sa progression. */
export function ProgressToast({ progress }: { progress: Progress }) {
  return (
    <div className="toast">
      <div className="tl"><span className="spin" /><span>{progress.label}</span>
        <em>{progress.total > 0 ? `${progress.current}/${progress.total}` : ""}</em></div>
      <div className={"bar" + (progress.task === "scan" ? " indet" : "")}>
        <i style={{ width: `${progress.total ? (progress.current / progress.total) * 100 : 0}%` }} />
      </div>
      <div style={{ fontSize: 11.5, color: "var(--faint)", marginTop: 6 }}>{TASKS[progress.task] ? t(TASKS[progress.task]) : progress.task}</div>
    </div>
  );
}
