import { Text, Video, View, windowSize } from "nsh";
import * as audio from "../stores/audio";
import * as radio from "../stores/radio";
import { AUDIO_RATES, SLEEP_CHOICES } from "../stores/audio";
import { glass } from "../ui/glass";
import { Cover, Icon, roomLeft, roomRight, IconButton, Picker } from "../ui/kit";
import { Scrubber } from "../ui/Scrubber";
import { clock } from "../utils/format";

/** What is heard, floating at the window's bottom wherever the user goes. */
export function AudioBar() {
  return (
    <View class="flex-row items-center gap-3" style={{ ...glass("sheet"), position: "absolute", left: roomLeft(), right: roomRight(), bottom: 16, height: 68, paddingHorizontal: 16, borderRadius: 34 }}>
      <View style={{ width: 46 }}>
        <Cover url={audio.album()?.cover_url ?? ""} ratio={1} radius={23} />
      </View>
      <View style={{ width: windowSize().width < 1100 ? 120 : 210, gap: 2 }}>
        <Text class="text-[13px] font-medium text-foreground line-clamp-1">{audio.track()?.title ?? ""}</Text>
        <Text class="text-[12px] text-muted-foreground line-clamp-1">{audio.album()?.title ?? ""}</Text>
      </View>
      <IconButton icon="previous" label="上一集" onPress={audio.previousTrack} />
      <IconButton
        icon={audio.playing() ? "pause" : "play"}
        label={audio.playing() ? "暂停音频" : "播放音频"}
        size={24}
        box={40}
        onPress={audio.toggleAudio}
      />
      <IconButton icon="next" label="下一集" onPress={() => void audio.nextTrack()} />
      <Text class="text-[12px] text-muted-foreground tabular-nums text-right" style={{ minWidth: 48 }}>
        {audio.loading() ? "缓冲中" : clock(audio.at())}
      </Text>
      <Scrubber label="音频进度" value={audio.at()} max={audio.length()} onSeek={audio.seekAudio} />
      <Text class="text-[12px] text-muted-foreground tabular-nums" style={{ minWidth: 48 }}>
        {clock(audio.length())}
      </Text>
      <Picker
        label="音频倍速"
        items={AUDIO_RATES.map((r) => ({ value: String(r), title: `${r}×` }))}
        value={String(audio.audioRate())}
        shown={`${audio.audioRate()}×`}
        onChange={(v) => audio.setAudioRate(Number(v))}
      />
      <Picker
        label="定时关闭"
        icon="timer"
        items={SLEEP_CHOICES}
        value={audio.sleep()}
        shown={audio.sleep() === "0" ? "定时" : SLEEP_CHOICES.find((c) => c.value === audio.sleep())!.title}
        onChange={audio.setSleep}
      />
      <IconButton icon="close" label="关闭音频" onPress={audio.closeAudio} />
    </View>
  );
}

/** A radio station, or a song of the user's own server: heard wherever the user goes, as the audio bar. */
export function RadioBar() {
  const s = () => radio.station();
  return (
    <View testID="radio-bar" class="flex-row items-center gap-3" style={{ ...glass("sheet"), position: "absolute", left: roomLeft(), right: roomRight(), bottom: 16, height: 68, paddingHorizontal: 16, borderRadius: 34 }}>
      <View class="bg-muted items-center justify-center" style={{ width: 46, height: 46, borderRadius: 23 }}><Icon name="radio" size={22} /></View>
      <View class="flex-1" style={{ gap: 2, minWidth: 0 }}>
        <Text class="text-[13px] font-medium text-foreground line-clamp-1">{s()?.name ?? ""}</Text>
        <Text class="text-[12px] text-muted-foreground line-clamp-1">{radio.radioWaits() ? "正在连接" : [s()?.country, s()?.bitrate ? `${s()!.bitrate} kbps` : "", s()?.tags].filter(Boolean).join(" · ")}</Text>
      </View>
      <IconButton icon={radio.radioPaused() ? "play" : "pause"} label={radio.radioPaused() ? "继续收听" : "暂停收听"} size={24} box={40} onPress={radio.toggleRadio} />
      <IconButton icon="close" label="关闭电台" onPress={radio.closeRadio} />
    </View>
  );
}

/** What sounds, without a picture. */
export function RadioSound() {
  return (
    <View style={{ position: "absolute", width: 1, height: 1, opacity: 0.01, pointerEvents: "none" }}>
      <Video src={radio.station()!.url} paused={radio.radioPaused()} onProgress={(e) => e.currentTime > 0 && radio.radioHeard()} onError={(e) => radio.failRadio(e.message)} onEnd={radio.closeRadio} style={{ width: 1, height: 1 }} />
    </View>
  );
}
