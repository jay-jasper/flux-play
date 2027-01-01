//! Plays videos out of torrents while they arrive, by `librqbit`.
//!
//! One session serves all. Of a torrent only the file that plays is loaded; whoever opens the same
//! torrent again shares it, and with the last of them it goes, files and all.

use std::collections::HashMap;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use flux_core::{FluxError, FluxResult};
use librqbit::api::TorrentIdOrHash;
use librqbit::dht::Id20;
use librqbit::limits::LimitsConfig;
use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, Magnet, ManagedTorrent, Session, SessionOptions};
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncSeek};
use tokio::sync::{Mutex, OnceCell};

use crate::places;

/// What others get at most, in bytes a second.
pub const UPLOAD_LIMIT: u32 = 256 * 1024;
/// How many readers there may be at once; the library's own eight are few for a player that jumps about.
const READERS: usize = 48;
/// How long the files of a torrent may take to be told.
const PATIENCE: Duration = Duration::from_secs(45);
/// A torrent stays so long after its last user: one that asks again goes on with what is there.
const LINGER: Duration = Duration::from_secs(4);

/// How a torrent comes along.
#[derive(Debug, Clone, Serialize)]
pub struct TorrentStatsInfo {
    pub peers: usize,
    /// In MB a second, as the next.
    pub speed_mbps: f64,
    pub upload_mbps: f64,
    /// Of the file that plays, as `total_bytes`.
    pub progress_bytes: u64,
    pub total_bytes: u64,
    pub uploaded_bytes: u64,
    /// What it takes on the disk, with what is made of it to be played.
    pub disk_bytes: u64,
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
    VIDEO_EXTS.iter().find(|(ext, _)| low.ends_with(ext)).map(|(_, mime)| *mime)
}

/// The video to play of `(filename, len)`: the `wanted` one where it is a video, else the largest.
pub fn pick_video_file(files: &[(String, u64)], wanted: Option<usize>) -> Option<(usize, u64, &'static str)> {
    let of = |idx: usize| files.get(idx).and_then(|(name, len)| Some((idx, *len, video_mime(name)?)));
    wanted.and_then(of).or_else(|| (0..files.len()).filter_map(of).max_by_key(|(_, len, _)| *len))
}

/// The magnet link of a `.torrent` file.
pub fn magnet_of(torrent: &[u8]) -> Option<String> {
    let found = librqbit::torrent_from_bytes(torrent).ok()?;
    let mut link = format!("magnet:?xt=urn:btih:{}", found.info_hash.as_string());
    for tracker in found.iter_announce().filter_map(|t| std::str::from_utf8(t.as_ref()).ok()) {
        link.push_str("&tr=");
        link.extend(url::form_urlencoded::byte_serialize(tracker.as_bytes()));
    }
    Some(link)
}

struct Live {
    id: usize,
    handle: Arc<ManagedTorrent>,
    folder: PathBuf,
    /// How many use each of its files.
    users: HashMap<usize, usize>,
}

struct Inner {
    dir: PathBuf,
    linger: Duration,
    /// Tests bring their own peers, and nothing looks for others.
    alone: Option<Vec<std::net::SocketAddr>>,
    session: OnceCell<Arc<Session>>,
    /// Held while one is added or deleted: the same torrent cannot come and go at once.
    live: Mutex<HashMap<Id20, Live>>,
}

/// Keeps a file of a torrent until it is dropped.
struct Hold {
    inner: Arc<Inner>,
    hash: Id20,
    file: usize,
    rt: tokio::runtime::Handle,
}

impl Drop for Hold {
    fn drop(&mut self) {
        let (inner, hash, file) = (self.inner.clone(), self.hash, self.file);
        self.rt.spawn(async move {
            tokio::time::sleep(inner.linger).await;
            inner.let_go(hash, file).await;
        });
    }
}

