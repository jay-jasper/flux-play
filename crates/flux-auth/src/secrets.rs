//! What in the settings only its owner may see, for a backup that can be handed on.

use serde_json::Value;

/// Parts of a setting's or field's name that say it holds a secret.
const NAMES: &[&str] = &["key", "token", "secret", "pass", "password", "passwd", "pin", "cookie", "apikey", "authorization", "auth"];
/// In a structure, where a plain `key` is mostly a name of something.
const FIELDS: &[&str] = &["token", "secret", "pass", "password", "passwd", "cookie", "apikey", "api_key", "authorization"];
/// Names of a query's parts that give access.
const QUERY: &[&str] = &["token", "key", "apikey", "api_key", "password", "passwd", "pass", "pwd", "secret", "auth", "access_token", "passkey", "sig"];

/// The setting as it may be written, or `None` when it is a secret itself.
pub fn without(name: &str, value: &str) -> Option<String> {
    let name = name.to_ascii_lowercase();
    if name.split(['_', '-', '.']).any(|part| NAMES.contains(&part)) {
        return None;
    }
    if is_address(value) {
        // Without its password the address would only fail.
        return (!opens(value)).then(|| value.to_string());
    }
    if value.starts_with(['{', '[']) {
        if let Ok(mut json) = serde_json::from_str::<Value>(value) {
            return Some(if clean(&mut json) { json.to_string() } else { value.to_string() });
        }
    }
    Some(value.to_string())
}

/// Empties the secrets in it; whether there were any.
fn clean(json: &mut Value) -> bool {
    match json {
        Value::String(s) if is_address(s) && opens(s) => {
            *s = bare(s);
            true
        }
        Value::Array(all) => all.iter_mut().fold(false, |had, v| clean(v) | had),
        Value::Object(all) => all.iter_mut().fold(false, |had, (name, v)| {
            let secret = FIELDS.contains(&name.to_ascii_lowercase().as_str()) && v.as_str().is_some_and(|s| !s.is_empty());
            if secret {
                *v = Value::String(String::new());
            }
            (secret || clean(v)) | had
        }),
        _ => false,
    }
}

fn is_address(s: &str) -> bool {
    s.contains("://") && !s.contains(char::is_whitespace) && s.find("://").is_some_and(|i| s[..i].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+'))
}

/// `(scheme://, account, the rest)`.
fn parts(address: &str) -> (&str, &str, &str) {
    let from = address.find("://").map_or(0, |i| i + 3);
    let host = address[from..].find(['/', '?', '#']).map_or(address.len(), |i| from + i);
    match address[from..host].rfind('@') {
        Some(at) => (&address[..from], &address[from..from + at], &address[from + at + 1..]),
        None => (&address[..from], "", &address[from..]),
    }
}

fn is_secret(pair: &str) -> bool {
    pair.split_once('=').is_some_and(|(name, value)| !value.is_empty() && QUERY.contains(&name.to_ascii_lowercase().as_str()))
}

/// The address gives access by an account or a token in it.
fn opens(address: &str) -> bool {
    let (_, account, rest) = parts(address);
    !account.is_empty() || rest.split_once('?').is_some_and(|(_, query)| query.split(['&', '#']).any(is_secret))
}

/// The address without its account and tokens.
fn bare(address: &str) -> String {
    let (scheme, _, rest) = parts(address);
    let Some((path, query)) = rest.split_once('?') else { return format!("{scheme}{rest}") };
    let kept: Vec<String> = query
        .split('&')
        .map(|pair| if is_secret(pair) { format!("{}=", pair.split('=').next().unwrap_or_default()) } else { pair.to_string() })
        .collect();
    format!("{scheme}{path}?{}", kept.join("&"))
}

#[cfg(test)]
mod tests {
    use super::without;

    #[test]
    fn secrets_go_and_the_rest_stays() {
        for name in ["ui_ai_api_key", "ui_bangumi_token", "debrid_rd_token", "ui_cloud_sync_secret", "ui_subsonic_pass", "ui_lan_web_pin", "ui_whisper_key"] {
            assert_eq!(without(name, "x"), None, "{name}");
        }
        assert_eq!(without("ui_webdav", "https://me:pw@nas.example/dav"), None);
        assert_eq!(without("overseas_proxy", "http://127.0.0.1:7890").as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(without("m3u", "https://tv.example/get.php?username=a&password=b"), None);
        assert_eq!(without("m3u", "https://tv.example/list.m3u?type=hls").as_deref(), Some("https://tv.example/list.m3u?type=hls"));
        assert_eq!(without("ui_appearance", "dark").as_deref(), Some("dark"));
        assert_eq!(without("ui_searches_home", r#"["key"]"#).as_deref(), Some(r#"["key"]"#));
    }

    #[test]
    fn inside_a_list_only_the_secret_part_goes() {
        let rules = r#"[{"name":"甲","key":"a","url":"https://jackett.example/api?apikey=123&t=search&q={keyword}","headers":{"Cookie":"id=1"}},{"name":"乙","url":"https://u:p@b.example/x","script":"const token = 1;"}]"#;
        let kept = without("rules", rules).unwrap();
        for gone in ["123", "id=1", "u:p"] {
            assert!(!kept.contains(gone), "{gone}");
        }
        for stays in ["\"key\":\"a\"", "https://jackett.example/api?apikey=&t=search&q={keyword}", "https://b.example/x", "const token = 1;"] {
            assert!(kept.contains(stays), "{stays}");
        }
    }
}
