//! Passes on HLS streams that ask for headers, which the system's player cannot send: every address
//! in a playlist is written to lead through here.

use std::collections::HashMap;
use std::time::Duration;

use flux_core::{FluxError, FluxResult, PlayableSource};
use flux_net::NetworkRouter;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::watch;

/// A server that sends nothing for this long has stalled.
const STALLED: Duration = Duration::from_secs(20);
/// The most a playlist may have.
const MOST: usize = 8 << 20;

pub struct Relay {
    pub token: String,
    pub source: PlayableSource,
    pub closed: watch::Sender<bool>,
}

/// The end of a path, by which players tell what it is.
fn ext(url: &url::Url) -> &'static str {
    let path = url.path().to_ascii_lowercase();
    [".m3u8", ".ts", ".m4s", ".mp4", ".aac", ".vtt", ".key"].into_iter().find(|e| path.ends_with(e)).unwrap_or(".ts")
}

fn through(base: &url::Url, link: &str, token: &str) -> Option<String> {
    let to = base.join(link.trim()).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
    let at: String = url::form_urlencoded::byte_serialize(to.as_str().as_bytes()).collect();
    // Beside the playlist: it holds however the player came here.
    Some(format!("x{}?t={token}&u={at}", ext(&to)))
}

/// `text`, a playlist read from `base`, with all it names led through here.
pub fn rewrite(text: &str, base: &url::Url, token: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with('#') {
            out.push_str(&through(base, line, token).unwrap_or_else(|| line.to_string()));
        } else {
            let mut rest = line;
            // Keys, tracks and starts of segments are named within quotes.
            while let Some((before, after)) = rest.split_once("URI=\"") {
                let Some((link, end)) = after.split_once('"') else { break };
                out.push_str(before);
                out.push_str("URI=\"");
                out.push_str(&through(base, link, token).unwrap_or_else(|| link.to_string()));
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

fn is_playlist(kind: &str, url: &url::Url, start: &[u8]) -> bool {
    let start = start.strip_prefix(b"\xef\xbb\xbf").unwrap_or(start);
    start.starts_with(b"#EXTM3U") || (start.is_empty() && (kind.contains("mpegurl") || url.path().ends_with(".m3u8")))
}

impl Relay {
    /// Answers with what is at `at`, or with the stream's own playlist.
    pub async fn answer(&self, router: &NetworkRouter, socket: &mut (impl AsyncRead + AsyncWrite + Unpin), at: Option<String>, range: Option<&str>) -> FluxResult<()> {
        let mut closed = self.closed.subscribe();
        tokio::select! {
            _ = closed.wait_for(|c| *c) => Ok(()),
            done = self.pass(router, socket, at, range) => done,
        }
    }

    async fn pass(&self, router: &NetworkRouter, socket: &mut (impl AsyncRead + AsyncWrite + Unpin), at: Option<String>, range: Option<&str>) -> FluxResult<()> {
        let stalled = |_| FluxError::NetworkTimeout("视频服务器没有回应".to_string());
        let url = at.or_else(|| self.source.urls.first().cloned()).unwrap_or_default();
        let mut headers: HashMap<String, String> = self.source.headers.clone();
        if let Some(range) = range {
            headers.insert("Range".to_string(), range.to_string());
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
                    return Err(FluxError::ParseError("播放列表太大".to_string()));
                }
            }
            let body = rewrite(String::from_utf8_lossy(&all).trim_start_matches('\u{feff}'), &from, &self.token);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n", body.len());
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(body.as_bytes()).await;
            return Ok(());
        }
        let mut head = format!("HTTP/1.1 {status} {}\r\nConnection: close\r\n", if status < 400 { "OK" } else { "Refused" });
        for (name, value) in [("Content-Type", kind), ("Content-Range", part), ("Content-Length", length.map(|n| n.to_string()).unwrap_or_default())] {
            if !value.is_empty() {
                head.push_str(&format!("{name}: {value}\r\n"));
            }
        }
        head.push_str("\r\n");
        let mut next = Some(first);
        if socket.write_all(head.as_bytes()).await.is_err() {
            return Ok(());
        }
        while let Some(piece) = next {
            if socket.write_all(&piece).await.is_err() {
                return Ok(());
            }
            next = tokio::time::timeout(STALLED, got.chunk()).await.map_err(stalled)?.map_err(|e| FluxError::Network(e.to_string()))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_a_playlist_names_leads_through() {
        let base = url::Url::parse("https://a.example/v/index.m3u8?k=1").unwrap();
        let text = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"/key?i=1\",IV=0x1\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\"\n#EXTINF:4,\nseg 1.ts?s=1&t=2\n\nhttps://b.example/2.m4s\n#EXT-X-ENDLIST";
        let out = rewrite(text, &base, "tok");
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[1], "#EXT-X-KEY:METHOD=AES-128,URI=\"x.ts?t=tok&u=https%3A%2F%2Fa.example%2Fkey%3Fi%3D1\",IV=0x1");
        assert_eq!(lines[2], "#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\"");
        assert_eq!(lines[4], "x.ts?t=tok&u=https%3A%2F%2Fa.example%2Fv%2Fseg%25201.ts%3Fs%3D1%26t%3D2");
        assert_eq!(lines[5], "x.m4s?t=tok&u=https%3A%2F%2Fb.example%2F2.m4s");
        assert_eq!(lines[6], "#EXT-X-ENDLIST");
    }
}
