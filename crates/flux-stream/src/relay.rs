//! Passes on HLS streams that ask for headers, which the system's player cannot send: every address
//! in a playlist is written to lead through here.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use flux_core::{FluxError, FluxResult, PlayableSource};
use flux_net::{NetworkRouter, RequestOptions, headers_for};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::{OnceCell, watch};

use crate::server::{LAST_PIECE, write_piece};

/// A server that sends nothing for this long has stalled.
const STALLED: Duration = Duration::from_secs(20);
/// The most a playlist may have.
const MOST: usize = 8 << 20;
/// The most a part may have that is read whole.
const MOST_PART: usize = 96 << 20;

pub struct Relay {
    pub token: String,
    pub source: PlayableSource,
    pub closed: watch::Sender<bool>,
    /// What an address is signed with: only those its playlists name are passed on.
    secret: RandomState,
    /// What is read is kept, and may have no gaps: each part is had whole before it is passed on, or asked for again.
    keeps: bool,
    /// The parts that could not be had.
    missed: AtomicUsize,
    way: OnceCell<NetworkRouter>,
}

/// The end of a path, by which players tell what it is.
fn ext(url: &url::Url) -> &'static str {
    let path = url.path().to_ascii_lowercase();
    [".m3u8", ".ts", ".m4s", ".mp4", ".aac", ".vtt", ".key"].into_iter().find(|e| path.ends_with(e)).unwrap_or(".ts")
}

fn through(base: &url::Url, link: &str, token: &str, sign: &impl Fn(&str) -> String) -> Option<String> {
    let to = base.join(link.trim()).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
    let at: String = url::form_urlencoded::byte_serialize(to.as_str().as_bytes()).collect();
    // Beside the playlist: it holds however the player came here.
    Some(format!("x{}?t={token}&s={}&u={at}", ext(&to), sign(to.as_str())))
}

/// `text`, a playlist read from `base`, with all it names led through here.
fn rewrite(text: &str, base: &url::Url, token: &str, sign: impl Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with('#') {
            out.push_str(&through(base, line, token, &sign).unwrap_or_else(|| line.to_string()));
        } else {
            let mut rest = line;
            // Keys, tracks and starts of segments are named within quotes.
            while let Some((before, after)) = rest.split_once("URI=\"") {
                let Some((link, end)) = after.split_once('"') else { break };
                out.push_str(before);
                out.push_str("URI=\"");
                out.push_str(&through(base, link, token, &sign).unwrap_or_else(|| link.to_string()));
                out.push('"');
                rest = end;
            }
            out.push_str(rest);
        }
        out.push('\n');
    }
    out
}

/// How many seconds a stream lasts, as its playlist tells; `None` for one that goes on, or that is not there.
pub async fn seconds(router: &NetworkRouter, url: &str, headers: &HashMap<String, String>) -> Option<f64> {
    let options = flux_net::RequestOptions { headers: headers.clone(), timeout: Duration::from_secs(8), max_retries: 0 };
    let mut at = url.to_string();
    for _ in 0..3 {
        let got = router.get_response(flux_core::RoutePolicy::Direct, &at, &options).await.ok().filter(|r| r.status < 300)?;
        let text = String::from_utf8_lossy(&got.body).into_owned();
        if !text.trim_start_matches('\u{feff}').starts_with("#EXTM3U") {
            return None;
        }
        if text.contains("#EXT-X-STREAM-INF") {
            // Every quality lasts as long.
            let mut lines = text.lines().skip_while(|l| !l.starts_with("#EXT-X-STREAM-INF")).skip(1);
            at = url::Url::parse(&got.final_url).ok()?.join(lines.find(|l| !l.trim().is_empty() && !l.starts_with('#'))?.trim()).ok()?.to_string();
            continue;
        }
        let parts = text.lines().filter_map(|l| l.strip_prefix("#EXTINF:")?.split(',').next()?.trim().parse::<f64>().ok());
        return text.contains("#EXT-X-ENDLIST").then(|| parts.sum());
    }
    None
}

