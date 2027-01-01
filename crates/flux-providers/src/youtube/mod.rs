//! YouTube over InnerTube, the API of its own pages, as a visitor.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use base64::Engine;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use futures_util::future::join_all;
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::json::{count, encode, first_text, list, number, text};
use crate::subtitles::language;

const API: &str = "https://www.youtube.com/youtubei/v1/";
/// YouTube's own topic channels. A visitor has no home page, so the first ones stand in for it.
const HOME: [&str; 4] =
    ["UC-9-kyTW8ZkZNDHQJ6FgpwQ", "UCYfdidRxbB8Qhf0Nx7ioOYw", "UCtFRv9O2AHqOZjjynzrv-xg", "UCEgdi0XIXXZ-qJOFPf4JSKw"];
/// This client is told plain urls, without a signature to solve.
const PLAYER_UA: &str =
    "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip";
const MAX_SIDE: u64 = 1080;
/// Starts the id of a playlist, whose videos are its episodes.
const PLAYLIST: &str = "pl:";
/// The feed's channel with the whole series of `OFFICIAL`.
const OFFICIAL_FEED: &str = "official";
/// Channels of those who own or license anime, which put whole series up for everyone.
const OFFICIAL: [(&str, &str); 14] = [
    ("UCgdwtyqBunlRb-i-7PnCssQ", "Muse木棉花-TW"),
    ("UCOsFUU8EtJGDd6-AouF_MwQ", "Muse木棉花-HK"),
    ("UC45ONEZZfMDZCnEhgYmVu-A", "Ani-One中文官方"),
    ("UCTs_U2LuIay1VmgFrbcweaw", "Ani-Mi動漫迷"),
    ("UCBxsPpM2YiwN6phyYgvc4Pw", "回歸線娛樂"),
    ("UCCrpNwDnc_ULP3tjUQsCkag", "曼迪Mighty TV"),
    ("UCdpiId0eJGnnIvfhpbJIM1w", "腾讯视频动漫"),
    ("UCQFyMGc6h30NMCd6HCk0ZPA", "哔哩哔哩动画"),
    ("UCM5qb75ErC1JMmdgWjN8HJA", "阅文动画"),
    ("UCYGppeNR9_jV8RzTTufNT6w", "优酷动漫"),
    ("UCiMQCHa1JKYHBB1CGrlFNkQ", "奥特曼中文频道"),
    ("UCejtUitnpnf8Be-v5NuDSLw", "GUNDAM CHANNEL"),
    ("UCzGf0DdUJVrsbcWL3e_tK1Q", "Anime! on TMS"),
    ("UC0wNSTMWIL3qaorLx0jie6A", "Ani-One Asia"),
];
/// Lists of these are not a series, or only for members.
const NOT_SERIES: [&str; 30] = [
    "clip", "vip", "pv", "get app", "trailer", "highlight", "ost", "shorts", "moments", "預告", "预告", "精華", "精华", "精彩", "會員", "会员", "代理", "資訊",
    "主題曲", "主题曲", "片段", "祝福", "情報", "情报", "回顧", "回顾", "集錦", "集锦", "latest", "gp20",
];
const PLAYLISTS_TAB: &str = "EglwbGF5bGlzdHPyBgQKAkIA";
const OFFICIAL_FRESH: Duration = Duration::from_secs(12 * 3600);
/// Where some of the channels did not answer.
const OFFICIAL_PART: Duration = Duration::from_secs(600);
/// The tab of a channel with its videos.
const VIDEOS_TAB: &str = "EgZ2aWRlb3PyBgQKAjoA";

pub struct YouTubeProvider {
    router: Arc<NetworkRouter>,
    api: String,
    visitor: RwLock<Option<String>>,
    /// Until when they are fresh, and what they are.
    official: Mutex<Option<(Instant, Vec<MediaItem>)>>,
}

impl YouTubeProvider {
    pub fn new(router: Arc<NetworkRouter>) -> Self {
        Self { router, api: API.to_string(), visitor: RwLock::default(), official: Mutex::new(None) }
    }

    async fn post(&self, endpoint: &str, body: &Value, ua: Option<&str>) -> FluxResult<Value> {
        let headers = ua.map(|ua| ("User-Agent".to_string(), ua.to_string())).into_iter().collect();
        let options = RequestOptions { headers, timeout: Duration::from_secs(20), ..Default::default() };
        let url = format!("{}{endpoint}?prettyPrint=false", self.api);
        let answer = self.router.post_json(RoutePolicy::Proxy, &url, body, &options).await?;
        let json: Value =
            serde_json::from_slice(&answer.body).map_err(|e| FluxError::ParseError(format!("YouTube：{e}")))?;
        let problem = text(&json, "/error/message");
        match problem.as_str() {
            "" if answer.status >= 400 => Err(FluxError::Network(format!("YouTube 返回 HTTP {}", answer.status))),
            "" => Ok(json),
            problem => Err(FluxError::Network(format!("YouTube：{problem}"))),
        }
    }

    fn visitor(&self) -> Option<String> {
        self.visitor.read().ok()?.clone()
    }

    /// Asks as the website does.
    async fn web(&self, endpoint: &str, mut body: Value) -> FluxResult<Value> {
        let visitor = self.visitor().unwrap_or_default();
        body["context"] = json!({ "client": {
            "clientName": "WEB", "clientVersion": "2.20250925.01.00", "hl": "zh-CN", "gl": "US", "visitorData": visitor
        } });
        let answer = self.post(endpoint, &body, None).await?;
        let told = text(&answer, "/responseContext/visitorData");
        if !told.is_empty() {
            // Only the first is kept.
            if let Ok(mut known) = self.visitor.write() {
                known.get_or_insert(told);
            }
        }
        Ok(answer)
    }

