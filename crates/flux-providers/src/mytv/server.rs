//! The user's own Jellyfin or Emby server, which answer alike.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use flux_auth::{LocalAuthStore, SecretStore};
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::json::{encode, first_text, list, number, random, text};

/// Starts the id of a title of the server; then its kind, `s`eries, `t`: a season of one, or `m`ovie.
pub const SERVER: &str = "jf:";
/// The feed's channel with its titles.
pub const SERVER_CHANNEL: &str = "jf";
const SECRET: &str = "media_server";
const PAGE: u64 = 48;
const TICKS: u64 = 10_000_000;

/// The password is not kept, only what the server gave for it.
#[derive(Clone, Serialize, Deserialize)]
struct Login {
    url: String,
    name: String,
    user: String,
    token: String,
    device: String,
}

pub struct MediaServer {
    router: Arc<NetworkRouter>,
    auth: Arc<LocalAuthStore>,
}

fn options(device: &str, token: &str) -> RequestOptions {
    let mut who = format!("MediaBrowser Client=\"FluxPlay\", Device=\"Mac\", DeviceId=\"{device}\", Version=\"1.0\"");
    if !token.is_empty() {
        who.push_str(&format!(", Token=\"{token}\""));
    }
    // Emby reads the second, new versions of Jellyfin the first.
    let headers = HashMap::from([("Authorization".to_string(), who.clone()), ("X-Emby-Authorization".to_string(), who)]);
    RequestOptions { headers, timeout: Duration::from_secs(15), max_retries: 1 }
}

/// What this app plays itself; the server turns the rest into it.
fn profile() -> Value {
    json!({ "DeviceProfile": {
        "MaxStreamingBitrate": 120_000_000,
        "DirectPlayProfiles": [{ "Container": "mp4,m4v,mov", "Type": "Video", "VideoCodec": "h264,hevc", "AudioCodec": "aac,mp3,ac3,eac3,alac" }],
        "TranscodingProfiles": [{ "Container": "ts", "Type": "Video", "VideoCodec": "h264", "AudioCodec": "aac", "Protocol": "hls", "Context": "Streaming", "MaxAudioChannels": "2" }],
        "SubtitleProfiles": [{ "Format": "vtt", "Method": "External" }],
    } })
}