/// How many seconds the stream at `url` lasts, where it can be kept as a file.
pub async fn keepable(router: &NetworkRouter, url: &str) -> FluxResult<f64> {
    let options = RequestOptions { timeout: Duration::from_secs(60), max_retries: 0, ..Default::default() };
    let mut at = url.to_string();
    for _ in 0..3 {
        let text = router.get_text(flux_core::RoutePolicy::Direct, &at, &options).await.map_err(|_| FluxError::Network("播放列表打不开，请重试或换一个片源".to_string()))?;
        if text.lines().any(is_locked) {
            return Err(FluxError::InvalidArgument("这个视频有版权保护（DRM），不能下载".to_string()));
        }
        if let Some(next) = text.lines().skip_while(|l| !l.starts_with("#EXT-X-STREAM-INF")).skip(1).find(|l| !l.trim().is_empty() && !l.starts_with('#')) {
            at = url::Url::parse(&at).ok().and_then(|u| u.join(next.trim()).ok()).ok_or_else(|| FluxError::ParseError("播放列表读不出来".to_string()))?.to_string();
            continue;
        }
        if !text.contains("#EXT-X-ENDLIST") {
            return Err(FluxError::InvalidArgument("直播不能下载，等它结束有了回放再试".to_string()));
        }
        return Ok(text.lines().filter_map(|l| l.strip_prefix("#EXTINF:")?.split(',').next()?.trim().parse::<f64>().ok()).sum());
    }
    Err(FluxError::ParseError("播放列表读不出来".to_string()))
}

/// Whether the line of a playlist names a key that only a licensed player gets.
fn is_locked(line: &str) -> bool {
    let Some(of) = line.strip_prefix("#EXT-X-KEY:").or_else(|| line.strip_prefix("#EXT-X-SESSION-KEY:")) else { return false };
    let open = of.contains("METHOD=NONE") || of.contains("METHOD=AES-128");
    !open || (of.contains("KEYFORMAT=") && !of.contains("KEYFORMAT=\"identity\""))
}

fn is_playlist(kind: &str, url: &url::Url, start: &[u8]) -> bool {
    let start = start.strip_prefix(b"\xef\xbb\xbf").unwrap_or(start);
    start.starts_with(b"#EXTM3U") || (start.is_empty() && (kind.contains("mpegurl") || url.path().ends_with(".m3u8")))
}

/// Why nothing, or not all, was answered.
pub struct Broken {
    pub why: FluxError,
    /// The answer had begun: nothing can be said any more, and it ends too early.
    pub begun: bool,
}

impl From<FluxError> for Broken {
    fn from(why: FluxError) -> Self {
        Self { why, begun: false }
    }
}

impl Relay {
    pub fn new(token: String, source: PlayableSource, keeps: bool) -> Self {
        Self { token, source, closed: watch::Sender::new(false), secret: RandomState::new(), keeps, missed: AtomicUsize::new(0), way: OnceCell::new() }
    }

    fn sign(&self, url: &str) -> String {
        format!("{:016x}", self.secret.hash_one(url))
    }

    /// Whether `url` stood in one of its playlists.
    pub fn named(&self, url: &str, signed: &str) -> bool {
        self.sign(url) == signed
    }

    pub fn missed(&self) -> usize {
        self.missed.load(Ordering::Relaxed)
    }

    fn own(&self) -> &str {
        self.source.urls.first().map_or("", String::as_str)
    }

    /// By what it asks: a stream from outside does not lead into the user's own network, one that is there may.
    async fn way(&self, router: &NetworkRouter) -> FluxResult<&NetworkRouter> {
        let find = || async { if NetworkRouter::leads_out(self.own()).await { router.outward() } else { Ok(router.at_most(MOST_PART)) } };
        self.way.get_or_try_init(find).await
    }

    /// Answers with what is at `at`, or with the stream's own playlist. `used` is called as it goes along.
    pub async fn answer(&self, router: &NetworkRouter, socket: &mut (impl AsyncRead + AsyncWrite + Unpin), at: Option<String>, range: Option<&str>, used: impl Fn()) -> Result<(), Broken> {
        let mut closed = self.closed.subscribe();
        tokio::select! {
            _ = closed.wait_for(|c| *c) => Ok(()),
            done = self.pass(router, socket, at, range, used) => done,
        }
    }

