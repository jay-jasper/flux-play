import { expect, test } from "nsh/test";
import { useEngine, type EngineLike } from "../src/bridge/engine";

const ok = (data: unknown) => JSON.stringify({ ok: true, data, error: null });
const bad = (error: string) => JSON.stringify({ ok: false, data: null, error });
const item = (id: string, platform = "mytv") => ({ id, platform, title: id, author: id, author_id: "", cover_url: "", duration_secs: 0, like_count: 0, comment_count: 0, tags: [], episode_count: null });
const settings = new Map<string, string>();
const calls: string[] = [];
let sessions = 0;
/** What rules find for a title, and what each is. */
const FOUND: Record<string, "direct" | "torrent" | "page" | "slow"> = { "rule:%E7%A3%81:x": "torrent", "rule:%E7%9B%B4:x": "direct", "rule:%E9%A1%B5:x": "page" };
const part = (id: string, index: number, title = `第${index}话`) => ({ id, index, title, duration_secs: 0, is_free: true });
const kind = (id: string) => (id.includes("magnet:") ? "torrent" : FOUND[id] ?? "direct");
let gate: Promise<void> | null = null;
let ready: Promise<void> | null = null;

const fake: Record<string, (...a: any[]) => unknown> = {
  getSetting: (k) => ok(settings.get(k) ?? null),
  setSetting: (k, v) => (settings.set(k, v), ok(null)),
  resolvePlayback: async (_p, id, ep) => {
    calls.push(`resolve ${id} ${ep}`);
    const bt = kind(id) === "torrent" || kind(ep) === "torrent";
    if (bt && settings.get("bt_consent") !== "yes") return bad("BT 播放要先在电脑上的 FluxPlay 里同意一次");
    return ok({ session_id: `${bt ? "t" : "s"}${++sessions}`, url: `http://127.0.0.1/${sessions}`, page: kind(id) === "page", quality_label: "", qualities: [], subtitles: [] });
  },
  streamReady: (s, secs) => {
    calls.push(`ready ${s} ${secs}`);
    return ready ? ready.then(() => ok(null)) : Promise.resolve(ok(null));
  },
  resolveAhead: async (_p, id, ep) => (calls.push(`ahead ${id} ${ep}`), kind(id) === "torrent" ? bad("BT 视频不提前加载") : ok({ session_id: `s${++sessions}`, url: "u", page: false, quality_label: "", qualities: [], subtitles: [] })),
  checkPlayback: async (_p, id) => {
    calls.push(`check ${id}`);
    await gate;
    return ok({ page: kind(id) === "page", torrent: kind(id) === "torrent" });
  },
  releaseStream: (s) => void calls.push(`release ${s}`),
  warmStream: () => undefined,
  torrentStats: () => ok({ peers: 3, speed_mbps: 2.34, upload_mbps: 0.1, uploaded_bytes: 5, progress_bytes: 50, total_bytes: 200, disk_bytes: 60 << 20, state: "Live" }),
  listEpisodes: async (p, id) =>
    ok(p === "bangumi" ? [part(`${id}-e1`, 1, "2020-01-01 一"), part(`${id}-e2`, 2, "2020-01-08 二")] : [part("1", 1), part(id.includes("next") ? "magnet:?xt=urn:btih:b" : "2", 2)]),
  getDetail: async (p, id) => ok({ item: item(p === "bangumi" ? `番${id}` : id, p), description: "", publish_time: null, extra: { original: `原名${id}` } }),
  animePlaces: async () => ok({ names: [], places: [] }),
  tvSources: async () => ok({ sites: [], channel_count: 0, server: null, rules: [{ name: "x", format: "rss", site: "", off: false }] }),
  search: async (p, words) => ok({ items: p === "mytv" ? Object.keys(FOUND).map((id) => ({ ...item(id), title: words, author: id })) : [], next_cursor: null, has_more: false }),
  localState: () => ok({ folders: [], ffmpeg: true }),
};
useEngine(new Proxy(fake, { get: (t, name: string) => t[name] ?? (() => (/^(list|local|get|record|remote|remove)/.test(name) ? ok([]) : Promise.resolve(ok(name === "fetchFeed" ? { items: [], next_cursor: null, has_more: false } : [])))) }) as unknown as EngineLike);

