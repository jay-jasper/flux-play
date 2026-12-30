use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use serde_json::Value;

/// Ximalaya audiobook & podcast provider with transcript & persistent mini-player support.
pub struct XimalayaProvider {
    router: Arc<NetworkRouter>,
}

impl XimalayaProvider {
    pub fn new(router: Arc<NetworkRouter>) -> Self {
        Self { router }
    }
}

#[async_trait]
impl AudioProvider for XimalayaProvider {
    async fn fetch_discover(&self, _category: Option<String>, page: u32) -> FluxResult<Vec<AudioAlbum>> {
        let p = page.max(1);
        let url = format!(
            "https://www.ximalaya.com/revision/category/v2/albums?pageNum={p}&pageSize=12&sort=1"
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        Ok(parse_ximalaya_albums(&json))
    }

    async fn search_albums(&self, query: &str) -> FluxResult<Vec<AudioAlbum>> {
        let q = url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>();
        let url = format!(
            "https://www.ximalaya.com/revision/search/main?core=album&kw={q}&page=1&rows=12"
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        Ok(parse_ximalaya_albums(&json))
    }

    async fn list_tracks(&self, album_id: &str, page: u32) -> FluxResult<Vec<AudioTrack>> {
        let p = page.max(1);
        let url = format!(
            "https://www.ximalaya.com/revision/album/v1/getTracksList?albumId={album_id}&pageNum={p}&pageSize=30"
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        Ok(parse_ximalaya_tracks(album_id, &json))
    }

    async fn resolve_audio_stream(&self, track_id: &str) -> FluxResult<AudioStreamSource> {
        let url = format!(
            "https://www.ximalaya.com/revision/play/v1/audio?id={track_id}&ptype=1"
        );
        let json: Value = self
            .router
            .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        let src = json
            .pointer("/data/src")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| FluxError::NotFound("ximalaya audio src missing".to_string()))?;
        Ok(AudioStreamSource {
            track_id: track_id.to_string(),
            urls: vec![src.to_string()],
            headers: HashMap::from([(
                "Referer".to_string(),
                "https://www.ximalaya.com/".to_string(),
            )]),
            mime_type: "audio/mp4".to_string(),
            transcript: None,
        })
    }
}

pub fn parse_ximalaya_albums(json: &Value) -> Vec<AudioAlbum> {
    let arr = json
        .pointer("/data/albums")
        .or_else(|| json.pointer("/data/album/docs"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    arr.iter()
        .filter_map(|a| {
            let id = a
                .get("albumId")
                .or_else(|| a.get("id"))
                .and_then(|v| v.as_i64().map(|n| n.to_string()).or_else(|| v.as_str().map(|s| s.to_string())))?;
            let raw_cover = a
                .get("albumCoverPath")
                .or_else(|| a.get("coverPath"))
                .or_else(|| a.get("cover_path"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let cover_url = if raw_cover.is_empty() {
                String::new()
            } else if raw_cover.starts_with("http") {
                raw_cover.to_string()
            } else if raw_cover.starts_with("//") {
                format!("https:{raw_cover}")
            } else {
                format!("https://imagev2.xmcdn.com/{raw_cover}")
            };
            Some(AudioAlbum {
                id,
                title: a
                    .get("albumTitle")
                    .or_else(|| a.get("title"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("有声专辑")
                    .to_string(),
                author: a
                    .get("albumUserNickName")
                    .or_else(|| a.get("anchorName"))
                    .or_else(|| a.get("nickname"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("主播")
                    .to_string(),
                cover_url,
                summary: a.get("intro").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                track_count: a
                    .get("albumTrackCount")
                    .or_else(|| a.get("trackCount"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32,
                play_count: a
                    .get("albumPlayCount")
                    .or_else(|| a.get("playCount"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
            })
        })
        .collect()
}

pub fn parse_ximalaya_tracks(album_id: &str, json: &Value) -> Vec<AudioTrack> {
    json.pointer("/data/tracks")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .enumerate()
                .filter_map(|(i, t)| {
                    Some(AudioTrack {
                        id: t.get("trackId")?.as_i64()?.to_string(),
                        album_id: album_id.to_string(),
                        index: (i + 1) as u32,
                        title: t.get("title")?.as_str()?.to_string(),
                        duration_secs: t.get("duration").and_then(|v| v.as_u64()).unwrap_or(0),
                        is_free: !t.get("isPaid").and_then(|v| v.as_bool()).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}
