//! TikTok as its website shows it to a visitor. The lists come from its API; a video plays in its
//! own page, the only place its files are served to.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions, DEFAULT_UA};
use serde_json::Value;
use tokio::sync::Mutex;

use crate::json::{encode, first_text, list, now_ms, number, random, text};

const SITE: &str = "https://www.tiktok.com/";
/// The site's "All" category.
const EXPLORE_ALL: &str = "120";
/// How long the cookies and what the lists said are used.
const FRESH: Duration = Duration::from_secs(3 * 3600);
const MAX_KNOWN: usize = 600;

pub struct TikTokProvider {
    router: Arc<NetworkRouter>,
    device: String,
    /// The visitor's cookies.
    cookies: Mutex<Option<(Instant, String)>>,
    /// What the lists said about each video.
    known: RwLock<HashMap<String, (Instant, Arc<Value>)>>,
}

impl TikTokProvider {
    pub fn new(router: Arc<NetworkRouter>) -> Self {
        Self {
            router,
            device: format!("7{:018}", random() % 1_000_000_000_000_000_000),
            cookies: Mutex::default(),
            known: RwLock::default(),
        }
    }

    async fn cookies(&self) -> FluxResult<String> {
        let mut known = self.cookies.lock().await;
        if let Some((_, cookies)) = known.as_ref().filter(|(at, _)| at.elapsed() < FRESH) {
            return Ok(cookies.clone());
        }
        let options = RequestOptions { headers: headers(""), timeout: Duration::from_secs(20), ..Default::default() };
        let page = self.router.get_response(RoutePolicy::Proxy, &format!("{SITE}explore"), &options).await?;
        let cookies = visitor_cookies(page.headers.get("set-cookie").map_or("", String::as_str));
        if !cookies.contains("tt_chain_token") {
            return Err(FluxError::AntiBotChallenge(
                "TikTok 没有放行这个网络，请在设置里换一个海外代理".to_string(),
            ));
        }
        *known = Some((Instant::now(), cookies.clone()));
        Ok(cookies)
    }

    /// Asks the API as the page does; `more` are the parameters of this request.
    async fn api(&self, path: &str, more: &str) -> FluxResult<Value> {
        let cookies = self.cookies().await?;
        let url = format!(
            "{SITE}api/{path}?aid=1988&app_language=zh-Hans&app_name=tiktok_web&browser_language=zh-CN\
             &browser_name=Mozilla&browser_online=true&browser_platform=MacIntel&browser_version={}\
             &channel=tiktok_web&cookie_enabled=true&device_id={}&device_platform=web_pc&focus_state=true\
             &history_len=2&is_fullscreen=false&is_page_visible=true&language=zh-Hans&os=mac&priority_region=\
             &referer=&region=US&screen_height=1080&screen_width=1920&tz_name=America%2FNew_York&{more}",
            encode(DEFAULT_UA.trim_start_matches("Mozilla/")),
            self.device,
        );
        let options = RequestOptions { headers: headers(&cookies), ..Default::default() };
        let answer = self.router.get_response(RoutePolicy::Proxy, &url, &options).await?;
        if answer.body.is_empty() {
            *self.cookies.lock().await = None;
            return Err(FluxError::AntiBotChallenge("TikTok 没有返回内容，请稍后重试".to_string()));
        }
        serde_json::from_slice(&answer.body).map_err(|e| FluxError::ParseError(format!("TikTok：{e}")))
    }

    /// The videos of a list, which are remembered.
    fn videos(&self, json: &Value) -> Vec<MediaItem> {
        let videos = list(json, "/itemList");
        videos.iter().for_each(|v| drop(self.remember(v)));
        videos.iter().filter_map(parse_video).collect()
    }

    fn remember(&self, video: &Value) -> Arc<Value> {
        let video = Arc::new(video.clone());
        if let Ok(mut known) = self.known.write() {
            if known.len() >= MAX_KNOWN {
                let mut ages: Vec<Instant> = known.values().map(|(at, _)| *at).collect();
                ages.sort_unstable();
                let middle = ages[ages.len() / 2];
                known.retain(|_, (at, _)| *at > middle);
            }
            known.insert(text(&video, "/id"), (Instant::now(), video.clone()));
        }
        video
    }

    /// The video as a list told it: its own page is only for browsers.
    fn video(&self, id: &str) -> FluxResult<Arc<Value>> {
        let known = self.known.read().ok().and_then(|k| k.get(id).cloned());
        if let Some((_, video)) = known.filter(|(at, _)| at.elapsed() < FRESH) {
            return Ok(video);
        }
        Err(FluxError::NotFound("这个视频已经不在列表里".to_string()))
    }
}