/// A video in a torrent, there to be read.
pub struct TorrentHandle {
    handle: Arc<ManagedTorrent>,
    folder: PathBuf,
    pub file_idx: usize,
    pub file_len: u64,
    pub mime_type: &'static str,
    /// As in its name, with the dot.
    pub ext: String,
    _hold: Hold,
}

impl TorrentHandle {
    pub async fn open_stream(&self) -> FluxResult<impl AsyncRead + AsyncSeek + Unpin + Send + 'static> {
        self.handle.clone().stream(self.file_idx).await.map_err(|e| FluxError::Network(format!("打开 BT 视频流失败：{e}")))
    }

    pub fn needs_remux(&self) -> bool {
        matches!(self.mime_type, "video/x-matroska" | "video/x-msvideo" | "video/x-flv" | "video/webm")
    }

    pub fn stats(&self) -> TorrentStatsInfo {
        let s = self.handle.stats();
        let live = s.live.as_ref();
        TorrentStatsInfo {
            peers: live.map_or(0, |l| l.snapshot.peer_stats.live as usize),
            speed_mbps: live.map_or(0.0, |l| l.download_speed.mbps),
            upload_mbps: live.map_or(0.0, |l| l.upload_speed.mbps),
            progress_bytes: s.file_progress.get(self.file_idx).copied().unwrap_or(0),
            total_bytes: self.file_len,
            uploaded_bytes: s.uploaded_bytes,
            disk_bytes: places::used(&self.folder).0,
            state: format!("{:?}", s.state),
        }
    }

    /// The files that are loaded.
    pub fn chosen(&self) -> Option<Vec<usize>> {
        self.handle.only_files()
    }
}

/// The torrents that play. It starts with the first of them.
pub struct TorrentEngine {
    inner: Arc<Inner>,
}

impl Default for TorrentEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn failed(what: &str, e: impl std::fmt::Display) -> FluxError {
    FluxError::Network(format!("{what}：{e}"))
}

impl TorrentEngine {
    pub fn new() -> Self {
        Self::with(LINGER, None)
    }

    /// An engine that knows these peers and looks for no others.
    #[cfg(any(test, feature = "test-allowance"))]
    pub fn alone(peers: Vec<std::net::SocketAddr>, linger: Duration) -> Self {
        Self::with(linger, Some(peers))
    }

    fn with(linger: Duration, alone: Option<Vec<std::net::SocketAddr>>) -> Self {
        let inner = Inner { dir: places::new_bt_dir(), linger, alone, session: OnceCell::new(), live: Mutex::default() };
        Self { inner: Arc::new(inner) }
    }

