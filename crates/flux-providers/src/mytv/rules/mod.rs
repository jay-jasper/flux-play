//! Sources that the user adds as rules: how a site is searched and where its episodes are. The
//! formats are those of Kazumi, Animeko and Stremio's addons; the app brings no rules of its own.

mod address;
mod custom;
mod debrid;
mod js;
mod maccms;
mod read;
mod rss;
mod xpath;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use base64::Engine;
use fancy_regex::Regex;
use flux_auth::LocalAuthStore;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use futures_util::future::join_all;
use scraper::Html;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::json::{first_text, list, text};
use read::{css, escape, fill, fill_json, follow, is_video, json_path, json_text, number_in, text_of, videos_in};
use xpath::XPath;

/// What the ids of titles found by rules begin with.
pub const RULE: &str = "rule:";
const SETTING: &str = "mytv_rules";
/// A search ends after this long, with what was found: the app itself waits 20 seconds.
const PATIENCE: Duration = Duration::from_secs(16);
const AT_ONCE: usize = 24;
/// The newest rules of Kazumi that are understood here.
const KAZUMI_API: u32 = 10;
/// Stremio's own catalogue of titles, without any video: addons that give only streams go by its ids.
const TITLES: &str = "https://v3-cinemeta.strem.io";
/// How deep players are looked for in the frames of a page.
const FRAMES: usize = 3;
/// What an episode of `AnimekoJson` begins with that has yet to be asked for: JSON of what is known of it.
const PLAY: &str = "play:";
const STREAMS: &str = "streams:";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Kazumi,
    Animeko,
    /// Animeko's sources that answer in JSON.
    AnimekoJson,
    Stremio,
    /// MacCMS v10 (苹果CMS) JSON or XML collection API.
    MacCms,
    /// FluxPlay universal lightweight JSON custom rule.
    Custom,
    /// RSS 2.0 / Atom / Torznab anime magnet & torrent feed.
    Rss,
    /// Built-in QuickJS sandbox extension (Miru / Sora).
    Js,
    /// Alist / OpenList cloud-drive anime source.
    Alist,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Rule {
    pub(super) name: String,
    pub(super) format: Format,
    pub(super) rule: Value,
    /// The address it came from, to ask again; empty for pasted ones.
    pub(super) from: String,
    #[serde(default)]
    pub(super) off: bool,
}

/// A rule as the app shows it.
#[derive(Debug, Clone, Serialize)]
pub struct RuleInfo {
    pub name: String,
    pub format: Format,
    pub site: String,
    pub off: bool,
}

/// A rule that can be added.
#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub name: String,
    pub format: Format,
    pub site: String,
    /// One of this name is here already: it would be replaced.
    pub had: bool,
}

/// How far a rule comes with a title everybody has.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub titles: usize,
    pub episodes: usize,
    /// `stream`, `page` for one that only its page plays, or empty.
    pub plays: &'static str,
    /// Why it does not.
    pub why: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    pub entries: Vec<Found>,
    /// Of kinds this app cannot use, or broken.
    pub skipped: usize,
}

/// The most a page or list of a site may have.
const PAGE: usize = 16 << 20;

pub struct Rules {
    router: Arc<NetworkRouter>,
    /// For what scripts ask for: it does not lead into the user's own network.
    scripts: Arc<NetworkRouter>,
    debrid: debrid::Services,
    auth: Arc<LocalAuthStore>,
    all: RwLock<Vec<Rule>>,
    titles: String,
    /// What the last preview found.
    seen: Mutex<Vec<Rule>>,
}

/// A line of a title: its episodes as `(name, where)`.
pub(super) type Line = Vec<(String, String)>;

pub(super) struct Page {
    pub(super) url: String,
    pub(super) body: String,
}

impl Rule {
    pub(super) fn get(&self, pointer: &str) -> String {
        text(&self.rule, pointer)
    }
    pub(super) fn get_or(&self, pointer: &str, or: &str) -> String {
        Some(self.get(pointer)).filter(|s| !s.is_empty()).unwrap_or_else(|| or.to_string())
    }
    /// The videos a page names: what the rule itself looks for first, then all that look like one.
    fn videos_in(&self, page: &str) -> Vec<String> {
        let mut found = vec![];
        if let Some(by) = Some(self.get("/matchVideo/matchVideoUrl")).filter(|p| !p.is_empty()).and_then(|p| Regex::new(&p).ok()) {
            for link in read::links_in(page) {
                if let Ok(Some(m)) = by.captures(&link) {
                    let url = m.name("v").map_or(link.as_str(), |v| v.as_str()).to_string();
                    if !read::is_asset(&url) && url.starts_with("http") && !found.contains(&url) {
                        found.push(url);
                    }
                }
            }
        }
        for url in videos_in(page) {
            if !found.contains(&url) {
                found.push(url);
            }
        }
        found
    }
    /// The number of an episode, by the rule's own pattern where it has one.
    fn number_of(&self, name: &str, pattern: &str) -> Option<u32> {
        let own = Regex::new(pattern).ok().filter(|_| !pattern.is_empty());
        let told = own.and_then(|r| r.captures(name).ok().flatten().and_then(|c| c.name("ep").or(c.get(0)).map(|m| m.as_str().to_string())));
        told.and_then(|t| number_in(&t)).or_else(|| number_in(name))
    }
    pub(super) fn site(&self) -> String {
        let url = match self.format {
            Format::Kazumi => first_text(&self.rule, &["/baseURL", "/searchURL", "/searchApiConfig/request/url"]),
            Format::Animeko => first_text(&self.rule, &["/rawBaseUrl", "/searchUrl"]),
            Format::AnimekoJson => first_text(&self.rule, &["/baseUrl", "/search/request/url"]),
            Format::Stremio => self.get("/base"),
            Format::MacCms => self.get("/api"),
            Format::Custom => custom::site_url(self),
            Format::Rss => self.get("/url"),
            Format::Js => first_text(&self.rule, &["/website", "/scriptUrl"]),
            Format::Alist => self.get("/url"),
        };
        // `{keyword}` may stand anywhere in it.
        url::Url::parse(&url).map(|u| format!("{}/", u.origin().ascii_serialization())).unwrap_or_default()
    }
    pub(super) fn headers(&self) -> HashMap<String, String> {
        let agent = self.get("/userAgent");
        let mut to: HashMap<String, String> = HashMap::new();
        if !agent.is_empty() {
            to.insert("User-Agent".to_string(), agent);
        }
        if matches!(self.format, Format::Kazumi | Format::Animeko) {
            to.insert("Referer".to_string(), self.site());
            to.insert("Accept-Language".to_string(), "zh-CN,zh;q=0.9,en;q=0.6".to_string());
        }
        to
    }
    /// What its videos are asked for with.
    pub(super) fn video_headers(&self) -> HashMap<String, String> {
        let mut to = self.headers();
        to.remove("Referer");
        let referer = first_text(&self.rule, &["/referer", "/matchVideo/addHeadersToVideo/referer", "/play/referer"]);
        if !referer.is_empty() {
            to.insert("Referer".to_string(), referer);
        }
        let agent = self.get("/matchVideo/addHeadersToVideo/userAgent");
        if !agent.is_empty() {
            to.entry("User-Agent".to_string()).or_insert(agent);
        }
        let cookies = self.get("/matchVideo/cookies").lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("; ");
        if !cookies.is_empty() {
            to.insert("Cookie".to_string(), cookies);
        }
        to
    }
}

pub(super) fn nothing(what: &str) -> FluxError {
    FluxError::NotFound(what.to_string())
}

fn same(a: &Rule, b: &Rule) -> bool {
    a.name.eq_ignore_ascii_case(&b.name)
}

/// Why an address could not be read, for who typed it.
fn plainly(e: FluxError) -> FluxError {
    nothing(&match e {
        FluxError::Network(why) if why.starts_with("HTTP 404") => "这个地址不存在（404），检查一下有没有写错".to_string(),
        FluxError::Network(why) if why.starts_with("HTTP ") => format!("对方网站拒绝了请求（{why}）"),
        FluxError::Network(_) => "连不上这个地址，检查一下地址和网络".to_string(),
        FluxError::NetworkTimeout(_) => "这个地址太久没有回应，可以再试一次".to_string(),
        other => return other,
    })
}

pub(super) fn options(headers: HashMap<String, String>) -> RequestOptions {
    RequestOptions { headers, timeout: Duration::from_secs(8), max_retries: 1 }
}

