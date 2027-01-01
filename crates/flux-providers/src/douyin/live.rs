//! 抖音直播 as its web page asks for it, as a visitor.

use std::collections::HashMap;
use std::sync::Arc;

use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions, DEFAULT_UA};
use serde_json::Value;
use tokio::sync::Mutex;

use super::{abogus, VISITORS, register_ttwid};
use crate::json::{encode, first_text, list, number, text};

/// `partition_type` of each id; empty for what the site recommends.
pub const CATEGORIES: [(&str, &str); 17] = [
    ("", "推荐"),
    ("103_4", "游戏"),
    ("1010045_1", "王者荣耀"),
    ("1011032_1", "三角洲行动"),
    ("1010032_1", "和平精英"),
    ("1010014_1", "英雄联盟"),
    ("1010017_1", "无畏契约"),
    ("1010055_1", "金铲铲之战"),
    ("1010037_1", "穿越火线"),
    ("101_4", "聊天"),
    ("102_4", "音乐"),
    ("105_4", "舞蹈"),
    ("104_4", "二次元"),
    ("106_4", "文化"),
    ("107_4", "生活"),
    ("108_4", "运动"),
    ("1010042_1", "火影忍者手游"),
];
const QUERY: &str = "aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN";
/// The page's own check that a browser took its cookie.
const NONCE: &str = "__ac_nonce=064caded4009deafd8b89";
const PAGE: u32 = 15;

pub struct DouyinLive {
    router: Arc<NetworkRouter>,
    ttwid: Mutex<Option<String>>,
}

impl DouyinLive {
    pub fn new(router: Arc<NetworkRouter>) -> Self {
        Self { router, ttwid: Mutex::default() }
    }

    /// The visitor's cookie, a new one in place of `refused`.
    async fn ttwid(&self, refused: Option<&str>) -> Option<String> {
        let mut known = self.ttwid.lock().await;
        if known.is_none() || known.as_deref() == refused {
            *known = register_ttwid(&self.router, VISITORS).await;
        }
        known.clone()
    }

    async fn get(&self, path: &str, query: &str, page: &str) -> FluxResult<Value> {
        let mut refused = None;
        // A cookie it throttles or does not know gets an empty answer or HTTP 444: once more with a new one.
        for _ in 0..2 {
            let ttwid = self.ttwid(refused.as_deref()).await;
            let query = format!("{QUERY}&{query}");
            let url = format!(
                "https://live.douyin.com{path}?{query}&a_bogus={}",
                encode(&abogus::sign(&query, DEFAULT_UA))
            );
            let cookie = ttwid.as_ref().map_or(NONCE.to_string(), |t| format!("ttwid={t}; {NONCE}"));
            let headers = HashMap::from([
                ("Referer".to_string(), format!("https://live.douyin.com/{page}")),
                ("Cookie".to_string(), cookie),
            ]);
            let options = RequestOptions { headers, ..Default::default() };
            let answer = self.router.get_response(RoutePolicy::Direct, &url, &options).await?;
            if answer.status == 200 && !answer.body.trim_ascii().is_empty() {
                return serde_json::from_slice(&answer.body)
                    .map_err(|e| FluxError::ParseError(format!("抖音直播：{e}")));
            }
            refused = ttwid;
        }
        Err(FluxError::AntiBotChallenge("抖音直播暂时拒绝了访问，过几分钟再试".to_string()))
    }

    pub async fn rooms(&self, category: &str, page: u32) -> FluxResult<Vec<LiveRoom>> {
        let Some((id, kind)) = category.split_once('_') else {
            let query = "need_map=1&is_draw=1&inner_from_drawer=0&enter_source=web_homepage_hot_web_live_card&source_key=web_homepage_hot_web_live_card";
            let json = self.get("/webcast/feed/", query, "").await?;
            return Ok(list(&json, "/data").iter().filter_map(|r| parse_room(r.get("data")?, "")).collect());
        };
        let offset = (page.max(1) - 1) * PAGE;
        let query = format!("count={PAGE}&offset={offset}&partition={id}&partition_type={kind}&req_from=2");
        let json =
            self.get("/webcast/web/partition/detail/room/v2/", &query, &format!("categorynew/{kind}_{id}")).await?;
        Ok(parse_rooms(&json))
    }

    /// `quality`: one of those a room has, empty for the best.
    pub async fn stream(&self, room_id: &str, quality: &str) -> FluxResult<LiveStreamSource> {
        let query = format!(
            "enter_from=web_live&cookie_enabled=true&screen_width=1920&screen_height=1080&browser_language=zh-CN&browser_platform=Win32&browser_name=Chrome&browser_version=131.0.0.0&web_rid={}",
            encode(room_id)
        );
        parse_stream(room_id, quality, &self.get("/webcast/room/web/enter/", &query, room_id).await?)
    }
}

