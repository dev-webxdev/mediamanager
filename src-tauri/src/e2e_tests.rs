//! Scénarios de bout en bout sur une FAUSSE bibliothèque créée dans un dossier temporaire :
//! scan, plans de renommage, renommage + annulation, scan rapide, doublons, corbeille,
//! rangement par genre et par saga, interruption en plein renommage.
//! Aucun accès réseau (les infos TMDB sont posées à la main) ; jamais le vrai NAS ni le vrai dossier de l'appli.
use crate::media::MediaInfo;
use crate::models::{Kind, Library, MediaItem, Settings};
use crate::rename::{self, Op, Plan};
use crate::scanner::{self, DirMemo};
use crate::state::AppState;
use crate::util::LockExt;
use crate::{duplicates, history, sagas, trash};
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

// ───────────────────────── Bac à sable ─────────────────────────

struct Sandbox {
    base: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("mm-e2e-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        Self { base }
    }
    fn films(&self) -> PathBuf {
        self.base.join("Films")
    }
    fn kids(&self) -> PathBuf {
        self.films().join("Kids")
    }
    fn series(&self) -> PathBuf {
        self.base.join("Séries")
    }
    /// dossier de données de l'appli (history.json, library.json) : hors des comparaisons
    fn data(&self) -> PathBuf {
        self.base.join("appdata")
    }
    fn libs(&self) -> Vec<Library> {
        vec![
            Library { id: "films".into(), path: self.films().to_string_lossy().into(), kind: Kind::Movie, inbox: None },
            Library { id: "kids".into(), path: self.kids().to_string_lossy().into(), kind: Kind::Movie, inbox: None },
            Library { id: "series".into(), path: self.series().to_string_lossy().into(), kind: Kind::Tv, inbox: None },
        ]
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// Petit fichier factice ; contenu différent selon le nom (comparaison octet par octet possible).
fn put(p: &Path, size: usize) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let seed = p.file_name().unwrap().to_string_lossy().chars().map(|c| c as u32).sum::<u32>() as u8;
    let data: Vec<u8> = (0..size).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect();
    std::fs::write(p, data).unwrap();
}

/// Arborescence : chemin relatif → (taille, empreinte du contenu). Dossiers : « chemin/ ».
type Tree = BTreeMap<String, (u64, u64)>;

fn snapshot(root: &Path) -> Tree {
    fn walk(dir: &Path, root: &Path, out: &mut Tree) {
        for e in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap()) {
            let p = e.path();
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if rel == "appdata" {
                continue;
            }
            if e.file_type().unwrap().is_dir() {
                out.insert(format!("{rel}/"), (0, 0));
                walk(&p, root, out);
            } else {
                let bytes = std::fs::read(&p).unwrap();
                let mut h = std::collections::hash_map::DefaultHasher::new();
                bytes.hash(&mut h);
                out.insert(rel, (bytes.len() as u64, h.finish()));
            }
        }
    }
    let mut out = Tree::new();
    walk(root, root, &mut out);
    out
}

fn diff(a: &Tree, b: &Tree) -> Vec<String> {
    let mut d = vec![];
    for (k, v) in a {
        match b.get(k) {
            None => d.push(format!("disparu : {k}")),
            Some(w) if w != v => d.push(format!("modifié : {k}")),
            _ => {}
        }
    }
    for k in b.keys().filter(|k| !a.contains_key(*k)) {
        d.push(format!("apparu : {k}"));
    }
    d
}

fn assert_same(before: &Tree, after: &Tree, ctx: &str) {
    let d = diff(before, after);
    assert!(d.is_empty(), "{ctx} : l'arborescence a changé :\n{}", d.join("\n"));
}

// ───────────────────────── Fausse bibliothèque ─────────────────────────

fn build(sb: &Sandbox) {
    let f = sb.films();
    // films mal nommés, en vrac à la racine
    put(&f.join("Amelie.2001.FRENCH.1080p.BluRay.x264.mkv"), 5_000);
    put(&f.join("Amelie.2001.FRENCH.1080p.BluRay.x264.fr.srt"), 300);
    put(&f.join("the.french.dispatch.2021.multi.2160p.mkv"), 6_000);
    put(&f.join("Blade.Runner.2049.2017.mkv"), 7_000);
    put(&f.join("Blade.Runner.2049.2017.sample.mkv"), 400); // extrait : ignoré
    put(&f.join("Le Seigneur des anneaux - Le Retour du roi (2003).mkv"), 7_100);
    put(&f.join("Mission.Impossible.1996.mkv"), 5_100);
    put(&f.join("What.If.2013.720p.mkv"), 4_000);
    put(&f.join("Les.Mise\u{301}rables.2012.mkv"), 5_200); // accent décomposé (NFD)
    put(&f.join("...And.Justice.for.All.1979.mkv"), 4_100);
    put(&f.join("Con.mkv"), 3_100); // nom réservé par Windows une fois rendu
    // film déjà rangé, avec ses fichiers
    let heat = f.join("Heat (1995)");
    put(&heat.join("Heat (1995).mkv"), 8_000);
    for (n, s) in [("Heat (1995).nfo", 200), ("Heat (1995)-poster.jpg", 900), ("Heat (1995).fr.srt", 300), ("Heat (1995).english.srt", 310), ("Heat (1995)-trailer.mp4", 1_500)] {
        put(&heat.join(n), s);
    }
    put(&heat.join("Extras").join("Making of.mkv"), 2_000); // bonus : ignoré
    // dossier NFC, fichiers NFD
    let diner = f.join("Le Dîner de cons (1998)");
    put(&diner.join("Le Di\u{302}ner de cons (1998).mkv"), 4_200);
    put(&diner.join("Le Di\u{302}ner de cons (1998).nfo"), 150);
    // le même film en deux qualités, dans deux dossiers
    put(&f.join("Inception (2010) 720p").join("Inception.2010.720p.WEBRip.mkv"), 3_000);
    put(&f.join("Inception (2010) 720p").join("Inception.2010.720p.WEBRip.nfo"), 120);
    put(&f.join("Inception.2010.1080p.BluRay").join("Inception.2010.1080p.BluRay.mkv"), 9_000);
    put(&f.join("Inception.2010.1080p.BluRay").join("Inception.2010.1080p.BluRay-poster.jpg"), 800);
    // dossiers de genre
    put(&f.join("Action").join("Die Hard (1988)").join("Die Hard (1988).mkv"), 6_100);
    std::fs::create_dir_all(f.join("Comédie")).unwrap();
    std::fs::create_dir_all(f.join("Science-Fiction")).unwrap();
    // saga éparpillée : un film rangé seul dans son dossier (images génériques), l'autre à la racine
    let lotr1 = f.join("Aventure").join("La Communauté de l'anneau (2001)");
    put(&lotr1.join("La Communauté de l'anneau (2001).mkv"), 7_200);
    put(&lotr1.join("poster.jpg"), 700);
    put(&lotr1.join("fanart.jpg"), 750);
    // bibliothèque imbriquée (Films\Kids est aussi une bibliothèque)
    put(&sb.kids().join("Toy.Story.1995.mkv"), 3_300);
    put(&sb.kids().join("Cars.2006.mkv"), 3_400);
    put(&sb.kids().join("poster.jpg"), 500);

    let s = sb.series();
    let bb = s.join("Breaking Bad");
    put(&bb.join("Season 01").join("Breaking.Bad.S01E01.mkv"), 4_000);
    put(&bb.join("Season 01").join("Breaking.Bad.S01E01.fr.srt"), 250);
    put(&bb.join("Season 01").join("Breaking.Bad.S01E02.mkv"), 4_100);
    put(&bb.join("Season 01").join("Breaking.Bad.S01E03-04.mkv"), 8_000);
    put(&bb.join("Extras").join("Breaking.Bad.Gag.Reel.mkv"), 1_000);
    put(&bb.join("tvshow.nfo"), 100);
    put(&bb.join("poster.jpg"), 600);
    let mr = s.join("Mr. Robot (2015)");
    put(&mr.join("Season 1").join("Mr.Robot.S01E01.mkv"), 4_300);
    put(&mr.join("Season 1").join("Mr.Robot.S01E02.mkv"), 4_400);
    let tpb = s.join("Trailer Park Boys");
    put(&tpb.join("Trailer.Park.Boys.S01E01.mkv"), 3_500);
    put(&tpb.join("Trailer.Park.Boys.S01E02.mkv"), 3_600);
    put(&tpb.join("Trailer.Park.Boys.S01E02.sample.mkv"), 300);
    put(&tpb.join("Trailer.Park.Boys.S01E03.mkv"), 3_700);
    put(&tpb.join("Trailer.Park.Boys.S01E03.avi"), 2_000);
    let fr = s.join("Frieren");
    for n in 1..=3usize {
        put(&fr.join(format!("[SubsPlease] Frieren - {n:02} (1080p) [ABCD1234].mkv")), 3_000 + n * 10);
    }
    // hors de toute bibliothèque : ne doit jamais bouger
    put(&sb.base.join("Ailleurs").join("Ne pas toucher.mkv"), 1_234);
}

