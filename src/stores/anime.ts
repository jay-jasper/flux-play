import { computed, signal, untracked } from "nsh";
import { api, message, type DanmakuItem, type Episode, type MediaDetail, type MediaItem, type Place } from "../bridge/engine";
import { alsoNamed, matches, partOf, seasonOf } from "../utils/match";
import { PLATFORM_NAMES, go, save, saved, say } from "./app";
import { agreed, isTorrent, withBt } from "./bt";
import { searchPlaces } from "./sites";
import { downloads, favorites, loadDownloads } from "./library";
import { scrobbleEpisode } from "./tracker";
import { episodeId, item, openVideo, position, setCompanion } from "./player";

/** The anime whose page is open; empty for the list. */
export const animeId = signal("");
export const about = signal<MediaDetail | null>(null);
export const parts = signal<Episode[]>([]);
export const failed = signal("");

/** Somewhere in the app that has the whole of it. */
export interface Source {
  key: string;
  platform: string;
  /** Who offers it. */
  name: string;
  item: MediaItem;
  /** Known by its id, not found by its name. */
  exact: boolean;
  state: "checking" | "ok" | "bad";
  /** Why it does not play. */
  why: string;
  /** Its own web page plays it, inside the player. */
  page: boolean;
  /** It is loaded by BitTorrent, which others get a part of. */
  torrent: boolean;
  /** Response time in ms for the last successful check; used to rank fast sources first. */
  latencyMs?: number;
  parts: Episode[];
}
export const sources = signal<Source[]>([]);
/** Those known to have it, whose page alone plays it. */
const known = signal<Place[]>([]);
const calledAs = signal<string[]>([]);
/** Licensed sites that only their own page plays; the user's chosen ones, to search, come last. */
export const links = computed(() => [...known(), ...searchPlaces(calledAs(), known())]);
/** Videos about it by anyone. */
export const fans = signal<MediaItem[]>([]);
/** The searches still under way. */
export const looking = signal(0);
/** The source the user picked for this one. */
export const picked = signal("");

/** Persisted reliability + latency metrics per source name, so fast reliable rules rank higher. */
const PERF_KEY = "anime_source_perf";
interface SourcePerf { ok: number; bad: number; ms: number }
let perfCache: Record<string, SourcePerf> | null = null;
function readPerf(): Record<string, SourcePerf> {
  if (perfCache) return perfCache;
  try {
    perfCache = JSON.parse(saved(PERF_KEY) || "{}") as Record<string, SourcePerf>;
  } catch {
    perfCache = {};
  }
  return perfCache;
}
function recordPerf(name: string, ok: boolean, ms: number) {
  const all = readPerf();
  const prev = all[name] ?? { ok: 0, bad: 0, ms: 0 };
  const next: SourcePerf = {
    ok: prev.ok + (ok ? 1 : 0),
    bad: prev.bad + (ok ? 0 : 1),
    ms: ok ? (prev.ms > 0 ? Math.round(prev.ms * 0.6 + ms * 0.4) : ms) : prev.ms,
  };
  all[name] = next;
  save(PERF_KEY, JSON.stringify(all));
}
function perfScore(s: Source): number {
  const p = readPerf()[s.name];
  const ms = s.latencyMs ?? p?.ms ?? 3000;
  const rate = p && p.ok + p.bad > 0 ? p.ok / (p.ok + p.bad) : 0.7;
  // Lower score is better: prioritize high reliability and low latency.
  return Math.round((1 - rate) * 10_000 + Math.min(ms, 15_000));
}

