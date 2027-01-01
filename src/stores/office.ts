import { computed, effect, lifecycle, platform, signal, untracked } from "nsh";
import { GlobalShortcut } from "nsh/desktop";
import { api, message, type PrivacySupport } from "../bridge/engine";
import { mainWindow, save, saved, say } from "./app";
import * as audio from "./audio";
import * as live from "./live";
import * as player from "./player";
import { radioPlays } from "./radio";
import { pauseAll } from "./sound";
import { recording, speaking } from "./voice";
import { wallPlays } from "./wall";

export type DisguiseSkin = "notes" | "terminal" | "spreadsheet" | "json";

/** What works on this system; what does not is not offered. */
export const support = signal<PrivacySupport>({ capture: false, click_through: false, opacity: false, dock: false, guards: false, camera: false, microphone: false });

/** Hides from shared screens, changes the title, keeps no history and stays quiet, all at once. */
export const officeMode = signal(false);
/** A screen that looks like work covers the window. */
export const disguised = signal(false);
export const disguiseSkin = signal<DisguiseSkin>("notes");
/** The user's own choice: shared screens and recordings do not show the windows. */
export const screenShareHidden = signal(false);
export const dockHidden = signal(false);
export const clickThrough = signal(false);
export const windowOpacity = signal(1);
/** See-through while the pointer is elsewhere. */
export const hoverPeek = signal(false);
export const blurAutoStealth = signal(false);
/** Pauses when the sound would go on out of the computer's own speakers. */
export const audioDisconnectGuard = signal(true);
/** Hides from shared screens for as long as an app for meetings runs. */
export const meetingAutoHide = signal(true);
export const incognito = signal(false);
/** No picture, only the line of its subtitle. */
export const subtitleOnly = signal(false);
export const cameraGestures = signal(false);
export const faceGuard = signal(false);
export const cameraRunning = signal(false);
/** The keys of `HOTKEYS` work while another app is in front. */
export const globalKeys = signal(false);

const meeting = signal(false);
/** Asked for from the phone, until it takes it back. */
const remoteHides = signal(false);
/** Shared screens do not show the windows, for whatever reason: what the windows follow. */
export const captureHidden = computed(() => support().capture && (screenShareHidden() || officeMode() || remoteHides() || (meetingAutoHide() && meeting())));
export const WORK_TITLE = "Workspace — Architecture Notes";
export const windowTitle = computed(() => (officeMode() || disguised() ? WORK_TITLE : "FluxPlay"));

export const isIncognito = () => untracked(incognito) || untracked(officeMode);

/** Three keys at once, which neither the menus nor browsers and editors use. */
export const HOTKEYS = { disguise: "ctrl+alt+w", office: "ctrl+alt+o", through: "ctrl+alt+p" } as const;
/** In the order in which a Mac writes them. */
const MAC_SIGNS: Record<string, string> = { ctrl: "⌃", alt: "⌥", shift: "⇧", mod: "⌘" };
/** A keystroke as `keymap` takes it, such as `mod+shift+h`, as this system writes it. */
export function hotkeyName(keystroke: string): string {
  const keys = keystroke.split("+");
  if (platform.os !== "macos") return keys.map((k) => (k === "mod" ? "Ctrl" : k[0]!.toUpperCase() + k.slice(1))).join("+");
  const held = Object.keys(MAC_SIGNS).filter((k) => keys.includes(k));
  return held.map((k) => MAC_SIGNS[k]).join("") + keys.filter((k) => !(k in MAC_SIGNS)).join("").toUpperCase();
}

