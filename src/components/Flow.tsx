import { Image, PanResponder, View, cleanup, createAnimatedValue, signal, untracked, type JSX, type ViewStyle } from "nsh";
import * as player from "../stores/player";
import { cover } from "../utils/format";
import { wheelTurns } from "../utils/wheel";

const FILL: ViewStyle = { position: "absolute", top: 0, left: 0, right: 0, bottom: 0 };
const TURN_MS = 260;
/** A drag across the whole picture goes this far in a long video. */
const ACROSS_SECS = 120;

/** Where a sideways drag has come to, in seconds; `null` while there is none. */
export const scrub = signal<number | null>(null);

/**
 * Short videos one above another, as on a phone: a swipe, the wheel, a drag or a key slides to the
 * next, and a sideways drag moves in time. Only the one in view plays; those beside it are their covers.
 * `over` is what each shows of itself over the picture.
 */
export function Flow(p: { children: JSX.Element; over: (of: player.Beside, current: boolean) => JSX.Element }) {
  const size = signal({ width: 400, height: 800 });
  const slide = createAnimatedValue(0);
  let busy = false;
  let gone = false;

  /** Moves there; goes on without it when no frame is drawn, as in a hidden window. */
  const move = (to: number, ms: number) =>
    Promise.race([slide.timing(to, { duration: ms }), new Promise((r) => setTimeout(r, ms + 300))]);

  async function turn(by: 1 | -1) {
    if (busy) return;
    busy = true;
    const from = untracked(player.playingKey);
    if (untracked(() => player.beside(by))) {
      await move(-by * untracked(size).height, TURN_MS);
      if (gone) return;
      // An episode or related video may have been chosen meanwhile.
      if (untracked(player.playingKey) === from) player.stepNow(by);
      slide.set(0);
    } else {
      player.flash(player.edge(by));
      await move(-by * 44, 110);
      if (gone) return;
      await move(0, 180);
    }
    busy = false;
  }
  player.setTurner(turn);
  cleanup(() => {
    gone = true;
    scrub.set(null);
    player.setTurner(null);
  });

  const turnOf = wheelTurns();
  let sideways = false;
  let startedAt = 0;
  const pan = PanResponder.create({
    onMoveShouldSetPanResponder: (_, g) => {
      if (busy || !untracked(player.flows) || untracked(player.boost)) return false;
      if (Math.max(Math.abs(g.dx), Math.abs(g.dy)) <= 10) return false;
      sideways = Math.abs(g.dx) > Math.abs(g.dy);
      startedAt = untracked(player.position);
      return !sideways || untracked(player.duration) > 0;
    },
    onPanResponderMove: (_, g) => {
      if (busy) return;
      if (sideways && untracked(player.gated)) return;
      if (sideways) {
        const total = untracked(player.duration);
        const to = startedAt + (g.dx / untracked(size).width) * Math.min(total, ACROSS_SECS);
        return scrub.set(Math.min(total, Math.max(0, to)));
      }
      const free = untracked(() => player.beside(g.dy < 0 ? 1 : -1));
      slide.set(free ? g.dy : g.dy * 0.25);
    },
    onPanResponderRelease: (_, g) => {
      if (busy) return;
      if (sideways) {
        const to = untracked(scrub);
        scrub.set(null);
        if (to !== null) player.seek(to);
        return;
      }
      const far = Math.abs(g.dy) > untracked(size).height * 0.24;
      const flicked = Math.abs(g.vy) > 700 && g.vy * g.dy > 0;
      if (far || flicked) void turn(g.dy < 0 ? 1 : -1);
      else void move(0, 180);
    },
    onPanResponderTerminate: () => {
      scrub.set(null);
      if (!busy) void move(0, 180);
    },
  });

  const neighbour = (by: 1 | -1) => {
    const of = player.flows() ? player.beside(by) : null;
    if (!of) return null;
    const { height } = size();
    return (
      <View style={{ ...FILL, top: by * height, bottom: -by * height, pointerEvents: "none" }} accessibilityElementsHidden>
        {of.cover && !of.gate ? <Image src={cover(of.cover, 1280)} style={{ width: "100%", height: "100%", objectFit: "contain" }} /> : null}
        {p.over(of, false)}
      </View>
    );
  };

  return (
    <View
      {...pan.panHandlers}
      testID="flow"
      onLayout={(e) => size.set({ width: Math.max(1, e.bounds.size.width), height: e.bounds.size.height })}
      onWheel={(e) => {
        if (!untracked(player.flows)) return;
        const by = turnOf({ x: e.delta.x, y: e.delta.y, notches: e.deltaMode === "lines", at: Date.now() });
        if (by) void turn(by);
      }}
      style={{ ...FILL, overflow: "hidden" }}
    >
      <View style={{ ...FILL, translate: [0, slide] }}>
        {p.children}
        {() => (player.flows() && player.here() && (!player.ended() || player.gated()) ? p.over(player.here()!, true) : null)}
        {() => neighbour(-1)}
        {() => neighbour(1)}
      </View>
    </View>
  );
}
