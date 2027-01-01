import { AudioPlayer } from "nsh";
import { expect, open, test } from "nsh/test";
import { useEngine, type EngineLike } from "../src/bridge/engine";

/** What must outlive a video that fails, a page that closes, and an answer that comes too late. */

const ok = (data: unknown) => JSON.stringify({ ok: true, data, error: null });
const bad = (error: string) => JSON.stringify({ ok: false, data: null, error });
const range = (n: number) => Array.from({ length: n }, (_, i) => i + 1);
const entry = (platform: string, item_id: string, more: object = {}) => ({ platform, item_id, title: item_id, cover_url: "", episode_id: null as string | null, position_ms: 0, duration_ms: 0, updated_at_secs: 1, ...more });
const item = (id: string, platform = "renren") => ({ id, platform, title: id, author: "", author_id: "", cover_url: "", duration_secs: 0, like_count: 0, comment_count: 0, tags: [] as string[], episode_count: null });
const stream = { url: "http://127.0.0.1/a.mp4", page: false, quality_label: "", qualities: [{ id: "480", label: "480P", locked: false }], subtitles: [{ lang: "zh", label: "中文", url: "https://sub/own" }] };

const settings = new Map<string, string>();
const calls: string[] = [];
let history = [entry("renren", "film", { episode_id: "e1", position_ms: 1_200_000, duration_ms: 7_200_000 })];
let downloads: { id: string; platform: string; item_id: string; episode_id: string; title: string; status: string }[] = [];
/** Which downloads are refused. */
let full = (_episode: string) => false;
let subtitleCame = () => {};
let liveCame: Record<string, () => void> = {};
let stationsFail = false;
let known = (_title: string) => false;
const phone: string[] = [];

