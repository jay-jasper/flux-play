import { Text, Video, View, effect, signal, untracked, windowSize } from "nsh";
import { Button } from "nsh/base";
import { api, message, type LiveCategory, type LiveRoom } from "../bridge/engine";
import { go } from "../stores/app";
import { LIVE_NAMES, openRoom, roomKey } from "../stores/live";
import { addRoomToWall, removeFromWall, toggleWall, wallHeard, wallMode, wallPaused, wallSlots } from "../stores/wall";
import { askFilters, anyPicked, chosenIn, groupsIn } from "../stores/filters";
import { numbered, pagers } from "../stores/pager";
import { FilterButton } from "../ui/filters";
import { glass } from "../ui/glass";
import { CardGrid, Header, IconButton, SearchBox, Tabs, TextButton, roomLeft, roomRight, underHeader, type Choice } from "../ui/kit";
import { count } from "../utils/format";

const SITES = Object.entries(LIVE_NAMES).map(([value, title]) => ({ value, title }));

const site = signal("huya");
const categories = signal<Record<string, LiveCategory[]>>({});
/** The words searched, kept from one site to the next. */
const query = signal("");
export function searchLive(words: string) {
  query.set(words);
  go("live");
}
const category = signal<Record<string, string>>({});
const rooms = pagers<LiveRoom>((key) => {
  const [live, id, chosen, words] = key.split("\n") as [string, string, string, string?];
  return numbered((page) => (words ? api.liveSearch(live, words, page) : api.liveRooms(live, id, chosen, page)), roomKey);
});

async function loadCategories(live: string) {
  if (untracked(categories)[live]?.length) return;
  try {
    const list = await api.liveCategories(live);
    categories.update((all) => ({ ...all, [live]: list }));
  } catch {
    // The rooms of every category show; coming back asks again.
    categories.update((all) => ({ ...all, [live]: [] }));
  }
}

/** One room of the four. */
function WallRoom(p: { slot: { room: LiveRoom; url: string } }) {
  const room = p.slot.room;
  const name = room.streamer || room.title;
  const heard = () => wallHeard() === roomKey(room);
  const error = signal("");
  const again = async () => {
    try {
      const { url } = await api.liveResolve(room.sub_platform, room.room_id);
      wallSlots.update((all) => all.map((s) => (roomKey(s.room) === roomKey(room) ? { room, url } : s)));
      error.set("");
    } catch (e) {
      error.set(message(e));
    }
  };
  // Two rows leave room for the list under them.
  const height = () => Math.max(180, Math.min(((windowSize().width - roomLeft() - roomRight()) / 2) * (9 / 16), (windowSize().height - underHeader() - 240) / 2));
  return (
    <View style={{ ...glass("panel"), width: "49%", height: height(), borderRadius: 16, overflow: "hidden", borderWidth: heard() ? 2 : 1, borderColor: heard() ? "#38bdf8" : "rgba(255,255,255,0.1)" }}>
      {error() ? (
        <View class="flex-1 items-center justify-center" style={{ gap: 8, paddingHorizontal: 16, paddingBottom: 32 }}>
          <Text class="text-[13px] text-foreground text-center line-clamp-2">{`这一路播放不了：${error()}`}</Text>
          <TextButton label={`重试${name}`} shown="重试" onPress={() => void again()} />
        </View>
      ) : (
        <Video src={p.slot.url} paused={wallPaused()} muted={!heard()} onError={(e) => error.set(e.message)} style={{ width: "100%", height: "100%", objectFit: "contain" }} />
      )}
      <View class="flex-row items-center justify-between" style={{ position: "absolute", left: 8, right: 8, bottom: 8, gap: 8, backgroundColor: "rgba(3,6,12,0.72)", borderRadius: 10, paddingHorizontal: 8 }}>
        <Button accessibilityLabel={`听${name}`} selected={heard()} onPress={() => wallHeard.set(roomKey(room))} class="flex-1 justify-center rounded focus-visible:ring-2 focus-visible:ring-ring" style={{ minHeight: 32, minWidth: 0 }}>
          <Text class="text-[12px] line-clamp-1" style={{ color: "#fff" }}>{`${heard() ? "正在听 · " : ""}${name}`}</Text>
        </Button>
        <Button accessibilityLabel={`移除${name}`} onPress={() => removeFromWall(room)} class="justify-center rounded focus-visible:ring-2 focus-visible:ring-ring" style={{ minHeight: 32 }}>
          <Text class="text-[12px] text-destructive">移除</Text>
        </Button>
      </View>
    </View>
  );
}

