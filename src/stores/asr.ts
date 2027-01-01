import { effect, signal, untracked } from "nsh";
import { api, message, type Cue } from "../bridge/engine";
import { whisperKey, whisperLang, whisperModel, whisperUrl } from "./ai";
import { say } from "./app";
import * as player from "./player";

/** Subtitles written down from the sound, by the Whisper service the user chose. */

export const transcribing = signal(false);
/** Of the videos of this session: another quality or a line that broke loads the video anew, without them. */
const heard = new Map<string, Cue[]>();

export async function transcribe() {
  const of = untracked(player.playable);
  if (!of?.url || of.page) return say("这个视频在网页里播放，听不到它的声音");
  if (untracked(transcribing)) return;
  const key = untracked(player.playingKey);
  transcribing.set(true);
  say("正在取出声音并听写");
  try {
    const cues = await api.transcribeAudio(of.url, untracked(whisperUrl), untracked(whisperKey), untracked(whisperModel), untracked(whisperLang));
    heard.set(key, cues);
    // Another may play by now: it has them when it comes back.
    if (untracked(player.playingKey) === key) player.cues.set(cues);
    say(`听写好了，共 ${cues.length} 句`);
  } catch (e) {
    say(`没有听写成功：${message(e)}`);
  } finally {
    transcribing.set(false);
  }
}

/** Gives a video its lines back when it is loaded again and has none of its own. */
export function keepHeard() {
  effect(() => {
    const cues = heard.get(player.playingKey());
    if (cues && player.ready() && player.cues().length === 0 && !untracked(player.shownSubtitle)) player.cues.set(cues);
  });
}
