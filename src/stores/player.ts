import { computed, signal, untracked, type VideoRef } from "nsh";
import {
  api,
  message,
  type Comment,
  type Cue,
  type DanmakuItem,
  type Episode,
  type FavoriteCategory,
  type MediaItem,
  type OnlineSubtitle,
  type Playable,
  type SkipSegment,
  type Subtitle,
} from "../bridge/engine";
import { injectPersonalNotesForCurrent } from "./entertainment";
import { signIn, signedIn, SIGN_INS } from "./accounts";
import { say, save, saveSoon, saved } from "./app";
import { listsAuthors, type Author } from "./browse";
import { download, isFavorite, lastSeen, record, toggleFavorite } from "./library";
import { asksForBt, dropOpening, isBt, isTorrent, untilReady, withBt } from "./bt";
import { createPager, type Pager } from "./pager";
import { autoNext, byPlatform, cleanView, holdRate, loadAhead, loopOne, resume, setSwitch, skipStep, usualQualityOf } from "./prefs";
import { onSilence, takeSound } from "./sound";

/** Platforms whose videos have danmaku. */
const DANMAKU = new Set(["bilibili", "renren", "hongguo", "local"]);
/** Those of them that have danmaku for any video; files of this computer only with one beside them. */
const HAS_DANMAKU = new Set(["bilibili", "renren", "hongguo"]);
/** Platforms where nobody comments. */
const SILENT = new Set(["mytv", "local"]);
/** Platforms that show others beside a video. */
const RELATED = new Set(["bilibili", "youtube", "renren", "douyin", "hongguo"]);
/** Platforms of short videos that never end: after the list come the recommended ones. */
const FLOWING = new Set(["douyin", "tiktok"]);

export const RATES = [0.5, 0.75, 1, 1.25, 1.5, 2, 3];
export type Fit = "contain" | "cover" | "fill";
export const FITS: { value: Fit; title: string }[] = [
  { value: "contain", title: "完整显示" },
  { value: "cover", title: "填满裁切" },
  { value: "fill", title: "拉伸" },
];
export type Side = "episodes" | "comments" | "related" | "about" | "danmaku" | "more" | "study";

/** A YouTube Short, as its search marks it. */
const isShort = (i: MediaItem | null | undefined) => i?.platform === "youtube" && i.tags.includes("Shorts");

/** What plays; `null` while the player is closed. */
export const item = signal<MediaItem | null>(null);
export const playable = signal<Playable | null>(null);
export const problem = signal("");
export const episodes = signal<Episode[]>([]);
export const episodeId = signal("");
export const description = signal("");
export const comments = signal<Pager<Comment> | null>(null);
/** Loaded once it is looked at; `null` where the platform has none. */
export const related = signal<Pager<MediaItem> | null>(null);
/** Whose videos can be listed; `null` where they cannot. */
export const author = signal<Author | null>(null);
/** The replies of comments that were opened, by the comment's id. */
export const threads = signal<Record<string, Thread>>({});
export interface Thread {
  items: Comment[];
  next: string | null;
  loading: boolean;
}
export const danmaku = signal<DanmakuItem[]>([]);
/** What plays had some that its platform does not promise: a file beside it, or another platform's. */
const borrowed = signal(false);
/** Whether there is anything to set about danmaku. */
export const hasDanmaku = computed(() => HAS_DANMAKU.has(item()?.platform ?? "") || borrowed());

export const paused = signal(false);
export const buffering = signal(false);
/** It has waited long enough to say so: a short wait shows nothing. */
export const waiting = signal(false);
/** It has waited so long that something may be done about it. */
export const slow = signal(false);
/** The first picture is there. */
export const ready = signal(false);
/** The quality the user chose for this one; empty for the usual. */
export const quality = signal("");
/** The language of the subtitles shown; empty for none. */
export const subtitle = signal("");
export const cues = signal<Cue[]>([]);
/** Subtitle files the user opened for this one. */
const opened = signal<Subtitle[]>([]);
/** What was chosen for this one alone, by `lang`; `null` for the usual, empty for none. */
const ownSubtitle = signal<string | null>(null);
/** Whether files of this computer show their subtitles without being asked. */
const localSubtitles = signal(true);
/** A page that plays the video shows all of itself, for its login and its own controls. */
export const wholePage = signal(false);
/** What a key just did, shown for a moment. */
export const hint = signal("");
/** The pointer moved a moment ago. */
export const awake = signal(true);
/** The pointer rests on the controls, or one of their menus is open. */
export const onControls = signal(false);
export const menuOpen = signal(false);
/** In seconds. */
export const position = signal(0);
/** In seconds; 0 while unknown and for live channels. */
export const duration = signal(0);

export const volume = signal(1);
export const muted = signal(false);
export const rate = signal(1);
/** Its width by its height; 0 while unknown. */
export const shape = signal(0);
/** How many episodes there are in all, also those that are not given here. */
const promised = signal(0);
/** The platforms that give a visitor only the first episodes. */
const HOLDS_BACK = new Set(["hongguo"]);
/** The episodes that are not given: from which to which. */
export const heldBack = computed(() => {
  const list = episodes();
  const last = list.at(-1)?.index ?? 0;
  return HOLDS_BACK.has(item()?.platform ?? "") && last > 0 && promised() > last ? { from: last + 1, to: promised() } : null;
});
/** After the last episode given: in view is what the others ask for, not a video. */
export const gated = signal(false);

/** Held down: faster until let go. */
export const boost = signal(false);
export const speed = computed(() => (boost() ? holdRate() : rate()));
export const fit = signal<Fit>("contain");
export const danmakuOn = signal(true);
export const side = signal<Side | null>(null);
/** It plays in its own small window. */
export const pip = signal(false);

