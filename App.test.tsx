import { expect, open, test } from "nsh/test";
import { layDanmaku, wantedOnly } from "./src/utils/danmaku";
import { wheelTurns } from "./src/utils/wheel";
import { bytes, clock, count, cover } from "./src/utils/format";
import { alsoNamed, matches, partOf, seasonOf } from "./src/utils/match";

const start = () => open("./test/FakeApp.tsx", { width: 1240, height: 800 });
type App = Awaited<ReturnType<typeof start>>;
const has = (app: App, text: string) => app.waitUntil(() => app.texts().some((t) => t.includes(text)));

test("numbers, times and covers", () => {
  expect(clock(3725)).toBe("1:02:05");
  expect(clock(Infinity)).toBe("0:00");
  expect(count(12345)).toBe("1.2万");
  expect(count(9999)).toBe("9999");
  expect(bytes(2097152)).toBe("2.0 MB");
  expect(cover("//i0.hdslb.com/bfs/a.jpg")).toBe("https://i0.hdslb.com/bfs/a.jpg@480w.jpg");
});

test("danmaku in one lane never touch", () => {
  const at = (time_ms: number, text: string, mode = 1) => ({ time_ms, text, color_rgb: 0xff0000, mode });
  const on = (lanes: number, most?: number) => ({ width: 900, lanes, font: 20, secs: 9, most });
  const two = layDanmaku([at(0, "第一条"), at(0, "第二条")], on(2));
  expect(two.map((d) => d.lane)).toEqual([0, 1]);
  expect(two[0]!.color).toBe("#ff0000");
  expect(layDanmaku([at(0, "第一条"), at(0, "第二条")], on(1)).length).toBe(1);
  expect(layDanmaku([at(0, "短"), at(4000, "后来的")], on(1)).length).toBe(2);
  expect(layDanmaku([at(0, "顶", 5), at(0, "底", 4)], on(5)).map((d) => d.fixed)).toEqual(["top", "bottom"]);
});

test("danmaku of kinds and words the user blocked are left out", () => {
  const one = (text: string, mode = 1, color_rgb = 0xffffff) => ({ time_ms: 0, text, color_rgb, mode });
  const all = [one("Hello"), one("顶", 5), one("底", 4), one("红", 1, 0xff0000)];
  const want = { top: true, bottom: true, colored: true, blocked: [] as string[] };
  const left = (w: Partial<typeof want>) => wantedOnly(all, { ...want, ...w }).map((d) => d.text);
  expect(left({})).toEqual(["Hello", "顶", "底", "红"]);
  expect(left({ top: false, colored: false })).toEqual(["Hello", "底"]);
  expect(left({ bottom: false, blocked: ["hell"] })).toEqual(["顶", "红"]);
});

test("danmaku: patterns, repeats as one, and no more at once than wanted", () => {
  const one = (time_ms: number, text: string) => ({ time_ms, text, color_rgb: 0xffffff, mode: 1 });
  const want = { top: true, bottom: true, colored: true, blocked: ["/^第\\d+$/", "/(/"], merged: true };
  const left = wantedOnly([one(0, "哈哈哈"), one(100, "第1"), one(900, "哈哈哈哈哈"), one(2000, "第一"), one(20000, "哈哈哈")], want);
  expect(left.map((d) => d.text)).toEqual(["哈哈哈 ×2", "第一", "哈哈哈"]);
  expect(wantedOnly([one(0, "滚动")], { ...want, scroll: false })).toEqual([]);
  const stage = { width: 900, lanes: 20, font: 20, secs: 9 };
  const many = Array.from({ length: 30 }, (_, i) => one(i * 10, `第${i}条弹幕`));
  expect(layDanmaku(many, { ...stage, most: 6 }).length).toBe(6);
  expect(layDanmaku(many, stage).length).toBe(20);
  expect(layDanmaku([one(0, "A &gt; B &amp; C"), one(9000, "&amp;lt;")], stage).map((d) => d.text)).toEqual(["A > B & C", "<"]);
});

