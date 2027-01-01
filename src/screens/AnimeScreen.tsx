import { Scroll, Text, View, effect, openUrl, signal, untracked, windowSize } from "nsh";
import { Button } from "nsh/base";
import { api, type MediaItem, type Place } from "../bridge/engine";
import { about, aired, animeId, askNews, best, cacheWholeSeason, checkAgain, choose, chooseSite, closeAnime, dated, failed, fans, links, looking, nextPart, openAnime, parts, playPart, ranked, reloadAnime, seen, sources, usedSite, type Source } from "../stores/anime";
import { go } from "../stores/app";
import { lists } from "../stores/feeds";
import { anyPicked, askFilters, chosenIn, groupsIn } from "../stores/filters";
import { favorites, isFavorite, toggleFavorite } from "../stores/library";
import type { Pager } from "../stores/pager";
import { openVideo } from "../stores/player";
import { videoFace } from "../ui/items";
import { FilterButton } from "../ui/filters";
import { glass, lit, unlit } from "../ui/glass";
import { BOTTOM, CardGrid, Cover, Failure, Header, Icon, IconButton, Loading, Logo, SearchBox, Spinner, TextButton, roomLeft, roomRight, underHeader, type CardFace } from "../ui/kit";
import { isSearch } from "../stores/sites";
import { openRules } from "./SourcesScreen";
import { clock, count } from "../utils/format";

const DAYS = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
const today = String(new Date().getDay() || 7);
const CHANNELS = [
  ...DAYS.map((d, i) => ({ value: String(i + 1), title: String(i + 1) === today ? `今天 ${d}` : d })),
  { value: "mine", title: "我的追番" },
  { value: "all", title: "找番" },
  { value: "official", title: "官方频道" },
];

const channel = signal(today);
const words = signal("");
export function searchAnime(q: string) {
  closeAnime();
  words.set(q);
  go("anime");
}

/** What the user follows, as a list like the others. */
const mine: Pager<MediaItem> = {
  items: () =>
    favorites()
      .filter((f) => f.platform === "bangumi")
      .map((f) => ({ id: f.item_id, platform: "bangumi", title: f.title, author: f.author, author_id: "", cover_url: f.cover_url, duration_secs: 0, like_count: 0, comment_count: 0, tags: [], episode_count: null })),
  loading: () => false,
  loadingMore: () => false,
  error: () => "",
  hasMore: () => false,
  start: () => undefined,
  reload: () => undefined,
  more: () => undefined,
};

/** What the user follows, with how far it is and they are. */
function mineFace(i: MediaItem): CardFace {
  const out = aired()[i.id] ?? 0;
  const at = seen()[i.id];
  const own = at ? `看到第 ${at.n} 话` : "还没开始看";
  const fresh = out > 0 && out > (at ? at.n : 0);
  return { title: i.title, line: out > 0 ? `${own} · 更新到第 ${out} 话` : own, cover: i.cover_url, tag: fresh && at ? `新 ${out - at.n} 话` : undefined };
}

function face(i: MediaItem): CardFace {
  return { title: i.title, line: i.author ? `${i.author} 开播` : "日期未定", cover: i.cover_url, tag: i.tags[0] };
}

const Heading = (p: { text: string; note?: string }) => (
  <View class="flex-row items-center" style={{ gap: 8, minHeight: 24 }}>
    <Text class="text-[16px] font-semibold text-foreground">{p.text}</Text>
    {p.note ? <Text class="flex-1 text-[12px] text-muted-foreground line-clamp-1">{p.note}</Text> : null}
  </View>
);

const REGIONS: Record<string, string> = { CN: "中国大陆", HK: "香港", MO: "澳门", TW: "台湾", JP: "日本", SG: "新加坡", MY: "马来西亚" };
/** Where a site is licensed, in a few words. */
function regionsOf(p: Place): string {
  const named = p.regions.map((r) => REGIONS[r]).filter(Boolean);
  if (p.regions.length === 0) return "";
  return p.regions.length > named.length || named.length > 3 ? `限${named.slice(0, 2).join("、") || "部分"}等地区` : `限${named.join("、")}`;
}

const CARD = { width: 252, minHeight: 56, paddingHorizontal: 12, gap: 12 };

