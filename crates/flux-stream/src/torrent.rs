//! Built-in BitTorrent sequential streaming engine powered by `librqbit`.
//! Lazily starts a single `librqbit::Session` on first BT/magnet playback and streams
//! selected video files over `StreamProxy`'s local HTTP Range endpoint.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use flux_core::{FluxError, FluxResult};
use librqbit::api::TorrentIdOrHash;
use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, ManagedTorrent, Session, SessionOptions};
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncSeek};
use tokio::sync::OnceCell;

/// Real-time status of an active BitTorrent stream session.
#[derive(Debug, Clone, Serialize)]
pub struct TorrentStatsInfo {
    pub peers: usize,
    pub speed_mbps: f64,
    pub progress_bytes: u64,
    pub total_bytes: u64,
    pub state: String,
}

const VIDEO_EXTS: &[(&str, &str)] = &[
    (".mp4", "video/mp4"),
    (".m4v", "video/mp4"),
    (".mkv", "video/x-matroska"),
    (".webm", "video/webm"),
    (".mov", "video/quicktime"),
    (".flv", "video/x-flv"),
    (".avi", "video/x-msvideo"),
];

/// Returns true if a URL is a magnet URI or a `.torrent` file URL.
pub fn is_torrent_url(url: &str) -> bool {
    let u = url.trim();
    if u.starts_with("magnet:") {
        return true;
    }
    let path = u.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    u.starts_with("http") && path.ends_with(".torrent")
}

/// Returns the MIME type for a video filename, or `None` if not a recognized video file.
pub fn video_mime(filename: &str) -> Option<&'static str> {
    let low = filename.to_ascii_lowercase();
    VIDEO_EXTS
        .iter()
        .find(|(ext, _)| low.ends_with(ext))
        .map(|(_, mime)| *mime)
}

/// Picks the best video file `(file_index, file_len, mime_type)` from a list of `(filename, len)`.
pub fn pick_video_file(files: &[(String, u64)]) -> Option<(usize, u64, &'static str)> {
    files
        .iter()
        .enumerate()
        .filter_map(|(idx, (name, len))| Some((idx, *len, video_mime(name)?)))
        .max_by_key(|(_, len, _)| *len)
}

/// A live BitTorrent stream ready to open sequential `FileStream` readers for HTTP Range requests.
pub struct TorrentHandle {
    rt: tokio::runtime::Handle,
    session: Arc<Session>,
    pub torrent_id: usize,
    pub handle: Arc<ManagedTorrent>,
    pub file_idx: usize,
    pub file_len: u64,
    pub mime_type: &'static str,
}

impl TorrentHandle {
    pub async fn open_stream(&self) -> FluxResult<impl AsyncRead + AsyncSeek + Unpin + Send> {
        self.handle
            .clone()
            .stream(self.file_idx)
            .await
            .map_err(|e| FluxError::Network(format!("打开 BT 视频流失败：{e}")))
    }

    pub fn needs_remux(&self) -> bool {
        matches!(self.mime_type, "video/x-matroska" | "video/x-msvideo" | "video/x-flv")
    }

    pub fn stats(&self) -> TorrentStatsInfo {
        let s = self.handle.stats();
        let (peers, speed_mbps) = match &s.live {
            Some(live) => (live.snapshot.peer_stats.live as usize, live.download_speed.mbps),
            None => (0, 0.0),
        };
        TorrentStatsInfo {
            peers,
            speed_mbps,
            progress_bytes: s.progress_bytes,
            total_bytes: s.total_bytes.max(self.file_len),
            state: format!("{:?}", s.state),
        }
    }

    pub fn close(&self) {
        let session = self.session.clone();
        let id = self.torrent_id;
        self.rt.spawn(async move {
            let _ = session.delete(TorrentIdOrHash::Id(id), true).await;
        });
    }
}

