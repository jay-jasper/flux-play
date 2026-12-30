import { expect, open, test } from "nsh/test";

test("deep interaction walkthrough across themes, gravity/immersive views, live grid, reader, audio, stealth, and shortcuts", async () => {
  const app = await open("./App.tsx");
  expect(app.texts()).toContain("FluxPlay");
  expect(app.texts()).toContain("抖音");

  // 1. Toggle theme (persisted on disk) & open/close Shortcut Cheat-Sheet
  if (app.texts().includes("瓷白")) {
    await app.press("瓷白");
    expect(app.texts()).toContain("黑洞");
  } else {
    await app.press("黑洞");
    expect(app.texts()).toContain("瓷白");
  }
  await app.press("快捷键 ?");
  expect(app.texts()).toContain("全局快捷键速查");
  await app.press("关闭");

  // 2. Switch Gravity Grid <-> Immersive Player & test Theater Mode + Drawer tabs
  await app.press("沉浸播放");
  expect(app.texts()).toContain("影院模式");
  await app.press("展开抽屉");
  await app.press("弹幕 >> nth=1");
  expect(app.texts().some((t) => t.includes("60fps 原生硬解"))).toBe(true);
  await app.press("收起抽屉");
  await app.press("影院模式");
  expect(app.texts()).toContain("退出影院");
  await app.press("退出影院");

  // 3. Switch to Hongguo short drama mode
  await app.press("红果短剧");
  expect(app.texts().some((t) => t.includes("CENC 实时流式解密"))).toBe(true);

  // 4. Switch to MyLive aggregator, switch to 2x2 grid, and change active audio slot
  await app.press("聚合直播");
  expect(app.texts()).toContain("聚合直播 (MyLive)");
  await app.press("布局 2x2");
  expect(app.texts().some((t) => t.includes("空闲槽位 #4"))).toBe(true);

  // 5. Switch to Ximalaya, open transcript drawer & launch persistent mini audio bar, then switch to Fanqie reader
  await app.press("喜马拉雅");
  await app.press("文稿抽屉");
  expect(app.texts()).toContain("AI / 字幕文稿抽屉");
  await app.press("开启后台迷你条");
  await app.press("番茄小说");
  expect(app.texts()).toContain("番茄小说 (MyFanqie)");
  expect(app.texts().some((t) => t.includes("后台听书：喜马拉雅有声书"))).toBe(true);
  await app.press("护眼纸");
  expect(app.texts()).toContain("瓷白纸");

  // 6. Stealth mode pauses playback & restores cleanly
  await app.press("隐身模式");
  expect(app.texts()).toContain("隐身模式已开启 · 播放已自动暂停");
  await app.press("恢复画面");

  // 7. Command Palette (⌘K), Library (History & Favorites), Downloads, Plugin Market & Diagnostics
  await app.press("⌘K 速搜");
  expect(app.texts()).toContain("快捷命令面板 (⌘K)");
  await app.press("打开历史与收藏中心");
  expect(app.texts()).toContain("历史与收藏中心");

  await app.press("下载管理");
  expect(app.texts()).toContain("下载管理中心");

  await app.press("插件市场");
  expect(app.texts().some((t) => t.includes("懂片帝"))).toBe(true);
  await app.press("启用插件 >> nth=0");
  await app.press("打开视图");
  expect(app.texts().some((t) => t.includes("沙箱视图"))).toBe(true);
  await app.press("返回插件市场");

  await app.press("设置与诊断");
  expect(app.texts().some((t) => t.includes("全局 AI 字幕转写"))).toBe(true);
  expect(app.texts().some((t) => t.includes("已注册平台：10 个"))).toBe(true);
});
