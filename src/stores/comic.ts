import { signal, untracked } from "nsh";
import { FileDialog } from "nsh/desktop";
import { api, message } from "../bridge/engine";
import { say, save, saved } from "./app";
import { lastSeen, record } from "./library";

/** Strips are one long picture to scroll; the pages of manga are turned, from right to left. */
export type ComicMode = "strip" | "manga";

/** How a comic is called in the history, which keeps it among what is local. */
export const COMIC = "comic:";
const PACKED = ["cbz", "zip"];
export const isComicFile = (path: string) => /\.(cbz|zip)$/i.test(path);

export const comicTitle = signal("");
export const comicImages = signal<string[]>([]);
export const comicMode = signal<ComicMode>("strip");
/** The page in view, from 0. */
export const comicPage = signal(0);
export const comicOpening = signal(false);
/** The list starts at the page it was opened with, whatever is scrolled to later. */
export const comicStart = signal(0);

let path = "";
let run = 0;
let later: ReturnType<typeof setTimeout> | undefined;

/** Keeps the page that is read now. */
function keep() {
  clearTimeout(later);
  later = undefined;
  const total = untracked(comicImages).length;
  if (!path || total === 0) return;
  record({
    platform: "local",
    item_id: COMIC + path,
    title: untracked(comicTitle),
    cover_url: "",
    episode_id: untracked(comicMode),
    // Pages count as seconds: the history shows "第 n / m 页".
    position_ms: (untracked(comicPage) + 1) * 1000,
    duration_ms: total * 1000,
  });
}

/** Opens a folder of pictures, a CBZ or a ZIP, at the page it was left. */
export async function openComic(at: string) {
  // Closing counts as a run of its own.
  if (untracked(comicImages).length > 0) closeComic();
  const mine = ++run;
  comicOpening.set(true);
  try {
    const found = await api.openComic(at);
    if (mine !== run) return;
    const seen = lastSeen("local", COMIC + at);
    const page = Math.min(found.images.length, Math.max(1, Math.round((seen?.position_ms ?? 0) / 1000))) - 1;
    const mode = seen?.episode_id || saved("comic_mode");
    path = at;
    comicMode.set(mode === "manga" ? "manga" : "strip");
    comicTitle.set(found.title);
    comicPage.set(page);
    comicStart.set(page);
    comicImages.set(found.images);
    if (page > 0) say(`从第 ${page + 1} 页继续`);
    keep();
  } catch (e) {
    if (mine === run) say(message(e));
  } finally {
    if (mine === run) comicOpening.set(false);
  }
}

export async function chooseComic() {
  try {
    const file = await FileDialog.openFile({ title: "打开漫画", buttonLabel: "打开阅读", filters: [{ name: "漫画", extensions: PACKED }] });
    if (file) await openComic(file);
  } catch (e) {
    say(message(e));
  }
}

export async function chooseComicFolder() {
  try {
    const dir = await FileDialog.openFolder({ title: "选择放漫画图片的文件夹", buttonLabel: "打开阅读" });
    if (dir) await openComic(dir);
  } catch (e) {
    say(message(e));
  }
}

export function closeComic() {
  // Opening one may have been asked for, too.
  run++;
  comicOpening.set(false);
  keep();
  path = "";
  comicImages.set([]);
  comicTitle.set("");
  comicPage.set(0);
}

/** The page in view is another one. Kept once the reader stays there. */
export function showPage(page: number) {
  const to = Math.max(0, Math.min(untracked(comicImages).length - 1, page));
  if (to === untracked(comicPage)) return;
  comicPage.set(to);
  clearTimeout(later);
  later = setTimeout(keep, 800);
}

/** Turns `by` pages. */
export const turnComic = (by: number) => showPage(untracked(comicPage) + by);

export function setComicMode(to: ComicMode) {
  if (to === untracked(comicMode)) return;
  comicStart.set(untracked(comicPage));
  comicMode.set(to);
  save("comic_mode", to);
  keep();
}
