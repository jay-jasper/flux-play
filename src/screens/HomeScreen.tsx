import { Scroll, Text, View, computed, effect, untracked, windowSize } from "nsh";
import { Button } from "nsh/base";
import { api } from "../bridge/engine";
import { PLATFORM_NAMES } from "../stores/app";
import { spinBlindBox } from "../stores/blindbox";
import { openProxy, unreached } from "../stores/reach";
import { searchOn } from "../stores/feeds";
import { askSources, foundShelves, homeKind, homeShelves, homeWords, pageOnly, type Kind, type Shelf } from "../stores/home";
import { loadHistory } from "../stores/library";
import { lightUp } from "../ui/hover";
import { BOTTOM, Header, Icon, IconButton, Logo, Notice, SearchBox, Spinner, TextButton, Tile, roomLeft, roomRight, underHeader, type Choice } from "../ui/kit";

const KINDS: Choice<Kind>[] = [
  { value: "all", title: "全部" },
  { value: "video", title: "视频" },
  { value: "show", title: "动漫影视" },
  { value: "live", title: "直播" },
  { value: "sound", title: "有声" },
];

/** Every line is as high, whatever its covers' shape. */
const HIGH = 196;
/** Around the covers, so that a raised one and its light are not cut. */
const AIR = 56;
/** That much of it is over the lines above and below. */
const OVER = 40;

function search(words: string) {
  homeKind.set("all");
  homeWords.set(words);
}

const suggest = (words: string) => api.suggest("bilibili", words);

function Line(p: { of: Shelf }) {
  const s = p.of;
  const width = Math.round(HIGH * s.ratio);
  return (
    <View testID={`shelf-${s.key}`} style={{ marginBottom: 16 }}>
      <View class="flex-row items-center" style={{ gap: 8, height: 32, zIndex: 1, paddingLeft: roomLeft(), paddingRight: roomRight() }}>
        {s.logo ? <Logo platform={s.logo} size={20} /> : <Icon name={s.icon ?? "history"} size={20} />}
        <Text class="text-[16px] font-semibold text-foreground">{s.title}</Text>
        <View class="flex-1" />
        {s.more && s.cards().length > 0 ? (
          <Button
            accessibilityLabel={`${s.title}：查看全部`}
            onPress={() => s.more!()}
            class="flex-row items-center gap-1 rounded-full px-3 h-8 hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
          >
            <Text class="text-[13px] text-foreground opacity-75">查看全部</Text>
            <Icon name="forward" size={14} tone="muted" />
          </Button>
        ) : null}
      </View>
      {s.cards().length > 0 ? (
        <Scroll horizontal scrollbar={false} style={{ height: HIGH + AIR * 2, marginVertical: -OVER }} contentStyle={{ flexDirection: "row", gap: 16, paddingVertical: AIR, paddingLeft: roomLeft(), paddingRight: roomRight() }}>
          {() =>
            s.cards().map((c) => (
              <View style={{ width, flexShrink: 0 }}>
                <Tile face={c.face} ratio={s.ratio} onPress={c.open} />
              </View>
            ))
          }
        </Scroll>
      ) : (
        <View class="flex-row items-center" style={{ height: s.loading() ? HIGH + (AIR - OVER) * 2 : 56, gap: 12, paddingLeft: roomLeft(), paddingRight: roomRight() }}>
          {s.loading() ? (
            <View class="flex-row" style={{ gap: 16, overflow: "hidden" }}>
              {[0, 1, 2, 3, 4, 5, 6, 7].map(() => <View class="bg-muted animate-pulse" style={{ width, height: HIGH, borderRadius: 16, flexShrink: 0 }} />)}
            </View>
          ) : (
            <>
              <Text class="text-[13px] text-foreground opacity-75 line-clamp-1" style={{ flexShrink: 1 }}>{unreached(s.error(), s.key)?.short ?? s.error()}</Text>
              <TextButton label="重试" onPress={s.reload} />
              {unreached(s.error(), s.key) ? <TextButton label="代理设置" onPress={openProxy} /> : null}
            </>
          )}
        </View>
      )}
    </View>
  );
}

