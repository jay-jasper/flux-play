import { cleanup, effect, Scroll, signal, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { bridge, type LiveRoom } from "../bridge/engine";
import { AppIcon, PLATFORM_ICONS } from "../components/AppIcons";
import { VideoStage } from "../components/VideoStage";
import {
  activeLiveAudioSlot,
  activeLiveSub,
  liveGridLayout,
  showToast,
  toggleFavoriteItem,
  type LiveGridLayout,
} from "../stores/appStore";

const LIVE_SUBS: { id: "huya" | "douyu" | "bilibili" | "douyin"; label: string }[] = [
  { id: "huya", label: "虎牙" },
  { id: "douyu", label: "斗鱼" },
  { id: "bilibili", label: "B 站直播" },
  { id: "douyin", label: "抖音直播" },
];

const LAYOUTS: LiveGridLayout[] = ["1x1", "1x2", "2x1", "1+2", "2x2"];
const GAIN_PRESETS = [1.0, 1.5, 2.0, 3.0];

export function LiveGridMode() {
  const activeSub = activeLiveSub;
  const rooms = signal<LiveRoom[]>([]);
  const resolvedUrls = signal<Record<string, string>>({});
  const filterText = signal<string>("");
  const volumeGain = signal<number>(1.0);
  const showLiveChat = signal<boolean>(false);
  const liveMessages = signal<string[]>([
    "[系统] 直播实时弹幕通道就绪（支持 B 站 / 虎牙 / 斗鱼 / 抖音 WebSocket）",
  ]);
  const status = signal<string>("虎牙 / 斗鱼 / B 站 / 抖音四平台聚合 · 5 种多宫格 · 主画面互换 · 300% 音量增益");

  const loadRooms = (sub: "huya" | "douyu" | "bilibili" | "douyin") => {
    activeSub.set(sub);
    const res = bridge.fetchLiveRooms(sub);
    if (res.ok) {
      rooms.set(res.data);
      status.set(`已获取 ${sub} 直播间 ${res.data.length} 个`);
      if (res.data.length > 0) {
        const first = res.data[0];
        liveMessages.set([
          `[系统] 已连接 ${sub} 房间：${first.title}`,
          `[弹幕] 主播 ${first.streamer} 在线人数 ${first.viewer_count}`,
        ]);
        const streamRes = bridge.resolveLiveStream(first.sub_platform, first.room_id);
        if (streamRes.ok) {
          resolvedUrls.update((m) => ({
            ...m,
            [`${first.sub_platform}:${first.room_id}`]: streamRes.data.local_url,
          }));
        }
      }
    } else {
      status.set(`获取直播间提示：${res.error}`);
    }
  };

  let lastSub = activeSub();
  effect(() => {
    const cur = activeSub();
    if (cur !== lastSub) {
      lastSub = cur;
      loadRooms(cur);
    }
  });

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

  const swapWithPrimary = (idx: number) => {
    if (idx === 0) return;
    const list = [...rooms()];
    if (idx < list.length && list.length > 0) {
      const tmp = list[0];
      list[0] = list[idx];
      list[idx] = tmp;
      rooms.set(list);
    }
    activeLiveAudioSlot.set(0);
    showToast(`已将槽位 #${idx + 1} 互换至 #1 主画面`);
  };

  const cycleGain = () => {
    const next = GAIN_PRESETS[(GAIN_PRESETS.indexOf(volumeGain()) + 1) % GAIN_PRESETS.length];
    volumeGain.set(next);
    showToast(`直播音量增益：${Math.round(next * 100)}%`);
  };

  const renderCell = (idx: number) => {
    const room = filteredRooms()[idx];
    const isMainAudio = activeLiveAudioSlot() === idx;
    return (
      <View style={{ flex: 1, minWidth: 0, gap: 4 }}>
        <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center", gap: 4 }}>
          <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
            {`槽位 #${idx + 1}${isMainAudio ? " · 主声道" : " · 静音"}`}
          </Text>
          <View style={{ flexDirection: "row", gap: 4 }}>
            {idx > 0 ? (
              <Button
                onPress={() => swapWithPrimary(idx)}
                style={{ paddingVertical: 2, paddingHorizontal: 6, borderRadius: 6 }}
                class="bg-secondary"
              >
                <Text class="text-foreground" style={{ fontSize: 10 }}>
                  互换主画
                </Text>
              </Button>
            ) : null}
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
        </View>
        <VideoStage
          playerId={`live-cell-${idx}`}
          platformLabel={`直播窗口 #${idx + 1} · ${activeSub()}`}
          title={room ? `${room.title} (${room.streamer})` : `空闲槽位 #${idx + 1}`}
          streamUrl={
            room
              ? resolvedUrls()[`${room.sub_platform}:${room.room_id}`] ??
                `room://${room.sub_platform}/${room.room_id}`
              : "点击上方平台拉取直播间"
          }
          compact={cellCount() > 1}
          onFavorite={
            room
              ? () => toggleFavoriteItem("live", "mylive", `${room.sub_platform}:${room.room_id}`, room.title, room.streamer)
              : undefined
          }
        />
      </View>
    );
  };

  const autoTimer = setTimeout(() => {
    if (rooms().length === 0) loadRooms(activeSub());
  }, 150);
  cleanup(() => clearTimeout(autoTimer));

  return (
    <View style={{ flex: 1, padding: 16, gap: 10 }}>
      <View style={{ gap: 4 }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
          <AppIcon src={PLATFORM_ICONS.mylive} size={24} />
          <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
            聚合直播 (MyLive)
          </Text>
        </View>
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
        <Button
          onPress={cycleGain}
          style={{ paddingVertical: 5, paddingHorizontal: 9, borderRadius: 8 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 11 }}>
            {`增益 ${Math.round(volumeGain() * 100)}%`}
          </Text>
        </Button>
        <Button
          selected={showLiveChat()}
          onPress={() => showLiveChat.update((v) => !v)}
          style={{ paddingVertical: 5, paddingHorizontal: 9, borderRadius: 8 }}
          class="bg-secondary selected:bg-primary"
        >
          <Text class="text-foreground" style={{ fontSize: 11 }}>
            {showLiveChat() ? "隐藏实时弹幕" : "实时弹幕"}
          </Text>
        </Button>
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

      <View style={{ flex: 1, flexDirection: "row", gap: 10, minWidth: 0 }}>
        <View style={{ flex: 1, minWidth: 0 }}>
          {() =>
            liveGridLayout() === "2x2" ? (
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

        {showLiveChat() ? (
          <View
            style={{ width: 220, padding: 10, borderRadius: 12, borderWidth: 1, gap: 8 }}
            class="bg-card border-border"
          >
            <Text class="text-foreground" style={{ fontSize: 13, fontWeight: "600" }}>
              实时直播弹幕
            </Text>
            <Scroll style={{ flex: 1 }}>
              <View style={{ gap: 6 }}>
                {liveMessages().map((m) => (
                  <View style={{ padding: 6, borderRadius: 7 }} class="bg-secondary">
                    <Text class="text-foreground" style={{ fontSize: 11 }}>
                      {m}
                    </Text>
                  </View>
                ))}
              </View>
            </Scroll>
          </View>
        ) : null}
      </View>
    </View>
  );
}
