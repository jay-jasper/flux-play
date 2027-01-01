import { Text, View, cleanup, signal, untracked } from "nsh";
import { api, message } from "../bridge/engine";
import { aiApiKey, aiBaseUrl, aiModel, whisperKey, whisperLang, whisperModel, whisperUrl } from "../stores/ai";
import { say } from "../stores/app";
import { support } from "../stores/office";
import { forgetRecording, recorded, recording, startRecording, stopRecording } from "../stores/voice";
import { openSettings } from "../screens/settings/nav";
import { TextButton } from "../ui/kit";
import { fileUrl } from "../utils/format";

/** A service of this computer needs no key. */
const ready = (url: string, key: string, model: string) => url.trim() !== "" && model.trim() !== "" && (key.trim() !== "" || /127\.0\.0\.1|localhost/.test(url));
export const aiReady = () => ready(aiBaseUrl(), aiApiKey(), aiModel());
export const whisperReady = () => ready(whisperUrl(), whisperKey(), whisperModel());

/** What the AI could not do, and the way to where it is set up. */
export function AiError(p: { text: string }) {
  return (
    <View class="flex-row items-center" style={{ gap: 8 }}>
      <Text class="flex-1 text-[12px] text-destructive" style={{ lineHeight: 18 }}>{p.text}</Text>
      <TextButton label="去设置 AI" shown={aiReady() ? "看看设置" : "去填写"} onPress={() => openSettings("ai", "AI 模型")} />
    </View>
  );
}

/** Says a sentence in place of typing it: recorded, written down by the Whisper service, then given to `onText`. */
export function VoiceInput(p: { disabled?: boolean; onText: (text: string) => void }) {
  const writing = signal(false);
  let gone = false;
  cleanup(() => {
    gone = true;
    void stopRecording().then(forgetRecording);
  });

  function start() {
    if (!untracked(support).microphone) return say("用嘴说目前只支持 macOS，请直接打字");
    if (!untracked(whisperReady)) {
      say("先填好语音识别的 Key，才能把说的话变成文字");
      return openSettings("ai", "语音识别");
    }
    void startRecording();
  }

  async function finish() {
    writing.set(true);
    try {
      await stopRecording();
      const file = untracked(recorded);
      if (!file) return;
      const cues = await api.transcribeAudio(fileUrl(file), untracked(whisperUrl), untracked(whisperKey), untracked(whisperModel), untracked(whisperLang));
      const text = cues.map((c) => c.text.trim()).join(" ").trim();
      if (gone) return;
      if (text) p.onText(text);
      else say("没有听清，再说一次，或者直接打字");
    } catch (e) {
      if (!gone) say(`没有听写成功：${message(e)}`);
    } finally {
      forgetRecording();
      writing.set(false);
    }
  }

  return (
    <TextButton
      kind={recording() ? "danger" : undefined}
      label={writing() ? "正在听写" : recording() === "on" ? "说完了" : recording() ? "等待允许使用麦克风" : "用嘴说"}
      disabled={writing() || (p.disabled ?? false)}
      onPress={() => void (untracked(recording) === "on" ? finish() : untracked(recording) ? stopRecording() : start())}
    />
  );
}
