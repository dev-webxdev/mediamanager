//! Renommage avec aperçu, exécution et annulation.
use crate::models::{Kind, MediaItem, Settings};
use crate::parse::sanitize;
use crate::scanner::{after_stem, dir_files, is_alone, same_path, stem_of};
use crate::util::{MoveCtl, Moved};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Op {
    Move { from: String, to: String },
    RemoveDirIfEmpty { path: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub item_id: String,
    pub title: String,
    pub kind: Kind,
    pub changes: Vec<Change>,
    pub ops: Vec<Op>,
    pub conflict: Option<String>,
    /// Nouveau chemin de l'élément quand il ne découle pas d'un déplacement (séries en vrac).
    pub new_item_path: Option<String>,
    /// Avertissements non bloquants (ex : épisode en double, laissé tel quel)
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Nom actuel = nom prévu + « - un titre » : le titre déjà présent est gardé (titre d'épisode inconnu).
fn keep_known_title(current: &str, planned: String) -> String {
    let prefix = format!("{} - ", planned.to_lowercase());
    if current.chars().count() > prefix.chars().count() && current.to_lowercase().starts_with(&prefix) {
        current.to_string()
    } else {
        planned
    }
}

/// Titre écrit dans la fiche NFO d'un épisode (« Video.nfo » à côté de la vidéo), s'il y en a une.
pub fn nfo_title(video: &Path) -> Option<String> {
    let txt = std::fs::read_to_string(video.with_extension("nfo")).ok()?;
    let a = txt.find("<title>")? + "<title>".len();
    let b = a + txt[a..].find("</title>")?;
    let t = decode_entities(txt[a..b].trim());
    (!t.is_empty()).then_some(t)
}

/// Entités XML : nommées (« &amp; ») et numériques (« &#233; », « &#x27; »), en un seul passage
/// (« &amp;lt; » donne « &lt; », pas « < »). Une entité inconnue reste telle quelle.
fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let decoded = rest.find(';').filter(|&j| j <= 12).and_then(|j| {
            let name = &rest[1..j];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => {
                    let n = name.strip_prefix('#')?;
                    let code = match n.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16).ok()?,
                        None => n.parse().ok()?,
                    };
                    char::from_u32(code)
                }
            }?;
            Some((c, j))
        });
        match decoded {
            Some((c, j)) => {
                out.push(c);
                rest = &rest[j + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn render(tpl: &str, vars: &[(&str, String)]) -> String {
    let mut out = tpl.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    // nettoie les morceaux vides : "Titre ()" / "Titre - "
    for junk in ["()", "[]", "( )"] {
        out = out.replace(junk, "");
    }
    let mut out = out.trim().to_string();
    while out.ends_with(" -") || out.ends_with('-') {
        out = out.trim_end_matches('-').trim_end().to_string();
    }
    limit_len(&sanitize(&out))
}

/// Longueur maximale d'un nom produit par un modèle (en unités UTF-16, comme NTFS) : un nom de
/// fichier ne peut dépasser 255, et il faut garder la place des suffixes (« .fr.forced.srt »,
/// « -landscape.jpg », « .mm-part »…). Titres d'épisodes à rallonge, fichiers doubles « A / B / C ».
const MAX_NAME: usize = 180;

fn limit_len(name: &str) -> String {
    if name.encode_utf16().count() <= MAX_NAME {
        return name.to_string();
    }
    let mut out = String::new();
    let mut n = 0;
    for c in name.chars() {
        n += c.len_utf16();
        if n > MAX_NAME {
            break;
        }
        out.push(c);
    }
    sanitize(out.trim_end_matches([' ', '-', '.', ',']))
}

pub fn rel(p: &Path, root: &Path) -> String {
    p.strip_prefix(root).map(|r| r.to_string_lossy().to_string()).unwrap_or_else(|_| p.to_string_lossy().to_string())
}

/// Fichiers qui accompagnent une vidéo : "stem.ext", "stem.fr.srt", "stem-poster.jpg"…
/// (jamais ceux d'une autre vidéo du dossier, ex : "Cars.2.fr.srt" n'appartient pas à "Cars.mkv")
pub fn sidecars(dir: &Path, stem: &str) -> Vec<String> {
    let files = dir_files(dir);
    files.iter().filter(|f| crate::scanner::belongs_to(f, stem, &files)).cloned().collect()
}

fn base_vars(item: &MediaItem) -> Vec<(&'static str, String)> {
    let title = item.title.clone().unwrap_or_else(|| item.guess_title.clone());
    let year = item.year.or(item.guess_year).map(|y| y.to_string()).unwrap_or_default();
    // qualité (films) : « 1080p BluRay ». La source vient du nom du fichier : elle y reste après
    // renommage, donc le nom calculé est stable (pas de « À renommer » sans fin).
    let (resolution, source) = if item.kind == Kind::Movie {
        (item.media.as_ref().map(|m| m.resolution.clone()).unwrap_or_default(), crate::duplicates::source_of(&item.path).to_string())
    } else {
        (String::new(), String::new())
    };
    let quality = [resolution.as_str(), source.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
    vec![
        ("title", title.clone()),
        ("show", title),
        ("original_title", item.original_title.clone().unwrap_or_default()),
        ("year", year),
        ("quality", quality),
        ("resolution", resolution),
        ("source", source),
    ]
}

pub fn check_conflicts(plan: &mut Plan) {
    let mut targets = HashSet::new();
    for op in &plan.ops {
        if let Op::Move { from, to } = op {
            let (f, t) = (Path::new(from), Path::new(to));
            if !targets.insert(to.to_lowercase()) {
                plan.conflict = Some(tr!("Deux fichiers auraient le même nom : {}", "Two files would have the same name: {}", t.display()));
                return;
            }
            // dossier déplacé dans lui-même (« Film » -> « Film\Film ») : impossible, et dangereux
            if is_inside(t, f) {
                plan.conflict = Some(tr!("Dossier déplacé dans lui-même : {}", "Folder moved into itself: {}", t.display()));
                return;
            }
            if t.exists() && !same_path(f, t) {
                plan.conflict = Some(tr!("Existe déjà : {}", "Already exists: {}", t.display()));
                return;
            }
        }
    }
}

use crate::paths::is_inside;

pub fn plan_movie(item: &MediaItem, root: &Path, st: &Settings) -> Option<Plan> {
    item.tmdb_id?;
    // épisode d'une série rangé dans Films (fiche TMDB de série) : le modèle des films donnerait
    // le même nom à tous les épisodes. On garde le nom du fichier.
    if item.tmdb_kind == Some(Kind::Tv) {
        return None;
    }
    let video = PathBuf::from(&item.path);
    let dir = video.parent()?.to_path_buf();
    let stem = stem_of(&video);
    let ext = video.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let vars = base_vars(item);
    let new_folder = render(&st.movie_folder_template, &vars);
    let new_stem = render(&st.movie_file_template, &vars);
    if new_stem.is_empty() {
        return None;
    }
    let mut ops = vec![];
    let final_video;
    if !st.movie_create_folder {
        // renommage sur place : aucun dossier créé ni renommé
        for f in sidecars(&dir, &stem) {
            let new_name = format!("{new_stem}{}", after_stem(&f, &stem));
            if new_name != f {
                ops.push(Op::Move { from: dir.join(&f).to_string_lossy().into(), to: dir.join(&new_name).to_string_lossy().into() });
            }
        }
        final_video = dir.join(format!("{new_stem}.{ext}"));
    } else if is_alone(&video, root) {
        for f in sidecars(&dir, &stem) {
            let new_name = format!("{new_stem}{}", after_stem(&f, &stem));
            if new_name != f {
                ops.push(Op::Move { from: dir.join(&f).to_string_lossy().into(), to: dir.join(&new_name).to_string_lossy().into() });
            }
        }
        let new_dir = if new_folder.is_empty() { dir.clone() } else { dir.parent()?.join(&new_folder) };
        if new_dir.to_string_lossy() != dir.to_string_lossy() {
            ops.push(Op::Move { from: dir.to_string_lossy().into(), to: new_dir.to_string_lossy().into() });
        }
        final_video = new_dir.join(format!("{new_stem}.{ext}"));
    } else {
        let new_dir = if new_folder.is_empty() { dir.clone() } else { dir.join(&new_folder) };
        for f in sidecars(&dir, &stem) {
            let to = new_dir.join(format!("{new_stem}{}", after_stem(&f, &stem)));
            let from = dir.join(&f);
            if from.to_string_lossy() != to.to_string_lossy() {
                ops.push(Op::Move { from: from.to_string_lossy().into(), to: to.to_string_lossy().into() });
            }
        }
        final_video = new_dir.join(format!("{new_stem}.{ext}"));
    }
    if ops.is_empty() {
        return None;
    }
    let mut plan = Plan {
        item_id: item.id.clone(),
        title: item.title.clone().unwrap_or_default(),
        kind: Kind::Movie,
        changes: vec![Change { from: rel(&video, root), to: rel(&final_video, root) }],
        ops,
        conflict: None,
        new_item_path: None,
        warnings: vec![],
    };
    check_conflicts(&mut plan);
    Some(plan)
}

pub fn plan_tv(item: &MediaItem, root: &Path, st: &Settings) -> Option<Plan> {
    // chaque dossier n'est lu qu'une fois (sinon une fois par épisode : 1 000 lectures du même dossier sur le NAS)
    crate::scanner::with_dir_cache(|| plan_tv_inner(item, root, st))
}

fn plan_tv_inner(item: &MediaItem, root: &Path, st: &Settings) -> Option<Plan> {
    item.tmdb_id?;
    let vars = base_vars(item);
    let show_folder = render(&st.tv_folder_template, &vars);
    if show_folder.is_empty() {
        return None;
    }
    let sd = PathBuf::from(&item.path);
    // dossier qui est (ou contient) une autre bibliothèque (« Séries\Animés ») : c'est à elle de ranger ses fichiers
    if crate::scanner::holds_other_library(&sd, root) {
        return None;
    }
    // la racine de la bibliothèque n'est jamais le dossier d'une série : on ne la renomme pas
    let exists = sd.is_dir() && !same_path(&sd, root);
    // les épisodes sont rangés dans le dossier actuel, puis le dossier est renommé à la fin
    let base = if exists { sd.clone() } else { root.join(&show_folder) };
    let final_base = if exists { sd.parent()?.join(&show_folder) } else { base.clone() };
    let mut ops = vec![];
    let mut changes = vec![];
    let mut old_dirs: Vec<PathBuf> = vec![];
    // Épisode présent en plusieurs fichiers (ex : .avi ET .mkv) : il viserait deux fois le même nom.
    // On le laisse tel quel (avec un avertissement) au lieu de bloquer toute la série.
    let mut per_ep: std::collections::HashMap<(u32, u32), Vec<String>> = std::collections::HashMap::new();
    for ep in &item.episodes {
        let ext = Path::new(&ep.path).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        per_ep.entry((ep.season, ep.episode)).or_default().push(ext);
    }
    let mut warnings: Vec<String> = vec![];
    for ep in &item.episodes {
        if let Some(exts) = per_ep.get(&(ep.season, ep.episode)).filter(|v| v.len() > 1) {
            let msg = tr!(
                "S{:02}E{:02} existe en double ({}) : garde un seul fichier, cet épisode n'est pas renommé",
                "S{:02}E{:02} is duplicated ({}): keep a single file, this episode is not renamed",
                ep.season,
                ep.episode,
                exts.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(&tr!(" et ", " and "))
            );
            if !warnings.contains(&msg) {
                warnings.push(msg);
            }
            continue;
        }
        let video = PathBuf::from(&ep.path);
        let dir = video.parent()?.to_path_buf();
        let stem = stem_of(&video);
        let ext = video.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        let mut v = vars.clone();
        let ep_str = match ep.episode_end {
            Some(end) => format!("{:02}-E{:02}", ep.episode, end),
            None => format!("{:02}", ep.episode),
        };
        v.push(("season:02", format!("{:02}", ep.season)));
        v.push(("season", ep.season.to_string()));
        v.push(("episode:02", ep_str));
        v.push(("episode", ep.episode.to_string()));
        v.push(("episode_title", ep.title.clone().unwrap_or_default()));
        let season_folder = if ep.season == 0 { "Specials".to_string() } else { render(&st.season_folder_template, &v) };
        let new_stem = render(&st.episode_file_template, &v);
        // titre de l'épisode inconnu (ex : juste après une réinstallation) : on garde celui déjà dans le nom
        // au lieu de l'effacer (« Lupin - S04E01 - Chapitre 1 » ne devient pas « Lupin - S04E01 »)
        let new_stem = if ep.title.is_none() && st.episode_file_template.contains("{episode_title}") { keep_known_title(&stem, new_stem) } else { new_stem };
        let target_dir = if season_folder.is_empty() { base.clone() } else { base.join(&season_folder) };
        for f in sidecars(&dir, &stem) {
            let from = dir.join(&f);
            let to = target_dir.join(format!("{new_stem}{}", after_stem(&f, &stem)));
            if from.to_string_lossy() != to.to_string_lossy() {
                ops.push(Op::Move { from: from.to_string_lossy().into(), to: to.to_string_lossy().into() });
            }
        }
        let shown_dir = if season_folder.is_empty() { final_base.clone() } else { final_base.join(&season_folder) };
        let final_video = shown_dir.join(format!("{new_stem}.{ext}"));
        if rel(&video, root) != rel(&final_video, root) {
            changes.push(Change { from: rel(&video, root), to: rel(&final_video, root) });
        }
        if !same_path(&dir, &target_dir) && !same_path(&dir, &base) && !same_path(&dir, root) && !old_dirs.contains(&dir) {
            old_dirs.push(dir);
        }
    }
    old_dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in old_dirs {
        ops.push(Op::RemoveDirIfEmpty { path: d.to_string_lossy().into() });
    }
    if exists && sd.to_string_lossy() != final_base.to_string_lossy() {
        ops.push(Op::Move { from: sd.to_string_lossy().into(), to: final_base.to_string_lossy().into() });
        changes.insert(0, Change { from: rel(&sd, root), to: rel(&final_base, root) });
    }
    if !ops.iter().any(|o| matches!(o, Op::Move { .. })) {
        return None;
    }
    let mut plan = Plan {
        item_id: item.id.clone(),
        title: item.title.clone().unwrap_or_default(),
        kind: Kind::Tv,
        changes,
        ops,
        conflict: None,
        new_item_path: (!exists).then(|| base.to_string_lossy().to_string()),
        warnings,
    };
    check_conflicts(&mut plan);
    Some(plan)
}

/// Déplace/renomme sans JAMAIS écraser : refuse si la cible existe déjà (Windows remplacerait le fichier).
fn do_move(from: &Path, to: &Path) -> std::io::Result<()> {
    do_move_ctl(from, to, &MoveCtl::default()).map(|_| ())
}

/// `do_move` avec suivi de la copie (autre disque ou partage) et arrêt possible.
fn do_move_ctl(from: &Path, to: &Path, ctl: &MoveCtl) -> std::io::Result<Moved> {
    if !from.exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, tr!("fichier source introuvable", "source file not found")));
    }
    // changement de casse seulement : passage par un nom temporaire
    if same_path(from, to) {
        let tmp = PathBuf::from(format!("{}.mm-tmp", from.to_string_lossy()));
        if tmp.exists() {
            return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, tr!("nom temporaire déjà utilisé", "temporary name already in use")));
        }
        std::fs::rename(from, &tmp)?;
        if let Err(e) = std::fs::rename(&tmp, to) {
            let _ = std::fs::rename(&tmp, from); // on remet le nom d'origine
            return Err(e);
        }
        return Ok(Moved::Renamed);
    }
    if to.exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, tr!("la destination existe déjà (rien n'a été écrasé)", "the destination already exists (nothing was overwritten)")));
    }
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p)?;
    }
    // vers un autre disque ou partage : copie vérifiée puis effacement de la source
    crate::util::move_path_ctl(from, to, ctl)
}