test("the player's look and danmaku are changed while it plays", async () => {
  const app = await start();
  await app.press("分区");
  await has(app, "分区2");
  await app.press("分区2");
  await has(app, "720P");
  await app.press("播放设置");
  await has(app, "倍速");
  await app.press("片头到这里结束");
  await app.press("从这里开始");
  await has(app, "到这里为止");
  await app.press("放完这个");
  await app.press("画面 >> nth=1").catch(() => app.press("画面"));
  await app.press("左右翻转");
  await app.press("还原画面");
  await app.press("外观");
  await app.press("不显示小窗");
  await app.waitUntil(() => app.count("小窗播放") === 0);
  await app.press("截图");
  await app.press("截图 >> nth=0");
  await app.press("恢复默认外观");
  await app.waitUntil(() => app.count("小窗播放") > 0);
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.count("恢复默认外观") === 0);
  await app.keyboard.press("escape");
  await app.press("设置");
  await app.press("播放器外观");
  await has(app, "字幕会是这个样子");
  await app.press("简洁");
});

test("danmaku are set beside the video, where there can be any", async () => {
  const app = await start();
  await app.press("分区");
  await has(app, "分区2");
  await app.press("分区2");
  await app.press("弹幕设置");
  await has(app, "这个视频有 1 条");
  await app.press("顶部");
  // Its letters are typed, not taken for shortcuts: `d` would turn them off, `m` mute.
  await app.type("屏蔽词", "剧");
  for (const key of ["d", "m", "c", "a", "space"]) await app.keyboard.press(key);
  expect(app.count("暂停")).toBe(1);
  expect(app.count("静音")).toBe(1);
  await app.press("添加");
  await app.type("屏蔽词", "/(/");
  await app.press("添加");
  await has(app, "这个正则表达式写得不对");
  await app.press("恢复默认弹幕");
  await has(app, "这个视频有 1 条");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.count("屏蔽词") === 0);
  // The panel went, not the player.
  await has(app, "720P");
  await app.keyboard.press("escape");
  await app.press("YouTube");
  await has(app, "视频1");
  await app.press("视频1");
  await has(app, "720P");
  await app.wait(300);
  expect(app.count("弹幕设置")).toBe(0);
});

test("a video: channel, player, episodes, favorite, download, history", async () => {
  const app = await start();
  await has(app, "视频1");
  await app.press("分区");
  await has(app, "分区2");
  await app.press("筛选");
  await app.press("id:filters >> 游戏");
  await has(app, "游戏2");
  // The panel stays for more choices.
  await app.press("清除筛选");
  await app.press("id:filters >> 游戏");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.count("id:filters") === 0);
  await app.press("游戏2");
  await app.press("选集和评论");
  await has(app, "分集3");
  await has(app, "720P");
  await app.press("下一个");
  await app.press("评论");
  await has(app, "第一条评论");
  await app.press("1 条回复");
  await has(app, "一条回复");
  await app.press("相关");
  await has(app, "相关50");
  await app.press("收藏 >> nth=1");
  await app.press("返回");
  await app.press("收藏");
  await has(app, "作者2");
  await app.press("历史");
  await has(app, "哔哩哔哩");
});

test("a failed list says why and loads again", async () => {
  const app = await start();
  await app.press("红果短剧");
  await has(app, "接口拒绝了请求");
  await app.press("重试");
  await has(app, "视频1");
});

test("after the last open episode a drama asks to sign in, and goes on once that is done", async () => {
  const app = await onMac();
  await app.press("红果短剧");
  await app.press("重试");
  await app.press("视频1");
  await app.press("选集");
  await has(app, "后面还有 78 集");
  await app.press("第 2 集");
  await app.press("收起");
  await app.wheel("id:flow", { y: 60 });
  await has(app, "没有登录时，红果短剧只开放前 2 集。");
  // Back to the episode, and there again.
  await app.wait(700);
  await app.wheel("id:flow", { y: -60 });
  await app.waitUntil(() => app.count("看下一部") === 0);
  await app.wait(700);
  await app.wheel("id:flow", { y: 60 });
  await has(app, "看下一部");
  await app.wait(700);
  await app.press("登录看全集");
  await app.press("粘贴 Cookie");
  await app.type("Cookie", "sessionid=1");
  await app.press("保存");
  await app.waitUntil(() => app.texts().some((t) => t.includes("第 3 集")));
  expect(app.count("看下一部")).toBe(0);
});

test("live: two rooms, one heard", async () => {
  const app = await start();
  await app.press("直播");
  await has(app, "房间1-1");
  await app.press("房间1-1");
  await has(app, "直播 · 1 路");
  await app.press("再加一路");
  await app.press("房间1-2");
  await has(app, "直播 · 2 路");
  await app.press("听这一路");
  await app.press("弹幕设置");
  await has(app, "已连上这个直播间");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.count("显示弹幕") === 0);
  await app.press("关闭直播");
  await has(app, "房间1-1");
});

