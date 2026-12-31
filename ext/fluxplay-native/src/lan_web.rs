//! Built-in LAN Web Server: exposes FluxPlay's Bangumi catalog, third-party rules,
//! local library, danmaku, and StreamProxy (HTTP/HLS/MKV-Remux/BT) to any browser on the LAN.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};

use flux_auth::{FavoriteCategory, FavoriteEntry, HistoryEntry};
use flux_core::{FeedRequest, Filters, FluxError, FluxResult, PlatformId, PlaybackRequest, RoutePolicy, SearchRequest};
use flux_net::RequestOptions;
use qrcode::{QrCode, render::svg};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use crate::{Core, answer};

const WEB_HTML: &str = include_str!("lan_web.html");
const PWA_MANIFEST: &str = r##"{"name":"FluxPlay 局域网影院","short_name":"FluxPlay","start_url":"/","display":"standalone","background_color":"#0b0f17","theme_color":"#0b0f17"}"##;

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
    pin: String,
    qr_svg: String,
    task: JoinHandle<()>,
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
    handoff: Mutex<Option<HandoffState>>,
    now_playing: Mutex<Option<Value>>,
    remote_cmds: Mutex<Vec<Value>>,
    parties: Mutex<HashMap<String, PartyRoom>>,
}

impl LanWebManager {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
            handoff: Mutex::new(None),
            now_playing: Mutex::new(None),
            remote_cmds: Mutex::new(Vec::new()),
            parties: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_now_playing(&self, state: Value) {
        if let Ok(mut g) = self.now_playing.lock() {
            *g = Some(state);
        }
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
                has_pin: !s.pin.is_empty(),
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
        self.stop();
        let port = if port == 0 { 18999 } else { port };
        let bind_addr = SocketAddr::from(([0, 0, 0, 0], port));
        let listener = TcpListener::bind(bind_addr)
            .await
            .map_err(|e| FluxError::Network(format!("启动局域网 Web 服务失败（端口 {port}）：{e}")))?;
        let actual_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
        let ip = detect_lan_ip().unwrap_or_else(|| "127.0.0.1".to_string());
        let url = format!("http://{ip}:{actual_port}");
        let qr_svg = render_qr_svg(&url);
        let pin_clean = pin.trim().to_string();
        let pin_arc = Arc::new(pin_clean.clone());

        let task = tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else { break };
                let c = core.clone();
                let p = pin_arc.clone();
                tokio::spawn(async move {
                    let _ = handle_client(socket, c, p).await;
                });
            }
        });

        let status = LanWebStatus {
            running: true,
            port: actual_port,
            url: url.clone(),
            has_pin: !pin_clean.is_empty(),
            qr_svg: qr_svg.clone(),
        };
        if let Ok(mut guard) = self.inner.lock() {
            *guard = Some(RunningServer {
                port: actual_port,
                url,
                pin: pin_clean,
                qr_svg,
                task,
            });
        }
        Ok(status)
    }

    pub fn stop(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(s) = guard.take() {
                s.task.abort();
            }
        }
    }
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