    async fn pass(&self, router: &NetworkRouter, socket: &mut (impl AsyncRead + AsyncWrite + Unpin), at: Option<String>, range: Option<&str>, used: impl Fn()) -> Result<(), Broken> {
        let stalled = |_| FluxError::NetworkTimeout("视频服务器没有回应".to_string());
        let router = self.way(router).await?;
        let url = at.unwrap_or_else(|| self.own().to_string());
        let mut headers = headers_for(&self.source.headers, self.own(), &url);
        if let Some(range) = range {
            headers.insert("Range".to_string(), range.to_string());
        }
        if self.keeps {
            return Ok(self.pass_whole(router, socket, &url, headers).await.inspect_err(|_| { self.missed.fetch_add(1, Ordering::Relaxed); })?);
        }
        let mut got = tokio::time::timeout(STALLED, router.open_stream(self.source.route_policy, &url, &headers)).await.map_err(stalled)??;
        let status = got.status().as_u16();
        let said = |name: &str| got.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let (kind, length, part) = (said("content-type"), got.content_length(), said("content-range"));
        let from = got.url().clone();
        let first = tokio::time::timeout(STALLED, got.chunk()).await.map_err(stalled)?.map_err(|e| FluxError::Network(e.to_string()))?.unwrap_or_default();
        if status < 300 && is_playlist(&kind.to_ascii_lowercase(), &from, &first) {
            let mut all = first.to_vec();
            while let Some(more) = tokio::time::timeout(STALLED, got.chunk()).await.map_err(stalled)?.map_err(|e| FluxError::Network(e.to_string()))? {
                all.extend_from_slice(&more);
                if all.len() > MOST {
                    return Err(FluxError::ParseError("播放列表太大".to_string()).into());
                }
            }
            self.write_list(socket, &all, &from).await;
            return Ok(());
        }
        if socket.write_all(head_of(status, &kind, &part, length).as_bytes()).await.is_err() {
            return Ok(());
        }
        let broke = |why| Broken { why, begun: true };
        let mut next = Some(first);
        while let Some(piece) = next {
            if write_piece(socket, &piece, length.is_none()).await.is_err() {
                return Ok(());
            }
            used();
            next = tokio::time::timeout(STALLED, got.chunk()).await.map_err(|e| broke(stalled(e)))?.map_err(|e| broke(FluxError::Network(e.to_string())))?;
        }
        if length.is_none() {
            let _ = socket.write_all(LAST_PIECE).await;
        }
        Ok(())
    }

    async fn pass_whole(&self, router: &NetworkRouter, socket: &mut (impl AsyncWrite + Unpin), url: &str, headers: HashMap<String, String>) -> FluxResult<()> {
        let options = RequestOptions { headers, timeout: Duration::from_secs(120), max_retries: 4 };
        let got = router.get_response(self.source.route_policy, url, &options).await?;
        if got.status >= 300 {
            return Err(FluxError::Network(format!("HTTP {}", got.status)));
        }
        let said = |name: &str| got.headers.get(name).map_or("", String::as_str);
        let from = url::Url::parse(&got.final_url).map_err(|e| FluxError::ParseError(e.to_string()))?;
        if is_playlist(&said("content-type").to_ascii_lowercase(), &from, &got.body) {
            self.write_list(socket, &got.body, &from).await;
        } else {
            let head = head_of(got.status, said("content-type"), said("content-range"), Some(got.body.len() as u64));
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(&got.body).await;
        }
        Ok(())
    }

    async fn write_list(&self, socket: &mut (impl AsyncWrite + Unpin), list: &[u8], from: &url::Url) {
        let body = rewrite(String::from_utf8_lossy(list).trim_start_matches('\u{feff}'), from, &self.token, |url| self.sign(url));
        let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n", body.len());
        let _ = socket.write_all(head.as_bytes()).await;
        let _ = socket.write_all(body.as_bytes()).await;
    }
}

