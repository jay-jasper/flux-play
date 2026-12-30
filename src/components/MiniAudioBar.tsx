import { Text, View } from "nsh";
import { Button } from "nsh/base";
import { miniAudio, showToast } from "../stores/appStore";
import { glass } from "../styles/glass";
import { backgroundAudio } from "../utils/audioEngine";

export function MiniAudioBar() {
  const track = miniAudio();
  if (!track) {
    return <View />;
  }

  const toggle = () => {
    const nextPlaying = !track.playing;
    if (nextPlaying) {
      backgroundAudio.resume();
    } else {
      backgroundAudio.pause();
    }
    miniAudio.set({ ...track, playing: nextPlaying });
  };

  const cycleRate = () => {
    const rates = [1.0, 1.25, 1.5, 2.0];
    const nextRate = rates[(rates.indexOf(track.rate) + 1) % rates.length];
    backgroundAudio.setRate(nextRate);
    miniAudio.set({ ...track, rate: nextRate });
    showToast(`有声书倍速：${nextRate}x`);
  };

  const cycleSleep = () => {
    const presets = [0, 15, 30, 60];
    const nextSleep = presets[(presets.indexOf(track.sleepMinutes) + 1) % presets.length];
    miniAudio.set({ ...track, sleepMinutes: nextSleep });
    showToast(nextSleep > 0 ? `已设定时关闭：${nextSleep} 分钟` : "已关闭定时停止");
  };

  const g = glass();

  return (
    <View
      style={{
        minHeight: 56,
        marginTop: 8,
        borderRadius: 16,
        flexShrink: 0,
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "space-between",
        paddingVertical: 8,
        paddingHorizontal: 14,
        gap: 10,
        ...g.floatingDock,
      }}
    >
      <View style={{ flex: 1, minWidth: 160, gap: 2 }}>
        <Text class="text-foreground" style={{ fontSize: 12, fontWeight: "700" }}>
          {`后台听书：${track.title}`}
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
          {`${track.author} · ${track.rate}x${track.sleepMinutes > 0 ? ` · 定时 ${track.sleepMinutes}m` : ""}`}
        </Text>
      </View>
      <View style={{ flexDirection: "row", gap: 4, flexShrink: 0 }}>
        <Button
          onPress={cycleRate}
          style={{ paddingVertical: 4, paddingHorizontal: 7, borderRadius: 8, ...g.glassPill }}
        >
          <Text class="text-foreground" style={{ fontSize: 11 }}>
            {`${track.rate}x`}
          </Text>
        </Button>
        <Button
          onPress={cycleSleep}
          style={{ paddingVertical: 4, paddingHorizontal: 7, borderRadius: 8, ...g.glassPill }}
        >
          <Text class="text-foreground" style={{ fontSize: 11 }}>
            {track.sleepMinutes > 0 ? `${track.sleepMinutes}m` : "定时"}
          </Text>
        </Button>
        <Button
          onPress={toggle}
          style={{ paddingVertical: 4, paddingHorizontal: 8, borderRadius: 8, ...g.prismActive }}
        >
          <Text class="text-primary-foreground" style={{ fontSize: 11, fontWeight: "700" }}>
            {track.playing ? "暂停" : "继续"}
          </Text>
        </Button>
        <Button
          onPress={() => {
            backgroundAudio.stop();
            miniAudio.set(null);
          }}
          style={{ paddingVertical: 4, paddingHorizontal: 8, borderRadius: 8, ...g.glassPill }}
        >
          <Text class="text-foreground" style={{ fontSize: 11 }}>
            关闭
          </Text>
        </Button>
      </View>
    </View>
  );
}
