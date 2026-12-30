import { Scroll, signal, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { bridge, type BookItem } from "../bridge/engine";
import { showToast } from "../stores/appStore";

type PaperTheme = "dark" | "porcelain" | "parchment";

const PAPER_BG: Record<PaperTheme, string> = {
  dark: "#111319",
  porcelain: "#ffffff",
  parchment: "#f6efe2",
};

const PAPER_FG: Record<PaperTheme, string> = {
  dark: "#e5e9f2",
  porcelain: "#181c24",
  parchment: "#3d2f1e",
};

export function ReaderMode() {
  const books = signal<BookItem[]>([]);
  const searchQuery = signal<string>("");
  const fontSize = signal<number>(17);
  const paper = signal<PaperTheme>("parchment");
  const autoScrollWpm = signal<number>(0);
  const status = signal<string>("番茄小说免登录免费章节直读 · 支持护眼纸张、自动阅读与伴读听书");

  const loadBooks = () => {
    const res = bridge.readerDiscover();
    if (res.ok) {
      books.set(res.data);
      status.set(`已加载 ${res.data.length} 本免费书单`);
    } else {
      status.set(`书城提示：${res.error}`);
    }
  };

  const cyclePaper = () => {
    const order: PaperTheme[] = ["parchment", "porcelain", "dark"];
    const next = order[(order.indexOf(paper()) + 1) % order.length];
    paper.set(next);
    showToast(`阅读纸张：${next === "parchment" ? "羊皮纸护眼" : next === "porcelain" ? "极净瓷白" : "黑洞夜间"}`);
  };

  const cycleAutoRead = () => {
    const speeds = [0, 300, 600, 900];
    const next = speeds[(speeds.indexOf(autoScrollWpm()) + 1) % speeds.length];
    autoScrollWpm.set(next);
    showToast(next > 0 ? `自动阅读：${next} 字/分` : "自动阅读已暂停");
  };

  return (
    <View style={{ flex: 1, padding: 16, gap: 12 }}>
      <View style={{ gap: 4 }}>
        <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
          番茄小说 (MyFanqie)
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {status()}
        </Text>
      </View>

      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, alignItems: "center" }}>
        <View style={{ flex: 1, minWidth: 180 }}>
          <Input
            value={searchQuery()}
            placeholder="搜索书名或作者..."
            onChange={(e) => searchQuery.set(e.value)}
            style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8, borderWidth: 1, fontSize: 12 }}
            class="bg-input border-border text-foreground"
          />
        </View>
        <Button
          onPress={cyclePaper}
          style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            {paper() === "parchment" ? "护眼纸" : paper() === "porcelain" ? "瓷白纸" : "夜间纸"}
          </Text>
        </Button>
        <Button
          onPress={() => fontSize.update((s) => (s >= 24 ? 14 : s + 2))}
          style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            {`字号 ${fontSize()}px`}
          </Text>
        </Button>
        <Button
          onPress={cycleAutoRead}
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
            <View
              style={{
                padding: 20,
                borderRadius: 14,
                borderWidth: 1,
                gap: 10,
                backgroundColor: PAPER_BG[paper()],
              }}
              class="border-border"
            >
              <Text style={{ fontSize: fontSize(), color: PAPER_FG[paper()], lineHeight: fontSize() * 1.7 }}>
                阅读器已就绪：点击「刷新书城」即可浏览免费章节；支持在羊皮纸 / 瓷白 / 夜间三种纸张间自由切换，且在切换喜马拉雅后台听书时可边听边读。
              </Text>
            </View>
          ) : (
            books().map((b) => (
              <View style={{ padding: 14, borderRadius: 12, borderWidth: 1, gap: 4 }} class="bg-card border-border">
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
