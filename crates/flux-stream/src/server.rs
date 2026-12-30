use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use bytes::Bytes;
use flux_core::{FluxError, FluxResult, PlayableSource};
use flux_net::NetworkRouter;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::cache::{ChunkCache, CHUNK_SIZE};
use crate::cenc::CencDecryptor;

const MOOV_PROBE_SIZE: u64 = 512 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamMode {
    CachedVod,
    LivePassthrough,
}

#[derive(Debug, Clone)]
pub struct RegisteredStream {
    pub session_id: String,
    pub local_url: String,
    pub token: String,
}

struct StreamSession {
    source: PlayableSource,
    mode: StreamMode,
    token: String,
    total_len: RwLock<Option<u64>>,
    decryptor: RwLock<Option<Arc<CencDecryptor>>>,
}

pub struct StreamProxy {
    addr: SocketAddr,
    state: Arc<ProxyState>,
}

struct ProxyState {
    router: Arc<NetworkRouter>,
    cache: ChunkCache,
    sessions: RwLock<HashMap<String, Arc<StreamSession>>>,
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
            cache: ChunkCache::new(128), // 32 MiB memory LRU, zero disk writes
            sessions: RwLock::new(HashMap::new()),
            next_id: AtomicU64::new(1),
        });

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

    pub fn register(&self, source: PlayableSource, mode: StreamMode) -> RegisteredStream {
        let id_num = self.state.next_id.fetch_add(1, Ordering::Relaxed);
        let session_id = format!("s{id_num}");
        let token = format!("tok_{id_num:x}_{:x}", self.addr.port());
        let session = Arc::new(StreamSession {
            source,
            mode,
            token: token.clone(),
            total_len: RwLock::new(None),
            decryptor: RwLock::new(None),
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

    pub fn unregister(&self, session_id: &str) {
        if let Ok(mut map) = self.state.sessions.write() {
            map.remove(session_id);
        }
        self.state.cache.evict_session(session_id);
    }

    pub fn prefetch(&self, session_id: &str, bytes_to_prefetch: u64) {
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

    if session.mode == StreamMode::LivePassthrough {
        return serve_live_passthrough(&mut socket, &state, &session, method == "HEAD").await;
    }

    // Ensure CENC decryptor is initialized on first request via 512 KiB moov probe.
    if session.source.drm.is_some() {
        ensure_cenc_decryptor(&state, session_id, &session).await?;
    }

    // Probe chunk 0 to discover total length if unknown.
    let first_chunk = fetch_chunk(&state, session_id, &session, 0).await?;
    let total_len = session
        .total_len
        .read()
        .ok()
        .and_then(|g| *g)
        .unwrap_or(first_chunk.len() as u64);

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
    while cursor <= end {
        let chunk_idx = cursor / CHUNK_SIZE;
        let chunk_bytes = if chunk_idx == 0 {
            first_chunk.clone()
        } else {
            fetch_chunk(&state, session_id, &session, chunk_idx).await?
        };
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

async fn serve_live_passthrough(
    socket: &mut TcpStream,
    state: &ProxyState,
    session: &StreamSession,
    head_only: bool,
) -> FluxResult<()> {
    let mut last_err = FluxError::CdnExpired("no live urls".to_string());
    for url in &session.source.urls {
        let opts = flux_net::RequestOptions {
            headers: session.source.headers.clone(),
            timeout: Duration::from_secs(10),
            max_retries: 0,
        };
        match state.router.get_response(session.source.route_policy, url, &opts).await {
            Ok(resp) if resp.status < 400 => {
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    session.source.mime_type,
                    resp.body.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                if !head_only {
                    let _ = socket.write_all(&resp.body).await;
                }
                return Ok(());
            }
            Ok(resp) => {
                last_err = FluxError::CdnExpired(format!("live upstream HTTP {}", resp.status));
            }
            Err(e) => {
                last_err = e;
            }
        }
    }
    write_error(socket, 502, "Bad Gateway").await;
    Err(last_err)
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

    let start = chunk_index * CHUNK_SIZE;
    let end = start + CHUNK_SIZE - 1;
    let mut last_err = FluxError::CdnExpired("no candidate urls".to_string());

    for url in &session.source.urls {
        match state
            .router
            .get_bytes_range(
                session.source.route_policy,
                url,
                start,
                Some(end),
                &session.source.headers,
                Duration::from_millis(2500),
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

                state.cache.put(session_id, chunk_index, data.clone());
                return Ok(data);
            }
            Ok(resp) => {
                last_err = FluxError::CdnExpired(format!("upstream HTTP {} for {}", resp.status, url));
            }
            Err(e) => {
                last_err = e;
            }
        }
    }

    Err(last_err)
}

fn parse_total_from_content_range(headers: &HashMap<String, String>) -> Option<u64> {
    let cr = headers.get("content-range")?;
    let (_, total) = cr.rsplit_once('/')?;
    total.trim().parse::<u64>().ok()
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
            StreamMode::CachedVod,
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
}
