//! Qualité des fichiers vidéo via ffprobe : résolution, HDR, pistes audio, sous-titres intégrés.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AudioTrack {
    /// code langue normalisé : "fr", "en", "ja"… ("" = inconnu)
    pub lang: String,
    pub codec: String,
    pub channels: u32,
    pub title: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SubTrack {
    pub lang: String,
    pub forced: bool,
    pub title: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MediaInfo {
    pub width: u32,
    pub height: u32,
    /// "4K", "1080p", "720p", "SD"
    pub resolution: String,
    pub video_codec: String,
    /// "Dolby Vision", "HDR10+", "HDR10", "HLG" ou ""
    pub hdr: String,
    pub duration_min: u32,
    pub audio: Vec<AudioTrack>,
    pub subs: Vec<SubTrack>,
    /// taille du fichier au moment de l'analyse (sert à savoir s'il faut réanalyser)
    pub size: u64,
}

impl MediaInfo {
    pub fn has_french_audio(&self) -> bool {
        self.audio.iter().any(|a| a.lang == "fr")
    }
    /// Sous-titres intégrés complets (pas seulement « forcés ») dans cette langue
    pub fn has_full_sub(&self, lang: &str) -> bool {
        self.subs.iter().any(|s| s.lang == lang && !s.forced)
    }
    /// "VF", "VO", "MULTI" (français + autre langue) ou "" si inconnu
    pub fn language_label(&self) -> &'static str {
        let fr = self.has_french_audio();
        let other = self.audio.iter().any(|a| !a.lang.is_empty() && a.lang != "fr");
        match (fr, other) {
            (true, true) => "MULTI",
            (true, false) => "VF",
            (false, true) => "VO",
            _ => "",
        }
    }
}

/// "fre"/"fra"/"fr-FR"/"French"… -> "fr"
pub fn norm_lang(tag: &str, title: &str) -> String {
    let t = tag.trim().to_lowercase();
    let code = match t.as_str() {
        "fre" | "fra" | "fr" | "fr-fr" | "fr-ca" | "french" | "français" | "francais" => "fr",
        "eng" | "en" | "en-us" | "en-gb" | "english" => "en",
        "spa" | "es" | "spanish" => "es",
        "ger" | "deu" | "de" | "german" => "de",
        "ita" | "it" | "italian" => "it",
        "jpn" | "ja" | "japanese" => "ja",
        "kor" | "ko" | "korean" => "ko",
        "por" | "pt" | "pt-br" | "portuguese" => "pt",
        // codes ISO 639-2 dont les 2 premières lettres ne donnent pas le code court
        "chi" | "zho" | "chinese" => "zh",
        "dut" | "nld" | "dutch" => "nl",
        "swe" => "sv",
        "pol" => "pl",
        "dan" => "da",
        "nor" | "nob" | "nno" => "no",
        "gre" | "ell" => "el",
        "cze" | "ces" => "cs",
        "rum" | "ron" => "ro",
        "heb" => "he",
        "tur" => "tr",
        "ukr" => "uk",
        "per" | "fas" => "fa",
        "slo" | "slk" => "sk",
        "slv" => "sl",
        "srp" => "sr",
        "hrv" => "hr",
        "ice" | "isl" => "is",
        "est" => "et",
        "lit" => "lt",
        "lav" => "lv",
        "cat" => "ca",
        "baq" | "eus" => "eu",
        "glg" => "gl",
        "msa" | "may" => "ms",
        "tam" => "ta",
        "ind" => "id",
        "bul" => "bg",
        "vie" => "vi",
        // les 2 premières lettres donneraient une AUTRE langue (« arm » → « ar » arabe, « fil » → « fi » finnois…)
        "arm" | "hye" => "hy",
        "alb" | "sqi" => "sq",
        "geo" | "kat" => "ka",
        "mac" | "mkd" => "mk",
        "wel" | "cym" => "cy",
        "bur" | "mya" => "my",
        "ben" => "bn",
        "mal" => "ml",
        "mar" => "mr",
        "fil" | "tgl" => "tl",
        "kan" => "kn",
        "lao" => "lo",
        "khm" => "km",
        "und" | "" => "",
        other => return other.chars().take(2).collect(),
    };
    if !code.is_empty() {
        return code.into();
    }
    // langue absente : on regarde le titre de la piste (« VFF », « VFQ », « French »…)
    let ti = title.to_lowercase();
    if ["vff", "vfq", "vfi", "vf2", "truefrench", "french", "français", "francais"].iter().any(|k| ti.contains(k)) || ti.split_whitespace().any(|w| w == "vf") {
        return "fr".into();
    }
    if ti.contains("english") || ti.split_whitespace().any(|w| w == "vo" || w == "vost") {
        return "en".into();
    }
    String::new()
}

