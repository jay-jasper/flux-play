import { signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { bridge, type LiveRoom } from "../bridge/engine";
import { VideoStage } from "../components/VideoStage";
import { liveGridLayout } from "../stores/appStore";

const LIVE_SUBS: { id: "huya" | "douyu" | "bilibili" | "douyin"; label: string }[] = [
  { id: "huya", label: "虎牙" },
  { id: "douyu", label: "斗鱼" },
  { id: "bilibili", label: "B 站直播" },
  { id: "douyin", label: "抖音直播" },
];

export function LiveGridMode() {
  const activeSub = signal<"huya" | "douyu" | "bilibili" | "douyin">("bilibili");
  const rooms = signal<LiveRoom[]>([]);
  const status = signal<string>("支持虎牙 / 斗鱼 / B 站 / 抖音四平台聚合与 1x1 / 1x2 / 2x2 多宫格");

  const loadRooms = (sub: "huya" | "douyu" | "bilibili" | "douyin") => {
    activeSub.set(sub);
    const res = bridge.fetchLiveRooms(sub);
    if (res.ok) {
      rooms.set(res.data);
      status.set(`已获取 ${sub} 直播间 ${res.data.length} 个`);
    } else {
      status.set(`获取直播间提示：${res.error}`);
    }
  };

  const cellCount = () => {
    const layout = liveGridLayout();
    if (layout === "2x2") return 4;
    if (layout === "1x2") return 2;
    return 1;
  };

  return (
    <View style={{ flex: 1, padding: 18, gap: 12 }}>
      <View style={{ gap: 4 }}>
        <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
          聚合直播 (MyLive)
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {status()}
        </Text>
      </View>

      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
        {(["1x1", "1x2", "2x2"] as const).map((layout) => (
          <Button
            selected={liveGridLayout() === layout}
            onPress={() => liveGridLayout.set(layout)}
            style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8 }}
            class="bg-secondary selected:bg-primary"
          >
            <Text class="text-foreground" style={{ fontSize: 12 }}>
              {`布局 ${layout}`}
            </Text>
          </Button>
        ))}
      </View>

      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
        {LIVE_SUBS.map((s) => (
          <Button
            selected={activeSub() === s.id}
            onPress={() => loadRooms(s.id)}
            style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
            class="bg-secondary selected:bg-primary"
          >
            <Text class="text-foreground" style={{ fontSize: 12 }}>
              {s.label}
            </Text>
          </Button>
        ))}
      </View>

      <View style={{ flex: 1, flexDirection: "row", flexWrap: "wrap", gap: 10 }}>
        {Array.from({ length: cellCount() }).map((_, idx) => {
          const room = rooms()[idx];
          return (
            <View style={{ flex: 1, minWidth: 260 }}>
              <VideoStage
                playerId={`live-cell-${idx}`}
                platformLabel={`直播窗口 #${idx + 1} · ${activeSub()}`}
                title={room ? `${room.title} (${room.streamer})` : `空闲槽位 #${idx + 1}`}
                streamUrl={room ? `room://${room.sub_platform}/${room.room_id}` : "点击上方平台拉取直播间"}
              />
            </View>
          );
        })}
      </View>
    </View>
  );
}
