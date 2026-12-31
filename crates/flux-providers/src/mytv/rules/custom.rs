//! FluxPlay universal lightweight JSON custom rule engine (`"fluxplay": "rule"`).
//! Supports CSS, XPath, JSONPath, and Regex extractors across Search -> Episodes -> Play stages.

use std::collections::HashMap;

use fancy_regex::Regex;
use flux_core::{FluxError, FluxResult};
use scraper::{ElementRef, Html};
use serde_json::{Value, json};

use crate::json::text;

use super::read::{css, escape, fill, fill_json, follow, json_path, said, text_of};
use super::xpath::XPath;
use super::{Format, Line, Page, Rule, Rules, header_list, nothing, options, read_page};

/// Prefix for episode URLs that require executing a custom `play` stage.
pub(super) const CUSTOM_PLAY: &str = "customplay:";

/// Validates and constructs a `Format::Custom` rule if `v["fluxplay"] == "rule"`.
pub(super) fn from_value(v: &Value, from: &str) -> Option<(Vec<Rule>, usize)> {
    if text(v, "/fluxplay") != "rule" {
        return None;
    }
    let name = text(v, "/name");
    let search = v.get("search")?;
    let has_req = match search.get("request") {
        Some(Value::String(s)) => !s.trim().is_empty(),
        Some(Value::Object(o)) => o.get("url").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()),
        _ => false,
    };
    let valid = !name.is_empty()
        && has_req
        && !text(search, "/list").is_empty()
        && !text(search, "/title").is_empty()
        && !text(search, "/url").is_empty();
    if !valid {
        return Some((vec![], 1));
    }
    Some((
        vec![Rule {
            name,
            format: Format::Custom,
            rule: v.clone(),
            from: from.to_string(),
            off: false,
        }],
        0,
    ))
}

/// Returns the site's base URL (from `baseUrl` or `search.request`).
pub(super) fn site_url(rule: &Rule) -> String {
    let base = rule.get("/baseUrl");
    if !base.is_empty() {
        return base;
    }
    match rule.rule.pointer("/search/request") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(_)) => rule.get("/search/request/url"),
        _ => String::new(),
    }
}

/// Executes a stage request (string URL shorthand or `{ url, method, headers, query, body, bodyType }`).
async fn fetch_stage(
    rules: &Rules,
    rule: &Rule,
    ask: Option<&Value>,
    fallback_url: &str,
    vars: &[(&str, String)],
) -> FluxResult<Page> {
    let mut headers = rule.headers();
    for (k, v) in header_list(rule.rule.get("headers")) {
        headers.insert(k, fill(&v, '{', vars, str::to_string));
    }
    let (raw_url, method, query_obj, body_val, body_type) = match ask {
        Some(Value::String(s)) if !s.trim().is_empty() => (s.clone(), "GET".to_string(), None, None, String::new()),
        Some(Value::Object(_)) => {
            let ask = ask.unwrap();
            for (k, v) in header_list(ask.get("headers")) {
                headers.insert(k, fill(&v, '{', vars, str::to_string));
            }
            (
                text(ask, "/url"),
                text(ask, "/method"),
                ask.get("query").and_then(Value::as_object),
                ask.get("body"),
                text(ask, "/bodyType"),
            )
        }
        _ => (fallback_url.to_string(), "GET".to_string(), None, None, String::new()),
    };

    let filled = fill(&raw_url, '{', vars, escape);
    let base = rule.get_or("/baseUrl", &rule.site());
    let mut url = url::Url::parse(&filled)
        .or_else(|_| url::Url::parse(&base).and_then(|b| b.join(&filled)))
        .map_err(|_| FluxError::ParseError("自定义规则里的请求地址不对".to_string()))?;

    if let Some(query) = query_obj.filter(|q| !q.is_empty()) {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in query {
            pairs.append_pair(k, &said(&fill_json(v, '{', vars)));
        }
    }

    let opts = options(headers);
    if method.eq_ignore_ascii_case("post") {
        let body = match body_val {
            Some(Value::String(s)) => serde_json::from_str(s)
                .map(|v| fill_json(&v, '{', vars))
                .unwrap_or(Value::Null),
            Some(v) => fill_json(v, '{', vars),
            None => Value::Null,
        };
        let got = if body_type.eq_ignore_ascii_case("form") {
            let form: Vec<(String, String)> = body
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, v)| (k.clone(), said(v)))
                .collect();
            let refs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            rules.router.post_form(flux_core::RoutePolicy::Direct, url.as_str(), &refs, &opts).await?
        } else {
            rules.router.post_json(flux_core::RoutePolicy::Direct, url.as_str(), &body, &opts).await?
        };
        read_page(got)
    } else {
        read_page(rules.router.get_response(flux_core::RoutePolicy::Direct, url.as_str(), &opts).await?)
    }
}

