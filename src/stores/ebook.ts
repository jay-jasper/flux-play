import { signal, untracked } from "nsh";
import { FileDialog } from "nsh/desktop";
import { api, message, type LocalEbook } from "../bridge/engine";
import { go, say } from "./app";
import { lastSeen, record } from "./library";
import { stopVoice } from "./voice";

/** The books of this computer, read in the plaza. */

export type PlazaTab = "radio" | "news" | "trpg" | "games" | "ebook";
export const plazaTab = signal<PlazaTab>("radio");

/** How a book is called in the history, which keeps it among what is local. */
export const BOOK = "book:";
export const isEbookFile = (path: string) => /\.epub$/i.test(path);

export const ebook = signal<LocalEbook | null>(null);
/** The open chapter, from 0. */
export const ebookChapter = signal(0);
export const ebookOpening = signal(false);

let path = "";
let run = 0;

function keep() {
  const b = untracked(ebook);
  if (!b || !path) return;
  record({
    platform: "local",
    item_id: BOOK + path,
    title: b.title,
    cover_url: "",
    episode_id: "",
    // Chapters count as seconds: the history shows "第 n / m 章".
    position_ms: (untracked(ebookChapter) + 1) * 1000,
    duration_ms: b.chapters.length * 1000,
  });
}

/** Opens an EPUB, TXT or Markdown file at the chapter it was left. */
export async function openEbook(at: string) {
  const mine = ++run;
  ebookOpening.set(true);
  plazaTab.set("ebook");
  go("plaza");
  try {
    const found = await api.parseLocalEbook(at);
    if (mine !== run) return;
    stopVoice();
    const seen = Math.round((lastSeen("local", BOOK + at)?.position_ms ?? 0) / 1000);
    const chapter = Math.min(found.chapters.length, Math.max(1, seen)) - 1;
    path = at;
    ebookChapter.set(Math.max(0, chapter));
    ebook.set(found);
    if (chapter > 0) say(`从第 ${chapter + 1} 章继续`);
    keep();
  } catch (e) {
    if (mine === run) say(message(e));
  } finally {
    if (mine === run) ebookOpening.set(false);
  }
}

export async function chooseEbook() {
  try {
    const file = await FileDialog.openFile({
      title: "打开 EPUB、TXT 或 Markdown 电子书",
      buttonLabel: "打开",
      filters: [{ name: "电子书", extensions: ["epub", "txt", "md", "markdown"] }],
    });
    if (file) await openEbook(file);
  } catch (e) {
    say(message(e));
  }
}

export function turnEbook(to: number) {
  stopVoice();
  ebookChapter.set(to);
  keep();
}
