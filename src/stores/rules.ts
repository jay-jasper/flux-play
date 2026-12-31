import { readFile, writeFile } from "fs/promises";
import { Clipboard, signal, untracked } from "nsh";
import { FileDialog } from "nsh/desktop";
import { api, message, type RulesFound, type SourceRule } from "../bridge/engine";
import { rulesChanged } from "./anime";
import { say } from "./app";
import { chosenSites, toggleSite } from "./sites";

/** The sources the user added as rules, for every place that shows or changes them. */
export const rules = signal<SourceRule[]>([]);

/** Takes in what the engine has. */
export function setRules(to: SourceRule[]) {
  const inUse = (all: SourceRule[]) => all.filter((r) => !r.off).map((r) => r.name);
  const before = inUse(untracked(rules));
  const now = inUse(to);
  rules.set(to);
  if (before.join("\n") !== now.join("\n")) rulesChanged(now, now.some((n) => !before.includes(n)));
}
export async function loadRules() {
  try {
    setRules((await api.tvSources()).rules);
  } catch (e) {
    say(message(e));
  }
}

function change(work: () => void) {
  try {
    work();
  } catch (e) {
    say(message(e));
  }
  return loadRules();
}
export const switchRule = (r: SourceRule) => change(() => api.ruleSet(r.name, !r.off));
export const removeRule = (name: string) => change(() => api.ruleRemove(name));
export const removeAllRules = () => change(() => api.ruleRemove(""));

// Checking

/** What the last check said of each; `null` while it is asked. */
export const checks = signal<Record<string, { good: boolean; said: string } | null>>({});
/** All of them are checked or brought anew. */
export const rulesBusy = signal(false);

export async function checkRule(name: string) {
  const tell = (to: { good: boolean; said: string } | null) => checks.update((c) => ({ ...c, [name]: to }));
  tell(null);
  try {
    // Known everywhere: a site that has not even this is of no use.
    const c = await api.ruleCheck(name, "海贼王");
    if (c.plays) tell({ good: true, said: c.plays === "stream" ? "能用 · 直接播放" : "能用 · 网页播放" });
    else tell({ good: false, said: c.titles > 0 ? `搜得到，放不了：${c.why || "没有播放地址"}` : "搜不到东西" });
  } catch (e) {
    tell({ good: false, said: message(e) });
  }
}

export async function checkAllRules() {
  rulesBusy.set(true);
  const names = untracked(rules).map((r) => r.name);
  const next = async (): Promise<void> => {
    const name = names.shift();
    if (name === undefined) return;
    await checkRule(name);
    return next();
  };
  await Promise.all(Array.from({ length: 6 }, next));
  rulesBusy.set(false);
}

const isBad = (r: SourceRule) => !r.off && checks()[r.name]?.good === false;
export const anyBadRule = () => rules().some(isBad);
export function dropBadRules() {
  const bad = untracked(() => rules().filter(isBad));
  say(`已停用 ${bad.length} 个`);
  return change(() => bad.forEach((r) => api.ruleSet(r.name, true)));
}

export async function refreshRules() {
  rulesBusy.set(true);
  try {
    say(`已更新 ${await api.rulesRefresh()} 个片源`);
    await loadRules();
  } catch (e) {
    say(message(e));
  } finally {
    rulesBusy.set(false);
  }
}

// Adding

export const FORMATS: Record<SourceRule["format"], string> = {
  kazumi: "Kazumi 规则",
  animeko: "Animeko 订阅",
  animekojson: "Animeko 订阅",
  stremio: "Stremio 插件",
  maccms: "苹果CMS",
  custom: "自定义规则",
  rss: "RSS / 磁力",
  js: "JS 扩展",
  alist: "Alist 网盘",
};

