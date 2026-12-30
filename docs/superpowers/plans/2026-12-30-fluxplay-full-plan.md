# FluxPlay Full 10-in-1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build FluxPlay — a cross-platform native 10-in-1 media, live, novel, and audiobook client with plugin host using NSH `v0.11.1` (`--template mixed`) and a modular Rust Cargo Workspace.

**Architecture:** NSH TSX (`App.tsx` + `src/`) renders native UI across desktop and mobile with fine-grained signals and lazy-loaded mode screens. A thin `nshm` crate (`ext/fluxplay-native`) bridges TSX to a pure-Rust Cargo Workspace (`crates/*`) containing domain traits (`flux-core`), domain-isolated HTTP/proxy pools (`flux-net`), a loopback Range-cached + CENC-decrypting streaming proxy (`flux-stream`), local credential/history storage (`flux-auth`), sandboxed plugin hosting (`flux-plugin`), and all 10 platform adapters (`flux-providers`).

**Tech Stack:** NSH `v0.11.1` (AppKit/UIKit/Win32/GTK4/Android/Web via QuickJS + Rust `nshm`), Rust 2024 edition (`tokio`, `reqwest`, `axum`/`hyper`, `aes`, `ctr`, `serde`, `thiserror`, `async-trait`, `objc2` on Apple), TypeScript 7 (`nsh check`).

## Global Constraints

- NSH CLI and crates (`nsh-core`, `nsh-base`) MUST target latest stable `v0.11.1`.
- Project root is `/Users/lee/workspaces/DevWork/fluxplay`.
- Zero telemetry: all credentials, profiles, and history remain strictly local.
- `flux-stream` MUST NOT write media segments to disk (memory LRU ring buffer only; Apple `AVURLAsset` uses `AVURLAssetUsesNoPersistentCacheKey`).
- Domestic platforms (`douyin`, `hongguo`, `bilibili`, `renren`, `mylive`, `fanqie`, `ximalaya`) default to `RoutePolicy::Direct`; overseas platforms (`tiktok`, `youtube`) default to `RoutePolicy::Proxy`.
- All 10 built-in modes + plugin market are built completely and verified with automated tests before the optimization pass.

---

### Task 1: Scaffold NSH Mixed Project, Root Workspace, and `flux-core`

**Files:**
- Create: `nsh.json`, `tsconfig.json`, `App.tsx`, `App.test.tsx`, `ext/fluxplay-native/Cargo.toml`, `ext/fluxplay-native/src/lib.rs` (via `nsh init --template mixed --name fluxplay .`)
- Create: `Cargo.toml`
- Create: `crates/flux-core/Cargo.toml`
- Create: `crates/flux-core/src/lib.rs`
- Create: `crates/flux-core/src/error.rs`
- Create: `crates/flux-core/src/models.rs`
- Create: `crates/flux-core/src/traits.rs`

**Interfaces:**
- Produces:
  - `flux_core::error::{FluxError, FluxResult}`
  - `flux_core::models::{PlatformId, RoutePolicy, ModeGroup, MediaItem, MediaDetail, EpisodeItem, FeedRequest, FeedPage, SearchRequest, PlaybackRequest, PlayableSource, CencKey, SubtitleTrack, CommentItem, CommentPage, DanmakuItem, LiveRoom, LiveCategory, LiveStreamSource, BookItem, ChapterItem, ChapterContent, AudioAlbum, AudioTrack, AudioStreamSource, ProviderCapabilities}`
  - `flux_core::traits::{MediaProvider, LiveProvider, ReaderProvider, AudioProvider, PluginHost}`

- [ ] **Step 1: Initialize NSH mixed template in `/Users/lee/workspaces/DevWork/fluxplay`**

Run:
```bash
cd /Users/lee/workspaces/DevWork/fluxplay && nsh init --template mixed --name fluxplay .
```
Expected: Creates `nsh.json`, `App.tsx`, `App.test.tsx`, `tsconfig.json`, `ext/fluxplay-native/` aligned with `nsh 0.11.1`.

