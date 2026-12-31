import { computed, signal, untracked } from "nsh";
import { api, message } from "../bridge/engine";
import { clock } from "../utils/format";
import { save, saved, say } from "./app";
import * as player from "./player";
import { autoNext } from "./prefs";
import { pauseAll } from "./sound";
import { pageNow } from "../web/video";

/** What can be done with what plays, beyond playing it. */

// The picture

export const brightness = signal(1);
export const zoom = signal(1);
export const mirrored = signal(false);
/** A quarter turn each. */
export const turns = signal(0);
/** Anime4K / crisp upscale contrast & edge enhancement toggle. */
export const anime4k = signal(false);
/** Voice clarity boost & smart silence skip toggles. */
export const voiceBoost = signal(false);
export const silenceSkip = signal(false);
export const pictureChanged = computed(() => brightness() !== 1 || zoom() !== 1 || mirrored() || turns() !== 0 || anime4k());
export function resetPicture() {
  brightness.set(1);
  zoom.set(1);
  mirrored.set(false);
  turns.set(0);
  anime4k.set(false);
}

/** How a picture of `shape` in a room is turned, mirrored and enlarged; a quarter turn is made to fit again. */
export function transformOf(room: { width: number; height: number }, shape: number): string | undefined {
  if (zoom() === 1 && !mirrored() && turns() === 0) return undefined;
  let scale = zoom();
  if (turns() % 2 === 1 && shape > 0 && room.width > 0 && room.height > 0) {
    const wide = Math.min(room.width, room.height * shape);
    scale *= Math.min(room.height / wide, room.width / (wide / shape));
  }
  return `rotate(${turns() * 90}deg) scale(${(mirrored() ? -scale : scale).toFixed(4)}, ${scale.toFixed(4)})`;
}

// A part again and again

export const loopFrom = signal<number | null>(null);
export const loopTo = signal<number | null>(null);
/** Marks the start, then the end, then lets go. */
export function markLoop() {
  const at = untracked(player.position);
  const from = untracked(loopFrom);
  if (from === null) {
    loopFrom.set(at);
    return player.flash(`循环起点 ${clock(at)}，到终点再按一次`, 1800);
  }
  if (untracked(loopTo) !== null) return endLoop();
  if (at < from + 1) return player.flash("终点要在起点后面至少 1 秒", 1800);
  loopTo.set(at);
  player.flash(`循环 ${clock(from)} – ${clock(at)}`, 1800);
  player.seek(from);
}
export function endLoop() {
  loopFrom.set(null);
  loopTo.set(null);
  player.flash("已取消循环");
}

// Openings and endings

interface Skips {
  /** Where the opening ends. */
  intro?: number;
  /** How long before the end the ending begins: episodes differ in length. */
  outro?: number;
}
const SKIPS = "series_skips";
function read(): Record<string, Skips> {
  try {
    return JSON.parse(saved(SKIPS) || "{}") as Record<string, Skips>;
  } catch {
    return {};
  }
}
const kept = signal<Record<string, Skips> | null>(null);
const all = () => kept() ?? read();
/** What shares its opening: a series, or a folder of this computer. */
const series = computed(() => {
  const it = player.item();
  if (!it) return "";
  if (it.platform === "local") return `local|${it.id.slice(0, Math.max(0, it.id.lastIndexOf("/")))}`;
  return player.episodes().length > 1 ? `${it.platform}|${it.id}` : "";
});
export const canSkip = computed(() => series() !== "");
export const skips = computed<Skips>(() => all()[series()] ?? {});
function setSkips(to: Skips) {
  const key = untracked(series);
  if (!key) return;
  const { [key]: old, ...others } = untracked(all);
  const next = Object.fromEntries([...Object.entries(others), [key, { ...old, ...to }]].slice(-300));
  kept.set(next);
  save(SKIPS, JSON.stringify(next));
}
export function markIntro() {
  const at = Math.round(untracked(player.position));
  if (at < 1) return say("先播放到片头结束的地方");
  setSkips({ intro: at });
  say(`以后每一集从 ${clock(at)} 开始`);
}
export function markOutro() {
  const left = Math.round(untracked(player.duration) - untracked(player.position));
  if (untracked(player.duration) <= 0 || left < 1) return say("先播放到片尾开始的地方");
  setSkips({ outro: left });
  say(`以后每一集在结束前 ${clock(left)} 换下一集`);
}
export const clearIntro = () => setSkips({ intro: 0 });
export const clearOutro = () => setSkips({ outro: 0 });

