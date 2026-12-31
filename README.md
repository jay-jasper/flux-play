# FluxPlay

A cross-platform native desktop media, anime, entertainment, and AI language-learning hub built with `nsh` (TSX) + Rust (`ext/fluxplay-native` + `crates/*`).

> 📖 **新手必看详细使用说明**：[中文完整使用指南 (docs/USER_GUIDE.md)](./docs/USER_GUIDE.md) — 涵盖 3 分钟上手、追番/片源、手机随身影院、AI 外语学习、办公隐身、4K 壁纸工坊、全球电台/跑团/小游戏及常见问题排查。应用内也可随时按 `Cmd+K` 或在「设置 → 使用说明」直接查看。

## Key Capabilities

- **Multi-Protocol Anime & Video Sources**: Bangumi schedule + Bilibili / YouTube / Renren / Hongguo / Douyin / TikTok / Local / Jellyfin, plus a unified third-party source engine supporting **Kazumi**, **Animeko (HTML/JSON)**, **Stremio (HTTP + BT)**, **MacCMS v10 (JSON/XML)**, **RSS / Torznab Magnet**, **Miru / Sora JS Extensions (built-in QuickJS sandbox)**, **FluxPlay Custom Rules (CSS/XPath/JSONPath/Regex)**, **Alist Cloud Drive**, **Real-Debrid / TorBox**, **Visual Rule Playground**, **Automated Rule Health Patrol**, and a **hidden WebView stream sniffer**.
- **Built-in BitTorrent, Streaming & Playback Enhancements**: Pure-Rust `librqbit` sequential BT streaming with automatic **FFmpeg live MKV-to-HLS remuxing**, **AniSkip** OP/ED auto-skip, **online subtitle search & live timing shift (`Shift+[` / `Shift+]`)**, **Anime4K GPU sharpen**, **Voice Clarity Boost & Silence Skip**, **2-pass FFmpeg GIF & MP4 clip export**, **Local/NAS Poster Wall Scraper**, **LRU disk cache eviction**, and **System Diagnostics**.
- **LAN Web PWA, Public Tunnel, Watch Party & Native Mobile Shell (`mobile/`)**: Built-in LAN HTTP server (`Settings → Network → 局域网 Web 访问`) + one-click **Cloudflare HTTPS Tunnel / Tailscale** public access, 5-tab mobile PWA (danmaku, 2x long-press, sleep timer, AniSkip, online subtitles, GIF export, AI summary, SM-2 review, dictation, shadowing, AI roleplay TTS), **Watch Party** synced rooms, **Phone Wireless Remote + Live Companion Subtitle Screen**, **DLNA SSDP** TV casting, and a **Capacitor 7 iOS/Android shell** in `mobile/`.
- **Cross-Platform Office Privacy & Offline Camera Gestures**: macOS (`NSWindowSharingNone`, Dock & Mission Control stealth, CoreAudio headphone-disconnect guard, lock-screen stealth, global hotkeys) + Windows (`WDA_EXCLUDEFROMCAPTURE`, `RegisterHotKey`, `tasklist` meeting guard, click-through) + Linux (`/proc` meeting guard, X11 `wmctrl`/`xprop` stealth), 4 disguise skins (`Cmd+Shift+W`), phone remote boss key, and offline **Apple Vision / MediaPipe** hand gestures & multi-face peek guard.
- **AI Foreign Language Learning & Knowledge OS**: Context-aware subtitle breakdown (DeepSeek / Gemini / OpenAI / Ollama), pure-Rust Whisper ASR transcription, **offline native OS TTS**, **AI Video Summary & Clickable Chapters**, **AI Roleplay Speaking Coach**, blind listening / dictation / shadowing mic recorder, bilingual `.srt` export, SM-2 Study Center, **28-day Growth Heatmap Report**, **Obsidian Vault Markdown export**, **AnkiConnect** sync, **AniList / MAL / Simkl** auto-scrobble, **WebDAV / GitHub Gist** cloud sync, **`Cmd+K` Spotlight Command Palette**, and **Custom Playlists**.

## Architecture & Development

```text
App.tsx              the entry
src/                 the app's TSX modules
ext/                 the app's Rust: one nshm crate per directory
└── fluxplay-native/
    ├── Cargo.toml
    └── src/lib.rs
nsh.json             "dependencies": { "fluxplay-native": { "path": "ext/fluxplay-native" } }
```

Add another crate with `cargo new --lib ext/<name>` and `nsh add --path ext/<name>`.

```sh
nsh run                      # this machine's backend; --target ios, android, web, macos, linux, windows or gpui
nsh check                    # type checks App.tsx against the declarations generated from it
nsh test                     # App.test.tsx, headless (cargo test in ext/<crate> for the Rust); --target to run it on a platform
nsh package --target web     # or ios, android, macos, linux, windows
```

`nsh` describes the crate's exports with a small program of the crate and builds the app's hosts with it linked in.
TSX edits are hot updates; Rust edits rebuild and restart the app. The first build writes the crate's TypeScript declarations into
`.nsh/types/fluxplay-native.d.ts`, doc comments included.

