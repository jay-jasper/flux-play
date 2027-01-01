import { List, Text, View, effect, signal, untracked } from "nsh";
import { Button } from "nsh/base";
import { api, type Album, type FilterOption, type Track } from "../bridge/engine";
import { signIn, signedIn } from "../stores/accounts";
import { openPage } from "../stores/anime";
import { PLATFORM_NAMES, go, type Screen } from "../stores/app";
import { playTrack, playing, resumeAlbum, toggleAudio, track } from "../stores/audio";
import { isFavorite, lastSeen, toggleFavorite } from "../stores/library";
import { anyPicked, askFilters, chosenIn, groupsIn } from "../stores/filters";
import { numbered, pagers } from "../stores/pager";
import { glass, lit, unlit } from "../ui/glass";
import { FilterButton } from "../ui/filters";
import { BOTTOM, BelowHeader, CardGrid, Cover, EDGE, Header, Icon, IconButton, Loading, Notice, SearchBox, Spinner, TextButton, Slot } from "../ui/kit";
import { clock, count } from "../utils/format";

/** What differs between the platforms of sound. */
interface Kind {
  categories: FilterOption[];
  /** What an album is called there, and who makes it. */
  album: string;
  maker: string;
  search: string;
}
const KINDS: Record<string, Kind> = {
  ximalaya: { categories: [{ id: "youshengshu", name: "有声书" }], album: "专辑", maker: "主播", search: "搜索专辑" },
  podcast: { categories: [{ id: "", name: "热门" }], album: "节目", maker: "作者", search: "搜索播客，或粘贴 RSS 地址" },
};

/** Where the user is on a platform's screen, kept while they are elsewhere. */
function makePlace(platform: string) {
  const kind = KINDS[platform]!;
  return {
    platform,
    kind,
    categories: signal(kind.categories),
    category: signal(kind.categories[0]!.id),
    query: signal(""),
    author: signal<{ id: string; name: string } | null>(null),
    open: signal<Album | null>(null),
  };
}
type Place = ReturnType<typeof makePlace>;
const places: Record<string, Place> = { ximalaya: makePlace("ximalaya"), podcast: makePlace("podcast") };

/** What an account adds to 喜马拉雅, after the first category. */
const MINE: FilterOption[] = [{ id: "my:follow", name: "订阅" }, { id: "my:bought", name: "已购" }];

/** Counts the sign-ins and sign-outs: another account hears other tracks. */
const era = signal(0);
const ofEra = (key: string) => (key.startsWith("ximalaya\n") ? `${key}\n${era()}` : key);
/** The user signed in to 喜马拉雅 or out of it. */
export function audioAccountChanged() {
  const at = places.ximalaya!;
  if (!untracked(() => signedIn("ximalaya")) && untracked(at.category).startsWith("my:")) at.category.set(untracked(at.categories)[0]!.id);
  era.update((n) => n + 1);
}

// The platform; `find`, `by` or `feed`; the words, author or category; then the chosen filters.
export const albums = (key: string) => keptAlbums(ofEra(key));
const keptAlbums = pagers<Album>((key) => {
  const [platform, kind, what, chosen] = key.split("\n") as [string, string, string, string];
  return numbered((page) => {
    if (kind === "by") return api.albumsOf(platform, what, page);
    return kind === "find" ? api.findAlbums(platform, what, chosen, page) : api.albums(platform, what, chosen, page);
  }, (a) => a.id);
});

const screenOf = (platform: string): Screen => (platform === "podcast" ? "podcast" : "audio");
export function searchAudio(platform: string, words: string) {
  const at = places[platform]!;
  at.author.set(null);
  at.open.set(null);
  at.query.set(words);
  go(screenOf(platform));
}
export function openAlbum(platform: string, album: Album) {
  places[platform]!.open.set(album);
  go(screenOf(platform));
}

async function loadCategories(at: Place) {
  if (untracked(at.categories).length > 1) return;
  try {
    at.categories.set(await api.audioCategories(at.platform));
  } catch {
    // The first one still shows; coming back asks again.
  }
}

/** A track with its page, which finds it again later. */
interface Row {
  track: Track;
  page: number;
}
const trackLists = (key: string) => keptTracks(ofEra(key));
const keptTracks = pagers<Row>((key) => {
  const [platform, album] = key.split("\n") as [string, string];
  return numbered(async (page) => (await api.tracks(platform, album, page)).map((t) => ({ track: t, page })), (r) => r.track.id);
});