fn parse_title(url: &str, v: &Value) -> Option<MediaItem> {
    let kind = match text(v, "/Type").as_str() {
        "Series" => "s",
        "Movie" => "m",
        _ => return None,
    };
    let (id, title) = (text(v, "/Id"), text(v, "/Name"));
    let picture = text(v, "/ImageTags/Primary");
    let score = v.pointer("/CommunityRating").and_then(Value::as_f64).map(|s| format!("{s:.1} 分"));
    (!id.is_empty() && !title.is_empty()).then(|| MediaItem {
        cover_url: if picture.is_empty() { String::new() } else { format!("{url}/Items/{id}/Images/Primary?maxWidth=480&tag={picture}") },
        id: format!("{SERVER}{kind}:{id}"),
        platform: PlatformId::MyTv,
        title,
        author: [text(v, "/ProductionYear"), if kind == "m" { "电影".to_string() } else { "剧集".to_string() }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "),
        author_id: String::new(),
        duration_secs: number(v, "/RunTimeTicks") / TICKS,
        like_count: 0,
        comment_count: 0,
        tags: score.into_iter().collect(),
        episode_count: None,
    })
}

/// In the order they air, the specials last. Those of one season keep its own numbers.
fn parse_episodes(json: &Value) -> Vec<EpisodeItem> {
    let mut all: Vec<&Value> = list(json, "/Items").iter().filter(|e| text(e, "/LocationType") != "Virtual").collect();
    let season = |e: &Value| number(e, "/ParentIndexNumber");
    all.sort_by_key(|e| (season(e) == 0, season(e), number(e, "/IndexNumber")));
    let one = all.iter().all(|e| season(e) == season(all[0]) && number(e, "/IndexNumber") > 0);
    let episode = |(i, e): (usize, &&Value)| {
        let (at, name) = (number(e, "/IndexNumber"), text(e, "/Name"));
        let place = match season(e) {
            0 => "特别篇".to_string(),
            _ if one => format!("第 {at} 集"),
            s => format!("第 {s} 季 第 {at} 集"),
        };
        EpisodeItem {
            id: text(e, "/Id"),
            index: if one { at as u32 } else { i as u32 + 1 },
            title: format!("{place} · {name}"),
            duration_secs: number(e, "/RunTimeTicks") / TICKS,
            is_free: true,
        }
    };
    all.iter().enumerate().map(episode).collect()
}

fn parse_playback(url: &str, token: &str, id: &str, json: &Value) -> FluxResult<PlayableSource> {
    let source = json.pointer("/MediaSources/0").ok_or_else(|| FluxError::NotFound("媒体服务器没有给出这个视频的文件".to_string()))?;
    let direct = source.pointer("/SupportsDirectPlay").and_then(Value::as_bool).unwrap_or(false);
    let turned = text(source, "/TranscodingUrl");
    let (address, mime) = if direct || turned.is_empty() {
        (format!("{url}/Videos/{id}/stream?static=true&mediaSourceId={}", encode(&text(source, "/Id"))), "video/mp4")
    } else {
        (format!("{url}{turned}"), "application/vnd.apple.mpegurl")
    };
    let subtitles = list(source, "/MediaStreams").iter().filter(|s| text(s, "/Type") == "Subtitle").filter_map(|s| {
        let at = Some(text(s, "/DeliveryUrl")).filter(|u| !u.is_empty())?;
        let lang = match text(s, "/Language").as_str() {
            "chi" | "zho" | "chs" | "cht" => "zh".to_string(),
            "jpn" => "ja".to_string(),
            "eng" => "en".to_string(),
            other => other.to_string(),
        };
        let at = if at.starts_with("http") { at } else { format!("{url}{at}") };
        Some(SubtitleTrack { lang, label: first_text(s, &["/DisplayTitle", "/Title", "/Language"]), format: "vtt".to_string(), url: Some(at), content: None })
    });
    Ok(PlayableSource {
        urls: vec![address],
        audio_urls: vec![],
        headers: HashMap::from([("X-Emby-Token".to_string(), token.to_string()), ("Authorization".to_string(), format!("MediaBrowser Token=\"{token}\""))]),
        route_policy: RoutePolicy::Direct,
        mime_type: mime.to_string(),
        quality_label: if mime == "video/mp4" { "原画".to_string() } else { "服务器转码".to_string() },
        drm: None,
        subtitles: subtitles.collect(),
        tracks: vec![],
        qualities: vec![],
    })
}

impl MediaServer {
    pub fn new(router: Arc<NetworkRouter>, auth: Arc<LocalAuthStore>) -> Self {
        Self { router, auth }
    }

    fn login(&self) -> FluxResult<Login> {
        let kept = self.auth.get(SECRET)?.and_then(|raw| serde_json::from_str(&raw).ok());
        kept.ok_or_else(|| FluxError::AuthRequired("还没有连接媒体服务器".to_string()))
    }

    /// What the server calls itself; `None` when none is connected.
    pub fn name(&self) -> Option<String> {
        self.login().ok().map(|l| l.name)
    }

    pub fn forget(&self) -> FluxResult<()> {
        self.auth.delete(SECRET)
    }

    /// Signs in and keeps the server: its name.
    pub async fn connect(&self, url: &str, user: &str, password: &str) -> FluxResult<String> {
        let url = url.trim().trim_end_matches('/').trim_end_matches("/web/index.html").trim_end_matches("/web").to_string();
        let info: Value = self.router.get_json(RoutePolicy::Direct, &format!("{url}/System/Info/Public"), &options("fluxplay", "")).await
            .map_err(|_| FluxError::InvalidArgument("这个地址没有 Jellyfin 或 Emby 在回应，请检查地址和端口".to_string()))?;
        let device = format!("fluxplay-{:016x}", random());
        let body = json!({ "Username": user, "Pw": password });
        let answer = self.router.post_json(RoutePolicy::Direct, &format!("{url}/Users/AuthenticateByName"), &body, &options(&device, "")).await?;
        if answer.status == 401 || answer.status == 403 {
            return Err(FluxError::AuthRequired("用户名或密码不对".to_string()));
        }
        let json: Value = serde_json::from_slice(&answer.body).map_err(|_| FluxError::Network(format!("媒体服务器返回 HTTP {}", answer.status)))?;
        let login = Login {
            name: Some(text(&info, "/ServerName")).filter(|n| !n.is_empty()).unwrap_or_else(|| "媒体服务器".to_string()),
            user: text(&json, "/User/Id"),
            token: text(&json, "/AccessToken"),
            url,
            device,
        };
        if login.token.is_empty() || login.user.is_empty() {
            return Err(FluxError::AuthRequired("媒体服务器没有让登录".to_string()));
        }
        self.auth.set(SECRET, &serde_json::to_string(&login).map_err(|e| FluxError::Internal(e.to_string()))?)?;
        Ok(login.name)
    }

    async fn get(&self, login: &Login, path: &str) -> FluxResult<Value> {
        let answer = self.router.get_response(RoutePolicy::Direct, &format!("{}{path}", login.url), &options(&login.device, &login.token)).await?;
        match answer.status {
            200..=299 => serde_json::from_slice(&answer.body).map_err(|e| FluxError::ParseError(e.to_string())),
            401 => Err(FluxError::AuthRequired("媒体服务器的登录失效了，请重新连接".to_string())),
            404 => Err(FluxError::NotFound("媒体服务器上没有这个内容".to_string())),
            code => Err(FluxError::Network(format!("媒体服务器返回 HTTP {code}"))),
        }
    }

    pub async fn feed(&self, filters: &Filters, cursor: Option<String>) -> FluxResult<FeedPage> {
        let login = self.login()?;
        let from: u64 = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        let order = match chosen(filters, "sort", "new") {
            "name" => "SortBy=SortName&SortOrder=Ascending",
            "score" => "SortBy=CommunityRating&SortOrder=Descending",
            _ => "SortBy=DateCreated&SortOrder=Descending",
        };
        let mut path = format!("/Users/{}/Items?Recursive=true&IncludeItemTypes=Series,Movie&{order}&StartIndex={from}&Limit={PAGE}", login.user);
        let view = chosen(filters, "view", "");
        if !view.is_empty() {
            path.push_str(&format!("&ParentId={}", encode(view)));
        }
        let json = self.get(&login, &path).await?;
        let to = from + list(&json, "/Items").len() as u64;
        let has_more = to > from && to < number(&json, "/TotalRecordCount");
        let items = list(&json, "/Items").iter().filter_map(|v| parse_title(&login.url, v)).collect();
        Ok(FeedPage { items, next_cursor: has_more.then(|| to.to_string()), has_more })
    }

    pub async fn filters(&self) -> FluxResult<Vec<FilterGroup>> {
        let login = self.login()?;
        let json = self.get(&login, &format!("/Users/{}/Views", login.user)).await?;
        let views = list(&json, "/Items").iter().filter(|v| ["movies", "tvshows", "", "mixed"].contains(&text(v, "/CollectionType").as_str()));
        let views = std::iter::once((String::new(), "全部".to_string())).chain(views.map(|v| (text(v, "/Id"), text(v, "/Name"))));
        Ok(vec![
            FilterGroup::new("view", "媒体库", views),
            FilterGroup::new("sort", "排序", [("new", "最近添加"), ("name", "名称"), ("score", "评分")]),
        ])
    }

    /// A series with several seasons comes as each of them, as anime are listed.
    pub async fn search(&self, words: &str) -> FluxResult<Vec<MediaItem>> {
        let login = self.login()?;
        let path = format!("/Users/{}/Items?Recursive=true&IncludeItemTypes=Series,Movie&Limit=24&SearchTerm={}", login.user, encode(words));
        let json = self.get(&login, &path).await?;
        let titles: Vec<MediaItem> = list(&json, "/Items").iter().filter_map(|v| parse_title(&login.url, v)).collect();
        let whole = titles.into_iter().map(|t| async {
            let Some(id) = t.id.strip_prefix("jf:s:") else { return vec![t] };
            let Ok(json) = self.get(&login, &format!("/Shows/{id}/Seasons?UserId={}", login.user)).await else { return vec![t] };
            let seasons: Vec<_> = list(&json, "/Items").iter().filter(|s| number(s, "/IndexNumber") > 0).collect();
            if seasons.len() < 2 {
                return vec![t];
            }
            let season = |s: &&Value| MediaItem {
                id: format!("{SERVER}t:{id}:{}", text(s, "/Id")),
                title: format!("{} 第{}季", t.title, number(s, "/IndexNumber")),
                ..t.clone()
            };
            seasons.iter().map(season).collect()
        });
        Ok(futures_util::future::join_all(whole).await.into_iter().flatten().collect())
    }

    pub async fn detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        let login = self.login()?;
        let id = item_id.split(':').nth(2).unwrap_or_default();
        let json = self.get(&login, &format!("/Users/{}/Items/{}", login.user, encode(id))).await?;
        let mut item = parse_title(&login.url, &json).ok_or_else(|| FluxError::NotFound("媒体服务器上没有这个内容".to_string()))?;
        item.id = item_id.to_string();
        Ok(MediaDetail { item, description: text(&json, "/Overview"), publish_time: None, chapters: vec![], extra: HashMap::new() })
    }

    pub async fn episodes(&self, item_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        let mut parts = item_id.split(':').skip(1);
        let (kind, id, season) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next());
        if kind == "m" {
            return Ok(vec![]);
        }
        let login = self.login()?;
        let season = season.map(|s| format!("&SeasonId={}", encode(s))).unwrap_or_default();
        Ok(parse_episodes(&self.get(&login, &format!("/Shows/{}/Episodes?UserId={}{season}", encode(id), login.user)).await?))
    }

    pub async fn playback(&self, req: &PlaybackRequest) -> FluxResult<PlayableSource> {
        let login = self.login()?;
        let id = match req.episode_id.clone().filter(|e| !e.is_empty()) {
            Some(id) => id,
            None if req.item_id.starts_with("jf:m:") => req.item_id["jf:m:".len()..].to_string(),
            None => self.episodes(&req.item_id).await?.into_iter().next().map(|e| e.id).ok_or_else(|| FluxError::NotFound("这部剧还没有剧集".to_string()))?,
        };
        let url = format!("{}/Items/{}/PlaybackInfo?UserId={}", login.url, encode(&id), login.user);
        let answer = self.router.post_json(RoutePolicy::Direct, &url, &profile(), &options(&login.device, &login.token)).await?;
        let json: Value = serde_json::from_slice(&answer.body).map_err(|_| FluxError::Network(format!("媒体服务器返回 HTTP {}", answer.status)))?;
        parse_playback(&login.url, &login.token, &id, &json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_titles_and_episodes() {
        let it = parse_title("http://h", &json!({ "Type": "Series", "Id": "a", "Name": "番", "ProductionYear": 2023, "CommunityRating": 8.94, "ImageTags": { "Primary": "t" } })).unwrap();
        assert_eq!((it.id.as_str(), it.author.as_str(), it.tags[0].as_str()), ("jf:s:a", "2023 · 剧集", "8.9 分"));
        assert_eq!(it.cover_url, "http://h/Items/a/Images/Primary?maxWidth=480&tag=t");
        assert!(parse_title("", &json!({ "Type": "Folder", "Id": "a", "Name": "b" })).is_none());
        let e = |s: u32, n: u32| json!({ "Id": format!("{s}-{n}"), "Name": "名", "IndexNumber": n, "ParentIndexNumber": s });
        let all = parse_episodes(&json!({ "Items": [e(0, 1), e(2, 1), e(1, 2), e(1, 1)] }));
        assert_eq!(all.iter().map(|e| (e.id.as_str(), e.index)).collect::<Vec<_>>(), [("1-1", 1), ("1-2", 2), ("2-1", 3), ("0-1", 4)]);
        // The first one is missing on the server: the others keep their numbers.
        let one = parse_episodes(&json!({ "Items": [e(1, 3), e(1, 2)] }));
        assert_eq!(one.iter().map(|e| e.index).collect::<Vec<_>>(), [2, 3]);
        assert!(parse_episodes(&json!({})).is_empty());
    }

    #[test]
    fn plays_the_file_or_what_the_server_turns_it_into() {
        let of = |v: Value| parse_playback("http://h", "k", "e", &json!({ "MediaSources": [v] })).unwrap();
        let file = of(json!({ "Id": "m", "SupportsDirectPlay": true, "TranscodingUrl": "/x" }));
        assert_eq!(file.urls, ["http://h/Videos/e/stream?static=true&mediaSourceId=m"]);
        let turned = of(json!({ "Id": "m", "SupportsDirectPlay": false, "TranscodingUrl": "/v/master.m3u8?a=1", "MediaStreams": [{ "Type": "Subtitle", "Language": "chi", "DisplayTitle": "简中", "DeliveryUrl": "/s.vtt" }] }));
        assert_eq!((turned.urls[0].as_str(), turned.mime_type.as_str()), ("http://h/v/master.m3u8?a=1", "application/vnd.apple.mpegurl"));
        assert_eq!((turned.subtitles[0].lang.as_str(), turned.subtitles[0].url.as_deref()), ("zh", Some("http://h/s.vtt")));
    }
}
