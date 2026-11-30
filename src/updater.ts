// Mise à jour silencieuse depuis le dépôt public dev-webxdev/mediamanager (versions signées, vérifiées avant installation,
// fichiers de mise à jour publiés sur sa branche « mises-a-jour ») : trouvée et téléchargée en arrière-plan,
// installée sans fenêtre à la fermeture de l'appli.
import { invoke } from "@tauri-apps/api/core";

export interface UpdateInfo {
  current: string;
  version: string;
  notes: string;
}

/** null si aucune mise à jour (ou pas d'accès GitHub / hors ligne). */
export async function findUpdate(): Promise<UpdateInfo | null> {
  try {
    return await invoke<UpdateInfo | null>("check_update");
  } catch {
    return null;
  }
}

/** Télécharge la mise à jour en arrière-plan (l'appli reste utilisable). */
export async function downloadUpdate(): Promise<boolean> {
  try {
    await invoke("download_update");
    return true;
  } catch {
    return false;
  }
}

/** Installe maintenant, sans fenêtre, puis relance l'appli. */
export async function restartToUpdate() {
  await invoke("apply_update", { restart: true });
}
