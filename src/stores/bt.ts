import { signal, untracked } from "nsh";
import { api, type Playable } from "../bridge/engine";

/** What the engine says while the user has not agreed to BitTorrent. */
const ASKS = "BT 播放要先";
export const asksForBt = (why: string) => why.includes(ASKS);

/** An episode whose id says that it is a torrent. */
export const isTorrent = (id: string) => id.includes("magnet:") || /\.torrent([?#\n]|$)/i.test(id);
/** What plays comes out of a torrent. */
export const isBt = (p: Playable | null) => !!p && !p.page && p.session_id.startsWith("t");

/** The torrent that was opened and cannot be played yet. */
export const opening = signal("");
/** Waits until it can be played from `seconds` on. */
export async function untilReady(session: string, seconds: number) {
  opening.set(session);
  try {
    await api.streamReady(session, seconds);
  } finally {
    if (untracked(opening) === session) opening.set("");
  }
}
/** What was opened is not wanted any more. */
export function dropOpening() {
  const session = untracked(opening);
  opening.set("");
  api.release(session);
}

/** The user is asked whether BitTorrent may be used: what goes on with either answer. */
export const asking = signal<{ yes: () => void; no: () => void } | null>(null);

export function agreed(): boolean {
  try {
    return api.getSetting("bt_consent") === "yes";
  } catch {
    return false;
  }
}

/** Goes on with `yes` once the user agreed, now or earlier. */
export function withBt(yes: () => void, no: () => void = () => undefined) {
  if (agreed()) return yes();
  // One question at a time: the earlier one is answered with no.
  untracked(asking)?.no();
  asking.set({ yes, no });
}

export function answerBt(yes: boolean) {
  const now = untracked(asking);
  asking.set(null);
  if (!now) return;
  if (!yes) return now.no();
  api.setSetting("bt_consent", "yes");
  now.yes();
}