/** Those that last come first: one's own, then official ones. */
const ORDER = ["local", "server", "bilibili", "youtube", "renren", "mytv"];
const rankOf = (s: Source) => ORDER.indexOf(s.item.id.startsWith("jf:") ? "server" : s.platform);
const STATES = { ok: 0, checking: 1, bad: 2 };
/** What the app plays from a server, then what a page plays; a torrent, which gives to others, is not taken unasked before them. */
const wayOf = (s: Source) => (s.torrent ? 2 : s.page ? 1 : 0);
/** Those that play first, ranked by picked, how they play, platform priority, reliability & latency. */
export const ranked = computed(() =>
  [...sources()].sort(
    (a, b) =>
      STATES[a.state] - STATES[b.state] ||
      Number(b.key === picked()) - Number(a.key === picked()) ||
      wayOf(a) - wayOf(b) ||
      rankOf(a) - rankOf(b) ||
      Number(b.exact) - Number(a.exact) ||
      perfScore(a) - perfScore(b),
  ),
);
const siteKey = (p: Place) => `site|${p.site}`;
const sitePicked = () => links().find((l) => siteKey(l) === picked());
/** What plays when nothing else is asked for: what the user picked, if it plays. */
export const best = computed(() => (sitePicked() ? undefined : ranked().find((s) => s.state === "ok")));

// Sites that only play in their own page, which opens in the app.

/** The site that is used: the one picked, or the first when nothing else plays. */
export const usedSite = computed(() => sitePicked() ?? (!best() && looking() === 0 && sources().every((s) => s.state === "bad") ? links()[0] : undefined));
/** The site whose page is open over the window. */
export const site = signal<{ place: Place; title: string; n: number; hint?: string } | null>(null);
/** Opens a page that is not of an anime; `hint` says what to do there. */
export const openPage = (page: Pick<Place, "site" | "name" | "url">, title: string, hint: string) =>
  site.set({ place: { ...page, regions: [], platform: "", item_id: "" }, title, n: 1, hint });
export const closeSite = () => site.set(null);
export function openSite(place: Place, n: number) {
  site.set({ place, title: untracked(about)?.item.title ?? "", n });
  setSeen(untracked(animeId), { n, done: false });
}

/** What the user picked for each anime. */
const PICKS = "anime_sources";
function readPicks(): Record<string, string> {
  try {
    return JSON.parse(saved(PICKS) || "{}") as Record<string, string>;
  } catch {
    return {};
  }
}
/** Uses a source from now on; the one in use again leaves it to the app. */
export function choose(key: string) {
  const to = untracked(picked) === key ? "" : key;
  picked.set(to);
  const { [untracked(animeId)]: _, ...others } = readPicks();
  const all = Object.entries(others);
  if (to) all.push([untracked(animeId), to]);
  save(PICKS, JSON.stringify(Object.fromEntries(all.slice(-400))));
}
export const chooseSite = (p: Place) => choose(siteKey(p));

/** Found by a rule the user added. */
const isRuled = (i: MediaItem) => i.id.startsWith("rule:");
const isSeries = (i: MediaItem) =>
  i.platform === "bilibili" ? i.id.startsWith("ss") : i.platform === "youtube" ? i.id.startsWith("pl:") : true;

// How far the user is

interface Seen {
  n: number;
  done: boolean;
}
const SEEN = "anime_seen";
export const seen = signal<Record<string, Seen>>({});

export function restoreAnime() {
  try {
    seen.set(JSON.parse(saved(SEEN) || "{}") as Record<string, Seen>);
  } catch {
    seen.set({});
  }
}

function setSeen(id: string, to: Seen) {
  const now = untracked(seen)[id];
  if (now?.n === to.n && now.done === to.done) return;
  // The latest last: the oldest are dropped.
  const { [id]: _, ...others } = untracked(seen);
  seen.set(Object.fromEntries([...Object.entries(others), [id, to]].slice(-400)));
  save(SEEN, JSON.stringify(untracked(seen)));
}

const dayNow = () => new Date(Date.now() - new Date().getTimezoneOffset() * 60_000).toISOString().slice(0, 10);
const DATED = /^(\d{4}-\d{2}-\d{2})\s*(.*)$/s;
/** An episode's day and name, and whether it is still to come. */
export function dated(e: Episode): { date: string; name: string; later: boolean } {
  const [, date = "", name = e.title] = DATED.exec(e.title) ?? [];
  return { date, name, later: date > dayNow() };
}
const airedOf = (all: Episode[]) => all.filter((e) => !dated(e).later && dated(e).date).at(-1)?.index ?? 0;

/** The episode to go on with. */
export const nextPart = computed(() => {
  const all = parts();
  const at = seen()[animeId()];
  if (!at) return all[0]?.index ?? 1;
  const after = all.find((e) => e.index > at.n && !dated(e).later);
  return at.done && after ? after.index : at.n;
});

