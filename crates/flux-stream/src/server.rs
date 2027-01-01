use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as Lock, RwLock};
use std::time::{Duration, Instant};

use bytes::Bytes;
use flux_core::{DashTrack, FluxError, FluxResult, PlayableSource};
use flux_net::NetworkRouter;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, watch};
use tokio::task::JoinHandle;

use crate::cache::{ChunkCache, CHUNK_SIZE};
use crate::cenc::CencDecryptor;
use crate::hls;
use crate::places;
use crate::probe::{self, Probe};
use crate::relay::Relay;
use crate::remux::Remux;
use crate::torrent::{TorrentEngine, TorrentHandle, TorrentStatsInfo};

const MOOV_PROBE_SIZE: u64 = 512 * 1024;
/// How many chunks a connection fetches at once, the one it writes next included.
const READ_AHEAD: usize = 6;

#[derive(Debug, Clone)]
pub struct RegisteredStream {
    pub session_id: String,
    pub local_url: String,
    pub token: String,
}

struct StreamSession {
    source: PlayableSource,
    token: String,
    total_len: RwLock<Option<u64>>,
    decryptor: RwLock<Option<Arc<CencDecryptor>>>,
    /// Index of the last CDN url that answered, tried first for the next chunk.
    good_url: AtomicUsize,
    /// One download per chunk: who asks for it meanwhile waits and finds it cached.
    /// A chunk's lock is the one at its index modulo their number.
    fetching: [Mutex<()>; 16],
    /// Why a part last could not be had: the player only hears that it could not.
    refused: RwLock<String>,
    /// Unregistered: connections still open stop loading.
    closed: AtomicBool,
}

/// A video whose tracks are streams of their own, served as an HLS playlist.
struct Manifest {
    token: String,
    tracks: Vec<(DashTrack, RegisteredStream)>,
}

/// A file FFmpeg turns into HLS while it plays.
struct Repacked {
    token: String,
    remux: Arc<Remux>,
}

/// How it stands with what is made of a torrent's video for the system to play.
type Making = Option<Result<Arc<Remux>, String>>;

/// The video of a torrent, as it is and, where the system cannot open it, as HLS.
struct TorrentSession {
    token: String,
    handle: TorrentHandle,
    /// Its video has to be turned into HLS: what comes of it.
    remux: Option<watch::Receiver<Making>>,
    dir: std::path::PathBuf,
    /// Set once it is closed: all that waits for it gives up.
    closed: watch::Sender<bool>,
}

/// A stream nobody may close: it goes once it was not asked for this long.
struct Lease {
    last: Instant,
    after: Duration,
    /// The streams that make it up.
    parts: Vec<String>,
}

/// A file of this computer, as it is, for another device to play.
struct Shared {
    token: String,
    file: std::path::PathBuf,
    mime: &'static str,
}

/// What waits on the disk to be played.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct CacheUse {
    pub bt_bytes: u64,
    pub bt_files: usize,
    pub segment_bytes: u64,
    pub segment_files: usize,
}

/// A chunk on its way, given up when dropped.
struct Ahead(JoinHandle<FluxResult<Bytes>>);

impl Ahead {
    fn start(state: &Arc<ProxyState>, session_id: &str, session: &Arc<StreamSession>, index: u64) -> Self {
        let (state, id, session) = (state.clone(), session_id.to_string(), session.clone());
        Self(tokio::spawn(async move { fetch_chunk(&state, &id, &session, index).await }))
    }

    async fn bytes(mut self) -> FluxResult<Bytes> {
        (&mut self.0).await.map_err(|e| FluxError::Internal(e.to_string()))?
    }
}

impl Drop for Ahead {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub struct StreamProxy {
    addr: SocketAddr,
    state: Arc<ProxyState>,
}

struct ProxyState {
    router: Arc<NetworkRouter>,
    cache: ChunkCache,
    sessions: RwLock<HashMap<String, Arc<StreamSession>>>,
    manifests: RwLock<HashMap<String, Arc<Manifest>>>,
    repacked: RwLock<HashMap<String, Arc<Repacked>>>,
    torrents: RwLock<HashMap<String, Arc<TorrentSession>>>,
    relays: RwLock<HashMap<String, Arc<Relay>>>,
    shared: RwLock<HashMap<String, Arc<Shared>>>,
    leases: Lock<HashMap<String, Lease>>,
    torrent_engine: TorrentEngine,
    next_id: AtomicU64,
}

impl ProxyState {
    fn touch(&self, id: &str) {
        if let Ok(mut all) = self.leases.lock() {
            let now = Instant::now();
            all.iter_mut().filter(|(of, l)| *of == id || l.parts.iter().any(|p| p == id)).for_each(|(_, l)| l.last = now);
        }
    }

    fn close_idle(&self) {
        let due: Vec<String> = self
            .leases
            .lock()
            .map(|all| all.iter().filter(|(_, l)| l.last.elapsed() >= l.after).map(|(id, _)| id.clone()).collect())
            .unwrap_or_default();
        due.iter().for_each(|id| self.unregister(id));
    }

    fn unregister(&self, session_id: &str) {
        if let Ok(mut all) = self.leases.lock() {
            all.remove(session_id);
        }
        let torrent = self.torrents.write().ok().and_then(|mut m| m.remove(session_id));
        if let Some(torrent) = torrent {
            // What still reads lets go of it now, and with the last of them it goes.
            torrent.closed.send_replace(true);
            return;
        }
        if let Some(relay) = self.relays.write().ok().and_then(|mut m| m.remove(session_id)) {
            relay.closed.send_replace(true);
            return;
        }
        if self.repacked.write().ok().and_then(|mut m| m.remove(session_id)).is_some() {
            return;
        }
        if self.shared.write().ok().and_then(|mut m| m.remove(session_id)).is_some() {
            return;
        }
        let manifest = self.manifests.write().ok().and_then(|mut m| m.remove(session_id));
        if let Some(manifest) = manifest {
            manifest.tracks.iter().for_each(|(_, stream)| self.unregister(&stream.session_id));
            return;
        }
        if let Ok(mut map) = self.sessions.write() {
            if let Some(session) = map.remove(session_id) {
                session.closed.store(true, Ordering::Relaxed);
            }
        }
        self.cache.evict_session(session_id);
    }
}

impl StreamProxy {
    pub async fn start(router: Arc<NetworkRouter>) -> FluxResult<Self> {
        places::clear_dead();
        Self::start_with(router, TorrentEngine::new()).await
    }

    pub async fn start_with(router: Arc<NetworkRouter>, torrent_engine: TorrentEngine) -> FluxResult<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| FluxError::Internal(format!("stream proxy bind failed: {e}")))?;
        let addr = listener
            .local_addr()
            .map_err(|e| FluxError::Internal(format!("stream proxy addr failed: {e}")))?;

        let state = Arc::new(ProxyState {
            router,
            cache: ChunkCache::new(256), // 64 MiB memory LRU, zero disk writes
            sessions: RwLock::new(HashMap::new()),
            manifests: RwLock::default(),
            repacked: RwLock::default(),
            torrents: RwLock::default(),
            relays: RwLock::default(),
            shared: RwLock::default(),
            leases: Lock::default(),
            torrent_engine,
            next_id: AtomicU64::new(1),
        });

