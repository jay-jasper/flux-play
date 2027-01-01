# FluxPlay

一款基于 `nsh`（TSX）+ Rust（`ext/fluxplay-native` + `crates/*`）构建的跨平台原生桌面 **全媒介娱乐、追番观影与 AI 外语学习中心**（支持 macOS / Windows / Linux 及局域网/公网随身影院 PWA、Capacitor iOS/Android 移动壳）。

> 📖 **新手零基础必看**：[FluxPlay 完整中文使用说明书（docs/USER_GUIDE.md）](./docs/USER_GUIDE.md) — 3 分钟快速上手、片源配置、手机随身影院、AI 外语学习、办公隐身、4K 壁纸工坊、全球电台/跑团/小游戏与常见报错排查。应用内也可随时按 **`Cmd+K` / `Ctrl+K`** 或进入「设置 → 使用说明」直接查看。

---

## ✨ 核心功能一览

### 1. 多协议追番、聚合视频与第三方片源引擎
- **聚合平台**：Bangumi 每日新番表、哔哩哔哩、YouTube、人人视频、红果短剧、抖音、TikTok、直播（支持 **2×2 四宫格同屏**、换清晰度）、番茄小说（可用系统语音朗读）、喜马拉雅、播客、本地视频（支持 **海报墙智能刮削** 与 **本地漫画/图集阅读器**）。
- **第三方片源扩展**：统一支持 **Kazumi**、**Animeko（HTML/JSON）**、**Stremio（HTTP + BT）**、**MacCMS v10（JSON/XML）**、**RSS / Torznab 磁力**、**Miru / Sora JS 扩展（内置 QuickJS 沙箱）**、**FluxPlay 自定义规则（CSS/XPath/JSONPath/Regex）**、**Alist / WebDAV 网盘**、**Jellyfin / Emby**、**M3U**、**TVBox 订阅**、**Real-Debrid / TorBox 秒播加速** 及 **隐藏 WebView 流嗅探兜底**。
- **规则工具**：内置 **规则调试器** 与 **死源巡检**。

### 2. 硬核播放体验与流媒体引擎
- **纯 Rust BT 边下边播**：内置 `librqbit` 顺序下载流媒体引擎 + FFmpeg 实时 MKV 转 HLS 无损封装。
- **观影效率增强**：**AniSkip** 跳过番剧片头/片尾、**在线搜挂外挂字幕**与实时时间轴微调（`Shift+[` / `Shift+]`）、**弹幕高能波形进度条**、**按关键词屏蔽剧透弹幕**、**AI 陪看搭子（4 种吐槽人设）**、**个人二刷时间轴弹幕笔记**。
- **剪辑**：**FFmpeg 导出 GIF / MP4**、**多个画面拼成长图**（外挂字幕不在画面里，图上不会有）、**反复看一段** 与 **逐帧查看**。
- **下载**：可暂停、继续和重试，番剧可 **缓存整季**。
- **沉浸交互**：播放视频时侧边栏与红绿灯自动隐藏、Hover 平滑浮现；支持 **`Cmd+K` 全局 Spotlight 命令面板**、**片单**（在「收藏」里管理）、首页 **随便看一个**、**在手机上接着看**、**投屏到电视** 与 **侧栏按需精简**。

### 3. 局域网随身影院、公网穿透、一起看与移动端
- **Liquid Glass 液态玻璃 Web 端（PWA）**：与桌面端同款浅色/深色极光毛玻璃界面，支持手机/平板/电视浏览器免安装直连，共享收藏、历史、下载与生词本。
- **公网访问**：一键启动 **Cloudflare HTTPS 隧道** 或 **Tailscale** 组网，出门用 5G 也能连家里电脑的片库与学习卡片（必须先设 6 位或更长的 PIN 码）。
- **多端协同**：**Watch Party 异地一起看**（在浏览器里打开的几台设备之间同步进度、弹幕和表情，桌面播放器不参与）、**手机无线遥控器 + 同步台词/AI 查词副屏**、**DLNA SSDP 一键投电视**、**治愈白噪音混音台**、**锐化、人声增强、跳静音、KTV 消人声 & 黑胶模式**（这一行的混音和画面效果只在网页端有）。
- **原生移动壳**：`mobile/` 目录提供基于 **Capacitor 7** 的 iOS / Android 独立客户端工程，见 [mobile/README.md](./mobile/README.md)。

### 4. AI 外语学习完整闭环与知识库沉淀
- **看片即学习**：支持 DeepSeek / Gemini / OpenAI 及免费本地 Ollama；逐句语境精讲、假名/音标拆解、**一键截画面+裁原声制作多媒体闪卡**、**Whisper 听写字幕**（把声音发给你选的 Groq、OpenAI 或本机 whisper.cpp 服务）、**系统语音离线朗读**。
- **听读写说全闭环**：内置 SM-2 间隔复习、盲听听写、影子跟读（录音对比目前只支持 macOS）、**AI 情景对话**（可打字，macOS 上也可以用嘴说，回答会读出来）、**选词义小游戏**、**AI 视频总结 & 可点击空降章节**。
- **数据同步与资产化**：近 28 天成长热力图 & **12 枚成就徽章墙**、一键写入 **Obsidian** 笔记库、**AnkiConnect** 同步、**AniList / Simkl** 追番进度同步、**WebDAV / GitHub Gist** 云同步（片源、生词、打卡和追番进度；明文保存，不含任何密钥和密码）、**备份导出与导入**。