- [ ] **Step 2: Create root `Cargo.toml` workspace for `crates/*`**

```toml
[workspace]
resolver = "2"
members = [
    "crates/flux-core",
    "crates/flux-net",
    "crates/flux-stream",
    "crates/flux-auth",
    "crates/flux-plugin",
    "crates/flux-providers",
]

[workspace.package]
version = "0.1.0"
edition = "2024"
license = "Apache-2.0"

[workspace.dependencies]
async-trait = "0.1"
bytes = "1"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
thiserror = "2"
tokio = { version = "1", features = ["full"] }
tracing = "0.1"
url = "2"
```

- [ ] **Step 3: Write `flux-core` crate with all 5 orthogonal traits, domain models, error types, and unit tests**

Create `crates/flux-core/Cargo.toml` and `crates/flux-core/src/{lib.rs,error.rs,models.rs,traits.rs}` implementing:
- `PlatformId` enum covering all 10 platforms (`Douyin`, `TikTok`, `Hongguo`, `Bilibili`, `YouTube`, `Renren`, `MyTv`, `MyLive`, `Fanqie`, `Ximalaya`) with `.as_str()`, `.group()` (`ModeGroup::ShortVideo`..`ModeGroup::ReadAudio`), and `.default_route_policy()` (`Direct` vs `Proxy`).
- `FluxError` covering `NetworkTimeout`, `AntiBotChallenge`, `CdnExpired`, `DrmKeyError`, `ParseError`, `NotFound`, `AuthRequired`, `PluginPermissionDenied`, `Internal`.
- All 5 async traits: `MediaProvider`, `LiveProvider`, `ReaderProvider`, `AudioProvider`, `PluginHost`.
- Unit tests verifying `PlatformId::default_route_policy()`, `ModeGroup` mapping, and `PlayableSource` serde roundtrip.

- [ ] **Step 4: Run `cargo test -p flux-core`**

