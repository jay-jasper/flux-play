import { AudioPlayer, MediaSession, signal, untracked } from "nsh";
import { api, message, type Album, type Track } from "../bridge/engine";
import { say, save, saved } from "./app";
import { lastSeen, record } from "./library";
import { onSilence, pauseAll, takeSound } from "./sound";

export const AUDIO_RATES = [0.75, 1, 1.25, 1.5, 1.75, 2];
export const SLEEP_CHOICES = [
  { value: "0", title: "不定时" },
  { value: "15", title: "15 分钟后" },
  { value: "30", title: "30 分钟后" },
  { value: "60", title: "60 分钟后" },
  { value: "end", title: "播完这一集" },
];

/** `platform` is `ximalaya` or `podcast`. */
export type AlbumRef = Pick<Album, "id" | "title" | "author" | "cover_url"> & { platform: string };

export const album = signal<AlbumRef | null>(null);
export const track = signal<Track | null>(null);
export const playing = signal(false);
export const loading = signal(false);
export const at = signal(0);
export const length = signal(0);
export const audioRate = signal(1);
export const sleep = signal("0");

let player: AudioPlayer | null = null;
let session = "";
let tracks: Track[] = [];
let page = 1;
let run = 0;
let savedAt = 0;
let sleepTimer: ReturnType<typeof setTimeout> | undefined;

export function restoreAudio() {
  const r = Number(saved("audio_rate") || "1");
  if (AUDIO_RATES.includes(r)) audioRate.set(r);
}

/** Plays `list[index]`, a track of `of`'s page `inPage`; the next ones follow. */
export async function playTrack(of: AlbumRef, list: Track[], index: number, inPage: number, from = 0) {
  const t = list[index];
  if (!t) return;
  savePosition();
  stopPlayer();
  const mine = ++run;
  tracks = list;
  page = inPage;
  album.set(of);
  track.set(t);
  at.set(from);
  length.set(t.duration_secs);
  loading.set(true);
  takeSound("audio");
  try {
    const p = await api.audio(of.platform, t.id);
    if (mine !== run) return api.release(p.session_id);
    session = p.session_id;
    const a = new AudioPlayer(p.url, { rate: untracked(audioRate) });
    player = a;
    let resume = from;
    a.on("load", (e) => {
      if (Number.isFinite(e.duration)) length.set(e.duration);
      if (resume > 0) a.seek(resume);
      resume = 0;
    });
    a.on("progress", (e) => {
      if (resume > 0) return;
      at.set(e.currentTime);
      if (Math.abs(e.currentTime - savedAt) >= 10) savePosition();
    });
    a.on("buffer", (e) => loading.set(e.buffering));
    a.on("end", ended);
    a.on("error", (e) => {
      if (mine === run) fail(e.message);
    });
    await a.play();
    if (mine !== run) return;
    loading.set(false);
    playing.set(true);
    savePosition();
    describe(of, t);
  } catch (e) {
    if (mine === run) fail(message(e));
  }
}

function fail(text: string) {
  savePosition();
  // Its address may have expired: the next press asks for a new one.
  run++;
  stopPlayer();
  loading.set(false);
  say(`播放失败：${text}`);
}

function describe(of: AlbumRef, t: Track) {
  try {
    MediaSession.metadata = { title: t.title, artist: of.author, album: of.title };
    MediaSession.playbackState = "playing";
    MediaSession.setActionHandler("play", () => toggleAudio());
    MediaSession.setActionHandler("pause", () => toggleAudio());
    MediaSession.setActionHandler("stop", () => closeAudio());
  } catch {
    // The system shows nothing; the sound plays.
  }
}

