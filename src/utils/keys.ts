import { keymap, untracked } from "nsh";
import { closeLive } from "../components/LiveStage";
import { closeComic, comicImages, turnComic } from "../stores/comic";
import { paletteOpen, togglePalette } from "../components/CommandPalette";
import { closePlayer, isFullScreen, toggleFullScreen } from "../components/VideoPlayer";
import { asking } from "../stores/accounts";
import { closeAnime, closeSite, site } from "../stores/anime";
import { go, hideNow, lying, screen, shortcutsOpen, toggleLying, type Screen } from "../stores/app";
import { selected } from "../screens/WallpaperScreen";
import { HOTKEYS, disguised, toggleClickThrough, toggleDisguise, toggleOfficeMode } from "../stores/office";
import { homeWords } from "../stores/home";
import * as audio from "../stores/audio";
import * as live from "../stores/live";
import * as player from "../stores/player";
import { skipStep } from "../stores/prefs";
import * as reader from "../stores/reader";
import { endWelcome, welcoming } from "../stores/welcome";
import { markLoop, shoot, stepFrame } from "../stores/tools";

export const MAIN_SCREENS: Screen[] = ["douyin", "bilibili", "youtube", "tiktok", "renren", "hongguo", "live", "novel", "audio"];

const video = () => untracked(player.item) !== null;
const onAir = () => untracked(live.stageOpen);

/** Under the disguise the app hears one key, the one that leaves it: another would play on or close what waits. */
const hidden = () => untracked(disguised);
const awake = (keys: Record<string, () => unknown>) => Object.fromEntries(Object.entries(keys).map(([key, does]) => [key, () => void (hidden() || does())]));

export function togglePlaying() {
  if (hidden()) return;
  if (video()) player.togglePlay();
  else if (onAir()) live.toggleLive();
  else audio.toggleAudio();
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
  else if (onAir()) live.setLiveVolume(untracked(live.liveVolume) + by);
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
      [HOTKEYS.office]: toggleOfficeMode,
      [HOTKEYS.through]: toggleClickThrough,
      escape: back,
    }),
    { when: "always" },
  );
  keymap.bind({ [HOTKEYS.disguise]: toggleDisguise }, { when: "always" });
  keymap.bind(
    awake({
      space: togglePlaying,
      left: () => skip(-1),
      right: () => skip(1),
      "shift+left": () => video() && player.skip(-30),
      "shift+right": () => video() && player.skip(30),
      ",": () => video() && player.faster(-1),
      ".": () => video() && player.faster(1),
      "shift+[": () => video() && player.shiftSubtitle(-0.5),
      "shift+]": () => video() && player.shiftSubtitle(0.5),
      up: () => upDown(-1),
      down: () => upDown(1),
      pageup: () => flows() && player.step(-1),
      pagedown: () => flows() && player.step(1),
      "shift+up": () => louder(0.05),
      "shift+down": () => louder(-0.05),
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
