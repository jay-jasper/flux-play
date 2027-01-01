import { expect, test } from "nsh/test";
import { useEngine, type EngineLike, type StudyCard } from "../src/bridge/engine";

/** What the stores keep, send and silence. The engine here holds the cards as the real one does: one by one. */

const ok = (data: unknown) => JSON.stringify({ ok: true, data, error: null });
const settings = new Map<string, string>();
const calls: string[] = [];
let cards: StudyCard[] = [];
let version = 1;
let meeting = false;
let expired = false;
let offered: Record<string, unknown>[] = [];
let rules: Record<string, unknown>[] = [];
let post: (url: string, body: string) => string = () => ok("{}");
const wallpapers: string[] = [];
const kept = (c: Partial<StudyCard>) => c as StudyCard;

const answers: Record<string, (...a: any[]) => unknown> = {
  getSetting: (k: string) => ok(settings.get(k) ?? null),
  setSetting: (k: string, v: string) => (settings.set(k, v), ok(null)),
  setLogin: (p: string, cookie: string) => (calls.push(`login ${p} ${cookie}`), ok(null)),
  signOut: async () => ok(null),
  account: async () => ok(expired ? null : { name: "甲", avatar: "", note: "" }),
  studyState: () => ok({ version, cards, gone: {}, log: { lastDay: "", streak: 0, todayCount: 0 } }),
  studyVersion: () => version,
  studyAdd: (json: string) => {
    const card = JSON.parse(json) as StudyCard;
    cards = [card, ...cards.filter((c) => c.id !== card.id)];
    version++;
    return ok(card);
  },
  studyReview: (id: string, quality: number) => {
    cards = cards.map((c) => (c.id === id ? { ...c, reps: c.reps + 1, dueAt: Date.now() + (quality ? 86_400_000 : 600_000) } : c));
    version++;
    return ok(cards.find((c) => c.id === id));
  },
  studyMarkSynced: (id: string) => ((cards = cards.map((c) => (c.id === id ? { ...c, ankiSynced: true } : c))), version++, ok(true)),
  studyMerge: (json: string) => {
    const theirs = JSON.parse(json).cards as StudyCard[];
    cards = [...cards, ...theirs.filter((t) => !cards.some((c) => c.id === t.id))];
    version++;
    return ok(null);
  },
  privacySupport: () => ok({ capture: true, click_through: true, opacity: true, dock: true, guards: false, camera: true, microphone: true }),
  meetingAppRunning: async () => ok(meeting),
  visionPoll: () => ok({ running: false, events: [] }),
  visionStart: async () => ok("denied"),
  tvSources: async () => ok({ sites: [], channel_count: 0, server: null, rules }),
  tvPreviewRules: async (what: string) => ((offered = JSON.parse(what).rules), ok({ entries: offered, skipped: 0 })),
  tvAddRules: (names: string) => ((rules = [...rules, ...offered.filter((r) => JSON.parse(names).includes(r.name))]), ok(1)),
  tvExportRules: () => ok(JSON.stringify({ fluxplay: "sources", rules })),
  httpPostJson: async (url: string, body: string) => post(url, body),
  setDesktopWallpaper: async (url: string) => (wallpapers.push(url), ok(url)),
  listHistory: () => ok([]),
  listFavorites: () => ok([]),
  liveResolve: async (_l: string, room: string) => ok({ session_id: "", url: `https://live/${room}.m3u8`, page: false, quality_label: "", qualities: [], subtitles: [] }),
  nativeTtsSpeak: () => new Promise((done) => (speechEnds = () => done(ok(false)))),
  nativeTtsStop: () => speechEnds(),
};
let speechEnds = () => {};
useEngine(new Proxy({} as Record<string, unknown>, {
  get: (_t, name: string) => (...a: unknown[]) => {
    calls.push(name === "setSetting" ? `set ${a[0]}` : name);
    return answers[name] ? answers[name]!(...a) : ok(null);
  },
}) as unknown as EngineLike);

