import { useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { SagaCompletion, SagaPart, img, isCollected } from "../api";
import { IconCheck, IconExternal, IconEyeOff, IconList, IconScan, IconStar, IconUndo } from "../icons";
import { locale, t } from "../i18n";

function PartCard({ p, kind, onOpen, onHide }: { p: SagaPart; kind: "owned" | "missing" | "upcoming"; onOpen: (p: SagaPart) => void; onHide?: () => void }) {
  const src = img(p.posterPath, "w185");
  return (
    <div className={"part " + kind} onClick={() => onOpen(p)} title={p.overview ?? p.title}>
      <div className="part-poster">
        {src ? <img src={src} alt="" loading="lazy" /> : <div className="part-ph">{p.title}</div>}
        <span className="part-tag">
          {kind === "owned" ? <IconCheck width={12} height={12} strokeWidth={3} /> : kind === "missing" ? t("Manquant") : p.releaseDate ? t("Sortie {date}", { date: new Date(p.releaseDate).toLocaleDateString(locale()) }) : t("À venir")}
        </span>
        {onHide && (
          <button className="part-hide" title={t("Je n'en veux pas : ne plus le compter comme manquant")} aria-label={t("Cacher ce film")}
            onClick={(e) => { e.stopPropagation(); onHide(); }}><IconEyeOff width={15} height={15} /></button>
        )}
      </div>
      <div className="part-title">{p.title}</div>
      <div className="part-sub">
        {p.year ?? "—"}
        {p.rating ? <span className="part-rate"><IconStar width={11} height={11} />{p.rating.toLocaleString(locale(), { minimumFractionDigits: 1, maximumFractionDigits: 1 })}</span> : null}
      </div>
    </div>
  );
}

export function MissingPage({ data, all, hidden, busy, onAnalyze, onOpenItem, notify, onHide }: {
  data: SagaCompletion[] | null;
  /** liste complète (avec les films cachés), pour pouvoir les remettre */
  all: SagaCompletion[] | null;
  hidden: number[];
  onHide: (tmdbIds: number[], hide: boolean) => void;
  busy: boolean;
  onAnalyze: () => void;
  onOpenItem: (itemId: string) => void;
  notify: (m: string, ok?: boolean) => void;
}) {
  const [singles, setSingles] = useState(() => {
    try { return localStorage.getItem("missing-singles") === "1"; } catch { return false; }
  });
  const toggleSingles = (v: boolean) => {
    setSingles(v);
    try { localStorage.setItem("missing-singles", v ? "1" : "0"); } catch { /* ignore */ }
  };

  if (!data) {
    return (
      <div className="empty">
        <h3>{t("Films manquants")}</h3>
        <p>{t("Pour chaque saga dont tu possèdes au moins un film, l'appli récupère la liste complète sur TheMovieDB et te montre les films qu'il te manque, ainsi que ceux qui vont sortir.")}</p>
        <button className="btn primary" onClick={onAnalyze} disabled={busy}><IconScan />{t("Rechercher les films manquants")}</button>
      </div>
    );
  }

  const hiddenSingles = data.filter((s) => !isCollected(s)).length;
  const base = singles ? data : data.filter(isCollected);
  const totalMissing = base.reduce((n, s) => n + s.missing.length, 0);
  // une seule page : les sagas où il manque des films, puis ce qui va sortir
  const list = base.filter((s) => s.missing.length > 0);
  const soon = base.flatMap((s) => s.upcoming.map((p) => ({ p, saga: s.name })))
    .sort((a, b) => (a.p.releaseDate ?? "9999").localeCompare(b.p.releaseDate ?? "9999"));

  // films cachés par l'utilisateur, retrouvés dans la liste complète (une seule fois chacun)
  const hiddenSet = new Set(hidden);
  const hiddenParts = [...new Map((all ?? []).flatMap((s) => s.missing.filter((p) => hiddenSet.has(p.tmdbId)).map((p) => [p.tmdbId, { p, saga: s.name }] as const))).values()];
  const open = (p: SagaPart) => (p.itemId ? onOpenItem(p.itemId) : openUrl(`https://www.themoviedb.org/movie/${p.tmdbId}`).catch((e) => notify(String(e), false)));

  const copy = async () => {
    const lines = base.filter((s) => s.missing.length).map((s) => `${s.name}\n${s.missing.map((p) => `  - ${p.title}${p.year ? ` (${p.year})` : ""}`).join("\n")}`);
    try {
      await navigator.clipboard.writeText(lines.join("\n\n"));
      notify(t("Liste copiée : {n} film(s) manquant(s)", { n: totalMissing }));
    } catch {
      notify(t("Impossible de copier dans le presse-papiers"), false);
    }
  };

  return (
    <div className="page" style={{ maxWidth: 1200 }}>
      <div className="inline" style={{ marginBottom: 18, flexWrap: "wrap" }}>
        <span className="sub" style={{ color: "var(--muted)", fontSize: 14 }}>{t("{n} film(s) manquant(s) dans {s} saga(s)", { n: totalMissing, s: list.length })}</span>
        <span className="spacer" />
        <label className="toggle" style={{ padding: 0 }} title={t("Ex : tu n'as que Prey → la saga Predator est masquée")}>
          <input type="checkbox" checked={singles} onChange={(e) => toggleSingles(e.target.checked)} /><span className="sw" />
          <span className="t" style={{ fontSize: 12.5 }}>{t("Sagas où j'ai 1 seul film")}{hiddenSingles && !singles ? ` (${t("{n} masquées", { n: hiddenSingles })})` : ""}</span>
        </label>
        <button className="btn" onClick={copy} disabled={!totalMissing}><IconList />{t("Copier la liste")}</button>
        <button className="btn" onClick={onAnalyze} disabled={busy}><IconScan />{t("Actualiser")}</button>
      </div>

      {list.length === 0 && (
        <div className="empty" style={{ margin: "40px auto" }}>
          <IconCheck width={40} height={40} color="var(--ok)" />
          <h3>{t("Aucune saga incomplète")} 🎉</h3>
          <p style={{ color: "var(--muted)" }}>{t("Survole un film manquant et clique sur l'œil barré pour le cacher si tu ne veux pas l'avoir.")}</p>
        </div>
      )}

      <div className="sagas">
        {list.map((s) => {
          const total = s.owned.length + s.missing.length;
          const pct = total ? Math.round((s.owned.length / total) * 100) : 100;
          const parts: [SagaPart, "owned" | "missing" | "upcoming"][] = [
            ...s.owned.map((p) => [p, "owned"] as [SagaPart, "owned"]),
            ...s.missing.map((p) => [p, "missing"] as [SagaPart, "missing"]),
          ].sort((a, b) => (a[0].releaseDate ?? "9999").localeCompare(b[0].releaseDate ?? "9999"));
          return (
            <div key={s.id} className="saga missing-saga">
              <div className="saga-body" style={{ gridColumn: "1 / -1" }}>
                <div className="saga-head">
                  <b>{s.name}</b>
                  {s.missing.length > 0
                    ? <span className="badge err">{t("{n} manquant(s)", { n: s.missing.length })}</span>
                    : <span className="badge ok">{t("Complète")}</span>}
                  {s.upcoming.length > 0 && <span className="badge warn">{t("{n} à venir", { n: s.upcoming.length })}</span>}
                  <span className="spacer" />
                  <span style={{ color: "var(--faint)", fontSize: 12.5 }}>{t("{owned}/{total} films", { owned: s.owned.length, total })}</span>
                  <button className="btn ghost sm icon" title={t("Voir la saga sur TheMovieDB")} onClick={() => openUrl(`https://www.themoviedb.org/collection/${s.id}`).catch((e) => notify(String(e), false))}><IconExternal width={15} /></button>
                </div>
                <div className="bar" style={{ marginTop: 2 }}><i style={{ width: `${pct}%` }} /></div>
                <div className="parts">
                  {parts.map(([p, k]) => <PartCard key={p.tmdbId} p={p} kind={k} onOpen={open} onHide={k === "missing" ? () => onHide([p.tmdbId], true) : undefined} />)}
                </div>
              </div>
            </div>
          );
        })}
      </div>

      {hiddenParts.length > 0 && (
        <details className="hidden-films">
          <summary>{t("Films cachés ({n}) : tu as dit ne pas les vouloir", { n: hiddenParts.length })}</summary>
          <div className="parts">
            {hiddenParts.map(({ p, saga }) => (
              <div key={p.tmdbId} className="soon-it">
                <PartCard p={p} kind="missing" onOpen={open} />
                <div className="soon-saga">{saga}</div>
                <button className="btn sm part-back" onClick={() => onHide([p.tmdbId], false)}><IconUndo width={13} />{t("Remettre")}</button>
              </div>
            ))}
          </div>
        </details>
      )}

      {soon.length > 0 && (
        <section className="soon">
          <h2>{t("Bientôt dans tes sagas")}<span className="n">{soon.length}</span></h2>
          <div className="parts soon-parts">
            {soon.map(({ p, saga }) => (
              <div key={p.tmdbId} className="soon-it">
                <PartCard p={p} kind="upcoming" onOpen={open} />
                <div className="soon-saga">{saga}</div>
              </div>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
