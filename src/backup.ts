import { open, save } from "@tauri-apps/plugin-dialog";
import { api } from "./api";
import { t } from "./i18n";

/** Sauvegarde des réglages dans un fichier choisi par l'utilisateur. false : annulé. */
export async function exportSettingsFile(): Promise<boolean> {
  const day = new Date().toISOString().slice(0, 10);
  const p = await save({ title: t("Sauvegarder mes réglages"), defaultPath: `MediaManager-reglages-${day}.json`, filters: [{ name: "MediaManager", extensions: ["json"] }] });
  if (!p) return false;
  await api.exportSettings(p);
  return true;
}

/** Restaure une sauvegarde ; renvoie le message à afficher, ou null si annulé. */
export async function importSettingsFile(): Promise<string | null> {
  const p = await open({ title: t("Restaurer mes réglages"), multiple: false, directory: false, filters: [{ name: "MediaManager", extensions: ["json"] }] });
  if (typeof p !== "string") return null;
  const [added, missing] = await api.importSettings(p);
  let m = t("Réglages restaurés. {n} bibliothèque(s) ajoutée(s).", { n: added });
  if (missing.length) m += " " + t("Dossiers introuvables sur ce PC (ajoute-les à la main) : {list}", { list: missing.join(", ") });
  return m;
}

/** « Restaurer » : restaure, prévient, puis recharge l'appli pour tout relire. */
export function restoreSettingsAndReload(notify: (m: string, ok?: boolean) => void) {
  importSettingsFile()
    .then((m) => { if (m) { notify(m); setTimeout(() => window.location.reload(), 1500); } })
    .catch((e) => notify(String(e), false));
}
