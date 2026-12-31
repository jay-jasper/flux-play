# 动漫第三方源扩展设计（子项目 B：内置 BT 边下边播引擎 + RSS 磁力源 + 一键公开源）

- **日期**：2026-12-31
- **范围**：子项目 B（三阶段整体路线中的第 2 阶段；承接子项目 A，后续推进子项目 C：内置 QuickJS 沙箱 + Miru/Sora JS 扩展）
- **目标**：在 `flux-stream` 内置纯 Rust BitTorrent 边下边播引擎（`librqbit`），在 `flux-providers/mytv/rules` 增加 RSS / Torznab 番剧磁力源解析（`rss.rs`）并打通 Stremio `infoHash` BT 源，同时在「我的片源」提供 Mikan 蜜柑计划、动漫花园（DMHY）、Nyaa Anime 一键添加入口。

---

## 1. 整体架构

```
RSS / Torznab / Stremio infoHash
        │  PlayableSource { mime_type: "application/x-bittorrent", urls: ["magnet:..."] }
        ▼
ext/fluxplay-native Core::play()
        │  检测到 application/x-bittorrent 或 magnet: / .torrent
        ▼
flux-stream::StreamProxy::register_torrent()
        │  调用内置 TorrentEngine (librqbit Session, 懒初始化)
        │  解析元数据 → 选择最佳视频文件 → 打开顺序 FileStream
        ▼
StreamProxy 本地 HTTP Range 服务 (/t/<session_id>?t=<token>)
        │  支持 GET/HEAD + Range 请求，Seek 即时按需拉取对应分片
        ▼
FluxPlay 播放器（关闭播放时 unregister 自动停止并释放流句柄）
```

---

## 2. 内置 BT 边下边播引擎（`crates/flux-stream/src/torrent.rs`）

1. **依赖选择**：
   - 在 `crates/flux-stream/Cargo.toml` 引入 `librqbit = { version = "9", default-features = false, features = ["rust-tls", "tokio-console-disabled"] }`（按实际 feature 精简，禁用不需要的 HTTP UI / Prometheus，只保留 DHT + Tracker + TCP/uTP + 顺序流）。
2. **懒初始化 `TorrentEngine`**：
   - 只有真正播放 BT/磁力源时才在后台初始化 `librqbit::Session`（避免普通 HTTP 播放产生任何 DHT 端口监听或磁盘开销）。
   - 临时缓存目录位于 `std::env::temp_dir().join("fluxplay-bt")`，启动时清理残留旧会话目录。
3. **文件选择与流式传输**：
   - 支持 `magnet:?xt=urn:btih:...` 与 `.torrent` HTTP URL。
   - 获取元数据后，在种子文件列表中筛选视频文件（`.mp4`, `.mkv`, `.webm`, `.m4v`, `.mov`, `.avi`, `.flv`），若携带目标集数提示则优先匹配对应集数，否则选择体积最大的视频文件。
   - 使用 `handle.stream(file_idx)` 创建支持 `AsyncRead + AsyncSeek` 的 `FileStream`，配合 `StreamProxy` 新增的 `/t/<session_id>?t=<token>` 路由处理 `GET`/`HEAD` 与 `Range: bytes=start-end`（返回 `206 Partial Content`、`Accept-Ranges: bytes`、`Content-Type`）。
4. **生命周期管理**：
   - `StreamProxy::unregister(session_id)` 移除对应 torrent 会话并释放 `FileStream` 与种子任务（`session.delete(id, true)` 删除临时缓存文件）。

---

## 3. RSS / Torznab 番剧磁力规则（`crates/flux-providers/src/mytv/rules/rss.rs`）

1. **格式扩展**：
   - `Format::Rss`（序列化为 `"rss"`），前端 `SourceRule["format"]` 增加 `"rss"`，标签 `"RSS / 磁力"`。
2. **存储与识别**：
   - 持久化 JSON 结构：`{ "url": "https://mikanani.me/RSS/Search?searchstr={keyword}", "name": "Mikan 蜜柑计划" }`。
   - **结构化 JSON 导入**：识别含 `"format": "rss"` 或 `"rssUrl"` 的对象。
   - **裸 RSS URL 自动探测**：用户输入含 `{keyword}` 或 RSS 路径（如 `rss`、`feed`、`nyaa`、`mikan`、`dmhy`）的 URL，在 `Rules::fetch` 常规 JSON 失败时，用 `"海贼王"`（或示例词）替换 `{keyword}` 请求一次，若返回体为有效 RSS 2.0 (`<rss>` + `<channel>`) 或 Atom (`<feed>`) XML，自动识别为 `Format::Rss`。
