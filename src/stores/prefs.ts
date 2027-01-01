import { signal, untracked, type Signal } from "nsh";
import { save, saved } from "./app";

/** How videos play and danmaku look, as the user set it in the settings. */

export const autoNext = signal(true);
export const resume = signal(true);
/** Finds and loads the next video while one plays. */
export const loadAhead = signal(true);

/** 抖音 and TikTok open playing, as on a phone, not with their list. */
export const playFirst = signal(true);
/** A short video plays again at its end, not the next one. */
export const loopOne = signal(false);
/** Short videos and dramas show the picture alone, their controls put away. */
export const cleanView = signal(false);
/** What is watched, heard and read is remembered. */
export const keepHistory = signal(true);

/** The seconds the arrow keys move by. */
export const skipStep = signal(5);
/** How fast a short video plays while it is held. */
export const holdRate = signal(2);

/** The height videos start in where the platform offers it; empty for the best. */
export const usualQuality = signal("");
/** The same height in each platform's words. */
const QUALITY_IDS: Record<string, Record<string, string>> = {
  youtube: { "1080": "1080P", "720": "720P", "480": "480P", "360": "360P" },
  bilibili: { "1080": "80", "720": "64", "480": "32", "360": "16" },
};
export const usualQualityOf = (platform: string) => QUALITY_IDS[platform]?.[usualQuality()] ?? "";

/** The side of the window the rail is at. */
export type Side = "left" | "right";
export const railSide = signal<Side>("left");
/** The rail waits past the window's edge until the pointer comes to it. */
export const railHides = signal(true);

/** In points. */
export const danmakuSize = signal(20);
export const danmakuOpacity = signal(1);
/** The share of the picture they may cover, from the top. */
export const danmakuArea = signal(0.7);
/** The seconds one takes to cross. */
export const danmakuCrossing = signal(9);
/** The kinds that are shown. */
export const danmakuTop = signal(true);
export const danmakuBottom = signal(true);
export const danmakuColored = signal(true);
/** One that says any of these is not shown. */
export const danmakuBlocked = signal<string[]>([]);

/** Those that cross; the ones that stay have switches of their own. */
export const danmakuScroll = signal(true);
/** The same words said by many within moments are shown once, with how many. */
export const danmakuMerged = signal(true);
/** At once; `MOST_DANMAKU` for no limit. */
export const MOST_DANMAKU = 80;
export const danmakuMost = signal(MOST_DANMAKU);
export const danmakuWeight = signal(600);
/** What sets the letters off from the picture. */
export type Edge = "shadow" | "outline" | "none";
export const danmakuEdge = signal<Edge>("shadow");
export const EDGES: { value: Edge; title: string }[] = [{ value: "shadow", title: "阴影" }, { value: "outline", title: "描边" }, { value: "none", title: "无" }];
export const edgeOf = (e: Edge) =>
  e === "none" ? undefined : e === "shadow" ? "0 1px 2px rgba(0,0,0,0.9)" : "1px 0 0 #000, -1px 0 0 #000, 0 1px 0 #000, 0 -1px 0 #000";

// The player's own look

/** Speed, picture and quality are remembered for each platform on its own. */
export const byPlatform = signal(true);
/** In points; at `WIDEST` it goes from edge to edge. */
export const WIDEST = 1400;
export const barWidth = signal(920);
export const barOpacity = signal(1);
export const barScale = signal(1);
/** At the window's lower edge, not floating over the picture. */
export const barDocked = signal(false);
/** The seconds the controls stay after the pointer rests. */
export const hideAfter = signal(2.5);
export const subtitleSize = signal(20);
/** How dark the ground behind them is. */
export const subtitleGround = signal(0.58);
/** From the lower edge, in points. */
export const subtitleLift = signal(36);
export const subtitleColor = signal("#ffffff");
export const SUBTITLE_COLORS = [{ value: "#ffffff", title: "白" }, { value: "#ffe27a", title: "黄" }, { value: "#8fe9ff", title: "青" }, { value: "#b6f7a8", title: "绿" }];
/** Two colours the play button runs between; the first is the progress. */
export const ACCENTS: { value: string; title: string; colors: [string, string] }[] = [
  { value: "ice", title: "冰蓝", colors: ["#6fe9ff", "#6fb4ff"] },
  { value: "violet", title: "紫", colors: ["#d0a8ff", "#8f8bff"] },
  { value: "rose", title: "粉", colors: ["#ffb3cf", "#ff7fa6"] },
  { value: "amber", title: "橙", colors: ["#ffd98a", "#ffa857"] },
  { value: "mint", title: "绿", colors: ["#a5f5cf", "#4fd6a0"] },
];
export const accent = signal("ice");
export const accentColors = () => (ACCENTS.find((a) => a.value === accent()) ?? ACCENTS[0]!).colors;

