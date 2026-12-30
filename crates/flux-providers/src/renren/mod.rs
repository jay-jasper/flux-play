use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use serde_json::Value;

pub struct RenrenProvider {
    router: Arc<NetworkRouter>,
}

impl RenrenProvider {
    pub fn new(router: Arc<NetworkRouter>) -> Self {
        Self { router }
    }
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
            supports_subtitles: true,
            supports_download: false,
            supports_login: true,
            route_policy: Some(RoutePolicy::Direct),
        }
    }

    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage> {
        let page = req.cursor.unwrap_or_else(|| "1".to_string());
        let url = format!("https://api.rrmj.plus/m-station/drama/page?page={page}&rows=12");
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        Ok(parse_renren_list(&json))
    }

    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage> {
        let q = url::form_urlencoded::byte_serialize(req.query.as_bytes()).collect::<String>();
        let url = format!("https://api.rrmj.plus/m-station/search/drama?keywords={q}&page=1&rows=12");
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        Ok(parse_renren_list(&json))
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        let url = format!("https://api.rrmj.plus/m-station/drama/detail?dramaId={item_id}");
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        let d = json
            .pointer("/data/dramaInfo")
            .ok_or_else(|| FluxError::NotFound("renren dramaInfo missing".to_string()))?;
        let item = parse_renren_item(d)
            .ok_or_else(|| FluxError::ParseError("invalid renren dramaInfo".to_string()))?;
        Ok(MediaDetail {
            item,
            description: d.get("brief").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            publish_time: None,
            chapters: vec![],
            extra: HashMap::new(),
        })
    }

    async fn list_episodes(&self, series_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        let url = format!("https://api.rrmj.plus/m-station/drama/detail?dramaId={series_id}");
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        Ok(parse_renren_episodes(&json))
    }

    async fn resolve_playback(&self, req: PlaybackRequest) -> FluxResult<PlayableSource> {
        let ep_id = req.episode_id.as_deref().unwrap_or(&req.item_id);
        let url = format!("https://api.rrmj.plus/m-station/watch/play?episodeId={ep_id}");
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        let play_url = json
            .pointer("/data/m3u8/url")
            .or_else(|| json.pointer("/data/url"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| FluxError::NotFound("renren play url missing".to_string()))?;
        Ok(PlayableSource {
            urls: vec![play_url.to_string()],
            audio_urls: vec![],
            headers: HashMap::new(),
            route_policy: RoutePolicy::Direct,
            mime_type: "application/vnd.apple.mpegurl".to_string(),
            quality_label: "1080P 原画".to_string(),
            drm: None,
            subtitles: vec![],
        })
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

pub fn parse_renren_list(json: &Value) -> FeedPage {
    let items = json
        .pointer("/data/content")
        .or_else(|| json.pointer("/data/list"))
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(parse_renren_item).collect())
        .unwrap_or_default();
    FeedPage {
        items,
        next_cursor: None,
        has_more: false,
    }
}

fn parse_renren_item(v: &Value) -> Option<MediaItem> {
    let id = v
        .get("id")
        .and_then(|x| x.as_i64().map(|n| n.to_string()).or_else(|| x.as_str().map(|s| s.to_string())))?;
    Some(MediaItem {
        id,
        platform: PlatformId::Renren,
        title: v.get("title").and_then(|x| x.as_str()).unwrap_or("人人剧集").to_string(),
        author: v.get("area").and_then(|x| x.as_str()).unwrap_or("美剧/韩剧").to_string(),
        author_id: String::new(),
        cover_url: v.get("cover").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        duration_secs: 0,
        like_count: 0,
        comment_count: 0,
        tags: vec!["影视".to_string()],
        episode_count: v.get("total").and_then(|x| x.as_u64()).map(|n| n as u32),
    })
}

pub fn parse_renren_episodes(json: &Value) -> Vec<EpisodeItem> {
    json.pointer("/data/episodeList")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .enumerate()
                .filter_map(|(i, ep)| {
                    let id = ep.get("id")?.as_i64().map(|n| n.to_string())
                        .or_else(|| ep.get("id")?.as_str().map(|s| s.to_string()))?;
                    Some(EpisodeItem {
                        id,
                        index: (i + 1) as u32,
                        title: ep
                            .get("episodeNo")
                            .and_then(|n| n.as_u64())
                            .map(|n| format!("第 {n} 集"))
                            .unwrap_or_else(|| format!("第 {} 集", i + 1)),
                        duration_secs: 2700,
                        is_free: true,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}