struct M {
    key: &'static str,
    id: u64,
    title: &'static str,
    year: Option<u32>,
    genres: &'static [&'static str],
    saga: Option<(u64, &'static str)>,
}

const LOTR: Option<(u64, &str)> = Some((119, "Le Seigneur des anneaux - Saga"));

const MOVIES: &[M] = &[
    M { key: "amelie", id: 194, title: "Le Fabuleux Destin d'Amélie Poulain", year: Some(2001), genres: &["Comédie", "Romance"], saga: None },
    M { key: "french.dispatch", id: 542178, title: "The French Dispatch", year: Some(2021), genres: &["Comédie", "Drame"], saga: None },
    M { key: "blade.runner", id: 335984, title: "Blade Runner 2049", year: Some(2017), genres: &["Science-Fiction", "Drame"], saga: None },
    M { key: "retour du roi", id: 122, title: "Le Seigneur des anneaux : Le Retour du roi", year: Some(2003), genres: &["Aventure", "Fantastique"], saga: LOTR },
    M { key: "communauté", id: 120, title: "Le Seigneur des anneaux : La Communauté de l'anneau", year: Some(2001), genres: &["Aventure", "Fantastique"], saga: LOTR },
    M { key: "mission.impossible", id: 954, title: "Mission: Impossible", year: Some(1996), genres: &["Action", "Aventure"], saga: None },
    M { key: "what.if", id: 212716, title: "What If…?", year: Some(2013), genres: &["Comédie", "Romance"], saga: None },
    M { key: "mise", id: 82695, title: "Les Misérables", year: Some(2012), genres: &["Drame"], saga: None },
    M { key: "justice", id: 17443, title: "...And Justice for All", year: Some(1979), genres: &["Drame", "Crime"], saga: None },
    M { key: "con.mkv", id: 99999, title: "Con", year: None, genres: &["Drame"], saga: None },
    M { key: "heat (1995)", id: 949, title: "Heat", year: Some(1995), genres: &["Action", "Crime"], saga: None },
    M { key: "ner de cons", id: 9421, title: "Le Dîner de cons", year: Some(1998), genres: &["Comédie"], saga: None },
    M { key: "inception", id: 27205, title: "Inception", year: Some(2010), genres: &["Action", "Science-Fiction"], saga: None },
    M { key: "die hard", id: 562, title: "Die Hard", year: Some(1988), genres: &["Action"], saga: None },
    M { key: "toy.story", id: 862, title: "Toy Story", year: Some(1995), genres: &["Animation", "Familial"], saga: None },
    M { key: "cars.2006", id: 920, title: "Cars", year: Some(2006), genres: &["Animation", "Familial"], saga: None },
];

fn long_title() -> String {
    "A Killing Magic: the Spell That Pierces Everything ".repeat(8)
}

/// Infos « TMDB » posées à la main (aucun appel réseau).
fn identify(items: &mut [MediaItem]) {
    for it in items.iter_mut() {
        let name = Path::new(&it.path).file_name().unwrap().to_string_lossy().to_lowercase();
        match it.kind {
            Kind::Movie => {
                let hits: Vec<&M> = MOVIES.iter().filter(|m| name.contains(m.key)).collect();
                assert_eq!(hits.len(), 1, "identification de {name}");
                let m = hits[0];
                it.tmdb_id = Some(m.id);
                it.confidence = 1.0;
                it.title = Some(m.title.into());
                it.year = m.year;
                it.genres = m.genres.iter().map(|g| g.to_string()).collect();
                it.collection_checked = true;
                if let Some((cid, cname)) = m.saga {
                    it.collection_id = Some(cid);
                    it.collection_name = Some(cname.into());
                }
                let res = ["2160p", "1080p", "720p"].iter().find(|r| name.contains(*r)).map(|r| if *r == "2160p" { "4K" } else { r });
                if let Some(r) = res {
                    it.media = Some(MediaInfo { resolution: r.to_string(), ..Default::default() });
                }
            }
            Kind::Tv => {
                let (id, title, year, eps): (u64, &str, u32, Vec<(u32, u32, String)>) = match name.as_str() {
                    "breaking bad" => (
                        1396,
                        "Breaking Bad",
                        2008,
                        vec![(1, 1, "Pilot".into()), (1, 2, "Cat's in the Bag...".into()), (1, 3, "...And the Bag's in the River / Cancer Man".into())],
                    ),
                    "mr. robot (2015)" => (62560, "Mr. Robot", 2015, vec![(1, 1, "eps1.0_hellofriend.mov".into()), (1, 2, "eps1.1_ones-and-zer0es.mpeg".into())]),
                    "trailer park boys" => (
                        1395,
                        "Trailer Park Boys",
                        2001,
                        vec![(1, 1, "Take Your Little Gun and Get Out of My Trailer Park".into()), (1, 2, "Freedom 35 or Bust".into()), (1, 3, "Is Mr. Lahey Drunk?".into())],
                    ),
                    "frieren" => (209867, "Frieren", 2023, vec![(1, 1, "The Journey's End".into()), (1, 2, "It Didn't Have to Be Magic...".into()), (1, 3, long_title())]),
                    other => panic!("série inattendue : {other}"),
                };
                it.tmdb_id = Some(id);
                it.confidence = 1.0;
                it.title = Some(title.into());
                it.year = Some(year);
                for e in it.episodes.iter_mut() {
                    e.title = eps.iter().find(|(s, n, _)| *s == e.season && *n == e.episode).map(|x| x.2.clone());
                }
            }
        }
    }
}

fn scan_all(libs: &[Library]) -> Vec<MediaItem> {
    libs.iter().flat_map(|l| scanner::scan_library(l, &HashMap::new())).collect()
}

