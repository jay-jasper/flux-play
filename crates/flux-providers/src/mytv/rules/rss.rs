//! RSS 2.0 / Atom / Torznab anime torrent & magnet rules (Mikan, DMHY, Nyaa, etc.).

use std::collections::{BTreeMap, HashMap};

use fancy_regex::Regex;
use flux_core::{FluxError, FluxResult};
use quick_xml::Reader;
use quick_xml::events::Event;
use serde_json::{Value, json};
use url::Url;

use crate::json::text;

use super::read::{escape, fill};
use super::{Format, Line, Rule, Rules};

pub(super) use flux_stream::is_torrent_url;

/// Public trackers appended when building a magnet URI from a bare infoHash.
pub(super) const PUBLIC_TRACKERS: &[&str] = &[
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "https://tr.nyacat.pw:443/announce",
];

#[derive(Debug, Clone)]
pub(super) struct RssEntry {
    pub title: String,
    pub magnet_or_torrent: String,
}

/// Builds a magnet URI from a hex or base32 `infoHash` plus optional tracker list.
pub(super) fn magnet_from_hash(hash: &str, name: &str, trackers: &[String]) -> String {
    let mut uri = format!("magnet:?xt=urn:btih:{}", hash.trim());
    if !name.trim().is_empty() {
        uri.push_str("&dn=");
        uri.push_str(&escape(name.trim()));
    }
    let all_trackers: Vec<&str> = if trackers.is_empty() {
        PUBLIC_TRACKERS.to_vec()
    } else {
        trackers
            .iter()
            .map(String::as_str)
            .chain(PUBLIC_TRACKERS.iter().copied())
            .collect()
    };
    for tr in all_trackers {
        if tr.starts_with("http") || tr.starts_with("udp") || tr.starts_with("wss") {
            uri.push_str("&tr=");
            uri.push_str(&escape(tr));
        }
    }
    uri
}

fn host_name(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| "RSS 磁力源".to_string())
}

fn make_rule(name: String, url: String, from: &str) -> Rule {
    let name = if name.trim().is_empty() { host_name(&url) } else { name.trim().to_string() };
    Rule {
        name,
        format: Format::Rss,
        rule: json!({ "url": url }),
        from: from.to_string(),
        off: false,
    }
}

/// Recognizes structured RSS rule objects (`{ "format": "rss", "url": "..." }` or `{ "rssUrl": "..." }`).
pub(super) fn from_value(v: &Value, from: &str) -> Option<(Vec<Rule>, usize)> {
    let is_rss = text(v, "/format").eq_ignore_ascii_case("rss") || v.get("rssUrl").is_some();
    if !is_rss {
        return None;
    }
    let url = {
        let u = text(v, "/rssUrl");
        if u.is_empty() { text(v, "/url") } else { u }
    };
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Some((vec![], 1));
    }
    Some((vec![make_rule(text(v, "/name"), url, from)], 0))
}

/// Probes a bare HTTP(S) URL to see if it serves an RSS 2.0 / Atom / Torznab XML feed.
pub(super) async fn probe(rules: &Rules, address: &str) -> Option<Rule> {
    let trimmed = address.trim();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return None;
    }
    let probe_url = fill(trimmed, '{', &[("keyword", "海贼王".to_string())], escape);
    let page = rules.page(&probe_url, HashMap::new()).await.ok()?;
    let body = page.body.trim_start_matches('\u{feff}').trim();
    if !body.starts_with('<') || !is_rss_xml(body) {
        return None;
    }
    let title = feed_title(body).filter(|t| !t.is_empty()).unwrap_or_else(|| host_name(trimmed));
    Some(make_rule(title, trimmed.to_string(), trimmed))
}

pub(super) async fn search(rules: &Rules, rule: &Rule, words: &str) -> FluxResult<Vec<(String, String, String)>> {
    let entries = fetch_entries(rules, rule, words).await?;
    if entries.is_empty() {
        return Ok(vec![]);
    }
    // Group all matching RSS items under the searched title so Bangumi matching links directly to it.
    Ok(vec![(words.to_string(), words.to_string(), String::new())])
}

