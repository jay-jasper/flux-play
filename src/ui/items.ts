import type { FavoriteEntry, HistoryEntry, MediaItem } from "../bridge/engine";
import { PLATFORM_NAMES } from "../stores/app";
import { openAnime } from "../stores/anime";
import { resumeAlbum } from "../stores/audio";
import { LIVE_NAMES, openRoom } from "../stores/live";
import { openVideo } from "../stores/player";
import { openBook } from "../stores/reader";
import { clock, count } from "../utils/format";
import type { CardFace } from "./kit";

export function videoFace(i: MediaItem): CardFace {
  const facts = [i.author];
  if (i.like_count > 0) facts.push(`${count(i.like_count)} 赞`);
  return {
    title: i.title || "无标题",
    line: facts.filter(Boolean).join(" · "),
    cover: i.cover_url,
    tag: i.duration_secs > 0 ? clock(i.duration_secs) : i.episode_count && i.episode_count > 1 ? `${i.episode_count} 集` : undefined,
  };
}

/** The place in a history entry, in words. */
export function placeOf(h: HistoryEntry): string {
  if (h.duration_ms <= 0) return "";
  if (h.platform === "fanqie") return `第 ${h.position_ms / 1000} / ${h.duration_ms / 1000} 章`;
  if (h.position_ms >= h.duration_ms - 10_000) return "已看完";
  return `${clock(h.position_ms / 1000)} / ${clock(h.duration_ms / 1000)}`;
}

type Saved = Pick<HistoryEntry, "platform" | "item_id" | "title" | "cover_url"> & { author?: string };

/** Opens what the history or favorites hold, each in its own player, where the user left it. */
export function openSaved(e: Saved) {
  const author = e.author ?? "";
  switch (e.platform) {
    case "fanqie":
      void openBook({ id: e.item_id, title: e.title, author, cover_url: e.cover_url, summary: "" });
      return;
    case "ximalaya":
    case "podcast":
      void resumeAlbum({ platform: e.platform, id: e.item_id, title: e.title, author, cover_url: e.cover_url });
      return;
    case "bangumi":
      openAnime(e.item_id);
      return;
    case "mylive": {
      const cut = e.item_id.indexOf(":");
      openRoom({
        sub_platform: e.item_id.slice(0, cut),
        room_id: e.item_id.slice(cut + 1),
        title: e.title,
        streamer: author,
        cover_url: e.cover_url,
      });
      return;
    }
    default:
      openVideo([savedVideo(e, author)], 0);
  }
}

function savedVideo(e: Saved, author: string): MediaItem {
  return {
    id: e.item_id,
    platform: e.platform,
    title: e.title,
    author,
    author_id: "",
    cover_url: e.cover_url,
    duration_secs: 0,
    like_count: 0,
    comment_count: 0,
    tags: [],
    episode_count: null,
  };
}

export function sourceName(e: Pick<FavoriteEntry, "platform" | "item_id">): string {
  if (e.platform === "mylive") return LIVE_NAMES[e.item_id.split(":")[0]!] ?? "直播";
  return PLATFORM_NAMES[e.platform] ?? e.platform;
}

