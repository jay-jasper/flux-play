# FluxPlay

A cross-platform native desktop media, anime, and AI language-learning player built with `nsh` (TSX) + Rust (`ext/fluxplay-native` + `crates/*`).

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

## Security, Disclaimer & Open-Source License

- **Security & Privacy Policy**: See [SECURITY.md](./SECURITY.md) — 100% local-first data storage, zero telemetry, 100% offline on-device camera Vision (zero recording/upload), QuickJS sandbox for third-party scripts, and PIN protection guidance for LAN/Tunnel access.
- **Legal & Content Disclaimer**: See [DISCLAIMER.md](./DISCLAIMER.md) — FluxPlay is a neutral media player & language-learning tool and hosts/provides no copyrighted media content.
- **License**: Released under the [MIT License](./LICENSE).
- **Third-Party Open-Source Notices**: See [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md) for attributions (`nsh`, `tokio`, `librqbit`, `rquickjs`, `hls.js`, `MediaPipe`, `FFmpeg`, `bangumi-data`, `Capacitor`, etc.).
