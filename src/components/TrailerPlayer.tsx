import { useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api } from "../api";
import { IconX } from "../icons";
import { t } from "../i18n";
import { isTopLayer, useFocusTrap } from "../focusTrap";

/** Clé YouTube d'une adresse « …watch?v=XXXX ». */
const youtubeKey = (url: string | null) => (url ? new URL(url).searchParams.get("v") : null);

/**
 * Lecteur de bande-annonce dans l'appli, en grand par-dessus la fiche.
 * Fichier téléchargé : lu directement (même sans Internet). Sinon : lecteur YouTube intégré.
 */
export function TrailerPlayer({ id, title, local, youtube, onClose, notify }: {
  id: string; title: string; local: string | null; youtube: string | null; onClose: () => void; notify: (m: string, ok?: boolean) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  useFocusTrap(box);
  // la vidéo d'abord : pas de contour sur la croix à l'ouverture (Tab y mène toujours)
  useEffect(() => { box.current?.focus({ preventScroll: true }); }, []);
  // fichier local : l'appli n'a le droit de le lire qu'après autorisation (ce fichier-là seulement)
  const [src, setSrc] = useState<string | null>(null);
  const [useYoutube, setUseYoutube] = useState(!local);
  useEffect(() => {
    if (!local) return;
    let live = true;
    api.allowTrailer(id)
      .then((p) => { if (!live) return; if (p) setSrc(convertFileSrc(p)); else setUseYoutube(true); })
      .catch(() => { if (live) setUseYoutube(true); });
    return () => { live = false; };
  }, [id, local]);
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === "Escape" && isTopLayer(box.current)) { e.preventDefault(); onClose(); } };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [onClose]);
  const key = youtubeKey(youtube);
  // fichier illisible ici (format inhabituel) : la version YouTube, sinon le lecteur de Windows
  const onVideoError = () => {
    if (key) setUseYoutube(true);
    else if (local) { api.playFile(local).catch((e) => notify(String(e), false)); onClose(); }
  };

  return (
    <div className="tp-wrap" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div ref={box} className="tp" tabIndex={-1} role="dialog" aria-modal="true" aria-label={t("Bande-annonce")}>
        <div className="tp-top">
          <h2>{title}</h2>
          <span className="tp-src"><i />{useYoutube ? t("Bande-annonce officielle · YouTube") : t("Bande-annonce · fichier téléchargé")}</span>
          <span className="tp-sp" />
          <button className="tp-x" onClick={onClose} title={t("Fermer")} aria-label={t("Fermer")}><IconX /></button>
        </div>
        <div className="tp-vid">
          {useYoutube ? (
            key ? (
              <iframe
                src={`https://www.youtube-nocookie.com/embed/${encodeURIComponent(key)}?autoplay=1&rel=0&modestbranding=1&playsinline=1`}
                title={title}
                allow="autoplay; encrypted-media; fullscreen; picture-in-picture"
                referrerPolicy="strict-origin-when-cross-origin"
                allowFullScreen
              />
            ) : (
              <div className="tp-none">{t("Aucune bande-annonce trouvée pour ce titre.")}</div>
            )
          ) : src ? (
            <video src={src} controls autoPlay playsInline onError={onVideoError} />
          ) : (
            <div className="tp-none"><span className="spin" /></div>
          )}
        </div>
        <div className="tp-under">
          {useYoutube
            ? t("Lecture en ligne. Télécharge la bande-annonce (bouton à côté) pour la regarder même sans Internet.")
            : t("Fichier téléchargé : se lit même sans Internet.")}
          <span className="tp-sp" />
          {useYoutube && youtube && <button className="tp-link" onClick={() => openUrl(youtube).catch((e) => notify(String(e), false))}>{t("Ouvrir sur YouTube")}</button>}
          {t("Échap pour fermer")}
        </div>
      </div>
    </div>
  );
}