async fn handle_client(mut socket: TcpStream, core: Arc<Core>, pin: Arc<String>) -> FluxResult<()> {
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

    if path == "/" || path == "/index.html" {
        return write_response(&mut socket, "200 OK", "text/html; charset=utf-8", WEB_HTML.as_bytes(), None).await;
    }
    if path == "/manifest.json" {
        return write_response(&mut socket, "200 OK", "application/manifest+json", PWA_MANIFEST.as_bytes(), None).await;
    }

    if path == "/api/auth" && method == "POST" {
        let given = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| v.get("pin").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_default();
        if pin.is_empty() || given.trim() == pin.as_str() {
            let cookie = format!("flux_pin={}; Path=/; HttpOnly; SameSite=Lax", pin.as_str());
            let resp = json!({ "ok": true }).to_string();
            return write_response(&mut socket, "200 OK", "application/json", resp.as_bytes(), Some(&cookie)).await;
        }
        let resp = json!({ "ok": false, "error": "PIN 码不正确" }).to_string();
        return write_response(&mut socket, "401 Unauthorized", "application/json", resp.as_bytes(), None).await;
    }

    // PIN check for API & stream endpoints when PIN is configured
    if !pin.is_empty() && !is_authorized(&headers, &query, &pin) {
        let resp = json!({ "ok": false, "auth_required": true, "error": "需要输入访问 PIN 码" }).to_string();
        return write_response(&mut socket, "401 Unauthorized", "application/json", resp.as_bytes(), None).await;
    }

    if let Some(rest) = path.strip_prefix("/stream/") {
        let upstream_target = if query_str.is_empty() {
            format!("/{rest}")
        } else {
            format!("/{rest}?{query_str}")
        };
        return proxy_stream(&mut socket, core.streams.addr(), method, &upstream_target, &headers).await;
    }
    if let Some(file_name) = path.strip_prefix("/api/study/media/") {
        if file_name.contains("..") || file_name.contains('/') || file_name.contains('\\') {
            return write_response(&mut socket, "400 Bad Request", "text/plain", b"Bad path", None).await;
        }
        let decoded = url::form_urlencoded::parse(format!("f={file_name}").as_bytes())
            .next()
            .map(|(_, v)| v.into_owned())
            .unwrap_or_else(|| file_name.to_string());
        let base = core.downloads.download_dir();
        let candidates = [base.join("学习卡片").join(&decoded), base.join("截图").join(&decoded)];
        for p in candidates {
            if let Ok(bytes) = tokio::fs::read(&p).await {
                let mime = if decoded.ends_with(".mp3") { "audio/mpeg" } else { "image/png" };
                return write_response(&mut socket, "200 OK", mime, &bytes, None).await;
            }
        }
        return write_response(&mut socket, "404 Not Found", "text/plain", b"Media not found", None).await;
    }

    let json_body = match path {
        "/api/ping" => answer(Ok(json!({ "name": "FluxPlay", "has_pin": !pin.is_empty() }))),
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
            let res = match core.media(&plat) {
                Ok(p) => p.get_detail(&id).await,
                Err(e) => Err(e),
            };
            answer(res)
        }
        "/api/episodes" => {
            let plat = query.get("platform").cloned().unwrap_or_else(|| "bangumi".to_string());
            let id = query.get("id").cloned().unwrap_or_default();
            let res = match core.media(&plat) {
                Ok(p) => p.list_episodes(&id).await,
                Err(e) => Err(e),
            };
            answer(res)
        }
        "/api/resolve" => {
            let plat = query.get("platform").cloned().unwrap_or_default();
            let id = query.get("id").cloned().unwrap_or_default();
            let ep = query.get("ep").cloned().filter(|s| !s.is_empty());
            let req = PlaybackRequest { item_id: id, episode_id: ep, quality: None };
            let res = async {
                let mut playable = if plat == "local" {
                    core.play_file(&req).await?
                } else {
                    let src = core.media(&plat)?.resolve_playback(req).await?;
                    core.play(src).await?
                };
                // Rewrite loopback StreamProxy URLs to LAN-accessible /stream/* paths.
                let prefix = format!("http://{}/", core.streams.addr());
                if let Some(rest) = playable.url.strip_prefix(&prefix) {
                    playable.url = format!("/stream/{rest}");
                }
                Ok(playable)
            }
            .await;
            answer(res)
        }
        "/api/danmaku" => {
            let plat = query.get("platform").cloned().unwrap_or_else(|| "bilibili".to_string());
            let id = query.get("id").cloned().unwrap_or_default();
            let res = match core.media(&plat) {
                Ok(p) => p.fetch_danmaku(&id).await,
                Err(e) => Err(e),
            };
            answer(res)
        }
        "/api/torrent_stats" => {
            let sid = query.get("sid").cloned().unwrap_or_default();
            answer(Ok(core.streams.torrent_stats(&sid)))
        }
        "/api/auth" if method == "POST" => {
            unreachable!()
        }
        "/api/feed" => {
            let plat = query.get("platform").cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| "bangumi".to_string());
            let ch = query.get("channel").cloned().filter(|s| !s.is_empty());
            let req = FeedRequest { channel: ch, cursor: None, filters: Filters::new(), count: 24 };
            let res = match core.media(&plat) {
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
        "/api/dlna/discover" => answer(crate::dlna::discover(&core.router).await),
        "/api/dlna/cast" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let ctrl = parsed.get("control_url").and_then(Value::as_str).unwrap_or_default().to_string();
            let media = parsed.get("media_url").and_then(Value::as_str).unwrap_or_default().to_string();
            let title = parsed.get("title").and_then(Value::as_str).unwrap_or("FluxPlay").to_string();
            let full_media = if media.starts_with('/') {
                let base = core.lan_web.status().url;
                format!("{base}{media}")
            } else {
                media
            };
            answer(crate::dlna::cast(&ctrl, &full_media, &title).await)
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
            match action {
                "disguise" => {
                    crate::privacy::push_event("hotkey", "disguise", 1);
                }
                "office" => {
                    crate::privacy::push_event("hotkey", "office", 1);
                }
                "hide_dock" => {
                    crate::privacy::set_dock_hidden(true);
                    crate::privacy::set_screen_capture_hidden(true);
                }
                "restore" => {
                    crate::privacy::set_dock_hidden(false);
                    crate::privacy::set_window_alpha(1.0);
                    crate::privacy::set_click_through(false);
                    crate::privacy::push_event("hotkey", "disguise", 1);
                }
                _ => {}
            }
            answer(Ok(true))
        }
        "/api/study/stats" => {
            let cards_raw = core.auth.get_setting("study_cards_v1").unwrap_or_else(|| "[]".to_string());
            let cards: Vec<Value> = serde_json::from_str(&cards_raw).unwrap_or_default();
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64);
            let due = cards
                .iter()
                .filter(|c| c.get("dueAt").and_then(Value::as_u64).unwrap_or(0) <= now_ms)
                .count();
            let log_raw = core.auth.get_setting("study_log_v1").unwrap_or_else(|| "{}".to_string());
            let log: Value = serde_json::from_str(&log_raw).unwrap_or_else(|_| json!({}));
            answer(Ok(json!({
                "total": cards.len(),
                "due": due,
                "todayCount": log.get("todayCount").and_then(Value::as_u64).unwrap_or(0),
                "streak": log.get("streak").and_then(Value::as_u64).unwrap_or(0),
                "hasAiKey": !core.auth.get_setting("ai_api_key").unwrap_or_default().trim().is_empty()
                    || core.auth.get_setting("ai_base_url").unwrap_or_default().contains("127.0.0.1")
            })))
        }
        "/api/study/cards" => {
            let raw = core.auth.get_setting("study_cards_v1").unwrap_or_else(|| "[]".to_string());
            let list: Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!([]));
            answer(Ok(list))
        }
        "/api/study/add_card" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let word = parsed.get("word").and_then(Value::as_str).unwrap_or_default().trim().to_string();
            if word.is_empty() {
                answer::<bool>(Err(FluxError::InvalidArgument("生词不能为空".into())))
            } else {
                let raw = core.auth.get_setting("study_cards_v1").unwrap_or_else(|| "[]".to_string());
                let mut list: Vec<Value> = serde_json::from_str(&raw).unwrap_or_default();
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as u64);
                let id = format!("m_{now_ms}_{}", list.len());
                let card = json!({
                    "id": id,
                    "word": word,
                    "reading": parsed.get("reading").and_then(Value::as_str).unwrap_or_default(),
                    "meaning": parsed.get("meaning").and_then(Value::as_str).unwrap_or_default(),
                    "level": parsed.get("level").and_then(Value::as_str).unwrap_or_default(),
                    "sentence": parsed.get("sentence").and_then(Value::as_str).unwrap_or_default(),
                    "translation": parsed.get("translation").and_then(Value::as_str).unwrap_or_default(),
                    "grammar": parsed.get("grammar").and_then(Value::as_str).unwrap_or_default(),
                    "animeTitle": parsed.get("animeTitle").and_then(Value::as_str).unwrap_or("手机端查词"),
                    "screenshotPath": "",
                    "audioPath": "",
                    "createdAt": now_ms,
                    "reps": 0,
                    "intervalDays": 0,
                    "ease": 2.5,
                    "dueAt": now_ms
                });
                list.insert(0, card.clone());
                let _ = core.auth.set_setting("study_cards_v1", &serde_json::to_string(&list).unwrap_or_default());
                answer(Ok(card))
            }
        }
        "/api/study/delete_card" if method == "POST" => {
            let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
            let id = parsed.get("id").and_then(Value::as_str).unwrap_or_default();
            let raw = core.auth.get_setting("study_cards_v1").unwrap_or_else(|| "[]".to_string());
            let mut list: Vec<Value> = serde_json::from_str(&raw).unwrap_or_default();
            list.retain(|c| c.get("id").and_then(Value::as_str) != Some(id));
            let _ = core.auth.set_setting("study_cards_v1", &serde_json::to_string(&list).unwrap_or_default());
            answer(Ok(true))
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
            let q = parsed.get("quality").and_then(Value::as_u64).unwrap_or(4);
            let raw = core.auth.get_setting("study_cards_v1").unwrap_or_else(|| "[]".to_string());
            let mut list: Vec<Value> = serde_json::from_str(&raw).unwrap_or_default();
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64);
            for card in &mut list {
                if card.get("id").and_then(Value::as_str) == Some(id) {
                    if q < 3 {
                        card["reps"] = json!(0);
                        card["intervalDays"] = json!(0);
                        card["dueAt"] = json!(now_ms + 10 * 60_000);
                    } else {
                        let reps = card.get("reps").and_then(Value::as_u64).unwrap_or(0) + 1;
                        let ease = card.get("ease").and_then(Value::as_f64).unwrap_or(2.5);
                        let prev_int = card.get("intervalDays").and_then(Value::as_f64).unwrap_or(1.0);
                        let interval = if reps == 1 { if q == 5 { 4 } else { 1 } } else if reps == 2 { 6 } else { (prev_int * ease).round() as u64 };
                        let dq = 5.0 - q as f64;
                        let next_ease = (ease + (0.1 - dq * (0.08 + dq * 0.02))).max(1.3);
                        card["reps"] = json!(reps);
                        card["intervalDays"] = json!(interval);
                        card["ease"] = json!(next_ease);
                        card["dueAt"] = json!(now_ms + interval * 86_400_000);
                    }
                    break;
                }
            }
            let _ = core.auth.set_setting("study_cards_v1", &serde_json::to_string(&list).unwrap_or_default());
            bump_study_log(&core);
            answer(Ok(true))
        }
        "/api/favorites" => answer(Ok(core.auth.list_favorites(None))),
        "/api/history" => answer(Ok(core.auth.list_history(None, 50))),
        _ => {
            return write_response(&mut socket, "404 Not Found", "application/json", br#"{"ok":false,"error":"Not Found"}"#, None).await;
        }
    };

    write_response(&mut socket, "200 OK", "application/json; charset=utf-8", json_body.as_bytes(), None).await
}

