import { MediaItem } from "../api";
import { locale, t } from "../i18n";

const num = (n: number) => n.toLocaleString(locale(), { minimumFractionDigits: 1, maximumFractionDigits: 1 });

/** Notes lisibles sans connaître les sites : « ★ 5,5/10 Spectateurs IMDb », « 🍅 87 % Critiques », « 74/100 Presse ». */
export function Ratings({ item, compact }: { item: MediaItem; compact?: boolean }) {
  const r = item.extRatings;
  const main = r?.imdb
    ? { v: r.imdb, src: "IMDb", tip: t("Note moyenne des spectateurs sur IMDb, le plus grand site de films ({n} votes)", { n: (r.imdbVotes ?? 0).toLocaleString(locale()) }) }
    : item.rating ? { v: item.rating, src: "TMDB", tip: t("Note moyenne des spectateurs sur TheMovieDB") } : null;
  return (
    <span className="rates">
      {main && (
        <span className="rate top" title={main.tip}>
          <b>★ {num(main.v)}</b><small>/10</small>{!compact && <em>{t("Spectateurs")} {main.src}</em>}
        </span>
      )}
      {r?.rotten != null && (
        <span className="rate" title={t("Rotten Tomatoes : part des critiques de cinéma qui ont aimé le film")}>
          <b>🍅 {r.rotten} %</b>{!compact && <em>{t("Critiques")}</em>}
        </span>
      )}
      {r?.metacritic != null && (
        <span className="rate" title={t("Metacritic : moyenne des notes de la presse")}>
          <b className={"mc" + (r.metacritic >= 61 ? " good" : r.metacritic >= 40 ? " mid" : " bad")}>{r.metacritic}</b><small>/100</small>{!compact && <em>{t("Presse")}</em>}
        </span>
      )}
    </span>
  );
}
