import { computed, signal, untracked } from "nsh";
import { api, message, type DanmakuItem, type LiveRoom, type Quality } from "../bridge/engine";
import { SIGN_INS, signIn, signedIn } from "./accounts";
import { save, say, saved } from "./app";
import { record } from "./library";
import { onSilence, takeSound } from "./sound";

export const MAX_CELLS = 4;
export const LIVE_NAMES: Record<string, string> = { huya: "虎牙", douyu: "斗鱼", bilibili: "哔哩哔哩", douyin: "抖音" };

export type RoomRef = Pick<LiveRoom, "room_id" | "sub_platform" | "title" | "streamer" | "cover_url">;

export interface Cell {
  key: string;
  room: RoomRef;
  url: string;
  quality: string;
  qualities: Quality[];
  /** The id of the quality the user chose; empty for the best. */
  wanted: string;
  error: string;
  /** How many lines broke, without one that played for a while since. */
  broke: number;
  /** When the present one began. */
  since: number;
}

export const roomKey = (r: Pick<LiveRoom, "sub_platform" | "room_id">) => `${r.sub_platform}:${r.room_id}`;

export const cells = signal<Cell[]>([]);
/** The stage covers the window; closed to pick another room, the rooms wait paused. */
export const stageOpen = signal(false);
/** The one room heard. */
export const heard = signal("");
export const livePaused = signal(false);
export const liveVolume = signal(1);
export function setLiveVolume(to: number, keep = save) {
  const v = Math.min(1, Math.max(0, to));
  liveVolume.set(v);
  if (v > 0) keep("live_volume", v.toFixed(2));
}
const keptVolume = () => {
  const v = Number(saved("live_volume") || "1");
  return v > 0 && v <= 1 ? v : 1;
};
export const toggleLiveMute = () => liveVolume.set(untracked(liveVolume) > 0 ? 0 : keptVolume());

export function openRoom(room: RoomRef) {
  const key = roomKey(room);
  const list = untracked(cells);
  if (list.length === 0) liveVolume.set(keptVolume());
  if (!list.some((c) => c.key === key)) {
    if (list.length >= MAX_CELLS) return say(`最多同时看 ${MAX_CELLS} 个直播间`);
    cells.set([...list, { key, room, url: "", quality: "", qualities: [], wanted: "", error: "", broke: 0, since: 0 }]);
    void resolve(key, room);
  }
  heard.set(key);
  livePaused.set(false);
  stageOpen.set(true);
  takeSound("live");
}

function patch(key: string, change: Partial<Cell>) {
  cells.update((list) => list.map((c) => (c.key === key ? { ...c, ...change } : c)));
}

const cellOf = (key: string) => untracked(cells).find((c) => c.key === key);

async function resolve(key: string, room: RoomRef, broke = 0) {
  patch(key, { url: "", error: "", broke });
  const wanted = cellOf(key)?.wanted ?? "";
  // Another quality was chosen since: its own answer comes.
  const old = () => cellOf(key)?.wanted !== wanted;
  try {
    const p = await api.liveResolve(room.sub_platform, room.room_id, broke, wanted);
    if (old()) return;
    patch(key, { url: p.url, quality: p.quality_label, qualities: p.qualities, since: Date.now() });
    if (broke > 0) return;
    record({
      platform: "mylive",
      item_id: key,
      title: `${room.streamer}：${room.title}`,
      cover_url: room.cover_url,
      episode_id: null,
      position_ms: 0,
      duration_ms: 0,
    });
  } catch (e) {
    if (!old()) patch(key, { error: broke > 0 ? NO_LINE : message(e) });
  }
}

const onStage = computed(() => cells().find((c) => c.key === heard()));
/** Of the room that is heard. */
export const liveQualities = () => onStage()?.qualities ?? [];
/** The id of the chosen one; empty for the best. */
export const liveQuality = () => onStage()?.wanted ?? "";
export function setLiveQuality(id: string) {
  const cell = untracked(onStage);
  if (!cell || cell.wanted === id) return;
  const site = cell.room.sub_platform;
  if (cell.qualities.find((q) => q.id === id)?.locked) return site in SIGN_INS && !untracked(() => signedIn(site)) ? void signIn(site) : say("这个清晰度在这里看不了，换一个试试");
  patch(cell.key, { wanted: id });
  void resolve(cell.key, cell.room);
}

/** Stream addresses expire: a retry asks for a new one. */
export function retryRoom(key: string) {
  const cell = cellOf(key);
  if (cell) void resolve(key, cell.room);
}

const NO_LINE = "这个直播间的几条线路都放不了，可能已经下播，或你所在的地区看不了";
/** So many lines are tried by themselves. */
const LINES = 5;
/** A line broke: on to the next, or again to the first when this one had played for a while. */
export function failRoom(key: string, text: string) {
  const cell = cellOf(key);
  if (!cell) return;
  const broke = Date.now() - cell.since > 60_000 ? 0 : cell.broke + 1;
  if (broke < LINES) return void resolve(key, cell.room, broke);
  patch(key, { url: "", error: /CoreMedia|couldn.t be completed|unavailable/i.test(text) || !text ? NO_LINE : text });
}

export function closeRoom(key: string) {
  const rest = untracked(cells).filter((c) => c.key !== key);
  cells.set(rest);
  if (untracked(heard) === key) heard.set(rest[0]?.key ?? "");
  if (rest.length === 0) stageOpen.set(false);
}

export function closeStage() {
  cells.set([]);
  talkOpen.set(false);
  heard.set("");
  stageOpen.set(false);
}

export function pickMore() {
  stageOpen.set(false);
}

export function toggleLive() {
  livePaused.update((p) => !p);
  if (!untracked(livePaused)) takeSound("live");
}

onSilence("live", () => livePaused.set(true));

// What people say in the room that is heard

/** Those that let visitors listen; 抖音 asks for a signature of its own page. */
const TALKS = new Set(["bilibili", "huya", "douyu"]);
export const canTalk = computed(() => TALKS.has(heard().split(":")[0]!));
/** Whether the line stands; empty while nothing is listened to. */
export const talk = signal<"" | "connecting" | "on">("");
/** Its settings are beside the rooms. */
export const talkOpen = signal(false);

type Hearer = (items: DanmakuItem[]) => void;
let line = 0;
/** Listens to the room that is heard, until the answer is called. */
export function onSaid(hear: Hearer): () => void {
  const key = heard();
  const [sub, room] = [key.slice(0, key.indexOf(":")), key.slice(key.indexOf(":") + 1)];
  const mine = ++line;
  if (!TALKS.has(sub)) return () => undefined;
  let id = 0;
  void (async () => {
    // An effect calls this: it writes nothing while that runs.
    await Promise.resolve();
    if (mine !== line) return;
    talk.set("connecting");
    for (let wait = 2000; mine === line; wait = Math.min(60_000, wait * 2)) {
      try {
        id = await api.chatOpen(sub, room);
        while (mine === line) {
          const batch = await api.chatNext(id);
          if (mine !== line) break;
          wait = 2000;
          talk.set(batch.state);
          if (batch.items.length > 0) hear(batch.items);
        }
      } catch {
        // Asked again in a while; the picture goes on.
      }
      if (id) api.chatClose(id);
      id = 0;
      if (mine !== line) return;
      talk.set("connecting");
      await new Promise((r) => setTimeout(r, wait));
    }
  })();
  return () => {
    if (mine !== line) return;
    line++;
    talk.set("");
    if (id) api.chatClose(id);
  };
}
