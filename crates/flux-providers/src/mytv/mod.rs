use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TvBoxSite {
    pub key: String,
    pub name: String,
    pub api: String,
    pub site_type: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct M3uChannel {
    pub name: String,
    pub group: String,
    pub logo: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebDavEntry {
    pub name: String,
    pub href: String,
    pub is_dir: bool,
}

/// MyTV / TVBox provider: user-supplied TVBox subscriptions, M3U playlists, and OpenList/WebDAV sources.
/// Ships with zero built-in copyrighted media sources.
pub struct MyTvProvider {
    router: Arc<NetworkRouter>,
    sites: RwLock<Vec<TvBoxSite>>,
    channels: RwLock<Vec<M3uChannel>>,
}

impl MyTvProvider {
    pub fn new(router: Arc<NetworkRouter>) -> Self {
        Self {
            router,
            sites: RwLock::new(vec![]),
            channels: RwLock::new(vec![]),
        }
    }

    pub async fn load_subscription(&self, url: &str) -> FluxResult<usize> {
        let text = self
            .router
            .get_text(RoutePolicy::Direct, url, &RequestOptions::default())
            .await?;
        let parsed = parse_tvbox_subscription(&text)?;
        let count = parsed.len();
        if let Ok(mut g) = self.sites.write() {
            *g = parsed;
        }
        Ok(count)
    }

    pub async fn load_m3u(&self, url: &str) -> FluxResult<usize> {
        let text = self
            .router
            .get_text(RoutePolicy::Direct, url, &RequestOptions::default())
            .await?;
        let parsed = parse_m3u_playlist(&text);
        let count = parsed.len();
        if let Ok(mut g) = self.channels.write() {
            *g = parsed;
        }
        Ok(count)
    }

    pub fn list_sites(&self) -> Vec<TvBoxSite> {
        self.sites.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub async fn list_webdav_dir(&self, dir_url: &str) -> FluxResult<Vec<WebDavEntry>> {
        let mut headers = HashMap::new();
        headers.insert("Depth".to_string(), "1".to_string());
        let text = self
            .router
            .get_text(
                RoutePolicy::Direct,
                dir_url,
                &RequestOptions {
                    headers,
                    ..Default::default()
                },
            )
            .await?;
        Ok(parse_webdav_propfind_xml(&text))
    }
}

#[async_trait]
impl MediaProvider for MyTvProvider {
    fn id(&self) -> PlatformId {
        PlatformId::MyTv
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            supports_feed: true,
            supports_search: true,
            supports_episodes: true,
            supports_comments: false,
            supports_danmaku: false,
            supports_subtitles: true,
            supports_download: false,
            supports_login: false,
            route_policy: Some(RoutePolicy::Direct),
        }
    }

    async fn fetch_feed(&self, _req: FeedRequest) -> FluxResult<FeedPage> {
        let channels = self.channels.read().map(|g| g.clone()).unwrap_or_default();
        let items = channels
            .into_iter()
            .enumerate()
            .map(|(idx, ch)| MediaItem {
                id: format!("m3u:{idx}:{}", ch.url),
                platform: PlatformId::MyTv,
                title: ch.name,
                author: ch.group,
                author_id: String::new(),
                cover_url: ch.logo,
                duration_secs: 0,
                like_count: 0,
                comment_count: 0,
                tags: vec!["M3U".to_string()],
                episode_count: None,
            })
            .collect();
        Ok(FeedPage {
            items,
            next_cursor: None,
            has_more: false,
        })
    }

    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage> {
        let q = req.query.to_ascii_lowercase();
        let feed = self.fetch_feed(FeedRequest::default()).await?;
        let items = feed
            .items
            .into_iter()
            .filter(|i| i.title.to_ascii_lowercase().contains(&q))
            .collect();
        Ok(FeedPage {
            items,
            next_cursor: None,
            has_more: false,
        })
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        Ok(MediaDetail {
            item: MediaItem {
                id: item_id.to_string(),
                platform: PlatformId::MyTv,
                title: item_id.to_string(),
                author: "TVBox / WebDAV".to_string(),
                author_id: String::new(),
                cover_url: String::new(),
                duration_secs: 0,
                like_count: 0,
                comment_count: 0,
                tags: vec![],
                episode_count: None,
            },
            description: String::new(),
            publish_time: None,
            chapters: vec![],
            extra: HashMap::new(),
        })
    }

    async fn list_episodes(&self, _series_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        Ok(vec![])
    }

    async fn resolve_playback(&self, req: PlaybackRequest) -> FluxResult<PlayableSource> {
        let raw_url = req
            .item_id
            .split_once(":http")
            .map(|(_, rest)| format!("http{rest}"))
            .unwrap_or(req.item_id);
        let mime = if raw_url.contains(".m3u8") {
            "application/vnd.apple.mpegurl"
        } else {
            "video/mp4"
        };
        Ok(PlayableSource {
            urls: vec![raw_url],
            audio_urls: vec![],
            headers: HashMap::new(),
            route_policy: RoutePolicy::Direct,
            mime_type: mime.to_string(),
            quality_label: "原画".to_string(),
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

pub fn parse_tvbox_subscription(raw: &str) -> FluxResult<Vec<TvBoxSite>> {
    // Strip // comment lines common in FongMi / TVBox JSON configs.
    let cleaned: String = raw
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let json: Value = serde_json::from_str(&cleaned)
        .map_err(|e| FluxError::ParseError(format!("invalid tvbox json: {e}")))?;
    let sites = json
        .get("sites")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| {
                    Some(TvBoxSite {
                        key: s.get("key")?.as_str()?.to_string(),
                        name: s.get("name")?.as_str()?.to_string(),
                        api: s.get("api")?.as_str()?.to_string(),
                        site_type: s.get("type").and_then(|v| v.as_u64()).unwrap_or(1) as u32,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(sites)
}

pub fn parse_m3u_playlist(raw: &str) -> Vec<M3uChannel> {
    let mut channels = Vec::new();
    let mut pending: Option<(String, String, String)> = None;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("#EXTINF:") {
            let group = extract_m3u_attr(rest, "group-title").unwrap_or_else(|| "默认分组".to_string());
            let logo = extract_m3u_attr(rest, "tvg-logo").unwrap_or_default();
            let name = rest.rsplit_once(',').map(|(_, n)| n.trim()).unwrap_or("频道").to_string();
            pending = Some((name, group, logo));
        } else if !trimmed.starts_with('#') {
            if let Some((name, group, logo)) = pending.take() {
                channels.push(M3uChannel {
                    name,
                    group,
                    logo,
                    url: trimmed.to_string(),
                });
            }
        }
    }
    channels
}

fn extract_m3u_attr(line: &str, key: &str) -> Option<String> {
    let pat = format!("{key}=\"");
    let start = line.find(&pat)? + pat.len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

pub fn parse_webdav_propfind_xml(xml: &str) -> Vec<WebDavEntry> {
    let mut entries = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<D:href>").or_else(|| rest.find("<d:href>")).or_else(|| rest.find("<href>")) {
        let after = &rest[start..];
        let Some(gt) = after.find('>') else { break };
        let body = &after[gt + 1..];
        let Some(end) = body.find("</") else { break };
        let href = body[..end].trim().to_string();
        let is_dir = href.ends_with('/');
        let name = href
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or(&href)
            .to_string();
        if !name.is_empty() {
            entries.push(WebDavEntry { name, href, is_dir });
        }
        rest = &body[end + 2..];
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tvbox_json_with_comments_m3u_and_webdav_xml() {
        let tvbox = r#"
        // user subscription
        {
          "sites": [
            { "key": "openlist", "name": "自建网盘", "type": 3, "api": "https://pan.local/dav" }
          ]
        }
        "#;
        let sites = parse_tvbox_subscription(tvbox).expect("tvbox");
        assert_eq!(sites.len(), 1);
        assert_eq!(sites[0].key, "openlist");

        let m3u = "#EXTM3U\n#EXTINF:-1 group-title=\"央视\" tvg-logo=\"https://img/1.png\",CCTV-1\nhttp://stream.local/cctv1.m3u8\n";
        let chans = parse_m3u_playlist(m3u);
        assert_eq!(chans.len(), 1);
        assert_eq!(chans[0].name, "CCTV-1");
        assert_eq!(chans[0].group, "央视");

        let dav_xml = r#"<D:multistatus><D:response><D:href>/dav/movies/</D:href></D:response><D:response><D:href>/dav/movies/demo.mkv</D:href></D:response></D:multistatus>"#;
        let entries = parse_webdav_propfind_xml(dav_xml);
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir);
        assert_eq!(entries[1].name, "demo.mkv");
    }
}
