mod abogus;
pub mod live;
pub mod signer;

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use flux_auth::{DeviceProfile, LocalAuthStore, SecretStore};
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions, DEFAULT_UA};
use serde_json::Value;

use crate::accounts::{Profile, douyin_profile};
use crate::json::{encode, list, text};

use self::signer::{generate_ms_token, strip_watermark_url, ttwid_register_payload};

/// What every request says of itself.
const WEB: &str = "device_platform=webapp&aid=6383&channel=channel_pc_web";

pub struct DouyinProvider {
    router: Arc<NetworkRouter>,
    auth: Arc<LocalAuthStore>,
    play_url_cache: RwLock<HashMap<String, Vec<String>>>,
}

impl DouyinProvider {
    pub fn new(router: Arc<NetworkRouter>, auth: Arc<LocalAuthStore>) -> Self {
        Self {
            router,
            auth,
            play_url_cache: RwLock::new(HashMap::new()),
        }
    }

    fn cache_feed_play_urls(&self, json: &Value) {
        let Some(list) = json.get("aweme_list").and_then(|v| v.as_array()) else {
            return;
        };
        let Ok(mut cache) = self.play_url_cache.write() else {
            return;
        };
        for item in list {
            if let Some(id) = item.get("aweme_id").and_then(|v| v.as_str()) {
                let urls: Vec<String> = item
                    .pointer("/video/play_addr/url_list")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|u| u.as_str().map(strip_watermark_url))
                            .collect()
                    })
                    .unwrap_or_default();
                if !urls.is_empty() {
                    cache.insert(id.to_string(), urls);
                }
            }
        }
    }

    async fn ensure_guest_session(&self) -> FluxResult<DeviceProfile> {
        if let Some(existing) = self.auth.get_device(PlatformId::Douyin) {
            return Ok(existing);
        }
        let now = now_millis();
        let ms_token = generate_ms_token(now);
        let ttwid = register_ttwid(&self.router).await;
        let profile = DeviceProfile {
            platform: PlatformId::Douyin,
            device_id: format!("{}", 7300_0000_0000_0000_000u64 + (now % 999_999_999)),
            install_id: format!("{}", 7310_0000_0000_0000_000u64 + (now % 999_999_999)),
            ttwid,
            ms_token: Some(ms_token),
            extra: HashMap::new(),
        };
        let _ = self.auth.save_device(profile.clone());
        Ok(profile)
    }

    /// Whose account is saved; `None` once it has expired.
    pub async fn profile(&self) -> FluxResult<Option<Profile>> {
        let json = self.signed_get_json("/aweme/v1/web/user/profile/self/", WEB).await?;
        match json.get("status_code").and_then(Value::as_i64) {
            Some(0 | 8) => Ok(douyin_profile(&json)),
            _ => Err(FluxError::Network(format!("抖音：{}", text(&json, "/status_msg")))),
        }
    }

    /// The newest videos of whom the user follows.
    async fn fetch_followed(&self, cursor: Option<String>) -> FluxResult<FeedPage> {
        if !matches!(self.auth.get("douyin_cookie"), Ok(Some(_))) {
            return Err(FluxError::AuthRequired("登录抖音后才能看关注的人".to_string()));
        }
        let from = cursor.unwrap_or_else(|| "0".to_string());
        let q = format!("{WEB}&cursor={}&level=1&count=20&pull_type=0", encode(&from));
        let mut json = self.signed_get_json("/aweme/v1/web/follow/feed/", &q).await?;
        if json.get("status_code").and_then(Value::as_i64) == Some(8) {
            return Err(FluxError::AuthRequired("抖音的登录已过期".to_string()));
        }
        // Each video is wrapped in what the feed says of it.
        let videos: Vec<Value> = list(&json, "/data").iter().filter_map(|d| d.get("aweme").cloned()).collect();
        if !videos.is_empty() {
            json["aweme_list"] = Value::Array(videos);
        }
        self.cache_feed_play_urls(&json);
        let mut found = parse_aweme_feed(&json);
        found.next_cursor = Some(text(&json, "/cursor")).filter(|c| found.has_more && !c.is_empty() && *c != from);
        found.has_more = found.next_cursor.is_some();
        Ok(found)
    }

    async fn signed_get_json(&self, path: &str, base_query: &str) -> FluxResult<Value> {
        let profile = self.ensure_guest_session().await?;
        let ms_token = profile.ms_token.unwrap_or_else(|| generate_ms_token(now_millis()));
        let query = format!("{base_query}&msToken={ms_token}");
        let url = format!(
            "https://www.douyin.com{path}?{query}&a_bogus={}",
            encode(&abogus::sign(&query, DEFAULT_UA))
        );

        let mut headers = HashMap::new();
        headers.insert("Referer".to_string(), "https://www.douyin.com/".to_string());
        if let Ok(Some(cookie)) = self.auth.get("douyin_cookie") {
            headers.insert("Cookie".to_string(), cookie);
        } else if let Some(ttwid) = profile.ttwid {
            headers.insert("Cookie".to_string(), format!("ttwid={ttwid}"));
        }

        let opts = RequestOptions { headers, ..Default::default() };
        let answer = self.router.get_text(RoutePolicy::Direct, &url, &opts).await?;
        if answer.trim().is_empty() {
            return Err(FluxError::AntiBotChallenge("抖音没有返回数据，请稍后重试，或在设置里登录抖音".to_string()));
        }
        let json: Value = serde_json::from_str(&answer)
            .map_err(|e| FluxError::ParseError(format!("douyin json error: {e}")))?;
        match json.get("status_code").and_then(Value::as_i64) {
            Some(2483) => Err(FluxError::AuthRequired("抖音只对登录用户开放这项功能".to_string())),
            _ => Ok(json),
        }
    }
}

