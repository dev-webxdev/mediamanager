import { useEffect, useMemo, useRef, useState } from "react";
import { isTopLayer, useFocusTrap } from "../focusTrap";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { LANG_NAMES, MediaItem, api, displayTitle, displayYear, formatSize, img, missingDetails, missingParts, sourceOf, unavailableLabels } from "../api";
import { IconAlert, IconFolder, IconDownload, IconPlay, IconCheck, IconExternal, IconImage, IconPencil, IconRename, IconSearch, IconSparkles, IconTrash, IconX } from "../icons";
import { EditModal, ImagesModal } from "./Customize";
import { TrailerPlayer } from "./TrailerPlayer";
import { Ratings } from "./Ratings";
import { genreName, t } from "../i18n";

/** Fiche façon Netflix : grande image, titre, infos et actions par-dessus, puis le détail. */
export function Detail({
  item, busy, requireSubs, toRename, onClose, onFix, onConfirm, onGenerate, onRename, onMove, onAudio, onDelete, notify,
}: {
  notify: (m: string, ok?: boolean) => void;
  item: MediaItem;
  /** une tâche tourne déjà : les actions immédiates (valider, langue audio) attendent */
  busy?: boolean;
  requireSubs: boolean;
  toRename: boolean;
  onAudio: (lang: string | null) => void;
  onClose: () => void;
  onFix: () => void;
  onConfirm: () => void;
  onGenerate: () => void;
  onRename: () => void;
  /** films seulement : déplacer où l'on veut */
  onMove?: () => void;
  onDelete: () => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  useFocusTrap(box);
  useEffect(() => {
    const k = (e: KeyboardEvent) => e.key === "Escape" && isTopLayer(box.current) && onClose();
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [onClose]);
  const seasons = useMemo(() => {
    const m = new Map<number, MediaItem["episodes"]>();
    for (const e of item.episodes) m.set(e.season, [...(m.get(e.season) ?? []), e]);
    return [...m.entries()].sort((a, b) => a[0] - b[0]).map(([n, eps]) => [n, [...eps].sort((a, b) => a.episode - b.episode)] as const);
  }, [item.episodes]);
  const [season, setSeason] = useState<number | null>(null);
  const [editing, setEditing] = useState<"info" | "images" | null>(null);
  // bande-annonce : fichier à côté du film, ou vidéo officielle sur YouTube
  const [trailer, setTrailer] = useState<{ local: string | null; youtube: string | null } | null>(null);
  const [dlTrailer, setDlTrailer] = useState(false);
  const [playing, setPlaying] = useState(false); // lecteur de bande-annonce ouvert dans l'appli
  useEffect(() => {
    let live = true;
    setTrailer(null);
    if (item.tmdbId) api.trailerInfo(item.id).then((x) => { if (live) setTrailer(x); }).catch(() => { if (live) setTrailer({ local: null, youtube: null }); });
    return () => { live = false; };
  }, [item.id, item.tmdbId]);
  const watchTrailer = () => { if (trailer?.local || trailer?.youtube) setPlaying(true); };
  const getTrailer = async () => {
    if (dlTrailer) return;
    setDlTrailer(true);
    try {
      const p = await api.downloadTrailer(item.id);
      setTrailer((x) => ({ local: p, youtube: x?.youtube ?? null }));
      notify(t("Bande-annonce téléchargée"));
    } catch (e) { notify(String(e), false); }
    setDlTrailer(false);
  };
  const shown = seasons.find(([n]) => n === season) ?? seasons.find(([n]) => n > 0) ?? seasons[0];
  const missing = missingParts(item, requireSubs);
  const backdrop = img(item.backdropPath, "w1280");
  const tv = item.kind === "tv";
  const m = item.media;
  const audio = m?.audio.length
    ? m.audio.map((a) => `${LANG_NAMES[a.lang] ?? (a.lang || t("langue inconnue"))} ${a.channels === 6 ? "5.1" : a.channels === 8 ? "7.1" : a.channels === 2 ? t("stéréo") : ""}`.trim()).join(", ")
    : null;

  return (
    <div className="nf-wrap" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div ref={box} className="nf" role="dialog" aria-modal="true">
        <div className="nf-hero">
          {backdrop ? <img className="nf-bg" src={backdrop} alt="" draggable={false} /> : img(item.posterPath, "w780") && <img className="nf-bg blur" src={img(item.posterPath, "w780")!} alt="" />}
          <button className="nf-close" onClick={onClose} title={t("Fermer")}><IconX /></button>
          <div className="nf-hc">
            <h1>{displayTitle(item)}</h1>
            <div className="nf-meta">
              <Ratings item={item} />
              {displayYear(item) && <span>{displayYear(item)}</span>}
              {item.runtime ? <span>{Math.floor(item.runtime / 60)} h {String(item.runtime % 60).padStart(2, "0")}</span> : null}
              {tv && <span>{seasons.filter(([n]) => n > 0).length > 1 ? t("{n} saisons", { n: seasons.filter(([n]) => n > 0).length }) : t("{n} saison", { n: seasons.filter(([n]) => n > 0).length })}</span>}
              {m?.resolution && <span className={"nf-q" + (m.resolution === "4K" ? " k" : "")}>{m.resolution}{!tv && sourceOf(item.path) ? ` ${sourceOf(item.path)}` : ""}</span>}
              {m?.hdr && <span className="nf-q">{m.hdr === "Dolby Vision" ? "Dolby Vision" : "HDR"}</span>}
            </div>
            <div className="nf-actions">
              {item.tmdbId && missing.length > 0 && <button className="btn primary lg" onClick={onGenerate}><IconSparkles />{t("Compléter")}</button>}
              {item.tmdbId && toRename && <button className={"btn lg " + (missing.length ? "glass" : "primary")} onClick={onRename}><IconRename />{t("Renommer")}</button>}
              {item.tmdbId && item.confidence < 0.6 && <button className="btn glass lg" onClick={onConfirm} disabled={busy}><IconCheck />{t("C'est bon")}</button>}
              {(trailer?.local || trailer?.youtube) && (
                <button className="btn glass lg" onClick={watchTrailer} title={trailer.local ? t("Lire le fichier bande-annonce") : t("Voir la bande-annonce officielle")}>
                  <IconPlay />{t("Bande-annonce")}
                </button>
              )}
              {trailer && !trailer.local && trailer.youtube && (
                <button className="btn glass lg icon" onClick={getTrailer} disabled={dlTrailer} title={t("Télécharger la bande-annonce")}>
                  {dlTrailer ? <span className="spin" /> : <IconDownload />}
                </button>
              )}
              <button className="btn glass lg" onClick={onFix}><IconSearch />{item.tmdbId ? t("Corriger") : t("Identifier")}</button>
              <button className="btn glass lg icon" title={t("Modifier les infos (titre, résumé, genres, note, étiquettes)")} onClick={() => setEditing("info")}><IconPencil /></button>
              {item.tmdbId && <button className="btn glass lg icon" title={t("Choisir l'affiche, le fond, le logo…")} onClick={() => setEditing("images")}><IconImage /></button>}
              {!tv && onMove && <button className="btn glass lg icon" title={t("Déplacer vers un autre dossier")} onClick={onMove}><IconFolder /></button>}
              <button className="btn glass lg icon" title={t("Ouvrir le dossier")} onClick={() => revealItemInDir(item.path).catch((e) => notify(String(e), false))}><IconExternal /></button>
              <button className="btn glass lg icon nf-del" title={tv ? t("Supprimer la série") : t("Supprimer le film")} onClick={onDelete}><IconTrash /></button>
            </div>
          </div>
        </div>

        <div className="nf-body">
          <div className="nf-main">
            {item.lastError && <div className="error-box"><IconAlert width={16} />{t(item.lastError) /* « Aucun résultat sur TMDB » est un repère enregistré, traduit ici */}</div>}
            {!item.tmdbId && <div className="error-box"><IconAlert width={16} />{t("Pas encore identifié. Titre deviné : « {title} »", { title: item.guessTitle })}{item.guessYear ? ` (${item.guessYear})` : ""}</div>}
            {item.tagline && <p className="nf-tag">{item.tagline}</p>}
            {item.overview && <p className="nf-ov">{item.overview}</p>}
            {item.tmdbId && (missing.length > 0 ? (
              <div className="nf-todo">
                <b>{t("Il reste à faire")}</b>
                <ul>{missingDetails(item, requireSubs).map((x) => <li key={x.label}>{x.label}{x.detail && <em> · {x.detail}</em>}</li>)}</ul>
              </div>
            ) : (
              <div className="nf-ok"><IconCheck width={15} />{requireSubs ? t("Fiches, images et sous-titres : tout est prêt") : t("Fiches, images : tout est prêt")}{toRename ? t(" (il reste à renommer)") : ""}</div>
            ))}
            {m && !m.audio.some((x) => x.lang) && (
              <div className="nf-audio">
                <span>{item.audioOverride ? t("Audio indiqué : {lang}", { lang: item.audioOverride === "fr" ? t("français") : item.audioOverride }) : t("La langue audio de ce fichier n'est pas indiquée.")}</span>
                {item.audioOverride ? <button className="btn ghost sm" onClick={() => onAudio(null)} disabled={busy}>{t("Retirer")}</button> : <button className="btn sm" onClick={() => onAudio("fr")} disabled={busy}>{t("Audio en français")}</button>}
              </div>
            )}
          </div>
          <dl className="nf-side">
            {item.genres.length > 0 && <><dt>{t("Genres")}</dt><dd>{item.genres.map(genreName).join(", ")}</dd></>}
            {(item.edits?.tags?.length ?? 0) > 0 && <><dt>{t("Étiquettes")}</dt><dd>{item.edits!.tags!.join(", ")}</dd></>}
            {item.edits && <><dt>{t("Infos")}</dt><dd>{t("modifiées à la main")}</dd></>}
            {audio && <><dt>{t("Audio")}</dt><dd>{audio}</dd></>}
            {m && m.subs.length > 0 && <><dt>{t("Sous-titres intégrés")}</dt><dd>{m.subs.map((s) => LANG_NAMES[s.lang] ?? (s.lang || "?")).join(", ")}</dd></>}
            <dt>{t("Taille")}</dt><dd>{formatSize(item.size)}</dd>
            {unavailableLabels(item).length > 0 && <><dt>{t("Introuvable en ligne")}</dt><dd>{unavailableLabels(item).join(", ")}</dd></>}
            <dt>{t("Emplacement")}</dt><dd className="nf-path">{item.path}</dd>
          </dl>
        </div>

        {tv && shown && (
          <div className="nf-eps">
            <div className="nf-eps-head">
              <h2>{t("Épisodes")}</h2>
              <select className="input" value={shown[0]} onChange={(e) => setSeason(Number(e.target.value))}>
                {seasons.map(([n, eps]) => <option key={n} value={n}>{n === 0 ? t("Épisodes spéciaux") : t("Saison {n}", { n })} ({t("{n} ép.", { n: eps.length })})</option>)}
              </select>
            </div>
            {shown[1].map((e) => (
              <div className="nf-ep" key={e.path}>
                <span className="nf-epn">{e.episode}</span>
                <div className="nf-still">{e.stillPath ? <img src={img(e.stillPath, "w300")!} alt="" loading="lazy" /> : <LocalThumb path={e.path} hasThumb={e.status.thumb} label={`S${String(e.season).padStart(2, "0")}E${String(e.episode).padStart(2, "0")}`} />}</div>
                <div className="nf-ept">
                  <b>{e.title ?? t("Épisode {n}", { n: e.episode })}</b>
                  {e.overview && <p>{e.overview}</p>}
                  {!e.status.nfo && <em>{t("Fiche à compléter")}</em>}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
      {playing && trailer && (
        <TrailerPlayer id={item.id} title={displayTitle(item)} local={trailer.local} youtube={trailer.youtube} notify={notify} onClose={() => setPlaying(false)} />
      )}
      {editing === "info" && <EditModal item={item} notify={notify} onClose={() => setEditing(null)} />}
      {editing === "images" && <ImagesModal item={item} notify={notify} onClose={() => setEditing(null)} />}
    </div>
  );
}

/** Image de l'épisode prise sur le NAS (`…-thumb.jpg`) quand l'image TMDB n'est pas connue. */
function LocalThumb({ path, hasThumb, label }: { path: string; hasThumb: boolean; label: string }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setSrc(null);
    if (hasThumb) api.episodeThumb(path).then((s) => { if (live) setSrc(s); }).catch(() => {});
    return () => { live = false; };
  }, [path, hasThumb]);
  return src ? <img src={src} alt="" decoding="async" /> : <span>{label}</span>;
}