pub(super) async fn search(rules: &Rules, rule: &Rule, words: &str) -> FluxResult<Vec<(String, String, String)>> {
    let by = &rule.rule["search"];
    let vars = [("keyword", words.to_string()), ("page", "1".to_string())];
    let page = fetch_stage(rules, rule, by.get("request"), "", &vars).await?;
    let list_expr = text(by, "/list");
    let title_expr = text(by, "/title");
    let url_expr = text(by, "/url");
    let cover_expr = text(by, "/cover");
    let base = rule.get_or("/baseUrl", &page.url);
    let episodes_has_req = rule.rule.pointer("/episodes/request").is_some();

    if is_json_expr(&list_expr) {
        let json: Value = serde_json::from_str(&page.body)
            .map_err(|_| FluxError::ParseError("自定义规则期望 JSON 响应".to_string()))?;
        let mut out = vec![];
        for item in json_items(&json, strip_prefix(&list_expr, "json:"))? {
            let title = extract_from_json(item, &title_expr)?;
            let raw_url = extract_from_json(item, &url_expr)?;
            let url = if episodes_has_req {
                raw_url
            } else {
                follow(&base, &raw_url).unwrap_or(raw_url)
            };
            let cover = if cover_expr.is_empty() {
                String::new()
            } else {
                let c = extract_from_json(item, &cover_expr).unwrap_or_default();
                follow(&base, &c).unwrap_or(c)
            };
            if !title.is_empty() && !url.is_empty() {
                out.push((title, url, cover));
            }
        }
        return Ok(out);
    }

    let doc = Html::parse_document(&page.body);
    let mut out = vec![];
    for elem in select_elements(doc.root_element(), &list_expr)? {
        let title = extract_from_element(elem, &title_expr)?;
        let raw_url = extract_from_element(elem, &url_expr)?;
        let url = if episodes_has_req {
            raw_url
        } else {
            follow(&base, &raw_url).unwrap_or(raw_url)
        };
        let cover = if cover_expr.is_empty() {
            String::new()
        } else {
            let c = extract_from_element(elem, &cover_expr).unwrap_or_default();
            follow(&base, &c).unwrap_or(c)
        };
        if !title.is_empty() && !url.is_empty() {
            out.push((title, url, cover));
        }
    }
    Ok(out)
}

