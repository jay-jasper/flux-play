use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD, Engine};
use flux_auth::{DeviceProfile, LocalAuthStore};
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use serde_json::Value;

pub struct HongguoProvider {
    router: Arc<NetworkRouter>,
    auth: Arc<LocalAuthStore>,
}

impl HongguoProvider {
    pub fn new(router: Arc<NetworkRouter>, auth: Arc<LocalAuthStore>) -> Self {
        Self { router, auth }
    }

    /// Ensures an anonymous device profile exists (inspired by openhongguo, zero login required).
    pub fn ensure_anonymous_device(&self) -> DeviceProfile {
        if let Some(profile) = self.auth.get_device(PlatformId::Hongguo) {
            return profile;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(1_700_000_000_000);
        let profile = DeviceProfile {
            platform: PlatformId::Hongguo,
            device_id: format!("{}", 7400_0000_0000_0000_000u64 + (now % 999_999_999)),
            install_id: format!("{}", 7410_0000_0000_0000_000u64 + (now % 999_999_999)),
            ttwid: None,
            ms_token: None,
            extra: HashMap::from([("aid".to_string(), "1967".to_string())]),
        };
        let _ = self.auth.save_device(profile.clone());
        profile
    }
}

#[async_trait]
impl MediaProvider for HongguoProvider {
    fn id(&self) -> PlatformId {
        PlatformId::Hongguo
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            supports_feed: true,
            supports_search: true,
            supports_episodes: true,
            supports_comments: true,
            supports_danmaku: true,
            supports_subtitles: false,
            supports_download: false,
            supports_login: false,
            route_policy: Some(RoutePolicy::Direct),
        }
    }

    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage> {
        let dev = self.ensure_anonymous_device();
        let tab = req.channel.unwrap_or_else(|| "short_drama".to_string());
        let url = format!(
            "https://api5-normal-sinfonlineb.fqnovel.com/reading/bookapi/new_category/landing/v/?aid=1967&device_id={}&iid={}&tab={tab}",
            dev.device_id, dev.install_id
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        Ok(parse_hongguo_feed(&json))
    }

    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage> {
        let dev = self.ensure_anonymous_device();
        let q = url::form_urlencoded::byte_serialize(req.query.as_bytes()).collect::<String>();
        let url = format!(
            "https://api5-normal-sinfonlineb.fqnovel.com/reading/bookapi/search/tab/v/?aid=1967&device_id={}&iid={}&query={q}",
            dev.device_id, dev.install_id
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        Ok(parse_hongguo_feed(&json))
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        let dev = self.ensure_anonymous_device();
        let url = format!(
            "https://api5-normal-sinfonlineb.fqnovel.com/reading/bookapi/detail/v/?aid=1967&device_id={}&book_id={item_id}",
            dev.device_id
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        let data = json
            .get("data")
            .ok_or_else(|| FluxError::NotFound("hongguo detail missing".to_string()))?;
        let item = parse_hongguo_series(data)
            .ok_or_else(|| FluxError::ParseError("invalid hongguo series".to_string()))?;
        Ok(MediaDetail {
            description: data
                .get("abstract")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            item,
            publish_time: None,
            chapters: vec![],
            extra: HashMap::new(),
        })
    }

    async fn list_episodes(&self, series_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        let dev = self.ensure_anonymous_device();
        let url = format!(
            "https://api5-normal-sinfonlineb.fqnovel.com/reading/bookapi/directory/all_items/v/?aid=1967&device_id={}&book_id={series_id}",
            dev.device_id
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        Ok(parse_hongguo_episodes(&json))
    }

    async fn resolve_playback(&self, req: PlaybackRequest) -> FluxResult<PlayableSource> {
        let dev = self.ensure_anonymous_device();
        let ep_id = req.episode_id.as_deref().unwrap_or(&req.item_id);
        let url = format!(
            "https://api5-normal-sinfonlineb.fqnovel.com/novel/player/video_model/v1/?aid=1967&device_id={}&item_id={ep_id}",
            dev.device_id
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        parse_hongguo_playback(&json)
    }

    async fn fetch_comments(&self, _item_id: &str, _cursor: Option<String>) -> FluxResult<CommentPage> {
        Ok(CommentPage {
            items: vec![],
            next_cursor: None,
            has_more: false,
        })
    }

    async fn fetch_danmaku(&self, _item_id: &str) -> FluxResult<Vec<DanmakuItem>> {
        Ok(vec![])
    }
}

/// Unwraps a `spade_a` wrapped AES-128 content key (base64 or hex) into a normalized `CencKey`.
pub fn unwrap_spade_a_key(spade_a: &str) -> FluxResult<CencKey> {
    let trimmed = spade_a.trim();
    if trimmed.len() == 32 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        return Ok(CencKey {
            key_hex: trimmed.to_ascii_lowercase(),
            kid_hex: None,
        });
    }
    let decoded = STANDARD
        .decode(trimmed)
        .map_err(|e| FluxError::DrmKeyError(format!("invalid spade_a base64: {e}")))?;
    if decoded.len() < 16 {
        return Err(FluxError::DrmKeyError(format!(
            "spade_a payload too short: {} bytes",
            decoded.len()
        )));
    }
    // Extract 16-byte AES-128 content key.
    let mut hex = String::with_capacity(32);
    for b in &decoded[decoded.len() - 16..] {
        hex.push_str(&format!("{b:02x}"));
    }
    Ok(CencKey {
        key_hex: hex,
        kid_hex: None,
    })
}

pub fn parse_hongguo_feed(json: &Value) -> FeedPage {
    let arr = json
        .pointer("/data/book_info")
        .or_else(|| json.pointer("/data/list"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let items = arr.iter().filter_map(parse_hongguo_series).collect();
    FeedPage {
        items,
        next_cursor: None,
        has_more: false,
    }
}

fn parse_hongguo_series(v: &Value) -> Option<MediaItem> {
    let id = v
        .get("book_id")
        .or_else(|| v.get("series_id"))
        .and_then(|x| x.as_str())?
        .to_string();
    let title = v
        .get("book_name")
        .or_else(|| v.get("title"))
        .and_then(|x| x.as_str())
        .unwrap_or("红果短剧")
        .to_string();
    let author = v
        .get("author")
        .and_then(|x| x.as_str())
        .unwrap_or("红果短剧")
        .to_string();
    let cover_url = v
        .get("thumb_url")
        .or_else(|| v.get("cover"))
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let episode_count = v
        .get("serial_count")
        .or_else(|| v.get("episode_count"))
        .and_then(|n| n.as_u64())
        .map(|n| n as u32);
    Some(MediaItem {
        id,
        platform: PlatformId::Hongguo,
        title,
        author,
        author_id: String::new(),
        cover_url,
        duration_secs: 0,
        like_count: 0,
        comment_count: 0,
        tags: vec!["免登录".to_string(), "短剧".to_string()],
        episode_count,
    })
}

pub fn parse_hongguo_episodes(json: &Value) -> Vec<EpisodeItem> {
    json.pointer("/data/item_data_list")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .enumerate()
                .filter_map(|(i, ep)| {
                    Some(EpisodeItem {
                        id: ep.get("item_id")?.as_str()?.to_string(),
                        index: (i + 1) as u32,
                        title: ep
                            .get("title")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| format!("第 {} 集", i + 1)),
                        duration_secs: ep.get("duration").and_then(|v| v.as_u64()).unwrap_or(90),
                        is_free: true,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_hongguo_playback(json: &Value) -> FluxResult<PlayableSource> {
    let main_url = json
        .pointer("/data/main_url")
        .and_then(|v| v.as_str())
        .ok_or_else(|| FluxError::NotFound("hongguo main_url missing".to_string()))?;
    let mut urls = vec![main_url.to_string()];
    if let Some(backup) = json.pointer("/data/backup_url_1").and_then(|v| v.as_str()) {
        if !backup.is_empty() {
            urls.push(backup.to_string());
        }
    }
    let drm = json
        .pointer("/data/spade_a")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(unwrap_spade_a_key)
        .transpose()?;

    Ok(PlayableSource {
        urls,
        audio_urls: vec![],
        headers: HashMap::new(),
        route_policy: RoutePolicy::Direct,
        mime_type: "video/mp4".to_string(),
        quality_label: "1080p HEVC".to_string(),
        drm,
        subtitles: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwraps_spade_a_and_parses_hongguo_playback() {
        let raw_key = [0x11u8; 16];
        let b64 = STANDARD.encode(raw_key);
        let fixture = serde_json::json!({
            "data": {
                "main_url": "https://v3.hongguo.example/ep1.mp4",
                "backup_url_1": "https://v6.hongguo.example/ep1.mp4",
                "spade_a": b64
            }
        });
        let source = parse_hongguo_playback(&fixture).expect("playback");
        assert_eq!(source.urls.len(), 2);
        let key = source.drm.expect("cenc key").key_bytes().expect("16 bytes");
        assert_eq!(key, raw_key);
    }
}