A function or a member runs the way its Rust signature says: one that is not `async` runs inside the TSX call and
returns its value (`Format.times(2)`, `counter.count`); an `async fn` returns a Promise and runs as a task with NSH's
services; a module function taking `cx: &mut ModuleCx` reaches the platform in order with the UI and returns a Promise.
Register more in `ext/fluxplay-native/src/lib.rs` with `registry.register::<…>()` (components), `registry.module::<…>()` and
`registry.class::<…>()`.

The `nsh` commands build the app's hosts with the nshm linked in, from the NSH crates its `Cargo.toml` depends on: crates.io's at the version of the
`nsh` you run (keep the `nsh-*` dependencies at that version when you upgrade `nsh`), or an NSH checkout's by path.

## A title bar of your own

The window keeps the system's title bar. To draw your own in its place (the window's background up to its top edge,
your controls beside the window's), hide the system's and lay out a `TitleBar` row at the top: it moves the window
and keeps its content clear of the window controls where it meets them, so a bar over each pane of a split view only
steps aside on the pane at the window's edge.

```tsx
import { mount, Text, View } from "nsh";
import { TitleBar } from "nsh/base";
import { Window } from "nsh/desktop";

mount(() => (
  <Window id="main" titleBar={{ style: "hidden" }}>
    <View class="flex-1">
      <TitleBar class="h-11 border-b border-border">
        <Text class="px-3 font-semibold">fluxplay</Text>
      </TitleBar>
    </View>
  </Window>
));
```

Its own padding goes on a view inside it; see [TitleBar](https://nsh.dev/elements/title-bar).

NSH-generated files stay in `.nsh/`: runner sources in `.nsh/rust/` and default packages in `.nsh/out/`.
Cargo keeps its normal `target/` directory and respects your existing `CARGO_TARGET_DIR`.

We recommend building with [huacnlee/cargo](https://github.com/huacnlee/cargo), the Cargo NSH is developed with: a
drop-in fork that builds each dependency once for all your projects and Git worktrees and keeps its build directory
under a size limit on its own, with nothing to configure. It builds under `~/.cargo/targets/` and still puts the
binaries in `target/`; it replaces `~/.cargo/bin/cargo`, and its README says how to put rustup's back.

```sh
curl -fsSL https://huacnlee.github.io/cargo/install.sh | sh     # Windows: irm https://huacnlee.github.io/cargo/install.ps1 | iex
```

## 安全声明、免责声明与开源协议（Security, Disclaimer & License）

### 🔒 安全与隐私声明（Security & Privacy）
- **本地优先、零遥测**：FluxPlay 不包含任何第三方统计 SDK、广告追踪或后台行为上报。您的平台 Cookie、AI API Key、WebDAV / GitHub Gist / AniList / Simkl Token、观看历史与生词卡片**仅保存在本地设备**，不会上传至任何开发者服务器。
- **摄像头 100% 离线端侧运行**：手势控制与多人防偷窥（macOS Apple Vision / Windows & Linux MediaPipe）完全在本地内存推理，**绝不录制、不截图、不缓存、不上传任何视频帧或人脸数据**；关闭开关后立即释放硬件占用。
- **局域网与公网隧道安全**：开启「局域网随身影院」或「Cloudflare / Tailscale 公网穿透」前，**强烈建议设置强 PIN 码**以防未授权访问；使用完毕请及时关闭公网隧道。
- **第三方脚本沙箱隔离**：Miru / Sora 等第三方 JS 扩展运行在受限 QuickJS 沙箱中，无法直接读写文件系统或执行系统命令。完整政策与漏洞私密上报方式见 [SECURITY.md](./SECURITY.md)。

### ⚖️ 法律与内容免责声明（Disclaimer）
- **纯技术工具定位**：FluxPlay 是一款开源、中立的跨平台本地媒体播放与 AI 外语学习工具，**本身不托管、不存储、不提供、亦不分发任何受版权保护的影视、动漫、字幕或磁力种子内容**。
- **用户合规责任**：软件内支持的第三方片源规则、RSS、BT、WebDAV / Alist 网盘及自定义脚本均由用户自行配置与导入，请严格遵守所在国家与地区的著作权法并支持正版平台。
- **AI 内容提示**：AI 台词精讲、翻译、视频总结与口语陪练均由用户自行配置的第三方或本地模型生成，仅供学习参考。完整声明见 [DISCLAIMER.md](./DISCLAIMER.md)。

### 📄 开源协议与第三方致谢（License & Third-Party Notices）
- **本项目许可证**：基于 **[MIT License](./LICENSE)** 开源，按“现状（AS-IS）”提供。
- **主要开源依赖与数据协议**：`nsh` / `Tokio` / `Axum` / `Serde` / `rquickjs (QuickJS)` / `Capacitor` (MIT / Apache-2.0)、`librqbit` / `hls.js` / `MediaPipe` (Apache-2.0)、`bangumi-data` (CC BY 4.0)；外部可选调用 `FFmpeg` (LGPL/GPL)、`cloudflared` (Apache-2.0)、`Tailscale` (BSD-3-Clause)。完整清单见 [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md)。
