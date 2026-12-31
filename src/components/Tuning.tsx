import { Text, View, Scroll, signal, untracked, type JSX, type Signal } from "nsh";
import { Button, Input } from "nsh/base";
import { say } from "../stores/app";
import * as live from "../stores/live";
import * as ent from "../stores/entertainment";
import * as player from "../stores/player";
import * as prefs from "../stores/prefs";
import * as tools from "../stores/tools";
import { FIELD, Icon, IconButton, Tabs, TextButton, Toggle, type Choice } from "../ui/kit";
import { Scrubber } from "../ui/Scrubber";
import { clock } from "../utils/format";
import { patternOf } from "../utils/danmaku";

/** The settings of the player that can be changed while it plays: in its side panel, and in the app's settings. */

function Part(p: { title: string; children?: JSX.Element }) {
  return (
    <View style={{ gap: 8 }}>
      <Text class="text-[13px] font-semibold text-foreground">{p.title}</Text>
      {p.children}
    </View>
  );
}

function Slide(p: { title: string; of: Signal<number>; min: number; max: number; step: number; shown: (v: number) => string; onChange?: (v: number) => void }) {
  return (
    <View class="flex-row items-center" style={{ minHeight: 32, gap: 12 }}>
      <Text class="text-[13px] text-foreground" style={{ width: 72 }}>{p.title}</Text>
      <Scrubber label={p.title} value={p.of() - p.min} max={p.max - p.min} step={p.step} live onSeek={(v) => (p.onChange ?? ((n: number) => prefs.setNumber(p.of, n)))(Number((v + p.min).toFixed(2)))} />
      <Text class="text-[12px] text-muted-foreground tabular-nums text-right" style={{ width: 48 }}>{p.shown(p.of())}</Text>
    </View>
  );
}

/** Several of these, each on or off, in a row. */
function Flags(p: { of: [string, Signal<boolean>][] }) {
  return (
    <View class="flex-row flex-wrap" style={{ gap: 8 }}>
      {p.of.map(([title, on]) => (
        <Chip title={title} on={on()} onPress={() => prefs.setSwitch(on, !untracked(on))} />
      ))}
    </View>
  );
}

function Chip(p: { title: string; on: boolean; onPress: () => void }) {
  return (
    <Button
      accessibilityLabel={p.title}
      selected={p.on}
      onPress={() => p.onPress()}
      class={`items-center justify-center rounded-full border transition duration-150 active:scale-95 focus-visible:ring-2 focus-visible:ring-ring ${p.on ? "bg-accent border-primary" : "bg-muted border-border hover:bg-accent"}`}
      style={{ height: 32, paddingHorizontal: 12 }}
    >
      <Text class={`text-[13px] ${p.on ? "text-foreground font-semibold" : "text-muted-foreground"}`}>{p.title}</Text>
    </Button>
  );
}

/** A choice of a few under its name. */
function Few<T extends string>(p: { title: string; items: Choice<T>[]; value: T; onChange: (v: T) => void }) {
  return (
    <View class="flex-row items-center" style={{ minHeight: 32, gap: 12 }}>
      <Text class="text-[13px] text-foreground" style={{ width: 72 }}>{p.title}</Text>
      <View class="flex-1"><Tabs items={p.items} value={p.value} onChange={p.onChange} /></View>
    </View>
  );
}

const percent = (v: number) => `${Math.round(v * 100)}%`;
const later = (v: number) => (v === 0 ? "准时" : `${v > 0 ? "晚" : "早"} ${Math.abs(v)} 秒`);
const nudge = (of: Signal<number>, by: number) => of.set(Number(Math.max(-60, Math.min(60, untracked(of) + by)).toFixed(1)));

