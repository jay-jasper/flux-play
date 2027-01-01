import { expect, open, test } from "nsh/test";

const CHAT = "POST https://api.deepseek.com/v1/chat/completions";
const said = (content: string) => ({ status: 200, body: JSON.stringify({ choices: [{ message: { content } }] }) });
const start = (network?: Parameters<typeof open>[1] extends infer O ? (O extends { network?: infer N } ? N : never) : never) => open("./UiApp.tsx", { width: 1240, height: 800, platform: "macos", network });
type App = Awaited<ReturnType<typeof start>>;
const has = (app: App, text: string) => app.waitUntil(() => app.texts().some((t) => t.includes(text)));
const gone = (app: App, text: string) => app.waitUntil(() => !app.texts().some((t) => t.includes(text)));

test("live: a site without its categories still shows its rooms at once", async () => {
  const app = await start();
  await app.press("id:rail >> 直播");
  await has(app, "房间1-1");
  await app.press("斗鱼");
  // Sooner than the wait for categories that are slow.
  await app.waitUntil(() => app.texts().some((t) => t.includes("房间-1")), { timeout: 3000 });
});

test("live: the room on the stage plays in another quality", async () => {
  const app = await start();
  await app.press("id:rail >> 直播");
  await has(app, "房间1-1");
  await app.press("房间1-1");
  await has(app, "原画");
  await app.press("直播清晰度");
  await app.press("高清");
  await app.waitUntil(() => app.texts().some((t) => t.includes("虎牙 高清")));
});

test("wallpapers: a further page that fails leaves those that are there, and is asked for again", async () => {
  const app = await start();
  await app.press("id:rail >> 壁纸工坊");
  await has(app, "第 1 页");
  await app.press("追加加载更多");
  await has(app, "这一页没有给出来");
  expect(app.count("3840x2160 anime")).toBe(3);
  await has(app, "第 1 页");
  await app.press("重试");
  await app.waitUntil(() => app.count("3840x2160 anime") === 6);
  await has(app, "第 2 页");
});

test("plaza: a directory that fails says why, a story goes on until its end is meant, arrows move 2048", async () => {
  const app = await start({ [CHAT]: said("酒馆的门开了。") });
  await app.press("id:rail >> 娱乐广场");
  await has(app, "lofi电台1-1");
  await app.press("爵士");
  await has(app, "目录没有回答");
  expect(app.texts().some((t) => t.includes("lofi电台"))).toBe(false);
  await app.press("小游戏");
  const tiles = () => app.texts("id:g2048").join("");
  const before = tiles();
  for (const key of ["left", "up", "right", "down"]) await app.keyboard.press(key);
  expect(tiles()).not.toBe(before);
  await app.press("id:rail >> 设置");
  await app.press("AI 与学习");
  await app.type("AI API Key", "k");
  await app.press("测试 AI 配置");
  await has(app, "能用");
  await app.press("id:rail >> 娱乐广场");
  await app.press("AI 跑团");
  await app.type("输入你的行动", "推门");
  await app.press("掷骰行动");
  await has(app, "酒馆的门开了");
  await app.press("赛博朋克侦探");
  await has(app, "现在的故事就没有了");
  await has(app, "酒馆的门开了");
  await app.press("换剧本");
  await gone(app, "酒馆的门开了");
});

test("study: the keys turn and answer a card, but not while something is typed", async () => {
  const app = await start();
  await app.press("id:rail >> AI 学习");
  await has(app, "単語1");
  await app.keyboard.press("3");
  await has(app, "単語1");
  await app.keyboard.press("space");
  await has(app, "意思1");
  await app.keyboard.press("3");
  await has(app, "単語2");
  await gone(app, "意思1");
  await app.press("全部生词 2");
  await app.type("搜索生词", "没有的");
  await has(app, "没有找到这样的生词");
});

test("study: a talk without an answer gives the sentence back and leads to the key; said aloud, it is answered aloud", async () => {
  const app = await start({ [CHAT]: said(JSON.stringify({ reply: "元気ですか", translation: "你好吗", feedback: "" })) });
  await app.press("id:rail >> AI 学习");
  await app.press("情景对话");
  await app.type("输入外语回复", "おはよう");
  await app.press("发送");
  await has(app, "AI 没有回答");
  expect(app.value("输入外语回复")).toBe("おはよう");
  expect(app.count("你")).toBe(0);
  // Without a speech service the microphone says what it takes.
  await app.press("用嘴说");
  await has(app, "先填好语音识别的 Key");
  await app.type("Whisper Key", "w");
  await app.type("AI API Key", "k");
  await app.press("id:rail >> AI 学习");
  await app.press("情景对话");
  await app.press("用嘴说");
  await app.press("说完了");
  await app.waitUntil(() => app.value("输入外语回复") === "こんにちは");
  await app.press("发送");
  await has(app, "元気ですか");
  await has(app, "停止朗读");
});