/** The last episode that aired, of those the user follows. */
export const aired = signal<Record<string, number>>({});

/** Looks for new episodes of what the user follows. */
export async function askNews(notify = false) {
  const followed = untracked(favorites).filter((f) => f.platform === "bangumi");
  const ids = followed.filter((f) => notify || !(f.item_id in untracked(aired))).map((f) => f.item_id);
  const next = async (): Promise<void> => {
    const id = ids.shift();
    if (!id) return;
    const prev = untracked(aired)[id] ?? 0;
    const all = await api.episodes("bangumi", id).catch(() => null);
    if (all) {
      const latest = airedOf(all);
      aired.update((a) => ({ ...a, [id]: latest }));
      if (notify && prev > 0 && latest > prev) {
        const title = followed.find((f) => f.item_id === id)?.title ?? "追番";
        say(`新番更新：《${title}》已更新到第 ${latest} 话`);
      }
    }
    return next();
  };
  await Promise.all([next(), next(), next()]);
}

let newsWatcher: ReturnType<typeof setInterval> | undefined;
/** Periodically checks followed anime every 30 minutes for newly aired episodes. */
export function startAnimeNewsWatcher() {
  if (newsWatcher) return;
  newsWatcher = setInterval(() => void askNews(true), 30 * 60_000);
}

const AT_ONCE = 24;
/** Queues all aired unwatched episodes from the best direct playable source for offline viewing. */
export async function cacheWholeSeason() {
  const src = untracked(best);
  const title = untracked(about)?.item.title ?? "";
  if (!src || src.page) return say("当前没有可直接离线缓存的直链片源");
  if (src.torrent && !agreed()) return withBt(() => void cacheWholeSeason());
  const all = untracked(parts).filter((e) => !dated(e).later);
  const watched = untracked(seen)[untracked(animeId)]?.n ?? 0;
  const targets = all.filter((e) => e.index >= Math.max(1, watched));
  if (targets.length === 0) return say("没有需要缓存的新集数");
  const there = targets.flatMap((e) => {
    const part = partOf(src.parts, e.index, firstOf());
    return part ? [{ id: part.id, name: `${title} 第${e.index}话` }] : [];
  });
  if (there.length === 0) return say("当前片源暂未匹配到可缓存剧集");
  const has = new Set(untracked(downloads).filter((t) => t.platform === src.platform && t.item_id === src.item.id && t.status !== "failed" && t.status !== "cancelled").map((t) => t.episode_id));
  const fresh = there.filter((e) => !has.has(e.id));
  if (fresh.length === 0) return say("能缓存的都已经在下载列表里了");
  let queued = 0;
  let why = "";
  for (const e of fresh.slice(0, AT_ONCE)) {
    try {
      await api.download(src.platform, src.item.id, e.id, e.name);
      queued++;
    } catch (err) {
      why ||= message(err);
    }
  }
  loadDownloads();
  const failed = Math.min(fresh.length, AT_ONCE) - queued;
  say(
    [
      queued > 0 ? `已将 ${queued} 话加入离线下载队列` : "",
      failed > 0 ? `${failed} 话没能加入：${why}` : "",
      fresh.length > AT_ONCE ? `一次最多 ${AT_ONCE} 话，还有 ${fresh.length - AT_ONCE} 话，再点一次继续` : "",
    ].filter(Boolean).join("；"),
  );
}

// Its page — 5-minute in-memory cache so navigating back & forth is instant.
interface PageSnapshot {
  at: number;
  about: MediaDetail;
  parts: Episode[];
  sources: Source[];
  known: Place[];
  calledAs: string[];
  fans: MediaItem[];
}
const SNAPSHOTS = new Map<string, PageSnapshot>();
const CACHE_TTL_MS = 5 * 60_000;

