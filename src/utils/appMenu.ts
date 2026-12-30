import { effect } from "nsh";
import { Menu, Tray, type MenuItem } from "nsh/desktop";
import { bridge } from "../bridge/engine";
import { PLATFORM_ICONS, UI_ICONS } from "../components/AppIcons";
import {
  activeMode,
  closePipWindow,
  commandPaletteOpen,
  danmakuEnabled,
  drawerOpen,
  globalRate,
  globalScaleMode,
  isMuted,
  isPlaying,
  liveGridLayout,
  pipWindow,
  platformSwitcherOpen,
  RATE_PRESETS,
  SCALE_PRESETS,
  selectMode,
  shortcutsOpen,
  showToast,
  stealthMode,
  stepFeedItem,
  theaterMode,
  themeMode,
  toggleMuteGlobal,
  togglePlayGlobal,
  toggleStealthMode,
  toggleTheaterMode,
  toggleTheme,
  videoViewMode,
  type LiveGridLayout,
} from "../stores/appStore";

let installed = false;

const LIVE_LAYOUTS: LiveGridLayout[] = ["1x1", "1x2", "2x1", "1+2", "2x2"];

/**
 * Registers reactive native OS Application Menu Bar, macOS Dock Menu, and System Tray
 * using NSH v0.11.1 `nsh/desktop` APIs with SF Symbols + custom SVG icons.
 */