test("the public tunnel takes a PIN of six; the address comes with a code to scan", async () => {
  const app = await start();
  await app.press("id:rail >> 设置");
  await app.press("网络");
  await app.type("访问 PIN 码", "12345");
  await app.press("Cloudflare HTTPS 隧道");
  await has(app, "公网访问要至少 6 位的 PIN 码");
  expect(app.count("停止服务")).toBe(0);
  // It runs with the short one: the longer one takes a start of its own.
  await app.press("开启服务");
  await has(app, "http://192.168.1.9:18999");
  await app.type("访问 PIN 码", "6");
  await app.press("Cloudflare HTTPS 隧道");
  await has(app, "PIN 码换了，手机上要重新输入");
  expect(app.count("局域网地址的二维码")).toBe(1);
  expect(app.count("公网链接的二维码")).toBe(1);
});

test("downloads: paused, gone on with, and tried again", async () => {
  const app = await start();
  // The player of short videos has it before the length is known.
  await app.press("id:rail >> 抖音");
  await has(app, "上下滑动切换");
  await app.press("更多");
  await app.press("id:panel >> 下载");
  await has(app, "已加入下载");
  await app.press("返回");
  await app.press("id:rail >> 下载");
  await app.press("暂停");
  await has(app, "已暂停 · 2.0 MB / 4.0 MB");
  // What is paused has not ended.
  expect(app.count("清理列表")).toBe(0);
  await app.press("继续");
  await has(app, "失败：");
  await app.press("重试");
  await has(app, "2.0 MB / 4.0 MB");
});

test("lists of one's own: made, played from and deleted in the favourites", async () => {
  const app = await start();
  await app.press("id:rail >> 收藏");
  await app.press("片单");
  await app.type("新片单的名字", "周末看");
  await app.press("新建片单");
  await app.press("id:rail >> 哔哩哔哩");
  await app.press("视频2");
  await app.keyboard.press("mod+k");
  await app.type("命令面板搜索", "周末看");
  await app.press("加入片单：周末看");
  await app.press("返回");
  await app.press("id:rail >> 收藏");
  await app.press("打开片单 周末看");
  await has(app, "视频2");
  await app.press("移除");
  await has(app, "这个片单还是空的");
  await app.press("全部片单");
  await app.press("删除片单 周末看");
  await has(app, "周末看");
  await app.press("确认删除");
  await has(app, "还没有片单");
});

test("short videos: cast, handed to a phone, and learned from", async () => {
  const app = await start();
  await app.press("id:rail >> 抖音");
  await has(app, "上下滑动切换");
  await app.press("更多");
  await app.press("在手机上接着看");
  await has(app, "同一网络里的人都能打开");
  await app.press("投屏到电视");
  await app.press("id:cast >> 投到 客厅电视");
  await has(app, "正在 客厅电视 上播放");
  await app.press("AI 学习");
  await has(app, "AI 精讲");
});

test("a comic that takes long says that it opens", async () => {
  const app = await start();
  await app.dropFiles("id:window", ["file:///m/a.cbz"]);
  await has(app, "正在打开漫画");
  await has(app, "这不是能打开的漫画");
  await gone(app, "正在打开漫画");
});

test("sources: what is connected goes only once that is confirmed", async () => {
  const app = await start();
  await app.press("我的片源");
  await app.press("M3U 频道表");
  await app.type("片源地址", "https://example.com/a.m3u");
  await app.press("添加");
  await app.press("管理片源");
  await app.press("M3U 频道表");
  await app.press("移除");
  await has(app, "现有 2 个频道");
  await app.press("确认移除");
  await app.waitUntil(() => app.count("确认移除") === 0 && !app.texts().some((t) => t.includes("现有 2 个频道")));
  // The form is open on another kind when rules are dropped.
  await app.dropFiles("id:window", ["https://example.com/规则"]);
  await has(app, "找到 3 个");
});

test("phone access from the palette stays readable in the settings; keys are written as the system writes them", async () => {
  const app = await open("./UiApp.tsx", { width: 1240, height: 800, platform: "windows" });
  await app.keyboard.press("mod+k");
  await app.type("命令面板搜索", "手机访问");
  await app.press("打开手机访问");
  await has(app, "没有设 PIN 码");
  await app.press("复制地址");
  await app.keyboard.press("mod+/");
  await has(app, "Ctrl+Shift+H");
  expect(app.texts().some((t) => /[⌘⌃⌥⇧]/.test(t))).toBe(false);
});