test("a novel keeps its chapter", async () => {
  const app = await start();
  await app.press("番茄小说");
  await has(app, "一本书");
  await app.press("一本书");
  await has(app, "正文ch1");
  await app.press("下一章");
  await has(app, "正文ch2");
  await app.press("返回书架");
  await app.press("历史");
  await has(app, "第 2 / 3 章");
  await app.press("一本书");
  await has(app, "正文ch2");
  await app.press("下一章");
  await has(app, "这一章网页上只开放开头");
});

test("an album shows its paid tracks as such", async () => {
  const app = await start();
  await app.press("喜马拉雅");
  await has(app, "一张专辑");
  await app.press("一张专辑");
  await has(app, "第3集");
  expect(app.texts()).toContain("付费");
});

test("sources: asks for one, then lists its channels", async () => {
  const app = await start();
  await app.press("我的片源");
  await has(app, "不自带任何影视内容");
  await app.press("M3U 频道表");
  await app.type("片源地址", "https://example.com/a.m3u");
  await app.press("添加");
  await has(app, "视频1");
});

test("settings and the list of keys", async () => {
  const app = await start();
  await app.press("设置");
  await app.press("通用");
  await app.press("深色");
  await app.press("播放");
  await app.press("自动播放下一集");
  await app.press("网络");
  await app.press("测试连接");
  await has(app, "连得上");
  await app.press("快捷键");
  await has(app, "老板键");
  await app.press("存储");
  await app.press("记录观看历史");
  await app.press("清除搜索记录");
  await app.press("确认清除");
  await has(app, "搜索记录已清除");
  await app.press("关于");
  await has(app, "版本");
  await app.press("恢复默认");
  await app.press("确认恢复");
  await has(app, "已恢复默认设置");
  await has(app, "通用");
  expect(app.count("弹幕")).toBe(0);
  await app.keyboard.press("mod+/");
  await has(app, "老板键");
  await app.keyboard.press("escape");
  await app.waitUntil(() => !app.texts().some((t) => t.includes("老板键")));
});

test("full screen, escape and the boss key reach the window", async () => {
  const app = await open("./test/FakeApp.tsx", { width: 1240, height: 800, platform: "macos" });
  await has(app, "视频1");
  await app.press("视频2");
  await app.hover("暂停画面");
  await app.press("全屏");
  const main = app.window("main");
  await app.waitUntil(() => main.state()?.mode === "fullScreen");
  await app.keyboard.press("escape");
  await app.waitUntil(() => main.state()?.mode === "normal");
  await app.keyboard.press("mod+shift+h");
  await app.waitUntil(() => main.state()?.minimized === true);
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.count("暂停画面") === 0 && app.count("播放画面") === 0);
});

test("live rooms are searched on another site", async () => {
  const app = await start();
  await app.press("直播");
  await has(app, "房间1-1");
  await app.press("斗鱼");
  await app.type("搜索直播间", "小明");
  await app.submit("搜索直播间");
  await has(app, "小明的房间");
});

const onMac = () => open("./test/FakeApp.tsx", { width: 1240, height: 800, platform: "macos" });
const plays = (app: App, n: number) => app.waitUntil(() => app.texts().includes(`@作者${n}`));

test("short videos open playing and are swiped, scrolled, dragged and keyed through", async () => {
  const app = await onMac();
  await app.press("抖音");
  await plays(app, 1);
  await app.keyboard.press("down");
  await plays(app, 2);
  await app.keyboard.press("up");
  await plays(app, 1);
  await app.wheel("id:flow", { y: 60 });
  await plays(app, 2);
  await app.drag("id:flow", { y: -300 });
  await plays(app, 3);
  await app.drag("id:flow", { y: -20 });
  await app.press("id:stage >> 美食");
  await plays(app, 1);
});