function AlbumView(p: { at: Place }) {
  const { platform, kind, open, author } = p.at;
  const album = { ...open()!, platform };
  const rows = () => trackLists(`${platform}\n${album.id}`);
  effect(() => rows().start());
  const saved = () => isFavorite(platform, album.id);
  const locked = () => rows().items().length > 0 && rows().items().every((r) => !r.track.is_free);
  const someLocked = () => platform === "ximalaya" && rows().items().some((r) => !r.track.is_free);
  function play(row: Row) {
    if (!row.track.is_free) return ask(row.track);
    if (untracked(track)?.id === row.track.id) return toggleAudio();
    const same = untracked(() => rows().items()).filter((r) => r.page === row.page).map((r) => r.track);
    void playTrack(album, same, same.indexOf(row.track), row.page);
  }
  /** What is not given here may be for an account, and then on its own page. */
  function ask(t: Track) {
    if (!untracked(() => signedIn(platform))) return void signIn(platform);
    openPage({ site: platform, name: PLATFORM_NAMES[platform]!, url: `https://www.ximalaya.com/sound/${t.id}` }, t.title, "点页面里的播放键收听；页面出错时重新载入");
  }
  return (
    <View class="flex-1">
      <View class="flex-row gap-5" style={{ paddingBottom: 20 }}>
        <IconButton icon="back" label="返回列表" onPress={() => open.set(null)} />
        <View style={{ width: 120 }}>
          <Cover url={album.cover_url} ratio={1} />
        </View>
        <View class="flex-1" style={{ gap: 6 }}>
          <Text class="text-[20px] font-semibold text-foreground line-clamp-2">{album.title}</Text>
          <Text class="text-[13px] text-foreground opacity-75">
            {[album.author, album.track_count > 0 ? `${album.track_count} 集` : "", album.play_count > 0 ? `${count(album.play_count)} 次播放` : ""].filter(Boolean).join(" · ")}
          </Text>
          <Text class="text-[13px] text-foreground opacity-75 line-clamp-2" style={{ lineHeight: 20 }}>
            {album.summary}
          </Text>
          <View class="flex-row gap-2" style={{ marginTop: 4 }}>
            <TextButton
              kind="primary"
              icon="play"
              disabled={locked()}
              label={lastSeen(platform, album.id) ? "继续听" : "从头听"}
              onPress={() => void resumeAlbum(album)}
            />
            <TextButton
              icon={saved() ? "heart-filled" : "heart"}
              label={saved() ? "已收藏" : "收藏"}
              onPress={() =>
                toggleFavorite({ category: "audio", platform, item_id: album.id, title: album.title, author: album.author, cover_url: album.cover_url })
              }
            />
            {album.author_id ? (
              <TextButton
                icon="user"
                label={`${kind.maker}的其他${kind.album}`}
                onPress={() => {
                  author.set({ id: album.author_id, name: album.author || `这位${kind.maker}` });
                  open.set(null);
                }}
              />
            ) : null}
          </View>
        </View>
      </View>
      {someLocked() ? (
        <View class="flex-row items-center bg-muted rounded-xl" style={{ minHeight: 48, paddingLeft: 16, paddingRight: 8, paddingVertical: 8, marginBottom: 8, gap: 12 }}>
          <Text class="flex-1 text-[13px] text-foreground" style={{ lineHeight: 20 }}>
            {signedIn(platform) ? "标着“付费”的，喜马拉雅没有把声音给到这里。点一下打开它的网页，会员和买过的可以在网页里听。" : "标着“付费”的要会员或购买后才能听。你有会员或买过的话，可以登录后再试。"}
          </Text>
          {signedIn(platform) ? null : <TextButton kind="primary" label="登录喜马拉雅" onPress={() => void signIn(platform)} />}
        </View>
      ) : null}
      <List
        class="flex-1"
        style={{ ...glass("panel"), borderRadius: 24, overflow: "hidden", marginBottom: EDGE }}
        each={rows().items()}
        keyExtractor={(r) => r.track.id}
        estimatedItemSize={40}
        onLoadMore={() => rows().more()}
        contentStyle={{ padding: 8, paddingBottom: track() ? BOTTOM : 8 }}
        empty={() => <Slot>{() => (rows().loading() ? (
            <Loading />
          ) : rows().error() ? (
            <Notice title="没能加载" detail={rows().error()} action="重试" onAction={() => rows().reload()} />
          ) : (
            <Notice title="这里还没有内容" />
          ))}</Slot>}
        footer={() => <Slot>{() => (rows().loadingMore() ? <View class="items-center py-3"><Spinner /></View> : null)}</Slot>}
      >
        {(r) => (
          <Button
            accessibilityLabel={r().track.title}
            disabled={!r().track.is_free && platform !== "ximalaya"}
            selected={track()?.id === r().track.id}
            onPress={() => play(r())}
            class={`flex-row items-center gap-3 rounded-xl px-3 ${track()?.id === r().track.id ? "" : "hover:bg-muted"}`}
            style={{ height: 40, ...(track()?.id === r().track.id ? lit() : unlit) }}
          >
            {track()?.id === r().track.id ? (
              <View style={{ width: 28 }}>
                <Icon name={playing() ? "pause" : "play"} size={18} tone="accent" />
              </View>
            ) : (
              <Text class="text-[13px] text-muted-foreground tabular-nums" style={{ width: 28 }}>
                {String(r().track.index)}
              </Text>
            )}
            <Text class={`flex-1 text-[14px] line-clamp-1 ${r().track.is_free ? "text-foreground" : "text-muted-foreground"}`}>
              {r().track.title}
            </Text>
            <Text class="text-[12px] text-muted-foreground tabular-nums">
              {r().track.is_free ? clock(r().track.duration_secs) : "付费"}
            </Text>
          </Button>
        )}
      </List>
    </View>
  );
}

