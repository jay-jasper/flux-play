import { Text, View, effect } from "nsh";
import { api } from "../bridge/engine";
import { chosenIn, anyPicked, askFilters, groupsIn } from "../stores/filters";
import { channel, lists, query } from "../stores/feeds";
import { chooseComic, chooseComicFolder, comicOpening } from "../stores/comic";
import { chooseFiles, chooseFolder, converts, folders, loadLocal, nameOf, removeFolder, scrapeItems, scrapedPosters, scraping } from "../stores/local";
import { openVideo } from "../stores/player";
import { FilterButton } from "../ui/filters";
import { glass } from "../ui/glass";
import { videoFace } from "../ui/items";
import { getFfmpeg } from "../ui/system";
import { BelowHeader, CardGrid, Header, IconButton, Logo, SearchBox, TextButton } from "../ui/kit";

/** Said where a file may not play without it. */
function NoConverter() {
  return converts() ? null : (
    <Text class="text-[12px] text-muted-foreground text-center" style={{ maxWidth: 460, lineHeight: 18, userSelect: "text" }}>
      {`现在只能放 mp4、m4v 和 mov。想放 mkv、avi、flv 等格式，先${getFfmpeg()}，再重新打开应用。`}
    </Text>
  );
}

/** Nothing is listed yet: where to drop files, and what can be done with them. */
function Welcome() {
  return (
    <View class="flex-1 items-center justify-center" style={{ paddingBottom: 96 }}>
      <View class="items-center" style={{ ...glass("panel"), borderRadius: 24, padding: 32, gap: 16, width: "100%", maxWidth: 560 }}>
        <View class="items-center justify-center bg-muted" style={{ width: 64, height: 64, borderRadius: 32 }}>
          <Logo platform="local" size={28} />
        </View>
        <Text class="text-[16px] font-semibold text-foreground text-center">把视频或文件夹拖到这里</Text>
        <Text class="text-[13px] text-foreground opacity-75 text-center" style={{ maxWidth: 420, lineHeight: 20 }}>
          mkv、avi、flv 等格式边放边转，不用先转码。同名的字幕和弹幕文件会自动带上，多条音轨可以切换。
        </Text>
        <View class="flex-row" style={{ gap: 8, marginTop: 8 }}>
          <TextButton kind="primary" icon="plus" label="添加文件夹" onPress={() => void chooseFolder()} />
          <TextButton icon="file" label="打开文件" onPress={() => void chooseFiles()} />
        </View>
        <NoConverter />
      </View>
    </View>
  );
}

export function LocalScreen() {
  loadLocal();
  const folder = () => (folders().includes(channel().local ?? "") ? channel().local! : "");
  const searched = () => query().local ?? "";
  const at = () => `local\n${searched() ? "search" : folder()}`;
  const list = () => lists(searched() ? `local\nsearch\n${searched()}\n${chosenIn(at())}` : `local\nfeed\n${folder()}\n${chosenIn(at())}`);
  const any = () => folders().length > 0;
  effect(() => {
    if (any()) list().start();
  });
  effect(() => {
    const [where, of] = [at(), searched() ? "search" : folder()];
    void askFilters(where, () => api.filters("local", of));
  });
  const channels = () => [{ value: "", title: "全部" }, ...folders().map((f) => ({ value: f, title: nameOf(f) }))];
  return (
    <View class="flex-1">
      <Header
        title="本地视频"
        channels={any() ? channels() : null}
        channel={folder()}
        onChannel={(c) => channel.update((all) => ({ ...all, local: c }))}
        note={searched() ? <Text class="text-[13px] text-foreground line-clamp-1">{`“${searched()}” 的搜索结果`}</Text> : null}
        filters={any() && groupsIn(at()).length > 0 ? <FilterButton at={at()} /> : null}
      >
        {any() ? (
          <SearchBox placeholder="搜索本地视频" value={searched()} memory="local" onSubmit={(q) => query.update((all) => ({ ...all, local: q }))} />
        ) : null}
        <IconButton icon="file" label="打开文件" onPress={() => void chooseFiles()} />
        <IconButton icon="plus" label="添加文件夹" onPress={() => void chooseFolder()} />
        {folder() && !searched() ? <IconButton icon="trash" label="不再列出这个文件夹" onPress={() => removeFolder(folder())} /> : null}
        <TextButton label={comicOpening() ? "正在打开" : "打开漫画"} disabled={comicOpening()} onPress={() => void chooseComic()} />
        <TextButton label="漫画文件夹" disabled={comicOpening()} onPress={() => void chooseComicFolder()} />
        {any() ? <TextButton label={scraping() ? "刮削中…" : "刮削海报墙"} disabled={scraping()} onPress={() => void scrapeItems(list().items())} /> : null}
        {any() ? <IconButton icon="refresh" label="刷新" onPress={() => list().reload()} /> : null}
      </Header>
      {any() ? (
        <CardGrid
          pager={list()}
          platform="local"
          face={(i) => {
            const m = scrapedPosters()[i.title];
            if (!m) return videoFace(i);
            return videoFace({
              ...i,
              title: m.title || i.title,
              cover_url: m.cover_url || i.cover_url,
              author: m.summary || i.author,
            });
          }}
          keyOf={(i) => i.id}
          ratio={Object.keys(scrapedPosters()).length > 0 ? 3 / 4 : 16 / 10}
          min={Object.keys(scrapedPosters()).length > 0 ? 165 : 250}
          empty={searched() ? "没有搜到" : anyPicked(at()) ? "没有符合这些筛选的视频" : "这里没有视频"}
          emptyDetail={searched() ? undefined : "文件夹里要有 mp4、mkv 等视频文件；移动硬盘要先接上。"}
          onOpen={(_, i) => openVideo(list().items(), i, { from: list() })}
        />
      ) : (
        <BelowHeader>
          <Welcome />
        </BelowHeader>
      )}
    </View>
  );
}
