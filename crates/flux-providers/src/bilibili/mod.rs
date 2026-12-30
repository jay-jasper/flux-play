use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use async_trait::async_trait;
use flux_auth::{LocalAuthStore, SecretStore};
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use md5::{Digest, Md5};
use serde_json::Value;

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
            let enc = url::form_urlencoded::byte_serialize(clean.as_bytes()).collect::<String>();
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
}

impl BilibiliProvider {
    pub fn new(router: Arc<NetworkRouter>, auth: Arc<LocalAuthStore>) -> Self {
        Self { router, auth }
    }

    fn base_headers(&self) -> HashMap<String, String> {
        let mut h = HashMap::new();
        h.insert("Referer".to_string(), "https://www.bilibili.com/".to_string());
        if let Ok(Some(cookie)) = self.auth.get("bilibili_cookie") {
            h.insert("Cookie".to_string(), cookie);
        }
        h
    }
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

    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage> {
        let ps = if req.count == 0 { 12 } else { req.count.min(30) };
        let url = format!("https://api.bilibili.com/x/web-interface/wbi/index/top/feed/rcmd?ps={ps}");
        let json: Value = self
            .router
            .get_json(
                RoutePolicy::Direct,
                &url,
                &RequestOptions {
                    headers: self.base_headers(),
                    ..Default::default()
                },
            )
            .await?;
        Ok(parse_bili_feed(&json))
    }

    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage> {
        let q = url::form_urlencoded::byte_serialize(req.query.as_bytes()).collect::<String>();
        let page = req.cursor.unwrap_or_else(|| "1".to_string());
        let url = format!(
            "https://api.bilibili.com/x/web-interface/search/type?search_type=video&keyword={q}&page={page}"
        );
        let json: Value = self
            .router
            .get_json(
                RoutePolicy::Direct,
                &url,
                &RequestOptions {
                    headers: self.base_headers(),
                    ..Default::default()
                },
            )
            .await?;
        Ok(parse_bili_search(&json))
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        let url = format!("https://api.bilibili.com/x/web-interface/view?bvid={item_id}");
        let json: Value = self
            .router
            .get_json(
                RoutePolicy::Direct,
                &url,
                &RequestOptions {
                    headers: self.base_headers(),
                    ..Default::default()
                },
            )
            .await?;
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
        let url = format!("https://api.bilibili.com/x/player/pagelist?bvid={series_id}");
        let json: Value = self
            .router
            .get_json(
                RoutePolicy::Direct,
                &url,
                &RequestOptions {
                    headers: self.base_headers(),
                    ..Default::default()
                },
            )
            .await?;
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
            _ => {
                let detail = self.get_detail(&req.item_id).await?;
                detail
                    .extra
                    .get("cid")
                    .cloned()
                    .ok_or_else(|| FluxError::NotFound("bilibili cid missing".to_string()))?
            }
        };
        let url = format!(
            "https://api.bilibili.com/x/player/playurl?bvid={}&cid={cid}&qn=80&fnval=1",
            req.item_id
        );
        let json: Value = self
            .router
            .get_json(
                RoutePolicy::Direct,
                &url,
                &RequestOptions {
                    headers: self.base_headers(),
                    ..Default::default()
                },
            )
            .await?;
        parse_bili_playurl(&json, self.base_headers())
    }

    async fn fetch_comments(&self, _item_id: &str, _cursor: Option<String>) -> FluxResult<CommentPage> {
        Ok(CommentPage {
            items: vec![],
            next_cursor: None,
            has_more: false,
        })
    }

    async fn fetch_danmaku(&self, item_id: &str) -> FluxResult<Vec<DanmakuItem>> {
        let url = format!("https://comment.bilibili.com/{item_id}.xml");
        let xml = self
            .router
            .get_text(RoutePolicy::Direct, &url, &RequestOptions::default())
            .await?;
        Ok(parse_bili_danmaku_xml(&xml))
    }
}

