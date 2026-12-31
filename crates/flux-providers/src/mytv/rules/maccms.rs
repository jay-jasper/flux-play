//! MacCMS v10 (苹果CMS) JSON & XML collection API rules.

use std::collections::HashMap;

use flux_core::{FluxError, FluxResult};
use quick_xml::Reader;
use quick_xml::events::Event;
use serde_json::{Value, json};
use url::Url;

use crate::json::{list, text};

use super::read::{escape, is_video, said};
use super::{Format, Line, Rule, Rules, nothing};

/// Strips transient query parameters (`ac`, `pg`, `wd`, `ids`, `t`) from a MacCMS endpoint URL.
pub(super) fn normalize_api(raw: &str) -> Option<String> {
    let mut url = Url::parse(raw.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| !matches!(k.as_ref(), "ac" | "pg" | "wd" | "ids" | "t"))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        url.set_query(None);
    } else {
        let mut pairs = url.query_pairs_mut();
        pairs.clear();
        for (k, v) in kept {
            pairs.append_pair(&k, &v);
        }
    }
    url.set_fragment(None);
    Some(url.to_string())
}

fn join_query(api: &str, query: &str) -> String {
    let sep = if api.contains('?') { '&' } else { '?' };
    format!("{api}{sep}{query}")
}

fn host_name(api: &str) -> String {
    Url::parse(api)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| "苹果CMS".to_string())
}

fn make_rule(name: String, api: String, mode: &str, from: &str) -> Rule {
    let name = if name.trim().is_empty() { host_name(&api) } else { name.trim().to_string() };
    let mode = if mode.eq_ignore_ascii_case("xml") { "xml" } else { "json" };
    Rule {
        name,
        format: Format::MacCms,
        rule: json!({ "api": api, "mode": mode }),
        from: from.to_string(),
        off: false,
    }
}

fn infer_mode(v: &Value, api: &str) -> &'static str {
    let explicit = text(v, "/mode");
    if explicit.eq_ignore_ascii_case("xml") {
        return "xml";
    }
    if explicit.eq_ignore_ascii_case("json") {
        return "json";
    }
    if let Some(t) = v.get("type").and_then(Value::as_u64) {
        if t == 0 {
            return "xml";
        }
    }
    if api.to_ascii_lowercase().contains("/xml") { "xml" } else { "json" }
}

/// Extracts MacCMS rules from TVBox (`sites`), LibreTV/MoonTV (`api_site`), or a single MacCMS object.
pub(super) fn from_value(v: &Value, from: &str) -> Option<(Vec<Rule>, usize)> {
    // 1. TVBox subscription format: { "sites": [ { "name", "api", "type": 0 | 1 } ] }
    if let Some(sites) = v.get("sites").and_then(Value::as_array) {
        let mut out = vec![];
        let mut skipped = 0;
        for s in sites {
            let site_type = s.get("type").and_then(Value::as_u64).unwrap_or(1);
            let Some(api) = normalize_api(&text(s, "/api")) else {
                skipped += 1;
                continue;
            };
            if !matches!(site_type, 0 | 1) {
                skipped += 1;
                continue;
            }
            let mode = if site_type == 0 || api.to_ascii_lowercase().contains("/xml") { "xml" } else { "json" };
            out.push(make_rule(text(s, "/name"), api, mode, from));
        }
        return Some((out, skipped));
    }

    // 2. LibreTV / MoonTV format: { "api_site": { "<key>": { "name", "api" } } }
    if let Some(map) = v.get("api_site").and_then(Value::as_object) {
        let mut out = vec![];
        let mut skipped = 0;
        for (key, s) in map {
            let Some(api) = normalize_api(&text(s, "/api")) else {
                skipped += 1;
                continue;
            };
            let name = match text(s, "/name") {
                n if n.is_empty() => key.clone(),
                n => n,
            };
            let mode = infer_mode(s, &api);
            out.push(make_rule(name, api, mode, from));
        }
        return Some((out, skipped));
    }

    // 3. Single MacCMS rule object: { "name"?, "api": "https://...", "mode"? }
    let has_other_markers = ["searchURL", "searchApiConfig", "factoryId", "resources", "fluxplay"]
        .iter()
        .any(|k| v.get(*k).is_some());
    if !has_other_markers {
        if let Some(raw_api) = v.get("api").and_then(Value::as_str) {
            if let Some(api) = normalize_api(raw_api) {
                let mode = infer_mode(v, &api);
                return Some((vec![make_rule(text(v, "/name"), api, mode, from)], 0));
            }
        }
    }

    None
}