const accounts = await import("../src/stores/accounts");
const ai = await import("../src/stores/ai");
const app = await import("../src/stores/app");
const { channelsOf } = await import("../src/stores/feeds");
const player = await import("../src/stores/player");
const live = await import("../src/stores/live");
const entertainment = await import("../src/stores/entertainment");
const office = await import("../src/stores/office");
const radio = await import("../src/stores/radio");
const wall = await import("../src/stores/wall");
const voice = await import("../src/stores/voice");
const searches = await import("../src/stores/searches");
const { reloadSaved } = await import("../src/stores/settings");
const sound = await import("../src/stores/sound");
const study = await import("../src/stores/study");
const sync = await import("../src/stores/sync");
const tracker = await import("../src/stores/tracker");
const walls = await import("../src/stores/wallpaper");

const card = (id: string, more: Partial<StudyCard> = {}): StudyCard => ({ id, word: id, reading: "", meaning: `意思${id}`, level: "", sentence: "", translation: "", grammar: "", animeTitle: "", screenshotPath: "", audioPath: "", createdAt: 1, reps: 0, intervalDays: 0, ease: 2.5, dueAt: 0, ...more });
const said = () => app.toast()?.text ?? "";

interface Asked { method: string; url: string; headers: Record<string, string>; body: string }
/** Answers what the stores fetch, and keeps what they asked. */
async function online(answer: (r: Asked) => { status?: number; body?: unknown; etag?: string }, work: () => Promise<unknown>): Promise<Asked[]> {
  const asked: Asked[] = [];
  const real = globalThis.fetch;
  globalThis.fetch = (async (url: string, init: RequestInit = {}) => {
    const r = { method: init.method ?? "GET", url: String(url), headers: (init.headers ?? {}) as Record<string, string>, body: String(init.body ?? "") };
    asked.push(r);
    const { status = 200, body = "", etag } = answer(r);
    return new Response(status === 204 ? null : typeof body === "string" ? body : JSON.stringify(body), { status, headers: etag ? { etag } : {} });
  }) as typeof fetch;
  try {
    await work();
  } finally {
    globalThis.fetch = real;
  }
  return asked;
}

test("the desktop changes one card and never writes the list back: the phone's changes stay", () => {
  cards = [card("a"), card("b")];
  study.restoreStudy();
  // The phone adds one while the desktop shows the old list.
  cards = [card("phone"), ...cards];
  version++;
  calls.length = 0;
  study.reviewCard("a", 4);
  expect(study.cards().map((c) => c.id).sort()).toEqual(["a", "b", "phone"]);
  expect(calls.some((c) => c.startsWith("set ") && c.includes("study_cards"))).toBe(false);
  // It also looks by itself.
  cards = cards.filter((c) => c.id !== "b");
  version++;
  study.lookAgain();
  expect(study.cards().some((c) => c.id === "b")).toBe(false);
});

test("a card comes back when its time is over, with nothing else changing", () => {
  cards = [card("a")];
  study.restoreStudy();
  study.reviewCard("a", 0);
  expect(study.dueCards()).toHaveLength(0);
  const real = Date.now;
  Date.now = () => real() + 11 * 60_000;
  try {
    study.lookAgain();
    expect(study.dueCards()).toHaveLength(1);
  } finally {
    Date.now = real;
  }
});

test("an upload from an empty computer keeps what the cloud has", async () => {
  cards = [];
  study.restoreStudy();
  sync.syncKind.set("webdav");
  sync.syncUrl.set("https://dav.example/dir");
  const cloud = { fluxplay: "cloud-sync-v1", studyCards: [card("cloud")], rulesJson: JSON.stringify({ fluxplay: "sources", rules: [{ name: "云端站" }] }), prefs: { anime_seen: '{"1":{"n":9,"done":true}}', bangumi_token: "old-secret" } };
  settings.set("ui_anime_seen", '{"1":{"n":3,"done":true},"2":{"n":1,"done":false}}');
  const asked = await online((r) => (r.method === "GET" ? { body: cloud, etag: '"v1"' } : {}), sync.pushCloudSync);
  expect(asked.map((r) => r.method)).toEqual(["GET", "PUT"]);
  expect(asked[1]!.headers["If-Match"]).toBe('"v1"');
  const sent = JSON.parse(asked[1]!.body);
  expect(sent.studyCards.map((c: StudyCard) => c.id)).toEqual(["cloud"]);
  expect(sent.rulesJson).toContain("云端站");
  expect(JSON.parse(sent.prefs.anime_seen)).toEqual({ 1: { n: 9, done: true }, 2: { n: 1, done: false } });
  expect(asked[1]!.body).not.toContain("old-secret");
  expect(study.cards().map((c) => c.id)).toEqual(["cloud"]);
});