        let watched = Arc::downgrade(&state);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(20)).await;
                let Some(state) = watched.upgrade() else { return };
                state.close_idle();
            }
        });
        let accept_state = state.clone();
        tokio::spawn(async move {
            loop {
                let socket = match listener.accept().await {
                    Ok((socket, _)) => socket,
                    // A caller that went at once, or no file handles left for now: the next one may come through.
                    Err(e) => {
                        tracing::warn!("a player could not be let in: {e}");
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        continue;
                    }
                };
                let conn_state = accept_state.clone();
                tokio::spawn(async move {
                    let _ = handle_connection(socket, conn_state).await;
                });
            }
        });

        Ok(Self { addr, state })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn register(&self, source: PlayableSource) -> RegisteredStream {
        let id_num = self.state.next_id.fetch_add(1, Ordering::Relaxed);
        let session_id = format!("s{id_num}");
        let token = random_token();
        let session = Arc::new(StreamSession {
            source,
            token: token.clone(),
            total_len: RwLock::new(None),
            decryptor: RwLock::new(None),
            good_url: AtomicUsize::new(0),
            fetching: Default::default(),
            refused: RwLock::default(),
            closed: AtomicBool::new(false),
        });

        if let Ok(mut map) = self.state.sessions.write() {
            map.insert(session_id.clone(), session);
        }

        let local_url = format!("http://{}/s/{}?t={}", self.addr, session_id, token);
        RegisteredStream {
            session_id,
            local_url,
            token,
        }
    }

    /// Serves the `tracks` of `source` as one HLS stream.
    pub fn register_tracks(&self, mut source: PlayableSource) -> RegisteredStream {
        let tracks: Vec<_> = std::mem::take(&mut source.tracks)
            .into_iter()
            .map(|track| {
                let mime_type = if track.is_audio { "audio/mp4" } else { "video/mp4" }.to_string();
                let stream = self.register(PlayableSource {
                    urls: track.urls.clone(),
                    mime_type,
                    drm: None,
                    ..source.clone()
                });
                (track, stream)
            })
            .collect();
        let session_id = format!("h{}", self.state.next_id.fetch_add(1, Ordering::Relaxed));
        let token = random_token();
        let local_url = format!("http://{}/h/{session_id}/master.m3u8?t={token}", self.addr);
        if let Ok(mut map) = self.state.manifests.write() {
            map.insert(session_id.clone(), Arc::new(Manifest { token: token.clone(), tracks }));
        }
        RegisteredStream { session_id, local_url, token }
    }

    /// Serves a file the system cannot open, with the sound of stream `audio` or its first.
    pub async fn register_file(&self, file: &std::path::Path, found: &Probe, audio: Option<usize>) -> FluxResult<RegisteredStream> {
        let session_id = format!("r{}", self.state.next_id.fetch_add(1, Ordering::Relaxed));
        let dir = places::new_segments_dir(&session_id);
        let remux = Remux::open(file, found, audio, dir).await?;
        let token = random_token();
        let local_url = format!("http://{}/r/{session_id}/index.m3u8?t={token}", self.addr);
        if let Ok(mut map) = self.state.repacked.write() {
            map.insert(session_id.clone(), Arc::new(Repacked { token: token.clone(), remux }));
        }
        Ok(RegisteredStream { session_id, local_url, token })
    }

    /// Serves an HLS stream whose server asks for the headers of `source`.
    pub fn register_playlist(&self, source: PlayableSource) -> RegisteredStream {
        let session_id = format!("m{}", self.state.next_id.fetch_add(1, Ordering::Relaxed));
        let token = random_token();
        let local_url = format!("http://{}/m/{session_id}/index.m3u8?t={token}", self.addr);
        if let Ok(mut map) = self.state.relays.write() {
            map.insert(session_id.clone(), Arc::new(Relay { token: token.clone(), source, closed: watch::Sender::new(false) }));
        }
        RegisteredStream { session_id, local_url, token }
    }

    /// Serves a video file of this computer as it is, for a device that cannot open the file itself.
    pub fn share_file(&self, file: &std::path::Path) -> FluxResult<RegisteredStream> {
        let name = file.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let mime = crate::torrent::video_mime(name).ok_or_else(|| FluxError::InvalidArgument("这不是视频文件".to_string()))?;
        if !file.is_file() {
            return Err(FluxError::NotFound("这个文件不在了".to_string()));
        }
        let session_id = format!("f{}", self.state.next_id.fetch_add(1, Ordering::Relaxed));
        let token = random_token();
        let local_url = format!("http://{}/f/{session_id}?t={token}", self.addr);
        if let Ok(mut map) = self.state.shared.write() {
            map.insert(session_id.clone(), Arc::new(Shared { token: token.clone(), file: file.to_path_buf(), mime }));
        }
        Ok(RegisteredStream { session_id, local_url, token })
    }

    /// Opens a magnet URI or `.torrent` URL and serves its video, to be played: what the system cannot
    /// open comes as HLS, which is made while it is watched.
    pub async fn register_torrent(&self, url: &str) -> FluxResult<RegisteredStream> {
        self.open_torrent(url, true).await.map(|(stream, _)| stream)
    }

    /// As `register_torrent`, for the file as it is; and how its name ends.
    pub async fn register_torrent_file(&self, url: &str) -> FluxResult<(RegisteredStream, String)> {
        self.open_torrent(url, false).await
    }

    async fn open_torrent(&self, url: &str, to_play: bool) -> FluxResult<(RegisteredStream, String)> {
        let handle = self.state.torrent_engine.open(url).await?;
        let remuxed = to_play && handle.needs_remux();
        if remuxed && !probe::has_ffmpeg() {
            return Err(FluxError::NotFound("播放这种格式的 BT 视频要先安装 ffmpeg（brew install ffmpeg）".to_string()));
        }
        let ext = handle.ext.clone();
        let session_id = format!("t{}", self.state.next_id.fetch_add(1, Ordering::Relaxed));
        let token = random_token();
        let raw_url = format!("http://{}/t/{session_id}?t={token}", self.addr);
        let (made, remux) = watch::channel(None);
        let dir = places::new_segments_dir(&session_id);
        let session = Arc::new(TorrentSession {
            token: token.clone(),
            handle,
            remux: remuxed.then_some(remux),
            dir: dir.clone(),
            closed: watch::Sender::new(false),
        });
        // FFmpeg reads it through here: it has to be known before.
        if let Ok(mut map) = self.state.torrents.write() {
            map.insert(session_id.clone(), session.clone());
        }
        let local_url = if remuxed { format!("http://{}/t/{session_id}/index.m3u8?t={token}", self.addr) } else { raw_url.clone() };
        if remuxed {
            tokio::spawn(async move {
                let mut closed = session.closed.subscribe();
                let result = tokio::select! {
                    _ = closed.wait_for(|c| *c) => return,
                    r = make_playable(&session, raw_url, dir) => r,
                };
                let _ = made.send(Some(result.map_err(|e| e.to_string())));
            });
        }
        Ok((RegisteredStream { session_id, local_url, token }, ext))
    }

    #[cfg(test)]
    pub(crate) fn close_idle(&self) {
        self.state.close_idle();
    }

    /// Waits until a torrent can be played from `seconds` on: the system's player gives up on what is
    /// silent for half a minute, and a torrent may take longer. Other streams are ready.
    pub async fn ready(&self, session_id: &str, seconds: f64) -> FluxResult<()> {
        let Some(session) = self.state.torrents.read().ok().and_then(|m| m.get(session_id).cloned()) else { return Ok(()) };
        let mut closed = session.closed.subscribe();
        let work = async {
            let Some(mut making) = session.remux.clone() else {
                // What is in it stands at the start or the end.
                let len = session.handle.file_len;
                let mut stream = session.handle.open_stream().await?;
                let mut part = vec![0u8; (512 * 1024).min(len) as usize];
                for at in [0, len - part.len() as u64] {
                    let io = |e: std::io::Error| FluxError::Network(format!("读取 BT 视频失败：{e}"));
                    stream.seek(std::io::SeekFrom::Start(at)).await.map_err(io)?;
                    stream.read_exact(&mut part).await.map_err(io)?;
                }
                return Ok(());
            };
            let made = making.wait_for(Option::is_some).await.map_err(|_| FluxError::NotFound("已经关闭".to_string()))?.clone();
            let remux = made.unwrap_or_else(|| Err("已经关闭".to_string())).map_err(FluxError::ParseError)?;
            // The player looks at the start before it jumps.
            let at = remux.at(seconds);
            if at > 0 {
                remux.segment(at).await?;
            }
            remux.segment(0).await?;
            remux.init().await.map(|_| ())
        };
        tokio::select! {
            _ = closed.wait_for(|c| *c) => Err(FluxError::NotFound("已经关闭".to_string())),
            done = tokio::time::timeout(TORRENT_PATIENCE * 2, work) => done.map_err(|_| FluxError::NetworkTimeout("BT 太久没有下到开头，可能没有人在分享，可以换一个片源".to_string()))?,
        }
    }

    /// Closes the stream by itself once nobody asked for it for so long: for players that may just go away.
    pub fn close_when_idle(&self, session_id: &str, after: Duration) {
        let parts = self.state.manifests.read().ok().and_then(|m| m.get(session_id).map(|m| m.tracks.iter().map(|(_, s)| s.session_id.clone()).collect()));
        if let Ok(mut all) = self.state.leases.lock() {
            all.insert(session_id.to_string(), Lease { last: Instant::now(), after, parts: parts.unwrap_or_default() });
        }
    }

    /// What waits on the disk to be played, also from other runs.
    pub fn cache_use(&self) -> CacheUse {
        let mut sum = CacheUse::default();
        for p in places::places() {
            let (bytes, files) = places::used(&p.path);
            if p.is_bt {
                sum.bt_bytes += bytes;
                sum.bt_files += files;
            } else {
                sum.segment_bytes += bytes;
                sum.segment_files += files;
            }
        }
        sum
    }

    /// Clears what nothing plays from, the oldest first, until no more than `most` bytes are left: how
    /// many bytes and files went.
    pub async fn clear_cache(&self, most: u64) -> (u64, usize) {
        let own = std::process::id();
        // One is just being opened or closed: then all are left alone.
        let torrents = tokio::time::timeout(Duration::from_secs(1), self.state.torrent_engine.in_use()).await.ok();
        let sure = torrents.is_some();
        let mut in_use = torrents.unwrap_or_default();
        in_use.extend(self.state.torrents.read().map(|m| m.values().map(|t| t.dir.clone()).collect::<Vec<_>>()).unwrap_or_default());
        in_use.extend(self.state.repacked.read().map(|m| m.values().map(|r| r.remux.dir().to_path_buf()).collect::<Vec<_>>()).unwrap_or_default());
        let mut unused = vec![];
        for p in places::places() {
            if p.pid != own && places::alive(p.pid) {
                continue;
            }
            // Of an engine's folder each torrent stands alone.
            if p.pid == own && p.is_bt {
                if !sure {
                    continue;
                }
                unused.extend(std::fs::read_dir(&p.path).into_iter().flatten().flatten().map(|e| e.path()));
            } else {
                unused.push(p.path);
            }
        }
        unused.retain(|p| !in_use.contains(p));
        unused.sort_by_key(|p| places::changed(p));
        let now = self.cache_use();
        let (mut left, mut gone) = (now.bt_bytes + now.segment_bytes, (0, 0));
        for path in unused {
            if left <= most {
                break;
            }
            let (bytes, files) = places::used(&path);
            let done = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
            if done.is_ok() {
                left = left.saturating_sub(bytes);
                gone = (gone.0 + bytes, gone.1 + files);
            }
        }
        gone
    }

    /// Returns real-time BitTorrent peer count, download speed, and progress for an active torrent session.
    pub fn torrent_stats(&self, session_id: &str) -> Option<TorrentStatsInfo> {
        let session = self.state.torrents.read().ok()?.get(session_id).cloned()?;
        self.state.touch(session_id);
        let mut told = session.handle.stats();
        told.disk_bytes += places::used(&session.dir).0;
        Some(told)
    }

    /// Why the site last gave nothing for a stream; empty when it always did.
    pub fn refused(&self, session_id: &str) -> String {
        let session = self.state.sessions.read().ok().and_then(|m| m.get(session_id).cloned());
        session.and_then(|s| s.refused.read().ok().map(|w| w.clone())).unwrap_or_default()
    }

    pub fn unregister(&self, session_id: &str) {
        self.state.unregister(session_id);
    }

    pub fn prefetch(&self, session_id: &str, bytes_to_prefetch: u64) {
        let manifest = self.state.manifests.read().ok().and_then(|m| m.get(session_id).cloned());
        if let Some(manifest) = manifest {
            // The index of each track and the start of the sound; the player picks the picture.
            for (track, stream) in &manifest.tracks {
                let bytes = if track.is_audio { bytes_to_prefetch } else { track.index.1 + 1 };
                self.prefetch(&stream.session_id, bytes);
            }
            return;
        }
        let state = self.state.clone();
        let sid = session_id.to_string();
        tokio::spawn(async move {
            let session = state
                .sessions
                .read()
                .ok()
                .and_then(|m| m.get(&sid).cloned());
            if let Some(session) = session {
                let chunks = bytes_to_prefetch.div_ceil(CHUNK_SIZE).min(4);
                for c in 0..chunks {
                    let _ = fetch_chunk(&state, &sid, &session, c).await;
                }
            }
        });
    }
}

