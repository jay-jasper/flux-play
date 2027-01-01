import { expect, open, test } from "nsh/test";

const start = () => open("./FakeApp.tsx", { width: 1240, height: 800, platform: "macos" });
type App = Awaited<ReturnType<typeof start>>;
const LEAVE = "ctrl+alt+w";
const plays = (app: App) => app.waitUntil(() => app.count("暂停画面") > 0);
const waits = (app: App) => app.waitUntil(() => app.count("播放画面") > 0);

test("under the disguise only its own key is heard: the video neither goes on nor closes", async () => {
  const app = await start();
  await app.waitUntil(() => app.texts().includes("视频1"));
  await app.press("视频2");
  await plays(app);
  await app.keyboard.press(LEAVE);
  await app.waitUntil(() => app.count("离开伪装") === 1);
  await waits(app);
  for (const key of ["space", "escape", "right", "]", "mod+1", "mod+k", "mod+/", "f", "m"]) await app.keyboard.press(key);
  await app.wait(50);
  expect(app.count("离开伪装")).toBe(1);
  expect(app.count("播放画面")).toBe(1);
  expect(app.count("id:palette")).toBe(0);
  // The video is there as it was, and goes on.
  await app.wait(200);
  await app.keyboard.press(LEAVE);
  await app.waitUntil(() => app.count("离开伪装") === 0);
  await plays(app);
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.count("暂停画面") === 0);
});

test("space plays and pauses the radio too", async () => {
  const app = await start();
  await app.press("id:rail >> 娱乐广场");
  await app.waitUntil(() => app.count("收听 lofi电台1-2") === 1);
  await app.press("收听 lofi电台1-2");
  await app.waitUntil(() => app.count("暂停收听") === 1);
  await app.keyboard.press("space");
  await app.waitUntil(() => app.count("继续收听") === 1);
  await app.keyboard.press("space");
  await app.waitUntil(() => app.count("暂停收听") === 1);
});

test("the disguise lies over the palette and closes the small window", async () => {
  const app = await start();
  await app.waitUntil(() => app.texts().includes("视频1"));
  await app.press("视频2");
  await plays(app);
  await app.hover("暂停画面");
  await app.press("小窗播放");
  await app.waitUntil(() => app.window("pip") !== null);
  await app.keyboard.press("mod+k");
  await app.waitUntil(() => app.count("id:palette") === 1);
  await app.keyboard.press(LEAVE);
  await app.waitUntil(() => app.count("离开伪装") === 1);
  await app.waitUntil(() => app.count("正在小窗里播放") === 0 && app.count("id:palette") === 0);
});