    async fn player(&self, id: &str) -> FluxResult<Value> {
        let known = self.visitor();
        let answer = self.ask_player(id).await?;
        // A visitor it has come to doubt is let in again as a new one.
        if known.is_none() || !doubted(&answer) {
            return Ok(answer);
        }
        if let Ok(mut kept) = self.visitor.write() {
            kept.take_if(|v| Some(&*v) == known.as_ref());
        }
        self.ask_player(id).await
    }

    async fn ask_player(&self, id: &str) -> FluxResult<Value> {
        if self.visitor().is_none() {
            self.web("browse", json!({ "browseId": HOME[0] })).await?;
        }
        let body = json!({
            "context": { "client": {
                "clientName": "ANDROID_VR", "clientVersion": "1.65.10", "deviceMake": "Oculus", "deviceModel": "Quest 3",
                "osName": "Android", "osVersion": "12L", "androidSdkVersion": 32, "hl": "zh-CN", "gl": "US",
                "visitorData": self.visitor()
            } },
            "videoId": id, "contentCheckOk": true, "racyCheckOk": true
        });
        self.post("player", &body, Some(PLAYER_UA)).await
    }

    async fn channel(&self, id: &str) -> FluxResult<Value> {
        self.web("browse", json!({ "browseId": id })).await
    }

    /// The series one of `OFFICIAL` has.
    async fn series_of(&self, id: &str, name: &str) -> FluxResult<Vec<MediaItem>> {
        let mut json = self.web("browse", json!({ "browseId": id, "params": PLAYLISTS_TAB })).await?;
        let mut all = Vec::new();
        for _ in 0..6 {
            all.extend(videos(&json).into_iter().filter(is_series));
            let Some(token) = more_of(&json) else { break };
            // What was read before a page fails still counts.
            let Ok(next) = self.web("browse", json!({ "continuation": token })).await else { break };
            json = next;
        }
        for item in &mut all {
            item.author = name.to_string();
            item.author_id = id.to_string();
        }
        Ok(all)
    }

    async fn official(&self) -> FluxResult<Vec<MediaItem>> {
        let mut kept = self.official.lock().await;
        if let Some((_, all)) = kept.as_ref().filter(|(until, _)| Instant::now() < *until) {
            return Ok(all.clone());
        }
        let answers = join_all(OFFICIAL.map(|(id, name)| self.series_of(id, name))).await;
        let whole = answers.iter().all(Result::is_ok);
        let mut problem = None;
        let mut lists: Vec<_> = Vec::new();
        for answer in answers {
            match answer {
                Ok(list) => lists.push(list.into_iter()),
                Err(e) => problem = Some(e),
            }
        }
        if let Some(e) = problem.filter(|_| lists.is_empty()) {
            return Err(e);
        }
        let all = in_turn(lists);
        if !all.is_empty() {
            *kept = Some((Instant::now() + if whole { OFFICIAL_FRESH } else { OFFICIAL_PART }, all.clone()));
        }
        Ok(all)
    }

    async fn home(&self) -> FluxResult<FeedPage> {
        let answers = join_all(HOME.map(|id| self.channel(id))).await;
        let mut failure = None;
        let mut lists: Vec<_> = Vec::new();
        for answer in answers {
            match answer {
                Ok(json) => lists.push(videos(&json).into_iter()),
                Err(e) => failure = Some(e),
            }
        }
        if let Some(e) = failure.filter(|_| lists.is_empty()) {
            return Err(e);
        }
        Ok(with_related(in_turn(lists)))
    }
}

