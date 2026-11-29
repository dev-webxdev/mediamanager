import { useState } from "react";
import { MediaItem, api, displayTitle, formatSize } from "../api";
import { IconTrash } from "../icons";
import { Modal } from "./Modals";
import { t } from "../i18n";

/** Supprimer des films ou séries : corbeille (annulable) ou suppression définitive (place libérée tout de suite). */
export function DeleteModal({ list, onClose, onDone, notify }: {
  list: MediaItem[];
  onClose: () => void;
  /** fin de la suppression ; `undoLabel` est fourni quand elle peut être annulée */
  onDone: (undoLabel: string | null) => void;
  notify: (m: string, ok?: boolean) => void;
}) {
  const [deleting, setDeleting] = useState(false);
  const total = list.reduce((a, i) => a + i.size, 0);
  const close = () => { if (!deleting) onClose(); };
  const go = async (permanent: boolean) => {
    setDeleting(true);
    try {
      const r = await api.deleteItems(list.map((i) => i.id), permanent);
      if (r.errors.length) notify(t("{n} supprimé(s), {e} erreur(s) — voir le Journal", { n: r.deleted, e: r.errors.length }), false);
      else if (permanent) notify(t("{n} supprimé(s) · {size} libérés", { n: r.deleted, size: formatSize(r.freed) }));
      onDone(!permanent && r.deleted ? (r.deleted === 1 ? t("« {title} » mis à la corbeille", { title: displayTitle(list[0]) }) : t("{n} éléments mis à la corbeille", { n: r.deleted })) : null);
    } catch (e) {
      notify(String(e), false);
      setDeleting(false);
    }
  };
  return (
    <Modal title={list.length === 1 ? t("Supprimer « {title} » ?", { title: displayTitle(list[0]) }) : t("Supprimer {n} éléments ?", { n: list.length })} onClose={close}
      foot={<>
        <button className="btn ghost" onClick={() => go(true)} disabled={deleting} title={t("Efface tout de suite et libère la place (impossible à annuler)")}>{t("Supprimer définitivement")}</button>
        <span className="spacer" />
        <button className="btn" onClick={close} disabled={deleting}>{t("Annuler")}</button>
        <button className="btn danger-fill" onClick={() => go(false)} disabled={deleting}>{deleting ? <span className="spin" /> : <IconTrash />}{t("Mettre à la corbeille")}</button>
      </>}>
      <p style={{ marginTop: 0 }}>
        {list.some((i) => i.kind === "tv") ? t("Les séries sont supprimées avec tout leur dossier (épisodes, saisons, fiches, images, sous-titres).") : t("Le film est supprimé avec sa fiche NFO, ses images et ses sous-titres.")}
        {" "}<b>{formatSize(total)}</b>.
      </p>
      {list.length > 1 && <ul className="del-list">{list.slice(0, 8).map((i) => <li key={i.id}>{displayTitle(i)} <em>{formatSize(i.size)}</em></li>)}{list.length > 8 && <li>{t("… et {n} autre(s)", { n: list.length - 8 })}</li>}</ul>}
      <p style={{ color: "var(--muted)", marginBottom: 0, fontSize: 13 }}><b>{t("Mettre à la corbeille")}</b>{t(" : tu peux annuler (bouton « Annuler » ou Réglages → Historique), et la place est libérée quand la corbeille est vidée (toute seule après 7 jours, ou depuis l'Accueil).")} <b>{t("Supprimer définitivement")}</b>{t(" : la place est libérée tout de suite, sans retour possible.")}</p>
    </Modal>
  );
}