pub(super) async fn episodes(rules: &Rules, rule: &Rule, words: &str) -> FluxResult<Vec<Line>> {
    let entries = fetch_entries(rules, rule, words).await?;
    if entries.is_empty() {
        return Ok(vec![]);
    }

    // Group entries by episode number, scoring each candidate by resolution & Chinese subtitle preference.
    let mut grouped: BTreeMap<u32, Vec<(i32, String, String)>> = BTreeMap::new();
    let mut fallback: Vec<(i32, String, String)> = vec![];

    for entry in entries {
        let score = quality_score(&entry.title);
        if let Some(ep) = extract_episode_number(&entry.title) {
            grouped.entry(ep).or_default().push((score, format!("第{ep}话"), entry.magnet_or_torrent));
        } else {
            fallback.push((score, entry.title, entry.magnet_or_torrent));
        }
    }

    if grouped.is_empty() {
        fallback.sort_by(|a, b| b.0.cmp(&a.0));
        let line: Line = fallback
            .into_iter()
            .take(24)
            .map(|(_, title, url)| (title, url))
            .collect();
        return Ok(if line.is_empty() { vec![] } else { vec![line] });
    }

    let mut max_alternatives = 1usize;
    for list in grouped.values_mut() {
        list.sort_by(|a, b| b.0.cmp(&a.0));
        max_alternatives = max_alternatives.max(list.len().min(4));
    }

    // Build up to 4 ranked lines so `merged()` preserves best candidate first + fallbacks on subsequent lines.
    let mut lines: Vec<Line> = vec![vec![]; max_alternatives];
    for (_, candidates) in grouped {
        for (idx, (_, label, url)) in candidates.into_iter().take(max_alternatives).enumerate() {
            lines[idx].push((label, url));
        }
    }
    lines.retain(|l| !l.is_empty());
    Ok(lines)
}

async fn fetch_entries(rules: &Rules, rule: &Rule, words: &str) -> FluxResult<Vec<RssEntry>> {
    let tpl = rule.get("/url");
    let url = if tpl.contains("{keyword}") {
        fill(&tpl, '{', &[("keyword", words.to_string())], escape)
    } else {
        let sep = if tpl.contains('?') { '&' } else { '?' };
        format!("{tpl}{sep}q={}", escape(words))
    };
    let page = rules.page(&url, rule.headers()).await?;
    let body = page.body.trim_start_matches('\u{feff}').trim();
    let mut entries = parse_rss_entries(body)?;
    // A feed that is not told where the words go may answer with all it has.
    if !tpl.contains("{keyword}") {
        entries.retain(|e| names(&e.title, words));
    }
    Ok(entries)
}

/// Whether a release's title has all of the words, but for the season.
fn names(title: &str, words: &str) -> bool {
    let plain = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let season = Regex::new(r"(?i)第\s*[一二三四五六七八九十\d]+\s*[季期部]|season\s*\d+|\d+(st|nd|rd|th)\s+season").ok();
    let base = season.map_or_else(|| words.to_string(), |r| r.replace_all(words, " ").into_owned());
    let title = plain(title);
    let mut parts = base.split(|c: char| !c.is_alphanumeric()).map(plain).filter(|w| !w.is_empty()).peekable();
    parts.peek().is_some() && parts.all(|w| title.contains(&w))
}