const queue = signal<MediaItem[]>([]);
const index = signal(-1);
/** The list `queue` came from, which may grow. */
export const source = signal<Pager<MediaItem> | null>(null);
/** The recommended ones that follow it. */
const tail = signal<Pager<MediaItem> | null>(null);
/** The last one played from each list. */
const lastOf = new WeakMap<Pager<MediaItem>, string>();
export const lastIn = (list: Pager<MediaItem>) => lastOf.get(list);
/** Whether it has episodes is known. */
const known = signal(false);

/** `queue` with what was loaded since. */
const lineUp = computed(() => {
  const base = queue();
  const alike = (all: MediaItem[]) => (isShort(item()) ? all.filter(isShort) : all);
  const grown = alike(source()?.items() ?? []);
  const all = grown.length > base.length && grown[index()]?.id === item()?.id ? grown : base;
  const seen = new Set(all.map((i) => i.id));
  return [...all, ...(tail()?.items() ?? []).filter((i) => !seen.has(i.id))];
});
let run = 0;
let resumeAt = 0;
let savedAt = 0;
export type Seekable = Pick<VideoRef, "seek">;
let video: Seekable | null = null;
/** Where the video was told to jump: its reports from before are of the old place. */
let jump: { to: number; until: number } | null = null;
/** Where the stream broke last and was opened again. */
let mendedAt = -1;
/** It was asked for again already, without a picture since. */
let again = false;
let waitTimer: ReturnType<typeof setTimeout> | undefined;
let slowTimer: ReturnType<typeof setTimeout> | undefined;
const SLOW_MS = 8000;
let hintTimer: ReturnType<typeof setTimeout> | undefined;

/** The next video's stream, found while this one plays. */
let warm: { key: string; found: number; stream: Promise<Playable> } | null = null;
let warmedFor = -1;
/** Stream addresses expire. */
const WARM_MS = 10 * 60_000;
const wantedQuality = (platform: string) => untracked(() => quality() || usualQualityOf(platform));
const keyOf = (platform: string, id: string, episode: string) => `${platform}|${id}|${episode}|${wantedQuality(platform)}`;

/** What opened a video and knows more of it than its platform. */
export interface Companion {
  /** It does not play: whether something else plays instead. */
  rescue: (it: MediaItem, episode: string, at: number, why: string) => boolean;
  /** For a video without danmaku of its own. */
  danmaku: (it: MediaItem, episode: string) => Promise<DanmakuItem[]>;
  watched: (it: MediaItem, episode: string, at: number, total: number) => void;
  /** The titles of the anime this is, the original first, and which episode of its season; `null` for anything else. */
  anime?: (it: MediaItem, episode: string) => { names: string[]; n: number } | null;
}
let companion: Companion | null = null;
export const setCompanion = (c: Companion) => void (companion = c);

/** Follows what plays: skips openings, plays a part again, stops in time. */
export interface Watcher {
  /** Where to start, of where it would. */
  startAt: (from: number) => number;
  /** Whether it moved on by itself. */
  progress: (at: number, total: number) => boolean;
  /** It ended: whether it is to stop there. */
  ended: () => boolean;
}
let watcher: Watcher | null = null;
export const setWatcher = (w: Watcher) => void (watcher = w);

/** What was chosen while a platform's videos played. */
interface Own {
  rate?: number;
  fit?: Fit;
  quality?: string;
}
const OWN = "own_of_platform";
function owns(): Record<string, Own> {
  try {
    return JSON.parse(saved(OWN) || "{}") as Record<string, Own>;
  } catch {
    return {};
  }
}
/** Keeps a choice for the platform that plays: whether it did. */
function keepOwn(to: Own): boolean {
  const platform = untracked(item)?.platform;
  if (!platform || !untracked(byPlatform)) return false;
  const all = owns();
  save(OWN, JSON.stringify({ ...all, [platform]: { ...all[platform], ...to } }));
  return true;
}
const usualRate = () => {
  const r = Number(saved("rate") || "1");
  return RATES.includes(r) ? r : 1;
};
const usualFit = (): Fit => FITS.find((k) => k.value === saved("fit"))?.value ?? "contain";
/** Speed and picture as the user last had them there; the usual for `""`. */
function takeOwn(platform: string) {
  const own: Own = untracked(byPlatform) && platform ? (owns()[platform] ?? {}) : {};
  rate.set(own.rate && RATES.includes(own.rate) ? own.rate : usualRate());
  fit.set(own.fit && FITS.some((k) => k.value === own.fit) ? own.fit : usualFit());
}
export function forgetOwn() {
  save(OWN, "");
  takeOwn("");
}
/** The qualities of these are the same for all their videos. */
const KEEPS_QUALITY = new Set(["bilibili", "youtube"]);

/** Says that it does not play, unless the companion has another. */
function giveUp(why: string) {
  const it = untracked(item);
  if (it && companion?.rescue(it, untracked(episodeId), untracked(position), why)) return;
  problem.set(why);
}

function setBuffering(on: boolean) {
  buffering.set(on);
  clearTimeout(waitTimer);
  clearTimeout(slowTimer);
  slow.set(false);
  if (on) {
    waitTimer = setTimeout(() => waiting.set(true), 350);
    slowTimer = setTimeout(() => {
      if (!tryAgain()) slow.set(true);
    }, SLOW_MS);
  } else waiting.set(false);
}

/** Asks for a new address where nothing came of the first one: whether it did. */
function tryAgain(): boolean {
  const p = untracked(playable);
  // A torrent only takes its time: opened anew it would take longer.
  if (again || !p || p.page || isBt(p) || untracked(ready)) return false;
  again = true;
  void load(untracked(episodeId), resumeAt);
  return true;
}

