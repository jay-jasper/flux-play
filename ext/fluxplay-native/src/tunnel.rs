//! Public HTTPS tunnel manager (Cloudflare Quick Tunnel & Tailscale)
//! so users can safely reach their home FluxPlay LAN Web PWA from anywhere.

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

    pub fn status(&self) -> TunnelStatus {
        let has_cf = command_exists("cloudflared");
        let has_ts = command_exists("tailscale");
        if let Ok(g) = self.inner.lock() {
            if let Some(t) = g.as_ref() {
                return TunnelStatus {
                    running: true,
                    provider: t.provider.clone(),
                    url: t.url.clone(),
                    qr_svg: t.qr_svg.clone(),
                    has_cloudflared: has_cf,
                    has_tailscale: has_ts,
                    note: "公网隧道运行中，没有设置 PIN 码时，拿到链接的人都能访问".into(),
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
            note: if has_cf || has_ts {
                "就绪：可一键开启公网 HTTPS 安全访问".into()
            } else {
                "未检测到 cloudflared 或 tailscale（可执行 brew install cloudflared）".into()
            },
        }
    }

    pub fn stop(&self) -> TunnelStatus {
        if let Ok(mut g) = self.inner.lock() {
            if let Some(mut t) = g.take() {
                if let Some(mut child) = t.child.take() {
                    let _ = child.start_kill();
                }
            }
        }
        self.status()
    }

    pub async fn start(&self, provider: &str, local_port: u16) -> FluxResult<TunnelStatus> {
        self.stop();
        if provider == "tailscale" {
            let out = tokio::process::Command::new("tailscale")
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
        let target = format!("http://127.0.0.1:{local_port}");
        let mut child = tokio::process::Command::new("cloudflared")
            .args(["tunnel", "--no-autoupdate", "--url", &target])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| {
                FluxError::Network(
                    "未安装 cloudflared。macOS 可运行 `brew install cloudflared`，Windows 可运行 `winget install Cloudflare.cloudflared`".into(),
                )
            })?;

        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| FluxError::Network("无法读取 cloudflared 输出".into()))?;
        let mut lines = BufReader::new(stderr).lines();
        let found = tokio::time::timeout(std::time::Duration::from_secs(18), async {
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(pos) = line.find("https://") {
                    let rest = &line[pos..];
                    let end = rest
                        .find(|c: char| c.is_whitespace() || c == '|' || c == '"' || c == '\'')
                        .unwrap_or(rest.len());
                    let cand = &rest[..end];
                    if cand.contains("trycloudflare.com") {
                        return Some(cand.to_string());
                    }
                }
            }
            None
        })
        .await
        .ok()
        .flatten();

        let Some(url) = found else {
            let _ = child.start_kill();
            return Err(FluxError::Network("等待 Cloudflare 公网地址超时，请检查网络连接".into()));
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

fn command_exists(bin: &str) -> bool {
    std::process::Command::new(bin)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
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
