import { computed, signal, untracked } from "nsh";
import { FileDialog } from "nsh/desktop";
import { api, message, type Cue, type StudyCard, type StudyLog } from "../bridge/engine";
import { save, saved, say } from "./app";
import type { LineExplanation, WordBreakdown } from "./ai";

export type { StudyCard, StudyLog };

/**
 * The cards and the log are the engine's: the phone changes them too. Here stands what it told
 * last; every change asks it to change one card, and none writes the list back.
 */

const ANKI_URL_KEY = "study_anki_url";
const ANKI_DECK_KEY = "study_anki_deck";
const ANKI_URL = "http://127.0.0.1:8765";
const ANKI_DECK = "FluxPlay";

export const cards = signal<StudyCard[]>([]);
/** When cards were deleted, by their id. */
export const gone = signal<Record<string, number>>({});
const log = signal<StudyLog>({ lastDay: "", streak: 0, todayCount: 0 });
export const ankiUrl = signal(ANKI_URL);
export const ankiDeck = signal(ANKI_DECK);

// Active player listening-practice controls
export const blindMode = signal(false);
export const peeking = signal(false);
export const loopCue = signal(false);
export const autoPause = signal(false);
/** Translated bilingual lines keyed by original cue text. */
export const bilingual = signal<Record<string, string>>({});

/** The clock, for what comes due while nothing else changes. */
const now = signal(Date.now());
export const dueCards = computed(() => cards().filter((c) => c.dueAt <= now()));

const dayAt = (at: number) => new Date(at - new Date(at).getTimezoneOffset() * 60_000).toISOString().slice(0, 10);
/** The user's own day, `YYYY-MM-DD`. */
export const today = () => dayAt(Date.now());
/** The log as it stands today: a day left out ends the streak. */
export const studyLog = computed<StudyLog>(() => {
  const l = log();
  const day = dayAt(now());
  if (l.lastDay === day) return l;
  const yesterday = dayAt(Date.parse(`${day}T12:00:00`) - 86_400_000);
  return { lastDay: l.lastDay, streak: l.lastDay === yesterday ? l.streak : 0, todayCount: 0 };
});
/** The log as it is kept, for a copy elsewhere. */
export const keptLog = () => untracked(log);

let version = 0;
export function restoreStudy() {
  try {
    const state = api.studyState();
    version = state.version;
    now.set(Date.now());
    cards.set(state.cards);
    gone.set(state.gone);
    log.set({ lastDay: state.log.lastDay ?? "", streak: state.log.streak ?? 0, todayCount: state.log.todayCount ?? 0 });
  } catch (e) {
    say(message(e));
  }
  ankiUrl.set(saved(ANKI_URL_KEY) || ANKI_URL);
  ankiDeck.set(saved(ANKI_DECK_KEY) || ANKI_DECK);
}

/** Looks whether something came due, or the phone changed a card. */
export function lookAgain() {
  now.set(Date.now());
  try {
    if (api.studyVersion() !== version) restoreStudy();
  } catch {
    // Asked again soon.
  }
}
setInterval(lookAgain, 3000);

/** Asks the engine for a change and shows what came of it: whether it was made. */
function change(work: () => unknown): boolean {
  try {
    work();
    return true;
  } catch (e) {
    say(message(e));
    return false;
  } finally {
    restoreStudy();
  }
}

