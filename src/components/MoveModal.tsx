import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { MoveTarget, api } from "../api";
import { IconAlert, IconFolder, IconSparkles } from "../icons";
import { t } from "../i18n";
import { Modal } from "./Modals";

/**
 * « Déplacer vers… » : choix de la destination d'un film parmi des propositions logiques
 * (saga, genre, bibliothèque des enfants…) ou n'importe quel dossier d'une bibliothèque.
 * L'aperçu du déplacement s'ouvre ensuite (fenêtre de renommage), annulable depuis l'Historique.
 */
export function MoveModal({ id, title, libraryRoot, onClose, onPick }: {
  id: string;
  title: string;
  libraryRoot: string | null;
  onClose: () => void;
  onPick: (dir: string) => void;
}) {
  const [targets, setTargets] = useState<MoveTarget[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.moveTargets(id).then(setTargets).catch((e) => setError(String(e)));
  }, [id]);
  const browse = async () => {
    const d = await open({ directory: true, defaultPath: libraryRoot ?? undefined, title: t("Où ranger « {title} » ?", { title }) }).catch(() => null);
    if (typeof d === "string") onPick(d);
  };
  const best = targets?.filter((x) => x.best) ?? [];
  const others = targets?.filter((x) => !x.best) ?? [];
  const row = (x: MoveTarget) => (
    <button key={x.dir} className={"mv-row" + (x.best ? " best" : "")} onClick={() => onPick(x.dir)}>
      <i>{x.best ? <IconSparkles width={16} /> : <IconFolder width={16} />}</i>
      <span className="mv-txt"><b>{x.label}</b><small>{x.why}</small></span>
      {x.best && <span className="badge ok">{t("Conseillé")}</span>}
    </button>
  );
  return (
    <Modal title={t("Déplacer « {title} »", { title })} onClose={onClose}
      foot={<>
        <span style={{ color: "var(--faint)", fontSize: 12.5, marginRight: "auto" }}>{t("Aperçu avant de déplacer. Annulable ensuite.")}</span>
        <button className="btn" onClick={browse}><IconFolder />{t("Autre dossier…")}</button>
      </>}>
      {error && <div className="error-box"><IconAlert width={16} />{error}</div>}
      {!targets && !error && <div className="inline"><span className="spin" />{t("Recherche des bons endroits…")}</div>}
      {targets?.length === 0 && <p style={{ color: "var(--muted)" }}>{t("Pas de proposition pour ce film : choisis un dossier avec « Autre dossier… ».")}</p>}
      {targets && targets.length > 0 && best.length === 0 && (
        <div className="note info" style={{ marginBottom: 12 }}>{t("Il est déjà au meilleur endroit (dossier de son genre principal). Tu peux quand même le mettre ailleurs :")}</div>
      )}
      <div className="mv-list">
        {best.map(row)}
        {others.length > 0 && best.length > 0 && <div className="mv-sep">{t("Autres endroits possibles")}</div>}
        {others.map(row)}
      </div>
    </Modal>
  );
}
