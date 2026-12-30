import { cleanup, Image, Scroll, signal, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { bridge, type AudioAlbum, type AudioTrack } from "../bridge/engine";
import { AppIcon, PLATFORM_ICONS } from "../components/AppIcons";
import { loginModalPlatform, miniAudio, recordWatchHistory, showToast, toggleFavoriteItem } from "../stores/appStore";
import { backgroundAudio } from "../utils/audioEngine";

export function AudioMode() {
  const albums = signal<AudioAlbum[]>([]);
  const activeAlbum = signal<AudioAlbum | null>(null);
  const tracks = signal<AudioTrack[]>([]);
  const query = signal<string>("");
  const transcriptOpen = signal<boolean>(false);
  const transcriptText = signal<string>(
    "播放带文稿的有声书单集时，此处同步展示逐句文本并支持点击跳转音频进度。",
  );
  const status = signal<string>("喜马拉雅有声书与播客 · 专辑 → 曲目 → 原生 AudioPlayer 后台常驻播放");

  const loadAlbums = () => {
    const q = query().trim();
    const res = q ? bridge.audioSearch(q) : bridge.audioDiscover();
    if (res.ok) {
      albums.set(res.data);
      activeAlbum.set(null);
      status.set(q ? `搜索「${q}」找到 ${res.data.length} 张专辑` : `已加载 ${res.data.length} 张有声专辑`);
    } else {
      status.set(`专辑提示：${res.error}`);
    }
  };

  const openAlbum = (album: AudioAlbum) => {
    activeAlbum.set(album);
    const res = bridge.audioTracks(album.id);
    if (res.ok) {
      tracks.set(res.data);
      status.set(`《${album.title}》共加载 ${res.data.length} 条声音`);
    } else {
      status.set(`曲目加载提示：${res.error}`);
    }
  };

  const playTrack = (album: AudioAlbum, track: AudioTrack) => {
    const res = bridge.audioResolve(track.id);
    const url = res.ok ? res.data.local_url : `audio://ximalaya/${track.id}`;
    if (res.ok && res.data.transcript) {
      transcriptText.set(res.data.transcript);
    }
    miniAudio.set({
      title: `${album.title} · ${track.title}`,
      author: album.author,
      playing: true,
      url,
      rate: 1.0,
      sleepMinutes: 0,
    });
    backgroundAudio.playTrack(track.title, album.author, url, 1.0);
    recordWatchHistory("ximalaya", album.id, `${album.title} · ${track.title}`, track.id);
    showToast(`正在播放：${track.title}`);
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
    backgroundAudio.playTrack("喜马拉雅有声书 · 后台常驻通道", "FluxPlay 独立音频引擎", "audio://ximalaya/background", 1.0);
    showToast("后台迷你播放条已开启，切去读小说也不中断");
  };

  const autoTimer = setTimeout(() => {
    if (albums().length === 0) loadAlbums();
  }, 150);
  cleanup(() => clearTimeout(autoTimer));

  return (
    <View style={{ flex: 1, padding: 16, gap: 12 }}>
      <View style={{ gap: 4 }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
          <AppIcon src={PLATFORM_ICONS.ximalaya} size={24} />
          <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
            喜马拉雅 (MyXimalaya)
          </Text>
        </View>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {status()}
        </Text>
      </View>

      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, alignItems: "center" }}>
        <View style={{ flex: 1, minWidth: 180 }}>
          <Input
            value={query()}
            placeholder="搜索有声书 / 播客专辑（回车搜索）..."
            onChange={(e) => query.set(e.value)}
            onSubmit={() => loadAlbums()}
            style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8, borderWidth: 1, fontSize: 12 }}
            class="bg-input border-border text-foreground"
          />
        </View>
        <Button
          onPress={() => loginModalPlatform.set("ximalaya")}
          style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            扫码登录
          </Text>
        </Button>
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
          {() =>
            activeAlbum() ? (
            <View style={{ gap: 8 }}>
              <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
                <Text class="text-foreground" style={{ fontSize: 15, fontWeight: "700" }}>
                  {`《${activeAlbum()!.title}》曲目列表`}
                </Text>
                <View style={{ flexDirection: "row", gap: 6 }}>
                  <Button
                    onPress={() =>
                      toggleFavoriteItem("audio", "ximalaya", activeAlbum()!.id, activeAlbum()!.title, activeAlbum()!.author)
                    }
                    style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 7 }}
                    class="bg-secondary"
                  >
                    <Text class="text-foreground" style={{ fontSize: 11 }}>
                      收藏专辑
                    </Text>
                  </Button>
                  <Button
                    onPress={() => activeAlbum.set(null)}
                    style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 7 }}
                    class="bg-secondary"
                  >
                    <Text class="text-foreground" style={{ fontSize: 11 }}>
                      返回专辑
                    </Text>
                  </Button>
                </View>
              </View>
              {tracks().map((t) => (
                <Button
                  onPress={() => playTrack(activeAlbum()!, t)}
                  style={{ padding: 10, borderRadius: 8, alignItems: "flex-start" }}
                  class="bg-card"
                >
                  <Text class="text-foreground" style={{ fontSize: 13 }}>
                    {`${t.index}. ${t.title}`}
                  </Text>
                </Button>
              ))}
            </View>
          ) : (
            <View style={{ gap: 10 }}>
              {albums().length === 0 ? (
                <View style={{ padding: 18, borderRadius: 12, borderWidth: 1, gap: 6 }} class="bg-card border-border">
                  <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "600" }}>
                    独立音频引擎已就绪
                  </Text>
                  <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                    点击「刷新有声书」浏览专辑与曲目，或点击「开启后台迷你条」体验跨模式常驻播放（支持系统媒体键、倍速与定时关闭）。
                  </Text>
                </View>
              ) : (
                albums().map((a) => (
                  <Button
                    onPress={() => openAlbum(a)}
                    style={{
                      padding: 12,
                      borderRadius: 10,
                      borderWidth: 1,
                      flexDirection: "row",
                      alignItems: "center",
                      gap: 12,
                    }}
                    class="bg-card border-border"
                  >
                    {a.cover_url ? (
                      <Image src={a.cover_url} style={{ width: 52, height: 52, borderRadius: 8 }} />
                    ) : null}
                    <View style={{ flex: 1, gap: 2 }}>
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
          )}
        </Scroll>

        {transcriptOpen() ? (
          <View style={{ width: 250, padding: 14, borderRadius: 12, borderWidth: 1, gap: 8 }} class="bg-card border-border">
            <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "600" }}>
              AI / 字幕文稿抽屉
            </Text>
            <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
              {transcriptText()}
            </Text>
          </View>
        ) : null}
      </View>
    </View>
  );
}
