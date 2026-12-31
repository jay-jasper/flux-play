import { signal, untracked } from "nsh";
import type { MediaItem } from "../bridge/engine";
import { save, saved, say } from "./app";
import { openVideo } from "./player";

export interface CustomPlaylist {
  id: string;
  name: string;
  items: MediaItem[];
  createdAt: number;
}

const KEY = "custom_playlists_v1";

function load(): CustomPlaylist[] {
  try {
    const parsed = JSON.parse(saved(KEY) || "[]");
    return Array.isArray(parsed) ? (parsed as CustomPlaylist[]) : [];
  } catch {
    return [];
  }
}

export const playlists = signal<CustomPlaylist[]>([]);

export function restorePlaylists() {
  playlists.set(load());
}

function persist(next: CustomPlaylist[]) {
  playlists.set(next);
  save(KEY, JSON.stringify(next));
}

export function createPlaylist(name: string) {
  const clean = name.trim();
  if (!clean) return;
  const next: CustomPlaylist = {
    id: `pl_${Date.now()}`,
    name: clean,
    items: [],
    createdAt: Date.now(),
  };
  persist([next, ...untracked(playlists)]);
  say(`已创建片单「${clean}」`);
}

export function deletePlaylist(id: string) {
  persist(untracked(playlists).filter((p) => p.id !== id));
  say("已删除片单");
}

export function addToPlaylist(playlistId: string, item: MediaItem) {
  const list = untracked(playlists);
  const next = list.map((p) => {
    if (p.id !== playlistId) return p;
    if (p.items.some((x) => x.platform === item.platform && x.id === item.id)) return p;
    return { ...p, items: [...p.items, item] };
  });
  persist(next);
  const target = list.find((p) => p.id === playlistId);
  say(`已加入片单「${target?.name ?? ""}」`);
}

export function removeFromPlaylist(playlistId: string, item: MediaItem) {
  persist(
    untracked(playlists).map((p) =>
      p.id === playlistId
        ? { ...p, items: p.items.filter((x) => !(x.platform === item.platform && x.id === item.id)) }
        : p,
    ),
  );
}

export function playPlaylist(pl: CustomPlaylist, startIdx = 0) {
  if (!pl.items.length) return say("该片单还没有视频");
  openVideo(pl.items, startIdx);
}