export function saveAnkiConfig(url: string, deck: string) {
  ankiUrl.set(url.trim() || ANKI_URL);
  ankiDeck.set(deck.trim() || ANKI_DECK);
  save(ANKI_URL_KEY, untracked(ankiUrl));
  save(ANKI_DECK_KEY, untracked(ankiDeck));
  say("Anki 设置已保存");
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

/** The language a card is in, where its level tells it. */
export const languageOf = (c: Pick<StudyCard, "level">) => (/^N[1-5]/i.test(c.level) ? "ja" : /^([ABC][12]|CET)/i.test(c.level) ? "en" : "");

/** Makes a card at once, then adds the picture and the sound of its line as they are cut. */
export async function mineCard(opts: {
  word?: WordBreakdown;
  exp: LineExplanation;
  animeTitle: string;
  /** Empty where nothing can be cut out of what plays. */
  mediaUrl: string;
  startSec: number;
  endSec: number;
  platform?: string;
  itemId?: string;
  episodeId?: string;
}) {
  const at = Date.now();
  const card: StudyCard = {
    id: `${at}_${Math.random().toString(36).slice(2, 7)}`,
    word: opts.word?.word || opts.exp.sentence.slice(0, 24),
    reading: opts.word?.reading || opts.exp.reading,
    meaning: opts.word?.meaning || opts.exp.translation,
    level: opts.word?.level || "",
    sentence: opts.exp.sentence,
    translation: opts.exp.translation,
    grammar: opts.exp.grammar,
    animeTitle: opts.animeTitle,
    screenshotPath: "",
    audioPath: "",
    platform: opts.platform,
    itemId: opts.itemId,
    episodeId: opts.episodeId,
    atSeconds: opts.startSec,
    ankiSynced: false,
    createdAt: at,
    reps: 0,
    intervalDays: 0,
    ease: 2.5,
    dueAt: at,
  };
  if (!change(() => api.studyAdd(card))) return;
  say(`已收藏到生词本：${card.word}`);
  let whole = card;
  if (opts.mediaUrl) {
    const middle = opts.startSec + Math.max(0.2, (opts.endSec - opts.startSec) / 2);
    const long = Math.max(1.2, Math.min(12, opts.endSec - opts.startSec + 0.5));
    const name = `${opts.animeTitle.slice(0, 20)}_${at}`;
    const [img, aud] = await Promise.allSettled([
      api.saveFrame(opts.mediaUrl, middle, name),
      api.clipAudio(opts.mediaUrl, Math.max(0, opts.startSec - 0.15), long, name),
    ]);
    if (img.status === "rejected" && aud.status === "rejected") say(`「${card.word}」只存了文字：${message(img.reason)}`);
    // It may have been reviewed or deleted meanwhile.
    const kept = untracked(cards).find((c) => c.id === card.id);
    if (!kept) return;
    whole = { ...kept, screenshotPath: img.status === "fulfilled" ? img.value : "", audioPath: aud.status === "fulfilled" ? aud.value : "" };
    if (whole.screenshotPath || whole.audioPath) change(() => api.studyAdd(whole));
  }
  // Who does not use Anki hears nothing of it; the card stays marked as not sent.
  await sendToAnki(whole).catch(() => undefined);
}

export type Known = 0 | 3 | 4 | 5;
/** How well a card was known: 0 not at all, 3 with effort, 4 well, 5 at once. */
export const reviewCard = (id: string, quality: Known) => change(() => api.studyReview(id, quality, today()));
export const removeCard = (id: string) => change(() => api.studyRemove(id));

/** When a card would come again, in words; as `schedule` of the engine's `study.rs`. */
export function comesBack(c: StudyCard, quality: Known): string {
  if (quality === 0) return "10 分钟";
  const days = c.reps === 0 ? (quality === 5 ? 4 : 1) : c.reps === 1 ? 6 : Math.round(Math.max(1, c.intervalDays) * c.ease);
  return days < 60 ? `${days} 天` : `${Math.round(days / 30)} 个月`;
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
    const cell = (s: string) => s.replace(/[\t\r\n]+/g, " ");
    api.writeText(path, list.map((c) => [c.word, c.reading, c.meaning, c.sentence, c.translation, c.grammar, c.animeTitle].map(cell).join("\t")).join("\n"));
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

/** Exports the current episode's cues with their translations as an `.srt` file. */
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
    const block = (c: Cue, i: number) => `${i + 1}\n${srtTime(c.start_ms)} --> ${srtTime(c.end_ms)}\n${map[c.text] ? `${c.text}\n${map[c.text]}` : c.text}`;
    api.writeText(path, cues.map(block).join("\n\n"));
    say(`已导出双语字幕（${cues.length} 句）`);
  } catch (e) {
    say(message(e));
  }
}