Run: `cargo test -p flux-core`
Expected: PASS (all unit tests green).

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: scaffold nsh 0.11.1 mixed app and flux-core domain traits"
```

---

### Task 2: Implement `flux-net` Domain-Isolated HTTP & Proxy Pool

**Files:**
- Create: `crates/flux-net/Cargo.toml`
- Create: `crates/flux-net/src/lib.rs`

**Interfaces:**
- Consumes: `flux_core::{FluxError, FluxResult, RoutePolicy}`
- Produces:
  - `flux_net::{ProxyConfig, NetworkRouter, RequestOptions, HttpResponse}`
  - `NetworkRouter::new(proxy: Option<ProxyConfig>) -> FluxResult<Self>`
  - `NetworkRouter::client_for(&self, policy: RoutePolicy) -> &reqwest::Client`
  - `NetworkRouter::get_text(&self, policy: RoutePolicy, url: &str, opts: &RequestOptions) -> FluxResult<String>`
  - `NetworkRouter::get_bytes_range(&self, policy: RoutePolicy, url: &str, start: u64, end: Option<u64>, headers: &HashMap<String, String>) -> FluxResult<HttpResponse>`
  - `NetworkRouter::post_json(&self, policy: RoutePolicy, url: &str, body: &serde_json::Value, opts: &RequestOptions) -> FluxResult<HttpResponse>`

- [ ] **Step 1: Write unit tests for `Direct` vs `Proxy` isolation and retry behavior**

Test:
- `RoutePolicy::Direct` builds a `no_proxy()` client unaffected by overseas proxy config.
- `RoutePolicy::Proxy` uses the configured overseas proxy URL when set.
- `get_text` retries transient 502/503 responses against a local TCP mock server and succeeds on attempt 2.

- [ ] **Step 2: Implement `flux-net`**

Build `NetworkRouter` using `reqwest` (`rustls-tls`, `gzip`, `deflate`, `brotli`), maintaining separate `direct_client` (with `.no_proxy()`) and `proxy_client` (with `reqwest::Proxy::all(url)` when configured), exponential backoff for idempotent GETs, and error mapping into `FluxError`.

- [ ] **Step 3: Run `cargo test -p flux-net`**

Run: `cargo test -p flux-net`
Expected: PASS.

- [ ] **Step 4: Commit**

```bash
git add crates/flux-net && git commit -m "feat(flux-net): add domain-isolated direct/proxy HTTP pools and retries"
```

---

### Task 3: Implement `flux-stream` Local Streaming Proxy, Range Cache & CENC Decryptor

**Files:**
- Create: `crates/flux-stream/Cargo.toml`
- Create: `crates/flux-stream/src/lib.rs`
- Create: `crates/flux-stream/src/cache.rs`
- Create: `crates/flux-stream/src/cenc.rs`
- Create: `crates/flux-stream/src/server.rs`

**Interfaces:**
- Consumes: `flux_core::{CencKey, FluxError, FluxResult, PlayableSource, RoutePolicy}`, `flux_net::NetworkRouter`
- Produces:
  - `flux_stream::{StreamProxy, RegisteredStream, StreamMode}`
  - `StreamProxy::start(router: Arc<NetworkRouter>) -> FluxResult<Self>`
  - `StreamProxy::register(&self, source: PlayableSource, mode: StreamMode) -> RegisteredStream`
  - `StreamProxy::prefetch(&self, session_id: &str, bytes: u64)`
  - `flux_stream::cenc::{CencDecryptor, Mp4CencIndex}`

- [ ] **Step 1: Write tests for LRU chunk cache, CENC AES-128-CTR sample decryption + `moov` `encv`->`avc1` rewrite, token auth, and multi-CDN 403 failover**

Include a helper that builds a valid synthetic MP4 (`ftyp` + `moov` with `encv`/`frma`/`stsz`/`stco`/`senc` + encrypted `mdat`), encrypts sample bytes with AES-128-CTR, and asserts that:
1. `CencDecryptor` rewrites `encv` -> `avc1` in `moov` bytes.
2. Full read and arbitrary mid-sample HTTP `Range` reads through `StreamProxy` return exact plaintext bytes.
3. Invalid token returns HTTP `403`.
4. Primary CDN returning `403` automatically fails over to secondary CDN URL.

- [ ] **Step 2: Implement `cache.rs` (256 KiB memory LRU ring buffer, zero disk writes)**

- [ ] **Step 3: Implement `cenc.rs` (MP4 box parser + `moov` `encv`/`enca` rewrite + AES-128-CTR streaming sample decryptor using `aes` + `ctr`)**

- [ ] **Step 4: Implement `server.rs` (Axum/Hyper loopback server on `127.0.0.1:0` with Token guard, Range support, multi-CDN failover, and live passthrough mode)**

- [ ] **Step 5: Run `cargo test -p flux-stream`**

Run: `cargo test -p flux-stream`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add crates/flux-stream && git commit -m "feat(flux-stream): add loopback streaming proxy, memory Range cache, CDN failover, and CENC decryptor"
```

---

### Task 4: Implement `flux-auth` (Credentials/History) and `flux-plugin` (Manifest & HostGuard)

**Files:**
- Create: `crates/flux-auth/Cargo.toml`
- Create: `crates/flux-auth/src/lib.rs`
- Create: `crates/flux-plugin/Cargo.toml`
- Create: `crates/flux-plugin/src/lib.rs`

**Interfaces:**
- Consumes: `flux_core::{FluxError, FluxResult, PlatformId, PluginHost, PluginManifest}`
- Produces:
  - `flux_auth::{SecretStore, FileSecretStore, DeviceProfile, PlaybackHistoryEntry, AuthStore}`
  - `flux_plugin::{HostGuard, LocalPluginHost, BuiltinPluginRegistry}`

- [ ] **Step 1: Write unit tests for `AuthStore` (secret roundtrip, device profile persistence, history upsert) and `LocalPluginHost` (manifest validation, enable/disable, `HostGuard` allow/deny)**

- [ ] **Step 2: Implement `flux-auth` with `SecretStore` trait, atomic JSON/obfuscated local store, device profiles, and playback/reading progress tracking**

