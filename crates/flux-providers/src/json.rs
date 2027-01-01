//! Reads the loosely typed JSON of the platforms: numbers sent as text, absent and empty fields.

use flux_core::{FluxError, FluxResult};
use serde_json::Value;

/// The text at `pointer`, a number as its digits; empty when there is none.
pub fn text(v: &Value, pointer: &str) -> String {
    match v.pointer(pointer) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// The first of `pointers` with text.
pub fn first_text(v: &Value, pointers: &[&str]) -> String {
    pointers.iter().map(|p| text(v, p)).find(|s| !s.is_empty()).unwrap_or_default()
}

/// The number at `pointer`, `0` when there is none.
pub fn number(v: &Value, pointer: &str) -> u64 {
    match v.pointer(pointer) {
        Some(Value::Number(n)) => n.as_u64().unwrap_or_else(|| n.as_f64().unwrap_or(0.0).max(0.0) as u64),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0).max(0.0) as u64,
        _ => 0,
    }
}

/// The text of a little HTML: without a search's highlighting tags and with its entities read.
pub fn plain(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&").trim().to_string()
}

pub fn list<'a>(v: &'a Value, pointer: &str) -> &'a [Value] {
    v.pointer(pointer).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// A count as people write it: `1.2万`, `3.4K`, `1,234 views`.
pub fn count(text: &str) -> u64 {
    let text = text.trim().replace(',', "");
    let digits = text.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(text.len());
    let Ok(n) = text[..digits].parse::<f64>() else { return 0 };
    let unit = match text[digits..].trim_start().chars().next() {
        Some('万' | '萬') => 1e4,
        Some('亿' | '億') => 1e8,
        Some('K' | 'k') => 1e3,
        Some('M') => 1e6,
        Some('B') => 1e9,
        _ => 1.0,
    };
    (n * unit).round() as u64
}

/// The JSON value that starts right after `marker` in a page.
pub fn embedded(page: &str, marker: &str) -> Option<Value> {
    let start = page.find(marker)? + marker.len();
    let rest = page[start..].trim_start().trim_start_matches('=');
    serde_json::Deserializer::from_str(rest).into_iter::<Value>().next()?.ok()
}

/// The answer of `who`, or its refusal: a `code` other than `fine`. One without a code is taken as it is.
pub fn accepted(json: Value, code: &str, fine: i64, who: &str) -> FluxResult<Value> {
    let Ok(told) = text(&json, code).parse::<i64>() else { return Ok(json) };
    if told == fine {
        return Ok(json);
    }
    let why = first_text(&json, &["/message", "/msg", "/errorMsg"]);
    Err(FluxError::Network(if why.is_empty() { format!("{who}拒绝了请求（{told}）") } else { format!("{who}：{why}（{told}）") }))
}

/// Encodes `text` for a query.
pub fn encode(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// 64 random bits from the OS-seeded hasher.
pub fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher, RandomState};
    RandomState::new().build_hasher().finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_loose_values() {
        let v = serde_json::json!({ "a": " x ", "b": 7, "c": "12.6", "d": null });
        assert_eq!(text(&v, "/a"), "x");
        assert_eq!(first_text(&v, &["/d", "/b"]), "7");
        assert_eq!(number(&v, "/c"), 12);
        assert_eq!(count("1.2万"), 12_000);
        assert_eq!(count("1,234 views"), 1234);
        assert_eq!(count("3.4M次观看"), 3_400_000);
        assert_eq!(count("无"), 0);
        let refused = accepted(serde_json::json!({ "ret": 401, "msg": "慢点" }), "/ret", 200, "喜马拉雅").unwrap_err();
        assert_eq!(refused.to_string(), "网络错误：喜马拉雅：慢点（401）");
        assert!(accepted(serde_json::json!({ "code": "0" }), "/code", 0, "x").is_ok());
        assert_eq!(embedded("<script>_D = {\"k\":1};x()", "_D"), Some(serde_json::json!({ "k": 1 })));
    }
}
