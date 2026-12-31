import { View, effect, signal, untracked } from "nsh";
import { api, type LiveCategory, type LiveRoom } from "../bridge/engine";
import { go } from "../stores/app";
import { LIVE_NAMES, openRoom, roomKey } from "../stores/live";
import { askFilters, anyPicked, chosenIn, groupsIn } from "../stores/filters";
import { numbered, pagers } from "../stores/pager";
import { FilterButton } from "../ui/filters";
import { CardGrid, Header, IconButton, SearchBox, Tabs, type Choice } from "../ui/kit";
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
  if (untracked(categories)[live]) return;
  try {
    const list = await api.liveCategories(live);
    categories.update((all) => ({ ...all, [live]: list }));
  } catch {
    // The rooms of every category still show; coming back asks again.
  }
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
    if (query() || categories()[site()]) list().start();
  });
  // Without categories, every room.
  const late = setTimeout(() => untracked(() => list().start()), 5000);
  effect(() => {
    if (categories()[site()]) clearTimeout(late);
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
        <IconButton icon="refresh" label="刷新" onPress={() => list().reload()} />
      </Header>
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
        onOpen={(r) => openRoom(r)}
      />
    </View>
  );
}
