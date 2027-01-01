import { expect, test } from "nsh/test";
import { useEngine, type EngineLike } from "../src/bridge/engine";

const ok = (data: unknown) => JSON.stringify({ ok: true, data, error: null });
const calls: string[] = [];
let session = 0;
useEngine(
  new Proxy({} as Record<string, unknown>, {
    get: (_t, name: string) => (...a: unknown[]) => {
      if (name === "resolvePlayback") {
        calls.push(`resolve ${a[1]}${a[3] ? ` ${a[3]}` : ""}`);
        if (a[0] === "hongguo") return Promise.resolve(ok({ session_id: "", url: "https://site/player", page: true, quality_label: "", qualities: [], subtitles: [] }));
        const qualities = [
          { id: "1080", label: "1080P", locked: true },
          { id: "480", label: "480P", locked: false },
        ];
        const subtitles = [{ lang: "zh-Hans", label: "中文", url: "https://sub/zh" }, { lang: "en", label: "English", url: "https://sub/en" }];
        return Promise.resolve(ok({ session_id: `s${++session}`, url: `http://127.0.0.1/${a[1]}/${session}.mp4`, page: false, quality_label: "", qualities, subtitles }));
      }
      if (name === "warmStream" || name === "releaseStream") return void calls.push(`${name === "warmStream" ? "warm" : "release"} ${a[0]}`);
      if (name === "fetchSubtitle") return Promise.resolve(ok([{ start_ms: 1000, end_ms: 3000, text: `字幕 ${a[1]}` }]));
      if (["listEpisodes", "fetchDanmaku", "fetchSkipTimes"].includes(name)) return Promise.resolve(ok([]));
      if (name === "fetchComments") return Promise.resolve(ok({ items: [], next_cursor: null, has_more: false }));
      if (name === "getDetail") return Promise.resolve(ok({ item: null, description: "", publish_time: null }));
      if (name === "fetchFeed") return Promise.resolve(ok({ items: a[3] ? [] : [item("b"), item("more1"), item("more2")], next_cursor: null, has_more: false }));
      if (name === "listHistory" || name === "listFavorites") return ok([]);
      return ok(null);
    },
  }) as unknown as EngineLike,
);

const player = await import("../src/stores/player");
const item = (id: string) => ({ id, platform: "douyin", title: id, author: "", author_id: "", cover_url: "", duration_secs: 100, like_count: 0, comment_count: 0, tags: [], episode_count: null });
const settle = () => new Promise((r) => setTimeout(r, 5));
const seeks: number[] = [];
const ref = { seek: (s: number) => seeks.push(s) } as any;

test("the next video is found ahead, a broken stream goes on, a jump does not bounce", async () => {
  player.openVideo([item("a"), item("b"), item("c")] as any, 0);
  await settle();
  player.attachVideo(ref);
  player.onLoad(100);
  player.onProgress(1, 100);
  // Its own start is fetched at once; the next one waits until this one runs.
  expect(calls).toEqual(["resolve a", "warm s1"]);
  player.onProgress(4, 100);
  player.onProgress(5, 100);
  await settle();
  expect(calls).toEqual(["resolve a", "warm s1", "resolve b", "warm s2"]);

  // Reports of the old place after a jump are left out.
  player.seek(60);
  player.onProgress(5.2, 100);
  expect(player.position()).toBe(60);
  player.onProgress(60.3, 100);
  expect(player.position()).toBe(60.3);

  // It breaks: a new address from the same place, then the error if it breaks there again.
  player.onError("断了");
  await settle();
  expect(player.problem()).toBe("");
  expect(player.playable()!.url).toContain("/a/3.mp4");
  player.onLoad(100);
  expect(seeks.at(-1)).toBe(60.3);
  player.onError("又断了");
  expect(player.problem()).toBe("又断了");

  // The next one takes the stream found ahead, and lets go of the old one.
  calls.length = 0;
  player.step(1);
  await settle();
  expect(calls).toEqual(["release s3"]);
  expect(player.playable()!.session_id).toBe("s2");

  player.closeVideo();
  await settle();
  expect(calls).toContain("release s2");
});

test("another quality goes on from the same place, a locked one does not play", async () => {
  player.openVideo([item("q")] as any, 0);
  await settle();
  player.attachVideo(ref);
  player.onLoad(100);
  player.onProgress(2, 100);
  await settle();
  calls.length = 0;
  player.setQuality("1080");
  await settle();
  expect(calls).toEqual([]);
  player.setQuality("480");
  await settle();
  expect(calls.filter((c) => c.startsWith("resolve"))).toEqual(["resolve q 480"]);
  player.onLoad(100);
  expect(seeks.at(-1)).toBe(2);
  player.closeVideo();
});

