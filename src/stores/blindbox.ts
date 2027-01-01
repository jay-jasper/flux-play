import { untracked } from "nsh";
import { api, message, type MediaItem } from "../bridge/engine";
import { openAnime } from "./anime";
import { go, say } from "./app";
import { COMIC } from "./comic";
import { BOOK } from "./ebook";
import { favorites, history } from "./library";
import { openVideo } from "./player";

/** Opens something at random from what the user kept or watched, else from what is popular. */
export async function spinBlindBox() {
  type Pick = { platform: string; id: string; title: string; open: () => void };
  const video = (it: MediaItem): Pick => ({ platform: it.platform, id: it.id, title: it.title, open: () => openVideo([it], 0) });
  const kept = (e: { platform: string; item_id: string; title: string; cover_url: string }): Pick =>
    e.platform === "bangumi"
      ? { platform: e.platform, id: e.item_id, title: e.title, open: () => (go("anime"), openAnime(e.item_id)) }
      : video({ id: e.item_id, platform: e.platform, title: e.title, author: "", author_id: "", cover_url: e.cover_url, duration_secs: 0, like_count: 0, comment_count: 0, tags: [], episode_count: null });
  // Novels, albums and live rooms are no videos, nor are the comics and books of this computer.
  const others = new Set(["mylive", "fanqie", "ximalaya", "podcast"]);
  const all = [...untracked(favorites).filter((f) => f.category === "video" || f.category === "drama").map(kept), ...untracked(history).slice(0, 30).map(kept)];
  const pool = all.filter((p, i) => !others.has(p.platform) && !p.id.startsWith(COMIC) && !p.id.startsWith(BOOK) && all.findIndex((o) => o.platform === p.platform && o.id === p.id) === i);
  if (pool.length === 0) {
    try {
      pool.push(...(await api.feed("bilibili", "", "", "")).items.map(video));
    } catch (e) {
      return say(`没有抽到：${message(e)}`);
    }
  }
  const pick = pool[Math.floor(Math.random() * pool.length)];
  if (!pick) return say("片库还是空的，先去收藏或看几个视频吧");
  say(`抽中：《${pick.title}》`);
  pick.open();
}
