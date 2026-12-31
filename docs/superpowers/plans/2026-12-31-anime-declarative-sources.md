# 动漫第三方源扩展（子项目 A：苹果CMS JSON/XML + 通用轻量自定义规则）Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Extend FluxPlay's rule-based anime source engine (`crates/flux-providers/src/mytv/rules/`) to natively support MacCMS v10 (JSON & XML) and FluxPlay Custom Rules (JSON with CSS/XPath/JSONPath/Regex extractors), and surface them seamlessly in the existing `AnimeSources` UI.

**Architecture:** Add `MacCms` and `Custom` variants to `Format` in `crates/flux-providers/src/mytv/rules/mod.rs`, expose shared internal helpers (`Rule`, `Page`, `Line`, `request`, `page`, `answers`, etc.) as `pub(super)`, and implement two focused submodules: `maccms.rs` and `custom.rs`. Update TypeScript `SourceRule["format"]`, `FORMATS`, `looksLike()`, and `AnimeSources.tsx` helper copy.

**Tech Stack:** Rust (`flux-providers` with existing `quick-xml`, `scraper`, `fancy-regex`, `serde_json`, `url`, `tokio`), TypeScript (`src/bridge/engine.ts`, `src/stores/rules.ts`, `src/components/AnimeSources.tsx`).

## Global Constraints

- Zero new Cargo dependencies (reuse existing `quick-xml`, `scraper`, `fancy-regex`, `serde_json`, `url`, `xpath.rs`, `read.rs`).
- Preserve existing NAPI/FFI signatures (`RuleInfo` and `Preview` serialize `Format` directly as lowercase JSON strings `"maccms"` and `"custom"`).
- Do not disturb unrelated dirty files in the working tree; stage and commit only files touched by each task.
- All user-facing error messages and labels must be clear Chinese consistent with existing `rules/mod.rs` and `src/stores/rules.ts`.

---

### Task 1: MacCMS v10 (JSON & XML) Rule Support (`maccms.rs` + `mod.rs` wiring)

**Files:**
- Create: `crates/flux-providers/src/mytv/rules/maccms.rs`
- Modify: `crates/flux-providers/src/mytv/rules/mod.rs`
- Test: `crates/flux-providers/src/mytv/rules/tests.rs`

**Interfaces:**
- Consumes from `super`: `Format`, `Rule`, `Line`, `Rules::page`, `nothing`, `read::escape`, `read::is_video`, `crate::json::{list, text}`
- Produces in `maccms`:
  - `pub(super) fn from_value(v: &Value, from: &str) -> Option<(Vec<Rule>, usize)>`
  - `pub(super) async fn probe(rules: &Rules, address: &str) -> Option<Rule>`
  - `pub(super) async fn search(rules: &Rules, rule: &Rule, words: &str) -> FluxResult<Vec<(String, String, String)>>`
  - `pub(super) async fn episodes(rules: &Rules, rule: &Rule, vod_id: &str) -> FluxResult<Vec<Line>>`

- [ ] **Step 1: Add failing MacCMS tests to `crates/flux-providers/src/mytv/rules/tests.rs`**

Append tests covering:
1. Bare MacCMS JSON URL probe (`preview` → `add` → `search` → `episodes` verifying direct `.m3u8` line comes before web player line → `playback`).
2. Bare MacCMS XML URL probe (`preview` → `add` → `search` with CDATA → `episodes` from `<dl><dd>` → `playback`).
3. Bulk import of TVBox `{ "sites": [...] }` and LibreTV `{ "api_site": { ... } }` formats, counting skipped invalid entries.

- [ ] **Step 2: Run targeted tests to verify they fail**

Run: `cargo test -p flux-providers maccms`
Expected: FAIL (compile error / missing `maccms` module and `Format::MacCms`).

- [ ] **Step 3: Expose `pub(super)` helpers in `crates/flux-providers/src/mytv/rules/mod.rs` and create `crates/flux-providers/src/mytv/rules/maccms.rs`**