const answers: Record<string, (...a: any[]) => unknown> = {
  getSetting: (k: string) => ok(settings.get(k) ?? null),
  setSetting: (k: string, v: string) => (settings.set(k, v), ok(null)),
  resolvePlayback: async () => ok({ session_id: "s", ...stream }),
  checkPlayback: async () => ok({ page: false, torrent: false }),
  // The second season goes on from the first: 13 and on here, from 1 at the platform.
  listEpisodes: async (platform: string) => ok(platform === "bangumi" ? range(30).map((n) => ({ id: `b${n}`, index: n + 12, title: "2020-01-01 名", duration_secs: 0, is_free: true })) : range(30).map((n) => ({ id: `e${n}`, index: n, title: `${n}`, duration_secs: 0, is_free: true }))),
  getDetail: async (platform: string, id: string) => ok({ item: { ...item(id, platform), title: "动画" }, description: "", publish_time: null, extra: { original: "アニメ", names: "" } }),
  animePlaces: async () => ok({ names: ["アニメ"], places: [{ site: "renren", name: "人人视频", url: "https://r.example", regions: [], platform: "renren", item_id: "series" }] }),
  search: async () => ok({ items: [], next_cursor: null, has_more: false }),
  fetchFeed: async (platform: string) => (calls.push(`feed ${platform}`), ok({ items: [item("popular", "bilibili")], next_cursor: null, has_more: false })),
  fetchComments: async () => ok({ items: [], next_cursor: null, has_more: false }),
  fetchRelated: async () => ok({ items: [], next_cursor: null, has_more: false }),
  tvSources: async () => ok({ sites: [], channel_count: 0, server: null, rules: [] }),
  tvExportRules: () => ok(JSON.stringify({ fluxplay: "sources", rules: [{ name: "甲站" }] })),
  tvPreviewRules: async (what: string) => ok({ entries: JSON.parse(what).rules.map((r: { name: string }) => ({ name: r.name, format: "kazumi", site: "", had: false })), skipped: 0 }),
  recordHistory: (platform: string, item_id: string, title: string, cover_url: string, episode_id: string, position_ms: number, duration_ms: number) => {
    history = [{ platform, item_id, title, cover_url, episode_id, position_ms, duration_ms, updated_at_secs: 2 }, ...history.filter((h) => h.item_id !== item_id)];
    return ok(null);
  },
  listHistory: () => ok(history),
  listFavorites: () => ok([]),
  openComic: async (path: string) => ok({ title: path, images: ["1", "2"] }),
  startDownload: async (platform: string, item_id: string, episode_id: string, title: string) => {
    if (full(episode_id)) return bad("磁盘满了");
    downloads = [{ id: `d${downloads.length + 1}`, platform, item_id, episode_id, title, status: "completed" }, ...downloads];
    return ok("d");
  },
  listDownloads: () => ok(downloads),
  resumeDownload: async () => bad("没有网络"),
  removeDownload: (id: string) => void (downloads = downloads.filter((d) => d.id !== id)),
  fetchSubtitle: async (_p: string, url: string) => ok([{ start_ms: 0, end_ms: 9e6, text: url }]),
  searchOnlineSubtitles: async () => ok([{ title: "网上的", lang: "zh", format: "srt", url: "https://sub/online", source: "" }]),
  downloadOnlineSubtitle: (url: string) => new Promise((done) => (subtitleCame = () => done(ok([{ start_ms: 0, end_ms: 9e6, text: url }])))),
  liveResolve: (_l: string, _r: string, _skip: number, quality: string) => new Promise((done) => (liveCame[quality] = () => done(ok({ session_id: "", ...stream, url: `https://live/${quality}`, quality_label: quality || "原画", qualities: [{ id: "hd", label: "高清", locked: false }, { id: "sd", label: "标清", locked: false }, { id: "vip", label: "蓝光", locked: true }] })))),
  searchRadioStations: async (_q: string, _t: string, page: number) => (calls.push(`stations ${page}`), stationsFail ? bad("没有网络") : ok([{ id: `r${page}`, name: `台${page}`, url: "https://r/1", country: "", tags: "", favicon: "", bitrate: 0 }])),
  scrapeLocalMetadata: async (titles: string) => (calls.push(`scrape ${JSON.parse(titles).length}`), ok(JSON.parse(titles).filter(known).map((query: string) => ({ query, title: query, cover_url: "c", summary: "", bangumi_id: "1" })))),
  audioResolve: async (_p: string, id: string) => (calls.push(`audio ${id}`), ok({ session_id: "a", ...stream })),
  remoteUpdateNowPlaying: (state: string) => (phone.push(JSON.parse(state)?.title ?? "null"), ok(true)),
  remotePollPlayerCommands: () => ok([]),
  releaseStream: () => undefined,
  warmStream: () => undefined,
};
useEngine(new Proxy({} as Record<string, unknown>, {
  get: (_t, name: string) => (...a: unknown[]) => {
    if (answers[name]) return answers[name]!(...a);
    return /^(fetch|list|stream)/.test(name) ? Promise.resolve(ok([])) : ok(null);
  },
}) as unknown as EngineLike);

const anime = await import("../src/stores/anime");
const app = await import("../src/stores/app");
const audio = await import("../src/stores/audio");
const { spinBlindBox } = await import("../src/stores/blindbox");
const comic = await import("../src/stores/comic");
const library = await import("../src/stores/library");
const live = await import("../src/stores/live");
const local = await import("../src/stores/local");
const player = await import("../src/stores/player");
const radio = await import("../src/stores/radio");
const rules = await import("../src/stores/rules");
const { chosenSites } = await import("../src/stores/sites");
const settle = (ms = 20) => new Promise((r) => setTimeout(r, ms));
const said = () => app.toast()?.text ?? "";

test("closed before it loaded, a video keeps its place and its length", async () => {
  library.loadHistory();
  player.openVideo([item("film")], 0);
  await settle();
  expect(player.position()).toBe(1200);
  player.closeVideo();
  expect(history[0]).toMatchObject({ item_id: "film", episode_id: "e1", position_ms: 1_200_000, duration_ms: 7_200_000 });
  // It goes on there the next time.
  player.openVideo([item("film")], 0);
  await settle();
  expect(player.position()).toBe(1200);
  // Another episode is not as long as the one before.
  player.playEpisode("e2");
  await settle();
  player.closeVideo();
  expect(history[0]).toMatchObject({ episode_id: "e2", position_ms: 0, duration_ms: 0 });
});

