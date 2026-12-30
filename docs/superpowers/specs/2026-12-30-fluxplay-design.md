# FluxPlay 设计规格说明书（Phase 1：底座 + 短视频核心）

- **日期**：2026-12-30
- **项目目录**：`/Users/lee/workspaces/DevWork/fluxplay`
- **核心技术栈**：NSH 最新稳定版（`v0.11.1`，`--template mixed`：TSX 原生 UI + Rust `nshm` 扩展）+ Rust Cargo Workspace
- **核心参考与稳定性来源**：`margbug01/MyDouyin`（十合一架构、零写盘硬解、本地流式代理、按需 WebView 签名器、代理隔离）、`beilunyang/openhongguo` & `zfdang/hongguo-open-player`（红果免登录设备档案与 CENC 流式解密）、`Everless321/dYm` & `yanruying/douyin-downloader`（抖音纯代码签名与风控应对）

---

## 1. 目标与阶段范围

### 1.1 长期愿景
构建一个轻量、原生硬解、跨五端（macOS / Windows / Linux / iOS / Android）的多平台视听与阅读客户端，核心体验对齐 `MyDouyin`，以 Rust 内核提供更高的内存安全、并发性能与跨端代码复用率。

### 1.2 第一阶段（Phase 1 / MVP）明确范围
聚焦打通完整底座与两大核心短视频/短剧平台，同时把后续扩展其他 8 大平台（B 站、YouTube、TikTok、人人视频、TVBox、聚合直播、番茄小说、喜马拉雅）与插件生态的接口契约一次定型：

1. **NSH Mixed 原生应用壳**：基于最新 `nsh v0.11.1`（执行 `nsh upgrade` 对齐），支持桌面侧栏/移动端底栏响应式布局、深浅双主题、模式懒加载（未进入零请求）与快捷键。
2. **Rust 分层核心 Workspace**：`flux-core`、`flux-net`、`flux-stream`、`flux-auth`、`flux-providers`、`flux-plugin`。
3. **跨端原生硬解播放器（`ext/fluxplay-native`）**：统一的 `<NativeVideoView>` 与 `NativePlayerBackend` Trait；macOS（及 iOS 共享）完整实现 `AVFoundation / AVPlayerLayer` 零写盘硬解，Windows（Media Foundation + D3D11）、Linux（GStreamer）、Android（Media3/ExoPlayer）同步建立完整 Trait 契约与条件编译模块骨架。
4. **首批平台适配器**：
   - **抖音（Douyin）**：免登录引力场推荐流、沉浸式刷屏、预取下一条、搜索、作者主页、评论/弹幕查看、无水印保存、7 档画面缩放与倍速；纯 Rust 签名 + 按需闲置自动销毁的隐藏 WebView 签名降级。
   - **红果短剧（Hongguo）**：免登录匿名设备注册、书城推荐/榜单/分类/搜索、短剧分集目录、弹幕、续播与自动连播下一集；CENC `aes-128-ctr` 实时流式解密（零写盘）。
5. **账号安全与插件宿主底座**：跨平台 `SecretStore` 抽象（零遥测、纯本地）与基于 `plugin.json` 清单的白名单沙箱插件管理。

### 1.3 明确不在第一阶段范围内
- B 站、YouTube、TikTok、人人视频、TVBox、四平台聚合直播、番茄小说、喜马拉雅的具体业务适配器（预留 `MediaProvider` 接口，Phase 2+ 按模块逐个接入）。
- 本地离线 AI 字幕（Whisper/Qwen）、Docker Web 客户端与无头伴侣服务端（Phase 2+ 复用 `crates/*` 内核扩展）。

---

## 2. 总体架构与仓库布局