/// A new visitor's `ttwid` cookie.
async fn register_ttwid(router: &NetworkRouter) -> Option<String> {
    let answer = router
        .post_json(
            RoutePolicy::Direct,
            "https://ttwid.bytedance.com/ttwid/union/register/",
            &ttwid_register_payload(),
            &RequestOptions::default(),
        )
        .await
        .ok()?;
    extract_cookie_value(answer.headers.get("set-cookie")?, "ttwid")
}

#[async_trait]
impl MediaProvider for DouyinProvider {
    fn id(&self) -> PlatformId {
        PlatformId::Douyin
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            supports_feed: true,
            supports_search: true,
            supports_episodes: false,
            supports_comments: true,
            supports_danmaku: true,
            supports_subtitles: false,
            supports_download: true,
            supports_login: true,
            route_policy: Some(RoutePolicy::Direct),
        }
    }

    /// `channel`: empty for what is recommended, `hot` for the videos of what is talked about, or
    /// the number of a channel of the site.
    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage> {
        let channel = req.channel.unwrap_or_default();
        if channel == "my:follow" {
            return self.fetch_followed(req.cursor).await;
        }
        let (path, q) = match channel.as_str() {
            "" => ("/aweme/v1/web/tab/feed/", format!("{WEB}&count=20")),
            "hot" => ("/aweme/v1/web/channel/hotspot", format!("{WEB}&count=10")),
            tag => (
                "/aweme/v1/web/channel/feed/",
                format!("{WEB}&tag_id={}&count=10&Seo-Flag=0&refresh_index={}", encode(tag), req.cursor.as_deref().unwrap_or("1")),
            ),
        };
        self.ensure_guest_session().await?;
        // Visitors get a handful of videos per request, so ask for several batches at once.
        let batches = (0..3).map(|_| self.signed_get_json(path, &q));
        let mut page = FeedPage { items: vec![], next_cursor: None, has_more: false };
        for json in futures_util::future::join_all(batches).await.into_iter().flatten() {
            self.cache_feed_play_urls(&json);
            let batch = parse_aweme_feed(&json);
            for item in batch.items {
                if page.items.iter().all(|known| known.id != item.id) {
                    page.items.push(item);
                }
            }
            page.has_more |= batch.has_more;
            page.next_cursor = page.next_cursor.or(batch.next_cursor);
        }
        if !page.items.is_empty() {
            if !channel.is_empty() {
                // It says there is no more, yet every refresh brings others.
                let next = req.cursor.and_then(|c| c.parse::<u32>().ok()).unwrap_or(1) + 1;
                (page.has_more, page.next_cursor) = (true, Some(next.to_string()));
            }
            return Ok(page);
        }
        if !channel.is_empty() {
            return Err(FluxError::AntiBotChallenge("抖音没有返回这个频道，请稍后重试".to_string()));
        }
        // Fallback to live Douyin Hot Search billboard when unauthenticated web feed triggers anti-bot.
        let hot: Value = self
            .router
            .get_json(
                RoutePolicy::Direct,
                "https://www.iesdouyin.com/web/api/v2/hotsearch/billboard/word/",
                &RequestOptions::default(),
            )
            .await?;
        Ok(parse_douyin_hot_billboard(&hot))
    }

    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage> {
        let offset = req.cursor.unwrap_or_else(|| "0".to_string());
        let mut q = format!(
            "device_platform=webapp&aid=6383&keyword={}&offset={offset}&count={}",
            encode(&req.query),
            req.count.max(10)
        );
        if !req.filters.is_empty() {
            let of = |key| encode(chosen(&req.filters, key, "0"));
            q.push_str(&format!("&is_filter_search=1&sort_type={}&publish_time={}", of("sort"), of("time")));
            let length = chosen(&req.filters, "length", "");
            if !length.is_empty() {
                q.push_str(&format!("&filter_duration={}", encode(length)));
            }
        }
        let json = self.signed_get_json("/aweme/v1/web/general/search/single/", &q).await?;
        Ok(parse_search_feed(&json))
    }

    async fn list_filters(&self, scope: &str) -> FluxResult<Vec<FilterGroup>> {
        // Only an account can search here at all.
        if scope != "search" || !matches!(self.auth.get("douyin_cookie"), Ok(Some(_))) {
            return Ok(vec![]);
        }
        Ok(vec![
            FilterGroup::new("sort", "排序", [("0", "综合"), ("1", "最多点赞"), ("2", "最新发布")]),
            FilterGroup::new("time", "时间", [("0", "不限时间"), ("1", "一天内"), ("7", "一周内"), ("180", "半年内")]),
            FilterGroup::new("length", "时长", [("", "不限时长"), ("0-1", "1 分钟以下"), ("1-5", "1–5 分钟"), ("5-10000", "5 分钟以上")]),
        ])
    }

    async fn suggest(&self, query: &str) -> FluxResult<Vec<String>> {
        let (path, q, words, word) = if query.trim().is_empty() {
            ("/aweme/v1/web/hot/search/list/", format!("{WEB}&detail_list=1&source=6"), "/data/word_list", "/word")
        } else {
            let q = format!("{WEB}&keyword={}&source=video_search", encode(query.trim()));
            ("/aweme/v1/web/search/sug/", q, "/sug_list", "/content")
        };
        let json = self.signed_get_json(path, &q).await?;
        Ok(list(&json, words).iter().map(|w| text(w, word)).filter(|w| !w.is_empty()).collect())
    }

    async fn fetch_related(&self, item_id: &str, _cursor: Option<String>) -> FluxResult<FeedPage> {
        let q = format!("{WEB}&aweme_id={item_id}&count=20&filterGids=&awemePcRecRawData=%7B%7D&sub_channel_id=3");
        let json = self.signed_get_json("/aweme/v1/web/aweme/related/", &q).await?;
        self.cache_feed_play_urls(&json);
        let mut found = parse_aweme_feed(&json);
        // Every further request would bring the same ones.
        (found.has_more, found.next_cursor) = (false, None);
        Ok(found)
    }

    /// Only an account is told the videos of an author.
    async fn fetch_author(&self, author_id: &str, cursor: Option<String>) -> FluxResult<FeedPage> {
        let from = cursor.unwrap_or_else(|| "0".to_string());
        let q = format!("{WEB}&sec_user_id={}&count=18&max_cursor={from}&publish_video_strategy_type=2", encode(author_id));
        let json = self.signed_get_json("/aweme/v1/web/aweme/post/", &q).await?;
        self.cache_feed_play_urls(&json);
        let mut found = parse_aweme_feed(&json);
        found.next_cursor = Some(text(&json, "/max_cursor")).filter(|c| found.has_more && !c.is_empty());
        Ok(found)
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        let q = format!("device_platform=webapp&aid=6383&aweme_id={item_id}");
        let json = self.signed_get_json("/aweme/v1/web/aweme/detail/", &q).await?;
        parse_aweme_detail(&json)
    }

    async fn list_episodes(&self, _series_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        Ok(vec![])
    }

    async fn resolve_playback(&self, req: PlaybackRequest) -> FluxResult<PlayableSource> {
        if let Ok(cache) = self.play_url_cache.read() {
            if let Some(urls) = cache.get(&req.item_id) {
                if !urls.is_empty() {
                    let mut headers = HashMap::new();
                    headers.insert("Referer".to_string(), "https://www.douyin.com/".to_string());
                    return Ok(PlayableSource {
                        urls: urls.clone(),
                        audio_urls: vec![],
                        headers,
                        route_policy: RoutePolicy::Direct,
                        mime_type: "video/mp4".to_string(),
                        quality_label: "".to_string(),
                        drm: None,
                        subtitles: vec![],
                        tracks: vec![],
                        qualities: vec![],
                    });
                }
            }
        }
        let q = format!("device_platform=webapp&aid=6383&aweme_id={}", req.item_id);
        let json = self.signed_get_json("/aweme/v1/web/aweme/detail/", &q).await?;
        parse_playable_from_detail(&json)
    }

    async fn fetch_comments(&self, item_id: &str, cursor: Option<String>) -> FluxResult<CommentPage> {
        let c = cursor.unwrap_or_else(|| "0".to_string());
        let q = format!("device_platform=webapp&aid=6383&aweme_id={item_id}&cursor={c}&count=20");
        let json = self.signed_get_json("/aweme/v1/web/comment/list/", &q).await?;
        Ok(parse_comments(&json))
    }

    async fn fetch_danmaku(&self, _item_id: &str) -> FluxResult<Vec<DanmakuItem>> {
        Ok(vec![])
    }
}