test("an upright stage: like, panels, escape, then the list", async () => {
  const app = await onMac();
  await app.press("抖音");
  await plays(app, 1);
  await app.press("暂停画面");
  await app.waitUntil(() => app.count("播放画面") === 1);
  await app.press("播放画面");
  await app.press("播放画面");
  await app.waitUntil(() => app.count("取消收藏") === 1);
  expect(app.count("播放画面")).toBe(1);
  await app.keyboard.press("x");
  await has(app, "第一条评论");
  await app.press("id:stage >> 更多");
  await app.press("循环这一个");
  await app.press("2×");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.count("id:panel") === 0);
  await plays(app, 1);
  await app.press("封面列表");
  await has(app, "视频6");
  // It stays so until it is asked for again.
  await app.press("哔哩哔哩");
  await app.press("抖音");
  await has(app, "视频6");
  expect(app.count("id:stage")).toBe(0);
  await app.press("直接播放");
  await plays(app, 1);
  // Another platform is one press away.
  await app.press("哔哩哔哩 >> nth=1");
  await app.waitUntil(() => app.count("id:stage") === 0);
});

test("held it plays twice as fast, dragged sideways it moves in time", async () => {
  const app = await onMac();
  await app.press("抖音");
  await plays(app, 1);
  await app.dragAndHold("暂停画面", { y: 2 }, { hold: 600 });
  await has(app, "2 倍速播放中");
  await app.drop();
  await app.waitUntil(() => !app.texts().includes("2 倍速播放中"));
  await app.dragAndHold("id:flow", { x: 100 });
  await has(app, " / 1:01");
  await app.drop();
  await app.waitUntil(() => !app.texts().some((t) => t.includes(" / 1:01")));
  await plays(app, 1);
});

test("in a narrow window the panel comes up over the stage", async () => {
  const app = await open("./test/FakeApp.tsx", { width: 460, height: 820, platform: "macos" });
  await app.keyboard.press("mod+1");
  await plays(app, 1);
  await app.press("评论");
  await has(app, "第一条评论");
  await app.press("暂停画面");
  await app.waitUntil(() => app.count("id:panel") === 0);
  await plays(app, 1);
  // What is open stays so from one video to the next.
  await app.press("手机窗口");
  await app.waitUntil(() => app.count("恢复窗口") === 1);
  await app.press("评论");
  await app.keyboard.press("down");
  await app.wait(900);
  expect(app.count("id:panel")).toBe(1);
  await app.keyboard.press("escape");
  await plays(app, 2);
  expect(app.count("恢复窗口")).toBe(1);
});

test("one swipe turns once, its momentum does not", () => {
  const turn = wheelTurns();
  let at = 0;
  const swipe = (speeds: number[]) => speeds.map((y) => turn({ x: 0, y, notches: false, at: (at += 16) })).filter(Boolean);
  expect(swipe([4, 14, 30, 60, 50, 40, 30, 20, 12, 8, 5, 3, 2, 1])).toEqual([1]);
  // Another before the first came to rest.
  expect(swipe([20, 40, 30, 12, 4])).toEqual([1]);
  at += 400;
  expect(swipe([-10, -40, -20, -5])).toEqual([-1]);
  at += 400;
  expect(turn({ x: 50, y: 10, notches: false, at })).toBe(0);
  at += 400;
  expect(turn({ x: 0, y: 1, notches: true, at })).toBe(1);
});

test("in a small window the search is an icon until it is wanted", async () => {
  const app = await open("./test/FakeApp.tsx", { width: 940, height: 700, platform: "macos" });
  await app.press("哔哩哔哩");
  await has(app, "视频2");
  await app.press("搜索哔哩哔哩");
  await app.type("搜索哔哩哔哩", "猫");
  await app.submit("搜索哔哩哔哩");
  await has(app, "“猫” 的搜索结果");
  await app.press("清除搜索");
  await has(app, "入站必刷");
});

test("an author's videos, words that were searched and suggested", async () => {
  const app = await start();
  await has(app, "视频1");
  await app.press("视频2");
  await app.press("作者2 的视频");
  await has(app, "up2的作品60");
  await app.press("返回");
  await has(app, "视频3");
  await app.type("搜索哔哩哔哩", "猫");
  await has(app, "猫教程");
  await app.press("搜索 猫教程");
  await has(app, "猫教程99");
  await app.press("清除搜索");
  await app.type("搜索哔哩哔哩", " ");
  await has(app, "最近搜索");
  await has(app, "大热门");
});

test("history is searched and loses one entry", async () => {
  const app = await start();
  for (const title of ["视频2", "视频3"]) {
    await has(app, "视频1");
    await app.press(title);
    await app.press("返回");
  }
  await app.press("历史");
  await has(app, "视频3");
  await app.type("在历史里找", "视频2");
  await app.waitUntil(() => !app.texts().includes("视频3"));
  await app.press("移除");
  await has(app, "历史里没有找到");
});