/** What may stand at the right of the controls. */
export const BAR = {
  danmaku: "弹幕",
  source: "片源",
  subtitle: "字幕",
  rate: "倍速",
  fit: "画面比例",
  loop: "A-B 循环",
  frames: "逐帧",
  shot: "截图",
  timer: "定时停止",
  download: "下载",
  pip: "小窗",
  tune: "播放设置",
  full: "全屏",
} as const;
export type BarPart = keyof typeof BAR;
const ALL_PARTS = Object.keys(BAR) as BarPart[];
export const BAR_SETS: { value: string; title: string; parts: BarPart[] }[] = [
  { value: "plain", title: "简洁", parts: ["danmaku", "subtitle", "tune", "full"] },
  { value: "usual", title: "标准", parts: ["danmaku", "source", "subtitle", "rate", "fit", "download", "pip", "tune", "full"] },
  { value: "all", title: "全部", parts: ALL_PARTS },
];
export const barParts = signal<BarPart[]>(BAR_SETS[1]!.parts);
export function setBarParts(parts: BarPart[]) {
  barParts.set(parts);
  save("bar_parts", JSON.stringify(parts));
}
/** One step to the left or right among those shown. */
export function moveBarPart(part: BarPart, by: 1 | -1) {
  const all = [...untracked(barParts)];
  const at = all.indexOf(part);
  const other = all[at + by];
  if (at < 0 || !other) return;
  all[at + by] = part;
  all[at] = other;
  setBarParts(all);
}

const SWITCHES: [string, Signal<boolean>][] = [
  ["auto_next", autoNext],
  ["resume", resume],
  ["load_ahead", loadAhead],
  ["play_first", playFirst],
  ["loop_one", loopOne],
  ["clean_view", cleanView],
  ["keep_history", keepHistory],
  ["rail_hides", railHides],
  ["danmaku_top", danmakuTop],
  ["danmaku_bottom", danmakuBottom],
  ["danmaku_colored", danmakuColored],
  ["danmaku_scroll", danmakuScroll],
  ["danmaku_merged", danmakuMerged],
  ["by_platform", byPlatform],
  ["bar_docked", barDocked],
];
/** With the least and the most each may be. */
const NUMBERS: [string, Signal<number>, number, number][] = [
  ["danmaku_size", danmakuSize, 14, 32],
  ["danmaku_opacity", danmakuOpacity, 0.2, 1],
  ["danmaku_area", danmakuArea, 0.25, 1],
  ["danmaku_crossing", danmakuCrossing, 5, 14],
  ["danmaku_most", danmakuMost, 5, MOST_DANMAKU],
  ["danmaku_weight", danmakuWeight, 400, 800],
  ["bar_width", barWidth, 640, WIDEST],
  ["bar_opacity", barOpacity, 0.3, 1],
  ["bar_scale", barScale, 0.8, 1.2],
  ["hide_after", hideAfter, 1, 10],
  ["subtitle_size", subtitleSize, 14, 44],
  ["subtitle_ground", subtitleGround, 0, 0.9],
  ["subtitle_lift", subtitleLift, 12, 240],
  ["skip_step", skipStep, 5, 60],
  ["hold_rate", holdRate, 1.25, 3],
];
/** With what each may be. */
const CHOICES: [string, Signal<string>, string[]][] = [
  ["danmaku_edge", danmakuEdge as unknown as Signal<string>, EDGES.map((e) => e.value)],
  ["subtitle_color", subtitleColor, SUBTITLE_COLORS.map((c) => c.value)],
  ["accent", accent, ACCENTS.map((a) => a.value)],
];
const USUAL_CHOICES = CHOICES.map(([, s]) => untracked(s));
const USUAL_SWITCHES = SWITCHES.map(([, s]) => untracked(s));
const USUAL_NUMBERS = NUMBERS.map(([, s]) => untracked(s));