3. **搜索与剧集归并**：
   - `search(words)`：拉取填充 `{keyword}` 后的 RSS XML，使用 `quick-xml` 解析所有 `<item>`，提取：
     - 标题 `<title>`
     - 磁力/种子链接（优先级：`magnet:` in `<enclosure>` / `<torznab:attr name="magneturl">` / `<link>` → `<nyaa:infoHash>` 拼 `magnet:?xt=urn:btih:...` → `.torrent` enclosure URL）。
   - 若搜索有匹配条目，返回一个汇总条目（`title = words`，`id = words`，确保能与 Bangumi 番剧名精准匹配）。
   - `episodes(words)`：解析每条 RSS item 的集数（支持 `[01]`、`【01】`、`第01话`、`第01集`、`EP01`、`S01E01`、` - 01 ` 等字幕组常见命名）与清晰度/字幕偏好打分（1080P > 720P，简繁/CHS/CHT > 其他，MP4/MKV 均支持），按集数归并多条磁力线路，高分线路排前面，返回 `Vec<Line>` 交由 `merged()` 合并。
4. **播放 (`playback`)**：
   - 在 `Rules::playback` 中识别 `magnet:` 或 `.torrent` 结尾的线路地址，直接返回 `PlayableSource { mime_type: "application/x-bittorrent", urls: vec![line], .. }`，无需走 HTTP `answers()` 或网页嗅探。
   - **同步升级 Stremio BT 源**：在 `stremio_stream` 中遇到含 `infoHash` 的流时，拼接 `magnet:?xt=urn:btih:{infoHash}`（附带 `sources` 中的 tracker）作为 `application/x-bittorrent` 候选源返回（HTTP 直链仍优先于 BT）。

---

## 4. 内置一键公开番剧源（前端 UI）

- `src/bridge/engine.ts`：`SourceRule["format"]` 增加 `"rss"`。
- `src/stores/rules.ts`：
  - `FORMATS` 增加 `rss: "RSS / 磁力"`。
  - 新增 `BUILTIN_SOURCES` 常量，预置 3 个公开番剧 RSS 模板：
    1. **Mikan 蜜柑计划**：`https://mikanani.me/RSS/Search?searchstr={keyword}`
    2. **动漫花园（DMHY）**：`https://share.dmhy.org/topics/rss/rss.xml?keyword={keyword}`
    3. **Nyaa Anime**：`https://nyaa.si/?page=rss&c=1_0&q={keyword}`
  - 提供 `addBuiltinSource(preset)` 方法：通过现有 `rulesFind` + `rulesAdd` 一键添加（若已添加则显示「已添加」）。
- `src/components/AnimeSources.tsx`：
  - 新增 `BuiltinSources` 组件展示常用公开番剧源一键添加列表，并更新 `RuleAdder` 提示文案加入 RSS / 磁力。

---

## 5. 测试策略

1. **Rust 单元测试（`crates/flux-providers/src/mytv/rules/tests.rs`）**：
   - Mikan / DMHY / Nyaa 风格 RSS XML 解析（含 `<enclosure>`、`<nyaa:infoHash>`、`<torznab:attr>`、字幕组集数提取与 1080P 优先排序）。
   - 裸 RSS URL 自动探测与 `preview → add → search → episodes → playback` 返回 `application/x-bittorrent`。
   - Stremio `infoHash` 流现在返回 `magnet:?xt=urn:btih:...`（且 HTTP 直链仍优先）。
2. **Rust 流引擎测试（`crates/flux-stream/src/torrent.rs`）**：
   - 视频文件筛选与集数匹配单测、磁力链接解析/校验单测、Range 响应头解析单测。
3. **编译验证**：
   - `cargo test -p flux-stream`
   - `cargo test -p flux-providers mytv::rules`
   - `cargo check --manifest-path ext/fluxplay-native/Cargo.toml`
