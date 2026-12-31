import { Text, View, effect, signal, untracked } from "nsh";
import { api, type MediaItem } from "../bridge/engine";
import { PageSearch } from "../components/PageSearch";
import { SIGN_INS, signIn, signedIn } from "../stores/accounts";
import { PLATFORM_NAMES } from "../stores/app";
import { authors, showAuthor } from "../stores/browse";
import { anyPicked, askFilters, chosenIn, groupsIn } from "../stores/filters";
import { PLAYS_FIRST, channel, channelsOf, enter, entering, homeOf, lists, playEntered, query } from "../stores/feeds";
import type { Pager } from "../stores/pager";
import { openVideo } from "../stores/player";
import { playFirst, setSwitch } from "../stores/prefs";
import { FilterButton } from "../ui/filters";
import { videoFace } from "../ui/items";
import { PAGE_SEARCH } from "../web/video";
import { BelowHeader, CardGrid, Header, IconButton, SearchBox, Loading, TextButton } from "../ui/kit";

/** What to know about a platform while its own page is searched. */
const PAGE_NOTES: Record<string, string> = {
  hongguo: "这是红果网页的搜索结果，可能要先通过验证；点一部短剧就在这里播放。",
  tiktok: "没登录时只有同名话题下的视频，点一个就在这里播放。",
  douyin: "没登录时只能在抖音的网页里搜索，可能要先通过验证。",
};

/** Portrait covers for the short videos and dramas. */
const PORTRAIT = new Set(["douyin", "tiktok", "hongguo", "renren"]);

/** The words whose results are shown in 红果's own page: the app itself gets only the closest ten. */
const wholeSearch = signal("");

export function VideoScreen(p: { platform: string }) {
  const platform = p.platform;
  const searched = () => query()[platform] ?? "";
  const author = () => authors()[platform] ?? null;
  const at = () => `${platform}\n${searched() ? "search" : (channel()[platform] ?? "")}`;
  const list = (): Pager<MediaItem> => {
    if (author()) return lists(`${platform}\nauthor\n${author()!.id}\n`);
    if (searched()) return lists(`${platform}\nsearch\n${searched()}\n${chosenIn(at())}`);
    return homeOf(platform);
  };
  /** Only the platform's own page searches for a visitor. */
  const inPage = () => {
    if (author() || !searched() || !PAGE_SEARCH[platform]) return false;
    if (platform === "hongguo") return wholeSearch() === searched();
    return !(platform === "douyin" && signedIn("douyin"));
  };
  effect(() => {
    if (!inPage()) list().start();
  });
  effect(() => playEntered(platform));
  const scope = () => at().slice(platform.length + 1);
  effect(() => {
    const [where, of] = [at(), scope()];
    if (!author() && !inPage()) void askFilters(where, () => api.filters(platform, of));
  });
  const portrait = () => PORTRAIT.has(platform) || (!author() && !searched() && scope().startsWith("pgc:"));
  function note() {
    if (author()) {
      return (
        <View class="flex-row items-center" style={{ gap: 8 }}>
          <Text class="text-[13px] text-foreground line-clamp-1" style={{ flexShrink: 1 }}>{`${author()!.name} 的视频`}</Text>
          <TextButton label="返回" onPress={() => showAuthor(platform, null)} />
        </View>
      );
    }
    if (!searched()) return null;
    return (
      <View class="flex-row items-center" style={{ gap: 8 }}>
        <Text class="text-[13px] text-foreground line-clamp-1" style={{ flexShrink: 1 }}>
          {inPage() ? (platform === "tiktok" && signedIn(platform) ? "TikTok 的搜索结果，点一个就在这里播放。" : PAGE_NOTES[platform]!) : platform === "hongguo" ? `红果为 “${searched()}” 推荐的短剧` : `“${searched()}” 的搜索结果`}
        </Text>
        {inPage() && platform !== "hongguo" && SIGN_INS[platform] && !signedIn(platform) ? (
          <TextButton label="登录" onPress={() => void signIn(platform)} />
        ) : null}
        {platform === "hongguo" ? (
          <TextButton
            label={inPage() ? "返回" : "在网页里看全部"}
            onPress={() => wholeSearch.set(inPage() ? "" : searched())}
          />
        ) : null}
      </View>
    );
  }
  const filtered = () => !author() && anyPicked(at());
  return (
    <View class="flex-1">
      <Header
        title={PLATFORM_NAMES[platform]!}
        channels={channelsOf(platform)}
        channel={channel()[platform] ?? ""}
        onChannel={(c) => channel.update((all) => ({ ...all, [platform]: c }))}
        note={note()}
        filters={!author() && !inPage() && groupsIn(at()).length > 0 ? <FilterButton at={at()} /> : null}
      >
        <SearchBox
          placeholder={`搜索${PLATFORM_NAMES[platform]}`}
          value={searched()}
          memory={platform}
          suggest={(q) => api.suggest(platform, q)}
          onSubmit={(q) => {
            showAuthor(platform, null);
            wholeSearch.set("");
            query.update((all) => ({ ...all, [platform]: q }));
          }}
        />
        {PLAYS_FIRST.has(platform) ? (
          <IconButton
            icon="play"
            label="直接播放"
            onPress={() => {
              setSwitch(playFirst, true);
              showAuthor(platform, null);
              query.update((all) => ({ ...all, [platform]: "" }));
              enter(platform);
            }}
          />
        ) : null}
        <IconButton icon="refresh" label="刷新" onPress={() => list().reload()} />
      </Header>
      {inPage() ? <PageSearch platform={platform} words={searched()} /> : entering() === platform ? <BelowHeader><Loading page /></BelowHeader> : <CardGrid
        pager={list()}
        platform={platform}
        face={videoFace}
        keyOf={(i) => i.id}
        stage={searched() || author() || filtered() ? undefined : "立即播放"}
        ratio={portrait() ? 3 / 4 : 16 / 10}
        min={portrait() ? 180 : 250}
        empty={filtered() ? "没有符合这些筛选的内容" : searched() ? "没有搜到" : "这里暂时没有内容"}
        onOpen={(_, i) => openVideo(list().items(), i, { from: list() })}
      />}
    </View>
  );
}