/** Built-in community rule repositories (online streaming sources, opened in preview to pick). */
export interface BuiltinRepo {
  id: string;
  name: string;
  note: string;
  url: string;
}
export const BUILTIN_REPOS: BuiltinRepo[] = [
  {
    id: "kazumi-official",
    name: "Kazumi 官方规则库",
    note: "社区维护的数十个在线番剧直链/网页源",
    url: "https://raw.githubusercontent.com/Predidit/KazumiRules/main/index.json",
  },
  {
    id: "animeko-creamycake",
    name: "Animeko 精选在线源",
    note: "Creamycake 维护的稳定在线动漫订阅",
    url: "https://sub.creamycake.org/v1/css1.json",
  },
  {
    id: "animeko-majosissi",
    name: "Animeko 聚合在线源",
    note: "MajoSissi 社区聚合在线番剧订阅",
    url: "https://raw.githubusercontent.com/MajoSissi/animeko-source/main/dist/online.json",
  },
];

/** Built-in one-click public anime RSS/magnet sources. */
export interface BuiltinSource {
  id: string;
  name: string;
  note: string;
  payload: string;
}
export const BUILTIN_SOURCES: BuiltinSource[] = [
  {
    id: "mikan",
    name: "Mikan 蜜柑计划",
    note: "热门字幕组新番 RSS / 磁力源（内置 BT 边下边播）",
    payload: JSON.stringify({ format: "rss", name: "Mikan 蜜柑计划", url: "https://mikanani.me/RSS/Search?searchstr={keyword}" }),
  },
  {
    id: "mikan-mirror",
    name: "Mikan 镜像站",
    note: "蜜柑计划备用镜像 RSS / 磁力源",
    payload: JSON.stringify({ format: "rss", name: "Mikan 镜像站", url: "https://mikanime.tv/RSS/Search?searchstr={keyword}" }),
  },
  {
    id: "dmhy",
    name: "动漫花园（DMHY）",
    note: "综合动漫资源 RSS / 磁力源（内置 BT 边下边播）",
    payload: JSON.stringify({ format: "rss", name: "动漫花园（DMHY）", url: "https://share.dmhy.org/topics/rss/rss.xml?keyword={keyword}" }),
  },
  {
    id: "acgrip",
    name: "ACG.RIP",
    note: "轻量稳定字幕组番剧 RSS / 磁力源",
    payload: JSON.stringify({ format: "rss", name: "ACG.RIP", url: "https://acg.rip/.xml?term={keyword}" }),
  },
  {
    id: "nyaa",
    name: "Nyaa Anime",
    note: "国际番剧与生肉/外挂字幕 RSS 磁力源（内置 BT 边下边播）",
    payload: JSON.stringify({ format: "rss", name: "Nyaa Anime", url: "https://nyaa.si/?page=rss&c=1_0&q={keyword}" }),
  },
];

export async function addBuiltinSource(preset: BuiltinSource) {
  try {
    const found = await api.rulesFind(preset.payload);
    const names = found.entries.map((e) => e.name);
    if (names.length === 0) return say(`未能添加 ${preset.name}`);
    await api.rulesAdd(names);
    await loadRules();
    say(`已添加 ${preset.name}`);
  } catch (e) {
    say(message(e));
  }
}
/** What the user typed or pasted. */
export const typed = signal("");
export const finding = signal(false);
export const findError = signal("");
/** What is there, to choose from. */
export const found = signal<RulesFound | null>(null);
/** The names of the chosen ones. */
export const chosen = signal<string[]>([]);
let run = 0;

