import { Image, List, Text, View, signal, untracked, windowSize, type ListRef } from "nsh";
import { closeComic, comicImages, comicMode, comicPage, comicStart, comicTitle, setComicMode, showPage, turnComic, type ComicMode } from "../stores/comic";
import { aurora, glass } from "../ui/glass";
import { EDGE, LIGHTS, IconButton, Tabs, TextButton } from "../ui/kit";
import { Scrubber } from "../ui/Scrubber";
import { fileUrl } from "../utils/format";

/** Its height by its width, once it is loaded: long strips are read at full width. */
const shapes = signal<Record<string, number>>({});
function Strip(p: { path: () => string; width: () => number }) {
  return (
    <Image
      src={fileUrl(p.path())}
      onLoad={(e) => {
        const { width, height } = e.size;
        if (width > 0) shapes.update((all) => ({ ...all, [untracked(p.path)]: height / width }));
      }}
      style={{ width: p.width(), height: Math.round(p.width() * (shapes()[p.path()] ?? 1.4)), objectFit: "contain" }}
    />
  );
}

/** Reads a comic over everything: as one long strip, or page by page from right to left. */
export function ComicReader() {
  const total = () => comicImages().length;
  const width = () => Math.min(820, windowSize().width - 32);
  let list: ListRef | null = null;
  const jump = (to: number) => {
    const page = Math.round(to);
    showPage(page);
    if (untracked(comicMode) === "strip") list?.scrollToIndex({ index: page, animated: false });
  };

  return (
    <View testID="comic" style={{ ...aurora(), position: "absolute", top: 0, left: 0, right: 0, bottom: 0, zIndex: 85 }}>
      <View desktop={{ windowDrag: true }} class="flex-row items-center gap-2" style={{ height: 64, paddingLeft: LIGHTS, paddingRight: EDGE }}>
        <IconButton icon="back" label="退出漫画" onPress={closeComic} />
        <Text class="flex-1 text-[14px] font-semibold text-foreground line-clamp-1">{comicTitle()}</Text>
        <Text class="text-[13px] text-muted-foreground tabular-nums" style={{ flexShrink: 0 }}>{`第 ${comicPage() + 1} / ${total()} 页`}</Text>
        <Tabs<ComicMode>
          items={[
            { value: "strip", title: "条漫" },
            { value: "manga", title: "翻页" },
          ]}
          value={comicMode()}
          onChange={setComicMode}
        />
      </View>

      {() =>
        comicMode() === "strip" ? (
          <List
            ref={(l: ListRef) => (list = l)}
            testID="comic-strip"
            class="flex-1"
            each={comicImages()}
            keyExtractor={(path) => path}
            estimatedItemSize={Math.round(untracked(width) * 1.4)}
            initialScrollIndex={untracked(comicStart)}
            onViewableItemsChange={({ viewableItems }) => {
              // The one that comes in from below is not read yet.
              const first = viewableItems.reduce((least, v) => Math.min(least, v.index ?? least), Infinity);
              if (Number.isFinite(first)) showPage(first);
            }}
            // The last page may be too low to ever reach the top.
            loadMoreThreshold={0.05}
            onLoadMore={() => setTimeout(() => showPage(untracked(total) - 1), 50)}
            contentStyle={{ alignItems: "center", paddingBottom: 48 }}
          >
            {(path) => <Strip path={path} width={width} />}
          </List>
        ) : (
          <View class="flex-1 items-center justify-center" style={{ paddingHorizontal: 24, paddingBottom: 12, gap: 12 }}>
            <View style={{ ...glass("sheet"), flex: 1, width: "100%", maxWidth: 920, borderRadius: 20, overflow: "hidden", alignItems: "center", justifyContent: "center" }}>
              {comicImages()[comicPage()] ? (
                <Image src={fileUrl(comicImages()[comicPage()]!)} style={{ width: "100%", height: "100%", objectFit: "contain" }} />
              ) : null}
            </View>
            <View class="flex-row items-center" style={{ gap: 12 }}>
              <TextButton label="← 下一页" disabled={comicPage() >= total() - 1} onPress={() => turnComic(1)} />
              <TextButton label="上一页 →" disabled={comicPage() <= 0} onPress={() => turnComic(-1)} />
            </View>
          </View>
        )
      }
      {total() > 1 ? (
        <View class="flex-row" style={{ alignSelf: "center", width: width(), paddingBottom: 16 }}>
          <Scrubber label="漫画页码" value={comicPage()} max={total() - 1} onSeek={jump} />
        </View>
      ) : null}
    </View>
  );
}
