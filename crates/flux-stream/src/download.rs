use std::collections::{HashMap, HashSet};
use std::fs;
use std::future::Future;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flux_core::{FluxError, FluxResult, RoutePolicy};
use flux_net::NetworkRouter;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncSeekExt, AsyncWriteExt, BufReader};
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinHandle;

use crate::{probe, relay};

/// A server that sends nothing for this long has stalled.
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
/// The pieces of a torrent may be long in coming.
const TORRENT_STALL: Duration = Duration::from_secs(15 * 60);
/// A segment is asked for several times before it is given up.
const PLAYLIST_STALL: Duration = Duration::from_secs(11 * 60);
/// So many are downloaded at once, torrents apart from the others.
const DIRECT: usize = 3;
const TORRENTS: usize = 2;

const FROM_THE_START: &str = "分段视频不能断点续传，继续时会从头下载";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl DownloadStatus {
    fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Downloading)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadTask {
    pub id: String,
    pub platform: String,
    pub item_id: String,
    pub episode_id: String,
    pub title: String,
    pub save_path: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub status: DownloadStatus,
    /// Why it failed, or what to know before a paused one goes on.
    pub error: Option<String>,
    /// How long each file of it is at its server: one of another length is not gone on with.
    #[serde(default)]
    pub sizes: Vec<u64>,
}

impl DownloadTask {
    /// Where what there is of it waits: the file, its sound, and the two put together.
    fn parts(&self) -> [String; 3] {
        ["part", "sound.part", "joined.part"].map(|end| format!("{}.{end}", self.save_path))
    }

    fn delete_parts(&self) {
        self.parts().iter().for_each(|p| { let _ = fs::remove_file(p); });
    }
}

/// What to download; `platform`, `item_id` and `episode_id` let the app start it again.
#[derive(Debug, Clone, Default)]
pub struct DownloadRequest {
    pub platform: String,
    pub item_id: String,
    pub episode_id: String,
    pub title: String,
}

/// Downloads files to disk as they arrive and keeps the task list across launches.
pub struct DownloadManager {
    router: Arc<NetworkRouter>,
    download_dir: RwLock<PathBuf>,
    tasks: Arc<TaskList>,
    jobs: Mutex<HashMap<String, Job>>,
    direct: Arc<Semaphore>,
    torrents: Arc<Semaphore>,
}

/// The work on a task. Told to stop, it drops what it does, and FFmpeg with it.
struct Job {
    stop: watch::Sender<bool>,
    end: JoinHandle<()>,
}

/// A video that is ready to be downloaded.
pub struct Opened {
    pub what: Files,
    /// How its name ends, with or without the dot; empty for what it is called already.
    pub ext: String,
    /// So many bytes more go to the system's temporary folder meanwhile.
    pub aside: u64,
    /// Runs once the download is over, however it ended.
    pub done: Box<dyn FnOnce() + Send>,
}

pub enum Files {
    One(String),
    /// Picture and sound apart; FFmpeg puts them together.
    Tracks { picture: String, sound: String, hevc: bool },
    /// An HLS stream of `StreamProxy::register_playlist_to_keep`, and how many of its parts could not be had.
    Playlist { url: String, missed: Box<dyn Fn() -> usize + Send + Sync> },
}

struct Over(Option<Box<dyn FnOnce() + Send>>);

impl Drop for Over {
    fn drop(&mut self) {
        if let Some(done) = self.0.take() {
            done();
        }
    }
}

struct TaskList {
    items: RwLock<Vec<DownloadTask>>,
    /// Where the list is saved; `None` keeps it in memory.
    file: Option<PathBuf>,
    /// Held from reading the list to having it on the disk.
    saving: Mutex<()>,
}

impl TaskList {
    fn update(&self, id: &str, f: impl FnOnce(&mut DownloadTask)) {
        if let Ok(mut items) = self.items.write() {
            if let Some(task) = items.iter_mut().find(|t| t.id == id) {
                f(task);
            }
        }
    }

    fn get(&self, id: &str) -> Option<DownloadTask> {
        self.items.read().ok()?.iter().find(|t| t.id == id).cloned()
    }