export function flash(text: string, ms = 900) {
  hint.set(text);
  clearTimeout(hintTimer);
  hintTimer = setTimeout(() => hint.set(""), ms);
}

function dropWarm() {
  const old = warm;
  warm = null;
  old?.stream.then((p) => api.release(p.session_id), () => undefined);
}

const isWarm = (key: string) => warm?.key === key && Date.now() - warm.found < WARM_MS;

function findStream(platform: string, id: string, episode: string): Promise<Playable> {
  const found = warm;
  if (found && isWarm(keyOf(platform, id, episode))) {
    warm = null;
    return found.stream.catch(() => api.resolve(platform, id, episode, wantedQuality(platform)));
  }
  return api.resolve(platform, id, episode, wantedQuality(platform));
}

/** The controls over the picture are shown. */
export const chrome = computed(
  () => wholePage() || side() === "more" || awake() || onControls() || menuOpen() || paused() || !ready() || problem() !== "" || pip(),
);

/** Finds the next video's stream and loads its start, once for each video that plays. */
function warmNext() {
  // Until its episodes are known, what comes next is not.
  if (warmedFor === run || !untracked(loadAhead) || !untracked(known) || isBt(untracked(playable))) return;
  const to = untracked(() => neighbour(1));
  if (to) warmedFor = run;
  if (to && "gate" in to) return;
  const it = to && "at" in to ? untracked(lineUp)[to.at] : untracked(item);
  if (!to || !it) return;
  const episode = "episode" in to ? to.episode : (lastSeen(it.platform, it.id)?.episode_id ?? "");
  const key = keyOf(it.platform, it.id, episode);
  if (isWarm(key)) return;
  dropWarm();
  if (isTorrent(episode)) return;
  const stream = (it.platform === "mytv" ? api.resolveAhead : api.resolve)(it.platform, it.id, episode, wantedQuality(it.platform));
  warm = { key, found: Date.now(), stream };
  stream.then((p) => api.warm(p.session_id), () => undefined);
}

export function restorePlayer() {
  const v = Number(saved("volume") || "1");
  if (v >= 0 && v <= 1) volume.set(v);
  takeOwn(untracked(item)?.platform ?? "");
  danmakuOn.set(saved("danmaku") !== "off");
  subtitle.set(saved("subtitle"));
  localSubtitles.set(saved("local_subtitles") !== "off");
  autoSkipIntro.set(saved("auto_skip_intro") === "1");
}

export function resetPlayer() {
  setVolume(1);
  save(OWN, "");
  setRate(1);
  setFit("contain");
  setSubtitle("");
  if (!untracked(danmakuOn)) toggleDanmaku();
}

export function attachVideo(ref: Seekable | null) {
  video = ref;
  // Another window's video starts over: it goes on from here.
  if (ref) resumeAt = untracked(position);
}

export interface OpenOptions {
  episode?: string;
  /** Without it, from where the user left it. */
  seconds?: number;
  /** Where `list` came from: it goes on as that loads more. */
  from?: Pager<MediaItem>;
}

/** Plays `list[at]`; previous and next go through `list`. */
export function openVideo(list: MediaItem[], at: number, options: OpenOptions = {}) {
  const first = list[at];
  source.set(options.from ?? null);
  tail.set(null);
  const alike = isShort(first) ? list.filter(isShort) : list;
  show(alike, first ? alike.indexOf(first) : -1, options);
}

/** Loads more before the list ends. */
function lookAhead() {
  untracked(() => {
    const platform = item()?.platform ?? "";
    if (index() < lineUp().length - 3) return;
    const from = source();
    if (from?.hasMore()) return from.more();
    if (!FLOWING.has(platform)) return;
    if (tail()) return tail()!.hasMore() ? tail()!.more() : tail()!.error() ? tail()!.reload() : undefined;
    const pager = createPager<MediaItem>(async (cursor) => {
      const page = await api.feed(platform, "", "", cursor);
      return { items: page.items, next: page.has_more ? page.next_cursor : null };
    }, (i) => i.id);
    tail.set(pager);
    pager.start();
  });
}

function show(list: MediaItem[], at: number, options: OpenOptions = {}) {
  leave();
  queue.set(list);
  index.set(at);
  const next = list[at];
  if (!next) return;
  const from = untracked(source);
  if (from) lastOf.set(from, next.id);
  known.set(false);
  promised.set(0);
  shape.set(0);
  const seen = lastSeen(next.platform, next.id);
  // The sounds of another file are others.
  if (forced || untracked(item)?.platform !== next.platform || (next.platform === "local" && untracked(item)?.id !== next.id)) quality.set("");
  forced = false;
  if (untracked(item)?.platform !== next.platform) {
    takeOwn(next.platform);
    if (KEEPS_QUALITY.has(next.platform) && untracked(byPlatform)) quality.set(owns()[next.platform]?.quality ?? "");
  }
  opened.set([]);
  ownSubtitle.set(null);
  onlineSubs.set([]);
  item.set(next);
  episodes.set([]);
  description.set("");
  comments.set(null);
  threads.set({});
  related.set(RELATED.has(next.platform) ? relatedTo(next) : null);
  setAuthor(next, next.author_id);
  mendedAt = -1;
  again = false;
  const wanted = options.episode ?? seen?.episode_id ?? "";
  void load(wanted, options.seconds ?? resumePoint(seen));
  void loadAbout(next);
  lookAhead();
}

function resumePoint(seen: { position_ms: number; duration_ms: number } | undefined): number {
  if (!seen || !untracked(resume)) return 0;
  const at = seen.position_ms / 1000;
  // Watched to the end: from the start again.
  return at > 5 && at < seen.duration_ms / 1000 - 10 ? at : 0;
}

