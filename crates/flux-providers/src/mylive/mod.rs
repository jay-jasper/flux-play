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
use crate::json::{accepted, count, encode, first_text, list, now_ms, number, plain, text};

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

    async fn resolve_douyu(&self, room_id: &str, quality: &str) -> FluxResult<LiveStreamSource> {
        const DEVICE: &str = "10000000000000000000000000001501";
        let keys = format!("{DOUYU}wgapi/livenc/liveweb/websec/getEncryption?did={DEVICE}");
        let keys = self.json(&keys, DOUYU).await?;
        let keys = keys.get("data").unwrap_or(&Value::Null);
        let time = (now_ms() / 1000).to_string();
        let auth = sign_douyu(keys, room_id, &time)
            .ok_or_else(|| FluxError::ParseError("斗鱼没有给出播放签名".to_string()))?;
        let sealed = text(keys, "/enc_data");
        let form = [
            ("rate", number_or(quality, "0")), ("ver", "219032101"), ("iar", "0"), ("ive", "0"), ("rid", room_id), ("hevc", "0"),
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

/// A quality's number as it is asked for: nothing else goes into a request.
fn number_or<'a>(quality: &'a str, best: &'a str) -> &'a str {
    if !quality.is_empty() && quality.bytes().all(|b| b.is_ascii_digit()) { quality } else { best }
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
            msg if msg.is_empty() || msg == "ok" => match number(json, "/error") {
                0 => "主播已下播".to_string(),
                code => format!("斗鱼没有给出播放地址（{code}），稍后再试"),
            },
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
        qualities: list(json, "/data/multirates")
            .iter()
            .map(|q| QualityOption { id: text(q, "/rate"), label: text(q, "/name"), locked: false })
            .filter(|q| !q.id.is_empty() && !q.label.is_empty())
            .collect(),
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
                Ok(parse_bili_live_rooms(&self.bilibili.api(&url).await?))
            }
            LiveSubPlatform::Douyu => {
                let place = category.filter(|c| !c.is_empty()).map_or("0_0".to_string(), |c| format!("2_{c}"));
                let url = format!("{DOUYU}gapi/rkc/directory/mixListV1/{place}/{p}");
                let json: Value = self
                    .router
                    .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
                    .await?;
                Ok(parse_douyu_rooms(&accepted(json, "/code", 0, "斗鱼")?))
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
                Ok(parse_huya_rooms(&accepted(json, "/status", 200, "虎牙")?))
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
                Ok(parse_douyu_search(&accepted(self.json(&url, DOUYU).await?, "/error", 0, "斗鱼")?))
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
        quality: &str,
    ) -> FluxResult<LiveStreamSource> {
        match sub {
            LiveSubPlatform::Bilibili => {
                let url = format!(
                    "https://api.live.bilibili.com/xlive/web-room/v2/index/getRoomPlayInfo?room_id={room_id}&protocol=1&format=1,2&codec=0&qn={}",
                    number_or(quality, "10000")
                );
                parse_bili_live_stream(room_id, quality, &self.bilibili.api(&url).await?)
            }
            LiveSubPlatform::Huya => {
                let url = format!("https://mp.huya.com/cache.php?m=Live&do=profileRoom&roomid={room_id}");
                let json: Value = self
                    .router
                    .get_json(RoutePolicy::Direct, &url, &RequestOptions::default())
                    .await?;
                parse_huya_stream(room_id, &accepted(json, "/status", 200, "虎牙")?)
            }
            LiveSubPlatform::Douyu => self.resolve_douyu(room_id, quality).await,
            LiveSubPlatform::Douyin => self.douyin.stream(room_id, quality).await,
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

fn parse_bili_live_stream(room_id: &str, wanted: &str, json: &Value) -> FluxResult<LiveStreamSource> {
    let mut urls = Vec::new();
    let mut playing = 0;
    let mut offered: Vec<u64> = vec![];
    let name = |qn: u64| {
        let told = list(json, "/data/playurl_info/playurl/g_qn_desc").iter().find(|q| number(q, "/qn") == qn).map(|q| text(q, "/desc"));
        told.filter(|t| !t.is_empty()).unwrap_or_else(|| {
            let known = [(10000, "原画"), (400, "蓝光"), (250, "超清"), (150, "高清"), (80, "流畅")];
            known.iter().find(|(n, _)| *n == qn).map_or(String::new(), |(_, name)| name.to_string())
        })
    };
    if let Some(streams) = json
        .pointer("/data/playurl_info/playurl/stream")
        .and_then(|v| v.as_array())
    {
        for s in streams {
            if let Some(formats) = s.get("format").and_then(|v| v.as_array()) {
                for f in formats {
                    if let Some(codecs) = f.get("codec").and_then(|v| v.as_array()) {
                        for c in codecs {
                            playing = number(c, "/current_qn");
                            for qn in list(c, "/accept_qn").iter().filter_map(Value::as_u64) {
                                if !offered.contains(&qn) {
                                    offered.push(qn);
                                }
                            }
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
        let on_air = json.pointer("/data/live_status").and_then(Value::as_u64).is_none_or(|s| s == 1);
        return Err(FluxError::NotFound(if on_air { "哔哩哔哩没有给出这个直播间的播放地址，稍后再试" } else { "主播已下播" }.to_string()));
    }
    offered.sort_by_key(|qn| std::cmp::Reverse(*qn));
    // What was asked for and not given is for accounts.
    let asked = number_or(wanted, "10000").parse().unwrap_or(10000);
    let qualities = offered
        .into_iter()
        .map(|qn| QualityOption { id: qn.to_string(), label: name(qn), locked: qn > playing && qn <= asked })
        .filter(|q| !q.label.is_empty())
        .collect();
    Ok(LiveStreamSource {
        room_id: room_id.to_string(),
        sub_platform: LiveSubPlatform::Bilibili,
        stream_urls: urls,
        headers: HashMap::from([("Referer".to_string(), "https://live.bilibili.com/".to_string())]),
        quality_label: name(playing),
        qualities,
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
    match text(json, "/data/liveStatus").as_str() {
        "ON" => {}
        "" => return Err(FluxError::NotFound("虎牙没有给出这个直播间的状态，稍后再试".to_string())),
        _ => return Err(FluxError::NotFound("主播已下播".to_string())),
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
        qualities: vec![],
        danmaku_ws_url: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "asks the sites themselves"]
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
        assert_eq!(live.qualities, [QualityOption { id: "0".into(), label: "蓝光".into(), locked: false }]);
        assert_eq!([number_or("4", "0"), number_or("", "0"), number_or("1&x=2", "0")], ["4", "0", "0"]);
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

    #[test]
    fn bilibili_offers_what_the_room_has_and_says_why_it_does_not_play() {
        let answer = |playing: u64| serde_json::json!({ "data": { "live_status": 1, "playurl_info": { "playurl": {
            "g_qn_desc": [{ "qn": 10000, "desc": "原画" }, { "qn": 400, "desc": "蓝光" }, { "qn": 250, "desc": "超清" }],
            "stream": [{ "format": [{ "format_name": "fmp4", "codec": [{
                "current_qn": playing, "accept_qn": [10000, 400, 250], "base_url": "/a.m3u8", "url_info": [{ "host": "https://h", "extra": "?x" }]
            }] }] }]
        } } } });
        let told = |wanted: &str, playing: u64| {
            let live = parse_bili_live_stream("1", wanted, &answer(playing)).unwrap();
            (live.quality_label, live.qualities.iter().map(|q| (q.id.parse().unwrap(), q.locked)).collect::<Vec<(u64, bool)>>())
        };
        assert_eq!(told("", 250), ("超清".to_string(), vec![(10000, true), (400, true), (250, false)]));
        assert_eq!(told("250", 250), ("超清".to_string(), vec![(10000, false), (400, false), (250, false)]));
        let why = |json: Value| parse_bili_live_stream("1", "", &json).unwrap_err().to_string();
        assert!(why(serde_json::json!({ "data": { "live_status": 0, "playurl_info": null } })).contains("已下播"));
        assert!(!why(serde_json::json!({ "data": { "live_status": 1 } })).contains("已下播"));
        assert!(!parse_huya_stream("1", &serde_json::json!({ "data": {} })).unwrap_err().to_string().contains("已下播"));
    }
}