    /// Changes the status if it is one that `may` be changed; the task as it then is.
    fn turn(&self, id: &str, may: impl FnOnce(DownloadStatus) -> bool, to: DownloadStatus, why: Option<String>) -> Option<DownloadTask> {
        let mut turned = None;
        self.update(id, |t| {
            if may(t.status) {
                (t.status, t.error) = (to, why);
                turned = Some(t.clone());
            }
        });
        if turned.is_some() {
            self.save();
        }
        turned
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let _only = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(Ok(json)) = self.items.read().map(|items| serde_json::to_string_pretty(&*items)) else { return };
        let new = file.with_extension("json.tmp");
        if fs::write(&new, json).is_ok() {
            let _ = fs::rename(&new, file);
        }
    }
}

impl DownloadManager {
    pub fn new(router: Arc<NetworkRouter>, download_dir: PathBuf, file: Option<PathBuf>) -> Self {
        let raw = file.as_deref().and_then(|f| fs::read(f).ok()).unwrap_or_default();
        let mut items: Vec<DownloadTask> = serde_json::from_slice(&raw).unwrap_or_else(|_| {
            // The next change writes over it.
            if let Some(file) = file.as_deref().filter(|_| !raw.is_empty()) {
                let _ = fs::copy(file, file.with_extension("unreadable.json"));
            }
            vec![]
        });
        for task in items.iter_mut().filter(|t| t.status.is_active()) {
            task.status = DownloadStatus::Paused;
            if task.sizes.is_empty() {
                from_the_start(task);
            } else {
                task.downloaded_bytes = task.parts()[..2].iter().map(|p| length(p)).sum();
            }
        }
        Self {
            router,
            download_dir: RwLock::new(download_dir),
            tasks: Arc::new(TaskList { items: RwLock::new(items), file, saving: Mutex::new(()) }),
            jobs: Mutex::default(),
            direct: Arc::new(Semaphore::new(DIRECT)),
            torrents: Arc::new(Semaphore::new(TORRENTS)),
        }
    }

    pub fn download_dir(&self) -> PathBuf {
        self.download_dir.read().map(|d| d.clone()).unwrap_or_default()
    }

    /// Where the next downloads go; those there are stay where they are.
    pub fn set_download_dir(&self, dir: PathBuf) -> FluxResult<()> {
        fs::create_dir_all(&dir).map_err(|e| FluxError::Internal(format!("这个文件夹不能用：{e}")))?;
        // A folder that only reads would fail at the end of each download.
        let probe = dir.join(".fluxplay-write-test");
        fs::write(&probe, b"").map_err(|e| FluxError::Internal(format!("这个文件夹不能写入：{e}")))?;
        let _ = fs::remove_file(&probe);
        if let Ok(mut d) = self.download_dir.write() {
            *d = dir;
        }
        Ok(())
    }

    /// Notes a download and starts it when its turn comes: only then is it opened, by `open`.
    pub fn enqueue(&self, req: DownloadRequest, torrent: bool, open: impl Future<Output = FluxResult<Opened>> + Send + 'static) -> FluxResult<DownloadTask> {
        let task = self.note(req)?;
        self.start(task.clone(), torrent, open);
        Ok(task)
    }

    /// Goes on with a paused or failed download, opened anew by `open`.
    pub fn resume(&self, task_id: &str, torrent: bool, open: impl Future<Output = FluxResult<Opened>> + Send + 'static) -> bool {
        let may = |s| matches!(s, DownloadStatus::Paused | DownloadStatus::Failed);
        let Some(task) = self.tasks.turn(task_id, may, DownloadStatus::Queued, None) else { return false };
        self.start(task, torrent, open);
        true
    }

    fn start(&self, task: DownloadTask, torrent: bool, open: impl Future<Output = FluxResult<Opened>> + Send + 'static) {
        let (router, tasks) = (self.router.clone(), self.tasks.clone());
        let (turns, stall) = if torrent { (self.torrents.clone(), TORRENT_STALL) } else { (self.direct.clone(), STALL_TIMEOUT) };
        let (stop, mut stopped) = watch::channel(false);
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let id = task.id.clone();
        let before = jobs.remove(&id);
        let end = tokio::spawn(async move {
            // Two do not write to one file.
            if let Some(before) = before {
                let _ = before.end.await;
            }
            let work = async {
                let _turn = turns.acquire_owned().await;
                if tasks.get(&task.id).is_none_or(|t| t.status != DownloadStatus::Queued) {
                    return None;
                }
                Some(fetch(&router, &tasks, &task.id, open, stall).await)
            };
            let done = tokio::select! {
                biased;
                _ = stopped.wait_for(|s| *s) => None,
                done = work => done,
            };
            finish(&tasks, &task, done);
        });
        jobs.insert(id, Job { stop, end });
    }

