import { signal, untracked } from "nsh";
import { api } from "../bridge/engine";
import { save, saved, say } from "./app";
import * as audio from "./audio";
import * as live from "./live";
import * as player from "./player";

/** Master office/stealth mode: camouflages window title, applies opacity & screen-share hide. */
export const officeMode = signal(false);
/** Full-window realistic work notes disguise overlay (`Cmd+Shift+W` / fist gesture / behind-peek). */
export const disguised = signal(false);
/** Hides FluxPlay from Zoom / Teams / Lark / Tencent Meeting screen sharing (`NSWindowSharingNone`). */
export const screenShareHidden = signal(false);
/** Window opacity in office mode (`0.3` .. `1.0`). */
export const windowOpacity = signal(1.0);
/** Drops opacity when the mouse leaves the window and restores on hover. */
export const hoverPeek = signal(false);
/** Offline Apple Vision hand-gesture controls. */
export const cameraGestures = signal(false);
/** Offline Apple Vision multi-face behind-you peek guard. */
export const faceGuard = signal(false);
/** Live indicator whether hardware camera Vision session is currently running. */
export const cameraRunning = signal(false);
/** Activates hidden MediaPipe WebView fallback on Windows / Linux where native Apple Vision is unavailable. */
export const webVisionActive = signal(false);
/** Tracks whether pointer is currently inside the main window for Hover Peek. */
export const pointerInside = signal(true);
/** Last recognized gesture/peek banner for quick feedback. */
export const lastVisionNote = signal("");

let pollTimer: ReturnType<typeof setInterval> | undefined;
let wasPlayingBeforeDisguise = false;

export function restoreOffice() {
  screenShareHidden.set(saved("office_hide_capture") === "on");
  hoverPeek.set(saved("office_hover_peek") === "on");
  const op = Number(saved("office_opacity") || "1");
  windowOpacity.set(Number.isFinite(op) && op >= 0.3 && op <= 1 ? op : 1);
  if (untracked(screenShareHidden)) {
    try {
      api.setScreenCaptureHidden(true);
    } catch {}
  }
}

export function setScreenShareHidden(on: boolean) {
  screenShareHidden.set(on);
  save("office_hide_capture", on ? "on" : "");
  try {
    api.setScreenCaptureHidden(on);
  } catch {}
  say(on ? "已开启防共享屏幕隐形（会议投屏不可见）" : "已关闭防共享屏幕隐形");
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
      say("办公隐私模式已开启（防共享屏幕 + 伪装标题）");
    } else {
      setWindowOpacity(1.0);
      say("已退出办公隐私模式");
    }
  } catch {}
}

/** Instantly silences & pauses media and covers the window with a realistic work-notes screen. */
export function enterDisguise(reason?: string) {
  if (untracked(disguised)) return;
  wasPlayingBeforeDisguise = untracked(player.item) !== null && !untracked(player.paused);
  if (untracked(player.item) !== null && !untracked(player.paused)) player.togglePlay();
  if (untracked(live.stageOpen)) live.toggleLive();
  if (untracked(audio.playing)) audio.toggleAudio();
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
    if (pollTimer) {
      clearInterval(pollTimer);
      pollTimer = undefined;
    }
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
      if (!pollTimer) {
        pollTimer = setInterval(pollVision, 160);
      }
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

export function handleVisionEvent(ev: { kind: "gesture" | "peek"; name: string; count: number }) {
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
      if (hasVideo) player.togglePlay();
      else if (untracked(audio.track)) audio.toggleAudio();
      break;
    case "swipe_up":
      lastVisionNote.set("👆 上挥：下一集");
      if (hasVideo) player.step(1);
      break;
    case "swipe_down":
      lastVisionNote.set("👇 下挥：上一集");
      if (hasVideo) player.step(-1);
      break;
    case "peace":
      lastVisionNote.set("✌️ 比耶：静音切换");
      if (hasVideo) player.toggleMute();
      break;
    case "thumb_up":
      lastVisionNote.set("👍 点赞：收藏当前");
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
    cameraRunning.set(res.running);
    for (const ev of res.events) handleVisionEvent(ev);
  } catch {
    // Ignore transient poll errors
  }
}
