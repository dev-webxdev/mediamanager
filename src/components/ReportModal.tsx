import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { IconAlert, IconCheck } from "../icons";
import { t } from "../i18n";
import { reportProblem } from "../report";
import { Modal } from "./Modals";

/**
 * « Signaler un problème » : la fenêtre s'ouvre tout de suite dans l'appli, sans compte GitHub.
 * Rien ne part avant le clic sur Envoyer, et ce qui part est exactement ce qui est affiché :
 * le message tapé, l'e-mail s'il est rempli, la version, Windows et (si la case est cochée)
 * la fin du journal déjà anonymisée (sans chemins, adresses ni clés).
 */
export function ReportModal({ onClose }: { onClose: () => void }) {
  const [kind, setKind] = useState<"bug" | "idee">("bug");
  const [title, setTitle] = useState("");
  const [text, setText] = useState("");
  const [email, setEmail] = useState("");
  const [withLog, setWithLog] = useState(true);
  const [info, setInfo] = useState<{ version: string; os: string; log: string } | null>(null);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // l'envoi a échoué (pas une simple faute de saisie) : on propose GitHub en secours
  const [failed, setFailed] = useState(false);
  const [done, setDone] = useState(false);
  const opened = useRef(Date.now());

  useEffect(() => {
    api.reportInfo().then(setInfo).catch(() => setInfo({ version: "", os: "", log: "" }));
  }, []);

  const send = async () => {
    if (!title.trim() && !text.trim()) return setError(t("Écris au moins une phrase avant d'envoyer."));
    if (email.trim() && !/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email.trim())) return setError(t("Cette adresse e-mail ne semble pas valide."));
    setError(null);
    setFailed(false);
    setSending(true);
    try {
      await api.sendReport({
        kind, title, message: text, email,
        log: kind === "bug" && withLog && info?.log ? info.log : null,
        elapsed: (Date.now() - opened.current) / 1000,
      });
      setDone(true);
    } catch (e) {
      setError(String(e));
      setFailed(true);
    } finally {
      setSending(false);
    }
  };

  if (done) {
    return (
      <Modal title={t("Signaler un problème")} onClose={onClose}
        foot={<button className="btn primary" onClick={onClose}>{t("Fermer")}</button>}>
        <div className="rp-done">
          <i><IconCheck width={26} height={26} strokeWidth={3} /></i>
          <b>{t("Message envoyé, merci !")}</b>
          <span>{email.trim() ? t("Je le lis très vite et je te réponds à {email}.", { email: email.trim() }) : t("Je l'ai bien reçu et je le lis très vite.")}</span>
        </div>
      </Modal>
    );
  }

  return (
    <Modal title={t("Signaler un problème")} onClose={onClose}
      foot={<>
        <span style={{ color: "var(--faint)", fontSize: 12.5, marginRight: "auto" }}>{t("Rien ne part avant que tu cliques sur Envoyer.")}</span>
        <button className="btn" onClick={onClose}>{t("Annuler")}</button>
        <button className="btn primary" onClick={send} disabled={sending}>{sending ? <><span className="spin" />{t("Envoi…")}</> : t("Envoyer")}</button>
      </>}>
      <div className="rp">
        <div className="seg rp-kind">
          <button className={kind === "bug" ? "on" : ""} onClick={() => setKind("bug")}>{t("Un bug")}</button>
          <button className={kind === "idee" ? "on" : ""} onClick={() => setKind("idee")}>{t("Une idée")}</button>
        </div>
        <div className="field">
          <label htmlFor="rp-title">{t("En une phrase")}</label>
          <input id="rp-title" className="input" maxLength={90} autoFocus value={title} onChange={(e) => setTitle(e.target.value)}
            placeholder={kind === "bug" ? t("Ex : la bande-annonce ne se lance pas") : t("Ex : pouvoir trier par note")} />
        </div>
        <div className="field">
          <label htmlFor="rp-text">{t("Les détails")}</label>
          <textarea id="rp-text" className="input" rows={5} value={text} onChange={(e) => setText(e.target.value)}
            placeholder={kind === "bug" ? t("Ce qui s'est passé, et ce que tu faisais juste avant…") : t("Ton idée, et à quoi elle te servirait…")} />
        </div>
        <div className="field">
          <label htmlFor="rp-mail">{t("Ton e-mail (facultatif)")}</label>
          <input id="rp-mail" className="input" type="email" maxLength={120} value={email} onChange={(e) => setEmail(e.target.value)} placeholder={t("seulement pour te répondre")} />
        </div>
        {kind === "bug" && (
          <div className="rp-log">
            <label className="toggle" style={{ padding: 0 }}>
              <input type="checkbox" checked={withLog} onChange={(e) => setWithLog(e.target.checked)} /><span className="sw" />
              <span className="t">{t("Joindre la fin du journal technique")}</span>
            </label>
            <span className="hint">{t("Sans tes chemins, noms de films, adresses ni clés. Tu peux vérifier ci-dessous.")}</span>
            {withLog && (
              <details>
                <summary>{t("Voir ce qui sera envoyé")}</summary>
                <pre>{info ? [`MediaManager ${info.version}`, info.os, "", info.log || t("(journal vide)")].join("\n") : t("Chargement…")}</pre>
              </details>
            )}
          </div>
        )}
        {error && (
          <div className="error-box">
            <IconAlert width={16} />
            <span>{error}{failed && <> <button className="linkbtn" onClick={() => reportProblem({ title, message: text, kind }).catch((e) => console.warn(e))}>{t("Envoyer par GitHub à la place")}</button></>}</span>
          </div>
        )}
      </div>
    </Modal>
  );
}
