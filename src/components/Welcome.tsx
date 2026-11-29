import { useRef, useState } from "react";
import { useFocusTrap } from "../focusTrap";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Kind, Library, Settings, api, builtin, hasTmdb, ORGANIZE } from "../api";
import { importSettingsFile } from "../backup";
import { IconCheck, IconChevron, IconExternal, IconFilm, IconFolder, IconScan, IconTrash, IconTv } from "../icons";
import { setUiLang, t, uiLang, uiLangChosen } from "../i18n";
import { Logo } from "./Logo";
import { EPISODE_PRESETS, KeyField, LANGS, MOVIE_PRESETS, PlayerSection, preview } from "./Pages";

/** Étapes du premier démarrage. */
const STEPS = ["lang", "tmdb", "prefs", "extras", "folders", "ready"] as const;
type Step = (typeof STEPS)[number];

/** Premier démarrage : tout se règle ici (langue, clés, langues, noms de fichiers, dossiers), puis premier scan. */
export function Welcome({ settings, libraries, onSaveSettings, setLibraries, onDone, notify }: {
  settings: Settings;
  libraries: Library[];
  onSaveSettings: (s: Settings) => Promise<void>;
  setLibraries: (l: Library[]) => void;
  onDone: () => void;
  notify: (m: string, ok?: boolean) => void;
}) {
  const wzRef = useRef<HTMLDivElement>(null);
  useFocusTrap(wzRef);
  const [step, setStep] = useState<Step>(!uiLangChosen() ? "lang" : !hasTmdb(settings) ? "tmdb" : "prefs");
  // langue de l'interface déjà à jour : au démarrage, l'appli l'enregistre en parallèle (sinon le premier réglage
  // enregistré ici remettrait l'ancienne et le cœur de l'appli écrirait ses messages dans la mauvaise langue)
  const [cfg, setCfg] = useState<Settings>(() => ({ ...settings, uiLanguage: uiLang() }));
  const [token, setToken] = useState(settings.tmdbToken);
  const [check, setCheck] = useState<[string, boolean] | null>(null);
  const [testing, setTesting] = useState(false);
  const [osMsg, setOsMsg] = useState<[string, boolean] | null>(null);
  // clé TMDB de l'appli : l'étape de la clé ne fait plus partie du parcours (ni des points, ni du « Retour »)
  const flow = STEPS.filter((x) => !(builtin.tmdb && x === "tmdb"));
  const i = flow.indexOf(step as never);
  const go = (s: Step) => setStep(s);

  // chaque réglage est enregistré tout de suite (rien n'est perdu si on ferme l'appli en cours de route)
  // dernière version des réglages : deux changements d'affilée (adresse puis jeton Plex) ne s'écrasent pas
  const cfgRef = useRef(cfg);
  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => {
    const next = { ...cfgRef.current, [k]: v };
    cfgRef.current = next;
    setCfg(next);
    onSaveSettings(next).catch((e) => notify(String(e), false));
  };

  const chooseLang = (l: "fr" | "en") => {
    if (l === uiLang()) { setUiLang(l, false); go(builtin.tmdb ? "prefs" : "tmdb"); } else setUiLang(l);
  };

  const testAndSave = async () => {
    if (testing) return; // Entrée pendant la vérification
    setTesting(true);
    setCheck(null);
    try {
      const msg = await api.testTmdb(token.trim());
      // métadonnées dans la langue de l'interface (si rien n'a encore été réglé)
      const en = uiLang() === "en" && cfg.language === "fr-FR";
      const next = { ...cfgRef.current, tmdbToken: token.trim(), ...(en ? { language: "en-US", fallbackLanguage: "", subtitleLanguages: "en" } : {}) };
      cfgRef.current = next;
      setCfg(next);
      await onSaveSettings(next);
      setCheck([msg, true]);
      setTimeout(() => go("prefs"), 700);
    } catch (e) {
      setCheck([String(e), false]);
    }
    setTesting(false);
  };

  const testOs = async () => {
    setOsMsg([t("Test en cours…"), true]);
    try { setOsMsg([await api.testOpenSubtitles(cfg.osApiKey, cfg.osUsername, cfg.osPassword), true]); } catch (e) { setOsMsg([String(e), false]); }
  };

  const add = async (kind: Kind) => {
    const dir = await open({ directory: true, multiple: true, title: kind === "movie" ? t("Dossier de films") : t("Dossier de séries") });
    if (!dir) return;
    let libs = libraries;
    for (const d of Array.isArray(dir) ? dir : [dir]) {
      try { libs = await api.addLibrary(d, kind); } catch (e) { notify(String(e), false); }
    }
    setLibraries(libs);
  };
  const remove = async (l: Library) => {
    try { setLibraries(await api.removeLibrary(l.id)); } catch (e) { notify(String(e), false); }
  };

  const nav = (back: Step | null, next: Step, label = t("Continuer"), disabled = false) => (
    <div className="wz-nav">
      {back && <button className="btn ghost" onClick={() => go(back)}>{t("Retour")}</button>}
      <span className="spacer" />
      <button className="btn primary" onClick={() => go(next)} disabled={disabled}>{label}<IconChevron width={16} /></button>
    </div>
  );

  return (
    <div className="wz" ref={wzRef} role="dialog" aria-modal="true">
      <div className={"wz-card" + (step === "prefs" || step === "extras" ? " wide" : "")}>
        <div className="wz-logo"><Logo size={64} /></div>
        <div className="wz-dots">{flow.map((s, n) => <i key={s} className={n === i ? "on" : n < i ? "done" : ""} />)}</div>

        {step === "lang" && (
          <>
            <h1>Bienvenue · Welcome</h1>
            <p>Choisis la langue de l'application · Choose the app language</p>
            <div className="wz-langs">
              <button className="wz-lang" onClick={() => chooseLang("fr")}><span className="wz-code">FR</span>Français</button>
              <button className="wz-lang" onClick={() => chooseLang("en")}><span className="wz-code">EN</span>English</button>
            </div>
          </>
        )}

        {step === "tmdb" && (
          <>
            <h1>{t("Ta clé TheMovieDB")}</h1>
            {builtin.tmdb && (
              <div className="note ok" style={{ marginBottom: 12 }}>
                {t("Rien à faire : MediaManager a déjà sa propre clé. Ta clé personnelle est facultative.")}
                <button className="btn primary sm" style={{ marginLeft: 10 }} onClick={() => go("prefs")}>{t("Continuer sans clé")}</button>
              </div>
            )}
            <p>{t("MediaManager récupère les titres, résumés, affiches et notes sur TheMovieDB. C'est gratuit : il faut juste un compte et une clé personnelle.")}</p>
            <ol className="wz-howto">
              <li>{t("Crée un compte gratuit sur themoviedb.org (ou connecte-toi).")}</li>
              <li>{t("Ouvre Paramètres → API et demande une clé (usage personnel).")}</li>
              <li>{t("Copie le « Jeton d'accès en lecture » (commence par eyJ…) et colle-le ici.")}</li>
            </ol>
            <button className="btn ghost sm" onClick={() => openUrl("https://www.themoviedb.org/settings/api")}><IconExternal width={15} />{t("Ouvrir la page des clés TMDB")}</button>
            <div className="inline wz-key">
              <input className="input" type="password" autoFocus value={token} onChange={(e) => setToken(e.target.value.trim())} placeholder="eyJhbGciOi…" onKeyDown={(e) => e.key === "Enter" && token && testAndSave()} />
              <button className="btn primary" onClick={testAndSave} disabled={!token || testing}>{testing ? <span className="spin" /> : <IconCheck />}{t("Vérifier")}</button>
            </div>
            {check && <div className={"note " + (check[1] ? "ok" : "err")}>{check[0]}</div>}
            <p className="wz-small">{t("La clé reste uniquement sur ce PC.")}</p>
            <div className="wz-nav"><button className="btn ghost" onClick={() => go("lang")}>{t("Retour")}</button></div>
          </>
        )}

        {step === "prefs" && (
          <>
            <h1>{t("Langues et noms de fichiers")}</h1>
            <p>{t("Tu pourras tout changer plus tard dans les Réglages.")}{" "}
              <button className="btn ghost sm" onClick={() => importSettingsFile().then((m) => { if (m) { notify(m); setTimeout(() => window.location.reload(), 1500); } }).catch((e) => notify(String(e), false))}>{t("J'ai une sauvegarde de mes réglages")}</button></p>
            <div className="wz-form">
              <div className="row">
                <div className="field"><label>{t("Langue des fiches (titres, résumés)")}</label>
                  <select className="input" value={cfg.language} onChange={(e) => set("language", e.target.value)}>
                    {LANGS.map(([v, l]) => <option key={v} value={v}>{t(l)}</option>)}
                  </select></div>
                <div className="field"><label>{t("Langues des sous-titres")}</label>
                  <input className="input" value={cfg.subtitleLanguages} onChange={(e) => set("subtitleLanguages", e.target.value)} placeholder="fr,en" />
                  <span className="hint">{t("Codes séparés par des virgules : fr, en, es, de…")}</span></div>
              </div>
              <div className="field"><label>{t("Comment ranger tes films ?")}</label>
                <div className="wz-presets">{ORGANIZE.map((o) => (
                  <button key={o.id} className={"wz-preset" + ((cfg.organize || "genre") === o.id ? " on" : "")}
                    onClick={() => { const next = { ...cfgRef.current, organize: o.id, movieCreateFolder: o.createFolder }; cfgRef.current = next; setCfg(next); onSaveSettings(next).catch((e) => notify(String(e), false)); }}>
                    <b>{t(o.label)}</b><span className="hint">{t(o.hint)}</span><code>{o.example}</code></button>))}</div></div>
              <div className="field"><label>{t("Nom des films")}</label>
                <div className="wz-presets">{MOVIE_PRESETS.map(([label, tpl]) => (
                  <button key={tpl} className={"wz-preset" + (cfg.movieFileTemplate === tpl ? " on" : "")} onClick={() => set("movieFileTemplate", tpl)}>
                    <b>{t(label)}</b><code>{preview(tpl)}.mkv</code></button>))}</div></div>
              <div className="field"><label>{t("Nom des épisodes")}</label>
                <div className="wz-presets">{EPISODE_PRESETS.map(([label, tpl]) => (
                  <button key={tpl} className={"wz-preset" + (cfg.episodeFileTemplate === tpl ? " on" : "")} onClick={() => set("episodeFileTemplate", tpl)}>
                    <b>{t(label)}</b><code>{preview(tpl, true)}.mkv</code></button>))}</div></div>
            </div>
            {nav(builtin.tmdb ? "lang" : "tmdb", "extras")}
          </>
        )}

        {step === "extras" && (
          <>
            <h1>{t("Options gratuites")}</h1>
            <p>{t("Facultatif : chaque clé ajoute quelque chose. Tu peux passer cette étape et les ajouter plus tard dans les Réglages.")}</p>
            <div className="wz-form">
              <div className="wz-opt">
                <b>{t("Sous-titres (OpenSubtitles)")}</b>
                <span className="hint">{t("Crée une clé API gratuite sur opensubtitles.com (Profil → API consumers) en cochant « Under dev » : 100 sous-titres par jour sans compte. L'identifiant et le mot de passe sont facultatifs.")}</span>
                <div className="field"><input className="input" type="password" value={cfg.osApiKey} onChange={(e) => set("osApiKey", e.target.value.trim())} placeholder={t("Clé API")} /></div>
                <div className="row">
                  <div className="field"><input className="input" value={cfg.osUsername} onChange={(e) => set("osUsername", e.target.value)} placeholder={t("Identifiant")} /></div>
                  <div className="field"><input className="input" type="password" value={cfg.osPassword} onChange={(e) => set("osPassword", e.target.value)} placeholder={t("Mot de passe")} /></div>
                  <button className="btn" onClick={testOs} disabled={!cfg.osApiKey}>{t("Vérifier")}</button>
                </div>
                {osMsg && <div className={"note " + (osMsg[1] ? "ok" : "err")}>{osMsg[0]}</div>}
              </div>
              <div className="wz-opt">
                <KeyField label={t("Notes IMDb, Rotten Tomatoes et Metacritic (OMDb)")} value={cfg.omdbKey ?? ""} placeholder={t("Clé OMDb")}
                  hint={t("Gratuite sur omdbapi.com (« API Key », 1 000 demandes par jour). À la prochaine génération, les notes IMDb, Rotten Tomatoes et Metacritic sont ajoutées aux fiches NFO ; IMDb devient la note principale dans Jellyfin, Kodi et Emby.")}
                  test={api.testOmdb} onSave={(v) => set("omdbKey", v)} />
              </div>
              {/* clé Fanart.tv de l'appli : rien à demander au premier démarrage (la clé perso reste dans les Réglages) */}
              {!builtin.fanart && <div className="wz-opt">
                <KeyField label={t("Plus d'images : logos, affiches sans texte (Fanart.tv)")} value={cfg.fanartKey ?? ""} placeholder={t("Clé Fanart.tv")}
                  hint={t("Gratuite sur fanart.tv (compte → API key). Ajoute des logos, affiches sans texte et fonds en plus de ceux de TMDB, dans « Images » d'une fiche.")}
                  test={api.testFanart} onSave={(v) => set("fanartKey", v)} />
              </div>}
              <div className="wz-opt wz-player">
                <PlayerSection s={cfg} set={set} />
              </div>
            </div>
            {nav("prefs", "folders", cfg.osApiKey || cfg.omdbKey || cfg.fanartKey || Object.values(cfg.playerSaved ?? {}).some((c) => c.enabled) ? t("Continuer") : t("Passer"))}
          </>
        )}

        {step === "folders" && (
          <>
            <h1>{t("Tes dossiers")}</h1>
            <p>{t("Indique où sont tes films et tes séries (disque, NAS…). Les sous-dossiers sont inclus. Rien n'est modifié sans ton accord.")}</p>
            <div className="wz-add">
              <button className="wz-tile" onClick={() => add("movie")}><IconFilm /><b>{t("Ajouter un dossier de films")}</b></button>
              <button className="wz-tile" onClick={() => add("tv")}><IconTv /><b>{t("Ajouter un dossier de séries")}</b></button>
            </div>
            {libraries.length > 0 && (
              <ul className="wz-libs">
                {libraries.map((l) => (
                  <li key={l.id}>{l.kind === "movie" ? <IconFilm width={16} /> : <IconTv width={16} />}<span>{l.path}</span><em>{l.kind === "movie" ? t("Films") : t("Séries")}</em>
                    <button className="btn ghost sm icon" title={t("Retirer")} onClick={() => remove(l)}><IconTrash width={14} /></button></li>
                ))}
              </ul>
            )}
            <p className="wz-small">{t("Tu peux ajouter plusieurs dossiers de films et de séries.")}</p>
            {nav("extras", "ready", t("Continuer"), libraries.length === 0)}
          </>
        )}

        {step === "ready" && (
          <>
            <h1>{t("C'est prêt")}</h1>
            <p>{t("Le premier scan lit tes dossiers et identifie chaque film et série. Ensuite, la barre « À faire » te propose de tout compléter, renommer et ranger : tu vérifies avant que rien ne bouge.")}</p>
            <ul className="wz-recap">
              <li><IconCheck width={16} />{t("Clé TheMovieDB vérifiée")}</li>
              <li><IconFolder width={16} />{t("{n} dossier(s) à scanner", { n: libraries.length })}</li>
              <li className={cfg.osApiKey ? "" : "off"}><IconCheck width={16} />{cfg.osApiKey ? t("Sous-titres activés") : t("Sous-titres : pas de clé (à ajouter plus tard si tu veux)")}</li>
              <li className={cfg.omdbKey ? "" : "off"}><IconCheck width={16} />{cfg.omdbKey ? t("Notes IMDb activées") : t("Notes IMDb : pas de clé (facultatif)")}</li>
            </ul>
            <div className="wz-nav">
              <button className="btn ghost" onClick={() => go("folders")}>{t("Retour")}</button>
              <span className="spacer" />
              <button className="btn primary lg" onClick={onDone}><IconScan />{t("Lancer le premier scan")}</button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