fn is_rss_xml(body: &str) -> bool {
    let mut reader = Reader::from_str(body);
    let mut buf = Vec::new();
    let mut has_rss = false;
    let mut has_channel_or_feed = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let tag = local_name(e.name().as_ref());
                if tag == "rss" {
                    has_rss = true;
                } else if tag == "channel" && has_rss {
                    has_channel_or_feed = true;
                    break;
                } else if tag == "feed" {
                    has_channel_or_feed = true;
                    break;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    has_channel_or_feed
}

fn feed_title(body: &str) -> Option<String> {
    let mut reader = Reader::from_str(body);
    let mut buf = Vec::new();
    let mut in_title = false;
    let mut in_item = false;
    let mut title = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = local_name(e.name().as_ref());
                if matches!(tag.as_str(), "item" | "entry") {
                    in_item = true;
                } else if !in_item && tag == "title" {
                    in_title = true;
                }
            }
            Ok(Event::Text(e)) if in_title => {
                if let Ok(t) = e.unescape() {
                    title.push_str(&t);
                }
            }
            Ok(Event::CData(e)) if in_title => {
                title.push_str(&String::from_utf8_lossy(e.as_ref()));
            }
            Ok(Event::End(e)) => {
                let tag = local_name(e.name().as_ref());
                if tag == "title" && in_title {
                    return Some(title.trim().to_string());
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    None
}

pub(super) fn parse_rss_entries(body: &str) -> FluxResult<Vec<RssEntry>> {
    let mut reader = Reader::from_str(body);
    let mut buf = Vec::new();
    let mut in_item = false;
    let mut field = String::new();
    let (mut title, mut link, mut magnet, mut torrent, mut info_hash) =
        (String::new(), String::new(), String::new(), String::new(), String::new());
    let mut out = vec![];

    let handle_attrs = |tag: &str, e: &quick_xml::events::BytesStart<'_>, magnet: &mut String, torrent: &mut String| {
        if tag == "enclosure" || tag == "link" {
            let mut url_attr = String::new();
            let mut type_attr = String::new();
            for attr in e.attributes().flatten() {
                let k = local_name(attr.key.as_ref());
                let v = attr.unescape_value().map(|s| s.into_owned()).unwrap_or_default();
                if k == "url" || k == "href" {
                    url_attr = v;
                } else if k == "type" {
                    type_attr = v;
                }
            }
            if url_attr.starts_with("magnet:") && magnet.is_empty() {
                *magnet = url_attr;
            } else if (type_attr.contains("bittorrent") || url_attr.to_ascii_lowercase().contains(".torrent"))
                && torrent.is_empty()
                && url_attr.starts_with("http")
            {
                *torrent = url_attr;
            }
        } else if tag == "attr" {
            let (mut attr_name, mut attr_val) = (String::new(), String::new());
            for attr in e.attributes().flatten() {
                let k = local_name(attr.key.as_ref());
                let v = attr.unescape_value().map(|s| s.into_owned()).unwrap_or_default();
                if k == "name" {
                    attr_name = v;
                } else if k == "value" {
                    attr_val = v;
                }
            }
            if attr_name.eq_ignore_ascii_case("magneturl") && attr_val.starts_with("magnet:") && magnet.is_empty() {
                *magnet = attr_val;
            }
        }
    };

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = local_name(e.name().as_ref());
                if matches!(tag.as_str(), "item" | "entry") {
                    in_item = true;
                    title.clear();
                    link.clear();
                    magnet.clear();
                    torrent.clear();
                    info_hash.clear();
                } else if in_item {
                    handle_attrs(&tag, &e, &mut magnet, &mut torrent);
                    if matches!(tag.as_str(), "title" | "link" | "infohash" | "magnet" | "magneturi") {
                        field = tag;
                    }
                }
            }
            Ok(Event::Empty(e)) if in_item => {
                let tag = local_name(e.name().as_ref());
                handle_attrs(&tag, &e, &mut magnet, &mut torrent);
            }
            Ok(Event::Text(e)) if in_item && !field.is_empty() => {
                if let Ok(t) = e.unescape() {
                    match field.as_str() {
                        "title" => title.push_str(&t),
                        "link" => link.push_str(&t),
                        "infohash" => info_hash.push_str(&t),
                        "magnet" | "magneturi" => magnet.push_str(&t),
                        _ => {}
                    }
                }
            }
            Ok(Event::CData(e)) if in_item && !field.is_empty() => {
                let t = String::from_utf8_lossy(e.as_ref());
                match field.as_str() {
                    "title" => title.push_str(&t),
                    "link" => link.push_str(&t),
                    "infohash" => info_hash.push_str(&t),
                    "magnet" | "magneturi" => magnet.push_str(&t),
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let tag = local_name(e.name().as_ref());
                if matches!(tag.as_str(), "item" | "entry") && in_item {
                    in_item = false;
                    field.clear();
                    let t = title.trim().to_string();
                    let chosen = if !magnet.trim().is_empty() {
                        magnet.trim().to_string()
                    } else if link.trim().starts_with("magnet:") {
                        link.trim().to_string()
                    } else if !info_hash.trim().is_empty() {
                        magnet_from_hash(info_hash.trim(), &t, &[])
                    } else if !torrent.trim().is_empty() {
                        torrent.trim().to_string()
                    } else if is_torrent_url(link.trim()) {
                        link.trim().to_string()
                    } else {
                        String::new()
                    };
                    if !t.is_empty() && !chosen.is_empty() {
                        out.push(RssEntry { title: t, magnet_or_torrent: chosen });
                    }
                } else if tag == field {
                    field.clear();
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err(FluxError::ParseError("RSS XML 解析失败".to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(out)
}

fn local_name(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    s.rsplit(':').next().unwrap_or(&s).to_ascii_lowercase()
}

/// Extracts an anime episode number from common fansub release titles.
pub(super) fn extract_episode_number(title: &str) -> Option<u32> {
    let patterns = [
        r"(?i)S\d{1,2}E(\d{1,4})",
        r"第\s*(\d{1,4})\s*[话話集回]",
        r"(?i)\bEP?\s*(\d{1,4})\b",
        r"[\[\【](\d{1,4})(?:v\d)?[\]\】]",
        r"\s-\s(\d{1,4})(?:v\d)?(?:\s|\[|\(|$)",
    ];
    for pat in patterns {
        if let Ok(re) = Regex::new(pat) {
            if let Ok(Some(caps)) = re.captures(title) {
                if let Some(n) = caps.get(1).and_then(|m| m.as_str().parse::<u32>().ok()) {
                    if (1..=2000).contains(&n) {
                        return Some(n);
                    }
                }
            }
        }
    }
    None
}

/// Ranks fansub releases: prefers 1080p + Simplified/Traditional Chinese subtitles.
fn quality_score(title: &str) -> i32 {
    let u = title.to_ascii_uppercase();
    let mut score = 0;
    if u.contains("1080P") {
        score += 30;
    } else if u.contains("2160P") || u.contains("4K") {
        score += 20;
    } else if u.contains("720P") {
        score += 10;
    }
    if title.contains("简") || u.contains("CHS") || u.contains("GB") {
        score += 25;
    } else if title.contains("繁") || u.contains("CHT") || u.contains("BIG5") {
        score += 15;
    }
    if u.contains("MP4") {
        score += 5;
    }
    if title.contains("合集") || u.contains("BATCH") || u.contains("COMPLETE") {
        score -= 40;
    }
    score
}