In `crates/flux-providers/src/mytv/rules/mod.rs`:
- Declare `mod maccms;`
- Add `MacCms` to `Format`
- Make `Rule` fields (`name`, `format`, `rule`, `from`, `off`), `Line`, `Page`, `nothing`, `stream`, `header_list`, `or`, `read_page`, `options`, `Rules::page`, `Rules::request`, `Rules::answers` `pub(super)`
- Wire `Format::MacCms` in `Rule::site`, `Rules::fetch` (fallback `maccms::probe`), `rules_in` (`maccms::from_value`), `Rules::search_in`, and `Rules::episodes`.

In `crates/flux-providers/src/mytv/rules/maccms.rs`:
- Implement `normalize_api(url: &str) -> Option<String>` stripping transient query params (`ac`, `pg`, `wd`, `ids`, `t`).
- Implement `join_query(api: &str, query: &str) -> String`.
- Implement `from_value(v: &Value, from: &str) -> Option<(Vec<Rule>, usize)>` supporting:
  - TVBox `{ "sites": [...] }` (`type` 0 = XML, 1 = JSON, HTTP(S) `api` only)
  - LibreTV/MoonTV `{ "api_site": { key: { name, api } } }`
  - Single MacCMS object `{ "api": "https://...", "name"?: "...", "mode"?: "json" | "xml" }` (only when no Kazumi/Animeko/Stremio/Custom marker keys are present)
- Implement `probe(rules: &Rules, address: &str) -> Option<Rule>` requesting `?ac=list`, detecting JSON (`list`/`class` array or `code`+`total`) or XML (`<rss>` with `<list>`/`<class>`/`<video>`).
- Implement `search` (`ac=detail&wd=...` with `ac=list&wd=...` fallback) and `episodes` (`ac=detail&ids=...`) for both JSON and XML (`quick-xml::Reader`), prioritizing lines whose URLs pass `read::is_video`.

- [ ] **Step 4: Run MacCMS and full rules tests to verify they pass**

Run: `cargo test -p flux-providers mytv::rules`
Expected: PASS (all existing and new MacCMS tests pass).

- [ ] **Step 5: Commit Task 1**

```bash
git add crates/flux-providers/src/mytv/rules/maccms.rs crates/flux-providers/src/mytv/rules/mod.rs crates/flux-providers/src/mytv/rules/tests.rs
git commit -m "feat(rules): add MacCMS v10 JSON/XML source support"
```

---

### Task 2: FluxPlay Universal Lightweight Custom Rules (`custom.rs` + `mod.rs` wiring)

**Files:**
- Create: `crates/flux-providers/src/mytv/rules/custom.rs`
- Modify: `crates/flux-providers/src/mytv/rules/mod.rs`
- Test: `crates/flux-providers/src/mytv/rules/tests.rs`

**Interfaces:**
- Consumes from `super`: `Format`, `Rule`, `Line`, `Page`, `Rules::page`, `Rules::request`, `Rules::answers`, `header_list`, `nothing`, `stream`, `read::{css, escape, fill, fill_json, follow, is_video, json_path, said, text_of}`, `xpath::XPath`
- Produces in `custom`:
  - `pub(super) const CUSTOM_PLAY: &str = "customplay:";`
  - `pub(super) fn from_value(v: &Value, from: &str) -> Option<(Vec<Rule>, usize)>`
  - `pub(super) async fn search(rules: &Rules, rule: &Rule, words: &str) -> FluxResult<Vec<(String, String, String)>>`
  - `pub(super) async fn episodes(rules: &Rules, rule: &Rule, at: &str) -> FluxResult<Vec<Line>>`
  - `pub(super) async fn play_stream(rules: &Rules, rule: &Rule, told: &str) -> FluxResult<(String, HashMap<String, String>)>`

- [ ] **Step 1: Add failing Custom Rule tests to `crates/flux-providers/src/mytv/rules/tests.rs`**

Append tests covering:
1. HTML Custom Rule using CSS selectors for search/episodes and `regex:` extractor in `play` to extract an embedded `.m3u8` URL with custom `Referer` header.
2. HTML Custom Rule using XPath selectors (`xpath:`) for search and multi-line episodes.
3. JSON API Custom Rule using `json:` extractors for search/episodes and a secondary `play.request` API call returning the final video URL with custom headers.
4. Invalid Custom Rule (missing required `search.list` or `name`) properly counted as `skipped`.

