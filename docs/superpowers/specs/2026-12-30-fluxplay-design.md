# FluxPlay 完整架构与设计规格说明书（全十合一平台 + 插件生态）

- **日期**：2026-12-30
- **项目目录**：`/Users/lee/workspaces/DevWork/fluxplay`
- **核心技术栈**：NSH 最新稳定版（`v0.11.1`，执行 `nsh upgrade` 对齐；`--template mixed`：TSX 原生 UI + Rust `nshm` 扩展）+ Rust Cargo Workspace
- **核心参考与稳定性来源**：
  - `margbug01/MyDouyin`（十合一多端架构、六大分组懒加载、零写盘硬解、本地流式代理、按需 WebView 签名器、代理隔离）
  - `beilunyang/openhongguo` / `zfdang/hongguo-open-player`（红果免登录设备档案与 CENC `aes-128-ctr` 实时解密）
  - `Everless321/dYm` / `yanruying/douyin-downloader` / `9xz/reversetok`（抖音/TikTok 纯代码签名与 Protobuf 弹幕）
  - `xinyuzjj/junlive` / `xiaoyaocz/dart_simple_live`（虎牙/斗鱼/B 站/抖音四平台直播协议与弹幕）
  - `FongMi/TV` / `alist-tvbox`（TVBox 订阅、M3U 与 WebDAV/OpenList 影视源）

---

## 1. 目标与全量范围

### 1.1 总体策略
一次性将 `MyDouyin` 的 **全部 10 大内置平台 + 插件市场 + 五端原生抽象** 纳入同一套架构与实施规划，先全量打通所有平台的核心功能与可运行闭环，再统一进入性能与体验深度优化阶段。

### 1.2 六大分组 × 10 大内置平台 + 插件生态矩阵

| 分组快捷键 | 模式 ID | 平台名称 | 所属 Trait | 路由策略 | 核心功能范围 |
| --- | --- | --- | --- | --- | --- |
| `⌘1` / `Ctrl+1` | `douyin` | **抖音** | `MediaProvider` | 直连 | 引力场首页、沉浸刷屏、预取、搜索、作者页、评论/弹幕、无水印下载、纯 Rust 签名 + 按需 WebView 降级 |
| `⌘1` / `Ctrl+1` | `tiktok` | **TikTok** | `MediaProvider` | 海外代理 | For You / 关注 / 搜索、WebVTT 多语言字幕、海外代理独立隔离 |
| `⌘2` / `Ctrl+2` | `hongguo` | **红果短剧** | `MediaProvider` | 直连 | 免登录匿名设备档案、真人短剧/漫剧双流、榜单/分类/搜索、分集连播、弹幕、CENC 流式解密 |
| `⌘3` / `Ctrl+3` | `bilibili` | **哔哩哔哩** | `MediaProvider` | 直连 | 推荐流、搜索、多清晰度 MP4/DASH、多 CDN 加速、分段弹幕、收藏与扫码/Cookie 登录 |
| `⌘3` / `Ctrl+3` | `youtube` | **YouTube** | `MediaProvider` | 海外代理 | InnerTube 推荐/搜索/详情、多语言音轨、双语字幕、章节抽屉、按需 PoToken WebView 降级 |
| `⌘4` / `Ctrl+4` | `renren` | **人人视频** | `MediaProvider` | 直连 | 美剧/韩剧/日剧/电影/动漫直连、多 CDN 容灾、选集、弹幕 |
| `⌘4` / `Ctrl+4` | `mytv` | **影视 (TVBox)** | `MediaProvider` | 直连/自定义 | TVBox JSON 订阅解析、多线路源切换、OpenList/WebDAV 目录浏览、M3U 直播源解析 |
| `⌘5` / `Ctrl+5` | `mylive` | **聚合直播** | `LiveProvider` | 直连 | 虎牙 / 斗鱼 / B 站 / 抖音四平台直连、1x1 至 2x2 多宫格、主画面互换、实时弹幕 |
| `⌘6` / `Ctrl+6` | `fanqie` | **番茄小说** | `ReaderProvider` | 直连 | 免登录免费章节直读、书城/搜索/目录、段评/章评、自动阅读、书架进度、TTS 听书与自定义书源 |
| `⌘6` / `Ctrl+6` | `ximalaya` | **喜马拉雅** | `AudioProvider` | 直连 | 有声书与播客、搜索/专辑目录、文稿抽屉、跨模式后台常驻迷你播放条 |
| 按清单归组 | `plugins` | **插件市场** | `PluginHost` | 白名单受控 | `plugin.json` 清单校验、Host 白名单守卫、内置懂片帝 / 小红书 / 知乎插件适配模板 |

