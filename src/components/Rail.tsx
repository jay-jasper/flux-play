import { Scroll, View, effect, signal, untracked, windowSize, type ScrollRef, type ViewRef } from "nsh";
import { Button } from "nsh/base";
import { SCREEN_TITLES, go, screen, type Screen } from "../stores/app";
import { track } from "../stores/audio";
import { downloads, isActive } from "../stores/library";
import { dueCards } from "../stores/study";
import { cells, stageOpen } from "../stores/live";
import { clean, playing } from "../stores/player";
import { isModuleVisible, railHides, railSide } from "../stores/prefs";
import { glass, lit, unlit } from "../ui/glass";
import { hoverIntent } from "../ui/hover";
import { EDGE, Hint, Icon, Logo, RAIL } from "../ui/kit";
import type { IconName } from "../ui/icons";

const LOGO_OF: Partial<Record<Screen, string>> = {
  douyin: "douyin",
  bilibili: "bilibili",
  novel: "fanqie",
  audio: "ximalaya",
  hongguo: "hongguo",
  renren: "renren",
  tiktok: "tiktok",
  youtube: "youtube",
  anime: "bangumi",
  podcast: "podcast",
  live: "mylive",
  sources: "mytv",
  local: "local",
  study: "study",
  wallpaper: "wallpaper",
  plaza: "plaza",
};
const ICON_OF: Partial<Record<Screen, IconName>> = {
  home: "home",
  history: "history",
  favorites: "heart",
  downloads: "download",
  settings: "settings",
};
/** The icon of a screen, as the rail shows it. */
export function PlaceMark(p: { of: Screen; size?: number }) {
  return LOGO_OF[p.of] ? <Logo platform={LOGO_OF[p.of]!} size={p.size} /> : <Icon name={ICON_OF[p.of] ?? "home"} size={p.size} />;
}

/** The platforms come before what is the user's own; the settings stand below all, always there. */
export const RAIL_GROUPS: Screen[][] = [
  ["home"],
  ["douyin", "bilibili", "youtube", "tiktok", "renren", "hongguo", "anime", "novel", "audio", "podcast"],
  ["live", "local", "sources", "study", "wallpaper", "plaza"],
  ["history", "favorites", "downloads"],
];

/** The strip at the window's edge that brings the hidden rail. */
const STRIP = 16;
const PAD = 6;
const GAP = 2;
/** A line between groups, with the room around it. */
const LINE = 9;
/** The button that scrolls to what does not fit. */
const MORE = 22;
/** Under the rail: the audio dock, where that reaches below it. */
const below = () => (track() && railHides() ? 96 : EDGE);
/** Over the rail: the window's buttons, which slide down there. */
const ABOVE = 60;
/** The most the rail can be high. */
const room = () => windowSize().height - ABOVE - below();
const groups = () => RAIL_GROUPS.map((g) => g.filter(isModuleVisible)).filter((g) => g.length > 0);
const count = () => groups().reduce((n, g) => n + g.length, 0);
/** What all entries take when each is `each` high, the settings and the line above them too. */
const needs = (each: number) => PAD * 2 + (count() + 1) * (each + GAP) + groups().length * (LINE + GAP);
/** Lower in a low window. Under 28 an entry is hard to hit: then the rest scrolls. */
const entryHeight = () => Math.max(28, Math.min(38, Math.floor(38 - (needs(38) - room()) / (count() + 1))));
const fits = () => needs(entryHeight()) <= room();
/** In the middle of the window where there is room for that, else right under the window's buttons. */
const under = () => Math.max(below(), Math.min(ABOVE, room() + below() - Math.min(needs(entryHeight()), room())));
const iconSize = () => (entryHeight() < 32 ? 18 : 20);

const hover = hoverIntent();
let inside = false;
const atRight = () => railSide() === "right";
const autoHide = () => railHides() || playing() || stageOpen();
const away = () => autoHide() && !hover.open();
const anyNote = () => RAIL_GROUPS.flat().some((s) => noteOf(s) !== "");

function noteOf(s: Screen): string {
  if (s === "live" && cells().length > 0) return `${cells().length} 路`;
  if (s === "study" && dueCards().length > 0) return String(dueCards().length);
  const running = s === "downloads" ? downloads().filter(isActive).length : 0;
  return running > 0 ? String(running) : "";
}

const entries = new Map<Screen, ViewRef>();

function Entry(p: { to: Screen }) {
  return (
    <Button
      ref={(v: ViewRef) => entries.set(p.to, v)}
      accessibilityLabel={SCREEN_TITLES[p.to]}
      tooltip={<Hint side={atRight() ? "left" : "right"} text={[SCREEN_TITLES[p.to], noteOf(p.to)].filter(Boolean).join(" · ")} />}
      selected={screen() === p.to}
      onPress={() => {
        // The rooms still open come back first.
        if (p.to === "live" && screen() === "live" && cells().length > 0) stageOpen.set(true);
        go(p.to);
        // Opened with the keyboard: no pointer will leave it.
        if (!inside) hover.leave();
      }}
      class={`items-center justify-center rounded-2xl transition-all duration-200 hover:bg-accent active:scale-95 focus-visible:ring-2 focus-visible:ring-ring`}
      style={{ height: entryHeight(), flexShrink: 0, ...(screen() === p.to ? lit() : unlit) }}
    >
      <PlaceMark of={p.to} size={iconSize()} />
      {noteOf(p.to) ? (
        <View class="bg-primary" style={{ position: "absolute", top: 5, right: 7, width: 7, height: 7, borderRadius: 4 }} />
      ) : null}
    </Button>
  );
}

