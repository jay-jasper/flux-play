import { signal, untracked } from "nsh";
import type { FilterGroup } from "../bridge/engine";

// A list's place is its platform and channel (or `search`), as `${platform}\n${channel}`.

const groups = signal<Record<string, FilterGroup[]>>({});
const picks = signal<Record<string, Record<string, string>>>({});
const asked = new Set<string>();

/** Finds a list's filters, once. */
export async function askFilters(at: string, load: () => Promise<FilterGroup[]>) {
  if (asked.has(at)) return;
  asked.add(at);
  try {
    const found = (await load()).filter((g) => g.options.length > 1);
    // None may come of a missing login: asked again the next time.
    if (found.length === 0) asked.delete(at);
    groups.update((all) => ({ ...all, [at]: found }));
  } catch {
    // The whole list still shows; coming back asks again.
    asked.delete(at);
  }
}

/** Forgets the filters of a platform whose content changed. */
export function forgetFilters(platform: string) {
  const keep = <T>(all: Record<string, T>) =>
    Object.fromEntries(Object.entries(all).filter(([at]) => !at.startsWith(`${platform}\n`)));
  for (const at of asked) if (at.startsWith(`${platform}\n`)) asked.delete(at);
  groups.update(keep);
  picks.update(keep);
}

export const groupsIn = (at: string) => groups()[at] ?? [];
export const picked = (at: string, group: FilterGroup) => picks()[at]?.[group.key] ?? group.options[0]!.id;
export const anyPicked = (at: string) => Object.keys(picks()[at] ?? {}).length > 0;

/** The choices as the engine takes them, the same for the same choices; empty for none. */
export function chosenIn(at: string): string {
  const all = Object.entries(picks()[at] ?? {}).sort(([a], [b]) => (a < b ? -1 : 1));
  return all.length > 0 ? JSON.stringify(Object.fromEntries(all)) : "";
}

export function pick(at: string, group: FilterGroup, id: string) {
  const { [group.key]: _, ...others } = untracked(picks)[at] ?? {};
  const now = id === group.options[0]!.id ? others : { ...others, [group.key]: id };
  picks.update((all) => ({ ...all, [at]: now }));
}

export function clearPicks(at: string) {
  picks.update((all) => ({ ...all, [at]: {} }));
}
