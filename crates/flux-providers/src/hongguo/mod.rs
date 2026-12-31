//! 红果短剧 as its website shows it: lists, details, comments and danmaku are in its pages and
//! open APIs. The first episode is an open 360P file; the site's own player has it in 720P, and the
//! next few episodes, whose open files are previews of ten seconds.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use flux_core::*;
use flux_auth::LocalAuthStore;
use flux_net::{NetworkRouter, RequestOptions};
use futures_util::future::join_all;
use serde_json::Value;

use crate::accounts::signed_in;
use crate::json::{count, embedded, encode, first_text, list, number, text};

const SITE: &str = "https://hongguoduanju.com/";
const HOT: &str = "rank/hot-drama";
/// The kinds of the hot list.
const HOT_KINDS: [(&str, &str); 4] =
    [(HOT, "全部"), ("rank/hot-real-drama", "真人剧"), ("rank/hot-comic-drama", "漫剧"), ("rank/hot-ai-drama", "AI 剧")];
/// The genres of `category/…`; some kinds lack a few.
const GENRES: [(&str, &str); 27] = [
    ("", "全部"), ("romance", "爱情"), ("urban", "都市"), ("costume", "古装"), ("period", "年代"), ("comeback", "逆袭"),
    ("cute-kids", "萌宝"), ("family", "家庭"), ("clan", "家族"), ("fantasy", "玄幻"), ("wonder", "奇幻"),
    ("magic-fantasy", "魔幻"), ("supernatural", "志怪"), ("suspense", "悬疑"), ("thriller", "惊悚"), ("horror", "恐怖"),
    ("comedy", "喜剧"), ("drama", "剧情"), ("youth", "青春"), ("growth", "成长"), ("legend", "传奇"), ("action", "动作"),
    ("adventure", "冒险"), ("war", "战争"), ("disaster", "灾难"), ("sci-fi", "科幻"), ("variety", "综艺"),
];
/// The danmaku of an episode come by the minute; episodes are a few minutes long.
const DANMAKU_MINUTES: u64 = 5;
/// The quality that is the site's own player.
const WEB: &str = "web";

pub struct HongguoProvider {
    router: Arc<NetworkRouter>,
    auth: Arc<LocalAuthStore>,
    series_cache: RwLock<HashMap<String, (Instant, Value)>>,
}

impl HongguoProvider {
    pub fn new(router: Arc<NetworkRouter>, auth: Arc<LocalAuthStore>) -> Self {
        Self { router, auth, series_cache: RwLock::new(HashMap::new()) }
    }

    /// The data a page was made from: what its route loaded.
    async fn page(&self, path: &str) -> FluxResult<Value> {
        let headers = signed_in(&self.auth, "hongguo");
        let options = RequestOptions { headers, ..Default::default() };
        let page = self.router.get_text(RoutePolicy::Direct, &format!("{SITE}{path}"), &options).await?;
        let data = embedded(&page, "_ROUTER_DATA");
        let data = data.as_ref().and_then(|d| d.get("loaderData")?.as_object());
        data.and_then(|routes| routes.values().filter(|v| v.is_object()).max_by_key(|v| v.as_object().map_or(0, |o| o.len())))
            .cloned()
            .ok_or_else(|| FluxError::ParseError("红果网页的内容变了，读不出来".to_string()))
    }

    async fn api(&self, path: &str) -> FluxResult<Value> {
        let headers = HashMap::from([("Referer".to_string(), SITE.to_string())]);
        let options = RequestOptions { headers, ..Default::default() };
        self.router.get_json(RoutePolicy::Direct, &format!("{SITE}api/{path}"), &options).await
    }