const player = await import("../src/stores/player");
const bt = await import("../src/stores/bt");
const anime = await import("../src/stores/anime");
const { toldOf } = await import("../src/components/BtHost");
const wait = (ms = 20) => new Promise((r) => setTimeout(r, ms));
const take = () => calls.splice(0);
const settle = async (holds: () => boolean) => {
  for (let i = 0; i < 100 && !holds(); i++) await wait(10);
  expect(holds()).toBe(true);
};

test("the first torrent asks, and no answer but yes plays it", async () => {
  player.openVideo([item("a")] as any, 0, { episode: "magnet:?xt=urn:btih:a" });
  await settle(() => bt.asking() !== null);
  expect(player.problem()).toBe("");
  bt.answerBt(false);
  expect(player.problem()).toBe("没有同意用 BT 播放");
  expect(settings.has("bt_consent")).toBe(false);
  player.retry();
  await settle(() => bt.asking() !== null);
  bt.answerBt(true);
  await settle(() => player.playable() !== null);
  expect(bt.isBt(player.playable())).toBe(true);
  expect(player.problem()).toBe("");
  // Never again.
  player.openVideo([item("b")] as any, 0, { episode: "magnet:?xt=urn:btih:b" });
  await settle(() => player.playable() !== null);
  expect(bt.asking()).toBe(null);
  // An answer that comes after the video was left changes nothing.
  settings.delete("bt_consent");
  player.openVideo([item("c")] as any, 0, { episode: "magnet:?xt=urn:btih:c" });
  await settle(() => bt.asking() !== null);
  player.closeVideo();
  take();
  bt.answerBt(true);
  await wait();
  expect(take()).toEqual([]);
  expect(player.item()).toBe(null);
});

test("a torrent is not opened anew for being slow, nor the next one ahead of its turn", async () => {
  settings.set("bt_consent", "yes");
  take();
  player.openVideo([item("rule:%E7%A3%81:x")] as any, 0, { episode: "1" });
  await wait(8400);
  expect(take().map((c) => c.replace(/t\d+/, "t"))).toEqual(["resolve rule:%E7%A3%81:x 1", "ready t 0"]);
  expect(player.slow()).toBe(true);
  player.onLoad(1400);
  player.onProgress(6, 1400);
  await wait();
  expect(take()).toEqual([]);
  // The one that plays is none, the next is: by its id, or as the engine finds.
  player.openVideo([item("next")] as any, 0, { episode: "1" });
  await settle(() => player.episodes().length === 2 && player.playable() !== null);
  player.onLoad(1400);
  player.onProgress(6, 1400);
  await wait();
  expect(take().filter((c) => !c.startsWith("release"))).toEqual(["resolve next 1"]);
  player.openVideo([item("plain")] as any, 0, { episode: "1" });
  await settle(() => player.episodes().length === 2 && player.playable() !== null);
  player.onLoad(1400);
  player.onProgress(6, 1400);
  await wait();
  expect(take().filter((c) => !c.startsWith("release"))).toEqual(["resolve plain 1", "ahead plain 2"]);
  player.closeVideo();
}, 20000);

test("a torrent is shown once it can be played, and closed at once when it is left before", async () => {
  let done = () => {};
  ready = new Promise((r) => (done = r));
  take();
  player.openVideo([item("w")] as any, 0, { episode: "magnet:?xt=urn:btih:w", seconds: 90 });
  await settle(() => bt.opening() !== "");
  const session = bt.opening();
  expect(player.playable()).toBe(null);
  expect(take().at(-1)).toBe(`ready ${session} 90`);
  player.closeVideo();
  expect(take()).toEqual([`release ${session}`]);
  expect(bt.opening()).toBe("");
  done();
  ready = null;
  await wait();
  expect(player.playable()).toBe(null);
});

