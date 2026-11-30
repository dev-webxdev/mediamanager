import { openUrl } from "@tauri-apps/plugin-opener";
import { Ep, ShowCompletion, img, showMissing } from "../api";
import { IconCheck, IconExternal, IconList, IconScan } from "../icons";
import { locale, t } from "../i18n";

const STATUS: Record<string, [string, string]> = {
  "Returning Series": ["En cours", "ok"],
  "In Production": ["En production", "ok"],
  "Planned": ["Prévue", "warn"],
  Ended: ["Terminée", ""],
  Canceled: ["Annulée", "err"],
};

const fmtDate = (d: string | null) => (d ? new Date(d).toLocaleDateString(locale(), { day: "numeric", month: "short", year: "numeric" }) : t("date inconnue"));
const code = (e: Ep) => `S${String(e.season).padStart(2, "0")}E${String(e.episode).padStart(2, "0")}`;

export function EpisodesPage({ data, busy, onAnalyze, onOpenItem, notify, onIgnore }: {
  data: ShowCompletion[] | null;
  busy: boolean;
  onAnalyze: () => void;
  onOpenItem: (itemId: string) => void;
  notify: (m: string, ok?: boolean) => void;
  onIgnore: (keys: string[]) => void;
}) {

  if (!data) {
    return (
      <div className="empty">
        <h3>{t("Épisodes manquants")}</h3>
        <p>{t("Pour chacune de tes séries, l'appli compare tes épisodes avec la liste TheMovieDB : épisodes absents dans une saison, saisons entières manquantes, et prochain épisode annoncé.")}</p>
        <button className="btn primary" onClick={onAnalyze} disabled={busy}><IconScan />{t("Rechercher les épisodes manquants")}</button>
      </div>
    );
  }

  // une seule page : les séries où il manque des épisodes (ou des saisons), puis les prochains épisodes
  const sorted = data.filter((s) => s.gaps.length > 0);
  const upcoming = data.filter((s) => s.next).sort((a, b) => (a.next?.airDate ?? "9999").localeCompare(b.next?.airDate ?? "9999"));
  const total = data.reduce((n, s) => n + showMissing(s), 0);

  const copy = async () => {
    const lines = data.filter((s) => s.gaps.length).map((s) =>
      `${s.name}\n${s.gaps.map((g) => g.whole ? `  - ${t("Saison {n} entière ({count} ép.)", { n: g.season, count: g.missing.length })}` : `  - ${t("Saison {n}", { n: g.season })} : ${g.missing.map((e) => t("ép. {n}", { n: e.episode })).join(", ")}`).join("\n")}`);
    try {
      await navigator.clipboard.writeText(lines.join("\n\n"));
      notify(t("Liste copiée : {n} épisode(s) manquant(s)", { n: total }));
    } catch {
      notify(t("Impossible de copier dans le presse-papiers"), false);
    }
  };

  return (
    <div className="page" style={{ maxWidth: 1200 }}>
      <div className="inline" style={{ marginBottom: 18, flexWrap: "wrap" }}>
        <span className="sub" style={{ color: "var(--muted)", fontSize: 14 }}>{t("{n} épisode(s) manquant(s) dans {s} série(s)", { n: total, s: sorted.length })}</span>
        <span className="spacer" />
        <button className="btn" onClick={copy} disabled={!total}><IconList />{t("Copier la liste")}</button>
        <button className="btn" onClick={onAnalyze} disabled={busy}><IconScan />{t("Actualiser")}</button>
      </div>

      {sorted.length === 0 && (
        <div className="empty" style={{ margin: "40px auto" }}>
          <IconCheck width={40} height={40} color="var(--ok)" />
          <h3>{t("Aucun épisode manquant")} 🎉</h3>
        </div>
      )}

      <div className="sagas">
        {sorted.map((s) => {
          const [label, cls] = STATUS[s.status] ? [t(STATUS[s.status][0]), STATUS[s.status][1]] : [s.status || "—", ""];
          const pct = s.aired ? Math.min(100, Math.round((Math.min(s.owned, s.aired) / s.aired) * 100)) : 100;
          // toujours tout ce qui manque pour la série (le chiffre du badge correspond à la liste)
          const shownGaps = s.gaps;
          const poster = img(s.posterPath, "w185");
          return (
            <div key={`${s.itemId}-${s.tmdbId}`} className="saga">
              <div className="saga-poster" style={{ cursor: "pointer" }} onClick={() => onOpenItem(s.itemId)}>{poster && <img src={poster} alt="" loading="lazy" />}</div>
              <div className="saga-body">
                <div className="saga-head">
                  <b style={{ cursor: "pointer" }} onClick={() => onOpenItem(s.itemId)}>{s.name}</b>
                  <span className={"badge " + cls}>{label}</span>
                  {showMissing(s) > 0 && <span className="badge err">{t("{n} manquant(s)", { n: showMissing(s) })}</span>}
                  <span className="spacer" />
                  <span style={{ color: "var(--faint)", fontSize: 12.5 }}>{t("{owned}/{aired} ép. diffusés", { owned: Math.min(s.owned, s.aired), aired: s.aired })}</span>
                  <button className="btn ghost sm icon" title={t("Voir sur TheMovieDB")} onClick={() => openUrl(`https://www.themoviedb.org/tv/${s.tmdbId}`).catch((e) => notify(String(e), false))}><IconExternal width={15} /></button>
                </div>
                <div className="bar" style={{ marginTop: 2 }}><i style={{ width: `${pct}%` }} /></div>
                {shownGaps.length > 0 && (
                  <ul className="gaps">
                    {shownGaps.map((g) => (
                      <li key={g.season}>
                        <b>{t("Saison {n}", { n: g.season })}</b>
                        {g.whole
                          ? <span> : {t("entière ({n} ép., depuis le {date})", { n: g.missing.length, date: fmtDate(g.missing[0]?.airDate ?? null) })}</span>
                          : <span> : {g.missing.map((e) => <i key={e.episode} title={`${code(e)} — ${e.title} (${fmtDate(e.airDate)})`}>{t("ép. {n}", { n: e.episode })}</i>)}
                              <em> ({t("{n} sur {total}", { n: g.missing.length, total: g.aired })})</em></span>}
                        <button className="btn ghost sm gap-ignore" title={t("Ce n'est pas un vrai manque (ex : épisode spécial compté par TMDB) : ne plus l'afficher")}
                          onClick={() => onIgnore(g.missing.map((e) => `${s.tmdbId}-${e.season}-${e.episode}`))}>{t("Ignorer")}</button>
                      </li>
                    ))}
                  </ul>
                )}
                {s.next && (
                  <div className="nextep">{t("Prochain :")} <b>{code(s.next)}</b>{s.next.title ? ` « ${s.next.title} »` : ""} — {fmtDate(s.next.airDate)}</div>
                )}
              </div>
            </div>
          );
        })}
      </div>

      {upcoming.length > 0 && (
        <section className="soon">
          <h2>{t("Prochains épisodes")}<span className="n">{upcoming.length}</span></h2>
          <div className="soon-eps">
            {upcoming.map((s) => (
              <button key={`${s.itemId}-${s.tmdbId}`} className="soon-ep" onClick={() => onOpenItem(s.itemId)}>
                <span className="soon-ep-img">{img(s.posterPath, "w185") && <img src={img(s.posterPath, "w185")!} alt="" loading="lazy" />}</span>
                <span className="soon-ep-t"><b>{s.name}</b><small>{code(s.next!)}{s.next!.title ? ` · ${s.next!.title}` : ""}</small></span>
                <em>{fmtDate(s.next!.airDate)}</em>
              </button>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
