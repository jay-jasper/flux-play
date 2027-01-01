import { signal, untracked } from "nsh";
import { api, message } from "../bridge/engine";
import { generateWatchBuddyComment } from "./ai";
import { save, saved, say } from "./app";
import * as player from "./player";

export type BuddyPersona = "off" | "roast" | "otaku" | "critic" | "brave";

export const BUDDY_PERSONAS: { value: BuddyPersona; title: string; prompt: string; color: number }[] = [
  { value: "off", title: "关闭", prompt: "", color: 0xffffff },
  {
    value: "roast",
    title: "毒舌吐槽",
    prompt: "你是毒舌搞笑弹幕老哥，根据当前台词发 1 条 15 字以内的犀利爆笑吐槽弹幕，不要引号。",
    color: 0xfbbf24,
  },
  {
    value: "otaku",
    title: "二次元搭子",
    prompt: "你是热情可爱的二次元追番搭子，根据当前台词发 1 条 15 字以内的发癫/玩梗/嗑糖弹幕，不要引号。",
    color: 0x38bdf8,
  },
  {
    value: "critic",
    title: "拉片影评",
    prompt: "你是专业电影/动画拉片影评人，根据当前台词发 1 条 18 字以内的精辟伏笔或演出点评弹幕，不要引号。",
    color: 0x34d399,
  },
  {
    value: "brave",
    title: "高能护体",
    prompt: "你是专门陪人看恐怖/紧张剧情的弹幕护体兄弟，发 1 条 15 字以内的搞笑壮胆/破功弹幕，不要引号。",
    color: 0xf472b6,
  },
];

export const buddyPersona = signal<BuddyPersona>("off");
export const stripMarks = signal<number[]>([]);
export const stitching = signal(false);

// ---- Spoiler shield: comments that say any of these words are left out ----
export const SPOILER_DEFAULTS = [
  "剧透",
  "凶手是",
  "幕后黑手",
  "最后死了",
  "领便当",
  "后面会死",
  "其实是反派",
  "结局是",
  "被刀了",
  "黑化了",
  "spoiler",
  "dies at",
  "the killer is",
];
export const spoilerShield = signal(saved("spoiler_shield_v1") === "1");
export const spoilerCustom = signal(saved("spoiler_custom_v1") || "");

export function toggleSpoilerShield() {
  const next = !untracked(spoilerShield);
  spoilerShield.set(next);
  save("spoiler_shield_v1", next ? "1" : "0");
  player.flash(next ? "含剧透词的弹幕不再显示" : "已恢复全部弹幕", 1300);
}

export function activeSpoilerWords(): string[] {
  if (!spoilerShield()) return [];
  const extra = spoilerCustom()
    .split(/[,，\n]/)
    .map((s) => s.trim())
    .filter(Boolean);
  return [...SPOILER_DEFAULTS, ...extra];
}

// ---- Personal Rewatch Timeline Danmaku Notes ----
const NOTES_KEY = "personal_danmaku_notes_v1";
export interface PersonalNote {
  time_ms: number;
  text: string;
}

function readNotesMap(): Record<string, PersonalNote[]> {
  try {
    return JSON.parse(saved(NOTES_KEY) || "{}") as Record<string, PersonalNote[]>;
  } catch {
    return {};
  }
}

export function currentVideoNoteKey(): string {
  const it = untracked(player.item);
  if (!it) return "";
  return `${it.platform}|${it.id}|${untracked(player.episodeId)}`;
}

export function addPersonalNote(rawText: string) {
  const text = rawText.trim();
  const key = currentVideoNoteKey();
  if (!text || !key) return;
  const time_ms = Math.round(untracked(player.position) * 1000);
  const all = readNotesMap();
  const list = [...(all[key] ?? []), { time_ms, text }];
  all[key] = list;
  save(NOTES_KEY, JSON.stringify(all));
  player.danmaku.update((dm) => [
    ...dm,
    // As it is put in the next time, so that it does not come twice.
    { time_ms, text: OWN + text, color_rgb: 0xfde047, mode: 4 },
  ]);
  say("已记下时间轴弹幕笔记，下次二刷到这一秒会自动飘出！");
}

const OWN = "★ [我的笔记] ";
/** Puts the notes among the comments, once however often it is asked for. */
export function injectPersonalNotesForCurrent() {
  const notes = readNotesMap()[currentVideoNoteKey()];
  if (!notes?.length) return;
  const there = new Set(untracked(player.danmaku).filter((d) => d.text.startsWith(OWN)).map((d) => `${d.time_ms} ${d.text}`));
  const fresh = notes.map((n) => ({ time_ms: n.time_ms, text: OWN + n.text, color_rgb: 0xfde047, mode: 4 })).filter((d) => !there.has(`${d.time_ms} ${d.text}`));
  if (fresh.length > 0) player.danmaku.update((dm) => [...dm, ...fresh]);
}

export function addStripMark() {
  const pos = untracked(player.position);
  const cur = untracked(stripMarks);
  if (cur.length >= 6) return say("最多收录 6 个画面，可以拼成长图了");
  stripMarks.set([...cur, Math.round(pos * 10) / 10]);
  player.flash(`已收录第 ${cur.length + 1} 个画面`, 1100);
}

export function clearStripMarks() {
  stripMarks.set([]);
}

export async function exportSubtitleStrip() {
  const p = untracked(player.playable);
  const it = untracked(player.item);
  const marks = untracked(stripMarks);
  if (!p || p.page || !it) return say("这个视频在网页里播放，不能拼图");
  if (marks.length < 2) return say("请先收录至少 2 个画面");
  stitching.set(true);
  player.flash(`正在拼接 ${marks.length} 个画面`, 2200);
  try {
    const out = await api.stitchSubtitleStrip(p.url, marks, it.title);
    stripMarks.set([]);
    // The player draws those of a file or the platform over the picture.
    say(`长图已保存：${out}${untracked(player.line) ? "（外挂字幕不在画面里，图上不会有）" : ""}`);
  } catch (e) {
    say(`拼接失败：${message(e)}`);
  } finally {
    stitching.set(false);
  }
}

// AI Watch Buddy live danmaku injection loop (every 22s while playing)
let lastBuddyLine = "";
/** What it failed with was said already. */
let buddyFailed = "";
setInterval(() => {
  const p = untracked(buddyPersona);
  if (p === "off") return;
  const it = untracked(player.item);
  if (!it || untracked(player.paused)) return;
  const sub = untracked(player.line);
  if (sub && sub === lastBuddyLine) return;
  lastBuddyLine = sub;
  const cfg = BUDDY_PERSONAS.find((b) => b.value === p);
  if (!cfg || !cfg.prompt) return;
  void generateWatchBuddyComment(cfg.prompt, it.title, sub)
    .then((text) => {
      buddyFailed = "";
      if (!text || untracked(buddyPersona) === "off" || untracked(player.item)?.id !== it.id) return;
      const nowMs = Math.round(untracked(player.position) * 1000) + 350;
      player.danmaku.update((list) => [
        ...list,
        { time_ms: nowMs, text: `[AI搭子] ${text}`, color_rgb: cfg.color, mode: 1 },
      ]);
    })
    .catch((e) => {
      const why = message(e);
      if (why === buddyFailed) return;
      buddyFailed = why;
      say(`AI 搭子没有说话：${why}`);
    });
}, 22000);
