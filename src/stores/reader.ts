import { registerFont, signal, untracked } from "nsh";
import { api, message, type Book, type Chapter, type ChapterContent } from "../bridge/engine";
import { say, save, saved } from "./app";
import { lastSeen, record } from "./library";

export type BookRef = Pick<Book, "id" | "title" | "author" | "cover_url" | "summary">;

export const book = signal<BookRef | null>(null);
export const chapters = signal<Chapter[]>([]);
export const chapterId = signal("");
export const content = signal<ChapterContent | null>(null);
export const readerError = signal("");
export const reading = signal(false);
export const fontSize = signal(19);
export const chaptersOpen = signal(true);

/** The font that draws the characters the source encodes; the system's draws the others. */
export const readerFont = signal("PingFang SC");
const FONT_URL = "https://lf3-awef.bytetos.com/obj/awesome-font/c/dc027189e0ba4cd.woff2";
const fonts = new Map<string, Promise<void>>();

export function loadFont(url = FONT_URL): Promise<void> {
  let loading = fonts.get(url);
  if (!loading) {
    loading = registerFont(url).then(
      (f) => readerFont.set(`"${f.family}", "PingFang SC"`),
      (e) => {
        fonts.delete(url);
        throw new Error(`番茄小说的字体没能下载，正文会缺字：${message(e)}`);
      },
    );
    fonts.set(url, loading);
  }
  return loading;
}

let run = 0;

export function restoreReader() {
  const s = Number(saved("reader_size"));
  if (s >= 14 && s <= 30) fontSize.set(s);
}

export function resizeText(by: number) {
  fontSize.update((s) => Math.min(30, Math.max(14, s + by)));
  save("reader_size", String(untracked(fontSize)));
}

/** Opens a novel at the chapter the user left it. */
export async function openBook(b: BookRef) {
  const mine = ++run;
  book.set(b);
  chapters.set([]);
  content.set(null);
  chapterId.set("");
  readerError.set("");
  reading.set(true);
  try {
    const list = await api.chapters(b.id);
    if (mine !== run) return;
    chapters.set(list);
    const seen = lastSeen("fanqie", b.id)?.episode_id;
    const start = list.find((c) => c.id === seen) ?? list[0];
    if (start) await openChapter(start.id);
    else {
      reading.set(false);
      readerError.set("没有找到章节");
    }
  } catch (e) {
    if (mine !== run) return;
    reading.set(false);
    readerError.set(message(e));
  }
}

export async function openChapter(id: string) {
  const b = untracked(book);
  if (!b) return;
  const mine = ++run;
  chapterId.set(id);
  reading.set(true);
  readerError.set("");
  try {
    const c = await api.chapter(b.id, id);
    if (mine !== run) return;
    if (c.font_url) await loadFont(c.font_url);
    if (mine !== run) return;
    content.set(c);
    const list = untracked(chapters);
    record({
      platform: "fanqie",
      item_id: b.id,
      title: b.title,
      cover_url: b.cover_url,
      episode_id: id,
      // Chapters count as seconds: the history shows "第 n / m 章".
      position_ms: (list.findIndex((x) => x.id === id) + 1) * 1000,
      duration_ms: list.length * 1000,
    });
  } catch (e) {
    if (mine === run) readerError.set(message(e));
  } finally {
    if (mine === run) reading.set(false);
  }
}

/** Loads the open chapter again, as another account may see more of it. */
export function reopenChapter() {
  if (untracked(book) && untracked(chapterId)) void openChapter(untracked(chapterId));
}

export function stepChapter(by: 1 | -1) {
  const list = untracked(chapters);
  const to = list[list.findIndex((c) => c.id === untracked(chapterId)) + by];
  if (to) void openChapter(to.id);
  else say(by > 0 ? "已经是最后一章" : "已经是第一章");
}

export function closeBook() {
  run++;
  book.set(null);
}
