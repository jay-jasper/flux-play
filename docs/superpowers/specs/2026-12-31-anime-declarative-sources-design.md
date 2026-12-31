# 动漫第三方源扩展设计（子项目 A：苹果CMS JSON/XML + 通用轻量自定义规则）

- **日期**：2026-12-31
- **范围**：子项目 A（三阶段整体路线中的第 1 阶段；后续依次推进子项目 B：内置 BT 流式引擎 + RSS 磁力源，子项目 C：内置 QuickJS 沙箱 + Miru/Sora JS 扩展）
- **目标**：在不引入任何新增 Cargo 依赖的前提下，扩展 FluxPlay 现有 `crates/flux-providers/src/mytv/rules/` 规则引擎，原生支持 **苹果CMS（MacCMS v10 JSON/XML）** 与 **FluxPlay 通用轻量自定义规则（JSON）**，并无缝融入「我的片源」导入、自动识别、可用性检查、并发搜索与播放换源链路。

---

## 1. 架构与模块边界

现有 `crates/flux-providers/src/mytv/rules/mod.rs` 已达 1225 行，为保持清晰的模块边界与可测试性，采用模块化拆分方案：

1. **枚举扩展**：
   - Rust (`crates/flux-providers/src/mytv/rules/mod.rs`)：`Format` 新增 `MacCms`（`#[serde(rename_all = "lowercase")]` → `"maccms"`）与 `Custom`（→ `"custom"`）。
   - TypeScript (`src/bridge/engine.ts`)：`SourceRule["format"]` 扩展为 `"kazumi" | "animeko" | "animekojson" | "stremio" | "maccms" | "custom"`。
   - NAPI / FFI 层无需修改签名，`RuleInfo` 与 `Preview` 自动透传新格式。
2. **新增子模块**：
   - `crates/flux-providers/src/mytv/rules/maccms.rs`：苹果CMS v10 JSON/XML 探测、站点列表识别、搜索、剧集线路解析。
   - `crates/flux-providers/src/mytv/rules/custom.rs`：FluxPlay 通用轻量自定义规则（`fluxplay: "rule"`）校验、统一提取器（CSS / XPath / JSONPath / Regex）、三段式流水线（搜索 → 剧集 → 播放）。
3. **胶水层改造 (`crates/flux-providers/src/mytv/rules/mod.rs`)**：
   - 将 `Page`、`Rule`、`Line`、`options`、`read_page`、`header_list`、`or`、`nothing`、`stream` 以及 `Rules::page` / `Rules::request` / `Rules::answers` 放宽为 `pub(super)`，供 `maccms` 和 `custom` 复用。
   - 在 `Rules::fetch`、`rules_in`、`Rule::site`、`Rules::search_in`、`Rules::episodes`、`Rules::playback` 增加对 `Format::MacCms` 和 `Format::Custom` 的分派。

---

## 2. 苹果CMS 模块（`maccms.rs`）

### 2.1 存储格式
持久化到 `Rule.rule` 的标准 JSON 结构：
```json
{
  "api": "https://example.com/api.php/provide/vod/",
  "mode": "json"
}
```
- `api`：规范化后的采集接口基地址（移除临时查询参数 `ac`、`pg`、`wd`、`ids`、`t`，保留鉴权或固定路径参数）。
- `mode`：`"json"` 或 `"xml"`（省略时默认 `"json"`）。

### 2.2 自动识别与导入入口
1. **结构化 JSON 导入（`rules_in`）**：
   - **单条 / 数组 MacCMS 对象**：包含 `api`（以 `http://` 或 `https://` 开头）且不含 Kazumi/Animeko/Stremio 字段；若缺 `name` 则回退为 URL 主机名；`mode` 若未指定且 URL 路径含 `/xml` 则为 `"xml"`，否则为 `"json"`。
   - **TVBox 站点列表**：`{ "sites": [ { "name": "...", "api": "https://...", "type": 0 | 1 } ] }`，提取 `api` 为 HTTP(S) 且 `type` 为 `0`（XML）或 `1`（JSON）的站点。
   - **LibreTV / MoonTV 站点表**：`{ "api_site": { "<key>": { "name": "...", "api": "https://..." } } }`，遍历每个有效 HTTP(S) 站点转为 `Format::MacCms`。
