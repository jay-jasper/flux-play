pub mod library;
pub mod mine;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use flux_auth::{LocalAuthStore, SecretStore};
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use md5::{Digest, Md5};
use serde_json::Value;

use self::library::{LIBRARY, SEASON};
use self::mine::MINE;
use crate::accounts::{Profile, bilibili_profile};
use crate::json::{encode, first_text, list, number, plain, text};

const API: &str = "https://api.bilibili.com/";
/// The key of signed requests changes once a day.
const SIGNS: Duration = Duration::from_secs(3600);
/// A video does not wait longer for its subtitles.
const SUBTITLES: Duration = Duration::from_secs(4);
const MIXIN_KEY_ENC_TAB: [usize; 64] = [
    46, 47, 18, 2, 53, 8, 23, 32, 15, 50, 10, 31, 58, 3, 45, 35, 27, 43, 5, 49, 33, 9, 42, 19,
    29, 28, 14, 39, 12, 38, 41, 13, 37, 48, 7, 16, 24, 55, 40, 61, 26, 17, 0, 1, 60, 51, 30, 4,
    22, 25, 54, 21, 56, 59, 6, 63, 57, 62, 11, 36, 20, 34, 44, 52,
];

pub fn get_mixin_key(raw: &str) -> String {
    let bytes = raw.as_bytes();
    MIXIN_KEY_ENC_TAB
        .iter()
        .take(32)
        .filter_map(|&idx| bytes.get(idx).map(|&b| b as char))
        .collect()
}

/// Computes Bilibili WBI `w_rid` signature over sorted query parameters.
pub fn sign_wbi_params(params: &BTreeMap<String, String>, mixin_key: &str, wts: u64) -> String {
    let mut sorted = params.clone();
    sorted.insert("wts".to_string(), wts.to_string());
    let query = sorted
        .iter()
        .map(|(k, v)| {
            let clean: String = v
                .chars()
                .filter(|c| !matches!(c, '!' | '\'' | '(' | ')' | '*'))
                .collect();
            // As `encodeURIComponent` writes it: the site signs the same text.
            let enc = encode(&clean).replace('+', "%20").replace("%7E", "~");
            format!("{k}={enc}")
        })
        .collect::<Vec<_>>()
        .join("&");

    let mut hasher = Md5::new();
    hasher.update(format!("{query}{mixin_key}").as_bytes());
    let digest = hasher.finalize();
    let w_rid: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("{query}&w_rid={w_rid}")
}