/** A source with whether it plays; pressed, it is the one used. */
function SourceCard(p: { of: Source }) {
  const s = p.of;
  const used = () => best()?.key === s.key;
  const said = s.state === "checking" ? "正在检查" : s.state === "bad" ? s.why : [s.page ? "网页播放" : s.torrent ? "BT 播放" : "可以播放", s.parts.length > 1 ? `${s.parts.length} 话` : ""].filter(Boolean).join(" · ");
  return (
    <Button
      accessibilityLabel={s.state === "bad" ? `重新检查${s.name}` : `用${s.name}播放`}
      selected={used()}
      onPress={() => (s.state === "bad" ? checkAgain(s) : choose(s.key))}
      class="flex-row items-center rounded-2xl hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
      style={{ ...CARD, ...(used() ? lit() : unlit) }}
    >
      <Logo platform={s.platform} size={22} />
      <View class="flex-1" style={{ minWidth: 0 }}>
        <Text class={`text-[14px] line-clamp-1 ${s.state === "bad" ? "text-muted-foreground" : "text-foreground font-medium"}`}>{s.name}</Text>
        <Text class={`text-[12px] line-clamp-1 ${s.state === "ok" ? "text-primary" : "text-muted-foreground"}`}>{said}</Text>
      </View>
      {s.state === "checking" ? <Spinner /> : s.state === "bad" ? <Icon name="refresh" size={16} tone="muted" /> : null}
    </Button>
  );
}

/** An official site, whose page opens in the app. */
function SiteCard(p: { of: Place }) {
  const used = () => usedSite()?.site === p.of.site;
  return (
    <Button
      accessibilityLabel={`用${p.of.name}看`}
      selected={used()}
      onPress={() => chooseSite(p.of)}
      class="flex-row items-center rounded-2xl hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
      style={{ ...CARD, ...(used() ? lit() : unlit) }}
    >
      <Icon name="globe" size={22} />
      <View class="flex-1" style={{ minWidth: 0 }}>
        <Text class="text-[14px] font-medium text-foreground line-clamp-1">{p.of.name}</Text>
        <Text class="text-[12px] text-muted-foreground line-clamp-1">{[isSearch(p.of) ? "在它的网站里找" : "官网页面", regionsOf(p.of)].filter(Boolean).join(" · ")}</Text>
      </View>
    </Button>
  );
}

const showBadSources = signal(false);

function Places() {
  const none = () => sources().length === 0 && links().length === 0 && looking() === 0;
  const good = () => ranked().filter((s) => s.state !== "bad");
  const bad = () => ranked().filter((s) => s.state === "bad");
  return (
    <View style={{ ...glass("panel"), borderRadius: 24, padding: 20, gap: 12 }}>
      <View class="flex-row items-center" style={{ gap: 8 }}>
        <View class="flex-1"><Heading text="选择片源" note={looking() > 0 ? "还在找更多片源" : best() ? "放不了的时候会自动换下一个" : undefined} /></View>
        {bad().length > 0 ? (
          <TextButton
            label={showBadSources() ? "收起不可用源" : `展开 ${bad().length} 个不可用源`}
            shown={showBadSources() ? "收起不可用" : `不可用 (${bad().length})`}
            onPress={() => showBadSources.update((v) => !v)}
          />
        ) : null}
        <TextButton label="添加片源" onPress={openRules} />
      </View>
      {looking() > 0 && sources().length === 0 && links().length === 0 ? <View class="flex-row items-center" style={{ height: 56, gap: 8 }}><Spinner /></View> : null}
      <View class="flex-row flex-wrap" style={{ gap: 8 }}>
        {() => good().map((s) => <SourceCard of={s} />)}
        {() => links().map((l) => <SiteCard of={l} />)}
        {() => (showBadSources() ? bad().map((s) => <SourceCard of={s} />) : [])}
      </View>
      {none() ? <Text class="text-[13px] text-muted-foreground" style={{ lineHeight: 20 }}>没有找到整部的片源。可以在我的片源里添加片源规则，或把自己的文件夹加到本地视频。</Text> : null}
    </View>
  );
}

function Fans() {
  return (
    <View style={{ ...glass("panel"), borderRadius: 24, padding: 20, gap: 8 }}>
      <Heading text="相关视频" />
      {() =>
        fans().slice(0, 6).map((i) => (
          <Button
            accessibilityLabel={`播放 ${i.title}`}
            onPress={() => openVideo([i], 0)}
            class="flex-row items-center rounded-xl hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring"
            style={{ minHeight: 40, paddingHorizontal: 12, gap: 12 }}
          >
            <Logo platform={i.platform} size={16} />
            <Text class="flex-1 text-[13px] text-foreground line-clamp-1">{i.title}</Text>
            <Text class="text-[12px] text-muted-foreground line-clamp-1" style={{ maxWidth: 220 }}>
              {[i.author, i.duration_secs > 0 ? clock(i.duration_secs) : ""].filter(Boolean).join(" · ")}
            </Text>
          </Button>
        ))
      }
    </View>
  );
}