impl Rules {
    pub fn new(router: Arc<NetworkRouter>, auth: Arc<LocalAuthStore>) -> Self {
        let saved = auth.get_setting(SETTING).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let scripts = router.public_only(js::PAGE).unwrap_or_else(|_| router.at_most(0));
        Self { router: Arc::new(router.at_most(PAGE)), scripts: Arc::new(scripts), debrid: debrid::Services::default(), auth, all: RwLock::new(saved), titles: TITLES.to_string(), seen: Mutex::new(vec![]) }
    }

    fn rules(&self) -> Vec<Rule> {
        self.all.read().map(|g| g.clone()).unwrap_or_default()
    }
    fn keep(&self, all: Vec<Rule>) -> FluxResult<()> {
        self.auth.set_setting(SETTING, &if all.is_empty() { String::new() } else { serde_json::to_string(&all).unwrap_or_default() })?;
        if let Ok(mut g) = self.all.write() {
            *g = all;
        }
        Ok(())
    }
    pub fn list(&self) -> Vec<RuleInfo> {
        self.rules().into_iter().map(|r| RuleInfo { site: r.site(), name: r.name, format: r.format, off: r.off }).collect()
    }
    pub fn set_off(&self, name: &str, off: bool) -> FluxResult<()> {
        let mut all = self.rules();
        all.iter_mut().filter(|r| r.name == name).for_each(|r| r.off = off);
        self.keep(all)
    }
    /// Forgets a rule, or all of them for an empty name.
    pub fn remove(&self, name: &str) -> FluxResult<()> {
        self.keep(self.rules().into_iter().filter(|r| !name.is_empty() && r.name != name).collect())
    }

    // Adding

    /// What an address, a share link or pasted JSON holds. Nothing is added: that is `add`'s.
    pub async fn preview(&self, what: &str) -> FluxResult<Preview> {
        let (found, skipped) = self.read(what.trim()).await?;
        if found.is_empty() {
            return Err(FluxError::NotFound(if skipped > 0 { format!("里面的 {skipped} 个片源都用不了，它们依赖 BT 或别的应用") } else { "里面没有认识的片源规则".to_string() }));
        }
        let had = self.rules();
        let entries = found.iter().map(|r| Found { name: r.name.clone(), format: r.format, site: r.site(), had: had.iter().any(|h| same(h, r)) }).collect();
        if let Ok(mut seen) = self.seen.lock() {
            *seen = found;
        }
        Ok(Preview { entries, skipped })
    }

    /// Adds those of the last preview with these names: how many. Rules of the same name are replaced.
    pub fn add(&self, names: &[String]) -> FluxResult<usize> {
        let seen = self.seen.lock().map(|s| s.clone()).unwrap_or_default();
        let chosen: Vec<Rule> = seen.into_iter().filter(|r| names.contains(&r.name)).collect();
        if chosen.is_empty() {
            return Err(nothing("没有选中的片源，请重新查找一次"));
        }
        self.merge(chosen, true)
    }

    /// Puts rules over those of the same name, and with `new` also the others beside them.
    fn merge(&self, rules: Vec<Rule>, new: bool) -> FluxResult<usize> {
        let mut all = self.rules();
        let mut count = 0;
        for mut rule in rules {
            match all.iter_mut().find(|r| same(r, &rule)) {
                Some(old) => {
                    rule.off = old.off;
                    *old = rule;
                }
                None if new => all.push(rule),
                None => continue,
            }
            count += 1;
        }
        self.keep(all)?;
        Ok(count)
    }

    /// After a backup was read over the settings: its rules join those in use. One of a name that
    /// is here already stays as it is, as the backup's has no token.
    pub fn join_saved(&self) -> FluxResult<()> {
        let brought: Vec<Rule> = self.auth.get_setting(SETTING).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let mut all = self.rules();
        for rule in brought {
            if !all.iter().any(|r| same(r, &rule)) {
                all.push(rule);
            }
        }
        self.keep(all)
    }

    async fn read(&self, what: &str) -> FluxResult<(Vec<Rule>, usize)> {
        // A list of rules may hold scripts: only what is no list is one itself.
        if serde_json::from_str::<Value>(what).is_err() {
            if let Some(rule) = js::from_script(what, "", "", "") {
                return Ok((vec![rule], 0));
            }
        }
        let mut all = vec![];
        let mut skipped = 0;
        let addresses = address::all_in(what);
        if addresses.is_empty() {
            for v in pasted(what)? {
                if let Some(rule) = js::from_manifest(self, &v, "").await {
                    all.push(rule);
                    continue;
                }
                let (more, bad) = rules_in(&v, "");
                all.extend(more);
                skipped += bad;
            }
        }
        let mut failed = None;
        for at in &addresses {
            match self.fetch(at).await {
                Ok((more, bad)) => {
                    all.extend(more);
                    skipped += bad;
                }
                Err(e) => failed = Some(plainly(e)),
            }
        }
        if let Some(e) = failed.filter(|_| all.is_empty() && skipped == 0) {
            return Err(e);
        }
        // One of each name, as they are chosen and kept by it.
        let mut found: Vec<Rule> = vec![];
        for rule in all {
            match found.iter_mut().find(|r| same(r, &rule)) {
                Some(old) => *old = rule,
                None => found.push(rule),
            }
        }
        Ok((found, skipped))
    }

    /// Brings the rules that are here anew from where they came: how many. What else is there stays out.
    pub async fn refresh(&self) -> FluxResult<usize> {
        let mut from: Vec<String> = self.rules().into_iter().map(|r| r.from).filter(|f| !f.is_empty()).collect();
        from.sort();
        from.dedup();
        let mut sum = 0;
        let mut failed = None;
        for address in from {
            match self.read(&address).await {
                Ok((mut found, _)) => {
                    found.retain(|f| self.rules().iter().any(|r| same(r, f) && r.from == address));
                    sum += self.merge(found, false)?;
                }
                Err(e) => failed = Some(e),
            }
        }
        match failed {
            Some(e) if sum == 0 => Err(e),
            _ => Ok(sum),
        }
    }

    /// The JSON at an address, or the share links in its text.
    async fn values(&self, url: &str) -> FluxResult<Vec<Value>> {
        let body = self.page(url, HashMap::new()).await?.body;
        pasted(body.trim_start_matches('\u{feff}').trim()).map_err(|_| {
            nothing(if body.trim_start().starts_with('<') { "这个地址打开的是网页，不是规则文件。请填规则文件或仓库的地址" } else { "这个地址里不是片源规则" })
        })
    }

    async fn fetch(&self, address: &str) -> FluxResult<(Vec<Rule>, usize)> {
        let mut index = String::new();
        let mut first = None;
        let mut problem = None;
        for url in address::candidates(address) {
            match self.values(&url).await {
                Ok(v) => {
                    (index, first) = (url, Some(v));
                    break;
                }
                // The address itself says best what is wrong with it.
                Err(e) => problem = problem.or(Some(e)),
            }
        }
        let gate = Semaphore::new(AT_ONCE);
        let gate = &gate;
        let files = |urls: Vec<String>| async move {
            let asks = urls.into_iter().take(400).map(|url| async move {
                let _turn = gate.acquire().await;
                self.values(&url).await.ok()
            });
            let mut found = vec![];
            let mut skipped = 0;
            for file in join_all(asks).await {
                let Some(all) = file else {
                    skipped += 1;
                    continue;
                };
                for v in all {
                    let (rules, bad) = rules_in(&v, address);
                    found.extend(rules);
                    skipped += bad;
                }
            }
            (found, skipped)
        };
        let Some(first) = first else {
            // A repository without a list of its own: its JSON files are looked through.
            if let Some(list) = address::github_listing(address) {
                let all: Value = self.router.get_json(RoutePolicy::Direct, &list, &options(HashMap::new())).await?;
                let urls = list_of(&all).iter().filter(|f| text(f, "/name").ends_with(".json")).map(|f| text(f, "/download_url")).filter(|u| !u.is_empty());
                let (found, _) = files(urls.collect()).await;
                if !found.is_empty() {
                    return Ok((found, 0));
                }
            }
            if let Some(rule) = maccms::probe(self, address).await {
                return Ok((vec![rule], 0));
            }
            if let Some(rule) = rss::probe(self, address).await {
                return Ok((vec![rule], 0));
            }
            if let Some(rule) = js::probe(self, address).await {
                return Ok((vec![rule], 0));
            }
            return Err(problem.unwrap_or_else(|| nothing("这个地址里不是片源规则")));
        };
        // Kazumi's repositories list their rules by name, each in a file of its own.
        if let [Value::Array(all)] = first.as_slice() {
            let listed = |r: &Value| r.get("name").is_some() && ["searchURL", "searchApiConfig", "factoryId"].iter().all(|k| r.get(k).is_none());
            if !all.is_empty() && all.iter().all(listed) {
                let base = url::Url::parse(&index).map_err(|_| nothing("地址不对"))?;
                let old = |r: &&Value| read::said(&r["api"]).parse::<u32>().is_ok_and(|n| n > KAZUMI_API);
                let newer = all.iter().filter(old).count();
                let urls = all.iter().filter(|r| !old(r)).filter_map(|r| base.join(&format!("{}.json", escape(&text(r, "/name")))).ok()).map(|u| u.to_string());
                let (found, skipped) = files(urls.collect()).await;
                return Ok((found, skipped + newer));
            }
        }
        let from = if first.iter().any(|v| v.get("resources").is_some()) { index.as_str() } else { address };
        let mut found: Vec<Rule> = vec![];
        let mut skipped = 0;
        for v in &first {
            if let Some(rule) = js::from_manifest(self, v, from).await {
                found.push(rule);
                continue;
            }
            let (more, bad) = rules_in(v, from);
            found.extend(more);
            skipped += bad;
        }
        if found.is_empty() {
            if let Some(rule) = maccms::probe(self, address).await {
                return Ok((vec![rule], 0));
            }
            if let Some(rule) = rss::probe(self, address).await {
                return Ok((vec![rule], 0));
            }
            if let Some(rule) = js::probe(self, address).await {
                return Ok((vec![rule], 0));
            }
        }
        Ok((found, skipped))
    }

