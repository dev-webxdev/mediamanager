import { useEffect, useState } from "react";
import { Saga, api, img } from "../api";
import { IconAlert, IconCheck, IconFolder, IconScan } from "../icons";
import { t } from "../i18n";

const STATUS: Record<Saga["status"], { label: string; cls: string; text: string }> = {
  scattered: { label: "Dispersée", cls: "err", text: "Les films sont dans plusieurs dossiers." },
  mixed: { label: "Mélangée", cls: "warn", text: "Les films sont ensemble, mais mélangés avec d'autres films ou une autre saga." },
  ok: { label: "Rangée", cls: "ok", text: "Tous les films sont dans leur propre dossier." },
};

function SagaCard({ saga, onMove }: { saga: Saga; onMove: (s: Saga, target: string) => void }) {
  const [target, setTarget] = useState(saga.suggested);
  // nouvelle analyse : la suggestion ou les dossiers proposés ont pu changer
  const paths = saga.targets.map((x) => x.path).join("|");
  useEffect(() => { setTarget(saga.suggested); }, [saga.suggested, paths]);
  // dossier choisi encore proposé ? sinon la suggestion
  const chosen = saga.targets.some((x) => x.path === target) ? target : saga.suggested;
  const st = STATUS[saga.status];
  const poster = img(saga.posterPath ?? saga.members[0]?.posterPath, "w185");
  return (
    <div className="saga">
      <div className="saga-poster">{poster && <img src={poster} alt="" loading="lazy" />}</div>
      <div className="saga-body">
        <div className="saga-head">
          <b>{saga.name}</b>
          <span className={"badge " + st.cls}>{t(st.label)}</span>
          <span style={{ color: "var(--faint)", fontSize: 12.5 }}>{t("{n} films", { n: saga.members.length })}</span>
        </div>
        <div className="saga-text">{t(st.text)}</div>
        <div className="saga-members">
          {saga.members.map((m) => (
            <div key={m.itemId} className="saga-member">
              <span className="sm-title">{m.title} <i>{m.year ?? ""}</i></span>
              <span className="sm-folder"><IconFolder width={13} height={13} />{m.folder === "." ? t("(racine)") : m.folder}</span>
            </div>
          ))}
        </div>
        {saga.status !== "ok" && (
          <div className="saga-actions">
            <select className="input" value={chosen} onChange={(e) => setTarget(e.target.value)}>
              {saga.targets.map((t) => <option key={t.path} value={t.path}>{t.label}</option>)}
            </select>
            <button className="btn primary" disabled={!saga.targets.some((x) => x.path === chosen)} onClick={() => onMove(saga, chosen)}>{t("Ranger ici")}</button>
          </div>
        )}
      </div>
    </div>
  );
}

export function SagasPage({ sagas, busy, onAnalyze, onMove }: {
  sagas: Saga[] | null;
  busy: boolean;
  onAnalyze: () => void;
  onMove: (s: Saga, target: string) => void;
}) {
  const [all, setAll] = useState(false);
  const todo = (sagas ?? []).filter((s) => s.status !== "ok");
  const list = all ? sagas ?? [] : todo;

  if (!sagas) {
    return (
      <div className="empty">
        <h3>{t("Sagas")}</h3>
        <p>{t("L'appli demande à TheMovieDB à quelle saga appartient chaque film (Gladiator, Harry Potter, Fast & Furious…), puis repère celles dont les films ne sont pas rangés ensemble et propose de les regrouper dans un même dossier.")}</p>
        <button className="btn primary" onClick={onAnalyze} disabled={busy}><IconScan />{t("Analyser mes sagas")}</button>
      </div>
    );
  }

  return (
    <div className="page" style={{ maxWidth: 1100 }}>
      <div className="inline" style={{ marginBottom: 16 }}>
        <div className="seg">
          <button className={!all ? "on" : ""} onClick={() => setAll(false)}>{t("À ranger")}<span className="n">{todo.length}</span></button>
          <button className={all ? "on" : ""} onClick={() => setAll(true)}>{t("Toutes")}<span className="n">{sagas.length}</span></button>
        </div>
        <span className="spacer" />
        <button className="btn" onClick={onAnalyze} disabled={busy}><IconScan />{t("Ré-analyser")}</button>
      </div>
      {list.length === 0 && (
        <div className="empty" style={{ margin: "40px auto" }}>
          <IconCheck width={40} height={40} color="var(--ok)" />
          <h3>{t("Toutes tes sagas sont bien rangées")}</h3>
          <p>{t("{n} saga(s) détectée(s) dans ta bibliothèque.", { n: sagas.length })}</p>
        </div>
      )}
      <div className="sagas">
        {list.map((s) => <SagaCard key={`${s.libraryId}-${s.id}`} saga={s} onMove={onMove} />)}
      </div>
      {todo.length > 0 && !all && (
        <p className="hint" style={{ color: "var(--faint)", fontSize: 12.5, marginTop: 16, display: "flex", gap: 8, alignItems: "center" }}>
          <IconAlert width={14} />{t("Les films déplacés gardent leurs sous-titres, NFO et images. Le déplacement est annulable avec le bouton « Annuler » de l'onglet Films.")}
        </p>
      )}
    </div>
  );
}

export const sagaLoader = (s: Saga, target: string) => () => api.sagaPlan(s.id, s.libraryId, target);
