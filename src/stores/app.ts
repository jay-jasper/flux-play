import { computed, setColorScheme, signal, untracked } from "nsh";
import { Window, type WindowPlacement } from "nsh/desktop";
import { api } from "../bridge/engine";
import { pauseAll } from "./sound";

export type Screen =
  | "home"
  | "douyin"
  | "bilibili"
  | "live"
  | "sources"
  | "novel"
  | "audio"
  | "history"
  | "favorites"
  | "downloads"
  | "settings"
  | "hongguo"
  | "renren"
  | "tiktok"
  | "youtube"
  | "anime"
  | "study"
  | "wallpaper"
  | "plaza"
  | "podcast"
  | "local";

export const SCREEN_TITLES: Record<Screen, string> = {
  home: "首页",
  douyin: "抖音",
  bilibili: "哔哩哔哩",
  live: "直播",
  sources: "我的片源",
  novel: "番茄小说",
  audio: "喜马拉雅",
  history: "历史",
  favorites: "收藏",
  downloads: "下载",
  settings: "设置",
  hongguo: "红果短剧",
  renren: "人人视频",
  tiktok: "TikTok",
  youtube: "YouTube",
  anime: "追番",
  study: "AI 学习",
  wallpaper: "壁纸工坊",
  plaza: "娱乐广场",
  podcast: "播客",
  local: "本地视频",
};

export const PLATFORM_NAMES: Record<string, string> = {
  douyin: "抖音",
  bilibili: "哔哩哔哩",
  mylive: "直播",
  mytv: "我的片源",
  fanqie: "番茄小说",
  ximalaya: "喜马拉雅",
  hongguo: "红果短剧",
  renren: "人人视频",
  tiktok: "TikTok",
  youtube: "YouTube",
  bangumi: "番组计划",
  podcast: "播客",
  local: "本地视频",
};

export const screen = signal<Screen>("home");
export const shortcutsOpen = signal(false);

let heard: ((to: Screen) => void) | null = null;
/** Hears where the user goes, also to where they are. */
export function onGo(listener: (to: Screen) => void) {
  heard = listener;
}

export function go(to: Screen) {
  screen.set(to);
  heard?.(to);
  save("screen", to);
}

// Messages

export interface Toast {
  id: number;
  text: string;
}
export const toast = signal<Toast | null>(null);
let toasts = 0;

export function say(text: string) {
  const id = ++toasts;
  toast.set({ id, text });
  setTimeout(() => {
    if (toast()?.id === id) toast.set(null);
  }, 3500);
}

// Settings the interface keeps

/** What is saved once it rests, by its key. */
const resting = new Map<string, { value: string; timer: ReturnType<typeof setTimeout> }>();

export function save(key: string, value: string) {
  clearTimeout(resting.get(key)?.timer);
  resting.delete(key);
  try {
    api.setSetting(`ui_${key}`, value);
  } catch {
    // The app works on with the value it has.
  }
}

/** As `save`, for what changes with every letter typed or while a key is held: each save writes all there is. */
export function saveSoon(key: string, value: string) {
  clearTimeout(resting.get(key)?.timer);
  resting.set(key, { value, timer: setTimeout(() => save(key, value), 400) });
}

export function saved(key: string): string {
  const rests = resting.get(key);
  if (rests) return rests.value;
  try {
    return api.getSetting(`ui_${key}`);
  } catch {
    return "";
  }
}

export type Appearance = "system" | "light" | "dark";
export const appearance = signal<Appearance>("system");

export function setAppearance(to: Appearance) {
  appearance.set(to);
  setColorScheme(to);
  save("appearance", to);
}

export function restoreLook() {
  const look = saved("appearance");
  if (look !== "light" && look !== "dark" && look !== "system") return;
  appearance.set(look);
  setColorScheme(look);
}

export function restoreStart() {
  const start = saved("start");
  startScreen.set(start === LAST ? LAST : start in SCREEN_TITLES ? (start as Screen) : "home");
}

