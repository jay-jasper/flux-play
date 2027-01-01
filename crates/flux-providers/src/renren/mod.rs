//! 人人视频 through its web player's API, as a visitor or with the token its page gave the user.
//!
//! The requests follow `internal/rr` of https://github.com/margbug01/MyDouyin (Apache-2.0).

mod crypto;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use flux_auth::{LocalAuthStore, SecretStore};
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use serde_json::Value;
use tokio::sync::{Mutex, OnceCell};

use crate::accounts::{Profile, Site, renren_profile};
use crate::bilibili::mine::MINE;
use crate::json::{encode, first_text, list, now_ms, number, plain, random, text};
use crate::kept::Kept;

const API: [&str; 2] = ["https://api.yichengwlkj.com", "https://api.rrmj.plus"];
const DANMAKU: [&str; 2] = ["https://static-dm.yichengwlkj.com", "https://static-dm.lequkeji.com"];
const SITE: &str = "https://mh.yichengwlkj.com";
const IMAGES: &str = "https://img.yichengwlkj.com";
/// Each answer names one of several CDNs, some of which refuse some networks.
const CDN_TRIES: usize = 5;
const CDN_WAIT: Duration = Duration::from_secs(6);
/// Play requests closer together than this are refused.
const PLAY_GAP: Duration = Duration::from_millis(900);
const PAGE_AGE: Duration = Duration::from_secs(600);
const ROWS: u64 = 30;
/// Starts the ids of episodes, which look like those of dramas.
const EPISODE: char = 'e';

pub struct RenrenProvider {
    router: Arc<NetworkRouter>,
    auth: Arc<LocalAuthStore>,
    device: String,
    next_play: Mutex<Instant>,
    /// The page of a drama has its details, episodes and first stream: loaded once for all of them,
    /// for each account.
    pages: Kept<Value>,
    filters: OnceCell<Value>,
}

impl RenrenProvider {
    pub fn new(router: Arc<NetworkRouter>, auth: Arc<LocalAuthStore>) -> Self {
        let (a, b) = (random(), random());
        Self {
            router,
            auth,
            device: format!(
                "{:08X}-{:04X}-4{:03X}-{:04X}-{:012X}",
                a >> 32,
                a >> 16 & 0xFFFF,
                a & 0xFFF,
                b >> 48 & 0x3FFF | 0x8000,
                b & 0xFFFF_FFFF_FFFF
            ),
            next_play: Mutex::new(Instant::now()),
            pages: Kept::new(PAGE_AGE, 64),
            filters: OnceCell::new(),
        }
    }

    /// The signed-in user's; empty for a visitor.
    fn token(&self) -> String {
        let saved = self.auth.get("renren_cookie").ok().flatten().unwrap_or_default();
        Site::of("renren").ok().and_then(|s| s.session_of(&saved)).unwrap_or("").to_string()
    }

