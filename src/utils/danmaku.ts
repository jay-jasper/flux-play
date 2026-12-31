import type { DanmakuItem } from "../bridge/engine";

export interface Placed {
  text: string;
  color: string;
  /** In seconds of the video. */
  start: number;
  end: number;
  lane: number;
  width: number;
  /** It stays in the middle, at the top or the bottom, instead of crossing. */
  fixed: "top" | "bottom" | null;
}

const SIGNS: Record<string, string> = { "&lt;": "<", "&gt;": ">", "&quot;": '"', "&#39;": "'", "&apos;": "'", "&nbsp;": " ", "&amp;": "&" };
/** Some were written down with their signs spelled out, even twice. */
const plain = (text: string) => (text.includes("&") ? text.replace(/&amp;/g, "&").replace(/&(lt|gt|quot|#39|apos|nbsp|amp);/g, (m) => SIGNS[m]!) : text).trim();

/** What the user wants to see of them. */
export interface Wanted {
  top: boolean;
  bottom: boolean;
  colored: boolean;
  /** One that says any of these is left out; `/…/` is a pattern. */
  blocked: string[];
  /** Those that cross; shown unless told. */
  scroll?: boolean;
  merged?: boolean;
}

/** The pattern a blocked word of the form `/…/` is; `null` for a broken one, `undefined` for a plain word. */
export function patternOf(word: string): RegExp | null | undefined {
  if (word.length < 3 || !word.startsWith("/") || !word.endsWith("/")) return undefined;
  try {
    return new RegExp(word.slice(1, -1), "i");
  } catch {
    return null;
  }
}

/** The same words within this many milliseconds are one. */
const SAME_MS = 12_000;

/** Those that say the same within moments as the first of them, with how many there were. */
export function mergeDanmaku(items: DanmakuItem[]): DanmakuItem[] {
  const firsts = new Map<string, { at: number; time: number }>();
  const out: DanmakuItem[] = [];
  const many: number[] = [];
  for (const d of [...items].sort((a, b) => a.time_ms - b.time_ms)) {
    // `哈哈哈` and `哈哈哈哈哈` say the same.
    const key = `${d.mode === 4 || d.mode === 5 ? d.mode : 1}|${d.text.trim().toLowerCase().replace(/(.)\1{2,}/gu, "$1$1$1")}`;
    const first = firsts.get(key);
    if (first && d.time_ms - first.time <= SAME_MS) {
      many[first.at]!++;
      continue;
    }
    firsts.set(key, { at: out.length, time: d.time_ms });
    out.push(d);
    many.push(1);
  }
  return out.map((d, i) => (many[i]! > 1 ? { ...d, text: `${d.text.trim()} ×${many[i]}` } : d));
}

export function wantedOnly(items: DanmakuItem[], want: Wanted): DanmakuItem[] {
  const patterns = want.blocked.map(patternOf);
  const blocked = want.blocked.filter((_, i) => patterns[i] === undefined).map((w) => w.toLowerCase());
  const left = items.filter((d) => {
    if (want.scroll === false && d.mode !== 4 && d.mode !== 5) return false;
    if ((d.mode === 5 && !want.top) || (d.mode === 4 && !want.bottom)) return false;
    if (!want.colored && (d.color_rgb & 0xffffff) !== 0xffffff) return false;
    const text = d.text.toLowerCase();
    return !blocked.some((w) => text.includes(w)) && !patterns.some((p) => p?.test(d.text));
  });
  return want.merged ? mergeDanmaku(left) : left;
}

const STAYING = 4;

function widthOf(text: string, font: number): number {
  let w = 0;
  for (const ch of text) w += ch.charCodeAt(0) < 0x2e80 ? font * 0.68 : font;
  return w;
}

/** The room comments fly through, and how. */
export interface Stage {
  width: number;
  lanes: number;
  font: number;
  /** One of usual length takes so many seconds to cross; all go equally fast, so none catches up. */
  secs: number;
  most?: number;
}
/** Points a second. */
export const speedOn = (s: Pick<Stage, "width" | "font" | "secs">) => (s.width + 8 * s.font) / s.secs;

const GAP = 24;

/** Gives comments, told in the order of their time, a lane where they overlap none. */
export function lanesOf(stage: Stage): (d: DanmakuItem) => Placed | null {
  const { width, lanes, font, most = Infinity } = stage;
  const speed = speedOn(stage);
  /** When a lane has room at the right again, and when it is empty. */
  const enters: number[] = new Array(lanes).fill(0);
  const empty: number[] = new Array(lanes).fill(0);
  /** When a lane is free of comments that stay at the top. */
  const top: number[] = new Array(lanes).fill(0);
  const bottom: number[] = new Array(Math.min(4, lanes)).fill(0);
  /** When those in view are gone. */
  let shown: number[] = [];
  return (d) => {
    const start = d.time_ms / 1000;
    const text = plain(d.text);
    if (!text) return null;
    if (most < Infinity) {
      shown = shown.filter((end) => end > start);
      if (shown.length >= most) return null;
    }
    const w = widthOf(text, font);
    const base = { text, width: w, start, color: `#${(d.color_rgb & 0xffffff).toString(16).padStart(6, "0")}` };
    if (d.mode === 4 || d.mode === 5) {
      const ends = d.mode === 5 ? top : bottom;
      const lane = ends.findIndex((end, i) => end <= start && (ends === bottom || (i < Math.max(4, lanes / 2) && empty[i]! <= start)));
      if (lane < 0) return null;
      const end = (ends[lane] = start + STAYING);
      if (most < Infinity) shown.push(end);
      return { ...base, end, lane, fixed: d.mode === 5 ? "top" : "bottom" };
    }
    const lane = enters.findIndex((free, i) => free <= start && top[i]! <= start);
    if (lane < 0) return null;
    enters[lane] = start + (w + GAP) / speed;
    const end = (empty[lane] = start + (width + w) / speed);
    if (most < Infinity) shown.push(end);
    return { ...base, end, lane, fixed: null };
  };
}

/** Those of `items` that find a lane. */
export function layDanmaku(items: DanmakuItem[], stage: Stage): Placed[] {
  const place = lanesOf(stage);
  return [...items].sort((a, b) => a.time_ms - b.time_ms).flatMap((d) => place(d) ?? []);
}