fn is_authorized(headers: &HashMap<String, String>, query: &HashMap<String, String>, pin: &str) -> bool {
    if query.get("pin").is_some_and(|p| p == pin) {
        return true;
    }
    headers
        .get("cookie")
        .is_some_and(|c| c.split(';').any(|kv| kv.trim() == format!("flux_pin={pin}")))
}

async fn write_response(
    socket: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    set_cookie: Option<&str>,
) -> FluxResult<()> {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(c) = set_cookie {
        head.push_str(&format!("Set-Cookie: {c}\r\n"));
    }
    head.push_str("\r\n");
    let _ = socket.write_all(head.as_bytes()).await;
    let _ = socket.write_all(body).await;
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

fn bump_study_log(core: &Core) {
    let day_num = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400);
    let today = format!("d{day_num}");
    let raw = core.auth.get_setting("study_log_v1").unwrap_or_else(|| "{}".to_string());
    let mut log: Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({}));
    let last = log.get("lastDay").and_then(Value::as_str).unwrap_or_default().to_string();
    let mut streak = log.get("streak").and_then(Value::as_u64).unwrap_or(0);
    let mut count = log.get("todayCount").and_then(Value::as_u64).unwrap_or(0);
    if last == today {
        count += 1;
    } else {
        streak = if streak == 0 { 1 } else { streak + 1 };
        count = 1;
    }
    log["lastDay"] = json!(today);
    log["streak"] = json!(streak);
    log["todayCount"] = json!(count);
    let _ = core.auth.set_setting("study_log_v1", &log.to_string());
}

