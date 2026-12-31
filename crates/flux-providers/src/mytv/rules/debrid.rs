//! Cloud Debrid acceleration (Real-Debrid / TorBox) for instant magnet playback,
//! plus Alist / OpenList cloud-drive search & direct-link streaming.

use std::collections::HashMap;
use std::time::Duration;

use flux_auth::LocalAuthStore;
use flux_core::{FluxError, FluxResult, RoutePolicy};
use flux_net::{NetworkRouter, RequestOptions};
use serde_json::{Value, json};

use crate::json::{list, text};

use super::read::said;
use super::{Format, Line, Rule, Rules, nothing};

const RD_TOKEN_KEY: &str = "debrid_rd_token";
const TB_TOKEN_KEY: &str = "debrid_tb_token";

/// Tries to resolve a `magnet:` URI into an instant high-speed HTTP URL via Real-Debrid or TorBox
/// if the user has configured an API token in Settings. Returns `None` to fall back to local BT.
pub(super) async fn try_resolve_magnet(router: &NetworkRouter, auth: &LocalAuthStore, magnet: &str) -> Option<String> {
    if !magnet.starts_with("magnet:") {
        return None;
    }
    if let Some(token) = auth.get_setting(RD_TOKEN_KEY).filter(|s| !s.trim().is_empty()) {
        if let Ok(url) = resolve_real_debrid(router, token.trim(), magnet).await {
            return Some(url);
        }
    }
    if let Some(token) = auth.get_setting(TB_TOKEN_KEY).filter(|s| !s.trim().is_empty()) {
        if let Ok(url) = resolve_torbox(router, token.trim(), magnet).await {
            return Some(url);
        }
    }
    None
}

async fn resolve_real_debrid(router: &NetworkRouter, token: &str, magnet: &str) -> FluxResult<String> {
    let mut headers = HashMap::new();
    headers.insert("Authorization".to_string(), format!("Bearer {token}"));
    let opts = RequestOptions { headers, timeout: Duration::from_secs(12), max_retries: 0 };

    let added = router
        .post_form(RoutePolicy::Direct, "https://api.real-debrid.com/rest/1.0/torrents/addMagnet", &[("magnet", magnet)], &opts)
        .await?;
    let added_json: Value = serde_json::from_slice(&added.body).map_err(|_| nothing("Real-Debrid 响应无效"))?;
    let id = text(&added_json, "/id");
    if id.is_empty() {
        return Err(nothing("Real-Debrid 未返回任务 ID"));
    }

    let _ = router
        .post_form(RoutePolicy::Direct, &format!("https://api.real-debrid.com/rest/1.0/torrents/selectFiles/{id}"), &[("files", "all")], &opts)
        .await;

    let info: Value = router
        .get_json(RoutePolicy::Direct, &format!("https://api.real-debrid.com/rest/1.0/torrents/info/{id}"), &opts)
        .await?;
    let link = list(&info, "/links").first().map(said).unwrap_or_default();
    if link.is_empty() {
        return Err(nothing("Real-Debrid 尚未缓存该磁力"));
    }

    let unres = router
        .post_form(RoutePolicy::Direct, "https://api.real-debrid.com/rest/1.0/unrestrict/link", &[("link", link.as_str())], &opts)
        .await?;
    let unres_json: Value = serde_json::from_slice(&unres.body).map_err(|_| nothing("Real-Debrid 解析直链失败"))?;
    let download = text(&unres_json, "/download");
    if download.starts_with("http") { Ok(download) } else { Err(nothing("Real-Debrid 未返回直链")) }
}

async fn resolve_torbox(router: &NetworkRouter, token: &str, magnet: &str) -> FluxResult<String> {
    let mut headers = HashMap::new();
    headers.insert("Authorization".to_string(), format!("Bearer {token}"));
    let opts = RequestOptions { headers, timeout: Duration::from_secs(12), max_retries: 0 };

    let created = router
        .post_form(RoutePolicy::Direct, "https://api.torbox.app/v1/api/torrents/createtorrent", &[("magnet", magnet)], &opts)
        .await?;
    let created_json: Value = serde_json::from_slice(&created.body).map_err(|_| nothing("TorBox 响应无效"))?;
    let tid = created_json.pointer("/data/torrent_id").map(said).unwrap_or_default();
    if tid.is_empty() {
        return Err(nothing("TorBox 未返回任务 ID"));
    }

    let dl: Value = router
        .get_json(
            RoutePolicy::Direct,
            &format!("https://api.torbox.app/v1/api/torrents/requestdl?token={token}&torrent_id={tid}&file_id=0"),
            &opts,
        )
        .await?;
    let url = text(&dl, "/data");
    if url.starts_with("http") { Ok(url) } else { Err(nothing("TorBox 未返回直链")) }
}

