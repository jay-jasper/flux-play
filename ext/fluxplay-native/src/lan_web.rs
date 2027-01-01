//! Built-in LAN Web Server: exposes FluxPlay's Bangumi catalog, third-party rules,
//! local library, danmaku, and StreamProxy (HTTP/HLS/MKV-Remux/BT) to any browser on the LAN.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::{Component, Path};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flux_auth::{FavoriteCategory, FavoriteEntry, HistoryEntry};
use flux_core::{FeedRequest, Filters, FluxError, FluxResult, MediaProvider, PlatformId, PlayableSource, PlaybackRequest, RoutePolicy, SearchRequest};
use flux_net::RequestOptions;
use qrcode::{QrCode, render::svg};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;

use crate::{Core, Playable, answer, study};

const WEB_HTML: &str = include_str!("lan_web.html");
const HLS_JS: &str = include_str!("../vendor/hls.js/hls.min.js");
const APP_ICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#38bdf8"/><stop offset="100%" stop-color="#6366f1"/></linearGradient></defs><rect width="512" height="512" rx="116" fill="#0b0f17"/><rect x="36" y="36" width="440" height="440" rx="92" fill="url(#g)" opacity=".18"/><path d="M196 156l172 100-172 100z" fill="url(#g)"/></svg>"##;
const PWA_MANIFEST: &str = r##"{"name":"FluxPlay 随身影院","short_name":"FluxPlay","start_url":"/","display":"standalone","background_color":"#0b0f17","theme_color":"#0b0f17","icons":[{"src":"/icon.svg","sizes":"any","type":"image/svg+xml"}]}"##;

/// The tests stay on this computer.
const BIND: Ipv4Addr = if cfg!(test) { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
/// Connections at a time; each may hold four files, and the system gives an app 256.
const MOST_CLIENTS: usize = 48;
/// How long a device may take to send its request, or to take a piece of the answer.
const SLOW: Duration = if cfg!(test) { Duration::from_secs(1) } else { Duration::from_secs(15) };
/// The shortest PIN for a service that the whole internet can reach.
const TUNNEL_PIN: usize = 6;

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct HandoffState {
    pub platform: String,
    pub item_id: String,
    pub episode_id: String,
    pub title: String,
    pub seconds: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LanWebStatus {
    pub running: bool,
    pub port: u16,
    pub url: String,
    pub has_pin: bool,
    pub qr_svg: String,
}

struct RunningServer {
    port: u16,
    url: String,
    access: Arc<Access>,
    qr_svg: String,
    task: JoinHandle<()>,
}

/// Who may use the service: devices that gave the PIN carry a session's random name.
struct Access {
    pin: String,
    sessions: Mutex<Vec<String>>,
    tries: Mutex<Tries>,
}

#[derive(Default)]
struct Tries {
    failed: u32,
    until: Option<Instant>,
}

#[derive(Debug, PartialEq)]
enum Refused {
    Wrong,
    /// Seconds until the next try.
    Wait(u64),
}

impl Access {
    fn new(pin: &str) -> Self {
        Self { pin: pin.trim().to_string(), sessions: Mutex::default(), tries: Mutex::default() }
    }

    /// A new session for who knows the PIN. The wait is the same for all devices: through a tunnel
    /// they all come from one address.
    fn enter(&self, given: &str, now: Instant) -> Result<String, Refused> {
        let mut tries = self.tries.lock().map_err(|_| Refused::Wrong)?;
        if let Some(left) = tries.until.and_then(|u| u.checked_duration_since(now)).filter(|d| !d.is_zero()) {
            return Err(Refused::Wait(left.as_secs() + 1));
        }
        if !same(given.trim(), &self.pin) {
            tries.failed += 1;
            tries.until = tries.failed.checked_sub(5).map(|n| now + Duration::from_secs((5 << n.min(7)).min(600)));
            return Err(Refused::Wrong);
        }
        *tries = Tries::default();
        let name = random_name();
        let mut sessions = self.sessions.lock().map_err(|_| Refused::Wrong)?;
        if sessions.len() >= 64 {
            sessions.remove(0);
        }
        sessions.push(name.clone());
        Ok(name)
    }

    fn knows(&self, headers: &HashMap<String, String>) -> bool {
        let given = headers.get("cookie").and_then(|c| c.split(';').find_map(|kv| kv.trim().strip_prefix("flux_session=")));
        let Some(given) = given else { return false };
        self.sessions.lock().is_ok_and(|all| all.iter().fold(false, |known, s| same(s, given) | known))
    }
}

/// Compares to the end, so that the time taken does not tell how much was right.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && std::hint::black_box(a.bytes().zip(b.bytes()).fold(0, |diff, (x, y)| diff | (x ^ y))) == 0
}

/// 128 bits from the OS-seeded hasher, as the streams' tokens.
fn random_name() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let part = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", part(), part())
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct PartyChatMsg {
    pub id: u64,
    pub user: String,
    pub text: String,
    pub ts: u64,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct PartyRoom {
    pub room_id: String,
    pub host: String,
    pub platform: String,
    pub item_id: String,
    pub episode_id: String,
    pub title: String,
    pub seconds: f64,
    pub paused: bool,
    pub updated_at: u64,
    pub messages: Vec<PartyChatMsg>,
}

pub struct LanWebManager {
    inner: Mutex<Option<RunningServer>>,
    starting: tokio::sync::Mutex<()>,
    /// The port of the listener that gives televisions their streams, and nothing else.
    for_tv: tokio::sync::Mutex<Option<u16>>,
    /// Where the televisions found last take commands.
    televisions: Mutex<Vec<String>>,
    /// Addresses of subtitles the page was given: the only ones it may load. With the platform they
    /// are of, or none for those of the online search.
    subtitles: Mutex<Vec<(Option<PlatformId>, String)>>,
    handoff: Mutex<Option<HandoffState>>,
    now_playing: Mutex<Option<Value>>,
    remote_cmds: Mutex<Vec<Value>>,
    parties: Mutex<HashMap<String, PartyRoom>>,
}

impl LanWebManager {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
            starting: tokio::sync::Mutex::default(),
            for_tv: tokio::sync::Mutex::default(),
            televisions: Mutex::default(),
            subtitles: Mutex::default(),
            handoff: Mutex::new(None),
            now_playing: Mutex::new(None),
            remote_cmds: Mutex::new(Vec::new()),
            parties: Mutex::new(HashMap::new()),
        }
    }

    /// `null` once nothing plays.
    pub fn set_now_playing(&self, state: Value) {
        if let Ok(mut g) = self.now_playing.lock() {
            *g = (!state.is_null()).then_some(state);
        }
    }

    pub fn remember_televisions(&self, found: &[crate::dlna::DlnaDevice]) {
        if let Ok(mut g) = self.televisions.lock() {
            *g = found.iter().map(|d| d.control_url.clone()).collect();
        }
    }

    fn give_subtitles(&self, of: Option<PlatformId>, urls: impl Iterator<Item = String>) {
        if let Ok(mut g) = self.subtitles.lock() {
            for url in urls {
                g.retain(|(_, known)| *known != url);
                g.push((of, url));
            }
            let over = g.len().saturating_sub(256);
            g.drain(..over);
        }
    }

    fn subtitle_given(&self, url: &str) -> FluxResult<Option<PlatformId>> {
        let known = self.subtitles.lock().ok().and_then(|g| g.iter().find(|(_, u)| u == url).map(|(of, _)| *of));
        known.ok_or_else(|| FluxError::NotFound("这个字幕的地址已经失效，请重新打开视频或重新搜索字幕".to_string()))
    }

    pub fn get_now_playing(&self) -> Option<Value> {
        self.now_playing.lock().ok().and_then(|g| g.clone())
    }

    pub fn push_remote_command(&self, cmd: Value) {
        if let Ok(mut g) = self.remote_cmds.lock() {
            if g.len() >= 32 {
                g.remove(0);
            }
            g.push(cmd);
        }
    }

    pub fn drain_remote_commands(&self) -> Vec<Value> {
        if let Ok(mut g) = self.remote_cmds.lock() {
            std::mem::take(&mut *g)
        } else {
            vec![]
        }
    }

    pub fn upsert_party(&self, room: PartyRoom) -> PartyRoom {
        if let Ok(mut g) = self.parties.lock() {
            let entry = g.entry(room.room_id.clone()).or_insert_with(|| room.clone());
            entry.platform = room.platform.clone();
            entry.item_id = room.item_id.clone();
            entry.episode_id = room.episode_id.clone();
            entry.title = room.title.clone();
            entry.seconds = room.seconds;
            entry.paused = room.paused;
            entry.updated_at = room.updated_at;
            return entry.clone();
        }
        room
    }

    pub fn get_party(&self, room_id: &str) -> Option<PartyRoom> {
        self.parties.lock().ok().and_then(|g| g.get(room_id).cloned())
    }

    pub fn push_party_chat(&self, room_id: &str, user: String, text: String) -> Option<PartyRoom> {
        let mut g = self.parties.lock().ok()?;
        let room = g.get_mut(room_id)?;
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let id = room.messages.last().map_or(1, |m| m.id + 1);
        room.messages.push(PartyChatMsg { id, user, text, ts });
        if room.messages.len() > 60 {
            let drain = room.messages.len() - 60;
            room.messages.drain(0..drain);
        }
        Some(room.clone())
    }

    pub fn set_handoff(&self, state: HandoffState) {
        if let Ok(mut g) = self.handoff.lock() {
            *g = Some(state);
        }
    }

    pub fn get_handoff(&self) -> Option<HandoffState> {
        self.handoff.lock().ok().and_then(|g| g.clone())
    }

    pub fn status(&self) -> LanWebStatus {
        let guard = self.inner.lock().ok();
        match guard.as_deref().and_then(Option::as_ref) {
            Some(s) => LanWebStatus {
                running: true,
                port: s.port,
                url: s.url.clone(),
                has_pin: !s.access.pin.is_empty(),
                qr_svg: s.qr_svg.clone(),
            },
            None => LanWebStatus {
                running: false,
                port: 18999,
                url: String::new(),
                has_pin: false,
                qr_svg: String::new(),
            },
        }
    }

    pub async fn start(&self, core: Arc<Core>, port: u16, pin: String) -> FluxResult<LanWebStatus> {
        let _one = self.starting.lock().await;
        self.stop();
        let port = if port == 0 { 18999 } else { port };
        // The server that just stopped lets go of its port a moment later, as does a program started meanwhile.
        let mut left = 20;
        let listener = loop {
            match TcpListener::bind((BIND, port)).await {
                Ok(listener) => break listener,
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && left > 0 => {
                    left -= 1;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(e) => return Err(FluxError::Network(format!("启动局域网 Web 服务失败（端口 {port}）：{e}"))),
            }
        };
        let actual_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
        let url = lan_url(actual_port);
        let access = Arc::new(Access::new(&pin));
        let server = RunningServer {
            port: actual_port,
            qr_svg: render_qr_svg(&url),
            url,
            access: access.clone(),
            task: tokio::spawn(serve(listener, core, Some(access))),
        };
        if let Ok(mut guard) = self.inner.lock() {
            *guard = Some(server);
        }
        Ok(self.status())
    }

    pub fn stop(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(s) = guard.take() {
                s.task.abort();
            }
        }
    }

    /// Where a television gets `/stream/…`: of the service while it runs, else of a listener that has
    /// nothing else. The service stays off then.
    pub async fn stream_base(&self, core: Arc<Core>) -> FluxResult<String> {
        let status = self.status();
        if status.running {
            return Ok(status.url);
        }
        let mut for_tv = self.for_tv.lock().await;
        let port = match *for_tv {
            Some(port) => port,
            None => {
                let failed = |e: std::io::Error| FluxError::Network(format!("电视连不上这台电脑：{e}"));
                // Any free port: the service can start on its own meanwhile.
                let listener = TcpListener::bind((BIND, 0)).await.map_err(failed)?;
                let port = listener.local_addr().map_err(failed)?.port();
                tokio::spawn(serve(listener, core, None));
                *for_tv.insert(port)
            }
        };
        Ok(lan_url(port))
    }

    /// The port a public address may lead to: of a running service that not everybody can enter.
    pub fn tunnel_port(&self) -> FluxResult<u16> {
        let guard = self.inner.lock().ok();
        let Some(s) = guard.as_deref().and_then(Option::as_ref) else {
            return Err(FluxError::InvalidArgument("请先开启局域网 Web 服务，再开启公网访问".to_string()));
        };
        if !is_strong(&s.access.pin) {
            return Err(FluxError::InvalidArgument(format!("公网访问需要至少 {TUNNEL_PIN} 位的 PIN 码。请先填好 PIN 码，再重新开启局域网 Web 服务")));
        }
        Ok(s.port)
    }
}