let watching = false;
/** Takes over what is saved, at the start and after a backup was read. */
export function restoreOffice() {
  try {
    support.set(api.privacySupport());
  } catch {
    // Nothing is offered.
  }
  const can = untracked(support);
  screenShareHidden.set(can.capture && saved("office_hide_capture") === "on");
  dockHidden.set(can.dock && saved("office_hide_dock") === "on");
  hoverPeek.set(can.opacity && saved("office_hover_peek") === "on");
  blurAutoStealth.set(saved("office_blur_stealth") === "on");
  audioDisconnectGuard.set(saved("office_audio_guard") !== "off");
  meetingAutoHide.set(saved("office_meeting_hide") !== "off");
  incognito.set(saved("office_incognito") === "on");
  const skin = saved("office_skin") as DisguiseSkin;
  if (["notes", "terminal", "spreadsheet", "json"].includes(skin)) disguiseSkin.set(skin);
  const op = Number(saved("office_opacity") || "1");
  windowOpacity.set(can.opacity && op >= 0.3 && op <= 1 ? op : 1);
  if (watching) {
    applyOpacity();
    return;
  }
  watching = true;
  if (can.guards) api.installSystemGuards();

  // The window is not there yet.
  let shown = false;
  effect(() => {
    if (!mainWindow() || shown) return;
    shown = true;
    untracked(() => {
      applyOpacity();
      if (dockHidden()) api.setDockHidden(true);
    });
  });
  // While disguised nothing plays, whatever starts it: a stream that arrives late, a key of the system, the phone.
  effect(() => {
    if (!disguised()) return;
    const plays = (player.item() !== null && !player.paused()) || (live.stageOpen() && !live.livePaused()) || audio.playing() || radioPlays() || wallPlays() || speaking() !== "" || recording() !== "";
    if (plays) untracked(pauseAll);
  });
  let before = untracked(lifecycle);
  effect(() => {
    const now = lifecycle();
    if (before === "active" && now !== "active" && untracked(blurAutoStealth)) untracked(enterDisguise);
    before = now;
  });
  if (saved("office_global_keys") === "on") void setGlobalKeys(true);
  setInterval(poll, 250);
  if (can.capture) setInterval(() => void lookForMeeting(), 5000);
}

let looking = false;
/** Whether a meeting may show the screen. It changes nothing that is saved: with the meeting, the hiding ends. */
export async function lookForMeeting() {
  if (looking || !untracked(meetingAutoHide)) return;
  looking = true;
  try {
    const runs = await api.meetingAppRunning();
    if (runs === untracked(meeting) || !untracked(meetingAutoHide)) return;
    const was = untracked(captureHidden);
    meeting.set(runs);
    if (untracked(captureHidden) !== was) say(runs ? "检测到会议软件，共享屏幕时看不到这个窗口" : "会议软件已关闭，共享屏幕恢复显示");
  } catch {
    // Asked again soon.
  } finally {
    looking = false;
  }
}

export function setDisguiseSkin(skin: DisguiseSkin) {
  disguiseSkin.set(skin);
  save("office_skin", skin);
}

/** Does what only the system can: whether it did. */
function did(work: () => unknown): boolean {
  try {
    work();
    return true;
  } catch (e) {
    say(message(e));
    return false;
  }
}

export function setScreenShareHidden(on: boolean) {
  if (on && !untracked(support).capture) return say("这个系统不能让窗口在共享屏幕里隐藏");
  screenShareHidden.set(on);
  save("office_hide_capture", on ? "on" : "");
  used();
  say(on ? "共享屏幕和录屏里看不到这个窗口了" : untracked(captureHidden) ? "已关闭，但会议或办公模式还在隐藏窗口" : "共享屏幕恢复显示");
}

export function setDockHidden(on: boolean, keep = true) {
  if (on && !untracked(support).dock) return say("这个系统上不能从任务栏隐藏");
  if (!did(() => api.setDockHidden(on))) return;
  dockHidden.set(on);
  if (keep) save("office_hide_dock", on ? "on" : "");
  used();
  say(on ? "已从 Dock 或任务栏隐藏，从菜单栏图标可以找回窗口" : "已恢复显示");
}

export function setClickThrough(on: boolean) {
  if (on && !untracked(support).click_through) return say("这个系统不支持鼠标穿透");
  if (!did(() => api.setClickThrough(on))) return;
  clickThrough.set(on);
  say(on ? `鼠标会穿过窗口；按 ${hotkeyName(HOTKEYS.through)} 或用菜单栏图标恢复` : "已关闭鼠标穿透");
}
export const toggleClickThrough = () => setClickThrough(!untracked(clickThrough));

// How see-through the window is

const FADED = 0.75;
/** The office mode makes it paler, unless the user chose otherwise since. */
let faded = false;
let inside = true;
function applyOpacity() {
  if (!untracked(support).opacity) return;
  const usual = faded ? Math.min(FADED, untracked(windowOpacity)) : untracked(windowOpacity);
  const alpha = untracked(disguised) ? 1 : untracked(hoverPeek) && !inside ? 0.25 : usual;
  did(() => api.setWindowAlpha(alpha));
}

