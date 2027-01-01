import { cleanup, effect, keymap, untracked } from "nsh";
import { closeLive } from "../components/LiveStage";
import { closeComic, comicImages, turnComic } from "../stores/comic";
import { paletteOpen, togglePalette } from "../components/CommandPalette";
import { closePlayer, isFullScreen, toggleFullScreen } from "../components/VideoPlayer";
import { asking } from "../stores/accounts";
import { closeAnime, closeSite, site } from "../stores/anime";
import { go, hideNow, lying, saveSoon, screen, shortcutsOpen, toggleLying, type Screen } from "../stores/app";
import { selected } from "../screens/WallpaperScreen";
import { HOTKEYS, ON_HOTKEY, disguised } from "../stores/office";
import { homeWords } from "../stores/home";
import * as audio from "../stores/audio";
import * as live from "../stores/live";
import * as player from "../stores/player";
import { skipStep } from "../stores/prefs";
import { radioPaused, station, toggleRadio } from "../stores/radio";
import * as reader from "../stores/reader";
import { endWelcome, welcoming } from "../stores/welcome";
import { markLoop, shoot, stepFrame } from "../stores/tools";
import { toggleWall, wallMode, wallPlays, wallSlots } from "../stores/wall";

export const MAIN_SCREENS: Screen[] = ["douyin", "bilibili", "youtube", "tiktok", "renren", "hongguo", "live", "novel", "audio"];

const video = () => untracked(player.item) !== null;
const onAir = () => untracked(live.stageOpen);

/** Under the disguise the app hears one key, the one that leaves it: another would play on or close what waits. */
const hidden = () => untracked(disguised);
const awake = (keys: Record<string, () => unknown>) => Object.fromEntries(Object.entries(keys).map(([key, does]) => [key, () => void (hidden() || does())]));

/** What the play key and the menus act on, in the order in which one lies over the other; `null` while nothing is open. */
export function onNow(): { title: string; plays: boolean; toggle: () => void } | null {
  const it = player.item();
  if (it) return { title: it.title, plays: !player.paused(), toggle: player.togglePlay };
  if (live.stageOpen()) return { title: "直播", plays: !live.livePaused(), toggle: live.toggleLive };
  if (screen() === "live" && wallMode() && wallSlots().length > 0) return { title: "直播四宫格", plays: wallPlays(), toggle: toggleWall };
  const s = station();
  // As the bar at the bottom: the radio's, unless an album plays.
  if (s && !audio.playing()) return { title: s.name, plays: !radioPaused(), toggle: toggleRadio };
  const t = audio.track();
  return t && { title: t.title, plays: audio.playing(), toggle: audio.toggleAudio };
}

export function togglePlaying() {
  if (!hidden()) untracked(onNow)?.toggle();
}

export function stepPlaying(by: 1 | -1) {
  if (hidden()) return;
  if (video()) player.step(by);
  else if (untracked(reader.book)) reader.stepChapter(by);
  else if (by > 0) void audio.nextTrack();
  else audio.previousTrack();
}

function skip(by: 1 | -1) {
  // From right to left, as manga is read.
  if (untracked(comicImages).length > 0) return turnComic(by > 0 ? -1 : 1);
  if (video()) player.skipStepped(by);
  else if (untracked(reader.book)) reader.stepChapter(by);
  else if (untracked(audio.track)) audio.seekAudio(untracked(audio.at) + by * untracked(skipStep));
}

function louder(by: number) {
  if (video()) player.louder(by);
  else if (onAir()) live.setLiveVolume(untracked(live.liveVolume) + by, saveSoon);
}

const flows = () => untracked(player.tall);

/** Through short videos as on their own sites; elsewhere the sound. */
function upDown(by: 1 | -1) {
  if (flows()) player.step(by);
  else louder(-by * 0.05);
}

