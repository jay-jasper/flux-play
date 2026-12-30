import { cleanup, Image, Scroll, signal, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { bridge, type BookItem, type ChapterContent, type ChapterItem } from "../bridge/engine";
import { AppIcon, PLATFORM_ICONS } from "../components/AppIcons";
import { recordWatchHistory, showToast, toggleFavoriteItem } from "../stores/appStore";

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
  const activeBook = signal<BookItem | null>(null);
  const chapters = signal<ChapterItem[]>([]);
  const currentChapter = signal<ChapterContent | null>(null);
  const searchQuery = signal<string>("");
  const fontSize = signal<number>(17);
  const paper = signal<PaperTheme>("parchment");
  const autoScrollWpm = signal<number>(0);
  const status = signal<string>("番茄小说免登录免费章节直读 · 书城 → 目录 → 全屏正文 → 书架续读");

  const loadBooks = () => {
    const q = searchQuery().trim();
    const res = q ? bridge.readerSearch(q) : bridge.readerDiscover();
    if (res.ok) {
      books.set(res.data);
      activeBook.set(null);
      currentChapter.set(null);
      status.set(q ? `搜索「${q}」找到 ${res.data.length} 本书` : `已加载 ${res.data.length} 本免费书单`);
    } else {
      status.set(`书城提示：${res.error}`);
    }
  };

  const openBook = (book: BookItem) => {
    activeBook.set(book);
    currentChapter.set(null);
    const res = bridge.readerChapters(book.id);
    if (res.ok) {
      chapters.set(res.data);
      status.set(`《${book.title}》共 ${res.data.length} 章`);
    } else {
      status.set(`目录拉取提示：${res.error}`);
    }
  };

  const openChapter = (book: BookItem, chapterId: string) => {
    const res = bridge.readerChapter(book.id, chapterId);
    if (res.ok) {
      currentChapter.set(res.data);
      recordWatchHistory("fanqie", book.id, `${book.title} · ${res.data.title}`, chapterId);
      status.set(`正在阅读：${res.data.title}`);
    } else {
      status.set(`正文拉取提示：${res.error}`);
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

  const autoTimer = setTimeout(() => {
    if (books().length === 0) loadBooks();
  }, 150);
  cleanup(() => clearTimeout(autoTimer));

  return (
    <View style={{ flex: 1, padding: 14, gap: 8 }}>
      <View style={{ gap: 2 }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
          <AppIcon src={PLATFORM_ICONS.fanqie} size={22} />
          <Text class="text-foreground" style={{ fontSize: 18, fontWeight: "700" }}>
            番茄小说 (MyFanqie)
          </Text>
        </View>
        <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
          {status()}
        </Text>
      </View>

      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6, alignItems: "center" }}>
        <View style={{ flex: 1, minWidth: 160 }}>
          <Input
            value={searchQuery()}
            placeholder="搜索书名或作者（回车搜索）..."
            onChange={(e) => searchQuery.set(e.value)}
            onSubmit={() => loadBooks()}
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
        {() =>
          currentChapter() && activeBook() ? (
          <View
            style={{
              padding: 20,
              borderRadius: 14,
              borderWidth: 1,
              gap: 12,
              backgroundColor: PAPER_BG[paper()],
            }}
            class="border-border"
          >
            <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
              <Text style={{ fontSize: fontSize() + 2, fontWeight: "700", color: PAPER_FG[paper()] }}>
                {currentChapter()!.title}
              </Text>
              <Button
                onPress={() => currentChapter.set(null)}
                style={{ paddingVertical: 4, paddingHorizontal: 10, borderRadius: 7 }}
                class="bg-secondary"
              >
                <Text class="text-foreground" style={{ fontSize: 11 }}>
                  返回目录
                </Text>
              </Button>
            </View>
            {currentChapter()!.paragraphs.map((p) => (
              <Text style={{ fontSize: fontSize(), color: PAPER_FG[paper()], lineHeight: fontSize() * 1.75 }}>
                {p}
              </Text>
            ))}
            <View style={{ flexDirection: "row", gap: 8, paddingTop: 8 }}>
              {currentChapter()!.prev_chapter_id ? (
                <Button
                  onPress={() => openChapter(activeBook()!, currentChapter()!.prev_chapter_id!)}
                  style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
                  class="bg-secondary"
                >
                  <Text class="text-foreground" style={{ fontSize: 12 }}>
                    上一章
                  </Text>
                </Button>
              ) : null}
              {currentChapter()!.next_chapter_id ? (
                <Button
                  onPress={() => openChapter(activeBook()!, currentChapter()!.next_chapter_id!)}
                  style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
                  class="bg-primary"
                >
                  <Text class="text-primary-foreground" style={{ fontSize: 12 }}>
                    下一章
                  </Text>
                </Button>
              ) : null}
            </View>
          </View>
        ) : activeBook() ? (
          <View style={{ gap: 8 }}>
            <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
              <Text class="text-foreground" style={{ fontSize: 16, fontWeight: "700" }}>
                {`《${activeBook()!.title}》章节目录`}
              </Text>
              <View style={{ flexDirection: "row", gap: 6 }}>
                <Button
                  onPress={() =>
                    toggleFavoriteItem("book", "fanqie", activeBook()!.id, activeBook()!.title, activeBook()!.author)
                  }
                  style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 7 }}
                  class="bg-secondary"
                >
                  <Text class="text-foreground" style={{ fontSize: 11 }}>
                    加入书架
                  </Text>
                </Button>
                <Button
                  onPress={() => activeBook.set(null)}
                  style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 7 }}
                  class="bg-secondary"
                >
                  <Text class="text-foreground" style={{ fontSize: 11 }}>
                    返回书城
                  </Text>
                </Button>
              </View>
            </View>
            {chapters().map((ch) => (
              <Button
                onPress={() => openChapter(activeBook()!, ch.id)}
                style={{ padding: 10, borderRadius: 8, alignItems: "flex-start" }}
                class="bg-card"
              >
                <Text class="text-foreground" style={{ fontSize: 13 }}>
                  {`${ch.index}. ${ch.title}`}
                </Text>
              </Button>
            ))}
          </View>
        ) : (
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
                  阅读器已就绪：点击「刷新书城」或输入书名回车搜索，支持进入完整章节目录、上下章翻页、加入本机书架，且切去听喜马拉雅时可边听边读。
                </Text>
              </View>
            ) : (
              books().map((b) => (
                <Button
                  onPress={() => openBook(b)}
                  style={{
                    padding: 12,
                    borderRadius: 12,
                    borderWidth: 1,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: 12,
                  }}
                  class="bg-card border-border"
                >
                  {b.cover_url ? (
                    <Image src={b.cover_url} style={{ width: 54, height: 74, borderRadius: 6 }} />
                  ) : null}
                  <View style={{ flex: 1, gap: 3 }}>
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
                </Button>
              ))
            )}
          </View>
        )}
      </Scroll>
    </View>
  );
}