#[async_trait]
impl MediaProvider for YouTubeProvider {
    fn id(&self) -> PlatformId {
        PlatformId::YouTube
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            supports_feed: true,
            supports_search: true,
            supports_episodes: true,
            supports_comments: true,
            supports_danmaku: false,
            supports_subtitles: true,
            supports_download: true,
            supports_login: false,
            route_policy: Some(RoutePolicy::Proxy),
        }
    }

    /// `channel` is the id of a YouTube channel, or `official`.
    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage> {
        let Some(cursor) = req.cursor else {
            return match req.channel {
                Some(id) if id == OFFICIAL_FEED => Ok(page(self.official().await?, None)),
                Some(id) => Ok(with_related(videos(&self.channel(&id).await?))),
                None => self.home().await,
            };
        };
        let body = match cursor.strip_prefix("rel:") {
            Some(id) => json!({ "videoId": id }),
            None => json!({ "continuation": cursor }),
        };
        let json = self.web("next", body).await?;
        // The page of a video also continues with its comments; the related videos are apart.
        let related = json.pointer("/contents/twoColumnWatchNextResults/secondaryResults").unwrap_or(&json);
        Ok(page(videos(related), continuation(related)))
    }

    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage> {
        let body = match req.cursor {
            Some(token) => json!({ "continuation": token }),
            None => json!({ "query": req.query, "params": search_params(&req.filters) }),
        };
        let json = self.web("search", body).await?;
        Ok(page(videos(&json), continuation(&json)))
    }

    async fn list_filters(&self, scope: &str) -> FluxResult<Vec<FilterGroup>> {
        if scope != "search" {
            return Ok(vec![]);
        }
        Ok(vec![
            FilterGroup::new("sort", "排序", [("0", "最相关"), ("3", "最多观看")]),
            FilterGroup::new("type", "类型", [("0", "全部类型"), ("1", "长视频"), ("9", "短视频"), ("3", "播放列表")]),
            FilterGroup::new("length", "时长", [("0", "全部时长"), ("4", "3 分钟以下"), ("5", "3–20 分钟"), ("2", "20 分钟以上")]),
            FilterGroup::new("date", "上传时间", [("0", "不限时间"), ("2", "今天"), ("3", "本周"), ("4", "本月"), ("5", "今年")]),
            FilterGroup::new("feature", "特点", [("0", "不限特点"), ("8", "直播中"), ("14", "4K"), ("4", "高清"), ("5", "有字幕")]),
        ])
    }

    async fn suggest(&self, query: &str) -> FluxResult<Vec<String>> {
        if query.trim().is_empty() {
            return Ok(vec![]);
        }
        let url = format!(
            "https://suggestqueries.google.com/complete/search?client=firefox&ds=yt&oe=utf-8&hl=zh-CN&q={}",
            encode(query.trim())
        );
        let json: Value = self.router.get_json(RoutePolicy::Proxy, &url, &RequestOptions::default()).await?;
        Ok(list(&json, "/1").iter().filter_map(|w| Some(w.as_str()?.to_string())).collect())
    }

    async fn fetch_related(&self, item_id: &str, cursor: Option<String>) -> FluxResult<FeedPage> {
        if item_id.starts_with(PLAYLIST) {
            return Ok(page(vec![], None));
        }
        let cursor = cursor.unwrap_or_else(|| format!("rel:{item_id}"));
        self.fetch_feed(FeedRequest { cursor: Some(cursor), ..Default::default() }).await
    }

    async fn fetch_author(&self, author_id: &str, cursor: Option<String>) -> FluxResult<FeedPage> {
        let body = match cursor {
            Some(token) => json!({ "continuation": token }),
            None => json!({ "browseId": author_id, "params": VIDEOS_TAB }),
        };
        let json = self.web("browse", body).await?;
        let mut items = videos(&json);
        for item in &mut items {
            // Where other lists have the channel, this one has the views.
            item.author.clear();
            item.author_id = author_id.to_string();
        }
        Ok(page(items, more_of(&json)))
    }

    async fn fetch_replies(&self, _item_id: &str, _comment_id: &str, cursor: &str) -> FluxResult<CommentPage> {
        let json = self.web("next", json!({ "continuation": cursor })).await?;
        let mut replies = parse_comments(&json);
        replies.next_cursor = continuation(&json);
        replies.has_more = replies.next_cursor.is_some();
        Ok(replies)
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        if let Some(id) = item_id.strip_prefix(PLAYLIST) {
            return parse_playlist(item_id, &self.channel(&format!("VL{id}")).await?);
        }
        parse_youtube_detail(&self.player(item_id).await?)
    }

    /// The videos of a playlist, by the episodes their titles name where most do.
    async fn list_episodes(&self, series_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        let Some(id) = series_id.strip_prefix(PLAYLIST) else { return Ok(vec![]) };
        let mut json = self.channel(&format!("VL{id}")).await?;
        let mut all = videos(&json);
        if all.is_empty() {
            return Err(hidden(&json));
        }
        // A hundred at a time.
        for _ in 0..9 {
            let Some(token) = more_of(&json) else { break };
            // What was read before a page fails still counts.
            let Ok(next) = self.web("browse", json!({ "continuation": token })).await else { break };
            json = next;
            let more = videos(&json);
            if more.is_empty() {
                break;
            }
            all.extend(more);
        }
        Ok(numbered(all))
    }

    async fn resolve_playback(&self, req: PlaybackRequest) -> FluxResult<PlayableSource> {
        let id = match req.episode_id {
            Some(id) => id,
            None if req.item_id.starts_with(PLAYLIST) => {
                let first = self.list_episodes(&req.item_id).await?.into_iter().next();
                first.ok_or_else(|| FluxError::NotFound("这个播放列表是空的".to_string()))?.id
            }
            None => req.item_id,
        };
        parse_youtube_playback(&self.player(&id).await?, req.quality.as_deref())
    }

    async fn fetch_comments(&self, item_id: &str, cursor: Option<String>) -> FluxResult<CommentPage> {
        let token = match cursor {
            Some(token) => Some(token),
            None if item_id.starts_with(PLAYLIST) => None,
            None => comments_token(&self.web("next", json!({ "videoId": item_id })).await?),
        };
        let Some(token) = token else {
            return Ok(CommentPage { items: vec![], next_cursor: None, has_more: false });
        };
        Ok(parse_comments(&self.web("next", json!({ "continuation": token })).await?))
    }

    async fn fetch_danmaku(&self, _item_id: &str) -> FluxResult<Vec<DanmakuItem>> {
        Ok(vec![])
    }
}

/// The filters of a search as the site writes them: a protobuf in base64.
fn search_params(filters: &Filters) -> Option<String> {
    let number = |key: &str| chosen(filters, key, "0").parse::<u8>().ok().filter(|n| (1..16).contains(n));
    let mut inner = Vec::new();
    for (field, key) in [(1, "date"), (2, "type"), (3, "length")] {
        inner.extend(number(key).into_iter().flat_map(|n| [field << 3, n]));
    }
    inner.extend(number("feature").into_iter().flat_map(|field| [field << 3, 1]));
    let mut all: Vec<u8> = number("sort").into_iter().flat_map(|n| [1 << 3, n]).collect();
    if !inner.is_empty() {
        all.extend([2 << 3 | 2, inner.len() as u8]);
        all.extend(inner);
    }
    (!all.is_empty()).then(|| encode(&base64::engine::general_purpose::STANDARD.encode(all)))
}