function stashCurrent() {
  const id = untracked(animeId);
  const detail = untracked(about);
  if (!id || !detail) return;
  // Left while sources are still looked for or checked, it is looked at anew: what comes of them is not kept.
  if (untracked(looking) > 0 || untracked(sources).some((s) => s.state === "checking")) return void SNAPSHOTS.delete(id);
  SNAPSHOTS.set(id, {
    at: Date.now(),
    about: detail,
    parts: untracked(parts),
    sources: untracked(sources),
    known: untracked(known),
    calledAs: untracked(calledAs),
    fans: untracked(fans),
  });
  if (SNAPSHOTS.size > 24) {
    const oldest = SNAPSHOTS.keys().next().value;
    if (oldest) SNAPSHOTS.delete(oldest);
  }
}

export function openAnime(id: string) {
  go("anime");
  if (untracked(animeId) === id && untracked(about)) return;
  stashCurrent();
  animeId.set(id);
  picked.set(readPicks()[id] ?? "");
  failed.set("");
  const cached = SNAPSHOTS.get(id);
  if (cached && Date.now() - cached.at < CACHE_TTL_MS) {
    about.set(cached.about);
    parts.set(cached.parts);
    sources.set(cached.sources);
    known.set(cached.known);
    calledAs.set(cached.calledAs);
    fans.set(cached.fans);
    looking.set(0);
    return;
  }
  about.set(null);
  parts.set([]);
  sources.set([]);
  known.set([]);
  calledAs.set([]);
  fans.set([]);
  looking.set(0);
  void load(id);
}

export const closeAnime = () => {
  stashCurrent();
  animeId.set("");
};
export const reloadAnime = () => {
  const id = untracked(animeId);
  SNAPSHOTS.delete(id);
  animeId.set("");
  openAnime(id);
};

const isOpen = (id: string) => untracked(animeId) === id;

/** `what`, or an error once it took `ms`. */
function within<T>(ms: number, what: Promise<T>): Promise<T> {
  return new Promise((done, fail) => {
    const timer = setTimeout(() => fail(new Error("太久没有回应")), ms);
    what.then(done, fail).finally(() => clearTimeout(timer));
  });
}

async function load(id: string) {
  const all = api.episodes("bangumi", id).then((e) => void (isOpen(id) && parts.set(e)), () => undefined);
  const told = within(8_000, api.animePlaces(id)).catch(() => ({ names: [], places: [] }));
  try {
    const detail = await api.detail("bangumi", id);
    if (!isOpen(id)) return;
    about.set(detail);
    const own = [detail.item.title, detail.extra?.original ?? "", ...(detail.extra?.names ?? "").split("\n")].filter(Boolean);
    const initialNames = alsoNamed(own);
    calledAs.set(initialNames);
    looking.set(1);
    // Start fast third-party & local searches immediately without waiting on animePlaces.
    await all;
    if (!isOpen(id)) return;
    const earlySearches = ["local", "mytv", "renren", "official", "youtube"].map((place) => look(id, place, initialNames));
    const placesWork = told.then(async ({ names: more, places }) => {
      if (!isOpen(id)) return;
      const names = alsoNamed([...own, ...more].filter(Boolean));
      calledAs.set(names);
      known.set(places.filter((p) => !p.platform).sort((a, b) => Number(a.regions.length > 0) - Number(b.regions.length > 0)));
      for (const p of places) {
        if (!p.platform) continue;
        add(id, p.name, true, { ...detail.item, id: p.item_id, platform: p.platform, title: detail.item.title, author: p.name, tags: [] });
      }
      await look(id, "bilibili", names);
    });
    await Promise.all([...earlySearches, placesWork]);
    if (isOpen(id)) looking.set(0);
  } catch (e) {
    if (isOpen(id)) failed.set(message(e));
  }
}