async fn handle_connection(mut socket: TcpStream, state: Arc<ProxyState>) -> FluxResult<()> {
    let Some(req_text) = read_head(&mut socket).await else { return Ok(()) };
    let mut lines = req_text.lines();
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");

    if method != "GET" && method != "HEAD" {
        write_error(&mut socket, 405, "Method Not Allowed").await;
        return Ok(());
    }

    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if let Some(id) = path.split('/').nth(2) {
        state.touch(id);
    }
    if let Some(name) = path.strip_prefix("/h/") {
        return write_playlist(&mut socket, &state, name, query).await;
    }
    if let Some(name) = path.strip_prefix("/r/") {
        return write_repacked(&mut socket, &state, name, query).await;
    }
    if let Some(id) = path.strip_prefix("/f/") {
        let range = lines.filter_map(|l| l.split_once(':')).find(|(k, _)| k.trim().eq_ignore_ascii_case("range")).map(|(_, v)| v.trim().to_string());
        return write_shared(&mut socket, &state, id, query, method == "HEAD", range.as_deref()).await;
    }
    if path.starts_with("/t/") || path.starts_with("/m/") {
        let range = lines.filter_map(|l| l.split_once(':')).find(|(k, _)| k.trim().eq_ignore_ascii_case("range")).map(|(_, v)| v.trim().to_string());
        let (id, file) = path[3..].split_once('/').unwrap_or((&path[3..], ""));
        if path.starts_with("/m/") {
            return write_relay(&mut socket, &state, id, query, range.as_deref()).await;
        }
        if file.is_empty() {
            return write_torrent(&mut socket, &state, id, query, method == "HEAD", range.as_deref()).await;
        }
        return write_torrent_hls(&mut socket, &state, id, file, query).await;
    }
    let Some(session_id) = path.strip_prefix("/s/") else {
        write_error(&mut socket, 404, "Not Found").await;
        return Ok(());
    };

    let token = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("t="))
        .unwrap_or("");

    let session = state
        .sessions
        .read()
        .ok()
        .and_then(|m| m.get(session_id).cloned());
    let Some(session) = session else {
        write_error(&mut socket, 404, "Session Not Found").await;
        return Ok(());
    };

    if session.token != token {
        write_error(&mut socket, 403, "Forbidden").await;
        return Ok(());
    }

    let mut range_header: Option<String> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("range") {
                range_header = Some(v.trim().to_string());
            }
        }
    }

    // The decryptor needs the moov box; the first chunk asked for tells the total length.
    let known_len = || session.total_len.read().ok().and_then(|g| *g);
    let prepared = async {
        if session.source.drm.is_some() {
            ensure_cenc_decryptor(&state, session_id, &session).await?;
        }
        match known_len() {
            Some(total) => Ok(total),
            None => {
                let first = fetch_chunk(&state, session_id, &session, 0).await?;
                Ok(known_len().unwrap_or(first.len() as u64))
            }
        }
    };
    let total_len = match prepared.await {
        Ok(total) => total,
        Err(e) => {
            write_error(&mut socket, 502, "Bad Gateway").await;
            return Err(e);
        }
    };

    let (start, end, is_partial) = match range_header.as_deref().and_then(|r| parse_range(r, total_len)) {
        Some((s, e)) => (s, e, true),
        None => (0, total_len.saturating_sub(1), false),
    };

    let content_len = if total_len == 0 { 0 } else { end - start + 1 };
    let status_line = if is_partial {
        "HTTP/1.1 206 Partial Content"
    } else {
        "HTTP/1.1 200 OK"
    };

    let mut resp_head = format!(
        "{status_line}\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\nContent-Length: {content_len}\r\nConnection: close\r\n",
        session.source.mime_type
    );
    if is_partial {
        resp_head.push_str(&format!("Content-Range: bytes {start}-{end}/{total_len}\r\n"));
    }
    resp_head.push_str("\r\n");
    let _ = socket.write_all(resp_head.as_bytes()).await;

    if method == "HEAD" || content_len == 0 {
        return Ok(());
    }

    let decryptor = session.decryptor.read().ok().and_then(|g| g.clone());
    let mut cursor = start;
    let last_chunk = end / CHUNK_SIZE;
    let mut next_chunk = start / CHUNK_SIZE;
    let mut ahead: VecDeque<Ahead> = VecDeque::with_capacity(READ_AHEAD);
    while cursor <= end {
        while ahead.len() < READ_AHEAD && next_chunk <= last_chunk {
            ahead.push_back(Ahead::start(&state, session_id, &session, next_chunk));
            next_chunk += 1;
        }
        let Some(coming) = ahead.pop_front() else {
            break;
        };
        let chunk_idx = cursor / CHUNK_SIZE;
        let chunk_bytes = coming.bytes().await?;
        if chunk_bytes.is_empty() {
            break;
        }
        let chunk_base = chunk_idx * CHUNK_SIZE;
        let local_start = (cursor - chunk_base) as usize;
        let take = ((end - cursor + 1) as usize).min(chunk_bytes.len().saturating_sub(local_start));
        if take == 0 {
            break;
        }

        let mut slice = chunk_bytes[local_start..local_start + take].to_vec();
        if let Some(ref dec) = decryptor {
            dec.decrypt_range(cursor, &mut slice);
        }

        if socket.write_all(&slice).await.is_err() {
            break;
        }
        cursor += take as u64;
    }

    Ok(())
}

