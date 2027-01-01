import { List, Text, View, signal, untracked } from "nsh";
import { Button, Input, Progress } from "nsh/base";
import { revealPath } from "nsh/desktop";
import { message, type DownloadTask, type FavoriteEntry, type HistoryEntry } from "../bridge/engine";
import { PLATFORM_NAMES, say } from "../stores/app";
import {
  cancelDownload,
  clearDownloads,
  clearHistory,
  downloads,
  favorites,
  history,
  isActive,
  loadDownloads,
  loadFavorites,
  loadHistory,
  pauseDownload,
  removeDownload,
  removeHistory,
  resumeDownload,
  retryDownload,
  toggleFavorite,
} from "../stores/library";
import { openPaths } from "../stores/local";
import { hotkeyName } from "../stores/office";
import { createPlaylist, deletePlaylist, playPlaylist, playlists, removeFromPlaylist } from "../stores/playlists";
import { loadFont, readerFont } from "../stores/reader";
import { openSaved, placeOf, sourceName } from "../ui/items";
import { BOTTOM, roomLeft, roomRight, Cover, FIELD, Header, underHeader, IconButton, Notice, Picker, SearchBox, Slot, TextButton, type Choice } from "../ui/kit";
import { ago, bytes } from "../utils/format";
import { Sure } from "./settings/parts";

type Entry = Pick<HistoryEntry, "platform" | "item_id" | "title" | "cover_url">;

function Row(p: { entry: Entry; line: string; part?: number; onOpen: () => void; onRemove?: () => void }) {
  return (
    <View class="flex-row items-center">
      <Button
        accessibilityLabel={p.entry.title}
        onPress={() => p.onOpen()}
        class="flex-1 flex-row items-center gap-4 rounded-2xl transition duration-150 hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring"
        style={{ padding: 8, minWidth: 0 }}
      >
        <View style={{ width: 96 }}>
          <Cover url={p.entry.cover_url} ratio={16 / 10} radius={8}>
            {p.part ? (
              <View style={{ height: 3, backgroundColor: "rgba(0,0,0,0.5)" }}>
                <View class="bg-primary" style={{ height: 3, width: `${Math.min(100, p.part * 100)}%` }} />
              </View>
            ) : null}
          </Cover>
        </View>
        <View class="flex-1" style={{ gap: 4, minWidth: 0 }}>
          <Text
            class="text-[14px] font-medium text-foreground line-clamp-1"
            style={{ fontFamily: p.entry.platform === "fanqie" ? readerFont() : undefined }}
          >
            {p.entry.title || "无标题"}
          </Text>
          <Text class="text-[12px] text-muted-foreground line-clamp-1">{p.line}</Text>
        </View>
      </Button>
      {p.onRemove ? <IconButton icon="close" label="移除" tone="muted" size={16} onPress={() => p.onRemove!()} /> : null}
    </View>
  );
}

const listStyle = () => ({ paddingLeft: roomLeft() - 8, paddingRight: roomRight(), paddingTop: underHeader(), paddingBottom: BOTTOM });

const includes = (words: string, ...texts: string[]) => {
  const all = texts.join(" ").toLowerCase();
  return words.toLowerCase().split(/\s+/).every((w) => all.includes(w));
};

const historyWords = signal("");
const historyOf = signal("");

export function HistoryScreen() {
  loadHistory();
  loadFont().catch(() => undefined);
  const sure = signal(false);
  const platforms = () => [
    { value: "", title: "全部平台" },
    ...[...new Set(history().map((h) => h.platform))].map((p) => ({ value: p, title: PLATFORM_NAMES[p] ?? p })),
  ];
  const shown = () =>
    history().filter((h) => (!historyOf() || h.platform === historyOf()) && includes(historyWords(), h.title, sourceName(h)));
  return (
    <View class="flex-1">
      <Header title="历史">
        {history().length === 0 ? null : sure() ? (
          <>
            <TextButton label="取消" onPress={() => sure.set(false)} />
            <TextButton
              kind="danger"
              label="确认清空"
              onPress={() => {
                clearHistory();
                sure.set(false);
              }}
            />
          </>
        ) : (
          <>
            {platforms().length > 2 ? (
              <Picker label="平台" items={platforms()} value={historyOf()} active={historyOf() !== ""} onChange={(v) => historyOf.set(v)} placement="bottom" chevron />
            ) : null}
            <SearchBox placeholder="在历史里找" value={historyWords()} live width={200} onSubmit={(q) => historyWords.set(q)} />
            <TextButton icon="trash" label="清空" onPress={() => sure.set(true)} />
          </>
        )}
      </Header>
      <List
        class="flex-1"
        each={shown()}
        keyExtractor={(h) => `${h.platform}:${h.item_id}`}
        estimatedItemSize={76}
        contentStyle={listStyle()}
        empty={() => (
          <Slot>
            {() =>
              history().length > 0 ? (
                <Notice page title="历史里没有找到" action="看全部" onAction={() => (historyOf.set(""), historyWords.set(""))} />
              ) : (
                <Notice page icon="history" title="还没有历史" detail="看过、听过、读过的都会记在这里，点一下就从上次的位置继续。" />
              )
            }
          </Slot>
        )}
      >
        {(h) => (
          <Row
            entry={h()}
            line={[sourceName(h()), placeOf(h()), ago(h().updated_at_secs)].filter(Boolean).join(" · ")}
            part={h().duration_ms > 0 ? h().position_ms / h().duration_ms : 0}
            onOpen={() => openSaved(h())}
            onRemove={() => removeHistory(h())}
          />
        )}
      </List>
    </View>
  );
}

