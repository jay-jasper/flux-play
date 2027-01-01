//! Public HTTPS tunnel manager (Cloudflare Quick Tunnel & Tailscale)
//! so users can safely reach their home FluxPlay LAN Web PWA from anywhere.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;

use flux_core::{FluxError, FluxResult};
use qrcode::{QrCode, render::svg};
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Child;

#[derive(Debug, Clone, Serialize)]
pub struct TunnelStatus {
    pub running: bool,
    pub provider: String,
    pub url: String,
    pub qr_svg: String,
    pub has_cloudflared: bool,
    pub has_tailscale: bool,
    pub note: String,
}

struct ActiveTunnel {
    provider: String,
    url: String,
    qr_svg: String,
    child: Option<Child>,
}

pub struct TunnelManager {
    inner: Mutex<Option<ActiveTunnel>>,
}

impl TunnelManager {
    pub fn new() -> Self {
        Self { inner: Mutex::new(None) }
    }

    /// Only looks: the settings ask for it while they are drawn.
    pub fn status(&self) -> TunnelStatus {
        let has_cf = program("cloudflared").is_some();
        let has_ts = program("tailscale").is_some();
        let mut broke = false;
        if let Ok(mut g) = self.inner.lock() {
            broke = g.as_mut().and_then(|t| t.child.as_mut()).is_some_and(|c| !matches!(c.try_wait(), Ok(None)));
            if broke {
                *g = None;
            }
            if let Some(t) = g.as_ref() {
                return TunnelStatus {
                    running: true,
                    provider: t.provider.clone(),
                    url: t.url.clone(),
                    qr_svg: t.qr_svg.clone(),
                    has_cloudflared: has_cf,
                    has_tailscale: has_ts,
                    note: "公网访问已开启，打开链接后要输入 PIN 码".into(),
                };
            }
        }
        TunnelStatus {
            running: false,
            provider: String::new(),
            url: String::new(),
            qr_svg: String::new(),
            has_cloudflared: has_cf,
            has_tailscale: has_ts,
            note: if broke {
                "公网隧道已断开，请重新开启".into()
            } else if has_cf || has_ts {
                "可以开启：先设好至少 6 位的 PIN 码".into()
            } else {
                format!("没有找到 cloudflared 或 tailscale，先安装一个{}", if cfg!(target_os = "macos") { "（brew install cloudflared）" } else if cfg!(windows) { "（winget install Cloudflare.cloudflared）" } else { "" })
            },
        }
    }

    pub fn stop(&self) -> TunnelStatus {
        if let Ok(mut g) = self.inner.lock() {
            *g = None;
        }
        self.status()
    }

    pub async fn start(&self, provider: &str, local_port: u16) -> FluxResult<TunnelStatus> {
        self.stop();
        if provider == "tailscale" {
            let tailscale = program("tailscale").ok_or_else(|| FluxError::NotFound("没有找到 tailscale，请先安装并登录 Tailscale".into()))?;
            let out = tokio::process::Command::new(tailscale)
                .args(["ip", "-4"])
                .output()
                .await
                .map_err(|e| FluxError::Network(format!("无法调用 tailscale：{e}")))?;
            if !out.status.success() {
                return Err(FluxError::Network("Tailscale 未连接，请先登录 Tailscale 客户端".into()));
            }
            let ip = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or_default()
                .trim()
                .to_string();
            if ip.is_empty() {
                return Err(FluxError::Network("未能获取 Tailscale IPv4 地址".into()));
            }
            let url = format!("http://{ip}:{local_port}");
            let qr = render_qr(&url);
            if let Ok(mut g) = self.inner.lock() {
                *g = Some(ActiveTunnel {
                    provider: "tailscale".into(),
                    url,
                    qr_svg: qr,
                    child: None,
                });
            }
            return Ok(self.status());
        }

        // Default: Cloudflare Quick Tunnel (`cloudflared tunnel --url http://127.0.0.1:<port>`)
        let cloudflared = program("cloudflared").ok_or_else(|| {
            FluxError::NotFound(
                "未安装 cloudflared。macOS 可运行 `brew install cloudflared`，Windows 可运行 `winget install Cloudflare.cloudflared`".into(),
            )
        })?;
        self.open(&cloudflared, local_port).await
    }