test("an account: a code, its own channels, then out again", async () => {
  const app = await start();
  await has(app, "视频1");
  expect(app.count("关注")).toBe(0);
  await app.press("设置");
  await app.press("登录哔哩哔哩");
  await has(app, "手机上确认");
  await has(app, "哔哩哔哩已登录：我的bilibili");
  await has(app, "年度大会员");
  await app.press("哔哩哔哩");
  await app.press("关注");
  await has(app, "关注的视频1");
  await app.press("设置");
  await app.press("退出登录");
  await app.press("确认退出");
  await app.waitUntil(() => app.count("退出登录") === 0);
  await app.press("哔哩哔哩");
  await has(app, "视频1");
  expect(app.count("关注")).toBe(0);
});

test("signing in on a platform's page, or with a pasted cookie", async () => {
  const app = await start();
  await app.press("设置");
  await app.press("登录抖音");
  await has(app, "www.douyin.com");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.count("id:sign-in") === 0);
  await app.press("登录抖音");
  await app.press("粘贴 Cookie");
  await app.type("Cookie", "a=1");
  await app.press("保存");
  await has(app, "没有登录信息");
  await app.type("Cookie", "sessionid=1");
  await app.press("保存");
  await has(app, "我的douyin");
  await app.press("登录TikTok");
  await has(app, "TikTok已登录：我的tiktok");
});

test("the rail hides at the left edge, comes to the pointer, and moves to the right", async () => {
  const app = await onMac();
  await app.press("设置");
  await app.press("关于");
  await app.press("恢复默认");
  await app.press("确认恢复");
  const box = () => app.layout("id:rail-edge")!;
  await app.waitUntil(() => app.count("显示侧栏") === 1 && box().width === 16);
  expect(box().x).toBe(0);
  await app.hover("显示侧栏");
  await app.waitUntil(() => box().width === 72);
  await app.press("id:rail >> 历史");
  await has(app, "还没有历史");
  await app.hover("id:header");
  await app.waitUntil(() => box().width === 16);
  // Without a pointer it goes once something is chosen.
  await app.press("显示侧栏");
  await app.press("id:rail >> 设置");
  await app.hover("id:header");
  await app.press("通用");
  await app.press("侧栏位置");
  await app.press("右边");
  await app.waitUntil(() => box().x === 1240 - 16);
  await app.press("收到边缘");
  await app.waitUntil(() => box().width === 72);
});

test("an anime is told from others and other seasons of it", () => {
  expect(seasonOf("葬送的芙莉莲 第二季")).toEqual({ base: "葬送的芙莉莲", season: 2 });
  expect(seasonOf("Frieren 2nd Season").season).toBe(2);
  const names = ["葬送的芙莉莲 第二季", "葬送のフリーレン 第2期"];
  expect(matches("葬送的芙莉莲 第2季", names)).toBe(0);
  expect(matches("葬送的芙莉莲", names)).toBe(3);
  expect(matches("【葬送的芙莉莲】第二季 第1集", names)).toBe(1);
  expect(matches("送葬人", names)).toBeNull();
  expect(matches("King of Kings", ["K"])).toBeNull();
  expect(matches("【我推的孩子】", ["【我推的孩子】"])).toBe(0);
  const seed = alsoNamed(["機動戦士ガンダムSEED"]);
  expect(matches("【EN Dub ver】Mobile Suit Gundam SEED", seed)).toBe(0);
  expect(matches("Mobile Suit Gundam SEED ECLIPSE", seed)).toBe(1);
});

test("an anime: followed, found on a platform, played from its episode", async () => {
  const app = await start();
  await app.press("id:rail >> 追番");
  await has(app, "视频1");
  await app.press("视频2");
  await has(app, "一段剧情");
  await app.press("追番 >> nth=0");
  await has(app, "已追番");
  await has(app, "可以播放");
  await app.press("第 2 话");
  await has(app, "第2话 名字");
  await app.keyboard.press("escape");
  await has(app, "继续看第 2 话");
  await app.press("第 1 话");
  await has(app, "第1话 名字");
  await app.keyboard.press("escape");
  await app.keyboard.press("escape");
  await app.press("我的追番");
  await has(app, "看到第 1 话 · 更新到第 2 话");
  await has(app, "新 1 话");
  await app.press("收藏");
  await app.press("动画1");
  await has(app, "一段剧情");
});