type Kind = FavoriteEntry["category"] | "all" | "lists";
const KINDS: Choice<Kind>[] = [
  { value: "all", title: "全部" },
  { value: "video", title: "视频" },
  { value: "drama", title: "短剧" },
  { value: "live", title: "直播间" },
  { value: "book", title: "小说" },
  { value: "audio", title: "音频" },
  { value: "lists", title: "片单" },
];
const kind = signal<Kind>("all");
const favoriteWords = signal("");

/** The list whose videos are shown; empty for all the lists. */
const openList = signal("");

function Playlists() {
  const name = signal("");
  const current = () => playlists().find((l) => l.id === openList());
  function create() {
    if (!untracked(name).trim()) return;
    createPlaylist(untracked(name));
    name.set("");
  }
  return (
    <View class="flex-1">
      {() =>
        current() ? (
          <List
            class="flex-1"
            each={current()!.items}
            keyExtractor={(i) => `${i.platform}:${i.id}`}
            estimatedItemSize={76}
            contentStyle={listStyle()}
            header={() => (
              <View class="flex-row items-center" style={{ paddingHorizontal: 8, paddingBottom: 12, gap: 8 }}>
                <TextButton icon="back" label="全部片单" onPress={() => openList.set("")} />
                <Text class="flex-1 text-[15px] font-semibold text-foreground line-clamp-1">{current()?.name ?? ""}</Text>
                <TextButton kind="primary" icon="play" label="从头播放" disabled={!current()?.items.length} onPress={() => playPlaylist(untracked(current)!)} />
              </View>
            )}
            empty={() => <Notice page icon="list" title="这个片单还是空的" detail={`播放视频时按 ${hotkeyName("mod+k")}，搜「片单」就能把它加进来。`} />}
          >
            {(i, at) => (
              <Row
                entry={{ platform: i().platform, item_id: i().id, title: i().title, cover_url: i().cover_url }}
                line={[PLATFORM_NAMES[i().platform] ?? "", i().author].filter(Boolean).join(" · ")}
                onOpen={() => playPlaylist(untracked(current)!, untracked(at))}
                onRemove={() => removeFromPlaylist(untracked(openList), untracked(i))}
              />
            )}
          </List>
        ) : (
          <List
            class="flex-1"
            each={playlists()}
            keyExtractor={(l) => l.id}
            estimatedItemSize={64}
            contentStyle={listStyle()}
            header={() => (
              <View class="flex-row items-center" style={{ paddingHorizontal: 8, paddingBottom: 12, gap: 8 }}>
                <Input class={FIELD} accessibilityLabel="新片单的名字" placeholder="新片单的名字" value={name()} onChange={(e) => name.set(e.value)} onSubmit={create} />
                <TextButton kind="primary" icon="plus" label="新建片单" disabled={name().trim() === ""} onPress={create} />
              </View>
            )}
            empty={() => <Notice icon="list" title="还没有片单" detail="先在上面建一个，把想连着看的视频放在一起，不分平台。" />}
          >
            {(l) => (
              <View class="flex-row items-center rounded-2xl hover:bg-muted" style={{ minHeight: 64, paddingRight: 8, gap: 8 }}>
                <Button accessibilityLabel={`打开片单 ${l().name}`} onPress={() => openList.set(untracked(l).id)} class="flex-1 rounded-2xl focus-visible:ring-2 focus-visible:ring-ring" style={{ padding: 12, gap: 4, alignItems: "flex-start", minWidth: 0 }}>
                  <Text class="text-[14px] font-medium text-foreground line-clamp-1">{l().name}</Text>
                  <Text class="text-[12px] text-muted-foreground">{`${l().items.length} 个视频`}</Text>
                </Button>
                <Sure icon="trash" label={`删除片单 ${l().name}`} shown="删除" confirm="确认删除" onPress={() => deletePlaylist(untracked(l).id)} />
              </View>
            )}
          </List>
        )
      }
    </View>
  );
}

