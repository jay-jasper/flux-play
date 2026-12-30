import { signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { NativeVideoView } from "fluxplay-native";
import { bridge } from "../bridge/engine";
import { globalRate, globalScaleMode } from "../stores/appStore";

const SCALE_PRESETS = ["fit", "fill", "110%", "125%", "150%", "16:9", "9:16"];
const RATE_PRESETS = [0.75, 1.0, 1.25, 1.5, 2.0];

export function VideoStage(props: {
  playerId: string;
  platformLabel: string;
  title: string;
  streamUrl: string;
}) {
  const playing = signal(true);

  const togglePlay = () => {
    const next = !playing();
    playing.set(next);
    if (next) {
      bridge.play(props.playerId);
    } else {
      bridge.pause(props.playerId);
    }
  };

  const cycleScale = () => {
    const idx = SCALE_PRESETS.indexOf(globalScaleMode());
    const next = SCALE_PRESETS[(idx + 1) % SCALE_PRESETS.length];
    globalScaleMode.set(next);
    bridge.setScaleMode(props.playerId, next);
  };

  const cycleRate = () => {
    const idx = RATE_PRESETS.indexOf(globalRate());
    const next = RATE_PRESETS[(idx + 1) % RATE_PRESETS.length];
    globalRate.set(next);
    bridge.setRate(props.playerId, next);
  };

  return (
    <View style={{ flex: 1, gap: 10 }}>
      <NativeVideoView
        playerId={props.playerId}
        platformLabel={props.platformLabel}
        title={props.title}
        streamUrl={props.streamUrl}
        statusLabel={playing() ? "硬解播放中 · 零写盘" : "已暂停"}
        onTogglePlay={togglePlay}
      />
      <View style={{ flexDirection: "row", gap: 8, alignItems: "center" }}>
        <Button
          onPress={togglePlay}
          style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
          class="bg-primary"
        >
          <Text class="text-primary-foreground" style={{ fontSize: 12 }}>
            {playing() ? "暂停" : "播放"}
          </Text>
        </Button>
        <Button
          onPress={cycleRate}
          style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            {`倍速 ${globalRate()}x`}
          </Text>
        </Button>
        <Button
          onPress={cycleScale}
          style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            {`画幅 ${globalScaleMode()}`}
          </Text>
        </Button>
      </View>
    </View>
  );
}