/// Résolution « commerciale » : on regarde surtout la largeur (les films en 2.39:1 font 1920×800).
pub fn resolution_label(w: u32, h: u32) -> String {
    if w >= 3200 || h >= 2000 {
        "4K"
    } else if w >= 1800 || h >= 1000 {
        "1080p"
    } else if w >= 1200 || h >= 700 {
        "720p"
    } else {
        "SD"
    }
    .into()
}

pub fn parse(v: &Value, size: u64) -> MediaInfo {
    let mut info = MediaInfo { size, ..Default::default() };
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    for st in &streams {
        let tags = &st["tags"];
        let tag = |k: &str| tags[k].as_str().or_else(|| tags[&k.to_uppercase()].as_str()).unwrap_or("").to_string();
        let title = tag("title");
        match st["codec_type"].as_str() {
            Some("video") => {
                // affiche intégrée (attached_pic, png/mjpeg) : ce n'est pas la vidéo
                if st["disposition"]["attached_pic"].as_i64() == Some(1) || matches!(st["codec_name"].as_str(), Some("png") | Some("mjpeg") | Some("bmp")) {
                    continue;
                }
                if info.width > 0 {
                    continue; // on garde la première vraie piste vidéo
                }
                info.width = st["width"].as_u64().unwrap_or(0) as u32;
                info.height = st["height"].as_u64().unwrap_or(0) as u32;
                info.video_codec = match st["codec_name"].as_str().unwrap_or("") {
                    "hevc" => "HEVC".into(),
                    "h264" => "H.264".into(),
                    "av1" => "AV1".into(),
                    "mpeg4" => "MPEG-4".into(),
                    "vc1" => "VC-1".into(),
                    "mpeg2video" => "MPEG-2".into(),
                    o => o.to_uppercase(),
                };
                let side = st["side_data_list"].as_array().cloned().unwrap_or_default();
                let dv = side.iter().any(|s| s["side_data_type"].as_str().map(|t| t.contains("DOVI")).unwrap_or(false))
                    || st["codec_tag_string"].as_str().map(|t| t.starts_with("dv")).unwrap_or(false);
                let hdr10plus = side.iter().any(|s| s["side_data_type"].as_str().map(|t| t.contains("HDR10+") || t.contains("SMPTE2094-40")).unwrap_or(false));
                info.hdr = match (dv, hdr10plus, st["color_transfer"].as_str()) {
                    (true, _, _) => "Dolby Vision",
                    (_, true, _) => "HDR10+",
                    (_, _, Some("smpte2084")) => "HDR10",
                    (_, _, Some("arib-std-b67")) => "HLG",
                    _ => "",
                }
                .into();
            }
            Some("audio") => info.audio.push(AudioTrack {
                lang: norm_lang(&tag("language"), &title),
                codec: st["codec_name"].as_str().unwrap_or("").to_uppercase(),
                channels: st["channels"].as_u64().unwrap_or(0) as u32,
                title,
            }),
            Some("subtitle") => {
                let forced = st["disposition"]["forced"].as_i64() == Some(1) || title.to_lowercase().contains("forc");
                info.subs.push(SubTrack { lang: norm_lang(&tag("language"), &title), forced, title });
            }
            _ => {}
        }
    }
    info.resolution = if info.width > 0 { resolution_label(info.width, info.height) } else { String::new() };
    info.duration_min = v["format"]["duration"].as_str().and_then(|d| d.parse::<f64>().ok()).map(|d| (d / 60.0).round() as u32).unwrap_or(0);
    info
}

