import { View, WebView, signal } from "nsh";
import type { MediaItem } from "../bridge/engine";
import { signedIn } from "../stores/accounts";
import { openVideo } from "../stores/player";
import { Failure, roomLeft, roomRight, underHeader } from "../ui/kit";
import { PAGE_SEARCH, SAFARI, TIKTOK_SEARCH, linkScript } from "../web/video";

/** The search page of a platform, for those that let nothing else search; its videos open in the app's player. */
export function PageSearch(p: { platform: string; words: string }) {
  const search = () => (p.platform === "tiktok" && signedIn("tiktok") ? TIKTOK_SEARCH : PAGE_SEARCH[p.platform]!);

  const problem = signal("");

  function hear(data: string) {
    let found: { id?: string; title?: string; cover?: string };
    try {
      found = JSON.parse(data) as typeof found;
    } catch {
      return;
    }
    if (!found.id) return;
    const it: MediaItem = {
      id: found.id,
      platform: p.platform,
      title: found.title || p.words,
      author: "",
      author_id: "",
      cover_url: found.cover?.startsWith("https:") ? found.cover : "",
      duration_secs: 0,
      like_count: 0,
      comment_count: 0,
      tags: [],
      episode_count: null,
    };
    openVideo([it], 0);
  }

  return (
    <View
      class="border border-border"
      style={{ position: "absolute", top: underHeader(), left: roomLeft(), right: roomRight(), bottom: 16, borderRadius: 24, overflow: "hidden", backgroundColor: problem() ? undefined : "#fff" }}
    >
      {problem() ? <Failure web title="网页没能打开" error={problem()} platform={p.platform} onRetry={() => problem.set("")} /> : <WebView
        src={search().url(p.words)}
        userAgent={SAFARI}
        injectedJavaScript={linkScript(search().link)}
        onMessage={(e) => hear(e.data)}
        onError={(e) => problem.set(e.message || "网页没能打开")}
        style={{ flex: 1 }}
      />}
    </View>
  );
}