    /// Whose account is saved; `None` once it has expired.
    pub async fn profile(&self) -> FluxResult<Option<Profile>> {
        match self.call_as(&self.token(), "/m-station/user/profile", &[], None).await {
            Ok(json) => Ok(Some(renren_profile(&json))),
            Err(FluxError::AuthRequired(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// What the user follows, or has watched: 30 a page.
    async fn mine(&self, which: &str, page: u64) -> FluxResult<FeedPage> {
        let (number, rows) = (page.to_string(), ROWS.to_string());
        let token = self.token();
        let json = if which == "follow" {
            let query = [("order", "DESC"), ("page", &*number), ("rows", &*rows), ("sort", "CreateTime")];
            self.call_as(&token, "/m-station/user/behavior/page", &query, None).await
        } else {
            self.call_as(&token, "/user/history/list", &[("pageNum", &*number), ("pageSize", &*rows)], None).await
        };
        let json = json.map_err(expired)?;
        Ok(parse_mine(&json, page))
    }

    /// Asks the API: the whole answer, whose code says it worked. What anyone may see is there for an
    /// expired account too.
    async fn call(&self, path: &str, query: &[(&str, &str)], body: Option<Value>) -> FluxResult<Value> {
        let token = self.token();
        match self.call_as(&token, path, query, body.clone()).await {
            // What a visitor is not shown either needs the account again.
            Err(FluxError::AuthRequired(_)) if !token.is_empty() => self.call_as("", path, query, body).await.map_err(expired),
            answer => answer,
        }
    }

    async fn call_as(&self, token: &str, path: &str, query: &[(&str, &str)], body: Option<Value>) -> FluxResult<Value> {
        let mut query = query.to_vec();
        query.sort_unstable();
        let query: Vec<String> = query.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect();
        let target = if query.is_empty() { path.to_string() } else { format!("{path}?{}", query.join("&")) };
        let mut last = FluxError::Network("人人视频没有回应".to_string());
        for base in API {
            match self.call_at(token, base, &target, body.as_ref()).await {
                Err(e @ (FluxError::Network(_) | FluxError::NetworkTimeout(_))) => last = e,
                answer => return answer,
            }
        }
        Err(last)
    }

    async fn call_at(&self, token: &str, base: &str, target: &str, body: Option<&Value>) -> FluxResult<Value> {
        let time = now_ms();
        let method = if body.is_some() { "POST" } else { "GET" };
        let mut headers = media_headers();
        for (name, value) in [
            ("Accept", "application/json, text/plain, */*"),
            ("Origin", SITE),
            ("clientType", crypto::CLIENT_TYPE),
            ("ct", crypto::CLIENT_TYPE),
            ("clientVersion", crypto::CLIENT_VERSION),
            ("cv", crypto::CLIENT_VERSION),
            ("deviceId", &self.device),
            ("umid", &self.device),
            ("aliId", &self.device),
            ("uet", "9"),
            ("token", token),
            ("t", &time.to_string()),
            ("x-ca-sign", &crypto::sign(method, &self.device, time, target)),
        ] {
            headers.insert(name.to_string(), value.to_string());
        }
        let url = format!("{base}{target}");
        let options = RequestOptions { headers, max_retries: 1, ..Default::default() };
        let answer = match body {
            Some(body) => self.router.post_json(RoutePolicy::Direct, &url, body, &options).await?,
            None => self.router.get_response(RoutePolicy::Direct, &url, &options).await?,
        };
        if answer.status >= 300 {
            return Err(FluxError::Network(format!("人人视频 HTTP {}", answer.status)));
        }
        let plain = crypto::open_response(&String::from_utf8_lossy(&answer.body))?;
        let json: Value = serde_json::from_str(&plain).map_err(|e| FluxError::ParseError(e.to_string()))?;
        match text(&json, "/code").as_str() {
            "" | "0000" | "00000" => Ok(json),
            "1024" | "10032" => Err(FluxError::AuthRequired("人人视频要求登录后观看".to_string())),
            code => Err(FluxError::NotFound(match text(&json, "/msg") {
                msg if msg.is_empty() => format!("人人视频返回错误 {code}"),
                msg => format!("人人视频：{msg}"),
            })),
        }
    }

    async fn play_slot(&self) {
        let mut next = self.next_play.lock().await;
        let at = (*next).max(Instant::now());
        *next = at + PLAY_GAP;
        drop(next);
        tokio::time::sleep_until(at.into()).await;
    }

    async fn page(&self, id: &str) -> FluxResult<Arc<Value>> {
        let load = async {
            self.play_slot().await;
            let query = [
                ("dramaId", id),
                ("hsdrOpen", "0"),
                ("isAgeLimit", "0"),
                ("hevcOpen", "0"),
                ("quality", "AI4K"),
                ("tria4k", "0"),
            ];
            self.call("/m-station/drama/page", &query, None).await
        };
        self.pages.get(&format!("{}\n{id}", self.token()), load).await
    }
}

/// A demand to sign in, where somebody is.
fn expired(e: FluxError) -> FluxError {
    match e {
        FluxError::AuthRequired(_) => FluxError::AuthRequired("人人视频的登录过期了，请重新登录".to_string()),
        e => e,
    }
}

/// A page of the filtered dramas. One that cannot be read still counts as one of the page.
fn parse_found(json: &Value, page: u64) -> FeedPage {
    let all = list(json, "/data");
    let total = number(json, "/recordsTotal");
    let has_more = all.len() as u64 >= ROWS && (total == 0 || page * ROWS < total);
    FeedPage { items: all.iter().filter_map(parse_drama).collect(), next_cursor: has_more.then(|| (page + 1).to_string()), has_more }
}

#[async_trait]
impl MediaProvider for RenrenProvider {
    fn id(&self) -> PlatformId {
        PlatformId::Renren
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            supports_feed: true,
            supports_search: true,
            supports_episodes: true,
            supports_comments: true,
            supports_danmaku: true,
            supports_subtitles: false,
            supports_download: true,
            supports_login: true,
            route_policy: Some(RoutePolicy::Direct),
        }
    }

    /// `channel` is `type:area:sort`, each part empty for any; or `my:follow` and `my:watched`.
    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage> {
        let channel = req.channel.unwrap_or_default();
        let page = req.cursor.and_then(|c| c.parse::<u64>().ok()).unwrap_or(1);
        if let Some(which) = channel.strip_prefix(MINE) {
            return self.mine(which, page).await;
        }
        let mut parts = channel.split(':');
        let mut part = || parts.next().unwrap_or("").to_string();
        let (kind, area, sort) = (part(), part(), part());
        let mut body = serde_json::json!({
            "dramaType": kind, "area": area, "sort": if sort.is_empty() { "hot" } else { &sort },
            "year": "", "plotType": "", "contentLabel": "", "page": page, "rows": ROWS,
        });
        for (key, value) in req.filters {
            body[key] = Value::String(value);
        }
        let json = self.call("/m-station/drama/drama_filter_search", &[], Some(body)).await?;
        Ok(parse_found(&json, page))
    }

    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage> {
        let after = req.cursor.unwrap_or_default();
        let mut query = vec![
            ("keywords", req.query.trim()),
            ("size", "20"),
            ("order", "match"),
            ("isExecuteVipActivity", "true"),
        ];
        if !after.is_empty() {
            query.push(("search_after", &after));
        }
        let json = self.call("/m-station/search/drama", &query, None).await?;
        let found = list(&json, "/data/searchDramaList");
        let next = found.last().map(|v| text(v, "/search_after")).filter(|c| !c.is_empty() && *c != after);
        let has_more = found.len() >= 20 && next.is_some();
        Ok(FeedPage {
            items: found.iter().filter_map(parse_drama).collect(),
            next_cursor: next.filter(|_| has_more),
            has_more,
        })
    }

    async fn list_filters(&self, scope: &str) -> FluxResult<Vec<FilterGroup>> {
        // The hot list, the search and the user's own lists know none.
        if scope.is_empty() || scope == "search" || scope.starts_with(MINE) {
            return Ok(vec![]);
        }
        let tree = self.filters.get_or_try_init(|| self.call("/m-station/drama/get_drama_filter", &[], None)).await?;
        Ok(parse_filters(tree, scope))
    }

    async fn fetch_related(&self, item_id: &str, _cursor: Option<String>) -> FluxResult<FeedPage> {
        let json = self.call("/m-station/drama/recommend", &[("dramaId", item_id)], None).await?;
        let items = list(&json, "/data/content").iter().filter_map(parse_drama).filter(|d| d.id != item_id).collect();
        Ok(FeedPage { items, next_cursor: None, has_more: false })
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        let page = self.page(item_id).await?;
        let info = page.pointer("/data/dramaInfo").cloned().unwrap_or_default();
        let mut item = parse_drama(&info).ok_or_else(|| FluxError::NotFound("没有找到这部剧".to_string()))?;
        item.episode_count = Some(list(&page, "/data/episodeList").len() as u32);
        let mut description = first_text(&info, &["/brief", "/description"]);
        if let Ok(intro) = self.call("/m-station/drama/intro", &[("dramaId", item_id)], None).await {
            let intro = text(&intro, "/data/intro");
            if intro.len() > description.len() {
                description = intro;
            }
        }
        Ok(MediaDetail {
            item,
            description: plain(&description),
            publish_time: None,
            chapters: vec![],
            extra: HashMap::new(),
        })
    }

    async fn list_episodes(&self, series_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        Ok(parse_episodes(&*self.page(series_id).await?))
    }

    async fn resolve_playback(&self, req: PlaybackRequest) -> FluxResult<PlayableSource> {
        let episode = match req.episode_id {
            Some(id) => id,
            None => parse_episodes(&*self.page(&req.item_id).await?)
                .into_iter()
                .next()
                .map(|e| e.id)
                .ok_or_else(|| FluxError::NotFound("这部剧还没有上线剧集".to_string()))?,
        };
        let quality = req.quality.as_deref().unwrap_or("AI4K");
        let query = [
            ("dramaId", req.item_id.as_str()),
            ("episodeSid", episode.trim_start_matches(EPISODE)),
            ("quality", quality),
            ("hsdrOpen", "0"),
            ("hevcOpen", "0"),
            ("tria4k", "0"),
        ];
        let mut last = FluxError::Network("人人视频的线路都连接不上，请稍后重试".to_string());
        for _ in 0..CDN_TRIES {
            self.play_slot().await;
            let source = parse_playback(&self.call("/m-station/drama/play", &query, None).await?)?;
            let start = self
                .router
                .get_bytes_range(source.route_policy, &source.urls[0], 0, Some(15), &source.headers, CDN_WAIT)
                .await;
            match start {
                Ok(r) if r.status < 300 => return Ok(source),
                Ok(r) => last = FluxError::Network(format!("人人视频的线路拒绝了连接（HTTP {}），请重试", r.status)),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    async fn fetch_comments(&self, item_id: &str, cursor: Option<String>) -> FluxResult<CommentPage> {
        let page = cursor.and_then(|c| c.parse::<u32>().ok()).unwrap_or(1);
        let number_text = page.to_string();
        let query =
            [("type", "DRAMA"), ("typeId", item_id), ("page", &number_text), ("rows", "20"), ("sort", "likeCount")];
        let json = self.call("/m-station/comment/list", &query, None).await?;
        let items: Vec<CommentItem> = list(&json, "/data/content").iter().filter_map(parse_comment).collect();
        let ended = ["/data/isEnd", "/data/end"].iter().find_map(|p| json.pointer(p)?.as_bool());
        let has_more = !items.is_empty() && !ended.unwrap_or(items.len() < 20);
        Ok(CommentPage { items, next_cursor: has_more.then(|| (page + 1).to_string()), has_more })
    }

    /// `item_id` is an episode's, or a drama's for its first episode.
    async fn fetch_danmaku(&self, item_id: &str) -> FluxResult<Vec<DanmakuItem>> {
        let first;
        let episode = if item_id.starts_with(EPISODE) {
            item_id
        } else {
            first = parse_episodes(&*self.page(item_id).await?).into_iter().next();
            let Some(first) = &first else { return Ok(vec![]) };
            &first.id
        };
        let sid = episode.trim_start_matches(EPISODE);
        let options = RequestOptions { headers: media_headers(), ..Default::default() };
        let mut last = None;
        for base in DANMAKU {
            let url = format!("{base}/v1/produce/danmu/EPISODE/{sid}");
            match self.router.get_response(RoutePolicy::Direct, &url, &options).await {
                // An episode nobody commented on has no file.
                Ok(r) if r.status == 404 => return Ok(vec![]),
                Ok(r) if r.status < 300 => {
                    let json = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
                    return Ok(parse_danmaku(&json));
                }
                Ok(r) => last = Some(FluxError::Network(format!("人人视频弹幕 HTTP {}", r.status))),
                Err(e) => last = Some(e),
            }
        }
        last.map_or(Ok(vec![]), Err)
    }
}

/// What its CDNs ask for.
fn media_headers() -> HashMap<String, String> {
    HashMap::from([("Referer".to_string(), format!("{SITE}/"))])
}

/// The filters of a channel, `type:area:sort`: short dramas have their own.
fn parse_filters(tree: &Value, scope: &str) -> Vec<FilterGroup> {
    let (kind, area) = scope.split_once(':').unwrap_or((scope, ""));
    let area = area.split(':').next().unwrap_or("");
    let all = list(tree, "/data");
    let kinds = all.iter().find(|g| text(g, "/filterType") == "dramaType");
    let kind = kinds.and_then(|g| list(g, "/dramaFilterItemList").iter().find(|k| text(k, "/value") == kind));
    let own = kind.map_or(&[][..], |k| list(k, "/subFilterList"));
    let groups = if own.is_empty() { all } else { own };
    groups
        .iter()
        .filter_map(|g| {
            let key = text(g, "/filterType");
            let name = match key.as_str() {
                "sort" => "排序",
                "area" if area.is_empty() => "地区",
                "plotType" => "类型",
                "year" => "年份",
                "contentLabel" => "标签",
                "audience" => "偏好",
                "eraBackground" => "背景",
                "theme" => "主题",
                "settingTags" => "设定",
                // The type is the channel; what is not known here cannot be named.
                _ => return None,
            };
            let told = list(g, "/dramaFilterItemList").iter().map(|o| (text(o, "/value"), text(o, "/displayName")));
            let told = told.filter(|(id, _)| !id.is_empty());
            // Not every group has a choice for all of them, and the others name it after the group.
            let all = (key != "sort").then(|| (String::new(), "全部".to_string()));
            Some(FilterGroup::new(&key, name, all.into_iter().chain(told)))
        })
        .collect()
}

/// A page of the user's own lists. An entry of the history has an id of its own beside the drama's.
fn parse_mine(json: &Value, page: u64) -> FeedPage {
    let found = ["/data/results", "/data/content"].iter().map(|p| list(json, p)).find(|l| !l.is_empty()).unwrap_or(&[]);
    let items: Vec<MediaItem> = found
        .iter()
        .filter_map(|v| {
            let id = first_text(v, &["/seasonId", "/dramaId", "/id"]);
            parse_drama(v).map(|d| MediaItem { id, ..d })
        })
        .collect();
    let ended = ["/data/isEnd", "/data/end"].iter().find_map(|p| json.pointer(p)?.as_bool());
    let has_more = !items.is_empty() && !ended.unwrap_or(found.len() < ROWS as usize);
    FeedPage { items, next_cursor: has_more.then(|| (page + 1).to_string()), has_more }
}

fn parse_drama(v: &Value) -> Option<MediaItem> {
    let id = first_text(v, &["/dramaId", "/seasonId", "/id"]);
    let title = plain(&text(v, "/title"));
    if id.is_empty() || title.is_empty() {
        return None;
    }
    let cover = first_text(v, &["/coverUrl", "/cover", "/verticalCoverUrl", "/verticalUrl", "/cover3Url", "/cover3"]);
    // The host it names answers only to its own pages; this one has the same images for everyone.
    let hosted = cover.split_once("//img.bwcgee.cn/").map(|(_, path)| format!("{IMAGES}/{path}"));
    let mut cover = hosted.unwrap_or(cover);
    if cover.starts_with(IMAGES) && !cover.contains('?') {
        cover.push_str("?imageMogr2/thumbnail/400x/strip/quality/75/format/webp");
    }
    let about: Vec<String> = ["/year", "/area", "/plotType", "/cat"]
        .iter()
        .map(|p| text(v, p))
        .filter(|s| !s.is_empty())
        .collect();
    let mut tags = Vec::new();
    let score = text(v, "/score");
    if score.parse::<f64>().is_ok_and(|s| s > 0.0) {
        tags.push(format!("{score} 分"));
    }
    let episodes = number(v, "/episodeTotal").max(number(v, "/episodeCount"));
    Some(MediaItem {
        id,
        platform: PlatformId::Renren,
        title,
        author: about.join(" · "),
        author_id: String::new(),
        cover_url: cover,
        duration_secs: 0,
        like_count: 0,
        comment_count: 0,
        tags,
        episode_count: (episodes > 0).then_some(episodes as u32),
    })
}

fn parse_episodes(page: &Value) -> Vec<EpisodeItem> {
    let all = list(page, "/data/episodeList");
    all.iter()
        .enumerate()
        .filter_map(|(i, ep)| {
            let sid = first_text(ep, &["/sid", "/id"]);
            let index = match number(ep, "/episodeNo") {
                0 => i as u32 + 1,
                n => n as u32,
            };
            let name = text(ep, "/title");
            let title = match (all.len(), name.is_empty()) {
                (1, true) => "正片".to_string(),
                (_, true) => format!("第 {index} 集"),
                (_, false) if name.chars().all(|c| c.is_ascii_digit()) => format!("第 {name} 集"),
                _ => name,
            };
            let free = !text(ep, "/feeMode").eq_ignore_ascii_case("vip");
            let id = format!("{EPISODE}{sid}");
            (!sid.is_empty()).then_some(EpisodeItem { id, index, title, duration_secs: 0, is_free: free })
        })
        .collect()
}

fn parse_playback(json: &Value) -> FluxResult<PlayableSource> {
    let yes = |v: &Value, p: &str| matches!(text(v, p).as_str(), "1" | "true") || v.pointer(p) == Some(&Value::Bool(true));
    let offered = list(json, "/data/sortedItems");
    let url = crypto::open_play_url(&text(json, "/data/m3u8/url"), &text(json, "/data/newSign"))?;
    if url.is_empty() {
        return Err(if offered.iter().any(|q| yes(q, "/canShowLogin")) {
            FluxError::AuthRequired("这一集登录人人视频后才能看".to_string())
        } else if offered.iter().any(|q| yes(q, "/canShowVip")) {
            FluxError::AuthRequired("这一集只有人人视频会员能看".to_string())
        } else {
            FluxError::NotFound("人人视频没有开放这一集的网页播放".to_string())
        });
    }
    let current = text(json, "/data/m3u8/currentQuality");
    let label = |code: &str| {
        offered
            .iter()
            .find(|q| text(q, "/qualityCode").eq_ignore_ascii_case(code))
            .map(|q| text(q, "/qualityDescription"))
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| match code {
                "SD" => "标清".to_string(),
                "HD" => "高清".to_string(),
                "OD" | "AI_OD" => "原画".to_string(),
                _ => code.to_string(),
            })
    };
    let is_playlist = url.split('?').next().unwrap_or("").ends_with(".m3u8");
    Ok(PlayableSource {
        urls: vec![url],
        audio_urls: vec![],
        headers: media_headers(),
        route_policy: RoutePolicy::Direct,
        mime_type: if is_playlist { "application/vnd.apple.mpegurl" } else { "video/mp4" }.to_string(),
        quality_label: label(&current),
        drm: None,
        subtitles: vec![],
        tracks: vec![],
        qualities: offered
            .iter()
            .map(|q| {
                let id = text(q, "/qualityCode");
                QualityOption { label: label(&id), locked: !yes(q, "/canPlay"), id }
            })
            .collect(),
    })
}

fn parse_comment(v: &Value) -> Option<CommentItem> {
    let content = text(v, "/content");
    if content.is_empty() {
        return None;
    }
    let time = number(v, "/createTime");
    Some(CommentItem {
        id: text(v, "/id"),
        author: first_text(v, &["/author/nickName", "/authorName"]),
        text: content,
        like_count: number(v, "/likeCount"),
        created_at: if time > 100_000_000_000 { time / 1000 } else { time } as i64,
        reply_count: number(v, "/replyCount") as u32,
        replies: list(v, "/replies").iter().filter_map(parse_comment).collect(),
        reply_cursor: None,
    })
}

/// `p` is `seconds,type,size,color,…`, `d` the text.
fn parse_danmaku(json: &Value) -> Vec<DanmakuItem> {
    let mut all: Vec<DanmakuItem> = json
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let (body, about) = (text(v, "/d"), text(v, "/p"));
            let mut about = about.split(',').map(str::trim);
            let at: f64 = about.next()?.parse().ok()?;
            let mode = about.next().and_then(|m| m.parse().ok()).unwrap_or(1);
            let color = about.nth(1).unwrap_or("");
            let color = match color.strip_prefix('#') {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => color.parse().ok(),
            };
            (!body.is_empty() && at >= 0.0).then(|| DanmakuItem {
                time_ms: (at * 1000.0) as u64,
                text: body,
                color_rgb: color.unwrap_or(0xFF_FFFF),
                mode,
                sender: None,
            })
        })
        .collect();
    all.sort_by_key(|d| d.time_ms);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_dramas_episodes_and_danmaku() {
        let drama = parse_drama(&serde_json::json!({
            "dramaId": 59136, "title": "<em>艾米丽</em>在巴黎", "cover": "http://img.bwcgee.cn/a.png",
            "year": 2026, "score": "7.0", "episodeTotal": "10"
        }))
        .expect("drama");
        assert_eq!((drama.id.as_str(), drama.title.as_str()), ("59136", "艾米丽在巴黎"));
        assert!(drama.cover_url.starts_with("https://img.yichengwlkj.com/a.png?"));
        assert_eq!((drama.episode_count, drama.tags[0].as_str()), (Some(10), "7.0 分"));

        let page = serde_json::json!({ "data": { "episodeList": [
            { "sid": "s1", "episodeNo": 1 }, { "sid": "s2", "episodeNo": 2, "title": "尾声", "feeMode": "vip" }
        ]}});
        let episodes = parse_episodes(&page);
        assert_eq!(episodes[0].title, "第 1 集");
        assert_eq!((episodes[1].title.as_str(), episodes[1].is_free), ("尾声", false));

        let danmaku = parse_danmaku(&serde_json::json!([
            { "d": "后", "p": "2.5,1,25,16711680,0" }, { "d": "先", "p": "1,1,25,#00ff00" }
        ]));
        assert_eq!((danmaku[0].text.as_str(), danmaku[0].color_rgb), ("先", 0x00FF00));
        assert_eq!((danmaku[1].time_ms, danmaku[1].color_rgb), (2500, 0xFF0000));
    }

    #[test]
    fn own_lists_are_of_dramas() {
        let watched = serde_json::json!({ "data": { "isEnd": false, "content": [
            { "id": 9, "seasonId": "58458", "episodeId": "438434", "title": "终极名单", "verticalCoverUrl": "http://img.bwcgee.cn/v.png" }
        ]}});
        let page = parse_mine(&watched, 1);
        assert_eq!((page.items[0].id.as_str(), page.next_cursor.as_deref()), ("58458", Some("2")));
        assert!(page.items[0].cover_url.starts_with(IMAGES));
        let followed = serde_json::json!({ "data": { "results": [{ "dramaId": 7, "title": "甲" }] } });
        assert!(!parse_mine(&followed, 1).has_more);
    }

    #[test]
    fn short_dramas_have_filters_of_their_own() {
        let group = |key: &str, items: Value| serde_json::json!({ "filterType": key, "dramaFilterItemList": items });
        let own = group("audience", serde_json::json!([{ "displayName": "偏好", "value": "" }, { "displayName": "男频", "value": "男频" }]));
        let tree = serde_json::json!({ "data": [
            group("dramaType", serde_json::json!([{ "value": "TV" }, { "value": "PLAYLET", "subFilterList": [own] }])),
            group("sort", serde_json::json!([{ "displayName": "最热", "value": "hot" }])),
            group("area", serde_json::json!([{ "displayName": "地区", "value": "" }, { "displayName": "美国", "value": "美国" }])),
        ] });
        let keys = |scope: &str| parse_filters(&tree, scope).into_iter().map(|g| g.key).collect::<Vec<_>>();
        assert_eq!(keys(""), ["sort", "area"]);
        assert_eq!(keys("TV:美国:hot"), ["sort"]);
        assert_eq!(keys("PLAYLET"), ["audience"]);
        assert_eq!(parse_filters(&tree, "")[1].options[0].name, "全部");
    }

    #[test]
    fn says_why_an_episode_does_not_play() {
        let json = serde_json::json!({ "data": { "m3u8": { "url": "" }, "sortedItems": [
            { "qualityCode": "HD", "canPlay": false, "canShowLogin": true }
        ]}});
        assert!(matches!(parse_playback(&json), Err(FluxError::AuthRequired(_))));
    }

    #[test]
    fn a_drama_that_cannot_be_read_does_not_end_the_list() {
        let mut all = vec![serde_json::json!({ "dramaId": 1, "title": "剧" }); ROWS as usize - 1];
        all.push(serde_json::json!({}));
        let page = parse_found(&serde_json::json!({ "data": all, "recordsTotal": 90 }), 1);
        assert!(page.items.len() < ROWS as usize);
        assert_eq!(page.next_cursor.as_deref(), Some("2"));
    }
}