async function load(episode: string, from: number) {
  const it = untracked(item);
  if (!it) return;
  const mine = ++run;
  gated.set(false);
  release();
  takeSound("video");
  episodeId.set(episode);
  problem.set("");
  danmaku.set([]);
  cues.set([]);
  wholePage.set(false);
  position.set(from);
  duration.set(episode ? 0 : it.duration_secs);
  ready.set(false);
  jump = null;
  setBuffering(true);
  paused.set(false);
  resumeAt = from;
  void loadDanmaku(it, episode, mine);
  try {
    // One found ahead has its start already.
    const ahead = isWarm(keyOf(it.platform, it.id, episode));
    const p = await findStream(it.platform, it.id, episode);
    if (mine !== run) return api.release(p.session_id);
    if (isBt(p)) {
      // The system's player would give up long before a torrent has its start.
      await untilReady(p.session_id, from).catch((e) => {
        if (mine === run) api.release(p.session_id);
        throw e;
      });
      if (mine !== run) return;
    }
    if (p.session_id && !ahead) api.warm(p.session_id);
    playable.set(p);
    void loadSubtitle();
  } catch (e) {
    if (mine !== run) return;
    setBuffering(false);
    if (asksForBt(message(e))) return withBt(() => mine === run && retry(), () => mine === run && giveUp("没有同意用 BT 播放"));
    giveUp(message(e));
  }
}

async function loadDanmaku(it: MediaItem, episode: string, mine: number) {
  try {
    let all = DANMAKU.has(it.platform) ? await api.danmaku(it.platform, it.id, episode).catch(() => []) : [];
    if (all.length === 0 && companion) all = await companion.danmaku(it, episode);
    if (mine !== run) return;
    danmaku.set(all);
    injectPersonalNotesForCurrent();
    borrowed.set(all.length > 0);
    if (!untracked(hasDanmaku)) side.update((s) => (s === "danmaku" ? null : s));
  } catch {
    // The video plays without them.
  }
}

const OPENED = "file:";
/** One found online: beside the files the user opened, for the episode it was chosen for. */
const ONLINE = `${OPENED}online:`;
export const isLocal = computed(() => item()?.platform === "local");
export const subtitles = computed(() => [...opened(), ...(playable()?.subtitles ?? [])]);

/** The subtitle in the chosen language, or in the user's own once one was ever chosen. */
export const shownSubtitle = computed(() => {
  const all = subtitles();
  const own = ownSubtitle();
  if (own === "") return undefined;
  const found = own && all.find((s) => s.lang === own);
  if (found) return found;
  if (isLocal()) {
    if (!localSubtitles()) return undefined;
    const alike = (lang: string) => lang && all.find((s) => s.lang.slice(0, 2) === lang.slice(0, 2));
    return alike(subtitle()) || alike("zh") || all[0];
  }
  const lang = subtitle();
  if (!lang) return undefined;
  return all.find((s) => s.lang === lang) ?? all.find((s) => s.lang.slice(0, 2) === lang.slice(0, 2));
});

async function loadSubtitle() {
  const mine = run;
  const chosen = untracked(shownSubtitle);
  cues.set([]);
  if (!chosen?.url) return;
  try {
    const all = await (chosen.lang.startsWith(ONLINE) ? api.downloadOnlineSubtitle(chosen.url) : api.subtitle(chosen.lang.startsWith(OPENED) ? "local" : untracked(item)!.platform, chosen.url));
    if (mine === run && untracked(shownSubtitle)?.url === chosen.url) cues.set(all);
  } catch (e) {
    say(`字幕没能加载：${message(e)}`);
  }
}

/** Chooses one of `subtitles` for what plays; empty for none. */
export function pickSubtitle(lang: string) {
  if (!untracked(isLocal) && !lang.startsWith(OPENED)) {
    ownSubtitle.set(null);
    return setSubtitle(lang);
  }
  ownSubtitle.set(lang);
  if (untracked(isLocal)) {
    localSubtitles.set(lang !== "");
    save("local_subtitles", lang ? "" : "off");
  }
  void loadSubtitle();
}

/** Shows a subtitle file of this computer over what plays. */
export function openSubtitle(path: string) {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const lang = OPENED + path;
  opened.update((all) => [{ lang, label: name, url: path }, ...all.filter((s) => s.lang !== lang)]);
  pickSubtitle(lang);
  flash(`字幕：${name}`, 1600);
}

export function setSubtitle(lang: string) {
  subtitle.set(lang);
  save("subtitle", lang);
  void loadSubtitle();
}

/** By how many seconds they come later than they say. */
export const subtitleShift = signal(0);
/** Shifts subtitle timing by `delta` seconds (e.g. ±0.5s). */
export function shiftSubtitle(delta: number) {
  const next = Math.round((untracked(subtitleShift) + delta) * 10) / 10;
  subtitleShift.set(next);
  flash(`字幕偏移 ${next >= 0 ? "+" : ""}${next.toFixed(1)}s`, 1200);
}

/** AniSkip OP/ED segments for the current episode. */
export const skipSegments = signal<SkipSegment[]>([]);
export const autoSkipIntro = signal(false);
let skippedOnce = new Set<string>();

export function toggleAutoSkipIntro() {
  const next = !untracked(autoSkipIntro);
  autoSkipIntro.set(next);
  save("auto_skip_intro", next ? "1" : "0");
  flash(next ? "已开启自动跳过片头/片尾" : "已关闭自动跳过片头/片尾", 1400);
}

export const activeSkipSegment = computed(() => {
  const at = position();
  return skipSegments().find((s) => at >= s.start && at < s.end - 1) ?? null;
});

export function skipActiveSegment() {
  const seg = untracked(activeSkipSegment);
  if (!seg) return;
  seek(seg.end);
  flash(seg.skip_type === "ed" ? "已跳过片尾" : "已跳过片头", 1200);
}

