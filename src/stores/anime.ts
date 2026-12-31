import { computed, signal, untracked } from "nsh";
import { api, message, type DanmakuItem, type Episode, type MediaDetail, type MediaItem, type Place } from "../bridge/engine";
import { alsoNamed, matches, partOf, seasonOf } from "../utils/match";
import { PLATFORM_NAMES, go, save, saved, say } from "./app";
import { searchPlaces } from "./sites";
import { favorites } from "./library";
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

/** Those that last come first: one's own, then official ones. */
const ORDER = ["local", "server", "bilibili", "youtube", "renren", "mytv"];
const rankOf = (s: Source) => ORDER.indexOf(s.item.id.startsWith("jf:") ? "server" : s.platform);
const STATES = { ok: 0, checking: 1, bad: 2 };
/** Those that play first. */
export const ranked = computed(() =>
  [...sources()].sort((a, b) => STATES[a.state] - STATES[b.state] || Number(b.key === picked()) - Number(a.key === picked()) || Number(a.page) - Number(b.page) || rankOf(a) - rankOf(b) || Number(b.exact) - Number(a.exact)),
);
const siteKey = (p: Place) => `site|${p.site}`;
const sitePicked = () => links().find((l) => siteKey(l) === picked());
/** What plays when nothing else is asked for: what the user picked, if it plays. */
export const best = computed(() => (sitePicked() ? undefined : ranked().find((s) => s.state === "ok")));

// Sites that only play in their own page, which opens in the app.

/** The site that is used: the one picked, or the first when nothing else plays. */
export const usedSite = computed(() => sitePicked() ?? (!best() && looking() === 0 && sources().every((s) => s.state === "bad") ? links()[0] : undefined));
/** The site whose page is open over the window. */
export const site = signal<{ place: Place; title: string; n: number } | null>(null);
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
export async function askNews() {
  const ids = untracked(favorites).filter((f) => f.platform === "bangumi" && !(f.item_id in untracked(aired))).map((f) => f.item_id);
  const next = async (): Promise<void> => {
    const id = ids.shift();
    if (!id) return;
    const all = await api.episodes("bangumi", id).catch(() => null);
    if (all) aired.update((a) => ({ ...a, [id]: airedOf(all) }));
    return next();
  };
  await Promise.all([next(), next(), next()]);
}

// Its page

export function openAnime(id: string) {
  go("anime");
  if (untracked(animeId) === id && untracked(about)) return;
  animeId.set(id);
  about.set(null);
  parts.set([]);
  failed.set("");
  sources.set([]);
  known.set([]);
  calledAs.set([]);
  fans.set([]);
  picked.set(readPicks()[id] ?? "");
  looking.set(0);
  void load(id);
}

export const closeAnime = () => animeId.set("");
export const reloadAnime = () => {
  const id = untracked(animeId);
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
  const source: Source = { key, platform: item.platform, name: item.id.startsWith("jf:") ? "媒体服务器" : name, item, exact, state: "checking", why: "", page: false, parts: [] };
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
  try {
    const all = await within(12_000, api.episodes(s.platform, s.item.id));
    if (!isOpen(id)) return;
    mark(s.key, { parts: all });
    const part = partOf(all, untracked(nextPart), firstOf()) ?? all.find((e) => e.is_free) ?? all[0];
    // Magnet / .torrent episodes are already ready for the built-in BT engine; don't spin up P2P DHT just for a badge check.
    if (part && (part.id.includes("magnet:") || /\.torrent([?#\n]|$)/i.test(part.id))) {
      mark(s.key, { state: "ok", why: "", page: false });
      return;
    }
    const stream = await within(15_000, api.resolve(s.platform, s.item.id, part?.id ?? "", ""));
    api.release(stream.session_id);
    if (isOpen(id)) mark(s.key, { state: "ok", why: "", page: stream.page });
  } catch (e) {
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
let on: { id: string; n: number; source: Source; tried: Set<string>; all: Source[]; first: number } | null = null;

function start(id: string, n: number, all: Source[], first: number, tried: Set<string>, seconds?: number): boolean {
  for (const s of all) {
    if (tried.has(s.key)) continue;
    const part = partOf(s.parts, n, first);
    // A film has no list of episodes.
    if (!part && !(s.parts.length === 0 && n === first)) continue;
    on = { id, n, source: s, tried, all, first };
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
  /** What people wrote on 哔哩哔哩 at the same episode, for sources without any. */
  async danmaku(it, episode): Promise<DanmakuItem[]> {
    if (!playsOurs(it)) return [];
    const { first, all } = on!;
    const n = numberOf(episode);
    const there = [...untracked(sources), ...all].find((s) => s.platform === "bilibili" && s.exact && s.parts.length > 0);
    const part = there && there.key !== on!.source.key ? partOf(there.parts, n, first) : undefined;
    return part ? api.danmaku("bilibili", there!.item.id, part.id) : [];
  },
  watched(it, episode, at, total) {
    if (!playsOurs(it) || at < 5) return;
    const n = numberOf(episode);
    // It plays: were it to break later, the others may be tried again.
    if (n !== on!.n) on!.tried = new Set();
    on!.n = n;
    setSeen(on!.id, { n, done: total > 0 && at / total > 0.85 });
  },
});