```text
fluxplay/
├── nsh.json                       # NSH 应用清单（dependencies 指向 ext/fluxplay-native）
├── tsconfig.json
├── Cargo.toml                     # Cargo Workspace 根配置
├── docs/superpowers/specs/        # 设计规格文档
├── src/                           # NSH TSX 原生 UI 层（热重载 + Tailwind + Solid 信号）
│   ├── App.tsx                    # 根窗口：响应式导航、主题、全局快捷键、错误提示条
│   ├── bridge/                    # 对 fluxplay-native 的强类型 TS 封装
│   ├── stores/                    # 全局响应式状态（模式、播放队列、设置、历史）
│   ├── components/                # VideoStage、GravityGrid、DanmakuOverlay、CommentDrawer
│   └── modes/
│       ├── douyin/                # 抖音模式（引力场 / 沉浸刷屏 / 搜索 / 作者页）
│       └── hongguo/               # 红果短剧模式（推荐 / 榜单 / 选集 / 追剧）
├── crates/                        # 纯 Rust 平台无关核心内核
│   ├── flux-core/                 # 领域模型、错误码、MediaProvider / Plugin Trait
│   ├── flux-net/                  # 域隔离 HTTP 代理路由池、重试、多 CDN 调度
│   ├── flux-stream/               # 127.0.0.1 流式代理、内存 Range 缓存、CENC 流式解密
│   ├── flux-auth/                 # 会话/设备档案持久化、跨平台 SecretStore Trait
│   ├── flux-providers/            # 平台适配器（douyin、hongguo）
│   └── flux-plugin/               # 插件清单校验、Host 白名单守卫、生命周期管理
└── ext/
    └── fluxplay-native/           # NSH nshm 原生扩展 crate
        ├── Cargo.toml
        └── src/
            ├── lib.rs             # 暴露给 TSX 的异步服务接口与 <NativeVideoView> 组件
            └── player/
                ├── mod.rs         # NativePlayerBackend Trait、状态机与事件通道
                ├── apple.rs       # macOS / iOS: AVFoundation + AVPlayerLayer（零写盘）
                ├── windows.rs     # Windows: Media Foundation + D3D11（条件编译骨架）
                ├── linux.rs       # Linux: GStreamer playbin3（条件编译骨架）
                └── android.rs     # Android: Media3 / ExoPlayer JNI（条件编译骨架）
```

### 2.1 模块边界原则
- **TSX 层**：只负责原生视图布局、交互状态和事件响应；禁止直接访问第三方平台 API 或持有敏感 Cookie。
- **`ext/fluxplay-native`**：薄桥接层 + 五端原生播放器视图；不包含业务解析逻辑。
- **`crates/*`**：完全独立于 NSH 运行时，可在任意平台直接 `cargo test`；未来构建 CLI 控播或无头伴侣服务时直接复用。

---

## 3. 核心稳定性引擎设计

### 3.1 `flux-stream` 本地流式代理（核心稳定性中枢）
所有视频流（普通 MP4、防盗链流、红果 CENC 加密流）统一经过本地 loopback HTTP 代理（绑定 `127.0.0.1:0` 动态端口，仅本机可访问，URL 附带每次会话生成的随机 Token 防止本机其他进程误访问）：

```text
[Provider] --PlayableSource--> [flux-stream SessionRegistry]
                                      │ 返回 http://127.0.0.1:<port>/s/<id>?t=<tok>
                                      ▼
[NativeVideoView (AVPlayer / MF / GSt / Exo)]
        │ 标准 HTTP Range GET
        ▼
[flux-stream HTTP Server]
  ├── 1. Token 校验 & Session 查询
  ├── 2. 内存分片 LRU 缓存（256 KiB / 块，零磁盘写入）
  ├── 3. 多 CDN 容灾上游拉取（403/410/5xx 或首包 >2.5s 自动切下一条 URL）
  └── 4. 可选 CENC 解密管线（仅当 Session 携带 CencKey）
```