/** Online subtitle search results & loader. */
export const onlineSubs = signal<OnlineSubtitle[]>([]);
export const searchingSubs = signal(false);

export async function searchOnlineSubtitles() {
  const it = untracked(item);
  if (!it) return;
  searchingSubs.set(true);
  try {
    const list = await api.searchOnlineSubtitles(it.title);
    if (untracked(item)?.id !== it.id) return;
    onlineSubs.set(list);
    if (!list.length) say("未搜索到匹配的在线字幕");
  } catch (e) {
    say(`在线字幕搜索失败：${message(e)}`);
  } finally {
    searchingSubs.set(false);
  }
}

export async function applyOnlineSubtitle(sub: OnlineSubtitle) {
  const key = untracked(playingKey);
  try {
    const parsed = await api.downloadOnlineSubtitle(sub.url);
    if (untracked(playingKey) !== key) return;
    if (!parsed.length) return say("该字幕文件解析为空");
    const lang = ONLINE + sub.url;
    opened.update((all) => [{ lang, label: sub.title, url: sub.url }, ...all.filter((s) => s.lang !== lang)]);
    ownSubtitle.set(lang);
    cues.set(parsed);
    say(`已挂载在线字幕：${sub.title}（${parsed.length} 条）`);
  } catch (e) {
    say(`字幕下载失败：${message(e)}`);
  }
}

/** FFmpeg GIF / MP4 clip export. */
export const exportingClip = signal(false);
export async function exportCurrentClip(format: "gif" | "mp4", durationSec = 5) {
  const p = untracked(playable);
  const it = untracked(item);
  if (!p || p.page || !it) return say("当前播放源不支持导出剪辑");
  exportingClip.set(true);
  flash(`正在导出 ${durationSec} 秒 ${format.toUpperCase()}…`, 2200);
  try {
    const start = Math.max(0, untracked(position) - 1);
    const out = await api.exportClip(p.url, start, durationSec, format, it.title);
    say(`已导出 ${format.toUpperCase()}：${out}`);
  } catch (e) {
    say(`导出失败：${message(e)}`);
  } finally {
    exportingClip.set(false);
  }
}

/** The line to show now. */
export const line = computed(() => {
  const at = (position() - subtitleShift()) * 1000;
  return cues().find((c) => c.start_ms <= at && at < c.end_ms)?.text ?? "";
});

/** Shows all of the page that plays, saying why when the user did not ask for it. */
export function showWholePage(why = "") {
  setBuffering(false);
  ready.set(true);
  wholePage.set(true);
  if (why) say(why);
}

/** The next lower quality there is, for a slow connection. */
export const lowerQuality = computed(() => {
  const p = playable();
  if (!p || isLocal()) return null;
  const at = p.qualities.findIndex((q) => (quality() ? q.id === quality() : q.label === p.quality_label));
  return at < 0 ? null : (p.qualities.slice(at + 1).find((q) => !q.locked) ?? null);
});

/** Plays on from here in another quality; `once` for this video alone. */
export function setQuality(id: string, once = false) {
  const wanted = untracked(playable)?.qualities.find((q) => q.id === id);
  if (wanted?.locked) {
    const platform = untracked(item)?.platform ?? "";
    if (platform in SIGN_INS && !untracked(() => signedIn(platform))) return void signIn(platform);
    return say(`${wanted.label} 要开通会员后才能看`);
  }
  if (id === untracked(quality)) return;
  quality.set(id);
  if (!once && KEEPS_QUALITY.has(untracked(item)?.platform ?? "")) keepOwn({ quality: id });
  // The next episode was found with the old choice.
  dropWarm();
  void load(untracked(episodeId), untracked(position));
}

function relatedTo(it: MediaItem) {
  return createPager<MediaItem>(async (cursor) => {
    const page = await api.related(it.platform, it.id, cursor);
    return { items: page.items, next: page.has_more ? page.next_cursor : null };
  }, (i) => i.id);
}

function setAuthor(it: MediaItem, id: string, name = it.author) {
  author.set(id && listsAuthors(it.platform) ? { id, name: name || "作者" } : null);
}

/** Loads replies to a comment, more with every call. */
export async function openThread(c: Comment) {
  const it = untracked(item);
  const now = untracked(threads)[c.id] ?? { items: c.replies, next: c.reply_cursor, loading: false };
  if (!it || now.loading || now.next === null) return;
  const set = (t: Thread) => {
    if (untracked(item)?.id === it.id) threads.update((all) => ({ ...all, [c.id]: t }));
  };
  set({ ...now, loading: true });
  try {
    const page = await api.replies(it.platform, it.id, c.id, now.next);
    const fresh = page.items.filter((r) => !now.items.some((o) => o.id === r.id));
    set({ items: [...now.items, ...fresh], next: page.has_more ? page.next_cursor : null, loading: false });
  } catch (e) {
    set({ ...now, loading: false });
    say(`回复没能加载：${message(e)}`);
  }
}

async function loadAbout(it: MediaItem) {
  const same = () => untracked(item)?.id === it.id;
  if (!SILENT.has(it.platform)) {
    const pager = createPager<Comment>(async (cursor) => {
      const page = await api.comments(it.platform, it.id, cursor);
      return { items: page.items, next: page.has_more ? page.next_cursor : null };
    }, (c) => c.id);
    comments.set(pager);
    pager.start();
  }
  const [detail, list] = await Promise.allSettled([api.detail(it.platform, it.id), api.episodes(it.platform, it.id)]);
  if (!same()) return;
  known.set(true);
  if (detail.status === "fulfilled") {
    description.set(detail.value.description);
    const of = detail.value.item;
    promised.set(of?.episode_count ?? it.episode_count ?? 0);
    if (of?.author_id && !it.author_id) setAuthor(it, of.author_id, of.author);
  }
  if (list.status === "fulfilled" && (list.value.length > 1 || untracked(promised) > 1)) {
    episodes.set(list.value);
    const first = list.value[0]?.id ?? "";
    if (!untracked(episodeId) && first) {
      episodeId.set(first);
      if (it.platform === "hongguo") void loadDanmaku(it, first, run);
    }
    side.update((s) => (s && s !== "more" && s !== "danmaku" ? "episodes" : s));
  } else {
    side.update((s) => (s === "episodes" ? "comments" : s));
  }
}