    async fn series(&self, id: &str) -> FluxResult<Value> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(FluxError::InvalidArgument(format!("不是红果短剧的编号：{id}")));
        }
        if let Ok(cache) = self.series_cache.read() {
            if let Some((at, val)) = cache.get(id) {
                if at.elapsed() < Duration::from_secs(300) {
                    return Ok(val.clone());
                }
            }
        }
        let missing = || FluxError::NotFound("红果的网页版没有这部短剧".to_string());
        let page = match self.page(&format!("detail?series_id={id}")).await {
            Err(FluxError::Network(why)) if why.starts_with("HTTP 404") => return Err(missing()),
            page => page?,
        };
        match page.get("seriesDetail").filter(|s| !text(s, "/series_id").is_empty()) {
            Some(_) => {
                if let Ok(mut cache) = self.series_cache.write() {
                    if cache.len() > 64 {
                        cache.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(300));
                    }
                    cache.insert(id.to_string(), (Instant::now(), page.clone()));
                }
                Ok(page)
            }
            None => Err(missing()),
        }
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
            supports_download: true,
            supports_login: false,
            route_policy: Some(RoutePolicy::Direct),
        }
    }

    /// `channel` is the path of a list on the site, such as `rank/new-drama` or `category/real-drama`.
    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage> {
        let mut path = req.channel.unwrap_or_else(|| HOT.to_string());
        if path == HOT {
            path = chosen(&req.filters, "kind", HOT).to_string();
        }
        let genre = chosen(&req.filters, "genre", "");
        if path.starts_with("category/") && !genre.is_empty() {
            path = format!("{path}/{genre}");
        }
        let at: u64 = req.cursor.and_then(|c| c.parse().ok()).unwrap_or(1);
        Ok(parse_list(&self.page(&format!("{path}?page={at}")).await?, at))
    }

    /// The series the site suggests for the words, about ten; its full search is behind a captcha.
    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage> {
        let url = format!("{SITE}incent_resource/suggestion?app_id=8662&query={}&count=10", encode(req.query.trim()));
        let json: Value = self.router.get_json(RoutePolicy::Direct, &url, &RequestOptions::default()).await?;
        let found = join_all(parse_suggestions(&json).into_iter().map(|item| async move {
            if !item.cover_url.is_empty() {
                return Some(item);
            }
            // Only its name was told; the rest is in its page.
            match self.series(&item.id).await {
                Ok(page) => page.get("seriesDetail").and_then(parse_series).map(|full| also_named(full, &item.title)),
                Err(FluxError::NotFound(_)) => None,
                Err(_) => Some(item),
            }
        }))
        .await;
        Ok(FeedPage { items: found.into_iter().flatten().collect(), next_cursor: None, has_more: false })
    }

    async fn list_filters(&self, scope: &str) -> FluxResult<Vec<FilterGroup>> {
        Ok(if scope.is_empty() || scope == HOT {
            vec![FilterGroup::new("kind", "类型", HOT_KINDS)]
        } else if scope.starts_with("category/") {
            let real = scope.ends_with("real-drama");
            let absent = if real { "magic-fantasy" } else { "comeback" };
            vec![FilterGroup::new("genre", "题材", GENRES.into_iter().filter(|(id, _)| *id != absent))]
        } else {
            vec![]
        })
    }

    /// The names of the series the site suggests; for no words, of those most searched for.
    async fn suggest(&self, query: &str) -> FluxResult<Vec<String>> {
        if query.trim().is_empty() {
            let page = self.page("rank/hot-search-drama?page=1").await?;
            return Ok(parse_list(&page, 1).items.into_iter().take(10).map(|i| i.title).collect());
        }
        let url = format!("{SITE}incent_resource/suggestion?app_id=8662&query={}&count=10", encode(query.trim()));
        let json: Value = self.router.get_json(RoutePolicy::Direct, &url, &RequestOptions::default()).await?;
        let mut names: Vec<String> = list(&json, "/suggest_list").iter().map(|s| text(s, "/name")).collect();
        names.dedup();
        Ok(names)
    }

    /// Others of its first genre.
    async fn fetch_related(&self, item_id: &str, cursor: Option<String>) -> FluxResult<FeedPage> {
        // The cursor is the list and its page, so that only the first page needs the series.
        let (path, at) = match cursor.as_deref().and_then(|c| c.split_once('#')) {
            Some((path, at)) => (path.to_string(), at.parse().unwrap_or(1)),
            None => (text(&self.series(item_id).await?, "/categoryLinks/0/href"), 1),
        };
        let path = path.trim_start_matches('/');
        if path.is_empty() {
            return Ok(FeedPage { items: vec![], next_cursor: None, has_more: false });
        }
        let mut found = parse_list(&self.page(&format!("{path}?page={at}")).await?, at);
        found.items.retain(|i| i.id != item_id);
        found.next_cursor = found.next_cursor.map(|next| format!("{path}#{next}"));
        Ok(found)
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        parse_detail(&self.series(item_id).await?)
    }

    async fn list_episodes(&self, series_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        Ok(parse_episodes(&self.series(series_id).await?))
    }

    /// The open file of an episode that has all of it, else the page of the site's player (`text/html`).
    async fn resolve_playback(&self, req: PlaybackRequest) -> FluxResult<PlayableSource> {
        let episode = match req.episode_id {
            Some(id) => id,
            None => {
                let first = self.list_episodes(&req.item_id).await?.into_iter().next();
                first.ok_or_else(|| FluxError::NotFound("这部短剧在网页版不能播放".to_string()))?.id
            }
        };
        let url = format!("{SITE}player/{episode}");
        let page = PlayableSource::page(url.clone(), RoutePolicy::Direct);
        // Without the page's text the site's player still has its chance.
        let Ok(told) = self.router.get_text(RoutePolicy::Direct, &url, &RequestOptions::default()).await else {
            return Ok(page);
        };
        let Some(file) = open_file(&told, &episode) else { return Ok(page) };
        let quality = |id: &str, label: &str| QualityOption { id: id.to_string(), label: label.to_string(), locked: false };
        let qualities = vec![quality(WEB, "720P 网页"), quality("360", "360P")];
        if req.quality.as_deref() == Some(WEB) {
            return Ok(PlayableSource { quality_label: "720P 网页".to_string(), qualities, ..page });
        }
        Ok(PlayableSource {
            urls: vec![file],
            mime_type: "video/mp4".to_string(),
            quality_label: "360P".to_string(),
            qualities,
            ..page
        })
    }

    async fn fetch_comments(&self, item_id: &str, cursor: Option<String>) -> FluxResult<CommentPage> {
        let offset = cursor.unwrap_or_else(|| "0".to_string());
        let path = format!("pc/comments?series_id={item_id}&group_id={item_id}&scope=series&offset={offset}&count=20");
        Ok(parse_comments(&self.api(&path).await?))
    }

    /// `item_id` is an episode's.
    async fn fetch_danmaku(&self, item_id: &str) -> FluxResult<Vec<DanmakuItem>> {
        let Some((series, episode)) = item_id.split_once('/') else {
            return Ok(vec![]);
        };
        let minutes = join_all((0..DANMAKU_MINUTES).map(|m| {
            let (from, to) = (m * 60, m * 60 + 60);
            let path = format!(
                "pc/danmaku?series_id={series}&item_id={episode}&start_time={from}&end_time={to}&video_duration={}&count=50&offset=0",
                DANMAKU_MINUTES * 60
            );
            async move { self.api(&path).await }
        }))
        .await;
        let mut all: Vec<DanmakuItem> = minutes.iter().flatten().flat_map(parse_danmaku).collect();
        all.sort_by_key(|d| d.time_ms);
        all.dedup_by(|a, b| a.time_ms == b.time_ms && a.text == b.text);
        Ok(all)
    }
}