test("a cloud that cannot be read is not written over", async () => {
  for (const [answer, word] of [[{ status: 500 }, "500"], [{ body: "{half" }, "没有改动"], [{ body: { other: 1 } }, "没有改动"]] as const) {
    const asked = await online(() => answer, sync.pushCloudSync);
    expect(asked.map((r) => r.method)).toEqual(["GET"]);
    expect(said()).toContain(word);
  }
  // Nothing there yet: it is made, unless another device was first.
  const first = await online((r) => ({ status: r.method === "GET" ? 404 : 201 }), sync.pushCloudSync);
  expect(first[1]!.headers["If-None-Match"]).toBe("*");
  // Another device wrote meanwhile: read again, then written.
  let puts = 0;
  const again = await online((r) => (r.method === "GET" ? { body: { fluxplay: "cloud-sync-v1" }, etag: '"x"' } : { status: ++puts === 1 ? 412 : 204 }), sync.pushCloudSync);
  expect(again.map((r) => r.method)).toEqual(["GET", "PUT", "GET", "PUT"]);
  const refused = await online((r) => (r.method === "GET" ? { status: 404 } : { status: 403 }), sync.pushCloudSync);
  expect(refused).toHaveLength(2);
  expect(said()).toContain("403");
});

test("no key, token or password goes into the cloud", async () => {
  settings.set("ui_bangumi_token", "bgm-secret");
  settings.set("ui_ai_api_key", "ai-secret");
  settings.set("ui_whisper_url", "https://me:pass-secret@asr.example/v1");
  settings.set("ui_ai_model", "deepseek-chat");
  // A server of one's own, with its token as a short part of the address.
  settings.set("ui_danmaku_api", "https://dm.example/my-secret");
  rules = [
    { name: "公开站", rule: { searchURL: "https://a.example/s?key=@keyword", cookies: "quality=1080" } },
    { name: "网盘", rule: { url: "https://pan.example", token: "alist-secret" } },
    { name: "订阅", from: "https://idx.example/api?apikey=torznab-secret&q={searchTerm}" },
    { name: "插件", rule: { url: "https://addon.example/realdebrid=rd-secret/manifest.json" } },
  ];
  const asked = await online((r) => ({ status: r.method === "GET" ? 404 : 201 }), sync.pushCloudSync);
  const sent = asked[1]!.body;
  expect(sent).not.toContain("secret");
  expect(sent).toContain("公开站");
  expect(sent).toContain("deepseek-chat");
  expect(said()).toContain("3 个带密钥的片源没有上传");
  rules = [];
  settings.set("ui_danmaku_api", "https://api.dandanplay.net");
  expect(sync.buildBundle(null).bundle.prefs.danmaku_api).toBe("https://api.dandanplay.net");
  settings.delete("ui_whisper_url");
});

test("a download from the cloud: no key goes to another's service, what is further stays, rules here stay", async () => {
  const cloud = {
    fluxplay: "cloud-sync-v1",
    rulesJson: JSON.stringify({ fluxplay: "sources", rules: [{ name: "甲", rule: {} }, { name: "乙", rule: {} }] }),
    prefs: { ai_base_url: "https://other.example/v1", ai_model: "other", whisper_url: "https://asr.example/v1", anime_seen: '{"1":{"n":2,"done":true},"3":{"n":4,"done":true}}', ai_api_key: "theirs" },
  };
  const mine = { name: "甲", rule: { token: "my-token" } };
  rules = [mine];
  settings.set("ui_ai_api_key", "my-key");
  settings.set("ui_ai_base_url", "https://api.openai.com/v1");
  settings.delete("ui_whisper_key");
  settings.set("ui_anime_seen", '{"1":{"n":9,"done":true}}');
  await online(() => ({ body: cloud }), sync.pullCloudSync);
  expect([settings.get("ui_ai_base_url"), ai.aiBaseUrl(), settings.get("ui_ai_api_key")]).toEqual(["https://api.openai.com/v1", "https://api.openai.com/v1", "my-key"]);
  // There is no key here for this one.
  expect(ai.whisperUrl()).toBe("https://asr.example/v1");
  expect(JSON.parse(settings.get("ui_anime_seen")!)).toEqual({ 1: { n: 9, done: true }, 3: { n: 4, done: true } });
  expect(rules).toEqual([mine, { name: "乙", rule: {} }]);
  rules = [];
});