function release() {
  const old = untracked(playable);
  playable.set(null);
  dropOpening();
  if (old) api.release(old.session_id);
}

/** Saves the position, as before another video or closing. */
function leave() {
  savePosition();
  run++;
  release();
}

function savePosition() {
  const it = untracked(item);
  if (!it || !untracked(playable)) return;
  savedAt = untracked(position);
  const episode = untracked(episodeId);
  const seen = lastSeen(it.platform, it.id);
  // Left before it loaded, it is as long as it was the last time.
  const total = untracked(duration) || ((seen?.episode_id ?? "") === episode ? (seen?.duration_ms ?? 0) / 1000 : 0);
  companion?.watched(it, episode, savedAt, total);
  record({
    platform: it.platform,
    item_id: it.id,
    title: it.title,
    cover_url: it.cover_url,
    episode_id: episode || null,
    position_ms: savedAt * 1000,
    duration_ms: total * 1000,
  });
}

export function closeVideo() {
  leave();
  dropWarm();
  setBuffering(false);
  pip.set(false);
  item.set(null);
  takeOwn("");
  video = null;
}

/** What plays goes on at the same place from another stream of it, as one found in its page. */
export function playInstead(p: Playable) {
  const now = untracked(playable);
  if (!now) return api.release(p.session_id);
  resumeAt = untracked(position);
  ready.set(false);
  setBuffering(true);
  playable.set({ ...now, session_id: p.session_id, url: p.url, page: false });
}

export function onBuffer(on: boolean) {
  setBuffering(on);
}

export function retry() {
  again = false;
  void load(untracked(episodeId), untracked(position));
}

export function playEpisode(id: string) {
  savePosition();
  mendedAt = -1;
  again = false;
  opened.update((all) => all.filter((s) => !s.lang.startsWith(ONLINE)));
  ownSubtitle.update((own) => (own?.startsWith(ONLINE) ? null : own));
  void load(id, 0);
}

// What the video reports

export function onLoad(seconds: number, width = 0, height = 0) {
  if (width > 0 && height > 0) shape.set(width / height);
  duration.set(Number.isFinite(seconds) && seconds > 0 ? seconds : 0);
  setBuffering(false);
  ready.set(true);
  resumeAt = watcher?.startAt(resumeAt) ?? resumeAt;
  if (resumeAt > 0) jumpTo(resumeAt);
  resumeAt = 0;
  savePosition();
  injectPersonalNotesForCurrent();
  // Where the opening and the ending of an anime are. Other videos are not asked about: some anime
  // has a like title, and its times would skip what the user wants to see.
  skipSegments.set([]);
  skippedOnce = new Set();
  const it = untracked(item);
  const show = it && companion?.anime?.(it, untracked(episodeId));
  const key = untracked(playingKey);
  if (show?.names[0]) {
    void api
      .fetchSkipTimes(show.names[0], show.n)
      .then((segs) => {
        if (untracked(playingKey) === key) skipSegments.set(segs);
      })
      .catch(() => {});
  }
}

export function onProgress(at: number, total: number | null) {
  // Reports from before the jump to the resume point.
  if (resumeAt > 0) return;
  if (jump) {
    if (Math.abs(at - jump.to) > 2 && Date.now() < jump.until) return;
    jump = null;
  }
  position.set(at);
  // AniSkip auto-skip when enabled
  const seg = untracked(activeSkipSegment);
  if (seg && untracked(autoSkipIntro)) {
    const key = `${seg.skip_type}:${seg.start}`;
    if (!skippedOnce.has(key)) {
      skippedOnce.add(key);
      skipActiveSegment();
      return;
    }
  }
  if (watcher?.progress(at, untracked(duration))) return;
  // Not before this one runs: it would take from what this one starts with. Short ones are left sooner.
  if (at > (untracked(flows) ? 1 : 3) && !untracked(buffering)) warmNext();
  if (total && Number.isFinite(total)) duration.set(total);
  if (Math.abs(at - savedAt) >= 10) savePosition();
}

function jumpTo(seconds: number) {
  jump = { to: seconds, until: Date.now() + 4000 };
  video?.seek(seconds);
}

export function onError(text: string) {
  setBuffering(false);
  // An address that expired or a line that broke: a new address goes on from here, once for each place.
  const at = untracked(position);
  if (untracked(ready) && (mendedAt < 0 || Math.abs(at - mendedAt) > 10)) {
    mendedAt = at;
    again = true;
    void load(untracked(episodeId), at);
    return;
  }
  if (tryAgain() || ownPlayer()) return;
  giveUp(text === "resource unavailable" ? `网站没有给出这个视频${refusal()}，可以过一会儿重试` : text || "视频播放失败");
}

/** What the site answered instead, in brackets. */
function refusal(): string {
  try {
    const why = api.refused(untracked(playable)?.session_id ?? "");
    return why ? `（${why}）` : "";
  } catch {
    return "";
  }
}

/** 红果's file does not come: its own page has a player with streams of its own. */
function ownPlayer(): boolean {
  const p = untracked(playable);
  if (untracked(ready) || p?.page || untracked(quality) === WEB_PLAYER || !p?.qualities.some((q) => q.id === WEB_PLAYER)) return false;
  forced = true;
  setQuality(WEB_PLAYER, true);
  return true;
}
/** The quality that is a site's own page. */
const WEB_PLAYER = "web";
/** It was turned to without being asked for: the next one begins as usual. */
let forced = false;