/// Whether the PIN may guard a service that the whole internet can reach.
pub fn is_strong(pin: &str) -> bool {
    pin.trim().chars().count() >= TUNNEL_PIN
}

/// Answers devices until the task is aborted; without `access` they get streams alone. Boxed: an
/// answer may itself start a listener for a television.
fn serve(listener: TcpListener, core: Arc<Core>, access: Option<Arc<Access>>) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    Box::pin(async move {
        let places = Arc::new(Semaphore::new(MOST_CLIENTS));
        loop {
            let Ok(place) = places.clone().acquire_owned().await else { return };
            let Ok((socket, _)) = listener.accept().await else {
                // Out of files or a client gone again: both pass.
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            let (core, access) = (core.clone(), access.clone());
            tokio::spawn(async move {
                let _place = place;
                let _ = handle_client(socket, core, access).await;
            });
        }
    })
}

fn lan_url(port: u16) -> String {
    let ip = detect_lan_ip().filter(|_| !cfg!(test)).unwrap_or_else(|| "127.0.0.1".to_string());
    format!("http://{ip}:{port}")
}

fn detect_lan_ip() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if !v4.is_loopback() => Some(v4.to_string()),
        _ => None,
    }
}

fn render_qr_svg(text: &str) -> String {
    QrCode::new(text.as_bytes())
        .map(|code| {
            code.render::<svg::Color>()
                .min_dimensions(180, 180)
                .dark_color(svg::Color("#111827"))
                .light_color(svg::Color("#ffffff"))
                .build()
        })
        .unwrap_or_default()
}

/// The request as far as it came, where its head ends, and how long its body is.
async fn read_request(socket: &mut TcpStream) -> (Vec<u8>, Option<usize>, usize) {
    let mut raw_bytes: Vec<u8> = Vec::with_capacity(8192);
    let mut chunk = [0u8; 4096];
    let mut header_end = None;
    let mut content_len: usize = 0;

    loop {
        let n = socket.read(&mut chunk).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        raw_bytes.extend_from_slice(&chunk[..n]);
        if header_end.is_none() {
            if let Some(pos) = raw_bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = Some(pos + 4);
                let head_str = String::from_utf8_lossy(&raw_bytes[..pos]);
                for line in head_str.lines().skip(1) {
                    if let Some((k, v)) = line.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse::<usize>().unwrap_or(0).min(512 * 1024);
                        }
                    }
                }
            }
        }
        if let Some(end) = header_end {
            if raw_bytes.len() >= end + content_len {
                break;
            }
        }
        if raw_bytes.len() >= 512 * 1024 {
            break;
        }
    }
    (raw_bytes, header_end, content_len)
}