    async fn open(&self, cloudflared: &Path, local_port: u16) -> FluxResult<TunnelStatus> {
        let target = format!("http://127.0.0.1:{local_port}");
        let mut child = tied(cloudflared)
            .args(["tunnel", "--no-autoupdate", "--url", &target])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| FluxError::Network(format!("无法运行 cloudflared：{e}")))?;

        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| FluxError::Network("无法读取 cloudflared 输出".into()))?;
        let mut lines = BufReader::new(stderr).lines();
        let found = tokio::time::timeout(std::time::Duration::from_secs(18), async {
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(url) = quick_address(&line) {
                    return Some(url);
                }
            }
            None
        })
        .await
        .ok()
        .flatten();

        let Some(url) = found else {
            return Err(FluxError::Network("没有拿到 Cloudflare 公网地址，请检查网络后再试".into()));
        };

        // Keep draining stderr in background so child doesn't block on pipe
        tokio::spawn(async move {
            while let Ok(Some(_)) = lines.next_line().await {}
        });

        let qr = render_qr(&url);
        if let Ok(mut g) = self.inner.lock() {
            *g = Some(ActiveTunnel {
                provider: "cloudflared".into(),
                url,
                qr_svg: qr,
                child: Some(child),
            });
        }
        Ok(self.status())
    }
}

/// An app opened from the Finder has a short PATH.
fn program(name: &str) -> Option<PathBuf> {
    flux_stream::probe::tool(name).or_else(|| flux_stream::probe::tool(&format!("{name}.exe")))
}

/// Runs `program` until this process lets go of its input, however it ends: a public address must
/// not outlive the app.
#[cfg(unix)]
fn tied(program: &Path) -> tokio::process::Command {
    let mut shell = tokio::process::Command::new("/bin/sh");
    shell.arg("-c").arg(r#"exec 3<&0; "$0" "$@" 3<&- & p=$!; { read _ <&3; kill $p; } & r=$!; wait $p; kill $r"#).arg(program);
    shell
}

#[cfg(not(unix))]
fn tied(program: &Path) -> tokio::process::Command {
    tokio::process::Command::new(program)
}

/// The tunnel's address in a line cloudflared writes; `api.` is where it asks for one.
fn quick_address(line: &str) -> Option<String> {
    let from = &line[line.find("https://")?..];
    let end = from.find(|c: char| c.is_whitespace() || "|\"'".contains(c)).unwrap_or(from.len());
    let url = url::Url::parse(&from[..end]).ok()?;
    let host = url.host_str().filter(|h| h.ends_with(".trycloudflare.com") && *h != "api.trycloudflare.com")?;
    Some(format!("https://{host}"))
}

fn render_qr(text: &str) -> String {
    QrCode::new(text.as_bytes())
        .map(|code| {
            code.render::<svg::Color>()
                .min_dimensions(180, 180)
                .dark_color(svg::Color("#111827"))
                .light_color(svg::Color("#ffffff"))
                .build()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_tunnels_own_address_counts() {
        let found = quick_address("2026 INF |  https://blue-sky.trycloudflare.com    |");
        assert_eq!(found.as_deref(), Some("https://blue-sky.trycloudflare.com"));
        assert_eq!(quick_address(r#"ERR Post "https://api.trycloudflare.com/tunnel": timeout"#), None);
        assert_eq!(quick_address("INF see https://developers.cloudflare.com/x?u=.trycloudflare.com"), None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_tunnel_ends_with_its_owner_and_is_seen_to_end() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("flux_tunnel_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (fake, pid) = (dir.join("cloudflared"), dir.join("pid"));
        let script = format!("#!/bin/sh\necho $$ > '{}'\necho 'INF | https://a-b.trycloudflare.com |' >&2\nexec sleep 60\n", pid.display());
        std::fs::write(&fake, script).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let signal = |how: &str| {
            let id = std::fs::read_to_string(&pid).unwrap();
            std::process::Command::new("/bin/kill").args([how, id.trim()]).stderr(Stdio::null()).status().unwrap().success()
        };
        async fn soon(mut done: impl FnMut() -> bool) -> bool {
            for _ in 0..100 {
                if done() {
                    return true;
                }
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            }
            false
        }

        let tunnel = TunnelManager::new();
        assert_eq!(tunnel.open(&fake, 1).await.unwrap().url, "https://a-b.trycloudflare.com");
        assert!(tunnel.status().running && signal("-0"));
        assert!(signal("-KILL"));
        assert!(soon(|| !tunnel.status().running).await);

        tunnel.open(&fake, 1).await.unwrap();
        assert!(signal("-0"));
        drop(tunnel);
        assert!(soon(|| !signal("-0")).await);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
