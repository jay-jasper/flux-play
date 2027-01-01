import { Text, View, signal } from "nsh";
import { LookTuning } from "../../components/Tuning";
import * as prefs from "../../stores/prefs";
import { glass } from "../../ui/glass";
import type { IconName } from "../../ui/icons";
import { Icon } from "../../ui/kit";

/** The marks of the controls' parts in the preview; the others are words there. */
const MARKS: Partial<Record<prefs.BarPart, IconName>> = { danmaku: "danmaku", loop: "loop", frames: "frame-next", shot: "camera", timer: "timer", download: "download", pip: "pip", tune: "filter", full: "fullscreen" };
const SHORT: Partial<Record<prefs.BarPart, string>> = { source: "片源", subtitle: "字幕", rate: "倍速", fit: "画面" };

export function PlayerPage() {
  const width = signal(600);
  /** The preview is a player 1240 wide, made smaller. */
  const small = () => width() / 1240;
  const whole = () => prefs.barDocked() || prefs.barWidth() >= prefs.WIDEST;
  return (
    <>
      <View onLayout={(e) => width.set(Math.max(1, e.bounds.size.width))}>
        <View
          accessibilityLabel="播放器预览"
          style={{ height: 250, borderRadius: 24, overflow: "hidden", borderWidth: 1, borderColor: "rgba(170,220,255,0.18)", backgroundImage: "linear-gradient(140deg, #17344d, #0c1524 55%, #2b2350)" }}
        >
          <View style={{ position: "absolute", left: 0, bottom: 0, width: 1240, height: 250 / small(), transformOrigin: "0% 100%", scale: small() }}>
            <View style={{ position: "absolute", left: 0, right: 0, bottom: Math.max(124, prefs.subtitleLift()), alignItems: "center" }}>
              <Text style={{ color: prefs.subtitleColor(), fontSize: prefs.subtitleSize(), lineHeight: Math.round(prefs.subtitleSize() * 1.5), fontWeight: 600, borderRadius: 12, paddingHorizontal: 12, paddingVertical: 4, backgroundColor: `rgba(3,6,12,${prefs.subtitleGround()})`, textShadow: prefs.subtitleGround() < 0.3 ? prefs.edgeOf("outline") : undefined }}>字幕会是这个样子</Text>
            </View>
            <View style={{ position: "absolute", left: prefs.barDocked() ? 0 : 16, right: prefs.barDocked() ? 0 : 16, bottom: prefs.barDocked() ? 0 : 16, alignItems: "center" }}>
              <View style={{ width: whole() ? "100%" : prefs.barWidth(), transformOrigin: "50% 100%", scale: prefs.barScale(), paddingHorizontal: 16, paddingVertical: 8, gap: 2 }}>
                <View style={{ position: "absolute", left: 0, right: 0, top: 0, bottom: 0, ...glass("sheet"), borderRadius: prefs.barDocked() ? 0 : 24, opacity: prefs.barOpacity() }} />
                <View class="flex-row items-center" style={{ height: 24 }}>
                  <View class="bg-input" style={{ flex: 1, height: 4, borderRadius: 2 }}><View style={{ width: "38%", height: 4, borderRadius: 2, backgroundColor: prefs.accentColors()[1] }} /></View>
                </View>
                <View class="flex-row items-center" style={{ height: 44 }}>
                  <View class="flex-1 flex-row"><Icon name="volume" /></View>
                  <View style={{ width: 44, height: 44, borderRadius: 22, alignItems: "center", justifyContent: "center", backgroundImage: `linear-gradient(120deg, ${prefs.accentColors()[0]}, ${prefs.accentColors()[1]})` }}><Icon name="play" size={24} tone="ink" /></View>
                  <View class="flex-1 flex-row items-center justify-end" style={{ gap: 12 }}>
                    {() => prefs.barParts().map((b) => (MARKS[b] ? <Icon name={MARKS[b]!} /> : <Text class="text-[13px] text-foreground">{SHORT[b] ?? ""}</Text>))}
                  </View>
                </View>
              </View>
            </View>
          </View>
        </View>
      </View>
      <View style={{ ...glass("panel"), borderRadius: 24, padding: 20, gap: 12 }}>
        <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>用于横屏播放器，播放时按 C 也能改。有些按钮只在用得上时出现，比如没有弹幕的视频不显示弹幕按钮。</Text>
        <LookTuning />
      </View>
    </>
  );
}