const wanted = (s: Shelf) => s.loading() || s.error() !== "" || s.cards().length > 0;
/** One that comes or goes leaves the others, and how far they are scrolled, as they are. */
const lineOf = (s: Shelf) => <View>{() => (wanted(s) ? <Line of={s} /> : null)}</View>;

/** What the platforms found, each in a line of its own as it comes. */
function Results() {
  const all = computed(() => foundShelves(homeWords()));
  const shown = () => all().filter((s) => homeKind() === "all" || s.kind === homeKind());
  effect(() => {
    const now = all();
    untracked(() => now.forEach((s) => s.start()));
  });
  const busy = () => shown().filter((s) => s.loading()).length;
  const without = () => shown().filter((s) => s.key !== "mine" && !wanted(s));
  const none = () => shown().every((s) => !wanted(s));
  return (
    <View>
      {() => shown().map(lineOf)}
      {none() ? <Notice title="都没有搜到" detail="换个说法，或只写片名里的几个字再试。" icon="search" /> : null}
      <View style={{ gap: 12, paddingLeft: roomLeft(), paddingRight: roomRight() }}>
        {!none() && without().length > 0 ? (
          <Text class="text-[13px] text-foreground opacity-75">{`没有搜到：${without().map((s) => s.title).join("、")}`}</Text>
        ) : null}
        {homeKind() === "all" || homeKind() === "video" ? (
          <View class="flex-row items-center flex-wrap" style={{ gap: 8 }}>
            <Text class="text-[13px] text-foreground opacity-75">这些平台只能在自己的页面里搜：</Text>
            {() => pageOnly().map((p) => <TextButton label={`去${PLATFORM_NAMES[p]}搜`} onPress={() => searchOn(p, homeWords())} />)}
          </View>
        ) : null}
        {busy() > 0 ? (
          <View class="flex-row items-center" style={{ gap: 8 }}>
            <Spinner />
            <Text class="text-[13px] text-foreground opacity-75">{`还有 ${busy()} 个平台在找`}</Text>
          </View>
        ) : null}
      </View>
    </View>
  );
}

/** The search in the middle, then what to go on with and what is new. */
function Front() {
  loadHistory();
  const all = homeShelves();
  all.forEach((s) => s.start());
  // The first cover there is lights the window.
  effect(() => {
    const first = all.flatMap((s) => s.cards().slice(0, 1))[0];
    if (first) lightUp(first.face.cover);
  });
  return (
    <View>
      <View class="items-center" style={{ paddingTop: 88, paddingBottom: 40, gap: 24, paddingLeft: roomLeft(), paddingRight: roomRight() }}>
        <Text class="text-[34px] font-bold text-foreground" style={{ lineHeight: 44, letterSpacing: -0.4 }}>想看点什么</Text>
        <SearchBox large width={Math.min(600, windowSize().width - roomLeft() - roomRight())} placeholder="一次搜遍所有平台" value="" memory="home" suggest={suggest} onSubmit={search} />
        <TextButton icon="dice" label="随便看一个" onPress={() => void spinBlindBox()} />
      </View>
      {all.map(lineOf)}
    </View>
  );
}

export function HomeScreen() {
  void askSources();
  return (
    <View class="flex-1">
      {homeWords() ? (
        <Header title="首页" channels={KINDS} channel={homeKind()} onChannel={(k) => homeKind.set(k)}>
          <SearchBox placeholder="一次搜遍所有平台" value={homeWords()} memory="home" suggest={suggest} onSubmit={search} width={300} />
          <IconButton icon="close" label="回到首页" onPress={() => search("")} />
        </Header>
      ) : (
        <View desktop={{ windowDrag: true }} style={{ position: "absolute", top: 0, left: 0, right: 0, height: 56, zIndex: 1 }} />
      )}
      {() =>
        homeWords() ? (
          <Scroll testID="found" class="flex-1" contentStyle={{ paddingTop: underHeader(), paddingBottom: BOTTOM }}>
            <Results />
          </Scroll>
        ) : (
          <Scroll testID="front" class="flex-1" contentStyle={{ paddingBottom: BOTTOM }}>
            <Front />
          </Scroll>
        )
      }
    </View>
  );
}