function Shift(p: { title: string; of: Signal<number> }) {
  return (
    <View class="flex-row items-center" style={{ minHeight: 32, gap: 4 }}>
      <Text class="flex-1 text-[13px] text-foreground">{p.title}</Text>
      <TextButton label="早一点" onPress={() => nudge(p.of, -0.5)} />
      <Text class="text-[12px] text-muted-foreground tabular-nums text-center" style={{ width: 64 }}>{later(p.of())}</Text>
      <TextButton label="晚一点" onPress={() => nudge(p.of, 0.5)} />
    </View>
  );
}

// Danmaku

/** The words and patterns that keep a comment from showing. */
function Blocked() {
  const word = signal("");
  function add() {
    const w = word().trim();
    if (patternOf(w) === null) return say("这个正则表达式写得不对");
    if (w && !prefs.danmakuBlocked().includes(w)) prefs.setBlocked([...prefs.danmakuBlocked(), w]);
    word.set("");
  }
  return (
    <View style={{ gap: 8 }}>
      <View class="flex-row items-center" style={{ gap: 8 }}>
        <Input class={FIELD} accessibilityLabel="屏蔽词" placeholder="输入一个词，或 /正则/" value={word()} onChange={(e) => word.set(e.value)} onSubmit={add} />
        <TextButton label="添加" disabled={word().trim() === ""} onPress={add} />
      </View>
      {prefs.danmakuBlocked().length > 0 ? (
        <View class="flex-row flex-wrap" style={{ gap: 8 }}>
          {() =>
            prefs.danmakuBlocked().map((w) => (
              <Button
                accessibilityLabel={`不再屏蔽 ${w}`}
                onPress={() => prefs.setBlocked(prefs.danmakuBlocked().filter((o) => o !== w))}
                class="flex-row items-center rounded-full bg-muted border border-border hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
                style={{ height: 32, paddingLeft: 12, paddingRight: 8, gap: 4 }}
              >
                <Text class="text-[13px] text-foreground line-clamp-1" style={{ maxWidth: 220 }}>{w}</Text>
                <Icon name="close" size={14} tone="muted" />
              </Button>
            ))
          }
        </View>
      ) : null}
    </View>
  );
}

/** All about danmaku, seen at once on the picture beside it. */
export function DanmakuPanel(p?: { live?: boolean }) {
  const many = () => player.danmaku().length;
  const says = () => (p?.live ? (live.talk() === "on" ? "已连上这个直播间" : live.talk() ? "正在连接" : "没有在接收") : many() > 0 ? `这个视频有 ${many()} 条` : "这个视频还没有弹幕");
  return (
    <Scroll class="flex-1" contentStyle={{ paddingHorizontal: 20, paddingTop: 4, paddingBottom: 24, gap: 20 }}>
      <View class="flex-row items-center" style={{ minHeight: 40, gap: 12 }}>
        <View class="flex-1">
          <Text class="text-[14px] text-foreground">显示弹幕</Text>
          <Text class="text-[12px] text-muted-foreground">{says()}</Text>
        </View>
        <Toggle label="显示弹幕" on={player.danmakuOn()} onChange={player.toggleDanmaku} />
      </View>
      <Part title="样子">
        <Slide title="字号" of={prefs.danmakuSize} min={14} max={32} step={1} shown={String} />
        <Slide title="粗细" of={prefs.danmakuWeight} min={400} max={800} step={100} shown={String} />
        <Slide title="不透明度" of={prefs.danmakuOpacity} min={0.2} max={1} step={0.05} shown={percent} />
        <Few title="边缘" items={prefs.EDGES} value={prefs.danmakuEdge()} onChange={(v) => prefs.setChoice(prefs.danmakuEdge, v)} />
      </Part>
      <Part title="多少和快慢">
        <Slide title="显示区域" of={prefs.danmakuArea} min={0.25} max={1} step={0.05} shown={percent} />
        <Slide title="同屏最多" of={prefs.danmakuMost} min={5} max={prefs.MOST_DANMAKU} step={5} shown={(v) => (v >= prefs.MOST_DANMAKU ? "不限" : `${v} 条`)} />
        <Slide title="划过时间" of={prefs.danmakuCrossing} min={5} max={14} step={1} shown={(v) => `${v} 秒`} />
      </Part>
      <Part title="显示哪些">
        <Flags of={[["滚动", prefs.danmakuScroll], ["顶部", prefs.danmakuTop], ["底部", prefs.danmakuBottom], ["彩色", prefs.danmakuColored], ["合并重复的", prefs.danmakuMerged]]} />
      </Part>
      <Part title="屏蔽">
        <Blocked />
      </Part>
      {p?.live ? null : (
        <Part title="和画面对不上">
          <Shift title="弹幕" of={tools.danmakuShift} />
        </Part>
      )}
      <View class="flex-row items-center" style={{ gap: 12 }}>
        <TextButton icon="refresh" label="恢复默认弹幕" onPress={() => prefs.resetSome("danmaku")} />
        <Text class="text-[12px] text-muted-foreground">屏蔽词会留着</Text>
      </View>
    </Scroll>
  );
}