// Alist / OpenList cloud-drive anime source

/// Recognizes `{ "format": "alist", "name": "...", "url": "https://...", "token"?: "..." }`.
pub(super) fn alist_from_value(v: &Value, from: &str) -> Option<(Vec<Rule>, usize)> {
    if !text(v, "/format").eq_ignore_ascii_case("alist") {
        return None;
    }
    let url = text(v, "/url").trim_end_matches('/').to_string();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Some((vec![], 1));
    }
    let name = match text(v, "/name") {
        n if n.is_empty() => "Alist 网盘".to_string(),
        n => n,
    };
    Some((
        vec![Rule {
            name,
            format: Format::Alist,
            rule: json!({ "url": url, "token": text(v, "/token"), "parent": text(v, "/parent") }),
            from: from.to_string(),
            off: false,
        }],
        0,
    ))
}

pub(super) async fn alist_search(rules: &Rules, rule: &Rule, words: &str) -> FluxResult<Vec<(String, String, String)>> {
    let base = rule.get("/url").trim_end_matches('/').to_string();
    let parent = rule.get_or("/parent", "/");
    let mut headers = HashMap::new();
    let token = rule.get("/token");
    if !token.is_empty() {
        headers.insert("Authorization".to_string(), token);
    }
    let opts = RequestOptions { headers, timeout: Duration::from_secs(10), max_retries: 0 };
    let body = json!({ "parent": parent, "keywords": words, "scope": 2, "page": 1, "per_page": 30 });
    let resp = rules
        .router
        .post_json(RoutePolicy::Direct, &format!("{base}/api/fs/search"), &body, &opts)
        .await?;
    let json: Value = serde_json::from_slice(&resp.body).map_err(|_| FluxError::ParseError("Alist 搜索返回格式无效".to_string()))?;
    let items = list(&json, "/data/content");
    if items.is_empty() {
        return Ok(vec![]);
    }
    // Group matched video files under the searched anime title so Bangumi matching links directly to it.
    Ok(vec![(words.to_string(), words.to_string(), String::new())])
}

pub(super) async fn alist_episodes(rules: &Rules, rule: &Rule, words: &str) -> FluxResult<Vec<Line>> {
    let base = rule.get("/url").trim_end_matches('/').to_string();
    let parent = rule.get_or("/parent", "/");
    let mut headers = HashMap::new();
    let token = rule.get("/token");
    if !token.is_empty() {
        headers.insert("Authorization".to_string(), token);
    }
    let opts = RequestOptions { headers: headers.clone(), timeout: Duration::from_secs(10), max_retries: 0 };
    let body = json!({ "parent": parent, "keywords": words, "scope": 2, "page": 1, "per_page": 60 });
    let resp = rules
        .router
        .post_json(RoutePolicy::Direct, &format!("{base}/api/fs/search"), &body, &opts)
        .await?;
    let json: Value = serde_json::from_slice(&resp.body).map_err(|_| FluxError::ParseError("Alist 搜索返回格式无效".to_string()))?;

    let mut line: Line = vec![];
    for item in list(&json, "/data/content") {
        if item.get("is_dir").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let name = text(item, "/name");
        let dir = text(item, "/parent");
        let full_path = format!("{}/{}", dir.trim_end_matches('/'), name);
        let get_resp = rules
            .router
            .post_json(RoutePolicy::Direct, &format!("{base}/api/fs/get"), &json!({ "path": full_path }), &opts)
            .await;
        if let Ok(r) = get_resp {
            if let Ok(v) = serde_json::from_slice::<Value>(&r.body) {
                let raw_url = text(&v, "/data/raw_url");
                if raw_url.starts_with("http") {
                    line.push((name, raw_url));
                }
            }
        }
    }
    Ok(if line.is_empty() { vec![] } else { vec![line] })
}
