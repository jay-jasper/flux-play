import { signal, untracked } from "nsh";
import { api, message, type MediaItem } from "../bridge/engine";
import { generateWatchBuddyComment } from "./ai";
import { save, saved, say } from "./app";
import { favorites, history } from "./library";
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
export const endlessRadio = signal(false);

// ---- AI Spoiler Shield ----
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
  player.flash(next ? "🛡️ 已开启防剧透弹幕护盾" : "已关闭防剧透护盾", 1300);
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
    { time_ms: time_ms + 200, text: `★ [我的笔记] ${text}`, color_rgb: 0xfde047, mode: 4 },
  ]);
  say("已记下时间轴弹幕笔记，下次二刷到这一秒会自动飘出！");
}

export function injectPersonalNotesForCurrent() {
  const key = currentVideoNoteKey();
  if (!key) return;
  const notes = readNotesMap()[key];
  if (!notes || notes.length === 0) return;
  player.danmaku.update((dm) => [
    ...dm,
    ...notes.map((n) => ({ time_ms: n.time_ms, text: `★ [我的笔记] ${n.text}`, color_rgb: 0xfde047, mode: 4 })),
  ]);
}

export function addStripMark() {
  const pos = untracked(player.position);
  const cur = untracked(stripMarks);
  if (cur.length >= 6) return say("最多收录 6 帧，请点击「拼成长图」");
  stripMarks.set([...cur, Math.round(pos * 10) / 10]);
  player.flash(`已收录第 ${cur.length + 1} 帧台词`, 1100);
}

export function clearStripMarks() {
  stripMarks.set([]);
}

export async function exportSubtitleStrip() {
  const p = untracked(player.playable);
  const it = untracked(player.item);
  const marks = untracked(stripMarks);
  if (!p || p.page || !it) return say("当前播放源不支持台词拼图");
  if (marks.length < 2) return say("请先收录至少 2 帧台词画面");
  stitching.set(true);
  player.flash(`正在拼接 ${marks.length} 帧电影台词长图…`, 2200);
  try {
    const out = await api.stitchSubtitleStrip(p.url, marks, it.title);
    stripMarks.set([]);
    say(`电影台词长图已保存：${out}`);
  } catch (e) {
    say(`拼接失败：${message(e)}`);
  } finally {
    stitching.set(false);
  }
}

export type MoodTag = "any" | "comedy" | "action" | "mystery" | "chill";
export const MOODS: { value: MoodTag; title: string }[] = [
  { value: "any", title: "🎲 随便来一集" },
  { value: "comedy", title: "🍚 下饭喜剧" },
  { value: "action", title: "🔥 热血燃番" },
  { value: "mystery", title: "🧠 悬疑烧脑" },
  { value: "chill", title: "🌙 治愈助眠" },
];

/** Blind-box random media picker: picks a surprise show from favorites, history, or Bangumi week feed. */
export async function spinBlindBox(mood: MoodTag = "any") {
  const pool: MediaItem[] = [];
  for (const f of untracked(favorites)) {
    pool.push({
      id: f.item_id,
      platform: f.platform,
      title: f.title,
      author: f.author,
      author_id: "",
      cover_url: f.cover_url,
      duration_secs: 0,
      like_count: 0,
      comment_count: 0,
      tags: [f.category],
      episode_count: null,
    });
  }
  for (const h of untracked(history).slice(0, 30)) {
    if (!pool.some((x) => x.platform === h.platform && x.id === h.item_id)) {
      pool.push({
        id: h.item_id,
        platform: h.platform,
        title: h.title,
        author: h.platform,
        author_id: "",
        cover_url: h.cover_url,
        duration_secs: Math.floor(h.duration_ms / 1000),
        like_count: 0,
        comment_count: 0,
        tags: [],
        episode_count: null,
      });
    }
  }
  if (pool.length === 0) {
    try {
      const feed = await api.feed("bilibili", "", "", "");
      pool.push(...feed.items);
    } catch {
      // fallback empty
    }
  }
  if (pool.length === 0) return say("片库还是空的，先去收藏或浏览几个视频吧");
  const pick = pool[Math.floor(Math.random() * pool.length)]!;
  const label = MOODS.find((m) => m.value === mood)?.title ?? "盲盒";
  say(`${label} 抽中：《${pick.title}》`);
  player.openVideo([pick], 0);
}

// AI Watch Buddy live danmaku injection loop (every 22s while playing)
let lastBuddyLine = "";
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
      if (!text || untracked(buddyPersona) === "off") return;
      const nowMs = Math.round(untracked(player.position) * 1000) + 350;
      player.danmaku.update((list) => [
        ...list,
        { time_ms: nowMs, text: `[AI搭子] ${text}`, color_rgb: cfg.color, mode: 1 },
      ]);
    })
    .catch(() => {});
}, 22000);
