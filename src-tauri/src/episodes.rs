//! Épisodes manquants : compare les saisons TMDB d'une série avec les épisodes possédés.
use crate::tmdb::s;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Ep {
    pub season: u32,
    pub episode: u32,
    pub title: String,
    pub air_date: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SeasonGap {
    pub season: u32,
    /// épisodes déjà diffusés dans cette saison
    pub aired: u32,
    pub owned: u32,
    /// saison entière absente de la bibliothèque
    pub whole: bool,
    pub missing: Vec<Ep>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ShowCompletion {
    pub item_id: String,
    pub tmdb_id: u64,
    pub name: String,
    pub poster_path: Option<String>,
    /// "Returning Series", "Ended", "Canceled"…
    pub status: String,
    pub owned: u32,
    pub aired: u32,
    pub gaps: Vec<SeasonGap>,
    /// prochain épisode annoncé
    pub next: Option<Ep>,
    /// numérotation des fichiers différente de TMDB (comptes identiques) : pas de manques signalés
    pub renumbered: bool,
}

/// Saisons pour lesquelles il faut le détail des épisodes (toutes celles non complètes et déjà commencées).
pub fn seasons_to_fetch(show: &Value, owned: &HashSet<(u32, u32)>, today: &str) -> Vec<u32> {
    show["seasons"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|se| {
                    let n = se["season_number"].as_u64()? as u32;
                    if n == 0 {
                        return None; // épisodes spéciaux : ignorés
                    }
                    let started = s(se, "air_date").map(|d| d.as_str() <= today).unwrap_or(false);
                    let count = se["episode_count"].as_u64().unwrap_or(0) as usize;
                    let have = owned.iter().filter(|(s, _)| *s == n).count();
                    (started && have < count).then_some(n)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `seasons` : détail TMDB de chaque saison récupérée (numéro -> JSON).
pub fn compare(
    item_id: &str,
    show: &Value,
    seasons: &BTreeMap<u32, Value>,
    owned: &HashSet<(u32, u32)>,
    today: &str,
) -> ShowCompletion {
    let mut out = ShowCompletion {
        item_id: item_id.to_string(),
        tmdb_id: show["id"].as_u64().unwrap_or(0),
        name: s(show, "name").unwrap_or_default(),
        poster_path: s(show, "poster_path"),
        status: s(show, "status").unwrap_or_default(),
        owned: owned.iter().filter(|(s, _)| *s > 0).count() as u32,
        aired: 0,
        gaps: vec![],
        next: None,
        renumbered: false,
    };
    let list = show["seasons"].as_array().cloned().unwrap_or_default();
    for se in list {
        let n = se["season_number"].as_u64().unwrap_or(0) as u32;
        if n == 0 {
            continue;
        }
        let count = se["episode_count"].as_u64().unwrap_or(0) as u32;
        let have = owned.iter().filter(|(s, _)| *s == n).count() as u32;
        match seasons.get(&n) {
            // détail connu : on liste les épisodes déjà diffusés et absents
            Some(detail) => {
                let eps = detail["episodes"].as_array().cloned().unwrap_or_default();
                let aired: Vec<&Value> = eps.iter().filter(|e| s(e, "air_date").map(|d| d.as_str() <= today).unwrap_or(false)).collect();
                out.aired += aired.len() as u32;
                let missing: Vec<Ep> = aired
                    .iter()
                    .filter_map(|e| {
                        let num = e["episode_number"].as_u64()? as u32;
                        (!owned.contains(&(n, num))).then(|| Ep { season: n, episode: num, title: s(e, "name").unwrap_or_default(), air_date: s(e, "air_date") })
                    })
                    .collect();
                if !missing.is_empty() {
                    out.gaps.push(SeasonGap { season: n, aired: aired.len() as u32, owned: have, whole: have == 0, missing });
                }
            }
            // pas de détail : saison complète possédée, ou pas encore commencée
            None => {
                let started = s(&se, "air_date").map(|d| d.as_str() <= today).unwrap_or(false);
                if started {
                    out.aired += count.max(have);
                }
            }
        }
    }
    // Autant d'épisodes (ou plus) que TMDB mais des « trous » : la numérotation diffère
    // (ex : Lupin / La casa de papel numérotés par « parties » Netflix). Pas de faux manques.
    if out.owned >= out.aired && !out.gaps.is_empty() {
        out.gaps.clear();
        out.renumbered = true;
    }
    let ne = &show["next_episode_to_air"];
    if ne.is_object() {
        out.next = Some(Ep {
            season: ne["season_number"].as_u64().unwrap_or(0) as u32,
            episode: ne["episode_number"].as_u64().unwrap_or(0) as u32,
            title: s(ne, "name").unwrap_or_default(),
            air_date: s(ne, "air_date"),
        });
    }
    out
}


/// Fichiers numérotés autrement que TMDB (ex : « parties » Netflix) : une saison des fichiers
/// n'existe pas sur TMDB ou contient plus d'épisodes. `files` : saison -> plus grand n° d'épisode.
pub fn numbering_mismatch(show: &Value, files: &BTreeMap<u32, u32>) -> bool {
    let tmdb: BTreeMap<u32, u32> = show["seasons"]
        .as_array()
        .map(|a| a.iter().filter_map(|se| Some((se["season_number"].as_u64()? as u32, se["episode_count"].as_u64().unwrap_or(0) as u32))).collect())
        .unwrap_or_default();
    files.iter().any(|(s, max)| *s > 0 && tmdb.get(s).map(|c| c < max).unwrap_or(true))
}

/// Ordre alternatif TMDB (episode group) : saisons renumérotées comme les fichiers.
/// Renvoie (écart avec les fichiers, nom de l'ordre, saison -> {"episodes": [...]}) si l'ordre convient.
pub fn group_seasons(group: &Value, files: &BTreeMap<u32, u32>) -> Option<(u32, String, BTreeMap<u32, Value>)> {
    let mut groups: Vec<&Value> = group["groups"].as_array()?.iter().collect();
    groups.sort_by_key(|g| g["order"].as_u64().unwrap_or(0));
    let groups: Vec<&Value> = groups
        .into_iter()
        .filter(|g| {
            let name = s(g, "name").unwrap_or_default().to_lowercase();
            g["episodes"].as_array().map(|a| !a.is_empty()).unwrap_or(false) && !name.contains("special") && !name.contains("spécia")
        })
        .collect();
    let mut out = BTreeMap::new();
    let mut score = 0u32;
    for (&season, &max) in files.iter().filter(|(s, _)| **s > 0) {
        let g = groups.get(season as usize - 1)?;
        let mut eps: Vec<Value> = g["episodes"].as_array()?.clone();
        if (eps.len() as u32) < max {
            return None;
        }
        score += eps.len() as u32 - max;
        eps.sort_by_key(|e| e["order"].as_u64().unwrap_or(0));
        for (i, e) in eps.iter_mut().enumerate() {
            e["season_number"] = Value::from(season);
            e["episode_number"] = Value::from(i as u32 + 1);
        }
        out.insert(season, serde_json::json!({ "episodes": eps, "remapped": true }));
    }
    // ordre avec des parties en trop : moins bon
    let extra = (groups.len() as u32).saturating_sub(files.keys().filter(|s| **s > 0).count() as u32);
    Some((score + extra, s(group, "name").unwrap_or_default(), out))
}

/// Numérotation absolue (anime : « One Piece - 1071 ») → (saison, épisode) TMDB, d'après le nombre
/// d'épisodes de chaque saison (spéciaux exclus). `season` : saison supposée (dossier, ou 1).
/// None si le n° tient dans cette saison, dépasse tout ce que TMDB connaît, ou tombe dans une autre
/// saison que celle du dossier (« Season 3 » numéroté autrement : laissé aux ordres alternatifs).
pub fn absolute_to_season(show: &Value, season: u32, n: u32) -> Option<(u32, u32)> {
    let mut counts: Vec<(u32, u32)> = show["seasons"]
        .as_array()?
        .iter()
        .filter_map(|se| Some((se["season_number"].as_u64()? as u32, se["episode_count"].as_u64().unwrap_or(0) as u32)))
        .filter(|(s, c)| *s > 0 && *c > 0)
        .collect();
    counts.sort_by_key(|c| c.0);
    let in_season = counts.iter().find(|c| c.0 == season).map(|c| c.1).unwrap_or(0);
    if season == 0 || n == 0 || n <= in_season {
        return None;
    }
    let mut left = n;
    for (s, c) in counts {
        if left <= c {
            // saison 1 supposée : n'importe quelle saison ; dossier « Season 2 » : doit y tomber
            return (season == 1 || s == season).then_some((s, left));
        }
        left -= c;
    }
    None
}

/// Applique la conversion aux épisodes dont la saison n'est pas dans le nom du fichier.
/// Repart toujours des numéros du fichier (`file_number`) : même résultat à chaque génération.
/// Renvoie le nombre d'épisodes rangés dans une autre saison / un autre n° que celui du fichier.
pub fn remap_absolute(show: &Value, eps: &mut [crate::models::Episode]) -> usize {
    let mut n = 0;
    for ep in eps.iter_mut() {
        let Some((fs, fe, fend)) = ep.file_number else { continue };
        match absolute_to_season(show, fs, fe) {
            Some((s, e)) => {
                // fichier double « 12-13 » : la fin suit si elle tombe dans la même saison
                let end = fend.and_then(|x| absolute_to_season(show, fs, x)).filter(|m| m.0 == s).map(|m| m.1);
                (ep.season, ep.episode, ep.episode_end) = (s, e, end);
                n += 1;
            }
            None => (ep.season, ep.episode, ep.episode_end) = (fs, fe, fend),
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn absolute_numbering_to_tmdb_seasons() {
        // spéciaux ignorés ; saisons 12 / 12 / 25
        let show = json!({ "seasons": [ { "season_number": 0, "episode_count": 5 }, { "season_number": 1, "episode_count": 12 },
            { "season_number": 2, "episode_count": 12 }, { "season_number": 3, "episode_count": 25 } ] });
        assert_eq!(absolute_to_season(&show, 1, 5), None, "tient dans la saison 1");
        assert_eq!(absolute_to_season(&show, 1, 12), None);
        assert_eq!(absolute_to_season(&show, 1, 13), Some((2, 1)));
        assert_eq!(absolute_to_season(&show, 1, 24), Some((2, 12)));
        assert_eq!(absolute_to_season(&show, 1, 25), Some((3, 1)));
        assert_eq!(absolute_to_season(&show, 1, 49), Some((3, 25)));
        assert_eq!(absolute_to_season(&show, 1, 50), None, "au-delà de ce que TMDB connaît");
        // dossier « Season 2 » numéroté 13-24
        assert_eq!(absolute_to_season(&show, 2, 13), Some((2, 1)));
        assert_eq!(absolute_to_season(&show, 2, 24), Some((2, 12)));
        assert_eq!(absolute_to_season(&show, 2, 5), None, "numérotation normale");
        // dossier « Season 3 » numéroté 26-30 : tombe en saison 3
        assert_eq!(absolute_to_season(&show, 3, 26), Some((3, 2)));
        // dossier « Season 2 » mais n° qui tomberait ailleurs : pas de conversion
        assert_eq!(absolute_to_season(&show, 2, 30), None);
        assert_eq!(absolute_to_season(&show, 0, 30), None, "spéciaux jamais convertis");

        // One Piece (comptes fictifs)
        let op = json!({ "seasons": (1..=22).map(|s| json!({ "season_number": s, "episode_count": if s < 22 { 50 } else { 200 } })).collect::<Vec<_>>() });
        assert_eq!(absolute_to_season(&op, 1, 1071), Some((22, 21)));

        // conversion stable d'une génération à l'autre, épisodes à numéros explicites intacts
        let ep = |s, e, end, fnum| crate::models::Episode { season: s, episode: e, episode_end: end, file_number: fnum, ..Default::default() };
        let mut eps = vec![ep(1, 13, Some(14), Some((1, 13, Some(14)))), ep(1, 3, None, Some((1, 3, None))), ep(1, 40, None, None)];
        assert_eq!(remap_absolute(&show, &mut eps), 1);
        assert_eq!((eps[0].season, eps[0].episode, eps[0].episode_end), (2, 1, Some(2)));
        assert_eq!((eps[1].season, eps[1].episode), (1, 3));
        assert_eq!((eps[2].season, eps[2].episode), (1, 40), "S01E40 écrit dans le nom : pas touché");
        assert_eq!(remap_absolute(&show, &mut eps), 1);
        assert_eq!((eps[0].season, eps[0].episode), (2, 1), "deuxième passage identique");
        // autre série (moins d'épisodes en saison 1 sur TMDB) : on repart des numéros du fichier
        let other = json!({ "seasons": [ { "season_number": 1, "episode_count": 30 } ] });
        assert_eq!(remap_absolute(&other, &mut eps), 0);
        assert_eq!((eps[0].season, eps[0].episode, eps[0].episode_end), (1, 13, Some(14)));
    }

    #[test]
    fn gaps_and_whole_seasons() {
        let show = json!({ "id": 1, "name": "Dutton Ranch", "status": "Returning Series",
            "seasons": [
                { "season_number": 0, "episode_count": 3, "air_date": "2020-01-01" },
                { "season_number": 1, "episode_count": 3, "air_date": "2024-01-01" },
                { "season_number": 2, "episode_count": 2, "air_date": "2025-01-01" },
                { "season_number": 3, "episode_count": 2, "air_date": "2099-01-01" }
            ],
            "next_episode_to_air": { "season_number": 3, "episode_number": 1, "name": "Retour", "air_date": "2099-01-01" }
        });
        // possède S01E01 et S01E03 ; rien de la saison 2
        let owned: HashSet<(u32, u32)> = [(1, 1), (1, 3)].into();
        let today = "2026-11-18";
        let need = seasons_to_fetch(&show, &owned, today);
        assert_eq!(need, vec![1, 2]);
        let mut seasons = BTreeMap::new();
        seasons.insert(1, json!({ "episodes": [
            { "episode_number": 1, "name": "A", "air_date": "2024-01-01" },
            { "episode_number": 2, "name": "B", "air_date": "2024-01-08" },
            { "episode_number": 3, "name": "C", "air_date": "2024-01-15" } ]}));
        seasons.insert(2, json!({ "episodes": [
            { "episode_number": 1, "name": "D", "air_date": "2025-01-01" },
            { "episode_number": 2, "name": "E", "air_date": "2099-01-01" } ]}));
        let r = compare("x", &show, &seasons, &owned, today);
        assert_eq!(r.gaps.len(), 2);
        assert_eq!(r.gaps[0].missing.iter().map(|e| e.episode).collect::<Vec<_>>(), vec![2]);
        assert!(!r.gaps[0].whole);
        assert!(r.gaps[1].whole, "saison 2 entièrement absente");
        assert_eq!(r.gaps[1].missing.len(), 1, "l'épisode pas encore diffusé n'est pas compté");
        assert_eq!(r.aired, 4);
        assert_eq!(r.next.as_ref().unwrap().season, 3);
    }


    #[test]
    fn netflix_parts_use_episode_group() {
        // La casa de papel : TMDB 15/16/10, fichiers en parties 13/9/8/8/10
        let show = json!({ "seasons": [ { "season_number": 0, "episode_count": 22 }, { "season_number": 1, "episode_count": 15 },
            { "season_number": 2, "episode_count": 16 }, { "season_number": 3, "episode_count": 10 } ] });
        let files: BTreeMap<u32, u32> = [(1, 13), (2, 9), (3, 8), (4, 8), (5, 10)].into();
        assert!(numbering_mismatch(&show, &files));
        let mk = |name: &str, counts: &[usize]| json!({ "name": name, "groups": counts.iter().enumerate().map(|(i, c)| json!({
            "name": format!("Part {}", i + 1), "order": i,
            "episodes": (0..*c).rev().map(|k| json!({ "name": format!("P{}-{}", i + 1, k + 1), "order": k, "season_number": 9, "episode_number": 99 })).collect::<Vec<_>>() })).collect::<Vec<_>>() });
        assert!(group_seasons(&mk("Original Parts", &[9, 6, 8, 8, 10]), &files).is_none(), "partie 1 trop courte");
        let (score, name, m) = group_seasons(&mk("Parts (edited version)", &[13, 9, 8, 8, 10]), &files).unwrap();
        assert_eq!((score, name.as_str()), (0, "Parts (edited version)"));
        let e = &m[&4]["episodes"][2];
        assert_eq!((e["season_number"].as_u64(), e["episode_number"].as_u64(), e["name"].as_str()), (Some(4), Some(3), Some("P4-3")));
        // fichiers conformes à TMDB : pas de changement d'ordre
        assert!(!numbering_mismatch(&show, &[(1, 15), (2, 16)].into()));
    }

    #[test]
    fn different_numbering_is_not_missing() {
        // TMDB : 1 saison de 4 ; fichiers : 2 saisons de 2 (numérotation « parties »)
        let show = json!({ "id": 2, "name": "Lupin", "seasons": [ { "season_number": 1, "episode_count": 4, "air_date": "2021-01-01" } ] });
        let owned: HashSet<(u32, u32)> = [(1, 1), (1, 2), (2, 1), (2, 2)].into();
        let mut seasons = BTreeMap::new();
        seasons.insert(1, json!({ "episodes": (1..=4).map(|n| json!({ "episode_number": n, "air_date": "2021-01-01" })).collect::<Vec<_>>() }));
        let r = compare("x", &show, &seasons, &owned, "2026-01-01");
        assert!(r.gaps.is_empty() && r.renumbered);
    }
}

#[cfg(test)]
mod real {
    use super::*;
    /// Lecture seule (réseau TMDB) : `MM_DATA=...data.json cargo test real_episodes -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_episodes() {
        let data: crate::state::Data = serde_json::from_str(&std::fs::read_to_string(std::env::var("MM_DATA").unwrap()).unwrap()).unwrap();
        let tmdb = crate::tmdb::Tmdb::new(crate::tmdb::http_client(), &data.settings.tmdb_token).unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let today = crate::missing::today();
        let (mut total, mut shows) = (0, 0);
        for it in data.items.iter().filter(|i| i.kind == crate::models::Kind::Tv && i.tmdb_id.is_some()) {
            let id = it.tmdb_id.unwrap();
            let owned: HashSet<(u32, u32)> = it.episodes.iter().flat_map(|e| (e.episode..=e.episode_end.unwrap_or(e.episode)).map(move |n| (e.season, n))).collect();
            let show = rt.block_on(tmdb.basic(crate::models::Kind::Tv, id, "fr-FR")).unwrap();
            let mut seasons = BTreeMap::new();
            for n in seasons_to_fetch(&show, &owned, &today) {
                seasons.insert(n, rt.block_on(tmdb.season(id, n, "fr-FR")).unwrap());
            }
            let r = compare(&it.id, &show, &seasons, &owned, &today);
            let m: usize = r.gaps.iter().map(|g| g.missing.len()).sum();
            if m > 0 {
                shows += 1;
                total += m;
                let desc: Vec<String> = r.gaps.iter().map(|g| if g.whole { format!("S{} entière({})", g.season, g.missing.len()) } else { format!("S{}:{:?}", g.season, g.missing.iter().map(|e| e.episode).collect::<Vec<_>>()) }).collect();
                eprintln!("EPS {} [{}] {}/{} -> {}", r.name, r.status, r.owned, r.aired, desc.join(" "));
            }
        }
        eprintln!("EPS TOTAL : {total} épisodes manquants dans {shows} séries");
    }
}
