import { Scroll, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { bridge, type BookItem } from "../bridge/engine";

export function ReaderMode() {
  const books = signal<BookItem[]>([]);
  const fontSize = signal<number>(16);
  const autoScrollWpm = signal<number>(0);
  const status = signal<string>("番茄小说免登录免费章节直读 · 支持段评、自动阅读与 TTS 听书");

  const loadBooks = () => {
    const res = bridge.readerDiscover();
    if (res.ok) {
      books.set(res.data);
      status.set(`已加载 ${res.data.length} 本书单`);
    } else {
      status.set(`书城提示：${res.error}`);
    }
  };

  return (
    <View style={{ flex: 1, padding: 18, gap: 12 }}>
      <View style={{ gap: 4 }}>
        <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
          番茄小说 (MyFanqie)
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {status()}
        </Text>
      </View>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
        <Button
          onPress={() => fontSize.update((s) => (s >= 22 ? 14 : s + 2))}
          style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            {`字号 ${fontSize()}px`}
          </Text>
        </Button>
        <Button
          onPress={() => autoScrollWpm.update((w) => (w === 0 ? 450 : 0))}
          style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            {autoScrollWpm() > 0 ? `自动阅读 ${autoScrollWpm()}字/分` : "开启自动阅读"}
          </Text>
        </Button>
        <Button
          onPress={loadBooks}
          style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
          class="bg-primary"
        >
          <Text class="text-primary-foreground" style={{ fontSize: 12 }}>
            刷新书城
          </Text>
        </Button>
      </View>

      <Scroll style={{ flex: 1 }}>
        <View style={{ gap: 10 }}>
          {books().length === 0 ? (
            <View style={{ padding: 16, borderRadius: 12, borderWidth: 1, gap: 6 }} class="bg-card border-border">
              <Text class="text-foreground" style={{ fontSize: fontSize() }}>
                阅读器已就绪：点击右上角「刷新书城」浏览免费小说，支持切去听喜马拉雅时底部迷你条常驻播放。
              </Text>
            </View>
          ) : (
            books().map((b) => (
              <View style={{ padding: 14, borderRadius: 10, borderWidth: 1, gap: 4 }} class="bg-card border-border">
                <Text class="text-foreground" style={{ fontSize: 15, fontWeight: "600" }}>
                  {b.title}
                </Text>
                <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                  {`${b.author} · ${b.category}`}
                </Text>
                <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                  {b.summary}
                </Text>
              </View>
            ))
          )}
        </View>
      </Scroll>
    </View>
  );
}
