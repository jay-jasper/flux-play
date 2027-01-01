import { expect, open, test } from "nsh/test";

const start = () => open("./FakeApp.tsx", { width: 1240, height: 800, platform: "macos" });
type App = Awaited<ReturnType<typeof start>>;
const has = (app: App, text: string) => app.waitUntil(() => app.texts().some((t) => t.includes(text)));

test("study: a card is turned, answered and gone until it is due; the other pages stand", async () => {
  const app = await start();
  await app.press("id:rail >> AI 学习");
  await has(app, "単語1");
  await app.press("显示答案");
  await has(app, "意思1");
  await has(app, "重来（10 分钟）");
  await app.press("良好");
  await has(app, "単語2");
  await app.press("成长报告");
  await has(app, "1.5 小时");
  await app.press("选词义");
  await has(app, "得分 0");
  await app.press("全部生词 2");
  await app.press("删除 単語1");
  await has(app, "全部生词 2");
  await app.press("确认删除");
  await has(app, "全部生词 1");
});

test("plaza: stations by the page, a board that fails says so, a feed, a game and a book to open", async () => {
  const app = await start();
  await app.press("id:rail >> 娱乐广场");
  await has(app, "lofi电台1-1");
  await app.press("更多电台");
  await has(app, "lofi电台2-1");
  await app.press("收听 lofi电台1-2");
  await app.press("暂停收听");
  await app.press("继续收听");
  // It goes on in the bar wherever the user goes.
  await app.press("id:rail >> 首页");
  await app.press("关闭电台");
  await app.press("id:rail >> 娱乐广场");
  await app.press("热榜");
  await has(app, "bangumi的话题");
  await app.press("V2EX");
  await has(app, "热榜的格式变了");
  await app.press("我的订阅");
  await app.type("订阅地址", "https://ex.example/feed");
  await app.press("读取");
  await has(app, "订阅的文章");
  await app.press("AI 跑团");
  await has(app, "生命 100");
  await app.press("小游戏");
  await app.press("左");
  await app.press("扫雷");
  await app.press("第 1 行第 1 格");
  expect(app.texts().some((t) => t.includes("踩到了"))).toBe(false);
  await app.press("电子书");
  await has(app, "打开电脑里的电子书");
});

test("wallpapers: one that is not taken is no success", async () => {
  const app = await start();
  await app.press("id:rail >> 壁纸工坊");
  await has(app, "3840x2160");
  await app.press("3840x2160 >> nth=0");
  await has(app, "内建显示器");
  await app.press("id:wallpaper >> 收藏");
  await app.press("id:wallpaper >> 设为桌面壁纸");
  await has(app, "壁纸没有设置成功：系统没有接受这张壁纸");
  await app.press("id:wallpaper >> 关闭");
  await app.press("我的壁纸 1");
  await has(app, "自动更换（应用开着时）");
  await app.press("时钟页");
  await has(app, "用视频作背景");
});
