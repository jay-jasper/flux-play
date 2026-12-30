pub mod signer;

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use flux_auth::{DeviceProfile, LocalAuthStore, SecretStore};
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions, DEFAULT_UA};
use serde_json::Value;

use self::signer::{
    generate_ms_token, sign_query_abogus, strip_watermark_url, ttwid_register_payload,
    WebViewSigner,
};

pub struct DouyinProvider {
    router: Arc<NetworkRouter>,
    auth: Arc<LocalAuthStore>,
    webview_signer: Option<Arc<dyn WebViewSigner>>,
    play_url_cache: RwLock<HashMap<String, Vec<String>>>,
}

impl DouyinProvider {
    pub fn new(router: Arc<NetworkRouter>, auth: Arc<LocalAuthStore>) -> Self {
        Self {
            router,
            auth,
            webview_signer: None,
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

    pub fn with_webview_signer(mut self, signer: Arc<dyn WebViewSigner>) -> Self {
        self.webview_signer = Some(signer);
        self
    }

    async fn ensure_guest_session(&self) -> FluxResult<DeviceProfile> {
        if let Some(existing) = self.auth.get_device(PlatformId::Douyin) {
            return Ok(existing);
        }
        let now = now_millis();
        let ms_token = generate_ms_token(now);
        let mut ttwid = None;

        let resp = self
            .router
            .post_json(
                RoutePolicy::Direct,
                "https://ttwid.bytedance.com/ttwid/union/register/",
                &ttwid_register_payload(),
                &RequestOptions::default(),
            )
            .await;

        if let Ok(r) = resp {
            if let Some(set_cookie) = r.headers.get("set-cookie") {
                if let Some(val) = extract_cookie_value(set_cookie, "ttwid") {
                    ttwid = Some(val);
                }
            }
        }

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

    async fn signed_get_json(&self, path: &str, base_query: &str) -> FluxResult<Value> {
        let profile = self.ensure_guest_session().await?;
        let ms_token = profile.ms_token.unwrap_or_else(|| generate_ms_token(now_millis()));
        let query = format!("{base_query}&msToken={ms_token}");
        let abogus = sign_query_abogus(&query, DEFAULT_UA, now_millis());
        let mut url = format!("https://www.douyin.com{path}?{query}&a_bogus={abogus}");

        let mut headers = HashMap::new();
        headers.insert("Referer".to_string(), "https://www.douyin.com/".to_string());
        if let Ok(Some(cookie)) = self.auth.get("douyin_cookie") {
            headers.insert("Cookie".to_string(), cookie);
        } else if let Some(ttwid) = profile.ttwid {
            headers.insert("Cookie".to_string(), format!("ttwid={ttwid}"));
        }

        let opts = RequestOptions {
            headers,
            ..Default::default()
        };

        let text = self.router.get_text(RoutePolicy::Direct, &url, &opts).await?;
        if text.trim().is_empty() {
            if let Some(ref wv) = self.webview_signer {
                url = wv.sign_url(&format!("https://www.douyin.com{path}?{query}"), DEFAULT_UA).await?;
                let retry = self.router.get_text(RoutePolicy::Direct, &url, &opts).await?;
                if retry.trim().is_empty() {
                    return Err(FluxError::AntiBotChallenge(
                        "douyin returned empty body after webview fallback".to_string(),
                    ));
                }
                return serde_json::from_str(&retry)
                    .map_err(|e| FluxError::ParseError(format!("douyin json error: {e}")));
            }
            return Err(FluxError::AntiBotChallenge(
                "douyin returned empty body; webview signer or cookie needed".to_string(),
            ));
        }

        serde_json::from_str(&text)
            .map_err(|e| FluxError::ParseError(format!("douyin json error: {e}")))
    }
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

    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage> {
        let count = if req.count == 0 { 12 } else { req.count.min(24) };
        let q = format!("device_platform=webapp&aid=6383&channel=channel_pc_web&count={count}");
        if let Ok(json) = self.signed_get_json("/aweme/v1/web/tab/feed/", &q).await {
            self.cache_feed_play_urls(&json);
            let page = parse_aweme_feed(&json);
            if !page.items.is_empty() {
                return Ok(page);
            }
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
        let encoded = url::form_urlencoded::byte_serialize(req.query.as_bytes()).collect::<String>();
        let q = format!(
            "device_platform=webapp&aid=6383&keyword={encoded}&offset={offset}&count={}",
            req.count.max(10)
        );
        let json = self.signed_get_json("/aweme/v1/web/general/search/single/", &q).await?;
        Ok(parse_search_feed(&json))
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
                        quality_label: "1080p 原画".to_string(),
                        drm: None,
                        subtitles: vec![],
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
    let next_cursor = json.get("max_cursor").and_then(|v| v.as_i64()).map(|c| c.to_string());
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
        quality_label: "1080p 原画".to_string(),
        drm: None,
        subtitles: vec![],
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
        assert_eq!(page.next_cursor.as_deref(), Some("999"));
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