    fn stop(&self, task_id: &str) {
        if let Some(job) = self.jobs.lock().unwrap_or_else(|e| e.into_inner()).get(task_id) {
            let _ = job.stop.send(true);
        }
    }

    /// Puts it on the list.
    fn note(&self, req: DownloadRequest) -> FluxResult<DownloadTask> {
        let dir = self.download_dir();
        fs::create_dir_all(&dir)
            .map_err(|e| FluxError::Internal(format!("create download dir failed: {e}")))?;
        let millis = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let mut items = self
            .tasks
            .items
            .write()
            .map_err(|e| FluxError::Internal(format!("download lock poisoned: {e}")))?;
        let task = DownloadTask {
            id: format!("dl-{millis}-{}", items.len()),
            save_path: free_path(&dir, &req.title, "mp4", &names(&items)).display().to_string(),
            platform: req.platform,
            item_id: req.item_id,
            episode_id: req.episode_id,
            title: req.title,
            downloaded_bytes: 0,
            total_bytes: 0,
            status: DownloadStatus::Queued,
            error: None,
            sizes: vec![],
        };
        items.insert(0, task.clone());
        drop(items);
        self.tasks.save();

        Ok(task)
    }

    pub fn list(&self) -> Vec<DownloadTask> {
        self.tasks.items.read().map(|g| g.clone()).unwrap_or_default()
    }

    /// Stops a download for now; what there is of it stays.
    pub fn pause(&self, task_id: &str) -> bool {
        let paused = self.tasks.turn(task_id, DownloadStatus::is_active, DownloadStatus::Paused, None).is_some();
        if paused {
            self.stop(task_id);
        }
        paused
    }

    /// Stops a running or paused download; its partial file is deleted.
    pub fn cancel(&self, task_id: &str) -> bool {
        let may = |s: DownloadStatus| s.is_active() || s == DownloadStatus::Paused;
        let Some(task) = self.tasks.turn(task_id, may, DownloadStatus::Cancelled, None) else { return false };
        self.stop(task_id);
        task.delete_parts();
        true
    }

    /// Takes an ended or paused task off the list; the downloaded file stays, a partial one goes.
    pub fn remove(&self, task_id: &str) {
        let Some(task) = self.tasks.get(task_id).filter(|t| !t.status.is_active()) else { return };
        if let Ok(mut items) = self.tasks.items.write() {
            items.retain(|t| t.id != task_id || t.status.is_active());
        }
        self.tasks.save();
        if self.tasks.get(task_id).is_none() {
            task.delete_parts();
        }
    }
}

/// The names that are taken, without their ends: what a torrent's file is called is known late.
fn names(items: &[DownloadTask]) -> HashSet<PathBuf> {
    items.iter().map(|t| Path::new(&t.save_path).with_extension("")).collect()
}

fn length(path: &str) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

/// An HLS stream is written by FFmpeg, which cannot go on with a file.
fn from_the_start(task: &mut DownloadTask) {
    task.delete_parts();
    task.error = (task.downloaded_bytes > 0).then(|| FROM_THE_START.to_string());
    (task.downloaded_bytes, task.total_bytes) = (0, 0);
}

/// Notes how it went; `None` when it was stopped.
fn finish(tasks: &TaskList, started: &DownloadTask, done: Option<FluxResult<()>>) {
    match done {
        // Paused at the last moment, it is there all the same.
        Some(Ok(())) => {
            if tasks.turn(&started.id, |s| s != DownloadStatus::Cancelled, DownloadStatus::Completed, None).is_none() {
                let _ = tasks.get(&started.id).map(|t| fs::remove_file(t.save_path));
            }
        }
        Some(Err(e)) => {
            tasks.turn(&started.id, DownloadStatus::is_active, DownloadStatus::Failed, Some(e.to_string()));
        }
        None => {}
    }
    let Some(task) = tasks.get(&started.id) else { return started.delete_parts() };
    match task.status {
        DownloadStatus::Completed | DownloadStatus::Cancelled => task.delete_parts(),
        DownloadStatus::Paused if task.sizes.is_empty() => {
            tasks.update(&task.id, from_the_start);
            tasks.save();
        }
        DownloadStatus::Failed if task.sizes.is_empty() => task.delete_parts(),
        _ => {}
    }
}