/// Without `access` it is a television's: it gets streams and nothing else.
async fn handle_client(mut socket: TcpStream, core: Arc<Core>, access: Option<Arc<Access>>) -> FluxResult<()> {
    let Ok((raw_bytes, header_end, content_len)) = tokio::time::timeout(SLOW, read_request(&mut socket)).await else {
        return Ok(());
    };
    if raw_bytes.is_empty() {
        return Ok(());
    }
    let split_at = header_end.unwrap_or(raw_bytes.len());
    let head = String::from_utf8_lossy(&raw_bytes[..split_at]);
    let body_end = (split_at + content_len).min(raw_bytes.len());
    let body = String::from_utf8_lossy(&raw_bytes[split_at..body_end]);
    let mut lines = head.lines();
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let target = parts.next().unwrap_or("/");

    let mut headers: HashMap<String, String> = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let (path, query_str) = target.split_once('?').unwrap_or((target, ""));
    let query: HashMap<String, String> = url::form_urlencoded::parse(query_str.as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    // A television cannot give a PIN. Each stream asks for the token in its own address, which only who was given it knows.
    if let Some(rest) = path.strip_prefix("/stream/") {
        let upstream_target = if query_str.is_empty() {
            format!("/{rest}")
        } else {
            format!("/{rest}?{query_str}")
        };
        return proxy_stream(&mut socket, core.streams.addr(), method, &upstream_target, &headers).await;
    }
    let Some(access) = access else {
        return write_response(&mut socket, "404 Not Found", "text/plain", b"Not Found", None).await;
    };

    if path == "/" || path == "/index.html" {
        return write_response(&mut socket, "200 OK", "text/html; charset=utf-8", WEB_HTML.as_bytes(), None).await;
    }
    if path == "/manifest.json" {
        return write_response(&mut socket, "200 OK", "application/manifest+json", PWA_MANIFEST.as_bytes(), None).await;
    }
    if path == "/icon.svg" {
        return write_response(&mut socket, "200 OK", "image/svg+xml", APP_ICON_SVG.as_bytes(), None).await;
    }
    if path == "/hls-1.5.18.min.js" {
        return write_response(&mut socket, "200 OK", "text/javascript; charset=utf-8", HLS_JS.as_bytes(), None).await;
    }

    if is_foreign(&headers, access.pin.is_empty()) {
        let resp = json!({ "ok": false, "error": "请用 FluxPlay 里显示的地址打开这个页面" }).to_string();
        return write_response(&mut socket, "403 Forbidden", "application/json", resp.as_bytes(), None).await;
    }

    if path == "/api/auth" && method == "POST" {
        let given = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| v.get("pin").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_default();
        let (status, resp, cookie) = match access.enter(&given, Instant::now()) {
            _ if access.pin.is_empty() => ("200 OK", json!({ "ok": true }), None),
            Ok(name) => ("200 OK", json!({ "ok": true }), Some(format!("flux_session={name}; Path=/; Max-Age=2592000; HttpOnly; SameSite=Lax"))),
            Err(Refused::Wrong) => ("401 Unauthorized", json!({ "ok": false, "error": "PIN 码不正确" }), None),
            Err(Refused::Wait(secs)) => ("429 Too Many Requests", json!({ "ok": false, "error": format!("PIN 码错误次数太多，请 {secs} 秒后再试") }), None),
        };
        return write_response(&mut socket, status, "application/json", resp.to_string().as_bytes(), cookie.as_deref()).await;
    }

    // PIN check for the API when a PIN is set
    if !access.pin.is_empty() && !access.knows(&headers) {
        let resp = json!({ "ok": false, "auth_required": true, "error": "需要输入访问 PIN 码" }).to_string();
        return write_response(&mut socket, "401 Unauthorized", "application/json", resp.as_bytes(), None).await;
    }

    if let Some(file_name) = path.strip_prefix("/api/study/media/") {
        let decoded = url::form_urlencoded::parse(format!("f={}", file_name.replace('+', "%2B")).as_bytes())
            .next()
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default();
        if !is_file_name(&decoded) {
            return write_response(&mut socket, "400 Bad Request", "text/plain", b"Bad path", None).await;
        }
        let base = core.downloads.download_dir();
        for dir in ["学习卡片", "截图", "剪辑"] {
            if let Ok(file) = tokio::fs::File::open(base.join(dir).join(&decoded)).await {
                let mime = if decoded.ends_with(".mp3") {
                    "audio/mpeg"
                } else if decoded.ends_with(".gif") {
                    "image/gif"
                } else if decoded.ends_with(".mp4") {
                    "video/mp4"
                } else {
                    "image/png"
                };
                return write_file(&mut socket, file, mime, headers.get("range").map(String::as_str)).await;
            }
        }
        return write_response(&mut socket, "404 Not Found", "text/plain", b"Media not found", None).await;
    }

    let json_body = match path {
        "/api/ping" => answer(Ok(json!({ "name": "FluxPlay", "has_pin": !access.pin.is_empty() }))),
        "/api/week" => {
            let day = query.get("day").cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| "1".to_string());
            let req = FeedRequest { channel: Some(day), cursor: None, filters: Filters::new(), count: 30 };
            let res = match core.media("bangumi") {
                Ok(p) => p.fetch_feed(req).await,
                Err(e) => Err(e),
            };
            answer(res)
        }
        "/api/search" => {
            let q = query.get("q").cloned().unwrap_or_default();
            let plat = query.get("platform").cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| "bangumi".to_string());
            let req = SearchRequest { query: q, cursor: None, filters: Filters::new(), count: 24 };
            let res = match core.media(&plat) {
                Ok(p) => p.search(req).await,
                Err(e) => Err(e),
            };
            answer(res)
        }
        "/api/detail" => {
            let plat = query.get("platform").cloned().unwrap_or_else(|| "bangumi".to_string());
            let id = query.get("id").cloned().unwrap_or_default();
            let res = match media_of(&core, &plat, &id) {
                Ok(p) => p.get_detail(&id).await,
                Err(e) => Err(e),
            };
            answer(res)
        }
        "/api/episodes" => {
            let plat = query.get("platform").cloned().unwrap_or_else(|| "bangumi".to_string());
            let id = query.get("id").cloned().unwrap_or_default();
            let res = match media_of(&core, &plat, &id) {
                Ok(p) => p.list_episodes(&id).await,
                Err(e) => Err(e),
            };
            answer(res)
        }
        "/api/resolve" => {
            let plat = query.get("platform").cloned().unwrap_or_default();
            let id = query.get("id").cloned().unwrap_or_default();
            let ep = query.get("ep").cloned().filter(|s| !s.is_empty());
            let quality = query.get("quality").cloned().filter(|s| !s.is_empty());
            let req = PlaybackRequest { item_id: id, episode_id: ep, quality };
            answer(play_for_phone(&core, &plat, req).await)
        }
        "/api/danmaku" => {
            let plat = query.get("platform").cloned().unwrap_or_else(|| "bilibili".to_string());
            let id = query.get("id").cloned().unwrap_or_default();
            let res = match media_of(&core, &plat, &id) {
                Ok(p) => p.fetch_danmaku(&id).await,
                Err(e) => Err(e),
            };
            answer(res)
        }
        "/api/release" => {
            let sid = query.get("sid").map_or("", String::as_str);
            // A television may still play it.
            if !core.cast.lock().is_ok_and(|c| c.contains(sid)) {
                core.streams.unregister(sid);
            }
            answer(Ok(true))
        }
        "/api/torrent_stats" => {
            let sid = query.get("sid").cloned().unwrap_or_default();
            answer(Ok(core.streams.torrent_stats(&sid)))
        }
        "/api/feed" => {
            let plat = query.get("platform").cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| "bangumi".to_string());
            let ch = query.get("channel").cloned().filter(|s| !s.is_empty());
            // A channel of the local videos is a folder.
            let found = match &ch {
                Some(ch) => media_of(&core, &plat, ch),
                None => core.media(&plat),
            };
            let req = FeedRequest { channel: ch, cursor: None, filters: Filters::new(), count: 24 };
            let res = match found {
                Ok(p) => p.fetch_feed(req).await,
                Err(e) => Err(e),
            };
            answer(res)
        }
        "/api/downloads" => answer(Ok(core.downloads.list())),
        "/api/history/record" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let plat_id = parsed.get("platform").and_then(Value::as_str).unwrap_or("bangumi");
            let item_id = parsed.get("item_id").and_then(Value::as_str).unwrap_or_default().to_string();
            let title = parsed.get("title").and_then(Value::as_str).unwrap_or_default().to_string();
            let cover_url = parsed.get("cover_url").and_then(Value::as_str).unwrap_or_default().to_string();
            let ep = parsed.get("episode_id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
            let position_ms = parsed.get("position_ms").and_then(Value::as_u64).unwrap_or(0);
            let duration_ms = parsed.get("duration_ms").and_then(Value::as_u64).unwrap_or(0);
            let now_secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let res = parse_platform_id(plat_id).and_then(|platform| {
                core.auth.upsert_history(HistoryEntry {
                    platform,
                    item_id,
                    title,
                    cover_url,
                    episode_id: ep,
                    position_ms,
                    duration_ms,
                    updated_at_secs: now_secs,
                })
            });
            answer(res)
        }
        "/api/favorites/toggle" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let category = parsed.get("category").and_then(Value::as_str).unwrap_or("video");
            let plat_id = parsed.get("platform").and_then(Value::as_str).unwrap_or("bangumi");
            let item_id = parsed.get("item_id").and_then(Value::as_str).unwrap_or_default().to_string();
            let title = parsed.get("title").and_then(Value::as_str).unwrap_or_default().to_string();
            let author = parsed.get("author").and_then(Value::as_str).unwrap_or_default().to_string();
            let cover_url = parsed.get("cover_url").and_then(Value::as_str).unwrap_or_default().to_string();
            let now_secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let res = FavoriteCategory::parse(category)
                .ok_or_else(|| FluxError::InvalidArgument(format!("未知分类：{category}")))
                .and_then(|cat| {
                    let platform = parse_platform_id(plat_id)?;
                    core.auth.toggle_favorite(FavoriteEntry {
                        category: cat,
                        platform,
                        item_id,
                        title,
                        author,
                        cover_url,
                        added_at_secs: now_secs,
                    })
                });
            answer(res)
        }
        "/api/handoff" if method == "POST" => {
            let parsed = serde_json::from_str::<HandoffState>(&body);
            match parsed {
                Ok(state) => {
                    core.lan_web.set_handoff(state);
                    answer(Ok(true))
                }
                Err(e) => answer::<bool>(Err(FluxError::InvalidArgument(e.to_string()))),
            }
        }
        "/api/handoff" => answer(Ok(core.lan_web.get_handoff())),
        "/api/dlna/discover" => {
            let found = crate::dlna::discover(&core.router).await;
            if let Ok(found) = &found {
                core.lan_web.remember_televisions(found);
            }
            answer(found)
        }
        "/api/dlna/cast" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let ctrl = parsed.get("control_url").and_then(Value::as_str).unwrap_or_default();
            let media = parsed.get("media_url").and_then(Value::as_str).unwrap_or_default();
            let title = parsed.get("title").and_then(Value::as_str).unwrap_or("FluxPlay");
            let res = async {
                if !core.lan_web.televisions.lock().is_ok_and(|all| all.iter().any(|t| t == ctrl)) {
                    return Err(FluxError::InvalidArgument("没有找到这台电视，请重新搜索设备".to_string()));
                }
                let at = core.for_television(&own_stream(&core, media)?).await?;
                crate::dlna::cast(ctrl, &at, title).await
            }
            .await;
            answer(res)
        }
        "/api/rules" => answer(Ok(core.providers.mytv().rules().list())),
        "/api/rules/toggle" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let name = parsed.get("name").and_then(Value::as_str).unwrap_or_default();
            let off = parsed.get("off").and_then(Value::as_bool).unwrap_or(false);
            answer(core.providers.mytv().rules().set_off(name, off))
        }
        "/api/remote/now_playing" => answer(Ok(core.lan_web.get_now_playing())),
        "/api/remote/player" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            core.lan_web.push_remote_command(parsed);
            answer(Ok(true))
        }
        "/api/party/sync" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64);
            let room_id = parsed
                .get("room_id")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("R{:04}", now_ms % 10000));
            let room = PartyRoom {
                room_id,
                host: parsed.get("host").and_then(Value::as_str).unwrap_or("房主").to_string(),
                platform: parsed.get("platform").and_then(Value::as_str).unwrap_or_default().to_string(),
                item_id: parsed.get("item_id").and_then(Value::as_str).unwrap_or_default().to_string(),
                episode_id: parsed.get("episode_id").and_then(Value::as_str).unwrap_or_default().to_string(),
                title: parsed.get("title").and_then(Value::as_str).unwrap_or("一起看房间").to_string(),
                seconds: parsed.get("seconds").and_then(Value::as_f64).unwrap_or(0.0),
                paused: parsed.get("paused").and_then(Value::as_bool).unwrap_or(false),
                updated_at: now_ms,
                messages: vec![],
            };
            answer(Ok(core.lan_web.upsert_party(room)))
        }
        "/api/party/state" => {
            let room_id = query.get("room").cloned().unwrap_or_default();
            answer(Ok(core.lan_web.get_party(&room_id)))
        }
        "/api/party/chat" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let room_id = parsed.get("room_id").and_then(Value::as_str).unwrap_or_default();
            let user = parsed.get("user").and_then(Value::as_str).unwrap_or("观众").to_string();
            let text = parsed.get("text").and_then(Value::as_str).unwrap_or_default().trim().to_string();
            if text.is_empty() {
                answer::<Option<PartyRoom>>(Err(FluxError::InvalidArgument("消息不能为空".into())))
            } else {
                answer(Ok(core.lan_web.push_party_chat(room_id, user, text)))
            }
        }
        "/api/remote/privacy" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let action = parsed.get("action").and_then(Value::as_str).unwrap_or("disguise");
            // The interface does it, so that its switches show what is.
            match action {
                "disguise" | "office" | "hide" | "restore" => {
                    crate::privacy::push_event("remote", action, 1);
                    answer(Ok(true))
                }
                _ => answer::<bool>(Err(FluxError::InvalidArgument(format!("未知操作：{action}")))),
            }
        }
        "/api/study/stats" => {
            let today = query.get("day").cloned().unwrap_or_default();
            answer(study::state(&core.auth).map(|s| {
                let now = study::now_ms();
                let due = s.cards.iter().filter(|c| c.get("dueAt").and_then(Value::as_u64).unwrap_or(0) <= now).count();
                let (streak, count) = study::standing(&s.log, &today);
                json!({ "total": s.cards.len(), "due": due, "todayCount": count, "streak": streak })
            }))
        }
        "/api/study/cards" => answer(study::state(&core.auth).map(|s| s.cards)),
        "/api/study/add_card" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            // What a phone may say of a card; the rest is the app's.
            let said = ["word", "reading", "meaning", "level", "sentence", "translation", "grammar", "animeTitle"]
                .into_iter()
                .filter_map(|k| Some((k.to_string(), json!(parsed.get(k)?.as_str()?))));
            answer(study::add(&core.auth, Value::Object(said.collect())))
        }
        "/api/study/delete_card" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            answer(study::remove(&core.auth, parsed.get("id").and_then(Value::as_str).unwrap_or_default()))
        }
        "/api/skip_times" => {
            let title = query.get("title").cloned().unwrap_or_default();
            let ep = query.get("ep").and_then(|s| s.parse::<u32>().ok()).unwrap_or(1);
            answer(crate::tools::fetch_skip_times(&core.router, &title, ep).await)
        }
        "/api/subtitles/search" => {
            let q = query.get("q").cloned().unwrap_or_default();
            let found = crate::tools::search_online_subtitles(&core.router, &q).await;
            if let Ok(found) = &found {
                core.lan_web.give_subtitles(None, found.iter().map(|s| s.url.clone()));
            }
            answer(found)
        }
        "/api/subtitles/load" => {
            let u = query.get("url").cloned().unwrap_or_default();
            match core.lan_web.subtitle_given(&u) {
                Ok(None) => answer(crate::tools::download_online_subtitle(&core.router, &u).await),
                Ok(Some(PlatformId::Local)) => answer(core.providers.local().subtitle(&u).await),
                Ok(Some(of)) => {
                    let file = core.router.get_text(of.default_route_policy(), &u, &Default::default()).await;
                    answer(file.map(|f| flux_providers::subtitles::parse(&f)))
                }
                Err(e) => answer::<()>(Err(e)),
            }
        }
        "/api/clip" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let media = parsed.get("url").and_then(Value::as_str).unwrap_or_default();
            let start = parsed.get("start").and_then(Value::as_f64).unwrap_or(0.0);
            let dur = parsed.get("duration").and_then(Value::as_f64).unwrap_or(5.0);
            let fmt = parsed.get("format").and_then(Value::as_str).unwrap_or("gif");
            let name = parsed.get("name").and_then(Value::as_str).unwrap_or("clip");
            let dir = core.downloads.download_dir();
            let made = match own_stream(&core, media) {
                Ok(url) => crate::tools::export_clip(&dir, &url, start, dur, fmt, name).await,
                Err(e) => Err(e),
            };
            let res = made.map(|p| {
                let file = std::path::Path::new(&p)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_string();
                json!({ "path": p, "file": file, "url": format!("/api/study/media/{file}") })
            });
            answer(res)
        }
        "/api/cache/stats" => answer(Ok(crate::tools::cache_stats(&core))),
        "/api/cache/clear" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let max_mb = parsed.get("max_mb").and_then(Value::as_u64).unwrap_or(0);
            answer(Ok(crate::tools::clear_cache_lru(&core, max_mb).await))
        }
        "/api/diagnostics" => answer(Ok(crate::tools::run_diagnostics(&core).await)),
        "/api/growth_report" => {
            let today = query.get("day").cloned().unwrap_or_default();
            let zone = query.get("zone").and_then(|z| z.parse().ok()).unwrap_or(0);
            answer(crate::tools::growth_report(&core, &today, zone))
        }
        "/api/study/summarize" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let title = parsed.get("title").and_then(Value::as_str).unwrap_or_default();
            let transcript = parsed.get("transcript").and_then(Value::as_str).unwrap_or_default();
            answer(summarize_with_ai(&core, title, transcript).await)
        }
        "/api/study/roleplay" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let words: Vec<String> = parsed
                .get("words")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            let history: Vec<Value> = parsed
                .get("history")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            answer(roleplay_with_ai(&core, &words, &history).await)
        }
        "/api/study/explain" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let line = parsed.get("line").and_then(Value::as_str).unwrap_or_default().trim().to_string();
            let res = explain_line_with_ai(&core, &line).await;
            answer(res)
        }
        "/api/study/review" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let id = parsed.get("id").and_then(Value::as_str).unwrap_or_default();
            let quality = parsed.get("quality").and_then(Value::as_u64).unwrap_or(4);
            let today = parsed.get("day").and_then(Value::as_str).unwrap_or_default();
            answer(study::review(&core.auth, id, quality, today))
        }
        // The page plays videos; what else there is opens on the computer.
        "/api/favorites" => {
            let mut all = core.auth.list_favorites(None);
            all.retain(|f| matches!(f.category, FavoriteCategory::Video | FavoriteCategory::Drama) && core.providers.media(f.platform).is_some());
            answer(Ok(all))
        }
        "/api/history" => {
            let mut all = core.auth.list_history(None, 100);
            all.retain(|h| core.providers.media(h.platform).is_some() && !(h.item_id.starts_with("comic:") || h.item_id.starts_with("book:")));
            all.truncate(50);
            answer(Ok(all))
        }
        _ => {
            return write_response(&mut socket, "404 Not Found", "application/json", br#"{"ok":false,"error":"Not Found"}"#, None).await;
        }
    };

    write_response(&mut socket, "200 OK", "application/json; charset=utf-8", json_body.as_bytes(), None).await
}

