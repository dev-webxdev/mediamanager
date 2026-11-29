import { useEffect, useMemo, useState } from "react";
import { Edits, ImageChoice, MediaItem, api, displayTitle } from "../api";
import { IconCheck, IconUndo } from "../icons";
import { Modal } from "./Modals";
import { t, uiLang } from "../i18n";

const list = (s: string) => s.split(",").map((x) => x.trim()).filter(Boolean);

/** Modifier les infos d'une fiche. Ce qui est changé ici remplace TMDB, même après une nouvelle génération. */
export function EditModal({ item, onClose, notify }: { item: MediaItem; onClose: () => void; notify: (m: string, ok?: boolean) => void }) {
  const e = item.edits ?? {};
  const [title, setTitle] = useState(e.title ?? item.title ?? item.guessTitle);
  const [originalTitle, setOriginalTitle] = useState(e.originalTitle ?? item.originalTitle ?? "");
  const [year, setYear] = useState(String(e.year ?? item.year ?? item.guessYear ?? ""));
  const [tagline, setTagline] = useState(e.tagline ?? item.tagline ?? "");
  const [overview, setOverview] = useState(e.overview ?? item.overview ?? "");
  const [genres, setGenres] = useState((e.genres ?? item.genres).join(", "));
  const [rating, setRating] = useState(e.rating ?? item.rating ?? null);
  const [tags, setTags] = useState((e.tags ?? []).join(", "));
  const [busy, setBusy] = useState(false);

  // on ne garde que ce qui diffère vraiment de TMDB
  const build = (): Edits => {
    const diff = (v: string, tmdb: string | null | undefined) => (v.trim() && v.trim() !== (tmdb ?? "").trim() ? v.trim() : null);
    const y = Number(year);
    const g = list(genres);
    return {
      title: diff(title, item.edits?.title ? null : item.title),
      originalTitle: diff(originalTitle, item.edits?.originalTitle ? null : item.originalTitle),
      year: y > 1800 && y < 2200 && y !== (item.edits?.year ? null : item.year) ? y : null,
      tagline: diff(tagline, item.edits?.tagline ? null : item.tagline),
      overview: diff(overview, item.edits?.overview ? null : item.overview),
      genres: g.join(",") !== (item.edits?.genres ? "" : item.genres.join(",")) ? g : null,
      rating: rating != null && Math.abs(rating - ((item.edits?.rating ? null : item.rating) ?? -1)) > 0.01 ? rating : null,
      tags: list(tags),
    };
  };
  const save = async (edits: Edits | null) => {
    setBusy(true);
    try {
      await api.saveEdits(item.id, edits);
      notify(edits ? t("« {title} » : infos enregistrées dans la fiche NFO", { title }) : t("« {title} » : infos TMDB remises", { title: displayTitle(item) }));
      onClose();
    } catch (err) {
      notify(String(err), false);
      setBusy(false);
    }
  };

  return (
    <Modal wide title={t("Modifier « {title} »", { title: displayTitle(item) })} onClose={() => !busy && onClose()}
      foot={<>
        {item.edits && <button className="btn ghost" onClick={() => save(null)} disabled={busy} title={t("Oublier les modifications et reprendre les infos TMDB")}><IconUndo />{t("Revenir à TMDB")}</button>}
        <span className="spacer" />
        <button className="btn" onClick={onClose} disabled={busy}>{t("Annuler")}</button>
        <button className="btn primary" onClick={() => save(build())} disabled={busy}>{busy ? <span className="spin" /> : <IconCheck />}{t("Enregistrer")}</button>
      </>}>
      <div className="stack edit-form">
        <div className="row">
          <div className="field grow"><label>{t("Titre")}</label><input className="input" value={title} onChange={(x) => setTitle(x.target.value)} /></div>
          <div className="field" style={{ width: 110 }}><label>{t("Année")}</label><input className="input" inputMode="numeric" value={year} onChange={(x) => setYear(x.target.value.replace(/\D/g, "").slice(0, 4))} /></div>
        </div>
        <div className="field"><label>{t("Titre original")}</label><input className="input" value={originalTitle} onChange={(x) => setOriginalTitle(x.target.value)} /></div>
        <div className="field"><label>{t("Phrase d'accroche")}</label><input className="input" value={tagline} onChange={(x) => setTagline(x.target.value)} /></div>
        <div className="field"><label>{t("Résumé")}</label><textarea className="input" rows={5} value={overview} onChange={(x) => setOverview(x.target.value)} /></div>
        <div className="row">
          <div className="field grow"><label>{t("Genres")}</label><input className="input" value={genres} onChange={(x) => setGenres(x.target.value)} placeholder={t("Action, Science-Fiction")} /><span className="hint">{t("Séparés par des virgules. Ils servent aussi au rangement par genre.")}</span></div>
          <div className="field" style={{ width: 150 }}><label>{t("Note sur 10")}</label>
            <input className="input" type="number" min={0} max={10} step={0.1} value={rating ?? ""} onChange={(x) => setRating(x.target.value === "" ? null : Math.min(10, Math.max(0, Number(x.target.value))))} /></div>
        </div>
        <div className="field"><label>{t("Étiquettes")}</label><input className="input" value={tags} onChange={(x) => setTags(x.target.value)} placeholder={t("Culte, À revoir, Noël")} /><span className="hint">{t("Visibles dans Jellyfin, Plex, Kodi et Emby (filtre « Étiquettes »).")}</span></div>
        <p className="hint" style={{ margin: 0 }}>{t("Tes modifications sont écrites dans la fiche NFO et gardées à chaque nouvelle génération.")}</p>
      </div>
    </Modal>
  );
}

