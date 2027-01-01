import { restoreAnime } from "./anime";
import { restoreSites } from "./sites";
import { untracked } from "nsh";
import { restoreLook, restoreStart, setAppearance, setStartScreen } from "./app";
import { restoreAi } from "./ai";
import { restoreShield } from "./entertainment";
import { loadDownloads, loadFavorites, loadHistory } from "./library";
import { restorePosters } from "./local";
import { restoreOffice } from "./office";
import { restorePlaylists } from "./playlists";
import { loadRules } from "./rules";
import { restoreStudy } from "./study";
import { restoreSync } from "./sync";
import { restoreTracker } from "./tracker";
import { restoreWallpapers } from "./wallpaper";
import { restoreWelcome } from "./welcome";
import { restoreAudio, setAudioRate } from "./audio";
import { restorePlayer, resetPlayer } from "./player";
import { resetPrefs, restorePrefs } from "./prefs";
import { fontSize, resizeText, restoreReader } from "./reader";

const FONT = untracked(fontSize);

/** Takes over the saved settings, at the start and after a backup was read. */
export function restoreSettings() {
  restoreLook();
  restorePrefs();
  restorePlayer();
  restoreAnime();
  restoreSites();
  restoreAudio();
  restoreReader();
  restoreWelcome();
  restoreShield();
  restorePosters();
}

/** Reads all that is saved again: after a backup was read in, nothing old stays on the screen or is written back. */
export async function reloadSaved() {
  loadHistory();
  loadFavorites();
  loadDownloads();
  restoreStart();
  restoreSettings();
  restoreAi();
  restoreStudy();
  restoreSync();
  restoreTracker();
  restorePlaylists();
  restoreOffice();
  restoreWallpapers();
  await loadRules();
}

/** Everything about look and playing as it was at first; accounts, sources, the proxy and folders stay. */
export function resetSettings() {
  setAppearance("system");
  setStartScreen("home");
  resetPrefs();
  resetPlayer();
  setAudioRate(1);
  resizeText(FONT - untracked(fontSize));
}
