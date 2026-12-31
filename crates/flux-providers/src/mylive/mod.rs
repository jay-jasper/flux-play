mod chat;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine;
use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use futures_util::future::join_all;
use md5::Digest;
use serde_json::Value;
use tokio::sync::OnceCell;

use crate::bilibili::BilibiliProvider;
use crate::douyin::live::DouyinLive;
use crate::json::{count, encode, first_text, list, now_ms, number, plain, text};

pub use chat::{ChatBatch, ChatState};

const HUYA: &str = "https://www.huya.com/";
const DOUYU: &str = "https://www.douyu.com/";

/// Four-platform live aggregator: Huya, Douyu, Bilibili Live, and Douyin Live.
pub struct MyLiveAggregator {
    router: Arc<NetworkRouter>,
    douyin: DouyinLive,
    bilibili: Arc<BilibiliProvider>,
    /// The areas of 哔哩哔哩直播.
    areas: OnceCell<Value>,
    chats: chat::Chats,
}

impl MyLiveAggregator {
    pub fn new(router: Arc<NetworkRouter>, bilibili: Arc<BilibiliProvider>) -> Self {
        Self { douyin: DouyinLive::new(router.clone()), router, bilibili, areas: OnceCell::new(), chats: Default::default() }
    }

    /// Listens to what people say in a room: its number, for `chat_next` and `chat_close`.
    pub async fn chat_open(&self, sub: LiveSubPlatform, room_id: &str) -> FluxResult<u64> {
        let line = match sub {
            LiveSubPlatform::Bilibili => chat::Line::Bilibili { room: room_id.to_string(), visitor: self.bilibili.buvid().await.unwrap_or_default() },
            LiveSubPlatform::Douyu => chat::Line::Douyu { room: room_id.to_string() },
            LiveSubPlatform::Huya => {
                let url = format!("https://mp.huya.com/cache.php?m=Live&do=profileRoom&roomid={}", encode(room_id));
                let owner = number(&self.json(&url, HUYA).await?, "/data/profileInfo/uid");
                if owner == 0 {
                    return Err(FluxError::NotFound("虎牙没有给出这个直播间的弹幕".to_string()));
                }
                chat::Line::Huya { owner }
            }
            LiveSubPlatform::Douyin => return Err(FluxError::InvalidArgument("抖音直播的弹幕要网页自己的签名，这里没有".to_string())),
        };
        Ok(self.chats.open(self.router.clone(), line))
    }

    /// What was said since the last time, waiting for it a while.
    pub async fn chat_next(&self, id: u64) -> FluxResult<ChatBatch> {
        self.chats.next(id).await
    }

    pub fn chat_close(&self, id: u64) {
        self.chats.close(id);
    }

    async fn json(&self, url: &str, referer: &str) -> FluxResult<Value> {
        let headers = HashMap::from([("Referer".to_string(), referer.to_string())]);
        self.router.get_json(RoutePolicy::Direct, url, &RequestOptions { headers, ..Default::default() }).await
    }

    /// The most watched categories as the site lists them; empty when it does not answer.
    async fn popular_categories(&self, sub: LiveSubPlatform) -> Vec<(String, String)> {
        match sub {
            LiveSubPlatform::Huya => {
                // Its games for the computer, the phone, entertainment and consoles, each most watched first.
                let kinds = [1, 3, 8, 2].map(|kind| async move {
                    let url = format!("https://live.cdn.huya.com/liveconfig/game/bussLive?bussType={kind}");
                    self.json(&url, HUYA).await.unwrap_or_default()
                });
                let kinds = join_all(kinds).await;
                let lists = kinds.iter().map(|k| list(k, "/data").iter().collect()).collect();
                let of = |c: &Value| (number(c, "/gid").to_string(), text(c, "/gameFullName"));
                by_turns(lists).into_iter().map(of).collect()
            }
            LiveSubPlatform::Douyu => {
                let Ok(json) = self.json("https://m.douyu.com/api/cate/list", "https://m.douyu.com/").await else {
                    return vec![];
                };
                let kinds = list(&json, "/data/cate1Info").iter().map(|k| {
                    let kind = number(k, "/cate1Id");
                    list(&json, "/data/cate2Info").iter().filter(|c| number(c, "/cate1Id") == kind).collect()
                });
                by_turns(kinds.collect()).into_iter().map(|c| (text(c, "/cate2Id"), text(c, "/cate2Name"))).collect()
            }
            LiveSubPlatform::Bilibili => {
                let Ok(json) = self.bilibili_areas().await else { return vec![] };
                list(json, "/data").iter().map(|a| (text(a, "/id"), text(a, "/name"))).collect()
            }
            LiveSubPlatform::Douyin => vec![],
        }
    }