test("an anime's episodes are found however a platform counts them", () => {
  const all = (...n: number[]) => n.map((index) => ({ index }));
  expect(partOf(all(1, 2, 3), 2, 1)?.index).toBe(2);
  // Bangumi's second season begins at 29: here at 1, there at 29.
  expect(partOf(all(1, 2, 3), 30, 29)?.index).toBe(2);
  expect(partOf(all(29, 30), 30, 29)?.index).toBe(30);
  expect(partOf(all(1), 5, 1)).toBeUndefined();
});

test("a source that breaks hands over to the next", async () => {
  const app = await start();
  await app.press("id:rail >> 追番");
  await app.press("视频3");
  await has(app, "你所在的地区看不了");
  await has(app, "動畫瘋");
  await has(app, "限台湾");
  await app.press("开始看");
  // 哔哩哔哩 was fine when it was checked and is not any more.
  await has(app, "已换到人人视频");
  await has(app, "第1话 名字");
  await app.keyboard.press("escape");
  await has(app, "继续看第 1 话");
  // An official site opens in the app, and stays picked.
  await app.press("用動畫瘋看");
  await has(app, "在動畫瘋看");
  await app.press("第 2 话");
  await has(app, "在页面里选第 2 话");
  await app.press("关闭网页");
  await app.press("返回 >> nth=0");
  await app.press("视频3");
  await has(app, "在動畫瘋看");
});

test("chosen sites stand beside every anime, as searches in the app", async () => {
  const app = await start();
  await app.press("id:rail >> 追番");
  await app.press("视频1");
  await app.press("添加片源");
  await app.press("添加WeTV");
  await app.press("移除WeTV");
  await app.press("添加Tubi");
  await app.press("id:rail >> 追番");
  await app.waitUntil(() => app.count("WeTV") === 0);
  await app.press("用Tubi看");
  await app.press("第 2 话");
  await has(app, "点开搜到的这一部，再选第 2 话");
});

test("the source is changed while it plays", async () => {
  const app = await start();
  await app.press("id:rail >> 追番");
  await app.press("视频4");
  await app.waitUntil(() => app.texts().filter((t) => t.startsWith("可以播放")).length > 1);
  await app.press("开始看");
  await app.press("片源");
  await app.press("人人视频 >> nth=1");
  await has(app, "第1话 名字");
  await app.keyboard.press("escape");
  // Picked while it played, so it is used from now on.
  await has(app, "点一话，在人人视频播放");
});

test("anime sources in the settings: sites, a choice of what an address holds, and what was added", async () => {
  const app = await onMac();
  await app.press("id:rail >> 设置");
  await app.press("动漫片源");
  expect(app.count("已添加")).toBe(0);
  await app.press("添加Crunchyroll");
  await has(app, "已添加");
  await app.type("片源地址", "kazumi://规则");
  await has(app, "看起来是 Kazumi 规则");
  await app.press("查找");
  await has(app, "找到 3 个");
  await app.press("全选");
  await app.press("全不选");
  expect(app.count("添加选中的 3 个")).toBe(0);
  await app.press("全选");
  await app.press("不选乙站");
  await app.press("添加选中的 2 个");
  await has(app, "已添加的片源 2");
  await app.press("检查甲站");
  await has(app, "能用 · 直接播放");
  await app.press("停用甲站");
  await has(app, "启用");
  await app.press("移除丙站");
  await has(app, "已添加的片源 1");
  // The other place shows the same.
  await app.press("id:rail >> 追番");
  await app.press("视频1");
  await has(app, "Crunchyroll");
  await app.press("添加片源");
  await has(app, "移除");
  await has(app, "已添加 1 个，同名的会更新，其余保留。");
  await app.press("移除Crunchyroll");
  await app.press("id:rail >> 设置");
  await app.waitUntil(() => app.count("已添加") === 0);
});

test("a dropped link leads to where sources are chosen, and a list of one's own brings its sites", async () => {
  const app = await onMac();
  await app.dropFiles("id:window", ["https://example.com/规则"]);
  await has(app, "找到 3 个");
  await app.press("取消");
  await app.type("片源地址", JSON.stringify({ fluxplay: "sources", rules: [], sites: ["wetv", "tubi"] }));
  await app.press("查找");
  await has(app, "2 个正版网站会一起添加");
  await app.press("添加选中的");
  await has(app, "已添加 2 个片源");
});

