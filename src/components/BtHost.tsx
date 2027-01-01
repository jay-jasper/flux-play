import { Text, View, cleanup, effect, signal } from "nsh";
import { api, type TorrentStats } from "../bridge/engine";
import * as bt from "../stores/bt";
import * as player from "../stores/player";
import { glass } from "../ui/glass";
import { LIGHTS, TextButton } from "../ui/kit";
import { bytes } from "../utils/format";

const speed = (mb: number) => `${mb >= 10 ? mb.toFixed(0) : mb.toFixed(1)} MB/s`;

/** What the user is told of a torrent that plays. */
export function toldOf(s: TorrentStats): string {
  const done = s.total_bytes > 0 ? Math.floor((s.progress_bytes / s.total_bytes) * 100) : 0;
  return [`BT · ${s.peers > 0 ? `已连 ${s.peers} 人` : "正在找人连接"}`, `下载 ${speed(s.speed_mbps)}`, `上传 ${speed(s.upload_mbps)}`, `已缓冲 ${done}%`, `占用磁盘 ${bytes(s.disk_bytes)}`].join(" · ");
}

/** How a torrent comes along: always while the video waits, else with the controls. */
function Status() {
  const stats = signal<TorrentStats | null>(null);
  const session = () => bt.opening() || (bt.isBt(player.playable()) ? player.playable()!.session_id : "");
  effect(() => {
    const id = session();
    const ask = () => {
      try {
        stats.set(id ? api.torrentStats(id) : null);
      } catch {
        stats.set(null);
      }
    };
    const first = setTimeout(ask, 0);
    const timer = id ? setInterval(ask, 1000) : undefined;
    cleanup(() => {
      clearTimeout(first);
      clearInterval(timer);
    });
  });
  // Until it is known what is in a torrent there is nothing to count.
  const looks = () => !player.playable() && player.buffering() && bt.isTorrent(player.episodeId());
  const text = () => (stats() ? toldOf(stats()!) : looks() ? "BT · 正在找有这个视频的人" : "");
  const shown = () => player.item() !== null && !player.pip() && !player.problem() && text() !== "" && (player.chrome() || player.waiting());
  return (
    <View style={{ position: "absolute", top: 68, left: LIGHTS, right: 24, alignItems: "flex-start", pointerEvents: "none" }}>
      {() =>
        shown() ? (
          <View testID="bt-status" style={{ ...glass("video"), borderRadius: 14, paddingHorizontal: 12, paddingVertical: 6 }}>
            <Text class="tabular-nums" style={{ color: "#fff", fontSize: 12, lineHeight: 18 }}>{text()}</Text>
          </View>
        ) : null
      }
    </View>
  );
}

const TOLD = [
  "这个片源走 BT：视频不是从网站下载，而是从其他正在下载或分享它的人那里一段段取来。",
  "播放时，已经下到的部分也会上传给别人，最多每秒 256 KB；和你连接的人能看到你的 IP 地址。关掉视频就停止上传。",
  "只下载你要看的那个文件，放在临时文件夹里，关掉视频后删除。",
];

/** Asked once, before the first torrent. */
function Consent() {
  return (
    <View style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, alignItems: "center", justifyContent: "center", backgroundColor: "rgba(3,8,18,0.6)" }}>
      <View testID="bt-consent" style={{ ...glass("sheet"), borderRadius: 24, padding: 24, gap: 12, width: 460, maxWidth: "92%" }}>
        <Text class="text-[16px] font-semibold text-foreground">用 BT 播放？</Text>
        {TOLD.map((t) => <Text class="text-[13px] text-muted-foreground" style={{ lineHeight: 21 }}>{t}</Text>)}
        <Text class="text-[13px] text-muted-foreground" style={{ lineHeight: 21 }}>只问这一次。请只用它看你有权观看的内容。</Text>
        <View class="flex-row justify-end" style={{ gap: 8, marginTop: 4 }}>
          <TextButton label="不用 BT" onPress={() => bt.answerBt(false)} />
          <TextButton kind="primary" label="同意并继续" onPress={() => bt.answerBt(true)} />
        </View>
      </View>
    </View>
  );
}

/** Over the player: what there is to know and to ask about BitTorrent. */
export function BtHost() {
  return (
    <>
      <Status />
      {() => (bt.asking() ? <Consent /> : null)}
    </>
  );
}