- [ ] **Step 3: Implement `flux-plugin` with `plugin.json` schema validation, `HostGuard` domain whitelist, and built-in descriptors for `dongpian` (懂片帝), `xhs` (小红书), and `zhihu` (知乎)**

- [ ] **Step 4: Run `cargo test -p flux-auth -p flux-plugin`**

Run: `cargo test -p flux-auth -p flux-plugin`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/flux-auth crates/flux-plugin && git commit -m "feat: add flux-auth local store and flux-plugin manifest/HostGuard host"
```

---

### Task 5: Implement `flux-providers` Group 1 & 2 (`douyin`, `tiktok`, `hongguo`)

**Files:**
- Create: `crates/flux-providers/Cargo.toml`
- Create: `crates/flux-providers/src/lib.rs`
- Create: `crates/flux-providers/src/douyin/mod.rs`
- Create: `crates/flux-providers/src/douyin/signer.rs`
- Create: `crates/flux-providers/src/tiktok/mod.rs`
- Create: `crates/flux-providers/src/hongguo/mod.rs`

**Interfaces:**
- Consumes: `flux_core::*`, `flux_net::NetworkRouter`, `flux_auth::AuthStore`
- Produces:
  - `flux_providers::douyin::DouyinProvider` (`MediaProvider`, pure Rust `msToken`/`ttwid`/`a_bogus` signer + `WebViewSigner` fallback trait)
  - `flux_providers::tiktok::TikTokProvider` (`MediaProvider`, `RoutePolicy::Proxy`, WebVTT subtitle parser)
  - `flux_providers::hongguo::HongguoProvider` (`MediaProvider`, anonymous device profile + `spade_a` AES-128 key unwrapper)

- [ ] **Step 1: Write unit tests for Douyin signer determinism & feed JSON parser, TikTok WebVTT parser & Proxy policy, Hongguo `spade_a` key derivation & episode/feed JSON parser**

- [ ] **Step 2: Implement `douyin`, `tiktok`, and `hongguo` providers**

- [ ] **Step 3: Run `cargo test -p flux-providers`**

Run: `cargo test -p flux-providers`
Expected: PASS.

- [ ] **Step 4: Commit**

```bash
git add crates/flux-providers && git commit -m "feat(flux-providers): add douyin, tiktok, and hongguo providers"
```

---

### Task 6: Implement `flux-providers` Group 3 & 4 (`bilibili`, `youtube`, `renren`, `mytv`)

**Files:**
- Create: `crates/flux-providers/src/bilibili/mod.rs`
- Create: `crates/flux-providers/src/bilibili/wbi.rs`
- Create: `crates/flux-providers/src/youtube/mod.rs`
- Create: `crates/flux-providers/src/renren/mod.rs`
- Create: `crates/flux-providers/src/mytv/mod.rs`
- Modify: `crates/flux-providers/src/lib.rs`

**Interfaces:**
- Produces:
  - `flux_providers::bilibili::BilibiliProvider` (WBI mixin key & `w_rid` signing, MP4/DASH stream extraction, XML danmaku parser)
  - `flux_providers::youtube::YouTubeProvider` (InnerTube `WEB`/`ANDROID` payload builder, chapters/captions parser, `RoutePolicy::Proxy`)
  - `flux_providers::renren::RenrenProvider` (series/episodes/multi-CDN play URLs + danmaku)
  - `flux_providers::mytv::MyTvProvider` (TVBox JSON subscription parser, M3U playlist parser, WebDAV PROPFIND XML parser)

- [ ] **Step 1: Write unit tests for Bilibili WBI signing + XML danmaku, YouTube InnerTube response + chapter parsing, Renren episode parsing, MyTV TVBox JSON + M3U + WebDAV XML parsing**

- [ ] **Step 2: Implement `bilibili`, `youtube`, `renren`, and `mytv` providers**

- [ ] **Step 3: Run `cargo test -p flux-providers`**

Run: `cargo test -p flux-providers`
Expected: PASS.

- [ ] **Step 4: Commit**

```bash
git add crates/flux-providers && git commit -m "feat(flux-providers): add bilibili, youtube, renren, and mytv providers"
```

---

### Task 7: Implement `flux-providers` Group 5 & 6 (`mylive`, `fanqie`, `ximalaya`) & Unified `ProviderRegistry`

**Files:**
- Create: `crates/flux-providers/src/mylive/mod.rs`
- Create: `crates/flux-providers/src/fanqie/mod.rs`
- Create: `crates/flux-providers/src/ximalaya/mod.rs`
- Create: `crates/flux-providers/src/registry.rs`
- Modify: `crates/flux-providers/src/lib.rs`

**Interfaces:**
- Produces:
  - `flux_providers::mylive::MyLiveAggregator` (`LiveProvider` aggregating Huya, Douyu, Bilibili Live, Douyin Live + unified room/stream/danmaku models)
  - `flux_providers::fanqie::FanqieProvider` (`ReaderProvider` free chapters + paragraph comments + custom book source rule engine)
  - `flux_providers::ximalaya::XimalayaProvider` (`AudioProvider` albums/tracks/transcripts)
  - `flux_providers::registry::ProviderRegistry` (single entry holding all 10 platforms)

- [ ] **Step 1: Write unit tests for `MyLiveAggregator` 4-platform dispatch, `FanqieProvider` chapter & custom rule parsing, `XimalayaProvider` album/track/transcript parsing, and `ProviderRegistry` lookup for all 10 `PlatformId`s**

- [ ] **Step 2: Implement `mylive`, `fanqie`, `ximalaya`, and `ProviderRegistry`**

- [ ] **Step 3: Run `cargo test -p flux-providers`**

Run: `cargo test -p flux-providers`
Expected: PASS.

- [ ] **Step 4: Commit**

```bash
git add crates/flux-providers && git commit -m "feat(flux-providers): add mylive, fanqie, ximalaya, and unified ProviderRegistry"
```

---

### Task 8: Implement `ext/fluxplay-native` (`nshm` Bridge + 5-Platform Native Player Architecture)

**Files:**
- Modify: `ext/fluxplay-native/Cargo.toml`
- Create: `ext/fluxplay-native/src/player/mod.rs`
- Create: `ext/fluxplay-native/src/player/apple.rs`
- Create: `ext/fluxplay-native/src/player/windows.rs`
- Create: `ext/fluxplay-native/src/player/linux.rs`
- Create: `ext/fluxplay-native/src/player/android.rs`
- Modify: `ext/fluxplay-native/src/lib.rs`

**Interfaces:**
- Consumes: `flux_core`, `flux_net`, `flux_stream`, `flux_auth`, `flux_plugin`, `flux_providers`
- Produces (exported to TSX as `fluxplay-native`):
  - `FluxEngine` (`#[class]`):
    - `new()`, `listPlatforms()`, `setOverseasProxy(url)`, `fetchFeed(platform, cursor)`, `search(platform, query)`, `getDetail(platform, itemId)`, `listEpisodes(platform, seriesId)`, `resolvePlayback(platform, itemId, quality)`, `fetchComments(platform, itemId, cursor)`, `fetchDanmaku(platform, itemId)`
    - `fetchLiveRooms(subPlatform, category)`, `resolveLiveStream(subPlatform, roomId)`
    - `readerDiscover()`, `readerSearch(query)`, `readerChapters(bookId)`, `readerContent(bookId, chapterId)`
    - `audioDiscover()`, `audioSearch(query)`, `audioTracks(albumId)`, `audioResolve(trackId)`
    - `listPlugins()`, `setPluginEnabled(id, enabled)`, `getDiagnostics()`
  - `PlayerController` (`#[class]`): multi-instance player pool (`createPlayer`, `load`, `play`, `pause`, `seek`, `setRate`, `setVolume`, `setScaleMode`, `suspend`, `destroy`, `state`)
  - `<NativeVideoView>` (`#[component]`): NSH native video stage component bound to `playerId`, `url`, `playing`, `scaleMode`, `title`

