import { Text, View, cleanup, createAnimatedValue, effect, signal, untracked, type JSX } from "nsh";
import { buffering, chrome, danmaku, danmakuOn, paused, pip, position, shownSubtitle, speed, tall } from "../stores/player";
import * as live from "../stores/live";
import * as prefs from "../stores/prefs";
import { activeSpoilerWords } from "../stores/entertainment";
import { danmakuShift } from "../stores/tools";
import { lanesOf, layDanmaku, speedOn, wantedOnly, type Placed, type Stage } from "../utils/danmaku";

/** How often the next ones are looked for, and how long before their time. */
const LOOK_MS = 120;
const AHEAD = 0.25;
/** The bar at the top: comments fly under it, not behind it. */
const TOP_BAR = 60;
/** A belt takes new ones for so long; then the other does, while this one empties. */
const BELT_SECS = 60;
/** How far a belt is told to go at once, in seconds. */
const FAR = 3600;
const STILL = 16;
/** Places for comments are made so many at a time, once they are needed: each costs a little every frame. */
const HANDFUL = 10;
/** Enough to look smooth, half of what fast displays would ask for. */
const FRAMES = 60;

const wants = () => ({
  scroll: prefs.danmakuScroll(),
  top: prefs.danmakuTop(),
  bottom: prefs.danmakuBottom(),
  colored: prefs.danmakuColored(),
  blocked: [...prefs.danmakuBlocked(), ...activeSpoilerWords()],
  merged: prefs.danmakuMerged(),
});

/**
 * Where comments fly. Those that cross lie on a belt, which alone moves: the system works out one
 * place a frame, however many there are. Its time is given with every call, in seconds.
 */
function createStage(p: { font: () => number; top: () => number; under: () => number }) {
  const size = signal({ width: 900, height: 500 });
  const lane = () => Math.round(p.font() * 1.5);
  /** All that is flown with, as of the last `reset`. */
  let of: Stage = { width: 900, lanes: 1, font: 20, secs: 9 };
  const slots = (n: number) => Array.from({ length: n }, () => signal<{ d: Placed; left: number } | null>(null));
  const pool = (n: number) => ({ slots: slots(n), made: signal(0) });
  const belts = [0, 1].map(() => ({ x: createAnimatedValue(0), origin: 0, ...pool(prefs.MOST_DANMAKU) }));
  const still = pool(STILL);
  let belt = belts[0]!;
  let rate = 0;

  function roll(b: (typeof belts)[number], at: number) {
    const x = -(at - b.origin) * speedOn(of);
    b.x.set(x);
    if (rate > 0) void b.x.timing(x - FAR * speedOn(of), { duration: (FAR / rate) * 1000, easing: "linear", frameRate: FRAMES });
  }
  const used = (b: (typeof belts)[number]) => b.slots.some((s) => untracked(s) !== null);

  const stage = {
    size,
    lane,
    /** Everything goes, and it begins anew at `at`. */
    reset(at: number, to: Stage) {
      of = to;
      for (const b of belts) {
        for (const s of b.slots) if (untracked(s)) s.set(null);
        b.origin = at;
      }
      for (const s of still.slots) if (untracked(s)) s.set(null);
      belts.forEach((b) => (b === belt ? roll(b, at) : b.x.set(0)));
    },
    /** `0` stands still. */
    run(to: number, at: number) {
      rate = to;
      for (const b of belts) if (b === belt || used(b)) roll(b, at);
    },
    fly(d: Placed, at: number) {
      if (!d.fixed && at - belt.origin > BELT_SECS) {
        const other = belts.find((b) => b !== belt)!;
        if (!used(other)) {
          belt = other;
          belt.origin = at;
          roll(belt, at);
        }
      }
      const from = d.fixed ? still : belt;
      const free = from.slots.findIndex((s) => untracked(s) === null);
      if (free < 0) return;
      if (free >= untracked(from.made)) from.made.set(free - (free % HANDFUL) + HANDFUL);
      from.slots[free]!.set({ d, left: d.fixed ? (of.width - d.width) / 2 : of.width + (d.start - belt.origin) * speedOn(of) });
    },
    /** Those whose time is over go. */
    sweep(at: number) {
      for (const s of still.slots) if ((untracked(s)?.d.end ?? Infinity) <= at) s.set(null);
      for (const b of belts) {
        let left = false;
        let went = false;
        for (const s of b.slots) {
          const end = untracked(s)?.d.end;
          if (end === undefined) continue;
          if (end <= at) (s.set(null), (went = true));
          else left = true;
        }
        // The one that emptied need not move any more.
        if (went && !left && b !== belt) void b.x.stop();
      }
    },
  };

  /** They make way for the bar as it comes, and come back. */
  const drop = createAnimatedValue(untracked(p.top));
  effect(() => void drop.timing(p.top(), { duration: 260, easing: "easeInOut" }));
  const one = (s: (typeof still.slots)[number], fixed: boolean): JSX.Element => (
    <Text
      class="whitespace-nowrap"
      style={{
        position: "absolute",
        left: s()?.left ?? 0,
        top: s()?.d.fixed === "bottom" ? size().height - p.under() - (s()!.d.lane + 1) * lane() : (s()?.d.lane ?? 0) * lane() + (fixed ? p.top() : 0),
        opacity: s() ? 1 : 0,
        color: s()?.d.color ?? "#fff",
        fontSize: p.font(),
        fontWeight: prefs.danmakuWeight() as 400,
        textShadow: prefs.edgeOf(prefs.danmakuEdge()),
      }}
    >
      {s()?.d.text ?? ""}
    </Text>
  );
  const handfuls = (of: typeof still, fixed: boolean) =>
    Array.from({ length: Math.ceil(of.slots.length / HANDFUL) }, (_, i) => () => (of.made() > i * HANDFUL ? <>{of.slots.slice(i * HANDFUL, (i + 1) * HANDFUL).map((s) => one(s, fixed))}</> : null));
  const view = (
    <View
      onLayout={(e) => size.set({ width: e.bounds.size.width, height: e.bounds.size.height })}
      accessibilityElementsHidden
      style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, overflow: "hidden", pointerEvents: "none", opacity: danmakuOn() ? prefs.danmakuOpacity() : 0 }}
    >
      {belts.map((b) => (
        <View style={{ position: "absolute", left: 0, top: 0, width: 1, height: 1, translate: [b.x, drop] }}>{handfuls(b, false)}</View>
      ))}
      {handfuls(still, true)}
    </View>
  );
  return { ...stage, view };
}