export function LiveScreen() {
  const chosen = () => category()[site()] ?? categories()[site()]?.[0]?.id ?? "";
  const list = () => rooms(query() ? `${site()}\n\n\n${query()}` : `${site()}\n${chosen()}\n${chosenIn(at())}`);
  const at = () => `live:${site()}\n${chosen()}`;
  const all = (): Choice[] => (categories()[site()] ?? []).map((c) => ({ value: c.id, title: c.name }));
  const choose = (c: string) => category.update((of) => ({ ...of, [site()]: c }));
  effect(() => void loadCategories(site()));
  effect(() => {
    const [live, id] = [site(), chosen()];
    if (!query() && categories()[live]) void askFilters(at(), () => api.liveFilters(live, id));
  });
  effect(() => {
    if (query() || categories()[site()]) return void list().start();
    // Categories that take long: every room meanwhile.
    const late = setTimeout(() => untracked(() => list().start()), 5000);
    return () => clearTimeout(late);
  });
  return (
    <View class="flex-1">
      <Header
        title="直播"
        lead={<Tabs items={SITES} value={site()} onChange={(s) => site.set(s)} />}
        channels={query() ? null : all()}
        channel={chosen()}
        onChannel={choose}
        filters={!query() && groupsIn(at()).length > 0 ? <FilterButton at={at()} /> : null}
      >
        <SearchBox placeholder="搜索直播间" value={query()} memory="live" onSubmit={(q) => query.set(q)} width={200} />
        <TextButton
          kind={wallMode() ? "primary" : undefined}
          label={wallMode() ? `四宫格 (${wallSlots().length}/4)` : "四宫格同屏"}
          onPress={() => wallMode.update((v) => !v)}
        />
        <IconButton icon="refresh" label="刷新" onPress={() => list().reload()} />
      </Header>
      {wallMode() && wallSlots().length > 0 ? (
        <View style={{ paddingTop: underHeader(), paddingLeft: roomLeft(), paddingRight: roomRight(), gap: 8 }}>
          <View class="flex-row items-center justify-between">
            <Text class="text-[13px] font-semibold text-foreground">四宫格（点名字听那一路）</Text>
            <View class="flex-row" style={{ gap: 8 }}>
              <TextButton label={wallPaused() ? "继续播放" : "全部暂停"} onPress={toggleWall} />
              <TextButton label="清空四宫格" onPress={() => wallSlots.set([])} />
              <TextButton label="收起" onPress={() => wallMode.set(false)} />
            </View>
          </View>
          <View class="flex-row flex-wrap" style={{ gap: 8 }}>
            {wallSlots().map((slot) => <WallRoom slot={slot} />)}
          </View>
        </View>
      ) : null}
      <CardGrid
        pager={list()}
        face={(r) => ({
          title: r.title,
          line: [r.streamer, r.category].filter(Boolean).join(" · "),
          cover: r.cover_url,
          tag: r.viewer_count > 0 ? `${count(r.viewer_count)} 热度` : undefined,
        })}
        keyOf={roomKey}
        stage="进入直播间"
        ratio={16 / 9}
        min={250}
        empty={query() ? "没有搜到正在直播的房间" : anyPicked(at()) ? "没有符合这些筛选的直播" : "现在没有直播"}
        onOpen={(r) => (untracked(wallMode) ? void addRoomToWall(r) : openRoom(r))}
      />
    </View>
  );
}
