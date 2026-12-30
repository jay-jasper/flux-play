import { expect, open, test } from "nsh/test";

test("navigates across all 10 platform groups, live grid, plugin market, and diagnostics", async () => {
  const app = await open("./App.tsx");
  expect(app.texts()).toContain("FluxPlay");
  expect(app.texts()).toContain("抖音");

  // Switch to Hongguo short drama mode
  await app.press("红果短剧");
  expect(app.texts().some((t) => t.includes("CENC 实时流式解密"))).toBe(true);

  // Switch to MyLive aggregator and toggle 2x2 grid
  await app.press("聚合直播");
  expect(app.texts()).toContain("聚合直播 (MyLive)");
  await app.press("布局 2x2");
  expect(app.texts().some((t) => t.includes("空闲槽位 #4"))).toBe(true);

  // Switch to Ximalaya and start persistent mini audio bar, then switch to Fanqie reader
  await app.press("喜马拉雅");
  await app.press("开启后台迷你条");
  await app.press("番茄小说");
  expect(app.texts()).toContain("番茄小说 (MyFanqie)");
  expect(app.texts().some((t) => t.includes("后台听书：喜马拉雅有声书"))).toBe(true);

  // Switch to Plugin Market and inspect Dongpian / Xiaohongshu / Zhihu
  await app.press("插件市场");
  expect(app.texts().some((t) => t.includes("懂片帝"))).toBe(true);
  expect(app.texts().some((t) => t.includes("小红书"))).toBe(true);
  expect(app.texts().some((t) => t.includes("知乎"))).toBe(true);

  // Switch to Settings & Diagnostics
  await app.press("设置与诊断");
  expect(app.texts().some((t) => t.includes("已注册平台：10 个"))).toBe(true);
});