/** As many lanes as the user leaves them of `height`. */
const lanesIn = (height: number, lane: number) => Math.max(1, Math.floor((height * prefs.danmakuArea()) / lane));
const mostNow = () => (prefs.danmakuMost() >= prefs.MOST_DANMAKU ? undefined : prefs.danmakuMost());

/** The comments of a video, timed by it: they stop, seek and speed up with it. */
export function Danmaku() {
  const font = () => (pip() ? Math.max(11, Math.round(prefs.danmakuSize() * 0.6)) : prefs.danmakuSize());
  const stage = createStage({
    font,
    top: () => (pip() ? 4 : tall() ? TOP_BAR : chrome() ? TOP_BAR + 4 : 8),
    // Those that stay at the bottom stand above the controls and the subtitles.
    under: () => (pip() ? 8 : (tall() ? 150 : chrome() ? 124 : 16) + (shownSubtitle() && !tall() ? Math.round(prefs.subtitleSize() * 1.5) + 24 : 0)),
  });
  let placed: Placed[] = [];
  let next = 0;
  let of: Stage = { width: 900, lanes: 1, font: 20, secs: 9 };

  // The video tells its time a few times a second; between, it is counted here.
  let from = 0;
  let since = Date.now();
  let rate = 0;
  const now = () => from + ((Date.now() - since) / 1000) * rate;
  function setNow(at: number) {
    from = at;
    since = Date.now();
  }

  function look() {
    const at = now();
    stage.sweep(at);
    while (next < placed.length && placed[next]!.start <= at + AHEAD) {
      const d = placed[next++]!;
      if (d.end > at) stage.fly(d, at);
    }
  }
  function restart(at: number) {
    setNow(at);
    stage.reset(at, of);
    next = placed.findIndex((d) => d.end > at);
    if (next < 0) next = placed.length;
    look();
  }

  effect(() => {
    const { width, height } = stage.size();
    const shift = danmakuShift() * 1000;
    const wanted = wantedOnly(danmaku(), wants());
    const room = height - (pip() ? 12 : TOP_BAR + (tall() ? 150 : 24));
    of = { width, lanes: lanesIn(room, stage.lane()), font: font(), secs: prefs.danmakuCrossing(), most: mostNow() };
    placed = layDanmaku(shift ? wanted.map((d) => ({ ...d, time_ms: d.time_ms + shift })) : wanted, of);
    untracked(() => restart(position()));
  });

  effect(() => {
    const at = position();
    const off = at - now();
    // A jump; else what the counting was off by is made good bit by bit, unseen.
    if (Math.abs(off) > 1) untracked(() => restart(at));
    else setNow(now() + off * 0.25);
  });

  let timer: ReturnType<typeof setInterval> | undefined;
  effect(() => {
    const to = danmakuOn() && !paused() && !buffering() && danmaku().length > 0 ? speed() : 0;
    setNow(now());
    rate = to;
    clearInterval(timer);
    stage.run(to, now());
    if (to > 0) timer = setInterval(() => untracked(look), LOOK_MS);
  });
  cleanup(() => clearInterval(timer));
  return stage.view;
}

/** The same words within this many seconds are said once. */
const SAME_SECS = 12;

/** What people say in the live room that is heard, as they say it. */
export function LiveDanmaku() {
  const stage = createStage({ font: prefs.danmakuSize, top: () => 8, under: () => 60 });
  const began = Date.now();
  const now = () => (Date.now() - began) / 1000;
  let place = lanesOf({ width: 900, lanes: 1, font: 20, secs: 9 });
  /** When words were last said. */
  const recent = new Map<string, number>();
  effect(() => {
    const { width, height } = stage.size();
    const of: Stage = { width, lanes: lanesIn(height - 60, stage.lane()), font: prefs.danmakuSize(), secs: prefs.danmakuCrossing(), most: mostNow() };
    place = lanesOf(of);
    untracked(() => stage.reset(now(), of));
  });
  effect(() => {
    if (!danmakuOn() || live.livePaused()) return untracked(() => stage.run(0, now()));
    untracked(() => stage.run(1, now()));
    const timer = setInterval(() => untracked(() => stage.sweep(now())), 500);
    const stop = live.onSaid((items) =>
      untracked(() => {
        const at = now();
        for (const [text, when] of recent) if (at - when > SAME_SECS) recent.delete(text);
        const fresh = wantedOnly(items, { ...wants(), merged: false }).filter((d) => {
          const seen = prefs.danmakuMerged() && recent.has(d.text);
          recent.set(d.text, at);
          return !seen;
        });
        // Those that came together do not start as one wall.
        fresh.forEach((d, i) => {
          const placed = place({ ...d, time_ms: (at + Math.min(1.2, i * 0.12)) * 1000 });
          if (placed) stage.fly(placed, at);
        });
      }),
    );
    cleanup(() => {
      clearInterval(timer);
      stop();
    });
  });
  return stage.view;
}