fn parse_playlist(item_id: &str, json: &Value) -> FluxResult<MediaDetail> {
    let about = "/metadata/playlistMetadataRenderer";
    let title = text(json, &format!("{about}/title"));
    if title.is_empty() {
        return Err(FluxError::NotFound("没有找到这个播放列表".to_string()));
    }
    let videos = videos(json);
    let first = videos.first().cloned();
    Ok(MediaDetail {
        item: MediaItem {
            id: item_id.to_string(),
            platform: PlatformId::YouTube,
            title,
            author: first.as_ref().map(|v| v.author.clone()).unwrap_or_default(),
            author_id: String::new(),
            cover_url: first.map(|v| v.cover_url).unwrap_or_default(),
            duration_secs: 0,
            like_count: 0,
            comment_count: 0,
            tags: vec![],
            // More than the first page has is not told.
            episode_count: more_of(json).is_none().then_some(videos.len() as u32),
        },
        description: text(json, &format!("{about}/description")),
        publish_time: None,
        chapters: vec![],
        extra: HashMap::new(),
    })
}

/// One of each list after the other, none twice.
fn in_turn(mut lists: Vec<std::vec::IntoIter<MediaItem>>) -> Vec<MediaItem> {
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    loop {
        let row: Vec<MediaItem> = lists.iter_mut().filter_map(Iterator::next).collect();
        if row.is_empty() {
            return items;
        }
        items.extend(row.into_iter().filter(|v| seen.insert(v.id.clone())));
    }
}

fn is_series(item: &MediaItem) -> bool {
    let title = item.title.to_lowercase();
    // Latin words stand alone: `ost` is also in `lost`. A year has no such end: `SEEDGP2026`.
    let words: HashSet<&str> = title.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let named = |w: &&str| if w.bytes().all(|b| b.is_ascii_alphabetic()) { words.contains(*w) } else { title.contains(*w) };
    item.id.starts_with(PLAYLIST) && !NOT_SERIES.iter().any(|w| named(&w))
}

/// Why a playlist shows no videos.
fn hidden(json: &Value) -> FluxError {
    let mut told = String::new();
    each(json, &["alertRenderer", "alertWithButtonRenderer"], &mut |_, v| told = label(v, "/text"));
    if told.is_empty() {
        return FluxError::NotFound("这个播放列表是空的".to_string());
    }
    FluxError::NotFound(format!("你所在的地区看不了（YouTube：{told}）"))
}