pub fn parse_douyin_hot_billboard(json: &Value) -> FeedPage {
    let items = json
        .get("word_list")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .enumerate()
                .filter_map(|(idx, w)| {
                    let word = w.get("word")?.as_str()?.to_string();
                    let hot_val = w.get("hot_value").and_then(|n| n.as_u64()).unwrap_or(0);
                    Some(MediaItem {
                        id: format!("hot_{}", idx + 1),
                        platform: PlatformId::Douyin,
                        title: format!("#{} {}", idx + 1, word),
                        author: "抖音实时热榜".to_string(),
                        author_id: String::new(),
                        cover_url: String::new(),
                        duration_secs: 0,
                        like_count: hot_val,
                        comment_count: 0,
                        tags: vec!["热榜".to_string()],
                        episode_count: None,
                    })
                })
                .take(20)
                .collect()
        })
        .unwrap_or_default();
    FeedPage {
        items,
        next_cursor: None,
        has_more: false,
    }
}

pub fn parse_aweme_feed(json: &Value) -> FeedPage {
    let list = json
        .get("aweme_list")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let items = list.iter().filter_map(parse_aweme_item).collect();
    let has_more = json.get("has_more").and_then(|v| v.as_i64()).unwrap_or(0) != 0;
    // Each request of this feed is a fresh batch, so any cursor asks for more.
    let next_cursor = has_more.then(|| "next".to_string());
    FeedPage {
        items,
        next_cursor,
        has_more,
    }
}

