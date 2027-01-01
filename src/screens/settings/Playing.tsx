import { say } from "../../stores/app";
import * as player from "../../stores/player";
import * as prefs from "../../stores/prefs";
import type { Choice } from "../../ui/kit";
import { Amount, Group, Pick, PrefRow, Row, Sure } from "./parts";

const SUBTITLES: Choice[] = [
  { value: "", title: "不显示" },
  { value: "zh-Hans", title: "中文" },
  { value: "en", title: "英语" },
  { value: "ja", title: "日语" },
  { value: "ko", title: "韩语" },
];

const QUALITIES: Choice[] = [
  { value: "", title: "最高" },
  { value: "1080", title: "1080P" },
  { value: "720", title: "720P" },
  { value: "480", title: "480P" },
  { value: "360", title: "360P" },
];
const SKIPS: Choice[] = [5, 10, 15, 30].map((n) => ({ value: String(n), title: `${n} 秒` }));
const HOLDS: Choice[] = [1.5, 2, 2.5, 3].map((n) => ({ value: String(n), title: `${n}×` }));

export function Playing() {
  const spoken = () => SUBTITLES.find((s) => s.value && s.value.slice(0, 2) === player.subtitle().slice(0, 2))?.value ?? "";
  return (
    <>
      <Group title="连续观看">
        <PrefRow first title="自动播放下一集" hint="剧集和短视频放完后接着放下一个" of={prefs.autoNext} />
        <PrefRow title="从上次的位置继续" hint="关掉后每次都从头播放，历史仍会记录" of={prefs.resume} />
        <PrefRow title="提前加载下一个" hint="切换更快，会多用一点流量" of={prefs.loadAhead} />
        <PrefRow title="抖音和 TikTok 打开就播放" hint="像手机上那样直接看推荐，关掉后先显示封面列表" of={prefs.playFirst} />
        <PrefRow title="循环播放短视频" hint="放完后重放这一个，不放下一个" of={prefs.loopOne} />
        <PrefRow title="短视频和短剧清屏观看" hint="只留画面，动一下鼠标会出现返回和恢复按钮；播放时按 H 也能切换" of={prefs.cleanView} />
      </Group>
      <Group title="画面和声音">
        <PrefRow first title="每个平台分别记住" hint="播放时改的倍速、画面比例和清晰度只用在那个平台，下面的设置用于还没改过的平台" of={prefs.byPlatform} />
        <Row title="忘掉各平台的选择" hint="所有平台都重新用下面的设置">
          <Sure label="忘掉" confirm="确认忘掉" onPress={() => (player.forgetOwn(), say("各平台的选择已清除"))} />
        </Row>
        <Row title="音量">
          <Amount label="音量" value={player.volume()} max={1} step={0.05} shown={`${Math.round(player.volume() * 100)}%`} onChange={player.setVolume} />
        </Row>
        <Row title="播放速度">
          <Pick label="播放速度" items={player.RATES.map((r) => ({ value: String(r), title: `${r}×` }))} value={String(player.rate())} onChange={(v) => player.setRate(Number(v))} />
        </Row>
        <Row title="默认清晰度" hint="用于 YouTube 和哔哩哔哩；视频没有这一档时自动选择，播放时可以再换">
          <Pick label="默认清晰度" items={QUALITIES} value={prefs.usualQuality()} onChange={prefs.setUsualQuality} />
        </Row>
        <Row title="画面比例">
          <Pick label="画面比例" items={player.FITS} value={player.fit()} onChange={(v) => player.setFit(v as player.Fit)} />
        </Row>
        <Row title="字幕语言" hint="视频带有这种字幕时自动显示，目前只有 YouTube 提供">
          <Pick label="字幕语言" items={SUBTITLES} value={spoken()} onChange={player.setSubtitle} />
        </Row>
      </Group>
      <Group title="操作">
        <Row first title="← 和 → 跳过的时间" hint="视频和有声书都用这个时间">
          <Pick label="跳过的时间" items={SKIPS} value={String(prefs.skipStep())} onChange={(v) => prefs.setNumber(prefs.skipStep, Number(v))} />
        </Row>
        <Row title="按住短视频时的速度" hint="松开后恢复原来的速度">
          <Pick label="按住时的速度" items={HOLDS} value={String(prefs.holdRate())} onChange={(v) => prefs.setNumber(prefs.holdRate, Number(v))} />
        </Row>
      </Group>
    </>
  );
}