// Anki

/** Asks AnkiConnect. It answers 200 also when it refuses, and says so inside. */
async function anki<T>(action: string, params: Record<string, unknown> = {}): Promise<T> {
  let res: Response;
  try {
    res = await fetch(untracked(ankiUrl).trim(), {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ action, version: 6, params }),
    });
  } catch {
    throw new Error("没有连上 Anki：请打开 Anki，并装好 AnkiConnect 插件");
  }
  if (!res.ok) throw new Error(`AnkiConnect 没有接受（HTTP ${res.status}）`);
  const { result, error } = (await res.json()) as { result: T; error: string | null };
  if (error) throw new Error(`Anki：${error}`);
  return result;
}

/** What Anki calls its plain notes in the languages it is used in. */
const PLAIN = ["Basic", "基础", "基本", "問答題", "问答题", "기본", "Basique", "Einfach"];
/** The kind of note the cards become, and its first two fields. */
async function noteKind(): Promise<{ modelName: string; front: string; back: string }> {
  const names = await anki<string[]>("modelNames");
  for (const modelName of [...PLAIN.filter((n) => names.includes(n)), ...names]) {
    const [front, back] = await anki<string[]>("modelFieldNames", { modelName });
    if (front && back) return { modelName, front, back };
  }
  throw new Error("Anki 里没有带正反两面的笔记类型");
}

const html = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** Sends a card, making the deck when it is not there. Throws when Anki did not take it. */
async function sendToAnki(card: StudyCard) {
  const deckName = untracked(ankiDeck) || ANKI_DECK;
  await anki("createDeck", { deck: deckName });
  const { modelName, front, back } = await noteKind();
  const send = async (path: string, filename: string) => {
    if (!path) return false;
    try {
      await anki("storeMediaFile", { filename, data: api.readFileBase64(path) });
      return true;
    } catch {
      // Its file is gone, as after a cleaning: the words still go.
      return false;
    }
  };
  const picture = (await send(card.screenshotPath, `flux_${card.id}.png`)) ? `<br><img src="flux_${card.id}.png">` : "";
  const sound = (await send(card.audioPath, `flux_${card.id}.mp3`)) ? `[sound:flux_${card.id}.mp3]` : "";
  try {
    await anki("addNote", {
      note: {
        deckName,
        modelName,
        fields: {
          [front]: `${html(card.word)}${sound}<br><small>${html(card.sentence)}</small>${picture}`,
          [back]: `${card.reading ? `<b>${html(card.reading)}</b><br>` : ""}${html(card.meaning)}<br><small>${html(card.translation)}</small>${card.grammar ? `<br><i>${html(card.grammar)}</i>` : ""}`,
        },
        options: { allowDuplicate: false },
        tags: ["fluxplay", card.level.replace(/\s+/g, "_") || "anime"],
      },
    });
  } catch (e) {
    // It has the note already.
    if (!/duplicate/i.test(message(e))) throw e;
  }
  change(() => api.studyMarkSynced(card.id));
}

export const ankiBusy = signal(false);
export async function syncAllToAnki() {
  const waiting = untracked(cards).filter((c) => !c.ankiSynced);
  if (waiting.length === 0) return say("所有生词都已同步到 Anki");
  if (untracked(ankiBusy)) return;
  ankiBusy.set(true);
  let done = 0;
  try {
    for (const c of waiting) {
      await sendToAnki(c);
      done++;
    }
    say(`已同步 ${done} 张闪卡到 Anki`);
  } catch (e) {
    say(`${done > 0 ? `已同步 ${done} 张，还有 ${waiting.length - done} 张没有同步。` : ""}${message(e)}`);
  } finally {
    ankiBusy.set(false);
  }
}
