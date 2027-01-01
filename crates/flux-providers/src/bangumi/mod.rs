//! Bangumi (bgm.tv): which anime airs on which day, what people think of it and what it is about.
//! It has no videos: the app looks for those on the other platforms.

mod places;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use serde_json::Value;
use tokio::sync::Mutex;

pub use places::{Place, PlaceIndex, Places};

use crate::json::{encode, first_text, list, number, now_ms, text};

const API: &str = "https://api.bgm.tv";
const ROUTE: RoutePolicy = RoutePolicy::Direct;
const PAGE: u32 = 24;

pub struct BangumiProvider {
    router: Arc<NetworkRouter>,
    /// The week's list, which changes once a day.
    week: Mutex<Option<(Instant, Arc<Value>)>>,
}

/// Bangumi asks programs to say who they are.
fn options() -> RequestOptions {
    let headers = [("User-Agent".to_string(), "fluxplay/0.2 (desktop video player)".to_string())].into();
    RequestOptions { headers, timeout: Duration::from_secs(15), ..Default::default() }
}

/// The cover at 400 points; the common one is only 150 wide.
fn picture(v: &Value) -> String {
    let url = first_text(v, &["/images/common", "/images/large"]).replacen("http://", "https://", 1);
    url.replacen("bgm.tv/pic/cover/c/", "bgm.tv/r/400/pic/cover/l/", 1)
}

/// Without the original text that often follows the translation, and one empty line at most.
fn summary(told: &str) -> String {
    let told = told.replace("\r\n", "\n");
    let told = ["[简介原文]", "［简介原文］", "【简介原文】"].iter().find_map(|m| told.split_once(m)).map(|(t, _)| t.to_string()).filter(|t| !t.trim().is_empty()).unwrap_or(told);
    let mut lines: Vec<&str> = told.lines().map(str::trim).collect();
    lines.dedup_by(|a, b| a.is_empty() && b.is_empty());
    lines.join("\n").trim().to_string()
}

fn parse_subject(v: &Value) -> Option<MediaItem> {
    let id = text(v, "/id");
    let title = first_text(v, &["/name_cn", "/name"]);
    if id.is_empty() || title.is_empty() {
        return None;
    }
    let score = v.pointer("/rating/score").and_then(Value::as_f64).unwrap_or(0.0);
    let date = first_text(v, &["/date", "/air_date"]);
    Some(MediaItem {
        id,
        platform: PlatformId::Bangumi,
        title,
        author: if date.starts_with("0000") { String::new() } else { date },
        author_id: String::new(),
        cover_url: picture(v),
        duration_secs: 0,
        like_count: 0,
        comment_count: 0,
        tags: if score > 0.0 { vec![format!("{score:.1} 分")] } else { vec![] },
        episode_count: None,
    })
}

fn parse_detail(v: &Value) -> FluxResult<MediaDetail> {
    let item = parse_subject(v).ok_or_else(|| FluxError::NotFound("Bangumi 上没有这部作品".to_string()))?;
    let mut extra = HashMap::new();
    let mut add = |key: &str, value: String| {
        if !value.is_empty() && value != "0" {
            extra.insert(key.to_string(), value);
        }
    };
    let told = |key: &str| {
        let found = list(v, "/infobox").iter().find(|i| text(i, "/key") == key);
        found.map(|i| text(i, "/value")).unwrap_or_default()
    };
    // Other names, which some platforms list it by.
    let names = list(v, "/infobox").iter().find(|i| text(i, "/key") == "别名");
    let names: Vec<String> = names.map(|i| list(i, "/value").iter().map(|n| text(n, "/v")).filter(|n| !n.is_empty()).collect()).unwrap_or_default();
    add("original", text(v, "/name"));
    add("names", names.join("\n"));
    add("score", item.tags.first().cloned().unwrap_or_default());
    add("votes", text(v, "/rating/total"));
    add("rank", text(v, "/rating/rank"));
    add("kind", text(v, "/platform"));
    add("episodes", first_text(v, &["/eps", "/total_episodes"]));
    add("date", text(v, "/date"));
    add("weekday", told("放送星期"));
    add("director", told("导演"));
    add("studio", told("动画制作"));
    add("origin", told("原作"));
    add("tags", list(v, "/tags").iter().take(8).map(|t| text(t, "/name")).collect::<Vec<_>>().join("\n"));
    add("url", format!("https://bgm.tv/subject/{}", item.id));
    Ok(MediaDetail { description: summary(&text(v, "/summary")), item, publish_time: None, chapters: vec![], extra })
}