/// The file a player's page names as its video: only an episode that is open to its end has one there.
fn open_file(page: &str, episode: &str) -> Option<String> {
    let (_, video) = episode.split_once('/')?;
    let file = format!("{SITE}video/public/{video}/360p.mp4");
    page.contains(&format!("property=\"og:video\" content=\"{file}\"")).then_some(file)
}

/// Some series are found by a name they no longer have.
fn also_named(mut item: MediaItem, name: &str) -> MediaItem {
    if item.title != name {
        item.author = format!("又名 {name} · {}", item.author);
    }
    item
}

/// The series among the suggestions, each once; some have only a name and an id.
fn parse_suggestions(json: &Value) -> Vec<MediaItem> {
    let mut found: Vec<MediaItem> = Vec::new();
    for s in list(json, "/suggest_list") {
        let (id, title) = (text(s, "/keyword"), text(s, "/name"));
        let named = serde_json::json!({ "series_id": id, "title": title });
        let item = s.get("video_data").and_then(parse_series).or_else(|| parse_series(&named));
        // A suggestion of words has the words where a series has its id.
        let item = item.filter(|i| i.id.len() > 10 && i.id.bytes().all(|b| b.is_ascii_digit()));
        found.extend(item.filter(|i| found.iter().all(|f| f.id != i.id)));
    }
    found
}

