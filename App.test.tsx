import { expect, open, test } from "nsh/test";

test("single-platform immersive sidebar, floating PlatformSwitcher, and full workflow walkthrough", async () => {
  const app = await open("./App.tsx");

  // 1. Single-platform sidebar shows ONLY the active platform (抖音) & its scoped navigation
  expect(app.texts()).toContain("抖音");
  expect(app.texts()).toContain("切换平台 ▾");
  expect(app.texts()).toContain("抖音 · 导航");
  expect(app.texts()).not.toContain("番茄小说"); // Other platforms hidden until PlatformSwitcher opens

  // 2. Bottom utility strip: toggle theme & open/close Shortcut Cheat-Sheet (now includes ⌘P)
  await app.press("切换主题");
  await app.press("快捷键速查");
  expect(app.texts()).toContain("全局快捷键速查");
  expect(app.texts()).toContain("⌘P");
  await app.press("关闭");

  // 3. Switch Gravity Grid <-> Immersive Player & test Theater Mode + Drawer tabs
  await app.press("沉浸播放 >> nth=0");
  expect(app.texts()).toContain("影院模式");
  await app.press("展开抽屉");
  await app.press("弹幕 >> nth=0");
  expect(app.texts().some((t) => t.includes("60fps 原生硬解"))).toBe(true);
  await app.press("收起抽屉");
  await app.press("影院模式");
  expect(app.texts()).toContain("退出影院");
  await app.press("退出影院");

  // 4. Open floating PlatformSwitcher & switch to Hongguo short drama
  await app.press("切换平台启动器");
  expect(app.texts()).toContain("切换平台");
  await app.press("红果短剧");
  expect(app.texts().some((t) => t.includes("CENC 实时流式解密"))).toBe(true);
  expect(app.texts()).toContain("红果短剧 · 导航");

  // 5. Switch to MyLive aggregator via PlatformSwitcher, check sidebar live-platform nav & 2x2 grid
  await app.press("切换平台启动器");
  await app.press("聚合直播");
  expect(app.texts()).toContain("聚合直播 (MyLive)");
  expect(app.texts()).toContain("斗鱼直播");
  await app.press("布局 2x2");
  expect(app.texts().some((t) => t.includes("空闲槽位 #4"))).toBe(true);

  // 6. Switch to Ximalaya via PlatformSwitcher, launch persistent mini audio bar, then switch to Fanqie
  await app.press("切换平台启动器");
  await app.press("喜马拉雅");
  await app.press("文稿抽屉");
  expect(app.texts()).toContain("AI / 字幕文稿抽屉");
  await app.press("开启后台迷你条");

  await app.press("切换平台启动器");
  await app.press("番茄小说");
  expect(app.texts()).toContain("番茄小说 (MyFanqie)");
  expect(app.texts().some((t) => t.includes("后台听书：喜马拉雅有声书"))).toBe(true);
  await app.press("护眼纸");
  expect(app.texts()).toContain("瓷白纸");

  // 7. Stealth mode pauses playback & restores cleanly
  await app.press("隐身模式");
  expect(app.texts()).toContain("隐身模式已开启 · 播放已自动暂停");
  await app.press("恢复画面");

  // 8. Command Palette (⌘K), Library, Downloads, Plugin Market & Diagnostics
  await app.press("快捷命令面板");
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
