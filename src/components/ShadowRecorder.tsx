import { Text, View, cleanup } from "nsh";
import { support } from "../stores/office";
import { forgetRecording, playClip, recorded, recording, speaking, startRecording, stopRecording, stopVoice } from "../stores/voice";
import { TextButton } from "../ui/kit";

/** Records the learner's own voice, to hear it beside the original. The recording is deleted when this goes. */
export function ShadowRecorder() {
  cleanup(() => {
    stopVoice();
    void stopRecording().then(forgetRecording);
  });
  return (
    <View class="flex-row flex-wrap items-center" style={{ gap: 8 }}>
      {support().microphone ? (
        <>
          <TextButton
            kind={recording() ? "danger" : undefined}
            label={recording() === "on" ? "停止录音" : recording() ? "等待允许使用麦克风" : "录下跟读"}
            onPress={() => void (recording() ? stopRecording() : startRecording())}
          />
          <TextButton label={speaking() === recorded() && recorded() ? "停止" : "听我的录音"} disabled={!recorded() || recording() !== ""} onPress={() => (speaking() ? stopVoice() : playClip(recorded()))} />
          <Text class="text-[11px] text-muted-foreground">{recording() === "on" ? "正在录音，最长两分钟" : recorded() ? "录好了，离开这里就会删除" : "录音只留在这台电脑上"}</Text>
        </>
      ) : (
        <Text class="text-[11px] text-muted-foreground">录音对比目前只支持 macOS；句尾会照常停下，方便你跟读。</Text>
      )}
    </View>
  );
}