/// État de l'appli sur un dossier de données temporaire, bibliothèque scannée et identifiée.
fn load_state(sb: &Sandbox, st: Settings) -> AppState {
    let state = AppState::load(sb.data());
    let libs = sb.libs();
    let mut items = scan_all(&libs);
    identify(&mut items);
    {
        let mut d = state.data.locked();
        d.settings = st;
        d.libraries = libs;
        d.items = items;
    }
    // comme l'appli : l'enregistrement tient à jour les racines des bibliothèques (bibliothèques imbriquées)
    state.save();
    state
}

fn roots_of(state: &AppState) -> HashMap<String, PathBuf> {
    state.libraries().into_iter().map(|l| (l.id, PathBuf::from(l.path))).collect()
}

/// Comme la commande preview_rename (sans les titres d'épisodes TMDB, déjà posés).
fn rename_plans(state: &AppState) -> Vec<Plan> {
    let roots = roots_of(state);
    let snap = state.snapshot();
    snap.items
        .iter()
        .filter_map(|i| {
            let root = roots.get(&i.library_id)?;
            match i.kind {
                Kind::Movie => rename::plan_movie(i, root, &snap.settings),
                Kind::Tv => rename::plan_tv(i, root, &snap.settings),
            }
        })
        .collect()
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tauri::async_runtime::block_on(f)
}

// ───────────────────────── Noms valides sous Windows ─────────────────────────

const RESERVED: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4",
    "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

fn check_name(c: &str) -> Result<(), String> {
    if c.is_empty() {
        return Err("nom vide".into());
    }
    if let Some(bad) = c.chars().find(|ch| "<>:\"/\\|?*".contains(*ch) || ch.is_control()) {
        return Err(format!("{c:?} contient {bad:?}"));
    }
    if c.starts_with('.') || c.starts_with(' ') || c.ends_with('.') || c.ends_with(' ') {
        return Err(format!("{c:?} commence ou finit par un point / une espace"));
    }
    let base = c.split('.').next().unwrap_or("").trim_end().to_lowercase();
    if RESERVED.contains(&base.as_str()) {
        return Err(format!("{c:?} est un nom réservé"));
    }
    if c.encode_utf16().count() > 255 {
        return Err(format!("{c:?} dépasse 255 caractères"));
    }
    Ok(())
}

/// Destination valide et DANS la bibliothèque.
fn check_target(p: &str, root: &Path) -> Result<(), String> {
    let p = Path::new(p);
    let rel = p.strip_prefix(root).map_err(|_| format!("{} est hors de {}", p.display(), root.display()))?;
    if rel.as_os_str().is_empty() {
        return Err(format!("{} : la racine elle-même", p.display()));
    }
    for c in rel.components() {
        match c {
            Component::Normal(s) => check_name(&s.to_string_lossy()).map_err(|e| format!("{} : {e}", p.display()))?,
            _ => return Err(format!("{} : composant suspect", p.display())),
        }
    }
    Ok(())
}

fn find<'a>(items: &'a [MediaItem], lib: &str, needle: &str) -> &'a MediaItem {
    items
        .iter()
        .find(|i| i.library_id == lib && i.path.to_lowercase().contains(&needle.to_lowercase()))
        .unwrap_or_else(|| panic!("{needle} introuvable dans {lib}"))
}

