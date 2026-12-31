import { setColorScheme, signal, untracked } from "nsh";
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

export function save(key: string, value: string) {
  try {
    api.setSetting(`ui_${key}`, value);
  } catch {
    // The app works on with the value it has.
  }
}

export function saved(key: string): string {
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

export function restoreApp() {
  const start = saved("start");
  if (start in SCREEN_TITLES) startScreen.set(start as Screen);
  if (start === LAST) startScreen.set(LAST);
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

/** The window is as a phone's screen, over the others. */
export const phone = signal(false);
export const MIN_SIZE = { width: 900, height: 600 };
let before: WindowPlacement | null = null;

export function togglePhone() {
  const w = mainWindow();
  if (!w) return;
  if (untracked(phone)) return leavePhone();
  before = untracked(() => w.state())?.placement ?? null;
  const at = untracked(() => w.state())?.bounds;
  phone.set(true);
  w.set({ minSize: { width: 320, height: 560 }, level: "floating" });
  const height = Math.max(640, Math.min(860, at?.size.height ?? 800));
  const width = Math.round((height * 9) / 16);
  const x = at ? at.origin.x + (at.size.width - width) / 2 : undefined;
  w.setBounds({ size: { width, height }, ...(x === undefined ? {} : { origin: { x } }), animated: true });
}

export function leavePhone() {
  if (!untracked(phone)) return;
  phone.set(false);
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
