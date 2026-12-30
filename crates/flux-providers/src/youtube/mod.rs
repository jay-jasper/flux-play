use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use serde_json::Value;

pub struct YouTubeProvider {
    router: Arc<NetworkRouter>,
}

impl YouTubeProvider {
    pub fn new(router: Arc<NetworkRouter>) -> Self {
        Self { router }
    }

    fn innertube_context() -> Value {
        serde_json::json!({
            "client": {
                "clientName": "WEB",
                "clientVersion": "2.20250101.00.00",
                "hl": "zh-CN",
                "gl": "US"
            }
        })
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
            supports_episodes: false,
            supports_comments: true,
            supports_danmaku: false,
            supports_subtitles: true,
            supports_download: true,
            supports_login: true,
            route_policy: Some(RoutePolicy::Proxy),
        }
    }

    async fn fetch_feed(&self, _req: FeedRequest) -> FluxResult<FeedPage> {
        let body = serde_json::json!({
            "context": Self::innertube_context(),
            "browseId": "FEwhat_to_watch"
        });
        let resp = self
            .router
            .post_json(
                RoutePolicy::Proxy,
                "https://www.youtube.com/youtubei/v1/browse?prettyPrint=false",
                &body,
                &RequestOptions::default(),
            )
            .await?;
        let json: Value = serde_json::from_slice(&resp.body)
            .map_err(|e| FluxError::ParseError(format!("youtube browse json: {e}")))?;
        Ok(parse_youtube_browse(&json))
    }

    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage> {
        let body = serde_json::json!({
            "context": Self::innertube_context(),
            "query": req.query
        });
        let resp = self
            .router
            .post_json(
                RoutePolicy::Proxy,
                "https://www.youtube.com/youtubei/v1/search?prettyPrint=false",
                &body,
                &RequestOptions::default(),
            )
            .await?;
        let json: Value = serde_json::from_slice(&resp.body)
            .map_err(|e| FluxError::ParseError(format!("youtube search json: {e}")))?;
        Ok(parse_youtube_browse(&json))
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        let body = serde_json::json!({
            "context": Self::innertube_context(),
            "videoId": item_id
        });
        let resp = self
            .router
            .post_json(
                RoutePolicy::Proxy,
                "https://www.youtube.com/youtubei/v1/player?prettyPrint=false",
                &body,
                &RequestOptions::default(),
            )
            .await?;
        let json: Value = serde_json::from_slice(&resp.body)
            .map_err(|e| FluxError::ParseError(format!("youtube player json: {e}")))?;
        parse_youtube_detail(&json)
    }

    async fn list_episodes(&self, _series_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        Ok(vec![])
    }

    async fn resolve_playback(&self, req: PlaybackRequest) -> FluxResult<PlayableSource> {
        let body = serde_json::json!({
            "context": {
                "client": {
                    "clientName": "ANDROID",
                    "clientVersion": "19.29.37",
                    "androidSdkVersion": 34,
                    "hl": "zh-CN"
                }
            },
            "videoId": req.item_id
        });
        let resp = self
            .router
            .post_json(
                RoutePolicy::Proxy,
                "https://www.youtube.com/youtubei/v1/player?prettyPrint=false",
                &body,
                &RequestOptions::default(),
            )
            .await?;
        let json: Value = serde_json::from_slice(&resp.body)
            .map_err(|e| FluxError::ParseError(format!("youtube player json: {e}")))?;
        parse_youtube_playback(&json)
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

pub fn parse_youtube_browse(json: &Value) -> FeedPage {
    let mut items = Vec::new();
    collect_video_renderers(json, &mut items);
    FeedPage {
        items,
        next_cursor: None,
        has_more: false,
    }
}

fn collect_video_renderers(v: &Value, out: &mut Vec<MediaItem>) {
    match v {
        Value::Object(map) => {
            if let Some(vr) = map.get("videoRenderer") {
                if let Some(id) = vr.get("videoId").and_then(|x| x.as_str()) {
                    let title = vr
                        .pointer("/title/runs/0/text")
                        .or_else(|| vr.pointer("/title/simpleText"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("YouTube Video")
                        .to_string();
                    let author = vr
                        .pointer("/ownerText/runs/0/text")
                        .and_then(|x| x.as_str())
                        .unwrap_or("Channel")
                        .to_string();
                    let cover = vr
                        .pointer("/thumbnail/thumbnails/0/url")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    out.push(MediaItem {
                        id: id.to_string(),
                        platform: PlatformId::YouTube,
                        title,
                        author,
                        author_id: String::new(),
                        cover_url: cover,
                        duration_secs: 0,
                        like_count: 0,
                        comment_count: 0,
                        tags: vec![],
                        episode_count: None,
                    });
                }
            }
            for child in map.values() {
                collect_video_renderers(child, out);
            }
        }
        Value::Array(arr) => {
            for child in arr {
                collect_video_renderers(child, out);
            }
        }
        _ => {}
    }
}

pub fn parse_youtube_detail(json: &Value) -> FluxResult<MediaDetail> {
    let vd = json
        .get("videoDetails")
        .ok_or_else(|| FluxError::NotFound("youtube videoDetails missing".to_string()))?;
    let desc = vd
        .get("shortDescription")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let chapters = parse_chapters_from_description(&desc);
    let item = MediaItem {
        id: vd.get("videoId").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        platform: PlatformId::YouTube,
        title: vd.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        author: vd.get("author").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        author_id: vd.get("channelId").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        cover_url: vd
            .pointer("/thumbnail/thumbnails/0/url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        duration_secs: vd
            .get("lengthSeconds")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        like_count: 0,
        comment_count: 0,
        tags: vec![],
        episode_count: None,
    };
    Ok(MediaDetail {
        item,
        description: desc,
        publish_time: None,
        chapters,
        extra: HashMap::new(),
    })
}

pub fn parse_youtube_playback(json: &Value) -> FluxResult<PlayableSource> {
    let mut urls = Vec::new();
    let mut audio_urls = Vec::new();

    if let Some(formats) = json.pointer("/streamingData/formats").and_then(|v| v.as_array()) {
        for f in formats {
            if let Some(u) = f.get("url").and_then(|v| v.as_str()) {
                urls.push(u.to_string());
            }
        }
    }
    if let Some(adaptive) = json
        .pointer("/streamingData/adaptiveFormats")
        .and_then(|v| v.as_array())
    {
        for f in adaptive {
            let mime = f.get("mimeType").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(u) = f.get("url").and_then(|v| v.as_str()) {
                if mime.starts_with("audio/") {
                    audio_urls.push(u.to_string());
                } else if urls.is_empty() && mime.starts_with("video/") {
                    urls.push(u.to_string());
                }
            }
        }
    }

    if urls.is_empty() {
        return Err(FluxError::AntiBotChallenge(
            "youtube streamingData requires PoToken / WebView signer".to_string(),
        ));
    }

    let subtitles = json
        .pointer("/captions/playerCaptionsTracklistRenderer/captionTracks")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    Some(SubtitleTrack {
                        lang: c.get("languageCode")?.as_str()?.to_string(),
                        label: c
                            .pointer("/name/simpleText")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Subtitle")
                            .to_string(),
                        format: "vtt".to_string(),
                        url: c.get("baseUrl").and_then(|v| v.as_str()).map(|s| s.to_string()),
                        content: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(PlayableSource {
        urls,
        audio_urls,
        headers: HashMap::new(),
        route_policy: RoutePolicy::Proxy,
        mime_type: "video/mp4".to_string(),
        quality_label: "1080p".to_string(),
        drm: None,
        subtitles,
    })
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
    fn parses_youtube_chapters_and_playback_streams() {
        let chapters = parse_chapters_from_description("00:00 Intro\n02:30 Architecture\n01:05:00 Q&A");
        assert_eq!(chapters.len(), 3);
        assert_eq!(chapters[1].start_ms, 150_000);
        assert_eq!(chapters[2].title, "Q&A");

        let fixture = serde_json::json!({
            "streamingData": {
                "formats": [{ "url": "https://rr1.googlevideo.com/videoplayback?id=1" }]
            },
            "captions": {
                "playerCaptionsTracklistRenderer": {
                    "captionTracks": [{
                        "languageCode": "zh-Hans",
                        "name": { "simpleText": "中文（简体）" },
                        "baseUrl": "https://www.youtube.com/api/timedtext?v=1"
                    }]
                }
            }
        });
        let playable = parse_youtube_playback(&fixture).expect("playable");
        assert_eq!(playable.route_policy, RoutePolicy::Proxy);
        assert_eq!(playable.subtitles.len(), 1);
    }
}