/// Supprime un dossier s'il est vide (Thumbs.db / desktop.ini seuls ne comptent pas comme contenu).
fn remove_dir_if_empty(p: &Path) {
    let Ok(rd) = std::fs::read_dir(p) else { return };
    let names: Vec<String> = rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_lowercase()).collect();
    if names.iter().all(|n| n == "thumbs.db" || n == "desktop.ini") {
        for n in &names {
            let _ = std::fs::remove_file(p.join(n));
        }
        let _ = std::fs::remove_dir(p);
    }
}

/// Paire (d, d) dans la liste des déplacements : pas un déplacement, mais un dossier CRÉÉ par le
/// renommage (« Film (2010) », « Season 01 »…). À l'annulation, seuls ces dossiers sont retirés s'ils
/// sont redevenus vides : jamais un dossier qui existait avant (ex : dossier de genre « Comédie »
/// vide, rempli par le rangement puis vidé par l'annulation).
fn is_created_dir(from: &str, to: &str) -> bool {
    from == to
}

/// Dossiers qui n'existent pas encore au-dessus de `to` (du plus haut au plus profond).
fn missing_dirs(to: &Path) -> Vec<String> {
    let mut out = vec![];
    let mut p = to.parent();
    while let Some(d) = p {
        if d.as_os_str().is_empty() || d.exists() {
            break;
        }
        out.push(d.to_string_lossy().to_string());
        p = d.parent();
    }
    out.reverse();
    out
}