export function restoreApp() {
  restoreStart();
  const start = saved("start");
  const last = start === LAST ? saved("screen") : start;
  if (last in SCREEN_TITLES) screen.set(last as Screen);
}

/** The app opens where the user left. */
export const LAST = "last";
/** The screen the app opens with. */
export const startScreen = signal<Screen | typeof LAST>("home");

export function setStartScreen(to: Screen | typeof LAST) {
  startScreen.set(to);
  save("start", to);
}

/** The app's own window, for what runs outside a render, where `currentWindow` throws. */
export const mainWindow = () => Window.get("main");

/** How the window is held: as a phone upright or on its side, or as any other window. */
export type Held = "" | "upright" | "lying";
const held = signal<Held>("");
/** The window is as a phone's screen. */
export const phone = computed(() => held() !== "");
/** As a phone on its side. */
export const lying = computed(() => held() === "lying");
/** It stays over the other apps' windows then: only where the user asked for it. */
export const phoneOnTop = signal(false);

export function setPhoneOnTop(on: boolean) {
  phoneOnTop.set(on);
  save("phone_on_top", on ? "on" : "off");
  if (untracked(phone)) mainWindow()?.set({ level: on ? "floating" : "normal" });
}

export const MIN_SIZE = { width: 900, height: 600 };
/** What the window was before it became a phone. */
let before: WindowPlacement | null = null;
/** How it was held before it was laid on its side. */
let stood: Held = "";

interface Rect {
  origin: { x: number; y: number };
  size: { width: number; height: number };
}
/** A phone's screen around the middle of `at`, its long side as `at` is high, all of it within `area`. */
export function phoneRect(at: Rect, to: "upright" | "lying", turned: boolean, area?: Rect): Rect {
  const fits = area ? (to === "upright" ? area.size.height : area.size.width) : Infinity;
  const long = Math.min(fits, Math.max(640, Math.min(860, turned ? Math.max(at.size.width, at.size.height) : at.size.height)));
  const short = Math.round((long * 9) / 16);
  const size = to === "upright" ? { width: short, height: long } : { width: long, height: short };
  const within = (v: number, from: number, room: number, own: number) => Math.round(Math.max(from, Math.min(v, from + room - own)));
  const x = at.origin.x + (at.size.width - size.width) / 2;
  const y = at.origin.y + (at.size.height - size.height) / 2;
  return {
    size,
    origin: area ? { x: within(x, area.origin.x, area.size.width, size.width), y: within(y, area.origin.y, area.size.height, size.height) } : { x: Math.round(x), y: Math.round(y) },
  };
}

function hold(to: "upright" | "lying") {
  const w = mainWindow();
  if (!w) return;
  const state = untracked(() => w.state());
  const turned = untracked(phone);
  if (!turned) {
    before = state?.placement ?? null;
    phoneOnTop.set(saved("phone_on_top") === "on");
  }
  held.set(to);
  w.set({ minSize: to === "upright" ? { width: 320, height: 560 } : { width: 560, height: 320 }, level: untracked(phoneOnTop) ? "floating" : "normal" });
  const at = state?.bounds;
  if (!at) return;
  w.setBounds({ ...phoneRect(at, to, turned, state.display?.visibleBounds), animated: true });
}

export function togglePhone() {
  if (untracked(phone)) leavePhone();
  else hold("upright");
}

/** Lays the phone on its side for a wide picture; again, and it is held as before. */
export function toggleLying() {
  if (!untracked(lying)) {
    stood = untracked(held);
    hold("lying");
  } else if (stood === "upright") hold("upright");
  else leavePhone();
}

export function leavePhone() {
  if (!untracked(phone)) return;
  held.set("");
  const w = mainWindow();
  w?.set({ minSize: MIN_SIZE, level: "normal" });
  if (before) w?.setPlacement(before);
  before = null;
}

/** The boss key: everything falls silent and the window goes away. */
export function hideNow() {
  pauseAll();
  mainWindow()?.minimize();
}
