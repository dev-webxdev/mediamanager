import { ReactNode, memo, useRef, useState } from "react";
import { MediaItem, displayTitle, displayYear, img, isNew } from "../api";
import { IconChevron } from "../icons";
import { genreName, t } from "../i18n";
import { Ratings } from "./Ratings";

const runtime = (m: number | null | undefined) => (m ? `${Math.floor(m / 60)} h ${String(m % 60).padStart(2, "0")}` : null);

/** Grande bannière : image de fond, titre, infos, résumé et boutons. */
export function Hero({ item, short, actions, children }: { item: MediaItem | null; short?: boolean; actions?: ReactNode; children?: ReactNode }) {
  const bg = item ? img(item.backdropPath, "w1280") : null;
  const q = item?.media?.resolution;
  return (
    <section className={"hero" + (short ? " short" : "")}>
      <div className="hero-bg">{bg ? <img key={bg} src={bg} alt="" draggable={false} /> : <div className="hero-ph" />}</div>
      {children}
      {item && (
        <div className="hero-in">
          <div className="hero-kind"><i />{item.kind === "tv" ? t("SÉRIE") : t("FILM")}</div>
          <h1>{displayTitle(item)}</h1>
          <div className="hero-meta">
            <Ratings item={item} />
            {displayYear(item) && <span>{displayYear(item)}</span>}
            {item.kind === "movie" && runtime(item.runtime) && <span>{runtime(item.runtime)}</span>}
            {item.kind === "tv" && <span>{t("{n} ép.", { n: item.episodes.length })}</span>}
            {q && <span className={"chip" + (q === "4K" ? " k4" : "")}>{q}</span>}
            {item.media?.hdr && <span className="chip hdr">HDR</span>}
          </div>
          {item.overview && <p className="hero-ov">{item.overview}</p>}
          <div className="hero-acts">{actions}</div>
        </div>
      )}
    </section>
  );
}

/** Une rangée d'affiches qui défile, avec flèches au survol. */
export function Row({ title, count, onMore, children }: { title: string; count?: string; onMore?: () => void; children: ReactNode }) {
  const track = useRef<HTMLDivElement>(null);
  const [atStart, setAtStart] = useState(true);
  const move = (dir: number) => {
    const el = track.current;
    if (el) el.scrollBy({ left: dir * el.clientWidth * 0.85, behavior: "smooth" });
  };
  return (
    <section className="nrow">
      <h2>{title}{count && <span className="n">{count}</span>}
        {onMore && <button className="more" onClick={onMore}>{t("Tout voir")}<IconChevron width={14} /></button>}</h2>
      <div className="rw">
        {!atStart && <button className="arr l" onClick={() => move(-1)} aria-label={t("Précédent")}><IconChevron style={{ transform: "rotate(180deg)" }} /></button>}
        <div className="track" ref={track} onScroll={(e) => setAtStart(e.currentTarget.scrollLeft < 10)}>{children}</div>
        <button className="arr r" onClick={() => move(1)} aria-label={t("Suivant")}><IconChevron /></button>
      </div>
    </section>
  );
}

/** Affiche dans une rangée (titre au survol). */
export const PosterCard = memo(function PosterCard({ item, onOpen, attention, ribbon }: { item: MediaItem; onOpen: (id: string) => void; attention?: boolean; ribbon?: string }) {
  const src = img(item.posterPath, "w342");
  const q = item.media?.resolution;
  return (
    <button className="ncard p" onClick={() => onOpen(item.id)} title={displayTitle(item)}>
      {src ? <img src={src} alt="" loading="lazy" decoding="async" draggable={false} /> : <span className="ph-t">{displayTitle(item)}</span>}
      {q === "4K" && <span className="qb chip k4">4K</span>}
      {(q === "720p" || q === "SD") && <span className="qb chip low">{q}</span>}
      {attention && <span className="att" />}
      {ribbon ? <span className="rib">{ribbon}</span> : isNew(item) ? <span className="rib">{t("NOUVEAU")}</span> : null}
      <span className="cap"><b>{displayTitle(item)}</b><small>{[displayYear(item), item.genres[0] && genreName(item.genres[0])].filter(Boolean).join(" · ")}</small></span>
    </button>
  );
});

/** Carte paysage (image de fond + titre). */
export const WideCard = memo(function WideCard({ item, onOpen, sub }: { item: MediaItem; onOpen: (id: string) => void; sub?: string }) {
  const src = img(item.backdropPath, "w780") ?? img(item.posterPath, "w342");
  return (
    <button className="ncard w" onClick={() => onOpen(item.id)} title={displayTitle(item)}>
      {src && <img src={src} alt="" loading="lazy" decoding="async" draggable={false} />}
      {isNew(item) && <span className="rib">{t("NOUVEAU")}</span>}
      <span className="ct">{displayTitle(item)}{sub && <small>{sub}</small>}</span>
    </button>
  );
});