/// Lazily initialized BitTorrent session manager shared across `StreamProxy`.
pub struct TorrentEngine {
    session: OnceCell<Arc<Session>>,
}

impl TorrentEngine {
    pub fn new() -> Self {
        Self { session: OnceCell::new() }
    }

    async fn session(&self) -> FluxResult<Arc<Session>> {
        self.session
            .get_or_try_init(|| async {
                let dir = cache_dir();
                let _ = std::fs::remove_dir_all(&dir);
                let _ = std::fs::create_dir_all(&dir);
                let opts = SessionOptions {
                    persistence: None,
                    ..Default::default()
                };
                Session::new_with_opts(dir, opts)
                    .await
                    .map_err(|e| FluxError::Internal(format!("启动内置 BT 引擎失败：{e}")))
            })
            .await
            .cloned()
    }

    /// Adds a magnet URI or `.torrent` URL, waits for metadata, and selects the main video file.
    pub async fn open(&self, url: &str) -> FluxResult<TorrentHandle> {
        let session = self.session().await?;
        let opts = AddTorrentOptions {
            overwrite: true,
            ..Default::default()
        };
        let added = tokio::time::timeout(
            Duration::from_secs(30),
            session.add_torrent(AddTorrent::from_url(url), Some(opts)),
        )
        .await
        .map_err(|_| FluxError::NetworkTimeout("解析种子元数据超时，请重试或换一条磁力线路".to_string()))?
        .map_err(|e| FluxError::Network(format!("解析磁力/种子失败：{e}")))?;

        let (torrent_id, handle) = match added {
            AddTorrentResponse::Added(id, h) | AddTorrentResponse::AlreadyManaged(id, h) => (id, h),
            AddTorrentResponse::ListOnly(_) => {
                return Err(FluxError::Internal("BT 引擎返回了只读列表".to_string()));
            }
        };

        tokio::time::timeout(Duration::from_secs(30), handle.wait_until_initialized())
            .await
            .map_err(|_| FluxError::NetworkTimeout("等待种子初始化超时".to_string()))?
            .map_err(|e| FluxError::Network(format!("种子初始化失败：{e}")))?;

        let files: Vec<(String, u64)> = handle
            .with_metadata(|m| {
                m.file_infos
                    .iter()
                    .map(|f| (f.relative_filename.to_string_lossy().into_owned(), f.len))
                    .collect()
            })
            .map_err(|e| FluxError::ParseError(format!("读取种子文件列表失败：{e}")))?;

        let Some((file_idx, file_len, mime_type)) = pick_video_file(&files) else {
            let _ = session.delete(TorrentIdOrHash::Id(torrent_id), true).await;
            return Err(FluxError::NotFound("种子里没有找到可播放的视频文件".to_string()));
        };

        Ok(TorrentHandle {
            rt: tokio::runtime::Handle::current(),
            session,
            torrent_id,
            handle,
            file_idx,
            file_len,
            mime_type,
        })
    }
}

fn cache_dir() -> PathBuf {
    std::env::temp_dir().join(format!("fluxplay-bt-{}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_torrent_and_magnet_urls() {
        assert!(is_torrent_url("magnet:?xt=urn:btih:0123456789abcdef"));
        assert!(is_torrent_url("https://mikanani.me/Download/2026/ep1.torrent?token=1"));
        assert!(!is_torrent_url("https://cdn.example/video.m3u8"));
    }

    #[test]
    fn picks_largest_video_file_ignoring_non_video_extras() {
        let files = vec![
            ("README.txt".to_string(), 1024),
            ("Fonts/font.ttf".to_string(), 9_000_000),
            ("NCOP.mp4".to_string(), 40_000_000),
            ("[Sub] Anime - 01 [1080P].mkv".to_string(), 650_000_000),
        ];
        let picked = pick_video_file(&files).unwrap();
        assert_eq!(picked, (3, 650_000_000, "video/x-matroska"));
    }
}