/// What a player asks, up to the empty line after its headers.
async fn read_head(socket: &mut TcpStream) -> Option<String> {
    let mut head = Vec::with_capacity(2048);
    let read = async {
        loop {
            let mut part = [0u8; 4096];
            let n = socket.read(&mut part).await.ok().filter(|n| *n > 0)?;
            head.extend_from_slice(&part[..n]);
            if head.windows(4).any(|w| w == b"\r\n\r\n") {
                return Some(());
            }
            if head.len() > 64 * 1024 {
                return None;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(15), read).await.ok()??;
    Some(String::from_utf8_lossy(&head).into_owned())
}

fn has_token(query: &str, token: &str) -> bool {
    query.split('&').any(|q| q.strip_prefix("t=") == Some(token))
}

/// Reads a video of a torrent as if it were a file, for what cannot wait otherwise. Not on the runtime's own threads.
struct Blocking<S> {
    stream: S,
    rt: tokio::runtime::Handle,
    closed: watch::Receiver<bool>,
}

impl<S: tokio::io::AsyncRead + Unpin> std::io::Read for Blocking<S> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let (stream, closed) = (&mut self.stream, &mut self.closed);
        self.rt.block_on(async {
            tokio::select! {
                _ = closed.wait_for(|c| *c) => Err(std::io::Error::other("closed")),
                n = stream.read(buf) => n,
            }
        })
    }
}

impl<S: tokio::io::AsyncSeek + Unpin> std::io::Seek for Blocking<S> {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        self.rt.block_on(self.stream.seek(to))
    }
}

/// How long a segment of a torrent may take: its pieces have to come first.
const TORRENT_PATIENCE: Duration = Duration::from_secs(150);

/// Looks at the video of a torrent, of which little is there yet, and prepares to turn it into HLS.
async fn make_playable(session: &TorrentSession, raw_url: String, dir: std::path::PathBuf) -> FluxResult<Arc<Remux>> {
    let found = probe::probe_at(&raw_url, TORRENT_PATIENCE).await?;
    let mut keys = None;
    if found.picture_plays() && found.container.contains("matroska") {
        // The list of key frames stands at the file's end: a jump there, not a walk.
        let reader = Blocking { stream: session.handle.open_stream().await?, rt: tokio::runtime::Handle::current(), closed: session.closed.subscribe() };
        let cues = tokio::task::spawn_blocking(move || probe::matroska_cues(reader)).await.ok().flatten();
        if let Some(cues) = cues {
            let holds = probe::cues_hold(&cues, &raw_url, 12, TORRENT_PATIENCE).await;
            keys = Some(cues).filter(|_| holds == Some(true));
        }
    }
    Remux::of(raw_url, &found, keys, None, dir, TORRENT_PATIENCE).await
}

