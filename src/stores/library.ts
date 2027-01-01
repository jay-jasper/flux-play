import { signal, untracked } from "nsh";
import {
  api,
  message,
  type DownloadTask,
  type FavoriteEntry,
  type HistoryEntry,
} from "../bridge/engine";
import { say } from "./app";
import { keepHistory } from "./prefs";
import { isIncognito } from "./office";

export const history = signal<HistoryEntry[]>([]);
export const favorites = signal<FavoriteEntry[]>([]);
export const downloads = signal<DownloadTask[]>([]);

export function loadHistory() {
  try {
    history.set(api.history());
  } catch (e) {
    say(message(e));
  }
}

export function record(h: Omit<HistoryEntry, "updated_at_secs">) {
  if (!untracked(keepHistory) || isIncognito()) return;
  try {
    api.recordHistory(h);
    loadHistory();
  } catch {
    // Playing goes on without its history.
  }
}

export function lastSeen(platform: string, id: string): HistoryEntry | undefined {
  return untracked(history).find((h) => h.platform === platform && h.item_id === id);
}

export function removeHistory(h: Pick<HistoryEntry, "platform" | "item_id">) {
  try {
    api.removeHistory(h.platform, h.item_id);
    loadHistory();
  } catch (e) {
    say(message(e));
  }
}

export function clearHistory() {
  try {
    api.clearHistory();
    history.set([]);
  } catch (e) {
    say(message(e));
  }
}

export function loadFavorites() {
  try {
    favorites.set(api.favorites());
  } catch (e) {
    say(message(e));
  }
}

export function isFavorite(platform: string, id: string): boolean {
  return favorites().some((f) => f.platform === platform && f.item_id === id);
}

export function toggleFavorite(f: Omit<FavoriteEntry, "added_at_secs">) {
  try {
    say(api.toggleFavorite(f) ? "已收藏" : "已取消收藏");
    loadFavorites();
  } catch (e) {
    say(message(e));
  }
}

// Downloads: asked for only while one runs.

let polling = false;

export function isActive(t: DownloadTask): boolean {
  return t.status === "queued" || t.status === "downloading";
}

export function loadDownloads() {
  try {
    const before = untracked(downloads);
    const now = api.downloads();
    downloads.set(now);
    for (const t of now) {
      const old = before.find((b) => b.id === t.id);
      if (!old || !isActive(old)) continue;
      if (t.status === "completed") say(`已下载：${t.title}`);
      if (t.status === "failed") say(`下载失败：${t.title}`);
    }
    if (!polling && now.some(isActive)) {
      polling = true;
      setTimeout(() => {
        polling = false;
        loadDownloads();
      }, 700);
    }
  } catch (e) {
    say(message(e));
  }
}

/** Whether it is on the list now. */
export async function download(platform: string, id: string, episode: string, title: string): Promise<boolean> {
  try {
    await api.download(platform, id, episode, title);
    say("已加入下载");
    return true;
  } catch (e) {
    say(message(e));
    return false;
  } finally {
    loadDownloads();
  }
}

export function pauseDownload(id: string) {
  try {
    api.pauseDownload(id);
  } catch (e) {
    say(message(e));
  }
  loadDownloads();
}

/** Goes on with a paused one, or a failed one; one that can't go on stays on the list. */
export async function resumeDownload(id: string) {
  try {
    await api.resumeDownload(id);
  } catch (e) {
    say(message(e));
  }
  loadDownloads();
}

export function cancelDownload(id: string) {
  api.cancelDownload(id);
  loadDownloads();
}

export function removeDownload(id: string) {
  api.removeDownload(id);
  loadDownloads();
}

/** Takes every download that ended off the list; the files stay. A paused one has not ended. */
export function clearDownloads() {
  for (const t of untracked(downloads)) if (!isActive(t) && t.status !== "paused") api.removeDownload(t.id);
  loadDownloads();
}

export async function retryDownload(t: DownloadTask) {
  if (t.status !== "cancelled") return resumeDownload(t.id);
  // Nothing is left of it: it starts anew, and stays on the list where that fails.
  if (await download(t.platform, t.item_id, t.episode_id, t.title)) removeDownload(t.id);
}
