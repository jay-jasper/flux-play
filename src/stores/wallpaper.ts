import { signal, untracked } from "nsh";
import { api, message, type WallpaperItem } from "../bridge/engine";
import { save, saved, say } from "./app";

/** The wallpapers that were kept or imported, and the desktop's picture changing by itself. */

function read<T>(key: string): T[] {
  try {
    const all: unknown = JSON.parse(saved(key) || "[]");
    return Array.isArray(all) ? (all as T[]) : [];
  } catch {
    return [];
  }
}

const KEPT = "waifu_wallpapers_fav_v1";
const LOCAL = "wallpaper_local_v1";
export const favs = signal<WallpaperItem[]>([]);
/** Pictures of this computer, by their paths. */
export const localWalls = signal<string[]>([]);
/** The displays, `-1` for all. */
export const monitors = signal<{ index: number; name: string }[]>([{ index: -1, name: "所有显示器" }]);
export const targetMonitor = signal(-1);
/** After how many minutes the picture changes; 0 for never. */
export const rotateMins = signal(0);
export const applying = signal(false);
/** When it changed last, also before the app was started. */
let changedAt = 0;
let failed = "";

export function toggleFav(w: WallpaperItem) {
  const had = untracked(favs).some((x) => x.id === w.id);
  favs.update((all) => (had ? all.filter((x) => x.id !== w.id) : [w, ...all]));
  save(KEPT, JSON.stringify(untracked(favs)));
  say(had ? "已取消收藏" : "已收藏");
}

export function importWalls(paths: string[]) {
  localWalls.update((all) => [...new Set([...all, ...paths])]);
  save(LOCAL, JSON.stringify(untracked(localWalls)));
}

export function forgetWalls() {
  localWalls.set([]);
  save(LOCAL, "");
}

export async function loadMonitors() {
  try {
    monitors.set(await api.listDesktopMonitors());
    // The one that was chosen may be gone.
    if (!untracked(monitors).some((m) => m.index === untracked(targetMonitor))) targetMonitor.set(-1);
  } catch {
    // All of them can be chosen still.
  }
}

/** Sets the desktop's picture and says what came of it. */
export async function applyWallpaper(urlOrPath: string, name: string) {
  if (untracked(applying)) return;
  applying.set(true);
  try {
    await api.setDesktopWallpaper(urlOrPath, name, untracked(targetMonitor));
    changed();
    say(`已设为${untracked(monitors).find((m) => m.index === untracked(targetMonitor))?.name ?? ""}的壁纸`);
  } catch (e) {
    say(`壁纸没有设置成功：${message(e)}`);
  } finally {
    applying.set(false);
  }
}

function changed() {
  changedAt = Date.now();
  save("wallpaper_changed_at", String(changedAt));
}

export function chooseTarget(index: number) {
  targetMonitor.set(index);
  save("wallpaper_monitor", String(index));
}

const pool = () => [...untracked(favs).map((f) => ({ url: f.url, name: f.id })), ...untracked(localWalls).map((url) => ({ url, name: "local" }))];
let last = "";
export function pickWall() {
  const all = pool();
  const others = all.filter((p) => p.url !== last);
  const from = others.length > 0 ? others : all;
  const pick = from[Math.floor(Math.random() * from.length)];
  last = pick?.url ?? "";
  return pick;
}

export function setRotate(mins: number) {
  rotateMins.set(mins);
  save("wallpaper_rotate_mins", mins ? String(mins) : "");
  // From now on, not from the last time.
  changed();
  if (!mins) return say("不再自动换壁纸");
  say(pool().length > 0 ? `每 ${mins} 分钟换一张，应用开着时有效` : `每 ${mins} 分钟换一张；先收藏或导入几张壁纸`);
}

/** Changes the picture when its time is over. */
export async function rotateIfDue() {
  const mins = untracked(rotateMins);
  if (mins <= 0 || Date.now() - changedAt < mins * 60_000) return;
  const pick = pickWall();
  if (!pick) return;
  // Also when it fails: not again every minute.
  changed();
  try {
    await api.setDesktopWallpaper(pick.url, pick.name, untracked(targetMonitor));
    failed = "";
  } catch (e) {
    if (message(e) !== failed) say(`自动换壁纸没有成功：${message(e)}`);
    failed = message(e);
  }
}

let timer: ReturnType<typeof setInterval> | undefined;
/** Goes on as it was when the app was closed. */
export function restoreWallpapers() {
  favs.set(read<WallpaperItem>(KEPT));
  localWalls.set(read<string>(LOCAL));
  const mins = Number(saved("wallpaper_rotate_mins"));
  rotateMins.set(mins > 0 ? mins : 0);
  const to = Number(saved("wallpaper_monitor") || "-1");
  targetMonitor.set(Number.isInteger(to) ? to : -1);
  changedAt = Number(saved("wallpaper_changed_at")) || 0;
  timer ??= setInterval(() => void rotateIfDue(), 60_000);
}