async fn write_shared(socket: &mut TcpStream, state: &ProxyState, id: &str, query: &str, head_only: bool, range: Option<&str>) -> FluxResult<()> {
    let found = state.shared.read().ok().and_then(|m| m.get(id).cloned());
    let Some(of) = found.filter(|f| has_token(query, &f.token)) else {
        write_error(socket, 404, "Not Found").await;
        return Ok(());
    };
    let Ok(mut file) = tokio::fs::File::open(&of.file).await else {
        write_error(socket, 404, "Not Found").await;
        return Ok(());
    };
    let io = |e: std::io::Error| FluxError::Internal(e.to_string());
    let total = file.metadata().await.map_err(io)?.len();
    let part = range.and_then(|r| parse_range(r, total));
    let (start, end) = part.unwrap_or((0, total.saturating_sub(1)));
    let length = if total == 0 { 0 } else { end - start + 1 };
    let mut head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\nContent-Length: {length}\r\nConnection: close\r\n",
        if part.is_some() { "206 Partial Content" } else { "200 OK" },
        of.mime
    );
    if part.is_some() {
        head.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
    }
    head.push_str("\r\n");
    if socket.write_all(head.as_bytes()).await.is_err() || head_only {
        return Ok(());
    }
    file.seek(std::io::SeekFrom::Start(start)).await.map_err(io)?;
    let mut left = length;
    let mut piece = vec![0u8; 256 * 1024];
    while left > 0 {
        let most = left.min(piece.len() as u64) as usize;
        let n = file.read(&mut piece[..most]).await.map_err(io)?;
        if n == 0 || socket.write_all(&piece[..n]).await.is_err() {
            break;
        }
        // One long answer is as much a use of it as many short ones.
        state.touch(id);
        left -= n as u64;
    }
    Ok(())
}

async fn write_relay(socket: &mut TcpStream, state: &ProxyState, id: &str, query: &str, range: Option<&str>) -> FluxResult<()> {
    let found = state.relays.read().ok().and_then(|m| m.get(id).cloned());
    let Some(relay) = found.filter(|r| has_token(query, &r.token)) else {
        write_error(socket, 404, "Not Found").await;
        return Ok(());
    };
    let at = url::form_urlencoded::parse(query.as_bytes()).find(|(k, _)| k == "u").map(|(_, v)| v.into_owned());
    let done = relay.answer(&state.router, socket, at, range).await;
    if done.is_err() {
        write_error(socket, 502, "Bad Gateway").await;
    }
    done
}

async fn write_repacked(socket: &mut TcpStream, state: &ProxyState, name: &str, query: &str) -> FluxResult<()> {
    let (id, file) = name.split_once('/').unwrap_or((name, ""));
    let found = state.repacked.read().ok().and_then(|m| m.get(id).cloned());
    let Some(of) = found.filter(|r| query.split('&').any(|q| q.strip_prefix("t=") == Some(&r.token))) else {
        write_error(socket, 404, "Not Found").await;
        return Ok(());
    };
    let (kind, body) = match file {
        "index.m3u8" => ("application/vnd.apple.mpegurl", Ok(of.remux.playlist(query).into_bytes())),
        "init.mp4" => ("video/mp4", of.remux.init().await),
        _ => match file.strip_suffix(".m4s").and_then(|n| n.parse().ok()) {
            Some(n) => ("video/mp4", of.remux.segment(n).await),
            None => ("", Err(FluxError::NotFound(file.to_string()))),
        },
    };
    match body {
        Ok(body) => {
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(&body).await;
            Ok(())
        }
        Err(e) => {
            write_error(socket, 502, "Bad Gateway").await;
            Err(e)
        }
    }
}

async fn write_playlist(socket: &mut TcpStream, state: &ProxyState, name: &str, query: &str) -> FluxResult<()> {
    let (id, file) = name.split_once('/').unwrap_or((name, ""));
    let manifest = state.manifests.read().ok().and_then(|m| m.get(id).cloned());
    let Some(manifest) = manifest.filter(|m| query.split('&').any(|q| q.strip_prefix("t=") == Some(&m.token))) else {
        write_error(socket, 404, "Not Found").await;
        return Ok(());
    };
    let body = if file == "master.m3u8" {
        let tracks: Vec<DashTrack> = manifest.tracks.iter().map(|(t, _)| t.clone()).collect();
        Ok(hls::master_playlist(&tracks, |i| format!("{i}.m3u8?t={}", manifest.token)))
    } else {
        let at = file.strip_suffix(".m3u8").and_then(|n| n.parse::<usize>().ok());
        let Some((track, stream)) = at.and_then(|at| manifest.tracks.get(at)) else {
            write_error(socket, 404, "Not Found").await;
            return Ok(());
        };
        track_playlist(state, track, stream).await
    };
    match body {
        Ok(body) => {
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(body.as_bytes()).await;
            Ok(())
        }
        Err(e) => {
            write_error(socket, 502, "Bad Gateway").await;
            Err(e)
        }
    }
}

async fn track_playlist(state: &ProxyState, track: &DashTrack, stream: &RegisteredStream) -> FluxResult<String> {
    let id = &stream.session_id;
    let session = state.sessions.read().ok().and_then(|m| m.get(id).cloned());
    let session = session.ok_or_else(|| FluxError::NotFound("the stream was closed".to_string()))?;
    let (first, last) = track.index;
    let mut index = Vec::new();
    for chunk in first / CHUNK_SIZE..=last / CHUNK_SIZE {
        let bytes = fetch_chunk(state, id, &session, chunk).await?;
        let base = chunk * CHUNK_SIZE;
        let from = (first.max(base) - base) as usize;
        let to = ((last + 1 - base) as usize).min(bytes.len());
        index.extend_from_slice(bytes.get(from..to).unwrap_or_default());
    }
    Ok(hls::media_playlist(track, &hls::parse_sidx(&index, last + 1)?, &stream.local_url))
}

async fn ensure_cenc_decryptor(
    state: &ProxyState,
    session_id: &str,
    session: &StreamSession,
) -> FluxResult<()> {
    if session.decryptor.read().ok().and_then(|g| g.clone()).is_some() {
        return Ok(());
    }
    let Some(ref cenc_key) = session.source.drm else {
        return Ok(());
    };
    let key = cenc_key.key_bytes()?;

    // Probe first 512 KiB (2 chunks of 256 KiB) to parse moov/senc/frma.
    let mut probe = Vec::with_capacity(MOOV_PROBE_SIZE as usize);
    let c0 = fetch_chunk(state, session_id, session, 0).await?;
    probe.extend_from_slice(&c0);
    if (probe.len() as u64) >= CHUNK_SIZE {
        if let Ok(c1) = fetch_chunk(state, session_id, session, 1).await {
            probe.extend_from_slice(&c1);
        }
    }

    let decryptor = Arc::new(CencDecryptor::from_moov_probe(key, 0, &probe)?);
    if let Ok(mut guard) = session.decryptor.write() {
        *guard = Some(decryptor);
    }
    Ok(())
}

/// How long to wait before a site that is out of breath is asked again.
const BREATHS: [Duration; 3] = [Duration::from_millis(300), Duration::from_millis(900), Duration::from_millis(2200)];

/// Whether an answer may well be another in a moment.
fn passes(status: u16) -> bool {
    matches!(status, 408 | 425 | 429 | 500..=599)
}

