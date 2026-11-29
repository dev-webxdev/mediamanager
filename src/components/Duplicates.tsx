import { useEffect, useMemo, useState } from "react";
import { DupGroup, api, formatSize, img } from "../api";
import { IconAlert, IconCheck, IconScan, IconTrash } from "../icons";
import { Modal } from "./Modals";
import { t } from "../i18n";

/** Coche / décoche une copie à supprimer ; il reste toujours au moins une copie gardée. */
function toggleDel(del: Set<string>, g: DupGroup, path: string) {
  const n = new Set(del);
  if (n.has(path)) n.delete(path);
  else if (g.files.filter((f) => f.path !== path).some((f) => !n.has(f.path))) n.add(path);
  return n;
}

/** Un film (ou épisode) en plusieurs copies : une ligne par copie, cochée = supprimée. */
function DupRow({ g, del, onToggle }: { g: DupGroup; del: Set<string>; onToggle: (path: string) => void }) {
  return (
    <div className="dup">
      <div className="dup-pic">{g.posterPath && <img src={img(g.posterPath, "w154")!} alt="" />}</div>
      <div className="dup-main">
        <h3>{g.title}{g.label && <span className="dup-ep">{g.label}</span>}{g.year && <small>{g.year}</small>}</h3>
        {g.files.map((f) => {
          const gone = del.has(f.path);
          return (
            <label key={f.path} className={"dup-file" + (gone ? " gone" : " keep")}>
              <input type="checkbox" checked={gone} onChange={() => onToggle(f.path)} />
              <span className="dup-tag">{gone ? t("Supprimer") : t("Garder")}</span>
              {f.resolution && <span className={"dup-q" + (f.resolution === "4K" ? " k" : "")}>{f.resolution}</span>}
              {f.source && <span className="dup-q">{f.source}</span>}
              {f.hdr && <span className="dup-q">HDR</span>}
              <span className="dup-size">{formatSize(f.size)}</span>
              <span className="dup-path" title={f.path}>{f.path}</span>
            </label>
          );
        })}
      </div>
    </div>
  );
}

/** Avant de ranger une saga : s'il y a des doublons parmi ses films, on choisit d'abord la copie à garder
 *  (sinon les deux copies arriveraient dans le même dossier). Sans doublon, on passe directement au rangement. */
export function SagaDupsModal({ itemIds, notify, onCancel, onContinue }: { itemIds: string[]; notify: (m: string, ok?: boolean) => void; onCancel: () => void; onContinue: (deleted: boolean) => void }) {
  const [groups, setGroups] = useState<DupGroup[] | null>(null);
  const [del, setDel] = useState<Set<string>>(new Set());
  const [working, setWorking] = useState(false);
  useEffect(() => {
    const ids = new Set(itemIds);
    api.findDuplicates().then((all) => {
      const g = all.filter((x) => x.files.some((f) => ids.has(f.itemId)));
      if (!g.length) { onContinue(false); return; }
      setGroups(g);
      setDel(new Set(g.flatMap((x) => x.files.filter((f) => !f.keep).map((f) => f.path))));
    }).catch(() => onContinue(false)); // recherche impossible : on range comme avant
  }, []); // eslint-disable-line
  if (!groups) return null;
  const sizeOf = new Map(groups.flatMap((g) => g.files.map((f) => [f.path, f.size] as const)));
  const total = [...del].reduce((a, p) => a + (sizeOf.get(p) ?? 0), 0);
  const run = async () => {
    if (working) return;
    setWorking(true);
    try {
      const r = await api.deleteDuplicates([...del]);
      if (r.errors.length) { notify(t("{n} supprimé(s), {e} erreur(s) — voir le Journal", { n: r.deleted, e: r.errors.length }), false); setWorking(false); return; }
      notify(t("{n} doublon(s) mis à la corbeille ({size}) · annulable", { n: r.deleted, size: formatSize(r.freed) }));
      onContinue(true);
    } catch (e) { notify(String(e), false); setWorking(false); }
  };
  return (
    <Modal title={t("Doublons dans cette saga")} onClose={() => !working && onCancel()} wide
      foot={<>
        <button className="btn" onClick={onCancel} disabled={working}>{t("Annuler")}</button>
        <button className="btn primary" onClick={run} disabled={working || del.size === 0}>{working ? <span className="spin" /> : <IconTrash />}{t("Supprimer les doublons ({size}) et ranger", { size: formatSize(total) })}</button>
      </>}>
      <p style={{ marginTop: 0, color: "var(--muted)" }}>{t("Certains films de la saga existent en plusieurs copies. Choisis celle à garder avant de les ranger dans le même dossier. La meilleure version est déjà proposée.")}</p>
      <div className="dups">{groups.map((g) => <DupRow key={g.key} g={g} del={del} onToggle={(p) => setDel(toggleDel(del, g, p))} />)}</div>
    </Modal>
  );
}