async function look(id: string, place: string, names: string[]) {
  const has = (platform: string) => untracked(sources).some((s) => s.platform === platform && s.exact);
  if (place === "local" && api.localState().folders.length === 0) return;
  if (place === "bilibili" && has(place)) return;
  if (place === "mytv") {
    const own = await api.tvSources().catch(() => null);
    if (!own || (own.sites.length === 0 && !own.server && !own.rules.some((r) => !r.off))) return;
  }
  const search = async (words: string) => {
    const page = await within(20_000, place === "official" ? api.feed("youtube", "official", "", "") : api.search(place, words, "", ""));
    const found = page.items.flatMap((item) => {
      const rank = matches(item.title, names);
      return rank === null || item.tags.includes("Shorts") ? [] : [{ item, rank }];
    });
    return found.sort((a, b) => a.rank - b.rank);
  };
  try {
    const title = names[0]!;
    let found = await search(title);
    const { base } = seasonOf(title);
    if (found.length === 0 && base !== title && place !== "official") found = await search(base);
    // The user's sites each know it by another of its names.
    if (place === "mytv") {
      for (const other of names.filter((n) => n !== title && n !== base).slice(0, 2)) {
        if (found.length > 0 || !isOpen(id)) break;
        found = await search(other);
      }
    }
    if (!isOpen(id)) return;
    // Lists on YouTube are anyone's unless their channel is known.
    const series = place === "youtube" ? [] : found.filter((f) => isSeries(f.item) && f.rank < 2);
    // `SEED ECLIPSE` has `SEED` in its name: those named just so come alone.
    // Each of the user's sites is a source of its own.
    const ruled = series.filter((f, i) => isRuled(f.item) && series.findIndex((o) => isRuled(o.item) && o.item.author === f.item.author) === i).slice(0, 24);
    const listed = series.filter((f) => !isRuled(f.item));
    const whole = [...listed.filter((f) => f.rank === listed[0]!.rank).slice(0, 2), ...ruled];
    for (const { item } of whole) add(id, place === "official" || isRuled(item) ? item.author : PLATFORM_NAMES[item.platform]!, false, item);
    const others = found.filter((f) => !isSeries(f.item)).slice(0, 3).map((f) => f.item);
    if (others.length > 0) fans.update((all) => [...all, ...others]);
  } catch {
    // The others go on.
  }
}

function add(id: string, name: string, exact: boolean, item: MediaItem) {
  const key = `${item.platform}|${item.id}`;
  if (untracked(sources).some((s) => s.key === key)) return;
  const source: Source = { key, platform: item.platform, name: item.id.startsWith("jf:") ? "媒体服务器" : name, item, exact, state: "checking", why: "", page: false, torrent: false, parts: [] };
  sources.update((all) => [...all, source]);
  void check(id, source);
}

function mark(key: string, to: Partial<Source>) {
  sources.update((all) => all.map((s) => (s.key === key ? { ...s, ...to } : s)));
}

/** The platforms say it at length and each in its own way. */
function plainly(why: string): string {
  if (/地区|region|country/i.test(why)) return "你所在的地区看不了";
  if (why.includes("网络超时")) return "没有回应，可以再试一次";
  const status = /HTTP (\d{3})/.exec(why)?.[1];
  if (status) return status === "404" ? "已经下架" : `对方网站出错（${status}）`;
  return why.replace(/^网络错误：/, "");
}

const firstOf = () => untracked(parts)[0]?.index ?? 1;

/** Whether it really plays from here: finds the stream of the episode the user will want. */
async function check(id: string, s: Source) {
  const started = Date.now();
  try {
    const all = await within(12_000, api.episodes(s.platform, s.item.id));
    if (!isOpen(id)) return;
    mark(s.key, { parts: all });
    const part = partOf(all, untracked(nextPart), firstOf()) ?? all.find((e) => e.is_free) ?? all[0];
    // Nothing is opened for it: a torrent least of all.
    const found = part && isTorrent(part.id) ? { page: false, torrent: true } : await within(15_000, api.checkPlayback(s.platform, s.item.id, part?.id ?? ""));
    const ms = Date.now() - started;
    // Of a torrent it is only known that it is offered.
    if (!found.torrent) recordPerf(s.name, true, ms);
    if (isOpen(id)) mark(s.key, { state: "ok", why: "", page: found.page, torrent: found.torrent, latencyMs: ms });
  } catch (e) {
    recordPerf(s.name, false, Date.now() - started);
    if (isOpen(id)) mark(s.key, { state: "bad", why: plainly(message(e)) });
  }
}

export function checkAgain(s: Source) {
  mark(s.key, { state: "checking", why: "" });
  void check(untracked(animeId), s);
}