export function onEnd() {
  position.set(duration());
  savePosition();
  if (watcher?.ended()) return void paused.set(true);
  if (untracked(tall) && untracked(loopOne)) return seek(0);
  // On to another drama only when asked.
  const to = untracked(() => neighbour(1)) ?? {};
  const onward = "episode" in to || "gate" in to || untracked(episodes).length < 2;
  if (untracked(autoNext) && onward && hasNext() && ("gate" in to || untracked(episodes).length > 1 || untracked(flows) || untracked(isLocal))) step(1);
  else paused.set(true);
}

// Controls

export function togglePlay() {
  if (!untracked(item) || untracked(gated)) return;
  const play = untracked(paused);
  if (play) {
    takeSound("video");
    if (untracked(duration) > 0 && untracked(position) >= untracked(duration) - 0.5) seek(0);
  } else savePosition();
  paused.set(!play);
}

export function seek(seconds: number) {
  const total = untracked(duration);
  const to = Math.max(0, total > 0 ? Math.min(seconds, total) : seconds);
  position.set(to);
  if (resumeAt > 0) resumeAt = to;
  else jumpTo(to);
}

export function setVolume(v: number, keep = save) {
  const to = Math.min(1, Math.max(0, v));
  volume.set(to);
  muted.set(to === 0);
  keep("volume", to.toFixed(2));
}

export function toggleMute() {
  if (untracked(muted) && untracked(volume) === 0) setVolume(0.5);
  else muted.update((m) => !m);
}

/** By as many seconds as the settings say. */
export const skipStepped = (by: 1 | -1) => skip(by * untracked(skipStep));

/** The user signed in to a platform: what plays from it goes on as their account may see it. */
export function accountChanged(platform: string) {
  const it = untracked(item);
  if (it?.platform !== platform || !untracked(() => signedIn(platform))) return;
  dropWarm();
  untracked(comments)?.reload();
  setAuthor(it, untracked(author)?.id || it.author_id);
  if (HOLDS_BACK.has(platform)) return void moreEpisodes(it);
  retry();
}

/** With an account there may be more of them: goes on with the first new one where the user waited for it. */
async function moreEpisodes(it: MediaItem) {
  const waited = untracked(gated);
  const last = untracked(episodes).at(-1)?.index ?? 0;
  const all = await api.episodes(it.platform, it.id).catch(() => []);
  if (untracked(item)?.id !== it.id) return;
  if (all.length > untracked(episodes).length) episodes.set(all);
  const next = all.find((e) => e.index > last);
  if (!waited) return retry();
  if (next) return playEpisode(next.id);
  say("登录好了，但网页版还是没有给出后面的集数");
}

/** The user moves by `seconds` or changes the sound or speed with a key: says what it came to. */
export function skip(seconds: number) {
  seek(untracked(position) + seconds);
  flash(`${seconds > 0 ? "快进" : "后退"} ${Math.abs(seconds)} 秒`);
}

export function louder(by: number) {
  setVolume(untracked(volume) + by, saveSoon);
  flash(`音量 ${Math.round(untracked(volume) * 100)}%`);
}

export function faster(by: 1 | -1) {
  const to = RATES[RATES.indexOf(untracked(rate)) + by];
  if (to) setRate(to);
  flash(`${untracked(rate)}× 倍速`);
}

/** It played to its end and waits. */
export const ended = computed(() => paused() && ready() && duration() > 0 && position() >= duration() - 0.5);

/** The title of what plays after this one. */
export const nextTitle = computed(() => {
  const to = neighbour(1);
  if (!to || "gate" in to) return "";
  return "episode" in to ? (episodes().find((e) => e.id === to.episode)?.title ?? "") : (lineUp()[to.at]?.title ?? "");
});

export function setRate(r: number) {
  rate.set(r);
  if (!keepOwn({ rate: r })) save("rate", String(r));
}

export function setFit(to: Fit) {
  fit.set(to);
  if (!keepOwn({ fit: to })) save("fit", to);
}

export function toggleDanmaku() {
  danmakuOn.update((d) => !d);
  save("danmaku", untracked(danmakuOn) ? "on" : "off");
}

type Beyond = { episode: string } | { at: number } | { gate: boolean };
function neighbour(by: 1 | -1): Beyond | null {
  const list = episodes();
  if (gated() && by === -1) return { gate: false };
  if (!gated() && by === 1 && heldBack() && (episodeId() || list[0]?.id) === list.at(-1)?.id) return { gate: true };
  if (list.length > 1) {
    const at = list.findIndex((e) => e.id === episodeId());
    const ep = list[at + by];
    if (at >= 0 && ep) return { episode: ep.id };
    if (at >= 0 && by === 1 && !tall()) return null;
  }
  // Not on to the next drama before its episodes are there.
  if (item()?.platform === "hongguo" && !known()) return null;
  return lineUp()[index() + by] ? { at: index() + by } : null;
}

export const hasNext = computed(() => neighbour(1) !== null);
export const hasPrevious = computed(() => neighbour(-1) !== null);

/** Short videos and dramas, which are swiped through as on their own sites. */
export const tall = computed(() => {
  const it = item();
  return !!it && (FLOWING.has(it.platform) || it.platform === "hongguo" || isShort(it));
});
/** A video is open. Asked instead of `item()`, the player stays as it is from one video to the next. */
export const playing = computed(() => item() !== null);
/** They can be swiped now. */
export const flows = computed(() => tall() && !wholePage() && !pip());
/** The picture stands alone: all that lies over it is put away. */
export const clean = computed(() => cleanView() && flows());