#### 红果 CENC (`cenc-aes-ctr`) 流式实时解密流程
1. **首轮探测**：收到播放器首个请求时，用一次 `Range: bytes=0-524287`（512 KiB）拉取 MP4 头部，解析 `moov` → `trak` → `mdia` → `minf` → `stbl`（`stco`/`co64`、`stsz`、`senc`/`saio`/`saiz`）与 `sinf/frma`，若 `moov` 位于文件尾部则追加一次尾部 Range 探测。
2. **索引构建**：在内存中构建样本偏移、长度、Subsample 与 IV 索引表，并将 `moov` 中的加密四字符码（`encv` → 原始 `frma` 如 `avc1`/`hvc1`，`enca` → `mp4a`）在响应缓冲中透明改写，使系统原生硬解器直接按明文 MP4 识别。
3. **按需 Range 解密**：对播放器发出的任意 `Range: bytes=start-end`，精确定位命中的 `mdat` 样本与块内偏移，使用 `aes` + `ctr` crate 按样本 IV 与 subsample 规则做 AES-128-CTR 流式解密返回。全程零临时文件、支持任意拖拽 Seek。

### 3.2 `flux-net` 域隔离网络层
- 维护两类隔离连接池：
  - `RoutePolicy::Direct`：国内平台（抖音、红果等）显式忽略系统代理直连，避免因海外代理导致视频卡顿或风控异地登录。
  - `RoutePolicy::Proxy(Option<ProxyConfig>)`：海外平台（后续 TikTok / YouTube）走独立配置代理，互不污染。
- 统一超时（连接 5s / 首包 8s / 流读取按块 10s）、退避重试（仅对幂等 GET 与网络抖动重试）与自定义请求头管理。

### 3.3 `NativePlayerBackend` 跨端硬解播放器
- **统一 Trait**：
  - 控制：`load(url)`, `play()`, `pause()`, `seek(position_ms)`, `set_rate(rate)`, `set_volume(vol)`, `set_scale_mode(ScaleMode)`（7 档缩放/裁切）, `set_background_suspended(bool)`。
  - 回调事件：`Ready { duration_ms, width, height }`, `Progress { position_ms, buffered_ms }`, `StateChanged(PlaybackState)`, `Ended`, `Error(FluxError)`。
- **macOS / iOS (`apple.rs`)**：
  - 使用 `objc2` / `objc2-av-foundation` 创建 `AVURLAsset`（显式关闭持久缓存：`AVURLAssetUsesNoPersistentCacheKey = true`）、`AVPlayerItem`、`AVPlayer` 与 `AVPlayerLayer`，挂载到 NSH 原生视图层。
  - 后台/最小化省电：收到窗口隐藏通知 2 秒后分离或暂停视频纹理渲染，恢复前台立即重挂。
- **Windows / Linux / Android 骨架**：
  - 保持完全一致的 Trait 实现签名与事件契约，非当前目标平台通过 `#[cfg(target_os = ...)]` 隔离，确保在任意目标构建时只编译对应原生依赖。

---

## 4. 业务模块、账号安全与插件宿主

### 4.1 统一 `MediaProvider` Trait（`flux-core`）
```rust
#[async_trait]
pub trait MediaProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn capabilities(&self) -> ProviderCapabilities;
    async fn fetch_feed(&self, req: FeedRequest) -> Result<FeedPage, FluxError>;
    async fn search(&self, req: SearchRequest) -> Result<FeedPage, FluxError>;
    async fn get_detail(&self, item_id: &str) -> Result<MediaDetail, FluxError>;
    async fn list_episodes(&self, series_id: &str) -> Result<Vec<EpisodeItem>, FluxError>;
    async fn resolve_playback(&self, req: PlaybackRequest) -> Result<PlayableSource, FluxError>;
    async fn fetch_comments(&self, item_id: &str, cursor: Option<String>) -> Result<CommentPage, FluxError>;
}
```
所有平台（含未来接入的 B 站、YouTube、TVBox、直播、小说）均映射到该契约的对应能力子集，UI 层按 `capabilities()` 自动渲染可用控件。

### 4.2 抖音适配器（`flux-providers/src/douyin/`）
- **匿名会话初始化**：自动请求 `ttwid` 注册接口并生成合法长度的 `msToken`，缓存在 `flux-auth` 内存/本地档案中。
- **双层签名引擎**：
  1. **主路径（纯 Rust）**：纯 Rust 实现 Query 规范化与 `a_bogus` / `X-Bogus` 签名，零外部进程开销。
  2. **降级路径（按需 WebView 签名器）**：当纯 Rust 签名触发风控空响应或执行写操作（点赞/评论）时，经由 NSH 隐藏 WebView 按需拉起签名环境，签完后若闲置 15 秒自动销毁释放内存。
