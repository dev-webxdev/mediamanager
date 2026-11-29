/** Thème de l'appli : « auto » suit Windows (clair ou sombre), en direct. */
export type ThemeChoice = "auto" | "light" | "dark";
const KEY = "mm-theme";
const dark = typeof window !== "undefined" && window.matchMedia ? window.matchMedia("(prefers-color-scheme: dark)") : null;

export function themeChoice(): ThemeChoice {
  try {
    const v = localStorage.getItem(KEY);
    if (v === "light" || v === "dark") return v;
  } catch { /* stockage indisponible */ }
  return "auto";
}

let lastWin: string | undefined; // dernier thème donné à la fenêtre (évite de le redemander en boucle)

function apply() {
  const c = themeChoice();
  const light = c === "light" || (c === "auto" && dark ? !dark.matches : false);
  document.documentElement.setAttribute("data-theme", light ? "light" : "dark");
  // barre de titre de Windows : même choix (« auto » la laisse suivre Windows)
  if (lastWin !== c && (window as unknown as { __TAURI_INTERNALS__?: { metadata?: unknown } }).__TAURI_INTERNALS__?.metadata) {
    lastWin = c;
    import("@tauri-apps/api/window").then(({ getCurrentWindow }) => getCurrentWindow().setTheme(c === "auto" ? null : c)).catch(() => {});
  }
}

export function setThemeChoice(c: ThemeChoice) {
  try {
    if (c === "auto") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, c);
  } catch { /* stockage indisponible */ }
  apply();
}

/** À appeler au démarrage : applique le thème et suit les changements de Windows. */
export function initTheme() {
  apply();
  dark?.addEventListener("change", apply);
  // filet de sécurité : Windows a pu changer de thème pendant que l'appli était en arrière-plan
  window.addEventListener("focus", apply);
  document.addEventListener("visibilitychange", apply);
  if ((window as unknown as { __TAURI_INTERNALS__?: { metadata?: unknown } }).__TAURI_INTERNALS__?.metadata) {
    import("@tauri-apps/api/window").then(({ getCurrentWindow }) => getCurrentWindow().onThemeChanged(() => apply())).catch(() => {});
  }
}