test("subtitles show their line at its time and stay on for the next video", async () => {
  player.openVideo([item("x"), item("y")] as any, 0);
  await settle();
  player.onLoad(100);
  player.onProgress(2, 100);
  expect(player.line()).toBe("");
  player.setSubtitle("zh-Hans");
  await settle();
  expect(player.line()).toBe("字幕 https://sub/zh");
  player.onProgress(3.5, 100);
  expect(player.line()).toBe("");
  player.step(1);
  await settle();
  player.onLoad(100);
  player.onProgress(1.5, 100);
  expect(player.line()).toBe("字幕 https://sub/zh");
  player.setSubtitle("");
  player.closeVideo();
});

test("a video that plays in its page is not downloaded", async () => {
  player.openVideo([{ ...item("h"), platform: "hongguo" }] as any, 0);
  await settle();
  expect(player.playable()!.page).toBe(true);
  calls.length = 0;
  player.downloadCurrent();
  await settle();
  expect(calls).toEqual([]);
  player.showWholePage();
  expect(player.wholePage()).toBe(true);
  player.closeVideo();
});

test("short videos go on past the end of their list, with what it loads and then the recommended ones", async () => {
  const { createPager } = await import("../src/stores/pager");
  const list = createPager<any>(async (cursor) => ({ items: cursor ? [item("c")] : [item("a"), item("b")], next: cursor ? null : "2" }), (i) => i.id);
  list.start();
  await settle();
  player.openVideo(list.items(), 0, { from: list });
  const seen = [player.item()!.id];
  for (let i = 0; i < 6; i++) {
    await settle();
    player.stepNow(1);
    if (player.item()!.id !== seen.at(-1)) seen.push(player.item()!.id);
  }
  expect(seen).toEqual(["a", "b", "c", "more1", "more2"]);
  expect(player.edge(1)).toBe("没有更多了");
  player.stepNow(-1);
  expect(player.item()!.id).toBe("more1");
  player.closeVideo();
});

test("Shorts are swiped through, the long videos between them left out", async () => {
  const tube = (id: string, tags: string[]) => ({ ...item(id), platform: "youtube", tags });
  player.openVideo([tube("s1", ["Shorts"]), tube("long", []), tube("s2", ["Shorts"])] as any, 0);
  expect(player.flows()).toBe(true);
  player.stepNow(1);
  expect(player.item()!.id).toBe("s2");
  player.openVideo([tube("long", [])] as any, 0);
  expect(player.flows()).toBe(false);
  player.closeVideo();
});

test("openings and endings are skipped, a part plays again, it stops in time, platforms keep their speed", async () => {
  const tools = await import("../src/stores/tools");
  const film = (id: string, platform = "local") => ({ ...item(id), platform });
  const list = [film("/a/1.mp4"), film("/a/2.mp4"), film("/a/3.mp4")] as any;
  const start = async () => { await settle(); player.attachVideo(ref); player.onLoad(1000); };
  player.openVideo(list, 0);
  await start();
  player.onProgress(80, 1000);
  tools.markIntro();
  player.seek(940);
  player.onProgress(940, 1000);
  tools.markOutro();
  // Jumped there: it plays on. The next one starts after its opening.
  player.onProgress(941, 1000);
  expect(player.item()!.id).toBe("/a/1.mp4");
  player.onEnd();
  await start();
  expect(player.item()!.id).toBe("/a/2.mp4");
  expect(seeks.at(-1)).toBe(80);
  player.onProgress(80, 1000);
  // A part again and again.
  tools.markLoop();
  player.onProgress(80.5, 1000);
  player.seek(90);
  player.onProgress(90, 1000);
  tools.markLoop();
  expect(seeks.at(-1)).toBe(80);
  player.onProgress(80.1, 1000);
  player.seek(90.2);
  player.onProgress(90.2, 1000);
  expect(player.position()).toBe(80);
  tools.markLoop();
  // It plays into the ending.
  player.seek(939.5);
  player.onProgress(939.5, 1000);
  player.onProgress(940.1, 1000);
  await start();
  expect(player.item()!.id).toBe("/a/3.mp4");
  tools.setSleep("end");
  player.onEnd();
  expect([player.paused(), tools.sleep()]).toEqual([true, ""]);
  player.closeVideo();
});

test("without a first picture it asks once more, then says why", async () => {
  player.openVideo([item("z")] as any, 0);
  await settle();
  const asked = () => calls.filter((c) => c === "resolve z").length;
  player.onError("resource unavailable");
  await settle();
  expect([asked(), player.problem()]).toEqual([2, ""]);
  player.onError("resource unavailable");
  expect(player.problem()).toContain("过一会儿重试");
  player.closeVideo();
});

test("a drama whose file does not come goes on in the site's own player", async () => {
  player.openVideo([item("y")] as any, 0);
  await settle();
  player.playable.update((p) => p && { ...p, qualities: [{ id: "web", label: "720P 网页", locked: false }] });
  player.onError("");
  await settle();
  player.playable.update((p) => p && { ...p, qualities: [{ id: "web", label: "720P 网页", locked: false }] });
  player.onError("");
  await settle();
  expect([calls.includes("resolve y web"), player.problem()]).toEqual([true, ""]);
  // Only for this one.
  player.openVideo([item("x")] as any, 0);
  expect(player.quality()).toBe("");
  player.closeVideo();
});
