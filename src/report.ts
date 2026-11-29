import { openUrl } from "@tauri-apps/plugin-opener";
import { api } from "./api";

const REPO = "https://github.com/dev-webxdev/mediamanager";

/**
 * « Signaler un problème » : ouvre le formulaire de bug GitHub déjà rempli (version, Windows, fin du
 * journal sans chemins, adresses ni clés). L'utilisateur relit et envoie lui-même : rien ne part tout seul.
 */
export async function reportProblem() {
  const r = await api.reportInfo().catch(() => ({ version: "", os: "", log: "" }));
  const q = new URLSearchParams({
    template: "bug.yml",
    title: "[Bug] ",
    version: r.version,
    log: [r.os, "", "```", r.log || "(journal vide)", "```"].join("\n"),
  });
  await openUrl(`${REPO}/issues/new?${q.toString()}`);
}