    /// The rules as they can be read again by `preview`.
    pub fn export(&self) -> String {
        json!({ "fluxplay": "sources", "rules": self.rules() }).to_string()
    }

    // Asking a site

    pub(super) async fn page(&self, url: &str, headers: HashMap<String, String>) -> FluxResult<Page> {
        let got = self.router.get_response(RoutePolicy::Direct, url, &options(headers)).await?;
        read_page(got)
    }

    /// A request as rules write it: `{ url, method, headers, body }`, with `vars` in it.
    pub(super) async fn request(&self, rule: &Rule, ask: &Value, open: char, vars: &[(&str, String)]) -> FluxResult<Value> {
        let mut headers = rule.headers();
        for (k, v) in header_list(rule.rule.get("headers")).into_iter().chain(header_list(ask.get("headers"))) {
            headers.insert(k, fill(&v, open, vars, str::to_string));
        }
        let url = fill(&text(ask, "/url"), open, vars, escape);
        let mut url = url::Url::parse(&url)
            .or_else(|_| url::Url::parse(&rule.site()).and_then(|b| b.join(&url)))
            .map_err(|_| FluxError::ParseError("规则里的接口地址不对".to_string()))?;
        if let Some(query) = ask.get("query").and_then(Value::as_object).filter(|q| !q.is_empty()) {
            let mut pairs = url.query_pairs_mut();
            for (k, v) in query {
                pairs.append_pair(k, &read::said(&fill_json(v, open, vars)));
            }
        }
        let options = options(headers);
        let page = if text(ask, "/method").eq_ignore_ascii_case("post") {
            let body = match ask.get("body") {
                // Animeko writes it as text.
                Some(Value::String(s)) => serde_json::from_str(s).map(|v| fill_json(&v, open, vars)).unwrap_or(Value::Null),
                Some(v) => fill_json(v, open, vars),
                None => Value::Null,
            };
            let got = if text(ask, "/bodyType") == "form" {
                let form: Vec<(String, String)> = body.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), read::said(v))).collect();
                let form: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
                self.router.post_form(RoutePolicy::Direct, url.as_str(), &form, &options).await?
            } else {
                self.router.post_json(RoutePolicy::Direct, url.as_str(), &body, &options).await?
            };
            read_page(got)?
        } else {
            read_page(self.router.get_response(RoutePolicy::Direct, url.as_str(), &options).await?)?
        };
        serde_json::from_str(&page.body).map_err(|_| FluxError::ParseError("网站的回答不是 JSON，可能要先通过验证".to_string()))
    }

    /// What each rule in use finds. A slow or broken site does not hold back the others.
    pub async fn search(&self, words: &str) -> Vec<FluxResult<Vec<MediaItem>>> {
        let gate = Semaphore::new(AT_ONCE);
        let rules: Vec<Rule> = self.rules().into_iter().filter(|r| !r.off).collect();
        let gate = &gate;
        let asks = rules.iter().map(|rule| async move {
            let ask = async {
                let _turn = gate.acquire().await;
                self.search_in(rule, words).await
            };
            tokio::time::timeout(PATIENCE, ask).await.map_err(super::late)?
        });
        join_all(asks).await
    }

    /// Tests a single extractor expression (`css:` / `xpath:` / `json:` / `regex:`) against `url`.
    pub async fn debug_extract(&self, url: &str, expr: &str) -> FluxResult<Vec<String>> {
        custom::debug_extract(self, url, expr).await
    }

    /// Goes all the way with one rule: searches, opens the first title and finds its first stream.
    pub async fn check(&self, name: &str, words: &str) -> FluxResult<Check> {
        let rule = self.rule(name)?;
        let late = |_| FluxError::NetworkTimeout("没有回应".to_string());
        let found = tokio::time::timeout(PATIENCE, self.search_in(&rule, words)).await.map_err(late)??;
        let mut told = Check { titles: found.len(), episodes: 0, plays: "", why: String::new() };
        let Some(first) = found.first() else { return Ok(told) };
        let rest = async {
            let all = self.episodes(&first.id).await?;
            let ask = PlaybackRequest { item_id: first.id.clone(), episode_id: all.first().map(|e| e.id.clone()), quality: None };
            Ok((all.len().max(1), self.look(&ask).await?))
        };
        match tokio::time::timeout(PATIENCE * 2, rest).await.map_err(late).and_then(|r| r) {
            Ok((episodes, source)) => {
                told.episodes = episodes;
                told.plays = if source.mime_type == "text/html" { "page" } else { "stream" };
            }
            Err(e) => told.why = e.to_string(),
        }
        Ok(told)
    }

    /// How many titles a rule finds for these words.
    pub async fn titles(&self, name: &str, words: &str) -> FluxResult<usize> {
        Ok(self.search_in(&self.rule(name)?, words).await?.len())
    }

    fn rule(&self, name: &str) -> FluxResult<Rule> {
        self.rules().into_iter().find(|r| r.name == name).ok_or_else(|| nothing("已经没有这个片源了"))
    }

    async fn search_in(&self, rule: &Rule, words: &str) -> FluxResult<Vec<MediaItem>> {
        let found: Vec<(String, String, String)> = match rule.format {
            Format::Kazumi if rule.get("/searchMode") == "api" => {
                let by = rule.rule.get("searchApiConfig").cloned().unwrap_or_default();
                let json = self.request(rule, &by["request"], '@', &[("keyword", words.to_string())]).await?;
                let template = text(&by, "/sourceTemplate");
                let mut out = vec![];
                for one in json_path(&json, &or(&by, "/listPath", "$.data[*]"))? {
                    let source = json_text(one, &or(&by, "/sourcePath", "$.url"))?;
                    let source = if template.is_empty() || source.is_empty() { source } else { template.replace("@source", &escape(&source)) };
                    out.push((json_text(one, &or(&by, "/namePath", "$.name"))?, source, String::new()));
                }
                out
            }
            Format::Kazumi => {
                let url = rule.get("/searchURL").replace("@keyword", &escape(words));
                let page = if rule.rule["usePost"] == true {
                    let mut to = url::Url::parse(&url).map_err(|_| FluxError::ParseError("规则里的搜索地址不对".to_string()))?;
                    let form: Vec<(String, String)> = to.query_pairs().into_owned().collect();
                    to.set_query(None);
                    let form: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
                    read_page(self.router.post_form(RoutePolicy::Direct, to.as_str(), &form, &options(rule.headers())).await?)?
                } else {
                    self.page(&url, rule.headers()).await?
                };
                let found = kazumi_titles(rule, &page.body)?;
                if found.is_empty() && asks_first(rule, &page.body) {
                    return Err(FluxError::AuthRequired("网站要先通过人机验证".to_string()));
                }
                found
            }
            Format::Animeko => {
                let url = rule.get("/searchUrl").replace("{keyword}", &escape(&search_words(rule, words)));
                let page = self.page(&url, rule.headers()).await?;
                animeko_titles(rule, &page)?
            }
            Format::AnimekoJson => {
                let by = &rule.rule["search"];
                let vars = [("keyword", search_words(rule, words)), ("page", "1".to_string()), ("pageSize", or(by, "/pageSize", "20"))];
                let json = self.request(rule, &by["request"], '{', &vars).await?;
                let mut out = vec![];
                for one in json_path(&json, &or(by, "/selectItems", "$[*]"))? {
                    let mut name = json_text(one, &or(by, "/selectName", "$.title"))?;
                    let aliases = text(by, "/selectAliases");
                    if !aliases.is_empty() && !name.contains(words) {
                        let also = json_path(one, &aliases)?.into_iter().flat_map(|v| v.as_array().map_or_else(|| vec![v], |a| a.iter().collect())).map(read::said);
                        name = also.into_iter().find(|a| a.contains(words)).unwrap_or(name);
                    }
                    out.push((name, json_text(one, &or(by, "/selectId", "$.id"))?, String::new()));
                }
                out
            }
            Format::Stremio => self.stremio_titles(rule, words).await?,
            Format::MacCms => maccms::search(self, rule, words).await?,
            Format::Custom => custom::search(self, rule, words).await?,
            Format::Rss => rss::search(self, rule, words).await?,
            Format::Js => js::search(self, rule, words).await?,
            Format::Alist => debrid::alist_search(self, rule, words).await?,
        };
        let mut seen = std::collections::HashSet::new();
        Ok(found
            .into_iter()
            .filter(|(name, at, _)| !name.is_empty() && !at.is_empty() && seen.insert(at.clone()))
            .take(40)
            .map(|(name, at, cover)| MediaItem {
                id: format!("{RULE}{}:{at}", escape(&rule.name)),
                platform: PlatformId::MyTv,
                title: name,
                author: rule.name.clone(),
                author_id: String::new(),
                cover_url: cover,
                duration_secs: 0,
                like_count: 0,
                comment_count: 0,
                tags: vec![],
                episode_count: None,
            })
            .collect())
    }

    /// The rule of an item of `search`, and where its title is.
    fn find(&self, item_id: &str) -> FluxResult<(Rule, String)> {
        let (name, at) = item_id.strip_prefix(RULE).and_then(|r| r.split_once(':')).ok_or_else(|| nothing("没有这个片源"))?;
        let rule = self.rules().into_iter().find(|r| escape(&r.name) == name).ok_or_else(|| nothing("已经没有这个片源了"))?;
        Ok((rule, at.to_string()))
    }

    /// The name of the rule, for an item.
    pub fn name_of(&self, item_id: &str) -> String {
        self.find(item_id).map(|(r, _)| r.name).unwrap_or_default()
    }

    /// The episodes; the id of each holds the same one of every line.
    pub async fn episodes(&self, item_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        let (rule, at) = self.find(item_id)?;
        let lines: Vec<Line> = match rule.format {
            Format::Kazumi if rule.get("/chapterMode") == "api" => {
                let by = rule.rule.get("chapterApiConfig").cloned().unwrap_or_default();
                let json = self.request(&rule, &by["request"], '@', &[("source", at.clone())]).await?;
                kazumi_json_lines(&rule, &by, &json, &at)?
            }
            Format::Kazumi => {
                let url = follow(&rule.get_or("/baseURL", &rule.site()), &at).ok_or_else(|| nothing("规则里的地址不对"))?;
                let page = self.page(&url, rule.headers()).await?;
                kazumi_lines(&rule, &page.body)?
            }
            Format::Animeko => animeko_lines(&rule, &self.page(&at, rule.headers()).await?)?,
            Format::AnimekoJson => {
                let by = &rule.rule["subject"];
                let page = fill(&rule.get("/search/subjectUrlTemplate"), '{', &[("id", at.clone())], str::to_string);
                let json = self.request(&rule, &by["request"], '{', &[("id", at.clone()), ("url", page), ("name", String::new())]).await?;
                animeko_json_lines(&rule, by, &json, &at)?
            }
            Format::Stremio => vec![self.stremio_line(&rule, &at).await?],
            Format::MacCms => maccms::episodes(self, &rule, &at).await?,
            Format::Custom => custom::episodes(self, &rule, &at).await?,
            Format::Rss => rss::episodes(self, &rule, &at).await?,
            Format::Js => js::episodes(self, &rule, &at).await?,
            Format::Alist => debrid::alist_episodes(self, &rule, &at).await?,
        };
        let all = merged(lines);
        if all.is_empty() && rule.format != Format::Stremio { Err(nothing("这个片源没有给出剧集")) } else { Ok(all) }
    }

    /// The stream of an episode, from the first line that has one; or its page, which plays it.
    pub async fn playback(&self, req: &PlaybackRequest) -> FluxResult<PlayableSource> {
        let found = self.look(req).await?;
        if found.mime_type != TORRENT {
            return Ok(found);
        }
        // One of the user's services may have it already.
        match self.debrid.find(&self.router, &self.auth, &found.urls[0]).await {
            None => Ok(found),
            Some(Ok(url)) => Ok(stream(url, HashMap::new())),
            Some(Err(e @ FluxError::InvalidArgument(_))) => Err(e),
            // The torrent plays by itself; the player says why.
            Some(Err(e)) => Ok(PlayableSource { quality_label: format!("BT（{e}）"), ..found }),
        }
    }

    /// As `playback`, but nothing is asked of the user's services: for what is only checked.
    pub async fn look(&self, req: &PlaybackRequest) -> FluxResult<PlayableSource> {
        let (rule, at) = self.find(&req.item_id)?;
        let episode = match req.episode_id.clone().filter(|e| !e.is_empty()) {
            Some(id) => id,
            None if rule.format == Format::Stremio => stremio_id(&at).1.to_string(),
            None => self.episodes(&req.item_id).await?.into_iter().next().map(|e| e.id).unwrap_or_default(),
        };
        if rule.format == Format::Stremio {
            return self.stremio_stream(&rule, stremio_id(&at).0, &episode).await;
        }
        let own = rule.video_headers();
        let mut page_of = None;
        let mut failed = None;
        for line in episode.lines().take(6) {
            if rss::is_torrent_url(line) {
                return Ok(torrent_source(line.trim().to_string()));
            }
            if let Some(path) = line.strip_prefix(debrid::ALIST_FILE) {
                match debrid::alist_link(self, &rule, path).await {
                    Ok(url) => return Ok(PlayableSource { mime_type: "video/mp4".to_string(), ..stream(url, HashMap::new()) }),
                    Err(e) => failed = Some(e),
                }
                continue;
            }
            if let Some(ep_url) = line.strip_prefix(js::JS_PLAY) {
                match js::play_stream(self, &rule, ep_url).await {
                    Ok((url, headers)) => {
                        if rss::is_torrent_url(&url) {
                            return Ok(torrent_source(url));
                        }
                        // What a script names is asked for as the script itself may ask.
                        if answers(&self.scripts, &url, &headers).await {
                            return Ok(stream(url, headers));
                        }
                        failed = Some(FluxError::Network("这条线路放不了".to_string()));
                    }
                    Err(e) => failed = Some(e),
                }
                continue;
            }
            let found = match line.strip_prefix(PLAY) {
                Some(told) => self.animeko_json_stream(&rule, &at, told).await.map(|(url, headers)| vec![(url, headers)]),
                None => match line.strip_prefix(custom::CUSTOM_PLAY) {
                    Some(told) => match custom::play_stream(self, &rule, told).await {
                        Ok((url, headers)) => Ok(vec![(url, headers)]),
                        Err(e) => {
                            // Fall back to sniffing the episode page if custom extraction missed.
                            let fallback_url = serde_json::from_str::<Value>(told).ok().map(|v| text(&v, "/url")).unwrap_or_default();
                            if fallback_url.starts_with("http") {
                                self.videos_of(&rule, &fallback_url, &own).await.map(|(page, videos)| {
                                    page_of.get_or_insert(page);
                                    videos
                                })
                            } else {
                                Err(e)
                            }
                        }
                    },
                    None if is_video(line) => Ok(vec![(line.to_string(), own.clone())]),
                    None => self.videos_of(&rule, line, &own).await.map(|(page, videos)| {
                        page_of.get_or_insert(page);
                        videos
                    }),
                },
            };
            match found {
                Ok(all) => {
                    for (url, headers) in all {
                        if self.answers(&url, &headers).await {
                            return Ok(stream(url, headers));
                        }
                        failed = Some(FluxError::Network("这条线路放不了".to_string()));
                    }
                }
                Err(e) => failed = Some(e),
            }
        }
        match page_of {
            Some(url) => Ok(PlayableSource::page(url, RoutePolicy::Direct)),
            None => Err(failed.unwrap_or_else(|| nothing("这个片源没有这一话"))),
        }
    }

    /// The videos an episode's page names, or the pages in its frames do; and where that page is.
    async fn videos_of(&self, rule: &Rule, url: &str, own: &HashMap<String, String>) -> FluxResult<(String, Vec<(String, HashMap<String, String>)>)> {
        let first = self.page(url, rule.headers()).await?;
        let at = first.url.clone();
        let mut out: Vec<(String, HashMap<String, String>)> = vec![];
        let mut pages = vec![first];
        let mut seen = std::collections::HashSet::from([at.clone()]);
        for depth in 0..=FRAMES {
            let mut next = vec![];
            for page in &pages {
                for video in rule.videos_in(&page.body).into_iter().take(3) {
                    let mut from_page = own.clone();
                    from_page.insert("Referer".to_string(), page.url.clone());
                    // As the rule says first, then as a browser on that page would.
                    out.push((video.clone(), own.clone()));
                    if from_page != *own {
                        out.push((video, from_page));
                    }
                }
                next.extend(frames_in(rule, page).into_iter().map(|f| (f, page.url.clone())));
            }
            if !out.is_empty() || depth == FRAMES {
                break;
            }
            next.retain(|(f, _)| seen.insert(f.clone()));
            let asks = next.into_iter().take(4).map(|(frame, from)| async move {
                let mut headers = rule.headers();
                headers.insert("Referer".to_string(), from);
                self.page(&frame, headers).await.ok()
            });
            pages = join_all(asks).await.into_iter().flatten().collect();
        }
        Ok((at, out))
    }

    async fn animeko_json_stream(&self, rule: &Rule, subject: &str, told: &str) -> FluxResult<(String, HashMap<String, String>)> {
        let told: Value = serde_json::from_str(told).map_err(|_| nothing("这个片源没有这一话"))?;
        let by = &rule.rule["play"];
        let channel = text(&told, "/channel");
        let page = fill(&rule.get("/search/subjectUrlTemplate"), '{', &[("id", subject.to_string())], str::to_string);
        let mut vars = vec![("subjectId", subject.to_string()), ("subjectUrl", page), ("subjectName", String::new())];
        for k in ["id", "url", "name", "channel", "match"] {
            vars.push((if k == "match" { "channelMatch" } else { k }, text(&told, &format!("/{k}"))));
        }
        let json = self.request(rule, &by["request"], '{', &vars).await?;
        let from = match text(by, "/selectCandidates") {
            path if path.is_empty() => Some(&json),
            path => {
                let all: Vec<&Value> = json_path(&json, &path)?.into_iter().flat_map(|v| v.as_array().map_or_else(|| vec![v], |a| a.iter().collect())).collect();
                let of = text(by, "/selectCandidateChannel");
                let mine = |c: &&&Value| !of.is_empty() && !channel.is_empty() && json_text(c, &of).is_ok_and(|n| n.eq_ignore_ascii_case(&text(&told, "/match")) || n.eq_ignore_ascii_case(&channel));
                let first = by.get("fallbackToFirstCandidate").and_then(Value::as_bool).unwrap_or(true);
                all.iter().find(mine).or_else(|| all.first().filter(|_| first || of.is_empty())).copied()
            }
        };
        let url = from.map(|v| json_text(v, &or(by, "/selectVideoUrl", "$.url"))).transpose()?.unwrap_or_default();
        let url = follow(&rule.site(), &url).filter(|_| !url.is_empty()).ok_or_else(|| nothing("这个片源没有给出播放地址"))?;
        let mut headers = rule.video_headers();
        headers.extend(header_list(by.get("videoHeaders")).into_iter().map(|(k, v)| (k, fill(&v, '{', &vars, str::to_string))));
        Ok((url, headers))
    }

    // Stremio

    async fn stremio(&self, base: &str, what: &str, kind: &str, id: &str, more: &str) -> FluxResult<Value> {
        let url = format!("{base}/{what}/{}/{}{more}.json", escape(kind), escape(id));
        self.router.get_json(RoutePolicy::Direct, &url, &options(HashMap::new())).await
    }

    /// Where the title with this id is told of: at the addon, or in the common catalogue.
    fn told_at(&self, rule: &Rule, id: &str) -> String {
        if rule.rule["meta"] == false && id.starts_with("tt") { self.titles.clone() } else { rule.get("/base") }
    }

    async fn stremio_titles(&self, rule: &Rule, words: &str) -> FluxResult<Vec<(String, String, String)>> {
        let own = rule.rule["own"] != false;
        let mut asks: Vec<(String, String, String)> = vec![];
        if own {
            asks.extend(list(&rule.rule, "/catalogs").iter().filter(|c| has_search(c)).take(4).map(|c| (rule.get("/base"), text(c, "/type"), text(c, "/id"))));
        } else {
            let types = list(&rule.rule, "/types");
            asks.extend(["series", "movie"].into_iter().filter(|t| types.is_empty() || types.iter().any(|k| k == t)).map(|t| (self.titles.clone(), t.to_string(), "top".to_string())));
        }
        let more = format!("/search={}", escape(words));
        let more = &more;
        let answers = join_all(asks.iter().map(|(base, kind, id)| async move { self.stremio(base, "catalog", kind, id, more).await })).await;
        if let (true, Some(Err(e))) = (answers.iter().all(Result::is_err), answers.first()) {
            return Err(e.clone());
        }
        let mut out = vec![];
        for ((_, kind, _), json) in asks.iter().zip(answers) {
            let Ok(json) = json else { continue };
            // Seasons are titles of their own here, as they are for who looks for an anime.
            let seasons = join_all(list(&json, "/metas").iter().take(20).enumerate().map(|(i, m)| async move {
                let (name, id, cover) = (text(m, "/name"), text(m, "/id"), text(m, "/poster"));
                let at = format!("{kind}/{id}");
                if kind == "movie" || i >= 4 {
                    return vec![(name, at, cover)];
                }
                let meta = self.stremio(&self.told_at(rule, &id), "meta", kind, &id, "").await.unwrap_or_default();
                let mut seasons: Vec<u64> = list(&meta, "/meta/videos").iter().filter_map(|v| v.get("season")?.as_u64()).filter(|n| *n > 0).collect();
                seasons.sort_unstable();
                seasons.dedup();
                if seasons.len() < 2 {
                    return vec![(name, at, cover)];
                }
                seasons.into_iter().map(|n| (if n == 1 { name.clone() } else { format!("{name} 第{n}季") }, format!("{at}#{n}"), cover.clone())).collect()
            }))
            .await;
            out.extend(seasons.into_iter().flatten());
        }
        Ok(out)
    }

    async fn stremio_line(&self, rule: &Rule, at: &str) -> FluxResult<Line> {
        let (kind, id, season) = stremio_id(at);
        if kind == "movie" {
            return Ok(vec![]);
        }
        let json = self.stremio(&self.told_at(rule, id), "meta", kind, id, "").await?;
        let videos = list(&json, "/meta/videos").iter().filter(|v| v.get("season").and_then(Value::as_u64).is_none_or(|n| season.map_or(n > 0, |s| s == n)));
        Ok(videos
            .map(|v| {
                let title = first_text(v, &["/title", "/name"]);
                let n = first_text(v, &["/episode", "/number"]);
                (if n.is_empty() { title } else { format!("第{n}话 {title}") }, match v.get("streams").filter(|s| s.as_array().is_some_and(|a| !a.is_empty())) {
                    // Told of at once, they need not be asked for.
                    Some(all) => format!("{STREAMS}{}", json!({ "streams": all })),
                    None => text(v, "/id"),
                })
            })
            .collect())
    }

    async fn stremio_stream(&self, rule: &Rule, kind: &str, episode: &str) -> FluxResult<PlayableSource> {
        let json = match episode.strip_prefix(STREAMS) {
            Some(told) => serde_json::from_str(told).unwrap_or_default(),
            None => self.stremio(&rule.get("/base"), "stream", kind, episode, "").await?,
        };
        let all = list(&json, "/streams");
        let mut page = None;
        let mut torrent = None;
        let mut broken = false;
        for s in all.iter().take(12) {
            let url = text(s, "/url");
            if url.starts_with("http") {
                let headers: HashMap<String, String> = header_list(s.pointer("/behaviorHints/proxyHeaders/request")).into_iter().collect();
                if !self.answers(&url, &headers).await {
                    broken = true;
                    continue;
                }
                let mut source = stream(url, headers);
                source.subtitles = list(s, "/subtitles").iter().filter(|t| !text(t, "/url").is_empty()).map(|t| {
                    let (lang, url) = (text(t, "/lang"), text(t, "/url"));
                    let format = if url.contains(".vtt") { "vtt" } else if url.contains(".ass") { "ass" } else { "srt" };
                    SubtitleTrack { label: lang.clone(), lang, format: format.to_string(), url: Some(url), content: None }
                }).collect();
                return Ok(source);
            }
            let hash = text(s, "/infoHash");
            if !hash.is_empty() && torrent.is_none() {
                let trackers: Vec<String> = list(s, "/sources")
                    .iter()
                    .filter_map(|v| v.as_str().and_then(|s| s.strip_prefix("tracker:")).map(str::to_string))
                    .collect();
                let link = rss::magnet_from_hash(&hash, &text(s, "/title"), &trackers);
                // Of a torrent with many episodes, which file it is.
                torrent = Some(match s.get("fileIdx").and_then(Value::as_u64) {
                    Some(at) => format!("{link}&so={at}"),
                    None => link,
                });
            }
            // Both are pages that play it themselves.
            let other = match text(s, "/ytId") {
                id if id.is_empty() => text(s, "/externalUrl"),
                id => format!("https://www.youtube.com/watch?v={}", escape(&id)),
            };
            if other.starts_with("http") {
                page.get_or_insert(other);
            }
        }
        if let Some(magnet) = torrent {
            return Ok(torrent_source(magnet));
        }
        page.map(|url| PlayableSource::page(url, RoutePolicy::Direct)).ok_or_else(|| {
            nothing(if all.is_empty() { "这个片源没有这一话" } else if broken { "它给出的地址放不了" } else { "这个片源没有可用的播放地址" })
        })
    }

    /// Whether a video is there for these headers.
    pub async fn answers(&self, url: &str, headers: &HashMap<String, String>) -> bool {
        answers(&self.router, url, headers).await
    }
}