    async fn bilibili_areas(&self) -> FluxResult<&Value> {
        let url = "https://api.live.bilibili.com/room/v1/Area/getList";
        self.areas.get_or_try_init(|| self.json(url, "https://live.bilibili.com/")).await
    }

    async fn resolve_douyu(&self, room_id: &str) -> FluxResult<LiveStreamSource> {
        const DEVICE: &str = "10000000000000000000000000001501";
        let keys = format!("{DOUYU}wgapi/livenc/liveweb/websec/getEncryption?did={DEVICE}");
        let keys = self.json(&keys, DOUYU).await?;
        let keys = keys.get("data").unwrap_or(&Value::Null);
        let time = (now_ms() / 1000).to_string();
        let auth = sign_douyu(keys, room_id, &time)
            .ok_or_else(|| FluxError::ParseError("斗鱼没有给出播放签名".to_string()))?;
        let sealed = text(keys, "/enc_data");
        let form = [
            ("rate", "0"), ("ver", "219032101"), ("iar", "0"), ("ive", "0"), ("rid", room_id), ("hevc", "0"),
            ("fa", "0"), ("sov", "0"), ("enc_data", &sealed), ("tt", &time), ("did", DEVICE), ("auth", &auth),
        ];
        let page = format!("{DOUYU}{room_id}");
        let headers = HashMap::from([
            ("Referer".to_string(), page),
            ("Origin".to_string(), DOUYU.trim_end_matches('/').to_string()),
        ]);
        let url = format!("https://playweb.douyucdn.cn/lapi/live/getH5PlayV1/{room_id}");
        let options = RequestOptions { headers, ..Default::default() };
        let answer = self.router.post_form(RoutePolicy::Direct, &url, &form, &options).await?;
        let json = serde_json::from_slice(&answer.body).map_err(|e| FluxError::ParseError(format!("斗鱼：{e}")))?;
        parse_douyu_stream(room_id, &json)
    }
}

/// The first of every list, then the second of every list: the top of the result has all kinds.
fn by_turns(lists: Vec<Vec<&Value>>) -> Vec<&Value> {
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    (0..longest).flat_map(|i| lists.iter().filter_map(move |l| l.get(i).copied())).collect()
}

/// Signs a play request with the keys the site hands out.
fn sign_douyu(keys: &Value, room_id: &str, time: &str) -> Option<String> {
    let md5 = |text: String| format!("{:x}", md5::Md5::digest(text.as_bytes()));
    let key = text(keys, "/key");
    let mut hash = text(keys, "/rand_str");
    if key.is_empty() || hash.is_empty() {
        return None;
    }
    for _ in 0..number(keys, "/enc_time").min(1000) {
        hash = md5(hash + &key);
    }
    let salt = if number(keys, "/is_special") == 1 { String::new() } else { format!("{room_id}{time}") };
    Some(md5(hash + &key + &salt))
}

pub fn parse_douyu_stream(room_id: &str, json: &Value) -> FluxResult<LiveStreamSource> {
    let (base, live) = (text(json, "/data/rtmp_url"), text(json, "/data/rtmp_live"));
    if base.is_empty() || live.is_empty() {
        return Err(FluxError::NotFound(match text(json, "/msg") {
            msg if msg.is_empty() || msg == "ok" => "主播已下播".to_string(),
            msg => format!("斗鱼：{msg}"),
        }));
    }
    let rate = number(json, "/data/rate");
    let quality = list(json, "/data/multirates").iter().find(|r| number(r, "/rate") == rate);
    Ok(LiveStreamSource {
        room_id: room_id.to_string(),
        sub_platform: LiveSubPlatform::Douyu,
        stream_urls: vec![format!("{base}/{}", live.replacen(".flv", ".m3u8", 1)).replacen("http://", "https://", 1)],
        headers: HashMap::new(),
        quality_label: quality.map(|q| text(q, "/name")).unwrap_or_else(|| "原画".to_string()),
        danmaku_ws_url: None,
    })
}

