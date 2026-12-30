# FluxPlay 全面功能完善与丰富详细规划（v0.2 → v1.0 演进路线）

- **日期**：2026-12-30
- **基于现状**：FluxPlay v0.1.0 已完成 NSH `0.11.1` + Rust 6-Crate Workspace、全 10 大平台底座、本地流式代理 + CENC 解密、插件白名单宿主、双主题 + 快捷键 + 引力场/沉浸双视图 UI（`cargo test` 22/22 + `nsh test` 2/2 全绿）。
- **本规划目标**：将 FluxPlay 从「全量可运行框架」打磨为**日常主力级十合一全功能原生客户端**，补齐真实持久存储、真音频/视频硬解联动、二维码登录、弹幕/字幕时间轴同步、WebSocket 直播弹幕、下载管理、双屏独立副窗口、命令面板与 AI 字幕。

---

## 一、五波次实施总览（Wave 1 → Wave 5）

| 波次 | 主题 | 核心交付物 | 预计模块 |
| --- | --- | --- | --- |
| **Wave 1** | **持久化底座、真实媒体回放与历史收藏** | 磁盘持久化 `LocalAuthStore`、NSH 原生 `AudioPlayer` + `MediaSession` 系统媒体键、历史记录与续播、书架/追剧/直播收藏夹、全局 `⌘K` 命令面板 | `flux-auth`, `ext/fluxplay-native`, `src/stores`, `src/components` |
| **Wave 2** | **短视频 & 短剧深度闭环（抖音 / TikTok / 红果）** | 评论拉取与分页展示、作者主页、无水印视频下载器（含下载管理页）、红果分集连播与进度续播、按需 `<WebView>` 签名降级器、TikTok WebVTT 实时字幕渲染 | `flux-providers`, `flux-stream`, `src/modes/VideoFeedMode.tsx` |
| **Wave 3** | **长视频 & 影视深度闭环（B 站 / YouTube / 人人 / TVBox）** | B 站动态 WBI 密钥 + 扫码登录 + 清晰度切换 + XML 弹幕按时间轴同步；YouTube 章节点击 Seek + 双语字幕；TVBox 多站点/分类/选集 + OpenList/WebDAV 目录浏览 + M3U 分组 | `flux-providers`, `ext/fluxplay-native`, `src/modes` |
| **Wave 4** | **实时直播弹幕、完整小说阅读器与有声书** | 聚合直播 `tokio-tungstenite` 真实 WebSocket 实时弹幕（B 站/虎牙/斗鱼/抖音）+ 主画面互换 + 300% 音量增益；番茄小说目录→正文→翻页→段评→TTS 听书；喜马拉雅专辑→曲目→文稿跳转→后台真出声 | `flux-net`, `flux-providers`, `src/modes/{LiveGrid,Reader,Audio}Mode.tsx` |
| **Wave 5** | **高阶桌面增强与插件生态闭环** | 同进程双屏独立副窗口（NSH 多 `<Window>` 弹出/收回）、本地/OpenAI 兼容 AI 实时字幕转写、社区插件安装/卸载与懂片帝/小红书/知乎真实数据桥接、性能压测与多端打包 | `flux-plugin`, `ext/fluxplay-native`, `App.tsx` |

---

## 二、各波次详细功能与技术设计

### Wave 1：持久化底座、真实媒体回放与全局效率工具
1. **跨平台真实数据目录持久化（`flux-auth` + `ext/fluxplay-native`）**
   - `FluxEngine::new()` 自动解析系统标准应用数据目录（macOS: `~/Library/Application Support/FluxPlay`、Windows: `%APPDATA%\FluxPlay`、Linux: `~/.local/share/fluxplay`），将凭据、匿名设备档案、代理配置、插件启停状态、观看/阅读历史、收藏夹全部原子持久化到本机（零遥测）。
2. **统一收藏与历史中心（`flux-auth` + `src/modes/LibraryMode.tsx`）**
   - 观看历史按时间倒序记录 `platform`、`item_id`、`episode_id`、`position_ms`、`duration_ms`，点击直接续播。
   - 统一收藏夹分四大标签：**视频收藏 / 追剧书架 / 直播关注 / 书架与专辑**。
3. **真实音频引擎与系统媒体控制（NSH `AudioPlayer` + `MediaSession`）**
   - `MiniAudioBar` 接入 NSH 原生 `AudioPlayer`，播放 `flux-stream` 托管的喜马拉雅音频流与番茄 TTS 音频流；同步写入 `MediaSession` 元数据，支持 macOS 媒体键 / 锁屏控制播放与切曲。
4. **全局命令面板（`⌘K` / `CommandPalette.tsx`）**
   - 任意页面按 `⌘K` 唤起全局速搜浮层：支持快速跳转任意 10 个平台、切换主题/影院/隐身模式、输入关键词一键发往当前平台搜索。

---

### Wave 2：短视频 & 短剧深度闭环（抖音 / TikTok / 红果）
1. **评论抽屉与作者主页联动**
   - 在 `FluxEngine` 暴露 `fetch_comments(platform, item_id, cursor)` 与 `get_detail(platform, item_id)`，沉浸模式右侧「评论」Tab 真实拉取并展示评论列表、点赞数、回复数与「加载更多」。
   - 点击视频作者名弹出作者作品列表视图。