#[async_trait]
impl MediaProvider for TikTokProvider {
    fn id(&self) -> PlatformId {
        PlatformId::TikTok
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            supports_feed: true,
            supports_search: false,
            supports_episodes: false,
            supports_comments: false,
            supports_danmaku: false,
            supports_subtitles: false,
            supports_download: false,
            supports_login: false,
            route_policy: Some(RoutePolicy::Proxy),
        }
    }

    /// `channel` is a category of the explore page.
    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage> {
        let category = req.channel.unwrap_or_else(|| EXPLORE_ALL.to_string());
        let more = format!("categoryType={}&count={}", encode(&category), req.count.clamp(12, 30));
        let json = self.api("explore/item_list/", &more).await?;
        let items = self.videos(&json);
        // Every request brings other videos, so any cursor asks for more.
        let has_more = !items.is_empty() && json.pointer("/hasMore").and_then(Value::as_bool).unwrap_or(true);
        Ok(FeedPage { items, next_cursor: has_more.then(|| "more".to_string()), has_more })
    }

    async fn search(&self, _req: SearchRequest) -> FluxResult<FeedPage> {
        Err(FluxError::AuthRequired("TikTok 的搜索只对登录用户开放".to_string()))
    }

    async fn suggest(&self, query: &str) -> FluxResult<Vec<String>> {
        if query.trim().is_empty() {
            return Ok(vec![]);
        }
        let json = self.api("search/general/sug/", &format!("keyword={}", encode(query.trim()))).await?;
        Ok(list(&json, "/sug_list").iter().map(|w| text(w, "/content")).filter(|w| !w.is_empty()).collect())
    }

    /// `author_id` is the author's `secUid`; the cursor is a time.
    async fn fetch_author(&self, author_id: &str, cursor: Option<String>) -> FluxResult<FeedPage> {
        let from = cursor.unwrap_or_else(|| (now_ms()).to_string());
        let more = format!("secUid={}&count=15&cursor={}&type=1", encode(author_id), encode(&from));
        let json = self.api("creator/item_list/", &more).await?;
        let items = self.videos(&json);
        let oldest = list(&json, "/itemList").iter().map(|v| number(v, "/createTime")).filter(|t| *t > 0).min();
        let more = json.pointer("/hasMorePrevious").and_then(Value::as_bool).unwrap_or(false);
        let next_cursor = oldest.filter(|_| more).map(|t| (t * 1000).to_string());
        Ok(FeedPage { items, has_more: next_cursor.is_some(), next_cursor })
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        let video = self.video(item_id)?;
        let item = parse_video(&video).ok_or_else(|| FluxError::ParseError("TikTok 视频信息不完整".to_string()))?;
        Ok(MediaDetail {
            description: text(&video, "/desc"),
            item,
            publish_time: Some(number(&video, "/createTime") as i64).filter(|t| *t > 0),
            chapters: vec![],
            extra: HashMap::new(),
        })
    }

    async fn list_episodes(&self, _series_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        Ok(vec![])
    }

    async fn resolve_playback(&self, req: PlaybackRequest) -> FluxResult<PlayableSource> {
        // The CDN serves its files only to the page itself.
        if req.item_id.is_empty() || !req.item_id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(FluxError::InvalidArgument(format!("不是 TikTok 视频的编号：{}", req.item_id)));
        }
        Ok(PlayableSource::page(format!("{SITE}@_/video/{}", req.item_id), RoutePolicy::Proxy))
    }

    async fn fetch_comments(&self, _item_id: &str, _cursor: Option<String>) -> FluxResult<CommentPage> {
        Err(FluxError::NotFound("这里读不到 TikTok 的评论，可以在“更多”里打开原网页看".to_string()))
    }

    async fn fetch_danmaku(&self, _item_id: &str) -> FluxResult<Vec<DanmakuItem>> {
        Ok(vec![])
    }
}

fn headers(cookies: &str) -> HashMap<String, String> {
    let mut headers = HashMap::from([("Referer".to_string(), SITE.to_string())]);
    if !cookies.is_empty() {
        headers.insert("Cookie".to_string(), cookies.to_string());
    }
    headers
}

/// The cookies among the `set-cookie` headers of the page, as a `Cookie` header.
fn visitor_cookies(set: &str) -> String {
    let wanted = ["ttwid", "tt_chain_token", "tt_csrf_token", "msToken"];
    let mut found: Vec<&str> = Vec::new();
    for part in set.split(';').map(str::trim) {
        let name = part.split('=').next().unwrap_or("");
        if wanted.contains(&name) && !found.iter().any(|f| f.starts_with(&format!("{name}="))) {
            found.push(part);
        }
    }
    found.join("; ")
}

fn parse_video(v: &Value) -> Option<MediaItem> {
    let id = text(v, "/id");
    // Photo posts have no video.
    if id.is_empty() || v.get("imagePost").is_some() {
        return None;
    }
    let author = first_text(v, &["/author/nickname", "/author/uniqueId"]);
    let title = text(v, "/desc");
    Some(MediaItem {
        id,
        platform: PlatformId::TikTok,
        title: if title.is_empty() { format!("{author} 的视频") } else { title },
        author,
        author_id: text(v, "/author/secUid"),
        cover_url: first_text(v, &["/video/cover", "/video/originCover"]),
        duration_secs: number(v, "/video/duration"),
        like_count: number(v, "/statsV2/diggCount").max(number(v, "/stats/diggCount")),
        comment_count: number(v, "/statsV2/commentCount").max(number(v, "/stats/commentCount")),
        tags: vec![],
        episode_count: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_cookies_media_needs() {
        let set = "ttwid=1%7Ca; Path=/; Domain=.tiktok.com; tt_csrf_token=b; Path=/; tt_chain_token=c==; Max-Age=1; other=d";
        assert_eq!(visitor_cookies(set), "ttwid=1%7Ca; tt_csrf_token=b; tt_chain_token=c==");
    }

    #[test]
    fn leaves_photo_posts_out() {
        let video = serde_json::json!({ "id": "1", "desc": "a", "statsV2": { "diggCount": "12" } });
        assert_eq!(parse_video(&video).expect("video").like_count, 12);
        assert!(parse_video(&serde_json::json!({ "id": "1", "imagePost": {} })).is_none());
    }
}