/** What `text` looks like before it is read; empty when that is not told by it. */
export function looksLike(text: string): string {
  const t = text.trim();
  if (/kazumi:/i.test(t)) return FORMATS.kazumi;
  if (/^stremio:|\/manifest\.json([?#]|$)/i.test(t)) return FORMATS.stremio;
  if (/\/api\.php\/provide\/vod/i.test(t)) return FORMATS.maccms;
  if (/(\/rss|page=rss|rss\.xml|torznab)/i.test(t)) return FORMATS.rss;
  if (/==MiruExtension==|function\s+searchResults|\.js([?#]|$)/i.test(t)) return FORMATS.js;
  if (/^[[{]/.test(t)) {
    if (/"fluxplay"\s*:\s*"rule"/.test(t)) return FORMATS.custom;
    if (/"scriptUrl"|"format"\s*:\s*"js"/.test(t)) return FORMATS.js;
    if (/"format"\s*:\s*"rss"|"rssUrl"/.test(t)) return FORMATS.rss;
    if (/"(api_site|sites)"/.test(t)) return FORMATS.maccms;
    return /"(factoryId|mediaSources)"/.test(t) ? FORMATS.animeko : /"search(URL|ApiConfig)"/.test(t) ? FORMATS.kazumi : "";
  }
  return "";
}

export function type(text: string) {
  typed.set(text);
  dropFound();
}
export function dropFound() {
  run++;
  finding.set(false);
  findError.set("");
  found.set(null);
  chosen.set([]);
  foundSites.set([]);
}

export async function findRules() {
  const what = untracked(typed).trim();
  dropFound();
  if (!what) return findError.set("先填写地址，或粘贴规则");
  const mine = run;
  finding.set(true);
  const own = ownSites(what);
  try {
    // A list may be of licensed sites alone.
    const all = own.length > 0 && !/"rules":\[\{/.test(what) ? { entries: [], skipped: 0 } : await api.rulesFind(what);
    if (mine !== run) return;
    foundSites.set(own);
    found.set(all);
    // Of many, the user chooses.
    if (all.entries.length === 1) chosen.set([all.entries[0]!.name]);
  } catch (e) {
    if (mine === run) findError.set(message(e));
  } finally {
    if (mine === run) finding.set(false);
  }
}

export function choose(name: string) {
  chosen.update((all) => (all.includes(name) ? all.filter((n) => n !== name) : [...all, name]));
}
/** The licensed sites in a list that was exported, which are added with it. */
export const foundSites = signal<string[]>([]);
function ownSites(text: string): string[] {
  try {
    const all = JSON.parse(text) as { fluxplay?: string; sites?: string[] };
    return all.fluxplay === "sources" ? (all.sites ?? []) : [];
  } catch {
    return [];
  }
}

/** Reads what was pasted, dropped or in a file. */
export function takeRules(text: string) {
  type(text);
  return findRules();
}
export async function pasteRules() {
  const text = await Clipboard.readText().catch(() => "");
  if (!text.trim()) return say("剪贴板里没有文字");
  return takeRules(text.trim());
}

const FILES = [{ name: "片源列表", extensions: ["json", "txt"] }];
export async function openRulesFile() {
  try {
    const path = await FileDialog.openFile({ title: "导入片源", buttonLabel: "导入", filters: FILES });
    if (path) await takeRules(await readFile(path, "utf8"));
  } catch (e) {
    say(message(e));
  }
}
/** All the user added, sites and rules, as text for another computer. */
export function exported(): string {
  return JSON.stringify({ ...(JSON.parse(api.rulesExport()) as object), sites: untracked(chosenSites) }, null, 1);
}
export async function saveRulesFile() {
  try {
    const path = await FileDialog.saveFile({ title: "导出片源", fileName: "FluxPlay 片源.json", filters: FILES });
    if (!path) return;
    await writeFile(path, exported());
    say("片源已导出");
  } catch (e) {
    say(message(e));
  }
}

export const chooseAll = () => chosen.set(untracked(found)?.entries.map((e) => e.name) ?? []);
export const chooseNone = () => chosen.set([]);

/** Whether they were added. */
export async function addChosen(): Promise<boolean> {
  try {
    const sites = untracked(foundSites);
    sites.filter((id) => !untracked(chosenSites).includes(id)).forEach(toggleSite);
    const n = untracked(chosen).length > 0 ? api.rulesAdd(untracked(chosen)) : 0;
    say(`已添加 ${n + sites.length} 个片源`);
  } catch (e) {
    findError.set(message(e));
    return false;
  }
  type("");
  await loadRules();
  return true;
}
