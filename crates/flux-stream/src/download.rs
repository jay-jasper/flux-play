use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use flux_core::{FluxError, FluxResult, RoutePolicy};
use flux_net::{NetworkRouter, RequestOptions};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadTask {
    pub id: String,
    pub platform: String,
    pub title: String,
    pub url: String,
    pub save_path: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub status: DownloadStatus,
    pub error: Option<String>,
}

/// Concurrent local file downloader for watermark-free videos and episodes.
pub struct DownloadManager {
    router: Arc<NetworkRouter>,
    download_dir: PathBuf,
    tasks: Arc<RwLock<Vec<DownloadTask>>>,
    next_id: AtomicU64,
}

impl DownloadManager {
    pub fn new(router: Arc<NetworkRouter>, download_dir: PathBuf) -> Self {
        Self {
            router,
            download_dir,
            tasks: Arc::new(RwLock::new(Vec::new())),
            next_id: AtomicU64::new(1),
        }
    }

    pub fn download_dir(&self) -> &PathBuf {
        &self.download_dir
    }

    pub fn enqueue(
        &self,
        platform: String,
        title: String,
        url: String,
        route_policy: RoutePolicy,
        headers: HashMap<String, String>,
    ) -> FluxResult<DownloadTask> {
        fs::create_dir_all(&self.download_dir)
            .map_err(|e| FluxError::Internal(format!("create download dir failed: {e}")))?;

        let id_num = self.next_id.fetch_add(1, Ordering::Relaxed);
        let task_id = format!("dl-{id_num}");
        let safe_name: String = title
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .take(48)
            .collect();
        let file_name = format!("{}_{}_{}.mp4", platform, safe_name.trim_matches('_'), id_num);
        let save_path = self.download_dir.join(file_name);

        let task = DownloadTask {
            id: task_id.clone(),
            platform,
            title,
            url: url.clone(),
            save_path: save_path.display().to_string(),
            downloaded_bytes: 0,
            total_bytes: 0,
            status: DownloadStatus::Queued,
            error: None,
        };

        if let Ok(mut list) = self.tasks.write() {
            list.insert(0, task.clone());
        }

        let router = self.router.clone();
        let tasks = self.tasks.clone();
        tokio::spawn(async move {
            update_task(&tasks, &task_id, |t| t.status = DownloadStatus::Downloading);
            let opts = RequestOptions {
                headers,
                timeout: Duration::from_secs(60),
                max_retries: 2,
            };
            match router.get_response(route_policy, &url, &opts).await {
                Ok(resp) if resp.status < 400 => {
                    let len = resp.body.len() as u64;
                    match fs::write(&save_path, &resp.body) {
                        Ok(()) => {
                            update_task(&tasks, &task_id, |t| {
                                if t.status != DownloadStatus::Cancelled {
                                    t.downloaded_bytes = len;
                                    t.total_bytes = len;
                                    t.status = DownloadStatus::Completed;
                                }
                            });
                        }
                        Err(e) => {
                            update_task(&tasks, &task_id, |t| {
                                t.status = DownloadStatus::Failed;
                                t.error = Some(format!("write file failed: {e}"));
                            });
                        }
                    }
                }
                Ok(resp) => {
                    update_task(&tasks, &task_id, |t| {
                        t.status = DownloadStatus::Failed;
                        t.error = Some(format!("HTTP {}", resp.status));
                    });
                }
                Err(e) => {
                    update_task(&tasks, &task_id, |t| {
                        t.status = DownloadStatus::Failed;
                        t.error = Some(e.to_string());
                    });
                }
            }
        });

        Ok(task)
    }

    pub fn list(&self) -> Vec<DownloadTask> {
        self.tasks.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn cancel(&self, task_id: &str) -> bool {
        let mut found = false;
        update_task(&self.tasks, task_id, |t| {
            t.status = DownloadStatus::Cancelled;
            found = true;
        });
        found
    }
}

fn update_task<F: FnOnce(&mut DownloadTask)>(
    tasks: &Arc<RwLock<Vec<DownloadTask>>>,
    task_id: &str,
    f: F,
) {
    if let Ok(mut list) = tasks.write() {
        if let Some(task) = list.iter_mut().find(|t| t.id == task_id) {
            f(task);
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    #[tokio::test]
    async fn downloads_file_and_tracks_completed_status() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.expect("accept");
            let mut buf = [0u8; 512];
            let _ = sock.read(&mut buf).await;
            let body = b"watermark-free-mp4-bytes";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
            let _ = sock.write_all(body).await;
        });

        let dir = std::env::temp_dir().join(format!("flux_dl_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let router = Arc::new(NetworkRouter::new(None).expect("router"));
        let mgr = DownloadManager::new(router, dir.clone());
        let task = mgr
            .enqueue(
                "douyin".to_string(),
                "DemoClip".to_string(),
                format!("http://{addr}/clip.mp4"),
                RoutePolicy::Direct,
                HashMap::new(),
            )
            .expect("enqueue");

        for _ in 0..30 {
            let list = mgr.list();
            if list[0].status == DownloadStatus::Completed {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        let final_task = mgr.list().into_iter().find(|t| t.id == task.id).unwrap();
        assert_eq!(final_task.status, DownloadStatus::Completed);
        assert_eq!(final_task.downloaded_bytes, 24);
        assert_eq!(fs::read(&final_task.save_path).unwrap(), b"watermark-free-mp4-bytes");

        let _ = fs::remove_dir_all(&dir);
    }
}
