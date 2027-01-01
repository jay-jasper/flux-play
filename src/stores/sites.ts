import { signal, untracked } from "nsh";
import type { Place } from "../bridge/engine";
import { save, saved } from "./app";

/** A licensed site the user may add to every anime: its own search opens in the app. */
interface Site {
  id: string;
  name: string;
  /** Where it is open, what it asks for and what it mostly has. */
  note: string;
  /** Its search knows the English names best. */
  english?: boolean;
  url: (words: string) => string;
}
const q = encodeURIComponent;
export const SITES: Site[] = [
  { id: "iq", name: "爱奇艺国际版", note: "海外 · 前面几集或限时免费，其余要会员 · 国漫为主", url: (w) => `https://www.iq.com/search?query=${q(w)}` },
  { id: "wetv", name: "WeTV", note: "海外 · 前面几集免费，其余要会员 · 国漫为主", english: true, url: (w) => `https://wetv.vip/en/search/${q(w)}` },
  { id: "bilibili_tv", name: "哔哩哔哩国际版", note: "东南亚 · 有些地区打不开 · 日漫和国漫", english: true, url: (w) => `https://www.bilibili.tv/en/search-result?q=${q(w)}` },
  { id: "crunchyroll", name: "Crunchyroll", note: "多数国家 · 看正片要会员 · 日漫新番", english: true, url: (w) => `https://www.crunchyroll.com/search?q=${q(w)}` },
  { id: "tubi", name: "Tubi", note: "美国等地，欧洲和阿联酋打不开 · 免费", english: true, url: (w) => `https://tubitv.com/search/${q(w)}` },
  { id: "hidive", name: "HIDIVE", note: "以北美为主，其他地区多已停止 · 要会员 · 日漫", english: true, url: (w) => `https://www.hidive.com/search?q=${q(w)}` },
  { id: "iqiyi", name: "爱奇艺", note: "中国大陆 · 部分要会员 · 国漫，也列出别家的结果", url: (w) => `https://www.iqiyi.com/so/q_${q(w)}` },
  { id: "qq", name: "腾讯视频", note: "中国大陆，海外多半没有版权 · 部分要会员 · 国漫为主", url: (w) => `https://v.qq.com/x/search/?q=${q(w)}` },
  { id: "youku", name: "优酷", note: "中国大陆 · 搜索常要先过滑块验证 · 国漫为主", url: (w) => `https://so.youku.com/search_video/q_${q(w)}` },
  { id: "mgtv", name: "芒果TV", note: "中国大陆，海外多半没有版权 · 部分要会员 · 动画较少", url: (w) => `https://so.mgtv.com/so?k=${q(w)}` },
];

/** The chosen ones, by id. */
export const chosenSites = signal<string[]>([]);
export function restoreSites() {
  const kept = saved("anime_sites");
  chosenSites.set(kept.split(",").filter((id) => SITES.some((s) => s.id === id)));
}
export function toggleSite(id: string) {
  const now = untracked(chosenSites);
  chosenSites.set(now.includes(id) ? now.filter((s) => s !== id) : [...now, id]);
  save("anime_sites", untracked(chosenSites).join(","));
}

const FIND = "find:";
/** The site's search for it, not its own page there. */
export const isSearch = (p: Place) => p.site.startsWith(FIND);
/** The chosen sites for an anime of these names, but for those already `known` to have it. */
export function searchPlaces(names: string[], known: Place[]): Place[] {
  if (names.length === 0) return [];
  const english = names.find((n) => /^[\x20-\x7e]+$/.test(n));
  return SITES.filter((s) => chosenSites().includes(s.id) && !known.some((k) => k.site === s.id)).map((s) => ({
    site: FIND + s.id, name: s.name, url: s.url((s.english && english) || names[0]!), regions: [], platform: "", item_id: "",
  }));
}