fn rel_set(items: &[MediaItem], lib: &str, root: &Path) -> Vec<String> {
    let mut v: Vec<String> =
        items.iter().filter(|i| i.library_id == lib).map(|i| Path::new(&i.path).strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/")).collect();
    v.sort();
    v
}

// ───────────────────────── Scénarios ─────────────────────────

#[test]
fn full_scan_finds_exactly_the_library() {
    let sb = Sandbox::new("scan");
    build(&sb);
    let before = snapshot(&sb.base);
    let items = scan_all(&sb.libs());
    assert_same(&before, &snapshot(&sb.base), "le scan ne modifie rien");

    // films : extraits, bonus et bande-annonce exclus ; la bibliothèque imbriquée est vue aussi depuis Films
    let mut expected_films = vec![
        "...And.Justice.for.All.1979.mkv",
        "Action/Die Hard (1988)/Die Hard (1988).mkv",
        "Amelie.2001.FRENCH.1080p.BluRay.x264.mkv",
        "Aventure/La Communauté de l'anneau (2001)/La Communauté de l'anneau (2001).mkv",
        "Blade.Runner.2049.2017.mkv",
        "Con.mkv",
        "Heat (1995)/Heat (1995).mkv",
        "Inception (2010) 720p/Inception.2010.720p.WEBRip.mkv",
        "Inception.2010.1080p.BluRay/Inception.2010.1080p.BluRay.mkv",
        "Kids/Cars.2006.mkv",
        "Kids/Toy.Story.1995.mkv",
        "Le Dîner de cons (1998)/Le Di\u{302}ner de cons (1998).mkv",
        "Le Seigneur des anneaux - Le Retour du roi (2003).mkv",
        "Les.Mise\u{301}rables.2012.mkv",
        "Mission.Impossible.1996.mkv",
        "What.If.2013.720p.mkv",
        "the.french.dispatch.2021.multi.2160p.mkv",
    ];
    expected_films.sort();
    assert_eq!(rel_set(&items, "films", &sb.films()), expected_films);
    assert_eq!(rel_set(&items, "kids", &sb.kids()), vec!["Cars.2006.mkv", "Toy.Story.1995.mkv"]);
    assert!(items.iter().all(|i| !i.path.contains("sample") && !i.path.contains("Extras") && !i.path.contains("trailer")));

    // titres et années devinés
    let guess = |needle: &str| {
        let i = find(&items, "films", needle);
        (i.guess_title.to_lowercase(), i.guess_year)
    };
    assert_eq!(guess("Amelie"), ("amelie".into(), Some(2001)));
    assert_eq!(guess("french.dispatch"), ("the french dispatch".into(), Some(2021)));
    assert_eq!(guess("Blade.Runner"), ("blade runner 2049".into(), Some(2017)));
    assert_eq!(guess("Retour du roi"), ("le seigneur des anneaux - le retour du roi".into(), Some(2003)));
    assert_eq!(guess("Mission"), ("mission impossible".into(), Some(1996)));
    assert_eq!(guess("Heat (1995)").1, Some(1995));
    assert!(guess("Justice").0.contains("and justice for all"), "{:?}", guess("Justice"));

    // la bande-annonce et les sous-titres de Heat sont vus comme des fichiers du film, pas des vidéos
    let heat = find(&items, "films", "Heat (1995)");
    assert!(heat.status.nfo && heat.status.poster && heat.status.subtitles && heat.status.trailer, "{:?}", heat.status);

    // séries
    let shows: Vec<&MediaItem> = items.iter().filter(|i| i.library_id == "series").collect();
    let mut names: Vec<String> = shows.iter().map(|s| Path::new(&s.path).file_name().unwrap().to_string_lossy().to_string()).collect();
    names.sort();
    assert_eq!(names, vec!["Breaking Bad", "Frieren", "Mr. Robot (2015)", "Trailer Park Boys"]);
    let eps = |n: &str| -> Vec<(u32, u32, Option<u32>, String)> {
        find(&items, "series", n).episodes.iter().map(|e| (e.season, e.episode, e.episode_end, Path::new(&e.path).file_name().unwrap().to_string_lossy().to_string())).collect()
    };
    assert_eq!(
        eps("Breaking Bad"),
        vec![
            (1, 1, None, "Breaking.Bad.S01E01.mkv".into()),
            (1, 2, None, "Breaking.Bad.S01E02.mkv".into()),
            (1, 3, Some(4), "Breaking.Bad.S01E03-04.mkv".into())
        ]
    );
    assert_eq!(eps("Mr. Robot").len(), 2);
    let tpb = eps("Trailer Park Boys");
    assert_eq!(tpb.len(), 4, "{tpb:?}");
    assert_eq!(tpb.iter().filter(|e| e.1 == 3).count(), 2, "épisode en double (.mkv et .avi)");
    assert!(tpb.iter().all(|e| !e.3.contains("sample")));
    let frieren = find(&items, "series", "Frieren");
    assert_eq!(frieren.guess_title, "Frieren");
    assert_eq!(frieren.episodes.iter().map(|e| (e.season, e.episode)).collect::<Vec<_>>(), vec![(1, 1), (1, 2), (1, 3)]);
    assert!(frieren.episodes.iter().all(|e| e.file_number.is_some()), "numérotation absolue (saison supposée)");
    assert_eq!(find(&items, "series", "Mr. Robot").guess_title.to_lowercase().replace('.', ""), "mr robot");
    assert_eq!(items.len(), 17 + 2 + 4);
}

#[test]
fn rename_plans_give_valid_windows_names_inside_the_library() {
    let sb = Sandbox::new("plans");
    build(&sb);
    for create_folder in [false, true] {
        let state = load_state(&sb, Settings { movie_create_folder: create_folder, ..Default::default() });
        let roots = roots_of(&state);
        let plans = rename_plans(&state);
        assert!(!plans.is_empty());
        let items = state.snapshot().items;
        for p in &plans {
            let item = items.iter().find(|i| i.id == p.item_id).unwrap();
            let root = &roots[&item.library_id];
            for op in &p.ops {
                match op {
                    Op::Move { from, to } => {
                        assert!(Path::new(from).starts_with(root), "source hors bibliothèque : {from}");
                        check_target(to, root).unwrap_or_else(|e| panic!("{} : {e}", p.title));
                        // jamais la racine d'une bibliothèque déplacée
                        assert!(!roots.values().any(|r| scanner::same_path(Path::new(from), r)), "racine déplacée : {from}");
                    }
                    Op::RemoveDirIfEmpty { path } => {
                        assert!(Path::new(path).starts_with(root) && !scanner::same_path(Path::new(path), root), "{path}")
                    }
                }
            }
            assert!(p.conflict.is_none(), "{} : {:?}", p.title, p.conflict);
        }
        let plan_of = |needle: &str| plans.iter().find(|p| p.ops.iter().any(|o| matches!(o, Op::Move { from, .. } if from.contains(needle))));
        let targets = |needle: &str| -> Vec<String> {
            plan_of(needle)
                .unwrap_or_else(|| panic!("pas de plan pour {needle}"))
                .ops
                .iter()
                .filter_map(|o| if let Op::Move { to, .. } = o { Some(Path::new(to).file_name().unwrap().to_string_lossy().to_string()) } else { None })
                .collect()
        };
        // les sous-titres suivent la vidéo
        let mut amelie = targets("Amelie");
        amelie.sort();
        assert_eq!(amelie[0..2], ["Le Fabuleux Destin d'Amélie Poulain (2001).fr.srt", "Le Fabuleux Destin d'Amélie Poulain (2001).mkv"]);
        assert!(targets("Mission.Impossible").contains(&"Mission - Impossible (1996).mkv".to_string()));
        assert!(targets("What.If").contains(&"What If… (2013).mkv".to_string()));
        assert!(targets("Justice").contains(&"And Justice for All (1979).mkv".to_string()));
        assert!(targets("Con.mkv").contains(&"Con_.mkv".to_string()));
        assert!(targets("Mise\u{301}rables").contains(&"Les Misérables (2012).mkv".to_string()));
        // l'extrait ne suit pas « Blade Runner »
        assert!(!plan_of("Blade.Runner").unwrap().ops.iter().any(|o| matches!(o, Op::Move { from, .. } if from.contains("sample"))));
        // déjà bien nommés : rien à faire
        assert!(plan_of("Heat (1995)").is_none());
        if !create_folder {
            assert!(plan_of("Le Retour du roi").is_none(), "« : » rendu en « - » : nom déjà correct");
        }
        // séries : sous-titre avec son épisode, double épisode, titre trop long coupé, doublon laissé de côté
        let bb = targets("Breaking.Bad.S01E01");
        assert!(bb.contains(&"Breaking Bad - S01E01 - Pilot.fr.srt".to_string()), "{bb:?}");
        assert!(bb.contains(&"Breaking Bad - S01E02 - Cat's in the Bag.mkv".to_string()), "{bb:?}");
        assert!(bb.iter().any(|n| n.starts_with("Breaking Bad - S01E03-E04 - ")), "{bb:?}");
        let fr = targets("Frieren");
        assert!(fr.iter().any(|n| n.starts_with("Frieren - S01E03 - A Killing Magic - ") && n.encode_utf16().count() <= 190), "{fr:?}");
        let tpb = plan_of("Trailer.Park.Boys.S01E01").unwrap();
        assert_eq!(tpb.warnings.len(), 1, "{:?}", tpb.warnings);
        assert!(!tpb.ops.iter().any(|o| matches!(o, Op::Move { from, .. } if from.contains("S01E03"))));
    }
}

#[test]
fn rename_conflict_is_refused_and_nothing_moves() {
    let sb = Sandbox::new("conflict");
    build(&sb);
    let state = load_state(&sb, Settings::default());
    // un autre fichier porte déjà le nom visé
    put(&sb.films().join("Blade Runner 2049 (2017).mkv"), 999);
    let roots = roots_of(&state);
    let items = state.snapshot().items;
    let blade = find(&items, "films", "Blade.Runner.2049.2017.mkv");
    let plan = rename::plan_movie(blade, &roots["films"], &state.settings()).unwrap();
    assert!(plan.conflict.is_some(), "{plan:#?}");
    let before = snapshot(&sb.base);
    let (moves, errors, ok) = rename::apply(&[plan]);
    assert!(moves.is_empty() && ok.is_empty() && errors.len() == 1, "{errors:?}");
    assert_same(&before, &snapshot(&sb.base), "conflit refusé");

    // la cible apparaît APRÈS l'aperçu (autre programme) : refusé au moment d'appliquer, rien n'est écrasé
    let amelie = find(&items, "films", "Amelie");
    let plan = rename::plan_movie(amelie, &roots["films"], &state.settings()).unwrap();
    assert!(plan.conflict.is_none());
    put(&sb.films().join("Le Fabuleux Destin d'Amélie Poulain (2001).mkv"), 77);
    let before = snapshot(&sb.base);
    let (moves, errors, ok) = rename::apply(&[plan]);
    assert!(moves.is_empty() && ok.is_empty() && !errors.is_empty(), "{moves:?} {errors:?}");
    assert_same(&before, &snapshot(&sb.base), "cible apparue entre l'aperçu et l'application");
}

/// Renomme toute la bibliothèque comme la commande apply_rename, vérifie, puis annule comme undo_entry.
fn rename_all_then_undo(tag: &str, st: Settings) {
    let sb = Sandbox::new(tag);
    build(&sb);
    let create_folder = st.movie_create_folder;
    let state = load_state(&sb, st);
    let original: Vec<(String, String, Vec<String>)> =
        state.snapshot().items.iter().map(|i| (i.id.clone() + &i.library_id, i.path.clone(), i.episodes.iter().map(|e| e.path.clone()).collect())).collect();
    let before = snapshot(&sb.base);
    let plans = rename_plans(&state);
    let (moves, errors, ok) = rename::apply(&plans);
    // seules erreurs admises : le même fichier vu par deux bibliothèques imbriquées (même plan deux fois),
    // et les deux copies d'Inception qui visent le même dossier quand chaque film a son dossier
    for e in &errors {
        let expected = e.contains("Toy Story") || e.contains("Cars") || (create_folder && e.contains("Inception"));
        assert!(expected, "erreur inattendue : {e}");
    }
    assert!(!ok.is_empty());
    history::push(&state.dir, "rename", "Renommage".into(), moves.clone(), vec![]);
    let new_paths: HashMap<String, String> =
        plans.iter().filter(|p| ok.contains(&p.item_id)).filter_map(|p| Some((p.item_id.clone(), p.new_item_path.clone()?))).collect();
    block_on(crate::remap_items(&state, &moves, &new_paths));

    // chaque élément pointe vers un fichier qui existe
    for it in state.snapshot().items {
        match it.kind {
            Kind::Movie => assert!(Path::new(&it.path).is_file(), "{}", it.path),
            Kind::Tv => it.episodes.iter().for_each(|e| assert!(Path::new(&e.path).is_file(), "{}", e.path)),
        }
    }
    let after = snapshot(&sb.base);
    assert!(after.keys().any(|k| k.ends_with("Le Fabuleux Destin d'Amélie Poulain (2001).fr.srt")));
    assert!(after.contains_key("Séries/Breaking Bad (2008)/Season 01/Breaking Bad - S01E01 - Pilot.fr.srt"), "{:#?}", after.keys().filter(|k| k.contains("Breaking")).collect::<Vec<_>>());
    assert!(after.contains_key("Séries/Mr. Robot (2015)/Season 01/Mr. Robot - S01E01 - eps1.0_hellofriend.mov.mkv"));
    assert!(!after.contains_key("Séries/Mr. Robot (2015)/Season 1/"), "ancien dossier de saison vide supprimé");
    assert!(after.contains_key("Séries/Trailer Park Boys (2001)/Trailer.Park.Boys.S01E03.avi"), "doublon laissé tel quel");
    assert!(after.contains_key("Ailleurs/Ne pas toucher.mkv"));
    assert!(after.contains_key("Films/Kids/"), "la bibliothèque imbriquée existe toujours");
    if create_folder {
        assert!(after.contains_key("Films/Blade Runner 2049 (2017)/Blade Runner 2049 (2017).mkv"));
        assert!(after.contains_key("Films/Heat (1995)/Heat (1995)-trailer.mp4"));
    } else {
        assert!(after.contains_key("Films/Blade Runner 2049 (2017).mkv"));
    }
    // tout ce qui n'est pas dans une bibliothèque est intact
    for (k, v) in before.iter().filter(|(k, _)| k.starts_with("Ailleurs")) {
        assert_eq!(after.get(k), Some(v));
    }
    // même nombre de fichiers, mêmes contenus (rien perdu, rien écrasé)
    let contents = |t: &Tree| {
        let mut v: Vec<(u64, u64)> = t.iter().filter(|(k, _)| !k.ends_with('/')).map(|(_, v)| *v).collect();
        v.sort();
        v
    };
    assert_eq!(contents(&before), contents(&after));

    // annulation (comme undo_entry)
    let e = history::last_open(&state.dir, "rename").expect("annulable");
    let (done, uerr, remaining) = rename::undo(&e.moves);
    assert!(uerr.is_empty() && remaining.is_empty(), "{uerr:?}");
    block_on(crate::remap_items(&state, &done, &HashMap::new()));
    history::mark(&state.dir, &e.id, remaining);
    assert!(history::last_open(&state.dir, "rename").is_none());
    assert_same(&before, &snapshot(&sb.base), "annulation du renommage");
    // les fiches de l'appli retrouvent leurs anciens chemins
    let now: Vec<(String, String, Vec<String>)> =
        state.snapshot().items.iter().map(|i| (i.id.clone() + &i.library_id, i.path.clone(), i.episodes.iter().map(|e| e.path.clone()).collect())).collect();
    assert_eq!(original, now);
}

#[test]
fn apply_rename_then_undo_restores_tree_in_place() {
    rename_all_then_undo("undo-inplace", Settings::default());
}

#[test]
fn apply_rename_then_undo_restores_tree_with_movie_folders() {
    rename_all_then_undo("undo-folders", Settings { movie_create_folder: true, ..Default::default() });
}

#[test]
fn quick_scan_detects_replaced_file() {
    let sb = Sandbox::new("quick");
    build(&sb);
    let lib = sb.libs().into_iter().find(|l| l.id == "films").unwrap();
    let tv = sb.libs().into_iter().find(|l| l.id == "series").unwrap();
    let memo = Mutex::new(DirMemo::new());
    let mut items = scanner::scan_library_with(&lib, &HashMap::new(), None, &memo).unwrap();
    items.extend(scanner::scan_library_with(&tv, &HashMap::new(), None, &memo).unwrap());
    identify(&mut items);
    for it in items.iter_mut() {
        it.media = Some(MediaInfo { resolution: "1080p".into(), ..Default::default() });
    }
    let memo = memo.into_inner().unwrap();
    let blade = sb.films().join("Blade.Runner.2049.2017.mkv");
    let ep = sb.series().join("Mr. Robot (2015)").join("Season 1").join("Mr.Robot.S01E01.mkv");
    let old_mtime = std::fs::metadata(&blade).unwrap().modified().unwrap();
    let dir_mtime = std::fs::metadata(sb.films()).unwrap().modified().unwrap();
    // même nom, même taille, autre contenu, plus récent
    for p in [&blade, &ep] {
        let len = std::fs::metadata(p).unwrap().len() as usize;
        std::fs::write(p, vec![0xAB; len]).unwrap();
        std::fs::File::options().write(true).open(p).unwrap().set_modified(old_mtime + std::time::Duration::from_secs(120)).unwrap();
    }
    // le dossier garde sa date (cas NTFS / NAS) : seule la relecture des vidéos voit le changement
    assert_eq!(std::fs::metadata(sb.films()).unwrap().modified().unwrap(), dir_mtime);
    let previous: HashMap<String, MediaItem> = items.iter().map(|i| (i.path.to_lowercase(), i.clone())).collect();
    let quick = |l: &Library| scanner::scan_library_with(l, &previous, Some(&memo), &Mutex::new(DirMemo::new())).unwrap();
    let films = quick(&lib);
    let shows = quick(&tv);
    let b = films.iter().find(|i| i.path.ends_with("Blade.Runner.2049.2017.mkv")).unwrap();
    assert!(b.media.is_none(), "fichier remplacé : qualité à réanalyser");
    assert_eq!(b.tmdb_id, Some(335984), "identification gardée");
    assert!(films.iter().filter(|i| !i.path.ends_with("Blade.Runner.2049.2017.mkv")).all(|i| i.media.is_some()), "les autres ne bougent pas");
    let mr = shows.iter().find(|s| s.path.ends_with("Mr. Robot (2015)")).unwrap();
    assert!(mr.media.is_none(), "épisode remplacé : série à réanalyser");
    assert!(shows.iter().filter(|s| !s.path.ends_with("Mr. Robot (2015)")).all(|s| s.media.is_some()));
    // un fichier ajouté est vu par le scan rapide
    put(&sb.films().join("Alien.1979.mkv"), 2_500);
    let films = quick(&lib);
    assert!(films.iter().any(|i| i.path.ends_with("Alien.1979.mkv")));
}

#[test]
fn duplicates_keep_best_and_delete_only_the_worse_copy() {
    let sb = Sandbox::new("dups");
    build(&sb);
    let state = load_state(&sb, Settings::default());
    let items = state.snapshot().items;
    let groups = duplicates::find(&items);
    // le même fichier vu par deux bibliothèques imbriquées n'est pas un doublon
    assert_eq!(groups.len(), 2, "{groups:#?}");
    let movie = groups.iter().find(|g| g.kind == Kind::Movie).unwrap();
    let ep = groups.iter().find(|g| g.kind == Kind::Tv).unwrap();
    let kept = |g: &duplicates::DupGroup| g.files.iter().filter(|f| f.keep).map(|f| f.path.clone()).collect::<Vec<_>>();
    assert_eq!(kept(movie).len(), 1);
    assert!(kept(movie)[0].contains("1080p"), "{:?}", kept(movie));
    assert!(kept(ep)[0].ends_with(".mkv"), "{:?}", kept(ep));
    // jamais toutes les copies
    let all: Vec<String> = groups.iter().flat_map(|g| g.files.iter().map(|f| f.path.clone())).collect();
    assert!(duplicates::safe_to_delete(&groups, &all).is_empty());
    let worse: Vec<String> = groups.iter().flat_map(|g| g.files.iter().filter(|f| !f.keep).map(|f| f.path.clone())).collect();
    let ok = duplicates::safe_to_delete(&groups, &worse);
    assert_eq!(ok.len(), 2);

    let before = snapshot(&sb.base);
    for p in &ok {
        duplicates::delete_with_sidecars(Path::new(p)).unwrap();
    }
    let after = snapshot(&sb.base);
    let mut gone = diff(&before, &after);
    gone.sort();
    assert_eq!(
        gone,
        vec![
            "disparu : Films/Inception (2010) 720p/Inception.2010.720p.WEBRip.mkv",
            "disparu : Films/Inception (2010) 720p/Inception.2010.720p.WEBRip.nfo",
            "disparu : Séries/Trailer Park Boys/Trailer.Park.Boys.S01E03.avi",
        ],
        "seule la moins bonne copie (et ses propres fichiers) part"
    );
    // la copie gardée est devenue la seule : elle n'est plus jamais supprimable
    let best = kept(movie)[0].clone();
    assert!(Path::new(&best).is_file());
    assert!(duplicates::safe_to_delete(&groups, &[best.clone()]).is_empty(), "l'autre copie n'existe plus : la seule restante est protégée");
    let remaining: Vec<MediaItem> = items.into_iter().filter(|i| !ok.iter().any(|p| p.eq_ignore_ascii_case(&i.path))).collect();
    let mut remaining = remaining;
    for i in remaining.iter_mut() {
        i.episodes.retain(|e| !ok.iter().any(|p| p.eq_ignore_ascii_case(&e.path)));
    }
    assert!(duplicates::find(&remaining).is_empty());
}

#[test]
fn trash_items_then_undo_restores_everything() {
    let sb = Sandbox::new("trash");
    build(&sb);
    let state = load_state(&sb, Settings::default());
    let items = state.snapshot().items;
    let roots = roots_of(&state);
    let before = snapshot(&sb.base);
    let stamp = scanner::now_secs().to_string();
    let todo = [find(&items, "films", "Heat (1995)"), find(&items, "films", "Amelie"), find(&items, "series", "Trailer Park Boys")];
    let mut moves = vec![];
    for it in todo {
        let root = &roots[&it.library_id];
        let others: Vec<PathBuf> = roots.values().filter(|r| !scanner::same_path(r, root)).cloned().collect();
        moves.extend(trash::move_item_except(it, root, &stamp, &others).unwrap());
    }
    let after = snapshot(&sb.base);
    // film seul : seulement ses fichiers (le dossier « Extras » qui n'est pas à lui reste en place)
    assert!(!after.keys().any(|k| k.starts_with("Films/Heat (1995)/Heat (1995)")), "fichiers du film partis");
    assert!(after.contains_key("Films/Heat (1995)/Extras/Making of.mkv"), "le reste du dossier ne bouge pas");
    let t = format!("Films/{}/{stamp}/", trash::DIR);
    assert!(after.contains_key(&format!("{t}Heat (1995)/Heat (1995)-trailer.mp4")));
    assert!(after.contains_key(&format!("{t}Amelie.2001.FRENCH.1080p.BluRay.x264.fr.srt")), "sous-titre parti avec son film");
    assert!(after.contains_key("Films/the.french.dispatch.2021.multi.2160p.mkv"), "les autres films de la racine restent");
    assert!(!after.contains_key("Séries/Trailer Park Boys/"));
    assert!(after.contains_key("Séries/Breaking Bad/tvshow.nfo"));
    history::push(&state.dir, "delete", "Corbeille".into(), moves, todo.iter().map(|i| (*i).clone()).collect());

    // annulation (comme undo_entry pour une suppression)
    let e = history::last_open(&state.dir, "delete").expect("annulable");
    let errors = trash::restore(&e.moves);
    assert!(errors.is_empty(), "{errors:?}");
    let remaining = crate::not_restored(&e.moves);
    assert!(remaining.is_empty());
    history::mark(&state.dir, &e.id, remaining);
    assert_same(&before, &snapshot(&sb.base), "corbeille annulée (plus de dossier de corbeille vide)");
}

/// Doublons envoyés à la corbeille de l'appli (comme delete_duplicates), puis « Annuler » : tout revient,
/// au fichier près, et la copie gardée n'a jamais bougé.
#[test]
fn duplicates_to_trash_then_undo_restores_everything() {
    let sb = Sandbox::new("dups-trash");
    build(&sb);
    let state = load_state(&sb, Settings::default());
    let items = state.snapshot().items;
    let roots: Vec<PathBuf> = sb.libs().iter().map(|l| PathBuf::from(&l.path)).collect();
    let groups = duplicates::find(&items);
    let worse: Vec<String> = groups.iter().flat_map(|g| g.files.iter().filter(|f| !f.keep).map(|f| f.path.clone())).collect();
    let kept: Vec<String> = groups.iter().flat_map(|g| g.files.iter().filter(|f| f.keep).map(|f| f.path.clone())).collect();
    let ok = duplicates::safe_to_delete(&groups, &worse);
    assert_eq!(ok.len(), 2);

    let before = snapshot(&sb.base);
    let stamp = scanner::now_secs().to_string();
    let mut moves = vec![];
    for p in &ok {
        let video = PathBuf::from(p);
        let root = roots.iter().filter(|r| video.starts_with(r)).max_by_key(|r| r.as_os_str().len()).unwrap();
        moves.extend(trash::move_one_video(&video, root, &stamp).unwrap());
    }
    // la moins bonne copie et ses propres fichiers sont dans la corbeille, rien n'a été effacé
    let after = snapshot(&sb.base);
    assert!(!after.contains_key("Films/Inception (2010) 720p/Inception.2010.720p.WEBRip.mkv"));
    let t = format!("Films/{}/{stamp}/", trash::DIR);
    assert!(after.contains_key(&format!("{t}Inception (2010) 720p/Inception.2010.720p.WEBRip.mkv")), "dans la corbeille de Films");
    assert!(after.contains_key(&format!("{t}Inception (2010) 720p/Inception.2010.720p.WEBRip.nfo")), "sa fiche part avec elle");
    assert!(after.contains_key(&format!("Séries/{}/{stamp}/Trailer Park Boys/Trailer.Park.Boys.S01E03.avi", trash::DIR)), "épisode : corbeille de Séries");
    for k in &kept {
        assert!(Path::new(k).is_file(), "la copie gardée n'a pas bougé : {k}");
    }
    assert_eq!(after.values().map(|v| v.0).sum::<u64>(), before.values().map(|v| v.0).sum::<u64>(), "aucun octet effacé");
    history::push(&state.dir, "delete", "Doublons".into(), moves, vec![]);

    // « Annuler »
    let e = history::last_open(&state.dir, "delete").expect("annulable");
    let errors = trash::restore(&e.moves);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(crate::not_restored(&e.moves).is_empty());
    history::mark(&state.dir, &e.id, vec![]);
    assert_same(&before, &snapshot(&sb.base), "doublons remis en place");
}

/// Bibliothèques imbriquées : Films\Kids (un seul film) et Séries\Animés sont aussi des bibliothèques.
fn nested_sandbox(tag: &str) -> (Sandbox, Vec<Library>) {
    let sb = Sandbox::new(tag);
    put(&sb.kids().join("Toy.Story.1995.mkv"), 3_300);
    put(&sb.kids().join("Toy.Story.1995.nfo"), 100);
    put(&sb.kids().join("poster.jpg"), 500);
    put(&sb.films().join("Amelie.2001.mkv"), 5_000);
    let animes = sb.series().join("Animés");
    put(&animes.join("Frieren").join("[SubsPlease] Frieren - 01 (1080p).mkv"), 3_000);
    put(&sb.series().join("Lupin").join("Lupin.S01E01.mkv"), 3_000);
    let mut libs = sb.libs();
    libs.push(Library { id: "animes".into(), path: animes.to_string_lossy().into(), kind: Kind::Tv, inbox: None });
    (sb, libs)
}

#[test]
fn delete_with_nested_libraries_never_removes_the_other_library() {
    let (sb, libs) = nested_sandbox("nested-del");
    scanner::set_library_roots(&sb.base, &libs);
    let items = scan_all(&libs);
    let roots: HashMap<String, PathBuf> = libs.iter().map(|l| (l.id.clone(), PathBuf::from(&l.path))).collect();
    let others = |lib: &str| -> Vec<PathBuf> { roots.iter().filter(|(k, _)| k.as_str() != lib).map(|(_, v)| v.clone()).collect() };
    let before = snapshot(&sb.base);
    // le film de Kids vu depuis Films : seulement ses fichiers, jamais le dossier Kids
    let toy = find(&items, "films", "Toy.Story");
    let moves = trash::move_item_except(toy, &sb.films(), "1", &others("films")).unwrap();
    assert!(sb.kids().join("poster.jpg").is_file(), "le dossier de l'autre bibliothèque reste");
    assert_eq!(moves.len(), 2, "{moves:?}");
    assert!(trash::restore(&moves).is_empty());
    assert_same(&before, &snapshot(&sb.base), "corbeille annulée");
    // suppression définitive : idem
    crate::delete_item_files(toy, &sb.films(), &others("films")).unwrap();
    assert!(sb.kids().is_dir() && sb.kids().join("poster.jpg").is_file());
    // « Animés » vu comme une série depuis Séries : refusé (contient une autre bibliothèque)
    let animes_show = find(&items, "series", "Animés");
    assert!(animes_show.path.ends_with("Animés"));
    let before = snapshot(&sb.base);
    assert!(trash::move_item_except(animes_show, &sb.series(), "2", &others("series")).is_err());
    assert!(crate::delete_item_files(animes_show, &sb.series(), &others("series")).is_err());
    assert_same(&before, &snapshot(&sb.base), "suppression refusée");
    // une série ordinaire part normalement
    let lupin = find(&items, "series", "Lupin");
    let moves = trash::move_item_except(lupin, &sb.series(), "3", &others("series")).unwrap();
    assert!(!sb.series().join("Lupin").exists());
    assert!(trash::restore(&moves).is_empty());
    assert_same(&before, &snapshot(&sb.base), "série remise en place");
}

#[test]
fn rename_with_movie_folders_never_moves_a_nested_library() {
    let (sb, libs) = nested_sandbox("nested-ren");
    scanner::set_library_roots(&sb.base, &libs);
    let mut items = scan_all(&libs);
    for it in items.iter_mut() {
        it.tmdb_id = Some(1);
        it.title = Some(if it.path.contains("Toy") { "Toy Story".into() } else { it.guess_title.clone() });
        it.year = it.guess_year.or(Some(2000));
    }
    let st = Settings { movie_create_folder: true, ..Default::default() };
    let roots: Vec<PathBuf> = libs.iter().map(|l| PathBuf::from(&l.path)).collect();
    for it in &items {
        let root = PathBuf::from(&libs.iter().find(|l| l.id == it.library_id).unwrap().path);
        let plan = match it.kind {
            Kind::Movie => rename::plan_movie(it, &root, &st),
            Kind::Tv => rename::plan_tv(it, &root, &st),
        };
        for op in plan.iter().flat_map(|p| p.ops.iter()) {
            if let Op::Move { from, .. } = op {
                assert!(!roots.iter().any(|r| trash::holds_library(Path::new(from), std::slice::from_ref(r))), "{} ({}) : déplace une bibliothèque : {from}", it.path, it.library_id);
            }
        }
    }
}

#[test]
fn genre_sort_then_undo_restores_tree() {
    let sb = Sandbox::new("genre");
    build(&sb);
    let state = load_state(&sb, Settings::default());
    let before = snapshot(&sb.base);
    let plans = crate::genre_plans(state.snapshot(), None);
    let moved = |needle: &str| plans.iter().find(|p| p.changes.iter().any(|c| c.from.contains(needle))).map(|p| p.changes[0].to.replace('\\', "/"));
    assert_eq!(moved("Amelie").as_deref(), Some("Comédie/Amelie.2001.FRENCH.1080p.BluRay.x264.mkv"));
    assert_eq!(moved("Blade.Runner").as_deref(), Some("Science-Fiction/Blade.Runner.2049.2017.mkv"));
    assert_eq!(moved("Heat (1995)").as_deref(), Some("Action/Heat (1995)/Heat (1995).mkv"));
    assert!(moved("Die Hard").is_none(), "déjà dans un genre");
    assert!(moved("Communauté").is_none(), "déjà dans un genre");
    assert!(moved("Toy.Story").is_none() && moved("Cars").is_none(), "aucun dossier Animation / Familial");
    for p in &plans {
        for op in &p.ops {
            if let Op::Move { to, .. } = op {
                check_target(to, &sb.films()).unwrap();
            }
        }
    }
    let (moves, errors, ok) = rename::apply(&plans);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(ok.len(), plans.len());
    let after = snapshot(&sb.base);
    assert!(after.contains_key("Films/Comédie/Amelie.2001.FRENCH.1080p.BluRay.x264.fr.srt"), "sous-titre suit le film");
    assert!(after.contains_key("Films/Action/Heat (1995)/Heat (1995)-trailer.mp4"));
    assert!(after.contains_key("Films/Action/Heat (1995)/Extras/Making of.mkv"));
    assert!(after.contains_key("Films/Blade.Runner.2049.2017.sample.mkv"), "l'extrait n'est pas un fichier du film");
    let (_, uerr, rem) = rename::undo(&moves);
    assert!(uerr.is_empty() && rem.is_empty(), "{uerr:?}");
    assert_same(&before, &snapshot(&sb.base), "annulation du rangement par genre");
}

#[test]
fn genre_sort_never_moves_files_out_of_a_nested_library() {
    let sb = Sandbox::new("genre-nested");
    build(&sb);
    std::fs::create_dir_all(sb.films().join("Animation")).unwrap();
    let state = load_state(&sb, Settings::default());
    let plans = crate::genre_plans(state.snapshot(), None);
    for p in &plans {
        for op in &p.ops {
            if let Op::Move { from, to } = op {
                let leaves = Path::new(from).starts_with(sb.kids()) && !Path::new(to).starts_with(sb.kids());
                assert!(!leaves, "{} : sort un fichier de la bibliothèque Kids : {from} → {to}", p.title);
            }
        }
    }
    // saga à cheval sur Films et Films\Kids : la bibliothèque Films ne sort pas le film de Kids
    {
        let mut d = state.data.locked();
        for it in d.items.iter_mut().filter(|i| i.path.contains("Toy.Story") || i.path.contains("Blade.Runner")) {
            it.collection_id = Some(10194);
            it.collection_name = Some("Toy Story - Saga".into());
        }
    }
    let roots: BTreeMap<String, PathBuf> = roots_of(&state).into_iter().collect();
    let snap = state.snapshot();
    let found = scanner::with_dir_cache(|| sagas::detect(&snap.items, &roots));
    for saga in found.iter().filter(|s| s.id == 10194) {
        let root = &roots[&saga.library_id];
        for t in &saga.targets {
            for op in sagas::plan(saga, root, Path::new(&t.path)).iter().flat_map(|p| p.ops.iter()) {
                if let Op::Move { from, to } = op {
                    let leaves = Path::new(from).starts_with(sb.kids()) && !Path::new(to).starts_with(sb.kids());
                    assert!(!leaves, "saga : sort un fichier de la bibliothèque Kids : {from} → {to}");
                }
            }
        }
    }
}

#[test]
fn saga_sort_then_undo_restores_tree() {
    let sb = Sandbox::new("saga");
    build(&sb);
    let state = load_state(&sb, Settings::default());
    let roots: BTreeMap<String, PathBuf> = roots_of(&state).into_iter().collect();
    let snap = state.snapshot();
    let found = scanner::with_dir_cache(|| sagas::detect(&snap.items, &roots));
    let lotr: Vec<&sagas::Saga> = found.iter().filter(|s| s.id == 119).collect();
    assert_eq!(lotr.len(), 1, "{found:#?}");
    let saga = lotr[0];
    assert_eq!(saga.status, "scattered");
    // dossier proposé : celui qui ne contient déjà que la saga (ici le dossier de « La Communauté »)
    let suggested = PathBuf::from(&saga.suggested);
    assert!(scanner::same_path(&suggested, &sb.films().join("Aventure").join("La Communauté de l'anneau (2001)")), "{}", saga.suggested);
    let before = snapshot(&sb.base);
    // 1) vers le dossier proposé ; 2) vers un nouveau dossier de saga choisi dans le genre
    for (target, alone_moves) in [(suggested.clone(), false), (sb.films().join("Aventure").join("Le Seigneur des anneaux"), true)] {
        let plan = sagas::plan(saga, &sb.films(), &target).unwrap();
        assert!(plan.conflict.is_none(), "{plan:#?}");
        for op in &plan.ops {
            if let Op::Move { to, .. } = op {
                check_target(to, &sb.films()).unwrap();
            }
        }
        let (moves, errors, ok) = rename::apply(&[plan]);
        assert!(errors.is_empty() && ok.len() == 1, "{errors:?}");
        let after = snapshot(&sb.base);
        let t = format!("{}/", target.strip_prefix(&sb.base).unwrap().to_string_lossy().replace('\\', "/"));
        assert!(after.contains_key(&format!("{t}Le Seigneur des anneaux - Le Retour du roi (2003).mkv")), "{t}");
        assert!(after.contains_key(&format!("{t}La Communauté de l'anneau (2001).mkv")));
        assert!(after.contains_key(&format!("{t}La Communauté de l'anneau (2001)-poster.jpg")), "poster.jpg renommé au nom de son film");
        assert!(after.contains_key(&format!("{t}La Communauté de l'anneau (2001)-fanart.jpg")));
        if alone_moves {
            assert!(!after.contains_key("Films/Aventure/La Communauté de l'anneau (2001)/"), "ancien dossier vide supprimé");
        }
        assert!(after.contains_key("Films/Aventure/"), "le dossier de genre reste");
        let (_, uerr, rem) = rename::undo(&moves);
        assert!(uerr.is_empty() && rem.is_empty(), "{uerr:?}");
        assert_same(&before, &snapshot(&sb.base), "annulation du rangement de saga");
    }
}

/// Ouvre un fichier sans partage : Windows refuse alors de le déplacer (ou de déplacer son dossier).
#[cfg(windows)]
fn lock(p: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).share_mode(0).open(p).unwrap()
}

