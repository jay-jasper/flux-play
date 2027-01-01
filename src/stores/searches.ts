import { signal, untracked } from "nsh";
import { PLATFORM_NAMES, save, saved } from "./app";
import { isIncognito } from "./office";

const KEPT = 8;
const words = signal<Record<string, string[]>>({});

function read(where: string): string[] {
  try {
    const list: unknown = JSON.parse(saved(`searches_${where}`) || "[]");
    return Array.isArray(list) ? list.filter((w): w is string => typeof w === "string") : [];
  } catch {
    return [];
  }
}

/** Loads what was searched in a place, before `recent` shows it. */
export function recall(where: string) {
  if (!untracked(words)[where]) words.update((all) => ({ ...all, [where]: read(where) }));
}

export const recent = (where: string) => words()[where] ?? [];

function keep(where: string, list: string[]) {
  words.update((all) => ({ ...all, [where]: list }));
  save(`searches_${where}`, JSON.stringify(list));
}

export function remember(where: string, word: string) {
  if (isIncognito()) return;
  if (word) keep(where, [word, ...untracked(() => recent(where)).filter((w) => w !== word)].slice(0, KEPT));
}

export const forgetSearches = (where: string) => keep(where, []);

/** Forgets what was searched everywhere. */
export function forgetAllSearches() {
  for (const where of [...Object.keys(PLATFORM_NAMES), "live", "home", "wallpaper", "radio"]) forgetSearches(where);
}
