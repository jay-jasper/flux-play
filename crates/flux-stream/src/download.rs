use std::collections::HashSet;
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flux_core::{FluxError, FluxResult, RoutePolicy};
use flux_net::NetworkRouter;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::sync::Semaphore;

/// A server that sends nothing for this long has stalled.
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
/// The pieces of a torrent may be long in coming.
const TORRENT_STALL: Duration = Duration::from_secs(15 * 60);
/// So many torrents are downloaded at once.
const TORRENTS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    Queued,
    Downloading,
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
    pub error: Option<String>,
}

/// What to download; `platform`, `item_id` and `episode_id` let the app start it again.
#[derive(Debug, Clone, Default)]
pub struct DownloadRequest {
    pub platform: String,
    pub item_id: String,
    pub episode_id: String,
    pub title: String,
    pub url: String,
}

/// Downloads files to disk as they arrive and keeps the task list across launches.
pub struct DownloadManager {
    router: Arc<NetworkRouter>,
    download_dir: RwLock<PathBuf>,
    tasks: Arc<TaskList>,
    torrents: Arc<Semaphore>,
}

/// A torrent's video that is ready to be downloaded.
pub struct Opened {
    pub url: String,
    /// How its name ends, with the dot.
    pub ext: String,
    /// Runs once the download is over.
    pub done: Box<dyn FnOnce() + Send>,
}

struct TaskList {
    items: RwLock<Vec<DownloadTask>>,
    /// Where the list is saved; `None` keeps it in memory.
    file: Option<PathBuf>,
}

impl TaskList {
    fn update(&self, id: &str, f: impl FnOnce(&mut DownloadTask)) {
        if let Ok(mut items) = self.items.write() {
            if let Some(task) = items.iter_mut().find(|t| t.id == id) {
                f(task);
            }
        }
    }

    fn status(&self, id: &str) -> Option<DownloadStatus> {
        let items = self.items.read().ok()?;
        items.iter().find(|t| t.id == id).map(|t| t.status)
    }

    fn save(&self) {
        let (Some(file), Ok(items)) = (&self.file, self.items.read()) else {
            return;
        };
        if let Ok(json) = serde_json::to_string_pretty(&*items) {
            let _ = fs::write(file, json);
        }
    }
}