async fn fetch_chunk(
    state: &ProxyState,
    session_id: &str,
    session: &StreamSession,
    chunk_index: u64,
) -> FluxResult<Bytes> {
    if let Some(hit) = state.cache.get(session_id, chunk_index) {
        return Ok(hit);
    }
    let _only = session.fetching[chunk_index as usize % session.fetching.len()].lock().await;
    if let Some(hit) = state.cache.get(session_id, chunk_index) {
        return Ok(hit);
    }

    let start = chunk_index * CHUNK_SIZE;
    let end = start + CHUNK_SIZE - 1;
    let mut last_err = FluxError::CdnExpired("no candidate urls".to_string());

    let count = session.source.urls.len();
    let first = session.good_url.load(Ordering::Relaxed);
    // A second round for a connection that broke, more of them for a site that is only busy; any
    // other answer that refuses stays the same.
    let mut broke = false;
    let mut busy = false;
    for attempt in 0..count * (BREATHS.len() + 1) {
        if session.closed.load(Ordering::Relaxed) {
            return Err(FluxError::NotFound("the stream was closed".to_string()));
        }
        if attempt > 0 && attempt % count == 0 {
            if !busy && (!broke || attempt > count) {
                break;
            }
            if busy {
                tokio::time::sleep(BREATHS[attempt / count - 1]).await;
            }
            (broke, busy) = (false, false);
        }
        let index = (first + attempt) % count;
        let url = &session.source.urls[index];
        match state
            .router
            .get_bytes_range(
                session.source.route_policy,
                url,
                start,
                Some(end),
                &session.source.headers,
                Duration::from_secs(12),
            )
            .await
        {
            Ok(resp) if resp.status == 206 || resp.status == 200 => {
                if let Some(total) = parse_total_from_content_range(&resp.headers) {
                    if let Ok(mut g) = session.total_len.write() {
                        *g = Some(total);
                    }
                } else if resp.status == 200 && chunk_index == 0 {
                    if let Ok(mut g) = session.total_len.write() {
                        *g = Some(resp.body.len() as u64);
                    }
                }

                let data = if resp.status == 200 && start > 0 {
                    let s = (start as usize).min(resp.body.len());
                    let e = ((end + 1) as usize).min(resp.body.len());
                    resp.body.slice(s..e)
                } else {
                    resp.body
                };

                session.good_url.store(index, Ordering::Relaxed);
                if !session.closed.load(Ordering::Relaxed) {
                    state.cache.put(session_id, chunk_index, data.clone());
                }
                return Ok(data);
            }
            Ok(resp) => {
                busy |= passes(resp.status);
                last_err = FluxError::CdnExpired(format!("upstream HTTP {} for {}", resp.status, url));
                if let Ok(mut why) = session.refused.write() {
                    *why = format!("HTTP {}", resp.status);
                }
            }
            Err(e) => {
                broke = true;
                if let Ok(mut why) = session.refused.write() {
                    *why = if matches!(e, FluxError::NetworkTimeout(_)) { "网络超时" } else { "连接中断" }.to_string();
                }
                last_err = e;
            }
        }
    }

    Err(last_err)
}

/// 128 bits from the OS-seeded hasher: other local processes cannot guess a stream's url.
fn random_token() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let part = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", part(), part())
}

fn parse_total_from_content_range(headers: &HashMap<String, String>) -> Option<u64> {
    let cr = headers.get("content-range")?;
    let (_, total) = cr.rsplit_once('/')?;
    total.trim().parse::<u64>().ok()
}

/// Until the stream is closed or who asked has gone.
async fn left(closed: &mut watch::Receiver<bool>, socket: &mut (impl tokio::io::AsyncRead + Unpin)) {
    let gone = async {
        let mut more = [0u8; 256];
        // Nothing more is asked on a connection: only its end can come.
        while socket.read(&mut more).await.is_ok_and(|n| n > 0) {}
    };
    tokio::select! {
        _ = closed.wait_for(|c| *c) => {}
        _ = gone => {}
    }
}

fn torrent_of(state: &ProxyState, id: &str, query: &str) -> Option<Arc<TorrentSession>> {
    state.torrents.read().ok()?.get(id).filter(|t| has_token(query, &t.token)).cloned()
}

