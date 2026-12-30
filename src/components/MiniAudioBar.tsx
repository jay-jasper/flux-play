import { Text, View } from "nsh";
import { Button } from "nsh/base";
import { miniAudio, showToast } from "../stores/appStore";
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

  return (
    <View
      style={{
        height: 52,
        flexShrink: 0,
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "space-between",
        paddingVertical: 6,
        paddingHorizontal: 14,
        borderTopWidth: 1,
        gap: 10,
      }}
      class="bg-card border-border"
    >
      <View style={{ flex: 1, gap: 2 }}>
        <Text class="text-foreground" style={{ fontSize: 13, fontWeight: "600" }}>
          {`后台听书：${track.title}`}
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
          {`${track.author} · ${track.rate}x${track.sleepMinutes > 0 ? ` · 定时 ${track.sleepMinutes}m` : ""}`}
        </Text>
      </View>
      <View style={{ flexDirection: "row", gap: 6 }}>
        <Button
          onPress={cycleRate}
          style={{ paddingVertical: 5, paddingHorizontal: 8, borderRadius: 6 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 11 }}>
            {`${track.rate}x`}
          </Text>
        </Button>
        <Button
          onPress={cycleSleep}
          style={{ paddingVertical: 5, paddingHorizontal: 8, borderRadius: 6 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 11 }}>
            {track.sleepMinutes > 0 ? `${track.sleepMinutes}m` : "定时"}
          </Text>
        </Button>
        <Button
          onPress={toggle}
          style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 6 }}
          class="bg-primary"
        >
          <Text class="text-primary-foreground" style={{ fontSize: 12 }}>
            {track.playing ? "暂停" : "继续"}
          </Text>
        </Button>
        <Button
          onPress={() => {
            backgroundAudio.stop();
            miniAudio.set(null);
          }}
          style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 6 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            关闭
          </Text>
        </Button>
      </View>
    </View>
  );
}
