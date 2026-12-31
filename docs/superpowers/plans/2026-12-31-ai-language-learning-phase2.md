# FluxPlay AI 外语学习模式（第二期：完整进阶闭环）Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Complete the remaining foreign-language learning capabilities on top of Phase 1 (`StudyPanel`, `ai.ts`, `study.ts`, `clip_audio`), delivering a standalone Study Center screen, LAN Web mobile flashcard review, Whisper ASR subtitle generation for raw videos, Shadowing pronunciation practice, Dictation/cloze mode, full-episode bilingual SRT export, and full multimedia AnkiConnect sync (image + audio).

**Architecture:** Persist study cards in `LocalAuthStore` (so both desktop TSX and Rust `lan_web.rs` share the exact same deck), add FFmpeg audio extraction + Whisper API transcription in `flux-providers`/`flux-stream`, add a dedicated `StudyScreen.tsx` + `lan_web.html` `/review` tab, and upgrade `StudyPanel.tsx` with Dictation & Shadowing tabs.

**Tech Stack:** Rust (`flux-stream`, `flux-auth`, `ext/fluxplay-native`), TypeScript (`src/stores/study.ts`, `src/stores/ai.ts`, `src/screens/StudyScreen.tsx`, `src/components/StudyPanel.tsx`), HTML/JS (`ext/fluxplay-native/src/lan_web.html`).

---

### Task 1: 独立「学习中心」页面（`StudyScreen.tsx`）+ 侧栏角标 + 学习统计与回跳原片

**Files:**
- Create: `src/screens/StudyScreen.tsx`
- Modify: `src/stores/study.ts` (add `studyStats`: streak days, reviewed today, total mastered, filter by anime/level; add `jumpToSource` metadata `platform`, `itemId`, `episodeId`, `atSeconds` on `StudyCard`)
- Modify: `src/stores/app.ts`, `src/components/Rail.tsx`, `App.tsx` (register `"study"` screen & rail entry with due-count badge)

- [ ] **Step 1: Extend `StudyCard` with source playback link & daily streak stats**
  - Add `platform?: string`, `itemId?: string`, `episodeId?: string`, `atSeconds?: number` to `StudyCard`.
  - Track `study_log` (`{ lastDay: "YYYY-MM-DD", streak: number, todayCount: number }`) updated on every `reviewCard()`.
- [ ] **Step 2: Build `src/screens/StudyScreen.tsx`**
  - Top summary bar: 连续学习天数、今日已复习 / 待复习、累计词汇数、一键「导出 Anki TSV」与「同步到 Anki」。
  - Dual mode switcher:
    - **全屏闪卡复习**：展示高清截图、自动播放原声 `.mp3`（支持重播）、键盘 `Space` 翻面、`1/2/3/4` 对应「重来/困难/良好/简单」、一键「回看原片」直接调用 `openVideo` 跳转到对应秒数。
    - **生词库管理**：按番剧名 / 难度（N5~N1, A1~C2）/ 关键词搜索筛选，支持删除与编辑笔记。
- [ ] **Step 3: Wire `"study"` screen into `App.tsx` & `Rail.tsx`**
  - Show due count badge on the sidebar icon when `dueCards().length > 0`.
- [ ] **Step 4: Run `nsh check` and commit**

---

### Task 2: 局域网 Web 端「手机刷卡复习页」（桌面挖卡，手机随时复习）

**Files:**
- Modify: `ext/fluxplay-native/src/lan_web.rs`
- Modify: `ext/fluxplay-native/src/lan_web.html`
- Modify: `src/stores/study.ts` (sync deck to `api.setSetting("study_cards_v1", ...)` so Rust `lan_web.rs` reads the exact same JSON!)

- [ ] **Step 1: Share `study_cards_v1` via `LocalAuthStore` setting**
  - Mirror `persist()` in `src/stores/study.ts` to `api.setSetting("study_cards_v1", json)`.
- [ ] **Step 2: Add LAN Web API endpoints in `ext/fluxplay-native/src/lan_web.rs`**
  - `GET /api/study/cards` → returns current deck JSON from `core.auth.get_setting("study_cards_v1")`.
  - `POST /api/study/review` → applies SM-2 update for `{ id, quality }` and persists back to `core.auth`.
  - `GET /api/study/media/<name>` → serves `.png` screenshots and `.mp3` clips from `download_dir/截图/` and `download_dir/学习卡片/` (with path-traversal guard).
- [ ] **Step 3: Add mobile-friendly 「生词复习」 view in `ext/fluxplay-native/src/lan_web.html`**
  - Top bar button「生词复习」→ shows due cards with screenshot, `<audio autoplay controls>` native voice clip, tap-to-flip, and 4-button SM-2 rating bar.
- [ ] **Step 4: Verify `cargo check --manifest-path ext/fluxplay-native/Cargo.toml` and commit**

---

### Task 3: 生肉无字幕 AI 语音识别（Whisper ASR 自动生成时间轴字幕）

