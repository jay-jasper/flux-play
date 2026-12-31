import { signal } from "nsh";
import { api, type Album, type LiveRoom, type MediaItem } from "../bridge/engine";
import { albums, openAlbum, searchAudio } from "../screens/AudioScreen";
import { searchAnime } from "../screens/AnimeScreen";
import { searchLive } from "../screens/LiveScreen";
import { searchSources } from "../screens/SourcesScreen";
import { openSaved, placeOf, sourceName, videoFace } from "../ui/items";
import type { CardFace } from "../ui/kit";
import { count } from "../utils/format";
import { plainName } from "../utils/match";
import { signedIn } from "./accounts";
import { openAnime } from "./anime";
import { PLATFORM_NAMES, go, type Screen } from "./app";
import { lists, searchOn } from "./feeds";
import { favorites, history } from "./library";
import { LIVE_NAMES, openRoom, roomKey } from "./live";
import { createPager, pagers, type Pager } from "./pager";
import { openVideo } from "./player";

/** What is searched everywhere at once; empty for the home page itself. */
export const homeWords = signal("");
export type Kind = "all" | "video" | "show" | "live" | "sound";
/** Which of the results show. */
export const homeKind = signal<Kind>("all");

export interface Card {
  key: string;
  face: CardFace;
  open: () => void;
}

/** One line of the home page: a platform's list, or what the user has. */
export interface Shelf {
  key: string;
  title: string;
  /** Its mark, or else its icon. */
  logo?: string;
  icon?: "history";
  kind: Kind;
  /** A cover's width over its height. */
  ratio: number;
  cards: () => Card[];
  loading: () => boolean;
  error: () => string;
  start: () => void;
  reload: () => void;
  /** Shows the whole list where it is at home. */
  more?: () => void;
}

/** A line shows no more than this; the rest is on the platform's own page. */
const MOST = 16;

function shelf<T>(of: Pick<Shelf, "key" | "title" | "logo" | "icon" | "kind" | "ratio" | "more">, list: Pager<T>, card: (item: T, all: T[]) => Card, sift = (all: T[]) => all): Shelf {
  return {
    ...of,
    cards: () => {
      const all = sift(list.items()).slice(0, MOST);
      return all.map((i) => card(i, all));
    },
    loading: list.loading,
    error: list.error,
    start: list.start,
    reload: list.reload,
  };
}

const PORTRAIT = 0.71;
const WIDE = 16 / 10;

const videoCard = (i: MediaItem, all: MediaItem[]): Card => ({ key: `${i.platform}|${i.id}`, face: videoFace(i), open: () => openVideo(all, all.indexOf(i)) });
const animeCard = (i: MediaItem): Card => ({
  key: `bangumi|${i.id}`,
  face: { title: i.title, line: i.author ? `${i.author} 开播` : "日期未定", cover: i.cover_url, tag: i.tags[0] },
  open: () => openAnime(i.id),
});
const albumCard = (platform: string) => (a: Album): Card => ({
  key: `${platform}|${a.id}`,
  face: { title: a.title, line: [a.author, a.track_count > 0 ? `${a.track_count} 集` : ""].filter(Boolean).join(" · "), cover: a.cover_url, tag: a.is_paid ? "付费" : undefined },
  open: () => openAlbum(platform, a),
});
const roomCard = (r: LiveRoom): Card => ({
  key: roomKey(r),
  face: { title: r.title, line: [LIVE_NAMES[r.sub_platform], r.streamer].filter(Boolean).join(" · "), cover: r.cover_url, tag: r.viewer_count > 0 ? `${count(r.viewer_count)} 热度` : undefined },
  open: () => openRoom(r),
});

/** What the user has, without anything to load. */
const own = (of: Pick<Shelf, "key" | "title" | "more">, cards: () => Card[]): Shelf => ({
  ...of,
  icon: "history",
  kind: "all",
  ratio: WIDE,
  cards,
  loading: () => false,
  error: () => "",
  start: () => undefined,
  reload: () => undefined,
});

// The page itself

const goOn = own({ key: "history", title: "继续观看", more: () => go("history") }, () =>
  history()
    .filter((h) => h.duration_ms > 0 && placeOf(h) !== "已看完")
    .slice(0, MOST)
    .map((h) => ({ key: `${h.platform}|${h.item_id}`, face: { title: h.title || "无标题", line: sourceName(h), cover: h.cover_url, tag: placeOf(h) }, open: () => openSaved(h) })),
);

const feed = (platform: string, title: string, ratio: number): Shelf =>
  shelf({ key: platform, title, logo: platform, kind: "video", ratio, more: () => go(platform as Screen) }, lists(`${platform}\nfeed\n\n`), videoCard);

