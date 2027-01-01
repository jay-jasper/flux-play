import { signal, untracked } from "nsh";
import { api, message, type RadioStation } from "../bridge/engine";
import { say } from "./app";
import { onSilence, takeSound } from "./sound";

/** A station, or a song of the user's own server, in the bar at the window's bottom wherever the user goes. */

export const station = signal<RadioStation | null>(null);
export const radioPaused = signal(false);

/** Nothing is heard of the station yet. */
export const radioWaits = signal(false);
/** In ms: one that is silent for so long is given up. */
const PATIENCE = 20_000;
let patience: ReturnType<typeof setTimeout> | undefined;

function awaitSound() {
  clearTimeout(patience);
  radioWaits.set(true);
  patience = setTimeout(() => failRadio("等了 20 秒还没有声音"), PATIENCE);
}
/** It sounds, or need not any more. */
export function radioHeard() {
  clearTimeout(patience);
  if (untracked(radioWaits)) radioWaits.set(false);
}

export function playStation(s: RadioStation) {
  takeSound("radio");
  station.set(s);
  radioPaused.set(false);
  awaitSound();
}

export function toggleRadio() {
  if (!untracked(station)) return;
  const play = untracked(radioPaused);
  if (play) {
    takeSound("radio");
    awaitSound();
  } else radioHeard();
  radioPaused.set(!play);
}

export function closeRadio() {
  radioHeard();
  station.set(null);
  radioPaused.set(false);
}

export function failRadio(why: string) {
  const s = untracked(station);
  closeRadio();
  if (s) say(`${s.name} 放不出来${why ? `：${why}` : ""}`);
}

export const radioPlays = () => station() !== null && !radioPaused();

onSilence("radio", () => {
  if (!untracked(radioPlays)) return;
  radioHeard();
  radioPaused.set(true);
});

// The directory of stations

export const radioTag = signal("lofi");
export const radioQuery = signal("");
export const stations = signal<RadioStation[]>([]);
export const radioLoading = signal(false);
/** Why the directory gave nothing; empty when it did, also when it knows no such station. */
export const radioError = signal("");
/** Whether a further page may hold some. */
export const moreStations = signal(false);
let page = 1;
let run = 0;

export async function loadStations(more = false) {
  const mine = ++run;
  const wanted = more ? page + 1 : 1;
  radioLoading.set(true);
  radioError.set("");
  try {
    const list = await api.searchRadioStations(untracked(radioQuery), untracked(radioTag), wanted);
    if (mine !== run) return;
    page = wanted;
    const before = more ? untracked(stations) : [];
    stations.set([...before, ...list.filter((s) => !before.some((b) => b.id === s.id))]);
    moreStations.set(list.length > 0);
  } catch (e) {
    if (mine !== run) return;
    radioError.set(message(e));
    // Beside the stations that are there, the list has no place for it.
    if (more) say(message(e));
  } finally {
    if (mine === run) radioLoading.set(false);
  }
}