---

## 2. 总体架构与仓库布局

```text
fluxplay/
├── nsh.json                       # NSH v0.11.1 应用清单（dependencies -> ext/fluxplay-native）
├── tsconfig.json
├── Cargo.toml                     # Cargo Workspace 根配置
├── docs/superpowers/specs/        # 设计规格文档
├── src/                           # NSH TSX 原生界面层（热重载 + Tailwind + Solid 信号）
│   ├── App.tsx                    # 根壳：六大分组导航（桌面侧栏/移动底栏）、主题、全局快捷键、迷你音频条
│   ├── bridge/                    # 对 fluxplay-native 的强类型 TS 封装
│   ├── stores/                    # 全局响应式状态（当前模式、播放队列、历史、设置、代理配置）
│   ├── components/                # VideoStage、LiveGrid(1x1~2x2)、DanmakuOverlay、CommentDrawer、MiniAudioBar
│   └── modes/                     # 10 大模式 + 插件市场（严格按需懒加载，未进入零请求）
│       ├── douyin/                # 抖音
│       ├── tiktok/                # TikTok
│       ├── hongguo/               # 红果短剧
│       ├── bilibili/              # 哔哩哔哩
│       ├── youtube/               # YouTube
│       ├── renren/                # 人人视频
│       ├── mytv/                  # TVBox 影视 / WebDAV / M3U
│       ├── mylive/                # 四平台聚合直播（多宫格）
│       ├── fanqie/                # 番茄小说阅读器
│       ├── ximalaya/              # 喜马拉雅有声书
│       └── plugins/               # 插件市场（懂片帝 / 小红书 / 知乎）
├── crates/                        # 纯 Rust 跨五端共享核心内核（独立可测）
│   ├── flux-core/                 # 领域模型、错误码、Media/Live/Reader/Audio/Plugin 五大 Trait
│   ├── flux-net/                  # 域隔离 HTTP 代理路由池（国内直连 / 海外代理独立池）、重试、WebSocket
│   ├── flux-stream/               # 127.0.0.1 流式代理、256 KiB Range LRU 缓存、多 CDN 容灾、CENC 实时解密
│   ├── flux-auth/                 # 账号会话、设备档案、观看/阅读进度存储、跨平台 SecretStore Trait
│   ├── flux-providers/            # 全部 10 大内置平台适配器
│   │   └── src/
│   │       ├── douyin/            # 抖音（纯 Rust 签名 + WebView 降级契约）
│   │       ├── tiktok/            # TikTok（海外代理 + WebVTT 字幕）
│   │       ├── hongguo/           # 红果短剧（匿名设备 + CENC 密钥派生）
│   │       ├── bilibili/          # B 站（WBI 签名 + DASH/MP4 + 分段弹幕）
│   │       ├── youtube/           # YouTube（InnerTube + 字幕/章节）
│   │       ├── renren/            # 人人视频（剧集 + 弹幕）
│   │       ├── mytv/              # TVBox 订阅 / WebDAV / M3U 解析
│   │       ├── mylive/            # 虎牙 / 斗鱼 / B 站 / 抖音四平台直播与弹幕
│   │       ├── fanqie/            # 番茄小说 + 自定义书源
│   │       └── ximalaya/          # 喜马拉雅有声书与文稿
│   └── flux-plugin/               # 插件清单校验、HostGuard 白名单与生命周期宿主
└── ext/
    └── fluxplay-native/           # NSH nshm 原生扩展 crate
        ├── Cargo.toml
        └── src/
            ├── lib.rs             # 暴露给 TSX 的统一命令桥接与 <NativeVideoView> / <NativeAudioEngine>
            └── player/
                ├── mod.rs         # NativePlayerBackend Trait、多实例池（支持聚合直播 2x2 多画面）
                ├── apple.rs       # macOS / iOS: AVFoundation + AVPlayerLayer（零写盘硬解）
                ├── windows.rs     # Windows: Media Foundation + D3D11（条件编译骨架）
                ├── linux.rs       # Linux: GStreamer playbin3（条件编译骨架）
                └── android.rs     # Android: Media3 / ExoPlayer JNI（条件编译骨架）
```

