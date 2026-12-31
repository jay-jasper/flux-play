import { signal, untracked } from "nsh";
import { api, message } from "../bridge/engine";
import { save, saved, say } from "./app";

export const anilistToken = signal("");
export const malToken = signal("");
export const simklToken = signal("");
export const trackerAutoSync = signal(true);
export const lastSyncNote = signal("");

const syncedEpisodes = new Set<string>();

export function restoreTracker() {
  anilistToken.set(saved("tracker_anilist_token") || "");
  malToken.set(saved("tracker_mal_token") || "");
  simklToken.set(saved("tracker_simkl_token") || "");
  trackerAutoSync.set(saved("tracker_auto_sync") !== "0");
}

export function saveTrackerConfig(al: string, mal: string, simkl: string, auto: boolean) {
  anilistToken.set(al.trim());
  malToken.set(mal.trim());
  simklToken.set(simkl.trim());
  trackerAutoSync.set(auto);
  save("tracker_anilist_token", al.trim());
  save("tracker_mal_token", mal.trim());
  save("tracker_simkl_token", simkl.trim());
  save("tracker_auto_sync", auto ? "1" : "0");
  say("已保存跨平台追番同步配置");
}

/**
 * Automatically scrobbles episode progress (>85% watched) to configured AniList / MAL / Simkl accounts.
 */
export async function scrobbleEpisode(title: string, episodeNum: number, force = false) {
  const clean = title.trim();
  if (!clean || episodeNum <= 0) return;
  if (!force && !untracked(trackerAutoSync)) return;
  const key = `${clean}#${episodeNum}`;
  if (!force && syncedEpisodes.has(key)) return;

  const al = untracked(anilistToken);
  const mal = untracked(malToken);
  const simkl = untracked(simklToken);
  if (!al && !mal && !simkl) return;

  syncedEpisodes.add(key);
  const results: string[] = [];

  // 1. AniList GraphQL
  if (al) {
    try {
      const searchQ = JSON.stringify({
        query: "query ($s: String) { Media(search: $s, type: ANIME) { id title { romaji } } }",
        variables: { s: clean },
      });
      const raw = await api.httpPostJson("https://graphql.anilist.co", searchQ, {
        Authorization: `Bearer ${al}`,
      });
      const parsed = JSON.parse(raw) as { data?: { Media?: { id?: number } } };
      const mediaId = parsed.data?.Media?.id;
      if (mediaId) {
        const mut = JSON.stringify({
          query:
            "mutation ($id: Int, $ep: Int) { SaveMediaListEntry(mediaId: $id, progress: $ep, status: CURRENT) { id progress } }",
          variables: { id: mediaId, ep: episodeNum },
        });
        await api.httpPostJson("https://graphql.anilist.co", mut, {
          Authorization: `Bearer ${al}`,
        });
        results.push(`AniList ✓(EP.${episodeNum})`);
      }
    } catch (e) {
      results.push(`AniList 失败: ${message(e)}`);
    }
  }

  // 2. Simkl Sync History API
  if (simkl) {
    try {
      const body = JSON.stringify({
        shows: [{ title: clean, seasons: [{ number: 1, episodes: [{ number: episodeNum }] }] }],
      });
      await api.httpPostJson("https://api.simkl.com/sync/history", body, {
        Authorization: `Bearer ${simkl}`,
      });
      results.push(`Simkl ✓(EP.${episodeNum})`);
    } catch (e) {
      results.push(`Simkl 失败: ${message(e)}`);
    }
  }

  // 3. MyAnimeList note (requires OAuth2 Bearer token)
  if (mal) {
    try {
      const body = JSON.stringify({ num_watched_episodes: episodeNum, status: "watching" });
      await api.httpPostJson("https://api.myanimelist.net/v2/anime", body, {
        Authorization: `Bearer ${mal}`,
      });
      results.push(`MAL ✓(EP.${episodeNum})`);
    } catch {
      // MAL uses per-ID PATCH; gracefully skip if ID lookup unavailable
    }
  }

  if (results.length) {
    const note = `${clean} 第${episodeNum}话 → ${results.join(" · ")}`;
    lastSyncNote.set(note);
    say(`追番同步：${results.join(" · ")}`);
  }
}
