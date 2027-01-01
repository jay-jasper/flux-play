//! Services of the user's own that load torrents for them (Real-Debrid, TorBox), and videos on an
//! Alist or OpenList drive.

use std::collections::HashMap;
use std::time::Duration;

use flux_auth::LocalAuthStore;
use flux_core::{FluxError, FluxResult, RoutePolicy};
use flux_net::{HttpResponse, NetworkRouter, RequestOptions};
use flux_stream::torrent::{pick_video_file, video_mime};
use serde_json::{Value, json};

use crate::json::{first_text, list, text};

use super::read::said;
use super::{Format, Line, Rule, Rules, nothing};

const RD_TOKEN_KEY: &str = "debrid_rd_token";
const TB_TOKEN_KEY: &str = "debrid_tb_token";
/// The service is asked no longer: the torrent itself plays then.
const PATIENCE: Duration = Duration::from_secs(12);

/// Where the services are.
pub(super) struct Services {
    pub real_debrid: String,
    pub torbox: String,
}

impl Default for Services {
    fn default() -> Self {
        Self { real_debrid: "https://api.real-debrid.com/rest/1.0".to_string(), torbox: "https://api.torbox.app/v1/api".to_string() }
    }
}

fn with_token(token: &str) -> RequestOptions {
    RequestOptions { headers: HashMap::from([("Authorization".to_string(), format!("Bearer {token}"))]), timeout: Duration::from_secs(8), max_retries: 0 }
}

/// An answer in JSON. What is said of failures names no address: it may hold the token.
fn told(got: FluxResult<HttpResponse>, who: &str) -> FluxResult<Value> {
    let got = got.map_err(|_| nothing(&format!("{who} 没有回应")))?;
    // Who pays for a service does not want its torrents loaded by this computer instead.
    if got.status == 401 || got.status == 403 {
        return Err(FluxError::InvalidArgument(format!("{who} 不认这个令牌，请在设置的片源里更新或清空它")));
    }
    if got.status >= 400 {
        return Err(nothing(&format!("{who} 拒绝了请求（HTTP {}）", got.status)));
    }
    Ok(serde_json::from_slice(&got.body).unwrap_or_default())
}

/// The place `so` of a magnet link names, or what the app wrote behind the address of a file.
fn wanted_in(link: &str) -> Option<usize> {
    let after = link.split_once("&so=").or_else(|| link.split_once("#so="))?.1;
    after.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// The video to play among files of `(id, name, size)`.
fn choose(files: &[(String, String, u64)], wanted: Option<usize>) -> Option<(usize, String)> {
    let named: Vec<(String, u64)> = files.iter().map(|f| (f.1.clone(), f.2)).collect();
    pick_video_file(&named, wanted).map(|(at, ..)| (at, files[at].0.clone()))
}

fn files_of(all: &[Value], names: &[&str], size: &str) -> Vec<(String, String, u64)> {
    let of = |f: &Value| (f.get("id").map(said).unwrap_or_default(), first_text(f, names), f.pointer(size).and_then(Value::as_u64).unwrap_or(0));
    all.iter().map(of).collect()
}

impl Services {
    /// A direct link to the video of a torrent, or why the user's services have none. `None` without a service.
    pub async fn find(&self, router: &NetworkRouter, auth: &LocalAuthStore, link: &str) -> Option<FluxResult<String>> {
        let token = |key: &str| auth.get_setting(key).map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        let (rd, tb) = (token(RD_TOKEN_KEY), token(TB_TOKEN_KEY));
        if rd.is_none() && tb.is_none() {
            return None;
        }
        let wanted = wanted_in(link);
        let magnet = if link.starts_with("magnet:") {
            link.split("&so=").next().unwrap_or(link).to_string()
        } else {
            let file = router.get_response(RoutePolicy::Direct, link.split("#so=").next()?, &super::options(HashMap::new())).await.ok()?;
            flux_stream::magnet_of(&file.body)?
        };
        let late = |who: &'static str| move |_| nothing(&format!("{who} 没有回应"));
        let mut failed = None;
        if let Some(token) = rd {
            match tokio::time::timeout(PATIENCE, self.real_debrid(router, &token, &magnet, wanted)).await.map_err(late("Real-Debrid")).and_then(|r| r) {
                Ok(url) => return Some(Ok(url)),
                Err(e) => failed = Some(e),
            }
        }
        if let Some(token) = tb {
            match tokio::time::timeout(PATIENCE, self.torbox(router, &token, &magnet, wanted)).await.map_err(late("TorBox")).and_then(|r| r) {
                Ok(url) => return Some(Ok(url)),
                // A refused token is what the user can mend.
                Err(e) if !matches!(failed, Some(FluxError::InvalidArgument(_))) => failed = Some(e),
                Err(_) => {}
            }
        }
        failed.map(Err)
    }

    async fn real_debrid(&self, router: &NetworkRouter, token: &str, magnet: &str, wanted: Option<usize>) -> FluxResult<String> {
        const WHO: &str = "Real-Debrid";
        let (at, opts) = (&self.real_debrid, with_token(token));
        let post = async |path: String, form: &[(&str, &str)]| told(router.post_form(RoutePolicy::Direct, &format!("{at}{path}"), form, &opts).await, WHO);
        let id = text(&post("/torrents/addMagnet".to_string(), &[("magnet", magnet)]).await?, "/id");
        if id.is_empty() {
            return Err(nothing("Real-Debrid 未返回任务 ID"));
        }
        let find = async {
            let info = async || told(router.get_response(RoutePolicy::Direct, &format!("{at}/torrents/info/{id}"), &opts).await, WHO);
            let files = files_of(list(&info().await?, "/files"), &["/path"], "/bytes");
            let (_, file) = choose(&files, wanted).ok_or_else(|| nothing("Real-Debrid 里没有这个视频"))?;
            post(format!("/torrents/selectFiles/{id}"), &[("files", &file)]).await?;
            // One file was chosen, so the only link is its own.
            let link = list(&info().await?, "/links").first().map(said).filter(|l| !l.is_empty()).ok_or_else(|| nothing("Real-Debrid 尚未缓存该磁力"))?;
            let direct = text(&post("/unrestrict/link".to_string(), &[("link", &link)]).await?, "/download");
            if direct.starts_with("http") { Ok(direct) } else { Err(nothing("Real-Debrid 未返回直链")) }
        };
        let found = find.await;
        if found.is_err() {
            // It would go on loading there, and count.
            let _ = router.delete(RoutePolicy::Direct, &format!("{at}/torrents/delete/{id}"), &opts).await;
        }
        found
    }

    async fn torbox(&self, router: &NetworkRouter, token: &str, magnet: &str, wanted: Option<usize>) -> FluxResult<String> {
        const WHO: &str = "TorBox";
        let (at, opts) = (&self.torbox, with_token(token));
        let form = [("magnet", magnet), ("add_only_if_cached", "true")];
        let made = told(router.post_form(RoutePolicy::Direct, &format!("{at}/torrents/createtorrent"), &form, &opts).await, WHO)?;
        let id = made.pointer("/data/torrent_id").map(said).filter(|i| !i.is_empty()).ok_or_else(|| nothing("TorBox 未返回任务 ID"))?;
        let info = told(router.get_response(RoutePolicy::Direct, &format!("{at}/torrents/mylist?id={id}&bypass_cache=true"), &opts).await, WHO)?;
        let files = files_of(list(&info, "/data/files"), &["/name", "/short_name"], "/size");
        let (_, file) = choose(&files, wanted).ok_or_else(|| nothing("TorBox 里没有这个视频"))?;
        // The service takes the token of this one request in its address alone.
        let url = format!("{at}/torrents/requestdl?token={}&torrent_id={id}&file_id={file}", super::read::escape(token));
        let direct = text(&told(router.get_response(RoutePolicy::Direct, &url, &opts).await, WHO)?, "/data");
        if direct.starts_with("http") { Ok(direct) } else { Err(nothing("TorBox 未返回直链")) }
    }
}

// Alist / OpenList cloud-drive anime source

/// What an episode begins with that is a file on the drive: its link is asked for when it plays, as links expire.
pub(super) const ALIST_FILE: &str = "alist:";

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
    let rule = json!({ "url": url, "token": text(v, "/token"), "parent": text(v, "/parent") });
    Some((vec![Rule { name, format: Format::Alist, rule, from: from.to_string(), off: false }], 0))
}

