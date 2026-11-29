//! Films manquants dans les sagas : compare la saga TMDB complète avec la bibliothèque.
use crate::tmdb::{s, year_of};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub tmdb_id: u64,
    pub title: String,
    pub year: Option<u32>,
    pub release_date: Option<String>,
    pub poster_path: Option<String>,
    pub overview: Option<String>,
    pub rating: Option<f32>,
    /// élément de la bibliothèque si le film est possédé
    pub item_id: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SagaCompletion {
    pub id: u64,
    pub name: String,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    pub owned: Vec<Part>,
    pub missing: Vec<Part>,
    /// annoncés mais pas encore sortis (ou sans date)
    pub upcoming: Vec<Part>,
}

/// Date du jour au format AAAA-MM-JJ (sans dépendance externe).
pub fn today() -> String {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 86_400).unwrap_or(0) as i64;
    // algorithme « civil from days » (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

/// `owned` : identifiant TMDB -> identifiant de l'élément dans la bibliothèque.
pub fn compare(collection: &Value, owned: &HashMap<u64, String>, today: &str) -> SagaCompletion {
    let mut out = SagaCompletion {
        id: collection["id"].as_u64().unwrap_or(0),
        name: s(collection, "name").unwrap_or_default(),
        poster_path: s(collection, "poster_path"),
        backdrop_path: s(collection, "backdrop_path"),
        owned: vec![],
        missing: vec![],
        upcoming: vec![],
    };
    let mut parts: Vec<&Value> = collection["parts"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    parts.sort_by_key(|p| s(p, "release_date").unwrap_or_else(|| "9999".into()));
    for p in parts {
        let id = p["id"].as_u64().unwrap_or(0);
        let date = s(p, "release_date");
        // projets annoncés sans date (« Untitled Fourth… ») : ignorés, sauf si on les possède déjà
        if date.is_none() && !owned.contains_key(&id) {
            continue;
        }
        let part = Part {
            tmdb_id: id,
            title: s(p, "title").or_else(|| s(p, "original_title")).unwrap_or_default(),
            year: year_of(date.clone()),
            release_date: date.clone(),
            poster_path: s(p, "poster_path"),
            overview: s(p, "overview"),
            rating: p["vote_average"].as_f64().map(|v| v as f32).filter(|v| *v > 0.0),
            item_id: owned.get(&id).cloned(),
        };
        if part.item_id.is_some() {
            out.owned.push(part);
        } else if date.as_deref().map(|d| d > today).unwrap_or(true) {
            out.upcoming.push(part);
        } else {
            out.missing.push(part);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn date_ok() {
        let t = today();
        assert_eq!(t.len(), 10);
        assert!(t.as_str() > "2024-01-01");
    }

    #[test]
    fn compare_parts() {
        let c = json!({ "id": 9, "name": "Le Transporteur - Saga", "parts": [
            { "id": 3, "title": "Le Transporteur 3", "release_date": "2008-11-26" },
            { "id": 1, "title": "Le Transporteur", "release_date": "2002-10-02" },
            { "id": 2, "title": "Le Transporteur 2", "release_date": "2005-08-03" },
            { "id": 4, "title": "Le Transporteur 4", "release_date": "2099-01-01" },
            { "id": 5, "title": "Projet sans date" }
        ]});
        let owned: HashMap<u64, String> = [(1, "a".to_string()), (3, "c".to_string())].into();
        let r = compare(&c, &owned, "2026-11-18");
        assert_eq!(r.owned.iter().map(|p| p.tmdb_id).collect::<Vec<_>>(), vec![1, 3]);
        assert_eq!(r.missing.iter().map(|p| p.tmdb_id).collect::<Vec<_>>(), vec![2]);
        assert_eq!(r.upcoming.len(), 1, "le projet sans date est ignoré");
        assert_eq!(r.missing[0].year, Some(2005));
    }
}