/// Whether a website sent the request by way of a browser in the home network: it comes from another
/// page, or, where no PIN keeps it out, to a name of the internet that leads here.
fn is_foreign(headers: &HashMap<String, String>, open: bool) -> bool {
    let host = headers.get("host").map(|h| h.to_ascii_lowercase()).unwrap_or_default();
    let origin = headers.get("origin").map(|o| o.to_ascii_lowercase());
    origin.is_some_and(|o| o.split_once("://").is_none_or(|(_, from)| from != host)) || (open && !is_home_name(&host))
}

/// An address, or a name that only the home network or Tailscale gives.
fn is_home_name(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    name.parse::<IpAddr>().is_ok()
        || (!name.is_empty() && !name.contains('.'))
        || [".local", ".lan", ".home.arpa", ".ts.net"].iter().any(|end| name.ends_with(end))
}

/// A name of a file, and no way to another folder.
fn is_file_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!((parts.next(), parts.next()), (Some(Component::Normal(only)), None) if only == name) && !name.contains(['/', '\\', '\0'])
}

/// The platform, for an `id` the page may ask it for: of this computer, only what the user added or downloaded.
fn media_of(core: &Core, platform: &str, id: &str) -> FluxResult<Arc<dyn MediaProvider>> {
    let media = core.media(platform)?;
    if media.id() != PlatformId::Local {
        return Ok(media);
    }
    let path = Path::new(id);
    let mut shelves = core.providers.local().folders();
    shelves.push(core.downloads.download_dir().to_string_lossy().into_owned());
    let inside = shelves.iter().any(|s| !s.is_empty() && path.starts_with(s)) || core.downloads.list().iter().any(|d| path == Path::new(&d.save_path));
    if inside && !path.components().any(|c| c == Component::ParentDir) {
        return Ok(media);
    }
    Err(FluxError::InvalidArgument("手机只能播放「本地视频」里添加的文件夹和下载好的视频".to_string()))
}

