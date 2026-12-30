import { signal } from "nsh";
import {
  bridge,
  type FavoriteCategoryKey,
  type FavoriteEntry,
  type HistoryEntry,
  type ModeKey,
  type PlatformDescriptor,
  type PlatformKey,
  type PluginState,
} from "../bridge/engine";
import { applyTheme, type ThemeMode } from "./theme";

export interface NavGroup {
  index: number;
  shortcut: string;
  label: string;
  modes: { key: PlatformKey; label: string; badge?: string }[];
}

export const NAV_GROUPS: NavGroup[] = [
  {
    index: 1,
    shortcut: "⌘1",
    label: "短视频",
    modes: [
      { key: "douyin", label: "抖音", badge: "直连" },
      { key: "tiktok", label: "TikTok", badge: "代理" },
    ],
  },
  {
    index: 2,
    shortcut: "⌘2",
    label: "短剧",
    modes: [{ key: "hongguo", label: "红果短剧", badge: "CENC" }],
  },
  {
    index: 3,
    shortcut: "⌘3",
    label: "长视频",
    modes: [
      { key: "bilibili", label: "哔哩哔哩", badge: "弹幕" },
      { key: "youtube", label: "YouTube", badge: "代理" },
    ],
  },
  {
    index: 4,
    shortcut: "⌘4",
    label: "影视",
    modes: [
      { key: "renren", label: "人人视频", badge: "剧集" },
      { key: "mytv", label: "TVBox 影视", badge: "自配" },
    ],
  },
  {
    index: 5,
    shortcut: "⌘5",
    label: "直播",
    modes: [{ key: "mylive", label: "聚合直播", badge: "四端" }],
  },
  {
    index: 6,
    shortcut: "⌘6",
    label: "阅读听书",
    modes: [
      { key: "fanqie", label: "番茄小说", badge: "免费" },
      { key: "ximalaya", label: "喜马拉雅", badge: "后台" },
    ],
  },
];

export type LiveGridLayout = "1x1" | "1x2" | "2x1" | "1+2" | "2x2";
export type VideoViewMode = "gravity" | "immersive";
export type DrawerTab = "playlist" | "comments" | "episodes" | "danmaku";

export interface MiniAudioTrack {
  title: string;
  author: string;
  playing: boolean;
  url: string;
  rate: number;
  sleepMinutes: number;
}

const initialTheme: ThemeMode = bridge.getSetting("theme") === "light" ? "light" : "dark";
const initialProxy = bridge.getSetting("overseas_proxy") ?? "";

export const activeMode = signal<ModeKey>("douyin");
export const themeMode = signal<ThemeMode>(initialTheme);
export const theaterMode = signal<boolean>(false);
export const stealthMode = signal<boolean>(false);
export const shortcutsOpen = signal<boolean>(false);
export const commandPaletteOpen = signal<boolean>(false);
export const platformSwitcherOpen = signal<boolean>(false);
export const loginModalPlatform = signal<PlatformKey | null>(null);
export const toastMessage = signal<string | null>(null);
export const activeSubSection = signal<string>("home");
export const activeLiveSub = signal<"douyu" | "huya" | "bilibili" | "douyin">("douyu");

export const platforms = signal<PlatformDescriptor[]>(bridge.listPlatforms());
export const plugins = signal<PluginState[]>(bridge.listPlugins());
export const overseasProxy = signal<string>(initialProxy);
export const historyList = signal<HistoryEntry[]>(bridge.listHistory("", 50));
export const favoritesList = signal<FavoriteEntry[]>(bridge.listFavorites(""));

// Global playback & stage signals
export const isPlaying = signal<boolean>(true);
export const isMuted = signal<boolean>(false);
export const globalVolume = signal<number>(1.0);
export const globalRate = signal<number>(1.0);
export const globalScaleMode = signal<string>("fit");
export const danmakuEnabled = signal<boolean>(true);
export const videoViewMode = signal<VideoViewMode>("gravity");
export const drawerOpen = signal<boolean>(false);
export const drawerTab = signal<DrawerTab>("playlist");
export const navSignalSeq = signal<{ dir: "next" | "prev"; seq: number }>({ dir: "next", seq: 0 });

export interface PipWindowState {
  title: string;
  platformLabel: string;
  streamUrl: string;
}

// Live & audio signals
export const liveGridLayout = signal<LiveGridLayout>("1x1");
export const activeLiveAudioSlot = signal<number>(0);
export const miniAudio = signal<MiniAudioTrack | null>(null);
export const pipWindow = signal<PipWindowState | null>(null);

export function openPipWindow(state: PipWindowState) {
  pipWindow.set(state);
  showToast(`已弹出独立副窗口：${state.title}`);
}