/** Closes what is on top: the sign-in, the list of keys, full screen, then the player or novel. */
export function back() {
  if (untracked(paletteOpen)) return paletteOpen.set(false);
  if (untracked(asking)) return asking.set("");
  if (untracked(shortcutsOpen)) return shortcutsOpen.set(false);
  if (untracked(welcoming)) return endWelcome(true);
  if (untracked(comicImages).length > 0) return closeComic();
  if (untracked(site)) return closeSite();
  if ((video() || onAir()) && untracked(isFullScreen)) return toggleFullScreen();
  const open = untracked(player.side);
  // What the picture is set with goes first; the field in it may be typed in.
  if (video() && open && (untracked(player.tall) || open === "danmaku" || open === "more")) player.side.set(null);
  else if (video() && untracked(lying)) toggleLying();
  else if (video()) closePlayer();
  else if (onAir() && untracked(live.talkOpen)) live.talkOpen.set(false);
  else if (onAir()) closeLive();
  else if (untracked(reader.book)) reader.closeBook();
  else if (untracked(screen) === "wallpaper") selected.set(null);
  else if (untracked(screen) === "anime") closeAnime();
  else if (untracked(screen) === "home") homeWords.set("");
}

export function bindKeys() {
  keymap.bind(
    awake({
      ...Object.fromEntries(MAIN_SCREENS.map((s, i) => [`mod+${i + 1}`, () => go(s)])),
      "mod+0": () => go("home"),
      "mod+/": () => shortcutsOpen.update((o) => !o),
      "mod+k": togglePalette,
      "mod+shift+h": hideNow,
      [HOTKEYS.office]: ON_HOTKEY.office,
      [HOTKEYS.through]: ON_HOTKEY.through,
      escape: back,
    }),
    { when: "always" },
  );
  keymap.bind({ [HOTKEYS.disguise]: ON_HOTKEY.disguise }, { when: "always" });
  // Not the button that was pressed last, which has the focus on Windows.
  keymap.bind("space", togglePlaying, { when: "notEditing", overFocused: "pointer" });
  // Held, they go on through time and loudness; pages, chapters and short videos turn once for each press.
  effect(() => {
    const through = keymap.bind(awake({ left: () => skip(-1), right: () => skip(1) }), {
      when: "notEditing",
      repeat: comicImages().length === 0 && (player.item() !== null || reader.book() === null),
    });
    const loudness = keymap.bind(awake({ up: () => upDown(-1), down: () => upDown(1) }), { when: "notEditing", repeat: !player.tall() });
    cleanup(() => (through(), loudness()));
  });
  keymap.bind(
    awake({
      "shift+left": () => video() && player.skip(-30),
      "shift+right": () => video() && player.skip(30),
      "shift+up": () => louder(0.05),
      "shift+down": () => louder(-0.05),
    }),
    { when: "notEditing", repeat: true },
  );
  keymap.bind(
    awake({
      ",": () => video() && player.faster(-1),
      ".": () => video() && player.faster(1),
      "shift+[": () => video() && player.shiftSubtitle(-0.5),
      "shift+]": () => video() && player.shiftSubtitle(0.5),
      pageup: () => flows() && player.step(-1),
      pagedown: () => flows() && player.step(1),
      x: () => video() && player.side.update((s) => (s === "comments" ? null : "comments")),
      z: () => video() && player.favoriteCurrent(),
      "[": () => stepPlaying(-1),
      "]": () => stepPlaying(1),
      m: () => (video() ? player.toggleMute() : onAir() && live.toggleLiveMute()),
      "shift+,": () => stepFrame(-1),
      "shift+.": () => stepFrame(1),
      a: () => video() && markLoop(),
      s: () => video() && void shoot(),
      c: () => video() && player.side.update((v) => (v === "more" ? null : "more")),
      d: () => (video() ? untracked(player.hasDanmaku) : onAir() && untracked(live.canTalk)) && player.toggleDanmaku(),
      // Short videos and dramas lie on their side instead, as large as a phone.
      f: () => (flows() && !untracked(isFullScreen) ? toggleLying() : (video() || onAir()) && toggleFullScreen()),
      h: () => video() && player.toggleClean(),
    }),
    { when: "notEditing" },
  );
}
