import { signal, untracked } from "nsh";
import { api } from "../bridge/engine";
import { save, saved, say } from "./app";
import * as audio from "./audio";
import * as live from "./live";
import * as player from "./player";

export type DisguiseSkin = "notes" | "terminal" | "spreadsheet" | "json";

/** Master office/stealth mode: camouflages window title, applies opacity, volume cap, incognito & screen-share hide. */
export const officeMode = signal(false);
/** Full-window realistic work disguise overlay (`Cmd+Shift+W` / fist gesture / blur / behind-peek). */
export const disguised = signal(false);
/** Active disguise skin (`notes` | `terminal` | `spreadsheet` | `json`). */
export const disguiseSkin = signal<DisguiseSkin>("notes");
/** Hides FluxPlay from Zoom / Teams / Lark / Tencent Meeting screen sharing. */
export const screenShareHidden = signal(false);
/** Hides FluxPlay from macOS Dock / Windows Taskbar and Cmd+Tab / Alt+Tab, placing a subtle menu bar dot on macOS. */
export const dockHidden = signal(false);
/** Enables window mouse click-through (`Cmd+Shift+T` to toggle). */
export const clickThrough = signal(false);
/** Window opacity in office mode (`0.3` .. `1.0`). */
export const windowOpacity = signal(1.0);
/** Drops opacity when the mouse leaves the window and restores on hover. */
export const hoverPeek = signal(false);
/** Automatically pauses & disguises when window loses focus (Blur Auto-Stealth). */
export const blurAutoStealth = signal(false);
/** Automatically pauses & mutes when headphones disconnect / audio output device changes. */
export const audioDisconnectGuard = signal(true);
/** Automatically enables screen-share hiding when a meeting app (Zoom/Lark/Tencent Meeting/Teams/OBS) is detected. */
export const meetingAutoHide = signal(true);
/** Incognito office session: skips writing watch history & search history. */
export const incognito = signal(false);
/** Subtitle-only stealth listening mode: hides video picture and keeps only minimal bottom subtitle strip. */
export const subtitleOnly = signal(false);
/** Offline Apple Vision (macOS) / MediaPipe (Win/Linux) hand-gesture controls. */
export const cameraGestures = signal(false);
/** Offline multi-face behind-you peek guard. */
export const faceGuard = signal(false);
/** Live indicator whether hardware camera Vision session is currently running. */
export const cameraRunning = signal(false);
/** Activates hidden MediaPipe WebView fallback on Windows / Linux where native Apple Vision is unavailable. */
export const webVisionActive = signal(false);
/** Tracks whether pointer is currently inside the main window for Hover Peek. */
export const pointerInside = signal(true);
/** Last recognized gesture/peek/system event note. */
export const lastVisionNote = signal("");

let pollTimer: ReturnType<typeof setInterval> | undefined;
let meetingTimer: ReturnType<typeof setInterval> | undefined;
let wasPlayingBeforeDisguise = false;

export const isIncognito = () => untracked(incognito) || untracked(officeMode);

export function restoreOffice() {
  screenShareHidden.set(saved("office_hide_capture") === "on");
  dockHidden.set(saved("office_hide_dock") === "on");
  hoverPeek.set(saved("office_hover_peek") === "on");
  blurAutoStealth.set(saved("office_blur_stealth") === "on");
  audioDisconnectGuard.set(saved("office_audio_guard") !== "off");
  meetingAutoHide.set(saved("office_meeting_hide") !== "off");
  incognito.set(saved("office_incognito") === "on");
  const skin = saved("office_skin") as DisguiseSkin;
  if (["notes", "terminal", "spreadsheet", "json"].includes(skin)) disguiseSkin.set(skin);
  const op = Number(saved("office_opacity") || "1");
  windowOpacity.set(Number.isFinite(op) && op >= 0.3 && op <= 1 ? op : 1);

  try {
    api.installSystemGuards();
    if (untracked(screenShareHidden)) api.setScreenCaptureHidden(true);
    if (untracked(dockHidden)) api.setDockHidden(true);
  } catch {}

  // Always poll lightweight OS events (audio disconnect, window blur, status bar click) every 250ms.
  ensurePoller();
  ensureMeetingWatcher();
}

function ensurePoller() {
  if (!pollTimer) {
    pollTimer = setInterval(pollVision, 200);
  }
}

function ensureMeetingWatcher() {
  if (meetingTimer) return;
  meetingTimer = setInterval(() => {
    if (!untracked(meetingAutoHide) || untracked(screenShareHidden)) return;
    try {
      if (api.meetingAppRunning()) {
        setScreenShareHidden(true);
        lastVisionNote.set("检测到会议软件运行，已自动防共享屏幕隐形");
      }
    } catch {}
  }, 5000);
}