export function registerNativeMenus() {
  if (installed) return;
  installed = true;

  effect(() => {
    const mode = activeMode();
    const playing = isPlaying();
    const muted = isMuted();
    const rate = globalRate();
    const scale = globalScaleMode();
    const danmaku = danmakuEnabled();
    const theater = theaterMode();
    const drawer = drawerOpen();
    const stealth = stealthMode();
    const theme = themeMode();
    const viewMode = videoViewMode();
    const liveLayout = liveGridLayout();
    const hasPip = pipWindow() !== null;

    const appMenu: MenuItem[] = [
      // 1. App Menu (macOS first menu)
      {
        label: "FluxPlay",
        submenu: [
          { role: "about", label: "关于 FluxPlay" },
          { type: "separator" },
          {
            label: "偏好设置与诊断…",
            shortcut: "mod+,",
            symbol: "gearshape",
            icon: UI_ICONS.settings,
            onSelect: () => selectMode("settings"),
          },
          {
            label: stealth ? "退出隐身模式" : "开启隐身模式（老板键）",
            symbol: "eye.slash",
            icon: UI_ICONS.stealth,
            checked: stealth,
            onSelect: toggleStealthMode,
          },
          { type: "separator" },
          { role: "hide", label: "隐藏 FluxPlay" },
          { role: "hideOthers", label: "隐藏其他" },
          { role: "showAll", label: "全部显示" },
          { type: "separator" },
          { role: "quit", label: "退出 FluxPlay" },
        ],
      },

      // 2. Platforms Menu (All 10 built-in platforms in 6 groups)
      {
        label: "平台",
        submenu: [
          {
            label: "切换平台启动器…",
            shortcut: "mod+p",
            symbol: "square.grid.3x3",
            icon: UI_ICONS.brand,
            onSelect: () => platformSwitcherOpen.update((v) => !v),
          },
          { type: "separator" },
          {
            label: "抖音",
            checked: mode === "douyin",
            icon: PLATFORM_ICONS.douyin,
            symbol: "music.note",
            onSelect: () => selectMode("douyin"),
          },
          {
            label: "TikTok",
            checked: mode === "tiktok",
            icon: PLATFORM_ICONS.tiktok,
            symbol: "globe",
            onSelect: () => selectMode("tiktok"),
          },
          { type: "separator" },
          {
            label: "红果短剧",
            checked: mode === "hongguo",
            icon: PLATFORM_ICONS.hongguo,
            symbol: "film",
            onSelect: () => selectMode("hongguo"),
          },
          { type: "separator" },
          {
            label: "哔哩哔哩",
            checked: mode === "bilibili",
            icon: PLATFORM_ICONS.bilibili,
            symbol: "tv",
            onSelect: () => selectMode("bilibili"),
          },
          {
            label: "YouTube",
            checked: mode === "youtube",
            icon: PLATFORM_ICONS.youtube,
            symbol: "play.rectangle.fill",
            onSelect: () => selectMode("youtube"),
          },
          { type: "separator" },
          {
            label: "人人视频",
            checked: mode === "renren",
            icon: PLATFORM_ICONS.renren,
            symbol: "popcorn",
            onSelect: () => selectMode("renren"),
          },
          {
            label: "影视 TVBox",
            checked: mode === "mytv",
            icon: PLATFORM_ICONS.mytv,
            symbol: "appletv",
            onSelect: () => selectMode("mytv"),
          },
          { type: "separator" },
          {
            label: "聚合直播 (MyLive)",
            checked: mode === "mylive",
            icon: PLATFORM_ICONS.mylive,
            symbol: "dot.radiowaves.left.and.right",
            onSelect: () => selectMode("mylive"),
          },
          { type: "separator" },
          {
            label: "番茄小说",
            checked: mode === "fanqie",
            icon: PLATFORM_ICONS.fanqie,
            symbol: "book.fill",
            onSelect: () => selectMode("fanqie"),
          },
          {
            label: "喜马拉雅",
            checked: mode === "ximalaya",
            icon: PLATFORM_ICONS.ximalaya,
            symbol: "waveform",
            onSelect: () => selectMode("ximalaya"),
          },
        ],
      },

      // 3. Playback Menu
      {
        label: "播放",
        submenu: [
          {
            label: playing ? "暂停" : "播放",
            symbol: playing ? "pause.fill" : "play.fill",
            onSelect: togglePlayGlobal,
          },
          {
            label: "上一条",
            symbol: "backward.end.fill",
            onSelect: () => stepFeedItem("prev"),
          },
          {
            label: "下一条",
            symbol: "forward.end.fill",
            onSelect: () => stepFeedItem("next"),
          },
          { type: "separator" },
          {
            label: muted ? "取消静音" : "静音",
            symbol: muted ? "speaker.wave.2.fill" : "speaker.slash.fill",
            checked: muted,
            onSelect: toggleMuteGlobal,
          },
          {
            label: `播放倍速 (${rate}x)`,
            symbol: "gauge.with.needle",
            submenu: RATE_PRESETS.map((r) => ({
              label: `${r}x`,
              checked: rate === r,
              onSelect: () => {
                globalRate.set(r);
                bridge.setRate("main", r);
                showToast(`播放倍速：${r}x`);
              },
            })),
          },
          {
            label: `画幅缩放 (${scale})`,
            symbol: "aspectratio",
            submenu: SCALE_PRESETS.map((s) => ({
              label: s,
              checked: scale === s,
              onSelect: () => {
                globalScaleMode.set(s);
                bridge.setScaleMode("main", s);
                showToast(`画幅缩放：${s}`);
              },
            })),
          },
          { type: "separator" },
          {
            label: "显示弹幕叠层",
            symbol: "captions.bubble",
            checked: danmaku,
            onSelect: () => {
              const next = !danmaku;
              danmakuEnabled.set(next);
              showToast(next ? "弹幕已开启" : "弹幕已关闭");
            },
          },
          hasPip && {
            label: "收回独立副窗口",
            symbol: "pip.exit",
            onSelect: closePipWindow,
          },
        ],
      },

      // 4. View Menu
      {
        label: "视图",
        submenu: [
          {
            label: "引力场卡片视图",
            symbol: "square.grid.2x2",
            checked: viewMode === "gravity",
            onSelect: () => videoViewMode.set("gravity"),
          },
          {
            label: "沉浸播放视图",
            symbol: "rectangle.inset.filled",
            checked: viewMode === "immersive",
            onSelect: () => videoViewMode.set("immersive"),
          },
          { type: "separator" },
          {
            label: "影院沉浸模式（收起侧栏）",
            symbol: "rectangle.expand.vertical",
            checked: theater,
            onSelect: toggleTheaterMode,
          },
          {
            label: "侧边抽屉（队列 / 选集 / 评论）",
            symbol: "sidebar.right",
            checked: drawer,
            onSelect: () => drawerOpen.set(!drawer),
          },
          {
            label: `聚合直播宫格 (${liveLayout})`,
            symbol: "rectangle.grid.2x2",
            submenu: LIVE_LAYOUTS.map((l) => ({
              label: `布局 ${l}`,
              checked: liveLayout === l,
              onSelect: () => {
                liveGridLayout.set(l);
                selectMode("mylive");
                showToast(`直播宫格切换为 ${l}`);
              },
            })),
          },
          { type: "separator" },
          {
            label: theme === "dark" ? "切换至极净瓷白主题" : "切换至纯黑黑洞主题",
            symbol: theme === "dark" ? "sun.max" : "moon.stars",
            icon: theme === "dark" ? UI_ICONS.themeLight : UI_ICONS.themeDark,
            onSelect: toggleTheme,
          },
          { type: "separator" },
          { role: "toggleFullScreen", label: "进入 / 退出全屏" },
        ],
      },

      // 5. Standard Edit Menu (preserves native copy/paste in all Inputs)
      {
        label: "编辑",
        submenu: [
          { role: "undo", label: "撤销" },
          { role: "redo", label: "重做" },
          { type: "separator" },
          { role: "cut", label: "剪切" },
          { role: "copy", label: "复制" },
          { role: "paste", label: "粘贴" },
          { role: "selectAll", label: "全选" },
        ],
      },

      // 6. Tools & Window Menu
      {
        label: "工具与窗口",
        submenu: [
          {
            label: "快捷命令面板",
            shortcut: "mod+k",
            symbol: "magnifyingglass",
            icon: UI_ICONS.search,
            onSelect: () => commandPaletteOpen.update((v) => !v),
          },
          {
            label: "历史与收藏中心",
            symbol: "clock.arrow.circlepath",
            icon: UI_ICONS.library,
            checked: mode === "library",
            onSelect: () => selectMode("library"),
          },
          {
            label: "下载管理中心",
            symbol: "arrow.down.circle",
            icon: UI_ICONS.downloads,
            checked: mode === "downloads",
            onSelect: () => selectMode("downloads"),
          },
          {
            label: "插件市场 (HostGuard)",
            symbol: "puzzlepiece.extension",
            icon: UI_ICONS.plugins,
            checked: mode === "plugins",
            onSelect: () => selectMode("plugins"),
          },
          {
            label: "全局快捷键速查",
            shortcut: "mod+/",
            symbol: "keyboard",
            icon: UI_ICONS.shortcuts,
            onSelect: () => shortcutsOpen.set(true),
          },
          { type: "separator" },
          { role: "minimize", label: "最小化" },
          { role: "zoom", label: "缩放" },
          { role: "close", label: "关闭窗口" },
        ],
      },
    ];

    const quickMenu: MenuItem[] = [
      {
        label: playing ? "暂停播放" : "继续播放",
        symbol: playing ? "pause.fill" : "play.fill",
        onSelect: togglePlayGlobal,
      },
      {
        label: stealth ? "退出隐身模式" : "开启隐身模式",
        symbol: "eye.slash",
        checked: stealth,
        onSelect: toggleStealthMode,
      },
      { type: "separator" },
      { label: "抖音", icon: PLATFORM_ICONS.douyin, onSelect: () => selectMode("douyin") },
      { label: "红果短剧", icon: PLATFORM_ICONS.hongguo, onSelect: () => selectMode("hongguo") },
      { label: "哔哩哔哩", icon: PLATFORM_ICONS.bilibili, onSelect: () => selectMode("bilibili") },
      { label: "聚合直播", icon: PLATFORM_ICONS.mylive, onSelect: () => selectMode("mylive") },
      { label: "番茄小说", icon: PLATFORM_ICONS.fanqie, onSelect: () => selectMode("fanqie") },
      { type: "separator" },
      {
        label: theme === "dark" ? "切换极净瓷白主题" : "切换纯黑黑洞主题",
        symbol: theme === "dark" ? "sun.max" : "moon.stars",
        onSelect: toggleTheme,
      },
      { role: "quit", label: "退出 FluxPlay" },
    ];

    try {
      Menu.setApplicationMenu(appMenu);
      Menu.setDockMenu(quickMenu);
      Tray.set({
        icon: UI_ICONS.tray,
        tooltip: "FluxPlay — NSH + Rust 十合一媒体客户端",
        menu: quickMenu,
      });
    } catch {
      // Headless test runners or mobile platforms gracefully skip desktop menu/tray setup.
    }
  });
}