test("the AI's key is kept as it is typed, and a try says why it does not answer", async () => {
  for (const k of ["ui_ai_api_key", "ui_ai_base_url", "ui_ai_model"]) settings.delete(k);
  ai.restoreAi();
  calls.length = 0;
  for (const typed of ["s", "sk", " sk-new "]) ai.aiApiKey.set(typed);
  await new Promise((r) => setTimeout(r, 500));
  expect([settings.get("ui_ai_api_key"), calls.filter((c) => c.startsWith("set "))]).toEqual(["sk-new", ["set ui_ai_api_key"]]);
  let answer = { ok: true, why: "" };
  const asked = await online(() => ({ status: 401, body: "bad key" }), async () => (answer = await ai.testAi()));
  expect([asked[0]!.url, asked[0]!.headers.Authorization]).toEqual(["https://api.deepseek.com/v1/chat/completions", "Bearer sk-new"]);
  expect([answer.ok, answer.why.includes("401")]).toEqual([false, true]);
  await online(() => ({ body: { choices: [{ message: { content: "ok" } }] } }), async () => (answer = await ai.testAi()));
  expect(answer).toEqual({ ok: true, why: "" });
});

test("a backup that was read in shows at once in every setting", async () => {
  settings.set("ui_auto_skip_intro", "1");
  settings.set("ui_spoiler_shield_v1", "1");
  await reloadSaved();
  expect([player.autoSkipIntro(), entertainment.spoilerShield()]).toEqual([true, true]);
  settings.delete("ui_auto_skip_intro");
  settings.delete("ui_spoiler_shield_v1");
  await reloadSaved();
  expect(player.autoSkipIntro()).toBe(false);
});

test("all that was searched is forgotten, also for stations and wallpapers", () => {
  for (const where of ["bilibili", "live", "home", "radio", "wallpaper"]) searches.remember(where, "词");
  searches.forgetAllSearches();
  for (const where of ["bilibili", "live", "home", "radio", "wallpaper"]) expect([searches.recent(where), settings.get(`ui_searches_${where}`)]).toEqual([[], "[]"]);
});

test("a login that expired while in use is asked about, and signing in is offered", async () => {
  await accounts.welcome("bilibili");
  const why = "哔哩哔哩的登录过期了：登录过期";
  expect(accounts.wantsSignIn(why, "bilibili")).toBe(false);
  await new Promise((r) => setTimeout(r, 20));
  // It was good after all: nothing is offered, and it is not asked again and again.
  const before = calls.filter((c) => c === "account").length;
  expect(accounts.wantsSignIn(why, "bilibili")).toBe(false);
  await new Promise((r) => setTimeout(r, 20));
  expect(calls.filter((c) => c === "account")).toHaveLength(before);
  await accounts.welcome("douyin");
  expired = true;
  expect(accounts.wantsSignIn(why, "douyin")).toBe(false);
  await new Promise((r) => setTimeout(r, 20));
  expect(accounts.wantsSignIn(why, "douyin")).toBe(true);
  expired = false;
  await accounts.signOut("bilibili");
  await accounts.signOut("douyin");
});

test("one press heard by the system and by the window turns each once", () => {
  for (const key of ["office", "through", "disguise"] as const) (office.ON_HOTKEY[key](), office.ON_HOTKEY[key]());
  expect([office.officeMode(), office.clickThrough(), office.disguised()]).toEqual([true, false, true]);
  office.leaveDisguise();
  office.toggleOfficeMode();
  expect(["⇧⌘H", "Ctrl+Shift+H"]).toContain(office.hotkeyName("mod+shift+h"));
});

