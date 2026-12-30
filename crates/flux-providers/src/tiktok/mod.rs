use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use serde_json::Value;

pub struct TikTokProvider {
    router: Arc<NetworkRouter>,
}

impl TikTokProvider {
    pub fn new(router: Arc<NetworkRouter>) -> Self {
        Self { router }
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
            supports_search: true,
            supports_episodes: false,
            supports_comments: true,
            supports_danmaku: false,
            supports_subtitles: true,
            supports_download: true,
            supports_login: true,
            route_policy: Some(RoutePolicy::Proxy),
        }
    }

    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage> {
        let count = if req.count == 0 { 12 } else { req.count.min(24) };
        let url = format!(
            "https://www.tiktok.com/api/recommend/item_list/?aid=1988&count={count}&device_platform=web_pc"
        );
        let mut headers = HashMap::new();
        headers.insert("Referer".to_string(), "https://www.tiktok.com/".to_string());
        let json: Value = self
            .router
            .get_json(
                RoutePolicy::Proxy,
                &url,
                &RequestOptions {
                    headers,
                    ..Default::default()
                },
            )
            .await?;
        Ok(parse_tiktok_feed(&json))
    }

    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage> {
        let q = url::form_urlencoded::byte_serialize(req.query.as_bytes()).collect::<String>();
        let url = format!(
            "https://www.tiktok.com/api/search/general/full/?aid=1988&keyword={q}&offset={}",
            req.cursor.unwrap_or_else(|| "0".to_string())
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Proxy, &url, &RequestOptions::default())
            .await?;
        Ok(parse_tiktok_feed(&json))
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        let url = format!("https://www.tiktok.com/api/item/detail/?aid=1988&itemId={item_id}");
        let json: Value = self
            .router
            .get_json(RoutePolicy::Proxy, &url, &RequestOptions::default())
            .await?;
        let item_val = json
            .pointer("/itemInfo/itemStruct")
            .ok_or_else(|| FluxError::NotFound("tiktok itemStruct missing".to_string()))?;
        let item = parse_tiktok_item(item_val)
            .ok_or_else(|| FluxError::ParseError("invalid tiktok item".to_string()))?;
        Ok(MediaDetail {
            description: item.title.clone(),
            item,
            publish_time: item_val.get("createTime").and_then(|v| v.as_i64()),
            chapters: vec![],
            extra: HashMap::new(),
        })
    }

    async fn list_episodes(&self, _series_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        Ok(vec![])
    }

    async fn resolve_playback(&self, req: PlaybackRequest) -> FluxResult<PlayableSource> {
        let url = format!(
            "https://www.tiktok.com/api/item/detail/?aid=1988&itemId={}",
            req.item_id
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Proxy, &url, &RequestOptions::default())
            .await?;
        parse_tiktok_playable(&json)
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

pub fn parse_tiktok_feed(json: &Value) -> FeedPage {
    let list = json
        .get("itemList")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let items = list.iter().filter_map(parse_tiktok_item).collect();
    let has_more = json.get("hasMore").and_then(|v| v.as_bool()).unwrap_or(false);
    let next_cursor = json.get("cursor").and_then(|v| v.as_str()).map(|s| s.to_string());
    FeedPage {
        items,
        next_cursor,
        has_more,
    }
}

fn parse_tiktok_item(v: &Value) -> Option<MediaItem> {
    let id = v.get("id")?.as_str()?.to_string();
    let title = v.get("desc").and_then(|s| s.as_str()).unwrap_or("").to_string();
    let author = v
        .pointer("/author/nickname")
        .and_then(|s| s.as_str())
        .unwrap_or("TikTok Creator")
        .to_string();
    let author_id = v
        .pointer("/author/uniqueId")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let cover_url = v
        .pointer("/video/cover")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let duration_secs = v.pointer("/video/duration").and_then(|n| n.as_u64()).unwrap_or(0);
    let like_count = v.pointer("/stats/diggCount").and_then(|n| n.as_u64()).unwrap_or(0);
    let comment_count = v.pointer("/stats/commentCount").and_then(|n| n.as_u64()).unwrap_or(0);

    Some(MediaItem {
        id,
        platform: PlatformId::TikTok,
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

pub fn parse_tiktok_playable(json: &Value) -> FluxResult<PlayableSource> {
    let play_url = json
        .pointer("/itemInfo/itemStruct/video/playAddr")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| FluxError::NotFound("tiktok playAddr missing".to_string()))?;

    let subtitles = json
        .pointer("/itemInfo/itemStruct/video/subtitleInfos")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| {
                    Some(SubtitleTrack {
                        lang: s.get("LanguageCodeName")?.as_str()?.to_string(),
                        label: s.get("LanguageCodeName")?.as_str()?.to_string(),
                        format: "vtt".to_string(),
                        url: s.get("Url").and_then(|u| u.as_str()).map(|u| u.to_string()),
                        content: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut headers = HashMap::new();
    headers.insert("Referer".to_string(), "https://www.tiktok.com/".to_string());

    Ok(PlayableSource {
        urls: vec![play_url.to_string()],
        audio_urls: vec![],
        headers,
        route_policy: RoutePolicy::Proxy,
        mime_type: "video/mp4".to_string(),
        quality_label: "1080p".to_string(),
        drm: None,
        subtitles,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VttCue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// Parses WebVTT subtitles used by TikTok (and YouTube captions).
pub fn parse_webvtt(vtt: &str) -> Vec<VttCue> {
    let mut cues = Vec::new();
    let mut lines = vtt.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if let Some((start_s, end_s)) = trimmed.split_once("-->") {
            let Some(start_ms) = parse_vtt_ts(start_s.trim()) else {
                continue;
            };
            let end_token = end_s.split_whitespace().next().unwrap_or("");
            let Some(end_ms) = parse_vtt_ts(end_token) else {
                continue;
            };
            let mut text_lines = Vec::new();
            while let Some(next) = lines.peek() {
                if next.trim().is_empty() {
                    lines.next();
                    break;
                }
                text_lines.push(lines.next().unwrap_or("").trim());
            }
            if !text_lines.is_empty() {
                cues.push(VttCue {
                    start_ms,
                    end_ms,
                    text: text_lines.join("\n"),
                });
            }
        }
    }
    cues
}

fn parse_vtt_ts(ts: &str) -> Option<u64> {
    let (hms, ms_str) = ts.split_once('.').or_else(|| ts.split_once(','))?;
    let ms: u64 = ms_str.get(..3).unwrap_or(ms_str).parse().ok()?;
    let parts: Vec<u64> = hms.split(':').filter_map(|p| p.parse().ok()).collect();
    match parts.as_slice() {
        [m, s] => Some((m * 60 + s) * 1000 + ms),
        [h, m, s] => Some((h * 3600 + m * 60 + s) * 1000 + ms),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_webvtt_cues() {
        let vtt = "WEBVTT\n\n00:00:01.250 --> 00:00:03.500\nHello world\n\n00:04.000 --> 00:06.100\nSecond cue\n";
        let cues = parse_webvtt(vtt);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].start_ms, 1250);
        assert_eq!(cues[0].end_ms, 3500);
        assert_eq!(cues[0].text, "Hello world");
        assert_eq!(cues[1].start_ms, 4000);
    }
}
