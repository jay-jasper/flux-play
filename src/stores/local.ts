import { signal, untracked } from "nsh";
import { FileDialog } from "nsh/desktop";
import { api, message, type MediaItem, type ScrapedMeta } from "../bridge/engine";
import { go, save, saved, say } from "./app";
import { isComicFile, openComic } from "./comic";
import { isEbookFile, openEbook } from "./ebook";
import { channel, forgetLists, query } from "./feeds";
import { item, openSubtitle, openVideo } from "./player";

/** The videos of this computer: the folders that are listed, and files opened or dropped here. */

const VIDEOS = ["mp4", "m4v", "mov", "mkv", "webm", "avi", "flv", "wmv", "ts", "m2ts", "mts", "mpg", "mpeg", "rmvb", "rm", "3gp", "ogv", "vob", "asf", "f4v"];
const SUBTITLES = ["srt", "ass", "ssa", "vtt"];

export const folders = signal<string[]>([]);
/** ffmpeg is there for what the system does not play. */
export const converts = signal(true);
/** Files are held over the window. */
export const dragging = signal(false);

const SCRAPE_KEY = "local_scraped_posters_v1";
function readScraped(): Record<string, ScrapedMeta> {
  try {
    return JSON.parse(saved(SCRAPE_KEY) || "{}") as Record<string, ScrapedMeta>;
  } catch {
    return {};
  }
}
export const scrapedPosters = signal<Record<string, ScrapedMeta>>({});
export const restorePosters = () => scrapedPosters.set(readScraped());
export const scraping = signal(false);
/** Titles nothing was found for, which are not asked for again before the next start. */
const unknown = new Set<string>();
const AT_ONCE = 25;

export async function scrapeItems(items: MediaItem[]) {
  const titles = items.map((i) => i.title).filter((t) => t && !untracked(scrapedPosters)[t] && !unknown.has(t));
  if (titles.length === 0) return say("当前列表已全部刮削完成");
  scraping.set(true);
  try {
    const asked = titles.slice(0, AT_ONCE);
    const res = await api.scrapeLocalMetadata(asked);
    const next = { ...untracked(scrapedPosters) };
    for (const m of res) next[m.query] = m;
    for (const t of asked) if (!next[t]) unknown.add(t);
    scrapedPosters.set(next);
    save(SCRAPE_KEY, JSON.stringify(next));
    say(`智能刮削完成：成功匹配 ${res.length} 部作品海报${titles.length > AT_ONCE ? `，还有 ${titles.length - AT_ONCE} 部，再点一次继续` : ""}`);
  } catch (e) {
    say(`刮削失败：${message(e)}`);
  } finally {
    scraping.set(false);
  }
}

const isOf = (kinds: string[], path: string) => kinds.includes(path.slice(path.lastIndexOf(".") + 1).toLowerCase());
export const isSubtitle = (path: string) => isOf(SUBTITLES, path);
export const nameOf = (path: string) => path.slice(path.lastIndexOf("/") + 1) || path;

export function loadLocal() {
  try {
    const state = api.localState();
    folders.set(state.folders);
    converts.set(state.ffmpeg);
  } catch (e) {
    say(message(e));
  }
}

function show(folder: string) {
  query.update((all) => ({ ...all, local: "" }));
  channel.update((all) => ({ ...all, local: folder }));
}

export function addFolder(path: string) {
  folders.set(api.localAdd(path));
  forgetLists("local");
  show(path);
  go("local");
}

export function removeFolder(path: string) {
  try {
    folders.set(api.localRemove(path));
    forgetLists("local");
    show("");
    say(`不再列出 “${nameOf(path)}”，文件都还在`);
  } catch (e) {
    say(message(e));
  }
}

export async function chooseFolder() {
  try {
    const path = await FileDialog.openFolder({ title: "选择放视频的文件夹", buttonLabel: "添加" });
    if (path) addFolder(path);
  } catch (e) {
    say(message(e));
  }
}

export async function chooseFiles() {
  try {
    const paths = await FileDialog.openFiles({ title: "打开视频", buttonLabel: "播放", filters: [{ name: "视频和字幕", extensions: [...VIDEOS, ...SUBTITLES] }] });
    if (paths.length > 0) await openPaths(paths);
  } catch (e) {
    say(message(e));
  }
}

export async function chooseSubtitle() {
  try {
    const path = await FileDialog.openFile({ title: "载入字幕", buttonLabel: "载入", filters: [{ name: "字幕", extensions: SUBTITLES }] });
    if (path) openSubtitle(path);
  } catch (e) {
    say(message(e));
  }
}

/** Plays videos, opens a comic or a book, puts subtitles over what plays, and lists folders. */
export async function openPaths(paths: string[]) {
  const comic = paths.find(isComicFile);
  if (comic) return openComic(comic);
  const book = paths.find(isEbookFile);
  if (book) return openEbook(book);
  const subtitle = paths.find(isSubtitle);
  const videos = paths.filter((p) => isOf(VIDEOS, p));
  const others = paths.filter((p) => !isSubtitle(p) && !videos.includes(p));
  try {
    if (videos.length > 0) {
      const found = await Promise.all(videos.map((p) => api.localOpen(p)));
      openVideo(found.map((f) => f.item), 0, found[0]!.episode ? { episode: found[0]!.episode } : {});
    }
    if (subtitle) {
      if (!untracked(item)) return say("先打开一个视频，再把字幕放进来");
      openSubtitle(subtitle);
    }
    if (videos.length === 0) others.forEach(addFolder);
  } catch (e) {
    say(others.length > 0 && videos.length === 0 ? "只能打开视频、字幕、漫画、EPUB，或放视频的文件夹" : message(e));
  }
}

export function drop(uris: string[]) {
  dragging.set(false);
  const paths = uris.filter((u) => u.startsWith("file:")).map((u) => decodeURIComponent(new URL(u).pathname).replace(/(.)\/$/, "$1"));
  if (paths.length > 0) void openPaths(paths);
}