/// Opens what the task is for and downloads it to where the task says.
async fn fetch(router: &NetworkRouter, tasks: &TaskList, id: &str, open: impl Future<Output = FluxResult<Opened>>, stall: Duration) -> FluxResult<()> {
    let gone = || FluxError::NotFound("下载任务已经不在了".to_string());
    let Opened { what, ext, aside, done } = open.await?;
    let _over = Over(Some(done));
    let ext = ext.trim_start_matches('.');
    if let Ok(mut items) = tasks.items.write() {
        let taken: HashSet<PathBuf> = names(&items.iter().filter(|t| t.id != id).cloned().collect::<Vec<_>>());
        if let Some(t) = items.iter_mut().find(|t| t.id == id) {
            t.status = if t.status == DownloadStatus::Queued { DownloadStatus::Downloading } else { t.status };
            let path = Path::new(&t.save_path);
            // It keeps the kind of file it is.
            if !ext.is_empty() && path.extension().is_none_or(|e| e != ext) && length(&t.parts()[0]) == 0 {
                t.save_path = free_path(path.parent().unwrap_or(path), &t.title, ext, &taken).display().to_string();
            }
        }
    }
    tasks.save();
    let task = tasks.get(id).ok_or_else(gone)?;
    let [part, sound_part, joined] = task.parts();
    let ready = match what {
        Files::One(url) => {
            tasks.update(id, |t| t.sizes.truncate(1));
            fetch_part(router, tasks, id, &url, &part, 0, Room { aside, ..Default::default() }, stall).await?;
            part
        }
        Files::Tracks { picture, sound, hevc } => {
            // The sound is small: with its length first, the whole is soon told.
            fetch_part(router, tasks, id, &sound, &sound_part, 0, Room::default(), stall).await?;
            fetch_part(router, tasks, id, &picture, &part, 1, Room { joins: true, ..Default::default() }, stall).await?;
            let mut args = vec!["-v", "error", "-y", "-i", &part, "-i", &sound_part, "-map", "0:v:0", "-map", "1:a:0", "-c", "copy", "-strict", "-2"];
            if hevc {
                args.extend(["-tag:v", "hvc1"]);
            }
            args.extend(["-movflags", "+faststart", "-f", "mp4", &joined]);
            probe::run_tool("ffmpeg", &args, Duration::from_secs(1800)).await.map_err(|e| FluxError::Internal(format!("画面和声音合并失败：{e}")))?;
            joined
        }
        Files::Playlist { url, missed } => {
            tasks.update(id, |t| t.sizes.clear());
            fetch_playlist(router, tasks, id, &url, &part, missed).await?;
            part
        }
    };
    fs::rename(&ready, &task.save_path).map_err(|e| FluxError::Internal(format!("保存文件失败：{e}")))
}

/// What a file needs on the disk besides itself.
#[derive(Default)]
struct Room {
    aside: u64,
    /// It is then written once more, with its sound.
    joins: bool,
}

/// Downloads the `nth` file of a task to `path`, going on with what is there of it.
#[allow(clippy::too_many_arguments)]
async fn fetch_part(router: &NetworkRouter, tasks: &TaskList, id: &str, url: &str, path: &str, nth: usize, room: Room, stall: Duration) -> FluxResult<()> {
    let io = |e: std::io::Error| FluxError::Internal(format!("写入文件失败：{e}"));
    let known = tasks.get(id).and_then(|t| t.sizes.get(nth).copied()).unwrap_or(0);
    let have = length(path);
    // One byte at least is asked for: there is no range behind the end.
    let mut start = if have <= known { have.min(known.saturating_sub(1)) } else { 0 };
    let (mut resp, total) = loop {
        let headers = if start > 0 { HashMap::from([("Range".to_string(), format!("bytes={start}-"))]) } else { HashMap::new() };
        let resp = tokio::time::timeout(stall, router.open_stream(RoutePolicy::Direct, url, &headers)).await.map_err(|_| stalled(stall))??;
        let status = resp.status().as_u16();
        let told = resp.headers().get("content-range").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        if start > 0 && status == 206 && told == format!("bytes {start}-{}/{known}", known - 1) {
            break (resp, known);
        }
        if resp.status().is_success() && status != 206 {
            start = 0;
            break (resp, 0);
        }
        // It is another file by now.
        if start > 0 && matches!(status, 206 | 416) {
            start = 0;
            continue;
        }
        return Err(FluxError::Network(format!("HTTP {status}")));
    };
    let total = if total > 0 { total } else { resp.content_length().unwrap_or(0) };
    let mut others = 0;
    tasks.update(id, |t| {
        t.sizes.resize(t.sizes.len().max(nth + 1), 0);
        t.sizes[nth] = total;
        others = t.sizes[..nth].iter().sum();
        t.total_bytes = t.sizes.iter().sum();
        t.downloaded_bytes = others + start;
    });
    // By these lengths it goes on after a crash too.
    tasks.save();
    let dir = Path::new(path).parent().unwrap_or(Path::new("."));
    let again = if room.joins { total + others } else { 0 };
    fits(&[(dir, total.saturating_sub(start) + again), (&std::env::temp_dir(), room.aside)])?;
    let mut file = tokio::fs::OpenOptions::new().create(true).write(true).truncate(start == 0).open(path).await.map_err(io)?;
    file.seek(SeekFrom::Start(start)).await.map_err(io)?;
    let mut done = start;
    while let Some(chunk) = tokio::time::timeout(stall, resp.chunk()).await.map_err(|_| stalled(stall))?.map_err(|e| FluxError::Network(e.to_string()))? {
        file.write_all(&chunk).await.map_err(io)?;
        done += chunk.len() as u64;
        tasks.update(id, |t| t.downloaded_bytes = others + done);
    }
    file.flush().await.map_err(io)?;
    if total > 0 && done < total {
        return Err(FluxError::Network(format!("连接提前断开（{done}/{total} 字节）")));
    }
    Ok(())
}