pub fn parse_search_feed(json: &Value) -> FeedPage {
    let list = json
        .get("data")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let items = list
        .iter()
        .filter_map(|entry| entry.get("aweme_info").and_then(parse_aweme_item))
        .collect();
    let has_more = json.get("has_more").and_then(|v| v.as_i64()).unwrap_or(0) != 0;
    let next_cursor = json.get("cursor").and_then(|v| v.as_i64()).map(|c| c.to_string());
    FeedPage {
        items,
        next_cursor,
        has_more,
    }
}

fn parse_aweme_item(v: &Value) -> Option<MediaItem> {
    let id = v.get("aweme_id")?.as_str()?.to_string();
    let title = v
        .get("desc")
        .and_then(|d| d.as_str())
        .unwrap_or("无标题视频")
        .to_string();
    let author = v
        .pointer("/author/nickname")
        .and_then(|s| s.as_str())
        .unwrap_or("抖音用户")
        .to_string();
    let author_id = v
        .pointer("/author/sec_uid")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let cover_url = v
        .pointer("/video/cover/url_list/0")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let duration_secs = v
        .pointer("/video/duration")
        .and_then(|n| n.as_u64())
        .unwrap_or(0)
        / 1000;
    let like_count = v
        .pointer("/statistics/digg_count")
        .and_then(|n| n.as_u64())
        .unwrap_or(0);
    let comment_count = v
        .pointer("/statistics/comment_count")
        .and_then(|n| n.as_u64())
        .unwrap_or(0);

    Some(MediaItem {
        id,
        platform: PlatformId::Douyin,
        title,
        author,
        author_id,
        cover_url,
        duration_secs,
        like_count,
        comment_count,
        tags: vec![],
        episode_count: None,
    })
}