/// Answers `<torrent>/index.m3u8` and the segments it names, once they are made.
async fn write_torrent_hls(socket: &mut TcpStream, state: &Arc<ProxyState>, id: &str, file: &str, query: &str) -> FluxResult<()> {
    let found = torrent_of(state, id, query).and_then(|t| Some((t.closed.subscribe(), t.remux.clone()?)));
    let Some((mut closed, mut making)) = found else {
        write_error(socket, 404, "Not Found").await;
        return Ok(());
    };
    let (mut from, mut to) = socket.split();
    let answer = async {
        let is_list = file == "index.m3u8";
        if is_list {
            // Who asks before `ready` said so hears at least that something comes.
            to.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n#EXTM3U\n").await.ok()?;
        }
        let remux = loop {
            let now = making.borrow_and_update().clone();
            match now {
                Some(done) => break done,
                None => match tokio::time::timeout(Duration::from_secs(2), making.changed()).await {
                    Ok(Err(_)) => break Err("已经关闭".to_string()),
                    Err(_) if is_list => to.write_all(b"# wait\n").await.ok()?,
                    _ => {}
                },
            }
        };
        let body = match (&remux, file) {
            (Err(e), _) => Err(FluxError::ParseError(e.clone())),
            (Ok(r), "index.m3u8") => Ok(r.playlist(query).trim_start_matches("#EXTM3U\n").as_bytes().to_vec()),
            (Ok(r), "init.mp4") => r.init().await,
            (Ok(r), _) => match file.strip_suffix(".m4s").and_then(|n| n.parse().ok()) {
                Some(n) => r.segment(n).await,
                None => Err(FluxError::NotFound(file.to_string())),
            },
        };
        if let Err(e) = &body {
            tracing::warn!("a torrent's {file} could not be made: {e}");
        }
        if !is_list {
            let head = match &body {
                Ok(b) => format!("HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()),
                Err(_) => "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
            };
            to.write_all(head.as_bytes()).await.ok()?;
        }
        to.write_all(&body.unwrap_or_default()).await.ok()
    };
    tokio::select! {
        _ = left(&mut closed, &mut from) => {}
        _ = answer => {}
    }
    Ok(())
}

async fn write_torrent(
    socket: &mut TcpStream,
    state: &Arc<ProxyState>,
    session_id: &str,
    query: &str,
    head_only: bool,
    range_header: Option<&str>,
) -> FluxResult<()> {
    let Some(session) = torrent_of(state, session_id, query) else {
        write_error(socket, 404, "Not Found").await;
        return Ok(());
    };
    let total_len = session.handle.file_len;
    let (start, end, is_partial) = match range_header.and_then(|r| parse_range(r, total_len)) {
        Some((s, e)) => (s, e, true),
        None => (0, total_len.saturating_sub(1), false),
    };
    let content_len = if total_len == 0 { 0 } else { end - start + 1 };
    let status_line = if is_partial { "HTTP/1.1 206 Partial Content" } else { "HTTP/1.1 200 OK" };
    let mut resp_head = format!(
        "{status_line}\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\nContent-Length: {content_len}\r\nConnection: close\r\n",
        session.handle.mime_type
    );
    if is_partial {
        resp_head.push_str(&format!("Content-Range: bytes {start}-{end}/{total_len}\r\n"));
    }
    resp_head.push_str("\r\n");
    if socket.write_all(resp_head.as_bytes()).await.is_err() || head_only || content_len == 0 {
        return Ok(());
    }

    let mut closed = session.closed.subscribe();
    let (mut from, mut to) = socket.split();
    let send = async {
        let mut stream = session.handle.open_stream().await?;
        stream.seek(std::io::SeekFrom::Start(start)).await.map_err(|e| FluxError::Network(format!("BT 流跳转失败：{e}")))?;
        let mut remaining = content_len;
        let mut buf = vec![0u8; 64 * 1024];
        while remaining > 0 {
            let want = (buf.len() as u64).min(remaining) as usize;
            let n = match stream.read(&mut buf[..want]).await {
                Ok(n) if n > 0 => n,
                _ => break,
            };
            if to.write_all(&buf[..n]).await.is_err() {
                break;
            }
            state.touch(session_id);
            remaining -= n as u64;
        }
        Ok(())
    };
    // A piece that never comes would wait for ever, and keep one of the few places there are for readers.
    tokio::select! {
        _ = left(&mut closed, &mut from) => Ok(()),
        done = send => done,
    }
}

fn parse_range(header: &str, total_len: u64) -> Option<(u64, u64)> {
    if total_len == 0 {
        return None;
    }
    let spec = header.strip_prefix("bytes=")?;
    let (start_s, end_s) = spec.split_once('-')?;
    let start = start_s.trim().parse::<u64>().ok()?;
    let end = if end_s.trim().is_empty() {
        total_len - 1
    } else {
        end_s.trim().parse::<u64>().ok()?.min(total_len - 1)
    };
    if start <= end && start < total_len {
        Some((start, end))
    } else {
        None
    }
}

async fn write_error(socket: &mut TcpStream, code: u16, msg: &str) {
    let body = format!("{code} {msg}");
    let resp = format!(
        "HTTP/1.1 {code} {msg}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = socket.write_all(resp.as_bytes()).await;
}

#[cfg(test)]
mod tests {
    use flux_core::{CencKey, RoutePolicy};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;
    use crate::cenc::tests::build_synthetic_cenc_mp4;

    async fn spawn_mock_range_server(payload: Vec<u8>, fail_with_403: bool) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let data = Arc::new(payload);

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let data = data.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    if fail_with_403 {
                        let _ = sock
                            .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                            .await;
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let range = req.lines().find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        if k.trim().eq_ignore_ascii_case("range") {
                            Some(v.trim().to_string())
                        } else {
                            None
                        }
                    });
                    if let Some((s, e)) = range.as_deref().and_then(|r| parse_range(r, data.len() as u64)) {
                        let slice = &data[s as usize..=e as usize];
                        let head = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {s}-{e}/{}\r\nContent-Length: {}\r\n\r\n",
                            data.len(),
                            slice.len()
                        );
                        let _ = sock.write_all(head.as_bytes()).await;
                        let _ = sock.write_all(slice).await;
                    } else {
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                            data.len()
                        );
                        let _ = sock.write_all(head.as_bytes()).await;
                        let _ = sock.write_all(&data).await;
                    }
                });
            }
        });

        addr
    }

    #[tokio::test]
    async fn a_site_out_of_breath_is_asked_again_and_one_that_refuses_is_not() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let at = listener.local_addr().expect("addr");
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let nth = count.fetch_add(1, Ordering::SeqCst);
                let answer = match (buf[..n].windows(6).any(|w| w == b"/never"), nth) {
                    (true, _) => "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    (_, 0 | 1) => "HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    _ => "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-3/4\r\nContent-Length: 4\r\nConnection: close\r\n\r\nabcd",
                };
                let _ = sock.write_all(answer.as_bytes()).await;
            }
        });
        let router = Arc::new(NetworkRouter::new(None).expect("router"));
        let proxy = StreamProxy::start(router.clone()).await.expect("proxy");
        let open = |path: &str| {
            let mut source = PlayableSource::page(format!("http://{at}/{path}"), RoutePolicy::Direct);
            source.mime_type = "video/mp4".to_string();
            proxy.register(source)
        };
        let get = |url: String| {
            let router = router.clone();
            async move { router.get_bytes_range(RoutePolicy::Direct, &url, 0, None, &HashMap::new(), Duration::from_secs(9)).await.expect("answer") }
        };
        let busy = open("busy");
        assert_eq!(&get(busy.local_url).await.body[..], b"abcd");
        assert_eq!(asked.load(Ordering::SeqCst), 3);
        assert_eq!(proxy.refused(&busy.session_id), "HTTP 503");
        let never = open("never");
        assert_eq!(get(never.local_url).await.status, 502);
        assert_eq!(asked.load(Ordering::SeqCst), 4);
    }

    #[tokio::test]
    async fn proxy_handles_multi_cdn_failover_token_auth_and_cenc_streaming_seek() {
        let key = [0x24u8; 16];
        let key_hex = "24242424242424242424242424242424".to_string();
        let plaintext = b"FluxPlay streaming CENC decrypted video payload across random seek!";
        let (encrypted_mp4, mdat_offset) = build_synthetic_cenc_mp4(&key, plaintext);

        let bad_cdn = spawn_mock_range_server(vec![], true).await;
        let good_cdn = spawn_mock_range_server(encrypted_mp4, false).await;

        let router = Arc::new(NetworkRouter::new(None).expect("router"));
        let proxy = StreamProxy::start(router.clone()).await.expect("proxy");

        let reg = proxy.register(
            PlayableSource {
                tracks: vec![],
                qualities: vec![],
                urls: vec![
                    format!("http://{bad_cdn}/broken.mp4"),
                    format!("http://{good_cdn}/video.mp4"),
                ],
                audio_urls: vec![],
                headers: HashMap::new(),
                route_policy: RoutePolicy::Direct,
                mime_type: "video/mp4".to_string(),
                quality_label: "1080p".to_string(),
                drm: Some(CencKey {
                    key_hex,
                    kid_hex: None,
                }),
                subtitles: vec![],
            },
        );

        // 1. Invalid token must be rejected with 403.
        let bad_url = format!("http://{}/s/{}?t=wrong", proxy.addr(), reg.session_id);
        let bad_resp = router
            .get_response(RoutePolicy::Direct, &bad_url, &flux_net::RequestOptions::default())
            .await
            .expect("bad token response");
        assert_eq!(bad_resp.status, 403);

        // 2. Full stream request fails over from 403 CDN to good CDN and decrypts CENC in memory.
        let full = router
            .get_response(
                RoutePolicy::Direct,
                &reg.local_url,
                &flux_net::RequestOptions::default(),
            )
            .await
            .expect("full decrypted stream");
        assert_eq!(full.status, 200);
        assert!(full.body.windows(4).any(|w| w == b"avc1"));
        assert_eq!(
            &full.body[mdat_offset..mdat_offset + plaintext.len()],
            plaintext
        );

        // 3. Mid-sample HTTP Range request returns exact decrypted plaintext bytes.
        let seek_start = (mdat_offset + 9) as u64;
        let seek_end = seek_start + 15;
        let ranged = router
            .get_bytes_range(
                RoutePolicy::Direct,
                &reg.local_url,
                seek_start,
                Some(seek_end),
                &HashMap::new(),
                Duration::from_secs(5),
            )
            .await
            .expect("ranged decrypted stream");
        assert_eq!(ranged.status, 206);
        assert_eq!(&ranged.body[..], &plaintext[9..25]);
    }

    /// Serves `data` in ranges, each answer `delay` late; counts the requests, and drops the first `broken`.
    async fn spawn_slow_server(data: Vec<u8>, delay: Duration, broken: usize) -> (SocketAddr, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let (data, count) = (Arc::new(data), Arc::new(AtomicUsize::new(0)));
        let seen = count.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let (data, seen) = (data.clone(), seen.clone());
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    if seen.fetch_add(1, Ordering::SeqCst) < broken {
                        return;
                    }
                    tokio::time::sleep(delay).await;
                    let req = String::from_utf8_lossy(&buf[..n]).to_lowercase();
                    let range = req.lines().find_map(|l| l.strip_prefix("range: ")).unwrap_or("");
                    let Some((s, e)) = parse_range(range, data.len() as u64) else { return };
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {s}-{e}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        data.len(),
                        e - s + 1
                    );
                    let _ = sock.write_all(head.as_bytes()).await;
                    let _ = sock.write_all(&data[s as usize..=e as usize]).await;
                });
            }
        });
        (addr, count)
    }

    fn plain_source(addr: SocketAddr) -> PlayableSource {
        PlayableSource {
            urls: vec![format!("http://{addr}/v.mp4")],
            audio_urls: vec![],
            headers: HashMap::new(),
            route_policy: RoutePolicy::Direct,
            mime_type: "video/mp4".to_string(),
            quality_label: String::new(),
            drm: None,
            subtitles: vec![],
            tracks: vec![],
            qualities: vec![],
        }
    }

    #[tokio::test]
    async fn chunks_are_read_ahead_in_order_once_and_after_a_broken_connection() {
        let chunks = 13usize;
        let data: Vec<u8> = (0..chunks * CHUNK_SIZE as usize - 77).map(|i| (i / 1000) as u8).collect();
        let delay = Duration::from_millis(120);
        let (addr, count) = spawn_slow_server(data.clone(), delay, 1).await;
        let router = Arc::new(NetworkRouter::new(None).expect("router"));
        let proxy = StreamProxy::start(router.clone()).await.expect("proxy");
        let reg = proxy.register(plain_source(addr));

        let started = std::time::Instant::now();
        let options = flux_net::RequestOptions::default();
        let (a, b) = tokio::join!(
            router.get_response(RoutePolicy::Direct, &reg.local_url, &options),
            router.get_response(RoutePolicy::Direct, &reg.local_url, &options),
        );
        assert!(a.expect("first").body == data);
        assert!(b.expect("second").body == data);
        // One after the other they would take 13 delays.
        assert!(started.elapsed() < delay * 8, "took {:?}", started.elapsed());
        // Each chunk once, and once more for the connection that broke.
        assert_eq!(count.load(Ordering::SeqCst), chunks + 1);
    }

    #[tokio::test]
    async fn tracks_are_served_as_one_playlist() {
        use crate::hls::tests::{sidx, track};
        let mut file = vec![1u8; 100];
        file.extend(sidx(&[10, 20]));
        file.extend([2; 30]);
        let addr = spawn_mock_range_server(file.clone(), false).await;
        let mut source = plain_source(addr);
        source.tracks = [false, true]
            .map(|is_audio| flux_core::DashTrack { urls: source.urls.clone(), ..track(is_audio) })
            .to_vec();
        let router = Arc::new(NetworkRouter::new(None).expect("router"));
        let proxy = StreamProxy::start(router.clone()).await.expect("proxy");
        let reg = proxy.register_tracks(source);
        let options = flux_net::RequestOptions::default();
        let get = |url: String| {
            let (router, options) = (router.clone(), options.clone());
            async move { router.get_response(RoutePolicy::Direct, &url, &options).await.expect("answer") }
        };
        let master = get(reg.local_url.clone()).await;
        assert!(String::from_utf8_lossy(&master.body).contains("0.m3u8?t="));
        let list = get(reg.local_url.replace("master", "0")).await;
        let list = String::from_utf8_lossy(&list.body).to_string();
        assert!(list.contains("#EXT-X-BYTERANGE:20@166"), "{list}");
        let url = list.lines().find(|l| l.starts_with("http")).expect("segment").to_string();
        assert_eq!(&get(url.clone()).await.body[..], &file[..]);
        assert_eq!(get(reg.local_url.replace("?t=", "?t=x")).await.status, 404);
        proxy.unregister(&reg.session_id);
        assert_eq!(get(url).await.status, 404);
        assert_eq!(get(reg.local_url).await.status, 404);
    }

    #[tokio::test]
    async fn a_file_is_shared_in_parts_with_its_token_only() {
        let proxy = StreamProxy::start(Arc::new(NetworkRouter::new(None).unwrap())).await.unwrap();
        let file = std::env::temp_dir().join(format!("flux-shared-{}.mp4", std::process::id()));
        std::fs::write(&file, b"0123456789").unwrap();
        let of = proxy.share_file(&file).unwrap();
        let ask = |path: String, range: &'static str| {
            let addr = proxy.addr();
            async move {
                let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
                s.write_all(format!("GET {path} HTTP/1.1\r\n{range}\r\n").as_bytes()).await.unwrap();
                let mut all = String::new();
                s.read_to_string(&mut all).await.unwrap();
                all
            }
        };
        let path = format!("/f/{}?t={}", of.session_id, of.token);
        let part = ask(path.clone(), "Range: bytes=3-5\r\n").await;
        assert!(part.starts_with("HTTP/1.1 206") && part.contains("Content-Range: bytes 3-5/10") && part.ends_with("\r\n\r\n345"), "{part}");
        assert!(ask(path.clone(), "").await.ends_with("\r\n\r\n0123456789"));
        assert!(ask(format!("/f/{}?t=other", of.session_id), "").await.starts_with("HTTP/1.1 404"));
        proxy.unregister(&of.session_id);
        assert!(ask(path, "").await.starts_with("HTTP/1.1 404"));
        assert!(proxy.share_file(std::path::Path::new("/etc/hosts")).is_err());
        std::fs::remove_file(file).unwrap();
    }

    #[tokio::test]
    async fn a_closed_stream_stops_loading() {
        let data = vec![7u8; 40 * CHUNK_SIZE as usize];
        let (addr, count) = spawn_slow_server(data, Duration::from_millis(60), 0).await;
        let router = Arc::new(NetworkRouter::new(None).expect("router"));
        let proxy = StreamProxy::start(router.clone()).await.expect("proxy");
        let reg = proxy.register(plain_source(addr));
        let url = reg.local_url.clone();
        let reading = tokio::spawn(async move {
            router.get_response(RoutePolicy::Direct, &url, &flux_net::RequestOptions::default()).await
        });
        tokio::time::sleep(Duration::from_millis(150)).await;
        proxy.unregister(&reg.session_id);
        let _ = reading.await;
        assert!(count.load(Ordering::SeqCst) < 30);
        assert!(proxy.state.cache.is_empty());
    }
}