/// Exécute les plans. Renvoie les déplacements faits (pour annuler) et les erreurs.
#[cfg(test)]
pub fn apply(plans: &[Plan]) -> (Vec<(String, String)>, Vec<String>, Vec<String>) {
    apply_ctl(plans, &MoveCtl::default(), &|_| {})
}

/// `apply` avec suivi des copies et arrêt possible (`ctl.cancel`). `on_plan` est appelé avant chaque
/// plan (titre montré pendant la copie). Arrêt demandé : la copie en cours est effacée, ce qui avait
/// déjà bougé dans ce plan revient à sa place, et les plans suivants ne sont pas faits.
pub fn apply_ctl(plans: &[Plan], ctl: &MoveCtl, on_plan: &dyn Fn(&Plan)) -> (Vec<(String, String)>, Vec<String>, Vec<String>) {
    let mut done = vec![];
    let mut errors = vec![];
    let mut ok_items = vec![];
    // destinations réservées par les plans déjà exécutés (deux films visant le même nom, etc.)
    let mut claimed: HashSet<String> = HashSet::new();
    for plan in plans {
        if let Some(c) = &plan.conflict {
            errors.push(tr!("{} : ignoré ({c})", "{}: skipped ({c})", plan.title));
            continue;
        }
        let targets: Vec<String> =
            plan.ops.iter().filter_map(|o| if let Op::Move { to, .. } = o { Some(to.to_lowercase()) } else { None }).collect();
        if let Some(t) = targets.iter().find(|t| claimed.contains(*t)) {
            errors.push(tr!("{} : ignoré (un autre élément vise déjà {t})", "{}: skipped (another item already targets {t})", plan.title));
            continue;
        }
        claimed.extend(targets);
        if ctl.cancelled() {
            errors.push(tr!("{} : pas déplacé (déplacement arrêté)", "{}: not moved (move stopped)", plan.title));
            continue;
        }
        on_plan(plan);
        let mut failed = false;
        let mut plan_done: Vec<(String, String)> = vec![];
        // un film déjà copié en entier : la suite du plan (sous-titres, NFO…) se termine même si
        // l'arrêt est demandé, plutôt que de tout recopier en sens inverse
        let mut committed = false;
        for op in &plan.ops {
            match op {
                Op::Move { from, to } => {
                    let created = missing_dirs(Path::new(to));
                    let op_ctl = if committed { ctl.without_cancel() } else { *ctl };
                    match do_move_ctl(Path::new(from), Path::new(to), &op_ctl) {
                        Ok(Moved::Copied) => committed = true,
                        Ok(Moved::Renamed) => {}
                        Err(e) => {
                            if crate::util::is_cancelled(&e) {
                                errors.push(tr!("{} : déplacement arrêté, rien n'a changé", "{}: move stopped, nothing changed", plan.title));
                            } else {
                                errors.push(format!("{} : {} → {} : {e}", plan.title, from, to));
                            }
                            failed = true;
                            break;
                        }
                    }
                    // dossiers créés notés AVANT le déplacement : à l'annulation, le fichier revient d'abord
                    plan_done.extend(created.into_iter().map(|d| (d.clone(), d)));
                    plan_done.push((from.clone(), to.clone()));
                }
                Op::RemoveDirIfEmpty { path } => remove_dir_if_empty(Path::new(path)),
            }
        }
        if failed {
            // échec en cours de route : on remet ce qui a déjà bougé, sinon la vidéo et ses fichiers
            // (sous-titres, NFO, images) se retrouveraient séparés ou à moitié renommés
            done.extend(rollback(&plan_done, &plan.title, &mut errors));
        } else {
            done.extend(plan_done);
            ok_items.push(plan.item_id.clone());
        }
    }
    (done, errors, ok_items)
}