/// Probes a bare HTTP(S) URL to check whether it is a MacCMS v10 JSON or XML endpoint.
pub(super) async fn probe(rules: &Rules, address: &str) -> Option<Rule> {
    let api = normalize_api(address)?;
    let url = join_query(&api, "ac=list");
    let page = rules.page(&url, HashMap::new()).await.ok()?;
    let body = page.body.trim_start_matches('\u{feff}').trim();

    if let Ok(json) = serde_json::from_str::<Value>(body) {
        let is_cms = json.get("list").and_then(Value::as_array).is_some()
            || json.get("class").and_then(Value::as_array).is_some()
            || (json.get("code").is_some() && json.get("total").is_some());
        if is_cms {
            return Some(make_rule(host_name(&api), api, "json", address));
        }
    } else if body.starts_with('<') && is_maccms_xml(body) {
        return Some(make_rule(host_name(&api), api, "xml", address));
    }

    None
}

pub(super) async fn search(rules: &Rules, rule: &Rule, words: &str) -> FluxResult<Vec<(String, String, String)>> {
    let api = rule.get("/api");
    let mode = rule.get_or("/mode", "json");
    let query = format!("ac=detail&wd={}", escape(words));
    let url = join_query(&api, &query);
    let page = rules.page(&url, rule.headers()).await?;
    let body = page.body.trim_start_matches('\u{feff}').trim();

    if mode.eq_ignore_ascii_case("xml") || body.starts_with('<') {
        let items = parse_xml_search(body)?;
        if !items.is_empty() {
            return Ok(items);
        }
        let fallback = rules.page(&join_query(&api, &format!("ac=list&wd={}", escape(words))), rule.headers()).await?;
        return parse_xml_search(fallback.body.trim_start_matches('\u{feff}').trim());
    }

    let items = parse_json_search(body)?;
    if !items.is_empty() {
        return Ok(items);
    }
    let fallback = rules.page(&join_query(&api, &format!("ac=list&wd={}", escape(words))), rule.headers()).await?;
    parse_json_search(fallback.body.trim_start_matches('\u{feff}').trim())
}

pub(super) async fn episodes(rules: &Rules, rule: &Rule, vod_id: &str) -> FluxResult<Vec<Line>> {
    let api = rule.get("/api");
    let mode = rule.get_or("/mode", "json");
    let url = join_query(&api, &format!("ac=detail&ids={}", escape(vod_id)));
    let page = rules.page(&url, rule.headers()).await?;
    let body = page.body.trim_start_matches('\u{feff}').trim();

    let mut lines = if mode.eq_ignore_ascii_case("xml") || body.starts_with('<') {
        parse_xml_episodes(body)?
    } else {
        parse_json_episodes(body)?
    };

    // Prioritize lines that contain direct video stream URLs (.m3u8 / .mp4 / etc.).
    lines.sort_by_key(|line| !line.iter().any(|(_, u)| is_video(u)));
    Ok(lines)
}

fn parse_json_search(body: &str) -> FluxResult<Vec<(String, String, String)>> {
    let json: Value = serde_json::from_str(body)
        .map_err(|_| FluxError::ParseError("苹果CMS 接口返回的不是有效 JSON".to_string()))?;
    let mut out = vec![];
    for item in list(&json, "/list") {
        let id = item.get("vod_id").map(said).unwrap_or_default();
        let name = text(item, "/vod_name");
        let cover = text(item, "/vod_pic");
        if !id.is_empty() && !name.is_empty() {
            out.push((name, id, cover));
        }
    }
    Ok(out)
}

fn parse_json_episodes(body: &str) -> FluxResult<Vec<Line>> {
    let json: Value = serde_json::from_str(body)
        .map_err(|_| FluxError::ParseError("苹果CMS 详情返回的不是有效 JSON".to_string()))?;
    let Some(vod) = list(&json, "/list").first() else {
        return Err(nothing("这个片源没有这部影片的详情"));
    };
    let play_url = text(vod, "/vod_play_url");
    if play_url.is_empty() {
        return Ok(vec![]);
    }
    Ok(play_url
        .split("$$$")
        .map(parse_play_road)
        .filter(|line| !line.is_empty())
        .collect())
}

