import { Scroll, View, windowSize } from "nsh";
import { Button } from "nsh/base";
import { SCREEN_TITLES, go, screen, type Screen } from "../stores/app";
import { track } from "../stores/audio";
import { downloads, isActive } from "../stores/library";
import { dueCards } from "../stores/study";
import { cells, stageOpen } from "../stores/live";
import { playing } from "../stores/player";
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
};
const ICON_OF: Partial<Record<Screen, IconName>> = {
  home: "home",
  history: "history",
  favorites: "heart",
  downloads: "download",
  study: "file",
  wallpaper: "camera",
  plaza: "globe",
  settings: "settings",
};
const GROUPS: Screen[][] = [
  ["home"],
  ["douyin", "bilibili", "youtube", "tiktok", "renren", "hongguo", "anime", "novel", "audio", "podcast"],
  ["live", "local", "sources", "study", "wallpaper", "plaza"],
  ["history", "favorites", "downloads", "settings"],
];

/** The strip at the window's edge that brings the hidden rail. */
const STRIP = 16;
/** Under the rail: the audio dock, where that reaches below it. */
const below = () => (track() && railHides() ? 96 : EDGE);
/** The most the rail can be high. */
const room = () => windowSize().height - 82 - below();
const visibleGroups = () => GROUPS.map((g) => g.filter(isModuleVisible)).filter((g) => g.length > 0);
const visibleCount = () => visibleGroups().reduce((n, g) => n + g.length, 0);
/** Lower in a low window, so every entry fits cleanly without clipping the bottom icon. */
const entryHeight = () => {
  const count = Math.max(1, visibleCount());
  const lines = Math.max(0, visibleGroups().length - 1);
  const overhead = 16 + lines * 9 + count * 2;
  return Math.max(24, Math.min(38, Math.floor((room() - overhead) / count)));
};
const iconSize = () => (entryHeight() < 30 ? 18 : 20);

const hover = hoverIntent();
let inside = false;
const atRight = () => railSide() === "right";
const autoHide = () => railHides() || playing();
const away = () => autoHide() && !hover.open();
const anyNote = () => GROUPS.flat().some((s) => noteOf(s) !== "");

function noteOf(s: Screen): string {
  if (s === "live" && cells().length > 0) return `${cells().length} 路`;
  if (s === "study" && dueCards().length > 0) return String(dueCards().length);
  const running = s === "downloads" ? downloads().filter(isActive).length : 0;
  return running > 0 ? String(running) : "";
}

function Entry(p: { to: Screen }) {
  return (
    <Button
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
      style={{ height: entryHeight(), ...(screen() === p.to ? lit() : unlit) }}
    >
      {LOGO_OF[p.to] ? <Logo platform={LOGO_OF[p.to]!} size={iconSize()} /> : <Icon name={ICON_OF[p.to]!} size={iconSize()} />}
      {noteOf(p.to) ? (
        <View class="bg-primary" style={{ position: "absolute", top: 7, right: 7, width: 7, height: 7, borderRadius: 4 }} />
      ) : null}
    </Button>
  );
}

const Line = () => <View class="bg-border" style={{ height: 1, marginVertical: 4, marginHorizontal: 8 }} />;

/**
 * Floats over the content at one side: icons alone; the one under the pointer says its name beside it.
 * Where it hides, only a mark at the edge stays, and it slides in as the pointer comes there.
 */
export function Rail() {
  return (
    <View
      style={{ position: "absolute", ...(atRight() ? { right: 0 } : { left: 0 }), top: 68, bottom: below(), justifyContent: "center", pointerEvents: "box-none" }}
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
            translate: [away() ? (atRight() ? 1 : -1) * (RAIL + EDGE + 40) : 0, 0],
            opacity: away() ? 0 : 1,
            pointerEvents: away() ? "none" : "auto",
          }}
        >
          <Scroll contentStyle={{ padding: 6, gap: 2 }}>
            {visibleGroups().flatMap((g, i) => [...(i > 0 ? [<Line />] : []), ...g.map((s) => <Entry to={s} />)])}
          </Scroll>
        </View>
        {autoHide() ? (
          <Button
            accessibilityLabel="显示侧栏"
            onPress={() => hover.enter()}
            class="justify-center transition-opacity duration-300 focus-visible:ring-2 focus-visible:ring-ring"
            style={{ position: "absolute", top: 0, bottom: 0, width: STRIP, ...(atRight() ? { right: 0, alignItems: "flex-end" } : { left: 0, alignItems: "flex-start" }), paddingHorizontal: 5, opacity: away() ? (playing() ? 0.35 : 1) : 0 }}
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