test("Anki says no inside an answer of 200: the card is not taken for sent", async () => {
  cards = [card("a")];
  study.restoreStudy();
  const anki = (addNote: { result: unknown; error: string | null }) => (r: Asked) => {
    const { action } = JSON.parse(r.body);
    return { body: action === "addNote" ? addNote : { result: action === "modelNames" ? ["填空题", "问答题"] : action === "modelFieldNames" ? ["正面", "背面"] : 1, error: null } };
  };
  await online(anki({ result: null, error: "collection is not available" }), study.syncAllToAnki);
  expect(study.cards()[0]!.ankiSynced).not.toBe(true);
  expect(said()).toContain("collection is not available");
  const asked = await online(anki({ result: 5, error: null }), study.syncAllToAnki);
  expect(study.cards()[0]!.ankiSynced).toBe(true);
  expect(asked.map((r) => JSON.parse(r.body).action)).toContain("createDeck");
  expect(Object.keys(JSON.parse(asked.at(-1)!.body).params.note.fields)).toEqual(["正面", "背面"]);
});

test("lists elsewhere: refused is said, and progress never goes back", async () => {
  tracker.anilistToken.set("t");
  tracker.simklToken.set("t");
  tracker.simklClient.set("");
  const media = (progress: number) => ({ id: 7, title: { romaji: "Sousou no Frieren", english: null, native: "葬送のフリーレン" }, synonyms: [], mediaListEntry: { progress, status: "CURRENT" } });
  const bodies: string[] = [];
  post = (_url, body) => (bodies.push(body), ok(JSON.stringify({ data: body.includes("mutation") ? { SaveMediaListEntry: { progress: JSON.parse(body).variables.ep } } : { Page: { media: [media(5)] } } })));
  await tracker.scrobbleEpisode(["葬送のフリーレン"], 3);
  expect(tracker.lastSyncNote()).toContain("已经记到第 5 话");
  await tracker.scrobbleEpisode(["怎么煮米饭"], 6);
  expect(tracker.lastSyncNote()).toContain("没有找到同名的番");
  expect(bodies.some((b) => b.includes("mutation"))).toBe(false);
  await tracker.scrobbleEpisode(["葬送のフリーレン"], 6);
  expect(tracker.lastSyncNote()).toContain("已记到第 6 话");
  post = () => JSON.stringify({ ok: false, data: null, error: "HTTP 401：Invalid token" });
  await tracker.scrobbleEpisode(["葬送のフリーレン"], 7);
  expect(tracker.lastSyncNote()).toContain("没有同步");
  tracker.anilistToken.set("");
  tracker.simklToken.set("");
});

const room = (id: string) => ({ room_id: id, sub_platform: "huya", title: id, streamer: id, cover_url: "", viewer_count: 1, is_live: true, category: "" });

test("one real pause: it stops all there is and starts nothing", async () => {
  live.openRoom(room("1"));
  live.livePaused.set(true);
  radio.playStation({ id: "s", name: "台", url: "https://r/1", country: "", tags: "", favicon: "", bitrate: 0 });
  expect(live.livePaused()).toBe(true);
  sound.pauseAll();
  // A stream that waits paused stays so.
  expect(live.livePaused()).toBe(true);
  expect(radio.radioPlays()).toBe(false);
  radio.toggleRadio();
  expect(radio.radioPlays()).toBe(true);

  wall.wallMode.set(true);
  await wall.addRoomToWall(room("2"));
  // One at a time: the radio made way.
  expect([wall.wallPlays(), radio.radioPlays()]).toEqual([true, false]);
  const read = voice.speak("你好");
  expect([voice.speaking(), wall.wallPlays()]).toEqual(["你好", false]);
  sound.pauseAll();
  expect(voice.speaking()).toBe("");
  expect(await read).toBe(false);
  live.closeStage();
  radio.closeRadio();
});