test("the phone hears once that the player closed", async () => {
  player.openVideo([item("film")], 0);
  await settle(1000);
  player.closeVideo();
  await settle(2000);
  expect(phone.slice(phone.lastIndexOf("film"))).toEqual(["film", "null"]);
});

test("a second comic opens over the first", async () => {
  await comic.openComic("/a.cbz");
  await comic.openComic("/b.cbz");
  expect([comic.comicTitle(), comic.comicImages().length, comic.comicOpening()]).toEqual(["/b.cbz", 2, false]);
  comic.closeComic();
});

test("what the app exported brings its rules as well as its sites", async () => {
  chosenSites.set(["wetv"]);
  await rules.takeRules(rules.exported());
  expect([rules.foundSites(), rules.found()?.entries.map((e) => e.name)]).toEqual([["wetv"], ["甲站"]]);
  rules.dropFound();
  chosenSites.set([]);
});

test("an online subtitle stays with the episode it was chosen for", async () => {
  player.setSubtitle("zh");
  player.openVideo([item("film")], 0, { episode: "e1" });
  await settle();
  player.onLoad(7200);
  await player.searchOnlineSubtitles();
  const found = player.onlineSubs()[0]!;
  // It comes when another episode plays.
  const late = player.applyOnlineSubtitle(found);
  player.playEpisode("e2");
  await settle();
  subtitleCame();
  await late;
  expect(player.line()).toBe("https://sub/own");
  const now = player.applyOnlineSubtitle(found);
  subtitleCame();
  await now;
  expect(player.line()).toBe("https://sub/online");
  // Another quality of the same keeps it, the next episode has its own again.
  player.setQuality("480");
  await settle();
  subtitleCame();
  await settle();
  expect(player.line()).toBe("https://sub/online");
  player.playEpisode("e3");
  await settle();
  expect(player.line()).toBe("https://sub/own");
  player.closeVideo();
  player.setSubtitle("");
});

test("an album that broke asks for a new address at the next press, where it was", async () => {
  const hear: Record<string, (e: any) => void> = {};
  const { on, play, seek } = AudioPlayer.prototype;
  Object.assign(AudioPlayer.prototype, { on: (e: string, does: (e: any) => void) => ((hear[e] = does), () => undefined), play: async () => undefined, seek: () => undefined });
  try {
    const track = { id: "t1", album_id: "a", index: 1, title: "一", duration_secs: 100, is_free: true };
    await audio.playTrack({ platform: "podcast", id: "a", title: "专辑", author: "", cover_url: "" }, [track], 0, 1);
    hear.progress!({ currentTime: 42 });
    hear.error!({ message: "地址过期了" });
    expect([audio.playing(), said()]).toEqual([false, "播放失败：地址过期了"]);
    calls.length = 0;
    audio.toggleAudio();
    await settle();
    expect([calls, audio.playing(), audio.at()]).toEqual([["audio t1"], true, 42]);
    // The timer stops whatever plays by then.
    audio.setSleep("0.0005");
    player.openVideo([item("film")], 0);
    await settle(80);
    expect([player.paused(), audio.sleep()]).toEqual([true, "0"]);
    player.closeVideo();
    audio.closeAudio();
  } finally {
    Object.assign(AudioPlayer.prototype, { on, play, seek });
  }
});

test("downloads: refused is told, and what failed stays on the list until it goes on", async () => {
  full = () => true;
  expect(await library.download("renren", "x", "e1", "片")).toBe(false);
  expect(said()).toBe("磁盘满了");
  const failed = { id: "old", platform: "renren", item_id: "x", episode_id: "e1", title: "片", status: "failed" };
  downloads = [failed];
  await library.retryDownload(failed as any);
  expect([library.downloads().map((d) => d.id), said()]).toEqual([["old"], "没有网络"]);
  downloads = [{ ...failed, status: "cancelled" }];
  await library.retryDownload(downloads[0] as any);
  expect(library.downloads().map((d) => d.id)).toEqual(["old"]);
  full = () => false;
  expect(await library.download("renren", "x", "e2", "片")).toBe(true);
  downloads = [{ ...failed, status: "paused" }];
  library.loadDownloads();
  library.clearDownloads();
  expect(library.downloads()).toHaveLength(1);
  downloads = [];
});