#[async_trait]
impl LiveProvider for MyLiveAggregator {
    async fn list_categories(&self, sub: LiveSubPlatform) -> FluxResult<Vec<LiveCategory>> {
        let defaults = match sub {
            LiveSubPlatform::Huya => vec![
                ("", "全部"), ("1", "英雄联盟"), ("2336", "王者荣耀"), ("1663", "星秀"),
            ],
            LiveSubPlatform::Douyu => vec![("", "全部"), ("1", "英雄联盟"), ("181", "王者荣耀"), ("201", "颜值")],
            LiveSubPlatform::Bilibili => vec![("2", "网游"), ("3", "手游"), ("6", "单机游戏"), ("1", "娱乐")],
            LiveSubPlatform::Douyin => crate::douyin::live::CATEGORIES.to_vec(),
        };
        let mut all: Vec<(String, String)> =
            defaults.into_iter().map(|(id, name)| (id.to_string(), name.to_string())).collect();
        let popular = self.popular_categories(sub).await;
        if !popular.is_empty() {
            // The others begin with "all", which 哔哩哔哩 does not have.
            all.truncate(usize::from(sub != LiveSubPlatform::Bilibili));
            let mut seen = HashSet::new();
            let named = popular.into_iter().filter(|(id, name)| !id.is_empty() && !name.is_empty());
            all.extend(named.filter(|(id, _)| seen.insert(id.clone())));
        }
        Ok(all.into_iter().map(|(id, name)| LiveCategory { id, name, sub_platform: sub }).collect())
    }

    async fn fetch_rooms(
        &self,
        sub: LiveSubPlatform,
        category: Option<String>,
        filters: &Filters,
        page: u32,
    ) -> FluxResult<Vec<LiveRoom>> {
        let p = page.max(1);
        match sub {
            LiveSubPlatform::Bilibili => {
                let area = category.unwrap_or_else(|| "2".to_string());
                let url = format!(
                    "https://api.live.bilibili.com/room/v3/area/getRoomList?platform=web&parent_area_id={area}&area_id={}&sort_type={}&page={p}&page_size=30",
                    encode(chosen(filters, "area", "0")),
                    encode(chosen(filters, "sort", "online")),
                );
                let json: Value = self
                    .router
                    .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
                    .await?;
                Ok(parse_bili_live_rooms(&json))
            }
            LiveSubPlatform::Douyu => {
                let place = category.filter(|c| !c.is_empty()).map_or("0_0".to_string(), |c| format!("2_{c}"));
                let url = format!("{DOUYU}gapi/rkc/directory/mixListV1/{place}/{p}");
                let json: Value = self
                    .router
                    .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
                    .await?;
                Ok(parse_douyu_rooms(&json))
            }
            LiveSubPlatform::Huya => {
                let game = category
                    .filter(|c| !c.is_empty())
                    .map(|c| format!("&gameId={c}"))
                    .unwrap_or_default();
                let url = format!("https://www.huya.com/cache.php?m=LiveList&do=getLiveListByPage&tagAll=0{game}&page={p}");
                let json: Value = self
                    .router
                    .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
                    .await?;
                Ok(parse_huya_rooms(&json))
            }
            LiveSubPlatform::Douyin => self.douyin.rooms(category.as_deref().unwrap_or(""), p).await,
        }
    }

    async fn list_filters(&self, sub: LiveSubPlatform, category: &str) -> FluxResult<Vec<FilterGroup>> {
        if sub != LiveSubPlatform::Bilibili {
            return Ok(vec![]);
        }
        let areas = self.bilibili_areas().await?;
        let area = list(areas, "/data").iter().find(|a| text(a, "/id") == category);
        let subs = area.map_or(&[][..], |a| list(a, "/list")).iter().map(|s| (text(s, "/id"), text(s, "/name")));
        let all = std::iter::once(("0".to_string(), "全部分区".to_string()));
        Ok(vec![
            FilterGroup::new("area", "分区", all.chain(subs)),
            FilterGroup::new("sort", "排序", [("online", "人气最高"), ("live_time", "最新开播")]),
        ])
    }