async fn explain_line_with_ai(core: &Core, line: &str) -> FluxResult<Value> {
    if line.is_empty() {
        return Err(FluxError::InvalidArgument("请输入需要解析的外语句子或生词".into()));
    }
    let base = core
        .auth
        .get_setting("ai_base_url")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "https://api.deepseek.com/v1".to_string());
    let key = core.auth.get_setting("ai_api_key").unwrap_or_default();
    let model = core
        .auth
        .get_setting("ai_model")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "deepseek-chat".to_string());
    if key.trim().is_empty() && !base.contains("127.0.0.1") && !base.contains("localhost") {
        return Err(FluxError::AuthRequired("请先在桌面端「设置 → AI 外语学习」配置 API Key".into()));
    }
    let endpoint = format!("{}/chat/completions", base.trim_end_matches('/'));
    let prompt = "你是外语学习助手。请将用户输入的外语句子或词汇拆解为严格 JSON：{\"translation\":\"自然中文翻译\",\"grammar\":\"一句话语法或用法要点\",\"words\":[{\"word\":\"词形\",\"reading\":\"假名/音标\",\"meaning\":\"中文释义\",\"level\":\"N3/CET4等\"}]}。只返回 JSON，不要 markdown 代码块。";
    let payload = json!({
        "model": model,
        "temperature": 0.2,
        "messages": [
            { "role": "system", "content": prompt },
            { "role": "user", "content": line }
        ]
    });
    let mut headers = HashMap::new();
    if !key.trim().is_empty() {
        headers.insert("Authorization".to_string(), format!("Bearer {}", key.trim()));
    }
    let opts = RequestOptions {
        headers,
        timeout: std::time::Duration::from_secs(30),
        max_retries: 0,
    };
    let resp = core
        .router
        .post_bytes(
            RoutePolicy::Direct,
            &endpoint,
            "application/json",
            payload.to_string().into_bytes(),
            &opts,
        )
        .await?;
    let v: Value = serde_json::from_slice(&resp.body)
        .map_err(|e| FluxError::ParseError(format!("AI 响应解析失败：{e}")))?;
    let content = v["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_default()
        .trim();
    let clean = content
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    serde_json::from_str::<Value>(clean)
        .map_err(|_| FluxError::ParseError(format!("AI 返回格式非 JSON：{clean}")))
}