fn parse_list(page: &Value, at: u64) -> FeedPage {
    let mut found = Vec::new();
    for key in ["/content/rankList", "/rankList", "/recommendList", "/content/recommendList"] {
        found.extend(list(page, key).iter().filter_map(parse_series));
    }
    let pages = number(page, "/pagination/totalPages").max(number(page, "/content/pagination/totalPages"));
    let has_more = !found.is_empty() && at < pages;
    FeedPage { items: found, next_cursor: has_more.then(|| (at + 1).to_string()), has_more }
}

/// A series, whose fields each kind of page names its own way.
fn parse_series(v: &Value) -> Option<MediaItem> {
    let id = first_text(v, &["/seriesId", "/series_id"]);
    let title = first_text(v, &["/title", "/series_name", "/series_title", "/name"]);
    if id.is_empty() || title.is_empty() {
        return None;
    }
    let episodes = first_text(v, &["/episodeRightText", "/episode_right_text", "/episodeText"]);
    let digits: String = episodes.chars().filter(char::is_ascii_digit).collect();
    let told = number(v, "/episode_cnt").max(number(v, "/episodeCount")).max(number(v, "/episodeCnt"));
    let episode_count = Some(told).filter(|n| *n > 0).or(digits.parse().ok()).map(|n| n as u32);
    let mut tags: Vec<String> = list(v, "/tags").iter().filter_map(|t| Some(t.as_str()?.to_string())).take(3).collect();
    if tags.is_empty() {
        tags = list(v, "/category_list").iter().map(|c| text(c, "/name")).filter(|n| !n.is_empty()).take(3).collect();
    }
    let heat = first_text(v, &["/heatText", "/heat_text", "/hot_score_data/text"]);
    if !heat.is_empty() {
        tags.insert(0, heat);
    }
    Some(MediaItem {
        id,
        platform: PlatformId::Hongguo,
        title,
        author: tags.join(" · "),
        author_id: String::new(),
        cover_url: first_text(v, &["/cover", "/series_cover", "/seriesCover"]),
        duration_secs: 0,
        like_count: count(&first_text(v, &["/likeText", "/like_text"])),
        comment_count: 0,
        tags,
        episode_count,
    })
}

fn parse_detail(page: &Value) -> FluxResult<MediaDetail> {
    let series = page.get("seriesDetail").unwrap_or(&Value::Null);
    let item = parse_series(series).ok_or_else(|| FluxError::ParseError("红果短剧信息不完整".to_string()))?;
    let (all, open) = (number(series, "/episode_cnt"), number(series, "/accessible_episode_cnt"));
    let mut description = text(series, "/series_intro");
    if open > 0 && open < all {
        description.push_str(&format!("\n\n全 {all} 集。红果网页版不登录可以看前 {open} 集。"));
    }
    let publish_time = Some(number(series, "/first_visible_time") as i64).filter(|t| *t > 0);
    Ok(MediaDetail { item, description, publish_time, chapters: vec![], extra: HashMap::new() })
}

