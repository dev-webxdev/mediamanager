//! Génération des fichiers .nfo (format Kodi, lu par Jellyfin / Emby).
use crate::tmdb::{s, year_of, IMG};
use serde_json::Value;
use std::fmt::Write;

/// Échappe le texte XML et retire les caractères interdits en XML 1.0 (contrôles venus de TMDB ou
/// d'une saisie) : un seul suffit à rendre le NFO illisible pour Kodi / Jellyfin.
fn esc(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for c in v.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

struct Xml(String);
impl Xml {
    fn new(root: &str) -> Self {
        Xml(format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<{root}>\n"))
    }
    fn tag(&mut self, name: &str, val: Option<impl AsRef<str>>) {
        if let Some(v) = val {
            let v = v.as_ref();
            if !v.is_empty() {
                let _ = writeln!(self.0, "  <{name}>{}</{name}>", esc(v));
            }
        }
    }
    fn raw(&mut self, s: &str) {
        self.0.push_str(s);
    }
    fn end(mut self, root: &str) -> String {
        let _ = writeln!(self.0, "</{root}>");
        self.0
    }
}

/// Étiquettes ajoutées à la main (« Culte », « À revoir »…).
fn tags(x: &mut Xml, d: &Value) {
    for t in d["mm_tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str()) {
        x.tag("tag", Some(t));
    }
}

fn names(arr: &Value, key: &str) -> Vec<String> {
    arr.as_array().map(|a| a.iter().filter_map(|x| s(x, key)).collect()).unwrap_or_default()
}

fn crew(details: &Value, jobs: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    if let Some(a) = details["credits"]["crew"].as_array() {
        for c in a {
            if c["job"].as_str().map(|j| jobs.contains(&j)).unwrap_or(false) {
                if let Some(n) = s(c, "name") {
                    if !out.contains(&n) {
                        out.push(n);
                    }
                }
            }
        }
    }
    out
}

fn actors(x: &mut Xml, cast: &Value, max: usize) {
    if let Some(a) = cast.as_array() {
        for (i, c) in a.iter().take(max).enumerate() {
            let Some(name) = s(c, "name") else { continue };
            let mut b = format!("  <actor>\n    <name>{}</name>\n", esc(&name));
            if let Some(r) = s(c, "character") {
                let _ = writeln!(b, "    <role>{}</role>", esc(&r));
            }
            let _ = writeln!(b, "    <order>{i}</order>");
            if let Some(p) = s(c, "profile_path") {
                let _ = writeln!(b, "    <thumb>{IMG}{}</thumb>", esc(&p));
            }
            if let Some(id) = c["id"].as_u64() {
                let _ = writeln!(b, "    <tmdbid>{id}</tmdbid>");
            }
            b.push_str("  </actor>\n");
            x.raw(&b);
        }
    }
}

fn rating_block(x: &mut Xml, v: &Value) {
    let avg = v["vote_average"].as_f64().unwrap_or(0.0);
    let votes = v["vote_count"].as_u64().unwrap_or(0);
    // notes d'autres sites (OMDb) : IMDb devient la note principale quand on l'a
    let ext = &v["mm_ratings"];
    let imdb = ext["imdb"].as_f64().filter(|r| *r > 0.0);
    let mut block = String::new();
    if avg > 0.0 {
        let def = if imdb.is_none() { " default=\"true\"" } else { "" };
        block += &format!("    <rating name=\"themoviedb\" max=\"10\"{def}>\n      <value>{avg:.1}</value>\n      <votes>{votes}</votes>\n    </rating>\n");
    }
    if let Some(r) = imdb {
        let iv = ext["imdbVotes"].as_u64().unwrap_or(0);
        block += &format!("    <rating name=\"imdb\" max=\"10\" default=\"true\">\n      <value>{r:.1}</value>\n      <votes>{iv}</votes>\n    </rating>\n");
    }
    if let Some(rt) = ext["rotten"].as_u64() {
        block += &format!("    <rating name=\"tomatometerallcritics\" max=\"100\">\n      <value>{rt}</value>\n    </rating>\n");
    }
    if let Some(mc) = ext["metacritic"].as_u64() {
        block += &format!("    <rating name=\"metacritic\" max=\"100\">\n      <value>{mc}</value>\n    </rating>\n");
    }
    if !block.is_empty() {
        x.raw(&format!("  <ratings>\n{block}  </ratings>\n"));
    }
    if let Some(r) = imdb.or((avg > 0.0).then_some(avg)) {
        x.tag("rating", Some(format!("{r:.1}")));
    }
    // Jellyfin / Emby : note des critiques (Rotten Tomatoes)
    if let Some(rt) = ext["rotten"].as_u64() {
        x.tag("criticrating", Some(rt.to_string()));
    }
}

/// Lien de bande-annonce (Kodi, Jellyfin, Emby) choisi par la génération.
fn trailer(x: &mut Xml, d: &Value) {
    x.tag("trailer", s(d, "mm_trailer"));
}

fn certification(details: &Value, country: &str) -> Option<String> {
    let find = |c: &str| -> Option<String> {
        // films : release_dates ; séries : content_ratings
        if let Some(a) = details["release_dates"]["results"].as_array() {
            for r in a.iter().filter(|r| r["iso_3166_1"].as_str() == Some(c)) {
                if let Some(rd) = r["release_dates"].as_array() {
                    if let Some(cert) = rd.iter().filter_map(|d| s(d, "certification")).next() {
                        return Some(cert);
                    }
                }
            }
        }
        if let Some(a) = details["content_ratings"]["results"].as_array() {
            return a.iter().find(|r| r["iso_3166_1"].as_str() == Some(c)).and_then(|r| s(r, "rating"));
        }
        None
    };
    find(country).map(|c| if country == "FR" { format!("FR-{c}") } else { c }).or_else(|| find("US"))
}

pub fn movie(d: &Value, country: &str) -> String {
    let mut x = Xml::new("movie");
    let title = s(d, "title");
    x.tag("title", title.as_ref());
    x.tag("originaltitle", s(d, "original_title"));
    x.tag("sorttitle", title.as_ref());
    rating_block(&mut x, d);
    x.tag("year", year_of(s(d, "release_date")).map(|y| y.to_string()));
    x.tag("premiered", s(d, "release_date"));
    x.tag("releasedate", s(d, "release_date"));
    x.tag("plot", s(d, "overview"));
    x.tag("outline", s(d, "overview"));
    x.tag("tagline", s(d, "tagline"));
    x.tag("runtime", d["runtime"].as_u64().filter(|r| *r > 0).map(|r| r.to_string()));
    x.tag("mpaa", certification(d, country));
    for g in names(&d["genres"], "name") {
        x.tag("genre", Some(g));
    }
    for st in names(&d["production_companies"], "name") {
        x.tag("studio", Some(st));
    }
    for c in names(&d["production_countries"], "name") {
        x.tag("country", Some(c));
    }
    for dir in crew(d, &["Director"]) {
        x.tag("director", Some(dir));
    }
    for w in crew(d, &["Screenplay", "Writer", "Story", "Novel"]) {
        x.tag("credits", Some(w));
    }
    tags(&mut x, d);
    trailer(&mut x, d);
    if let Some(set) = s(&d["belongs_to_collection"], "name") {
        x.raw(&format!("  <set>\n    <name>{}</name>\n  </set>\n", esc(&set)));
    }
    if let Some(id) = d["id"].as_u64() {
        x.raw(&format!("  <uniqueid type=\"tmdb\" default=\"true\">{id}</uniqueid>\n"));
        x.tag("tmdbid", Some(id.to_string()));
    }
    if let Some(imdb) = s(d, "imdb_id").or_else(|| s(&d["external_ids"], "imdb_id")) {
        x.raw(&format!("  <uniqueid type=\"imdb\">{}</uniqueid>\n", esc(&imdb)));
        x.tag("imdbid", Some(imdb));
    }
    actors(&mut x, &d["credits"]["cast"], 25);
    x.end("movie")
}

pub fn tvshow(d: &Value, country: &str) -> String {
    let mut x = Xml::new("tvshow");
    let title = s(d, "name");
    x.tag("title", title.as_ref());
    x.tag("originaltitle", s(d, "original_name"));
    x.tag("sorttitle", title.as_ref());
    rating_block(&mut x, d);
    x.tag("year", year_of(s(d, "first_air_date")).map(|y| y.to_string()));
    x.tag("premiered", s(d, "first_air_date"));
    x.tag("plot", s(d, "overview"));
    x.tag("outline", s(d, "overview"));
    x.tag("tagline", s(d, "tagline"));
    x.tag("status", s(d, "status"));
    x.tag("mpaa", certification(d, country));
    for g in names(&d["genres"], "name") {
        x.tag("genre", Some(g));
    }
    for st in names(&d["networks"], "name") {
        x.tag("studio", Some(st));
    }
    for c in names(&d["created_by"], "name") {
        x.tag("credits", Some(c));
    }
    tags(&mut x, d);
    trailer(&mut x, d);
    if let Some(id) = d["id"].as_u64() {
        x.raw(&format!("  <uniqueid type=\"tmdb\" default=\"true\">{id}</uniqueid>\n"));
        x.tag("tmdbid", Some(id.to_string()));
    }
    if let Some(imdb) = s(&d["external_ids"], "imdb_id") {
        x.raw(&format!("  <uniqueid type=\"imdb\">{}</uniqueid>\n", esc(&imdb)));
    }
    if let Some(tvdb) = d["external_ids"]["tvdb_id"].as_u64() {
        x.raw(&format!("  <uniqueid type=\"tvdb\">{tvdb}</uniqueid>\n"));
    }
    actors(&mut x, &d["credits"]["cast"], 25);
    x.end("tvshow")
}

pub fn episode(e: &Value, show_title: &str) -> String {
    let mut x = Xml::new("episodedetails");
    x.tag("title", s(e, "name"));
    x.tag("showtitle", Some(show_title));
    x.tag("season", e["season_number"].as_u64().map(|v| v.to_string()));
    x.tag("episode", e["episode_number"].as_u64().map(|v| v.to_string()));
    rating_block(&mut x, e);
    x.tag("plot", s(e, "overview"));
    x.tag("aired", s(e, "air_date"));
    x.tag("premiered", s(e, "air_date"));
    x.tag("runtime", e["runtime"].as_u64().filter(|r| *r > 0).map(|r| r.to_string()));
    for c in &e["crew"].as_array().cloned().unwrap_or_default() {
        match c["job"].as_str() {
            Some("Director") => x.tag("director", s(c, "name")),
            Some("Writer") | Some("Screenplay") => x.tag("credits", s(c, "name")),
            _ => {}
        }
    }
    if let Some(id) = e["id"].as_u64() {
        x.raw(&format!("  <uniqueid type=\"tmdb\" default=\"true\">{id}</uniqueid>\n"));
    }
    actors(&mut x, &e["guest_stars"], 15);
    x.end("episodedetails")
}

/// Plusieurs épisodes dans un fichier (S01E01E02) : on concatène les blocs.
pub fn multi_episode(eps: &[&Value], show_title: &str) -> String {
    let mut out = String::new();
    for (i, e) in eps.iter().enumerate() {
        let mut part = episode(e, show_title);
        if i > 0 {
            if let Some(pos) = part.find("<episodedetails>") {
                part = part[pos..].to_string();
            }
        }
        out.push_str(&part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn xml_is_escaped_and_valid() {
        assert_eq!(esc("Tom & Jerry <\"x\">"), "Tom &amp; Jerry &lt;&quot;x&quot;&gt;");
        // caractères de contrôle interdits en XML : retirés ; tabulation et retours à la ligne gardés
        assert_eq!(esc("A\u{0}B\u{1b}C\u{FFFF}\tD\nE"), "ABC\tD\nE");
        let nfo = movie(&json!({ "title": "Film\u{8} & Co", "overview": "Résumé <b>gras</b>" }), "FR");
        assert!(nfo.contains("<title>Film &amp; Co</title>"), "{nfo}");
        assert!(nfo.contains("<plot>Résumé &lt;b&gt;gras&lt;/b&gt;</plot>"), "{nfo}");
    }
}
