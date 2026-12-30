import { Scroll, signal, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { bridge, type AudioAlbum } from "../bridge/engine";
import { miniAudio, showToast } from "../stores/appStore";

export function AudioMode() {
  const albums = signal<AudioAlbum[]>([]);
  const query = signal<string>("");
  const transcriptOpen = signal<boolean>(false);
  const status = signal<string>("喜马拉雅有声书与播客 · 文稿抽屉 · 跨模式常驻迷你播放条");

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
      rate: 1.0,
      sleepMinutes: 0,
    });
    bridge.loadPlayer("audio-bg", "audio://ximalaya/background");
    showToast("后台迷你播放条已开启，切去读小说也不中断");
  };

  return (
    <View style={{ flex: 1, padding: 16, gap: 12 }}>
      <View style={{ gap: 4 }}>
        <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
          喜马拉雅 (MyXimalaya)
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {status()}
        </Text>
      </View>

      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, alignItems: "center" }}>
        <View style={{ flex: 1, minWidth: 180 }}>
          <Input
            value={query()}
            placeholder="搜索有声书 / 播客专辑..."
            onChange={(e) => query.set(e.value)}
            style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8, borderWidth: 1, fontSize: 12 }}
            class="bg-input border-border text-foreground"
          />
        </View>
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
          selected={transcriptOpen()}
          onPress={() => transcriptOpen.update((v) => !v)}
          style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
          class="bg-secondary selected:bg-primary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            {transcriptOpen() ? "收起文稿" : "文稿抽屉"}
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

      <View style={{ flex: 1, flexDirection: "row", gap: 12 }}>
        <Scroll style={{ flex: 1 }}>
          <View style={{ gap: 10 }}>
            {albums().length === 0 ? (
              <View style={{ padding: 18, borderRadius: 12, borderWidth: 1, gap: 6 }} class="bg-card border-border">
                <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "600" }}>
                  独立音频引擎已就绪
                </Text>
                <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                  点击「开启后台迷你条」可体验跨模式常驻播放（切换至番茄小说或抖音仍不断流，支持倍速与定时关闭）。
                </Text>
              </View>
            ) : (
              albums().map((a) => (
                <Button
                  onPress={() =>
                    miniAudio.set({
                      title: a.title,
                      author: a.author,
                      playing: true,
                      url: `audio://ximalaya/${a.id}`,
                      rate: 1.0,
                      sleepMinutes: 0,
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
              ))
            )}
          </View>
        </Scroll>

        {transcriptOpen() ? (
          <View style={{ width: 260, padding: 14, borderRadius: 12, borderWidth: 1, gap: 8 }} class="bg-card border-border">
            <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "600" }}>
              AI / 字幕文稿抽屉
            </Text>
            <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
              播放带文稿的有声书单集时，此处同步展示逐句文本并支持点击跳转音频进度。
            </Text>
          </View>
        ) : null}
      </View>
    </View>
  );
}