pub struct BilibiliProvider {
    router: Arc<NetworkRouter>,
    auth: Arc<LocalAuthStore>,
    /// The anonymous device id the API wants from visitors.
    buvid: RwLock<Option<String>>,
    /// The key requests are signed with, and when it was fetched.
    mixin: tokio::sync::Mutex<Option<(Instant, String)>>,
    /// The filters of each kind of season.
    conditions: RwLock<HashMap<String, Vec<FilterGroup>>>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BiliQrSession {
    pub url: String,
    pub qrcode_key: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BiliQrPollResult {
    pub code: i64,
    pub message: String,
    pub logged_in: bool,
}

impl BilibiliProvider {
    pub fn new(router: Arc<NetworkRouter>, auth: Arc<LocalAuthStore>) -> Self {
        Self { router, auth, buvid: RwLock::new(None), mixin: Default::default(), conditions: RwLock::default() }
    }

    pub async fn fetch_wbi_mixin_key(&self) -> FluxResult<String> {
        let opts = RequestOptions { headers: self.headers().await, ..Default::default() };
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, "https://api.bilibili.com/x/web-interface/nav", &opts)
            .await?;
        extract_wbi_key_from_nav(&json)
    }

    /// A GET of an API that wants to be signed, or unsigned where that is refused.
    async fn signed(&self, path: &str, params: &[(&str, &str)]) -> FluxResult<Value> {
        let key = async {
            let mut kept = self.mixin.lock().await;
            if let Some((_, key)) = kept.as_ref().filter(|(at, _)| at.elapsed() < SIGNS) {
                return Some(key.clone());
            }
            let key = self.fetch_wbi_mixin_key().await.ok()?;
            *kept = Some((Instant::now(), key.clone()));
            Some(key)
        };
        if let Some(key) = key.await {
            let params = params.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            match self.api(&format!("{API}{path}?{}", sign_wbi_params(&params, &key, crate::json::now_ms() / 1000))).await {
                Err(e) if !matches!(e, FluxError::AuthRequired(_) | FluxError::NetworkTimeout(_)) => *self.mixin.lock().await = None,
                answer => return answer,
            }
        }
        let query: Vec<String> = params.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect();
        self.api(&format!("{API}{path}?{}", query.join("&"))).await
    }

    /// The subtitles of a video, which only an account is told; none when that fails.
    async fn subtitles(&self, item_id: &str, cid: &str) -> Vec<SubtitleTrack> {
        if !self.signed_in() {
            return vec![];
        }
        let ask = async {
            let (key, id, cid) = match cid.split_once('-') {
                Some((episode, cid)) => {
                    let season = self.season(item_id.strip_prefix(SEASON)?).await.ok()?;
                    let aid = list(&season, "/result/episodes").iter().find(|e| text(e, "/id") == episode).map(|e| text(e, "/aid"))?;
                    ("aid", aid, cid)
                }
                None => ("bvid", item_id.to_string(), cid),
            };
            self.signed("x/player/wbi/v2", &[(key, &id), ("cid", cid)]).await.ok()
        };
        tokio::time::timeout(SUBTITLES, ask).await.ok().flatten().map(|json| parse_subtitles(&json)).unwrap_or_default()
    }

    /// Whose account is saved; `None` once it has expired.
    pub async fn profile(&self) -> FluxResult<Option<Profile>> {
        let opts = RequestOptions { headers: self.headers().await, ..Default::default() };
        let json: Value = self.router.get_json(RoutePolicy::Direct, &format!("{API}x/web-interface/nav"), &opts).await?;
        match json.get("code").and_then(Value::as_i64) {
            Some(0 | -101) => Ok(bilibili_profile(&json)),
            _ => Err(FluxError::Network(format!("哔哩哔哩：{}", text(&json, "/message")))),
        }
    }

    fn signed_in(&self) -> bool {
        matches!(self.auth.get("bilibili_cookie"), Ok(Some(_)))
    }

    /// The number of the signed-in user.
    fn own_id(&self) -> FluxResult<String> {
        let cookie = self.auth.get("bilibili_cookie")?.unwrap_or_default();
        let id = cookie.split(';').find_map(|c| c.trim().strip_prefix("DedeUserID=").map(str::to_string));
        id.ok_or_else(|| FluxError::AuthRequired("登录哔哩哔哩后才能看自己的收藏夹".to_string()))
    }

    async fn folders(&self) -> FluxResult<FilterGroup> {
        let url = format!("{API}x/v3/fav/folder/created/list-all?up_mid={}", encode(&self.own_id()?));
        Ok(mine::parse_folders(&self.api(&url).await?))
    }

    /// A page of one of the user's own lists.
    async fn fetch_mine(&self, which: &str, filters: &Filters, cursor: Option<String>) -> FluxResult<FeedPage> {
        match which {
            "follow" => {
                let from = cursor.unwrap_or_default();
                let url = format!("{API}x/polymer/web-dynamic/v1/feed/all?type=video&timezone_offset=-480&offset={}", encode(&from));
                Ok(mine::parse_following(&self.api(&url).await?))
            }
            "later" => Ok(mine::parse_later(&self.api(&format!("{API}x/v2/history/toview")).await?)),
            "watched" => {
                let from = cursor.unwrap_or_default();
                let (max, at) = from.split_once('-').unwrap_or(("0", "0"));
                let url = format!("{API}x/web-interface/history/cursor?ps=24&business=&max={}&view_at={}", encode(max), encode(at));
                Ok(mine::parse_watched(&self.api(&url).await?))
            }
            _ => {
                let folder = match filters.get("folder") {
                    Some(id) => id.clone(),
                    None => self.folders().await?.options.into_iter().next().map(|f| f.id).unwrap_or_default(),
                };
                let page = cursor.and_then(|c| c.parse().ok()).unwrap_or(1);
                let url = format!("{API}x/v3/fav/resource/list?media_id={}&pn={page}&ps=20&platform=web", encode(&folder));
                Ok(mine::parse_folder(&self.api(&url).await?, page))
            }
        }
    }

    pub async fn generate_qr_login(&self) -> FluxResult<BiliQrSession> {
        let json: Value = self
            .router
            .get_json(
                RoutePolicy::Direct,
                "https://passport.bilibili.com/x/passport-login/web/qrcode/generate",
                &RequestOptions::default(),
            )
            .await?;
        let url = json
            .pointer("/data/url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| FluxError::ParseError("missing bilibili qr url".to_string()))?
            .to_string();
        let qrcode_key = json
            .pointer("/data/qrcode_key")
            .and_then(|v| v.as_str())
            .ok_or_else(|| FluxError::ParseError("missing bilibili qrcode_key".to_string()))?
            .to_string();
        Ok(BiliQrSession { url, qrcode_key })
    }

    pub async fn poll_qr_login(&self, qrcode_key: &str) -> FluxResult<BiliQrPollResult> {
        let url = format!(
            "https://passport.bilibili.com/x/passport-login/web/qrcode/poll?qrcode_key={qrcode_key}"
        );
        let resp = self
            .router
            .get_response(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        let json: Value = serde_json::from_slice(&resp.body)
            .map_err(|e| FluxError::ParseError(format!("bilibili qr poll json: {e}")))?;
        let code = json.pointer("/data/code").and_then(|v| v.as_i64()).unwrap_or(-1);
        let message = json
            .pointer("/data/message")
            .and_then(|v| v.as_str())
            .unwrap_or("等待扫码")
            .to_string();
        let logged_in = code == 0;
        if logged_in {
            let cookie = resp.headers.get("set-cookie").map(|raw| login_cookie(raw)).unwrap_or_default();
            if cookie.is_empty() {
                return Err(FluxError::ParseError("登录成功，但没有收到 Cookie".to_string()));
            }
            self.auth.set("bilibili_cookie", &cookie)?;
        }
        Ok(BiliQrPollResult {
            code,
            message,
            logged_in,
        })
    }

    pub(crate) async fn buvid(&self) -> Option<String> {
        if let Some(id) = self.buvid.read().ok().and_then(|g| g.clone()) {
            return Some(id);
        }
        let json: Value = self
            .router
            .get_json(
                RoutePolicy::Direct,
                "https://api.bilibili.com/x/frontend/finger/spi",
                &RequestOptions::default(),
            )
            .await
            .ok()?;
        let id = json.pointer("/data/b_3")?.as_str()?.to_string();
        if let Ok(mut g) = self.buvid.write() {
            *g = Some(id.clone());
        }
        Some(id)
    }

    async fn headers(&self) -> HashMap<String, String> {
        let mut cookies = Vec::new();
        if let Some(id) = self.buvid().await {
            cookies.push(format!("buvid3={id}"));
        }
        if let Ok(Some(cookie)) = self.auth.get("bilibili_cookie") {
            cookies.push(cookie);
        }
        let mut h = media_headers();
        if !cookies.is_empty() {
            h.insert("Cookie".to_string(), cookies.join("; "));
        }
        h
    }

    /// A GET of the API; the answer's own error `code` is an error here.
    pub(crate) async fn api(&self, url: &str) -> FluxResult<Value> {
        let opts = RequestOptions { headers: self.headers().await, ..Default::default() };
        let json: Value = self.router.get_json(RoutePolicy::Direct, url, &opts).await.map_err(|e| match e {
            FluxError::Network(why) if why.starts_with("HTTP 412") => {
                FluxError::AntiBotChallenge("哔哩哔哩觉得请求太多，暂时不给这一项，过几分钟再试".to_string())
            }
            e => e,
        })?;
        match json.get("code").and_then(Value::as_i64).unwrap_or(0) {
            0 => Ok(json),
            -101 => Err(FluxError::AuthRequired(if self.signed_in() { "哔哩哔哩的登录过期了，请重新登录" } else { "哔哩哔哩要登录后才给看这一项" }.to_string())),
            code => {
                let message = json.get("message").and_then(Value::as_str).unwrap_or("未知错误");
                Err(FluxError::Network(format!("哔哩哔哩：{message}（{code}）")))
            }
        }
    }

    /// The answer to a request for streams, with its data under `data` for videos and seasons alike.
    async fn play_data(&self, url: &str) -> FluxResult<Value> {
        let mut json = self.api(url).await?;
        if json.get("data").is_none() {
            json["data"] = json["result"].take();
        }
        Ok(json)
    }

    async fn first_cid(&self, bvid: &str) -> FluxResult<String> {
        let episodes = self.list_episodes(bvid).await?;
        let first = episodes.into_iter().next();
        first.map(|e| e.id).ok_or_else(|| FluxError::NotFound("视频不存在或已删除".to_string()))
    }

    async fn season(&self, id: &str) -> FluxResult<Value> {
        self.api(&format!("{API}pgc/view/web/season?season_id={}", encode(id))).await
    }

    /// The number the comments of a video are under; a season's are those of its first episode.
    async fn comments_of(&self, item_id: &str) -> FluxResult<u64> {
        if let Some(season) = item_id.strip_prefix(SEASON) {
            let aid = number(&self.season(season).await?, "/result/episodes/0/aid");
            return Some(aid).filter(|a| *a > 0).ok_or_else(|| FluxError::NotFound("还没有上线，没有评论".to_string()));
        }
        bvid_to_aid(item_id).ok_or_else(|| FluxError::InvalidArgument(format!("bad bvid: {item_id}")))
    }
}

/// The day of a time in seconds as `YYYYMMDD`, in China.
fn day_of(secs: u64) -> String {
    // The civil date of a day number, by Howard Hinnant's algorithm.
    let z = (secs + 8 * 3600) / 86_400 + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("{year:04}{month:02}{:02}", doy - (153 * mp + 2) / 5 + 1)
}

#[async_trait]
impl MediaProvider for BilibiliProvider {
    fn id(&self) -> PlatformId {
        PlatformId::Bilibili
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            supports_feed: true,
            supports_search: true,
            supports_episodes: true,
            supports_comments: true,
            supports_danmaku: true,
            supports_subtitles: true,
            supports_download: true,
            supports_login: true,
            route_policy: Some(RoutePolicy::Direct),
        }
    }

    /// `channel`: empty for what is popular, `recommend`, `rank`, `weekly`, `precious`, `zone`, or
    /// `pgc:` and a kind of film or series.
    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage> {
        let channel = req.channel.unwrap_or_default();
        if let Some(which) = channel.strip_prefix(MINE) {
            return self.fetch_mine(which, &req.filters, req.cursor).await;
        }
        let page = req.cursor.and_then(|c| c.parse::<u32>().ok()).unwrap_or(1);
        if let Some(kind) = channel.strip_prefix(LIBRARY) {
            let mut filters = req.filters;
            if !filters.contains_key("order") {
                // The site has no default of its own: its first order is.
                let order = self.list_filters(&channel).await?.into_iter().find(|g| g.key == "order");
                filters.extend(order.and_then(|g| Some(("order".to_string(), g.options.into_iter().next()?.id))));
            }
            let query = library::library_query(kind, &filters, page);
            return Ok(library::parse_seasons(&self.api(&format!("{API}pgc/season/index/result?{query}")).await?, page));
        }
        let url = match channel.as_str() {
            "recommend" => {
                let fresh = page.to_string();
                let json = self.signed("x/web-interface/wbi/index/top/feed/rcmd", &[("ps", "24"), ("fresh_type", "4"), ("fresh_idx", &fresh)]).await?;
                let mut feed = parse_bili_feed(&json, page);
                if !feed.items.is_empty() {
                    // Every request brings other videos.
                    (feed.has_more, feed.next_cursor) = (true, Some((page + 1).to_string()));
                }
                return Ok(feed);
            }
            "rank" => match chosen(&req.filters, "list", "0") {
                "pgc:1" => format!("{API}pgc/web/rank/list?season_type=1&day=3"),
                list if list.starts_with(LIBRARY) => {
                    format!("{API}pgc/season/rank/web/list?season_type={}&day=3", &list[LIBRARY.len()..])
                }
                rid => format!("{API}x/web-interface/ranking/v2?rid={}&type=all", encode(rid)),
            },
            // One issue for each page, latest first.
            "weekly" => {
                let issues = self.api(&format!("{API}x/web-interface/popular/series/list")).await?;
                let issues = list(&issues, "/data/list");
                let Some(issue) = issues.get(page as usize - 1) else {
                    return Ok(FeedPage { items: vec![], next_cursor: None, has_more: false });
                };
                let url = format!("{API}x/web-interface/popular/series/one?number={}", number(issue, "/number"));
                let items = parse_bili_feed(&self.api(&url).await?, page).items;
                let has_more = (page as usize) < issues.len();
                return Ok(FeedPage { items, next_cursor: has_more.then(|| (page + 1).to_string()), has_more });
            }
            "precious" => format!("{API}x/web-interface/popular/precious?page={page}&page_size=100"),
            "zone" => {
                let days: u64 = chosen(&req.filters, "days", "7").parse().unwrap_or(7);
                let today = crate::json::now_ms() / 1000;
                let url = format!(
                    "{API}x/web-interface/newlist_rank?main_ver=v3&search_type=video&view_type=hot_rank&copy_right=-1&order={}&cate_id={}&page={page}&pagesize=24&time_from={}&time_to={}",
                    encode(chosen(&req.filters, "order", "click")),
                    encode(chosen(&req.filters, "zone", "21")),
                    day_of(today - days * 86_400),
                    day_of(today),
                );
                return Ok(parse_bili_search(&self.api(&url).await?));
            }
            _ => format!("{API}x/web-interface/popular?ps=24&pn={page}"),
        };
        let json = self.api(&url).await?;
        if channel == "rank" && chosen(&req.filters, "list", "0").starts_with(LIBRARY) {
            return Ok(library::parse_seasons(&json, page));
        }
        Ok(parse_bili_feed(&json, page))
    }

    async fn list_filters(&self, scope: &str) -> FluxResult<Vec<FilterGroup>> {
        if scope.strip_prefix(MINE) == Some("folder") {
            return Ok(vec![self.folders().await?]);
        }
        let Some(kind) = scope.strip_prefix(LIBRARY) else { return Ok(library::fixed_filters(scope)) };
        if let Some(known) = self.conditions.read().ok().and_then(|c| c.get(kind).cloned()) {
            return Ok(known);
        }
        let json = self.api(&format!("{API}pgc/season/index/condition?season_type={}&type=1", encode(kind))).await?;
        let groups = library::parse_conditions(&json);
        if let Ok(mut known) = self.conditions.write() {
            known.insert(kind.to_string(), groups.clone());
        }
        Ok(groups)
    }

    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage> {
        let page = req.cursor.unwrap_or_else(|| "1".to_string());
        // The search of videos leaves out the films and series, which only the search of everything has.
        let all = format!("{API}x/web-interface/search/all/v2?keyword={}", encode(&req.query));
        let seasons = async {
            if page != "1" || !req.filters.is_empty() {
                return Vec::new();
            }
            self.api(&all).await.map(|found| library::parse_found_seasons(&found)).unwrap_or_default()
        };
        let url = format!(
            "{API}x/web-interface/search/type?search_type=video&keyword={}&page={page}&order={}&duration={}&tids={}",
            encode(&req.query),
            encode(chosen(&req.filters, "order", "totalrank")),
            encode(chosen(&req.filters, "duration", "0")),
            encode(chosen(&req.filters, "tids", "0")),
        );
        let (seasons, videos) = futures_util::future::join(seasons, self.api(&url)).await;
        let mut found = parse_bili_search(&videos?);
        found.items.splice(0..0, seasons);
        Ok(found)
    }

    async fn suggest(&self, query: &str) -> FluxResult<Vec<String>> {
        let query = query.trim();
        if query.is_empty() {
            let json = self.api("https://s.search.bilibili.com/main/hotword").await?;
            return Ok(list(&json, "/list").iter().map(|w| text(w, "/keyword")).collect());
        }
        let url = format!("https://s.search.bilibili.com/main/suggest?term={}&main_ver=v1", encode(query));
        let json = self.api(&url).await?;
        Ok(list(&json, "/result/tag").iter().map(|w| text(w, "/value")).collect())
    }

    async fn fetch_related(&self, item_id: &str, _cursor: Option<String>) -> FluxResult<FeedPage> {
        if let Some(season) = item_id.strip_prefix(SEASON) {
            let url = format!("{API}pgc/season/web/related/recommend?season_id={season}");
            return Ok(library::parse_seasons(&self.api(&url).await?, 1));
        }
        let mut json = self.api(&format!("{API}x/web-interface/archive/related?bvid={item_id}")).await?;
        let videos = json["data"].take();
        Ok(parse_bili_feed(&serde_json::json!({ "data": { "list": videos } }), 1))
    }

    async fn fetch_author(&self, author_id: &str, cursor: Option<String>) -> FluxResult<FeedPage> {
        let page = cursor.and_then(|c| c.parse::<u32>().ok()).unwrap_or(1);
        let url = format!("{API}x/series/recArchivesByKeywords?mid={}&keywords=&ps=30&pn={page}", encode(author_id));
        let json = self.api(&url).await?;
        let archives = list(&json, "/data/archives");
        let mut feed = parse_bili_feed(&serde_json::json!({ "data": { "list": archives } }), page);
        for item in &mut feed.items {
            item.author.clear();
            item.author_id = author_id.to_string();
        }
        feed.has_more = u64::from(page) * 30 < number(&json, "/data/page/total");
        feed.next_cursor = feed.has_more.then(|| (page + 1).to_string());
        Ok(feed)
    }

    async fn fetch_replies(&self, item_id: &str, comment_id: &str, cursor: &str) -> FluxResult<CommentPage> {
        let aid = self.comments_of(item_id).await?;
        let page = cursor.parse().unwrap_or(1);
        let url = format!("{API}x/v2/reply/reply?type=1&oid={aid}&root={}&pn={page}&ps=20", encode(comment_id));
        Ok(parse_bili_comments(&self.api(&url).await?, page))
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        if let Some(season) = item_id.strip_prefix(SEASON) {
            return library::parse_season_detail(&self.season(season).await?);
        }
        let url = format!("https://api.bilibili.com/x/web-interface/view?bvid={item_id}");
        let json: Value = self.api(&url).await?;
        let data = json
            .get("data")
            .ok_or_else(|| FluxError::NotFound("bilibili video not found".to_string()))?;
        let item = MediaItem {
            id: item_id.to_string(),
            platform: PlatformId::Bilibili,
            title: data.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            author: data.pointer("/owner/name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            author_id: data.pointer("/owner/mid").and_then(|v| v.as_i64()).map(|n| n.to_string()).unwrap_or_default(),
            cover_url: data.get("pic").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            duration_secs: data.get("duration").and_then(|v| v.as_u64()).unwrap_or(0),
            like_count: data.pointer("/stat/like").and_then(|v| v.as_u64()).unwrap_or(0),
            comment_count: data.pointer("/stat/reply").and_then(|v| v.as_u64()).unwrap_or(0),
            tags: vec![],
            episode_count: data.get("videos").and_then(|v| v.as_u64()).map(|n| n as u32),
        };
        let mut extra = HashMap::new();
        if let Some(cid) = data.get("cid").and_then(|v| v.as_i64()) {
            extra.insert("cid".to_string(), cid.to_string());
        }
        Ok(MediaDetail {
            item,
            description: data.get("desc").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            publish_time: data.get("pubdate").and_then(|v| v.as_i64()),
            chapters: vec![],
            extra,
        })
    }

    async fn list_episodes(&self, series_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        if let Some(season) = series_id.strip_prefix(SEASON) {
            return Ok(library::parse_season_episodes(&self.season(season).await?));
        }
        let url = format!("https://api.bilibili.com/x/player/pagelist?bvid={series_id}");
        let json: Value = self.api(&url).await?;
        let eps = json
            .get("data")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .enumerate()
                    .filter_map(|(i, p)| {
                        Some(EpisodeItem {
                            id: p.get("cid")?.as_i64()?.to_string(),
                            index: (i + 1) as u32,
                            title: p.get("part").and_then(|v| v.as_str()).unwrap_or("P1").to_string(),
                            duration_secs: p.get("duration").and_then(|v| v.as_u64()).unwrap_or(0),
                            is_free: true,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(eps)
    }

    async fn resolve_playback(&self, req: PlaybackRequest) -> FluxResult<PlayableSource> {
        let cid = match req.episode_id {
            Some(c) if !c.is_empty() => c,
            _ => self.first_cid(&req.item_id).await?,
        };
        let base = match cid.split_once('-') {
            Some((episode, cid)) => format!("{API}pgc/player/web/playurl?ep_id={episode}&cid={cid}"),
            None => format!("{API}x/player/playurl?bvid={}&cid={cid}", req.item_id),
        };
        // One file with picture and sound: what visitors get best, and what is downloaded.
        let whole = async { self.play_data(&format!("{base}&qn=80&fnval=1&platform=html5&high_quality=1")).await };
        if !self.signed_in() {
            return parse_bili_playurl(&whole.await?, None, req.quality.as_deref());
        }
        let apart_url = format!("{base}&qn=127&fnval=4048&fourk=1");
        let (whole, apart, subtitles) = tokio::join!(whole, self.play_data(&apart_url), self.subtitles(&req.item_id, &cid));
        let found = match (whole, apart) {
            (Ok(whole), apart) => parse_bili_playurl(&whole, apart.ok().as_ref(), req.quality.as_deref()),
            (Err(_), Ok(apart)) => parse_bili_playurl(&Value::Null, Some(&apart), req.quality.as_deref()),
            (Err(e), Err(_)) => Err(e),
        };
        Ok(PlayableSource { subtitles, ..found? })
    }

    async fn fetch_comments(&self, item_id: &str, cursor: Option<String>) -> FluxResult<CommentPage> {
        let aid = self.comments_of(item_id).await?;
        let page = cursor.and_then(|c| c.parse().ok()).unwrap_or(1);
        let url = format!(
            "https://api.bilibili.com/x/v2/reply?type=1&oid={aid}&sort=1&pn={page}&ps=20"
        );
        Ok(parse_bili_comments(&self.api(&url).await?, page))
    }

    async fn fetch_danmaku(&self, item_id: &str) -> FluxResult<Vec<DanmakuItem>> {
        let cid = if item_id.starts_with("BV") || item_id.starts_with(SEASON) {
            self.first_cid(item_id).await?
        } else {
            item_id.to_string()
        };
        let cid = cid.rsplit('-').next().unwrap_or_default();
        let url = format!("https://comment.bilibili.com/{cid}.xml");
        let xml = self.router.get_raw_deflate_text(&url).await?;
        Ok(parse_bili_danmaku_xml(&xml))
    }
}

fn media_headers() -> HashMap<String, String> {
    HashMap::from([("Referer".to_string(), "https://www.bilibili.com/".to_string())])
}

/// The cookies a signed-in request needs, from the joined `Set-Cookie` headers.
fn login_cookie(set_cookie: &str) -> String {
    set_cookie
        .split(';')
        .map(str::trim)
        .filter(|part| {
            ["SESSDATA=", "bili_jct=", "DedeUserID=", "sid="].iter().any(|name| part.starts_with(name))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn https_url(raw: &str) -> String {
    match raw.strip_prefix("http:").or_else(|| raw.starts_with("//").then_some(raw)) {
        Some(rest) => format!("https:{rest}"),
        None => raw.to_string(),
    }
}

/// `"1:02:03"` in seconds.
fn clock_secs(text: &str) -> u64 {
    text.split(':').fold(0, |sum, part| sum * 60 + part.trim().parse::<u64>().unwrap_or(0))
}

fn quality_label(quality: Option<u64>) -> String {
    match quality {
        Some(80) => "1080P",
        Some(64) => "720P",
        Some(32) => "480P",
        Some(16) => "360P",
        _ => "",
    }
    .to_string()
}

/// The numeric id behind a `BV…` id.
pub fn bvid_to_aid(bvid: &str) -> Option<u64> {
    const ALPHABET: &[u8] = b"FcwAPNKTMug3GV5Lj7EJnHpWsx4tb8haYeviqBz6rkCy12mUSDQX9RdoZf";
    let mut chars = bvid.as_bytes().to_vec();
    if chars.len() != 12 {
        return None;
    }
    chars.swap(3, 9);
    chars.swap(4, 7);
    let mut n = 0u64;
    for c in &chars[3..] {
        n = n * 58 + ALPHABET.iter().position(|a| a == c)? as u64;
    }
    Some((n & ((1 << 51) - 1)) ^ 23_442_827_791_579)
}

pub fn parse_bili_comments(json: &Value, page: u64) -> CommentPage {
    let text = |v: &Value, path: &str| v.pointer(path).and_then(Value::as_str).unwrap_or("").to_string();
    let count = |v: &Value, path: &str| v.pointer(path).and_then(Value::as_u64).unwrap_or(0);
    let items: Vec<CommentItem> = json
        .pointer("/data/replies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|r| CommentItem {
            id: count(r, "/rpid").to_string(),
            author: text(r, "/member/uname"),
            text: text(r, "/content/message"),
            like_count: count(r, "/like"),
            created_at: count(r, "/ctime") as i64,
            reply_count: count(r, "/rcount") as u32,
            replies: vec![],
            reply_cursor: (count(r, "/rcount") > 0).then(|| "1".to_string()),
        })
        .collect();
    let has_more = !items.is_empty() && page * 20 < count(json, "/data/page/count");
    CommentPage { items, next_cursor: has_more.then(|| (page + 1).to_string()), has_more }
}

pub fn parse_bili_feed(json: &Value, page: u32) -> FeedPage {
    let items = json
        .pointer("/data/list")
        .or_else(|| json.pointer("/data/item"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    let cover_url = https_url(v.get("pic").and_then(|s| s.as_str()).unwrap_or(""));
                    Some(MediaItem {
                        id: v.get("bvid")?.as_str()?.to_string(),
                        platform: PlatformId::Bilibili,
                        title: v.get("title")?.as_str()?.to_string(),
                        author: v.pointer("/owner/name").and_then(|s| s.as_str()).unwrap_or("UP主").to_string(),
                        author_id: v.pointer("/owner/mid").and_then(|n| n.as_i64()).map(|n| n.to_string()).unwrap_or_default(),
                        cover_url,
                        duration_secs: v.get("duration").and_then(|n| n.as_u64()).unwrap_or(0),
                        like_count: v.pointer("/stat/like").and_then(|n| n.as_u64()).unwrap_or(0),
                        comment_count: v.pointer("/stat/reply").and_then(|n| n.as_u64()).unwrap_or(0),
                        tags: vec![],
                        episode_count: v.get("videos").and_then(|n| n.as_u64()).map(|n| n as u32),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let has_more = json.pointer("/data/no_more").and_then(Value::as_bool) == Some(false);
    FeedPage {
        items,
        next_cursor: has_more.then(|| (page + 1).to_string()),
        has_more,
    }
}

/// Results of a search or a partition.
fn parse_bili_search(json: &Value) -> FeedPage {
    let video = |v: &Value| {
        let (id, clock) = (text(v, "/bvid"), text(v, "/duration"));
        (!id.is_empty()).then(|| MediaItem {
            id,
            platform: PlatformId::Bilibili,
            title: plain(&text(v, "/title")),
            author: text(v, "/author"),
            author_id: text(v, "/mid"),
            cover_url: https_url(&text(v, "/pic")),
            duration_secs: clock_secs(&clock),
            like_count: number(v, "/like"),
            comment_count: number(v, "/review"),
            tags: vec![],
            episode_count: None,
        })
    };
    let items = list(json, "/data/result").iter().filter_map(video).collect();
    let page = number(json, "/data/page").max(1);
    let has_more = page < number(json, "/data/numPages");
    FeedPage { items, next_cursor: has_more.then(|| (page + 1).to_string()), has_more }
}

/// Puts together what a video plays from: `whole`, the answer with one file for picture and sound,
/// and `apart`, that with a file for each and every quality the account may see.
pub fn parse_bili_playurl(whole: &Value, apart: Option<&Value>, wanted: Option<&str>) -> FluxResult<PlayableSource> {
    let first = whole.pointer("/data/durl/0").unwrap_or(&Value::Null);
    let urls: Vec<String> = std::iter::once(text(first, "/url"))
        .chain(list(first, "/backup_url").iter().filter_map(|u| u.as_str().map(str::to_string)))
        .filter(|u| !u.is_empty())
        .collect();
    let whole_quality = if urls.is_empty() { 0 } else { number(whole, "/data/quality") };

    let files = apart.map_or(&[][..], |a| list(a, "/data/dash/video"));
    let sound = apart.map_or(&[][..], |a| list(a, "/data/dash/audio")).iter().max_by_key(|a| number(a, "/bandwidth")).and_then(dash_track);
    // Every Mac decodes H.264; the highest qualities come in HEVC only.
    let decoded = |v: &&Value| ["avc1", "hvc1", "hev1"].iter().any(|c| text(v, "/codecs").starts_with(c));
    let mut pictures: Vec<(u64, DashTrack)> =
        files.iter().filter(decoded).filter_map(|v| Some((number(v, "/id"), dash_track(v)?))).collect();
    pictures.sort_by_key(|(id, t)| (std::cmp::Reverse(*id), !t.codecs.starts_with("avc1")));
    pictures.dedup_by_key(|(id, _)| *id);
    if sound.is_none() {
        pictures.clear();
    }

    let open = |id: u64| id == whole_quality || pictures.iter().any(|(p, _)| *p == id);
    let formats = list(apart.unwrap_or(whole), "/data/support_formats").iter();
    let qualities: Vec<QualityOption> = formats
        .map(|f| (number(f, "/quality"), first_text(f, &["/new_description", "/display_desc"])))
        // Below what a visitor gets anyway there is nothing to unlock.
        .filter(|(id, _)| open(*id) || *id > whole_quality)
        .map(|(id, label)| QualityOption { id: id.to_string(), label, locked: !open(id) })
        .collect();
    let label = |id: u64| {
        let known = qualities.iter().find(|q| q.id == id.to_string()).map(|q| q.label.clone());
        known.unwrap_or_else(|| quality_label(Some(id)))
    };

    let wanted = wanted.and_then(|w| w.parse::<u64>().ok()).filter(|w| open(*w));
    let picture = match wanted {
        Some(id) => pictures.iter().find(|(p, _)| *p == id),
        None => pictures.first().filter(|(best, _)| *best > whole_quality),
    };
    let (tracks, quality) = match (picture, sound) {
        (Some((id, picture)), Some(sound)) => (vec![picture.clone(), sound], *id),
        _ => (vec![], whole_quality),
    };
    if urls.is_empty() && tracks.is_empty() {
        return Err(FluxError::NotFound("哔哩哔哩没有给出这个视频的播放地址，可能要登录或开通会员".to_string()));
    }
    Ok(PlayableSource {
        urls,
        audio_urls: vec![],
        headers: media_headers(),
        route_policy: RoutePolicy::Direct,
        mime_type: "video/mp4".to_string(),
        quality_label: label(quality),
        drm: None,
        subtitles: vec![],
        tracks,
        qualities,
    })
}

/// What the player of the site lists; one made by a machine is named `ai-zh`.
fn parse_subtitles(json: &Value) -> Vec<SubtitleTrack> {
    let track = |s: &Value| {
        let url = https_url(&text(s, "/subtitle_url"));
        url.starts_with("https://").then(|| SubtitleTrack {
            lang: text(s, "/lan").trim_start_matches("ai-").to_string(),
            label: text(s, "/lan_doc"),
            format: "json".to_string(),
            url: Some(url),
            content: None,
        })
    };
    list(json, "/data/subtitle/subtitles").iter().filter_map(track).collect()
}

/// A file with only the picture or the sound.
fn dash_track(v: &Value) -> Option<DashTrack> {
    let range = |path: &str| {
        let (from, to) = v.pointer(path)?.as_str()?.split_once('-')?;
        Some((from.parse().ok()?, to.parse().ok()?))
    };
    let mut urls = vec![first_text(v, &["/baseUrl", "/base_url"])];
    urls.extend(list(v, "/backupUrl").iter().filter_map(|u| u.as_str().map(str::to_string)));
    urls.retain(|u| !u.is_empty());
    let codecs = text(v, "/codecs");
    (!urls.is_empty()).then_some(DashTrack {
        urls,
        is_audio: codecs.starts_with("mp4a"),
        codecs,
        bandwidth: number(v, "/bandwidth"),
        width: number(v, "/width") as u32,
        height: number(v, "/height") as u32,
        fps: text(v, "/frameRate").parse::<f64>().unwrap_or(0.0).round() as u32,
        init: range("/SegmentBase/Initialization")?,
        index: range("/SegmentBase/indexRange")?,
    })
}

/// Parses Bilibili XML danmaku `<d p="time_sec,mode,size,color,...">text</d>`.
pub fn parse_bili_danmaku_xml(xml: &str) -> Vec<DanmakuItem> {
    let mut items = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<d p=\"") {
        rest = &rest[start + 6..];
        let Some(attr_end) = rest.find("\">") else {
            break;
        };
        let attrs = &rest[..attr_end];
        rest = &rest[attr_end + 2..];
        let Some(text_end) = rest.find("</d>") else {
            break;
        };
        let text = rest[..text_end].trim().to_string();
        rest = &rest[text_end + 4..];

        let cols: Vec<&str> = attrs.split(',').collect();
        if cols.len() >= 4 {
            let time_ms = (cols[0].parse::<f64>().unwrap_or(0.0) * 1000.0) as u64;
            let mode = cols[1].parse::<u8>().unwrap_or(1);
            let color_rgb = cols[3].parse::<u32>().unwrap_or(0xFFFFFF);
            if !text.is_empty() {
                items.push(DanmakuItem {
                    time_ms,
                    text,
                    color_rgb,
                    mode,
                    sender: None,
                });
            }
        }
    }
    items
}

pub fn extract_wbi_key_from_nav(json: &Value) -> FluxResult<String> {
    let img_url = json
        .pointer("/data/wbi_img/img_url")
        .and_then(|v| v.as_str())
        .ok_or_else(|| FluxError::ParseError("missing wbi img_url".to_string()))?;
    let sub_url = json
        .pointer("/data/wbi_img/sub_url")
        .and_then(|v| v.as_str())
        .ok_or_else(|| FluxError::ParseError("missing wbi sub_url".to_string()))?;
    fn stem(u: &str) -> &str {
        u.rsplit('/')
            .next()
            .unwrap_or("")
            .split('.')
            .next()
            .unwrap_or("")
    }
    let raw = format!("{}{}", stem(img_url), stem(sub_url));
    Ok(get_mixin_key(&raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wbi_signing_nav_extract_and_xml_danmaku_work() {
        let nav = serde_json::json!({
            "data": {
                "wbi_img": {
                    "img_url": "https://i0.hdslb.com/bfs/wbi/7cd084941338484aae1ad9425b84077c.png",
                    "sub_url": "https://i0.hdslb.com/bfs/wbi/4932caff0ff746eab6f01bf08b70ac45.png"
                }
            }
        });
        let mixin = extract_wbi_key_from_nav(&nav).expect("nav wbi");
        assert_eq!(mixin.len(), 32);
        let mut params = BTreeMap::new();
        params.insert("bvid".to_string(), "BV1xx411c7mD".to_string());
        let signed = sign_wbi_params(&params, &mixin, 1_700_000_000);
        assert!(signed.contains("w_rid="));
        // The example that the signature is described with.
        let params = BTreeMap::from([("foo", "114"), ("bar", "514"), ("zab", "1919810")].map(|(k, v)| (k.to_string(), v.to_string())));
        assert!(sign_wbi_params(&params, &mixin, 1_702_204_169).ends_with("&w_rid=8f6f2b5b3d485fe1886cec6a0be8c5d4"));
        let params = BTreeMap::from([("q".to_string(), "a b*~".to_string())]);
        assert!(sign_wbi_params(&params, &mixin, 1).starts_with("q=a%20b~&wts=1&"));

        let player = serde_json::json!({ "data": { "subtitle": { "subtitles": [
            { "lan": "ai-zh", "lan_doc": "中文（自动生成）", "subtitle_url": "//aisubtitle.hdslb.com/a.json?k=1" },
            { "lan": "en-US", "lan_doc": "英语", "subtitle_url": "" }
        ] } } });
        let tracks = parse_subtitles(&player);
        assert_eq!((tracks.len(), tracks[0].lang.as_str(), tracks[0].url.as_deref()), (1, "zh", Some("https://aisubtitle.hdslb.com/a.json?k=1")));
        assert!(signed.contains("wts=1700000000"));

        let xml = r#"<i><d p="12.500,1,25,16777215,0,0,0,0">前方高能</d><d p="30.0,5,25,16711680,0,0,0,0">名场面</d></i>"#;
        let dm = parse_bili_danmaku_xml(xml);
        assert_eq!(dm.len(), 2);
        assert_eq!(dm[0].time_ms, 12500);
        assert_eq!(dm[0].text, "前方高能");
    }

    #[test]
    fn ids_cookies_and_comments_parse() {
        assert_eq!(bvid_to_aid("BV1GJ411x7h7"), Some(80_433_022));
        assert_eq!(bvid_to_aid("BVx"), None);
        assert_eq!((day_of(0), day_of(1_798_646_400)), ("19700101".to_string(), "20261231".to_string()));
        assert_eq!(clock_secs("1:02:03"), 3723);
        assert_eq!(https_url("//i0.hdslb.com/a.jpg"), "https://i0.hdslb.com/a.jpg");
        assert_eq!(
            login_cookie("SESSDATA=a%2Cb; Path=/; HttpOnly; bili_jct=c; Path=/"),
            "SESSDATA=a%2Cb; bili_jct=c"
        );
        let json = serde_json::json!({ "data": {
            "page": { "count": 21 },
            "replies": [{ "rpid": 7, "like": 3, "rcount": 2, "ctime": 1,
                "member": { "uname": "甲" }, "content": { "message": "好" } }]
        }});
        let page = parse_bili_comments(&json, 1);
        assert_eq!((page.items[0].author.as_str(), page.next_cursor.as_deref()), ("甲", Some("2")));
        assert!(!parse_bili_comments(&json, 2).has_more);
    }

    #[test]
    fn plays_the_best_quality_the_account_may_see() {
        let format = |q: u64, name: &str| serde_json::json!({ "quality": q, "new_description": name });
        let formats = [format(120, "4K"), format(80, "1080P 高清"), format(64, "720P"), format(32, "480P")];
        let whole = serde_json::json!({ "data": { "quality": 64, "durl": [{ "url": "w", "backup_url": ["w2"] }], "support_formats": formats } });
        let file = |id: u64, codecs: &str| serde_json::json!({ "id": id, "codecs": codecs, "baseUrl": format!("{id}-{codecs}"), "backupUrl": ["b"],
            "bandwidth": id, "width": 9, "height": 5, "frameRate": "29.97", "SegmentBase": { "Initialization": "0-9", "indexRange": "10-19" } });

        let visitor = parse_bili_playurl(&whole, None, Some("80")).unwrap();
        assert_eq!((visitor.quality_label.as_str(), visitor.urls.len(), visitor.tracks.len()), ("720P", 2, 0));
        assert_eq!(visitor.qualities.iter().map(|q| (q.id.as_str(), q.locked)).collect::<Vec<_>>(), [("120", true), ("80", true), ("64", false)]);

        let apart = serde_json::json!({ "data": { "support_formats": formats, "dash": {
            "video": [file(80, "hvc1.1"), file(80, "avc1.6"), file(80, "av01.0"), file(32, "avc1.6")], "audio": [file(1, "mp4a.40.2"), file(2, "mp4a.40.2")]
        } } });
        let best = parse_bili_playurl(&whole, Some(&apart), None).unwrap();
        assert_eq!((best.quality_label.as_str(), best.tracks[0].urls[0].as_str(), best.tracks[0].fps), ("1080P 高清", "80-avc1.6", 30));
        assert_eq!((best.tracks[1].is_audio, best.tracks[1].bandwidth, best.tracks[1].index), (true, 2, (10, 19)));
        assert_eq!(best.qualities.iter().filter(|q| !q.locked).count(), 3);
        // The file with both is the only one in this quality.
        assert!(parse_bili_playurl(&whole, Some(&apart), Some("64")).unwrap().tracks.is_empty());
        assert_eq!(parse_bili_playurl(&whole, Some(&apart), Some("32")).unwrap().quality_label, "480P");
        assert!(parse_bili_playurl(&Value::Null, None, None).is_err());
    }
}
