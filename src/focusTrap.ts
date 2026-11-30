import { RefObject, useEffect } from "react";

/** Fenêtres ouvertes, la plus récente en dernier : seule elle reçoit Tab et Échap. */
const stack: HTMLElement[] = [];

const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function focusables(root: HTMLElement): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => el.offsetParent !== null || el === document.activeElement);
}

/** Est-ce la fenêtre du dessus ? (une fenêtre ouverte par-dessus une fiche, par exemple) */
export const isTopLayer = (el: HTMLElement | null) => !!el && stack[stack.length - 1] === el;

/**
 * Garde le clavier dans une fenêtre ouverte : Tab et Maj+Tab tournent entre ses boutons et champs,
 * sans jamais passer sur l'écran derrière. À la fermeture, le focus revient là où il était.
 */
export function useFocusTrap(ref: RefObject<HTMLElement | null>) {
  useEffect(() => {
    const root = ref.current;
    if (!root) return;
    const before = document.activeElement as HTMLElement | null;
    stack.push(root);
    // premier élément utile (hors bouton « Fermer ») ; sinon la fenêtre elle-même
    if (!root.contains(document.activeElement)) {
      const list = focusables(root);
      const first = list.find((el) => !el.closest(".modal-head, .nf-close") && !el.classList.contains("nf-close")) ?? list[0];
      if (!root.hasAttribute("tabindex")) root.setAttribute("tabindex", "-1");
      (first ?? root).focus({ preventScroll: true });
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Tab" || stack[stack.length - 1] !== root) return;
      const list = focusables(root);
      if (!list.length) { e.preventDefault(); root.focus(); return; }
      const first = list[0], last = list[list.length - 1];
      const inside = root.contains(document.activeElement);
      if (e.shiftKey && (document.activeElement === first || !inside)) { e.preventDefault(); last.focus(); }
      else if (!e.shiftKey && (document.activeElement === last || !inside)) { e.preventDefault(); first.focus(); }
    };
    document.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("keydown", onKey, true);
      const i = stack.lastIndexOf(root);
      if (i >= 0) stack.splice(i, 1);
      if (before && document.contains(before)) before.focus({ preventScroll: true });
    };
  }, [ref]);
}

/** Échap ferme la fenêtre, seulement si c'est celle du dessus (pas la fiche sous une fenêtre ouverte). */
export function useEscape(ref: RefObject<HTMLElement | null>, onClose: () => void) {
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === "Escape" && isTopLayer(ref.current)) { e.preventDefault(); onClose(); } };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [ref, onClose]);
}
