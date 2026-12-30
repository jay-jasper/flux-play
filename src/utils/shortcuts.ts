import { keymap } from "nsh";
import {
  activateGroup,
  commandPaletteOpen,
  cycleScaleGlobal,
  danmakuEnabled,
  drawerOpen,
  platformSwitcherOpen,
  shortcutsOpen,
  showToast,
  stepFeedItem,
  toggleMuteGlobal,
  togglePlayGlobal,
  toggleTheaterMode,
} from "../stores/appStore";

let installed = false;

export function registerGlobalShortcuts() {
  if (installed) return;
  installed = true;

  try {
    keymap.bind(
      {
        "mod+1": () => activateGroup(1),
        "mod+2": () => activateGroup(2),
        "mod+3": () => activateGroup(3),
        "mod+4": () => activateGroup(4),
        "mod+5": () => activateGroup(5),
        "mod+6": () => activateGroup(6),
        "mod+p": () => platformSwitcherOpen.update((v) => !v),
        "mod+k": () => commandPaletteOpen.update((v) => !v),
        "mod+/": () => shortcutsOpen.update((v) => !v),
      },
      { when: "always" },
    );

    keymap.bind(
      {
        space: () => togglePlayGlobal(),
        up: () => stepFeedItem("prev"),
        down: () => stepFeedItem("next"),
        m: () => toggleMuteGlobal(),
        t: () => toggleTheaterMode(),
        s: () => cycleScaleGlobal(),
        d: () => {
          const next = !danmakuEnabled();
          danmakuEnabled.set(next);
          showToast(next ? "弹幕已开启" : "弹幕已关闭");
        },
        c: () => {
          const next = !drawerOpen();
          drawerOpen.set(next);
          showToast(next ? "侧边抽屉已展开" : "侧边抽屉已收起");
        },
      },
      { when: "notEditing" },
    );
  } catch {
    // Headless or restricted test environments may omit certain OS keybindings.
  }
}