/// Annule les déplacements d'un plan qui a échoué. Renvoie ceux qui n'ont pas pu être annulés
/// (ils restent dans le journal pour l'annulation manuelle).
fn rollback(moves: &[(String, String)], title: &str, errors: &mut Vec<String>) -> Vec<(String, String)> {
    let mut kept = vec![];
    for (from, to) in moves.iter().rev() {
        // dossier créé par ce plan : retiré s'il est redevenu vide (sinon un « Season 01 » vide resterait)
        if is_created_dir(from, to) {
            remove_dir_if_empty(Path::new(to));
            continue;
        }
        if let Err(e) = do_move(Path::new(to), Path::new(from)) {
            errors.push(tr!("{} : impossible de remettre {} → {} : {e}", "{}: could not move back {} → {}: {e}", title, to, from));
            kept.push((from.clone(), to.clone()));
        }
    }
    kept.reverse();
    kept
}

/// Annule une liste de déplacements (dans l'ordre inverse).
/// Renvoie : déplacements inversés, erreurs, et déplacements NON annulés (à garder dans le journal).
#[cfg(test)]
pub fn undo(moves: &[(String, String)]) -> (Vec<(String, String)>, Vec<String>, Vec<(String, String)>) {
    undo_ctl(moves, &MoveCtl::default())
}

