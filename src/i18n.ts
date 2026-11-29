/**
 * Traduction de l'interface. Le texte français sert de clé : `t("Films")` renvoie « Movies » en anglais.
 * Variables : `t("{n} film(s)", { n: 3 })`. Un texte absent du dictionnaire reste en français.
 */
import { EN_APP } from "./i18n/en-app";
import { EN_DETAIL } from "./i18n/en-detail";
import { EN_PAGES } from "./i18n/en-pages";
import { EN_WELCOME } from "./i18n/en-welcome";

export type UiLang = "fr" | "en";
const KEY = "mm-ui-lang";
const EN: Record<string, string> = { ...EN_APP, ...EN_DETAIL, ...EN_PAGES, ...EN_WELCOME };

const detect = (): UiLang => {
  try {
    const v = localStorage.getItem(KEY);
    if (v === "fr" || v === "en") return v;
  } catch { /* stockage indisponible */ }
  return typeof navigator !== "undefined" && navigator.language?.toLowerCase().startsWith("fr") ? "fr" : "en";
};

let current: UiLang = detect();

export const uiLang = () => current;

/** Change la langue (la page est rechargée pour tout retraduire). */
export function setUiLang(l: UiLang, reload = true) {
  current = l;
  try { localStorage.setItem(KEY, l); } catch { /* rien */ }
  if (reload) window.location.reload();
}

/** La langue a-t-elle été choisie (sinon : premier démarrage) ? */
export const uiLangChosen = () => {
  try { return !!localStorage.getItem(KEY); } catch { return true; }
};

export function t(fr: string, vars?: Record<string, string | number | null | undefined>): string {
  let s = current === "fr" ? fr : (EN[fr] ?? fr);
  if (vars) for (const [k, v] of Object.entries(vars)) s = s.split(`{${k}}`).join(String(v ?? ""));
  return s;
}

/** Locale des dates et nombres. */
export const locale = () => (current === "fr" ? "fr-FR" : "en-US");

/** Genres TMDB et noms de dossiers de genre courants (français → anglais), pour l'affichage seulement. */
const GENRES: Record<string, string> = {
  "action": "Action", "aventure": "Adventure", "animation": "Animation", "comédie": "Comedy", "comedie": "Comedy",
  "crime": "Crime", "policier": "Crime", "documentaire": "Documentary", "drame": "Drama", "familial": "Family", "famille": "Family",
  "fantastique": "Fantasy", "fantasy": "Fantasy", "histoire": "History", "historique": "History", "horreur": "Horror",
  "musique": "Music", "musical": "Musical", "mystère": "Mystery", "romance": "Romance", "science-fiction": "Science Fiction",
  "sf": "Sci-Fi", "téléfilm": "TV Movie", "thriller": "Thriller", "guerre": "War", "western": "Western",
  "action & adventure": "Action & Adventure", "kids": "Kids", "enfants": "Kids", "jeunesse": "Kids", "news": "News",
  "reality": "Reality", "science-fiction & fantastique": "Sci-Fi & Fantasy", "soap": "Soap", "talk": "Talk",
  "war & politics": "War & Politics", "animés": "Anime", "animé": "Anime", "dessins animés": "Cartoons",
  "super-héros": "Superheroes", "biopic": "Biopic", "sport": "Sports", "noël": "Christmas", "spectacle": "Stand-up",
  "autres": "Other", "à ranger": "To organize",
};

/** Nom de genre dans la langue de l'interface (un dossier au nom inconnu reste tel quel). */
export const genreName = (g: string) => (current === "fr" ? g : GENRES[g.trim().toLowerCase()] ?? g);
