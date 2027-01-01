import { effect } from "nsh";
import { Menu, Tray, type MenuItem } from "nsh/desktop";
import trayIcon from "../../assets/icons/tray.svg";
import { SCREEN_TITLES, go, hideNow, mainWindow, shortcutsOpen, type Screen } from "../stores/app";
import * as audio from "../stores/audio";
import * as live from "../stores/live";
import { clickThrough, disguised, dockHidden, leaveDisguise, setClickThrough, setDockHidden } from "../stores/office";
import * as player from "../stores/player";
import { chooseFiles, chooseFolder } from "../stores/local";
import { MAIN_SCREENS, stepPlaying, togglePlaying } from "./keys";

const GO_TO: Screen[] = ["home", ...MAIN_SCREENS, "anime", "podcast", "local", "sources"];

/** The menu bar, the Dock's menu and the menu bar extra, which follow what plays. */
export function installMenus() {
  effect(() => {
    // What a window that cannot be pressed or found needs to come back.
    const rescue: MenuItem[] = [
      { label: "显示窗口", onSelect: () => mainWindow()?.focus() },
      ...(clickThrough() ? [{ label: "关闭鼠标穿透", onSelect: () => setClickThrough(false) }] : []),
      ...(dockHidden() ? [{ label: "恢复 Dock 图标", onSelect: () => setDockHidden(false) }] : []),
    ];
    // The menus would tell what waits under the disguise, and play it.
    if (disguised()) {
      Menu.setApplicationMenu([{ label: "FluxPlay", submenu: [{ role: "hide", label: "隐藏" }, { type: "separator" }, { role: "quit", label: "退出" }] }]);
      Menu.setDockMenu([]);
      Tray.set({ icon: trayIcon, tooltip: "", menu: [...rescue, { label: "离开伪装", onSelect: leaveDisguise }, { type: "separator" }, { role: "quit", label: "退出" }] });
      return;
    }
    const plays = player.item()
      ? !player.paused()
      : live.stageOpen()
        ? !live.livePaused()
        : audio.playing();
    const any = player.item() !== null || live.stageOpen() || audio.track() !== null;
    const title = player.item()?.title ?? (live.stageOpen() ? "直播" : (audio.track()?.title ?? "没有在播放"));

    const transport: MenuItem[] = [
      { label: plays ? "暂停" : "播放", disabled: !any, onSelect: togglePlaying },
      { label: "上一个", disabled: !any, onSelect: () => stepPlaying(-1) },
      { label: "下一个", disabled: !any, onSelect: () => stepPlaying(1) },
    ];
    Menu.setApplicationMenu([
      {
        label: "FluxPlay",
        submenu: [
          { role: "about", label: "关于 FluxPlay" },
          { type: "separator" },
          { label: "设置…", shortcut: "mod+,", onSelect: () => go("settings") },
          { type: "separator" },
          { role: "hide", label: "隐藏 FluxPlay" },
          { role: "hideOthers", label: "隐藏其他" },
          { role: "showAll", label: "全部显示" },
          { type: "separator" },
          { role: "quit", label: "退出 FluxPlay" },
        ],
      },
      {
        label: "文件",
        submenu: [
          { label: "打开视频…", shortcut: "mod+o", onSelect: () => void chooseFiles() },
          { label: "添加文件夹…", shortcut: "mod+shift+o", onSelect: () => void chooseFolder() },
        ],
      },
      {
        label: "编辑",
        submenu: [
          { role: "undo", label: "撤销" },
          { role: "redo", label: "重做" },
          { type: "separator" },
          { role: "cut", label: "剪切" },
          { role: "copy", label: "拷贝" },
          { role: "paste", label: "粘贴" },
          { role: "selectAll", label: "全选" },
        ],
      },
      {
        label: "前往",
        submenu: [
          ...GO_TO.map((s): MenuItem => ({ label: SCREEN_TITLES[s], onSelect: () => go(s) })),
          { type: "separator" },
          { label: "历史", onSelect: () => go("history") },
          { label: "收藏", onSelect: () => go("favorites") },
          { label: "下载", onSelect: () => go("downloads") },
        ],
      },
      { label: "播放", submenu: transport },
      {
        label: "窗口",
        submenu: [
          { role: "minimize", label: "最小化" },
          { label: "静音并收起（老板键）", onSelect: hideNow },
          { type: "separator" },
          { label: "快捷键", onSelect: () => shortcutsOpen.set(true) },
        ],
      },
    ]);
    Menu.setDockMenu(transport);
    Tray.set({
      icon: trayIcon,
      tooltip: "FluxPlay",
      menu: [
        { label: title.length > 24 ? `${title.slice(0, 24)}…` : title, disabled: true },
        ...transport,
        { type: "separator" },
        ...rescue,
        { role: "quit", label: "退出 FluxPlay" },
      ],
    });
  });
}