fn stalled(after: Duration) -> FluxError {
    FluxError::NetworkTimeout(format!("{} 秒没有收到数据", after.as_secs()))
}

/// Has FFmpeg write the HLS stream at `url` to `path` as one file.
async fn fetch_playlist(router: &NetworkRouter, tasks: &TaskList, id: &str, url: &str, path: &str, missed: Box<dyn Fn() -> usize + Send + Sync>) -> FluxResult<()> {
    let holes = || FluxError::Network("有片段下载不下来，请重试或换一个片源".to_string());
    let lasts = relay::keepable(router, url).await?;
    let ffmpeg = probe::tool("ffmpeg").ok_or_else(|| FluxError::NotFound(format!("下载分段视频要先安装 ffmpeg（{}）", flux_core::GET_FFMPEG)))?;
    let mut child = tokio::process::Command::new(ffmpeg)
        .args(["-v", "error", "-nostats", "-y", "-protocol_whitelist", "http,tcp,crypto,data", "-i", url])
        .args(["-c", "copy", "-sn", "-dn", "-movflags", "+faststart", "-progress", "pipe:1", "-f", "mp4", path])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| FluxError::Internal(format!("ffmpeg 打不开：{e}")))?;
    let mut told = BufReader::new(child.stdout.take().ok_or_else(|| FluxError::Internal("ffmpeg 没有输出".to_string()))?).lines();
    let (mut written, mut at, mut since) = (0u64, 0f64, Instant::now());
    // It tells how far it is twice a second, also while it waits.
    while let Ok(Some(line)) = told.next_line().await {
        if missed() > 0 {
            return Err(holes());
        }
        match line.split_once('=') {
            Some(("total_size", n)) => written = n.trim().parse().unwrap_or(written),
            Some(("out_time_us", n)) => {
                let now = n.trim().parse::<f64>().map_or(at, |us| us / 1e6);
                if now > at {
                    (at, since) = (now, Instant::now());
                    let total = written as f64 * (lasts / at).max(1.0);
                    tasks.update(id, |t| (t.downloaded_bytes, t.total_bytes) = (written, total as u64));
                }
            }
            _ => {}
        }
        if since.elapsed() > PLAYLIST_STALL {
            return Err(stalled(PLAYLIST_STALL));
        }
    }
    let ended = child.wait().await.map_err(|e| FluxError::Internal(e.to_string()))?;
    if missed() > 0 {
        return Err(holes());
    }
    // It may leave out what it cannot read, and say that all went well.
    if !ended.success() || at < lasts * 0.9 - 5.0 {
        return Err(FluxError::ParseError("这个分段视频下载不完整，请换一个片源".to_string()));
    }
    let size = length(path);
    tasks.update(id, |t| (t.downloaded_bytes, t.total_bytes) = (size, size));
    Ok(())
}

/// The disk a folder is on and the bytes free there, where the system tells.
#[cfg(unix)]
fn free_space(dir: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let disk = std::os::unix::fs::MetadataExt::dev(&fs::metadata(dir).ok()?);
    let dir = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: the path ends with a zero and `told` is written only by the call.
    unsafe {
        let mut told: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(dir.as_ptr(), &mut told) == 0).then_some((disk, told.f_bavail as u64 * told.f_frsize as u64))
    }
}

