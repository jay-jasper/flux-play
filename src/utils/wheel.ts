/** How far a touchpad moves before it turns, in points: a light swipe is enough, a resting finger is not. */
const ENOUGH = 50;
/** A pause this long ends a gesture, with the momentum that follows it. */
const PAUSE_MS = 300;
/** Nothing turns again so soon: the slide to the next takes as long, and one swipe is still speeding up. */
const COOLDOWN_MS = 450;
/** A new swipe during the momentum of the last one is this many times faster than that had become. */
const FASTER = 3;
/** And at least this fast, in points an event: momentum trembles at its end. */
const FAST = 20;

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
 * A swipe turns early, while it still speeds up, and its momentum goes on for up to a second after the
 * fingers left. Neither turns again: only what clearly speeds up after it had slowed down does.
 */
export function wheelTurns(): (e: Turned) => 1 | -1 | 0 {
  let sum = 0;
  let last = -Infinity;
  let turnedAt = -Infinity;
  let spent = false;
  /** The fastest since the turn, and the slowest since that. */
  let most = 0;
  let least = Infinity;
  return (e) => {
    if (e.at - last > PAUSE_MS) {
      sum = 0;
      spent = false;
    }
    last = e.at;
    if (e.y === 0 || Math.abs(e.x) > Math.abs(e.y)) return 0;
    const speed = Math.abs(e.y);
    if (spent) {
      const slowed = least <= most / 2;
      if (!e.notches && slowed && e.at - turnedAt >= COOLDOWN_MS && speed >= Math.max(least * FASTER, FAST)) {
        sum = 0;
        spent = false;
      } else {
        if (speed > most) {
          most = speed;
          least = speed;
        }
        least = Math.min(least, speed);
        return 0;
      }
    }
    sum += e.y;
    if (!e.notches && Math.abs(sum) < ENOUGH) return 0;
    spent = true;
    most = speed;
    least = speed;
    turnedAt = e.at;
    sum = 0;
    return e.y > 0 ? 1 : -1;
  };
}