pub(super) async fn episodes(rules: &Rules, rule: &Rule, at: &str) -> FluxResult<Vec<Line>> {
    let by = &rule.rule["episodes"];
    let vars = [("url", at.to_string()), ("id", at.to_string())];
    let page = fetch_stage(rules, rule, by.get("request"), at, &vars).await?;
    let lines_expr = text(by, "/lines");
    let items_expr = text(by, "/items");
    let title_expr = text(by, "/title");
    let url_expr = text(by, "/url");
    let base = rule.get_or("/baseUrl", &page.url);
    let has_play = rule.rule.get("play").is_some_and(|p| p.is_object() && !text(p, "/url").is_empty());
    let play_has_req = rule.rule.pointer("/play/request").is_some();

    let wrap = |raw: String, title: &str| -> Option<String> {
        let resolved = if play_has_req {
            raw
        } else {
            follow(&base, &raw).unwrap_or(raw)
        };
        if resolved.is_empty() {
            return None;
        }
        if has_play {
            Some(format!("{CUSTOM_PLAY}{}", json!({ "url": resolved, "id": resolved, "title": title })))
        } else {
            Some(resolved)
        }
    };

    if is_json_expr(&lines_expr) || is_json_expr(&items_expr) {
        let json: Value = serde_json::from_str(&page.body)
            .map_err(|_| FluxError::ParseError("自定义规则剧集阶段期望 JSON 响应".to_string()))?;
        let containers = if lines_expr.is_empty() {
            vec![&json]
        } else {
            json_items(&json, strip_prefix(&lines_expr, "json:"))?
        };
        let mut lines = vec![];
        for container in containers {
            let mut line = vec![];
            for item in json_items(container, strip_prefix(&items_expr, "json:"))? {
                let title = extract_from_json(item, &title_expr)?;
                let raw_url = extract_from_json(item, &url_expr)?;
                if let Some(ep_url) = wrap(raw_url, &title) {
                    line.push((title, ep_url));
                }
            }
            if !line.is_empty() {
                lines.push(line);
            }
        }
        return Ok(lines);
    }

    let doc = Html::parse_document(&page.body);
    let containers = if lines_expr.is_empty() {
        vec![doc.root_element()]
    } else {
        select_elements(doc.root_element(), &lines_expr)?
    };
    let mut lines = vec![];
    for container in containers {
        let mut line = vec![];
        for item in select_elements(container, &items_expr)? {
            let title = extract_from_element(item, &title_expr)?;
            let raw_url = extract_from_element(item, &url_expr)?;
            if let Some(ep_url) = wrap(raw_url, &title) {
                line.push((title, ep_url));
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    Ok(lines)
}

/// Runs the custom `play` stage to extract a playable video URL and its headers.
pub(super) async fn play_stream(rules: &Rules, rule: &Rule, told: &str) -> FluxResult<(String, HashMap<String, String>)> {
    let told: Value = serde_json::from_str(told).map_err(|_| nothing("这个片源没有这一话"))?;
    let by = &rule.rule["play"];
    let ep_url = text(&told, "/url");
    let vars = [
        ("url", ep_url.clone()),
        ("id", text(&told, "/id")),
        ("title", text(&told, "/title")),
    ];
    let page = fetch_stage(rules, rule, by.get("request"), &ep_url, &vars).await?;
    let url_expr = text(by, "/url");
    let base = rule.get_or("/baseUrl", &page.url);

    let extracted = if let Some(pat) = url_expr.strip_prefix("regex:") {
        extract_regex(&page.body, pat)?
    } else if is_json_expr(&url_expr) {
        let json: Value = serde_json::from_str(&page.body)
            .map_err(|_| FluxError::ParseError("自定义规则播放接口返回的不是 JSON".to_string()))?;
        extract_from_json(&json, &url_expr)?
    } else {
        let doc = Html::parse_document(&page.body);
        extract_from_element(doc.root_element(), &url_expr)?
    };

    let video_url = follow(&base, &extracted)
        .filter(|_| !extracted.is_empty())
        .ok_or_else(|| nothing("自定义规则没有提取到播放地址"))?;

    let mut headers = rule.video_headers();
    for (k, v) in header_list(by.get("headers")) {
        headers.insert(k, fill(&v, '{', &vars, str::to_string));
    }
    Ok((video_url, headers))
}

// Unified extractors

fn strip_prefix<'a>(expr: &'a str, prefix: &str) -> &'a str {
    expr.trim().strip_prefix(prefix).unwrap_or(expr.trim()).trim()
}

fn is_json_expr(expr: &str) -> bool {
    let t = expr.trim();
    t.starts_with("json:") || t.starts_with('$')
}

fn is_xpath_expr(expr: &str) -> bool {
    let t = expr.trim();
    t.starts_with("xpath:") || t.starts_with('/') || t.starts_with("./") || t.starts_with('(')
}

fn json_items<'a>(from: &'a Value, path: &str) -> FluxResult<Vec<&'a Value>> {
    Ok(json_path(from, path)?
        .into_iter()
        .flat_map(|v| v.as_array().map_or_else(|| vec![v], |a| a.iter().collect()))
        .collect())
}

fn extract_from_json(from: &Value, expr: &str) -> FluxResult<String> {
    let t = expr.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    if let Some(pat) = t.strip_prefix("regex:") {
        return extract_regex(&said(from), pat);
    }
    let path = strip_prefix(t, "json:");
    Ok(json_path(from, path)?.first().map(|v| said(v)).unwrap_or_default())
}

fn select_elements<'a>(root: ElementRef<'a>, expr: &str) -> FluxResult<Vec<ElementRef<'a>>> {
    let t = expr.trim();
    if t.is_empty() || t == "." {
        return Ok(vec![root]);
    }
    if is_xpath_expr(t) {
        let xp = strip_prefix(t, "xpath:");
        if xp == "." {
            return Ok(vec![root]);
        }
        return Ok(XPath::new(xp)?.all(root));
    }
    let sel = strip_prefix(t, "css:");
    Ok(root.select(&css(sel)?).collect())
}

