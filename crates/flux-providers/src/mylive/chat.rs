//! What people say in a live room, over the connection each site opens for visitors. Written from
//! what goes over the wire. 抖音 is not among them: its connection asks for a signature that only
//! the site's own script makes.

use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flux_core::*;
use flux_net::{NetworkRouter, RequestOptions};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::Role;

use crate::json::{list, number, text};

/// The room, as its site's connection wants it.
#[derive(Debug, Clone)]
pub enum Line {
    Bilibili { room: String, visitor: String },
    Douyu { room: String },
    /// By the number of its owner.
    Huya { owner: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatState {
    Connecting,
    On,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatBatch {
    /// `time_ms` is 0: they are said now.
    pub items: Vec<DanmakuItem>,
    pub state: ChatState,
}

/// No more than these wait to be fetched: in a flood the oldest go.
const MOST: usize = 300;
const PATIENCE: Duration = Duration::from_secs(20);
/// Nobody asked for so long: whoever listened is gone.
const FORGOTTEN: Duration = Duration::from_secs(90);
/// A line on which nothing comes, not even an answer to its beats, is dead.
const SILENCE: Duration = Duration::from_secs(100);
const BEAT: Duration = Duration::from_secs(30);

struct Room {
    said: Mutex<(VecDeque<DanmakuItem>, ChatState, bool)>,
    news: Notify,
    asked: Mutex<Instant>,
}

impl Room {
    fn hear(&self, items: Vec<DanmakuItem>) {
        if items.is_empty() {
            return;
        }
        if let Ok(mut said) = self.said.lock() {
            said.0.extend(items);
            let over = said.0.len().saturating_sub(MOST);
            said.0.drain(..over);
        }
        self.news.notify_one();
    }
    fn turn(&self, state: ChatState) {
        if let Ok(mut said) = self.said.lock() {
            if said.1 != state {
                (said.1, said.2) = (state, true);
                self.news.notify_one();
            }
        }
    }
    fn take(&self) -> Option<ChatBatch> {
        let mut said = self.said.lock().ok()?;
        if said.0.is_empty() && !said.2 {
            return None;
        }
        said.2 = false;
        Some(ChatBatch { items: said.0.drain(..).collect(), state: said.1 })
    }
    fn forgotten(&self) -> bool {
        self.asked.lock().is_ok_and(|a| a.elapsed() > FORGOTTEN)
    }
}

fn room() -> Arc<Room> {
    Arc::new(Room { said: Mutex::new((VecDeque::new(), ChatState::Connecting, true)), news: Notify::new(), asked: Mutex::new(Instant::now()) })
}

struct Open(Arc<Room>, JoinHandle<()>);

impl Drop for Open {
    fn drop(&mut self) {
        self.1.abort();
        self.0.news.notify_waiters();
    }
}

/// The rooms that are listened to.
#[derive(Default)]
pub struct Chats {
    open: Arc<Mutex<HashMap<u64, Open>>>,
    last: AtomicU64,
}

impl Chats {
    pub fn open(&self, router: Arc<NetworkRouter>, line: Line) -> u64 {
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let room = room();
        let (heard, all) = (room.clone(), self.open.clone());
        let task = tokio::spawn(async move {
            let mut wait = 1;
            while !heard.forgotten() {
                let since = Instant::now();
                let _ = listen(&router, &line, &heard).await;
                heard.turn(ChatState::Connecting);
                // One that held for a while broke by chance; one that does not come up is asked ever less.
                wait = if since.elapsed() > Duration::from_secs(60) { 1 } else { (wait * 2).min(60) };
                tokio::time::sleep(Duration::from_secs(wait)).await;
            }
            if let Ok(mut all) = all.lock() {
                all.remove(&id);
            }
        });
        if let Ok(mut all) = self.open.lock() {
            all.insert(id, Open(room, task));
        }
        id
    }

    pub async fn next(&self, id: u64) -> FluxResult<ChatBatch> {
        let gone = || FluxError::NotFound("已经离开这个直播间".to_string());
        let until = tokio::time::Instant::now() + PATIENCE;
        loop {
            let room = self.open.lock().ok().and_then(|all| all.get(&id).map(|o| o.0.clone())).ok_or_else(gone)?;
            if let Ok(mut asked) = room.asked.lock() {
                *asked = Instant::now();
            }
            if let Some(batch) = room.take() {
                return Ok(batch);
            }
            if tokio::time::timeout_at(until, room.news.notified()).await.is_err() {
                let state = room.said.lock().map_or(ChatState::Connecting, |s| s.1);
                return Ok(ChatBatch { items: vec![], state });
            }
        }
    }

    pub fn close(&self, id: u64) {
        if let Ok(mut all) = self.open.lock() {
            all.remove(&id);
        }
    }
}

/// Listens until the line breaks.
async fn listen(router: &NetworkRouter, line: &Line, room: &Room) -> FluxResult<()> {
    match line {
        Line::Bilibili { room: id, visitor } => {
            let url = format!("https://api.live.bilibili.com/room/v1/Danmu/getConf?room_id={}&platform=pc&player=web", crate::json::encode(id));
            let conf: Value = router.get_json(RoutePolicy::Direct, &url, &RequestOptions::default()).await?;
            let key = text(&conf, "/data/token");
            let host = list(&conf, "/data/host_server_list").iter().map(|h| text(h, "/host")).find(|h| h.ends_with(".bilibili.com"));
            let host = host.ok_or_else(|| FluxError::NotFound("哔哩哔哩没有给出弹幕地址".to_string()))?;
            let hello = json!({ "uid": 0, "roomid": id.parse::<u64>().unwrap_or(0), "protover": 2, "buvid": visitor, "platform": "web", "type": 2, "key": key });
            let hello = vec![bilibili_packet(7, hello.to_string().as_bytes())];
            socket(router, &format!("https://{host}/sub"), "https://live.bilibili.com", hello, bilibili_packet(2, b""), read_bilibili, room).await
        }
        Line::Huya { owner } => {
            socket(router, "https://cdnws.api.huya.com/", "https://www.huya.com", vec![huya_join(*owner)], HUYA_BEAT.to_vec(), read_huya, room).await
        }
        Line::Douyu { room: id } => {
            let id: String = id.chars().filter(char::is_ascii_digit).collect();
            // The port for clients without encryption; nothing but the room's number is told there.
            let to = tokio::time::timeout(Duration::from_secs(8), tokio::net::TcpStream::connect(("danmuproxy.douyu.com", 8601)));
            let to = to.await.map_err(|_| FluxError::Network("网络超时".to_string()))?.map_err(|e| FluxError::Network(e.to_string()))?;
            douyu(to, &id, room).await
        }
    }
}

async fn douyu(mut to: impl AsyncRead + AsyncWrite + Unpin, id: &str, room: &Room) -> FluxResult<()> {
    let broke = |e: std::io::Error| FluxError::Network(e.to_string());
    for word in [format!("type@=loginreq/roomid@={id}/"), format!("type@=joingroup/rid@={id}/gid@=-9999/")] {
        to.write_all(&douyu_packet(&word)).await.map_err(broke)?;
    }
    let mut beat = tokio::time::interval(BEAT);
    // The beats go on by themselves, so the silence is counted across them.
    let mut dead = tokio::time::Instant::now() + SILENCE;
    let (mut kept, mut some) = (Vec::new(), vec![0; 16 * 1024]);
    loop {
        tokio::select! {
            _ = beat.tick() => to.write_all(&douyu_packet("type@=mrkl/")).await.map_err(broke)?,
            got = tokio::time::timeout_at(dead, to.read(&mut some)) => {
                let n = got.map_err(|_| FluxError::Network("网络超时".to_string()))?.map_err(broke)?;
                if n == 0 {
                    return Ok(());
                }
                dead = tokio::time::Instant::now() + SILENCE;
                room.turn(ChatState::On);
                kept.extend_from_slice(&some[..n]);
                room.hear(read_douyu(&mut kept)?);
            }
        }
    }
}

async fn socket(router: &NetworkRouter, url: &str, origin: &str, hello: Vec<Vec<u8>>, beat: Vec<u8>, read: fn(&[u8]) -> Vec<DanmakuItem>, room: &Room) -> FluxResult<()> {
    let headers = HashMap::from([("Origin".to_string(), origin.to_string())]);
    let raw = router.open_socket(url, &headers).await?;
    heed(raw, hello, beat, read, room).await
}

async fn heed(raw: impl AsyncRead + AsyncWrite + Unpin, hello: Vec<Vec<u8>>, beat: Vec<u8>, read: fn(&[u8]) -> Vec<DanmakuItem>, room: &Room) -> FluxResult<()> {
    let mut line = WebSocketStream::from_raw_socket(raw, Role::Client, None).await;
    let broke = |e: tokio_tungstenite::tungstenite::Error| FluxError::Network(e.to_string());
    for word in hello {
        line.send(Message::Binary(word.into())).await.map_err(broke)?;
    }
    let mut beats = tokio::time::interval(BEAT);
    let mut dead = tokio::time::Instant::now() + SILENCE;
    loop {
        tokio::select! {
            _ = beats.tick() => line.send(Message::Binary(beat.clone().into())).await.map_err(broke)?,
            got = tokio::time::timeout_at(dead, line.next()) => match got {
                Ok(Some(Ok(Message::Binary(bytes)))) => {
                    dead = tokio::time::Instant::now() + SILENCE;
                    room.turn(ChatState::On);
                    room.hear(read(&bytes));
                }
                Ok(Some(Ok(Message::Close(_))) | None) => return Ok(()),
                Ok(Some(Ok(_))) => dead = tokio::time::Instant::now() + SILENCE,
                Ok(Some(Err(e))) => return Err(broke(e)),
                Err(_) => return Err(FluxError::Network("网络超时".to_string())),
            },
        }
    }
}

fn said(text: String, color_rgb: u32, mode: u8, sender: String) -> Option<DanmakuItem> {
    let text: String = text.chars().take(120).collect();
    (!text.trim().is_empty()).then(|| DanmakuItem { time_ms: 0, text, color_rgb: color_rgb & 0xFF_FF_FF, mode, sender: Some(sender).filter(|s| !s.is_empty()) })
}

// 哔哩哔哩: a head of 16 bytes, then JSON, or more packets in zlib.

fn bilibili_packet(kind: u32, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + body.len());
    out.extend((16 + body.len() as u32).to_be_bytes());
    out.extend([0, 16, 0, 1]);
    out.extend(kind.to_be_bytes());
    out.extend(1u32.to_be_bytes());
    out.extend(body);
    out
}

/// No honest message is larger once unpacked.
const UNPACKED: u64 = 8 << 20;

fn read_bilibili(bytes: &[u8]) -> Vec<DanmakuItem> {
    let mut out = vec![];
    let mut rest = bytes;
    while rest.len() >= 16 {
        let long = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        let head = u16::from_be_bytes([rest[4], rest[5]]) as usize;
        if head < 16 || long < head || long > rest.len() {
            break;
        }
        let (packed, kind) = (rest[7], rest[11]);
        let body = &rest[head..long];
        rest = &rest[long..];
        if kind != 5 {
            continue;
        }
        if packed == 2 {
            let mut inner = vec![];
            if flate2::read::ZlibDecoder::new(body).take(UNPACKED).read_to_end(&mut inner).is_ok() && inner.get(7) != Some(&2) {
                out.extend(read_bilibili(&inner));
            }
        } else if let Ok(v) = serde_json::from_slice::<Value>(body) {
            if text(&v, "/cmd").starts_with("DANMU_MSG") {
                let mode = match number(&v, "/info/0/1") { 4 => 4, 5 => 5, _ => 1 };
                out.extend(said(text(&v, "/info/1"), number(&v, "/info/0/3") as u32, mode, text(&v, "/info/2/1")));
            }
        }
    }
    out
}

// 斗鱼: a length twice, a kind, then `key@=value/` ended by a zero.

fn douyu_packet(word: &str) -> Vec<u8> {
    let long = (word.len() as u32 + 9).to_le_bytes();
    let mut out = Vec::with_capacity(word.len() + 13);
    out.extend(long);
    out.extend(long);
    out.extend(689u16.to_le_bytes());
    out.extend([0, 0]);
    out.extend(word.as_bytes());
    out.push(0);
    out
}

/// Takes the whole packets out of `kept`.
fn read_douyu(kept: &mut Vec<u8>) -> FluxResult<Vec<DanmakuItem>> {
    let mut out = vec![];
    let mut at = 0;
    while kept.len() >= at + 4 {
        let long = u32::from_le_bytes([kept[at], kept[at + 1], kept[at + 2], kept[at + 3]]) as usize;
        if !(9..1 << 20).contains(&long) {
            return Err(FluxError::ParseError("斗鱼弹幕的格式变了".to_string()));
        }
        let Some(packet) = kept.get(at + 4..at + 4 + long) else { break };
        at += 4 + long;
        let word = String::from_utf8_lossy(&packet[8..long - 1]).into_owned();
        if !word.starts_with("type@=chatmsg/") {
            continue;
        }
        let of = |key: &str| {
            let found = word.split('/').find_map(|p| p.strip_prefix(key)?.strip_prefix("@="));
            found.unwrap_or_default().replace("@S", "/").replace("@A", "@")
        };
        let color = match of("col").as_str() {
            "1" => 0xFF_56_54,
            "2" => 0x1E_87_F0,
            "3" => 0x7A_C8_4B,
            "4" => 0xFF_7F_00,
            "5" => 0x9B_39_F4,
            "6" => 0xFF_69_B4,
            _ => 0xFF_FF_FF,
        };
        out.extend(said(of("txt"), color, 1, of("nn")));
    }
    kept.drain(..at);
    Ok(out)
}

// 虎牙: Tars, fields that each begin with their number and kind.

const HUYA_BEAT: [u8; 9] = [0x00, 0x14, 0x1d, 0x00, 0x0c, 0x2c, 0x36, 0x00, 0x4c];
/// What a push is about when somebody says something.
const HUYA_SAYS: i64 = 1400;

/// Asks for what is told to the room of `owner`: `{ 0: 16, 1: bytes of { 0: [groups], 1: "" } }`.
fn huya_join(owner: u64) -> Vec<u8> {
    let mut ask = vec![0x09, 0x00, 2];
    for group in [format!("live:{owner}"), format!("chat:{owner}")] {
        ask.extend([0x06, group.len() as u8]);
        ask.extend(group.as_bytes());
    }
    ask.extend([0x16, 0]);
    let mut out = vec![0x00, 16, 0x1d, 0x00, 0x00, ask.len() as u8];
    out.extend(ask);
    out
}

#[derive(Debug, Clone, PartialEq)]
enum Tars {
    Int(i64),
    Bytes(Vec<u8>),
    List(Vec<Tars>),
    Struct(Vec<(u8, Tars)>),
    Other,
}

impl Tars {
    fn at(&self, tag: u8) -> Option<&Tars> {
        let Tars::Struct(all) = self else { return None };
        all.iter().find(|(t, _)| *t == tag).map(|(_, v)| v)
    }
    fn int(&self, tag: u8) -> i64 {
        if let Some(Tars::Int(n)) = self.at(tag) { *n } else { 0 }
    }
    fn bytes(&self, tag: u8) -> &[u8] {
        if let Some(Tars::Bytes(b)) = self.at(tag) { b } else { &[] }
    }
    fn text(&self, tag: u8) -> String {
        String::from_utf8_lossy(self.bytes(tag)).into_owned()
    }
}

struct Reader<'a> {
    rest: &'a [u8],
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let (now, rest) = self.rest.split_at_checked(n)?;
        self.rest = rest;
        Some(now)
    }
    fn number(&mut self, n: usize) -> Option<i64> {
        let bytes = self.take(n)?;
        let first = if bytes.first()? & 0x80 != 0 { -1 } else { 0 };
        Some(bytes.iter().fold(first, |v, b| (v << 8) | i64::from(*b)))
    }
    fn head(&mut self) -> Option<(u8, u8)> {
        let b = self.take(1)?[0];
        let tag = if b >> 4 == 15 { self.take(1)?[0] } else { b >> 4 };
        Some((tag, b & 15))
    }
    fn count(&mut self, deep: u8) -> Option<usize> {
        let (_, kind) = self.head()?;
        match self.value(kind, deep)? {
            Tars::Int(n) => usize::try_from(n).ok(),
            _ => None,
        }
    }
    fn value(&mut self, kind: u8, deep: u8) -> Option<Tars> {
        if deep > 24 {
            return None;
        }
        Some(match kind {
            0 => Tars::Int(self.number(1)?),
            1 => Tars::Int(self.number(2)?),
            2 => Tars::Int(self.number(4)?),
            3 => Tars::Int(self.number(8)?),
            4 => self.take(4).map(|_| Tars::Other)?,
            5 => self.take(8).map(|_| Tars::Other)?,
            6 => {
                let n = self.take(1)?[0] as usize;
                Tars::Bytes(self.take(n)?.to_vec())
            }
            7 => {
                let n = usize::try_from(self.number(4)?).ok()?;
                Tars::Bytes(self.take(n)?.to_vec())
            }
            8 => {
                for _ in 0..self.count(deep + 1)? * 2 {
                    let (_, kind) = self.head()?;
                    self.value(kind, deep + 1)?;
                }
                Tars::Other
            }
            9 => {
                let mut all = vec![];
                for _ in 0..self.count(deep + 1)? {
                    let (_, kind) = self.head()?;
                    all.push(self.value(kind, deep + 1)?);
                }
                Tars::List(all)
            }
            10 => Tars::Struct(self.fields(deep + 1)?),
            12 => Tars::Int(0),
            13 => {
                self.head()?;
                let n = self.count(deep + 1)?;
                Tars::Bytes(self.take(n)?.to_vec())
            }
            _ => return None,
        })
    }
    /// Until the struct's end, or that of the message.
    fn fields(&mut self, deep: u8) -> Option<Vec<(u8, Tars)>> {
        let mut all = vec![];
        while !self.rest.is_empty() {
            let (tag, kind) = self.head()?;
            if kind == 11 {
                break;
            }
            all.push((tag, self.value(kind, deep)?));
        }
        Some(all)
    }
}

