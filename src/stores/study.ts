import { computed, signal, untracked } from "nsh";
import { writeFile } from "fs/promises";
import { FileDialog } from "nsh/desktop";
import { api, message, type Cue } from "../bridge/engine";
import { save, saved, say } from "./app";
import type { LineExplanation, WordBreakdown } from "./ai";

export interface StudyCard {
  id: string;
  word: string;
  reading: string;
  meaning: string;
  level: string;
  sentence: string;
  translation: string;
  grammar: string;
  animeTitle: string;
  screenshotPath: string;
  audioPath: string;
  platform?: string;
  itemId?: string;
  episodeId?: string;
  atSeconds?: number;
  ankiSynced?: boolean;
  createdAt: number;
  // SM-2 Spaced Repetition state
  reps: number;
  intervalDays: number;
  ease: number;
  dueAt: number;
}

export interface StudyLog {
  lastDay: string;
  streak: number;
  todayCount: number;
}

const CARDS_KEY = "study_cards_v1";
const LOG_KEY = "study_log_v1";
const ANKI_URL_KEY = "study_anki_url";
const ANKI_DECK_KEY = "study_anki_deck";

export const cards = signal<StudyCard[]>([]);
export const studyLog = signal<StudyLog>({ lastDay: "", streak: 0, todayCount: 0 });
export const ankiUrl = signal("http://127.0.0.1:8765");
export const ankiDeck = signal("FluxPlay");

// Active player listening-practice controls
export const blindMode = signal(false);
export const peeking = signal(false);
export const loopCue = signal(false);
export const autoPause = signal(false);
/** Translated bilingual lines keyed by original cue text. */
export const bilingual = signal<Record<string, string>>({});

export const dueCards = computed(() => {
  const now = Date.now();
  return cards().filter((c) => c.dueAt <= now);
});

export function restoreStudy() {
  try {
    const fromNative = api.getSetting(CARDS_KEY);
    cards.set(JSON.parse(fromNative || saved(CARDS_KEY) || "[]") as StudyCard[]);
  } catch {
    cards.set([]);
  }
  try {
    const log = JSON.parse(saved(LOG_KEY) || "{}") as Partial<StudyLog>;
    const today = todayStr();
    studyLog.set({
      lastDay: log.lastDay ?? "",
      streak: log.streak ?? 0,
      todayCount: log.lastDay === today ? (log.todayCount ?? 0) : 0,
    });
  } catch {}
  ankiUrl.set(saved(ANKI_URL_KEY) || "http://127.0.0.1:8765");
  ankiDeck.set(saved(ANKI_DECK_KEY) || "FluxPlay");
}

function todayStr(): string {
  return new Date(Date.now() - new Date().getTimezoneOffset() * 60_000).toISOString().slice(0, 10);
}

function bumpLog() {
  const today = todayStr();
  const prev = untracked(studyLog);
  const yesterday = new Date(Date.now() - 86_400_000 - new Date().getTimezoneOffset() * 60_000).toISOString().slice(0, 10);
  const streak = prev.lastDay === today ? prev.streak : prev.lastDay === yesterday ? prev.streak + 1 : 1;
  const next: StudyLog = {
    lastDay: today,
    streak,
    todayCount: prev.lastDay === today ? prev.todayCount + 1 : 1,
  };
  studyLog.set(next);
  save(LOG_KEY, JSON.stringify(next));
}

function persist(next: StudyCard[]) {
  cards.set(next);
  const raw = JSON.stringify(next);
  save(CARDS_KEY, raw);
  // Mirror to LocalAuthStore so LAN Web mobile flashcard review reads the exact same deck.
  try {
    api.setSetting(CARDS_KEY, raw);
  } catch {}
}

export function saveAnkiConfig(url: string, deck: string) {
  ankiUrl.set(url.trim());
  ankiDeck.set(deck.trim() || "FluxPlay");
  save(ANKI_URL_KEY, url.trim());
  save(ANKI_DECK_KEY, deck.trim() || "FluxPlay");
  say("AnkiConnect 配置已保存");
}

