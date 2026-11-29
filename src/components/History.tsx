import { useEffect, useState } from "react";
import { HistoryEntry, api } from "../api";
import { IconRename, IconTrash, IconUndo } from "../icons";
import { locale, t, uiLang } from "../i18n";

const when = (secs: number) => {
  const d = new Date(secs * 1000);
  const today = new Date();
  const sameDay = d.toDateString() === today.toDateString();
  const hm = d.toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
  return sameDay ? t("Aujourd'hui à {time}", { time: hm }) : t("{date} à {time}", { date: d.toLocaleDateString(locale(), { day: "numeric", month: "long" }), time: hm });
};

/** Historique : chaque renommage, rangement ou mise à la corbeille, annulable un par un. */
export function HistoryPage({ busy, notify, onUndone }: { busy: boolean; notify: (m: string, ok?: boolean) => void; onUndone: () => void }) {
  const [list, setList] = useState<HistoryEntry[] | null>(null);
  const [working, setWorking] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const load = () => { setFailed(false); api.historyList().then(setList).catch((e) => { notify(String(e), false); setFailed(true); }); };
  useEffect(() => { load(); }, []); // eslint-disable-line

  const undo = async (e: HistoryEntry) => {
    if (working) return;
    setWorking(e.id);
    try {
      const r = await api.undoEntry(e.id);
      notify(r.errors.length ? t("Annulé en partie : {n} fichier(s) n'ont pas pu revenir (voir le Journal)", { n: r.errors.length }) : t("Annulé : {label}", { label: e.label }), r.errors.length === 0);
      onUndone();
    } catch (err) { notify(String(err), false); }
    setWorking(null);
    load();
  };

  const clear = async () => {
    if (!window.confirm(t("Effacer tout l'historique ?\n\nLes fichiers ne bougent pas. Les actions effacées ne pourront plus être annulées (ce qui est dans la corbeille y reste jusqu'à son vidage)."))) return;
    try { await api.historyClear(); setList([]); notify(t("Historique effacé")); onUndone(); } catch (err) { notify(String(err), false); }
  };

  // échec du chargement : pas de roue qui tourne sans fin (l'erreur est déjà affichée)
  if (!list && failed) return <div className="empty"><button className="btn" onClick={load}><IconUndo width={15} />{t("Actualiser")}</button></div>;
  if (!list) return <div className="inline"><span className="spin" />{t("Chargement de l'historique…")}</div>;
  if (!list.length) return (
    <div className="empty"><h3>{t("Aucune action pour l'instant")}</h3><p>{t("Les renommages, rangements et mises à la corbeille apparaîtront ici, et chacun pourra être annulé.")}</p></div>
  );
  return (
    <div className="hist">
      <div className="hist-head">
        <p className="hist-note">{t("Chaque action peut être annulée, même ancienne. Si des fichiers ont changé depuis, ceux qui ne peuvent pas revenir sont signalés et rien n'est écrasé.")}</p>
        <button className="btn sm" onClick={clear} disabled={busy || working !== null}><IconTrash width={15} />{t("Effacer l'historique")}</button>
      </div>
      {list.map((e) => (
        <div key={e.id} className={"hist-row" + (e.undone || e.expired ? " off" : "")}>
          <span className={"hist-ico " + e.kind}>{e.kind === "delete" ? <IconTrash width={16} /> : <IconRename width={16} />}</span>
          <div className="hist-main">
            <b>{e.label}</b>
            <span>{when(e.at)} · {e.kind === "delete" ? t("{n} élément(s)", { n: e.count }) : t("{n} fichier(s) déplacé(s) ou renommé(s)", { n: e.count })}</span>
          </div>
          {e.undone ? <em>{t("Annulé")}</em> : e.expired ? <em>{t("Corbeille vidée")}</em> : (
            <button className="btn sm" disabled={busy || working !== null} onClick={() => undo(e)}>
              {working === e.id ? <span className="spin" /> : <IconUndo width={15} />}{uiLang() === "en" ? "Undo" : "Annuler" /* « Annuler » = Cancel ailleurs */}
            </button>
          )}
        </div>
      ))}
    </div>
  );
}