/// The year it is.
fn this_year() -> u64 {
    1970 + now_ms() / 31_556_952_000
}

impl BangumiProvider {
    pub fn new(router: Arc<NetworkRouter>) -> Self {
        Self { router, week: Mutex::new(None) }
    }

    async fn get(&self, path: &str) -> FluxResult<Value> {
        self.router.get_json(ROUTE, &format!("{API}{path}"), &options()).await
    }

    async fn week(&self) -> FluxResult<Arc<Value>> {
        let mut kept = self.week.lock().await;
        if let Some((_, week)) = kept.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(3600)) {
            return Ok(week.clone());
        }
        let week = Arc::new(self.get("/calendar").await?);
        *kept = Some((Instant::now(), week.clone()));
        Ok(week)
    }
}

fn paged(json: &Value, from: u32) -> FluxResult<FeedPage> {
    if json.get("data").is_none() {
        let why = first_text(json, &["/description", "/title"]);
        return Err(FluxError::Network(format!("Bangumi 没有给出列表{}{why}", if why.is_empty() { "" } else { "：" })));
    }
    let all = list(json, "/data");
    let to = from + all.len() as u32;
    let has_more = !all.is_empty() && u64::from(to) < number(json, "/total");
    Ok(FeedPage { items: all.iter().filter_map(parse_subject).collect(), next_cursor: has_more.then(|| to.to_string()), has_more })
}

#[async_trait]
impl MediaProvider for BangumiProvider {
    fn id(&self) -> PlatformId {
        PlatformId::Bangumi
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities { supports_feed: true, supports_search: true, route_policy: Some(ROUTE), ..Default::default() }
    }

    /// `channel` is a day of the week from `1`, Monday, or `all` for everything, which filters narrow.
    async fn fetch_feed(&self, req: FeedRequest) -> FluxResult<FeedPage> {
        let channel = req.channel.unwrap_or_default();
        if let Some(day) = channel.parse::<u64>().ok().filter(|d| (1..=7).contains(d)) {
            let week = self.week().await?;
            let day = week.as_array().and_then(|w| w.iter().find(|d| number(d, "/weekday/id") == day));
            let mut all: Vec<&Value> = day.map(|d| list(d, "/items").iter().collect()).unwrap_or_default();
            // The most watched first.
            all.sort_by_key(|v| std::cmp::Reverse(number(v, "/collection/doing").max(number(v, "/rating/total"))));
            return Ok(FeedPage { items: all.into_iter().filter_map(parse_subject).collect(), next_cursor: None, has_more: false });
        }
        let from: u32 = req.cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        let mut path = format!("/v0/subjects?type=2&sort={}&limit={PAGE}&offset={from}", encode(chosen(&req.filters, "sort", "rank")));
        for key in ["year", "month", "cat"] {
            let value = chosen(&req.filters, key, "");
            if !value.is_empty() {
                path.push_str(&format!("&{key}={}", encode(value)));
            }
        }
        paged(&self.get(&path).await?, from)
    }

    async fn search(&self, req: SearchRequest) -> FluxResult<FeedPage> {
        let from: u32 = req.cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        let body = serde_json::json!({ "keyword": req.query.trim(), "sort": chosen(&req.filters, "sort", "match"), "filter": { "type": [2] } });
        let url = format!("{API}/v0/search/subjects?limit={PAGE}&offset={from}");
        let resp = self.router.post_json(ROUTE, &url, &body, &options()).await?;
        let json: Value = serde_json::from_slice(&resp.body).map_err(|e| FluxError::ParseError(e.to_string()))?;
        paged(&json, from)
    }

    async fn get_detail(&self, item_id: &str) -> FluxResult<MediaDetail> {
        parse_detail(&self.get(&format!("/v0/subjects/{}", encode(item_id))).await?)
    }