/// shortcut: not asked on Windows, where a full disk shows when it is; ask GetDiskFreeSpaceExW when that is missed.
#[cfg(not(unix))]
fn free_space(_: &Path) -> Option<(u64, u64)> {
    None
}

/// Refuses what the disks have no room for.
fn fits(needs: &[(&Path, u64)]) -> FluxResult<()> {
    let found: Vec<_> = needs.iter().filter_map(|(dir, bytes)| Some((free_space(dir)?, *bytes))).collect();
    for ((disk, free), _) in &found {
        let needed: u64 = found.iter().filter(|((d, _), _)| d == disk).map(|(_, bytes)| bytes).sum();
        if needed > *free {
            let gb = |n: u64| n as f64 / 1e9;
            return Err(FluxError::Internal(format!("磁盘空间不够：还要 {:.1} GB，只剩 {:.1} GB。清理后重试", gb(needed), gb(*free))));
        }
    }
    Ok(())
}

/// `<title>.<ext>` in `dir`, numbered when a file has that name or it is one of `used`, which have no ends.
fn free_path(dir: &Path, title: &str, ext: &str, used: &HashSet<PathBuf>) -> PathBuf {
    let clean: String = title
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c })
        .take(60)
        .collect();
    let name = clean.trim().trim_matches('.');
    let name = if name.is_empty() { "video" } else { name };
    (1..)
        .map(|n| match n {
            1 => dir.join(format!("{name}.{ext}")),
            _ => dir.join(format!("{name} ({n}).{ext}")),
        })
        .find(|p| !p.exists() && !Path::new(&format!("{}.part", p.display())).exists() && !used.contains(&p.with_extension("")))
        .unwrap_or_else(|| dir.join(name))
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;

    use super::*;

    /// Serves `body`, declaring `declared` bytes, then holds the connection open.
    async fn serve(body: &'static [u8], declared: usize, hold: bool) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.expect("accept");
            let _ = sock.read(&mut [0u8; 512]).await;
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {declared}\r\n\r\n");
            let _ = sock.write_all(head.as_bytes()).await;
            let _ = sock.write_all(body).await;
            if hold {
                while sock.write_all(b"x").await.is_ok() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            }
        });
        format!("http://{addr}/clip.mp4")
    }

    async fn wait_for(mgr: &DownloadManager, status: DownloadStatus) -> DownloadTask {
        for _ in 0..200 {
            let task = mgr.list().remove(0);
            if task.status == status {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("never {status:?}: {:?}", mgr.list());
    }

    fn setup(name: &str) -> (PathBuf, Arc<NetworkRouter>) {
        let dir = std::env::temp_dir().join(format!("flux_dl_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("dir");
        (dir, Arc::new(NetworkRouter::new(None).expect("router")))
    }

    fn request(title: &str) -> DownloadRequest {
        DownloadRequest { title: title.to_string(), ..Default::default() }
    }

    async fn opened(what: Files) -> FluxResult<Opened> {
        Ok(Opened { what, ext: String::new(), aside: 0, done: Box::new(|| {}) })
    }

    /// A server of one file that gives parts of it, slowly; what was asked of it.
    struct Slow {
        url: String,
        body: Arc<RwLock<Vec<u8>>>,
        asked: Arc<RwLock<Vec<String>>>,
    }

    async fn slow(len: usize) -> Slow {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let url = format!("http://{}/clip.mp4", listener.local_addr().expect("addr"));
        let of = Slow { url, body: Arc::new(RwLock::new((0..len).map(|i| (i * 7 / 3) as u8).collect())), asked: Arc::default() };
        let (body, asked) = (of.body.clone(), of.asked.clone());
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let (body, asked) = (body.read().unwrap().clone(), asked.clone());
                tokio::spawn(async move {
                    let mut head = [0u8; 1024];
                    let n = sock.read(&mut head).await.unwrap_or(0);
                    let head = String::from_utf8_lossy(&head[..n]).to_lowercase();
                    let range = head.split("range: bytes=").nth(1).and_then(|r| r.split("\r\n").next()).unwrap_or("").to_string();
                    let start: usize = range.trim_end_matches('-').parse().unwrap_or(0);
                    let part = if range.is_empty() { "200 OK\r\n".to_string() } else { format!("206 Partial\r\nContent-Range: bytes {start}-{}/{}\r\n", body.len() - 1, body.len()) };
                    asked.write().unwrap().push(range);
                    let _ = sock.write_all(format!("HTTP/1.1 {part}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len() - start).as_bytes()).await;
                    for piece in body[start..].chunks(10_000) {
                        if sock.write_all(piece).await.is_err() {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                });
            }
        });
        of
    }

    async fn loaded(mgr: &DownloadManager, bytes: u64) -> DownloadTask {
        for _ in 0..500 {
            let task = mgr.list().remove(0);
            if task.downloaded_bytes >= bytes {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("never {bytes}: {:?}", mgr.list());
    }

    #[tokio::test]
    async fn a_paused_download_goes_on_where_it_was() {
        let (dir, router) = setup("pause");
        let of = slow(400_000).await;
        let file = dir.join("downloads.json");
        let mgr = DownloadManager::new(router.clone(), dir.clone(), Some(file.clone()));
        let id = mgr.enqueue(request("clip"), false, opened(Files::One(of.url.clone()))).expect("enqueue").id;
        let part = loaded(&mgr, 50_000).await.parts()[0].clone();
        // The app is quit without a word: the list on the disk says that it runs.
        let killed = fs::read(&file).unwrap();
        assert!(mgr.pause(&id) && !mgr.pause(&id));
        tokio::time::sleep(Duration::from_millis(60)).await;
        let there = length(&part);
        assert!((50_000..400_000).contains(&there));
        fs::write(&file, killed).unwrap();

        let mgr = DownloadManager::new(router.clone(), dir.clone(), Some(file.clone()));
        let task = mgr.list().remove(0);
        assert_eq!((task.status, task.downloaded_bytes, task.total_bytes), (DownloadStatus::Paused, there, 400_000));
        assert!(mgr.resume(&id, false, opened(Files::One(of.url.clone()))));
        assert!(!mgr.resume(&id, false, opened(Files::One(of.url.clone()))), "it runs already");
        let task = wait_for(&mgr, DownloadStatus::Completed).await;
        assert!(fs::read(&task.save_path).unwrap() == *of.body.read().unwrap());
        assert_eq!(*of.asked.read().unwrap(), [String::new(), format!("{there}-")]);

        // Another file by now: from the start.
        let id = mgr.enqueue(request("other"), false, opened(Files::One(of.url.clone()))).expect("enqueue").id;
        loaded(&mgr, 50_000).await;
        mgr.pause(&id);
        *of.body.write().unwrap() = vec![9; 300_000];
        assert!(mgr.resume(&id, false, opened(Files::One(of.url.clone()))));
        let task = wait_for(&mgr, DownloadStatus::Completed).await;
        assert!(fs::read(&task.save_path).unwrap() == vec![9; 300_000]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_partial_file_goes_with_its_task() {
        let (dir, router) = setup("parts");
        let of = slow(400_000).await;
        let mgr = DownloadManager::new(router, dir.clone(), None);
        for cancel in [true, false] {
            let id = mgr.enqueue(request("clip"), false, opened(Files::One(of.url.clone()))).expect("enqueue").id;
            loaded(&mgr, 20_000).await;
            mgr.remove(&id);
            assert_eq!(mgr.list()[0].id, id, "one that runs stays");
            mgr.pause(&id);
            tokio::time::sleep(Duration::from_millis(60)).await;
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
            if cancel {
                assert!(mgr.cancel(&id));
            } else {
                mgr.remove(&id);
            }
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
            mgr.remove(&id);
            assert!(mgr.list().is_empty());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn three_are_loaded_at_once() {
        let (dir, router) = setup("three");
        let of = slow(100_000).await;
        let mgr = DownloadManager::new(router, dir.clone(), None);
        for _ in 0..7 {
            mgr.enqueue(request("clip"), false, opened(Files::One(of.url.clone()))).expect("enqueue");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(mgr.list().iter().filter(|t| t.status == DownloadStatus::Queued).count(), 4);
        // One that waits is taken back before it was ever asked for.
        assert!(mgr.cancel(&mgr.list()[0].id));
        for _ in 0..500 {
            assert!(mgr.list().iter().filter(|t| t.status == DownloadStatus::Downloading).count() <= DIRECT);
            if mgr.list()[1..].iter().all(|t| t.status == DownloadStatus::Completed) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!((fs::read_dir(&dir).unwrap().count(), of.asked.read().unwrap().len()), (6, 6));
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn torrents_of_one_title_get_files_of_their_own() {
        let (dir, router) = setup("same");
        fs::write(dir.join("clip.mkv"), b"the user's").unwrap();
        let of = slow(100_000).await;
        let mgr = DownloadManager::new(router, dir.clone(), None);
        for _ in 0..2 {
            let what = Files::One(of.url.clone());
            mgr.enqueue(request("clip"), true, async { Ok(Opened { ext: ".mkv".into(), ..opened(what).await? }) }).expect("enqueue");
        }
        for _ in 0..300 {
            if mgr.list().iter().all(|t| t.status == DownloadStatus::Completed) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let paths: HashSet<String> = mgr.list().into_iter().map(|t| t.save_path).collect();
        assert_eq!(paths.len(), 2);
        assert!(paths.iter().all(|p| p.ends_with(".mkv") && fs::read(p).unwrap() == *of.body.read().unwrap()));
        assert_eq!(fs::read(dir.join("clip.mkv")).unwrap(), b"the user's");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saves_at_once_leave_a_whole_list() {
        let (dir, router) = setup("saves");
        let file = dir.join("downloads.json");
        let mgr = DownloadManager::new(router.clone(), dir.clone(), Some(file.clone()));
        let ids: Vec<String> = (0..80).map(|_| mgr.note(request("clip")).expect("noted").id).collect();
        for to in [DownloadStatus::Completed, DownloadStatus::Failed].repeat(5) {
            std::thread::scope(|s| {
                let (mgr, file) = (&mgr, &file);
                for some in ids.chunks(20) {
                    s.spawn(move || for id in some {
                        mgr.tasks.turn(id, |_| true, to, None).expect("turned");
                        // Whenever the app ends, what is there can be read.
                        assert!(serde_json::from_slice::<Vec<DownloadTask>>(&fs::read(file).unwrap()).is_ok());
                    });
                }
            });
            let again = DownloadManager::new(router.clone(), dir.clone(), Some(file.clone())).list();
            assert!(again.len() == 80 && again.iter().all(|t| t.status == to));
        }
        // One that cannot be read is kept.
        fs::write(&file, b"[{\xff").unwrap();
        assert!(DownloadManager::new(router, dir.clone(), Some(file)).list().is_empty());
        assert_eq!(fs::read(dir.join("downloads.unreadable.json")).unwrap(), b"[{\xff");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn what_the_disk_has_no_room_for_is_refused() {
        let temp = std::env::temp_dir();
        let (_, free) = free_space(&temp).expect("told");
        assert!(free > 0 && fits(&[(&temp, 1), (&temp, 0)]).is_ok());
        // Each fits alone, both on one disk do not.
        let most = free / 3 * 2;
        assert!(fits(&[(&temp, most), (&temp, most)]).unwrap_err().to_string().contains("磁盘空间不够"));
    }

    #[tokio::test]
    async fn saves_file_and_remembers_tasks() {
        let (dir, router) = setup("ok");
        let file = Some(dir.join("downloads.json"));
        let mgr = DownloadManager::new(router.clone(), dir.clone(), file.clone());
        let url = serve(b"mp4-bytes", 9, false).await;
        mgr.enqueue(request("第 1 集/上"), false, opened(Files::One(url))).expect("enqueue");
        let task = wait_for(&mgr, DownloadStatus::Completed).await;
        assert!(task.save_path.ends_with("第 1 集 上.mp4"));
        assert_eq!(fs::read(&task.save_path).unwrap(), b"mp4-bytes");
        tokio::time::sleep(Duration::from_millis(30)).await;

        let reopened = DownloadManager::new(router, dir.clone(), file);
        assert_eq!(reopened.list()[0].status, DownloadStatus::Completed);
        reopened.remove(&task.id);
        assert!(reopened.list().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn cancel_stops_and_deletes_partial_file() {
        let (dir, router) = setup("cancel");
        let mgr = DownloadManager::new(router, dir.clone(), None);
        let url = serve(b"part", 1_000_000, true).await;
        let task = mgr.enqueue(request("clip"), false, opened(Files::One(url))).expect("enqueue");
        wait_for(&mgr, DownloadStatus::Downloading).await;
        assert!(mgr.cancel(&task.id));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(mgr.list()[0].status, DownloadStatus::Cancelled);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn short_body_is_a_failure() {
        let (dir, router) = setup("short");
        let mgr = DownloadManager::new(router, dir.clone(), None);
        let url = serve(b"part", 100, false).await;
        mgr.enqueue(request("clip"), false, opened(Files::One(url))).expect("enqueue");
        assert!(wait_for(&mgr, DownloadStatus::Failed).await.error.is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