---

## 3. 核心稳定性引擎设计

### 3.1 `flux-stream` 本地流式代理（全视频/直播/音频统一中枢）
所有视频流（普通 MP4、防盗链 FLV/HLS、B 站多 CDN、红果 CENC 加密流、直播流、音频流）统一注册到 `flux-stream` 本地 loopback 服务（`127.0.0.1:0` 动态端口 + 会话随机 Token）：
- **内存分片 LRU 缓存（256 KiB / 块，零落盘）**：支持任意 Range 瞬时 Seek 与前向预取，刷完自动回收。
- **多 CDN 容灾**：遇到 `403/410/5xx` 或首包超时（>2.5s）自动切换下一候选 URL 并无缝续传。
- **红果 CENC (`cenc-aes-ctr`) 流式实时解密**：首轮 512 KiB 探测解析 MP4 `moov`/`stbl`/`senc`/`sinf` 构建样本偏移索引表，透明改写 `encv`→`avc1`/`hvc1`、`enca`→`mp4a`，按 Range 请求实时 AES-128-CTR 解密，全程零落盘。
- **直播直通模式（Passthrough）**：对 FLV/HLS 实时直播流关闭分片缓存，直接以零缓冲流式透传并注入防盗链 Header。

### 3.2 `flux-net` 域隔离网络层
- 严格区分 `RoutePolicy::Direct`（国内 8 大平台强制直连，绕过系统全局代理）与 `RoutePolicy::Proxy(url)`（TikTok / YouTube 强制走独立海外代理池），并支持用户按平台微调。
- 统一连接复用、指数退避重试与 WebSocket 连接封装（供聚合直播四平台实时弹幕复用）。

### 3.3 `NativePlayerBackend` 多实例硬解播放器
- 支持**多播放器实例池**（`player_id` 管理），既满足单视频沉浸播放，也原生支持 `MyLive` 聚合直播的 `1x1` / `1x2` / `2x1` / `1+2` / `2x2` 多宫格同时硬解与主画面声音切换。
- **macOS / iOS (`apple.rs`)**：`objc2` + `AVFoundation`（`AVPlayer` + `AVPlayerLayer`），显式开启零持久缓存（`AVURLAssetUsesNoPersistentCacheKey`），支持 7 档画幅缩放、倍速与后台 2 秒暂停解码省电。
- **Windows / Linux / Android**：共享同一 `NativePlayerBackend` Trait，按 `#[cfg(target_os = ...)]` 条件编译隔离。
- **独立后台音频通道**：供喜马拉雅有声书与番茄小说 TTS 听书使用，切换至其他模式时底部迷你播放条常驻不断流。

---

## 4. 五大统一能力 Trait 与全平台协议设计

在 `flux-core` 中定义五组正交 Trait，避免把小说阅读器、多宫格直播和短视频硬塞进同一个臃肿接口：

