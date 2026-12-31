/** How far a touchpad moves before it turns, in points. */
const ENOUGH = 110;
/** A pause this long ends a gesture, with the momentum that follows it. */
const PAUSE_MS = 300;
/** Minimum cooldown between two wheel-driven episode turns, preventing macOS inertia double-skips. */
const COOLDOWN_MS = 550;

export interface Turned {
  x: number;
  y: number;
  /** From a wheel's notches, not a touchpad. */
  notches: boolean;
  /** In milliseconds. */
  at: number;
}

/**
 * Makes one turn of each swipe of a touchpad or notch of a wheel: 1 to the next, -1 back, 0 for none.
 * A touchpad goes on for up to a second after the fingers left: that turns nothing, unless it
 * clearly accelerates again after the cooldown window, which only a new deliberate swipe does.
 */
export function wheelTurns(): (e: Turned) => 1 | -1 | 0 {
  let sum = 0;
  let last = -Infinity;
  let lastTurnAt = -Infinity;
  let spent = false;
  /** The slowest since the turn: momentum only gets slower. */
  let least = Infinity;
  return (e) => {
    const rested = e.at - last > PAUSE_MS;
    last = e.at;
    if (rested) {
      sum = 0;
      spent = false;
      least = Infinity;
    }
    if (e.y === 0 || Math.abs(e.x) > Math.abs(e.y)) return 0;
    const speed = Math.abs(e.y);
    if (e.at - lastTurnAt < COOLDOWN_MS) {
      least = Math.min(least, speed);
      return 0;
    }
    if (spent) {
      if (e.notches || speed < Math.max(least * 3, 45)) {
        least = Math.min(least, speed);
        return 0;
      }
      sum = 0;
      spent = false;
    }
    sum += e.y;
    if (!e.notches && Math.abs(sum) < ENOUGH) return 0;
    spent = true;
    least = speed;
    lastTurnAt = e.at;
    sum = 0;
    return e.y > 0 ? 1 : -1;
  };
}