function Parts() {
  const at = () => seen()[animeId()];
  return (
    <View style={{ ...glass("panel"), borderRadius: 24, padding: 20, gap: 12 }}>
      <View class="flex-row items-center" style={{ gap: 8 }}>
        <View class="flex-1">
          <Heading text={`剧集 ${parts().length}`} note={best() ? `点一话，在${best()!.name}播放` : usedSite() ? `点一话，打开${usedSite()!.name}的页面` : undefined} />
        </View>
        {best() && !best()!.page ? <TextButton icon="download" label="缓存整季" onPress={() => void cacheWholeSeason()} /> : null}
      </View>
      <View class="flex-row flex-wrap" style={{ gap: 8 }}>
        {() =>
          parts().map((e) => {
            const { date, name, later } = dated(e);
            const past = () => (at() ? e.index < at()!.n || (e.index === at()!.n && at()!.done) : false);
            return (
              <Button
                accessibilityLabel={`第 ${e.index} 话`}
                disabled={later || !(best() || usedSite())}
                onPress={() => playPart(e.index)}
                class={`flex-row items-center rounded-xl hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring ${at()?.n === e.index ? "bg-accent" : "bg-muted"}`}
                style={{ width: 252, height: 48, paddingHorizontal: 12, gap: 12, opacity: later ? 0.5 : 1 }}
              >
                <Text class={`text-[14px] font-semibold tabular-nums ${at()?.n === e.index ? "text-primary" : past() ? "text-muted-foreground" : "text-foreground"}`} style={{ minWidth: 20 }}>{String(e.index)}</Text>
                <View class="flex-1" style={{ minWidth: 0 }}>
                  <Text class={`text-[13px] line-clamp-1 ${past() ? "text-muted-foreground" : "text-foreground"}`}>{name || "标题还没有公布"}</Text>
                  {date ? <Text class="text-[12px] text-muted-foreground">{later ? `${date} 播出` : date}</Text> : null}
                </View>
              </Button>
            );
          })
        }
      </View>
    </View>
  );
}

function Detail() {
  const it = () => about()!;
  const more = (key: string) => it().extra?.[key] ?? "";
  const follows = () => isFavorite("bangumi", it().item.id);
  const facts = () =>
    [more("kind"), more("episodes") && more("episodes") !== "0" ? `${more("episodes")} 话` : "", more("date") ? `${more("date")} 开播` : "", more("weekday") ? `${more("weekday")}更新` : ""].filter(Boolean).join(" · ");
  const makers = () => [more("studio") ? `动画制作 ${more("studio")}` : "", more("director") ? `导演 ${more("director")}` : "", more("origin") ? `原作 ${more("origin")}` : ""].filter(Boolean).join("\n");
  const whole = signal(false);
  const long = () => it().description.length > 160 || it().description.split("\n").length > 3;
  return (
    <Scroll class="flex-1" contentStyle={{ paddingTop: underHeader(), paddingLeft: roomLeft(), paddingRight: roomRight(), paddingBottom: BOTTOM, gap: 20 }}>
      <View class="flex-row" style={{ gap: 24 }}>
        <View style={{ width: windowSize().width < 1000 ? 168 : 216, flexShrink: 0 }}>
          <Cover url={it().item.cover_url} ratio={0.71} radius={20} />
        </View>
        <View class="flex-1" style={{ gap: 12, minWidth: 0 }}>
          <View style={{ gap: 4 }}>
            <Text class="text-[20px] font-bold text-foreground" style={{ lineHeight: 28, userSelect: "text" }}>{it().item.title}</Text>
            {more("original") && more("original") !== it().item.title ? (
              <Text class="text-[13px] text-foreground opacity-75" style={{ userSelect: "text" }}>{more("original")}</Text>
            ) : null}
          </View>
          <View class="flex-row items-center" style={{ gap: 12 }}>
            {more("score") ? <Text class="text-[20px] font-bold text-primary">{more("score")}</Text> : null}
            <Text class="text-[13px] text-foreground opacity-75">
              {[more("rank") && more("rank") !== "0" ? `第 ${more("rank")} 名` : "", Number(more("votes")) > 0 ? `${count(Number(more("votes")))} 人评分` : "还没有评分"].filter(Boolean).join(" · ")}
            </Text>
          </View>
          <Text class="text-[13px] text-foreground">{facts()}</Text>
          {makers() ? <Text class="text-[13px] text-foreground opacity-75" style={{ lineHeight: 20 }}>{makers()}</Text> : null}
          <View class="flex-row flex-wrap" style={{ gap: 6 }}>
            {() =>
              more("tags").split("\n").filter(Boolean).map((t) => (
                <View class="bg-muted rounded-full justify-center" style={{ paddingHorizontal: 12, height: 24 }}>
                  <Text class="text-[12px] text-foreground">{t}</Text>
                </View>
              ))
            }
          </View>
          <View class="flex-row" style={{ gap: 8 }}>
            <TextButton
              kind="primary"
              icon="play"
              disabled={!best() && !usedSite()}
              label={usedSite() ? `在${usedSite()!.name}看` : !best() ? (looking() > 0 || sources().some((s) => s.state === "checking") ? "正在找片源" : "没有能放的片源") : seen()[it().item.id] ? `继续看第 ${nextPart()} 话` : "开始看"}
              onPress={() => playPart(nextPart())}
            />
            <TextButton
              kind="plain"
              icon={follows() ? "heart-filled" : "heart"}
              label={follows() ? "已追番" : "追番"}
              onPress={() => toggleFavorite({ category: "video", platform: "bangumi", item_id: it().item.id, title: it().item.title, author: more("date"), cover_url: it().item.cover_url })}
            />
            {more("url") ? <TextButton icon="globe" label="番组计划网页" onPress={() => void openUrl(more("url"))} /> : null}
          </View>
        </View>
      </View>
      {it().description ? (
        <View style={{ maxWidth: 860, gap: 4, alignItems: "flex-start" }}>
          <Text class={`text-[14px] text-foreground ${whole() ? "" : "line-clamp-3"}`} style={{ lineHeight: 23, userSelect: "text" }}>{it().description}</Text>
          {long() ? (
            <Button
              accessibilityLabel={whole() ? "收起简介" : "展开简介"}
              onPress={() => whole.update((w) => !w)}
              class="rounded-full px-3 h-7 justify-center hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
              style={{ marginLeft: -12 }}
            >
              <Text class="text-[12px] text-primary font-medium">{whole() ? "收起" : "展开全部"}</Text>
            </Button>
          ) : null}
        </View>
      ) : null}
      <Places />
      {parts().length > 0 ? <Parts /> : null}
      {fans().length > 0 ? <Fans /> : null}
    </Scroll>
  );
}

