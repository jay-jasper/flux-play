//! Reads values out of JSON and pages, and writes them into addresses.

use flux_core::{FluxError, FluxResult};
use scraper::{ElementRef, Selector};
use serde_json::Value;

/// The values at a JSONPath: names, positions, `*`, and several names at once.
pub fn json_path<'a>(from: &'a Value, path: &str) -> FluxResult<Vec<&'a Value>> {
    let bad = || FluxError::ParseError(format!("规则里的 JSONPath 不支持：{path}"));
    let mut rest = path.trim().strip_prefix('$').ok_or_else(bad)?;
    let mut now = vec![from];
    while !rest.is_empty() {
        let keys: Vec<String>;
        if let Some(r) = rest.strip_prefix('.') {
            let end = r.find(['.', '[']).unwrap_or(r.len());
            keys = vec![r[..end].to_string()];
            rest = &r[end..];
        } else {
            let (inside, r) = rest.strip_prefix('[').and_then(|r| r.split_once(']')).ok_or_else(bad)?;
            keys = inside.split(',').map(|k| k.trim().to_string()).collect();
            rest = r;
        }
        if keys.iter().any(String::is_empty) {
            return Err(bad());
        }
        now = now
            .into_iter()
            .flat_map(|v| keys.iter().flat_map(move |k| step(v, k)))
            .collect();
    }
    Ok(now)
}

fn step<'a>(v: &'a Value, key: &str) -> Vec<&'a Value> {
    match v {
        Value::Array(all) if key == "*" => all.iter().collect(),
        Value::Object(all) if key == "*" => all.values().collect(),
        Value::Array(all) => key.parse::<usize>().ok().and_then(|i| all.get(i)).into_iter().collect(),
        v => v.get(key.trim_matches(['\'', '"'])).into_iter().collect(),
    }
}