/// The episode a title names: `第12話`, `EP 3`, `Episode 4`, `#5`. `EP1-40` is no single one.
fn episode_number(title: &str) -> Option<u32> {
    let title = title.to_lowercase();
    let read = |rest: &str| {
        let rest = rest.trim_start_matches([' ', '.', '#', ':', '：']);
        let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        rest[..end].parse::<u32>().ok().map(|n| (n, rest[end..].trim_start().to_string()))
    };
    for (at, mark) in title.match_indices('第') {
        if let Some((n, rest)) = read(&title[at + mark.len()..]) {
            if rest.starts_with(['話', '话', '集', '回']) {
                return Some(n);
            }
        }
    }
    for mark in ["episode", "ep", "#"] {
        for (at, _) in title.match_indices(mark) {
            let apart = !title[..at].ends_with(|c: char| c.is_ascii_alphanumeric());
            if let Some((n, rest)) = read(&title[at + mark.len()..]).filter(|_| apart) {
                let on = rest.trim_start_matches(['-', '~', '～', '–', ' ']);
                if on.len() == rest.len() || !on.starts_with(|c: char| c.is_ascii_digit() || c == 'e') {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn numbered(all: Vec<MediaItem>) -> Vec<EpisodeItem> {
    let named: Vec<Option<u32>> = all.iter().map(|v| episode_number(&v.title)).collect();
    let apart: HashSet<u32> = named.iter().flatten().copied().collect();
    let by_name = apart.len() * 10 >= all.len() * 7;
    let mut taken = HashSet::new();
    let mut episodes: Vec<EpisodeItem> = all
        .into_iter()
        .zip(named)
        .enumerate()
        .filter_map(|(i, (v, n))| {
            // Trailers and recaps between them have no number, and a second version has one that was there.
            let index = if by_name { n.filter(|n| taken.insert(*n))? } else { i as u32 + 1 };
            Some(EpisodeItem { id: v.id, index, title: v.title, duration_secs: v.duration_secs, is_free: true })
        })
        .collect();
    episodes.sort_by_key(|e| e.index);
    episodes
}

fn page(items: Vec<MediaItem>, next_cursor: Option<String>) -> FeedPage {
    FeedPage { has_more: next_cursor.is_some(), items, next_cursor }
}

/// `items`, to be followed by what YouTube relates to one of them.
fn with_related(items: Vec<MediaItem>) -> FeedPage {
    let next = items.first().map(|v| format!("rel:{}", v.id));
    page(items, next)
}

/// Calls `visit` with every object under `key`, in order.
fn each<'a>(v: &'a Value, keys: &[&str], visit: &mut impl FnMut(&str, &'a Value)) {
    match v {
        Value::Object(map) => {
            for (key, child) in map {
                if keys.contains(&key.as_str()) {
                    visit(key, child);
                } else {
                    each(child, keys, visit);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|child| each(child, keys, visit)),
        _ => {}
    }
}

/// The videos of any page.
fn videos(json: &Value) -> Vec<MediaItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let keys = ["videoRenderer", "gridVideoRenderer", "compactVideoRenderer", "lockupViewModel", "shortsLockupViewModel"];
    each(json, &keys, &mut |key, v| {
        let item = match key {
            "lockupViewModel" => parse_lockup(v),
            "shortsLockupViewModel" => parse_short(v),
            _ => parse_renderer(v),
        };
        items.extend(item.filter(|i| seen.insert(i.id.clone())));
    });
    items
}

fn continuation(json: &Value) -> Option<String> {
    let mut token = None;
    each(json, &["continuationItemRenderer"], &mut |_, v| {
        let found = first_text(v, &[
            "/continuationEndpoint/continuationCommand/token",
            "/button/buttonRenderer/command/continuationCommand/token",
        ]);
        token = Some(found).filter(|t| !t.is_empty()).or(token.take());
    });
    token
}

/// Of a page's own list: panels beside it, such as a channel's description, have continuations too.
fn more_of(json: &Value) -> Option<String> {
    continuation(json.get("contents").unwrap_or(json))
}

/// Text sent whole or in runs.
fn label(v: &Value, pointer: &str) -> String {
    let runs = list(v, &format!("{pointer}/runs"));
    if runs.is_empty() {
        return first_text(v, &[&format!("{pointer}/simpleText"), &format!("{pointer}/content")]);
    }
    runs.iter().filter_map(|r| r.get("text")?.as_str()).collect()
}

/// `1:02:03` in seconds; `0` for anything else, such as the badge of a live stream.
fn seconds(clock: &str) -> u64 {
    clock.split(':').try_fold(0, |sum, part| part.trim().parse::<u64>().ok().map(|n| sum * 60 + n)).unwrap_or(0)
}

fn video(id: String, title: String, author: String, author_id: String, clock: &str) -> Option<MediaItem> {
    (id.len() == 11 && !title.is_empty()).then(|| MediaItem {
        cover_url: format!("https://i.ytimg.com/vi/{id}/hq720.jpg"),
        id,
        platform: PlatformId::YouTube,
        title,
        author,
        author_id,
        duration_secs: seconds(clock),
        like_count: 0,
        comment_count: 0,
        tags: if clock.contains("直播") || clock.eq_ignore_ascii_case("live") { vec!["直播".to_string()] } else { vec![] },
        episode_count: None,
    })
}

fn parse_renderer(v: &Value) -> Option<MediaItem> {
    let by = ["/ownerText", "/shortBylineText", "/longBylineText"].into_iter().find(|p| v.pointer(p).is_some()).unwrap_or("");
    let badge = "/thumbnailOverlays/0/thumbnailOverlayTimeStatusRenderer/text";
    let clock = if v.get("lengthText").is_some() { label(v, "/lengthText") } else { label(v, badge) };
    let author_id = text(v, &format!("{by}/runs/0/navigationEndpoint/browseEndpoint/browseId"));
    let mut item = video(text(v, "/videoId"), label(v, "/title"), label(v, by), author_id, &clock)?;
    item.cover_url = cover(list(v, "/thumbnail/thumbnails")).unwrap_or(item.cover_url);
    Some(item)
}

/// A short, of which only its views are told besides its title.
fn parse_short(v: &Value) -> Option<MediaItem> {
    let watch = "/onTap/innertubeCommand/reelWatchEndpoint";
    let views = text(v, "/overlayMetadata/secondaryText/content");
    let mut item = video(text(v, &format!("{watch}/videoId")), text(v, "/overlayMetadata/primaryText/content"), views, String::new(), "")?;
    item.cover_url = cover(list(v, &format!("{watch}/thumbnail/thumbnails"))).unwrap_or(item.cover_url);
    item.tags = vec!["Shorts".to_string()];
    Some(item)
}

fn parse_lockup(v: &Value) -> Option<MediaItem> {
    let playlist = match text(v, "/contentType").as_str() {
        "LOCKUP_CONTENT_TYPE_VIDEO" => false,
        "LOCKUP_CONTENT_TYPE_PLAYLIST" | "LOCKUP_CONTENT_TYPE_PODCAST" => true,
        _ => return None,
    };
    let mut clock = String::new();
    each(v, &["thumbnailBadgeViewModel"], &mut |_, badge| {
        let told = text(badge, "/text");
        if clock.is_empty() {
            clock = told;
        }
    });
    let about = "/metadata/lockupMetadataViewModel";
    let author = text(v, &format!("{about}/metadata/contentMetadataViewModel/metadataRows/0/metadataParts/0/text/content"));
    let title = text(v, &format!("{about}/title/content"));
    let mut author_id = String::new();
    each(v, &["browseId"], &mut |_, id| {
        if let Some(id) = id.as_str().filter(|id| author_id.is_empty() && id.starts_with("UC")) {
            author_id = id.to_string();
        }
    });
    if playlist {
        let digits: String = clock.chars().filter(char::is_ascii_digit).collect();
        let id = text(v, "/contentId");
        let covers = list(v, "/contentImage/collectionThumbnailViewModel/primaryThumbnail/thumbnailViewModel/image/sources");
        return (!id.is_empty() && !title.is_empty()).then(|| MediaItem {
            id: format!("{PLAYLIST}{id}"),
            platform: PlatformId::YouTube,
            title,
            author,
            author_id,
            cover_url: cover(covers).unwrap_or_default(),
            duration_secs: 0,
            like_count: 0,
            comment_count: 0,
            tags: vec!["播放列表".to_string()],
            episode_count: digits.parse().ok(),
        });
    }
    let mut item = video(text(v, "/contentId"), title, author, author_id, &clock)?;
    item.cover_url = cover(list(v, "/contentImage/thumbnailViewModel/image/sources")).unwrap_or(item.cover_url);
    Some(item)
}

fn cover(sizes: &[Value]) -> Option<String> {
    let url = text(sizes.last()?, "/url");
    (!url.is_empty()).then(|| if url.starts_with("//") { format!("https:{url}") } else { url })
}

fn comments_token(json: &Value) -> Option<String> {
    let mut token = None;
    each(json, &["itemSectionRenderer"], &mut |_, section| {
        if text(section, "/sectionIdentifier") == "comment-item-section" {
            token = continuation(section);
        }
    });
    token
}

fn parse_comments(json: &Value) -> CommentPage {
    let mut threads = HashMap::new();
    each(json, &["commentThreadRenderer"], &mut |_, t| {
        if let Some(token) = t.get("replies").and_then(continuation) {
            threads.insert(text(t, "/commentViewModel/commentViewModel/commentId"), token);
        }
    });
    let mut items = Vec::new();
    each(json, &["commentEntityPayload"], &mut |_, c| {
        let id = text(c, "/properties/commentId");
        items.push(CommentItem {
            replies: vec![],
            reply_cursor: threads.remove(&id),
            id,
            author: text(c, "/author/displayName").trim_start_matches('@').to_string(),
            text: text(c, "/properties/content/content"),
            like_count: count(&first_text(c, &["/toolbar/likeCountNotliked", "/toolbar/likeCountLiked"])),
            // Told only as "3 days ago".
            created_at: 0,
            reply_count: count(&text(c, "/toolbar/replyCount")) as u32,
        });
    });
    // The last item continues the list; earlier ones continue the replies of a comment.
    let next_cursor = list(json, "/onResponseReceivedEndpoints").iter().rev().find_map(|e| {
        let items = [list(e, "/reloadContinuationItemsCommand/continuationItems"), list(e, "/appendContinuationItemsAction/continuationItems")];
        continuation(items.into_iter().find_map(|i| i.last())?)
    });
    CommentPage { items, has_more: next_cursor.is_some(), next_cursor }
}

pub fn parse_youtube_detail(json: &Value) -> FluxResult<MediaDetail> {
    let about = json.get("videoDetails").ok_or_else(|| refusal(json))?;
    let description = text(about, "/shortDescription");
    Ok(MediaDetail {
        chapters: parse_chapters_from_description(&description),
        item: MediaItem {
            id: text(about, "/videoId"),
            platform: PlatformId::YouTube,
            title: text(about, "/title"),
            author: text(about, "/author"),
            author_id: text(about, "/channelId"),
            cover_url: cover(list(about, "/thumbnail/thumbnails")).unwrap_or_default(),
            duration_secs: number(about, "/lengthSeconds"),
            like_count: 0,
            comment_count: 0,
            tags: vec![],
            episode_count: None,
        },
        description,
        publish_time: None,
        extra: HashMap::new(),
    })
}

/// Whether the visitor was taken for a machine, rather than the video kept for some.
fn doubted(json: &Value) -> bool {
    let reason = first_text(json, &["/playabilityStatus/reason", "/playabilityStatus/messages/0"]).to_lowercase();
    text(json, "/playabilityStatus/status") == "LOGIN_REQUIRED" && ["机器人", "機器人", "a bot"].iter().any(|w| reason.contains(w))
}

/// Why there is nothing to play.
fn refusal(json: &Value) -> FluxError {
    let reason = first_text(json, &["/playabilityStatus/reason", "/playabilityStatus/messages/0"]);
    match text(json, "/playabilityStatus/status").as_str() {
        // There is no account here to sign in with.
        "LOGIN_REQUIRED" if doubted(json) => FluxError::AntiBotChallenge("YouTube 把这里当成了机器人，过一会儿再试，或换一个代理节点".to_string()),
        "LOGIN_REQUIRED" => FluxError::NotFound(format!("YouTube 只给登录的用户看这个视频：{reason}")),
        _ if reason.is_empty() => FluxError::NotFound("YouTube 没有返回这个视频".to_string()),
        _ => FluxError::NotFound(format!("YouTube：{reason}")),
    }
}

pub fn parse_youtube_playback(json: &Value, wanted: Option<&str>) -> FluxResult<PlayableSource> {
    let live = text(json, "/streamingData/hlsManifestUrl");
    let whole = list(json, "/streamingData/formats").iter().map(|f| text(f, "/url")).filter(|u| !u.is_empty());
    let mut source = PlayableSource {
        urls: if live.is_empty() { whole.collect() } else { vec![live.clone()] },
        audio_urls: vec![],
        headers: HashMap::from([("User-Agent".to_string(), PLAYER_UA.to_string())]),
        route_policy: RoutePolicy::Proxy,
        mime_type: if live.is_empty() { "video/mp4" } else { "application/vnd.apple.mpegurl" }.to_string(),
        quality_label: if live.is_empty() { "360P" } else { "直播" }.to_string(),
        drm: None,
        subtitles: parse_subtitles(json),
        tracks: vec![],
        qualities: vec![],
    };
    if live.is_empty() {
        let files = list(json, "/streamingData/adaptiveFormats");
        let sound = files.iter().filter(|f| text(f, "/mimeType").starts_with("audio/mp4") && number(f, "/itag") == 140);
        // A dubbed video has a file for each language.
        let own = |f: &&Value| f.pointer("/audioTrack").is_none_or(|t| t.pointer("/audioIsDefault") == Some(&json!(true)));
        let sound = sound.clone().find(own).or(sound.clone().next()).and_then(dash_track);
        let mut pictures: Vec<DashTrack> = files
            .iter()
            .filter(|f| text(f, "/mimeType").contains("avc1"))
            .filter_map(dash_track)
            .filter(|t| side(t) <= MAX_SIDE)
            .collect();
        pictures.sort_by_key(|t| std::cmp::Reverse((side(t), t.fps, t.bandwidth)));
        pictures.dedup_by_key(|t| side(t));
        if let Some(sound) = sound.filter(|_| !pictures.is_empty()) {
            let name = |t: &DashTrack| format!("{}P", side(t));
            source.qualities =
                pictures.iter().map(|t| QualityOption { id: name(t), label: name(t), locked: false }).collect();
            if let Some(only) = pictures.iter().find(|t| Some(name(t).as_str()) == wanted).cloned() {
                pictures = vec![only];
            }
            source.quality_label = name(&pictures[0]);
            source.tracks = pictures;
            source.tracks.push(sound);
        }
    }
    if source.urls.is_empty() && source.tracks.is_empty() {
        return Err(refusal(json));
    }
    Ok(source)
}

/// The short side as YouTube counts it: a wide film of 1920×800 is still 1080P.
fn side(t: &DashTrack) -> u64 {
    let (long, short) = (u64::from(t.width.max(t.height)), u64::from(t.width.min(t.height)));
    [144, 240, 360, 480, 720, 1080, 1440, 2160]
        .into_iter()
        .find(|s| short <= *s + 8 && long <= s * 16 / 9 + 16)
        .unwrap_or(short)
}

fn dash_track(f: &Value) -> Option<DashTrack> {
    let url = text(f, "/url");
    let mime = text(f, "/mimeType");
    let codecs = mime.split_once("codecs=\"")?.1.trim_end_matches('"').to_string();
    let range = |name: &str| (number(f, &format!("/{name}/start")), number(f, &format!("/{name}/end")));
    let index = range("indexRange");
    (!url.is_empty() && index.1 > 0).then(|| DashTrack {
        urls: vec![url],
        is_audio: mime.starts_with("audio/"),
        codecs,
        bandwidth: number(f, "/bitrate"),
        width: number(f, "/width") as u32,
        height: number(f, "/height") as u32,
        fps: number(f, "/fps") as u32,
        init: range("initRange"),
        index,
    })
}

/// The captions of the video, with a Chinese translation of them when it has none.
fn parse_subtitles(json: &Value) -> Vec<SubtitleTrack> {
    let captions = list(json, "/captions/playerCaptionsTracklistRenderer/captionTracks");
    let track = |lang: String, label: String, url: String| SubtitleTrack {
        lang,
        label,
        format: "json3".to_string(),
        url: Some(url),
        content: None,
    };
    // Without `fmt` or another `fmt` the answer is XML.
    let url = |c: &Value| format!("{}&fmt=json3", text(c, "/baseUrl").replace("&fmt=srv3", ""));
    let mut tracks: Vec<SubtitleTrack> = captions
        .iter()
        .map(|c| {
            let code = text(c, "/languageCode");
            let name = Some(label(c, "/name")).filter(|n| !n.is_empty()).unwrap_or_else(|| language(&code));
            track(code, name, url(c))
        })
        .collect();
    let written = captions.iter().find(|c| text(c, "/kind") != "asr").or(captions.first());
    if let Some(c) = written.filter(|_| !tracks.iter().any(|t| t.lang.starts_with("zh"))) {
        tracks.insert(0, track("zh-Hans".to_string(), "中文（自动翻译）".to_string(), format!("{}&tlang=zh-Hans", url(c))));
    }
    tracks
}

pub fn parse_chapters_from_description(desc: &str) -> Vec<ChapterMarker> {
    desc.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            let (ts, title) = trimmed.split_once(' ')?;
            let parts: Vec<u64> = ts.split(':').filter_map(|p| p.parse().ok()).collect();
            let secs = match parts.as_slice() {
                [m, s] => m * 60 + s,
                [h, m, s] => h * 3600 + m * 60 + s,
                _ => return None,
            };
            Some(ChapterMarker {
                title: title.trim_start_matches(['-', ' ']).to_string(),
                start_ms: secs * 1000,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_the_episodes_of_a_playlist() {
        let told = ["《番》第3季 第12話【X】", "Show EP 03 | x", "Show Episode 4", "Show #5", "【EP01-40】合集", "第三季 PV", "Step 3"];
        assert_eq!(told.map(episode_number), [Some(12), Some(3), Some(4), Some(5), None, None, None]);
        let named = |t: &str| video("aaaaaaaaaaa".to_string(), t.to_string(), String::new(), String::new(), "").unwrap();
        let index = |all: Vec<EpisodeItem>| all.into_iter().map(|e| e.index).collect::<Vec<_>>();
        assert_eq!(index(numbered(["第3話", "第2話", "第1話", "PV"].map(named).to_vec())), [1, 2, 3]);
        assert_eq!(index(numbered(["甲", "乙", "第1話"].map(named).to_vec())), [1, 2, 3]);
        let series = |t: &str| is_series(&MediaItem { id: "pl:x".to_string(), ..named(t) });
        assert!(series("《Lost Song》(繁中字幕)") && !series("👉CLIP《永生》") && !series("新番 PV") && !series("👑會員專屬"));
        let alert = json!({ "alerts": [{ "alertWithButtonRenderer": { "text": { "simpleText": "已隐藏 38 个无法播放的视频" } } }] });
        assert!(hidden(&alert).to_string().contains("地区看不了"));
    }

    #[test]
    fn reads_chapters() {
        let chapters = parse_chapters_from_description("00:00 Intro\n02:30 Architecture\n01:05:00 Q&A");
        assert_eq!(chapters.len(), 3);
        assert_eq!(chapters[1].start_ms, 150_000);
        assert_eq!(chapters[2].title, "Q&A");
    }

    #[test]
    fn reads_both_kinds_of_lists() {
        let json = json!({ "contents": [
            { "videoRenderer": { "videoId": "aaaaaaaaaaa", "title": { "runs": [{ "text": "A" }, { "text": "B" }] },
                "ownerText": { "runs": [{ "text": "Me" }] }, "lengthText": { "simpleText": "1:02:03" } } },
            { "lockupViewModel": { "contentId": "bbbbbbbbbbb", "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
                "contentImage": { "thumbnailViewModel": { "image": { "sources": [{ "url": "//i/x.jpg" }] },
                    "overlays": [{ "thumbnailBadgeViewModel": { "text": "0:42" } }] } },
                "metadata": { "lockupMetadataViewModel": { "title": { "content": "C" }, "metadata": { "contentMetadataViewModel": {
                    "metadataRows": [{ "metadataParts": [{ "text": { "content": "You" } }] }] } } } } } },
            { "videoRenderer": { "videoId": "aaaaaaaaaaa", "title": { "simpleText": "again" } } },
            { "continuationItemRenderer": { "continuationEndpoint": { "continuationCommand": { "token": "t" } } } }
        ] });
        let found = videos(&json);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].title.as_str(), found[0].duration_secs), ("AB", 3723));
        assert_eq!((found[1].author.as_str(), found[1].duration_secs), ("You", 42));
        assert_eq!(found[1].cover_url, "https://i/x.jpg");
        assert_eq!(continuation(&json).as_deref(), Some("t"));
    }

    #[test]
    fn writes_the_filters_of_a_search() {
        let of = |all: &[(&str, &str)]| search_params(&all.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        assert_eq!(of(&[("sort", "0")]), None);
        assert_eq!(of(&[("sort", "3"), ("type", "1")]).as_deref(), Some("CAMSAhAB"));
        assert_eq!(of(&[("type", "3")]).as_deref(), Some("EgIQAw%3D%3D"));
        assert_eq!(of(&[("feature", "14")]).as_deref(), Some("EgJwAQ%3D%3D"));
    }

    #[test]
    fn plays_picture_and_sound_apart() {
        let range = |a: &str, b: &str| json!({ "start": a, "end": b });
        let file = |itag: u32, mime: &str, w: u32, h: u32| json!({
            "itag": itag, "url": format!("u{itag}"), "mimeType": mime, "bitrate": 1, "width": w, "height": h, "fps": 30,
            "initRange": range("0", "9"), "indexRange": range("10", "19")
        });
        let avc = "video/mp4; codecs=\"avc1.640028\"";
        let json = json!({
            "streamingData": {
                "formats": [{ "url": "whole" }],
                "adaptiveFormats": [
                    file(137, avc, 1920, 800), file(136, avc, 1280, 534), file(248, "video/webm; codecs=\"vp9\"", 1920, 800),
                    file(140, "audio/mp4; codecs=\"mp4a.40.2\"", 0, 0)
                ]
            },
            "captions": { "playerCaptionsTracklistRenderer": { "captionTracks": [
                { "languageCode": "en", "name": { "simpleText": "英语" }, "baseUrl": "https://y/t?v=1" }
            ] } }
        });
        let auto = parse_youtube_playback(&json, None).expect("playable");
        assert_eq!(auto.tracks.len(), 3);
        assert_eq!(auto.quality_label, "1080P");
        assert_eq!(auto.subtitles[0].url.as_deref(), Some("https://y/t?v=1&fmt=json3&tlang=zh-Hans"));
        let one = parse_youtube_playback(&json, Some("720P")).expect("playable");
        assert_eq!(one.tracks.iter().map(|t| t.urls[0].as_str()).collect::<Vec<_>>(), ["u136", "u140"]);
        assert_eq!(one.qualities.len(), 2);
        let refused = json!({ "playabilityStatus": { "status": "LOGIN_REQUIRED", "reason": "x" } });
        assert!(matches!(parse_youtube_playback(&refused, None), Err(FluxError::NotFound(_))));
        let doubted = json!({ "playabilityStatus": { "status": "LOGIN_REQUIRED", "reason": "请登录以确认您不是机器人" } });
        assert!(matches!(parse_youtube_playback(&doubted, None), Err(FluxError::AntiBotChallenge(_))));
    }

    #[tokio::test]
    async fn a_doubted_visitor_is_replaced_and_a_page_that_fails_keeps_the_others() {
        static VISITORS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let at = crate::testing::site(|path, got| {
            Some(match path.split('?').next()? {
                "/browse" if got.contains("continuation") => return None,
                "/browse" if got.contains("VLlist") => json!({ "contents": [
                    { "videoRenderer": { "videoId": "aaaaaaaaaaa", "title": { "simpleText": "第1話" } } },
                    { "continuationItemRenderer": { "continuationEndpoint": { "continuationCommand": { "token": "t" } } } }
                ], "metadata": { "playlistMetadataRenderer": { "title": "番" } } }).to_string(),
                "/browse" => json!({ "responseContext": { "visitorData": format!("v{}", VISITORS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) } }).to_string(),
                "/player" if got.contains("\"v1\"") => json!({ "videoDetails": { "videoId": "x", "title": "T" } }).to_string(),
                _ => json!({ "playabilityStatus": { "status": "LOGIN_REQUIRED", "reason": "Sign in to confirm you’re not a bot" } }).to_string(),
            })
        })
        .await;
        let mut site = YouTubeProvider::new(Arc::new(NetworkRouter::new(None).unwrap()));
        site.api = format!("{at}/");
        // The first is doubted at once; the next request gets another.
        assert!(matches!(site.get_detail("x").await, Err(FluxError::AntiBotChallenge(_))));
        assert_eq!(site.get_detail("x").await.unwrap().item.title, "T");
        assert_eq!(site.list_episodes("pl:list").await.unwrap().len(), 1);
        assert_eq!(site.get_detail("pl:list").await.unwrap().item.episode_count, None);
    }
}