export function closePipWindow() {
  pipWindow.set(null);
  showToast("已无损收回副窗口至主界面");
}

export const SCALE_PRESETS = ["fit", "fill", "110%", "125%", "150%", "16:9", "9:16"];
export const RATE_PRESETS = [0.75, 1.0, 1.25, 1.5, 2.0];

let toastSeq = 0;

export function showToast(msg: string) {
  toastSeq += 1;
  const current = toastSeq;
  toastMessage.set(msg);
  setTimeout(() => {
    if (toastSeq === current) {
      toastMessage.set(null);
    }
  }, 2400);
}

export function selectMode(mode: ModeKey) {
  activeMode.set(mode);
  activeSubSection.set("home");
  platformSwitcherOpen.set(false);
}

export function activateGroup(groupIndex: number) {
  const group = NAV_GROUPS.find((g) => g.index === groupIndex);
  if (!group) return;
  const current = activeMode();
  const idx = group.modes.findIndex((m) => m.key === current);
  const next = idx >= 0 ? group.modes[(idx + 1) % group.modes.length] : group.modes[0];
  activeMode.set(next.key);
  showToast(`切换模式：${next.label}`);
}

export function toggleTheme() {
  const next: ThemeMode = themeMode() === "dark" ? "light" : "dark";
  themeMode.set(next);
  applyTheme(next);
  bridge.setSetting("theme", next);
  showToast(next === "dark" ? "已切换至纯黑黑洞主题" : "已切换至极净瓷白主题");
}

export function toggleTheaterMode() {
  const next = !theaterMode();
  theaterMode.set(next);
  showToast(next ? "已进入影院沉浸模式 (按 T 退出)" : "已退出影院模式");
}

export function toggleStealthMode() {
  const next = !stealthMode();
  stealthMode.set(next);
  if (next) {
    isPlaying.set(false);
    bridge.pause("main");
  }
}

export function togglePlayGlobal() {
  const next = !isPlaying();
  isPlaying.set(next);
  if (next) {
    bridge.play("main");
  } else {
    bridge.pause("main");
  }
}

export function toggleMuteGlobal() {
  const next = !isMuted();
  isMuted.set(next);
  showToast(next ? "已静音" : "已恢复声音");
}

export function cycleScaleGlobal() {
  const idx = SCALE_PRESETS.indexOf(globalScaleMode());
  const next = SCALE_PRESETS[(idx + 1) % SCALE_PRESETS.length];
  globalScaleMode.set(next);
  bridge.setScaleMode("main", next);
  showToast(`画幅缩放：${next}`);
}

export function cycleRateGlobal() {
  const idx = RATE_PRESETS.indexOf(globalRate());
  const next = RATE_PRESETS[(idx + 1) % RATE_PRESETS.length];
  globalRate.set(next);
  bridge.setRate("main", next);
  showToast(`播放倍速：${next}x`);
}

export function stepFeedItem(dir: "next" | "prev") {
  navSignalSeq.update((s) => ({ dir, seq: s.seq + 1 }));
}

export function refreshLibrary() {
  historyList.set(bridge.listHistory("", 50));
  favoritesList.set(bridge.listFavorites(""));
}

export function recordWatchHistory(
  platform: PlatformKey,
  itemId: string,
  title: string,
  episodeId = "",
  positionMs = 0,
  durationMs = 0,
) {
  bridge.recordHistory(platform, itemId, title, episodeId, positionMs, durationMs);
  historyList.set(bridge.listHistory("", 50));
}

export function clearWatchHistory() {
  bridge.clearHistory();
  historyList.set([]);
  showToast("观看历史已清空");
}

export function toggleFavoriteItem(
  category: FavoriteCategoryKey,
  platform: PlatformKey,
  itemId: string,
  title: string,
  author = "",
) {
  const res = bridge.toggleFavorite(category, platform, itemId, title, author);
  if (res.ok) {
    favoritesList.set(bridge.listFavorites(""));
    showToast(res.data.favorited ? `已收藏：${title}` : `已取消收藏：${title}`);
  }
}

export function togglePlugin(id: string, enabled: boolean) {
  const res = bridge.setPluginEnabled(id, enabled);
  if (res.ok) {
    plugins.set(bridge.listPlugins());
    showToast(enabled ? `插件 ${id} 已启用` : `插件 ${id} 已停用`);
  }
}

export function updateOverseasProxy(url: string) {
  const res = bridge.setOverseasProxy(url);
  if (res.ok) {
    overseasProxy.set(url);
    showToast(url ? `海外代理已更新：${url}` : "海外代理已清空");
  } else {
    showToast(`代理配置失败：${res.error}`);
  }
}