test("under the disguise all is silent, and stays so whatever starts", async () => {
  office.restoreOffice();
  radio.playStation({ id: "s", name: "台", url: "https://r/1", country: "", tags: "", favicon: "", bitrate: 0 });
  live.openRoom(room("1"));
  live.livePaused.set(true);
  radio.radioPaused.set(false);
  player.pip.set(true);
  office.enterDisguise();
  expect([live.livePaused(), radio.radioPlays(), player.pip()]).toEqual([true, false, false]);
  // The phone, or a stream that arrives late.
  live.livePaused.set(false);
  radio.radioPaused.set(false);
  await new Promise((r) => setTimeout(r, 5));
  expect([live.livePaused(), radio.radioPlays()]).toEqual([true, false]);
  office.leaveDisguise();
  expect(live.livePaused()).toBe(true);
  live.closeStage();
  radio.closeRadio();
});

test("a meeting hides the window for as long as it lasts, and is no choice of the user's", async () => {
  settings.delete("ui_office_hide_capture");
  expect(office.captureHidden()).toBe(false);
  meeting = true;
  await office.lookForMeeting();
  expect([office.captureHidden(), office.screenShareHidden()]).toEqual([true, false]);
  expect(settings.get("ui_office_hide_capture")).toBeUndefined();
  meeting = false;
  await office.lookForMeeting();
  expect(office.captureHidden()).toBe(false);
  // Who chose it keeps it after a meeting.
  office.setScreenShareHidden(true);
  meeting = true;
  await office.lookForMeeting();
  meeting = false;
  await office.lookForMeeting();
  expect(office.captureHidden()).toBe(true);
  office.setScreenShareHidden(false);
});

test("the office mode gives back the sound and the look it changed", () => {
  player.setVolume(0.8);
  office.setWindowOpacity(1);
  office.toggleOfficeMode();
  expect([player.volume(), office.windowTitle(), office.captureHidden()]).toEqual([0.25, office.WORK_TITLE, true]);
  office.toggleOfficeMode();
  expect([player.volume(), office.windowOpacity(), office.windowTitle(), office.captureHidden()]).toEqual([0.8, 1, "FluxPlay", false]);
  expect(settings.get("ui_office_opacity")).toBe("1");
  expect(settings.get("ui_volume")).toBe("0.80");
});

test("a camera that is not allowed turns its switch off and says so", async () => {
  await office.setFaceGuard(true);
  expect([office.faceGuard(), office.cameraRunning()]).toEqual([false, false]);
  expect(said()).toContain("没有摄像头权限");
});

test("imported wallpapers and their changing survive a restart", async () => {
  walls.importWalls(["/a 1.png", "/b.png"]);
  walls.setRotate(15);
  // As a new start: nothing in memory.
  walls.localWalls.set([]);
  walls.rotateMins.set(0);
  walls.restoreWallpapers();
  expect(walls.localWalls()).toEqual(["/a 1.png", "/b.png"]);
  expect(walls.rotateMins()).toBe(15);
  await walls.rotateIfDue();
  expect(wallpapers).toHaveLength(0);
  settings.set("ui_wallpaper_changed_at", String(Date.now() - 16 * 60_000));
  walls.restoreWallpapers();
  await walls.rotateIfDue();
  await walls.rotateIfDue();
  expect(wallpapers).toHaveLength(1);
  walls.setRotate(0);
});

test("人人视频's token is taken from its page as it is, and brings the user's own lists", async () => {
  const before = calls.length;
  for (const told of ["play", "null", "{}", '{"token":7}', '{"token":""}', '{"token":"a; b=1"}']) expect(accounts.takeToken("renren", told)).toBe(false);
  expect(accounts.takeToken("douyin", '{"token":"t"}')).toBe(false);
  expect(calls).toHaveLength(before);
  expect(accounts.takeToken("renren", '{"token":"abc.d-e"}')).toBe(true);
  expect(calls.at(-1)).toBe("login renren token=abc.d-e");
  const names = () => channelsOf("renren").map((c) => c.title).slice(0, 3);
  expect(names()).toEqual(["热播", "剧集", "美剧"]);
  await accounts.welcome("renren");
  expect(names()).toEqual(["热播", "追剧", "看过的"]);
  await accounts.signOut("renren");
  expect(names()).toEqual(["热播", "剧集", "美剧"]);
});