impl DownloadManager {
    pub fn new(router: Arc<NetworkRouter>, download_dir: PathBuf, file: Option<PathBuf>) -> Self {
        let mut items: Vec<DownloadTask> = file
            .as_deref()
            .and_then(|f| fs::read_to_string(f).ok())
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        for task in items.iter_mut().filter(|t| t.status.is_active()) {
            task.status = DownloadStatus::Failed;
            task.error = Some("应用退出时下载中断".to_string());
        }
        Self {
            router,
            download_dir: RwLock::new(download_dir),
            tasks: Arc::new(TaskList { items: RwLock::new(items), file }),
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

    /// Starts a download and returns its task. `on_end` runs once it completed, failed or was cancelled.
    pub fn enqueue(
        &self,
        req: DownloadRequest,
        on_end: impl FnOnce() + Send + 'static,
    ) -> FluxResult<DownloadTask> {
        let url = req.url.clone();
        let (router, tasks) = (self.router.clone(), self.tasks.clone());
        let task = self.note(req)?;
        let started = task.clone();
        tokio::spawn(async move {
            fetch(&router, &tasks, &started, &url, STALL_TIMEOUT).await;
            on_end();
        });
        Ok(task)
    }

    /// Downloads a video of a torrent when its turn comes: only then is it opened, by `open`.
    pub fn enqueue_torrent(&self, req: DownloadRequest, open: impl Future<Output = FluxResult<Opened>> + Send + 'static) -> FluxResult<DownloadTask> {
        let (router, tasks, turns) = (self.router.clone(), self.tasks.clone(), self.torrents.clone());
        let task = self.note(req)?;
        let mut started = task.clone();
        tokio::spawn(async move {
            let _turn = turns.acquire_owned().await;
            if tasks.status(&started.id) != Some(DownloadStatus::Queued) {
                return;
            }
            match open.await {
                Ok(opened) => {
                    // It keeps the kind of file it is.
                    let path = Path::new(&started.save_path).with_extension(opened.ext.trim_start_matches('.'));
                    if !opened.ext.is_empty() && !path.exists() {
                        started.save_path = path.display().to_string();
                        let to = started.save_path.clone();
                        tasks.update(&started.id, |t| t.save_path = to);
                    }
                    fetch(&router, &tasks, &started, &opened.url, TORRENT_STALL).await;
                    (opened.done)();
                }
                Err(e) => {
                    tasks.update(&started.id, |t| {
                        if t.status != DownloadStatus::Cancelled {
                            t.status = DownloadStatus::Failed;
                            t.error = Some(e.to_string());
                        }
                    });
                    tasks.save();
                }
            }
        });
        Ok(task)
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
        let used: HashSet<&str> = items.iter().map(|t| t.save_path.as_str()).collect();
        let task = DownloadTask {
            id: format!("dl-{millis}-{}", items.len()),
            save_path: free_path(&dir, &req.title, &used).display().to_string(),
            platform: req.platform,
            item_id: req.item_id,
            episode_id: req.episode_id,
            title: req.title,
            downloaded_bytes: 0,
            total_bytes: 0,
            status: DownloadStatus::Queued,
            error: None,
        };
        items.insert(0, task.clone());
        drop(items);
        self.tasks.save();

        Ok(task)
    }

    pub fn list(&self) -> Vec<DownloadTask> {
        self.tasks.items.read().map(|g| g.clone()).unwrap_or_default()
    }

    /// Stops a running download; its partial file is deleted.
    pub fn cancel(&self, task_id: &str) -> bool {
        let active = self.tasks.status(task_id).is_some_and(DownloadStatus::is_active);
        if active {
            self.tasks.update(task_id, |t| t.status = DownloadStatus::Cancelled);
            self.tasks.save();
        }
        active
    }

    /// Takes an ended task off the list; the downloaded file stays.
    pub fn remove(&self, task_id: &str) {
        if let Ok(mut items) = self.tasks.items.write() {
            items.retain(|t| t.id != task_id || t.status.is_active());
        }
        self.tasks.save();
    }
}

/// Downloads `url` to where the task says, and notes how it went.
async fn fetch(router: &NetworkRouter, tasks: &TaskList, started: &DownloadTask, url: &str, stall: Duration) {
    let part = format!("{}.part", started.save_path);
    let result = match fetch_to_file(router, tasks, &started.id, url, &part, stall).await {
        Ok(true) => fs::rename(&part, &started.save_path)
            .map(|()| true)
            .map_err(|e| FluxError::Internal(format!("保存文件失败：{e}"))),
        other => other,
    };
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(&part);
    }
    tasks.update(&started.id, |t| match result {
        Ok(true) => t.status = DownloadStatus::Completed,
        Ok(false) => t.status = DownloadStatus::Cancelled,
        Err(e) => {
            t.status = DownloadStatus::Failed;
            t.error = Some(e.to_string());
        }
    });
    tasks.save();
}

/// Writes the body to `path` as it arrives; `Ok(false)` when the task was cancelled meanwhile.
async fn fetch_to_file(
    router: &NetworkRouter,
    tasks: &TaskList,
    id: &str,
    url: &str,
    path: &str,
    stall: Duration,
) -> FluxResult<bool> {
    let io = |e: std::io::Error| FluxError::Internal(format!("写入文件失败：{e}"));
    if tasks.status(id) == Some(DownloadStatus::Cancelled) {
        return Ok(false);
    }
    let mut resp = router.open_stream(RoutePolicy::Direct, url, &Default::default()).await?;
    if !resp.status().is_success() {
        return Err(FluxError::Network(format!("HTTP {}", resp.status().as_u16())));
    }
    let total = resp.content_length().unwrap_or(0);
    tasks.update(id, |t| {
        if t.status == DownloadStatus::Queued {
            t.status = DownloadStatus::Downloading;
        }
        t.total_bytes = total;
    });
    let mut file = tokio::fs::File::create(path).await.map_err(io)?;
    let (mut done, mut since) = (0u64, std::time::Instant::now());
    loop {
        // Looks up now and then whether it is still wanted.
        let chunk = match tokio::time::timeout(Duration::from_secs(2), resp.chunk()).await {
            Ok(chunk) => chunk.map_err(|e| FluxError::Network(e.to_string()))?,
            Err(_) if tasks.status(id) == Some(DownloadStatus::Cancelled) => return Ok(false),
            Err(_) if since.elapsed() < stall => continue,
            Err(_) => return Err(FluxError::NetworkTimeout(format!("{} 秒没有收到数据", stall.as_secs()))),
        };
        since = std::time::Instant::now();
        if tasks.status(id) == Some(DownloadStatus::Cancelled) {
            return Ok(false);
        }
        let Some(chunk) = chunk else { break };
        file.write_all(&chunk).await.map_err(io)?;
        done += chunk.len() as u64;
        tasks.update(id, |t| t.downloaded_bytes = done);
    }
    file.flush().await.map_err(io)?;
    if total > 0 && done < total {
        return Err(FluxError::Network(format!("连接提前断开（{done}/{total} 字节）")));
    }
    Ok(true)
}

/// `<title>.mp4` in `dir`, numbered when a file or another task has that name.
fn free_path(dir: &Path, title: &str, used: &HashSet<&str>) -> PathBuf {
    let clean: String = title
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c })
        .take(60)
        .collect();
    let name = clean.trim().trim_matches('.');
    let name = if name.is_empty() { "video" } else { name };
    (1..)
        .map(|n| match n {
            1 => dir.join(format!("{name}.mp4")),
            _ => dir.join(format!("{name} ({n}).mp4")),
        })
        .find(|p| !p.exists() && !used.contains(p.display().to_string().as_str()))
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
            while hold {
                tokio::time::sleep(Duration::from_millis(5)).await;
                if sock.write_all(b"x").await.is_err() {
                    break;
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

    fn request(title: &str, url: String) -> DownloadRequest {
        DownloadRequest { title: title.to_string(), url, ..Default::default() }
    }

    #[tokio::test]
    async fn saves_file_and_remembers_tasks() {
        let (dir, router) = setup("ok");
        let file = Some(dir.join("downloads.json"));
        let mgr = DownloadManager::new(router.clone(), dir.clone(), file.clone());
        let url = serve(b"mp4-bytes", 9, false).await;
        mgr.enqueue(request("第 1 集/上", url), || {}).expect("enqueue");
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
        let task = mgr.enqueue(request("clip", url), || {}).expect("enqueue");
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
        mgr.enqueue(request("clip", url), || {}).expect("enqueue");
        assert!(wait_for(&mgr, DownloadStatus::Failed).await.error.is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