/// The episodes the site opens; `id` is `<series>/<video>`, as in the url of its player.
fn parse_episodes(page: &Value) -> Vec<EpisodeItem> {
    let series = text(page, "/seriesDetail/series_id");
    let episode = |(at, vid): (usize, &str)| EpisodeItem {
        id: format!("{series}/{vid}"),
        index: at as u32 + 1,
        title: format!("第 {} 集", at + 1),
        duration_secs: 0,
        is_free: true,
    };
    let videos = list(page, "/seriesDetail/vid_list").iter().filter_map(Value::as_str);
    videos.enumerate().map(episode).collect()
}

fn parse_comments(json: &Value) -> CommentPage {
    let items = list(json, "/data/items").iter().map(|c| CommentItem {
        id: text(c, "/id"),
        author: text(c, "/user_name"),
        text: text(c, "/content"),
        like_count: number(c, "/digg_count"),
        created_at: number(c, "/create_time") as i64,
        reply_count: number(c, "/reply_count") as u32,
        ..Default::default()
    });
    let has_more = json.pointer("/data/has_more").and_then(Value::as_bool).unwrap_or(false);
    let next_cursor = Some(text(json, "/data/next_offset")).filter(|n| has_more && !n.is_empty());
    CommentPage { items: items.collect(), has_more: next_cursor.is_some(), next_cursor }
}

fn parse_danmaku(json: &Value) -> Vec<DanmakuItem> {
    let item = |d: &Value| DanmakuItem {
        time_ms: number(d, "/offset_time_ms"),
        text: text(d, "/content"),
        color_rgb: 0xFF_FF_FF,
        mode: 1,
        sender: None,
    };
    list(json, "/data/items").iter().map(item).filter(|d| !d.text.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_lists_of_every_kind() {
        let rank = json!({ "content": { "rankList": [
            { "seriesId": "1", "title": "甲", "cover": "c", "heatText": "7860万热度", "tags": ["玄幻"] }, { "title": "没有编号" }
        ] }, "pagination": { "pageNum": 2, "totalPages": 5 } });
        let page = parse_list(&rank, 2);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].author, "7860万热度 · 玄幻");
        assert_eq!(page.next_cursor.as_deref(), Some("3"));
        let category = json!({ "recommendList": [{ "series_id": "2", "series_name": "乙", "episode_right_text": "全104集" }] });
        assert_eq!(parse_list(&category, 1).items[0].episode_count, Some(104));
    }

    #[test]
    fn reads_suggestions_with_and_without_details() {
        let json = json!({ "suggest_list": [
            { "keyword": "7688352674999176254", "name": "甲", "video_data": {} },
            { "keyword": "7702289824606080025", "name": "乙", "video_data": { "series_id": 7702289824606080025u64, "series_title": "乙",
                "series_cover": "c", "episode_cnt": 135, "hot_score_data": { "text": "4308万热度" }, "category_list": [{ "name": "爱情" }] } },
            { "keyword": "7688352674999176254", "name": "甲", "video_data": {} },
            { "keyword": "总裁", "name": "总裁", "video_data": {} }
        ] });
        let found = parse_suggestions(&json);
        assert_eq!(found.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["7688352674999176254", "7702289824606080025"]);
        assert!(found[0].cover_url.is_empty());
        assert_eq!((found[1].author.as_str(), found[1].episode_count), ("4308万热度 · 爱情", Some(135)));
    }

    #[test]
    fn takes_only_the_file_the_page_names() {
        let page = r#"<meta property="og:video" content="https://hongguoduanju.com/video/public/v1_a/360p.mp4"/>"#;
        assert_eq!(open_file(page, "7/v1_a").as_deref(), Some("https://hongguoduanju.com/video/public/v1_a/360p.mp4"));
        assert_eq!(open_file(page, "7/v1_b"), None);
    }

    #[test]
    fn opens_the_episodes_the_site_opens() {
        let page = json!({ "seriesDetail": { "series_id": "7", "series_name": "丙", "episode_cnt": 80,
            "accessible_episode_cnt": 5, "series_intro": "简介", "vid_list": ["v1_a", "v1_b"] } });
        assert_eq!(parse_episodes(&page)[1].id, "7/v1_b");
        assert!(parse_detail(&page).expect("detail").description.contains("前 5 集"));
    }
}
