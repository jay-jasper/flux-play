# 动漫第三方源扩展设计（子项目 C：内置 QuickJS 沙箱 + Miru / Sora JS 脚本扩展源）

- **日期**：2026-12-31
- **范围**：子项目 C（三阶段整体路线的收官阶段；承接子项目 A 声明式规则与子项目 B 内置 BT/RSS 源）
- **目标**：在 `flux-providers` 内置 QuickJS 沙箱运行时（`rquickjs`），原生执行 **Miru 扩展**与 **Sora 模块**两类主流第三方动漫 JS 脚本源，零外部依赖、受控沙箱隔离、统一融入「我的片源」导入/管理/播放换源体系。

---

## 1. 整体架构

- **枚举扩展**：`Format::Js`（序列化为 `"js"`），前端 `SourceRule["format"]` 增加 `"js"`，显示标签 `"JS 扩展"`。
- **独立模块**：`crates/flux-providers/src/mytv/rules/js.rs`。
- **存储结构（`Rule.rule`）**：
  ```json
  {
    "kind": "miru",
    "website": "https://example.com",
    "script": "// ==MiruExtension==\n...",
    "scriptUrl": "https://raw.githubusercontent.com/.../ext.js"
  }
  ```
  - `kind`：`"miru"` 或 `"sora"`。
  - `website`：目标站点 origin（用于 UI 展示与相对 URL 拼接）。
  - `script`：脚本源码（持久化保存，离线/重启无需重新下载；点击「更新规则」时自动从 `from`/`scriptUrl` 拉取新版）。

---

## 2. 内置 QuickJS 沙箱与宿主桥接

1. **隔离与资源限制**：
   - 每次执行使用独立 `rquickjs::Runtime` + `Context`（通过 `tokio::task::spawn_blocking` 运行，避免阻塞 Tokio worker 线程）。
   - 设置内存上限 `32 MiB`、最大栈深度 `1 MiB`，外层套 `tokio::time::timeout(Duration::from_secs(16), ...)` 超时保护。
   - **零危险权限**：不暴露 `fs`、`process`、`child_process`、环境变量或原生系统调用，仅暴露受控网络/DOM/编码桥接函数。
2. **宿主桥接 API**：
   - `__flux_http(url, method, headers_json, body)`：同步桥接到 `Handle::current().block_on(router.get_response / post_...)`，返回 `{ status, url, body }` JSON 字符串。
   - `__flux_select(html, selector, all)`：使用 `scraper` 返回匹配元素的 `{ text, html, attrs }` JSON。
   - `__flux_b64_encode(s)` / `__flux_b64_decode(s)`：基于 `base64` 实现 `btoa` / `atob`。
3. **JS Prelude（注入到沙箱顶层）**：
   - `fetchv2(url, headers, method, body)`（Sora 标准）：返回 Promise，resolve `{ status, url, text: async () => body, json: async () => JSON.parse(body), _data: body }`。
   - `fetch(url, opts)`：标准轻量 `fetch` polyfill，基于 `__flux_http`。
   - `class Extension`（Miru 标准基类）：提供 `async request(pathOrUrl, options)`（自动基于 `@webSite` 拼相对路径与 JSON/文本解析）、`querySelector(html, sel)`、`querySelectorAll(html, sel)`（返回带 `.text`、`.content`、`.getAttribute(name)` 的轻量节点对象）。
   - `atob` / `btoa` / `console.log`（静默忽略）。

---

## 3. 双协议兼容（Miru & Sora）

### 3.1 导入与自动识别
1. **Sora 模块清单 JSON**：
   - 在 `Rules::fetch` / `rules_in` 识别含 `"scriptUrl"`（且为 HTTP(S) URL）的对象（如 Sora 模块 JSON：`{ "sourceName": "...", "baseUrl": "...", "scriptUrl": "https://.../module.js" }`），自动下载 `scriptUrl` 内容并构建 `Format::Js`（`kind: "sora"`）。
   - 若直接提供含 `script` 字段的 JSON `{ "format": "js", "name": "...", "kind": "miru"|"sora", "script": "..." }`，直接构造 `Format::Js`。
2. **Miru 扩展脚本（`.js` 链接或直接粘贴脚本文本）**：
   - 解析 `// ==MiruExtension== ... // ==/MiruExtension==` 头部的 `@name`、`@webSite`、`@type`（跳过非视频类如 `fikushon`/`manga`）。
   - 兼容 `export default class extends Extension { ... }`（在注入前把 `export default class` 改写为 `const __MiruExt = class` 并实例化 `globalThis.__miru = new __MiruExt()`）。
3. **裸 Sora 脚本（直接粘贴或 `.js` URL）**：
   - 检测到 `function searchResults` / `async function searchResults`（且不含 `==MiruExtension==`）时，识别为 `kind: "sora"`。

### 3.2 三段式执行（Search → Episodes → Playback）
- **Search**：
  - Miru：调用 `__miru.search(keyword, 1)` → 解析 `[{ title, url, cover }]`。
  - Sora：调用 `searchResults(keyword)` → 兼容返回 JSON 字符串或数组 `[{ title, href, image }]`。
- **Episodes**：
  - Miru：调用 `__miru.detail(url)` → 解析 `episodes: [{ title, urls: [{ name, url }] }]` 为多线路 `Vec<Line>`，每条剧集地址加前缀 `jsplay:`。
  - Sora：调用 `extractEpisodes(url)` → 兼容 JSON 字符串或数组 `[{ number, href, title }]`，转为 `Vec<Line>` 并加前缀 `jsplay:`。
- **Playback (`jsplay:`)**：
  - Miru：调用 `__miru.watch(epUrl)` → 支持返回 `{ url, headers, type, subtitles }` 或纯字符串 URL。
  - Sora：调用 `extractStreamUrl(epUrl)` → 支持返回纯字符串 URL 或 JSON 对象 `{ stream / streams / url, headers, subtitles }`。
  - 若返回 `magnet:` / `.torrent`，自动走 `torrent_source()` 交给内置 BT 引擎；若返回 HTTP(S) 视频直链，经 `answers()` 验证后直出；若为网页地址则回退 `videos_of()` 嗅探或网页播放。

---

## 4. 前端对接与测试策略

- `src/bridge/engine.ts`：`SourceRule["format"]` 增加 `"js"`。
- `src/stores/rules.ts`：`FORMATS` 增加 `js: "JS 扩展"`；`looksLike()` 识别 `==MiruExtension==`、`"scriptUrl"`、`searchResults` 及 `.js` 链接。
- `src/components/AnimeSources.tsx`：更新文案，体现支持 Miru / Sora JS 扩展。
- 单元测试（`crates/flux-providers/src/mytv/rules/tests.rs`）：
  1. **Miru 扩展端到端测试**：带 `==MiruExtension==`、`export default class extends Extension`、`this.request`、`this.querySelectorAll`、`watch()` 返回带自定义 `Referer` 的 `.m3u8`。
  2. **Sora 模块端到端测试**：远程 JSON 清单（含 `scriptUrl`）自动拉取 `.js` 脚本，调用 `fetchv2` 完成 `searchResults` → `extractEpisodes` → `extractStreamUrl`。
  3. **沙箱安全验证**：验证 `fetch` / `atob` / `btoa` 可用，且不存在 Node/系统危险全局对象。
