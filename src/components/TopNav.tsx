import { useEffect, useRef, useState } from "react";
import { IconChevron, IconFolder, IconList, IconScan, IconSearch, IconSettings, IconSparkles, IconX } from "../icons";
import { t } from "../i18n";
import { Logo } from "./Logo";

type Section = "home" | "movie" | "tv" | "ideas" | "settings" | "news";
type Page = "settings" | "libraries" | "history" | "news";

/** Menu du haut façon plateforme de streaming : logo, sections, recherche, nouveautés, journal, scan et menu du profil. */
export function TopNav({ active, ideasDot, newsDot, logError, scanning, canScan, solid, query, version, onGo, onPage, onSearch, onLog, onScan }: {
  active: Section | null;
  ideasDot: boolean;
  newsDot: boolean;
  logError: boolean;
  scanning: boolean;
  canScan: boolean;
  /** fond noir plein (la page a défilé ou n'a pas de grande image) */
  solid: boolean;
  query: string;
  version: string | null;
  onGo: (s: Section) => void;
  onPage: (p: Page) => void;
  onSearch: (q: string) => void;
  onLog: () => void;
  onScan: (full: boolean) => void;
}) {
  const [open, setOpen] = useState(!!query);
  const [menu, setMenu] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const prof = useRef<HTMLDivElement>(null);
  useEffect(() => { if (query) setOpen(true); }, [query]);
  useEffect(() => {
    if (!menu) return;
    const close = (e: MouseEvent) => { if (!prof.current?.contains(e.target as Node)) setMenu(false); };
    window.addEventListener("mousedown", close);
    return () => window.removeEventListener("mousedown", close);
  }, [menu]);

  const link = (s: Section, label: string, dot = false) => (
    <button className={"nl" + (active === s ? " on" : "")} onClick={() => onGo(s)}>{label}{dot && <i className="dot" />}</button>
  );
  const page = (p: Page, label: string, Icon: typeof IconSettings, tag?: string) => (
    <button onClick={() => { setMenu(false); onPage(p); }}><Icon width={17} />{label}{tag && <span className="tag">{tag}</span>}</button>
  );

  return (
    <header className={"topnav" + (solid ? " solid" : "")}>
      <button className="logo" onClick={() => onGo("home")} title="MediaManager">
        <Logo size={30} />
        <span>Media<b>Manager</b></span>
      </button>
      {link("home", t("Accueil"))}
      {link("movie", t("Films"))}
      {link("tv", t("Séries"))}
      {link("ideas", t("Entretien"), ideasDot)}

      <div className="nav-r">
        <div className={"srch" + (open ? " open" : "")}>
          <button className="srch-b" title={t("Rechercher")} onClick={() => { setOpen(true); setTimeout(() => input.current?.focus(), 50); }}><IconSearch width={20} />{!open && <span className="lbl">{t("Rechercher")}</span>}</button>
          <input ref={input} value={query} placeholder={t("Titre, année…")} onChange={(e) => onSearch(e.target.value)}
            onBlur={() => { if (!query) setOpen(false); }} onKeyDown={(e) => { if (e.key === "Escape") { onSearch(""); setOpen(false); } }} />
          {query && <button className="clr" onClick={() => { onSearch(""); input.current?.focus(); }}><IconX width={15} /></button>}
        </div>
        <button className={"nbtn" + (active === "news" ? " on" : "")} title={t("Nouveautés")} onClick={() => onGo("news")}>
          <IconSparkles /><span className="lbl">{t("Nouveautés")}</span>{newsDot && <span className="bdg">1</span>}
        </button>
        <button className="nbtn" title={t("Journal d'activité")} onClick={onLog}>
          <IconList /><span className="lbl">{t("Journal")}</span>{logError && <span className="bdg">!</span>}
        </button>
        <button className="nbtn scan" title={t("Scanner (Maj + clic : tout relire)")} disabled={!canScan} onClick={(e) => onScan(e.shiftKey)}>
          {scanning ? <span className="spin" /> : <IconScan />}<span className="lbl">{scanning ? t("Scan…") : t("Scanner")}</span>
        </button>
        <div ref={prof} className={"prof" + (menu ? " open" : "")}>
          <button className="prof-b" onClick={() => setMenu((m) => !m)} title={t("Réglages")}>
            <span className="ava"><IconSettings width={17} /></span><IconChevron className="car" width={14} style={{ transform: "rotate(90deg)" }} />
          </button>
          {menu && (
            <div className="pmenu">
              {page("settings", t("Réglages"), IconSettings)}
              {page("libraries", t("Dossiers"), IconFolder)}
              {page("history", t("Historique"), IconList)}
              {page("news", t("Nouveautés"), IconSparkles, version ?? undefined)}
              <hr />
              <button onClick={() => { setMenu(false); onLog(); }}><IconList width={17} />{t("Journal")}</button>
              <button onClick={() => { setMenu(false); onScan(true); }} disabled={!canScan}><IconScan width={17} />{t("Tout relire (scan complet)")}</button>
            </div>
          )}
        </div>
      </div>
    </header>
  );
}