export function setDisguiseSkin(skin: DisguiseSkin) {
  disguiseSkin.set(skin);
  save("office_skin", skin);
}

export function setScreenShareHidden(on: boolean) {
  screenShareHidden.set(on);
  save("office_hide_capture", on ? "on" : "");
  try {
    api.setScreenCaptureHidden(on);
  } catch {}
  say(on ? "已开启防共享屏幕隐形（会议投屏不可见）" : "已关闭防共享屏幕隐形");
}

export function setDockHidden(on: boolean) {
  dockHidden.set(on);
  save("office_hide_dock", on ? "on" : "");
  try {
    api.setDockHidden(on);
  } catch {}
  say(on ? "已从 Dock / 调度中心 / Cmd+Tab 隐身（菜单栏保持不变）" : "已恢复 Dock 与调度中心显示");
}

export function setClickThrough(on: boolean) {
  clickThrough.set(on);
  try {
    api.setClickThrough(on);
  } catch {}
  say(on ? "已开启鼠标穿透（按 Cmd+Shift+T 退出穿透）" : "已关闭鼠标穿透");
}

export function toggleClickThrough() {
  setClickThrough(!untracked(clickThrough));
}

export function setWindowOpacity(alpha: number) {
  const clamped = Math.max(0.3, Math.min(1, alpha));
  windowOpacity.set(clamped);
  save("office_opacity", String(clamped));
  try {
    api.setWindowAlpha(clamped);
  } catch {}
}

export function setHoverPeek(on: boolean) {
  hoverPeek.set(on);
  save("office_hover_peek", on ? "on" : "");
  if (!on) {
    try {
      api.setWindowAlpha(untracked(windowOpacity));
    } catch {}
  }
}

export function setBlurAutoStealth(on: boolean) {
  blurAutoStealth.set(on);
  save("office_blur_stealth", on ? "on" : "");
}

export function setAudioDisconnectGuard(on: boolean) {
  audioDisconnectGuard.set(on);
  save("office_audio_guard", on ? "on" : "off");
}

export function setMeetingAutoHide(on: boolean) {
  meetingAutoHide.set(on);
  save("office_meeting_hide", on ? "on" : "off");
}

export function setIncognito(on: boolean) {
  incognito.set(on);
  save("office_incognito", on ? "on" : "");
  say(on ? "无痕办公已开启（不记录历史和搜索）" : "已关闭无痕办公");
}

export function setSubtitleOnly(on: boolean) {
  subtitleOnly.set(on);
  say(on ? "纯听剧字幕条模式已开启（隐藏视频画面，仅留极简字幕）" : "已恢复视频画面");
}

/** Called when mouse enters or leaves the main window when Hover Peek is enabled. */
export function onWindowHover(inside: boolean) {
  pointerInside.set(inside);
  if (!untracked(hoverPeek) || untracked(disguised)) return;
  try {
    api.setWindowAlpha(inside ? untracked(windowOpacity) : 0.25);
  } catch {}
}

export function toggleOfficeMode() {
  const next = !untracked(officeMode);
  officeMode.set(next);
  try {
    api.setWindowTitle(next ? "Workspace — Architecture Notes" : "FluxPlay");
    if (next) {
      api.setScreenCaptureHidden(true);
      screenShareHidden.set(true);
      if (untracked(windowOpacity) > 0.85) setWindowOpacity(0.75);
      // Cap volume to 25% in office mode to prevent accidental loud playback.
      if (untracked(player.volume) > 0.25) player.setVolume(0.25);
      say("办公隐私模式已开启（防共享屏幕 + 无痕 + 低音量上限）");
    } else {
      if (untracked(clickThrough)) setClickThrough(false);
      setWindowOpacity(1.0);
      say("已退出办公隐私模式");
    }
  } catch {}
}

function silenceAll() {
  wasPlayingBeforeDisguise = untracked(player.item) !== null && !untracked(player.paused);
  if (untracked(player.item) !== null && !untracked(player.paused)) player.togglePlay();
  if (untracked(live.stageOpen)) live.toggleLive();
  if (untracked(audio.playing)) audio.toggleAudio();
}

/** Instantly silences & pauses media and covers the window with a realistic work disguise screen. */
export function enterDisguise(reason?: string) {
  if (untracked(disguised)) return;
  silenceAll();
  if (untracked(clickThrough)) setClickThrough(false);
  disguised.set(true);
  try {
    api.setWindowTitle("Workspace — Architecture Notes");
    api.setWindowAlpha(1.0);
  } catch {}
  if (reason) lastVisionNote.set(reason);
}

