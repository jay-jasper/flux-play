import { signal, untracked } from "nsh";
import { api, message, type LiveRoom } from "../bridge/engine";
import { say } from "./app";
import { roomKey } from "./live";
import { onSilence, takeSound } from "./sound";

/** Up to four live rooms side by side on the live screen, one of them heard. */

export const wallMode = signal(false);
export const wallSlots = signal<{ room: LiveRoom; url: string }[]>([]);
/** The key of the room that is heard. */
export const wallHeard = signal("");
export const wallPaused = signal(false);

export async function addRoomToWall(room: LiveRoom) {
  const full = () => {
    const now = untracked(wallSlots);
    if (now.some((s) => roomKey(s.room) === roomKey(room))) return "该直播间已在四宫格中";
    return now.length >= 4 ? "四宫格已满 4 路，请先移除一路" : "";
  };
  if (full()) return say(full());
  try {
    const p = await api.liveResolve(room.sub_platform, room.room_id);
    if (!p.url || p.page) return say("该直播间暂不支持直接四宫格同屏");
    // Another may have come in meanwhile.
    if (full()) return say(full());
    takeSound("wall");
    wallSlots.update((all) => [...all, { room, url: p.url }]);
    if (!untracked(wallSlots).some((s) => roomKey(s.room) === untracked(wallHeard))) wallHeard.set(roomKey(room));
    wallPaused.set(false);
    say(`已加入四宫格：${room.streamer || room.title}`);
  } catch (e) {
    say(`拉流失败：${message(e)}`);
  }
}

export function removeFromWall(room: LiveRoom) {
  const rest = untracked(wallSlots).filter((s) => roomKey(s.room) !== roomKey(room));
  wallSlots.set(rest);
  if (untracked(wallHeard) === roomKey(room)) wallHeard.set(rest[0] ? roomKey(rest[0].room) : "");
}

export function toggleWall() {
  const play = untracked(wallPaused);
  if (play) takeSound("wall");
  wallPaused.set(!play);
}

export const wallPlays = () => wallMode() && wallSlots().length > 0 && !wallPaused();

onSilence("wall", () => {
  if (untracked(wallSlots).length > 0) wallPaused.set(true);
});
