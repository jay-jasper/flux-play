import { signal, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { bridge, type LiveRoom } from "../bridge/engine";
import { VideoStage } from "../components/VideoStage";
import {
  activeLiveAudioSlot,
  liveGridLayout,
  showToast,
  type LiveGridLayout,
} from "../stores/appStore";

const LIVE_SUBS: { id: "huya" | "douyu" | "bilibili" | "douyin"; label: string }[] = [
  { id: "huya", label: "虎牙" },
  { id: "douyu", label: "斗鱼" },
  { id: "bilibili", label: "B 站直播" },
  { id: "douyin", label: "抖音直播" },
];

const LAYOUTS: LiveGridLayout[] = ["1x1", "1x2", "2x1", "1+2", "2x2"];

export function LiveGridMode() {
  const activeSub = signal<"huya" | "douyu" | "bilibili" | "douyin">("bilibili");
  const rooms = signal<LiveRoom[]>([]);
  const filterText = signal<string>("");
  const status = signal<string>("支持虎牙 / 斗鱼 / B 站 / 抖音四平台聚合 · 5 种多宫格 · 一键切换主声道");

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
    if (layout === "1+2") return 3;
    if (layout === "1x2" || layout === "2x1") return 2;
    return 1;
  };

  const filteredRooms = () => {
    const q = filterText().trim().toLowerCase();
    if (!q) return rooms();
    return rooms().filter(
      (r) => r.title.toLowerCase().includes(q) || r.streamer.toLowerCase().includes(q),
    );
  };

  const renderCell = (idx: number) => {
    const room = filteredRooms()[idx];
    const isMainAudio = activeLiveAudioSlot() === idx;
    return (
      <View style={{ flex: 1, minWidth: 0, gap: 4 }}>
        <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
          <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
            {`槽位 #${idx + 1}${isMainAudio ? " · 主声道" : " · 静音"}`}
          </Text>
          <Button
            selected={isMainAudio}
            onPress={() => {
              activeLiveAudioSlot.set(idx);
              showToast(`已将槽位 #${idx + 1} 设为主声道`);
            }}
            style={{ paddingVertical: 2, paddingHorizontal: 6, borderRadius: 6 }}
            class="bg-secondary selected:bg-primary"
          >
            <Text class="text-foreground" style={{ fontSize: 10 }}>
              {isMainAudio ? "主声道" : "设为主声道"}
            </Text>
          </Button>
        </View>
        <VideoStage
          playerId={`live-cell-${idx}`}
          platformLabel={`直播窗口 #${idx + 1} · ${activeSub()}`}
          title={room ? `${room.title} (${room.streamer})` : `空闲槽位 #${idx + 1}`}
          streamUrl={room ? `room://${room.sub_platform}/${room.room_id}` : "点击上方平台拉取直播间"}
          compact={cellCount() > 1}
        />
      </View>
    );
  };

  return (
    <View style={{ flex: 1, padding: 16, gap: 10 }}>
      <View style={{ gap: 4 }}>
        <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
          聚合直播 (MyLive)
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {status()}
        </Text>
      </View>

      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6, alignItems: "center" }}>
        {LAYOUTS.map((layout) => (
          <Button
            selected={liveGridLayout() === layout}
            onPress={() => {
              liveGridLayout.set(layout);
              showToast(`直播宫格切换为 ${layout}`);
            }}
            style={{ paddingVertical: 5, paddingHorizontal: 9, borderRadius: 8 }}
            class="bg-secondary selected:bg-primary"
          >
            <Text class="text-foreground" style={{ fontSize: 11 }}>
              {`布局 ${layout}`}
            </Text>
          </Button>
        ))}
      </View>

      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6, alignItems: "center" }}>
        {LIVE_SUBS.map((s) => (
          <Button
            selected={activeSub() === s.id}
            onPress={() => loadRooms(s.id)}
            style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 8 }}
            class="bg-secondary selected:bg-primary"
          >
            <Text class="text-foreground" style={{ fontSize: 11 }}>
              {s.label}
            </Text>
          </Button>
        ))}
        <View style={{ flex: 1, minWidth: 140 }}>
          <Input
            value={filterText()}
            placeholder="筛选主播或房间标题..."
            onChange={(e) => filterText.set(e.value)}
            style={{
              paddingVertical: 5,
              paddingHorizontal: 10,
              borderRadius: 8,
              borderWidth: 1,
              fontSize: 12,
            }}
            class="bg-input border-border text-foreground"
          />
        </View>
      </View>

      {liveGridLayout() === "2x2" ? (
        <View style={{ flex: 1, gap: 8 }}>
          <View style={{ flex: 1, flexDirection: "row", gap: 8 }}>
            {renderCell(0)}
            {renderCell(1)}
          </View>
          <View style={{ flex: 1, flexDirection: "row", gap: 8 }}>
            {renderCell(2)}
            {renderCell(3)}
          </View>
        </View>
      ) : liveGridLayout() === "1+2" ? (
        <View style={{ flex: 1, flexDirection: "row", gap: 8 }}>
          <View style={{ flex: 2, minWidth: 0 }}>{renderCell(0)}</View>
          <View style={{ flex: 1, minWidth: 0, gap: 8 }}>
            {renderCell(1)}
            {renderCell(2)}
          </View>
        </View>
      ) : (
        <View
          style={{
            flex: 1,
            flexDirection: liveGridLayout() === "2x1" ? "column" : "row",
            gap: 8,
          }}
        >
          {Array.from({ length: cellCount() }).map((_, idx) => renderCell(idx))}
        </View>
      )}
    </View>
  );
}