/** Made anew each time the page opens, as an account may have changed what is listed. */
export function homeShelves(): Shelf[] {
  const day = String(new Date().getDay() || 7);
  return [
    goOn,
    shelf({ key: "bangumi", title: "今天更新的番", logo: "bangumi", kind: "show", ratio: PORTRAIT, more: () => go("anime") }, lists(`bangumi\nfeed\n${day}\n`), animeCard),
    feed("bilibili", "哔哩哔哩热门", WIDE),
    feed("renren", "人人视频推荐", PORTRAIT),
    feed("hongguo", "红果热播榜", PORTRAIT),
    feed("youtube", "YouTube 推荐", WIDE),
    shelf({ key: "podcast", title: "热门播客", logo: "podcast", kind: "sound", ratio: 1, more: () => go("podcast") }, albums("podcast\nfeed\n\n"), albumCard("podcast")),
  ];
}

// The search

/** Rooms on every live site; one site's failure leaves the others. */
const rooms = pagers<LiveRoom>((words) =>
  createPager<LiveRoom>(async () => {
    const asked = await Promise.allSettled(Object.keys(LIVE_NAMES).map((site) => api.liveSearch(site, words, 1)));
    const found = asked.flatMap((a) => (a.status === "fulfilled" ? a.value : []));
    const failed = asked.find((a) => a.status === "rejected");
    if (found.length === 0 && failed && asked.every((a) => a.status === "rejected")) throw failed.reason;
    return { items: found.sort((a, b) => b.viewer_count - a.viewer_count), next: null };
  }, roomKey),
);

const has = (words: string) => {
  const wanted = plainName(words);
  return (title: string) => plainName(title).includes(wanted);
};

/** Some platforms fill up what they find with other things: those go when there is something by that name. */
const named = (words: string) => (all: MediaItem[]) => {
  const right = all.filter((i) => has(words)(i.title));
  return right.length > 0 ? right : all;
};

const sources = signal({ own: false, local: false });
/** Which of the user's own places there are to search. */
export async function askSources() {
  let local = false;
  try {
    local = api.localState().folders.length > 0;
  } catch {
    // Then there is nothing of it to search.
  }
  sources.update((s) => ({ ...s, local }));
  const s = await api.tvSources().catch(() => null);
  if (s) sources.update((old) => ({ ...old, own: s.sites.length > 0 || s.channel_count > 0 || Boolean(s.server) || s.rules.some((r) => !r.off) }));
}

export function foundShelves(words: string): Shelf[] {
  const on = (platform: string, kind: Kind, ratio: number, sift?: (all: MediaItem[]) => MediaItem[]) =>
    shelf({ key: platform, title: PLATFORM_NAMES[platform]!, logo: platform, kind, ratio, more: () => searchOn(platform, words) }, lists(`${platform}\nsearch\n${words}\n`), videoCard, sift);
  const sound = (platform: string) =>
    shelf({ key: platform, title: PLATFORM_NAMES[platform]!, logo: platform, kind: "sound", ratio: 1, more: () => searchAudio(platform, words) }, albums(`${platform}\nfind\n${words}\n`), albumCard(platform));
  const mine = own({ key: "mine", title: "看过和收藏的" }, () => {
    const seen = new Set<string>();
    return [...history(), ...favorites()]
      .filter((e) => has(words)(e.title) && !seen.has(`${e.platform}|${e.item_id}`) && seen.add(`${e.platform}|${e.item_id}`))
      .slice(0, MOST)
      .map((e) => ({ key: `${e.platform}|${e.item_id}`, face: { title: e.title, line: sourceName(e), cover: e.cover_url }, open: () => openSaved(e) }));
  });
  return [
    mine,
    ...(sources().local ? [on("local", "show", WIDE)] : []),
    ...(sources().own
      ? [shelf({ key: "mytv", title: PLATFORM_NAMES.mytv!, logo: "mytv", kind: "show", ratio: PORTRAIT, more: () => searchSources(words) }, lists(`mytv\nsearch\n${words}\n`), videoCard)]
      : []),
    shelf({ key: "bangumi", title: "追番", logo: "bangumi", kind: "show", ratio: PORTRAIT, more: () => searchAnime(words) }, lists(`bangumi\nsearch\n${words}\n`), animeCard, named(words)),
    on("bilibili", "video", WIDE),
    on("renren", "show", PORTRAIT, named(words)),
    on("hongguo", "show", PORTRAIT, named(words)),
    on("youtube", "video", WIDE),
    ...(signedIn("douyin") ? [on("douyin", "video", PORTRAIT)] : []),
    shelf({ key: "live", title: "直播", logo: "mylive", kind: "live", ratio: WIDE, more: () => searchLive(words) }, rooms(words), roomCard),
    sound("ximalaya"),
    sound("podcast"),
  ];
}

/** Those only their own page searches: one press goes there with the words. */
export const pageOnly = () => ["douyin", "tiktok"].filter((p) => p !== "douyin" || !signedIn("douyin"));