async fn answers(router: &NetworkRouter, url: &str, headers: &HashMap<String, String>) -> bool {
    let mut ask = headers.clone();
    let is_list = url.split('?').next().is_some_and(|u| u.to_ascii_lowercase().ends_with(".m3u8"));
    if !is_list {
        ask.insert("Range".to_string(), "bytes=0-1".to_string());
        // A server without ranges would send it all: its first words are enough.
        let got = tokio::time::timeout(Duration::from_secs(8), router.open_stream(RoutePolicy::Direct, url, &ask)).await;
        return got.is_ok_and(|r| r.is_ok_and(|r| r.status().is_success()));
    }
    let got = router.get_response(RoutePolicy::Direct, url, &options(ask)).await;
    got.is_ok_and(|r| r.status < 400 && r.body.windows(7).take(64).any(|w| w == b"#EXTM3U"))
}

pub(super) fn or(v: &Value, pointer: &str, or: &str) -> String {
    Some(text(v, pointer)).filter(|s| !s.is_empty()).unwrap_or_else(|| or.to_string())
}

pub(super) fn stream(url: String, headers: HashMap<String, String>) -> PlayableSource {
    let list = url.contains(".m3u8");
    PlayableSource {
        mime_type: if list { "application/vnd.apple.mpegurl" } else { "video/mp4" }.to_string(),
        headers,
        ..PlayableSource::page(url, RoutePolicy::Direct)
    }
}