// Stopping in time

export const SLEEPS = [15, 30, 45, 60, 90];
/** The minutes chosen; `end` for the end of what plays, empty for never. */
export const sleep = signal("");
let bed: ReturnType<typeof setTimeout> | undefined;
export function setSleep(to: string) {
  clearTimeout(bed);
  sleep.set(to);
  if (!to) return;
  player.flash(to === "end" ? "放完这一个就停" : `${to} 分钟后停止播放`, 1600);
  if (to === "end") return;
  bed = setTimeout(() => {
    sleep.set("");
    pauseAll();
    say("时间到了，已经停下");
  }, Number(to) * 60_000);
}

// Timing of words

/** By how many seconds danmaku come later: those of another site may be of another cut. */
export const danmakuShift = signal(0);

// Single pictures

const FRAME = 1 / 24;
export function stepFrame(by: 1 | -1) {
  if (!untracked(player.item) || untracked(player.wholePage)) return;
  if (!untracked(player.paused)) player.togglePlay();
  player.seek(untracked(player.position) + by * FRAME);
}

export const shooting = signal(false);
export async function shoot() {
  const p = untracked(player.playable);
  const it = untracked(player.item);
  if (!p || !it || untracked(shooting)) return;
  const at = untracked(player.position);
  const part = untracked(player.episodes).find((e) => e.id === untracked(player.episodeId))?.title ?? "";
  shooting.set(true);
  try {
    const name = [it.title.slice(0, 50), part, `${clock(at).replace(/:/g, "-")}.${Math.floor((at % 1) * 100).toString().padStart(2, "0")}`].filter(Boolean).join(" ");
    let file: string;
    if (p.page) {
      const { data, why } = (await pageNow.shoot?.()) ?? {};
      if (!data) return say(`没能截图：${why ?? "网页还没有准备好"}`);
      file = api.savePicture(data, name);
    } else file = await api.saveFrame(p.url, at, name);
    say(`截图已存到 ${file}`);
  } catch (e) {
    say(`没能截图：${message(e)}`);
  } finally {
    shooting.set(false);
  }
}

let last = 0;
let of = "";
let title = "";
player.setWatcher({
  startAt(from) {
    const key = untracked(player.playingKey);
    if (key !== of) {
      of = key;
      loopFrom.set(null);
      loopTo.set(null);
      danmakuShift.set(0);
      player.subtitleShift.set(0);
      const now = `${untracked(player.item)?.platform}|${untracked(player.item)?.id}`;
      if (now !== title) {
        title = now;
        zoom.set(1);
        mirrored.set(false);
        turns.set(0);
      }
    }
    last = from;
    const intro = untracked(skips).intro ?? 0;
    const total = untracked(player.duration);
    if (intro <= 0 || from >= intro || (total > 0 && intro > total / 2)) return from;
    player.flash("已跳过片头", 1600);
    return (last = intro);
  },
  progress(at, total) {
    const before = last;
    last = at;
    const from = untracked(loopFrom);
    const to = untracked(loopTo);
    if (from !== null && to !== null && at >= to) {
      player.seek(from);
      return true;
    }
    // Only as it plays into the ending: who jumps there wants to see it.
    const outro = untracked(skips).outro ?? 0;
    const ending = total - outro;
    if (outro <= 0 || total <= 0 || ending < total / 2 || !untracked(autoNext) || !untracked(player.hasNext)) return false;
    if (before >= ending || at < ending || at - before > 3) return false;
    player.flash("已跳过片尾", 1600);
    player.onEnd();
    return true;
  },
  ended() {
    if (untracked(sleep) !== "end") return false;
    sleep.set("");
    return true;
  },
});