    async fn list_episodes(&self, series_id: &str) -> FluxResult<Vec<EpisodeItem>> {
        let path = |from: usize| format!("/v0/episodes?subject_id={}&type=0&limit=100&offset={from}", encode(series_id));
        let mut json = self.get(&path(0)).await?;
        let mut all = list(&json, "/data").to_vec();
        // Long ones come in pages.
        while !list(&json, "/data").is_empty() && (all.len() as u64) < number(&json, "/total").min(2000) {
            json = self.get(&path(all.len())).await?;
            all.extend_from_slice(list(&json, "/data"));
        }
        let episode = |v: &Value| EpisodeItem {
            id: text(v, "/id"),
            index: number(v, "/sort") as u32,
            title: [text(v, "/airdate"), first_text(v, &["/name_cn", "/name"])].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" "),
            duration_secs: number(v, "/duration_seconds"),
            is_free: false,
        };
        Ok(all.iter().map(episode).collect())
    }

    async fn resolve_playback(&self, _req: PlaybackRequest) -> FluxResult<PlayableSource> {
        Err(FluxError::InvalidArgument("Bangumi 只有资料，没有视频".to_string()))
    }

    async fn fetch_comments(&self, _item_id: &str, _cursor: Option<String>) -> FluxResult<CommentPage> {
        Ok(CommentPage { items: vec![], next_cursor: None, has_more: false })
    }

    async fn fetch_danmaku(&self, _item_id: &str) -> FluxResult<Vec<DanmakuItem>> {
        Ok(vec![])
    }

    async fn list_filters(&self, scope: &str) -> FluxResult<Vec<FilterGroup>> {
        match scope {
            "search" => Ok(vec![FilterGroup::new("sort", "排序", [("match", "最相关"), ("heat", "最热门"), ("score", "评分最高")])]),
            "all" => {
                let any = || std::iter::once((String::new(), "全部".to_string()));
                let years = (1990..=this_year()).rev().map(|y| (y.to_string(), y.to_string()));
                Ok(vec![
                    FilterGroup::new("sort", "排序", [("rank", "排名"), ("date", "最新")]),
                    FilterGroup::new("year", "年份", any().chain(years)),
                    FilterGroup::new("month", "季度", [("", "全部"), ("1", "一月番"), ("4", "四月番"), ("7", "七月番"), ("10", "十月番")]),
                    FilterGroup::new("cat", "类型", [("", "全部"), ("1", "TV"), ("5", "WEB"), ("3", "剧场版"), ("2", "OVA")]),
                ])
            }
            _ => Ok(vec![]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_subject() {
        let v = serde_json::json!({
            "id": 400602, "name": "葬送のフリーレン", "name_cn": "葬送的芙莉莲", "date": "2023-09-29", "platform": "TV", "eps": 28,
            "images": { "common": "http://lain.bgm.tv/pic/cover/c/a.jpg" }, "rating": { "score": 8.93, "rank": 3, "total": 9 },
            "summary": "一\r\n二\r\n\r\n\r\n[简介原文]\r\n三", "tags": [{ "name": "治愈" }],
            "infobox": [{ "key": "放送星期", "value": "星期五" }, { "key": "别名", "value": [{ "v": "Frieren" }] }],
        });
        let d = parse_detail(&v).unwrap();
        assert_eq!((d.item.title.as_str(), d.item.tags[0].as_str(), d.item.cover_url.as_str()), ("葬送的芙莉莲", "8.9 分", "https://lain.bgm.tv/r/400/pic/cover/l/a.jpg"));
        assert_eq!((d.extra["weekday"].as_str(), d.extra["names"].as_str(), d.extra["episodes"].as_str()), ("星期五", "Frieren", "28"));
        assert_eq!(d.description, "一\n二");
        assert!(this_year() >= 2026);
    }

    #[test]
    fn a_refusal_is_no_empty_list() {
        let refused = paged(&serde_json::json!({ "title": "Bad Request", "description": "sort is wrong" }), 0);
        assert!(refused.unwrap_err().to_string().contains("sort is wrong"));
        assert!(paged(&serde_json::json!({ "data": [], "total": 0 }), 0).unwrap().items.is_empty());
    }
}