/// The kind of a source that is a torrent.
pub const TORRENT: &str = "application/x-bittorrent";

pub(super) fn torrent_source(url: String) -> PlayableSource {
    PlayableSource {
        mime_type: TORRENT.to_string(),
        ..PlayableSource::page(url, RoutePolicy::Direct)
    }
}

/// Headers as an object, or as lines of `name: value`.
pub(super) fn header_list(v: Option<&Value>) -> Vec<(String, String)> {
    match v {
        Some(Value::Object(all)) => all.iter().map(|(k, v)| (k.clone(), read::said(v))).collect(),
        Some(Value::String(s)) => s.lines().filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).filter(|(k, _)| !k.is_empty()).collect(),
        _ => vec![],
    }
}

pub(super) fn read_page(got: flux_net::HttpResponse) -> FluxResult<Page> {
    let body = match String::from_utf8(got.body.to_vec()) {
        Ok(s) => s,
        Err(e) => encoding_rs::GB18030.decode(e.as_bytes()).0.into_owned(),
    };
    let start: String = body.chars().take(4000).collect();
    if start.contains("Just a moment") || start.contains("cf-chl") || start.contains("cf_chl") {
        return Err(FluxError::AuthRequired("网站要先通过人机验证".to_string()));
    }
    if got.status >= 400 {
        return Err(FluxError::Network(format!("HTTP {}", got.status)));
    }
    Ok(Page { url: got.final_url, body })
}