    /// Opens the video of a magnet link or `.torrent` address: that at the place `so` of the link names, else the largest.
    pub async fn open(&self, url: &str) -> FluxResult<TorrentHandle> {
        let inner = &self.inner;
        let url = url.trim();
        // Of an address of a file, what follows `#so=` is the app's own.
        let (address, mark) = if url.starts_with("magnet:") { (url, None) } else { url.split_once("#so=").map_or((url, None), |(a, m)| (a, m.parse().ok())) };
        let magnet = url.starts_with("magnet:").then(|| Magnet::parse(url)).transpose().map_err(|e| failed("磁力链接不对", e))?;
        let wanted = magnet.as_ref().and_then(Magnet::get_select_only).and_then(|s| s.first().copied()).or(mark);
        let session = inner.session().await?;
        if let Some(hash) = magnet.as_ref().and_then(Magnet::as_id20) {
            if let Some(found) = inner.join(hash, wanted).await? {
                return found.ready().await;
            }
        }
        // First what is in it: nothing is loaded before the file is chosen.
        let look = AddTorrentOptions { list_only: true, initial_peers: inner.alone.clone(), ..Default::default() };
        let told = tokio::time::timeout(PATIENCE, session.add_torrent(AddTorrent::from_url(address), Some(look)))
            .await
            .map_err(|_| FluxError::NetworkTimeout("没有找到有这个种子的人，可以再试一次或换一个片源".to_string()))?
            .map_err(|e| failed("解析磁力/种子失败", e))?;
        let AddTorrentResponse::ListOnly(told) = told else {
            return Err(FluxError::Internal("BT 引擎没有列出种子的内容".to_string()));
        };
        let files: Vec<(String, u64)> = told.info.iter_file_details().map(|f| (f.filename.to_string(), f.len)).collect();
        let (file, ..) = pick_video_file(&files, wanted).ok_or_else(|| FluxError::NotFound("种子里没有找到可播放的视频文件".to_string()))?;

        let mut live = inner.live.lock().await;
        if !live.contains_key(&told.info_hash) {
            let folder = inner.dir.join(told.info_hash.as_string());
            let _ = std::fs::remove_dir_all(&folder);
            let peers = told.seen_peers.into_iter().chain(inner.alone.clone().unwrap_or_default()).collect();
            let options = AddTorrentOptions {
                only_files: Some(vec![file]),
                overwrite: true,
                output_folder: Some(folder.to_string_lossy().into_owned()),
                initial_peers: Some(peers),
                trackers: magnet.map(|m| m.trackers),
                ..Default::default()
            };
            let added = session.add_torrent(AddTorrent::from_bytes(told.torrent_bytes), Some(options)).await;
            let (id, handle) = match added.map_err(|e| failed("打开种子失败", e))? {
                AddTorrentResponse::Added(id, h) | AddTorrentResponse::AlreadyManaged(id, h) => (id, h),
                AddTorrentResponse::ListOnly(_) => return Err(FluxError::Internal("BT 引擎没有打开种子".to_string())),
            };
            live.insert(told.info_hash, Live { id, handle, folder, users: HashMap::new() });
        }
        drop(live);
        let found = inner.join(told.info_hash, Some(file)).await?;
        found.ok_or_else(|| FluxError::Internal("种子刚被关闭，请重试".to_string()))?.ready().await
    }

    /// The folders of torrents that are in use.
    pub async fn in_use(&self) -> Vec<PathBuf> {
        self.inner.live.lock().await.values().map(|l| l.folder.clone()).collect()
    }

    /// How many use a torrent, by its hash in hex.
    #[cfg(any(test, feature = "test-allowance"))]
    pub async fn users_of(&self, hash: &str) -> usize {
        self.inner.live.lock().await.iter().find(|(h, _)| h.as_string() == hash).map_or(0, |(_, l)| l.users.values().sum())
    }

    #[cfg(any(test, feature = "test-allowance"))]
    pub fn dir(&self) -> PathBuf {
        self.inner.dir.clone()
    }
}

impl TorrentHandle {
    async fn ready(self) -> FluxResult<Self> {
        tokio::time::timeout(PATIENCE, self.handle.wait_until_initialized())
            .await
            .map_err(|_| FluxError::NetworkTimeout("种子太久没有准备好，请重试".to_string()))?
            .map_err(|e| failed("种子初始化失败", e))?;
        Ok(self)
    }
}

impl Inner {
    async fn session(&self) -> FluxResult<Arc<Session>> {
        let start = || async {
            std::fs::create_dir_all(&self.dir).map_err(|e| FluxError::Internal(format!("放不下 BT 缓存：{e}")))?;
            let mut options = SessionOptions {
                persistence: None,
                runtime_worker_threads: Some(READERS),
                ratelimits: LimitsConfig { upload_bps: NonZeroU32::new(UPLOAD_LIMIT), download_bps: None },
                ..Default::default()
            };
            if self.alone.is_some() {
                options.dht = None;
                options.disable_trackers = true;
                options.disable_local_service_discovery = true;
            }
            Session::new_with_opts(self.dir.clone(), options).await.map_err(|e| FluxError::Internal(format!("启动内置 BT 引擎失败：{e}")))
        };
        self.session.get_or_try_init(start).await.cloned()
    }