1. **`MediaProvider`**（抖音、TikTok、红果短剧、B 站、YouTube、人人视频、TVBox）：
   - `capabilities()`, `fetch_feed()`, `search()`, `get_detail()`, `list_episodes()`, `resolve_playback()`, `fetch_comments()`, `fetch_danmaku()`。
2. **`LiveProvider`**（聚合直播：虎牙 / 斗鱼 / B 站 / 抖音四平台统一注册到 `LiveAggregator`）：
   - `list_categories()`, `fetch_rooms()`, `search_rooms()`, `get_room_detail()`, `resolve_live_stream()`, `connect_danmaku()`。
3. **`ReaderProvider`**（番茄小说 + 自定义书源）：
   - `fetch_discover()`, `search_books()`, `get_book_detail()`, `list_chapters()`, `fetch_chapter_content()`, `fetch_paragraph_comments()`。
4. **`AudioProvider`**（喜马拉雅）：
   - `fetch_discover()`, `search_albums()`, `get_album_detail()`, `list_tracks()`, `resolve_audio_stream()`, `fetch_transcript()`。
5. **`PluginHost`**（插件市场：懂片帝 / 小红书 / 知乎及第三方扩展）：
   - `plugin.json` 清单校验、`HostGuard` 域名白名单拦截、按需加载与启停隔离。

---

## 5. 全量实施分期（先全做完，再统一优化）

为确保全量 10 大平台都能扎实落地、每一步都可通过编译与测试验证，实施按 5 个连续里程碑推进，全部完成后再进入专项性能与体验优化：

- **M1：工具链升级与核心底座**：升级 `nsh` 至 `v0.11.1`，搭建混合模式脚手架 + Cargo Workspace，完成 `flux-core`、`flux-net`、`flux-stream`（含 Range 缓存、多 CDN 容灾、CENC 实时解密）、`flux-auth`、`flux-plugin` 与 `ext/fluxplay-native`（含 Apple AVFoundation 播放器与五端 Trait 骨架）。
- **M2：短视频 & 短剧组（`⌘1` 抖音 / TikTok、`⌘2` 红果短剧）**：完成 3 个平台适配器 + 对应 TSX 模式界面（引力场、沉浸刷屏、字幕、短剧选集与连播）。
- **M3：长视频 & 影视组（`⌘3` B 站 / YouTube、`⌘4` 人人视频 / TVBox）**：完成 4 个平台适配器（含 WBI 签名、InnerTube、TVBox JSON/WebDAV/M3U 解析）+ 对应 TSX 模式界面。
- **M4：聚合直播 & 阅读听书组（`⌘5` 聚合直播、`⌘6` 番茄小说 / 喜马拉雅）**：完成四平台直播聚合 + 多宫格布局、小说阅读器 + 自动阅读/TTS 接口、有声书 + 全局常驻迷你播放条。
- **M5：插件市场、全栈联调与整体验证**：落地懂片帝/小红书/知乎插件清单与适配示例，完成全工作区 `cargo test --workspace`、`nsh check`、`nsh test` 与 macOS 实机验证；随后进入统一优化阶段。

---

## 6. 错误处理与自动化测试策略

- **统一错误码（`FluxError`）**：覆盖 `NetworkTimeout`、`AntiBotChallenge`（触发按需 WebView 签名降级）、`CdnExpired`（自动重新解析播放源续播）、`DrmKeyError`、`ParseError`、`PluginPermissionDenied`。
- **全工作区自动化测试**：
  - `flux-stream`：mock HTTP Range 缓存命中测试、403 自动切 CDN 测试、合成加密 MP4 的 CENC `aes-128-ctr` 解密与随机 Seek 一致性测试。
  - `flux-net`：国内直连与海外代理隔离路由测试。
  - `flux-providers`：全部 10 个平台的签名/协议构造单元测试与响应解析 Fixture 测试。
  - `flux-plugin`：清单 Schema 与 `HostGuard` 越权拦截测试。
  - `nsh check`（TypeScript 7 + Cargo check）与 `nsh test`（无头 UI 交互测试）。
