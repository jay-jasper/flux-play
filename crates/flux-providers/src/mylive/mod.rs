use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use serde_json::Value;

/// Four-platform live aggregator: Huya, Douyu, Bilibili Live, and Douyin Live.
pub struct MyLiveAggregator {
    router: Arc<NetworkRouter>,
}

impl MyLiveAggregator {
    pub fn new(router: Arc<NetworkRouter>) -> Self {
        Self { router }
    }
}

#[async_trait]
impl LiveProvider for MyLiveAggregator {
    async fn list_categories(&self, sub: LiveSubPlatform) -> FluxResult<Vec<LiveCategory>> {
        let defaults = match sub {
            LiveSubPlatform::Huya => vec![("1", "英雄联盟"), ("2336", "王者荣耀"), ("1663", "星秀")],
            LiveSubPlatform::Douyu => vec![("1", "英雄联盟"), ("181", "王者荣耀"), ("201", "颜值")],
            LiveSubPlatform::Bilibili => vec![("2", "网游"), ("3", "手游"), ("9", "虚拟主播")],
            LiveSubPlatform::Douyin => vec![("game", "游戏"), ("ent", "娱乐"), ("outdoor", "户外")],
        };
        Ok(defaults
            .into_iter()
            .map(|(id, name)| LiveCategory {
                id: id.to_string(),
                name: name.to_string(),
                sub_platform: sub,
            })
            .collect())
    }

    async fn fetch_rooms(
        &self,
        sub: LiveSubPlatform,
        category: Option<String>,
        page: u32,
    ) -> FluxResult<Vec<LiveRoom>> {
        let p = page.max(1);
        match sub {
            LiveSubPlatform::Bilibili => {
                let area = category.unwrap_or_else(|| "2".to_string());
                let url = format!(
                    "https://api.live.bilibili.com/xlive/web-interface/v1/second/getList?platform=web&parent_area_id={area}&page={p}&page_size=20"
                );
                let json: Value = self
                    .router
                    .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
                    .await?;
                Ok(parse_bili_live_rooms(&json))
            }
            LiveSubPlatform::Douyu => {
                let url = format!("https://www.douyu.com/gapi/rkc/directory/mixList/0_0/{p}");
                let json: Value = self
                    .router
                    .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
                    .await?;
                Ok(parse_douyu_rooms(&json))
            }
            LiveSubPlatform::Huya => {
                let url = format!("https://www.huya.com/cache.php?m=LiveList&do=getLiveListByPage&tagAll=0&page={p}");
                let json: Value = self
                    .router
                    .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
                    .await?;
                Ok(parse_huya_rooms(&json))
            }
            LiveSubPlatform::Douyin => {
                let url = format!("https://live.douyin.com/webcast/web/partition/detail/room/?aid=6383&count=15&offset={}", (p - 1) * 15);
                let json: Value = self
                    .router
                    .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
                    .await?;
                Ok(parse_douyin_live_rooms(&json))
            }
        }
    }

    async fn search_rooms(&self, sub: LiveSubPlatform, query: &str) -> FluxResult<Vec<LiveRoom>> {
        let rooms = self.fetch_rooms(sub, None, 1).await?;
        let q = query.to_ascii_lowercase();
        Ok(rooms
            .into_iter()
            .filter(|r| {
                r.title.to_ascii_lowercase().contains(&q)
                    || r.streamer.to_ascii_lowercase().contains(&q)
            })
            .collect())
    }

    async fn resolve_live_stream(
        &self,
        sub: LiveSubPlatform,
        room_id: &str,
    ) -> FluxResult<LiveStreamSource> {
        match sub {
            LiveSubPlatform::Bilibili => {
                let url = format!(
                    "https://api.live.bilibili.com/xlive/web-room/v2/index/getRoomPlayInfo?room_id={room_id}&protocol=0,1&format=0,1,2&codec=0,1&qn=10000"
                );
                let json: Value = self
                    .router
                    .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
                    .await?;
                parse_bili_live_stream(room_id, &json)
            }
            LiveSubPlatform::Huya => Ok(LiveStreamSource {
                room_id: room_id.to_string(),
                sub_platform: LiveSubPlatform::Huya,
                stream_urls: vec![format!("https://al.flv.huya.com/src/{room_id}.flv")],
                headers: HashMap::from([("Referer".to_string(), "https://www.huya.com/".to_string())]),
                quality_label: "原画".to_string(),
                danmaku_ws_url: Some("wss://cdnws.api.huya.com/".to_string()),
            }),
            LiveSubPlatform::Douyu => Ok(LiveStreamSource {
                room_id: room_id.to_string(),
                sub_platform: LiveSubPlatform::Douyu,
                stream_urls: vec![format!("https://akm-tct.douyucdn.cn/live/{room_id}.flv")],
                headers: HashMap::from([("Referer".to_string(), "https://www.douyu.com/".to_string())]),
                quality_label: "原画".to_string(),
                danmaku_ws_url: Some("wss://danmuproxy.douyu.com:8506/".to_string()),
            }),
            LiveSubPlatform::Douyin => Ok(LiveStreamSource {
                room_id: room_id.to_string(),
                sub_platform: LiveSubPlatform::Douyin,
                stream_urls: vec![format!("https://pull-flv-l1.douyincdn.com/stage/stream-{room_id}.flv")],
                headers: HashMap::from([("Referer".to_string(), "https://live.douyin.com/".to_string())]),
                quality_label: "原画".to_string(),
                danmaku_ws_url: Some("wss://webcast5-ws-web-lf.douyin.com/webcast/im/push/v2/".to_string()),
            }),
        }
    }
}