pub fn parse_bili_feed(json: &Value) -> FeedPage {
    let items = json
        .pointer("/data/item")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    Some(MediaItem {
                        id: v.get("bvid")?.as_str()?.to_string(),
                        platform: PlatformId::Bilibili,
                        title: v.get("title")?.as_str()?.to_string(),
                        author: v.pointer("/owner/name").and_then(|s| s.as_str()).unwrap_or("UP主").to_string(),
                        author_id: v.pointer("/owner/mid").and_then(|n| n.as_i64()).map(|n| n.to_string()).unwrap_or_default(),
                        cover_url: v.get("pic").and_then(|s| s.as_str()).unwrap_or("").to_string(),
                        duration_secs: v.get("duration").and_then(|n| n.as_u64()).unwrap_or(0),
                        like_count: v.pointer("/stat/like").and_then(|n| n.as_u64()).unwrap_or(0),
                        comment_count: v.pointer("/stat/danmaku").and_then(|n| n.as_u64()).unwrap_or(0),
                        tags: vec![],
                        episode_count: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    FeedPage {
        items,
        next_cursor: None,
        has_more: true,
    }
}

fn parse_bili_search(json: &Value) -> FeedPage {
    let items = json
        .pointer("/data/result")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    let raw_title = v.get("title")?.as_str()?;
                    let title = raw_title.replace("<em class=\"keyword\">", "").replace("</em>", "");
                    Some(MediaItem {
                        id: v.get("bvid")?.as_str()?.to_string(),
                        platform: PlatformId::Bilibili,
                        title,
                        author: v.get("author").and_then(|s| s.as_str()).unwrap_or("UP主").to_string(),
                        author_id: v.get("mid").and_then(|n| n.as_i64()).map(|n| n.to_string()).unwrap_or_default(),
                        cover_url: v.get("pic").and_then(|s| s.as_str()).unwrap_or("").to_string(),
                        duration_secs: 0,
                        like_count: v.get("like").and_then(|n| n.as_u64()).unwrap_or(0),
                        comment_count: v.get("danmaku").and_then(|n| n.as_u64()).unwrap_or(0),
                        tags: vec![],
                        episode_count: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    FeedPage {
        items,
        next_cursor: None,
        has_more: false,
    }
}

pub fn parse_bili_playurl(json: &Value, headers: HashMap<String, String>) -> FluxResult<PlayableSource> {
    let mut urls = Vec::new();
    if let Some(durl) = json.pointer("/data/durl/0") {
        if let Some(u) = durl.get("url").and_then(|v| v.as_str()) {
            urls.push(u.to_string());
        }
        if let Some(backups) = durl.get("backup_url").and_then(|v| v.as_array()) {
            for b in backups {
                if let Some(u) = b.as_str() {
                    urls.push(u.to_string());
                }
            }
        }
    }
    if urls.is_empty() {
        return Err(FluxError::NotFound("bilibili playurl empty".to_string()));
    }
    Ok(PlayableSource {
        urls,
        audio_urls: vec![],
        headers,
        route_policy: RoutePolicy::Direct,
        mime_type: "video/mp4".to_string(),
        quality_label: "1080P 高清".to_string(),
        drm: None,
        subtitles: vec![],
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wbi_signing_and_xml_danmaku_work() {
        let mixin = get_mixin_key("7cd084941338484aae1ad9425b84077c4932caff0ff746eab6f01bf08b70ac45");
        assert_eq!(mixin.len(), 32);
        let mut params = BTreeMap::new();
        params.insert("bvid".to_string(), "BV1xx411c7mD".to_string());
        let signed = sign_wbi_params(&params, &mixin, 1_700_000_000);
        assert!(signed.contains("w_rid="));
        assert!(signed.contains("wts=1700000000"));

        let xml = r#"<i><d p="12.500,1,25,16777215,0,0,0,0">前方高能</d><d p="30.0,5,25,16711680,0,0,0,0">名场面</d></i>"#;
        let dm = parse_bili_danmaku_xml(xml);
        assert_eq!(dm.len(), 2);
        assert_eq!(dm[0].time_ms, 12500);
        assert_eq!(dm[0].text, "前方高能");
    }
}