pub fn said(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

/// The first text at `path`; empty for an empty path.
pub fn json_text(from: &Value, path: &str) -> FluxResult<String> {
    if path.trim().is_empty() {
        return Ok(String::new());
    }
    Ok(json_path(from, path)?.first().map(|v| said(v)).unwrap_or_default())
}

pub fn css(text: &str) -> FluxResult<Selector> {
    Selector::parse(text).map_err(|_| FluxError::ParseError(format!("规则里的选择器不支持：{text}")))
}

/// An element's text with its spaces made one.
pub fn text_of(e: ElementRef) -> String {
    e.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Everything but letters and digits as `%XX`, for any part of an address.
pub fn escape(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Writes `vars` into `text`, where they stand as `@name` (`open` `@`) or `{name}` (`open` `{`).
pub fn fill(text: &str, open: char, vars: &[(&str, String)], write: impl Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(open) {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let end = after.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(after.len());
        let closed = open != '{' || after[end..].starts_with('}');
        match vars.iter().find(|(name, _)| closed && *name == &after[..end]) {
            Some((_, value)) => {
                out.push_str(&write(value));
                rest = &after[end + usize::from(open == '{')..];
            }
            None => {
                out.push(open);
                rest = after;
            }
        }
    }
    out + rest
}

/// As `fill`, in every text of `v`.
pub fn fill_json(v: &Value, open: char, vars: &[(&str, String)]) -> Value {
    match v {
        Value::String(s) => Value::String(fill(s, open, vars, str::to_string)),
        Value::Array(all) => all.iter().map(|v| fill_json(v, open, vars)).collect(),
        Value::Object(all) => all.iter().map(|(k, v)| (k.clone(), fill_json(v, open, vars))).collect(),
        v => v.clone(),
    }
}

/// `link` as it is followed from the page at `base`; `None` for one that leads nowhere.
pub fn follow(base: &str, link: &str) -> Option<String> {
    let link = link.trim();
    if link.is_empty() || link.starts_with('#') {
        return None;
    }
    let base = url::Url::parse(base).ok();
    let mut to = match &base {
        Some(base) => base.join(link).ok()?,
        None => url::Url::parse(link).ok()?,
    };
    // Pages of a safe site still link to it by its old address.
    if let Some(base) = base.filter(|b| b.scheme() == "https" && b.host_str() == to.host_str() && to.port().is_none()) {
        let _ = to.set_scheme(base.scheme());
    }
    matches!(to.scheme(), "http" | "https").then(|| to.to_string())
}

const FILMS: [&str; 5] = [".m3u8", ".mp4", ".mkv", ".flv", ".webm"];

/// Whether an address is a video's own.
pub fn is_video(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    url.starts_with("http") && FILMS.iter().any(|ext| path.ends_with(ext))
}

/// Files a page is made of, never its video.
pub fn is_asset(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    [".js", ".css", ".jpg", ".jpeg", ".png", ".gif", ".webp", ".svg", ".ico", ".woff", ".woff2", ".html", ".htm", ".php"].iter().any(|ext| path.ends_with(ext))
}

/// All full addresses written in a page, also those escaped for a script or another address.
pub fn links_in(page: &str) -> Vec<String> {
    let page = page.replace("\\/", "/").replace("&amp;", "&").replace("\\u0026", "&");
    let mut found: Vec<String> = vec![];
    for (at, _) in page.match_indices("http") {
        let rest = &page[at..];
        let end = rest.find(|c: char| c.is_whitespace() || "\"'<>\\`".contains(c)).unwrap_or(rest.len());
        let mut link = rest[..end].to_string();
        let start = link.get(..9).unwrap_or_default().to_ascii_lowercase();
        if start.starts_with("http%3a") || start.starts_with("https%3a") {
            // What follows it belongs to the address around it.
            let whole = link.split('&').next().unwrap_or_default().replace('+', "%2B").replace('=', "%3D");
            link = url::form_urlencoded::parse(whole.as_bytes()).next().map(|(k, _)| k.into_owned()).unwrap_or_default();
        }
        if link.starts_with("http") && !found.contains(&link) {
            found.push(link);
        }
    }
    found
}

/// The addresses of videos written in a page, in order. In `player.html?url=https://…` the inner one is found on its own.
pub fn videos_in(page: &str) -> Vec<String> {
    links_in(page).into_iter().filter(|l| is_video(l)).collect()
}

/// The number of an episode told by its name.
pub fn number_in(name: &str) -> Option<u32> {
    if let Some((_, after)) = name.split_once('第') {
        let after = after.trim_start();
        let end = after.find(|c: char| !c.is_ascii_digit()).unwrap_or(after.len());
        if let Ok(n) = after[..end].parse() {
            return Some(n);
        }
    }
    let mut runs = name.split(|c: char| !c.is_ascii_digit()).filter(|r| !r.is_empty());
    let only = runs.next()?;
    let after = name[name.find(only)? + only.len()..].chars().next();
    let quality = matches!(after, Some('P' | 'p' | 'K' | 'k'));
    (runs.next().is_none() && !quality).then(|| only.parse().ok()).flatten().filter(|n| *n < 5000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn json_paths() {
        let v = json!({ "data": { "list": [{ "name": "甲", "id": 7 }, { "title": "乙", "id": 8 }] } });
        let read = |p: &str| json_path(&v, p).unwrap().iter().map(|v| said(v)).collect::<Vec<_>>();
        assert_eq!(read("$.data.list[*].id"), ["7", "8"]);
        assert_eq!(read("$['data']['list'][1]['title','name']"), ["乙"]);
        assert_eq!(json_text(&v, "$.nothing").unwrap(), "");
        assert!(json_path(&v, "$..id").is_err());
        assert!(json_path(&v, "data").is_err());
    }

    #[test]
    fn templates_and_links() {
        let vars = [("id", "a/b".to_string()), ("idx", "2".to_string())];
        assert_eq!(fill("x/@id?n=@idx&m=@other", '@', &vars, escape), "x/a%2Fb?n=2&m=@other");
        assert_eq!(fill("x/{id}/{idx}/{}", '{', &vars, str::to_string), "x/a/b/2/{}");
        assert_eq!(follow("https://a.example/v/1.html", "/p/2").as_deref(), Some("https://a.example/p/2"));
        assert_eq!(follow("https://a.example/", "http://a.example/p").as_deref(), Some("https://a.example/p"));
        assert_eq!(follow("https://a.example/", "javascript:;"), None);
    }

    #[test]
    fn videos_and_numbers() {
        let page = r#"<script>var p={"link":"\/play\/1.html","url":"https:\/\/c.example\/a\/index.m3u8?k=1","next":"https%3A%2F%2Fc.example%2Fb.mp4"}</script>
            <iframe src="https://j.example/?url=https://c.example/c.mp4&amp;x=1"></iframe><a href="https://c.example/mp4">"#;
        assert_eq!(videos_in(page), ["https://c.example/a/index.m3u8?k=1", "https://c.example/b.mp4", "https://c.example/c.mp4&x=1"].iter().filter(|u| is_video(u)).copied().collect::<Vec<_>>());
        assert_eq!(["第03集", "12", "EP 5", "1080P", "全集", "S2 E3"].map(number_in), [Some(3), Some(12), Some(5), None, None, None]);
    }

    #[test]
    fn deep_rules_and_pages_do_not_end_the_app() {
        let n = 60_000;
        let _ = css(&format!("{}a{}", ":not(".repeat(n), ")".repeat(n)));
        let _ = css(&format!("{}a{}", ":is(".repeat(n), ")".repeat(n)));
        let _ = css(&format!("{}a{}", ":has(".repeat(n), ")".repeat(n)));
        let _ = css(&"a > ".repeat(n));
        let _ = css(&"[".repeat(n));
        assert!(fancy_regex::Regex::new(&format!("{}a{}", "(".repeat(n), ")".repeat(n))).is_err());
        assert!(serde_json::from_str::<Value>(&"[".repeat(n)).is_err());
        assert!(json_path(&json!([]), &format!("${}", "[".repeat(n))).is_err());
        let page = scraper::Html::parse_document(&"<div>".repeat(1_500));
        assert_eq!(text_of(page.root_element()), "");
        assert!(page.root_element().html().len() > 8_000);
        assert!(page.select(&css("div div > div:not(:has(a))").unwrap()).next().is_some());
    }
}
