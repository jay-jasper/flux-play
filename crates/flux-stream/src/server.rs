use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use bytes::Bytes;
use flux_core::{DashTrack, FluxError, FluxResult, PlayableSource};
use flux_net::NetworkRouter;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::cache::{ChunkCache, CHUNK_SIZE};
use crate::cenc::CencDecryptor;
use crate::hls;
use crate::probe::{Probe, tool};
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

/// A live BitTorrent file streamed over HTTP Range, optionally remuxed to HLS via FFmpeg for MKV.
struct TorrentSession {
    token: String,
    handle: TorrentHandle,
    remux_dir: Option<std::path::PathBuf>,
    remux_child: std::sync::Mutex<Option<std::process::Child>>,
}

impl TorrentSession {
    fn stop_remux(&self) {
        if let Ok(mut guard) = self.remux_child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        if let Some(dir) = &self.remux_dir {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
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
    torrent_engine: TorrentEngine,
    next_id: AtomicU64,
}

impl StreamProxy {
    pub async fn start(router: Arc<NetworkRouter>) -> FluxResult<Self> {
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
            torrent_engine: TorrentEngine::new(),
            next_id: AtomicU64::new(1),
        });

        clear_old_segments();
        let accept_state = state.clone();
        tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    break;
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
        let dir = remux_dir().join(format!("{}-{session_id}", std::process::id()));
        let remux = Remux::open(file, found, audio, dir).await?;
        let token = random_token();
        let local_url = format!("http://{}/r/{session_id}/index.m3u8?t={token}", self.addr);
        if let Ok(mut map) = self.state.repacked.write() {
            map.insert(session_id.clone(), Arc::new(Repacked { token: token.clone(), remux }));
        }
        Ok(RegisteredStream { session_id, local_url, token })
    }

    /// Opens a magnet URI or `.torrent` URL via the built-in BitTorrent engine and serves its video over HTTP Range
    /// (or live FFmpeg HLS remux for MKV/AVI/FLV containers when FFmpeg is available).
    pub async fn register_torrent(&self, url: &str) -> FluxResult<RegisteredStream> {
        let handle = self.state.torrent_engine.open(url).await?;
        let needs_remux = handle.needs_remux();
        let session_id = format!("t{}", self.state.next_id.fetch_add(1, Ordering::Relaxed));
        let token = random_token();
        let raw_url = format!("http://{}/t/{session_id}?t={token}", self.addr);

        let (remux_dir, remux_child, local_url) = if needs_remux {
            if let Some(ffmpeg) = tool("ffmpeg") {
                let dir = remux_dir().join(format!("{}-{session_id}", std::process::id()));
                let _ = std::fs::create_dir_all(&dir);
                let playlist = dir.join("index.m3u8");
                let seg_pattern = dir.join("seg_%05d.ts");
                let spawned = std::process::Command::new(ffmpeg)
                    .args([
                        "-hide_banner", "-loglevel", "error",
                        "-i", &raw_url,
                        "-map", "0:v:0?", "-map", "0:a:0?",
                        "-c:v", "copy",
                        "-c:a", "aac", "-b:a", "192k", "-ac", "2",
                        "-f", "hls",
                        "-hls_time", "4",
                        "-hls_list_size", "0",
                        "-hls_playlist_type", "event",
                        "-hls_segment_filename", &seg_pattern.to_string_lossy(),
                        &playlist.to_string_lossy(),
                    ])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .ok();
                if let Some(child) = spawned {
                    (Some(dir), Some(child), format!("http://{}/t/{session_id}/index.m3u8?t={token}", self.addr))
                } else {
                    let _ = std::fs::remove_dir_all(&dir);
                    (None, None, raw_url)
                }
            } else {
                (None, None, raw_url)
            }
        } else {
            (None, None, raw_url)
        };

        if let Ok(mut map) = self.state.torrents.write() {
            map.insert(
                session_id.clone(),
                Arc::new(TorrentSession {
                    token: token.clone(),
                    handle,
                    remux_dir,
                    remux_child: std::sync::Mutex::new(remux_child),
                }),
            );
        }
        Ok(RegisteredStream { session_id, local_url, token })
    }

    /// Returns real-time BitTorrent peer count, download speed, and progress for an active torrent session.
    pub fn torrent_stats(&self, session_id: &str) -> Option<TorrentStatsInfo> {
        let session = self.state.torrents.read().ok()?.get(session_id).cloned()?;
        Some(session.handle.stats())
    }