export function AudioScreen(p: { platform: string }) {
  const place = places[p.platform]!;
  const { platform, kind, categories, category, query, author, open } = place;
  const scope = () => (query() ? "search" : category());
  const at = () => `${platform}\n${scope()}`;
  const list = () => {
    if (author()) return albums(`${platform}\nby\n${author()!.id}\n`);
    return albums(`${platform}\n${query() ? `find\n${query()}` : `feed\n${category()}`}\n${chosenIn(at())}`);
  };
  const filtered = () => !author() && anyPicked(at());
  const items = () => {
    const [first, ...others] = categories();
    const mine = platform === "ximalaya" && signedIn(platform) ? MINE : [];
    return [first!, ...mine, ...others].map((c) => ({ value: c.id, title: c.name }));
  };
  void loadCategories(place);
  effect(() => {
    const of = scope();
    void askFilters(at(), () => api.filters(platform, of));
  });
  effect(() => list().start());
  return (
    <View class="flex-1">
      <Header
        title={PLATFORM_NAMES[platform]!}
        channels={open() ? null : items()}
        channel={category()}
        onChannel={(c) => category.set(c)}
        note={
          open() ? null : author() ? (
            <View class="flex-row items-center" style={{ gap: 8 }}>
              <Text class="text-[13px] text-foreground">{`${author()!.name} 的${kind.album}`}</Text>
              <TextButton label="返回" onPress={() => author.set(null)} />
            </View>
          ) : query() ? (
            <Text class="text-[13px] text-foreground">{`“${query()}” 的搜索结果`}</Text>
          ) : null
        }
        filters={!open() && !author() && groupsIn(at()).length > 0 ? <FilterButton at={at()} /> : null}
      >
        <SearchBox
          placeholder={kind.search}
          value={query()}
          memory={platform}
          suggest={(q) => api.suggest(platform, q)}
          onSubmit={(q) => {
            author.set(null);
            open.set(null);
            query.set(q);
          }}
        />
      </Header>
      {open() ? (
        <BelowHeader>
          <AlbumView at={place} />
        </BelowHeader>
      ) : (
        <CardGrid
          pager={list()}
          face={(a) => ({
            title: a.title,
            line: [a.author, a.track_count > 0 ? `${a.track_count} 集` : ""].filter(Boolean).join(" · "),
            cover: a.cover_url,
            tag: a.is_paid ? "付费" : a.play_count > 0 ? `${count(a.play_count)} 次播放` : undefined,
          })}
          keyOf={(a) => a.id}
          stage={query() || author() || filtered() ? undefined : `打开${kind.album}`}
          ratio={1}
          min={180}
          empty={filtered() ? `没有符合这些筛选的${kind.album}` : query() ? "没有搜到" : "这里暂时没有内容"}
          onOpen={(a) => open.set(a)}
        />
      )}
    </View>
  );
}