test("source rules: added from an anime, checked, and used by it", async () => {
  const app = await start();
  await app.press("id:rail >> 追番");
  await app.press("视频1");
  await app.press("添加片源");
  await app.type("片源地址", "https://example.com/x");
  await app.press("查找");
  await has(app, "这个地址里不是片源规则");
  await app.type("片源地址", "/规则");
  await app.press("查找");
  await has(app, "另有 1 个用不了");
  await app.press("选择甲站");
  await app.press("选择乙站");
  await app.press("添加选中的 2 个");
  await has(app, "已添加 2 个片源");
  expect(app.count("丙站")).toBe(0);
  await app.press("全部检查");
  await has(app, "能用 · 直接播放");
  await has(app, "网站要先通过人机验证");
  await app.press("停用不能用的");
  await has(app, "启用");
  await app.press("移除乙站");
  await app.waitUntil(() => app.count("乙站") === 0);
  await app.press("id:rail >> 追番");
  // Its page was left open, and has them all the same.
  await has(app, "甲站");
  await app.press("用甲站播放");
  await has(app, "点一话，在甲站播放");
});

test("the user's own media server: a wrong password, then its titles", async () => {
  const app = await start();
  await app.press("我的片源");
  await app.type("片源地址", "http://192.168.1.10:8096");
  await app.type("用户名", "我");
  await app.type("密码", "错");
  await has(app, "•");
  await app.press("连接");
  await has(app, "用户名或密码不对");
  await app.type("密码", "对");
  await app.press("连接");
  await has(app, "家里的影库");
  await has(app, "视频1");
});

test("podcasts go on where they were left, by addresses", async () => {
  const app = await start();
  await app.press("播客");
  await has(app, "一档播客");
  await app.press("一档播客");
  await app.press("第3集");
  await app.waitUntil(() => app.texts().filter((t) => t === "第3集").length === 2);
  await app.press("历史");
  await has(app, "播客");
  await app.press("喜马拉雅");
  await has(app, "一张专辑");
});

test("local videos: dropped files, their sounds and subtitles, folders", async () => {
  const app = await onMac();
  await app.press("本地视频");
  await has(app, "把视频或文件夹拖到这里");
  await app.dropFiles("id:window", ["file:///films/%E7%89%87%E5%AD%90.mkv"]);
  await has(app, "片子.mkv");
  // Chinese subtitles come by themselves.
  await has(app, "字幕 片子.mkv#stream=4");
  await app.press("音轨");
  await app.press("国语");
  await app.dropFiles("id:window", ["file:///films/other.srt"]);
  await has(app, "字幕 other.srt");
  await app.press("字幕");
  await app.press("不显示");
  await app.waitUntil(() => !app.texts().includes("字幕 other.srt"));
  expect(app.count("下载 >> nth=1")).toBe(0);
  await app.press("返回");
  await app.dropFiles("id:window", ["file:///films/%E5%89%A7%E9%9B%86/"]);
  await has(app, "剧集");
  await has(app, "视频1");
  await app.press("剧集");
  await app.press("不再列出这个文件夹");
  await has(app, "把视频或文件夹拖到这里");
  await app.dropFiles("id:window", ["file:///films/a.txt"]);
  await has(app, "只能打开视频");
});

test("the home page: goes on, searches everywhere at once, and leads to a platform", async () => {
  const app = await start();
  await app.press("视频1");
  await app.keyboard.press("escape");
  await app.press("id:rail >> 首页");
  await has(app, "想看点什么");
  await has(app, "今天更新的番");
  await has(app, "哔哩哔哩热门");
  await app.type("一次搜遍所有平台", "猫");
  await app.submit("一次搜遍所有平台");
  await app.waitUntil(() => app.count("id:shelf-bilibili") === 1 && app.count("id:shelf-live") === 1 && app.count("id:shelf-bangumi") === 1);
  await has(app, "猫的房间");
  await has(app, "没有搜到：");
  await has(app, "去抖音搜");
  await app.press("id:header >> 视频");
  await app.waitUntil(() => app.count("id:shelf-live") === 0 && app.count("id:shelf-bilibili") === 1);
  await app.press("哔哩哔哩：查看全部");
  await has(app, "“猫” 的搜索结果");
  await app.press("id:rail >> 首页");
  await app.waitUntil(() => app.count("id:shelf-bilibili") === 1);
  await app.press("回到首页");
  await has(app, "想看点什么");
});
