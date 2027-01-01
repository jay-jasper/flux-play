import { useEngine, type EngineLike } from "../src/bridge/engine";

/** Answers for the app's tests, without the network. Import it before `App`. */

const ok = (data: unknown) => JSON.stringify({ ok: true, data, error: null });
const bad = (error: string) => JSON.stringify({ ok: false, data: null, error });

// The rail stays, so that tests reach its entries at once.
const word = (n: number) => ({ id: `w${n}`, word: `単語${n}`, reading: "たんご", meaning: `意思${n}`, level: "N3", sentence: `これは単語${n}です`, translation: "译文", grammar: "", animeTitle: "动画", screenshotPath: "", audioPath: "", createdAt: n, reps: 0, intervalDays: 0, ease: 2.5, dueAt: 0 });
let studyCards = [word(1), word(2)];
let studyVersion = 1;
const settings = new Map<string, string>([["ui_rail_hides", "off"], ["ui_start", "bilibili"], ["ui_places_asked", "1"]]);
let history: Record<string, unknown>[] = [];
let favorites: Record<string, unknown>[] = [];
let downloads: Record<string, unknown>[] = [];
let failFeed = false;
const FOUND_RULES = [
  { name: "甲站", format: "kazumi", site: "https://a.example/", off: false },
  { name: "乙站", format: "animeko", site: "https://b.example/", off: false },
  { name: "丙站", format: "kazumi", site: "https://c.example/", off: false },
];
const ruleList = (): typeof FOUND_RULES => JSON.parse(settings.get("rules") || "[]");
const logins = new Set<string>();
let looks = 0;
let downloadDir = "/downloads";
let folders: string[] = [];

function video(platform: string, n: number, name = "视频") {
  return {
    id: `${platform}-${n}`,
    platform,
    title: `${name}${n}`,
    author: `作者${n}`,
    author_id: `up${n}`,
    cover_url: "",
    duration_secs: 60 + n,
    like_count: 12345,
    comment_count: 0,
    tags: [],
    episode_count: null,
  };
}
const group = (key: string, name: string, options: string[]) => ({ key, name, options: [{ id: "", name: "全部" }, ...options.map((o) => ({ id: o, name: o }))] });
const comment = (id: string, text: string, reply_count = 0) => ({ id, author: "路人", text, like_count: 3, created_at: 0, reply_count, replies: [], reply_cursor: reply_count ? "0" : null });
const plain = { page: false, qualities: [], subtitles: [] };
const range = (n: number) => Array.from({ length: n }, (_, i) => i + 1);

/** The live rooms that are listened to. */
const chats = new Map<number, string>();
let chatId = 0;
/** How often `ss-once` was asked for: it plays once, as a source that breaks. */
let asked = 0;
const refuses = (id: string) => id === "ss-no" || (id === "ss-once" && asked++ > 0);
const place = (site: string, name: string, platform: string, item_id: string) => ({ site, name, url: `https://${site}.example`, regions: platform ? [] : ["TW"], platform, item_id });

