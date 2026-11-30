import { useState } from "react";
import { CHANGELOG } from "../changelog";
import { IconScan, IconSparkles } from "../icons";
import { locale, t, uiLang } from "../i18n";

/** Nouveautés : ce qui change à chaque version (la version installée est mise en avant). */
export function WhatsNewPage({ current, phase, newVersion, onCheck }: {
  current: string | null;
  /** mise à jour en cours : téléchargement, prête à installer… */
  phase: string | null;
  newVersion: string | null;
  onCheck: () => Promise<boolean>;
}) {
  const [checking, setChecking] = useState(false);
  const [result, setResult] = useState<string | null>(null);
  const check = async () => {
    setChecking(true);
    setResult(null);
    const found = await onCheck().catch(() => false);
    setResult(found ? t("Nouvelle version trouvée : elle se télécharge, l'appli te proposera de redémarrer.") : t("Tu as déjà la dernière version ({v}).", { v: current ?? "" }));
    setChecking(false);
  };
  const busy = phase === "downloading" || phase === "ready";
  const fmt = (d: string) => new Date(d + "T12:00:00").toLocaleDateString(locale(), { day: "numeric", month: "long", year: "numeric" });
  return (
    <div className="news-page">
      <div className="upd-check">
        <p className="hist-note">{t("Ce qui change à chaque mise à jour. La mise à jour s'installe toute seule ; cette page s'ouvre ensuite pour te montrer les nouveautés.")}</p>
        <button className="btn" onClick={check} disabled={checking || busy}>
          {checking ? <span className="spin" /> : <IconScan width={16} />}{t("Rechercher une mise à jour")}
        </button>
      </div>
      {busy && <div className="note ok">{phase === "ready" ? t("Version {v} prête : redémarre l'appli pour l'installer.", { v: newVersion ?? "" }) : t("Version {v} en cours de téléchargement…", { v: newVersion ?? "" })}</div>}
      {!busy && result && <div className="note ok">{result}</div>}
      {CHANGELOG.map((r) => (
        <section key={r.version} className={"rel" + (r.version === current ? " now" : "")}>
          <header>
            <h3>{t("Version {v}", { v: r.label ? (uiLang() === "en" ? r.label.en : r.label.fr) : r.version })}</h3>
            {r.version === current && <span className="badge ok"><IconSparkles width={13} />{t("Installée")}</span>}
            <span className="spacer" />
            <em>{fmt(r.date)}</em>
          </header>
          <ul>{r.items.map((c, i) => <li key={i}>{uiLang() === "en" ? c.en : c.fr}</li>)}</ul>
        </section>
      ))}
    </div>
  );
}