export function setWindowOpacity(alpha: number) {
  faded = false;
  windowOpacity.set(Math.max(0.3, Math.min(1, alpha)));
  save("office_opacity", String(untracked(windowOpacity)));
  applyOpacity();
}

export function setHoverPeek(on: boolean) {
  hoverPeek.set(on);
  save("office_hover_peek", on ? "on" : "");
  applyOpacity();
}

export function onWindowHover(now: boolean) {
  inside = now;
  if (untracked(hoverPeek)) applyOpacity();
}

function keepSwitch(which: { set: (on: boolean) => void }, key: string, on: boolean, off = "") {
  which.set(on);
  save(key, on ? "on" : off);
}
export const setBlurAutoStealth = (on: boolean) => keepSwitch(blurAutoStealth, "office_blur_stealth", on);
export const setAudioDisconnectGuard = (on: boolean) => keepSwitch(audioDisconnectGuard, "office_audio_guard", on, "off");
export const setMeetingAutoHide = (on: boolean) => keepSwitch(meetingAutoHide, "office_meeting_hide", on, "off");

export function setIncognito(on: boolean) {
  keepSwitch(incognito, "office_incognito", on);
  say(on ? "不再记录历史和搜索" : "恢复记录历史和搜索");
}

export function setSubtitleOnly(on: boolean) {
  subtitleOnly.set(on);
  say(on ? "只显示字幕，不显示画面" : "已恢复画面");
}

/** For the badge of those who tried it. */
const used = () => save("office_used", "1");

const QUIET = 0.25;
let louder: number | null = null;
export function toggleOfficeMode() {
  const on = !untracked(officeMode);
  officeMode.set(on);
  used();
  // Neither the paler window nor the lower sound is the user's own setting: both come back.
  faded = on;
  if (on && untracked(player.volume) > QUIET) {
    louder = untracked(player.volume);
    player.volume.set(QUIET);
  } else if (!on) {
    if (louder !== null && untracked(player.volume) === QUIET) player.volume.set(louder);
    louder = null;
    if (untracked(clickThrough)) setClickThrough(false);
  }
  applyOpacity();
  say(on ? `办公模式已打开：不记历史、音量不超过 25%${untracked(support).capture ? "、共享屏幕里看不到窗口" : ""}` : "已退出办公模式");
}

// The disguise

/** What comes back with the window. */
let after = { play: false, pip: false };

/** Everything stops, and a screen that looks like work covers the window. */
export function enterDisguise() {
  if (untracked(disguised)) return;
  after = { play: untracked(player.item) !== null && !untracked(player.paused), pip: untracked(player.pip) };
  disguised.set(true);
  pauseAll();
  // The small window would go on showing its picture.
  player.pip.set(false);
  if (untracked(clickThrough)) setClickThrough(false);
  used();
  applyOpacity();
}

export function leaveDisguise() {
  if (!untracked(disguised)) return;
  disguised.set(false);
  applyOpacity();
  if (untracked(player.item) === null) return;
  if (after.pip) player.pip.set(true);
  if (after.play && untracked(player.paused)) player.togglePlay();
}

export const toggleDisguise = () => (untracked(disguised) ? leaveDisguise() : enterDisguise());

/** The system and the window may both hear the same press. */
function once(does: () => void) {
  let at = 0;
  return () => {
    if (Date.now() - at < 150) return;
    at = Date.now();
    does();
  };
}
/** What the keys of `HOTKEYS` do. Under the disguise only the one that leaves it is heard. */
export const ON_HOTKEY: Record<keyof typeof HOTKEYS, () => void> = {
  disguise: once(toggleDisguise),
  office: once(() => untracked(disguised) || toggleOfficeMode()),
  through: once(() => untracked(disguised) || toggleClickThrough()),
};

/** Lets the keys work while other apps are in front, or gives them back. */
export async function setGlobalKeys(on: boolean) {
  const keys = (["disguise", "office", "through"] as const).map((k): [string, () => void] => [HOTKEYS[k], ON_HOTKEY[k]]);
  const giveBack = () => keys.forEach(([key]) => GlobalShortcut.unregister(key));
  if (!on) {
    giveBack();
    globalKeys.set(false);
    save("office_global_keys", "");
    return;
  }
  const took = await Promise.all(keys.map(([key, run]) => GlobalShortcut.register(key, run).catch(() => false)));
  if (took.every(Boolean)) {
    globalKeys.set(true);
    save("office_global_keys", "on");
    return;
  }
  giveBack();
  globalKeys.set(false);
  say(`系统没有给出全局快捷键：${keys.filter((_, i) => !took[i]).map(([key]) => hotkeyName(key)).join("、")} 可能被别的应用占用了`);
}