export function setSwitch(which: Signal<boolean>, on: boolean) {
  which.set(on);
  const key = SWITCHES.find(([, s]) => s === which)?.[0];
  if (key) save(key, on ? "on" : "off");
}

export function setNumber(which: Signal<number>, to: number) {
  which.set(to);
  const key = NUMBERS.find(([, s]) => s === which)?.[0];
  if (key) save(key, String(to));
}

export function setChoice<T extends string>(which: Signal<T>, to: T) {
  which.set(to);
  const key = CHOICES.find(([, s]) => s === (which as unknown as Signal<string>))?.[0];
  if (key) save(key, to);
}

export function setUsualQuality(to: string) {
  usualQuality.set(to);
  save("quality", to);
}

export function setRailSide(to: Side) {
  railSide.set(to);
  save("rail_side", to);
}

export function setBlocked(words: string[]) {
  danmakuBlocked.set(words);
  save("danmaku_blocked", JSON.stringify(words));
}

function words(json: string): string[] {
  try {
    const list: unknown = JSON.parse(json || "[]");
    return Array.isArray(list) ? list.filter((w): w is string => typeof w === "string") : [];
  } catch {
    return [];
  }
}

/** Takes what is saved, the usual for the rest. */
export function restorePrefs() {
  SWITCHES.forEach(([key, s], i) => s.set(saved(key) ? saved(key) === "on" : USUAL_SWITCHES[i]!));
  NUMBERS.forEach(([key, s, least, most], i) => {
    const v = Number(saved(key) || NaN);
    s.set(v >= least && v <= most ? v : USUAL_NUMBERS[i]!);
  });
  CHOICES.forEach(([key, s, all], i) => s.set(all.includes(saved(key)) ? saved(key) : USUAL_CHOICES[i]!));
  const parts = words(saved("bar_parts")).filter((w): w is BarPart => w in BAR);
  barParts.set(saved("bar_parts") ? [...new Set(parts)] : BAR_SETS[1]!.parts);
  usualQuality.set(saved("quality"));
  railSide.set(saved("rail_side") === "right" ? "right" : "left");
  danmakuBlocked.set(words(saved("danmaku_blocked")));
  hiddenModules.set(readHiddenModules());
}

const HIDDEN_MODULES_KEY = "rail_hidden_modules";
function readHiddenModules(): string[] {
  try {
    const arr = JSON.parse(saved(HIDDEN_MODULES_KEY) || "[]");
    return Array.isArray(arr) ? (arr as string[]) : [];
  } catch {
    return [];
  }
}
export const hiddenModules = signal<string[]>([]);
export function setHiddenModules(ids: string[]) {
  hiddenModules.set(ids);
  save(HIDDEN_MODULES_KEY, JSON.stringify(ids));
}
export const isModuleVisible = (id: string) => id === "home" || id === "settings" || !hiddenModules().includes(id);
export function toggleModuleVisible(id: string) {
  if (id === "home" || id === "settings") return;
  const cur = untracked(hiddenModules);
  const next = cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id];
  setHiddenModules(next);
}

/** The keys of the player's look and of danmaku, to be reset on their own. */
const LOOK = /^(bar_|hide_after|subtitle_|accent)/;
const COMMENTS = /^danmaku_/;
export function resetSome(what: "look" | "danmaku") {
  const of = what === "look" ? LOOK : COMMENTS;
  for (const key of [...SWITCHES, ...NUMBERS, ...CHOICES].map(([k]) => k).concat("bar_parts")) if (of.test(key)) save(key, "");
  restorePrefs();
}

export function resetPrefs() {
  for (const key of [...CHOICES.map(([k]) => k), "bar_parts", ...SWITCHES.map(([k]) => k), ...NUMBERS.map(([k]) => k), "quality", "rail_side", "danmaku_blocked"]) save(key, "");
  restorePrefs();
}