// The look of the player

const setOf = () => prefs.BAR_SETS.find((s) => s.parts.length === prefs.barParts().length && s.parts.every((p, i) => p === prefs.barParts()[i]))?.value ?? "";

function Buttons() {
  const rest = () => (Object.keys(prefs.BAR) as prefs.BarPart[]).filter((b) => !prefs.barParts().includes(b));
  return (
    <View style={{ gap: 8 }}>
      <Tabs items={prefs.BAR_SETS} value={setOf()} onChange={(v) => prefs.setBarParts([...prefs.BAR_SETS.find((s) => s.value === v)!.parts])} />
      <View class="rounded-2xl bg-muted" style={{ paddingHorizontal: 4, paddingVertical: 4 }}>
        {() =>
          prefs.barParts().map((b, i, all) => (
            <View class="flex-row items-center" style={{ height: 36, paddingLeft: 12, gap: 4 }}>
              <Text class="flex-1 text-[13px] text-foreground">{prefs.BAR[b]}</Text>
              <IconButton icon="back" label={`${prefs.BAR[b]}往左`} size={16} disabled={i === 0} onPress={() => prefs.moveBarPart(b, -1)} />
              <IconButton icon="forward" label={`${prefs.BAR[b]}往右`} size={16} disabled={i === all.length - 1} onPress={() => prefs.moveBarPart(b, 1)} />
              <IconButton icon="close" label={`不显示${prefs.BAR[b]}`} size={16} onPress={() => prefs.setBarParts(untracked(prefs.barParts).filter((o) => o !== b))} />
            </View>
          ))
        }
      </View>
      <View class="flex-row flex-wrap" style={{ gap: 8 }}>
        {() => rest().map((b) => <TextButton icon="plus" label={prefs.BAR[b]} onPress={() => prefs.setBarParts([...untracked(prefs.barParts), b])} />)}
      </View>
    </View>
  );
}

function Accents() {
  return (
    <View class="flex-row" style={{ gap: 12 }}>
      {prefs.ACCENTS.map((a) => (
        <Button
          accessibilityLabel={`${a.title}色`}
          selected={prefs.accent() === a.value}
          onPress={() => prefs.setChoice(prefs.accent, a.value)}
          class={`rounded-full border-2 transition duration-150 hover:scale-110 focus-visible:ring-2 focus-visible:ring-ring ${prefs.accent() === a.value ? "border-foreground" : "border-transparent"}`}
          style={{ width: 32, height: 32, backgroundImage: `linear-gradient(120deg, ${a.colors[0]}, ${a.colors[1]})` }}
        />
      ))}
    </View>
  );
}

export function SubtitleTuning() {
  return (
    <Part title="字幕">
      <Slide title="字号" of={prefs.subtitleSize} min={14} max={44} step={1} shown={String} />
      <Slide title="底色" of={prefs.subtitleGround} min={0} max={0.9} step={0.05} shown={percent} />
      <Slide title="离底部" of={prefs.subtitleLift} min={12} max={240} step={4} shown={String} />
      <Few title="颜色" items={prefs.SUBTITLE_COLORS} value={prefs.subtitleColor()} onChange={(v) => prefs.setChoice(prefs.subtitleColor, v)} />
    </Part>
  );
}