- [ ] **Step 2: Run targeted tests to verify they fail**

Run: `cargo test -p flux-providers custom_rule`
Expected: FAIL (compile error / missing `custom` module and `Format::Custom`).

- [ ] **Step 3: Implement `crates/flux-providers/src/mytv/rules/custom.rs` and wire into `mod.rs`**

In `crates/flux-providers/src/mytv/rules/mod.rs`:
- Declare `mod custom;`
- Add `Custom` to `Format`
- Wire `Format::Custom` in `Rule::site`, `rules_in` (`custom::from_value`), `Rules::search_in`, `Rules::episodes`, and `Rules::playback` (handle `line.strip_prefix(custom::CUSTOM_PLAY)` with fallback to `videos_of` if extraction fails).

In `crates/flux-providers/src/mytv/rules/custom.rs`:
- Implement `from_value(v: &Value, from: &str)` validating `v["fluxplay"] == "rule"`, non-empty `name`, valid `search.request` (object with `url` or shorthand string), and non-empty `search.list`, `search.title`, `search.url`.
- Implement unified extractor supporting `css:`, `xpath:`, `json:`, `regex:` prefixes (plus smart prefix inference: `$` → `json:`, `/` or `(` → `xpath:`, `@` → current-element CSS attr/text, otherwise `css:`).
- Implement `fetch_stage` helper executing a request object or URL string with variable substitution (`{keyword}`, `{page}`, `{url}`, `{id}`, `{title}`) and returning raw `Page` (supports both HTML/text and JSON responses, GET & POST form/JSON).
- Implement `search`, `episodes`, and `play_stream`.

- [ ] **Step 4: Run Custom Rule and full `flux-providers` tests**

Run: `cargo test -p flux-providers mytv::rules`
Expected: PASS (all tests green).

- [ ] **Step 5: Commit Task 2**

```bash
git add crates/flux-providers/src/mytv/rules/custom.rs crates/flux-providers/src/mytv/rules/mod.rs crates/flux-providers/src/mytv/rules/tests.rs
git commit -m "feat(rules): add FluxPlay universal lightweight custom rule engine"
```

---

### Task 3: Frontend Types, Labels, Auto-Detection Hints & Verification

**Files:**
- Modify: `src/bridge/engine.ts:189-195`
- Modify: `src/stores/rules.ts:95-115`
- Modify: `src/components/AnimeSources.tsx:78-86`

**Interfaces:**
- Consumes: Rust `Format::MacCms` (`"maccms"`) and `Format::Custom` (`"custom"`) serialized in `SourceRule.format` and `RulesFound.entries[].format`.
- Produces: Updated `SourceRule["format"]`, `FORMATS`, `looksLike()`, and `RuleAdder` description text.

- [ ] **Step 1: Update TypeScript types, format labels, `looksLike`, and UI copy**

- `src/bridge/engine.ts`:
  ```ts
  format: "kazumi" | "animeko" | "animekojson" | "stremio" | "maccms" | "custom";
  ```
- `src/stores/rules.ts`:
  ```ts
  export const FORMATS: Record<SourceRule["format"], string> = {
    kazumi: "Kazumi 规则",
    animeko: "Animeko 订阅",
    animekojson: "Animeko 订阅",
    stremio: "Stremio 插件",
    maccms: "苹果CMS",
    custom: "自定义规则",
  };
  ```
  In `looksLike(text)`:
  - Match `/\/api\.php\/provide\/vod/i` or `"api_site"` → `FORMATS.maccms`
  - Match `/"fluxplay"\s*:\s*"rule"/` → `FORMATS.custom`
- `src/components/AnimeSources.tsx`:
  - Update description text to mention 苹果CMS 接口和自定义规则.

- [ ] **Step 2: Run TypeScript typecheck / tests and Rust tests**

Run: `cargo test -p flux-providers mytv::rules` and check TypeScript compilation (`npx tsc --noEmit` or project test command).
Expected: All Rust tests PASS and TypeScript checks have no new errors.

- [ ] **Step 3: Commit Task 3**

```bash
git add src/bridge/engine.ts src/stores/rules.ts src/components/AnimeSources.tsx
git commit -m "feat(ui): surface MacCMS and custom rule formats in AnimeSources"
```