/** The user's rules changed: the open page lets go of those out of use, and looks with those `fresh` ones. */
export function rulesChanged(inUse: string[], fresh: boolean) {
  const id = untracked(animeId);
  if (!id || !untracked(about)) return;
  sources.update((all) => all.filter((s) => !isRuled(s.item) || inUse.includes(s.item.author)));
  const names = untracked(calledAs);
  if (!fresh || names.length === 0) return;
  looking.update((n) => n + 1);
  void look(id, "mytv", names).finally(() => isOpen(id) && looking.update((n) => Math.max(0, n - 1)));
}

// Playing

/** What the player has from here. It goes on when another anime's page is opened. */
let on: { id: string; n: number; source: Source; tried: Set<string>; all: Source[]; first: number; names: string[]; parts: Episode[]; page: Source[] } | null = null;

function start(id: string, n: number, all: Source[], first: number, tried: Set<string>, seconds?: number): boolean {
  for (const s of all) {
    if (tried.has(s.key)) continue;
    const part = partOf(s.parts, n, first);
    // A film has no list of episodes.
    if (!part && !(s.parts.length === 0 && n === first)) continue;
    // Its names, the original first, for lists and sites elsewhere.
    const names = isOpen(id) ? [untracked(about)?.extra?.original ?? "", ...untracked(calledAs), untracked(about)?.item.title ?? ""].filter(Boolean) : on?.id === id ? on.names : [];
    // By the time they are asked for, the page of another may be open.
    const kept = isOpen(id) ? { parts: untracked(parts), page: untracked(sources) } : on?.id === id ? { parts: on.parts, page: on.page } : { parts: [], page: [] };
    on = { id, n, source: s, tried, all, first, names, ...kept };
    setSeen(id, { n, done: false });
    openVideo([s.item], 0, { episode: part?.id ?? "", ...(seconds === undefined ? {} : { seconds }) });
    return true;
  }
  return false;
}

export function playPart(n: number) {
  const page = untracked(usedSite);
  if (page) return openSite(page, n);
  const all = untracked(ranked).filter((s) => s.state !== "bad");
  const ready = all.filter((s) => s.state === "ok");
  if (start(untracked(animeId), n, ready, firstOf(), new Set())) return;
  if (all.length > ready.length || untracked(looking) > 0) return say("还在检查片源，稍等一下");
  say(ready.length > 0 ? `现有的片源还没有第 ${n} 话` : "没有找到现在能播放的片源");
}

const playsOurs = (it: MediaItem) => on !== null && `${it.platform}|${it.id}` === on.source.key;

/** The number of an episode of the source that plays, as Bangumi counts. */
function numberOf(episode: string): number {
  const all = on!.source.parts;
  if (!episode) return on!.n;
  for (let n = on!.first; n < on!.first + all.length + 1; n++) if (partOf(all, n, on!.first)?.id === episode) return n;
  return on!.n;
}

/** The sources of the anime that plays, for the player to change between; empty for other videos. */
export function sourcesHere(): Source[] {
  const it = item();
  if (!it || !playsOurs(it)) return [];
  const now = animeId() === on!.id ? ranked() : on!.all;
  return now.filter((s) => s.state === "ok" || s.key === on!.source.key);
}
export const sourceHere = () => (item() && on ? on.source.key : "");

/** Goes on in another source at the same place. */
export function changeSource(key: string) {
  const to = untracked(sourcesHere).find((s) => s.key === key);
  if (!to || !on || key === on.source.key) return;
  const { id, all, first } = on;
  const n = numberOf(untracked(episodeId));
  if (!start(id, n, [to], first, new Set(), untracked(position))) return say(`${to.name}还没有第 ${n} 话`);
  // Were it to break, the others follow.
  on!.all = [to, ...all.filter((s) => s.key !== key)];
  if (isOpen(id) && untracked(picked) !== key) choose(key);
}