pub fn parse_aweme_detail(json: &Value) -> FluxResult<MediaDetail> {
    let detail = json
        .get("aweme_detail")
        .ok_or_else(|| FluxError::NotFound("missing aweme_detail".to_string()))?;
    let item = parse_aweme_item(detail)
        .ok_or_else(|| FluxError::ParseError("invalid aweme_detail".to_string()))?;
    let description = detail
        .get("desc")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let publish_time = detail.get("create_time").and_then(|v| v.as_i64());
    Ok(MediaDetail {
        item,
        description,
        publish_time,
        chapters: vec![],
        extra: HashMap::new(),
    })
}

pub fn parse_playable_from_detail(json: &Value) -> FluxResult<PlayableSource> {
    let urls: Vec<String> = json
        .pointer("/aweme_detail/video/play_addr/url_list")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|u| u.as_str().map(strip_watermark_url))
                .collect()
        })
        .unwrap_or_default();

    if urls.is_empty() {
        return Err(FluxError::NotFound("no playable urls in aweme_detail".to_string()));
    }

    let mut headers = HashMap::new();
    headers.insert("Referer".to_string(), "https://www.douyin.com/".to_string());

    Ok(PlayableSource {
        urls,
        audio_urls: vec![],
        headers,
        route_policy: RoutePolicy::Direct,
        mime_type: "video/mp4".to_string(),
        quality_label: "".to_string(),
        drm: None,
        subtitles: vec![],
        tracks: vec![],
        qualities: vec![],
    })
}

pub fn parse_comments(json: &Value) -> CommentPage {
    let items = json
        .get("comments")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    Some(CommentItem {
                        id: c.get("cid")?.as_str()?.to_string(),
                        author: c
                            .pointer("/user/nickname")
                            .and_then(|v| v.as_str())
                            .unwrap_or("用户")
                            .to_string(),
                        text: c.get("text")?.as_str()?.to_string(),
                        like_count: c.get("digg_count").and_then(|v| v.as_u64()).unwrap_or(0),
                        created_at: c.get("create_time").and_then(|v| v.as_i64()).unwrap_or(0),
                        reply_count: c
                            .get("reply_comment_total")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0) as u32,
                        ..Default::default()
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let has_more = json.get("has_more").and_then(|v| v.as_i64()).unwrap_or(0) != 0;
    let next_cursor = json.get("cursor").and_then(|v| v.as_i64()).map(|c| c.to_string());
    CommentPage {
        items,
        next_cursor,
        has_more,
    }
}

fn extract_cookie_value(set_cookie: &str, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    set_cookie
        .split(';')
        .find_map(|part| part.trim().strip_prefix(&prefix))
        .map(|s| s.to_string())
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(1_700_000_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_douyin_feed_and_strips_watermark_url() {
        let fixture = serde_json::json!({
            "has_more": 1,
            "max_cursor": 999,
            "aweme_list": [{
                "aweme_id": "741234567890",
                "desc": "Rust 原生硬解测试",
                "author": { "nickname": "极客Lee", "sec_uid": "MS4wLjAB" },
                "video": {
                    "duration": 15000,
                    "cover": { "url_list": ["https://p3.douyinpic.com/cover.jpg"] }
                },
                "statistics": { "digg_count": 4200, "comment_count": 88 }
            }]
        });

        let page = parse_aweme_feed(&fixture);
        assert!(page.has_more);
        assert_eq!(page.next_cursor.as_deref(), Some("next"));
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].title, "Rust 原生硬解测试");
        assert_eq!(page.items[0].duration_secs, 15);

        let detail = serde_json::json!({
            "aweme_detail": {
                "video": {
                    "play_addr": {
                        "url_list": ["https://aweme.snssdk.com/aweme/v1/playwm/?video_id=xyz"]
                    }
                }
            }
        });
        let playable = parse_playable_from_detail(&detail).expect("playable");
        assert_eq!(
            playable.urls[0],
            "https://aweme.snssdk.com/aweme/v1/play/?video_id=xyz"
        );
    }
}
