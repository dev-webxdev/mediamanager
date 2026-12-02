import { InboxItem, Kind, MediaItem, displayTitle } from "../api";
import { ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { IconAlert, IconCheck, IconChevron, IconFolder, IconGrid, IconGridSmall, IconList, IconRename, IconSearch, IconSparkles, IconTrash, IconUndo, IconX } from "../icons";
import { Card, Row } from "./Grid";
import { genreName, t } from "../i18n";

/** Très grosses bibliothèques : les premières affiches tout de suite, la suite au fur et à mesure du défilement. */
const STEP = 240;
function Progressive<T>({ list, children }: { list: T[]; children: (shown: T[]) => ReactNode }) {
  const [n, setN] = useState(STEP);
  const end = useRef<HTMLDivElement>(null);
  // nouvelle liste (filtre, tri, recherche) : on repart du début ; une simple mise à jour d'une fiche ne fait pas remonter
  const id = (x: T | undefined) => (x as { id?: string } | undefined)?.id ?? "";
  const sig = `${list.length}:${id(list[0])}:${id(list[list.length - 1])}`;
  useEffect(() => { setN(STEP); }, [sig]);
  useEffect(() => {
    const el = end.current;
    if (!el || n >= list.length) return;
    const io = new IntersectionObserver((es) => { if (es.some((e) => e.isIntersecting)) setN((x) => x + STEP); }, { rootMargin: "1200px 0px" });
    io.observe(el);
    return () => io.disconnect();
  }, [n, list.length]);
  return <>{children(list.length > n ? list.slice(0, n) : list)}{n < list.length && <div ref={end} className="more-sentinel" style={{ height: 1 }} />}</>;
}

/** Taille d'affichage : grandes affiches, petites affiches ou liste (retenue pour la prochaine fois). */
type Density = "big" | "small" | "list";
const DENSITY_KEY = "mm-density";
const readDensity = (): Density => {
  try { const v = localStorage.getItem(DENSITY_KEY); return v === "small" || v === "list" ? v : "big"; } catch { return "big"; }
};

export type Filter = "all" | "review" | "incomplete" | "rename" | "complete" | "genre";
export type Layout = "genre" | "az" | "recent";
export const TASKS_LABEL: Record<Filter, string> = { all: "", review: "À vérifier", incomplete: "À compléter", rename: "À renommer", complete: "Complets", genre: "À ranger" };

/** Films ou séries : barre « À faire » (ou la tâche choisie), puis la grille, par genre ou à plat. */
export function Library(p: {
  /** grande bannière au-dessus (vue complète) */
  hero?: React.ReactNode;
  /** rangée d'affiches qui défile (vue « Par genre » en grandes affiches) */
  renderRow: (title: string, list: MediaItem[], group: string) => React.ReactNode;
  kind: Kind;
  filter: Filter;
  setFilter: (f: Filter) => void;
  layout: Layout;
  setLayout: (l: Layout) => void;
  query: string;
  setQuery: (q: string) => void;
  counts: { review: number; incomplete: number; rename: number; genre: number };
  busy: boolean;
  visible: MediaItem[];
  targets: string[];
  selected: Set<string>;
  clearSelection: () => void;
  canUndo: boolean;
  groupOf: (i: MediaItem) => string;
  attention: (i: MediaItem) => boolean;
  onEverything: () => void;
  /** doublons de ce type (film/série) : une copie bloque souvent le rangement, l'autre reste à la racine */
  dups: number;
  onDups: () => void;
  onFix: () => void;
  onConfirmAll: () => void;
  onGenerate: () => void;
  onRename: () => void;
  onGenre: () => void;
  /** films des dossiers à trier et leur destination proposée (« films › Action ») */
  places?: Map<string, InboxItem>;
  onUndo: () => void;
  onOpen: (id: string) => void;
  onToggle: (id: string, shift: boolean) => void;
}) {
  const { kind, filter, counts, visible, targets, busy } = p;
  const [density, setDensityState] = useState<Density>(readDensity);
  const setDensity = (d: Density) => { setDensityState(d); try { localStorage.setItem(DENSITY_KEY, d); } catch { /* rien */ } };
  // fonction stable : les cartes (mémorisées) ne sont pas redessinées à chaque rendu de l'appli
  const { onOpen } = p;
  const openItem = useCallback((x: MediaItem) => onOpen(x.id), [onOpen]);
  const items = (list: MediaItem[], att: (i: MediaItem) => boolean) => density === "list" ? (
    <div className="lrows">
      <div className="lrow head"><span /><span /><span>{t("Titre")}</span><span className="lrow-c">{t("Année")}</span><span className="lrow-c">{kind === "tv" ? t("Épisodes") : t("Qualité")}</span><span className="lrow-c r">{t("Taille")}</span></div>
      <Progressive list={list}>{(shown) => shown.map((i) => <Row key={i.id} item={i} selected={p.selected.has(i.id)} onOpen={openItem} onToggle={p.onToggle} attention={att(i)} />)}</Progressive>
    </div>
  ) : (
    <div className={"grid" + (density === "small" ? " grid-sm" : "")}>
      <Progressive list={list}>{(shown) => shown.map((i) => <Card key={i.id} item={i} selected={p.selected.has(i.id)} onOpen={openItem} onToggle={p.onToggle} attention={att(i)} />)}</Progressive>
    </div>
  );
  const { groupOf } = p;
  const byGenre = filter === "all" && kind === "movie" && p.layout === "genre" && !p.query.trim();
  // regroupement par genre : recalculé seulement quand la liste change (pas à chaque progression d'une tâche)
  const groups = useMemo(() => !byGenre ? [] :
    Object.entries(visible.reduce<Record<string, MediaItem[]>>((acc, i) => { (acc[groupOf(i)] ??= []).push(i); return acc; }, {}))
      .sort(([a], [b]) => (a === "À ranger" ? -1 : b === "À ranger" ? 1 : a === "Autres" ? 1 : b === "Autres" ? -1 : a.localeCompare(b, "fr"))), [byGenre, visible, groupOf]);

  return (
    <div className={"libview" + (p.hero ? " with-hero" : "")}>
      {p.hero}
      <div className="lib-head">
        <h1>{kind === "movie" ? t("Films") : t("Séries")}</h1>
        {filter === "all" && (
          <div className="seg">
            {((kind === "movie" ? ["genre", "az", "recent"] : ["az", "recent"]) as Layout[]).map((l) => (
              <button key={l} className={(p.layout === l || (kind === "tv" && p.layout === "genre" && l === "az")) ? "on" : ""} onClick={() => p.setLayout(l)}>
                {t({ genre: "Par genre", az: "De A à Z", recent: "Ajouts récents" }[l])}
              </button>
            ))}
          </div>
        )}
        <span className="spacer" />
        <div className="seg icons" title={t("Affichage")}>
          {([["big", IconGrid, "Grandes affiches"], ["small", IconGridSmall, "Petites affiches"], ["list", IconList, "Liste"]] as const).map(([d, Icon, label]) => (
            <button key={d} className={density === d ? "on" : ""} title={t(label)} onClick={() => setDensity(d)}><Icon width={16} /></button>
          ))}
        </div>
        <div className="search"><IconSearch /><input value={p.query} onChange={(e) => p.setQuery(e.target.value)} placeholder={kind === "movie" ? t("Rechercher un film") : t("Rechercher une série")} />{p.query && <IconX style={{ cursor: "pointer" }} onClick={() => p.setQuery("")} role="button" aria-label={t("Effacer la recherche")} />}</div>
      </div>

      {filter === "all" ? (
        (counts.review + counts.incomplete + counts.rename + counts.genre + p.dups) > 0 ? (
          <div className="todo">
            <div><div className="todo-t">{t("À faire")}</div><div className="todo-s">{t("L'appli s'occupe de tout, tu vérifies avant.")}</div></div>
            <div className="todo-steps">
              {counts.review > 0 && <button className="todo-step" onClick={() => p.setFilter("review")}><i className="c-r"><IconAlert width={15} /></i><b>{counts.review}</b>{t("à vérifier")}</button>}
              {counts.incomplete > 0 && <button className="todo-step" onClick={() => p.setFilter("incomplete")}><i className="c-v"><IconSparkles width={15} /></i><b>{counts.incomplete}</b>{t("à compléter")}</button>}
              {counts.rename > 0 && <button className="todo-step" onClick={() => p.setFilter("rename")}><i className="c-p"><IconRename width={15} /></i><b>{counts.rename}</b>{t("à renommer")}</button>}
              {counts.genre > 0 && <button className="todo-step" onClick={() => p.setFilter("genre")}><i className="c-y"><IconFolder width={15} /></i><b>{counts.genre}</b>{t("à ranger")}</button>}
              {p.dups > 0 && <button className="todo-step" onClick={p.onDups} title={t("Deux copies du même film : choisis celle à garder, l'autre pourra ensuite être rangée")}><i className="c-r"><IconTrash width={15} /></i><b>{p.dups}</b>{t("doublon(s) à trier")}</button>}
            </div>
            {(counts.incomplete + counts.rename + counts.genre) > 0 && <button className="btn primary lg todo-go" onClick={p.onEverything} disabled={busy}><IconCheck />{t("Tout faire")}</button>}
          </div>
        ) : (
          <div className="allgood"><IconCheck width={16} />{t("Tout est en ordre")}</div>
        )
      ) : (
        <div className="taskbar">
          <button className="btn ghost sm" onClick={() => { p.setFilter("all"); p.clearSelection(); }}><IconChevron width={16} style={{ transform: "rotate(180deg)" }} />{t("Retour")}</button>
          <h3>{t(TASKS_LABEL[filter])}<small>{visible.length}</small></h3>
          <span className="spacer" />
          {filter === "review" && <button className="btn sm" onClick={p.onFix}><IconSearch width={16} />{t("Corriger")}</button>}
          {filter === "review" && visible.some((x) => x.tmdbId) && <button className="btn sm primary" onClick={p.onConfirmAll} disabled={busy}><IconCheck width={16} />{p.selected.size ? t("C'est bon") : t("Tout valider")}</button>}
          {filter === "incomplete" && <button className="btn sm primary" onClick={p.onGenerate} disabled={!targets.length}><IconSparkles width={16} />{t("Compléter ({n})", { n: targets.length })}</button>}
          {(filter === "rename" || filter === "genre") && p.canUndo && <button className="btn sm" onClick={p.onUndo} disabled={busy}><IconUndo width={16} />{t("Annuler le dernier")}</button>}
          {filter === "rename" && <button className="btn sm primary" onClick={p.onRename} disabled={busy || !targets.length}><IconRename width={16} />{t("Renommer ({n})", { n: targets.length })}</button>}
          {filter === "genre" && <button className="btn sm primary" onClick={p.onGenre} disabled={busy || !targets.length}><IconFolder width={16} />{p.selected.size ? t("Ranger ({n})", { n: targets.length }) : t("Tout ranger ({n})", { n: targets.length })}</button>}
        </div>
      )}
      {filter === "genre" && p.places && visible.some((i) => p.places!.has(i.id)) && (
        <div className="note info places">
          <b>{t("Dossier à trier : destination proposée")}</b>
          {visible.filter((i) => p.places!.has(i.id)).slice(0, 8).map((i) => (
            <div key={i.id} className="rn-line"><span className="from">{displayTitle(i)}</span><IconChevron width={14} /><span className="to">{p.places!.get(i.id)!.label}</span></div>
          ))}
        </div>
      )}

      {byGenre ? (
        density === "big" ? <div className="rows-wrap">{groups.map(([g, list]) => p.renderRow(g === "À ranger" || g === "Autres" ? t(g) : genreName(g), list, g))}</div> :
        groups.map(([g, list]) => (
          <section key={g} className="genre-sec">
            <h2>{g === "À ranger" || g === "Autres" ? t(g) : genreName(g)}<small>{list.length > 1 ? t("{n} films", { n: list.length }) : t("{n} film", { n: list.length })}</small></h2>
            {items(list, p.attention)}
          </section>
        ))
      ) : (
        items(visible, (i) => filter === "all" && p.attention(i))
      )}
      {visible.length === 0 && p.query.trim() && <div className="empty-mini">{t("Aucun résultat pour « {q} ».", { q: p.query.trim() })}</div>}
    </div>
  );
}