export function AnimeScreen() {
  const at = () => `bangumi\n${channel()}`;
  const list = (): Pager<MediaItem> => {
    if (words()) return lists(`bangumi\nsearch\n${words()}\n`);
    if (channel() === "official") return lists("youtube\nfeed\nofficial\n");
    return channel() === "mine" ? mine : lists(`bangumi\nfeed\n${channel()}\n${chosenIn(at())}`);
  };
  effect(() => {
    if (!animeId()) list().start();
  });
  const official = () => channel() === "official" && !words();
  effect(() => {
    favorites();
    if (channel() === "mine" && !animeId()) void untracked(askNews);
  });
  effect(() => {
    if (channel() === "all") void askFilters(at(), () => api.filters("bangumi", "all"));
  });
  const filtered = () => !words() && anyPicked(at());
  function note() {
    if (animeId()) {
      return (
        <View class="flex-row items-center" style={{ gap: 8 }}>
          <TextButton icon="back" label="返回" onPress={closeAnime} />
          <Text class="text-[13px] text-foreground line-clamp-1" style={{ flexShrink: 1 }}>{about()?.item.title ?? ""}</Text>
        </View>
      );
    }
    return words() ? <Text class="text-[13px] text-foreground line-clamp-1">{`“${words()}” 的搜索结果`}</Text> : null;
  }
  return (
    <View class="flex-1">
      <Header
        title="追番"
        channels={CHANNELS}
        channel={channel()}
        onChannel={(c) => channel.set(c)}
        note={note()}
        filters={!animeId() && !words() && channel() === "all" && groupsIn(at()).length > 0 ? <FilterButton at={at()} /> : null}
      >
        <SearchBox
          placeholder="搜索动画"
          value={words()}
          memory="bangumi"
          onSubmit={(q) => {
            closeAnime();
            words.set(q);
          }}
        />
        {animeId() ? null : <IconButton icon="refresh" label="刷新" onPress={() => list().reload()} />}
      </Header>
      {!animeId() ? (
        <CardGrid
          pager={list()}
          face={(i) => (official() ? videoFace(i) : channel() === "mine" && !words() ? mineFace(i) : face(i))}
          keyOf={(i) => i.id}
          ratio={official() ? 16 / 9 : 0.71}
          min={official() ? 220 : 180}
          empty={words() ? "没有搜到" : filtered() ? "没有符合这些筛选的动画" : channel() === "mine" ? "还没有追番" : "这一天没有更新"}
          emptyDetail={!words() && channel() === "mine" ? "打开一部动画，点追番，它就会收在这里。" : undefined}
          onOpen={(i, at) => (official() ? openVideo(list().items(), at) : openAnime(i.id))}
        />
      ) : about() ? (
        <Detail />
      ) : failed() ? (
        <Failure page error={failed()} onRetry={reloadAnime} />
      ) : (
        <Loading page />
      )}
    </View>
  );
}
