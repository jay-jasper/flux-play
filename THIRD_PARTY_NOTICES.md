# 第三方开源组件与数据许可声明（Third-Party Notices）

FluxPlay 得以构建离不开以下优秀的开源项目与开放数据协议，特此致谢并列出其许可证：

## 核心框架与运行时
| 组件 | 用途 | 许可证 |
|---|---|---|
| **nsh / nsh-core** | 跨平台桌面 TSX + Rust 原生渲染框架 | MIT / Apache-2.0 |
| **Tokio** | Rust 异步网络与并发运行时 | MIT |
| **Axum / Hyper / Reqwest** | HTTP 客户端、本地流代理与局域网服务 | MIT / Apache-2.0 |
| **Serde / serde_json** | 高性能序列化与反序列化 | MIT / Apache-2.0 |
| **librqbit** | 纯 Rust BitTorrent 顺序下载与流媒体引擎 | Apache-2.0 |
| **quickjs-jit（rquickjs 分支，QuickJS）** | 嵌入式 JavaScript 沙箱引擎（第三方脚本扩展） | MIT |
| **scraper / html5ever** | HTML 解析与 CSS 选择器引擎 | ISC / MIT / Apache-2.0 |
| **qrcode** | 局域网与公网隧道 SVG 二维码生成 | MIT / Apache-2.0 |
| **regex / url / base64** | 正则匹配、URL 解析与编码工具 | MIT / Apache-2.0 |
| **Capacitor** | 移动端 iOS / Android 原生封装壳（`mobile/`） | MIT |

## 前端与媒体库
| 组件 | 用途 | 许可证 |
|---|---|---|
| **hls.js 1.5.18** | 手机/Web 端 HLS (`.m3u8`) 播放支持，随应用分发，许可证全文见 `ext/fluxplay-native/vendor/hls.js/LICENSE`（© 2017 Dailymotion，部分 © 2013–2015 Brightcove） | Apache-2.0 |

## 外部可选命令行工具（用户按需自行安装，非内置分发）
- **FFmpeg**（LGPL v2.1+ / GPL v2+）：仅作为用户系统已安装的外部 CLI 进程调用，用于 MKV 直播转封装、截图、学习音频切片与 GIF/MP4 剪辑导出。
- **cloudflared**（Apache-2.0） / **Tailscale**（BSD-3-Clause）：仅作为用户自行安装的外部工具调用，用于开启公网安全隧道。
- **whisper.cpp**（MIT） / **Ollama**（MIT）：可选本地离线语音识别与大语言模型服务。

## 开放数据与元数据协议
- **Bangumi 番组计划 & bangumi-data**：动漫资料与正版播放站点索引遵循 [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) 协议。
- **AniSkip / Jikan (MyAnimeList)**：片头/片尾跳过时间轴与公开元数据接口。
- **OpenSubtitles**：公开字幕检索服务。