/// The address on this computer of a stream the page plays at `/stream/…`.
fn own_stream(core: &Core, url: &str) -> FluxResult<String> {
    let rest = url.strip_prefix("/stream/").ok_or_else(|| FluxError::InvalidArgument("这个视频不能这样用，请先播放它".to_string()))?;
    Ok(format!("http://{}/{rest}", core.streams.addr()))
}

/// A browser may load a playlist from its own site alone, and over HTTPS nothing of HTTP: each goes through here.
async fn play_source(core: &Core, source: PlayableSource) -> FluxResult<Playable> {
    let playlist = source.mime_type.contains("mpegurl").then(|| source.clone());
    let mut playable = core.play(source).await?;
    if let (Some(source), true) = (playlist, playable.session_id.is_empty()) {
        let stream = core.streams.register_playlist(source);
        (playable.session_id, playable.url) = (stream.session_id, stream.local_url);
    }
    Ok(playable)
}

/// As the app plays it, at an address that a phone can open.
async fn play_for_phone(core: &Core, platform: &str, req: PlaybackRequest) -> FluxResult<Playable> {
    let media = media_of(core, platform, &req.item_id)?;
    let of = media.id();
    let mut playable = if of == PlatformId::Local {
        if let Some(ep) = &req.episode_id {
            media_of(core, platform, ep)?;
        }
        core.play_file(&req).await?
    } else {
        play_source(core, media.resolve_playback(req).await?).await?
    };
    if let Some(file) = url::Url::parse(&playable.url).ok().filter(|u| u.scheme() == "file").and_then(|u| u.to_file_path().ok()) {
        let stream = core.streams.share_file(&file)?;
        (playable.session_id, playable.url) = (stream.session_id, stream.local_url);
    }
    if let Err(e) = core.streams.ready(&playable.session_id, 0.0).await {
        core.streams.unregister(&playable.session_id);
        return Err(e);
    }
    if let Some(rest) = playable.url.strip_prefix(&format!("http://{}/", core.streams.addr())) {
        playable.url = format!("/stream/{rest}");
        // A phone may just go away: what it does not ask for any more is closed.
        core.streams.close_when_idle(&playable.session_id, Duration::from_secs(600));
    }
    core.lan_web.give_subtitles(Some(of), playable.subtitles.iter().filter_map(|s| s.url.clone()));
    Ok(playable)
}