/// `<type>/<id>`, with `#<season>` for one season of it.
fn stremio_id(at: &str) -> (&str, &str, Option<u64>) {
    let (kind, id) = at.split_once('/').unwrap_or(("series", at));
    match id.rsplit_once('#').and_then(|(id, n)| Some((id, n.parse().ok()?))) {
        Some((id, n)) => (kind, id, Some(n)),
        None => (kind, id, None),
    }
}

/// Whether the page is the one a rule describes as asking visitors to prove themselves.
fn asks_first(rule: &Rule, page: &str) -> bool {
    let by = &rule.rule["antiCrawlerConfig"];
    if by["enabled"] != true {
        return false;
    }
    let value = text(by, "/captchaDetectValue");
    let paths: Vec<String> = match by.get("captchaDetectType").and_then(Value::as_u64) {
        Some(2) if !value.is_empty() => return page.contains(&value),
        Some(3) if !value.is_empty() => return Regex::new(&format!("(?is){value}")).is_ok_and(|r| r.is_match(page).unwrap_or(false)),
        _ if !value.is_empty() => vec![value],
        _ => vec![text(by, "/captchaImage"), text(by, "/captchaButton")],
    };
    let page = Html::parse_document(page);
    paths.iter().filter(|p| !p.is_empty()).any(|p| XPath::new(p).is_ok_and(|p| p.first(page.root_element()).is_some()))
}

/// The pages in the frames of a page, those that look like players first.
fn frames_in(rule: &Rule, page: &Page) -> Vec<String> {
    let doc = Html::parse_document(&page.body);
    let Ok(frames) = css("iframe, embed") else { return vec![] };
    let mut found: Vec<String> = doc
        .select(&frames)
        .filter_map(|f| [f.attr("src"), f.attr("data-src"), f.attr("data-lazy-src")].into_iter().flatten().find_map(|s| follow(&page.url, s)))
        .collect();
    let nested = Some(rule.get("/matchVideo/matchNestedUrl")).filter(|p| !p.is_empty()).and_then(|p| Regex::new(&p).ok());
    let likely = |u: &String| nested.as_ref().is_some_and(|r| r.is_match(u).unwrap_or(false)) || ["play", "m3u8", "video", "embed", "vip", "url="].iter().any(|w| u.contains(w));
    found.sort_by_key(|u| !likely(u));
    found
}

fn has_search(catalog: &Value) -> bool {
    list(catalog, "/extra").iter().any(|e| text(e, "/name") == "search") || list(catalog, "/extraSupported").iter().any(|e| e == "search")
}