fn parse_rooms(json: &Value) -> Vec<LiveRoom> {
    list(json, "/data/data")
        .iter()
        .filter_map(|r| parse_room(r.get("room")?, &text(r, "/web_rid")).map(|room| (r, room)))
        .map(|(r, room)| LiveRoom { category: text(r, "/tag_name"), ..room })
        .collect()
}

fn parse_room(room: &Value, web_rid: &str) -> Option<LiveRoom> {
    let room_id = if web_rid.is_empty() { text(room, "/owner/web_rid") } else { web_rid.to_string() };
    (!room_id.is_empty()).then(|| LiveRoom {
        room_id,
        sub_platform: LiveSubPlatform::Douyin,
        title: text(room, "/title"),
        streamer: text(room, "/owner/nickname"),
        cover_url: first_text(room, &["/cover/url_list/0", "/owner/avatar_medium/url_list/0"]),
        viewer_count: number(room, "/room_view_stats/display_value").max(number(room, "/user_count")),
        is_live: true,
        category: String::new(),
    })
}

fn parse_stream(room_id: &str, quality: &str, json: &Value) -> FluxResult<LiveStreamSource> {
    let room = json.pointer("/data/data/0").unwrap_or(&Value::Null);
    if number(room, "/status") != 2 {
        return Err(FluxError::NotFound("主播已下播".to_string()));
    }
    let mut lines: Vec<(&str, String)> = Vec::new();
    // The streams of every quality, in JSON within the JSON.
    let inner: Value = serde_json::from_str(&text(room, "/stream_url/live_core_sdk_data/pull_data/stream_data"))
        .unwrap_or(Value::Null);
    for (key, label) in [("origin", "原画"), ("uhd", "蓝光"), ("hd", "超清"), ("sd", "高清"), ("ld", "标清")] {
        let url = text(&inner, &format!("/data/{key}/main/hls"));
        let codec = text(&inner, &format!("/data/{key}/main/sdk_params"));
        if !url.is_empty() && !codec.contains("h266") {
            lines.push((label, url));
        }
    }
    for (key, label) in [("FULL_HD1", "蓝光"), ("HD1", "超清"), ("SD1", "标清"), ("SD2", "高清")] {
        lines.push((label, text(room, &format!("/stream_url/hls_pull_url_map/{key}"))));
    }
    lines.push(("高清", text(room, "/stream_url/hls_pull_url")));
    lines.retain(|(_, url)| !url.is_empty());
    let mut qualities: Vec<QualityOption> = vec![];
    for label in ["原画", "蓝光", "超清", "高清", "标清"].into_iter().filter(|q| lines.iter().any(|(l, _)| l == q)) {
        qualities.push(QualityOption { id: label.to_string(), label: label.to_string(), locked: false });
    }
    if lines.iter().any(|(label, _)| *label == quality) {
        lines.retain(|(label, _)| *label == quality);
    }
    let Some((label, _)) = lines.first() else {
        return Err(FluxError::NotFound("这个直播间只能在抖音 App 里看".to_string()));
    };
    Ok(LiveStreamSource {
        room_id: room_id.to_string(),
        sub_platform: LiveSubPlatform::Douyin,
        quality_label: label.to_string(),
        qualities,
        stream_urls: lines.into_iter().map(|(_, url)| url.replacen("http://", "https://", 1)).collect(),
        headers: HashMap::new(),
        danmaku_ws_url: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rooms_and_the_best_stream() {
        let rooms = parse_rooms(&serde_json::json!({ "data": { "data": [{
            "web_rid": "123", "tag_name": "聊天",
            "room": { "title": "t", "user_count": 5, "owner": { "nickname": "n" }, "cover": { "url_list": ["c"] } }
        }]}}));
        assert_eq!((rooms[0].room_id.as_str(), rooms[0].category.as_str(), rooms[0].viewer_count), ("123", "聊天", 5));

        let inner = serde_json::json!({ "data": { "hd": { "main": { "hls": "http://hd" } }, "origin": { "main": { "hls": "http://o" } } } });
        let mut json = serde_json::json!({ "data": { "data": [{ "status": 2, "stream_url": {
            "hls_pull_url_map": { "HD1": "http://old" },
            "live_core_sdk_data": { "pull_data": { "stream_data": inner.to_string() } }
        }}]}});
        let live = parse_stream("123", "", &json).expect("live");
        assert_eq!(live.stream_urls, ["https://o", "https://hd", "https://old"]);
        assert_eq!(live.quality_label, "原画");
        assert_eq!(live.qualities.iter().map(|q| q.id.as_str()).collect::<Vec<_>>(), ["原画", "超清"]);
        let chosen = parse_stream("123", "超清", &json).expect("live");
        assert_eq!((chosen.stream_urls, chosen.quality_label.as_str()), (vec!["https://hd".to_string(), "https://old".to_string()], "超清"));
        json["data"]["data"][0]["status"] = 4.into();
        assert!(parse_stream("123", "", &json).is_err());
    }
}