/** Goes on with an album where the user left it, else from its first track. */
export async function resumeAlbum(of: AlbumRef) {
  const seen = lastSeen(of.platform, of.id);
  // The page, then the track, whose id may be an address.
  const [, p, id] = /^(\d+):(.*)$/s.exec(seen?.episode_id ?? "") ?? [];
  let inPage = Number(p) || 1;
  try {
    let list = await api.tracks(of.platform, of.id, inPage);
    let found = list.findIndex((t) => t.id === id);
    if (id && found < 0) {
      // Newer ones came before it since.
      const after = await api.tracks(of.platform, of.id, inPage + 1).catch(() => []);
      found = after.findIndex((t) => t.id === id);
      if (found >= 0) [list, inPage] = [after, inPage + 1];
    }
    const index = found >= 0 ? found : list.findIndex((t) => t.is_free);
    if (index < 0) return say("这张专辑没有可以试听的内容");
    const near = seen && seen.position_ms >= seen.duration_ms - 5000;
    await playTrack(of, list, index, inPage, found >= 0 && seen && !near ? seen.position_ms / 1000 : 0);
  } catch (e) {
    say(message(e));
  }
}

function ended() {
  at.set(untracked(length));
  savePosition();
  playing.set(false);
  if (untracked(sleep) === "end") return setSleep("0");
  void nextTrack();
}

/** The next track that plays, on the next page when this one is done. */
export async function nextTrack() {
  const now = untracked(track);
  const of = untracked(album);
  if (!now || !of) return;
  const i = tracks.findIndex((t) => t.id === now.id);
  const next = tracks.findIndex((t, n) => n > i && t.is_free);
  if (next >= 0) return playTrack(of, tracks, next, page);
  try {
    const more = await api.tracks(of.platform, of.id, page + 1);
    const first = more.findIndex((t) => t.is_free);
    if (first >= 0 && untracked(track)?.id === now.id) return playTrack(of, more, first, page + 1);
  } catch {
    // The last page.
  }
  say("没有下一集可以播放");
}

export function previousTrack() {
  const now = untracked(track);
  const of = untracked(album);
  if (!now || !of) return;
  const i = tracks.findIndex((t) => t.id === now.id);
  for (let n = i - 1; n >= 0; n--) if (tracks[n]!.is_free) return void playTrack(of, tracks, n, page);
  seekAudio(0);
}

export function toggleAudio() {
  if (!player) {
    const of = untracked(album);
    const t = untracked(track);
    if (of && t) void playTrack(of, tracks, tracks.indexOf(t), page, untracked(at));
    return;
  }
  if (untracked(playing)) pauseAudio();
  else {
    takeSound("audio");
    playing.set(true);
    const now = player;
    now.play().catch((e) => now === player && fail(message(e)));
    setSession("playing");
  }
}

function pauseAudio() {
  if (!player || !untracked(playing)) return;
  player.pause();
  playing.set(false);
  setSession("paused");
  savePosition();
}

function setSession(state: "playing" | "paused" | "none") {
  try {
    MediaSession.playbackState = state;
  } catch {
    // As `describe`.
  }
}

export function seekAudio(seconds: number) {
  const to = Math.max(0, Math.min(seconds, untracked(length)));
  at.set(to);
  player?.seek(to);
}

export function setAudioRate(r: number) {
  audioRate.set(r);
  if (player) player.rate = r;
  save("audio_rate", String(r));
}

export function setSleep(value: string) {
  clearTimeout(sleepTimer);
  sleep.set(value);
  const minutes = Number(value);
  if (minutes > 0) {
    sleepTimer = setTimeout(() => {
      // The user may have gone on to a video since.
      pauseAll();
      sleep.set("0");
      say("定时已到，已暂停播放");
    }, minutes * 60_000);
  }
}

function savePosition() {
  const of = untracked(album);
  const t = untracked(track);
  if (!of || !t || !player) return;
  savedAt = untracked(at);
  record({
    platform: of.platform,
    item_id: of.id,
    title: of.title,
    cover_url: of.cover_url,
    // The page finds the track again.
    episode_id: `${page}:${t.id}`,
    position_ms: savedAt * 1000,
    duration_ms: untracked(length) * 1000,
  });
}

function stopPlayer() {
  player?.dispose();
  player = null;
  playing.set(false);
  api.release(session);
  session = "";
}

export function closeAudio() {
  savePosition();
  run++;
  stopPlayer();
  setSleep("0");
  album.set(null);
  track.set(null);
  setSession("none");
}

onSilence("audio", pauseAudio);