fn list_of(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// Pasted JSON, or `kazumi://` links among any text.
fn pasted(what: &str) -> FluxResult<Vec<Value>> {
    if let Ok(v) = serde_json::from_str::<Value>(what) {
        return Ok(vec![v]);
    }
    let mut out = vec![];
    for part in what.split("kazumi:").skip(1) {
        let code: String = part.trim_start_matches("//").chars().take_while(|c| c.is_ascii_alphanumeric() || "+/-_=%".contains(*c)).collect();
        let code = code.replace("%2B", "+").replace("%2F", "/").replace("%3D", "").replace('-', "+").replace('_', "/");
        let bytes = base64::engine::general_purpose::STANDARD_NO_PAD.decode(code.trim_end_matches('=')).ok();
        out.extend(bytes.and_then(|b| serde_json::from_slice::<Value>(&b).ok()));
    }
    if out.is_empty() { Err(FluxError::ParseError("请粘贴规则地址、kazumi:// 链接或规则的 JSON".to_string())) } else { Ok(out) }
}

/// The rules in `v`, and how many there are that cannot be used.
fn rules_in(v: &Value, from: &str) -> (Vec<Rule>, usize) {
    let many: Option<&[Value]> = match v {
        Value::Array(all) => Some(all),
        v => ["/mediaSources", "/exportedMediaSourceDataList/mediaSources"].iter().find_map(|p| v.pointer(p)?.as_array()).map(Vec::as_slice),
    };
    if let Some(all) = many {
        let each: Vec<_> = all.iter().map(|v| rules_in(v, from)).collect();
        let skipped = each.iter().map(|e| e.1).sum();
        return (each.into_iter().flat_map(|e| e.0).collect(), skipped);
    }
    let is = |k: &str| v.get(k).is_some();
    if text(v, "/fluxplay") == "sources" {
        let own: Vec<Rule> = list(v, "/rules").iter().filter_map(|r| serde_json::from_value(r.clone()).ok()).collect();
        let skipped = list(v, "/rules").len() - own.len();
        return (own, skipped);
    }
    if let Some(found) = custom::from_value(v, from) {
        return found;
    }
    if let Some(found) = rss::from_value(v, from) {
        return found;
    }
    if let Some(found) = js::from_value(v, from) {
        return found;
    }
    if let Some(found) = debrid::alist_from_value(v, from) {
        return found;
    }
    if let Some(found) = maccms::from_value(v, from) {
        return found;
    }
    let (name, format, rule) = if is("factoryId") {
        let format = match text(v, "/factoryId").as_str() {
            "web-selector" => Format::Animeko,
            "json-api" => Format::AnimekoJson,
            _ => return (vec![], 1),
        };
        (text(v, "/arguments/name"), format, v.pointer("/arguments/searchConfig").cloned().unwrap_or_default())
    } else if is("searchURL") || is("searchApiConfig") {
        if text(v, "/api").parse::<u32>().is_ok_and(|n| n > KAZUMI_API) {
            return (vec![], 1);
        }
        (text(v, "/name"), Format::Kazumi, v.clone())
    } else if is("resources") && is("id") {
        let base = from.split("/manifest.json").next().unwrap_or_default().to_string();
        let gives = |what: &str| list(v, "/resources").iter().find(|r| *r == what || text(r, "/name") == what);
        let Some(stream) = gives("stream").filter(|_| !base.is_empty()) else { return (vec![], 1) };
        let own = list(v, "/catalogs").iter().any(has_search);
        // What an addon says of all its resources, a resource may say of itself.
        let of = |k: &str| [stream, v].iter().find_map(|o| o.get(k)?.as_array()).cloned().unwrap_or_default();
        let known = of("idPrefixes").is_empty() || of("idPrefixes").iter().any(|p| read::said(p).starts_with("tt"));
        if !own && !known {
            return (vec![], 1);
        }
        let rule = json!({ "base": base, "catalogs": v["catalogs"], "types": of("types"), "meta": gives("meta").is_some(), "own": own });
        (text(v, "/name"), Format::Stremio, rule)
    } else {
        return (vec![], 1);
    };
    if name.is_empty() || !rule.is_object() {
        return (vec![], 1);
    }
    (vec![Rule { name, format, rule, from: from.to_string(), off: false }], 0)
}

/// Animeko's sites are asked for the first word alone unless they say otherwise: many find nothing else.
fn search_words(rule: &Rule, words: &str) -> String {
    let set = |k: &str| [format!("/autoMatch/{k}"), format!("/{k}")].iter().find_map(|p| rule.rule.pointer(p)?.as_bool()).unwrap_or(true);
    let clean: String = if set("searchRemoveSpecial") { words.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect() } else { words.to_string() };
    let mut parts = clean.split_whitespace();
    if !set("searchUseOnlyFirstWord") {
        return parts.collect::<Vec<_>>().join(" ");
    }
    // `Re` or `恋` alone would find anything.
    let first = parts.next().unwrap_or_default();
    match parts.next() {
        Some(next) if first.chars().count() < if first.is_ascii() { 4 } else { 2 } => format!("{first} {next}"),
        _ => first.to_string(),
    }
}

fn kazumi_titles(rule: &Rule, page: &str) -> FluxResult<Vec<(String, String, String)>> {
    let (lists, name, link) = (XPath::new(&rule.get("/searchList"))?, XPath::new(&rule.get("/searchName"))?, XPath::new(&rule.get("/searchResult"))?);
    let page = Html::parse_document(page);
    let found = lists.all(page.root_element()).into_iter().filter_map(|e| {
        let at = link.first(e)?.attr("href")?.trim().to_string();
        let cover = e.descendent_elements().find(|i| i.value().name() == "img").and_then(|i| i.attr("data-original").or(i.attr("data-src")).or(i.attr("src"))).and_then(|c| follow(&rule.site(), c));
        Some((text_of(name.first(e)?), at, cover.unwrap_or_default()))
    });
    Ok(found.collect())
}

fn kazumi_lines(rule: &Rule, page: &str) -> FluxResult<Vec<Line>> {
    let (roads, links) = (XPath::new(&rule.get("/chapterRoads"))?, XPath::new(&rule.get("/chapterResult"))?);
    let base = rule.get_or("/baseURL", &rule.site());
    let page = Html::parse_document(page);
    let lines = roads.all(page.root_element()).into_iter().map(|road| {
        links.all(road).into_iter().filter_map(|e| Some((text_of(e), follow(&base, e.attr("href")?)?))).collect()
    });
    Ok(lines.collect())
}

fn kazumi_json_lines(rule: &Rule, by: &Value, json: &Value, source: &str) -> FluxResult<Vec<Line>> {
    let base = rule.get_or("/baseURL", &rule.site());
    let mut vars = vec![("source", source.to_string())];
    for (name, path) in by.get("variables").and_then(Value::as_object).into_iter().flatten() {
        vars.push((name.as_str(), json_text(json, &read::said(path))?));
    }
    let page = by.get("episodePage").filter(|p| p.is_object());
    let address = |raw: String, road: usize, n: usize| -> Option<String> {
        let Some(page) = page else { return follow(&base, &raw) };
        let mut vars = vars.clone();
        vars.extend([("episodeUrl", raw), ("roadIndex", road.to_string()), ("roadNumber", (road + 1).to_string()), ("episodeIndex", n.to_string()), ("episodeNumber", (n + 1).to_string())]);
        let mut url = url::Url::parse(&follow(&base, &fill(&text(page, "/url"), '@', &vars, escape))?).ok()?;
        for (k, v) in page.get("query").and_then(Value::as_object).into_iter().flatten() {
            url.query_pairs_mut().append_pair(k, &read::said(&fill_json(v, '@', &vars)));
        }
        Some(url.to_string())
    };
    if text(by, "/format") == "delimited" {
        let split = |k: &str, d: &str| by.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(d).to_string();
        let (roads, episodes, fields) = (split("roadSeparator", "$$$"), split("episodeSeparator", "#"), split("fieldSeparator", "$"));
        let all = json_text(json, &text(by, "/roadEpisodesPath"))?;
        let lines = all.split(&roads).enumerate().map(|(r, road)| {
            road.split(&episodes).enumerate().filter_map(|(n, e)| {
                let (name, url) = e.trim().split_once(&fields)?;
                Some((name.trim().to_string(), address(url.trim().to_string(), r, n)?))
            }).collect()
        });
        return Ok(lines.collect());
    }
    // Set and empty, there are no lines: the answer is the only one.
    let path = |k: &str, d: &str| by.get(k).and_then(Value::as_str).unwrap_or(d).trim().to_string();
    let roads = match path("roadsPath", "$.data.roads[*]") {
        p if p.is_empty() => vec![json],
        p => json_path(json, &p)?,
    };
    let mut lines = vec![];
    for (r, road) in roads.into_iter().enumerate() {
        let mut line = vec![];
        for (n, e) in json_path(road, &path("episodesPath", "$.episodes[*]"))?.into_iter().enumerate() {
            let raw = json_text(e, &path("episodeUrlPath", "$.url"))?;
            if let Some(url) = address(raw, r, n) {
                line.push((json_text(e, &path("episodeNamePath", "$.name"))?, url));
            }
        }
        lines.push(line);
    }
    Ok(lines)
}

fn animeko_titles(rule: &Rule, page: &Page) -> FluxResult<Vec<(String, String, String)>> {
    let base = rule.get_or("/rawBaseUrl", &rule.site());
    let kind = rule.get_or("/subjectFormatId", "a");
    let by = match kind.as_str() {
        "a" => "/selectorSubjectFormatA",
        "indexed" => "/selectorSubjectFormatIndexed",
        "json-path-indexed" => "/selectorSubjectFormatJsonPathIndexed",
        _ => return Err(FluxError::ParseError("规则的搜索格式太新".to_string())),
    };
    let by = rule.rule.pointer(by).cloned().unwrap_or_default();
    let template = text(&by, "/linkTemplate");
    let at = |link: String| follow(&base, &if template.is_empty() { link } else { template.replace("{value}", &link) }).unwrap_or_default();
    let pairs: Vec<(String, String)> = if kind == "json-path-indexed" {
        let json: Value = serde_json::from_str(&page.body).map_err(|_| FluxError::ParseError("网站的回答不是 JSON".to_string()))?;
        let names = json_path(&json, &or(&by, "/selectNames", "$[*]['title','name']"))?;
        names.into_iter().map(read::said).zip(json_path(&json, &or(&by, "/selectLinks", "$[*]['url','link']"))?.into_iter().map(read::said)).collect()
    } else {
        let doc = Html::parse_document(&page.body);
        if kind == "a" {
            let links = css(&or(&by, "/selectLists", "div.video-info-header > a"))?;
            doc.select(&links)
                .map(|a| (a.attr("title").map(str::trim).filter(|t| !t.is_empty()).map_or_else(|| text_of(a), str::to_string), a.attr("href").unwrap_or_default().to_string()))
                .collect()
        } else {
            let (names, links) = (css(&or(&by, "/selectNames", ".search-box .thumb-content > .thumb-txt"))?, css(&or(&by, "/selectLinks", ".search-box .thumb-menu > a"))?);
            let links: Vec<String> = doc.select(&links).filter_map(|a| a.attr("href")).filter(|h| !h.trim().is_empty()).map(str::to_string).collect();
            doc.select(&names).map(text_of).filter(|n| !n.is_empty()).zip(links).collect()
        }
    };
    Ok(pairs.into_iter().map(|(name, link)| (name, at(link), String::new())).collect())
}

fn animeko_lines(rule: &Rule, page: &Page) -> FluxResult<Vec<Line>> {
    let doc = Html::parse_document(&page.body);
    let line = |within: scraper::ElementRef, episodes: &str, links: &str, pattern: &str| -> FluxResult<Line> {
        let links: Vec<String> = if links.is_empty() { vec![] } else { within.select(&css(links)?).filter_map(|a| a.attr("href")).map(str::to_string).collect() };
        let episodes = css(episodes)?;
        let named = |e| {
            let name = text_of(e);
            match rule.number_of(&name, pattern) {
                Some(n) if number_in(&name) != Some(n) => format!("第{n}话 {name}"),
                _ => name,
            }
        };
        Ok(within.select(&episodes).enumerate().filter_map(|(i, e)| Some((named(e), follow(&page.url, links.get(i).map(String::as_str).or(e.attr("href"))?)?))).collect())
    };
    if rule.get_or("/channelFormatId", "no-channel") == "index-grouped" {
        let by = rule.rule.get("selectorChannelFormatFlattened").cloned().unwrap_or_default();
        let lists = css(&or(&by, "/selectEpisodeLists", ".anthology-list-box"))?;
        return doc.select(&lists).map(|l| line(l, &or(&by, "/selectEpisodesFromList", "a"), &text(&by, "/selectEpisodeLinksFromList"), &text(&by, "/matchEpisodeSortFromName"))).collect();
    }
    let by = rule.rule.get("selectorChannelFormatNoChannel").cloned().unwrap_or_default();
    let episodes = or(&by, "/selectEpisodes", "#glist-1 > div.module-blocklist.scroll-box.scroll-box-y > div > a");
    Ok(vec![line(doc.root_element(), &episodes, &text(&by, "/selectEpisodeLinks"), &text(&by, "/matchEpisodeSortFromName"))?])
}

/// The lines of a source that answers in JSON: one, those the answer groups by, or those the rule names.
fn animeko_json_lines(rule: &Rule, by: &Value, json: &Value, subject: &str) -> FluxResult<Vec<Line>> {
    let kind = or(by, "/channelFormatId", "no-channel");
    let channels: Vec<(String, String, &Value)> = match kind.as_str() {
        "grouped" => {
            let of = &by["channelFormatGrouped"];
            let mut all = vec![];
            for c in items(json_path(json, &or(of, "/selectChannels", "$.lines[*]"))?) {
                let name = json_text(c, &or(of, "/selectChannelName", "$.name"))?;
                all.push((name.clone(), name, c));
            }
            all
        }
        "declared" => list(by, "/channelFormatDeclared/channels").iter().map(|c| (text(c, "/name"), or(c, "/match", &text(c, "/name")), json)).collect(),
        "no-channel" => vec![(String::new(), String::new(), json)],
        _ => return Err(FluxError::ParseError("规则的线路格式太新".to_string())),
    };
    let by = &by["episodes"];
    let mapping = by.get("typeMapping").and_then(Value::as_str).unwrap_or("main=MainStory\nmovie=MainStory\nsp=SP\nova=OVA\noad=OAD\nex=SP");
    let mut lines = vec![];
    for (channel, matched, from) in channels {
        let mut line = vec![];
        for one in items(json_path(from, &or(by, "/selectEpisodes", "$[*]"))?) {
            let id = json_text(one, &or(by, "/selectId", "$.id"))?;
            let name = json_text(one, &or(by, "/selectName", "$.title"))?;
            let sort = json_text(one, &or(by, "/selectSort", "$.episode_number"))?;
            let kind = json_text(one, &or(by, "/selectType", "$.kind"))?.to_lowercase();
            // Extras have numbers of their own, which are not those of the story.
            let extra = mapping.lines().filter_map(|l| l.split_once('=')).any(|(k, v)| k.trim().eq_ignore_ascii_case(&kind) && !v.trim().eq_ignore_ascii_case("MainStory"));
            if id.is_empty() || extra {
                continue;
            }
            let n = if sort.is_empty() { rule.number_of(&name, &text(by, "/matchEpisodeSortFromName")).map(|n| n.to_string()).unwrap_or_default() } else { sort };
            let shown = if n.is_empty() || number_in(&name) == n.parse().ok() { name.clone() } else { format!("第{n}话 {name}") };
            let url = json_text(one, &text(by, "/selectVideoUrl"))?;
            let page = fill(&text(by, "/episodeUrlTemplate"), '{', &[("id", id.clone()), ("subjectId", subject.to_string())], str::to_string);
            let at = if url.starts_with("http") { url } else { format!("{PLAY}{}", json!({ "id": id, "url": page, "name": name, "channel": channel, "match": matched })) };
            line.push((shown.trim().to_string(), at));
        }
        lines.push(line);
    }
    Ok(lines)
}

/// Lists among the values opened: a path may lead to a list or to what is in it.
fn items(all: Vec<&Value>) -> Vec<&Value> {
    all.into_iter().flat_map(|v| v.as_array().map_or_else(|| vec![v], |a| a.iter().collect())).collect()
}

/// The episodes of the longest line, each with where the others have it too.
fn merged(lines: Vec<Line>) -> Vec<EpisodeItem> {
    let counted = lines.into_iter().filter(|l| !l.is_empty()).map(|line| {
        let told: Vec<Option<u32>> = line.iter().map(|(name, _)| number_in(name)).collect();
        let distinct = told.iter().flatten().collect::<std::collections::HashSet<_>>().len() == line.len();
        let numbers = told.into_iter().enumerate().map(|(i, n)| n.filter(|_| distinct).unwrap_or(i as u32 + 1));
        numbers.zip(line.iter().cloned()).collect::<Vec<_>>()
    });
    let counted: Vec<Vec<(u32, (String, String))>> = counted.collect();
    let Some(longest) = (0..counted.len()).rev().max_by_key(|&i| counted[i].len()) else { return vec![] };
    let mut all: Vec<EpisodeItem> = counted[longest]
        .iter()
        .map(|(n, (name, at))| {
            let others = counted.iter().enumerate().filter(|(i, _)| *i != longest).filter_map(|(_, l)| l.iter().find(|(m, _)| m == n)).map(|(_, (_, at))| at.as_str());
            EpisodeItem {
                id: std::iter::once(at.as_str()).chain(others).collect::<Vec<_>>().join("\n"),
                index: *n,
                title: if name.is_empty() { format!("第{n}话") } else { name.clone() },
                duration_secs: 0,
                is_free: true,
            }
        })
        .collect();
    // Some sites list the newest first.
    all.sort_by_key(|e| e.index);
    all
}

#[cfg(test)]
mod tests;