export function LookTuning() {
  return (
    <View style={{ gap: 20 }}>
      <Part title="右侧按钮">
        <Buttons />
      </Part>
      <Part title="控制栏">
        <Slide title="宽度" of={prefs.barWidth} min={640} max={prefs.WIDEST} step={40} shown={(v) => (v >= prefs.WIDEST ? "铺满" : String(v))} />
        <Slide title="大小" of={prefs.barScale} min={0.8} max={1.2} step={0.05} shown={percent} />
        <Slide title="底色" of={prefs.barOpacity} min={0.3} max={1} step={0.05} shown={percent} />
        <Slide title="自动隐藏" of={prefs.hideAfter} min={1} max={10} step={0.5} shown={(v) => `${v} 秒`} />
        <Flags of={[["贴着底边", prefs.barDocked]]} />
      </Part>
      <Part title="颜色">
        <Accents />
      </Part>
      <SubtitleTuning />
      <View class="flex-row"><TextButton icon="refresh" label="恢复默认外观" onPress={() => prefs.resetSome("look")} /></View>
    </View>
  );
}

// What plays

const RATES: Choice[] = player.RATES.map((r) => ({ value: String(r), title: `${r}×` }));
const SLEEPS: Choice[] = [{ value: "", title: "不停" }, { value: "end", title: "放完这个" }, ...tools.SLEEPS.map((n) => ({ value: String(n), title: `${n} 分钟` }))];

export function SleepTuning() {
  return (
    <Part title="定时停止">
      <Tabs items={SLEEPS} value={tools.sleep()} onChange={tools.setSleep} />
    </Part>
  );
}

export function SkipTuning() {
  return (
    <View>
      {tools.canSkip() ? (
        <Part title="跳过片头片尾">
          <View class="flex-row flex-wrap" style={{ gap: 8 }}>
            <TextButton label="片头到这里结束" onPress={tools.markIntro} />
            <TextButton label="片尾从这里开始" onPress={tools.markOutro} />
          </View>
          {tools.skips().intro ? <Kept text={`从 ${clock(tools.skips().intro!)} 开始放`} label="不跳过片头" onPress={tools.clearIntro} /> : null}
          {tools.skips().outro ? <Kept text={`结束前 ${clock(tools.skips().outro!)} 换下一集`} label="不跳过片尾" onPress={tools.clearOutro} /> : null}
          {player.isLocal() ? <Text class="text-[12px] text-muted-foreground">对同一个文件夹里的视频都有效</Text> : null}
        </Part>
      ) : null}
    </View>
  );
}

function Kept(p: { text: string; label: string; onPress: () => void }) {
  return (
    <View class="flex-row items-center" style={{ height: 32 }}>
      <Text class="flex-1 text-[13px] text-muted-foreground">{p.text}</Text>
      <IconButton icon="close" label={p.label} size={16} onPress={() => p.onPress()} />
    </View>
  );
}

export function PictureTuning() {
  return (
    <View>
      {player.wholePage() ? (
        <Text class="text-[13px] text-muted-foreground" style={{ lineHeight: 20 }}>正在显示完整网页，回到只看视频后才能调画面。</Text>
      ) : (
        <Part title="画面">
          <Slide title="亮度" of={tools.brightness} min={0.5} max={1.6} step={0.05} shown={percent} onChange={(v) => tools.brightness.set(v)} />
          <Slide title="放大" of={tools.zoom} min={1} max={3} step={0.05} shown={percent} onChange={(v) => tools.zoom.set(v)} />
          <View class="flex-row flex-wrap" style={{ gap: 8 }}>
            <Chip title="Anime4K 超分锐化" on={tools.anime4k()} onPress={() => { tools.anime4k.update((v) => !v); player.flash(tools.anime4k() ? "已开启 Anime4K 超分锐化" : "已关闭超分锐化", 1200); }} />
            <Chip title="左右翻转" on={tools.mirrored()} onPress={() => tools.mirrored.update((m) => !m)} />
            <TextButton icon="refresh" label="旋转" onPress={() => tools.turns.update((t) => (t + 1) % 4)} />
            <TextButton label="还原画面" disabled={!tools.pictureChanged()} onPress={tools.resetPicture} />
          </View>
        </Part>
      )}
    </View>
  );
}