- [ ] **Step 1: Wire `ext/fluxplay-native/Cargo.toml` to local `../../crates/*` and `nsh-core = "0.11.1"` / `nsh-base = "0.11.1"`**

- [ ] **Step 2: Implement `player/{mod,apple,windows,linux,android}.rs` with `NativePlayerBackend` trait, multi-instance `PlayerPool`, and Apple `AVFoundation` backend + platform `#[cfg]` skeletons**

- [ ] **Step 3: Implement `ext/fluxplay-native/src/lib.rs` exporting `FluxEngine`, `PlayerController`, and `<NativeVideoView>`**

- [ ] **Step 4: Verify compilation with `cargo check --manifest-path ext/fluxplay-native/Cargo.toml` and `nsh check`**

Run: `cargo check --manifest-path ext/fluxplay-native/Cargo.toml && nsh check`
Expected: PASS with generated `.nsh/types/fluxplay-native.d.ts`.

- [ ] **Step 5: Commit**

```bash
git add ext/fluxplay-native && git commit -m "feat(native): implement nshm FluxEngine bridge and cross-platform player backend"
```

---

### Task 9: Build NSH TSX Native UI for All 10 Platforms + Plugin Market

**Files:**
- Create: `src/bridge/engine.ts`
- Create: `src/stores/appStore.ts`
- Create: `src/components/Sidebar.tsx`
- Create: `src/components/VideoStage.tsx`
- Create: `src/components/MiniAudioBar.tsx`
- Create: `src/components/SettingsModal.tsx`
- Create: `src/modes/VideoFeedMode.tsx` (shared rich UI for `douyin`, `tiktok`, `hongguo`, `bilibili`, `youtube`, `renren`, `mytv` with mode-specific headers/episodes/subtitles/danmaku/zoom)
- Create: `src/modes/LiveGridMode.tsx` (`mylive` 4-platform live aggregator with 1x1 / 1x2 / 2x2 grid & active audio switch)
- Create: `src/modes/ReaderMode.tsx` (`fanqie` novel reader with auto-scroll, font/theme controls, chapter drawer, comments)
- Create: `src/modes/AudioMode.tsx` (`ximalaya` audiobook browser + transcript drawer + persistent mini bar integration)
- Create: `src/modes/PluginMarketMode.tsx` (plugin market with Dongpian / Xiaohongshu / Zhihu toggles & HostGuard permissions view)
- Modify: `App.tsx`
- Modify: `App.test.tsx`

