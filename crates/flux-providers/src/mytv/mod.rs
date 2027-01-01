mod rules;
mod server;

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use flux_auth::LocalAuthStore;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::{encode, list, text};
pub use rules::{Preview, RULE, RuleInfo, Rules, TORRENT};
pub use server::{MediaServer, SERVER, SERVER_CHANNEL};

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
    auth: Arc<LocalAuthStore>,
    server: MediaServer,
    rules: Rules,
    /// The saved sources were loaded, or tried.
    restored: tokio::sync::OnceCell<()>,
}

const SUBSCRIPTION_SETTING: &str = "mytv_subscription_url";
const M3U_SETTING: &str = "mytv_m3u_url";

impl MyTvProvider {
    pub fn new(router: Arc<NetworkRouter>, auth: Arc<LocalAuthStore>) -> Self {
        Self {
            server: MediaServer::new(router.clone(), auth.clone()),
            rules: Rules::new(router.clone(), auth.clone()),
            router,
            sites: RwLock::new(vec![]),
            channels: RwLock::new(vec![]),
            auth,
            restored: tokio::sync::OnceCell::new(),
        }
    }

    pub fn server(&self) -> &MediaServer {
        &self.server
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    pub async fn load_subscription(&self, url: &str) -> FluxResult<usize> {
        let text = self
            .router
            .get_text(RoutePolicy::Direct, url, &RequestOptions::default())
            .await?;
        let parsed = parse_tvbox_subscription(&text)?;
        let count = parsed.len();
        if count == 0 {
            return Err(FluxError::ParseError("订阅里没有站点".to_string()));
        }
        if let Ok(mut g) = self.sites.write() {
            *g = parsed;
        }
        self.auth.set_setting(SUBSCRIPTION_SETTING, url)?;
        Ok(count)
    }

    pub async fn load_m3u(&self, url: &str) -> FluxResult<usize> {
        let text = self
            .router
            .get_text(RoutePolicy::Direct, url, &RequestOptions::default())
            .await?;
        let parsed = parse_m3u_playlist(&text);
        let count = parsed.len();
        if count == 0 {
            return Err(FluxError::ParseError("这个地址里没有频道".to_string()));
        }
        if let Ok(mut g) = self.channels.write() {
            *g = parsed;
        }
        self.auth.set_setting(M3U_SETTING, url)?;
        Ok(count)
    }

    /// The sites of the subscription this app can query: plain JSON interfaces.
    /// The others (crawlers in a jar, XML) need code from the subscription.
    pub fn list_sites(&self) -> Vec<TvBoxSite> {
        let sites = self.sites.read().map(|g| g.clone()).unwrap_or_default();
        sites.into_iter().filter(|s| s.site_type == 1 && s.api.starts_with("http")).collect()
    }

    pub fn channel_count(&self) -> usize {
        self.channels.read().map(|g| g.len()).unwrap_or(0)
    }

    /// Loads the sources saved by an earlier run, once.
    pub async fn restore(&self) {
        self.restored
            .get_or_init(|| async {
                if let Some(url) = self.auth.get_setting(SUBSCRIPTION_SETTING) {
                    let _ = self.load_subscription(&url).await;
                }
                if let Some(url) = self.auth.get_setting(M3U_SETTING) {
                    let _ = self.load_m3u(&url).await;
                }
            })
            .await;
    }

    /// Forgets the playlist (`m3u`) or the subscription.
    pub fn clear_source(&self, m3u: bool) -> FluxResult<()> {
        if m3u {
            if let Ok(mut g) = self.channels.write() {
                g.clear();
            }
        } else if let Ok(mut g) = self.sites.write() {
            g.clear();
        }
        self.auth.set_setting(if m3u { M3U_SETTING } else { SUBSCRIPTION_SETTING }, "")
    }

    async fn query_site(&self, key: &str, params: &str) -> FluxResult<Value> {
        self.ask_site(key, &format!("ac=detail&{params}")).await
    }

    async fn ask_site(&self, key: &str, params: &str) -> FluxResult<Value> {
        let site = self
            .list_sites()
            .into_iter()
            .find(|s| s.key == key)
            .ok_or_else(|| FluxError::NotFound("订阅里已没有这个站点".to_string()))?;
        let joiner = if site.api.contains('?') { '&' } else { '?' };
        let url = format!("{}{joiner}{params}", site.api);
        self.router.get_json(RoutePolicy::Direct, &url, &RequestOptions::default()).await
    }

    /// The JSON of the title behind `site:<key>:<vod id>`.
    async fn site_title(&self, item_id: &str) -> FluxResult<Option<Value>> {
        let Some((key, vod)) = item_id.strip_prefix("site:").and_then(|r| r.rsplit_once(':')) else {
            return Ok(None);
        };
        let json = self.query_site(key, &format!("ids={vod}")).await?;
        let title = json.pointer("/list/0").cloned();
        title.map(Some).ok_or_else(|| FluxError::NotFound("站点已没有这部影片".to_string()))
    }

    pub async fn list_webdav_dir(&self, dir_url: &str) -> FluxResult<Vec<WebDavEntry>> {
        let base = url::Url::parse(dir_url)
            .map_err(|_| FluxError::InvalidArgument("请输入完整的 WebDAV 地址".to_string()))?;
        let resp = self.router.propfind(RoutePolicy::Direct, dir_url).await?;
        match resp.status {
            200..=299 => {}
            401 => return Err(FluxError::AuthRequired("把账号写进地址：https://用户名:密码@主机/路径".to_string())),
            code => return Err(FluxError::Network(format!("WebDAV 返回 HTTP {code}"))),
        }
        let entries = parse_webdav_propfind_xml(&String::from_utf8_lossy(&resp.body));
        Ok(entries
            .into_iter()
            .filter_map(|mut e| {
                let mut url = base.join(&e.href).ok()?;
                // The listing begins with the directory itself.
                if url.path().trim_end_matches('/') == base.path().trim_end_matches('/') {
                    return None;
                }
                // Keep the account of the address for the requests to come.
                if url.host_str() == base.host_str() {
                    let _ = url.set_username(base.username());
                    let _ = url.set_password(base.password());
                }
                e.name = percent_decode(&e.name);
                e.href = url.to_string();
                Some(e)
            })
            .collect())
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
            supports_subtitles: false,
            supports_download: true,
            supports_login: false,
            route_policy: Some(RoutePolicy::Direct),
        }
    }

    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage> {
        if req.channel.as_deref() == Some(SERVER_CHANNEL) {
            return self.server.feed(&req.filters, req.cursor).await;
        }
        self.restore().await;
        if let Some(key) = req.channel.filter(|c| !c.is_empty()) {
            let page = req.cursor.and_then(|c| c.parse().ok()).unwrap_or(1);
            let kind = chosen(&req.filters, "kind", "");
            let kind = if kind.is_empty() { String::new() } else { format!("&t={}", encode(kind)) };
            let json = self.query_site(&key, &format!("pg={page}{kind}")).await?;
            return Ok(parse_cms_list(&key, page, &json));
        }
        let channels = self.channels.read().map(|g| g.clone()).unwrap_or_default();
        let group = chosen(&req.filters, "group", "");
        let items = channels
            .into_iter()
            .enumerate()
            .filter(|(_, ch)| group.is_empty() || ch.group == group)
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

    /// The kinds of a site, or the groups of the playlist.
    async fn list_filters(&self, scope: &str) -> FluxResult<Vec<FilterGroup>> {
        let all = std::iter::once((String::new(), "全部".to_string()));
        let group = match scope {
            "search" => return Ok(vec![]),
            SERVER_CHANNEL => return self.server.filters().await,
            "" => {
                let channels = self.channels.read().map(|g| g.clone()).unwrap_or_default();
                let mut seen = std::collections::HashSet::new();
                let groups = channels.into_iter().map(|c| c.group).filter(|g| !g.is_empty() && seen.insert(g.clone()));
                FilterGroup::new("group", "分组", all.chain(groups.map(|g| (g.clone(), g))))
            }
            key => {
                let json = self.ask_site(key, "ac=list").await?;
                let kinds = list(&json, "/class").iter().map(|c| (text(c, "/type_id"), text(c, "/type_name")));
                FilterGroup::new("kind", "分类", all.chain(kinds))
            }
        };
        Ok(vec![group].into_iter().filter(|g| g.options.len() > 2).collect())
    }

    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage> {
        let q = req.query.to_ascii_lowercase();
        let feed = self.fetch_feed(FeedRequest::default()).await?;
        let word = url::form_urlencoded::byte_serialize(req.query.as_bytes()).collect::<String>();
        let mut found = Vec::new();
        // One slow or dead site must not hold back the others.
        let sites = self.list_sites();
        let params = format!("wd={word}");
        let searches = sites.iter().take(12).map(|site| async {
            let ask = self.query_site(&site.key, &params);
            match tokio::time::timeout(Duration::from_secs(6), ask).await {
                Ok(Ok(json)) => parse_cms_list(&site.key, 1, &json).items,
                _ => vec![],
            }
        });
        let own = async {
            let ask = self.server.search(&req.query);
            tokio::time::timeout(Duration::from_secs(8), ask).await.ok().and_then(Result::ok).unwrap_or_default()
        };
        let by_rules = self.rules.search(&req.query);
        let (own, others, ruled) = futures_util::future::join3(own, futures_util::future::join_all(searches), by_rules).await;
        for items in std::iter::once(own).chain(others).chain([ruled]) {
            found.extend(items);
        }
        let items = feed
            .items
            .into_iter()
            .filter(|i| i.title.to_ascii_lowercase().contains(&q))
            .chain(found)
            .collect();
        Ok(FeedPage {
            items,
            next_cursor: None,
            has_more: false,
        })
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        if item_id.starts_with(SERVER) {
            return self.server.detail(item_id).await;
        }
        if let Some(title) = self.site_title(item_id).await? {
            let key = item_id.trim_start_matches("site:").rsplit_once(':').map_or("", |(k, _)| k);
            let item = parse_cms_item(key, &title)
                .ok_or_else(|| FluxError::ParseError("影片信息不完整".to_string()))?;
            let text = |k: &str| title.get(k).and_then(Value::as_str).unwrap_or("");
            let blurb = if text("vod_content").is_empty() { "vod_blurb" } else { "vod_content" };
            return Ok(MediaDetail {
                item,
                description: crate::fanqie::split_html_paragraphs(text(blurb)).join("\n"),
                publish_time: None,
                chapters: vec![],
                extra: HashMap::new(),
            });
        }
        Ok(MediaDetail {
            item: MediaItem {
                id: item_id.to_string(),
                platform: PlatformId::MyTv,
                // A rule's title is known only to who searched for it.
                title: if item_id.starts_with(RULE) { String::new() } else { item_id.to_string() },
                author: if item_id.starts_with(RULE) { self.rules.name_of(item_id) } else { "TVBox / WebDAV".to_string() },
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

    async fn list_episodes(&self, series_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        if series_id.starts_with(SERVER) {
            return self.server.episodes(series_id).await;
        }
        if series_id.starts_with(RULE) {
            return self.rules.episodes(series_id).await;
        }
        let title = self.site_title(series_id).await?;
        Ok(title.map(|t| parse_cms_episodes(&t)).unwrap_or_default())
    }

    async fn resolve_playback(&self, req: PlaybackRequest) -> FluxResult<PlayableSource> {
        if req.item_id.starts_with(SERVER) {
            return self.server.playback(&req).await;
        }
        if req.item_id.starts_with(RULE) {
            return self.rules.playback(&req).await;
        }
        let raw_url = match req.episode_id.filter(|e| !e.is_empty()) {
            Some(url) => url,
            None if req.item_id.starts_with("site:") => self
                .list_episodes(&req.item_id)
                .await?
                .into_iter()
                .next()
                .map(|e| e.id)
                .ok_or_else(|| FluxError::NotFound("这部影片没有可直接播放的线路".to_string()))?,
            None => match req.item_id.split_once(":http") {
                Some((_, rest)) => format!("http{rest}"),
                None => req.item_id,
            },
        };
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
            tracks: vec![],
            qualities: vec![],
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

fn percent_decode(text: &str) -> String {
    // `form_urlencoded` also turns `+` into a space, which a path does not mean.
    let pairs = text.replace('+', "%2B").replace('&', "%26").replace('=', "%3D");
    url::form_urlencoded::parse(pairs.as_bytes()).next().map(|(k, _)| k.into_owned()).unwrap_or_default()
}

/// A page of a site's JSON interface (the common "MacCMS" shape).
fn parse_cms_list(key: &str, page: u64, json: &Value) -> FeedPage {
    let number = |v: Option<&Value>| v.and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()));
    let items: Vec<MediaItem> = json
        .get("list")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|t| parse_cms_item(key, t))
        .collect();
    let has_more = !items.is_empty() && page < number(json.get("pagecount")).unwrap_or(1);
    FeedPage { items, next_cursor: has_more.then(|| (page + 1).to_string()), has_more }
}

fn parse_cms_item(key: &str, title: &Value) -> Option<MediaItem> {
    let text = |k: &str| title.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let id = title.get("vod_id")?;
    let id = id.as_u64().map(|n| n.to_string()).or_else(|| id.as_str().map(str::to_string))?;
    let author = [text("vod_remarks"), text("vod_year"), text("type_name")]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    Some(MediaItem {
        id: format!("site:{key}:{id}"),
        platform: PlatformId::MyTv,
        title: text("vod_name"),
        author,
        author_id: String::new(),
        cover_url: text("vod_pic"),
        duration_secs: 0,
        like_count: 0,
        comment_count: 0,
        tags: vec![],
        episode_count: None,
    })
}

/// The episodes of the first line that is a direct stream: lines are split by `$$$`,
/// episodes by `#`, an episode's name from its url by `$`.
fn parse_cms_episodes(title: &Value) -> Vec<EpisodeItem> {
    let raw = title.get("vod_play_url").and_then(Value::as_str).unwrap_or("");
    let lines = raw.split("$$$").map(|line| {
        line.split('#')
            .filter_map(|e| e.rsplit_once('$'))
            .filter(|(_, url)| {
                url.starts_with("http") && [".m3u8", ".mp4"].iter().any(|ext| url.contains(ext))
            })
            .enumerate()
            .map(|(i, (name, url))| EpisodeItem {
                id: url.trim().to_string(),
                index: i as u32 + 1,
                title: name.trim().to_string(),
                duration_secs: 0,
                is_free: true,
            })
            .collect::<Vec<_>>()
    });
    lines.into_iter().find(|l| !l.is_empty()).unwrap_or_default()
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
    while let Some(start) = ["<D:href>", "<d:href>", "<href>"].iter().filter_map(|t| rest.find(t)).min() {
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
        assert_eq!(percent_decode("a+b%20%E7%89%87&=.mp4"), "a+b 片&=.mp4");
    }

    #[test]
    fn parses_site_list_and_picks_direct_line() {
        let json = serde_json::json!({ "pagecount": "3", "list": [{
            "vod_id": 12, "vod_name": "影片", "vod_remarks": "更新至2集", "vod_year": "2026",
            "vod_play_url": "第1集$https://x/share/1#$$$第1集$https://x/1.m3u8#第2集$https://x/2.m3u8"
        }]});
        let page = parse_cms_list("a:b", 1, &json);
        assert_eq!(page.items[0].id, "site:a:b:12");
        assert_eq!(page.items[0].author, "更新至2集 · 2026");
        assert_eq!(page.next_cursor.as_deref(), Some("2"));
        let eps = parse_cms_episodes(&json["list"][0]);
        assert_eq!((eps.len(), eps[1].id.as_str()), (2, "https://x/2.m3u8"));
    }
}