/** Checks whether a subtitle line contains any saved vocabulary word for cross-video highlighting. */
export function matchedSavedWords(line: string): string[] {
  if (!line) return [];
  const all = cards();
  if (all.length === 0) return [];
  const out: string[] = [];
  for (const c of all) {
    if (c.word.length >= 2 && line.includes(c.word) && !out.includes(c.word)) {
      out.push(c.word);
      if (out.length >= 4) break;
    }
  }
  return out;
}

/** Creates a multimedia flashcard (auto-capturing screenshot + audio clip) and optionally pushes to AnkiConnect. */
export async function mineCard(opts: {
  word?: WordBreakdown;
  exp: LineExplanation;
  animeTitle: string;
  mediaUrl: string;
  startSec: number;
  endSec: number;
  platform?: string;
  itemId?: string;
  episodeId?: string;
}) {
  const stamp = `${Date.now()}`;
  const baseName = `${opts.animeTitle.slice(0, 20)}_${stamp}`;
  let screenshotPath = "";
  let audioPath = "";
  if (opts.mediaUrl) {
    const mid = opts.startSec + Math.max(0.2, (opts.endSec - opts.startSec) / 2);
    const dur = Math.max(1.2, Math.min(12, opts.endSec - opts.startSec + 0.5));
    const [img, aud] = await Promise.allSettled([
      api.saveFrame(opts.mediaUrl, mid, baseName),
      api.clipAudio(opts.mediaUrl, Math.max(0, opts.startSec - 0.15), dur, baseName),
    ]);
    if (img.status === "fulfilled") screenshotPath = img.value;
    if (aud.status === "fulfilled") audioPath = aud.value;
  }

  const card: StudyCard = {
    id: stamp,
    word: opts.word?.word || opts.exp.sentence.slice(0, 24),
    reading: opts.word?.reading || opts.exp.reading,
    meaning: opts.word?.meaning || opts.exp.translation,
    level: opts.word?.level || "",
    sentence: opts.exp.sentence,
    translation: opts.exp.translation,
    grammar: opts.exp.grammar,
    animeTitle: opts.animeTitle,
    screenshotPath,
    audioPath,
    platform: opts.platform,
    itemId: opts.itemId,
    episodeId: opts.episodeId,
    atSeconds: opts.startSec,
    ankiSynced: false,
    createdAt: Date.now(),
    reps: 0,
    intervalDays: 0,
    ease: 2.5,
    dueAt: Date.now(),
  };

  persist([card, ...untracked(cards)]);
  say(`已收藏到生词本：${card.word}`);
  void tryPushAnki(card);
}

/** SM-2 spaced repetition review update: quality 0=Again, 3=Hard, 4=Good, 5=Easy. */
export function reviewCard(id: string, quality: 0 | 3 | 4 | 5) {
  const now = Date.now();
  const next = untracked(cards).map((c) => {
    if (c.id !== id) return c;
    if (quality < 3) {
      return { ...c, reps: 0, intervalDays: 0, dueAt: now + 10 * 60_000 };
    }
    const reps = c.reps + 1;
    const intervalDays = reps === 1 ? (quality === 5 ? 4 : 1) : reps === 2 ? 6 : Math.round(c.intervalDays * c.ease);
    const ease = Math.max(1.3, c.ease + (0.1 - (5 - quality) * (0.08 + (5 - quality) * 0.02)));
    return { ...c, reps, intervalDays, ease, dueAt: now + intervalDays * 86_400_000 };
  });
  persist(next);
  bumpLog();
}

export function removeCard(id: string) {
  persist(untracked(cards).filter((c) => c.id !== id));
}

export async function exportCardsTsv() {
  const list = untracked(cards);
  if (list.length === 0) return say("生词本还是空的");
  try {
    const path = await FileDialog.saveFile({
      title: "导出 Anki 生词本",
      fileName: "FluxPlay_Anki_Cards.tsv",
      filters: [{ name: "TSV", extensions: ["tsv", "txt"] }],
    });
    if (!path) return;
    const esc = (s: string) => s.replace(/[\t\r\n]+/g, " ");
    const rows = list.map((c) =>
      [c.word, c.reading, c.meaning, c.sentence, c.translation, c.grammar, c.animeTitle].map(esc).join("\t"),
    );
    await writeFile(path, rows.join("\n"));
    say(`已导出 ${list.length} 张闪卡（可直接导入 Anki）`);
  } catch (e) {
    say(message(e));
  }
}