- [ ] **Step 1: Implement `src/bridge/engine.ts` and `src/stores/appStore.ts` (6 mode groups, sub-mode switching, lazy mode activation, theme, proxy settings, mini audio state)**

- [ ] **Step 2: Implement shared components (`Sidebar`, `VideoStage`, `MiniAudioBar`, `SettingsModal`)**

- [ ] **Step 3: Implement all mode screens (`VideoFeedMode`, `LiveGridMode`, `ReaderMode`, `AudioMode`, `PluginMarketMode`) and wire them in `App.tsx`**

- [ ] **Step 4: Write headless UI tests in `App.test.tsx` verifying 6-group navigation, switching across all 10 modes + plugin market, live grid layout switch, and settings/diagnostics panel**

- [ ] **Step 5: Run `nsh check && nsh test`**

Run: `nsh check && nsh test`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add App.tsx App.test.tsx src/ && git commit -m "feat(ui): build NSH TSX interface for all 10 platforms and plugin market"
```

---

### Task 10: Full-Workspace Verification & Readiness Check

**Files:**
- Verify all crates, NSH types, headless tests, and git status.

- [ ] **Step 1: Run full Rust test suite across workspace and native extension**

Run:
```bash
cargo test --workspace && cargo test --manifest-path ext/fluxplay-native/Cargo.toml
```
Expected: All unit & integration tests PASS with 0 failures.

- [ ] **Step 2: Run NSH typecheck, headless test, and build check**

Run:
```bash
nsh check && nsh test && nsh build
```
Expected: All checks, tests, and bundle build PASS cleanly.

- [ ] **Step 3: Commit any final cleanups and report readiness for the optimization pass**