fn extract_from_element(elem: ElementRef<'_>, expr: &str) -> FluxResult<String> {
    let t = expr.trim();
    if t.is_empty() || t == "." || t == "@text" {
        return Ok(text_of(elem));
    }
    if let Some(pat) = t.strip_prefix("regex:") {
        return extract_regex(&elem.html(), pat);
    }
    if is_xpath_expr(t) {
        let xp = strip_prefix(t, "xpath:");
        let (path_part, attr_part) = split_xpath_attr(xp);
        let target = if path_part.is_empty() || path_part == "." {
            Some(elem)
        } else {
            XPath::new(path_part)?.first(elem)
        };
        let Some(node) = target else { return Ok(String::new()) };
        return Ok(match attr_part {
            Some(attr) => node.attr(attr).unwrap_or_default().trim().to_string(),
            None => text_of(node),
        });
    }

    let raw = strip_prefix(t, "css:");
    let (sel_part, attr_part) = match raw.rsplit_once('@') {
        Some((s, a)) => (s.trim(), Some(a.trim())),
        None => (raw, None),
    };
    let target = if sel_part.is_empty() || sel_part == "." {
        Some(elem)
    } else {
        elem.select(&css(sel_part)?).next()
    };
    let Some(node) = target else { return Ok(String::new()) };
    Ok(match attr_part {
        None | Some("") | Some("text") => text_of(node),
        Some(attr) => node.attr(attr).unwrap_or_default().trim().to_string(),
    })
}

fn split_xpath_attr(xp: &str) -> (&str, Option<&str>) {
    if let Some((before, attr)) = xp.rsplit_once("/@") {
        if !attr.contains(['/', ']', '[']) && !attr.is_empty() {
            return (before.trim(), Some(attr.trim()));
        }
    }
    if let Some(attr) = xp.strip_prefix('@') {
        if !attr.contains(['/', ']', '[']) && !attr.is_empty() {
            return (".", Some(attr.trim()));
        }
    }
    (xp, None)
}

/// Fetches `url` and runs a single CSS / XPath / JSONPath / Regex extractor for the built-in rule debugger.
pub(super) async fn debug_extract(rules: &Rules, url: &str, expr: &str) -> FluxResult<Vec<String>> {
    let page = rules.page(url.trim(), HashMap::new()).await?;
    let t = expr.trim();
    if t.is_empty() {
        return Ok(vec![page.body.chars().take(400).collect()]);
    }
    if let Some(pat) = t.strip_prefix("regex:") {
        let m = extract_regex(&page.body, pat)?;
        return Ok(if m.is_empty() { vec![] } else { vec![m] });
    }
    if is_json_expr(t) {
        let json: Value = serde_json::from_str(&page.body)
            .map_err(|_| FluxError::ParseError("响应不是有效的 JSON".to_string()))?;
        let path = strip_prefix(t, "json:");
        return Ok(json_items(&json, path)?.into_iter().take(20).map(said).collect());
    }
    let doc = Html::parse_document(&page.body);
    if is_xpath_expr(t) {
        let xp = strip_prefix(t, "xpath:");
        let (path_part, attr_part) = split_xpath_attr(xp);
        let nodes = if path_part.is_empty() || path_part == "." {
            vec![doc.root_element()]
        } else {
            XPath::new(path_part)?.all(doc.root_element())
        };
        return Ok(nodes
            .into_iter()
            .take(20)
            .map(|n| match attr_part {
                Some(a) => n.attr(a).unwrap_or_default().trim().to_string(),
                None => text_of(n),
            })
            .filter(|s| !s.is_empty())
            .collect());
    }
    let raw = strip_prefix(t, "css:");
    let (sel_part, attr_part) = match raw.rsplit_once('@') {
        Some((s, a)) => (s.trim(), Some(a.trim())),
        None => (raw, None),
    };
    let nodes: Vec<ElementRef<'_>> = doc.select(&css(sel_part)?).take(20).collect();
    Ok(nodes
        .into_iter()
        .map(|n| match attr_part {
            None | Some("") | Some("text") => text_of(n),
            Some(a) => n.attr(a).unwrap_or_default().trim().to_string(),
        })
        .filter(|s| !s.is_empty())
        .collect())
}

fn extract_regex(haystack: &str, pattern: &str) -> FluxResult<String> {
    let re = Regex::new(pattern)
        .map_err(|_| FluxError::ParseError(format!("自定义规则里的正则无效：{pattern}")))?;
    let Some(caps) = re.captures(haystack).ok().flatten() else {
        return Ok(String::new());
    };
    let matched = caps
        .name("v")
        .or_else(|| caps.get(1))
        .or_else(|| caps.get(0))
        .map(|m| m.as_str().trim().to_string())
        .unwrap_or_default();
    Ok(matched)
}