function PlayTuning() {
  const looping = () => tools.loopFrom() !== null;
  const noteText = signal("");
  return (
    <View style={{ gap: 20 }}>
      <Part title="倍速与听感增强">
        <Tabs items={RATES} value={String(player.rate())} onChange={(v) => player.setRate(Number(v))} />
        <View class="flex-row flex-wrap" style={{ gap: 8, marginTop: 8 }}>
          <Chip title="人声增强" on={tools.voiceBoost()} onPress={() => { tools.voiceBoost.update((v) => !v); player.flash(tools.voiceBoost() ? "已开启人声清晰增强" : "已关闭人声增强", 1200); }} />
          <Chip title="播客智能跳静音" on={tools.silenceSkip()} onPress={() => { tools.silenceSkip.update((v) => !v); player.flash(tools.silenceSkip() ? "已开启智能跳过空白静音" : "已关闭跳过静音", 1200); }} />
        </View>
      </Part>
      <SkipTuning />
      <Part title="反复看一段">
        <View class="flex-row items-center" style={{ gap: 8 }}>
          <TextButton icon="loop" label={!looping() ? "从这里开始" : tools.loopTo() === null ? "到这里为止" : "取消循环"} onPress={tools.markLoop} />
          <Text class="text-[13px] text-muted-foreground tabular-nums">{looping() ? `${clock(tools.loopFrom()!)} – ${tools.loopTo() === null ? "" : clock(tools.loopTo()!)}` : ""}</Text>
        </View>
      </Part>
      {player.wholePage() ? null : (
        <Part title="单张画面与剪辑导出">
          <View class="flex-row flex-wrap items-center" style={{ gap: 8 }}>
            <TextButton icon="frame-back" label="上一帧" onPress={() => tools.stepFrame(-1)} />
            <TextButton icon="frame-next" label="下一帧" onPress={() => tools.stepFrame(1)} />
            <TextButton icon="camera" label={tools.shooting() ? "正在截图" : "截图"} disabled={tools.shooting()} onPress={() => void tools.shoot()} />
            <TextButton label={player.exportingClip() ? "导出中…" : "导 5s GIF"} disabled={player.exportingClip()} onPress={() => void player.exportCurrentClip("gif", 5)} />
            <TextButton label="导 10s MP4" disabled={player.exportingClip()} onPress={() => void player.exportCurrentClip("mp4", 10)} />
          </View>
          <View class="flex-row flex-wrap items-center" style={{ gap: 8, marginTop: 8 }}>
            <TextButton label={`收录台词帧 (${ent.stripMarks().length}/6)`} onPress={ent.addStripMark} />
            <TextButton kind="primary" label={ent.stitching() ? "拼接中…" : "拼电影台词长图"} disabled={ent.stitching() || ent.stripMarks().length < 2} onPress={() => void ent.exportSubtitleStrip()} />
            {ent.stripMarks().length > 0 ? <TextButton label="清空帧" onPress={ent.clearStripMarks} /> : null}
          </View>
        </Part>
      )}
      <Part title="AI 陪看搭子 & 防剧透护盾">
        <View style={{ gap: 8 }}>
          <Tabs items={ent.BUDDY_PERSONAS.map((b) => ({ value: b.value, title: b.title }))} value={ent.buddyPersona()} onChange={(v) => { ent.buddyPersona.set(v as ent.BuddyPersona); player.flash(v === "off" ? "已关闭 AI 陪看搭子" : `AI 陪看搭子已上线：${ent.BUDDY_PERSONAS.find((x) => x.value === v)?.title}`, 1400); }} />
          <View class="flex-row flex-wrap items-center" style={{ gap: 8 }}>
            <Chip title={ent.spoilerShield() ? "🛡️ 防剧透弹幕护盾：开" : "🛡️ 防剧透弹幕护盾：关"} on={ent.spoilerShield()} onPress={ent.toggleSpoilerShield} />
          </View>
          <View class="flex-row items-center" style={{ gap: 6 }}>
            <Input
              class={FIELD}
              accessibilityLabel="个人二刷时间轴弹幕笔记"
              placeholder="记一条当前秒数的吐槽，二刷时准时飘出…"
              value={noteText()}
              onChange={(e) => noteText.set(e.value)}
              onSubmit={() => {
                ent.addPersonalNote(noteText());
                noteText.set("");
              }}
            />
            <TextButton
              kind="primary"
              label="记弹幕"
              onPress={() => {
                ent.addPersonalNote(noteText());
                noteText.set("");
              }}
            />
          </View>
        </View>
      </Part>
      <Part title="智能跳片头 (AniSkip)">
        <View class="flex-row flex-wrap items-center" style={{ gap: 8 }}>
          <Chip title={player.autoSkipIntro() ? "自动跳过 OP/ED：开" : "自动跳过 OP/ED：关"} on={player.autoSkipIntro()} onPress={player.toggleAutoSkipIntro} />
          <Text class="text-[12px] text-muted-foreground">
            {player.skipSegments().length > 0 ? `已识别 ${player.skipSegments().length} 段` : "自动探测中"}
          </Text>
        </View>
      </Part>
      <Part title="在线字幕搜刮与偏移">
        <View style={{ gap: 8 }}>
          <View class="flex-row flex-wrap items-center" style={{ gap: 8 }}>
            <TextButton label={player.searchingSubs() ? "搜索中…" : "在线搜挂字幕"} disabled={player.searchingSubs()} onPress={() => void player.searchOnlineSubtitles()} />
            <TextButton label="提前 0.5s" onPress={() => player.shiftSubtitle(-0.5)} />
            <TextButton label="延后 0.5s" onPress={() => player.shiftSubtitle(0.5)} />
          </View>
          {player.onlineSubs().length > 0 ? (
            <View style={{ gap: 6 }}>
              {player.onlineSubs().slice(0, 6).map((s) => (
                <TextButton
                  label={`${s.lang} · ${s.title.slice(0, 26)}`}
                  onPress={() => void player.applyOnlineSubtitle(s)}
                />
              ))}
            </View>
          ) : null}
          <Shift title="字幕微调" of={player.subtitleShift} />
        </View>
      </Part>
      <SleepTuning />
    </View>
  );
}

type Page = "play" | "picture" | "look";
const PAGES: Choice<Page>[] = [{ value: "play", title: "播放" }, { value: "picture", title: "画面" }, { value: "look", title: "外观" }];
const page = signal<Page>("play");

/** Everything about how it plays and looks, beside the picture, which shows each change at once. */
export function Tuning() {
  return (
    <View class="flex-1">
      <View style={{ paddingHorizontal: 16, paddingBottom: 8 }}>
        <Tabs items={PAGES} value={page()} onChange={(v) => page.set(v)} />
      </View>
      <Scroll class="flex-1" contentStyle={{ paddingHorizontal: 20, paddingTop: 8, paddingBottom: 24 }}>
        {() =>
          page() === "play" ? (
            <PlayTuning />
          ) : page() === "picture" ? (
            <View style={{ gap: 20 }}>
              <Part title="比例"><Tabs items={player.FITS} value={player.fit()} onChange={player.setFit} /></Part>
              <PictureTuning />
            </View>
          ) : (
            <LookTuning />
          )
        }
      </Scroll>
    </View>
  );
}