**Files:**
- Modify: `crates/flux-stream/src/probe.rs` (add `extract_speech_audio(url, to_mp3)` via FFmpeg: `-vn -ar 16000 -ac 1 -b:a 48k` compact speech track)
- Modify: `ext/fluxplay-native/src/lib.rs` (expose `transcribe_audio(url, endpoint, api_key, model, lang)` calling OpenAI/Groq/local `whisper.cpp` `/v1/audio/transcriptions` with `response_format=verbose_json` and returning `Vec<SubtitleCue>`)
- Modify: `src/bridge/engine.ts`, `src/stores/ai.ts`, `src/components/StudyPanel.tsx`, `src/screens/SettingsScreen.tsx`

- [ ] **Step 1: Implement FFmpeg speech extraction + multipart Whisper upload in Rust**
  - Support presets: **Groq Whisper Large v3 Turbo** (`https://api.groq.com/openai/v1/audio/transcriptions`), **OpenAI Whisper** (`https://api.openai.com/v1/audio/transcriptions`), and **本地 whisper.cpp server** (`http://127.0.0.1:8080/inference`).
  - Parse `segments[].{ start, end, text }` into FluxPlay `Cue[]` (`start_ms`, `end_ms`, `text`).
- [ ] **Step 2: Cache generated cues locally by `platform|itemId|episodeId`**
  - Avoid re-transcribing the same episode twice.
- [ ] **Step 3: Add 「AI 听译生肉字幕」 button in `StudyPanel.tsx` when `cues().length === 0`**
  - Clicking extracts audio → transcribes → populates `player.cues()` so all Phase 1 & 2 study tools unlock immediately on raw videos.
- [ ] **Step 4: Verify `cargo test -p flux-stream`, `nsh check`, and commit**

---

### Task 4: 影子跟读（Shadowing）录音对比 + AI 发音点评

**Files:**
- Create: `src/components/ShadowRecorder.tsx` (cross-platform mic capture via hidden/inline WebView `MediaRecorder` or native audio capture)
- Modify: `src/stores/ai.ts` (add `evaluateShadowing(targetSentence, spokenTranscript)` returning `{ score, missingWords, feedback }`)
- Modify: `src/components/StudyPanel.tsx` (add 「跟读」 mode button on selected cue)

- [ ] **Step 1: Implement per-cue shadowing flow**
  - Play original cue → auto-pause → record user voice (max 15s) → provide instant 「原声 / 我的录音」 A/B playback toggle.
- [ ] **Step 2: Optional AI pronunciation & accuracy check**
  - If Whisper endpoint is configured, transcribe user's recording and run `evaluateShadowing()` to highlight missed/mispronounced words and tone suggestions.
  - Low-score sentences (< 75) offer one-click 「加入跟读错题卡」.
- [ ] **Step 3: Verify `nsh check` and commit**

---

### Task 5: 精听听写模式（Dictation / 挖空测验）+ 全集双语字幕缓存与 `.srt` 导出

**Files:**
- Modify: `src/components/StudyPanel.tsx`
- Modify: `src/stores/ai.ts` (chunked background translation of ALL cues in batches of 30 with progress indicator and local cache)
- Modify: `src/stores/study.ts` (add `exportBilingualSrt(cues, bilingualMap)`)

- [ ] **Step 1: Add Dictation / Cloze quiz inside `StudyPanel.tsx`**
  - Hides current subtitle text, plays the line on loop, user types what they hear (or fills blanked keywords), and sees word-by-word green/red diff immediately.
- [ ] **Step 2: Full-episode background bilingual translation + `.srt` export**
  - Translate entire episode in 30-line batches with cancellable progress (`已翻译 90 / 240 句`), cache per episode, and add 「导出双语 SRT」 button.
- [ ] **Step 3: Verify `nsh check` and commit**

---

### Task 6: AnkiConnect 完整多媒体同步（截图 + 原声上传）+ 本地释义缓存

**Files:**
- Modify: `ext/fluxplay-native/src/lib.rs` (add `read_file_base64(path)` helper or perform `storeMediaFile` cleanly via Rust/TS)
- Modify: `src/stores/study.ts` (upload `screenshotPath` & `audioPath` via AnkiConnect `storeMediaFile` before `addNote`, embed `<img src="...">` and `[sound:...]`, track `ankiSynced: boolean`, add `syncAllToAnki()`)
- Modify: `src/stores/ai.ts` (persist local explanation cache by `sentence` hash so re-clicking a line is instant and costs zero tokens)

- [ ] **Step 1: Upgrade `tryPushAnki` to upload image + audio via `storeMediaFile`**
  - Include unique media filenames (`flux_<id>.png`, `flux_<id>.mp3`) and mark `ankiSynced: true` on success.
- [ ] **Step 2: Add local LRU cache (up to 500 lines) for `explainSubtitle`**
  - Instant re-open of previously analyzed lines without calling the LLM again.
- [ ] **Step 3: Run full verification (`cargo test`, `nsh check`) and commit**