    /// One user more of a torrent that is here.
    async fn join(self: &Arc<Self>, hash: Id20, wanted: Option<usize>) -> FluxResult<Option<TorrentHandle>> {
        let mut all = self.live.lock().await;
        let Some(live) = all.get_mut(&hash) else { return Ok(None) };
        let files: Vec<(String, u64)> = live
            .handle
            .with_metadata(|m| m.file_infos.iter().map(|f| (f.relative_filename.to_string_lossy().into_owned(), f.len)).collect())
            .map_err(|e| FluxError::ParseError(format!("读取种子文件列表失败：{e}")))?;
        let Some((file, file_len, mime_type)) = pick_video_file(&files, wanted) else {
            return Err(FluxError::NotFound("种子里没有找到可播放的视频文件".to_string()));
        };
        *live.users.entry(file).or_default() += 1;
        let (handle, folder) = (live.handle.clone(), live.folder.clone());
        let ext = files[file].0.rfind('.').map(|at| files[file].0[at..].to_ascii_lowercase()).unwrap_or_default();
        // From here on it is let go by being dropped, whatever comes.
        let hold = Hold { inner: self.clone(), hash, file, rt: tokio::runtime::Handle::current() };
        self.choose(live).await;
        Ok(Some(TorrentHandle { handle, folder, file_idx: file, file_len, mime_type, ext, _hold: hold }))
    }

    /// Loads the files that are used and no others.
    async fn choose(&self, live: &Live) {
        let used = live.users.keys().copied().collect::<std::collections::HashSet<_>>();
        let now = live.handle.only_files().map(|f| f.into_iter().collect::<std::collections::HashSet<_>>());
        if now.as_ref() == Some(&used) {
            return;
        }
        // It cannot be told before the torrent has looked at its files.
        let _ = tokio::time::timeout(PATIENCE, live.handle.wait_until_initialized()).await;
        if let Some(session) = self.session.get() {
            if let Err(e) = session.update_only_files(&live.handle, &used).await {
                tracing::warn!("the files of a torrent could not be chosen: {e:#}");
            }
        }
    }

    async fn let_go(&self, hash: Id20, file: usize) {
        let mut all = self.live.lock().await;
        let Some(live) = all.get_mut(&hash) else { return };
        if let Some(n) = live.users.get_mut(&file) {
            *n -= 1;
            if *n == 0 {
                live.users.remove(&file);
            }
        }
        if !live.users.is_empty() {
            return self.choose(live).await;
        }
        let Some(live) = all.remove(&hash) else { return };
        if let Some(session) = self.session.get() {
            let _ = session.delete(TorrentIdOrHash::Id(live.id), true).await;
        }
        let _ = std::fs::remove_dir_all(&live.folder);
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_torrent_and_magnet_urls() {
        assert!(is_torrent_url("magnet:?xt=urn:btih:0123456789abcdef"));
        assert!(is_torrent_url("https://a.example/Download/2026/ep1.torrent?token=1"));
        assert!(!is_torrent_url("https://cdn.example/video.m3u8"));
    }

    #[test]
    fn picks_the_wanted_video_else_the_largest() {
        let files = vec![
            ("README.txt".to_string(), 1024),
            ("Fonts/font.ttf".to_string(), 9_000_000),
            ("NCOP.mp4".to_string(), 40_000_000),
            ("[Sub] Anime - 01 [1080P].mkv".to_string(), 650_000_000),
        ];
        assert_eq!(pick_video_file(&files, None).unwrap(), (3, 650_000_000, "video/x-matroska"));
        assert_eq!(pick_video_file(&files, Some(2)).unwrap().0, 2);
        // Not a video, or not there.
        assert_eq!(pick_video_file(&files, Some(0)).unwrap().0, 3);
        assert_eq!(pick_video_file(&files, Some(9)).unwrap().0, 3);
        assert!(pick_video_file(&files[..2], Some(0)).is_none());
    }
}