2. **裸采集接口 URL 自动探测（`Rules::fetch` 回退路径）**：
   - 当常规规则解析与 GitHub 仓库枚举均未命中，且输入地址为 HTTP(S) URL 时，调用 `maccms::probe(&self, address)`：
     - 构造规范化基地址并请求 `?ac=list`（保留原 URL 已有查询参数）。
     - 若响应体解析为 JSON 且包含 `list` 数组或 `class` 数组（或 `code` + `total` 字段）→ 识别为 `MacCms` (`mode: "json"`)。
     - 若响应体为 XML（以 `<` 开头）且 `quick-xml` 检测到 `<rss>` 下的 `<list>` / `<class>` / `<video>` → 识别为 `MacCms` (`mode: "xml"`)。
     - 站点名称优先取响应中的站点/分类元信息，否则取 URL 主机名。

### 2.3 搜索与剧集解析
- **搜索 (`search`)**：
  - 拼接 `{api}?ac=detail&wd={keyword}`（兼容已有 `?` 用 `&` 连接）。
  - JSON 模式：读取 `/list` 数组，提取 `vod_id`、`vod_name`、`vod_pic`；若 `ac=detail` 返回空列表或无 `vod_name`，回退尝试 `ac=list&wd={keyword}`。
  - XML 模式：使用 `quick-xml` 遍历 `<video>` 节点，提取 `<id>`、`<name>`、`<pic>`（自动处理 CDATA 与首尾空白）。
  - 返回 `(title, vod_id, cover_url)`，交由 `Rules::search_in` 统一封装为 `rule:<escaped_name>:<vod_id>`。
- **剧集 (`episodes`)**：
  - 拼接 `{api}?ac=detail&ids={vod_id}`。
  - JSON 模式：从 `/list/0` 提取 `vod_play_from`（`$$$` 分隔）和 `vod_play_url`（`$$$` 分隔线路、`#` 分隔剧集、`$` 分隔 `剧集名$播放地址`）。
  - XML 模式：从首个 `<video>` 的 `<dl><dd flag="...">...</dd></dl>` 提取各线路名称与 `#`/`$` 剧集串。
  - **线路排序优化**：优先将包含直接视频流扩展名（`.m3u8` / `.mp4` / `.mkv` / `.flv` / `.webm`）的线路排在前面，再将所有非空线路交给现有 `merged(lines)` 合并为 `Vec<EpisodeItem>`。
- **播放 (`playback`)**：
  - 直接复用现有 `Rules::playback`：若剧集地址是直链（`read::is_video`），直接 `answers()` 验证并返回 `PlayableSource`；若是网页播放页地址，走现有 `videos_of()` 嗅探或回退 `PlayableSource::page`。

---

## 3. 通用轻量自定义规则（`custom.rs`）

### 3.1 规则识别与 Schema（v1）
在 `rules_in` 中识别含 `"fluxplay": "rule"` 的 JSON 对象（支持单条、数组、以及嵌套在 `fluxplay: "sources"` 导出包内）。

```json
{
  "fluxplay": "rule",
  "name": "示例站点",
  "baseUrl": "https://example.com",
  "headers": {
    "User-Agent": "Mozilla/5.0 ...",
    "Referer": "https://example.com/"
  },
  "search": {
    "request": {
      "url": "/search?wd={keyword}",
      "method": "GET",
      "headers": {},
      "query": {},
      "body": null,
      "bodyType": "json"
    },
    "list": "css:.search-item",
    "title": "css:.title@text",
    "url": "css:a@href",
    "cover": "css:img@data-src"
  },
  "episodes": {
    "request": { "url": "{url}" },
    "lines": "css:.playlist",
    "items": "css:a",
    "title": "@text",
    "url": "@href"
  },
  "play": {
    "request": { "url": "{url}" },
    "url": "regex:url\\s*=\\s*\"(https?://[^\"]+\\.m3u8[^\"]*)\"",
    "headers": { "Referer": "https://example.com/" }
  }
}
```