/// Lance ffprobe (bloquant : à appeler hors du fil asynchrone).
pub fn probe(path: &Path, size: u64) -> Option<MediaInfo> {
    let mut c = std::process::Command::new(crate::extra::tool("ffprobe"));
    // on ne lit que le début du fichier (en-têtes) : beaucoup moins de données à tirer du NAS
    c.args(["-v", "error", "-probesize", "8M", "-analyzeduration", "3M", "-print_format", "json", "-show_streams", "-show_format", "--"]).arg(path);
    // fichier illisible ou NAS qui ne répond plus : ffprobe est arrêté au bout de 60 s
    let out = crate::util::output_within_blocking(crate::util::NoWindow::no_window(&mut c), 60)?;
    if !out.status.success() {
        return None;
    }
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    Some(parse(&v, size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_gladiator_like() {
        let v = json!({ "format": { "duration": "9300.5" }, "streams": [
            { "codec_type": "video", "codec_name": "hevc", "width": 1920, "height": 800, "color_transfer": "smpte2084" },
            { "codec_type": "audio", "codec_name": "eac3", "channels": 6, "tags": { "language": "fre", "title": "VFF" } },
            { "codec_type": "audio", "codec_name": "ac3", "channels": 6, "tags": { "language": "eng" } },
            { "codec_type": "subtitle", "codec_name": "subrip", "tags": { "language": "fre", "title": "French Forced" } },
            { "codec_type": "subtitle", "codec_name": "subrip", "tags": { "language": "fre", "title": "French Full" } },
            { "codec_type": "video", "codec_name": "png", "width": 500, "height": 700, "disposition": { "attached_pic": 1 } }
        ]});
        let m = parse(&v, 1);
        assert_eq!(m.resolution, "1080p");
        assert_eq!(m.hdr, "HDR10");
        assert_eq!(m.video_codec, "HEVC");
        assert_eq!(m.language_label(), "MULTI");
        assert!(m.has_full_sub("fr"));
        assert_eq!(m.duration_min, 155);
    }

    #[test]
    fn labels() {
        assert_eq!(resolution_label(3840, 1600), "4K");
        assert_eq!(resolution_label(1280, 536), "720p");
        assert_eq!(resolution_label(720, 576), "SD");
        assert_eq!(norm_lang("", "VFQ 5.1"), "fr");
        assert_eq!(norm_lang("und", "English"), "en");
        assert_eq!(norm_lang("dut", ""), "nl");
        assert_eq!(norm_lang("chi", ""), "zh");
        assert_eq!(norm_lang("rus", ""), "ru");
        // les 2 premières lettres désigneraient une autre langue
        assert_eq!(norm_lang("arm", ""), "hy", "arménien, pas arabe");
        assert_eq!(norm_lang("fil", ""), "tl", "filipino, pas finnois");
        assert_eq!(norm_lang("ben", ""), "bn");
        assert_eq!(norm_lang("ara", ""), "ar");
        assert_eq!(norm_lang("fin", ""), "fi");
        let only_forced = MediaInfo { subs: vec![SubTrack { lang: "fr".into(), forced: true, title: String::new() }], ..Default::default() };
        assert!(!only_forced.has_full_sub("fr"));
    }
}

#[cfg(test)]
mod real {
    /// Lecture seule : `MM_DATA=...data.json cargo test real_probe -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_probe() {
        let data: crate::state::Data = serde_json::from_str(&std::fs::read_to_string(std::env::var("MM_DATA").unwrap()).unwrap()).unwrap();
        for it in data.items.iter().filter(|i| i.kind == crate::models::Kind::Movie).step_by(40).take(8) {
            let t = std::time::Instant::now();
            match super::probe(std::path::Path::new(&it.path), it.size) {
                Some(m) => eprintln!(
                    "PROBE {:.1}s | {} | {} {} {} | {} | audio {:?} | st {:?}",
                    t.elapsed().as_secs_f32(), it.title.clone().unwrap_or_default(), m.resolution, m.video_codec, m.hdr, m.language_label(),
                    m.audio.iter().map(|a| format!("{}:{}", a.lang, a.title)).collect::<Vec<_>>(),
                    m.subs.iter().map(|s| format!("{}{}", s.lang, if s.forced { "(f)" } else { "" })).collect::<Vec<_>>()
                ),
                None => eprintln!("PROBE ÉCHEC {}", it.path),
            }
        }
    }
}