    pub fn unregister(&self, session_id: &str) {
        let torrent = self.state.torrents.write().ok().and_then(|mut m| m.remove(session_id));
        if let Some(torrent) = torrent {
            torrent.stop_remux();
            torrent.handle.close();
            return;
        }
        let repacked = self.state.repacked.write().ok().and_then(|mut m| m.remove(session_id));
        if repacked.is_some() {
            return;
        }
        let manifest = self.state.manifests.write().ok().and_then(|mut m| m.remove(session_id));
        if let Some(manifest) = manifest {
            manifest.tracks.iter().for_each(|(_, stream)| self.unregister(&stream.session_id));
            return;
        }
        if let Ok(mut map) = self.state.sessions.write() {
            if let Some(session) = map.remove(session_id) {
                session.closed.store(true, Ordering::Relaxed);
            }
        }
        self.state.cache.evict_session(session_id);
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
    let mut req_buf = vec![0u8; 4096];
    let n = socket
        .read(&mut req_buf)
        .await
        .map_err(|e| FluxError::Network(e.to_string()))?;
    if n == 0 {
        return Ok(());
    }

    let req_text = String::from_utf8_lossy(&req_buf[..n]);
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
    if let Some(name) = path.strip_prefix("/h/") {
        return write_playlist(&mut socket, &state, name, query).await;
    }
    if let Some(name) = path.strip_prefix("/r/") {
        return write_repacked(&mut socket, &state, name, query).await;
    }
    if let Some(rest) = path.strip_prefix("/t/") {
        let mut range_header = None;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("range") {
                    range_header = Some(v.trim().to_string());
                }
            }
        }
        if let Some((session_id, file)) = rest.split_once('/') {
            return write_torrent_hls(&mut socket, &state, session_id, file, query).await;
        }
        return write_torrent(&mut socket, &state, rest, query, method == "HEAD", range_header.as_deref()).await;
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

/// Answers `<manifest>/master.m3u8` or `<manifest>/<track>.m3u8`.
/// Where the segments of files wait to be played. Those of a run that crashed are cleared at the next start.
fn remux_dir() -> std::path::PathBuf {
    std::env::temp_dir().join("fluxplay-segments")
}

fn clear_old_segments() {
    for old in std::fs::read_dir(remux_dir()).into_iter().flatten().flatten() {
        let name = old.file_name().to_string_lossy().to_string();
        let pid = name.split('-').next().and_then(|p| p.parse::<libc::pid_t>().ok());
        // SAFETY: signal 0 only asks whether the process is there.
        if pid.is_none_or(|p| unsafe { libc::kill(p, 0) } != 0) {
            let _ = std::fs::remove_dir_all(old.path());
        }
    }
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
    // A second round for a connection that broke; an answer that refuses stays the same.
    let mut broke = false;
    for attempt in 0..count * 2 {
        if session.closed.load(Ordering::Relaxed) {
            return Err(FluxError::NotFound("the stream was closed".to_string()));
        }
        if attempt == count && !broke {
            break;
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
                last_err = FluxError::CdnExpired(format!("upstream HTTP {} for {}", resp.status, url));
            }
            Err(e) => {
                broke = true;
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

async fn write_torrent_hls(
    socket: &mut TcpStream,
    state: &Arc<ProxyState>,
    session_id: &str,
    file: &str,
    query: &str,
) -> FluxResult<()> {
    let token = query.split('&').find_map(|kv| kv.strip_prefix("t=")).unwrap_or("");
    let session = state.torrents.read().ok().and_then(|m| m.get(session_id).cloned());
    let Some(session) = session else {
        write_error(socket, 404, "Session Not Found").await;
        return Ok(());
    };
    if session.token != token {
        write_error(socket, 403, "Forbidden").await;
        return Ok(());
    }
    let Some(dir) = &session.remux_dir else {
        write_error(socket, 404, "Not Found").await;
        return Ok(());
    };
    if file.contains("..") || file.contains('/') || file.contains('\\') {
        write_error(socket, 400, "Bad Request").await;
        return Ok(());
    }
    let target = dir.join(file);
    // Wait up to 15s for FFmpeg to produce the initial playlist or segment.
    for _ in 0..75 {
        if tokio::fs::metadata(&target).await.is_ok_and(|m| m.len() > 0) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let Ok(mut body) = tokio::fs::read(&target).await else {
        write_error(socket, 504, "Gateway Timeout").await;
        return Ok(());
    };
    let mime = if file.ends_with(".m3u8") {
        // Append ?t=<token> to segment filenames inside the playlist so player requests authenticate.
        let text = String::from_utf8_lossy(&body);
        let patched: String = text
            .lines()
            .map(|l| if l.ends_with(".ts") { format!("{l}?t={token}") } else { l.to_string() })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        body = patched.into_bytes();
        "application/vnd.apple.mpegurl"
    } else {
        "video/mp2t"
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = socket.write_all(head.as_bytes()).await;
    let _ = socket.write_all(&body).await;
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
    let token = query.split('&').find_map(|kv| kv.strip_prefix("t=")).unwrap_or("");
    let session = state.torrents.read().ok().and_then(|m| m.get(session_id).cloned());
    let Some(session) = session else {
        write_error(socket, 404, "Session Not Found").await;
        return Ok(());
    };
    if session.token != token {
        write_error(socket, 403, "Forbidden").await;
        return Ok(());
    }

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

    let mut stream = match session.handle.open_stream().await {
        Ok(s) => s,
        Err(e) => return Err(e),
    };
    if start > 0 {
        stream
            .seek(std::io::SeekFrom::Start(start))
            .await
            .map_err(|e| FluxError::Network(format!("BT 流跳转失败：{e}")))?;
    }

    let mut remaining = content_len;
    let mut buf = vec![0u8; 64 * 1024];
    while remaining > 0 {
        let want = (buf.len() as u64).min(remaining) as usize;
        match stream.read(&mut buf[..want]).await {
            Ok(0) => break,
            Ok(n) => {
                if socket.write_all(&buf[..n]).await.is_err() {
                    break;
                }
                remaining -= n as u64;
            }
            Err(_) => break,
        }
    }
    Ok(())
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