export function toggleClean() {
  if (!untracked(flows)) return;
  const on = !untracked(cleanView);
  setSwitch(cleanView, on);
  if (on) side.set(null);
  flash(on ? "已清屏，按 H 或动一下鼠标找回控件" : "控件已恢复", on ? 2600 : 900);
}

/** What a video shows of itself before it plays. */
export interface Beside {
  title: string;
  author: string;
  cover: string;
  /** Not a video but what the further episodes ask for. */
  gate?: boolean;
}

function faceOf(it: MediaItem, episode = ""): Beside {
  const part = episode ? (episodes().find((e) => e.id === episode)?.title ?? "") : "";
  // The "author" of a drama is what it is about.
  const author = it.platform === "hongguo" ? "" : it.author;
  return { title: [it.title, part].filter(Boolean).join(" · "), author, cover: it.cover_url };
}

export function here(): Beside | null {
  const it = item();
  return it && { ...faceOf(it, episodeId()), gate: gated() };
}

/** What comes next or came before. */
export function beside(by: 1 | -1): Beside | null {
  const to = neighbour(by);
  if (!to) return null;
  if ("gate" in to) return item() && { ...faceOf(item()!, episodeId()), gate: to.gate };
  const it = "at" in to ? lineUp()[to.at] : item();
  return it ? faceOf(it, "episode" in to ? to.episode : "") : null;
}

/** Changes with what plays. */
export const playingKey = computed(() => `${item()?.platform}|${item()?.id}|${episodeId()}${gated() ? "|gate" : ""}`);

/** Why there is nothing that way; asks again for more. */
export function edge(by: 1 | -1): string {
  if (by < 0) return "已经是第一个";
  if (untracked(episodes).length > 1) return "已经是最后一集";
  lookAhead();
  const waits = untracked(() => source()?.loadingMore() || tail()?.loading() || tail()?.loadingMore() || (item()?.platform === "hongguo" && !known()));
  return waits ? "正在加载更多" : "没有更多了";
}

let turner: ((by: 1 | -1) => void) | null = null;
/** What slides to the next video, while the player shows. */
export function setTurner(to: ((by: 1 | -1) => void) | null) {
  turner = to;
}

/** To the next or previous one, sliding there where videos are swiped through. */
export function step(by: 1 | -1) {
  if (turner && untracked(flows)) turner(by);
  else stepNow(by);
}

/** The next or previous episode; without episodes, the list's next or previous video. */
export function stepNow(by: 1 | -1) {
  const to = untracked(() => neighbour(by));
  if (!to) return;
  if ("gate" in to) {
    if (to.gate) savePosition();
    paused.set(to.gate);
    gated.set(to.gate);
    // Seen to its end, it would only end again.
    if (!to.gate && untracked(duration) > 0 && untracked(position) >= untracked(duration) - 0.5) seek(0);
  } else if ("episode" in to) playEpisode(to.episode);
  else show(untracked(lineUp), to.at);
}

export function favoriteCurrent() {
  const it = untracked(item);
  if (!it) return;
  const category: FavoriteCategory = it.platform === "hongguo" ? "drama" : "video";
  toggleFavorite({
    category,
    platform: it.platform,
    item_id: it.id,
    title: it.title,
    author: it.author,
    cover_url: it.cover_url,
  });
}

export const currentIsFavorite = computed(() => {
  const it = item();
  return !!it && isFavorite(it.platform, it.id);
});

export function downloadCurrent() {
  const it = untracked(item);
  const p = untracked(playable);
  if (!it || !p) return;
  if (untracked(isLocal)) return say("这个视频就在你的电脑里");
  if (p.page) return say("这个视频在网页里播放，不能下载");
  const ep = untracked(episodes).find((e) => e.id === untracked(episodeId));
  void download(it.platform, it.id, untracked(episodeId), ep ? `${it.title} ${ep.title}` : it.title);
}

onSilence("video", () => {
  if (untracked(item) && !untracked(paused)) {
    savePosition();
    paused.set(true);
  }
});

/** The phone was told of what plays. */
let told = false;
// Phone Wireless Remote Control + Live Companion Subtitle Screen loop
setInterval(() => {
  try {
    const it = untracked(item);
    if (it) {
      const pos = untracked(position);
      const allCues = untracked(cues);
      const ms = (pos - untracked(subtitleShift)) * 1000;
      const idx = allCues.findIndex((c) => c.start_ms <= ms && ms < c.end_ms);
      const nearby = idx >= 0 ? allCues.slice(Math.max(0, idx - 1), idx + 3).map((c) => c.text) : [];
      api.remoteUpdateNowPlaying({
        title: it.title,
        platform: it.platform,
        item_id: it.id,
        episode_id: untracked(episodeId),
        position: pos,
        duration: untracked(duration),
        paused: untracked(paused),
        rate: untracked(rate),
        subtitle_text: untracked(line),
        cues_nearby: nearby,
      });
      told = true;
    } else if (told) {
      api.remoteUpdateNowPlaying(null);
      told = false;
    }
    const cmds = api.remotePollPlayerCommands();
    for (const cmd of cmds) {
      if (cmd.action === "toggle_play") togglePlay();
      else if (cmd.action === "seek_delta") skip(cmd.value ?? 10);
      else if (cmd.action === "set_rate" && cmd.value) setRate(cmd.value);
      else if (cmd.action === "skip_op") {
        if (untracked(activeSkipSegment)) skipActiveSegment();
        else skip(85);
      } else if (cmd.action === "next_ep") step(1);
      else if (cmd.action === "prev_ep") step(-1);
      else if (cmd.action === "volume_delta") louder(cmd.value ?? 0.1);
    }
  } catch {
    // ignore when engine not ready
  }
}, 900);