export const fake: Record<string, (...a: any[]) => unknown> = {
  getSetting: (k: string) => ok(settings.get(k) ?? null),
  setSetting: (k: string, v: string) => (settings.set(k, v), ok(null)),
  setOverseasProxy: () => ok(null),
  hasLogin: (p: string) => ok(logins.has(p)),
  setLogin: (p: string, cookie: string) => (/session|token/.test(cookie) ? (logins.add(p), ok(null)) : bad("这段 Cookie 里没有登录信息")),
  // The page is signed in to at the second look.
  takeWebLogin: async (p: string) => (looks++ ? (logins.add(p), ok(true)) : ok(false)),
  signOut: async (p: string) => (logins.delete(p), (looks = 0), ok(null)),
  account: async (p: string) => ok({ name: `我的${p}`, avatar: "", note: "年度大会员" }),
  bilibiliQr: async () => ok({ qrcode_key: "k", rows: ["1010", "0110"] }),
  bilibiliQrPoll: async () => (logins.add("bilibili"), ok({ code: 0, message: "", logged_in: true })),
  setDownloadDir: (dir: string) => ((downloadDir = dir), ok(null)),
  exportData: () => ok(null),
  importData: () => ok([2, 1]),
  saveFrame: async (_url: string, _at: number, name: string) => ok(`/tmp/${name}.png`),
  paths: () => ok({ data_path: "/data/flux.json", download_dir: downloadDir }),
  recordHistory: (platform, item_id, title, cover_url, episode_id, position_ms, duration_ms) => {
    history = history.filter((h) => h.item_id !== item_id);
    history.unshift({ platform, item_id, title, cover_url, episode_id, position_ms, duration_ms, updated_at_secs: Math.floor(Date.now() / 1000) });
    return ok(null);
  },
  openComic: async (path: string) => (path.endsWith(".cbz") ? ok({ title: path.split("/").at(-1)!.slice(0, -4), images: [1, 2, 3, 4].map((n) => `/tmp/flux/comic/${n}.png`) }) : bad("这不是能打开的漫画")),
  parseLocalEbook: async (path: string) => ok({ title: path.split("/").at(-1)!.replace(/\.\w+$/, ""), chapters: [1, 2, 3].map((n) => ({ id: String(n), title: `第${n}节`, paragraphs: [`第${n}节的正文`] })) }),
  listHistory: () => ok(history),
  clearHistory: () => ((history = []), ok(null)),
  toggleFavorite: (category, platform, item_id, title, author, cover_url) => {
    const had = favorites.some((f) => f.item_id === item_id);
    favorites = favorites.filter((f) => f.item_id !== item_id);
    if (!had) favorites.unshift({ category, platform, item_id, title, author, cover_url, added_at_secs: 0 });
    return ok(!had);
  },
  listFavorites: () => ok(favorites),
  removeHistory: (_p, id) => ((history = history.filter((h) => h.item_id !== id)), ok(null)),
  listFilters: async (platform, scope) =>
    ok(platform === "bilibili" && scope === "zone" ? [group("zone", "分区", ["游戏", "音乐"])] : platform === "ximalaya" && scope === "search" ? [group("price", "费用", ["只看免费"])] : []),
  liveFilters: async (live) => ok(live === "bilibili" ? [group("sort", "排序", ["最新"])] : []),
  suggest: async (_p, q) => ok(q ? [`${q}教程`] : ["大热门"]),
  fetchFeed: async (platform, channel, chosen) => {
    if (cut) return bad(`网络错误：error sending request for url (https://www.${platform}.com/)`);
    if (platform === "hongguo" && !failFeed) {
      failFeed = true;
      return bad("接口拒绝了请求");
    }
    return ok({ items: range(6).map((n) => video(platform, n, channel === "my:follow" ? (platform === "renren" ? "在追的剧" : "关注的视频") : chosen ? JSON.parse(chosen).zone : channel === "zone" ? "分区" : "视频")), next_cursor: null, has_more: false });
  },
  search: async (platform, q) => platform === "mytv" && settings.get("rules") ? ok({ items: ruleList().filter((r) => !r.off).map(({ name }, i) => ({ ...video(platform, i, q), id: `rule:${name}:https://a.example/${i}`, author: name })), next_cursor: null, has_more: false }) : platform === "renren" && q.startsWith("动画") ? ok({ items: [{ ...video(platform, 1, "动画"), id: "aa1", author: "全2话" }], next_cursor: null, has_more: false }) : ok({ items: [video(platform, 99, q)], next_cursor: null, has_more: false }),
  fetchRelated: async (platform) => ok({ items: [video(platform, 50, "相关")], next_cursor: null, has_more: false }),
  fetchAuthor: async (platform, id) => ok({ items: [video(platform, 60, `${id}的作品`)], next_cursor: null, has_more: false }),
  getDetail: async (platform, id) =>
    platform === "bangumi"
      ? ok({ item: { ...video(platform, 1, "动画"), id, author: "2026-10-01", tags: ["8.5 分"] }, description: "一段剧情", publish_time: null, extra: { original: "アニメ", names: "", score: "8.5 分", votes: "1200", rank: "43", kind: "TV", episodes: "3", date: "2026-10-01", weekday: "星期四", studio: "制作社", tags: "治愈\n奇幻", url: "https://bgm.tv/subject/1" } })
      : ok({ item: { ...video(platform, 1), ...(platform === "hongguo" ? { episode_count: 80 } : {}) }, description: "一段介绍", publish_time: null }),
  listEpisodes: async (platform, id) =>
    platform === "hongguo" ? ok(range(logins.has("hongguo") ? 80 : 2).map((n) => ({ id: `hg${n}`, index: n, title: `第 ${n} 集`, duration_secs: 60, is_free: true }))) :
    id === "ss-once" ? ok(range(2).map((n) => ({ id: `once${n}`, index: n, title: `会断的第${n}话`, duration_secs: 0, is_free: true }))) :
    platform === "bangumi"
      ? ok([{ id: "b1", index: 1, title: "2026-10-01 开始", duration_secs: 0, is_free: false }, { id: "b2", index: 2, title: "2026-10-08 继续", duration_secs: 0, is_free: false }, { id: "b3", index: 3, title: "2099-01-01 将来", duration_secs: 0, is_free: false }])
      : platform === "renren" && id.startsWith("aa") ? ok(range(2).map((n) => ({ id: `${id}_${n}`, index: n, title: `第${n}话 名字`, duration_secs: 0, is_free: true }))) : ok(id === "bilibili-2" ? range(3).map((n) => ({ id: `ep${n}`, index: n, title: `分集${n}`, duration_secs: 60, is_free: true })) : []),
  fetchComments: async () =>
    ok({ items: [comment("c1", "第一条评论", 1)], next_cursor: null, has_more: false }),
  fetchReplies: async () => ok({ items: [comment("r1", "一条回复")], next_cursor: null, has_more: false }),
  fetchDanmaku: async () => ok([{ time_ms: 500, text: "弹幕来了", color_rgb: 0xffffff, mode: 1 }]),
  resolvePlayback: async (platform, id, ep) =>
    refuses(id) ? bad("所在地区不可观看") : ok({
      session_id: "s",
      url: `http://127.0.0.1/${platform}/${id}/${ep}.mp4`,
      quality_label: platform === "local" ? "日语" : "720P",
      ...plain,
      ...(platform === "local" ? { qualities: [{ id: "1", label: "日语", locked: false }, { id: "2", label: "国语", locked: false }], subtitles: [{ lang: "en", label: "英语", url: `${id}#stream=3` }, { lang: "zh", label: "中文", url: `${id}#stream=4` }] } : {}),
    }),
  checkPlayback: async (_platform, id) => (refuses(id) ? bad("所在地区不可观看") : ok({ page: false, torrent: false })),
  resolveAhead: (...a) => fake.resolvePlayback!(...a),
  streamReady: async () => ok(null),
  releaseStream: () => undefined,
  dlnaDiscover: async () => ok([{ name: "客厅电视", location: "http://192.168.1.20:80/d.xml", control_url: "http://192.168.1.20/c" }, { name: "书房投影", location: "http://192.168.1.21:80/d.xml", control_url: "http://192.168.1.21/c" }]),
  dlnaCast: async () => ok(null),
  streamRefused: () => ok(""),
  warmStream: () => undefined,
  liveCategories: async () => ok([{ id: "1", name: "英雄联盟" }, { id: "2", name: "户外" }]),
  liveRooms: async (live, cat, _chosen, page) =>
    ok(page > 1 ? [] : range(5).map((n) => ({ room_id: `${n}`, sub_platform: live, title: `房间${cat}-${n}`, streamer: `主播${n}`, cover_url: "", viewer_count: 9, is_live: true, category: "" }))),
  liveSearch: async (live, q, page) =>
    ok(page > 1 ? [] : [{ room_id: "77", sub_platform: live, title: `${q}的房间`, streamer: q, cover_url: "", viewer_count: 9, is_live: true, category: "" }]),
  fetchSubtitle: async (_p, url) => ok([{ start_ms: 0, end_ms: 9e6, text: `字幕 ${url.split("/").pop()}` }]),
  liveChatOpen: async (_live: string, room: string) => (chats.set(++chatId, room), ok(chatId)),
  liveChatNext: async (id: number) => {
    if (!chats.has(id)) return bad("已经离开这个直播间");
    await new Promise((r) => setTimeout(r, 60));
    return ok({ items: chats.has(id) ? [{ time_ms: 0, text: `${chats.get(id)}有人说话`, color_rgb: 0xffffff, mode: 1 }] : [], state: "on" });
  },
  liveChatClose: (id: number) => void chats.delete(id),
  liveResolve: async (_l, room, _skip, quality) => ok({ session_id: "", url: `https://live/${room}${quality && `-${quality}`}.m3u8`, quality_label: quality === "hd" ? "高清" : "原画", ...plain, qualities: [{ id: "best", label: "原画", locked: false }, { id: "hd", label: "高清", locked: false }, { id: "vip", label: "蓝光", locked: true }] }),
  readerDiscover: async (_c, _chosen, page) =>
    ok(page > 1 ? [] : [{ id: "b1", title: "一本书", author: "作家", cover_url: "", summary: "", category: "", word_count: 1000000, status: "连载" }]),
  readerSearch: async () => ok([]),
  readerChapters: async () => ok(range(3).map((n) => ({ id: `ch${n}`, index: n, title: `第${n}章`, word_count: 0, is_free: n < 3 }))),
  readerChapter: async (_b, id) => ok({ title: `标题${id}`, paragraphs: [`正文${id}`], font_url: null, is_preview: id === "ch3" }),
  audioCategories: async (platform) => ok(platform === "podcast" ? [{ id: "", name: "热门" }, { id: "1303", name: "喜剧" }] : [{ id: "youshengshu", name: "有声书" }, { id: "lishi", name: "历史" }]),
  audioAuthor: async (_p, _a, page) => ok(page > 1 ? [] : [{ id: "a2", title: "另一张专辑", author: "主播", cover_url: "", summary: "", track_count: 3, play_count: 0, author_id: "z1", is_paid: false }]),
  audioDiscover: async (platform, c, _chosen, page) =>
    ok(page > 1 ? [] : [{ id: "a1", title: c === "my:follow" ? "订阅的专辑" : platform === "podcast" ? "一档播客" : "一张专辑", author: "主播", cover_url: "", summary: "", track_count: 3, play_count: 0, author_id: "z1", is_paid: false }]),
  audioSearch: async () => ok([]),
  audioTracks: async (platform, _a, page) =>
    ok(page > 1 ? [] : range(3).map((n) => ({ id: platform === "podcast" ? `https://sound.example/${n}.mp3` : `t${n}`, album_id: "a1", index: n, title: `第${n}集`, duration_secs: 100, is_free: n !== 2 }))),
  audioResolve: async (_p, id) => ok({ session_id: "s", url: `http://127.0.0.1/${encodeURIComponent(id)}.m4a`, quality_label: "", ...plain }),
  localState: () => ok({ folders, ffmpeg: true }),
  localAddFolder: (path: string) => {
    if (path.endsWith(".txt")) return bad("找不到这个文件夹");
    if (!folders.includes(path)) folders = [...folders, path];
    return ok(folders);
  },
  localRemoveFolder: (path: string) => ok((folders = folders.filter((f) => f !== path))),
  localOpen: async (path: string) => ok({ item: { ...video("local", 1), id: path, title: path.split("/").pop(), author: "", author_id: "" }, episode: "" }),
  tvSources: async () => ok({ sites: [], channel_count: settings.get("m3u") ? 2 : 0, server: settings.get("server") ?? null, rules: JSON.parse(settings.get("rules") || "[]") }),
  tvPreviewRules: async (what: string) => (decodeURIComponent(what).includes("规则") ? ok({ entries: FOUND_RULES.map(({ off: _, ...r }) => ({ ...r, had: ruleList().some((o) => o.name === r.name) })), skipped: 1 }) : bad("这个地址里不是片源规则")),
  tvAddRules: (names: string) => {
    const chosen = FOUND_RULES.filter((r) => JSON.parse(names).includes(r.name));
    settings.set("rules", JSON.stringify([...ruleList().filter((o) => !chosen.some((c) => c.name === o.name)), ...chosen]));
    return ok(chosen.length);
  },
  tvExportRules: () => ok(JSON.stringify({ fluxplay: "sources", rules: ruleList() })),
  fetchSkipTimes: async () => ok([]),
  savePicture: (_data: string, name: string) => ok(`/tmp/${name}.png`),
  privacySupport: () => ok({ capture: true, click_through: true, opacity: true, dock: true, guards: false, camera: false, microphone: false }),
  setWindowAlpha: () => ok(true),
  setDockHidden: () => ok(true),
  setClickThrough: () => ok(true),
  visionPoll: () => ok({ running: false, events: [] }),
  meetingAppRunning: async () => ok(false),
  remoteUpdateNowPlaying: () => ok(true),
  remotePollPlayerCommands: () => ok([]),
  nativeTtsSpeak: async () => ok(true),
  nativeTtsStop: () => undefined,
  studyState: () => ok({ version: studyVersion, cards: studyCards, gone: {}, log: {} }),
  studyVersion: () => studyVersion,
  studyReview: (id: string, quality: number) => {
    studyCards = studyCards.map((c) => (c.id === id ? { ...c, reps: quality ? 1 : 0, intervalDays: quality ? 1 : 0, dueAt: Date.now() + (quality ? 86_400_000 : 600_000) } : c));
    studyVersion++;
    return ok(null);
  },
  studyRemove: (id: string) => ((studyCards = studyCards.filter((c) => c.id !== id)), studyVersion++, ok(true)),
  growthReport: () => ok({ watch_hours: 1.5, history_count: 3, favorites_count: 1, total_cards: 2, mastered_cards: 0, streak: 2, today_count: 1, top_platforms: [{ name: "Bilibili", count: 3 }], heatmap_28d: range(28).map((n) => n % 4) }),
  detectLocalAi: () => ok({ has_whisper: false, has_ollama: false, has_tts: true, whisper_install: "brew install whisper-cpp", ollama_install: "brew install ollama" }),
  searchRadioStations: async (query: string, tag: string, page: number) => ok(page > 2 ? [] : range(4).map((n) => ({ id: `r${page}-${n}`, name: `${query || tag}电台${page}-${n}`, url: `https://radio.example/${n}`, country: "日本", tags: "music", favicon: "", bitrate: 128 }))),
  fetchHotBoard: async (source: string) => (source === "v2ex" ? bad("热榜的格式变了") : ok([{ id: "1", title: `${source}的话题`, url: "https://ex.example/1", source, hot: "8 分", sub: "" }])),
  fetchRssFeed: async () => ok([{ id: "1", title: "订阅的文章", url: "https://ex.example/2", source: "RSS", hot: "2026-12-31", sub: "" }]),
  searchWallpapers: async (source: string) => ok(range(3).map((n) => ({ id: `${source}-${n}`, url: `https://wall.example/${n}.jpg`, thumb: "", resolution: "3840x2160", category: "anime", views: n, colors: ["#336699"] }))),
  listDesktopMonitors: async () => ok([{ index: -1, name: "所有显示器" }, { index: 0, name: "内建显示器" }]),
  setDesktopWallpaper: async () => bad("系统没有接受这张壁纸"),
  tvRefreshRules: async () => ok(2),
  tvCheckRule: async (name: string) => (name === "甲站" ? ok({ titles: 3, episodes: 12, plays: "stream", why: "" }) : bad("网站要先通过人机验证")),
  tvSetRule: (name: string, off: boolean) => (settings.set("rules", JSON.stringify(JSON.parse(settings.get("rules")!).map((r: { name: string }) => (r.name === name ? { ...r, off } : r)))), ok(null)),
  tvRemoveRule: (name: string) => (settings.set("rules", JSON.stringify(name ? JSON.parse(settings.get("rules")!).filter((r: { name: string }) => r.name !== name) : [])), ok(null)),
  tvAddServer: async (_url: string, _user: string, password: string) => (password.endsWith("对") ? (settings.set("server", "家里的影库"), ok("家里的影库")) : bad("用户名或密码不对")),
  tvForgetServer: () => (settings.delete("server"), ok(null)),
  // The third anime is known by its id, at places that fail in different ways.
  animePlaces: async (id: string) =>
    ok(id === "bangumi-3"
      ? { names: ["アニメ"], places: [place("muse", "不给看的频道", "youtube", "ss-no"), place("bilibili", "哔哩哔哩", "bilibili", "ss-once"), place("renren", "人人视频", "renren", "aa7"), place("gamer", "動畫瘋", "", "")] }
      : { names: [], places: id === "bangumi-4" ? [place("bilibili", "哔哩哔哩", "bilibili", "ss9")] : [] }),
  tvAddSource: async (kind, url) => (settings.set(kind, url), ok(2)),
  tvClearSource: (kind) => (settings.delete(kind), ok(null)),
  startDownload: async (platform, item_id, episode_id, title) => {
    downloads.unshift({ id: "d1", platform, item_id, episode_id, title, save_path: "/downloads/x.mp4", downloaded_bytes: 2097152, total_bytes: 2097152, status: "completed", error: null });
    return ok("d1");
  },
  listDownloads: () => ok(downloads),
  pauseDownload: (id: string) => ((downloads = downloads.map((d) => (d.id === id ? { ...d, status: "paused" } : d))), ok(true)),
  resumeDownload: async (id: string) => ((downloads = downloads.map((d) => (d.id === id ? { ...d, status: "completed", error: null } : d))), ok(true)),
  storageWarning: () => ok(null),
  removeDownload: (id: string) => void (downloads = downloads.filter((d) => d.id !== id)),
};

useEngine(fake as unknown as EngineLike);

let cut = false;
/** No platform is reached. */
export const cutOff = () => (cut = true);

/** As on a computer the app was never on. */
export const forgetAnswers = () => settings.delete("ui_places_asked");