fn head_of(status: u16, kind: &str, part: &str, length: Option<u64>) -> String {
    let mut head = format!("HTTP/1.1 {status} {}\r\nConnection: close\r\n", if status < 400 { "OK" } else { "Refused" });
    for (name, value) in [("Content-Type", kind), ("Content-Range", part), ("Content-Length", &length.map(|n| n.to_string()).unwrap_or_default())] {
        if !value.is_empty() {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    if length.is_none() {
        head.push_str("Transfer-Encoding: chunked\r\n");
    }
    head.push_str("\r\n");
    head
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_a_playlist_names_leads_through() {
        let base = url::Url::parse("https://a.example/v/index.m3u8?k=1").unwrap();
        let text = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"/key?i=1\",IV=0x1\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\"\n#EXTINF:4,\nseg 1.ts?s=1&t=2\n\nhttps://b.example/2.m4s\n#EXT-X-ENDLIST";
        let out = rewrite(text, &base, "tok", |_| "sig".to_string());
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[1], "#EXT-X-KEY:METHOD=AES-128,URI=\"x.ts?t=tok&s=sig&u=https%3A%2F%2Fa.example%2Fkey%3Fi%3D1\",IV=0x1");
        assert_eq!(lines[2], "#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\"");
        assert_eq!(lines[4], "x.ts?t=tok&s=sig&u=https%3A%2F%2Fa.example%2Fv%2Fseg%25201.ts%3Fs%3D1%26t%3D2");
        assert_eq!(lines[5], "x.m4s?t=tok&s=sig&u=https%3A%2F%2Fb.example%2F2.m4s");
        assert_eq!(lines[6], "#EXT-X-ENDLIST");
    }

    #[test]
    fn a_licensed_key_is_known() {
        for open in ["#EXT-X-KEY:METHOD=NONE", "#EXT-X-KEY:METHOD=AES-128,URI=\"k\"", "#EXT-X-KEY:METHOD=AES-128,URI=\"k\",KEYFORMAT=\"identity\"", "#EXTINF:4,"] {
            assert!(!is_locked(open), "{open}");
        }
        for locked in ["#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\",KEYFORMAT=\"com.apple.streamingkeydelivery\"", "#EXT-X-SESSION-KEY:METHOD=SAMPLE-AES-CTR,URI=\"data:\"", "#EXT-X-KEY:METHOD=AES-128,URI=\"k\",KEYFORMAT=\"com.widevine\""] {
            assert!(is_locked(locked), "{locked}");
        }
    }

    #[tokio::test]
    async fn a_stream_from_outside_does_not_lead_inside() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let inside = format!("http://{}/", listener.local_addr().unwrap());
        let router = NetworkRouter::new(None).unwrap();
        for policy in [flux_core::RoutePolicy::Direct, flux_core::RoutePolicy::Proxy] {
            let relay = Relay::new("t".into(), PlayableSource::page("http://93.184.216.34/a.m3u8".into(), policy), false);
            let (mut own, _player) = tokio::io::duplex(1024);
            let Err(broken) = relay.answer(&router, &mut own, Some(inside.clone()), None, || {}).await else { panic!("it was asked") };
            assert!(broken.why.to_string().contains("局域网") && !broken.begun, "{}", broken.why);
        }
    }

    #[tokio::test]
    async fn live_and_licensed_streams_are_not_kept() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(async move {
            use tokio::io::AsyncReadExt;
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let body = match String::from_utf8_lossy(&buf[..n]).split_whitespace().nth(1) {
                    Some("/live") => "#EXTM3U\n#EXTINF:4,\n1.ts\n",
                    Some("/drm") => "#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://a\"\n#EXTINF:4,\n1.ts\n#EXT-X-ENDLIST\n",
                    Some("/master") => "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nfilm\n",
                    _ => "#EXTM3U\n#EXTINF:4,\n1.ts\n#EXTINF:2.5,\n2.ts\n#EXT-X-ENDLIST\n",
                };
                let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
            }
        });
        let router = NetworkRouter::new(None).unwrap();
        let of = async |name: &str| keepable(&router, &format!("http://{at}/{name}")).await;
        assert_eq!(of("master").await.unwrap(), 6.5);
        assert!(of("live").await.unwrap_err().to_string().contains("直播"));
        assert!(of("drm").await.unwrap_err().to_string().contains("DRM"));
    }
}