2. **按需 `<WebView>` 签名降级器（低内存高稳定）**
   - 当抖音纯 Rust 签名返回 `AntiBotChallenge`（空响应/风控）或执行写操作时，TSX 层按需挂载隐藏 `<WebView>` 执行签名并回传结果，闲置 15 秒自动卸载释放内存。
3. **并发下载引擎与下载管理页（`flux-stream` + `src/modes/DownloadsMode.tsx`）**
   - 支持抖音无水印视频（`playwm` → `play`）、TikTok、B 站单集/分 P 异步下载至用户 `~/Downloads/FluxPlay`，实时展示下载进度、速度、取消/重试与打开目录。
4. **红果短剧完整追剧体验**
   - 补齐短剧/漫剧双 Tab、排行榜/分类筛选、分集网格选中高亮、播完自动无缝切换下一集（并自动记录续播集数与进度）。
5. **实时字幕叠层（`SubtitleOverlay.tsx`）**
   - 将 TikTok / YouTube 解析出的 WebVTT cues 与 `<Video onProgress>` 的 `currentTime` 做毫秒级二分查找同步，在视频底部渲染高对比度字幕条（支持字号与位置开关）。

---

### Wave 3：长视频 & 影视深度闭环（B 站 / YouTube / 人人 / TVBox）
1. **哔哩哔哩深度增强**
   - 自动请求并缓存 `x/web-interface/nav` 的实时 `wbi_img` 密钥（每日刷新），大幅提升 B 站接口成功率。
   - 新增 **B 站扫码登录**（生成二维码登录链接 + 轮询扫码状态 + 自动保存 `SESSDATA` 到 `flux-auth`）。
   - 清晰度选择器（1080P / 720P / 480P）+ 真实 XML 弹幕按 `onProgress` 时间轴实时飘过 `<VideoStage>`。
2. **YouTube 深度增强**
   - 详情页自动展示从简介解析的 **章节抽屉**，点击任意章节直接 `seek` 跳转播放时间点；支持切换多语言字幕轨。
3. **TVBox 影视 & OpenList / WebDAV 完整浏览**
   - 支持管理多条 TVBox 订阅源与 M3U 直播源（持久化保存）；
   - 实现 WebDAV `PROPFIND` 目录浏览界面（点击文件夹逐级展开、点击视频文件直接经 `flux-stream` 代理硬解播放）；
   - M3U 频道按 `group-title` 分组展示，一键换台。

---

### Wave 4：实时直播弹幕、完整小说阅读器与有声书
1. **聚合直播实时 WebSocket 弹幕（`flux-net` + `flux-providers/mylive`）**
   - 引入 `tokio-tungstenite` 实现四平台直播弹幕连接器（优先打通 B 站直播官方 WebSocket 协议与心跳/zlib 解压，统一抽象 `LiveDanmakuStream` 供虎牙/斗鱼/抖音复用）。
   - `LiveGridMode` 右侧新增可折叠实时弹幕流，并支持**主画面互换**（双击或点击按钮把任意副槽位与 #1 主画面互换位置与声道）。
2. **番茄小说完整阅读闭环（`ReaderMode.tsx`）**
   - 补齐 `list_chapters` 桥接：点击书城任意书籍 → 展开可搜索的章节目录 → 点击章节进入全屏正文阅读视图（支持上一章/下一章、键盘 `←`/`→` 翻页、自动滚动计时器、书架收藏、段评抽屉与 TTS 听书入口）。
3. **喜马拉雅完整有声书闭环（`AudioMode.tsx`）**
   - 补齐 `list_tracks` 桥接：点击专辑 → 展开曲目列表 → 点击曲目经 `flux-stream` 送入 NSH 原生 `AudioPlayer` 播放，同步底部 `MiniAudioBar` 进度、文稿抽屉与自动连播下一集。

---

### Wave 5：高阶桌面增强与插件生态闭环
1. **同进程双屏独立副窗口（NSH 多 `<Window>`）**
   - 在沉浸播放与聚合直播页增加「弹出独立副窗口」按钮，通过 NSH `<Window id="pip-stage">` 在同进程内打开独立副屏窗口（可拖至第二显示器独立全屏），点击「收回主窗口」无损迁回、不踢登录态。
2. **全局 AI 字幕转写接口（`flux-stream` / `flux-net`）**
   - 在设置页支持配置本机 `whisper-server` 地址或 OpenAI 兼容 `/v1/audio/transcriptions` 接口与 API Key，对无字幕视频一键转写生成 WebVTT 并接入 `SubtitleOverlay`。
3. **社区插件真实运行闭环（`flux-plugin`）**
   - 支持扫描本地 `plugins/` 目录热加载自定义 `plugin.json`，并在插件市场内直接打开已启用的 **懂片帝 / 小红书 / 知乎** 专属视图，所有请求受 `HostGuard` 白名单与 `flux-net` 路由保护。

---

## 三、每波次的验收标准
- 每个 Wave 完成后均必须通过：`cargo test --workspace` + `cargo test --manifest-path ext/fluxplay-native/Cargo.toml` + `nsh check` + `nsh test` + `nsh build`。
- 每新增一项核心交互（如 `⌘K` 命令面板、历史收藏、小说目录→正文、B 站扫码、双屏副窗口），同步补充对应的 Rust 单元测试与 `App.test.tsx` 无头 UI 测试。
