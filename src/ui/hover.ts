import { signal, untracked } from "nsh";

/** Opens as the pointer comes, and closes a moment after it left, so passing the edge does not flicker. */
export function hoverIntent(leaveMs = 220) {
  const open = signal(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  return {
    open,
    /** With `afterMs`, only for a pointer that stays so long. */
    enter: (afterMs = 0) => {
      clearTimeout(timer);
      if (afterMs > 0) timer = setTimeout(() => open.set(true), afterMs);
      else open.set(true);
    },
    leave: () => {
      clearTimeout(timer);
      timer = setTimeout(() => open.set(false), leaveMs);
    },
  };
}

/** The cover whose light fills the window: the one under the pointer, else the list's first. */
export const glow = signal("");
let resting: ReturnType<typeof setTimeout> | undefined;

export function lightUp(url: string) {
  clearTimeout(resting);
  if (!url || untracked(glow) === url) return;
  resting = setTimeout(() => glow.set(url), 160);
}