    async fn search_rooms(&self, sub: LiveSubPlatform, query: &str, page: u32) -> FluxResult<Vec<LiveRoom>> {
        let words = encode(query.trim());
        let page = page.max(1);
        match sub {
            LiveSubPlatform::Huya => {
                let url = format!(
                    "https://search.cdn.huya.com/?m=Search&do=getSearchContent&q={words}&uid=0&v=4&typ=-5&livestate=0&rows=40&start={}",
                    (page - 1) * 40
                );
                Ok(parse_huya_search(&self.json(&url, HUYA).await?))
            }
            LiveSubPlatform::Douyu => {
                let url = format!("{DOUYU}japi/search/api/searchShow?kw={words}&page={page}&pageSize=40");
                Ok(parse_douyu_search(&self.json(&url, DOUYU).await?))
            }
            LiveSubPlatform::Bilibili => {
                let url = format!(
                    "https://api.bilibili.com/x/web-interface/search/type?search_type=live_room&keyword={words}&page={page}"
                );
                Ok(parse_bili_live_search(&self.bilibili.api(&url).await?))
            }
            LiveSubPlatform::Douyin => {
                Err(FluxError::NotFound("这里还不能搜索抖音直播，可以用上面的分类找".to_string()))
            }
        }
    }

    async fn resolve_live_stream(
        &self,
        sub: LiveSubPlatform,
        room_id: &str,
    ) -> FluxResult<LiveStreamSource> {
        match sub {
            LiveSubPlatform::Bilibili => {
                let url = format!(
                    "https://api.live.bilibili.com/xlive/web-room/v2/index/getRoomPlayInfo?room_id={room_id}&protocol=1&format=1,2&codec=0&qn=10000"
                );
                let json: Value = self
                    .router
                    .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
                    .await?;
                parse_bili_live_stream(room_id, &json)
            }
            LiveSubPlatform::Huya => {
                let url = format!("https://mp.huya.com/cache.php?m=Live&do=profileRoom&roomid={room_id}");
                let json: Value = self
                    .router
                    .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
                    .await?;
                parse_huya_stream(room_id, &json)
            }
            LiveSubPlatform::Douyu => self.resolve_douyu(room_id).await,
            LiveSubPlatform::Douyin => self.douyin.stream(room_id).await,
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
                        title: plain(r.get("title")?.as_str()?),
                        streamer: r.get("uname").and_then(|v| v.as_str()).unwrap_or("主播").to_string(),
                        cover_url: ["user_cover", "system_cover", "cover"]
                            .iter()
                            .find_map(|k| r.get(*k)?.as_str().filter(|s| !s.is_empty()))
                            .unwrap_or("")
                            .replacen("http://", "https://", 1),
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
                        title: plain(r.get("rn")?.as_str()?),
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
                        title: plain(r.get("introduction").and_then(|v| v.as_str()).unwrap_or("虎牙直播")),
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

/// A room as a search names it.
fn found(sub: LiveSubPlatform, id: String, title: String, streamer: String, cover: String, viewers: u64, category: String) -> Option<LiveRoom> {
    (!id.is_empty() && id != "0").then(|| LiveRoom {
        room_id: id,
        sub_platform: sub,
        title: plain(&title),
        streamer: plain(&streamer),
        cover_url: match cover.strip_prefix("//") {
            Some(rest) => format!("https://{rest}"),
            None => cover.replacen("http://", "https://", 1),
        },
        viewer_count: viewers,
        is_live: true,
        category: plain(&category),
    })
}

fn parse_huya_search(json: &Value) -> Vec<LiveRoom> {
    list(json, "/response/3/docs")
        .iter()
        .filter_map(|r| {
            found(
                LiveSubPlatform::Huya,
                text(r, "/room_id"),
                first_text(r, &["/game_introduction", "/game_roomName", "/live_intro"]),
                text(r, "/game_nick"),
                text(r, "/game_screenshot"),
                number(r, "/game_total_count"),
                first_text(r, &["/gameName", "/game_name"]),
            )
        })
        .collect()
}

fn parse_douyu_search(json: &Value) -> Vec<LiveRoom> {
    list(json, "/data/relateShow")
        .iter()
        .filter(|r| number(r, "/isLive") == 1)
        .filter_map(|r| {
            found(
                LiveSubPlatform::Douyu,
                text(r, "/rid"),
                text(r, "/roomName"),
                text(r, "/nickName"),
                text(r, "/roomSrc"),
                count(&text(r, "/hot")),
                text(r, "/cateName"),
            )
        })
        .collect()
}

fn parse_bili_live_search(json: &Value) -> Vec<LiveRoom> {
    list(json, "/data/result")
        .iter()
        .filter(|r| number(r, "/live_status") == 1)
        .filter_map(|r| {
            found(
                LiveSubPlatform::Bilibili,
                text(r, "/roomid"),
                text(r, "/title"),
                text(r, "/uname"),
                first_text(r, &["/user_cover", "/cover"]),
                number(r, "/online"),
                text(r, "/cate_name"),
            )
        })
        .collect()
}

fn parse_bili_live_stream(room_id: &str, json: &Value) -> FluxResult<LiveStreamSource> {
    let mut urls = Vec::new();
    let mut quality = "";
    if let Some(streams) = json
        .pointer("/data/playurl_info/playurl/stream")
        .and_then(|v| v.as_array())
    {
        for s in streams {
            if let Some(formats) = s.get("format").and_then(|v| v.as_array()) {
                for f in formats {
                    if let Some(codecs) = f.get("codec").and_then(|v| v.as_array()) {
                        for c in codecs {
                            quality = match c.get("current_qn").and_then(Value::as_u64) {
                                Some(10000..) => "原画",
                                Some(400) => "蓝光",
                                Some(250) => "超清",
                                Some(150) => "高清",
                                Some(80) => "流畅",
                                _ => "",
                            };
                            let base = c.get("base_url").and_then(|v| v.as_str()).unwrap_or("");
                            if let Some(infos) = c.get("url_info").and_then(|v| v.as_array()) {
                                for info in infos {
                                    let host = info.get("host").and_then(|v| v.as_str()).unwrap_or("");
                                    let extra = info.get("extra").and_then(|v| v.as_str()).unwrap_or("");
                                    if !host.is_empty() && !base.is_empty() {
                                        let url = format!("{host}{base}{extra}");
                                        // AVPlayer reads the fMP4 playlist best.
                                        if f.get("format_name").and_then(|v| v.as_str()) == Some("fmp4") {
                                            urls.insert(0, url);
                                        } else {
                                            urls.push(url);
                                        }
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
        return Err(FluxError::NotFound("主播已下播".to_string()));
    }
    Ok(LiveStreamSource {
        room_id: room_id.to_string(),
        sub_platform: LiveSubPlatform::Bilibili,
        stream_urls: urls,
        headers: HashMap::from([("Referer".to_string(), "https://live.bilibili.com/".to_string())]),
        quality_label: quality.to_string(),
        danmaku_ws_url: None,
    })
}

/// Signs a Huya stream as its web player does. The code the page gives works for one request,
/// while a player asks for the playlist every few seconds.
fn sign_huya(stream: &str, anti_code: &str, now_ms: u64) -> Option<String> {
    let given: HashMap<String, String> =
        url::form_urlencoded::parse(anti_code.as_bytes()).into_owned().collect();
    let template = base64::engine::general_purpose::STANDARD.decode(given.get("fm")?).ok()?;
    let template = String::from_utf8(template).ok()?;
    let (ws_time, fs) = (given.get("wsTime")?, given.get("fs")?);
    let ctype = given.get("ctype").map_or("huya_live", String::as_str);
    let t = given.get("t").map_or("100", String::as_str);
    let uid = 1_400_000_000_000 + now_ms % 100_000_000_000;
    let seq = uid + now_ms;
    let md5 = |text: String| format!("{:x}", md5::Md5::digest(text.as_bytes()));
    let secret = md5(
        template
            .replace("$0", &uid.to_string())
            .replace("$1", stream)
            .replace("$2", &md5(format!("{seq}|{ctype}|{t}")))
            .replace("$3", ws_time),
    );
    Some(format!(
        "wsSecret={secret}&wsTime={ws_time}&seqid={seq}&ctype={ctype}&ver=1&fs={fs}&uid={uid}&t={t}"
    ))
}

/// The HLS urls of a live Huya room, the CDN that refuses anonymous players last.
pub fn parse_huya_stream(room_id: &str, json: &Value) -> FluxResult<LiveStreamSource> {
    if json.pointer("/data/liveStatus").and_then(Value::as_str) != Some("ON") {
        return Err(FluxError::NotFound("主播已下播".to_string()));
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let mut lines: Vec<(bool, String)> = json
        .pointer("/data/stream/baseSteamInfoList")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let field = |k: &str| s.get(k).and_then(Value::as_str).filter(|v| !v.is_empty());
            let stream = field("sStreamName")?;
            let anti_code = field("sHlsAntiCode")?.replace("&amp;", "&");
            let url = format!(
                "{}/{stream}.{}?{}",
                field("sHlsUrl")?.replacen("http://", "https://", 1),
                field("sHlsUrlSuffix")?,
                sign_huya(stream, &anti_code, now_ms).unwrap_or(anti_code),
            );
            Some((field("sCdnType") == Some("AL"), url))
        })
        .collect();
    lines.sort_by_key(|(refuses, _)| *refuses);
    if lines.is_empty() {
        return Err(FluxError::NotFound("直播间没有可用线路".to_string()));
    }
    Ok(LiveStreamSource {
        room_id: room_id.to_string(),
        sub_platform: LiveSubPlatform::Huya,
        stream_urls: lines.into_iter().map(|(_, url)| url).collect(),
        headers: HashMap::new(),
        quality_label: "原画".to_string(),
        danmaku_ws_url: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lists_categories_for_all_four_live_platforms() {
        let router = Arc::new(NetworkRouter::new(None).expect("router"));
        let auth = Arc::new(flux_auth::LocalAuthStore::in_memory());
        let agg = MyLiveAggregator::new(router.clone(), Arc::new(BilibiliProvider::new(router, auth)));
        for sub in LiveSubPlatform::ALL {
            let cats = agg.list_categories(sub).await.expect("categories");
            assert!(!cats.is_empty());
            assert_eq!(cats[0].sub_platform, sub);
        }
    }

    #[test]
    fn douyu_signs_and_reads_a_stream() {
        let keys = serde_json::json!({ "rand_str": "r", "key": "k", "enc_time": 1, "is_special": 1 });
        let md5 = |t: &str| format!("{:x}", md5::Md5::digest(t.as_bytes()));
        assert_eq!(sign_douyu(&keys, "9", "1"), Some(md5(&format!("{}k", md5("rk")))));
        assert_eq!(sign_douyu(&Value::Null, "9", "1"), None);
        let live = parse_douyu_stream("9", &serde_json::json!({ "data": {
            "rtmp_url": "http://a.cdn/live", "rtmp_live": "9_x.flv?s=1", "rate": 0,
            "multirates": [{ "rate": 0, "name": "蓝光" }]
        }}))
        .expect("live");
        assert_eq!(live.stream_urls, ["https://a.cdn/live/9_x.m3u8?s=1"]);
        assert_eq!(live.quality_label, "蓝光");
        assert!(parse_douyu_stream("9", &serde_json::json!({ "msg": "房间未开播" })).is_err());
    }

    #[test]
    fn huya_code_is_signed_anew() {
        // `fm` holds "P_$0_$1_$2_$3".
        let code = "wsSecret=x&wsTime=6b363fcb&fm=UF8kMF8kMV8kMl8kMw%3D%3D&ctype=tars_mp&fs=bgct&t=102";
        let signed = sign_huya("n", code, 1_000).expect("signed");
        // md5("P_1400000001000_n_" + md5("1400000002000|tars_mp|102") + "_6b363fcb")
        assert_eq!(
            signed,
            "wsSecret=0fe4a979876bb43680d03b0d6d7c6843&wsTime=6b363fcb&seqid=1400000002000&ctype=tars_mp&ver=1&fs=bgct&uid=1400000001000&t=102"
        );
        assert_eq!(sign_huya("n", "a=1", 0), None);
    }

    #[test]
    fn huya_stream_orders_lines_and_reports_offline() {
        let line = |cdn: &str| serde_json::json!({
            "sCdnType": cdn, "sHlsUrl": format!("http://{cdn}.hls/src"), "sStreamName": "n",
            "sHlsUrlSuffix": "m3u8", "sHlsAntiCode": "a=1&amp;b=2"
        });
        let mut json = serde_json::json!({ "data": {
            "liveStatus": "ON", "stream": { "baseSteamInfoList": [line("AL"), line("TX")] }
        }});
        let live = parse_huya_stream("1", &json).expect("live");
        assert_eq!(live.stream_urls[0], "https://TX.hls/src/n.m3u8?a=1&b=2");
        assert_eq!(live.stream_urls.len(), 2);
        json["data"]["liveStatus"] = "OFF".into();
        assert!(parse_huya_stream("1", &json).is_err());
    }
}
