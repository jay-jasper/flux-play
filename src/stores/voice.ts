import { AudioPlayer, signal, untracked } from "nsh";
import { api, message } from "../bridge/engine";
import { say } from "./app";
import { fileUrl } from "../utils/format";
import { onSilence, takeSound } from "./sound";

/** What is read aloud by the system, a card's own sound, and the user's recording of themselves. */

/** The text read or the file played now; empty for silence. */
export const speaking = signal("");
let run = 0;
let player: AudioPlayer | null = null;

function endClip() {
  player?.dispose();
  player = null;
}

/** Reads `text` to its end: whether it got there. `lang` is `zh`, `ja`, `ko` or `en`; without it the letters tell. */
export async function speak(text: string, lang = ""): Promise<boolean> {
  if (!text.trim()) return true;
  takeSound("voice");
  endClip();
  const mine = ++run;
  speaking.set(text);
  try {
    return await api.nativeTtsSpeak(text, lang);
  } catch (e) {
    if (mine === run) say(message(e));
    return false;
  } finally {
    if (mine === run) speaking.set("");
  }
}

/** Plays a sound file of this computer. */
export function playClip(file: string) {
  stopVoice();
  takeSound("voice");
  const mine = ++run;
  const over = (why = "") => {
    if (mine !== run) return;
    speaking.set("");
    endClip();
    if (why) say(`这段声音放不出来：${why}`);
  };
  speaking.set(file);
  try {
    player = new AudioPlayer(fileUrl(file));
    player.on("end", () => over());
    player.on("error", (e) => over(e.message));
    player.play().catch((e) => over(message(e)));
  } catch (e) {
    over(message(e));
  }
}

export function stopVoice() {
  run++;
  endClip();
  if (!untracked(speaking)) return;
  speaking.set("");
  try {
    api.nativeTtsStop();
  } catch {
    // Without an engine nothing speaks.
  }
}

// The user's own voice

export const recording = signal<"" | "asking" | "on">("");
/** The last recording; empty before one. */
export const recorded = signal("");
let turn = 0;
const nextTurn = () => (turn = Math.max(turn + 1, Date.now()));

export async function startRecording() {
  if (untracked(recording)) return;
  takeSound("voice");
  stopVoice();
  forgetRecording();
  const mine = nextTurn();
  recording.set("asking");
  try {
    const { state, file } = await api.recordStart(mine);
    if (mine !== turn) return api.recordForget(file);
    if (state === "on") {
      recorded.set(file);
      return recording.set("on");
    }
    recording.set("");
    if (state === "denied") say("没有麦克风权限：请在系统设置 → 隐私与安全性 → 麦克风里允许 FluxPlay");
    if (state === "missing") say("没有找到可以用的麦克风");
  } catch (e) {
    if (mine !== turn) return;
    recording.set("");
    say(message(e));
  }
}

/** Ends the recording and lets the microphone go. */
export async function stopRecording() {
  if (!untracked(recording)) return;
  const mine = nextTurn();
  recording.set("");
  await api.recordStop(mine).catch((e) => say(message(e)));
}

export function forgetRecording() {
  const file = untracked(recorded);
  recorded.set("");
  if (file) api.recordForget(file);
}

onSilence("voice", () => {
  stopVoice();
  void stopRecording();
});