- **首批功能**：引力场首页推荐流、沉浸式上下刷屏（自动向 `flux-stream` 预取下一条前 512 KiB）、关键词搜索、作者主页、评论/弹幕拉取、无水印直链下载保存。

### 4.3 红果短剧适配器（`flux-providers/src/hongguo/`）
- **免登录匿名设备档案**：首次启动自动生成并注册匿名设备信息（持久化至本地 `DeviceProfile`），无需扫码即可完整浏览与播放。
- **首批功能**：短剧/漫剧双频道推荐流、榜单、分类筛选、搜索、剧集选集目录、弹幕加载、播完自动连播下一集与本地观看进度续播。
- **加密流对接**：从播放接口提取视频流地址与 `spade_a` 包装密钥，派生 16 字节 AES-128 密钥后直接以 `PlayableSource { drm: Some(CencKey), .. }` 注册进 `flux-stream`。

### 4.4 账号安全（`flux-auth`）与插件宿主（`flux-plugin`）
- **零遥测本地存储**：
  - 敏感凭据（Cookie、RefreshToken、加密设备密钥）走 `SecretStore` Trait（macOS Keychain / Windows DPAPI / Linux SecretService，测试与降级环境支持本地加密文件）。
  - 观看历史、收藏、设置使用本地 SQLite / JSON 原子写入保存。
- **插件宿主（`flux-plugin`）**：
  - 插件目录结构：`plugins/<plugin-id>/plugin.json` + 入口脚本。
  - `plugin.json` 必须声明：`id`, `name`, `version`, `group`, `min_core_version`, `allowed_hosts: Vec<String>`, `entry`。
  - 未启用插件不加载、零后台流量；插件发起网络请求必须通过 `flux-net` 代理，并由 `HostGuard` 强制校验目标域名在 `allowed_hosts` 内。

---

## 5. 错误处理与自动化测试策略

### 5.1 统一错误分类（`FluxError`）
| 错误类型 | 典型场景 | 自动恢复 / UI 行为 |
| --- | --- | --- |
| `NetworkTimeout` | 上游连接或首包超时 | `flux-net` 退避重试；流代理自动切备用 CDN |
| `AntiBotChallenge` | 抖音接口风控空响应或验证码 | 切换按需 WebView 签名器重试一次；仍失败则提示用户刷新/登录 |
| `CdnExpired` | 播放中上游返回 403/410 | 自动重新调用 `resolve_playback` 刷新 Session URL 并续播当前时间点 |
| `DrmKeyError` | 红果 CENC 密钥派生或盒解析失败 | 上报诊断码，回退非加密清晰度（若可用）或提示重试 |
| `PluginPermissionDenied` | 插件越权访问未声明域名 | 直接拦截并记录审计日志 |

### 5.2 验证与测试矩阵
1. **Rust 单元测试与集成测试（`cargo test --workspace`）**：
   - `flux-stream`：本地 mock HTTP 上游测试 Range 分块缓存命中、403 自动切换备用 CDN、使用合成 CENC 加密 MP4 样本验证 `moov` 改写与 AES-128-CTR 解密字节级一致（含跨样本随机 Seek）。
   - `flux-net`：验证 `Direct` 与 `Proxy` 路由隔离互不串扰。
   - `flux-providers`：抖音签名函数确定性向量测试、红果/抖音 JSON 响应 Fixture 解析测试、匿名设备档案持久化测试。
   - `flux-plugin`：清单 Schema 校验测试与 `HostGuard` 越权拦截测试。
2. **NSH 全栈校验**：
   - `nsh check`（同时校验 TypeScript 7 类型与 Rust `cargo check`）。
   - `nsh test`（无头 UI 交互测试：模式切换、搜索输入、播放状态同步）。
   - macOS 本地 `nsh dev` 实机启动与播放链路验证。