/** Doublons : on garde la meilleure version, on coche ce qu'on supprime. Jamais toutes les copies. */
export function DuplicatesPage({ busy, notify, onDone }: { busy: boolean; notify: (m: string, ok?: boolean) => void; onDone: () => void }) {
  const [groups, setGroups] = useState<DupGroup[] | null>(null);
  const [del, setDel] = useState<Set<string>>(new Set());
  const [confirm, setConfirm] = useState(false);
  const [working, setWorking] = useState(false);
  const [failed, setFailed] = useState(false);

  const load = () => { setFailed(false); return api.findDuplicates().then((g) => {
    setGroups(g);
    setDel(new Set(g.flatMap((x) => x.files.filter((f) => !f.keep).map((f) => f.path))));
  }).catch((e) => { notify(String(e), false); setFailed(true); }); };
  useEffect(() => { load(); }, []); // eslint-disable-line

  const sizeOf = useMemo(() => new Map((groups ?? []).flatMap((g) => g.files.map((f) => [f.path, f.size] as const))), [groups]);
  const total = [...del].reduce((a, p) => a + (sizeOf.get(p) ?? 0), 0);
  const run = async () => {
    if (working) return;
    setWorking(true);
    try {
      const r = await api.deleteDuplicates([...del]);
      notify(r.errors.length ? t("{n} supprimé(s), {e} erreur(s) — voir le Journal", { n: r.deleted, e: r.errors.length }) : t("{n} doublon(s) mis à la corbeille ({size}) · annulable", { n: r.deleted, size: formatSize(r.freed) }), r.errors.length === 0);
      setConfirm(false);
      onDone();
      await load();
    } catch (e) { notify(String(e), false); }
    setWorking(false);
  };

  // échec de la recherche : pas de roue qui tourne sans fin, on propose de recommencer (l'erreur est déjà affichée)
  if (!groups && failed) return <div className="empty"><button className="btn" onClick={load}><IconScan />{t("Revérifier")}</button></div>;
  if (!groups) return <div className="inline"><span className="spin" />{t("Recherche des doublons…")}</div>;
  if (groups.length === 0) return (
    <div className="empty"><h3>{t("Aucun doublon")}</h3><p>{t("Chaque film et chaque épisode n'existe qu'en un seul exemplaire.")}</p>
      <button className="btn" onClick={load}><IconScan />{t("Revérifier")}</button></div>
  );

  return (
    <div className="dups">
      <div className="dups-bar">
        <div><b>{groups.length > 1 ? t("{n} doublons", { n: groups.length }) : t("{n} doublon", { n: groups.length })}</b><span>{t("La meilleure version est gardée : définition, puis source (du WEBRip au Remux), puis HDR et taille. Tu peux changer les cases.")}</span></div>
        <button className="btn primary" disabled={busy || del.size === 0} onClick={() => setConfirm(true)}><IconTrash />{t("Supprimer la sélection ({size})", { size: formatSize(total) })}</button>
      </div>
      {groups.map((g) => <DupRow key={g.key} g={g} del={del} onToggle={(p) => setDel(toggleDel(del, g, p))} />)}
      {confirm && (
        <Modal title={t("Supprimer les doublons")} onClose={() => !working && setConfirm(false)}
          foot={<>
            <button className="btn" onClick={() => setConfirm(false)} disabled={working}>{t("Annuler")}</button>
            <button className="btn danger" onClick={run} disabled={working}>{working ? <span className="spin" /> : <IconTrash />}{t("Supprimer {n} fichier(s)", { n: del.size })}</button>
          </>}>
          <p style={{ marginTop: 0 }}><IconAlert width={15} style={{ verticalAlign: -2, color: "var(--warn)" }} /> {t("{n} vidéo(s) et leurs fiches, images et sous-titres iront dans la corbeille de l'appli ({size}).", { n: del.size, size: formatSize(total) })}</p>
          <p style={{ color: "var(--muted)", marginBottom: 0 }}><IconCheck width={14} style={{ verticalAlign: -2 }} /> {t("Une copie de chaque film ou épisode est toujours gardée. Les doublons vont dans la corbeille de l'appli : tu peux annuler pendant 7 jours, la place est libérée quand elle est vidée.")}</p>
        </Modal>
      )}
    </div>
  );
}
