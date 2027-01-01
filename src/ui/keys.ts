import { effect, keymap } from "nsh";
import { comicImages } from "../stores/comic";
import { shortcutsOpen } from "../stores/app";
import { stageOpen } from "../stores/live";
import { disguised } from "../stores/office";
import { item, pip } from "../stores/player";

/** The keys of a screen, which come before those of the app while nothing lies over it and nobody types. */
export function screenKeys(keys: () => Record<string, () => void>) {
  effect(() => {
    if ((item() && !pip()) || stageOpen() || comicImages().length > 0 || shortcutsOpen() || disguised()) return;
    const all = keys();
    if (Object.keys(all).length > 0) return keymap.bind(all, { when: "notEditing", overFocused: "pointer" });
  });
}