// The camera

let turn = 0;
async function syncCamera(): Promise<boolean> {
  const [g, f] = [untracked(cameraGestures), untracked(faceGuard)];
  const mine = (turn = Math.max(turn + 1, Date.now()));
  try {
    if (!g && !f) {
      cameraRunning.set(false);
      await api.visionStop(mine);
      return true;
    }
    const state = await api.visionStart(mine, g, f);
    // Another press came while the user was asked.
    if (mine !== turn || state === "taken_back") return false;
    if (state === "on") {
      cameraRunning.set(true);
      return true;
    }
    say(state === "denied" ? "没有摄像头权限：请在系统设置 → 隐私与安全性 → 摄像头里允许 FluxPlay" : "没有找到可以用的摄像头");
  } catch (e) {
    if (mine !== turn) return false;
    say(message(e));
  }
  cameraGestures.set(false);
  faceGuard.set(false);
  cameraRunning.set(false);
  return false;
}

async function setCamera(which: typeof cameraGestures, on: boolean, done: string) {
  if (on && !untracked(support).camera) return say("摄像头手势和防偷看目前只支持 macOS");
  which.set(on);
  if ((await syncCamera()) && on && untracked(which)) say(done);
}
export const setCameraGestures = (on: boolean) => setCamera(cameraGestures, on, "摄像头手势已打开");
export const setFaceGuard = (on: boolean) => setCamera(faceGuard, on, "防偷看已打开：看到第二张脸就换成工作界面");

/** What the system, the camera or the phone tells. */
export function handleVisionEvent(ev: { kind: string; name: string }) {
  if (ev.kind === "audio_route") {
    if (!untracked(audioDisconnectGuard) || untracked(disguised)) return;
    const plays = untracked(() => (player.item() !== null && !player.paused()) || (live.stageOpen() && !live.livePaused()) || audio.playing() || radioPlays() || wallPlays() || speaking() !== "");
    if (!plays) return;
    pauseAll();
    return say("声音要从电脑扬声器放出来了，已经暂停");
  }
  if (ev.kind === "window" && ev.name === "screen_lock") {
    if (untracked(cameraGestures) || untracked(faceGuard)) {
      cameraGestures.set(false);
      faceGuard.set(false);
      void syncCamera();
    }
    // Who listens with the screen locked wants to go on, unless they asked to be hidden.
    if (untracked(blurAutoStealth) || untracked(officeMode)) enterDisguise();
    return;
  }
  if (ev.kind === "remote") {
    if (ev.name === "disguise") enterDisguise();
    else if (ev.name === "office") toggleOfficeMode();
    else if (ev.name === "hide") {
      remoteHides.set(true);
      setDockHidden(true, false);
    } else if (ev.name === "restore") {
      remoteHides.set(false);
      if (untracked(dockHidden)) setDockHidden(false, false);
      if (untracked(clickThrough)) setClickThrough(false);
      if (untracked(officeMode)) toggleOfficeMode();
      leaveDisguise();
    }
    return;
  }
  if (ev.kind === "peek") {
    if (untracked(faceGuard)) enterDisguise();
    return;
  }
  if (ev.kind !== "gesture" || !untracked(cameraGestures)) return;
  if (untracked(disguised)) {
    if (ev.name === "palm") leaveDisguise();
    return;
  }
  const video = untracked(player.item) !== null;
  if (ev.name === "fist") return enterDisguise();
  if (ev.name === "palm" && (video || untracked(audio.track))) {
    if (video) player.togglePlay();
    else audio.toggleAudio();
    return say("手掌：播放或暂停");
  }
  if (!video) return;
  if (ev.name === "swipe_up") (player.step(1), say("上挥：下一个"));
  else if (ev.name === "swipe_down") (player.step(-1), say("下挥：上一个"));
  else if (ev.name === "peace") (player.toggleMute(), say("比耶：静音开关"));
  else if (ev.name === "thumb_up") player.favoriteCurrent();
}

function poll() {
  try {
    const { running, events } = api.visionPoll();
    cameraRunning.set(running);
    for (const ev of events) handleVisionEvent(ev);
  } catch {
    // Asked again at once.
  }
}