字段约束与默认值：
- 必填：`fluxplay == "rule"`、`name`（非空）、`search.request`（对象 `{ url, ... }` 或 URL 字符串简写）、`search.list`、`search.title`、`search.url`（提取器）。
- `baseUrl` 可省略，默认从 `search.request.url` 提取 origin。
- `episodes.request` 可省略，默认对搜索结果提取的 `{url}` 发 `GET` 请求；`episodes.lines` 可省略，默认整个响应体作为单条线路。
- `play` 整个对象可省略；省略时直接复用现有 `Rules::playback`（直链验证 → `videos_of()` 嗅探 → 网页回退）。当 `play` 存在且配置了 `play.url` 提取器时，在剧集地址前加内部前缀 `customplay:`，在 `playback()` 中发起 `play.request`（默认 GET `{url}`）并用提取器取出最终视频地址，附加 `play.headers` 后经 `answers()` 验证；若提取失败则回退 `videos_of()` 嗅探。

### 3.2 统一提取器（Extractor）
每个提取表达式支持 4 种前缀（省略前缀时，若以 `$` 开头按 `json:` 处理，以 `/` 或 `(` 开头按 `xpath:` 处理，以 `@` 开头表示当前元素自身的属性/文本，否则按 `css:` 处理）：

| 前缀 | 底层实现 | 用法示例 | 说明 |
| --- | --- | --- | --- |
| `css:` | `scraper::Selector` | `css:a.link@href`、`css:.title@text`、`@href` | `@text` 取合并文本（默认），`@<attr>` 取属性；空选择器表示当前节点 |
| `xpath:` | `xpath::XPath` | `xpath:.//a/@href`、`xpath:.//h3` | 支持路径末尾 `/@<attr>` 或 `@<attr>` 取属性，否则取元素文本 |
| `json:` | `read::json_path` | `json:$.data.list[*]`、`json:$.title` | 用于 JSON 响应的列表与字段提取 |
| `regex:` | `fancy_regex::Regex` | `regex:play_url="(?<v>[^"]+)"` | 优先取命名捕获组 `v`，其次取第 1 捕获组，否则取整个匹配 |

变量模板复用 `read::fill` / `read::fill_json`（`{var}` 语法）：
- 搜索阶段：`{keyword}`、`{page}`（默认 `"1"`）。
- 剧集阶段：`{url}`、`{id}`、`{title}`。
- 播放阶段：`{url}`、`{id}`、`{title}`。

---

## 4. 前端对接与错误处理

1. `src/bridge/engine.ts`：
   - `SourceRule["format"]` 增加 `"maccms" | "custom"`。
2. `src/stores/rules.ts`：
   - `FORMATS` 增加 `maccms: "苹果CMS"`、`custom: "自定义规则"`。
   - `looksLike(text)` 增加识别提示：
     - 含 `/api.php/provide/vod` 或 `"api_site"` → `"苹果CMS"`。
     - 含 `"fluxplay"\s*:\s*"rule"` → `"自定义规则"`。
3. `src/components/AnimeSources.tsx`：
   - 提示文案更新为：「支持 Kazumi 规则、Animeko 订阅、Stremio 插件、苹果CMS 接口和自定义规则，格式会自动识别。地址由你提供，里面的网站不归 FluxPlay 管。」
4. **错误处理**：
   - 网络错误、404、超时、人机验证沿用现有中文提示；
   - 单个源搜索失败或超时（`PATIENCE = 16s`）由 `Rules::search` 吞掉错误，不影响其余源并发返回；
   - 导入时无效/格式错误条目计入 `skipped` 并在预览栏明确提示。

---

## 5. 测试策略

在 `crates/flux-providers/src/mytv/rules/tests.rs` 扩展单元测试与本地 `tokio::net::TcpListener` 端到端 mock 测试：
1. **MacCMS JSON**：裸 URL 自动探测 → 预览 → 添加 → 搜索 → 多线路 `vod_play_url` 拆解（验证直链线路优先）→ 播放。
2. **MacCMS XML**：XML 裸 URL 探测 → 搜索（含 CDATA）→ `<dl><dd>` 剧集解析 → 播放。
3. **MacCMS 批量导入**：TVBox `sites` 格式与 LibreTV `api_site` 格式解析及无效条目跳过计数。
4. **Custom Rule（HTML）**：CSS / XPath 提取搜索列表与剧集，Regex 提取播放页内嵌 `.m3u8`。
5. **Custom Rule（JSON API）**：JSONPath 搜索 + 二次 `play.request` 请求提取直链 + 自定义视频请求头透传。
6. **前端单测**：校验 `looksLike()` 与 `FORMATS` 覆盖 `"maccms"` 和 `"custom"`。
