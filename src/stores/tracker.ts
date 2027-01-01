import { signal, untracked } from "nsh";
import { api, message } from "../bridge/engine";
import { plainName } from "../utils/match";
import { save, saved, say } from "./app";

/** Notes watched episodes in the user's lists at AniList and Simkl. */

export const anilistToken = signal("");
export const simklToken = signal("");
/** Simkl answers only to an app the user registered there. */
export const simklClient = signal("");
export const trackerAutoSync = signal(true);
export const lastSyncNote = signal("");

export function restoreTracker() {
  anilistToken.set(saved("tracker_anilist_token"));
  simklToken.set(saved("tracker_simkl_token"));
  simklClient.set(saved("tracker_simkl_client"));
  trackerAutoSync.set(saved("tracker_auto_sync") !== "0");
}

export function saveTrackerConfig(aniList: string, simkl: string, client: string, auto: boolean) {
  anilistToken.set(aniList.trim());
  simklToken.set(simkl.trim());
  simklClient.set(client.trim());
  trackerAutoSync.set(auto);
  save("tracker_anilist_token", aniList.trim());
  save("tracker_simkl_token", simkl.trim());
  save("tracker_simkl_client", client.trim());
  save("tracker_auto_sync", auto ? "1" : "0");
  if (simkl.trim() && !client.trim()) return say("已保存。Simkl 还要填 Client ID 才会同步");
  say("追番同步设置已保存");
}

interface AniListMedia {
  id: number;
  title: { romaji: string | null; english: string | null; native: string | null };
  synonyms: string[];
  mediaListEntry: { progress: number; status: string } | null;
}

async function aniList<T>(query: string, variables: Record<string, unknown>): Promise<T> {
  const raw = await api.httpPostJson("https://graphql.anilist.co", JSON.stringify({ query, variables }), { Authorization: `Bearer ${untracked(anilistToken)}` });
  const { data, errors } = JSON.parse(raw) as { data: T | null; errors?: { message: string }[] };
  if (errors?.[0] || !data) throw new Error(errors?.[0]?.message ?? "没有回答");
  return data;
}

/** What became of it, in a word. */
async function toAniList(names: string[], episode: number): Promise<string> {
  const wanted = new Set(names.map(plainName));
  let media: AniListMedia | undefined;
  for (const name of names) {
    const { Page } = await aniList<{ Page: { media: AniListMedia[] } }>(
      "query ($s: String) { Page(perPage: 8) { media(search: $s, type: ANIME) { id title { romaji english native } synonyms mediaListEntry { progress status } } } }",
      { s: name },
    );
    // The nearest is not always the one: only one of this very name is.
    media = Page.media.find((m) => [m.title.native, m.title.romaji, m.title.english, ...m.synonyms].some((t) => t && wanted.has(plainName(t))));
    if (media) break;
  }
  if (!media) return "没有找到同名的番，没有记";
  const had = media.mediaListEntry;
  // Watched again, or further along elsewhere: what is there stays.
  if (had && (had.progress >= episode || had.status === "COMPLETED")) return `已经记到第 ${had.progress} 话`;
  const { SaveMediaListEntry: now } = await aniList<{ SaveMediaListEntry: { progress: number } | null }>(
    "mutation ($id: Int, $ep: Int) { SaveMediaListEntry(mediaId: $id, progress: $ep, status: CURRENT) { progress } }",
    { id: media.id, ep: episode },
  );
  if (now?.progress !== episode) throw new Error("没有记下来");
  return `已记到第 ${episode} 话`;
}

async function toSimkl(names: string[], episode: number): Promise<string> {
  const body = JSON.stringify({ shows: [{ title: names[0], seasons: [{ number: 1, episodes: [{ number: episode }] }] }] });
  const raw = await api.httpPostJson("https://api.simkl.com/sync/history", body, { Authorization: `Bearer ${untracked(simklToken)}`, "simkl-api-key": untracked(simklClient) });
  const { added, not_found } = JSON.parse(raw) as { added?: { episodes?: number }; not_found?: { shows?: unknown[]; episodes?: unknown[] } };
  if ((not_found?.shows?.length ?? 0) + (not_found?.episodes?.length ?? 0) > 0) return "没有找到同名的番，没有记";
  return (added?.episodes ?? 0) > 0 ? `已记下第 ${episode} 话` : "已经记过";
}

/** Episodes that are noted, and when one that failed may be tried again. */
const done = new Map<string, number>();
const AGAIN_MS = 10 * 60_000;

/** An episode of an anime was watched. `names` are all its titles, the original first. */
export async function scrobbleEpisode(names: string[], episode: number) {
  const all = [...new Set(names.map((n) => n.trim()).filter(Boolean))];
  if (all.length === 0 || episode <= 0 || !untracked(trackerAutoSync)) return;
  const lists: [string, () => Promise<string>][] = [];
  if (untracked(anilistToken)) lists.push(["AniList", () => toAniList(all, episode)]);
  if (untracked(simklToken) && untracked(simklClient)) lists.push(["Simkl", () => toSimkl(all, episode)]);
  const said: string[] = [];
  for (const [list, note] of lists) {
    const key = `${list}#${all[0]}#${episode}`;
    if ((done.get(key) ?? 0) > Date.now()) continue;
    done.set(key, Infinity);
    try {
      said.push(`${list} ${await note()}`);
    } catch (e) {
      done.set(key, Date.now() + AGAIN_MS);
      said.push(`${list} 没有同步：${message(e)}`);
    }
  }
  if (said.length === 0) return;
  lastSyncNote.set(`${all.at(-1)} 第 ${episode} 话：${said.join("；")}`);
  say(said.join("；"));
}