/// `undo` avec suivi des copies et arrêt possible : ce qui n'est pas remis reste dans l'historique.
pub fn undo_ctl(moves: &[(String, String)], ctl: &MoveCtl) -> (Vec<(String, String)>, Vec<String>, Vec<(String, String)>) {
    let mut done = vec![];
    let mut errors = vec![];
    let mut remaining = vec![];
    for (from, to) in moves.iter().rev() {
        // dossier créé par le renommage (« Film (2010) », « Season 01 »…) : retiré s'il est redevenu vide.
        // Les dossiers qui existaient avant ne sont jamais retirés.
        if is_created_dir(from, to) {
            remove_dir_if_empty(Path::new(to));
            // encore là (un fichier n'a pas pu revenir) : gardé pour la prochaine tentative
            if Path::new(to).is_dir() {
                remaining.push((from.clone(), to.clone()));
            }
            continue;
        }
        match do_move_ctl(Path::new(to), Path::new(from), ctl) {
            Ok(_) => done.push((to.clone(), from.clone())),
            Err(e) => {
                errors.push(format!("{to} → {from} : {e}"));
                remaining.push((from.clone(), to.clone()));
            }
        }
    }
    remaining.reverse();
    // seulement des dossiers à nettoyer, aucun fichier à remettre : rien à réessayer
    if remaining.iter().all(|(f, t)| is_created_dir(f, t)) {
        remaining.clear();
    }
    (done, errors, remaining)
}