setCompanion({
  /** Goes on with the next source, from where this one broke. */
  rescue(it, episode, at, why) {
    if (!playsOurs(it)) return false;
    const { id, all, first, tried, source } = on!;
    const n = numberOf(episode);
    tried.add(source.key);
    if (isOpen(id)) mark(source.key, { state: "bad", why: plainly(why) });
    if (!start(id, n, all, first, tried, at)) return false;
    say(`${source.name}放不了，已换到${on!.source.name}`);
    return true;
  },
  /** What people wrote on 哔哩哔哩 at the same episode, with DanDanPlay-compatible fallback for sources without any. */
  async danmaku(it, episode): Promise<DanmakuItem[]> {
    if (!playsOurs(it)) return [];
    const { first, all, page, names } = on!;
    const n = numberOf(episode);
    const there = [...(isOpen(on!.id) ? untracked(sources) : page), ...all].find((s) => s.platform === "bilibili" && s.exact && s.parts.length > 0);
    const part = there && there.key !== on!.source.key ? partOf(there.parts, n, first) : undefined;
    if (part) {
      const bili = await api.danmaku("bilibili", there!.item.id, part.id).catch(() => []);
      if (bili.length > 0) return bili;
    }
    const base = saved("danmaku_api").trim().replace(/\/+$/, "");
    // The names begin with the original one; the last is the title it is shown by.
    const title = names.at(-1) || it.title;
    if (!base || !title) return [];
    try {
      // It counts each season from 1.
      const searchRes = await fetch(`${base}/api/v2/search/episodes?anime=${encodeURIComponent(title)}&episode=${n - first + 1}`);
      if (!searchRes.ok) return [];
      const searchJson = (await searchRes.json()) as { animes?: { episodes?: { episodeId?: number }[] }[] };
      const epId = searchJson.animes?.[0]?.episodes?.[0]?.episodeId;
      if (!epId) return [];
      const cmRes = await fetch(`${base}/api/v2/comment/${epId}?withRelated=true`);
      if (!cmRes.ok) return [];
      const cmJson = (await cmRes.json()) as { comments?: { p?: string; m?: string }[] };
      return (cmJson.comments ?? []).flatMap((c) => {
        const parts = (c.p ?? "").split(",");
        const sec = Number.parseFloat(parts[0] ?? "");
        if (!Number.isFinite(sec) || !c.m) return [];
        const rawMode = Number.parseInt(parts[1] ?? "1", 10);
        const color = Number.parseInt(parts[2] ?? "16777215", 10);
        return [{ time_ms: Math.round(sec * 1000), text: c.m, color_rgb: Number.isFinite(color) ? color : 0xffffff, mode: rawMode }];
      });
    } catch {
      return [];
    }
  },
  anime(it, episode) {
    return playsOurs(it) ? { names: on!.names, n: numberOf(episode) - on!.first + 1 } : null;
  },
  watched(it, episode, at, total) {
    if (!playsOurs(it) || at < 5) return;
    const n = numberOf(episode);
    // It plays: were it to break later, the others may be tried again.
    if (n !== on!.n) on!.tried = new Set();
    on!.n = n;
    const done = total > 0 && at / total > 0.85;
    setSeen(on!.id, { n, done });
    if (!done) return;
    void syncBangumiEpisode(on!.id, on!.parts.find((e) => e.index === n));
    // The lists count each season from 1.
    void scrobbleEpisode(on!.names, n - on!.first + 1);
  },
});

const bgmSynced = new Set<string>();
async function syncBangumiEpisode(subjectId: string, ep: Episode | undefined) {
  const token = saved("bangumi_token").trim();
  if (!token || !subjectId || !ep?.id) return;
  const key = `${subjectId}:${ep.index}`;
  if (bgmSynced.has(key)) return;
  bgmSynced.add(key);
  try {
    const headers = { Authorization: `Bearer ${token}`, "Content-Type": "application/json", "User-Agent": "fluxplay/0.2" };
    await fetch(`https://api.bgm.tv/v0/users/-/collections/${encodeURIComponent(subjectId)}`, {
      method: "POST",
      headers,
      body: JSON.stringify({ type: 3 }),
    }).catch(() => undefined);
    const told = await fetch(`https://api.bgm.tv/v0/users/-/collections/-/episodes/${encodeURIComponent(ep.id)}`, {
      method: "PUT",
      headers,
      body: JSON.stringify({ type: 2 }),
    });
    if (!told.ok) bgmSynced.delete(key);
  } catch {
    bgmSynced.delete(key);
  }
}