function srtTime(ms: number): string {
  const total = Math.max(0, Math.round(ms));
  const h = Math.floor(total / 3_600_000);
  const m = Math.floor((total % 3_600_000) / 60_000);
  const s = Math.floor((total % 60_000) / 1000);
  const rem = total % 1000;
  const pad = (n: number, w = 2) => String(n).padStart(w, "0");
  return `${pad(h)}:${pad(m)}:${pad(s)},${pad(rem, 3)}`;
}

/** Exports the current episode's cues + AI bilingual translations as a standard `.srt` subtitle file. */
export async function exportBilingualSrt(cues: Cue[], title: string) {
  if (cues.length === 0) return say("当前没有可导出的字幕");
  try {
    const path = await FileDialog.saveFile({
      title: "导出双语字幕",
      fileName: `${(title || "FluxPlay").slice(0, 40)}_双语.srt`,
      filters: [{ name: "SRT 字幕", extensions: ["srt"] }],
    });
    if (!path) return;
    const map = untracked(bilingual);
    const body = cues
      .map((c, i) => {
        const zh = map[c.text];
        const lines = zh ? `${c.text}\n${zh}` : c.text;
        return `${i + 1}\n${srtTime(c.start_ms)} --> ${srtTime(c.end_ms)}\n${lines}`;
      })
      .join("\n\n");
    await writeFile(path, body);
    say(`已导出双语字幕（${cues.length} 句）`);
  } catch (e) {
    say(message(e));
  }
}

export async function syncAllToAnki() {
  const unsynced = untracked(cards).filter((c) => !c.ankiSynced);
  if (unsynced.length === 0) return say("所有生词都已同步到 Anki");
  let ok = 0;
  for (const c of unsynced) {
    if (await tryPushAnki(c)) ok++;
  }
  say(ok > 0 ? `已同步 ${ok} 张多媒体闪卡到 Anki` : "未能连接 AnkiConnect，请确认 Anki 桌面端已打开");
}

async function tryPushAnki(card: StudyCard): Promise<boolean> {
  const endpoint = untracked(ankiUrl).trim();
  if (!endpoint) return false;
  try {
    let imgTag = "";
    let soundTag = "";
    if (card.screenshotPath) {
      try {
        const b64 = api.readFileBase64(card.screenshotPath);
        const fname = `flux_${card.id}.png`;
        await fetch(endpoint, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ action: "storeMediaFile", version: 6, params: { filename: fname, data: b64 } }),
        });
        imgTag = `<br><img src="${fname}">`;
      } catch {}
    }
    if (card.audioPath) {
      try {
        const b64 = api.readFileBase64(card.audioPath);
        const fname = `flux_${card.id}.mp3`;
        await fetch(endpoint, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ action: "storeMediaFile", version: 6, params: { filename: fname, data: b64 } }),
        });
        soundTag = `[sound:${fname}]`;
      } catch {}
    }
    const res = await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        action: "addNote",
        version: 6,
        params: {
          note: {
            deckName: untracked(ankiDeck) || "FluxPlay",
            modelName: "Basic",
            fields: {
              Front: `${card.word}${soundTag}<br><small>${card.sentence}</small>${imgTag}`,
              Back: `${card.reading ? `<b>${card.reading}</b><br>` : ""}${card.meaning}<br><small>${card.translation}</small>${card.grammar ? `<br><i>${card.grammar}</i>` : ""}`,
            },
            options: { allowDuplicate: false },
            tags: ["fluxplay", card.level || "anime"].filter(Boolean),
          },
        },
      }),
    });
    if (res.ok) {
      persist(untracked(cards).map((c) => (c.id === card.id ? { ...c, ankiSynced: true } : c)));
      return true;
    }
    return false;
  } catch {
    return false;
  }
}