fn tars(bytes: &[u8]) -> Tars {
    Reader { rest: bytes }.fields(0).map_or(Tars::Other, Tars::Struct)
}

fn read_huya(bytes: &[u8]) -> Vec<DanmakuItem> {
    let message = tars(bytes);
    let inner = tars(message.bytes(1));
    match message.int(0) {
        7 => huya_says(inner.int(1), inner.bytes(2)).into_iter().collect(),
        // Several at once.
        22 => match inner.at(1) {
            Some(Tars::List(all)) => all.iter().filter_map(|m| huya_says(m.int(0), m.bytes(1))).collect(),
            _ => vec![],
        },
        _ => vec![],
    }
}

fn huya_says(about: i64, bytes: &[u8]) -> Option<DanmakuItem> {
    if about != HUYA_SAYS {
        return None;
    }
    let notice = tars(bytes);
    // -1 for the usual.
    let color = notice.at(6).map_or(-1, |f| f.int(0));
    let name = notice.at(0).map(|who| who.text(2)).unwrap_or_default();
    said(notice.text(3), if color > 0 { color as u32 } else { 0xFF_FF_FF }, 1, name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn bilibili_packets_plain_and_packed() {
        let say = json!({ "cmd": "DANMU_MSG:4:0", "info": [[0, 5, 25, 0xFF0000], "你好", [1, "甲"]] }).to_string();
        let mut both = bilibili_packet(5, say.as_bytes());
        both.extend(bilibili_packet(5, br#"{"cmd":"LIKE"}"#));
        let mut pack = flate2::write::ZlibEncoder::new(vec![], Default::default());
        pack.write_all(&both).unwrap();
        let mut packed = bilibili_packet(5, &pack.finish().unwrap());
        packed[7] = 2;
        for bytes in [both, packed] {
            let all = read_bilibili(&bytes);
            assert_eq!(all.len(), 1);
            assert_eq!((all[0].text.as_str(), all[0].mode, all[0].color_rgb, all[0].sender.as_deref()), ("你好", 5, 0xFF0000, Some("甲")));
        }
        assert!(read_bilibili(&[0, 0, 0, 1, 0, 16, 0, 0, 0, 0, 0, 5, 0, 0, 0, 0]).is_empty());
    }

    #[test]
    fn douyu_packets_in_pieces() {
        let whole = [douyu_packet("type@=chatmsg/nn@=乙/txt@=a@Sb@Ac/col@=2/"), douyu_packet("type@=uenter/nn@=丙/")].concat();
        let mut kept = whole[..20].to_vec();
        assert!(read_douyu(&mut kept).unwrap().is_empty());
        kept.extend(&whole[20..]);
        let all = read_douyu(&mut kept).unwrap();
        assert_eq!((all.len(), all[0].text.as_str(), all[0].color_rgb), (1, "a/b@c", 0x1E87F0));
        assert!(kept.is_empty());
        assert!(read_douyu(&mut vec![255; 8]).is_err());
    }

    #[test]
    fn huya_messages_one_and_several() {
        let text = |tag: u8, s: &str| [&[tag << 4 | 6, s.len() as u8], s.as_bytes()].concat();
        let bytes = |tag: u8, b: &[u8]| [&[tag << 4 | 13, 0, 0, b.len() as u8], b].concat();
        // { 0: { 0: 1, 2: name }, 3: words, 6: { 0: colour } }
        let notice = [&[0x0a, 0x00, 1][..], &text(2, "丁"), &[0x0b], &text(3, "好看"), &[0x6a, 0x02, 0, 0, 0xff, 0, 0x0b]].concat();
        let about = [0x05, 0x78];
        let one = [&[0x00, 5, 0x11][..], &about, &bytes(2, &notice)].concat();
        let item = [&[0x0a, 0x01][..], &about, &bytes(1, &notice), &[0x0b]].concat();
        let several = [&text(0, "chat:1")[..], &[0x19, 0x00, 2], &item, &item].concat();
        let frame = |kind: u8, b: &[u8]| [&[0x00, kind][..], &bytes(1, b)].concat();
        let all = read_huya(&frame(7, &one));
        assert_eq!((all[0].text.as_str(), all[0].color_rgb, all[0].sender.as_deref()), ("好看", 0xFF00, Some("丁")));
        assert_eq!(read_huya(&frame(22, &several)).len(), 2);
        assert!(read_huya(&frame(22, &several)[..20]).is_empty());
        assert_eq!(tars(&huya_join(7)).int(0), 16);
    }

    #[tokio::test(start_paused = true)]
    async fn a_line_that_only_takes_beats_is_given_up() {
        // The other end stays open, and reads what it is sent.
        let (near, mut far) = tokio::io::duplex(64);
        tokio::spawn(async move { tokio::io::copy(&mut far, &mut tokio::io::sink()).await });
        let (near2, far2) = tokio::io::duplex(1 << 20);
        let all = async {
            let since = tokio::time::Instant::now();
            assert!(douyu(near, "1", &room()).await.is_err());
            assert!(heed(near2, vec![], vec![0], read_huya, &room()).await.is_err());
            since.elapsed()
        };
        let took = tokio::time::timeout(Duration::from_secs(3600), all).await.expect("given up");
        assert!(took < SILENCE * 2 + BEAT, "{took:?}");
        drop(far2);
    }

    #[tokio::test]
    async fn a_flood_keeps_the_latest_and_leaving_ends_the_wait() {
        let chats = Arc::new(Chats::default());
        let (id, room) = (1, room());
        chats.open.lock().unwrap().insert(id, Open(room.clone(), tokio::spawn(std::future::pending())));
        assert_eq!(chats.next(id).await.unwrap().state, ChatState::Connecting);
        room.hear((0..MOST + 5).filter_map(|i| said(i.to_string(), 0, 1, String::new())).collect());
        let batch = chats.next(id).await.unwrap();
        assert_eq!((batch.items.len(), batch.items[0].text.as_str()), (MOST, "5"));
        let waits = { let chats = chats.clone(); tokio::spawn(async move { loop { if chats.next(id).await.is_err() { break } } }) };
        tokio::time::sleep(Duration::from_millis(30)).await;
        chats.close(id);
        tokio::time::timeout(Duration::from_secs(2), waits).await.expect("ends").unwrap();
    }
}
