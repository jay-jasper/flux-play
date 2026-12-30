import { Text, View } from "nsh";
import { Button } from "nsh/base";
import { bridge } from "../bridge/engine";
import { miniAudio } from "../stores/appStore";

export function MiniAudioBar() {
  const track = miniAudio();
  if (!track) {
    return <View />;
  }

  const toggle = () => {
    const nextPlaying = !track.playing;
    if (nextPlaying) {
      bridge.play("audio-bg");
    } else {
      bridge.pause("audio-bg");
    }
    miniAudio.set({ ...track, playing: nextPlaying });
  };

  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "space-between",
        paddingVertical: 8,
        paddingHorizontal: 14,
        borderTopWidth: 1,
      }}
      class="bg-card border-border"
    >
      <View style={{ gap: 2 }}>
        <Text class="text-foreground" style={{ fontSize: 13, fontWeight: "600" }}>
          {`后台听书：${track.title}`}
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
          {track.author}
        </Text>
      </View>
      <View style={{ flexDirection: "row", gap: 8 }}>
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
            bridge.pause("audio-bg");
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
