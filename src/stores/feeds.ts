import { signal, untracked } from "nsh";
import { api, type MediaItem } from "../bridge/engine";
import type { Choice } from "../ui/kit";
import { signedIn } from "./accounts";
import { go, screen, type Screen } from "./app";
import { authors } from "./browse";
import { chosenIn, forgetFilters } from "./filters";
import { createPager, pagers, type Pager } from "./pager";
import * as player from "./player";
import { playFirst } from "./prefs";

/** The platforms' lists, and going straight from one into its first video. */

const CHANNELS: Record<string, Choice[]> = {
  bilibili: [
    { value: "", title: "热门" },
    { value: "recommend", title: "推荐" },
    { value: "rank", title: "排行榜" },
    { value: "weekly", title: "每周必看" },
    { value: "precious", title: "入站必刷" },
    { value: "zone", title: "分区" },
    { value: "pgc:1", title: "番剧" },
    { value: "pgc:4", title: "国创" },
    { value: "pgc:2", title: "电影" },
    { value: "pgc:5", title: "电视剧" },
    { value: "pgc:3", title: "纪录片" },
    { value: "pgc:7", title: "综艺" },
  ],
  douyin: [
    { value: "", title: "推荐" },
    { value: "hot", title: "热点" },
    { value: "300204", title: "美食" },
    { value: "300205", title: "游戏" },
    { value: "300206", title: "二次元" },
    { value: "300207", title: "体育" },
    { value: "300209", title: "音乐" },
    { value: "300213", title: "知识" },
    { value: "300215", title: "影视" },
    { value: "300216", title: "生活" },
    { value: "300218", title: "汽车" },
    { value: "300219", title: "三农" },
    { value: "300220", title: "萌宠" },
    { value: "300221", title: "旅游" },
  ],
  renren: [
    { value: "", title: "热播" },
    { value: "TV", title: "剧集" },
    { value: "TV:美国", title: "美剧" },
    { value: "TV:韩国", title: "韩剧" },
    { value: "TV:日本", title: "日剧" },
    { value: "TV:英国", title: "英剧" },
    { value: "TV:泰国", title: "泰剧" },
    { value: "MOVIE", title: "电影" },
    { value: "COMIC", title: "动漫" },
    { value: "PLAYLET", title: "短剧" },
    { value: "VARIETY", title: "综艺" },
    { value: "DOCUMENTARY", title: "纪录片" },
  ],
  hongguo: [
    { value: "", title: "热播榜" },
    { value: "rank/new-drama", title: "新剧榜" },
    { value: "rank/must-watch-drama", title: "必看榜" },
    { value: "rank/prestige-drama", title: "臻果榜" },
    { value: "rank/hot-search-drama", title: "热搜榜" },
    { value: "rank/followed-drama", title: "收藏榜" },
    { value: "category/real-drama", title: "真人剧" },
    { value: "category/comic-drama", title: "漫剧" },
    { value: "category/ai-drama", title: "AI 剧" },
  ],
  tiktok: [
    { value: "", title: "全部" },
    { value: "119", title: "唱歌跳舞" },
    { value: "104", title: "搞笑" },
    { value: "112", title: "体育" },
    { value: "100", title: "动漫" },
    { value: "103", title: "游戏" },
    { value: "111", title: "美食" },
    { value: "113", title: "动物" },
    { value: "105", title: "日常" },
    { value: "102", title: "美妆" },
    { value: "118", title: "科技" },
    { value: "116", title: "教育" },
    { value: "115", title: "汽车" },
    { value: "108", title: "影视" },
    { value: "109", title: "穿搭" },
  ],
  youtube: [
    { value: "", title: "推荐" },
    { value: "official", title: "正版动画" },
    { value: "UC-9-kyTW8ZkZNDHQJ6FgpwQ", title: "音乐" },
    { value: "UCYfdidRxbB8Qhf0Nx7ioOYw", title: "新闻" },
    { value: "UCtFRv9O2AHqOZjjynzrv-xg", title: "课程" },
    { value: "UCEgdi0XIXXZ-qJOFPf4JSKw", title: "体育" },
    { value: "UC4R8DWoMoI7CAwX8_LjQHig", title: "直播" },
  ],
};

/** What an account adds, after the first one or two. */
const MINE: Record<string, Choice[]> = {
  bilibili: [
    { value: "my:follow", title: "关注" },
    { value: "my:later", title: "稍后再看" },
    { value: "my:watched", title: "看过的" },
    { value: "my:folder", title: "收藏夹" },
  ],
  douyin: [{ value: "my:follow", title: "关注" }],
  renren: [
    { value: "my:follow", title: "追剧" },
    { value: "my:watched", title: "看过的" },
  ],
};