const Line = () => <View class="bg-border" style={{ height: 1, marginVertical: 4, marginHorizontal: 8, flexShrink: 0 }} />;

/** The entries above the settings: all of them, or what fits, the rest a scroll or a press on the arrow away. */
function Places() {
  let view: ScrollRef | null = null;
  const high = signal(0);
  const at = signal(0);
  const whole = signal(0);
  const end = () => at() + high() >= whole() - 4;
  effect(() => {
    const to = screen();
    if (!fits()) setTimeout(() => untracked(screen) === to && entries.get(to)?.reveal({ vertical: "nearest" }), 60);
  });
  return (
    <View style={{ flexShrink: 1, minHeight: 0 }}>
      <Scroll
        ref={(v: ScrollRef) => (view = v)}
        scrollbar={false}
        fadingEdgeLength={fits() ? 0 : 20}
        onLayout={(e) => high.set(e.bounds.size.height)}
        onScroll={(e) => at.set(e.offset.y)}
        style={{ flexShrink: 1 }}
      >
        <View onLayout={(e) => whole.set(e.bounds.size.height)} style={{ gap: GAP }}>
          {() => groups().flatMap((g, i) => [...(i > 0 ? [<Line />] : []), ...g.map((s) => <Entry to={s} />)])}
        </View>
      </Scroll>
      {fits() ? null : (
        <Button
          accessibilityLabel={end() ? "回到侧栏顶部" : "更多"}
          tooltip={<Hint side={atRight() ? "left" : "right"} text={end() ? "回到顶部" : "更多"} />}
          onPress={() => view?.scrollTo({ y: untracked(end) ? 0 : untracked(at) + untracked(high) * 0.8 })}
          class="items-center justify-center rounded-xl hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
          style={{ height: MORE, flexShrink: 0 }}
        >
          <Icon name={end() ? "up" : "down"} size={16} tone="muted" />
        </Button>
      )}
    </View>
  );
}

/**
 * Floats over the content at one side: icons alone; the one under the pointer says its name beside it.
 * Where it hides, only a mark at the edge stays, and it slides in as the pointer comes there.
 */
export function Rail() {
  return (
    <View
      style={{ position: "absolute", ...(atRight() ? { right: 0 } : { left: 0 }), top: ABOVE, bottom: under(), justifyContent: "center", pointerEvents: "box-none" }}
    >
      <View
        testID="rail-edge"
        onMouseEnter={() => {
          inside = true;
          hover.enter(away() ? 80 : 0);
        }}
        onMouseLeave={() => {
          inside = false;
          hover.leave();
        }}
        style={{ width: away() ? STRIP : EDGE + RAIL, alignItems: atRight() ? "flex-end" : "flex-start" }}
      >
        <View
          testID="rail"
          class="transition-all duration-300"
          accessibilityElementsHidden={away()}
          style={{
            ...glass(hover.open() ? "sheet" : "panel"),
            flexShrink: 0,
            ...(atRight() ? { marginRight: EDGE } : { marginLeft: EDGE }),
            width: RAIL,
            maxHeight: room(),
            borderRadius: 28,
            overflow: "hidden",
            padding: PAD,
            gap: GAP,
            translate: [away() ? (atRight() ? 1 : -1) * (RAIL + EDGE + 40) : 0, 0],
            opacity: away() ? 0 : 1,
            pointerEvents: away() ? "none" : "auto",
          }}
        >
          <Places />
          <Line />
          <Entry to="settings" />
        </View>
        {autoHide() ? (
          <Button
            accessibilityLabel="显示侧栏"
            onPress={() => hover.enter()}
            class="justify-center transition-opacity duration-300 focus-visible:ring-2 focus-visible:ring-ring"
            style={{ position: "absolute", top: 0, bottom: 0, width: STRIP, ...(atRight() ? { right: 0, alignItems: "flex-end" } : { left: 0, alignItems: "flex-start" }), paddingHorizontal: 5, opacity: away() ? (clean() ? 0 : playing() || stageOpen() ? 0.35 : 1) : 0 }}
          >
            {/* Seen on light and dark pictures alike; coloured while something runs. */}
            <View
              class={anyNote() ? "bg-primary" : ""}
              style={{ width: 5, height: 72, borderRadius: 3, borderWidth: 0.5, borderColor: "rgba(10,20,40,0.35)", ...(anyNote() ? {} : { backgroundColor: "rgba(255,255,255,0.85)" }), boxShadow: "0 1px 6px rgba(10,20,40,0.35)" }}
            />
          </Button>
        ) : null}
      </View>
    </View>
  );
}
