import { Scroll, Text, View, effect, signal, untracked, windowSize, type ScrollRef } from "nsh";
import { Button, Input } from "nsh/base";
import { glass, lit, unlit } from "../ui/glass";
import { BOTTOM, EDGE, Header, Icon, SHADE, roomLeft, roomRight, underHeader } from "../ui/kit";
import { About } from "./settings/About";
import { Accounts } from "./settings/Accounts";
import { Ai } from "./settings/Ai";
import { General } from "./settings/General";
import { Guide, Keys } from "./settings/Help";
import { Network } from "./settings/Network";
import { PlayerPage } from "./settings/PlayerPage";
import { Playing } from "./settings/Playing";
import { Privacy } from "./settings/Privacy";
import { Sources } from "./settings/Sources";
import { Storage } from "./settings/Storage";
import { Sync } from "./settings/Sync";
import { PAGES, findSettings, page, show, titleOf, type Entry, type Page } from "./settings/nav";

// Not a component: under `nsh run` one's body runs once, and the page would never change.
function contentOf(at: Page) {
  switch (at) {
    case "accounts":
      return <Accounts />;
    case "general":
      return <General />;
    case "playing":
      return <Playing />;
    case "player":
      return <PlayerPage />;
    case "sources":
      return <Sources />;
    case "ai":
      return <Ai />;
    case "privacy":
      return <Privacy />;
    case "network":
      return <Network />;
    case "sync":
      return <Sync />;
    case "storage":
      return <Storage />;
    case "keys":
      return <Keys />;
    case "guide":
      return <Guide />;
    case "about":
      return <About />;
  }
}

/** What is typed in the search; the pages' names give way to what it finds. */
const words = signal("");

function open(e: Entry) {
  words.set("");
  show(e.page, e.title);
}

function Search() {
  return (
    <View class="flex-row items-center rounded-full bg-muted border border-border focus-within:ring-2 focus-within:ring-ring" style={{ height: 32, paddingHorizontal: 10, gap: 8, marginBottom: 6 }}>
      <Icon name="search" size={15} tone="muted" />
      <Input
        class="flex-1 text-[13px] text-foreground placeholder:text-muted-foreground"
        accessibilityLabel="搜索设置"
        placeholder="搜索设置"
        value={words()}
        returnKeyType="search"
        onChange={(e) => words.set(e.value)}
        onSubmit={() => {
          const first = findSettings(untracked(words))[0];
          if (first) open(first);
        }}
      />
      {words() ? (
        <Button accessibilityLabel="清除搜索" onPress={() => words.set("")}>
          <Icon name="close" size={14} tone="muted" />
        </Button>
      ) : null}
    </View>
  );
}

/** The pages' names, or what the search finds. */
function Names() {
  // All of them fit in the lowest window.
  const high = () => (windowSize().height < 720 ? 31 : 38);
  return (
    <View testID="settings-pages" role="tablist" style={{ ...glass("panel"), width: 184, borderRadius: 24, padding: 8, maxHeight: windowSize().height - underHeader() - EDGE }}>
      <Search />
      <Scroll style={{ flexShrink: 1 }} contentStyle={{ gap: 2 }}>
        {() =>
          words().trim()
            ? found()
            : PAGES.map((s) => (
                <Button
                  accessibilityLabel={s.title}
                  selected={page() === s.id}
                  onPress={() => show(s.id)}
                  class={`flex-row items-center transition duration-200 focus-visible:ring-2 focus-visible:ring-ring ${page() === s.id ? "" : "hover:bg-accent"}`}
                  style={{ ...(page() === s.id ? lit() : unlit), height: high(), borderRadius: 16, paddingHorizontal: 12, gap: 12 }}
                >
                  <Icon name={s.icon} size={18} tone={page() === s.id ? "accent" : "muted"} />
                  <Text class={`text-[13px] ${page() === s.id ? "text-foreground font-semibold" : "text-muted-foreground"}`}>{s.title}</Text>
                </Button>
              ))
        }
      </Scroll>
    </View>
  );
}

function found() {
  const all = findSettings(words());
  if (all.length === 0) return [<Text class="text-[12px] text-muted-foreground" style={{ padding: 12, lineHeight: 18 }}>没有这样的设置，换个说法再试。</Text>];
  return all.slice(0, 20).map((e) => (
    <Button
      accessibilityLabel={`${titleOf(e.page)}：${e.title}`}
      onPress={() => open(e)}
      class="hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
      style={{ borderRadius: 12, paddingHorizontal: 12, paddingVertical: 6, alignItems: "stretch", gap: 1 }}
    >
      <Text class="text-[13px] text-foreground line-clamp-1">{e.title}</Text>
      <Text class="text-[12px] text-muted-foreground line-clamp-1">{titleOf(e.page)}</Text>
    </Button>
  ));
}

/** The pages' names beside the chosen one, together in the middle of the content's room. */
export function SettingsScreen() {
  const width = () => Math.min(920, windowSize().width - roomLeft() - roomRight());
  let view: ScrollRef | null = null;
  effect(() => {
    page();
    // Each page begins at its top, also after a long one was read to its end.
    view?.scrollTo({ y: 0, animated: false });
  });
  return (
    <View class="flex-1 items-center" style={{ paddingLeft: roomLeft(), paddingRight: roomRight() }}>
      <Header title="设置" />
      <View class="flex-row flex-1" style={{ width: width(), gap: 12, minHeight: 0 }}>
        <View style={{ paddingTop: underHeader() }}><Names /></View>
        {/* Wider than its cards, so that their shadows are not cut at its edges. */}
        <Scroll
          ref={(v: ScrollRef) => (view = v)}
          class="flex-1"
          style={{ marginLeft: -12, marginRight: -SHADE }}
          contentStyle={{ paddingTop: underHeader(), paddingBottom: BOTTOM, paddingLeft: 12, paddingRight: SHADE }}
        >
          <View style={{ gap: 16 }}>{() => contentOf(page())}</View>
        </Scroll>
      </View>
    </View>
  );
}