const KINDS: [ImageChoice["kind"], string][] = [["poster", "Affiche"], ["fanart", "Fond"], ["clearlogo", "Logo"], ["landscape", "Miniature"]];

/** Choisir l'affiche, le fond, le logo ou la miniature parmi ceux de TMDB (et Fanart.tv). */
export function ImagesModal({ item, onClose, notify }: { item: MediaItem; onClose: () => void; notify: (m: string, ok?: boolean) => void }) {
  const [kind, setKind] = useState<ImageChoice["kind"]>("poster");
  const [all, setAll] = useState<ImageChoice[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState<string | null>(null);
  const [chosen, setChosen] = useState<Record<string, string>>(item.art ?? {});
  const [lang, setLang] = useState<"mine" | "all">("all");

  useEffect(() => { api.imageChoices(item.id).then(setAll).catch((e) => setError(String(e))); }, [item.id]);
  const shown = useMemo(() => (all ?? []).filter((c) => c.kind === kind), [all, kind]);
  const myLang = uiLang();
  const visible = lang === "all" ? shown : shown.filter((c) => !c.lang || c.lang === myLang);
  const pick = async (c: ImageChoice) => {
    setSaving(c.value);
    try {
      await api.setImage(item.id, c.kind, c.value, c.preview);
      setChosen((x) => ({ ...x, [c.kind]: c.value }));
      notify(t("{kind} remplacé(e) pour « {title} »", { kind: t(KINDS.find(([k]) => k === c.kind)?.[1] ?? ""), title: displayTitle(item) }));
    } catch (e) {
      notify(String(e), false);
    }
    setSaving(null);
  };

  return (
    <Modal wide title={t("Images de « {title} »", { title: displayTitle(item) })} onClose={onClose}
      foot={<><span className="hint" style={{ marginRight: "auto" }}>{t("Clique sur une image pour la mettre à la place de l'actuelle. Dans ton lecteur (Jellyfin, Plex, Kodi, Emby), actualise ensuite les images de ce titre.")}</span><button className="btn" onClick={onClose}>{t("Fermer")}</button></>}>
      <div className="inline" style={{ marginBottom: 14, flexWrap: "wrap" }}>
        <div className="seg">
          {KINDS.map(([k, l]) => (
            <button key={k} className={kind === k ? "on" : ""} onClick={() => setKind(k)}>{t(l)}<span className="n">{(all ?? []).filter((c) => c.kind === k).length}</span></button>
          ))}
        </div>
        <span className="spacer" />
        <div className="seg">
          <button className={lang === "all" ? "on" : ""} onClick={() => setLang("all")}>{t("Toutes")}</button>
          <button className={lang === "mine" ? "on" : ""} onClick={() => setLang("mine")}>{t("Ma langue ou sans texte")}</button>
        </div>
      </div>
      {error && <div className="error-box">{error}</div>}
      {!all && !error && <div className="empty-mini"><span className="spin" /> {t("Recherche des images…")}</div>}
      {all && visible.length === 0 && <div className="empty-mini">{t("Aucune image de ce type.")} {(all ?? []).every((c) => c.source === "TMDB") && t("Ajoute une clé Fanart.tv dans Réglages pour plus de choix (logos, affiches sans texte).")}</div>}
      <div className={"pick-grid k-" + kind}>
        {visible.map((c) => (
          <button key={c.source + c.value + c.kind} className={"pick" + (chosen[c.kind] === c.value ? " on" : "")} onClick={() => pick(c)} disabled={!!saving} title={`${c.source}${c.lang ? ` · ${c.lang}` : ` · ${t("sans texte")}`}${c.width ? ` · ${c.width}×${c.height}` : ""}`}>
            <img src={c.preview} alt="" loading="lazy" decoding="async" />
            <span className="pick-tag">{c.source === "TMDB" ? "TMDB" : "Fanart"}{c.lang ? ` · ${c.lang}` : ""}</span>
            {saving === c.value && <span className="pick-busy"><span className="spin" /></span>}
            {chosen[c.kind] === c.value && saving !== c.value && <span className="pick-ok"><IconCheck width={14} /></span>}
          </button>
        ))}
      </div>
    </Modal>
  );
}
