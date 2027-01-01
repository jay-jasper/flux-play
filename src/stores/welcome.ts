import { signal, untracked } from "nsh";
import { save, saved, type Screen } from "./app";
import { setHiddenModules } from "./prefs";

/** The first start asks once which platforms the rail should hold. */
const ASKED = "places_asked";

/** What may be chosen: what is the user's own always stays. */
export const CHOICES: Screen[] = ["douyin", "bilibili", "youtube", "tiktok", "renren", "hongguo", "anime", "novel", "audio", "podcast", "live"];

export const welcoming = signal(false);
export const chosen = signal<Screen[]>([]);

/** Someone who was anywhere in the app before is not new. */
export function restoreWelcome() {
  welcoming.set(!saved(ASKED) && !saved("screen") && !saved("rail_hidden_modules"));
}

export const choose = (s: Screen) => chosen.update((all) => (all.includes(s) ? all.filter((o) => o !== s) : [...all, s]));

/** With none chosen all are shown. */
export function endWelcome(all = false) {
  const mine = all ? [] : untracked(chosen);
  if (mine.length > 0) setHiddenModules(CHOICES.filter((c) => !mine.includes(c)));
  save(ASKED, "1");
  welcoming.set(false);
  chosen.set([]);
}