export function channelsOf(platform: string): Choice[] {
  const all = CHANNELS[platform] ?? [];
  const mine = MINE[platform];
  if (!mine || !signedIn(platform)) return all;
  const at = platform === "bilibili" ? 2 : 1;
  return [...all.slice(0, at), ...mine, ...all.slice(at)];
}

function pageOf(p: { items: MediaItem[]; has_more: boolean; next_cursor: string | null }) {
  return { items: p.items, next: p.has_more ? p.next_cursor : null };
}

// `platform`, kind, the channel, author or searched words, then the chosen filters.
const kept = pagers<MediaItem>((key) => {
  const [platform, kind, what, chosen] = key.split("\n") as [string, string, string, string];
  return createPager<MediaItem>(async (cursor) => {
    if (kind === "author") {
      const page = pageOf(await api.author(platform, what, cursor));
      // Their own page does not repeat who made them.
      const name = untracked(authors)[platform]?.name ?? "";
      return { ...page, items: page.items.map((i) => (i.author ? i : { ...i, author: name })) };
    }
    const ask = kind === "search" ? api.search : api.feed;
    return pageOf(await ask(platform, what, chosen, cursor));
  }, (i) => i.id);
});

/** Counts the sign-ins and sign-outs: another account sees other lists. */
const eras = signal<Record<string, number>>({});
export const lists = (key: string) => kept(`${key}\n${eras()[key.slice(0, key.indexOf("\n"))] ?? 0}`);

export const channel = signal<Record<string, string>>({});
export const query = signal<Record<string, string>>({});
/** The platforms that open as on a phone: playing. */
export const PLAYS_FIRST = new Set(["douyin", "tiktok"]);

const homes = new Set<Pager<MediaItem>>();

/** What the platform shows in the chosen channel. */
export function homeOf(platform: string): Pager<MediaItem> {
  const at = channel()[platform] ?? "";
  const list = lists(`${platform}\nfeed\n${at}\n${chosenIn(`${platform}\n${at}`)}`);
  homes.add(list);
  return list;
}

/** What plays came from a channel, not a search, an author or the history. */
export const atHome = () => {
  const from = player.source();
  return from !== null && homes.has(from) && channelsOf(player.item()?.platform ?? "").length > 0;
};

/** The platform whose list plays as soon as it is there. */
export const entering = signal("");

export function enter(platform: string) {
  entering.set(PLAYS_FIRST.has(platform) ? platform : "");
}

/** The user went to a platform. */
export function enterIfWanted(platform: string) {
  const idle = !untracked(player.item) && !untracked(query)[platform] && !untracked(authors)[platform];
  enter(idle && untracked(playFirst) ? platform : "");
}

/** Plays the list that was waited for, from where the user left it. The platform's screen calls it as its list changes. */
export function playEntered(platform: string) {
  if (entering() !== platform || screen() !== platform) return;
  const list = homeOf(platform);
  const items = list.items();
  if (items.length === 0) {
    if (list.error() || !list.loading()) entering.set("");
    return;
  }
  untracked(() => {
    entering.set("");
    const last = player.lastIn(list);
    player.openVideo(items, Math.max(0, items.findIndex((i) => i.id === last)), { from: list });
  });
}

export function pickChannel(platform: string, to: string) {
  const same = (untracked(channel)[platform] ?? "") === to;
  channel.update((all) => ({ ...all, [platform]: to }));
  const list = untracked(() => homeOf(platform));
  if (same) list.reload();
  else list.start();
  enter(platform);
}

/** What a platform listed is no longer so. */
export function forgetLists(platform: string) {
  eras.update((all) => ({ ...all, [platform]: (all[platform] ?? 0) + 1 }));
}

/** Searches on a platform's own screen. */
export function searchOn(platform: string, words: string) {
  authors.update((all) => ({ ...all, [platform]: null }));
  query.update((all) => ({ ...all, [platform]: words }));
  go(platform as Screen);
}

/** The user signed in to a platform or out of it. */
export function accountChanged(platform: string) {
  if (!untracked(() => signedIn(platform)) && untracked(channel)[platform]?.startsWith("my:")) {
    channel.update((all) => ({ ...all, [platform]: "" }));
  }
  forgetFilters(platform);
  forgetLists(platform);
}