/// Met à jour un chemin selon une suite de déplacements (fichiers et dossiers).
pub fn map_path(path: &str, moves: &[(String, String)]) -> String {
    let mut p = path.to_string();
    for (from, to) in moves {
        // comparaison sans casse sur le début du chemin, sans couper un caractère en deux
        let Some(head) = p.get(..from.len()) else { continue };
        if head.to_lowercase() != from.to_lowercase() {
            continue;
        }
        let rest = &p[from.len()..];
        if rest.is_empty() {
            p = to.clone();
        } else if rest.starts_with(['\\', '/']) {
            p = format!("{to}{rest}");
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn templates() {
        let v = vec![("title", "Alien: Romulus".to_string()), ("year", "2024".to_string())];
        assert_eq!(render("{title} ({year})", &v), "Alien - Romulus (2024)");
        let v = vec![("title", "Inconnu".to_string()), ("year", String::new())];
        assert_eq!(render("{title} ({year})", &v), "Inconnu");
        let v = vec![("show", "Dark".to_string()), ("season:02", "01".into()), ("episode:02", "02".into()), ("episode_title", String::new())];
        assert_eq!(render("{show} - S{season:02}E{episode:02} - {episode_title}", &v), "Dark - S01E02");
    }
    #[test]
    fn an_unknown_episode_title_never_erases_the_one_in_the_name() {
        assert_eq!(keep_known_title("Lupin - S04E01 - Chapitre 1", "Lupin - S04E01".into()), "Lupin - S04E01 - Chapitre 1");
        assert_eq!(keep_known_title("lupin.s04e01.1080p", "Lupin - S04E01".into()), "Lupin - S04E01", "nom en vrac : renommé");
        assert_eq!(keep_known_title("Lupin - S04E01", "Lupin - S04E01".into()), "Lupin - S04E01");
        let dir = std::env::temp_dir().join(format!("mm-nfo-title-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Ep.nfo"), "<episodedetails>\n  <title>Chapitre 6 &amp; fin</title>\n</episodedetails>").unwrap();
        assert_eq!(nfo_title(&dir.join("Ep.avi")).as_deref(), Some("Chapitre 6 & fin"));
        assert_eq!(nfo_title(&dir.join("Autre.avi")), None);
        std::fs::write(dir.join("Ep2.nfo"), "<title>L&#x27;&#201;t&#233; &amp;lt; &#xZZ; A&B</title>").unwrap();
        assert_eq!(nfo_title(&dir.join("Ep2.avi")).as_deref(), Some("L'Été &lt; &#xZZ; A&B"));
    }

    #[test]
    fn long_episode_titles_stay_under_the_name_limit() {
        let long = "Un titre d'épisode vraiment très long ".repeat(10);
        let v = vec![("show", "Série".to_string()), ("season:02", "01".into()), ("episode:02", "01-E03".into()), ("episode_title", format!("{long} / {long} / {long}"))];
        let name = render("{show} - S{season:02}E{episode:02} - {episode_title}", &v);
        assert!(name.encode_utf16().count() <= MAX_NAME, "{}", name.len());
        assert!(name.starts_with("Série - S01E01-E03 - Un titre"));
        assert!(!name.ends_with(' ') && !name.ends_with('.') && !name.ends_with('-'), "{name:?}");
        // noms normaux inchangés, émojis (2 unités UTF-16) jamais coupés en deux
        assert_eq!(render("{title}", &[("title", "Dark".into())]), "Dark");
        let emoji = render("{title}", &[("title", "😀".repeat(200))]);
        assert_eq!(emoji.encode_utf16().count(), MAX_NAME);
    }

    #[test]
    fn hidden_or_reserved_titles_get_usable_names() {
        let v = vec![("title", "...And Justice for All".to_string()), ("year", "1979".into())];
        assert_eq!(render("{title} ({year})", &v), "And Justice for All (1979)");
        let v = vec![("title", "Con".to_string()), ("year", String::new())];
        assert_eq!(render("{title} ({year})", &v), "Con_");
    }

    #[test]
    fn end_to_end_rename_and_undo() {
        use crate::models::{Kind, Library};
        use crate::scanner::scan_library;
        use std::collections::HashMap;
        use std::fs;
        let root = std::env::temp_dir().join(format!("mm-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let films = root.join("Films");
        let tv = root.join("Series");
        // film seul dans son dossier + sidecars, et deux films en vrac
        fs::create_dir_all(films.join("matrix.1999.1080p")).unwrap();
        fs::write(films.join("matrix.1999.1080p/The.Matrix.1999.1080p.mkv"), b"x").unwrap();
        fs::write(films.join("matrix.1999.1080p/The.Matrix.1999.1080p.fr.srt"), b"x").unwrap();
        fs::write(films.join("matrix.1999.1080p/poster.jpg"), b"x").unwrap();
        fs::write(films.join("Alien.1979.mkv"), b"x").unwrap();
        fs::write(films.join("Alien.Romulus.2024.mkv"), b"x").unwrap();
        // série
        fs::create_dir_all(tv.join("dark/S1")).unwrap();
        fs::write(tv.join("dark/S1/Dark.S01E01.720p.mkv"), b"x").unwrap();
        fs::write(tv.join("dark/S1/Dark.S01E01.720p.fr.srt"), b"x").unwrap();
        fs::write(tv.join("dark/S1/Dark.S01E02.720p.mkv"), b"x").unwrap();

        let mut st = Settings::default();
        let lm = Library { id: "m".into(), path: films.to_string_lossy().into(), kind: Kind::Movie, inbox: None };
        let lt = Library { id: "t".into(), path: tv.to_string_lossy().into(), kind: Kind::Tv, inbox: None };
        let mut movies = scan_library(&lm, &HashMap::new());
        let mut shows = scan_library(&lt, &HashMap::new());
        assert_eq!(movies.len(), 3);
        assert_eq!(shows.len(), 1);
        assert_eq!(shows[0].episodes.len(), 2);
        for m in movies.iter_mut() {
            m.tmdb_id = Some(1);
            m.title = Some(m.guess_title.clone());
            m.year = m.guess_year;
        }
        let matrix = movies.iter().find(|m| m.guess_title == "The Matrix").unwrap();
        let alien = movies.iter().find(|m| m.guess_title == "Alien").unwrap();
        let s = &mut shows[0];
        s.tmdb_id = Some(2);
        s.title = Some("Dark".into());
        s.year = Some(2017);
        s.episodes[0].title = Some("Secrets".into());
        s.episodes[1].title = Some("Lies".into());

        // option par défaut : pas de dossier créé, le fichier est renommé sur place
        let inplace = plan_movie(alien, &films, &st).unwrap();
        assert_eq!(inplace.changes[0].to, "Alien (1979).mkv");
        let inplace = plan_movie(matrix, &films, &st).unwrap();
        assert!(inplace.changes[0].to.starts_with("matrix.1999.1080p"), "{:?}", inplace.changes);
        st.movie_create_folder = true;

        let plans: Vec<Plan> = vec![
            plan_movie(matrix, &films, &st).unwrap(),
            plan_movie(alien, &films, &st).unwrap(),
            plan_tv(&shows[0], &tv, &st).unwrap(),
        ];
        assert!(plans.iter().all(|p| p.conflict.is_none()), "{plans:#?}");
        let (moves, errors, ok) = apply(&plans);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(ok.len(), 3);
        assert!(films.join("The Matrix (1999)/The Matrix (1999).mkv").exists());
        assert!(films.join("The Matrix (1999)/The Matrix (1999).fr.srt").exists());
        assert!(films.join("The Matrix (1999)/poster.jpg").exists());
        assert!(films.join("Alien (1979)/Alien (1979).mkv").exists());
        // l'autre film qui commence pareil n'a pas été embarqué
        assert!(films.join("Alien.Romulus.2024.mkv").exists());
        assert!(tv.join("Dark (2017)/Season 01/Dark - S01E01 - Secrets.mkv").exists());
        assert!(tv.join("Dark (2017)/Season 01/Dark - S01E01 - Secrets.fr.srt").exists());
        assert!(tv.join("Dark (2017)/Season 01/Dark - S01E02 - Lies.mkv").exists());
        assert!(!tv.join("Dark (2017)/S1").exists(), "ancien dossier de saison vide supprimé");
        assert_eq!(
            map_path(&shows[0].episodes[0].path, &moves).to_lowercase(),
            tv.join("Dark (2017)").join("Season 01").join("Dark - S01E01 - Secrets.mkv").to_string_lossy().to_lowercase()
        );

        let (_, uerr, rem) = undo(&moves);
        assert!(uerr.is_empty() && rem.is_empty(), "{uerr:?}");
        assert!(!films.join("The Matrix (1999)").exists(), "dossier créé par le renommage supprimé à l'annulation");
        assert!(films.join("matrix.1999.1080p/The.Matrix.1999.1080p.mkv").exists());
        assert!(films.join("Alien.1979.mkv").exists());
        assert!(tv.join("dark/S1/Dark.S01E01.720p.fr.srt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn never_overwrites() {
        use crate::models::{Kind, Library};
        use crate::scanner::scan_library;
        use std::collections::HashMap;
        use std::fs;
        let root = std::env::temp_dir().join(format!("mm-ow-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        // deux versions du même film, plus un « Cars 2 » dont les fichiers ne doivent pas suivre « Cars »
        fs::write(root.join("Alien.1979.720p.mkv"), b"720").unwrap();
        fs::write(root.join("Alien.1979.1080p.mkv"), b"1080").unwrap();
        fs::write(root.join("Cars.mkv"), b"c").unwrap();
        fs::write(root.join("Cars.2.mkv"), b"c2").unwrap();
        fs::write(root.join("Cars.2.fr.srt"), b"s2").unwrap();
        let lib = Library { id: "l".into(), path: root.to_string_lossy().into(), kind: Kind::Movie, inbox: None };
        let mut items = scan_library(&lib, &HashMap::new());
        for it in items.iter_mut() {
            it.tmdb_id = Some(1);
            it.title = Some(if it.guess_title.starts_with("Cars") && it.path.contains("Cars.2") { "Cars 2".into() } else { it.guess_title.clone() });
            it.year = Some(if it.guess_title.starts_with("Alien") { 1979 } else { 2006 });
        }
        let st = Settings::default();
        let plans: Vec<Plan> = items.iter().filter_map(|i| plan_movie(i, &root, &st)).collect();
        // « Cars » n'embarque pas les fichiers de « Cars.2 »
        let cars = plans.iter().find(|p| p.ops.iter().any(|o| matches!(o, Op::Move { from, .. } if from.ends_with("Cars.mkv")))).unwrap();
        assert!(!cars.ops.iter().any(|o| matches!(o, Op::Move { from, .. } if from.contains("Cars.2"))), "{cars:#?}");
        let (_, errors, _) = apply(&plans);
        // une seule version d'Alien renommée, l'autre ignorée : aucun fichier perdu
        assert_eq!(errors.len(), 1, "{errors:?}");
        let n = fs::read_dir(&root).unwrap().count();
        assert_eq!(n, 5, "aucun fichier écrasé");
        assert!(root.join("Alien (1979).mkv").exists());
        assert!(root.join("Cars 2 (2006).fr.srt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn quality_in_name_is_stable() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("mm-q-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let st = Settings { movie_file_template: "{title} ({year}) - {quality}".into(), ..Default::default() };
        let mk = |file: &str| {
            fs::write(root.join(file), b"x").unwrap();
            MediaItem {
                kind: Kind::Movie, tmdb_id: Some(1), title: Some("Heat".into()), year: Some(1995),
                path: root.join(file).to_string_lossy().into(),
                media: Some(crate::media::MediaInfo { resolution: "1080p".into(), ..Default::default() }),
                ..Default::default()
            }
        };
        let p = plan_movie(&mk("heat.1995.1080p.BluRay.x264.mkv"), &root, &st).unwrap();
        assert!(p.changes[0].to.ends_with("Heat (1995) - 1080p BluRay.mkv"), "{:?}", p.changes);
        // une fois renommé, plus rien à faire
        assert!(plan_movie(&mk("Heat (1995) - 1080p BluRay.mkv"), &root, &st).is_none());
        // source inconnue : seulement la définition, et pas de tiret en trop
        let p = plan_movie(&mk("heat.mkv"), &root, &st).unwrap();
        assert!(p.changes[0].to.ends_with("Heat (1995) - 1080p.mkv"), "{:?}", p.changes);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn series_file_in_movies_is_not_renamed() {
        let item = MediaItem { tmdb_id: Some(188), tmdb_kind: Some(Kind::Tv), title: Some("Les Animaux du Bois de Quat'sous".into()), year: Some(1993),
            path: r"Y:\Films enfants\Famille\Quat'sous\Les animaux - Amis ou ennemis.mkv".into(), ..Default::default() };
        assert!(plan_movie(&item, Path::new(r"Y:\Films enfants"), &Settings::default()).is_none());
    }

    #[test]
    fn duplicate_episode_does_not_block_series() {
        use crate::models::{Episode, Kind};
        let root = std::env::temp_dir().join(format!("mm-dup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let s4 = root.join("The 100").join("Saison 04");
        std::fs::create_dir_all(&s4).unwrap();
        for f in ["The 100 - S04E05.avi", "The 100 - S04E06.avi", "The 100 - S04E06.mkv"] {
            std::fs::write(s4.join(f), b"x").unwrap();
        }
        let ep = |f: &str, n: u32| Episode { path: s4.join(f).to_string_lossy().into(), season: 4, episode: n, title: Some(format!("T{n}")), ..Default::default() };
        let item = MediaItem {
            kind: Kind::Tv,
            tmdb_id: Some(1),
            title: Some("Les 100".into()),
            year: Some(2014),
            path: root.join("The 100").to_string_lossy().into(),
            episodes: vec![ep("The 100 - S04E05.avi", 5), ep("The 100 - S04E06.avi", 6), ep("The 100 - S04E06.mkv", 6)],
            ..Default::default()
        };
        let plan = plan_tv(&item, &root, &Settings::default()).unwrap();
        assert!(plan.conflict.is_none(), "{plan:#?}");
        assert_eq!(plan.warnings.len(), 1);
        assert!(plan.ops.iter().any(|o| matches!(o, Op::Move { from, .. } if from.ends_with("S04E05.avi"))));
        assert!(!plan.ops.iter().any(|o| matches!(o, Op::Move { from, .. } if from.contains("S04E06"))));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn mapping() {
        let m = vec![(r"C:\TV\Old".to_string(), r"C:\TV\New".to_string())];
        assert_eq!(map_path(r"C:\TV\Old\S1\a.mkv", &m), r"C:\TV\New\S1\a.mkv");
        assert_eq!(map_path(r"C:\TV\Older\a.mkv", &m), r"C:\TV\Older\a.mkv");
        // casse différente, et lettres dont la minuscule n'a pas la même longueur : pas de panique
        assert_eq!(map_path(r"c:\tv\old\a.mkv", &m), r"C:\TV\New\a.mkv");
        let k = vec![("C:\\\u{212A}elvin".to_string(), r"C:\K2".to_string())];
        assert_eq!(map_path("C:\\kelvin\\é.mkv", &k), "C:\\kelvin\\é.mkv");
        assert_eq!(map_path("C:\\\u{212A}elvin\\é.mkv", &k), "C:\\K2\\é.mkv");
    }

    #[test]
    fn failed_plan_is_rolled_back() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("mm-rb-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("Film.fr.srt"), b"s").unwrap();
        let s = |p: &str| root.join(p).to_string_lossy().to_string();
        // le sous-titre part, puis la vidéo (absente) échoue : le sous-titre doit revenir
        let plan = Plan {
            item_id: "x".into(), title: "Film".into(), kind: Kind::Movie, changes: vec![],
            ops: vec![
                Op::Move { from: s("Film.fr.srt"), to: s("Film (2000)/Film (2000).fr.srt") },
                Op::Move { from: s("Film.mkv"), to: s("Film (2000)/Film (2000).mkv") },
            ],
            conflict: None, new_item_path: None, warnings: vec![],
        };
        let (moves, errors, ok) = apply(&[plan]);
        assert!(ok.is_empty() && moves.is_empty(), "{moves:?}");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(root.join("Film.fr.srt").exists(), "sous-titre remis à sa place");
        assert!(!root.join("Film (2000)/Film (2000).fr.srt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn folder_into_itself_is_a_conflict() {
        let mut plan = Plan {
            item_id: "x".into(), title: "Film".into(), kind: Kind::Movie, changes: vec![],
            ops: vec![Op::Move { from: r"Z:\mm-none\Film".into(), to: r"Z:\mm-none\film\Film (2000)".into() }],
            conflict: None, new_item_path: None, warnings: vec![],
        };
        check_conflicts(&mut plan);
        assert!(plan.conflict.is_some());
        assert!(!is_inside(Path::new(r"Z:\Films\Film 2"), Path::new(r"Z:\Films\Film")));
    }

    #[test]
    fn series_at_library_root_never_moves_the_root() {
        use crate::models::Episode;
        let root = std::env::temp_dir().join(format!("mm-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("S01E01.mkv"), b"x").unwrap();
        let item = MediaItem {
            kind: Kind::Tv, tmdb_id: Some(1), title: Some("Dark".into()), year: Some(2017),
            path: root.to_string_lossy().into(),
            episodes: vec![Episode { path: root.join("S01E01.mkv").to_string_lossy().into(), season: 1, episode: 1, ..Default::default() }],
            ..Default::default()
        };
        let plan = plan_tv(&item, &root, &Settings::default()).unwrap();
        assert!(!plan.ops.iter().any(|o| matches!(o, Op::Move { from, .. } if same_path(Path::new(from), &root))), "{plan:#?}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod cancel_tests {
    use super::*;

    /// Arrêt demandé : les plans pas encore commencés ne sont pas faits, rien ne bouge.
    #[test]
    fn stopped_move_does_nothing_more() {
        let root = std::env::temp_dir().join(format!("mm-rn-cancel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Drame")).unwrap();
        std::fs::write(root.join("a.mkv"), b"a").unwrap();
        let mv = |f: &str, t: &str| Op::Move { from: root.join(f).to_string_lossy().into(), to: root.join(t).to_string_lossy().into() };
        let plan = Plan { item_id: "a".into(), title: "A".into(), kind: Kind::Movie, changes: vec![], ops: vec![mv("a.mkv", "Drame/a.mkv")], conflict: None, new_item_path: None, warnings: vec![] };
        let cancel = std::sync::atomic::AtomicBool::new(true);
        let ctl = MoveCtl { cancel: Some(&cancel), progress: None };
        let (done, errors, ok) = apply_ctl(std::slice::from_ref(&plan), &ctl, &|_| {});
        assert!(done.is_empty() && ok.is_empty());
        assert_eq!(errors.len(), 1);
        assert!(root.join("a.mkv").exists());
        // sans arrêt : même disque, simple renommage
        let titles = std::sync::Mutex::new(vec![]);
        let (done, errors, ok) = apply_ctl(&[plan], &MoveCtl::default(), &|p| titles.lock().unwrap().push(p.title.clone()));
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((done.len(), ok.len()), (1, 1));
        assert_eq!(*titles.lock().unwrap(), vec!["A".to_string()]);
        assert!(root.join("Drame").join("a.mkv").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
