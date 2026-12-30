import { Scroll, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { bridge, type AudioAlbum } from "../bridge/engine";
import { miniAudio } from "../stores/appStore";

export function AudioMode() {
  const albums = signal<AudioAlbum[]>([]);
  const status = signal<string>("喜马拉雅有声书与播客 · 支持文稿抽屉与跨模式常驻迷你播放条");

  const loadAlbums = () => {
    const res = bridge.audioDiscover();
    if (res.ok) {
      albums.set(res.data);
      status.set(`已加载 ${res.data.length} 张有声专辑`);
    } else {
      status.set(`专辑提示：${res.error}`);
    }
  };

  const startDemoMiniBar = () => {
    miniAudio.set({
      title: "喜马拉雅有声书 · 后台常驻通道",
      author: "FluxPlay 独立音频引擎",
      playing: true,
      url: "audio://ximalaya/background",
    });
    bridge.loadPlayer("audio-bg", "audio://ximalaya/background");
  };

  return (
    <View style={{ flex: 1, padding: 18, gap: 12 }}>
      <View style={{ gap: 4 }}>
        <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
          喜马拉雅 (MyXimalaya)
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {status()}
        </Text>
      </View>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
        <Button
          onPress={startDemoMiniBar}
          style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            开启后台迷你条
          </Text>
        </Button>
        <Button
          onPress={loadAlbums}
          style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
          class="bg-primary"
        >
          <Text class="text-primary-foreground" style={{ fontSize: 12 }}>
            刷新有声书
          </Text>
        </Button>
      </View>

      <Scroll style={{ flex: 1 }}>
        <View style={{ gap: 10 }}>
          {albums().map((a) => (
            <Button
              onPress={() =>
                miniAudio.set({
                  title: a.title,
                  author: a.author,
                  playing: true,
                  url: `audio://ximalaya/${a.id}`,
                })
              }
              style={{ padding: 14, borderRadius: 10, alignItems: "flex-start" }}
              class="bg-card"
            >
              <View style={{ gap: 2 }}>
                <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "600" }}>
                  {a.title}
                </Text>
                <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                  {`${a.author} · ${a.track_count} 集`}
                </Text>
              </View>
            </Button>
          ))}
        </View>
      </Scroll>
    </View>
  );
}
