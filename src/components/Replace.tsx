import { useMemo } from "react";
import { MediaItem, displayTitle, displayYear, formatSize, img, langLabel, qualityRank, sourceOf } from "../api";
import { IconCheck, IconList } from "../icons";
import { locale, t } from "../i18n";

/** Films et séries à remplacer : définition faible (720p et moins) ou pas de piste audio française. */
export function ReplacePage({ items, onOpen, notify }: { items: MediaItem[]; onOpen: (id: string) => void; notify: (m: string, ok?: boolean) => void }) {
  const named = (i: MediaItem) => `${displayTitle(i)}${displayYear(i) ? ` (${displayYear(i)})` : ""}`;
  // du plus faible au meilleur : SD, 720p WEBRip, 720p WEB-DL, 720p BluRay… (recalculé seulement quand la bibliothèque change)
  const { low, vo, unknown } = useMemo(() => {
    const worstFirst = (a: MediaItem, b: MediaItem) => qualityRank(a) - qualityRank(b) || displayTitle(a).localeCompare(displayTitle(b), locale());
    return {
      low: items.filter((i) => i.media && (i.media.resolution === "720p" || i.media.resolution === "SD")).sort(worstFirst),
      vo: items.filter((i) => i.media && langLabel(i.media) === "VO" && i.audioOverride !== "fr").sort(worstFirst),
      unknown: items.filter((i) => !i.media).length,
    };
  }, [items]);
  const quality = (i: MediaItem) => [i.media?.resolution, sourceOf(i.path)].filter(Boolean).join(" ");
  const sections: [string, string, MediaItem[]][] = [
    [t("Basse définition"), t("720p ou moins (du plus faible au moins faible) : une version 1080p ou 4K sera bien plus belle."), low],
    [t("Sans piste française"), t("Seulement en version originale (si c'est voulu, ignore)."), vo],
  ];
  const copy = () => {
    const txt = sections.filter(([, , l]) => l.length).map(([title, , l]) => `${title} :\n${l.map((i) => `  - ${named(i)} — ${quality(i) || "?"}`).join("\n")}`).join("\n\n");
    navigator.clipboard.writeText(txt).then(() => notify(t("Liste copiée")), () => notify(t("Copie impossible"), false));
  };

  if (!low.length && !vo.length) {
    return (
      <div className="empty"><h3>{t("Rien à remplacer")}</h3>
        <p>{t("Tous tes fichiers analysés sont en 1080p ou mieux, avec une piste française.")}{unknown ? " " + t("({n} fichier(s) pas encore analysé(s).)", { n: unknown }) : ""}</p></div>
    );
  }
  return (
    <div className="repl">
      <div className="dups-bar">
        <div><b>{t("{n} à remplacer", { n: low.length + vo.length })}</b><span>{t("Clique sur une affiche pour voir la fiche.")}{unknown ? " " + t("{n} fichier(s) pas encore analysé(s).", { n: unknown }) : ""}</span></div>
        <button className="btn" onClick={copy}><IconList />{t("Copier la liste")}</button>
      </div>
      {sections.filter(([, , l]) => l.length).map(([title, hint, list]) => (
        <section key={title} className="genre-sec">
          <h2>{title}<small>{list.length} · {hint}</small></h2>
          <div className="grid">
            {list.map((i) => (
              <div key={i.id} className="card" onClick={() => onOpen(i.id)}>
                <div className="poster">{img(i.posterPath) ? <img className="loaded" src={img(i.posterPath)!} alt="" loading="lazy" decoding="async" /> : <div className="ph">{displayTitle(i)}</div>}</div>
                <div className="meta">
                  <div className="t" title={displayTitle(i)}>{displayTitle(i)}</div>
                  <div className="s">
                    <span className={"repl-q" + (i.media?.resolution === "SD" ? " bad" : "")}>{quality(i)}</span>
                    <span>{langLabel(i.media!) || "?"}</span>
                    <span>{formatSize(i.size)}</span>
                  </div>
                </div>
              </div>
            ))}
          </div>
        </section>
      ))}
      <p className="muted-note"><IconCheck width={14} /> {t("Quand tu remplaces un fichier, l'appli le repère toute seule ; l'ancienne version apparaît ensuite dans Doublons.")}</p>
    </div>
  );
}