async fn write_response(
    socket: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    set_cookie: Option<&str>,
) -> FluxResult<()> {
    // The player library's address names its version.
    let keep = if content_type.starts_with("text/javascript") { "public, max-age=31536000, immutable" } else { "no-cache" };
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: {keep}\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(c) = set_cookie {
        head.push_str(&format!("Set-Cookie: {c}\r\n"));
    }
    head.push_str("\r\n");
    for piece in std::iter::once(head.as_bytes()).chain(body.chunks(64 * 1024)) {
        if !send(socket, piece).await {
            break;
        }
    }
    Ok(())
}

/// Whether the device took it in time.
async fn send(socket: &mut TcpStream, piece: &[u8]) -> bool {
    matches!(tokio::time::timeout(SLOW, socket.write_all(piece)).await, Ok(Ok(())))
}

/// The bytes `from..=to` a player asks for; `None` for all of them.
fn byte_range(header: Option<&str>, len: u64) -> Option<(u64, u64)> {
    let (from, to) = header?.strip_prefix("bytes=")?.split_once('-')?;
    let last = len.checked_sub(1)?;
    let (from, to) = match (from.trim(), to.trim()) {
        ("", tail) => (len.saturating_sub(tail.parse().ok()?), last),
        (from, "") => (from.parse().ok()?, last),
        (from, to) => (from.parse().ok()?, to.parse::<u64>().ok()?.min(last)),
    };
    (from <= to).then_some((from, to))
}

/// Safari plays sound and video only where it gets the part it asks for.
async fn write_file(socket: &mut TcpStream, mut file: tokio::fs::File, mime: &str, range: Option<&str>) -> FluxResult<()> {
    let failed = |e: std::io::Error| FluxError::Internal(e.to_string());
    let len = file.metadata().await.map_err(failed)?.len();
    let part = byte_range(range, len);
    let (from, count) = part.map_or((0, len), |(from, to)| (from, to - from + 1));
    let status = match part {
        Some((from, to)) => format!("206 Partial Content\r\nContent-Range: bytes {from}-{to}/{len}"),
        None => "200 OK".to_string(),
    };
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {count}\r\nAccept-Ranges: bytes\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n");
    file.seek(std::io::SeekFrom::Start(from)).await.map_err(failed)?;
    let mut file = file.take(count);
    let mut piece = vec![0; 64 * 1024];
    let mut more = send(socket, head.as_bytes()).await;
    while more {
        let n = file.read(&mut piece).await.map_err(failed)?;
        more = n > 0 && send(socket, &piece[..n]).await;
    }
    Ok(())
}

/// Transparently forwards `/stream/*` requests (including `Range`) to the local `StreamProxy`.
async fn proxy_stream(
    client: &mut TcpStream,
    proxy_addr: SocketAddr,
    method: &str,
    target: &str,
    headers: &HashMap<String, String>,
) -> FluxResult<()> {
    let Ok(mut upstream) = TcpStream::connect(proxy_addr).await else {
        return write_response(client, "502 Bad Gateway", "text/plain", b"StreamProxy unavailable", None).await;
    };
    let mut req = format!("{method} {target} HTTP/1.1\r\nHost: {proxy_addr}\r\nConnection: close\r\n");
    if let Some(range) = headers.get("range") {
        req.push_str(&format!("Range: {range}\r\n"));
    }
    req.push_str("\r\n");
    if upstream.write_all(req.as_bytes()).await.is_err() {
        return Ok(());
    }
    let _ = tokio::io::copy(&mut upstream, client).await;
    Ok(())
}

fn parse_platform_id(id: &str) -> FluxResult<PlatformId> {
    PlatformId::parse(id).ok_or_else(|| FluxError::InvalidArgument(format!("未知平台：{id}")))
}

async fn explain_line_with_ai(core: &Core, line: &str) -> FluxResult<Value> {
    if line.is_empty() {
        return Err(FluxError::InvalidArgument("请输入需要解析的外语句子或生词".into()));
    }
    let prompt = "你是外语学习助手。请将用户输入的外语句子或词汇拆解为严格 JSON：{\"translation\":\"自然中文翻译\",\"grammar\":\"一句话语法或用法要点\",\"words\":[{\"word\":\"词形\",\"reading\":\"假名/音标\",\"meaning\":\"中文释义\",\"level\":\"N3/CET4等\"}]}。只返回 JSON，不要 markdown 代码块。";
    call_ai_json(core, prompt, vec![json!({ "role": "user", "content": line })]).await
}

/// Asks the model chosen on the desktop for JSON.
async fn call_ai_json(core: &Core, system: &str, messages: Vec<Value>) -> FluxResult<Value> {
    let or = |key: &str, usual: &str| {
        let set = study::ui_setting(&core.auth, key);
        if set.trim().is_empty() { usual.to_string() } else { set.trim().to_string() }
    };
    let base = or("ai_base_url", "https://api.deepseek.com/v1");
    let model = or("ai_model", "deepseek-chat");
    let key = or("ai_api_key", "");
    if key.is_empty() && !base.contains("127.0.0.1") && !base.contains("localhost") {
        return Err(FluxError::AuthRequired("请先在桌面端「设置 → AI 与学习」配置 API Key".into()));
    }
    let mut all = vec![json!({ "role": "system", "content": system })];
    all.extend(messages);
    let payload = json!({ "model": model, "temperature": 0.3, "messages": all });
    let mut headers = HashMap::new();
    if !key.is_empty() {
        headers.insert("Authorization".to_string(), format!("Bearer {key}"));
    }
    let opts = RequestOptions { headers, timeout: std::time::Duration::from_secs(60), max_retries: 0 };
    let endpoint = format!("{}/chat/completions", base.trim_end_matches('/'));
    let resp = core
        .router
        .post_bytes(RoutePolicy::Direct, &endpoint, "application/json", payload.to_string().into_bytes(), &opts)
        .await?;
    let v: Value = serde_json::from_slice(&resp.body).unwrap_or_default();
    if resp.status >= 400 {
        let why = v.pointer("/error/message").and_then(Value::as_str).unwrap_or_default();
        return Err(FluxError::Network(format!("AI 没有回答（HTTP {}）{why}", resp.status)));
    }
    let content = v.pointer("/choices/0/message/content").and_then(Value::as_str).unwrap_or_default().trim();
    let clean = content.trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
    serde_json::from_str::<Value>(clean).map_err(|_| FluxError::ParseError("AI 的回答格式不对，请再试一次".into()))
}

async fn summarize_with_ai(core: &Core, title: &str, transcript: &str) -> FluxResult<Value> {
    if transcript.trim().is_empty() {
        return Err(FluxError::InvalidArgument("请先在线挂载字幕后再生成 AI 总结".into()));
    }
    let clipped: String = transcript.chars().take(12000).collect();
    let sys = r#"你是专业视频内容分析师。根据带时间戳的字幕，严格输出纯 JSON：{"summary":"100字内核心总结","keypoints":["要点1","要点2","要点3"],"chapters":[{"time_sec":12,"title":"章节短标题","desc":"一句话简介"}]}"#;
    call_ai_json(
        core,
        sys,
        vec![json!({ "role": "user", "content": format!("视频标题：{title}\n字幕：\n{clipped}") })],
    )
    .await
}