async fn alist(rules: &Rules, rule: &Rule, what: &str, body: &Value) -> FluxResult<Value> {
    let token = rule.get("/token");
    let headers = if token.is_empty() { HashMap::new() } else { HashMap::from([("Authorization".to_string(), token)]) };
    let opts = RequestOptions { headers, timeout: Duration::from_secs(8), max_retries: 0 };
    let got = rules.router.post_json(RoutePolicy::Direct, &format!("{}/api/fs/{what}", rule.get("/url").trim_end_matches('/')), body, &opts).await?;
    let json: Value = serde_json::from_slice(&got.body).map_err(|_| FluxError::ParseError("Alist 返回的不是有效 JSON".to_string()))?;
    match json.get("code").and_then(Value::as_u64) {
        Some(200) | None => Ok(json),
        Some(code) => Err(FluxError::Network(format!("Alist 拒绝了请求（{code} {}）", text(&json, "/message")))),
    }
}

/// The videos with these words in their names, as `(name, path)`.
async fn videos(rules: &Rules, rule: &Rule, words: &str) -> FluxResult<Vec<(String, String)>> {
    let ask = json!({ "parent": rule.get_or("/parent", "/"), "keywords": words, "scope": 2, "page": 1, "per_page": 200 });
    let json = alist(rules, rule, "search", &ask).await?;
    let file = |item: &Value| {
        let name = text(item, "/name");
        let is_video = item.get("is_dir").and_then(Value::as_bool) != Some(true) && video_mime(&name).is_some();
        is_video.then(|| (name.clone(), format!("{}/{name}", text(item, "/parent").trim_end_matches('/'))))
    };
    Ok(list(&json, "/data/content").iter().filter_map(file).collect())
}

pub(super) async fn alist_search(rules: &Rules, rule: &Rule, words: &str) -> FluxResult<Vec<(String, String, String)>> {
    // They stand together under the title that was searched for.
    let found = videos(rules, rule, words).await?;
    Ok(if found.is_empty() { vec![] } else { vec![(words.to_string(), words.to_string(), String::new())] })
}

pub(super) async fn alist_episodes(rules: &Rules, rule: &Rule, words: &str) -> FluxResult<Vec<Line>> {
    let mut line: Line = videos(rules, rule, words).await?.into_iter().map(|(name, path)| (name, format!("{ALIST_FILE}{path}"))).collect();
    line.sort();
    Ok(if line.is_empty() { vec![] } else { vec![line] })
}

pub(super) async fn alist_link(rules: &Rules, rule: &Rule, path: &str) -> FluxResult<String> {
    let url = text(&alist(rules, rule, "get", &json!({ "path": path })).await?, "/data/raw_url");
    if url.starts_with("http") { Ok(url) } else { Err(nothing("网盘没有给出这个文件的地址")) }
}