export function leaveDisguise() {
  if (!untracked(disguised)) return;
  disguised.set(false);
  try {
    api.setWindowTitle(untracked(officeMode) ? "Workspace — Architecture Notes" : "FluxPlay");
    api.setWindowAlpha(untracked(windowOpacity));
  } catch {}
  if (wasPlayingBeforeDisguise && untracked(player.item) !== null && untracked(player.paused)) {
    player.togglePlay();
  }
  wasPlayingBeforeDisguise = false;
}

export function toggleDisguise() {
  if (untracked(disguised)) leaveDisguise();
  else enterDisguise();
}

// Camera Vision (offline Apple Vision HandPose + Multi-Face Guard)

function syncVision() {
  const g = untracked(cameraGestures);
  const f = untracked(faceGuard);
  if (!g && !f) {
    webVisionActive.set(false);
    try {
      api.visionStop();
    } catch {}
    cameraRunning.set(false);
    return;
  }
  try {
    const ok = api.visionStart(g, f);
    if (ok) {
      webVisionActive.set(false);
      cameraRunning.set(true);
      ensurePoller();
      return;
    }
  } catch {}
  // Non-macOS (Windows / Linux) or native fallback: use cross-platform hidden WebView MediaPipe engine.
  webVisionActive.set(true);
  cameraRunning.set(true);
}

export function setCameraGestures(on: boolean) {
  cameraGestures.set(on);
  syncVision();
  if (on) say("摄像头隔空手势已开启（本地离线识别）");
}

export function setFaceGuard(on: boolean) {
  faceGuard.set(on);
  syncVision();
  if (on) say("背后防窥守护已开启（检测到 ≥2 张人脸自动切伪装）");
}

export function handleVisionEvent(ev: { kind: string; name: string; count: number }) {
  if (ev.kind === "audio_route") {
    if (untracked(audioDisconnectGuard)) {
      const active = untracked(player.item) !== null && !untracked(player.paused);
      if (active || untracked(live.stageOpen) || untracked(audio.playing)) {
        silenceAll();
        if (!untracked(player.muted)) player.toggleMute();
        say("音频输出设备已切换（防外放），已自动静音暂停");
      }
    }
    return;
  }
  if (ev.kind === "window" && ev.name === "screen_lock") {
    if (untracked(cameraGestures) || untracked(faceGuard)) {
      setCameraGestures(false);
      setFaceGuard(false);
    }
    enterDisguise("系统锁屏，已自动清场并切入伪装");
    return;
  }
  if (ev.kind === "hotkey") {
    if (ev.name === "disguise") toggleDisguise();
    else if (ev.name === "click_through") toggleClickThrough();
    else if (ev.name === "office") toggleOfficeMode();
    return;
  }
  if (ev.kind === "window" && ev.name === "blur") {
    if (untracked(blurAutoStealth) && !untracked(disguised)) {
      enterDisguise("窗口失焦自动伪装");
    }
    return;
  }
  if (ev.kind === "status_bar") {
    if (untracked(clickThrough)) setClickThrough(false);
    return;
  }
  if (ev.kind === "peek") {
    enterDisguise(`检测到背后出现 ${ev.count} 张人脸，已自动切入伪装`);
    return;
  }
  if (untracked(disguised)) {
    if (ev.name === "palm") leaveDisguise();
    return;
  }
  const hasVideo = untracked(player.item) !== null;
  switch (ev.name) {
    case "palm":
      lastVisionNote.set("✋ 手掌：播放/暂停");
      say("✋ 播放 / 暂停");
      if (hasVideo) player.togglePlay();
      else if (untracked(audio.track)) audio.toggleAudio();
      break;
    case "swipe_up":
      lastVisionNote.set("👆 上挥：下一集");
      say("👆 下一集");
      if (hasVideo) player.step(1);
      break;
    case "swipe_down":
      lastVisionNote.set("👇 下挥：上一集");
      say("👇 上一集");
      if (hasVideo) player.step(-1);
      break;
    case "peace":
      lastVisionNote.set("✌️ 比耶：静音切换");
      say("✌️ 静音切换");
      if (hasVideo) player.toggleMute();
      break;
    case "thumb_up":
      lastVisionNote.set("👍 点赞：收藏当前");
      say("👍 已收藏");
      if (hasVideo) player.favoriteCurrent();
      break;
    case "fist":
      lastVisionNote.set("✊ 握拳：一键伪装");
      enterDisguise("握拳手势触发伪装");
      break;
  }
}

function pollVision() {
  try {
    const res = api.visionPoll();
    if (untracked(cameraGestures) || untracked(faceGuard)) {
      cameraRunning.set(res.running || untracked(webVisionActive));
    }
    for (const ev of res.events) handleVisionEvent(ev);
  } catch {
    // Ignore transient poll errors
  }
}