### 5. 跨平台办公隐身与离线摄像头手势
- **按系统提供**：macOS（共享屏幕里隐藏、Dock 与调度中心隐藏、鼠标穿透、声音改从扬声器放出时暂停）、Windows（共享屏幕里隐藏、任务栏隐藏、鼠标穿透）、Linux X11（装有 wmctrl 和 xprop 时可从任务栏隐藏、调透明度；不能在共享屏幕里隐藏）。应用里只显示当前系统能用的开关。
- **一键伪装**：`Ctrl+Alt+W`（macOS 是 `⌃⌥W`）换成笔记/终端/报表/JSON 界面并停止所有声音，再按一次回来；`Ctrl+Alt+O` 办公模式；`Ctrl+Alt+P` 鼠标穿透；`Ctrl+Shift+H`（macOS 是 `⌘⇧H`）静音并收起窗口；另有窗口失焦自动伪装、无痕办公和纯听剧字幕条。默认只在应用内有效，可在设置里打开全局快捷键；手机端也能触发。
- **摄像头手势和多人脸防偷窥（仅 macOS）**：用系统自带的 Apple Vision 在本机识别，不联网。

### 6. 非视频全媒介娱乐中心
- **壁纸工坊（参考 WaifuX）**：聚合 **Wallhaven 4K/8K**、**Bing 每日 4K（直连）**、**Konachan 二次元**，支持分辨率/比例/主色调筛选、**分别给每个显示器设壁纸**（仅 macOS）、**定时轮换**（应用开着时）、本地壁纸导入，以及应用内的 **时钟页**（可用图片或视频作背景）。
- **娱乐广场**：**全球 30,000+ 免费网络电台**（Radio Browser）、**Navidrome / Subsonic 私人无损音乐服直连**、**全网无广告热榜 & 自定义 RSS 订阅**、**AI 互动跑团剧场（D20 骰子 + 4 大剧本）**、**离线摸鱼小游戏（2048 / 扫雷）**、**本地 EPUB / TXT / MD 电子书**。

---

## 🛠️ 项目结构与本地开发

```text
App.tsx                   桌面端主入口
src/                      TSX 界面、页面（screens/）、组件（components/）与状态（stores/）
crates/                   纯 Rust 核心引擎（flux-core / flux-net / flux-auth / flux-stream / flux-providers）
ext/fluxplay-native/      nsh 原生扩展（媒体工具、局域网 Web、公网隧道、跨平台隐私、壁纸/电台）
mobile/                   Capacitor 7 iOS / Android 原生移动壳
docs/                     使用指南与设计文档
```

### 常用开发命令

```sh
nsh run                      # 启动本机开发调试窗口（热更新 TSX，自动编译 Rust）
nsh check                    # 构建原生扩展并全量检查 TypeScript 类型
cargo test --manifest-path ext/fluxplay-native/Cargo.toml   # 运行 Rust 单元测试
nsh package --target macos   # 打包独立安装包（支持 macos / windows / linux）
```

> 建议安装 `ffmpeg`（macOS：`brew install ffmpeg`，Windows：`winget install Gyan.FFmpeg`）以启用 MKV 实时转封装、截图、GIF/MP4 剪辑与学习音频切片功能。

---

## 🔒 安全声明、免责声明与开源协议

### 安全与隐私声明（Security & Privacy）
- **本地优先、零遥测**：FluxPlay 不包含任何第三方统计 SDK、广告追踪或后台行为上报。您的平台 Cookie、AI API Key、同步 Token、观看历史与生词卡片**仅保存在本地设备**，绝不上传至任何开发者服务器。
- **摄像头只在本机识别（仅 macOS）**：手势控制与多人防偷窥用系统自带的 Apple Vision 在内存里识别，**绝不录制、不截图、不缓存、不上传任何视频帧或人脸数据**；关闭开关后立即释放硬件占用。
- **局域网与公网访问**：局域网访问不设 PIN 码时，同一网络里的人都能打开，**建议设置**；公网访问必须有 6 位或更长的 PIN 码才能开启，拿到链接的人只被它挡着，用完请及时关闭。
- **第三方脚本沙箱隔离**：Miru / Sora 等第三方 JS 扩展运行在受限 QuickJS 沙箱中，无法直接读写文件系统或执行系统命令。完整政策与漏洞私密上报方式见 [SECURITY.md](./SECURITY.md)。

### 法律与内容免责声明（Disclaimer）
- **纯技术工具定位**：FluxPlay 是一款开源、中立的跨平台本地媒体播放、娱乐与 AI 外语学习工具，**本身不托管、不存储、不提供、亦不分发任何受版权保护的影视、动漫、字幕或磁力种子内容**。
- **用户合规责任**：软件内支持的第三方片源规则、RSS、BT、WebDAV / Alist 网盘及自定义脚本均由用户自行配置与导入，请严格遵守所在国家与地区的著作权法并支持正版平台。
- **AI 内容提示**：AI 台词精讲、翻译、视频总结、跑团与口语陪练均由用户自行配置的第三方或本地模型生成，仅供学习娱乐参考。完整声明见 [DISCLAIMER.md](./DISCLAIMER.md)。

### 开源协议与第三方致谢（License & Third-Party Notices）
- **本项目许可证**：基于 **[MIT License](./LICENSE)** 开源，按“现状（AS-IS）”提供。
- **主要开源依赖与数据协议**：`nsh` / `Tokio` / `Axum` / `Serde` / `rquickjs (QuickJS)` / `Capacitor` (MIT / Apache-2.0)、`librqbit` / `hls.js` (Apache-2.0)、`bangumi-data` (CC BY 4.0)；外部可选调用 `FFmpeg` (LGPL/GPL)、`cloudflared` (Apache-2.0)、`Tailscale` (BSD-3-Clause)。完整清单见 [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md)。
