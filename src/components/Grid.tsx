import { memo, useState } from "react";
import { MediaItem, displayTitle, displayYear, formatSize, img, sourceOf } from "../api";
import { IconCheck } from "../icons";
import { genreName, t } from "../i18n";

function Poster({ item }: { item: MediaItem }) {
  const [loaded, setLoaded] = useState(false);
  const [failed, setFailed] = useState(false);
  const src = img(item.posterPath, "w342");
  // nouvelle affiche (après identification ou génération) : on repart de zéro
  const [shown, setShown] = useState(src);
  if (shown !== src) { setShown(src); setLoaded(false); setFailed(false); }
  return (
    <div className="poster">
      {(!src || failed || !loaded) && (
        <div className="ph">
          {displayTitle(item)}
          <small>{displayYear(item) ?? ""}</small>
        </div>
      )}
      {src && !failed && (
        <img key={src} src={src} loading="lazy" decoding="async" className={loaded ? "loaded" : ""} onLoad={() => setLoaded(true)} onError={() => setFailed(true)} alt="" draggable={false} />
      )}
      <div className="shade" />
    </div>
  );
}

/** Affiche épurée : titre, année, et un simple point jaune s'il reste quelque chose à faire. */
export const Card = memo(function Card({
  item, selected, onOpen, onToggle, attention,
}: {
  item: MediaItem;
  selected: boolean;
  onOpen: (i: MediaItem) => void;
  onToggle: (id: string, shift: boolean) => void;
  attention?: boolean;
}) {
  return (
    <div
      className={"card" + (selected ? " selected" : "")}
      onClick={(e) => (e.ctrlKey || e.shiftKey ? onToggle(item.id, e.shiftKey) : onOpen(item))}
    >
      <div style={{ position: "relative" }}>
        <Poster item={item} />
        {attention && <span className="todo-dot" title={t("Il reste quelque chose à faire (détail en cliquant)")} />}
        <div className="check" onClick={(e) => { e.stopPropagation(); onToggle(item.id, e.shiftKey); }}>
          {selected && <IconCheck width={15} height={15} color="white" strokeWidth={3} />}
        </div>
      </div>
      <div className="meta">
        <div className="t" title={displayTitle(item)}>{displayTitle(item)}</div>
        <div className="s"><span>{displayYear(item) ?? "—"}</span>
          {/* qualité en un coup d'œil : seulement ce qui sort du lot (4K, HDR, Dolby Vision) */}
          {item.media?.resolution === "4K" && <span className="qb">4K</span>}
          {item.media?.hdr && <span className="qb hdr">{item.media.hdr === "Dolby Vision" ? "DV" : "HDR"}</span>}
          {item.kind === "tv" && <span>· {t("{n} ép.", { n: item.episodes.length })}</span>}{item.size > 0 && <span className="size">· {formatSize(item.size)}</span>}</div>
      </div>
    </div>
  );
});

/** Ligne de la vue « Liste » : petite affiche, titre, infos utiles. */
export const Row = memo(function Row({
  item, selected, onOpen, onToggle, attention,
}: {
  item: MediaItem;
  selected: boolean;
  onOpen: (i: MediaItem) => void;
  onToggle: (id: string, shift: boolean) => void;
  attention?: boolean;
}) {
  const src = img(item.posterPath, "w92");
  const quality = [item.media?.resolution, item.kind === "movie" ? sourceOf(item.path) : ""].filter(Boolean).join(" ");
  return (
    <div className={"lrow" + (selected ? " selected" : "")}
      onClick={(e) => (e.ctrlKey || e.shiftKey ? onToggle(item.id, e.shiftKey) : onOpen(item))}>
      <div className="check" onClick={(e) => { e.stopPropagation(); onToggle(item.id, e.shiftKey); }}>
        {selected && <IconCheck width={13} height={13} color="white" strokeWidth={3} />}
      </div>
      <div className="lrow-img">{src && <img key={src} src={src} loading="lazy" decoding="async" alt="" draggable={false} />}</div>
      <div className="lrow-t"><b title={displayTitle(item)}>{displayTitle(item)}</b>{attention && <span className="todo-dot inline" title={t("Il reste quelque chose à faire")} />}<small>{item.genres?.slice(0, 2).map(genreName).join(", ")}</small></div>
      <span className="lrow-c">{displayYear(item) ?? "—"}</span>
      <span className="lrow-c">{item.kind === "tv" ? t("{n} ép.", { n: item.episodes.length }) : quality || "—"}</span>
      <span className="lrow-c r">{item.size > 0 ? formatSize(item.size) : "—"}</span>
    </div>
  );
});
