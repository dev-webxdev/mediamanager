import { openUrl } from "@tauri-apps/plugin-opener";
import { api } from "./api";

const REPO = "https://github.com/dev-webxdev/mediamanager";
// GitHub refuse les adresses trop longues : on reste nettement en dessous
const MAX_URL = 7000;

/**
 * « Signaler un problème » : ouvre le formulaire GitHub déjà rempli (ce que l'utilisateur a tapé, version,
 * Windows, fin du journal sans chemins, adresses ni clés). Il relit et envoie lui-même : rien ne part tout seul.
 */
export async function reportProblem(draft?: { title?: string; message?: string; kind?: "bug" | "idee" }) {
  const idea = draft?.kind === "idee";
  const title = (idea ? "[Idée] " : "[Bug] ") + (draft?.title?.trim() ?? "");
  let message = draft?.message?.trim() ?? "";
  const r = idea ? null : await api.reportInfo().catch(() => ({ version: "", os: "", log: "" }));
  const build = (log: string[]) => {
    const q = new URLSearchParams(idea
      ? { template: "idee.yml", title, idea: message }
      : { template: "bug.yml", title, what: message, version: r?.version ?? "" });
    if (r) q.set("log", [r.os, "", "```", log.join("\n") || "(journal vide)", "```"].join("\n"));
    return `${REPO}/issues/new?${q.toString()}`;
  };
  // on garde la fin du journal (le plus récent) en retirant des lignes du début jusqu'à tenir dans la limite
  let lines = r?.log ? r.log.split("\n") : [];
  let url = build(lines);
  while (url.length > MAX_URL && lines.length > 0) {
    lines = lines.slice(Math.max(1, Math.ceil(lines.length / 10)));
    url = build(lines);
  }
  // message lui-même trop long : on le raccourcit
  while (url.length > MAX_URL && message.length > 0) {
    message = message.slice(0, Math.floor(message.length * 0.8)) + "…";
    if (message.length < 10) message = "";
    url = build(lines);
  }
  await openUrl(url);
}