test("sources are checked without being opened, and torrents come last", async () => {
  take();
  anime.openAnime("1");
  await settle(() => anime.looking() === 0 && anime.sources().length === 3 && anime.sources().every((s) => s.state === "ok"));
  expect(take().some((c) => c.startsWith("resolve") || c.startsWith("release"))).toBe(false);
  expect(anime.ranked().map((s) => [s.torrent, s.page])).toEqual([[false, false], [false, true], [true, false]]);
  // Unless the user wants it.
  anime.choose(anime.ranked()[2]!.key);
  expect(anime.best()?.torrent).toBe(true);
  anime.choose(anime.ranked()[0]!.key);
});

test("a page left while its sources are checked is looked at anew", async () => {
  let open = () => {};
  gate = new Promise((r) => (open = r));
  anime.openAnime("2");
  await settle(() => anime.sources().length === 3);
  anime.openAnime("3");
  gate = null;
  open();
  await settle(() => anime.looking() === 0 && anime.sources().length === 3 && anime.sources().every((s) => s.state === "ok"));
  anime.openAnime("2");
  await settle(() => anime.looking() === 0 && anime.sources().length === 3 && anime.sources().every((s) => s.state === "ok"));
  // One that was done is there at once.
  anime.openAnime("3");
  expect(anime.sources().length).toBe(3);
});

test("what was seen is told of the anime that plays, not of the page that is open", async () => {
  const told: string[] = [];
  const real = globalThis.fetch;
  globalThis.fetch = (async (url: string) => (told.push(String(url)), { ok: true, json: async () => ({}) })) as any;
  settings.set("ui_bangumi_token", "t");
  try {
    anime.openAnime("4");
    await settle(() => anime.looking() === 0 && anime.sources().length === 3 && anime.sources().every((s) => s.state === "ok"));
    anime.playPart(2);
    await settle(() => player.playable() !== null);
    player.onLoad(1000);
    anime.openAnime("5");
    await settle(() => anime.parts()[0]?.id === "5-e1");
    player.onProgress(900, 1000);
    await wait();
    expect(told.filter((u) => u.includes("/episodes/"))).toEqual(["https://api.bgm.tv/v0/users/-/collections/-/episodes/4-e2"]);
    expect(told.every((u) => !u.includes("collections/5"))).toBe(true);
  } finally {
    globalThis.fetch = real;
    player.closeVideo();
  }
});

test("a torrent tells how it comes along", () => {
  expect(toldOf(JSON.parse(ok({ peers: 3, speed_mbps: 2.34, upload_mbps: 0.1, uploaded_bytes: 5, progress_bytes: 50, total_bytes: 200, disk_bytes: 60 << 20, state: "Live" })).data)).toBe(
    "BT · 已连 3 人 · 下载 2.3 MB/s · 上传 0.1 MB/s · 已缓冲 25% · 占用磁盘 60.0 MB",
  );
  expect(toldOf({ peers: 0, speed_mbps: 0, upload_mbps: 0, uploaded_bytes: 0, progress_bytes: 0, total_bytes: 0, disk_bytes: 0, state: "Live" } as Parameters<typeof toldOf>[0])).toMatch(/^BT · 正在找人连接/);
});

test("an export says how many keys are in it", async () => {
  const { tokensIn } = await import("../src/stores/rules");
  expect(tokensIn(JSON.stringify({ rules: [{ rule: { token: "a" } }, { rule: { token: "" } }, { rule: {} }] }))).toBe(1);
  // Keys in an address and logins count as well.
  expect(tokensIn(JSON.stringify({ rules: [{ from: "https://idx.example/api?apikey=k1" }, { rule: { url: "https://addon.example/realdebrid=abc/manifest.json" } }, { rule: { searchURL: "https://a.example/s?key=@keyword" } }] }))).toBe(2);
  expect(tokensIn("{}")).toBe(0);
});