test("a season: what is queued is counted, what is not is told once; its danmaku are asked for by the season's own number", async () => {
  settings.set("ui_danmaku_api", "https://dm.example");
  anime.openAnime("9");
  for (let i = 0; i < 50 && anime.best()?.state !== "ok"; i++) await settle();
  full = (episode) => episode === "e2" || episode === "e3";
  await anime.cacheWholeSeason();
  expect(said()).toBe("已将 22 话加入离线下载队列；2 话没能加入：磁盘满了；一次最多 24 话，还有 6 话，再点一次继续");
  full = () => false;
  await anime.cacheWholeSeason();
  expect([said(), downloads.length]).toEqual(["已将 8 话加入离线下载队列", 30]);

  const asked: string[] = [];
  const real = globalThis.fetch;
  globalThis.fetch = (async (url: string) => {
    asked.push(String(url));
    return new Response(JSON.stringify(String(url).includes("/search/") ? { animes: [{ episodes: [{ episodeId: 5 }] }] } : { comments: [{ p: "1,5,255", m: "顶上" }, { p: "2,4,255", m: "底下" }, { p: "3,1,255", m: "飘过" }] }));
  }) as typeof fetch;
  try {
    anime.playPart(14);
    await settle(60);
  } finally {
    globalThis.fetch = real;
  }
  expect(player.episodeId()).toBe("e2");
  expect(asked[0]).toContain("&episode=2");
  expect(player.danmaku().map((d) => d.mode)).toEqual([5, 4, 1]);
  player.closeVideo();
  anime.closeAnime();
  downloads = [];
});

test("a live room: the quality chosen last plays, one that is locked is not asked for", async () => {
  live.openRoom({ room_id: "1", sub_platform: "huya", title: "房", streamer: "主播", cover_url: "" });
  liveCame[""]!();
  await settle();
  expect(live.liveQualities().map((q) => q.id)).toEqual(["hd", "sd", "vip"]);
  live.setLiveQuality("hd");
  live.setLiveQuality("sd");
  liveCame.sd!();
  await settle();
  liveCame.hd!();
  await settle();
  expect([live.liveQuality(), live.cells()[0]!.url]).toEqual(["sd", "https://live/sd"]);
  live.setLiveQuality("vip");
  expect(live.liveQuality()).toBe("sd");
  live.closeStage();
});

test("stations: a page that failed is asked for again, not skipped", async () => {
  await radio.loadStations();
  stationsFail = true;
  await radio.loadStations(true);
  expect([radio.radioError(), radio.stations().length]).toEqual(["没有网络", 1]);
  stationsFail = false;
  calls.length = 0;
  await radio.loadStations(true);
  expect([calls, radio.radioError(), radio.stations().length]).toEqual([["stations 2"], "", 2]);
});

test("posters: titles nothing is known of do not keep the others from their turn", async () => {
  const files = range(30).map((n) => item(`片${n}`, "local"));
  known = (title) => title === "片30";
  calls.length = 0;
  await local.scrapeItems(files);
  await local.scrapeItems(files);
  expect(calls).toEqual(["scrape 25", "scrape 5"]);
  expect(Object.keys(local.scrapedPosters())).toEqual(["片30"]);
});

test("the blind box holds no comics or books", async () => {
  history = [entry("local", "comic:/a.cbz"), entry("local", "book:/b.epub")];
  library.loadHistory();
  calls.length = 0;
  await spinBlindBox();
  expect([calls[0], player.item()?.id]).toEqual(["feed bilibili", "popular"]);
  player.closeVideo();
});

test("the start says when nothing of it will be kept", async () => {
  const app = await open("./LostApp.tsx", { width: 1240, height: 800, platform: "macos" });
  await app.waitUntil(() => app.texts().includes("打不开保存的数据，这次的记录不会留下"));
});