#[cfg(windows)]
#[test]
fn interrupted_rename_rolls_back_to_the_previous_tree() {
    let sb = Sandbox::new("interrupt");
    build(&sb);
    let state = load_state(&sb, Settings { movie_create_folder: true, ..Default::default() });
    let plans = rename_plans(&state);
    let plan_of = |needle: &str| plans.iter().find(|p| p.ops.iter().any(|o| matches!(o, Op::Move { from, .. } if from.contains(needle)))).unwrap().clone();
    let before = snapshot(&sb.base);

    // 1) un épisode au milieu est ouvert ailleurs : E01 et son sous-titre sont déjà partis, puis échec
    let bb = plan_of("Breaking.Bad.S01E01");
    let h = lock(&sb.series().join("Breaking Bad").join("Season 01").join("Breaking.Bad.S01E02.mkv"));
    let (moves, errors, ok) = rename::apply(&[bb]);
    drop(h);
    assert!(ok.is_empty() && moves.is_empty() && !errors.is_empty(), "{moves:?} {errors:?}");
    assert_same(&before, &snapshot(&sb.base), "échec au milieu d'une série");

    // 2) tous les épisodes déplacés (dans un « Season 01 » créé pour l'occasion), puis le renommage
    //    du dossier de la série échoue (fichier ouvert dedans) : tout revient, sans dossier vide en trop
    let tpb = plan_of("Trailer.Park.Boys.S01E01");
    let h = lock(&sb.series().join("Trailer Park Boys").join("Trailer.Park.Boys.S01E03.avi"));
    let (moves, errors, ok) = rename::apply(&[tpb]);
    drop(h);
    assert!(ok.is_empty() && moves.is_empty() && !errors.is_empty(), "{moves:?} {errors:?}");
    assert_same(&before, &snapshot(&sb.base), "échec au renommage du dossier de la série");

    // 3) film rangé dans un nouveau dossier : la vidéo est verrouillée après le départ du sous-titre
    let amelie = plan_of("Amelie");
    let h = lock(&sb.films().join("Amelie.2001.FRENCH.1080p.BluRay.x264.mkv"));
    let (moves, errors, ok) = rename::apply(&[amelie]);
    drop(h);
    assert!(ok.is_empty() && moves.is_empty() && !errors.is_empty(), "{moves:?} {errors:?}");
    assert_same(&before, &snapshot(&sb.base), "échec en rangeant un film dans son dossier");
}