async fn roleplay_with_ai(core: &Core, words: &[String], history: &[Value]) -> FluxResult<Value> {
    let w = if words.is_empty() { "日常问候".to_string() } else { words.join("、") };
    let sys = format!(
        r#"你是轻松有趣的动漫/影视外语口语陪练伙伴。用目标外语自然对话并引导运用这些生词：{w}。严格返回纯 JSON：{{"reply":"外语回复(1~2句)","translation":"中文翻译","feedback":"对用户上一句的简短点评或表达建议"}}"#
    );
    let msgs = if history.is_empty() {
        vec![json!({ "role": "user", "content": "请开始一段简短有趣的日常情景对话，先打招呼并提一个问题。" })]
    } else {
        history.to_vec()
    };
    call_ai_json(core, &sys, msgs).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn party_room_and_remote_commands_roundtrip() {
        let mgr = LanWebManager::new();
        assert!(mgr.get_now_playing().is_none());
        mgr.set_now_playing(json!({ "title": "葬送的芙莉莲", "position": 42.5 }));
        assert_eq!(mgr.get_now_playing().unwrap()["title"], "葬送的芙莉莲");
        mgr.set_now_playing(Value::Null);
        assert!(mgr.get_now_playing().is_none());

        mgr.push_remote_command(json!({ "action": "toggle_play" }));
        mgr.push_remote_command(json!({ "action": "seek_delta", "value": 10 }));
        let cmds = mgr.drain_remote_commands();
        assert_eq!(cmds.len(), 2);
        assert_eq!(cmds[0]["action"], "toggle_play");
        assert!(mgr.drain_remote_commands().is_empty());

        let room = mgr.upsert_party(PartyRoom {
            room_id: "R1024".into(),
            host: "房主".into(),
            platform: "bangumi".into(),
            item_id: "123".into(),
            episode_id: "1".into(),
            title: "测试番剧".into(),
            seconds: 120.0,
            paused: false,
            updated_at: 1,
            messages: vec![],
        });
        assert_eq!(room.room_id, "R1024");
        let after = mgr.push_party_chat("R1024", "小明".into(), "前方高能！".into()).unwrap();
        assert_eq!(after.messages.len(), 1);
        assert_eq!(after.messages[0].text, "前方高能！");
    }

    #[test]
    fn guessing_the_pin_takes_ever_longer_and_only_a_session_enters() {
        let access = Access::new(" 2468 ");
        let mut now = Instant::now();
        for _ in 0..5 {
            assert_eq!(access.enter("0000", now), Err(Refused::Wrong));
        }
        assert_eq!(access.enter("0001", now), Err(Refused::Wait(6)));
        // Also the right one: else it would tell that it is.
        assert!(matches!(access.enter("2468", now), Err(Refused::Wait(_))));
        let start = now;
        for _ in 0..50 {
            now += Duration::from_secs(601);
            assert_eq!(access.enter("0000", now), Err(Refused::Wrong));
            assert!(matches!(access.enter("0000", now + Duration::from_secs(4)), Err(Refused::Wait(_))));
        }
        assert!(matches!(access.enter("0000", now + Duration::from_secs(590)), Err(Refused::Wait(_))) && now > start);
        let name = access.enter("2468", now + Duration::from_secs(601)).unwrap();
        assert_eq!(access.enter("1", now), Err(Refused::Wrong), "the count starts again");

        let knows = |cookie: &str| access.knows(&HashMap::from([("cookie".to_string(), cookie.to_string())]));
        assert!(knows(&format!("foo=1; flux_session={name}; bar=2")));
        assert!(!knows("flux_pin=2468") && !knows("flux_session=2468") && !knows("flux_session=") && !access.knows(&HashMap::new()));
    }

    #[test]
    fn other_websites_are_kept_out() {
        let of = |host: &str, origin: &str, open: bool| {
            let mut h = HashMap::from([("host".to_string(), host.to_string())]);
            if !origin.is_empty() {
                h.insert("origin".into(), origin.into());
            }
            is_foreign(&h, open)
        };
        for host in ["192.168.1.5:18999", "[fe80::1]:18999", "localhost:18999", "My-Mac.local:18999", "mac.tail1234.ts.net"] {
            assert!(!of(host, "", true) && !of(host, &format!("http://{host}"), true), "{host}");
        }
        assert!(of("192.168.1.5:18999", "http://evil.example", true) && of("192.168.1.5:18999", "null", false));
        assert!(of("192.168.1.5:18999", "http://192.168.1.5:3000", false));
        assert!(of("rebound.evil.example:18999", "", true) && of("", "", true));
        // With a PIN it may have a name of its own.
        assert!(!of("a-b.trycloudflare.com", "https://a-b.trycloudflare.com", false));
    }

    #[test]
    fn names_and_ranges_of_files() {
        assert!(is_file_name("卡片 1.mp3") && is_file_name("a..b.png"));
        for bad in ["", ".", "..", "/etc/passwd", "../x", "a/b", "a/", "a\\b"] {
            assert!(!is_file_name(bad), "{bad}");
        }
        assert_eq!(byte_range(Some("bytes=0-1"), 10), Some((0, 1)));
        assert_eq!(byte_range(Some("bytes=4-"), 10), Some((4, 9)));
        assert_eq!(byte_range(Some("bytes=-3"), 10), Some((7, 9)));
        assert_eq!(byte_range(Some("bytes=2-99"), 10), Some((2, 9)));
        for none in [Some("bytes=10-"), Some("bytes=5-2"), Some("x"), None] {
            assert_eq!(byte_range(none, 10), None);
        }
        assert_eq!(byte_range(Some("bytes=0-"), 0), None);
    }

    /// Each tab of the page asks a platform that has videos.
    #[test]
    fn the_page_offers_platforms_there_are() {
        let home = Home::new("tabs");
        let list = WEB_HTML.split("const PLATFORMS = [").nth(1).unwrap().split("];").next().unwrap();
        let ids: Vec<&str> = list.split("id: \"").skip(1).map(|p| p.split('"').next().unwrap()).collect();
        assert!(ids.len() >= 5);
        for id in ids {
            assert!(home.core().media(id).is_ok(), "{id}");
        }
    }

    /// An engine with a folder of its own, which goes with it.
    struct Home {
        dir: std::path::PathBuf,
        engine: crate::FluxEngine,
    }

    impl Home {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("flux_lan_{name}_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let engine = crate::FluxEngine::new(dir.display().to_string());
            engine.set_download_dir(dir.join("dl").display().to_string());
            Self { dir, engine }
        }

        fn core(&self) -> Arc<Core> {
            self.engine.core.clone()
        }

        /// Runs as the interface's calls do, on a worker of the engine.
        fn run<T: Send + 'static>(&self, work: impl Future<Output = T> + Send + 'static) -> T {
            self.engine.rt.block_on(self.engine.rt.spawn(work)).unwrap()
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    async fn ask(port: u16, method: &str, target: &str, more: &str, body: &str) -> String {
        let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
        let head = format!("{method} {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: {}\r\n{more}\r\n{body}", body.len());
        s.write_all(head.as_bytes()).await.unwrap();
        let mut out = vec![];
        let _ = s.read_to_end(&mut out).await;
        String::from_utf8_lossy(&out).into_owned()
    }

    fn encoded(text: &str) -> String {
        url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
    }

    #[test]
    fn a_page_without_pin_gets_no_file_or_address_of_its_own_choice() {
        let home = Home::new("files");
        home.engine.set_login("douyin".into(), "sessionid=FAKE_COOKIE_123".into());
        let (core, dir) = (home.core(), home.dir.clone());
        let clips = dir.join("dl").join("剪辑");
        std::fs::create_dir_all(&clips).unwrap();
        std::fs::write(clips.join("a b.mp4"), "0123456789").unwrap();
        std::fs::write(dir.join("film.mp4"), "secret").unwrap();
        home.run(async move {
            let port = core.lan_web.start(core.clone(), free_port(), String::new()).await.unwrap().port;
            let state = encoded(&dir.join("fluxplay_state.json").display().to_string());
            assert!(dir.join("fluxplay_state.json").is_file());
            let got = ask(port, "GET", &format!("/api/study/media/{state}"), "", "").await;
            assert!(got.starts_with("HTTP/1.1 400") && !got.contains("FAKE_COOKIE_123"), "{got}");
            let got = ask(port, "GET", "/api/study/media/a%20b.mp4", "Range: bytes=2-4\r\n", "").await;
            assert!(got.starts_with("HTTP/1.1 206") && got.contains("Content-Range: bytes 2-4/10") && got.ends_with("\r\n\r\n234"), "{got}");
            assert!(ask(port, "GET", "/api/study/media/a%20b.mp4", "", "").await.ends_with("\r\n\r\n0123456789"));

            let film = url::Url::from_file_path(dir.join("film.mp4")).unwrap();
            let got = ask(port, "POST", "/api/clip", "", &json!({ "url": film.as_str() }).to_string()).await;
            assert!(got.contains("请先播放它"), "{got}");
            let order = json!({ "control_url": "http://127.0.0.1:1/x", "media_url": "/stream/s1?t=1" }).to_string();
            assert!(ask(port, "POST", "/api/dlna/cast", "", &order).await.contains("重新搜索设备"));
            assert!(ask(port, "GET", "/api/subtitles/load?url=http%3A%2F%2F127.0.0.1%3A1%2F", "", "").await.contains("已经失效"));
            assert!(ask(port, "POST", "/api/cache/clear", "Origin: http://evil.example\r\n", "").await.starts_with("HTTP/1.1 403"));
        });
    }

    #[test]
    fn phones_play_local_videos_of_the_added_folders_alone() {
        let home = Home::new("local");
        let films = home.dir.join("films");
        std::fs::create_dir_all(&films).unwrap();
        for file in [films.join("一.mp4"), home.dir.join("private.mp4")] {
            std::fs::write(file, "0123456789").unwrap();
        }
        let (core, dir) = (home.core(), home.dir.clone());
        core.providers.local().add_folder(&films.display().to_string()).unwrap();
        home.run(async move {
            let port = core.lan_web.start(core.clone(), free_port(), String::new()).await.unwrap().port;
            let resolve = |path: std::path::PathBuf| format!("/api/resolve?platform=local&id={}", encoded(&path.display().to_string()));
            let got = ask(port, "GET", &resolve(films.join("一.mp4")), "", "").await;
            let url = got.split("\"url\":\"").nth(1).and_then(|u| u.split('"').next()).unwrap_or_default().to_string();
            assert!(url.starts_with("/stream/f"), "{got}");
            assert!(ask(port, "GET", &url, "", "").await.ends_with("0123456789"));
            for other in [dir.join("private.mp4"), films.join("../private.mp4")] {
                assert!(ask(port, "GET", &resolve(other), "", "").await.contains("\"ok\":false"));
            }
            let feed = format!("/api/feed?platform=local&channel={}", encoded(&dir.display().to_string()));
            assert!(ask(port, "GET", &feed, "", "").await.contains("\"ok\":false"));
            assert!(ask(port, "GET", "/api/feed?platform=local", "", "").await.contains("\"ok\":true"));
        });
    }

    #[test]
    fn a_phone_gets_playlists_through_here_and_what_it_can_play() {
        let home = Home::new("relay");
        let core = home.core();
        for (platform, id) in [("bilibili", "BV1"), ("ximalaya", "9"), ("local", "book:x")] {
            home.engine.record_history(platform.into(), id.into(), "t".into(), String::new(), String::new(), 1.0, 2.0);
        }
        home.run(async move {
            let source = PlayableSource {
                urls: vec!["http://video.example/a.m3u8".into()],
                mime_type: "application/vnd.apple.mpegurl".into(),
                ..PlayableSource::page(String::new(), RoutePolicy::Direct)
            };
            let playable = play_source(&core, source).await.unwrap();
            assert!(playable.url.starts_with(&format!("http://{}/m/", core.streams.addr())), "{}", playable.url);
            let port = core.lan_web.start(core.clone(), free_port(), String::new()).await.unwrap().port;
            let got = ask(port, "GET", "/api/history", "", "").await;
            assert!(got.contains("BV1") && !got.contains("ximalaya") && !got.contains("book:"), "{got}");
        });
    }

    #[test]
    fn the_service_starts_again_while_it_runs_and_asks_for_the_pin() {
        let home = Home::new("pin");
        let core = home.core();
        home.run(async move {
            let port = free_port();
            assert!(core.lan_web.tunnel_port().is_err());
            for _ in 0..20 {
                core.lan_web.start(core.clone(), port, "2468".into()).await.unwrap();
                ask(port, "GET", "/icon.svg", "", "").await;
            }
            assert!(core.lan_web.tunnel_port().unwrap_err().to_string().contains("6 位"));
            core.lan_web.start(core.clone(), port, "猫 2468".into()).await.unwrap();
            assert_eq!(core.lan_web.tunnel_port().unwrap(), port);

            assert!(ask(port, "GET", "/api/ping?pin=%E7%8C%AB%202468", "", "").await.starts_with("HTTP/1.1 401"));
            let got = ask(port, "POST", "/api/auth", "", r#"{"pin":"猫 2468"}"#).await;
            let cookie = got.split("Set-Cookie: ").nth(1).and_then(|c| c.split(';').next()).unwrap().to_string();
            assert!(got.contains("Max-Age=") && !got.contains("2468"), "{got}");
            let mine = format!("Cookie: {cookie}\r\n");
            assert!(ask(port, "GET", "/api/ping", &mine, "").await.starts_with("HTTP/1.1 200"));
            for _ in 0..5 {
                assert!(ask(port, "POST", "/api/auth", "", r#"{"pin":"1"}"#).await.starts_with("HTTP/1.1 401"));
            }
            let got = ask(port, "POST", "/api/auth", "", r#"{"pin":"2"}"#).await;
            assert!(got.starts_with("HTTP/1.1 429") && got.contains("秒后再试") && got.contains("\"ok\":false"), "{got}");
            // Who is in stays in.
            assert!(ask(port, "GET", "/api/ping", &mine, "").await.starts_with("HTTP/1.1 200"));
        });
    }

    #[test]
    fn a_television_gets_streams_and_nothing_else() {
        let home = Home::new("tv");
        let film = home.dir.join("film.mp4");
        std::fs::write(&film, "0123456789").unwrap();
        let core = home.core();
        home.run(async move {
            let at = core.for_television(url::Url::from_file_path(&film).unwrap().as_str()).await.unwrap();
            assert!(!core.lan_web.status().running);
            let (base, path) = at.split_once("/stream/").unwrap();
            let tv: u16 = base.rsplit(':').next().unwrap().parse().unwrap();
            let path = format!("/stream/{path}");
            assert!(ask(tv, "GET", &path, "", "").await.ends_with("0123456789"));
            for other in ["/", "/api/ping", "/api/history", "/api/study/cards"] {
                assert!(ask(tv, "GET", other, "", "").await.starts_with("HTTP/1.1 404"), "{other}");
            }
            let port = core.lan_web.start(core.clone(), free_port(), String::new()).await.unwrap().port;
            assert!(core.lan_web.status().running && ask(port, "GET", "/api/ping", "", "").await.contains("FluxPlay"));
            assert!(ask(tv, "GET", &path, "", "").await.ends_with("0123456789"));
        });
    }

    #[test]
    fn idle_connections_do_not_take_all_places() {
        let home = Home::new("idle");
        let core = home.core();
        home.run(async move {
            let port = core.lan_web.start(core.clone(), free_port(), String::new()).await.unwrap().port;
            let mut idle = vec![];
            for _ in 0..MOST_CLIENTS + 5 {
                idle.push(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap());
            }
            let got = tokio::time::timeout(SLOW * 5, ask(port, "GET", "/api/ping", "", "")).await;
            assert!(got.unwrap().contains("FluxPlay"));
        });
    }
}