fn parse_play_road(road: &str) -> Line {
    road.split('#')
        .enumerate()
        .filter_map(|(idx, raw)| {
            let entry = raw.trim();
            if entry.is_empty() {
                return None;
            }
            let (name, url) = match entry.split_once('$') {
                Some((n, u)) => (n.trim().to_string(), u.trim().to_string()),
                None if entry.starts_with("http") => (format!("第{}集", idx + 1), entry.to_string()),
                None => return None,
            };
            if url.starts_with("http") {
                Some((if name.is_empty() { format!("第{}集", idx + 1) } else { name }, url))
            } else {
                None
            }
        })
        .collect()
}

fn is_maccms_xml(body: &str) -> bool {
    let mut reader = Reader::from_str(body);
    let mut has_rss = false;
    let mut has_cms_tag = false;
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_ascii_lowercase();
                if tag == "rss" {
                    has_rss = true;
                } else if matches!(tag.as_str(), "list" | "class" | "video") {
                    has_cms_tag = true;
                }
                if has_rss && has_cms_tag {
                    return true;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    false
}

fn parse_xml_search(body: &str) -> FluxResult<Vec<(String, String, String)>> {
    let mut reader = Reader::from_str(body);
    let mut buf = Vec::new();
    let mut in_video = false;
    let mut field = String::new();
    let (mut id, mut name, mut pic) = (String::new(), String::new(), String::new());
    let mut out = vec![];

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_ascii_lowercase();
                if tag == "video" {
                    in_video = true;
                    id.clear();
                    name.clear();
                    pic.clear();
                } else if in_video && matches!(tag.as_str(), "id" | "name" | "pic") {
                    field = tag;
                }
            }
            Ok(Event::Text(e)) if in_video && !field.is_empty() => {
                if let Ok(t) = e.unescape() {
                    match field.as_str() {
                        "id" => id.push_str(&t),
                        "name" => name.push_str(&t),
                        "pic" => pic.push_str(&t),
                        _ => {}
                    }
                }
            }
            Ok(Event::CData(e)) if in_video && !field.is_empty() => {
                let t = String::from_utf8_lossy(e.as_ref());
                match field.as_str() {
                    "id" => id.push_str(&t),
                    "name" => name.push_str(&t),
                    "pic" => pic.push_str(&t),
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_ascii_lowercase();
                if tag == "video" && in_video {
                    in_video = false;
                    let (i, n, p) = (id.trim().to_string(), name.trim().to_string(), pic.trim().to_string());
                    if !i.is_empty() && !n.is_empty() {
                        out.push((n, i, p));
                    }
                } else if tag == field {
                    field.clear();
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err(FluxError::ParseError("苹果CMS XML 解析失败".to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(out)
}

fn parse_xml_episodes(body: &str) -> FluxResult<Vec<Line>> {
    let mut reader = Reader::from_str(body);
    let mut buf = Vec::new();
    let mut in_video = false;
    let mut in_dd = false;
    let mut current = String::new();
    let mut lines = vec![];

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_ascii_lowercase();
                if tag == "video" && lines.is_empty() {
                    in_video = true;
                } else if in_video && tag == "dd" {
                    in_dd = true;
                    current.clear();
                }
            }
            Ok(Event::Text(e)) if in_dd => {
                if let Ok(t) = e.unescape() {
                    current.push_str(&t);
                }
            }
            Ok(Event::CData(e)) if in_dd => {
                current.push_str(&String::from_utf8_lossy(e.as_ref()));
            }
            Ok(Event::End(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_ascii_lowercase();
                if tag == "dd" && in_dd {
                    in_dd = false;
                    for road in current.split("$$$") {
                        let line = parse_play_road(road);
                        if !line.is_empty() {
                            lines.push(line);
                        }
                    }
                } else if tag == "video" && in_video {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err(FluxError::ParseError("苹果CMS 详情 XML 解析失败".to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(lines)
}
