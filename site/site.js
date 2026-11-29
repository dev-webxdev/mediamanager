// Site de MediaManager : langue (FR/EN), menu, apparition au défilement, dernière version.
(function () {
  const RELEASES = "https://github.com/dev-webxdev/mediamanager-releases/releases/latest";
  const API = "https://api.github.com/repos/dev-webxdev/mediamanager-releases/releases/latest";

  // langue : choix enregistré, sinon celle du navigateur
  let lang = "fr";
  try { lang = localStorage.getItem("mm-site-lang") || (navigator.language || "fr").slice(0, 2); } catch (e) {}
  if (lang !== "fr" && lang !== "en") lang = "en";
  const apply = (l) => {
    document.documentElement.lang = l;
    document.querySelectorAll(".lang button").forEach((b) => b.classList.toggle("on", b.dataset.l === l));
    document.querySelectorAll("[data-src-fr]").forEach((img) => { img.src = img.dataset["src" + (l === "fr" ? "Fr" : "En")]; });
    // la vidéo de l'autre langue s'arrête quand on change de langue
    document.querySelectorAll("video").forEach((v) => { if (!v.matches(l === "fr" ? "[data-fr]" : "[data-en]")) v.pause(); });
    const t = document.querySelector("title");
    if (t && t.dataset[l]) t.textContent = t.dataset[l];
    try { localStorage.setItem("mm-site-lang", l); } catch (e) {}
    window.dispatchEvent(new CustomEvent("langchange", { detail: l }));
  };
  document.addEventListener("DOMContentLoaded", () => {
    apply(lang);
    document.querySelectorAll(".lang button").forEach((b) => b.addEventListener("click", () => apply(b.dataset.l)));

    // menu : noir dès qu'on défile
    const top = document.querySelector(".top");
    const onScroll = () => top && top.classList.toggle("solid", window.scrollY > 40 || top.dataset.solid === "1");
    window.addEventListener("scroll", onScroll, { passive: true });
    onScroll();

    // apparition douce des blocs
    const io = "IntersectionObserver" in window ? new IntersectionObserver((es) => es.forEach((e) => { if (e.isIntersecting) { e.target.classList.add("in"); io.unobserve(e.target); } }), { threshold: 0.12 }) : null;
    document.querySelectorAll(".rv").forEach((el) => (io ? io.observe(el) : el.classList.add("in")));

    // dernière version : numéro et lien direct vers l'installateur
    document.querySelectorAll("[data-download]").forEach((a) => { a.href = RELEASES; });
    fetch(API).then((r) => (r.ok ? r.json() : null)).then((rel) => {
      if (!rel) return;
      const inst = (rel.assets || []).find((a) => /^MediaManager-Installer_.*\.exe$/i.test(a.name));
      if (inst) document.querySelectorAll("[data-download]").forEach((a) => { a.href = inst.browser_download_url; });
      const v = (rel.tag_name || "").replace(/^v/, "");
      document.querySelectorAll("[data-version]").forEach((el) => { el.textContent = v; });
      document.querySelectorAll("[data-size]").forEach((el) => { if (inst) el.textContent = Math.round(inst.size / 1048576) + (document.documentElement.lang === "fr" ? " Mo" : " MB"); });
    }).catch(() => {});
  });
})();