export function FavoritesScreen() {
  loadFavorites();
  loadFont().catch(() => undefined);
  const shown = () =>
    favorites().filter((f) => (kind() === "all" || f.category === kind()) && includes(favoriteWords(), f.title, f.author, sourceName(f)));
  return (
    <View class="flex-1">
      <Header title="收藏" channels={KINDS} channel={kind()} onChannel={(k) => kind.set(k)}>
        {favorites().length > 0 && kind() !== "lists" ? (
          <SearchBox placeholder="在收藏里找" value={favoriteWords()} live width={200} onSubmit={(q) => favoriteWords.set(q)} />
        ) : null}
      </Header>
      {() => kind() === "lists" ? <Playlists /> : (
      <List
        class="flex-1"
        each={shown()}
        keyExtractor={(f) => `${f.platform}:${f.item_id}`}
        estimatedItemSize={76}
        contentStyle={listStyle()}
        empty={() => (
          <Slot>
            {() =>
              favoriteWords() ? (
                <Notice page title="收藏里没有找到" />
              ) : (
                <Notice page icon="heart" title="这里还没有收藏" detail="在播放页、直播间、书和专辑里点心形图标，就会收到这里。" />
              )
            }
          </Slot>
        )}
      >
        {(f) => (
          <Row
            entry={f()}
            line={[sourceName(f()), f().author].filter(Boolean).join(" · ")}
            onOpen={() => openSaved(f())}
            onRemove={() => toggleFavorite(f())}
          />
        )}
      </List>
      )}
    </View>
  );
}

function stateOf(t: DownloadTask): string {
  const done = bytes(t.downloaded_bytes);
  switch (t.status) {
    case "queued":
      return "等待中";
    case "downloading":
      return t.total_bytes > 0 ? `${done} / ${bytes(t.total_bytes)}` : done;
    case "paused":
      return `已暂停 · ${t.total_bytes > 0 ? `${done} / ${bytes(t.total_bytes)}` : done}`;
    case "completed":
      return `已完成 · ${done}`;
    case "failed":
      return `失败：${t.error ?? "未知原因"}`;
    case "cancelled":
      return "已取消";
  }
}

function openFile(action: Promise<void>) {
  action.catch((e) => say(message(e)));
}

type State = "all" | "active" | "done" | "failed";
const STATES: Choice<State>[] = [
  { value: "all", title: "全部" },
  { value: "active", title: "进行中" },
  { value: "done", title: "已完成" },
  { value: "failed", title: "没下完" },
];
const state = signal<State>("all");
const stateIs = (t: DownloadTask): State => (isActive(t) ? "active" : t.status === "completed" ? "done" : "failed");

export function DownloadsScreen() {
  loadDownloads();
  const shown = () => downloads().filter((t) => state() === "all" || stateIs(t) === state());
  return (
    <View class="flex-1">
      <Header title="下载" channels={downloads().length > 0 ? STATES : null} channel={state()} onChannel={(v) => state.set(v)}>
        {downloads().some((t) => !isActive(t) && t.status !== "paused") ? <TextButton icon="trash" label="清理列表" onPress={clearDownloads} /> : null}
      </Header>
      <List
        class="flex-1"
        each={shown()}
        keyExtractor={(t) => t.id}
        estimatedItemSize={64}
        contentStyle={listStyle()}
        empty={() => (
          <Slot>
            {() =>
              downloads().length > 0 ? <Notice page title="这一类没有下载" /> : <Notice page icon="download" title="还没有下载" detail="在播放页点下载图标，视频会存成 mp4。" />
            }
          </Slot>
        )}
      >
        {(t) => (
          <View class="flex-row items-center gap-2 rounded-2xl hover:bg-muted" style={{ minHeight: 64, paddingVertical: 12, paddingLeft: 8 }}>
            <View class="flex-1" style={{ gap: 4, minWidth: 0 }}>
              <Text class="text-[14px] font-medium text-foreground line-clamp-1">{t().title}</Text>
              {(t().status === "downloading" || t().status === "paused") && t().total_bytes > 0 ? (
                <Progress
                  accessibilityLabel="下载进度"
                  value={(t().downloaded_bytes / t().total_bytes) * 100}
                  class="h-1 rounded-full bg-muted overflow-hidden"
                  indicatorClass="h-1 bg-primary"
                />
              ) : null}
              <Text class={`text-[12px] ${t().status === "failed" ? "text-destructive" : "text-muted-foreground"}`}>{stateOf(t())}</Text>
            </View>
            {isActive(t()) ? <TextButton icon="pause" label="暂停" onPress={() => pauseDownload(t().id)} /> : null}
            {t().status === "paused" ? <TextButton icon="play" label="继续" onPress={() => void resumeDownload(t().id)} /> : null}
            {t().status === "failed" ? <TextButton icon="refresh" label="重试" onPress={() => void resumeDownload(t().id)} /> : null}
            {isActive(t()) ? <TextButton label="取消" onPress={() => cancelDownload(t().id)} /> : null}
            {t().status === "completed" ? <TextButton icon="play" label="播放" onPress={() => void openPaths([t().save_path])} /> : null}
            {t().status === "completed" ? <TextButton label="所在文件夹" onPress={() => openFile(revealPath(t().save_path))} /> : null}
            {t().status === "cancelled" ? <TextButton label="重新下载" onPress={() => retryDownload(t())} /> : null}
            {isActive(t()) ? null : <IconButton icon="close" label="从列表移除" tone="muted" size={16} onPress={() => removeDownload(t().id)} />}
          </View>
        )}
      </List>
    </View>
  );
}