pub fn parse_bili_live_rooms(json: &Value) -> Vec<LiveRoom> {
    json.pointer("/data/list")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|r| {
                    Some(LiveRoom {
                        room_id: r.get("roomid")?.as_i64()?.to_string(),
                        sub_platform: LiveSubPlatform::Bilibili,
                        title: r.get("title")?.as_str()?.to_string(),
                        streamer: r.get("uname").and_then(|v| v.as_str()).unwrap_or("主播").to_string(),
                        cover_url: r.get("cover").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        viewer_count: r.get("online").and_then(|v| v.as_u64()).unwrap_or(0),
                        is_live: true,
                        category: r.get("area_name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_douyu_rooms(json: &Value) -> Vec<LiveRoom> {
    json.pointer("/data/rl")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|r| {
                    Some(LiveRoom {
                        room_id: r.get("rid")?.as_i64()?.to_string(),
                        sub_platform: LiveSubPlatform::Douyu,
                        title: r.get("rn")?.as_str()?.to_string(),
                        streamer: r.get("nn").and_then(|v| v.as_str()).unwrap_or("主播").to_string(),
                        cover_url: r.get("rs16").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        viewer_count: r.get("ol").and_then(|v| v.as_u64()).unwrap_or(0),
                        is_live: true,
                        category: r.get("c2name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_huya_rooms(json: &Value) -> Vec<LiveRoom> {
    json.pointer("/data/datas")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|r| {
                    Some(LiveRoom {
                        room_id: r.get("profileRoom")?.as_str()?.to_string(),
                        sub_platform: LiveSubPlatform::Huya,
                        title: r.get("introduction").and_then(|v| v.as_str()).unwrap_or("虎牙直播").to_string(),
                        streamer: r.get("nick").and_then(|v| v.as_str()).unwrap_or("主播").to_string(),
                        cover_url: r.get("screenshot").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        viewer_count: r
                            .get("totalCount")
                            .and_then(|v| v.as_str())
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(0),
                        is_live: true,
                        category: r.get("gameFullName").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_douyin_live_rooms(json: &Value) -> Vec<LiveRoom> {
    json.pointer("/data/data")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|r| {
                    let room = r.get("room")?;
                    Some(LiveRoom {
                        room_id: r.get("web_rid")?.as_str()?.to_string(),
                        sub_platform: LiveSubPlatform::Douyin,
                        title: room.get("title").and_then(|v| v.as_str()).unwrap_or("抖音直播").to_string(),
                        streamer: room
                            .pointer("/owner/nickname")
                            .and_then(|v| v.as_str())
                            .unwrap_or("主播")
                            .to_string(),
                        cover_url: room
                            .pointer("/cover/url_list/0")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        viewer_count: room.get("user_count").and_then(|v| v.as_u64()).unwrap_or(0),
                        is_live: true,
                        category: "抖音直播".to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_bili_live_stream(room_id: &str, json: &Value) -> FluxResult<LiveStreamSource> {
    let mut urls = Vec::new();
    if let Some(streams) = json
        .pointer("/data/playurl_info/playurl/stream")
        .and_then(|v| v.as_array())
    {
        for s in streams {
            if let Some(formats) = s.get("format").and_then(|v| v.as_array()) {
                for f in formats {
                    if let Some(codecs) = f.get("codec").and_then(|v| v.as_array()) {
                        for c in codecs {
                            let base = c.get("base_url").and_then(|v| v.as_str()).unwrap_or("");
                            if let Some(infos) = c.get("url_info").and_then(|v| v.as_array()) {
                                for info in infos {
                                    let host = info.get("host").and_then(|v| v.as_str()).unwrap_or("");
                                    let extra = info.get("extra").and_then(|v| v.as_str()).unwrap_or("");
                                    if !host.is_empty() && !base.is_empty() {
                                        urls.push(format!("{host}{base}{extra}"));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if urls.is_empty() {
        return Err(FluxError::NotFound("bilibili live stream not active".to_string()));
    }
    Ok(LiveStreamSource {
        room_id: room_id.to_string(),
        sub_platform: LiveSubPlatform::Bilibili,
        stream_urls: urls,
        headers: HashMap::from([("Referer".to_string(), "https://live.bilibili.com/".to_string())]),
        quality_label: "原画".to_string(),
        danmaku_ws_url: Some("wss://broadcastlv.chat.bilibili.com/sub".to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lists_categories_for_all_four_live_platforms() {
        let router = Arc::new(NetworkRouter::new(None).expect("router"));
        let agg = MyLiveAggregator::new(router);
        for sub in LiveSubPlatform::ALL {
            let cats = agg.list_categories(sub).await.expect("categories");
            assert!(!cats.is_empty());
            assert_eq!(cats[0].sub_platform, sub);
        }
    }
}
