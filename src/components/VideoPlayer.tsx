import {
  Clipboard,
  Image,
  List,
  Scroll,
  Text,
  Video,
  View,
  cleanup,
  computed,
  effect,
  signal,
  windowSize,
  type JSX,
  type VideoRef,
  type ViewStyle,
  untracked,
} from "nsh";
import { Button, Popover } from "nsh/base";
import { signIn, signedIn, wantsSignIn } from "../stores/accounts";
import { PLATFORM_NAMES, mainWindow, saved, say } from "../stores/app";
import { openProxy, unreached } from "../stores/reach";
import { showAuthor } from "../stores/browse";
import { chooseSubtitle } from "../stores/local";
import { changeSource, sourceHere, sourcesHere } from "../stores/anime";
import * as office from "../stores/office";
import * as player from "../stores/player";
import * as prefs from "../stores/prefs";
import { loopOne } from "../stores/prefs";
import * as study from "../stores/study";
import * as tools from "../stores/tools";
import { StudyPanel } from "./StudyPanel";
import { api, message, type Comment, type MediaItem, type Subtitle } from "../bridge/engine";
import { FITS, RATES, item, side, type Side } from "../stores/player";
import { glass } from "../ui/glass";
import type { IconName } from "../ui/icons";
import { Ambient, Cover, EDGE, Failure, Icon, LIGHTS, IconButton, Loading, Notice, Picker, Spinner, Tabs, Tag, TextButton, type Choice, Slot } from "../ui/kit";
import { Scrubber, Timeline } from "../ui/Scrubber";
import { ago, clock, count, cover } from "../utils/format";
import { CastSheet, castOpen, openCast } from "./CastSheet";
import { Danmaku } from "./Danmaku";
import { PageVideo } from "./PageVideo";
import { DanmakuPanel, Tuning } from "./Tuning";

export function isFullScreen(): boolean {
  return mainWindow()?.state()?.mode === "fullScreen";
}

export function toggleFullScreen() {
  mainWindow()?.setMode(untracked(isFullScreen) ? "normal" : "fullScreen");
}

let pressedAt = 0;
function pressPicture() {
  // The first press of a double click paused it; the second plays on, full screen.
  player.togglePlay();
  const now = Date.now();
  const twice = now - pressedAt < 350;
  pressedAt = twice ? 0 : now;
  if (twice && !player.pip()) toggleFullScreen();
}

const FILL: ViewStyle = { position: "absolute", top: 0, left: 0, right: 0, bottom: 0 };
const MIDDLE: ViewStyle = { ...FILL, alignItems: "center", justifyContent: "center" };

/** Over the middle of the picture: it waits or is paused. */
export function pictureMark() {
  return player.problem() || player.ended() ? null : player.waiting() ? (
    <Spinner white />
  ) : player.paused() ? (
    <View style={{ ...glass("video"), width: 72, height: 72, borderRadius: 36, alignItems: "center", justifyContent: "center" }}>
      <Icon name="play" size={32} tone="white" />
    </View>
  ) : null;
}

/** The picture itself, with its state over it; the window and the small window both show it. `touch` hears the presses on it in place of its own button. */
export function Surface(p?: { touch?: () => JSX.Element }) {
  const far = () => unreached(player.problem(), item()?.platform, player.playable()?.page);
  const room = signal({ width: 0, height: 0 });
  return (
    <View class="flex-1" onLayout={(e) => room.set({ width: e.bounds.size.width, height: e.bounds.size.height })} style={{ overflow: "hidden" }}>
      {player.playable()?.page ? (
        <PageVideo url={player.playable()!.url} style={FILL} />
      ) : player.playable() ? (
        <Video
          ref={(v: VideoRef) => player.attachVideo(v)}
          src={player.playable()!.url}
          paused={player.paused()}
          muted={player.muted()}
          volume={player.volume()}
          rate={player.speed()}
          repeat={player.tall() && loopOne()}
          progressUpdateInterval={250}
          onLoad={(e) => player.onLoad(e.duration, e.size?.width, e.size?.height)}
          onProgress={(e) => player.onProgress(e.currentTime, e.duration)}
          onBuffer={(e) => player.onBuffer(e.isBuffering)}
          onError={(e) => player.onError(e.message)}
          onEnd={player.onEnd}
          style={{ ...FILL, objectFit: player.fit(), transform: tools.transformOf(room(), player.shape()), filter: tools.brightness() === 1 ? undefined : `brightness(${tools.brightness()})` }}
        />
      ) : null}
      <View class={player.ready() ? "transition-opacity duration-300" : ""} style={{ ...FILL, pointerEvents: "none", backgroundColor: player.tall() ? "#05080e" : undefined, opacity: player.ready() || player.problem() ? 0 : 1 }}>
        {item()?.cover_url ? (
          <Image src={cover(item()!.cover_url, 1280)} style={{ width: "100%", height: "100%", objectFit: "contain", opacity: player.flows() ? 1 : 0.55 }} />
        ) : null}
      </View>
      {office.subtitleOnly() ? (
        <View style={{ ...FILL, backgroundColor: "#0b0f17", alignItems: "center", justifyContent: "center", pointerEvents: "none" }}>
          <Text class="text-[12px] text-muted-foreground">纯听剧字幕模式 · 画面已隐藏</Text>
        </View>
      ) : null}
      {player.ended() || player.wholePage() || office.subtitleOnly() ? null : <Danmaku />}
      {player.line() && !player.wholePage() && (!study.blindMode() || study.peeking()) ? (
        <View style={{ position: "absolute", left: 24, right: 24, bottom: player.pip() ? 12 : player.clean() ? 48 : player.tall() ? 150 : player.chrome() ? Math.max(124, prefs.subtitleLift()) : prefs.subtitleLift(), alignItems: "center", gap: 4, pointerEvents: "none" }}>
          {study.matchedSavedWords(player.line()).length > 0 ? (
            <Text style={{ color: "#38bdf8", fontSize: 12, fontWeight: 600, backgroundColor: "rgba(3,6,12,0.72)", borderRadius: 8, paddingHorizontal: 8, paddingVertical: 2 }}>
              {`已收藏生词：${study.matchedSavedWords(player.line()).join(" · ")}`}
            </Text>
          ) : null}
          <Text
            style={{
              color: prefs.subtitleColor(),
              fontSize: player.pip() ? 14 : prefs.subtitleSize(),
              fontWeight: 600,
              lineHeight: Math.round((player.pip() ? 14 : prefs.subtitleSize()) * 1.5),
              textAlign: "center",
              maxWidth: 860,
              borderRadius: 12,
              paddingHorizontal: 12,
              paddingVertical: 4,
              backgroundColor: `rgba(3,6,12,${prefs.subtitleGround()})`,
              textShadow: prefs.subtitleGround() < 0.3 ? prefs.edgeOf("outline") : undefined,
            }}
          >
            {study.bilingual()[player.line()] ? `${player.line()}\n${study.bilingual()[player.line()]}` : player.line()}
          </Text>
        </View>
      ) : null}
      {player.wholePage() ? null : p?.touch ? p.touch() : <Button
        accessibilityLabel={player.paused() ? "播放画面" : "暂停画面"}
        focusable={false}
        onPress={pressPicture}
        style={MIDDLE}
      >
        {pictureMark()}
      </Button>}
      {player.activeSkipSegment() && !player.wholePage() && !player.pip() ? (
        <View style={{ position: "absolute", right: player.tall() && !player.clean() ? 76 : 24, bottom: player.chrome() ? 132 : 48, flexDirection: "row", gap: 8, alignItems: "center" }}>
          <Button
            accessibilityLabel={player.activeSkipSegment()?.skip_type === "ed" ? "跳过片尾" : "跳过片头"}
            onPress={() => player.skipActiveSegment()}
            style={{
              backgroundColor: "rgba(56, 189, 248, 0.92)",
              borderRadius: 999,
              paddingHorizontal: 16,
              paddingVertical: 8,
            }}
          >
            <Text style={{ color: "#04121d", fontSize: 13, fontWeight: 700 }}>
              {player.activeSkipSegment()?.skip_type === "ed" ? "跳过片尾" : "跳过片头"}
            </Text>
          </Button>
        </View>
      ) : null}
      {player.ended() && !player.gated() && !player.wholePage() && !player.problem() ? (
        <View style={{ ...MIDDLE, backgroundColor: "rgba(3,6,12,0.62)", pointerEvents: "box-none", gap: 16, padding: 24 }}>
          {player.nextTitle() ? (
            <Text class="line-clamp-1" style={{ color: "#c3d2e3", fontSize: 13, maxWidth: 420 }}>{`接下来：${player.nextTitle()}`}</Text>
          ) : null}
          <View class="flex-row" style={{ gap: 8 }}>
            <OnPicture label="重播" onPress={player.togglePlay} />
            {player.hasNext() ? <OnPicture label="播放下一个" main onPress={() => player.step(1)} /> : null}
          </View>
        </View>
      ) : null}
      {player.problem() ? (
        <View style={{ ...MIDDLE, gap: 12, padding: 32 }}>
          <Text style={{ color: "#fff", fontSize: 16, fontWeight: 600 }}>{far()?.title ?? "放不出来"}</Text>
          <Text style={{ color: "#c3d2e3", fontSize: 13, textAlign: "center", maxWidth: 460, lineHeight: 20 }}>
            {far()?.detail ?? player.problem()}
          </Text>
          <View class="flex-row" style={{ gap: 8 }}>
            {wantsSignIn(player.problem(), item()?.platform) ? <OnPicture label="登录" main onPress={() => void signIn(item()!.platform)} /> : null}
            <OnPicture label="重试" main={!wantsSignIn(player.problem(), item()?.platform)} onPress={player.retry} />
            {far() && !player.playable()?.page ? <OnPicture label="代理设置" onPress={openProxy} /> : null}
            {player.hasNext() && !far() ? <OnPicture label="播放下一个" onPress={() => player.step(1)} /> : null}
          </View>
        </View>
      ) : null}
      {player.slow() && !player.problem() && !player.wholePage() && !player.gated() ? (
        <View style={{ position: "absolute", left: 0, right: 0, top: "50%", marginTop: 52, alignItems: "center", gap: 12, pointerEvents: "box-none" }}>
          <Text style={{ color: "#fff", fontSize: 13, textShadow: prefs.edgeOf("shadow") }}>加载有点慢</Text>
          <View class="flex-row" style={{ gap: 8 }}>
            {player.lowerQuality() ? <OnPicture label={`换到 ${player.lowerQuality()!.label}`} onPress={() => player.setQuality(untracked(player.lowerQuality)!.id, true)} /> : null}
            <OnPicture label="重新连接" onPress={player.retry} />
          </View>
        </View>
      ) : null}
      {player.hint() ? (
        <View style={{ position: "absolute", top: "18%", left: 0, right: 0, alignItems: "center", pointerEvents: "none" }}>
          <View style={{ ...glass("video"), borderRadius: 20, paddingHorizontal: 16, height: 40, justifyContent: "center" }}>
            <Text class="tabular-nums" style={{ color: "#fff", fontSize: 14, fontWeight: 600 }}>
              {player.hint()}
            </Text>
          </View>
        </View>
      ) : null}
    </View>
  );
}

export function OnPicture(p: { label: string; onPress: () => void; main?: boolean }) {
  return (
    <Button
      accessibilityLabel={p.label}
      onPress={() => p.onPress()}
      class="items-center justify-center rounded-full transition duration-200 hover:scale-105 active:scale-95 focus-visible:ring-2 focus-visible:ring-ring"
      style={{ height: 40, paddingHorizontal: 20, ...(p.main ? { backgroundImage: "linear-gradient(120deg, #6fe9ff, #6fb4ff)" } : glass("video")) }}
    >
      <Text style={{ color: p.main ? "#032330" : "#fff", fontSize: 13, fontWeight: 600 }}>{p.label}</Text>
    </Button>
  );
}

/** Chinese and English first, as the others are many. */
export function inOrder(all: Subtitle[]): Subtitle[] {
  const place = (s: Subtitle) => (s.lang.startsWith("zh") ? 0 : s.lang.startsWith("en") ? 1 : 2);
  return [...all].sort((a, b) => place(a) - place(b));
}

/** The choice of a subtitle that asks for a file. */
const OPEN_FILE = "open-file";

/** The sounds of a file of this computer stand where others have their qualities; the first plays unasked. */
const sounds = () => player.playable()?.qualities.map((q) => ({ value: q.id, title: q.label })) ?? [];
const sound = () => player.quality() || (sounds()[0]?.value ?? "");
const setSound = (id: string) => {
  if (id !== untracked(sound)) player.setQuality(id === untracked(sounds)[0]?.value ? "" : id);
};

/** What stands at the right of the controls: `wide` is what it takes there. */
interface Part {
  wide: () => number;
  /** Whether it is of any use for what plays. */
  there?: () => boolean;
  bar: (onMenu: (open: boolean) => void) => JSX.Element;
  /** As a line of 更多, where it did not fit or was not chosen for the bar. */
  line?: Line;
}
interface Line {
  icon: IconName;
  title: () => string;
  note?: string;
  disabled?: () => boolean;
  run: () => void;
}

const more = () => side.update((s) => (s === "more" ? null : "more"));
const still = () => !player.wholePage();
const hasSubtitles = () => player.subtitles().length > 0 || player.isLocal();
const studyWord = () => (study.dueCards().length > 0 ? `AI 学习 · ${study.dueCards().length} 张待复习` : "AI 学习");

const PARTS: Record<prefs.BarPart, Part> = {
  danmaku: {
    wide: () => 32,
    there: player.hasDanmaku,
    bar: () => <IconButton icon="danmaku" label="弹幕设置" tone={player.danmakuOn() ? "accent" : "muted"} onPress={() => side.update((s) => (s === "danmaku" ? null : "danmaku"))} />,
    line: { icon: "danmaku", title: () => "弹幕设置", run: () => side.set("danmaku") },
  },
  source: {
    wide: () => 50,
    there: () => sourcesHere().length > 1,
    bar: (onMenu) => <Picker label="片源" items={sourcesHere().map((s) => ({ value: s.key, title: s.name }))} value={sourceHere()} shown="片源" onChange={changeSource} onOpenChange={onMenu} />,
  },
  subtitle: {
    wide: () => 32 + (hasSubtitles() ? 50 : 0),
    bar: (onMenu) => (
      <View class="flex-row items-center">
        <View>
          <IconButton icon="cap" label={studyWord()} tone={side() === "study" ? "accent" : "text"} onPress={() => side.update((s) => (s === "study" ? null : "study"))} />
          {study.dueCards().length > 0 ? <View class="bg-primary" style={{ position: "absolute", top: 4, right: 3, width: 7, height: 7, borderRadius: 4, pointerEvents: "none" }} /> : null}
        </View>
        {hasSubtitles() ? (
          <Picker
            label="字幕"
            items={[{ value: "", title: "不显示" }, ...inOrder(player.subtitles()).map((s) => ({ value: s.lang, title: s.label })), { value: OPEN_FILE, title: "载入字幕文件…" }]}
            value={player.shownSubtitle()?.lang ?? ""}
            shown="字幕"
            onChange={(v) => (v === OPEN_FILE ? void chooseSubtitle() : player.pickSubtitle(v))}
            onOpenChange={onMenu}
          />
        ) : null}
      </View>
    ),
    line: { icon: "cap", title: () => "AI 学习", run: () => side.set("study") },
  },
  rate: {
    wide: () => (player.rate() === 1 ? 50 : 60),
    bar: (onMenu) => (
      <Picker
        label="倍速"
        items={RATES.map((r) => ({ value: String(r), title: `${r}×` }))}
        value={String(player.rate())}
        shown={player.rate() === 1 ? "倍速" : `${player.rate()}×`}
        onChange={(v) => player.setRate(Number(v))}
        onOpenChange={onMenu}
      />
    ),
  },
  fit: {
    wide: () => 50,
    bar: (onMenu) => <Picker label="画面" items={FITS} value={player.fit()} shown="画面" onChange={(v) => player.setFit(v as player.Fit)} onOpenChange={onMenu} />,
  },
  loop: {
    wide: () => 32,
    bar: () => <IconButton icon="loop" label={loopWord()} tone={tools.loopFrom() === null ? "text" : "accent"} onPress={tools.markLoop} />,
    line: { icon: "loop", title: loopWord, note: "A", run: tools.markLoop },
  },
  frames: {
    wide: () => 64,
    there: still,
    bar: () => (
      <View class="flex-row">
        <IconButton icon="frame-back" label="上一帧" onPress={() => tools.stepFrame(-1)} />
        <IconButton icon="frame-next" label="下一帧" onPress={() => tools.stepFrame(1)} />
      </View>
    ),
  },
  shot: {
    wide: () => 32,
    there: still,
    bar: () => <IconButton icon="camera" label="截图" disabled={!player.playable() || tools.shooting()} onPress={() => void tools.shoot()} />,
    line: { icon: "camera", title: () => "截图", note: "S", disabled: () => !player.playable() || tools.shooting(), run: () => void tools.shoot() },
  },
  timer: {
    wide: () => 42,
    bar: (onMenu) => (
      <Picker
        label="定时停止"
        icon="timer"
        items={[{ value: "", title: "不停" }, { value: "end", title: "放完这个" }, ...tools.SLEEPS.map((n) => ({ value: String(n), title: `${n} 分钟` }))]}
        value={tools.sleep()}
        shown=""
        active={tools.sleep() !== ""}
        onChange={tools.setSleep}
        onOpenChange={onMenu}
      />
    ),
  },
  download: {
    wide: () => 32,
    there: () => !player.isLocal(),
    bar: () => <IconButton icon="download" label="下载" disabled={!canDownload()} onPress={player.downloadCurrent} />,
    line: { icon: "download", title: () => "下载", disabled: () => !canDownload(), run: player.downloadCurrent },
  },
  pip: {
    wide: () => 32,
    bar: () => <IconButton icon="pip" label="小窗播放" onPress={() => player.pip.set(true)} />,
    line: { icon: "pip", title: () => "小窗播放", run: () => player.pip.set(true) },
  },
  tune: {
    wide: () => 32,
    bar: () => <IconButton icon="filter" label="播放设置" tone={side() === "more" ? "accent" : "text"} onPress={more} />,
  },
  full: {
    wide: () => 32,
    bar: () => <IconButton icon={isFullScreen() ? "shrink" : "fullscreen"} label={isFullScreen() ? "退出全屏" : "全屏"} onPress={toggleFullScreen} />,
  },
};
function loopWord() {
  return tools.loopFrom() === null ? "循环一段：起点" : tools.loopTo() === null ? "循环一段：终点" : "取消循环";
}
const canDownload = () => Boolean(player.playable()) && !player.playable()!.page && player.duration() > 0;

/** Copies the address at which a phone goes on with what plays. */
export async function handOff() {
  const it = untracked(item);
  if (!it) return;
  try {
    api.lanWebHandoff(it.platform, it.id, untracked(player.episodeId), it.title, untracked(player.position));
    let st = api.lanWebStatus();
    const on = st.running;
    if (!on) st = await api.lanWebStart(Number(saved("lan_web_port")) || 18999, saved("lan_web_pin") || "");
    await Clipboard.writeText(`${st.url}/#handoff`);
    const open = st.has_pin ? "" : "。没有设 PIN，同一网络里的人都能打开，可到「设置 → 网络」里设";
    say(`${on ? "" : "局域网访问已打开，"}地址已复制，在手机浏览器里打开就接着放${open}`);
  } catch (e) {
    say(message(e));
  }
}

/** What is seldom used, and only stands in 更多. */
const SELDOM: Line[] = [
  { icon: "cast", title: () => "投屏到电视", run: openCast },
  { icon: "phone", title: () => "在手机上接着看", run: () => void handOff() },
];
const SKIP_OP: Line = { icon: "next", title: () => "跳过片头 85 秒", run: () => player.seek(player.position() + 85) };

/** These are held to the last when the room gets small, in this order. */
const LAST_TO_GO: prefs.BarPart[] = ["full", "tune", "danmaku", "subtitle", "source", "rate"];

/** Of the chosen parts, those that fit in `room` beside 更多, in the order the user gave them. */
function fitting(room: number): prefs.BarPart[] {
  const all = prefs.barParts().filter((b) => PARTS[b].there?.() ?? true);
  const order = [...LAST_TO_GO.filter((b) => all.includes(b)), ...all.filter((b) => !LAST_TO_GO.includes(b))];
  let left = room - 32;
  const kept = new Set(order.filter((b) => (left -= PARTS[b].wide()) >= 0));
  return all.filter((b) => kept.has(b));
}

/** What the bar does not show, by name. */
function MoreMenu(p: { shown: () => prefs.BarPart[]; onMenu: (open: boolean) => void }) {
  const open = signal(false);
  const turn = (to: boolean) => (open.set(to), p.onMenu(to));
  cleanup(() => p.onMenu(false));
  const lines = (): Line[] => {
    const rest = (Object.keys(PARTS) as prefs.BarPart[]).filter((b) => !p.shown().includes(b) && (PARTS[b].there?.() ?? true));
    return [...SELDOM, ...(sourcesHere().length > 0 ? [SKIP_OP] : []), ...rest.flatMap((b) => PARTS[b].line ?? []), { icon: "filter", title: () => "倍速、画面和更多设置", note: "C", run: () => side.set("more") }];
  };
  return (
    <Popover
      open={open()}
      onOpenChange={(e) => turn(e.open)}
      placement="top"
      align="end"
      offset={14}
      popupStyle={{ ...glass("sheet"), width: 248, borderRadius: 20, padding: 8 }}
      trigger={
        <View role="button" accessibilityLabel="更多" class="items-center justify-center rounded-full hover:bg-accent" style={{ width: 32, height: 32 }}>
          <Icon name="more" />
        </View>
      }
    >
      <Scroll testID="player-more" style={{ maxHeight: windowSize().height - 160 }}>
        {() =>
          lines().map((l) => (
            <Button
              accessibilityLabel={l.title()}
              disabled={l.disabled?.() ?? false}
              onPress={() => {
                turn(false);
                l.run();
              }}
              class="flex-row items-center hover:bg-accent disabled:opacity-40 focus-visible:ring-2 focus-visible:ring-ring"
              style={{ height: 36, borderRadius: 12, paddingHorizontal: 12, gap: 12 }}
            >
              <Icon name={l.icon} size={18} />
              <Text class="flex-1 text-[13px] text-popover-foreground line-clamp-1">{l.title()}</Text>
              {l.note ? <Text class="text-[12px] text-muted-foreground">{l.note}</Text> : null}
            </Button>
          ))
        }
      </Scroll>
    </Popover>
  );
}

const BARS = 48;
/** How many comments there are along the video, as bars; a press goes there. Nothing until there are enough. */
function DanmakuWaveform() {
  const bars = computed(() => {
    const total = player.duration();
    const all = player.danmaku();
    if (all.length < 10 || total <= 10) return [];
    const counts = new Array<number>(BARS).fill(0);
    for (const d of all) {
      const at = Math.floor((d.time_ms / 1000 / total) * BARS);
      if (at >= 0 && at < BARS) counts[at]! += 1;
    }
    // Of the fourth highest: the greetings at one moment would flatten all the rest.
    const most = Math.max(1, [...counts].sort((a, b) => b - a)[3]!);
    return counts.map((n) => Math.min(1, n / most));
  });
  const go = (i: number) => {
    const to = (i / BARS) * untracked(player.duration);
    player.seek(to);
    player.flash(clock(to), 1000);
  };
  return (
    <View>
      {() =>
        bars().length > 0 ? (
          <View testID="danmaku-wave" class="flex-row items-end" style={{ height: 18, paddingHorizontal: 56, gap: 2 }}>
            {bars().map((share, i) => (
              <Button accessibilityLabel={`弹幕多少，${clock((i / BARS) * player.duration())}`} focusable={false} onPress={() => go(i)} class="hover:opacity-70" style={{ flex: 1, height: 18, justifyContent: "flex-end", alignItems: "stretch" }}>
                <View class={share >= 0.7 ? "" : "bg-muted-foreground"} style={{ height: Math.max(2, Math.round(share * 16)), borderRadius: 2, opacity: share >= 0.7 ? 0.9 : 0.35, ...(share >= 0.7 ? { backgroundColor: prefs.accentColors()[1] } : {}) }} />
              </Button>
            ))}
          </View>
        ) : null
      }
    </View>
  );
}

/** What the middle takes: three buttons, with room beside them. */
const MIDST = 132;

/** Sound at the left, playing in the middle, the rest at the right, each in its own room; what does not fit is in 更多. */
function Controls(p: { onMenu: (open: boolean) => void }) {
  const width = signal(900);
  /** What each side has. */
  const beside = () => Math.max(0, (width() - 32 - MIDST) / 2);
  const shown = computed(() => fitting(beside()), { equals: (a, b) => a.join() === b.join() });
  const marks = () => [tools.loopFrom(), tools.loopTo(), tools.skips().intro || null, tools.skips().outro ? player.duration() - tools.skips().outro! : null].filter((m) => m !== null);
  const timed = () => player.duration() > 0;
  return (
    <View
      testID="controls"
      onLayout={(e) => width.set(e.bounds.size.width)}
      style={{ paddingHorizontal: 16, paddingTop: 8, paddingBottom: 8, gap: 2 }}
    >
      <View style={{ ...FILL, ...glass("sheet"), borderRadius: prefs.barDocked() ? 0 : 24, opacity: prefs.barOpacity(), pointerEvents: "none" }} />
      {timed() ? <DanmakuWaveform /> : null}
      {timed() ? (
        <View class="flex-row items-center gap-3">
          <Text class="text-[12px] text-foreground tabular-nums" style={{ minWidth: 44 }}>
            {clock(player.position())}
          </Text>
          <Timeline value={player.position()} max={player.duration()} onSeek={player.seek} color={prefs.accent() === "ice" ? undefined : prefs.accentColors()[1]} marks={marks()} />
          <Text class="text-[12px] text-muted-foreground tabular-nums text-right" style={{ minWidth: 44 }}>
            {clock(player.duration())}
          </Text>
        </View>
      ) : null}
      <View class="flex-row items-center">
        <View class="flex-row items-center gap-1" style={{ width: beside(), overflow: "hidden" }}>
          <IconButton
            icon={player.muted() ? "muted" : "volume"}
            label={player.muted() ? "取消静音" : "静音"}
            onPress={player.toggleMute}
          />
          {beside() >= 230 ? (
            <View style={{ width: 88, flexDirection: "row", flexShrink: 0 }}>
              <Scrubber label="音量" value={player.muted() ? 0 : player.volume()} max={1} step={0.05} live onSeek={player.setVolume} />
            </View>
          ) : null}
          {player.isLocal() ? (
            sounds().length > 1 ? (
              <Picker label="音轨" items={sounds()} value={sound()} shown="音轨" onChange={setSound} onOpenChange={p.onMenu} />
            ) : null
          ) : (player.playable()?.qualities.length ?? 0) > 1 ? (
            <Picker
              label="清晰度"
              items={[{ value: "", title: "自动" }, ...player.playable()!.qualities.map((q) => ({ value: q.id, title: q.locked ? `${q.label}（${signedIn(item()?.platform ?? "") ? "需会员" : "需登录"}）` : q.label }))]}
              value={player.quality()}
              shown={player.quality() || beside() < 230 ? player.playable()!.quality_label : `自动 ${player.playable()!.quality_label}`}
              onChange={player.setQuality}
              onOpenChange={p.onMenu}
            />
          ) : player.playable()?.quality_label ? (
            <Text class="text-[12px] text-muted-foreground line-clamp-1" style={{ marginLeft: 8, flexShrink: 1 }}>
              {player.playable()!.quality_label}
            </Text>
          ) : null}
        </View>
        <View class="flex-row items-center justify-center gap-2" style={{ width: MIDST }}>
          <IconButton icon="previous" label="上一个" disabled={!player.hasPrevious()} onPress={() => player.step(-1)} />
          <Button
            accessibilityLabel={player.paused() ? "播放" : "暂停"}
            onPress={player.togglePlay}
            class="items-center justify-center rounded-full transition duration-200 hover:scale-105 active:scale-90 focus-visible:ring-2 focus-visible:ring-ring"
            style={{ width: 44, height: 44, backgroundImage: `linear-gradient(120deg, ${prefs.accentColors()[0]}, ${prefs.accentColors()[1]})`, boxShadow: `0 4px 20px ${prefs.accentColors()[1]}5c` }}
          >
            <Icon name={player.paused() ? "play" : "pause"} size={24} tone="ink" />
          </Button>
          <IconButton icon="next" label="下一个" disabled={!player.hasNext()} onPress={() => player.step(1)} />
        </View>
        <View class="flex-row items-center justify-end" style={{ width: beside() }}>
          {() => shown().map((b) => <View>{PARTS[b].bar(p.onMenu)}</View>)}
          <MoreMenu shown={shown} onMenu={p.onMenu} />
        </View>
      </View>
    </View>
  );
}

function sides(): Choice<Side>[] {
  const out: Choice<Side>[] = [];
  if (player.episodes().length > 1) out.push({ value: "episodes", title: `选集 ${player.episodes().length}` });
  if (player.comments()) out.push({ value: "comments", title: "评论" });
  if (player.related()) out.push({ value: "related", title: "相关" });
  out.push({ value: "about", title: "简介" });
  return out;
}

/** What the picture is set with, apart from what is said of it. */
const tooling = () => side() === "danmaku" || side() === "more" || side() === "study";
const toolSides = (): Choice<Side>[] => [{ value: "study", title: "AI 学习" }, ...(player.hasDanmaku() ? [{ value: "danmaku" as const, title: "弹幕" }] : []), { value: "more", title: "播放设置" }];

function shownSide(): Side {
  const all = sides();
  return all.find((s) => s.value === side())?.value ?? all[0]!.value;
}

/** What the episodes that are not given ask for: a login, or the platform's own app. */
export function heldBackSays(): { title: string; why: string; asks: boolean } {
  const { from, to } = player.heldBack() ?? { from: 0, to: 0 };
  const platform = item()?.platform ?? "";
  const name = PLATFORM_NAMES[platform] ?? "";
  const asks = !signedIn(platform);
  return {
    title: from === to ? `还有第 ${to} 集` : `后面还有 ${to - from + 1} 集`,
    why: asks ? `没有登录时，${name}只开放前 ${from - 1} 集。登录后接着看。` : `${name}网页版只给出了前 ${from - 1} 集，后面的要在它的 App 里看。`,
    asks,
  };
}

/** Under the last episode given. */
function MoreEpisodes() {
  const says = heldBackSays();
  return (
    <View class="bg-muted" style={{ marginTop: 8, borderRadius: 16, padding: 16, gap: 8 }}>
      <Text class="text-[14px] font-semibold text-foreground">{says.title}</Text>
      <Text class="text-[13px] text-muted-foreground" style={{ lineHeight: 20 }}>{says.why}</Text>
      {says.asks ? <View class="flex-row" style={{ marginTop: 4 }}><TextButton kind="primary" label="登录看全集" onPress={() => void signIn(item()!.platform)} /></View> : null}
    </View>
  );
}

export function Episodes() {
  return (
    <List
      class="flex-1"
      each={player.episodes()}
      keyExtractor={(e) => e.id}
      estimatedItemSize={40}
      initialScrollIndex={Math.max(0, player.episodes().findIndex((e) => e.id === player.episodeId()))}
      contentStyle={{ paddingHorizontal: 12, paddingBottom: 16 }}
      footer={() => <Slot>{() => (player.heldBack() ? <MoreEpisodes /> : null)}</Slot>}
    >
      {(e) => (
        <Button
          accessibilityLabel={e().title}
          selected={player.episodeId() === e().id}
          onPress={() => player.playEpisode(e().id)}
          class={`flex-row items-center gap-2 rounded-xl px-3 ${player.episodeId() === e().id ? "bg-accent" : "hover:bg-muted"}`}
          style={{ minHeight: 40, paddingVertical: 8 }}
        >
          <Text
            class={`flex-1 text-[13px] line-clamp-2 ${player.episodeId() === e().id ? "text-primary font-semibold" : "text-foreground"}`}
          >
            {e().title || `第 ${e().index} 集`}
          </Text>
          {e().is_free ? null : <Text class="text-[12px] text-muted-foreground">需登录</Text>}
          {e().duration_secs > 0 ? (
            <Text class="text-[12px] text-muted-foreground">{clock(e().duration_secs)}</Text>
          ) : null}
        </Button>
      )}
    </List>
  );
}

/** One comment or reply. */
function Said(p: { of: Comment; small?: boolean }) {
  return (
    <View style={{ gap: 4 }}>
      <View class="flex-row items-center gap-2">
        <Text class="flex-1 text-[12px] text-muted-foreground font-medium line-clamp-1">{p.of.author}</Text>
        <Text class="text-[12px] text-muted-foreground">{p.of.like_count > 0 ? `${count(p.of.like_count)} 赞` : ""}</Text>
      </View>
      <Text class={`text-foreground ${p.small ? "text-[13px]" : "text-[14px]"}`} style={{ lineHeight: p.small ? 19 : 21, userSelect: "text" }}>
        {p.of.text}
      </Text>
      {p.of.created_at > 0 ? <Text class="text-[12px] text-muted-foreground">{ago(p.of.created_at)}</Text> : null}
    </View>
  );
}

/** The replies to a comment that came with it or were asked for. */
function Replies(p: { to: Comment }) {
  const thread = () => player.threads()[p.to.id] ?? { items: p.to.replies, next: p.to.reply_cursor, loading: false };
  const label = () => {
    const left = p.to.reply_count - thread().items.length;
    if (thread().loading) return "正在加载";
    return thread().items.length > 0 || left <= 0 ? "更多回复" : `${left} 条回复`;
  };
  return (
    <View style={{ gap: 12, alignItems: "stretch" }}>
      {thread().items.length > 0 ? (
        <View class="border-l border-border" style={{ marginLeft: 2, paddingLeft: 12, gap: 12 }}>
          {() => thread().items.map((r) => <Said of={r} small />)}
        </View>
      ) : null}
      {thread().next !== null ? (
        <Button
          accessibilityLabel={label()}
          disabled={thread().loading}
          onPress={() => void player.openThread(p.to)}
          class="rounded-full px-3 h-7 justify-center hover:bg-accent"
          style={{ alignSelf: "flex-start", marginLeft: -12 }}
        >
          <Text class="text-[12px] text-primary font-medium">{label()}</Text>
        </Button>
      ) : null}
    </View>
  );
}

/** What the platform shows beside this video; one that is pressed plays. */
export function Related() {
  const pager = () => player.related();
  effect(() => pager()?.start());
  return (
    <List
      class="flex-1"
      each={pager()?.items() ?? []}
      keyExtractor={(i) => i.id}
      estimatedItemSize={78}
      onLoadMore={() => pager()?.more()}
      contentStyle={{ paddingHorizontal: 12, paddingBottom: 16 }}
      empty={() => <Slot>{() => (pager()?.loading() ? (
          <Loading />
        ) : pager()?.error() ? (
          <Failure error={pager()!.error()} platform={item()?.platform} onRetry={() => pager()!.reload()} />
        ) : (
          <Notice title="没有相关的内容" />
        ))}</Slot>}
    >
      {(i: () => MediaItem) => (
        <Button
          accessibilityLabel={i().title}
          onPress={() => player.openVideo(pager()!.items(), pager()!.items().indexOf(i()), { from: pager()! })}
          class="flex-row items-center gap-3 rounded-2xl hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring"
          style={{ padding: 8 }}
        >
          <View style={{ width: 112 }}>
            <Cover url={i().cover_url} ratio={16 / 9} radius={12}>
              {i().duration_secs > 0 ? <Tag text={clock(i().duration_secs)} /> : null}
            </Cover>
          </View>
          <View class="flex-1" style={{ gap: 4, minWidth: 0 }}>
            <Text class="text-[13px] text-foreground line-clamp-2" style={{ lineHeight: 18 }}>{i().title}</Text>
            <Text class="text-[12px] text-muted-foreground line-clamp-1">{i().author}</Text>
          </View>
        </Button>
      )}
    </List>
  );
}

export function Comments() {
  const pager = () => player.comments();
  return (
    <List
      class="flex-1"
      each={pager()?.items() ?? []}
      keyExtractor={(c) => c.id}
      estimatedItemSize={90}
      onLoadMore={() => pager()?.more()}
      contentStyle={{ paddingHorizontal: 20, paddingBottom: 24 }}
      empty={() => <Slot>{() => (pager()?.loading() ? (
          <Loading label="加载评论" />
        ) : pager()?.error() ? (
          <Failure title="评论没能加载" error={pager()!.error()} platform={item()?.platform} onRetry={() => pager()!.reload()} />
        ) : (
          <Notice title="没有评论" />
        ))}</Slot>}
      footer={() => <Slot>{() => (item()?.platform === "bilibili" && !signedIn("bilibili") && (pager()?.items().length ?? 0) > 0 && !pager()!.hasMore() ? (
          <View class="flex-row items-center" style={{ paddingVertical: 12, gap: 12 }}>
            <Text class="flex-1 text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>没登录时哔哩哔哩只给出前几条评论。</Text>
            <TextButton label="登录" onPress={() => void signIn("bilibili")} />
          </View>
        ) : null)}</Slot>}
    >
      {(c) => (
        <View style={{ paddingVertical: 12, gap: 6 }}>
          <Said of={c()} />
          <Replies to={c()} />
        </View>
      )}
    </List>
  );
}

export function About() {
  return (
    <Scroll class="flex-1" contentStyle={{ paddingHorizontal: 20, paddingBottom: 24, gap: 12 }}>
      <Text class="text-[16px] font-semibold text-foreground" style={{ lineHeight: 24, userSelect: "text" }}>
        {item()?.title ?? ""}
      </Text>
      <Text class="text-[13px] text-muted-foreground">
        {[item()?.author, item()?.like_count ? `${count(item()!.like_count)} 赞` : ""].filter(Boolean).join(" · ")}
      </Text>
      {player.author() ? (
        <View class="flex-row">
          <TextButton icon="user" label="看作者的全部视频" onPress={openAuthor} />
        </View>
      ) : null}
      <Text class="text-[14px] text-foreground" style={{ lineHeight: 22, userSelect: "text" }}>
        {player.description() && player.description() !== item()?.title ? player.description() : "没有更多介绍。"}
      </Text>
    </Scroll>
  );
}

function SidePanel() {
  return (
    <View class="flex-1" style={{ ...glass("sheet"), width: 356, borderRadius: 24, overflow: "hidden" }}>
      {tooling() ? (
        <View class="flex-row items-center" style={{ paddingHorizontal: 16, paddingVertical: 12 }}>
          <View class="flex-1"><Tabs items={toolSides()} value={side()!} onChange={(s) => side.set(s)} /></View>
          <IconButton icon="close" label="收起" onPress={() => side.set(null)} />
        </View>
      ) : (
        <View style={{ paddingHorizontal: 16, paddingVertical: 12 }}>
          <Tabs items={sides()} value={shownSide()} onChange={(s) => side.set(s)} />
        </View>
      )}
      {side() === "study" ? <StudyPanel /> : side() === "danmaku" ? <DanmakuPanel /> : side() === "more" ? <Tuning /> : shownSide() === "episodes" ? <Episodes /> : shownSide() === "comments" ? <Comments /> : shownSide() === "related" ? <Related /> : <About />}
    </View>
  );
}

/** The picture fills the window; its controls float over it and go away while nothing moves. */
export function VideoPlayer() {
  let timer: ReturnType<typeof setTimeout> | undefined;
  function wake(after = untracked(prefs.hideAfter) * 1000) {
    player.awake.set(true);
    clearTimeout(timer);
    timer = setTimeout(() => player.awake.set(false), after);
  }
  wake();
  cleanup(() => {
    clearTimeout(timer);
    castOpen.set(false);
    player.onControls.set(false);
    player.menuOpen.set(false);
  });
  const enter = () => player.onControls.set(true);
  const exit = () => player.onControls.set(false);
  const panel = () => side() !== null;
  const shown = (): ViewStyle => ({
    opacity: player.chrome() ? 1 : 0,
    pointerEvents: player.chrome() ? "box-none" : "none",
  });
  const episode = () => {
    const list = player.episodes();
    return list.length > 1 ? (list.find((e) => e.id === player.episodeId())?.title ?? "") : "";
  };

  return (
    <View
      onMouseMove={() => wake()}
      onMouseLeave={() => wake(700)}
      style={{ ...FILL, backgroundColor: "#03060c", cursor: player.chrome() ? "auto" : "none" }}
    >
      {isFullScreen() ? null : <Ambient url={item()?.cover_url ?? ""} strength={player.chrome() ? 0.55 : 0.22} />}
      <View
        class="transition-all duration-300"
        style={{ position: "absolute", top: 0, left: 0, bottom: 0, right: panel() ? 388 : 0 }}
      >
        {player.pip() ? (
          <Notice title="正在小窗里播放" action="回到这里" onAction={() => player.pip.set(false)} />
        ) : (
          <Surface />
        )}
        <View
          class="transition-opacity duration-300"
          style={{ position: "absolute", left: prefs.barDocked() ? 0 : 16, right: prefs.barDocked() ? 0 : 16, bottom: prefs.barDocked() ? 0 : 16, alignItems: "center", ...shown() }}
        >
          {player.wholePage() ? null : (
            <View onMouseEnter={enter} onMouseLeave={exit} style={{ width: "100%", maxWidth: prefs.barDocked() || prefs.barWidth() >= prefs.WIDEST ? undefined : prefs.barWidth(), transformOrigin: "50% 100%", scale: prefs.barScale() }}>
              <Controls onMenu={player.menuOpen.set} />
            </View>
          )}
        </View>
      </View>
      <View
        class="flex-row items-center transition-opacity duration-300"
        onMouseEnter={enter}
        onMouseLeave={exit}
        desktop={{ windowDrag: true }}
        style={{ position: "absolute", top: 12, left: LIGHTS, right: EDGE, gap: 12, height: 48, ...shown() }}
      >
        <View class="flex-row items-center" style={{ ...glass("sheet"), borderRadius: 24, height: 48, paddingLeft: 8, paddingRight: 20, gap: 4, flexShrink: 1 }}>
          <IconButton icon="back" label="返回" onPress={closePlayer} />
          <Text class="text-[14px] font-medium text-foreground line-clamp-1" style={{ flexShrink: 1 }}>
            {item()?.title ?? ""}
          </Text>
          {episode() ? (
            <Text class="text-[12px] text-muted-foreground line-clamp-1" style={{ marginLeft: 8, maxWidth: 180 }}>
              {episode()}
            </Text>
          ) : null}
          {player.author() ? (
            <Button
              accessibilityLabel={`${player.author()!.name} 的视频`}
              onPress={openAuthor}
              class="rounded-full px-3 h-7 justify-center hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
              style={{ marginLeft: 4, flexShrink: 0, maxWidth: 180 }}
            >
              <Text class="text-[12px] text-primary font-medium line-clamp-1">{player.author()!.name}</Text>
            </Button>
          ) : null}
        </View>
        <View class="flex-1" />
        <View class="flex-row items-center" style={{ ...glass("sheet"), borderRadius: 24, height: 48, paddingLeft: 20, paddingRight: 8, gap: 4 }}>
          <Text class="text-[12px] text-muted-foreground">{(item()?.id.startsWith("rule:") && item()?.author) || (PLATFORM_NAMES[item()?.platform ?? ""] ?? "")}</Text>
          {player.playable()?.page ? (
            <TextButton
              label={player.wholePage() ? "只看画面" : "原网页"}
              onPress={() => (player.wholePage() ? player.wholePage.set(false) : player.showWholePage())}
            />
          ) : null}
          <IconButton
            icon={player.currentIsFavorite() ? "heart-filled" : "heart"}
            label={player.currentIsFavorite() ? "取消收藏" : "收藏"}
            tone={player.currentIsFavorite() ? "accent" : "text"}
            onPress={player.favoriteCurrent}
          />
          <IconButton
            icon="panel"
            label={side() ? "收起侧栏" : "选集和评论"}
            tone={side() ? "accent" : "text"}
            onPress={() => side.update((s) => (s ? null : player.episodes().length > 1 ? "episodes" : "comments"))}
          />
        </View>
      </View>
      {panel() ? (
        <View style={{ position: "absolute", top: 76, right: EDGE, bottom: EDGE }}>
          <SidePanel />
        </View>
      ) : null}
      {castOpen() ? <CastSheet /> : null}
    </View>
  );
}

/** Leaves the player for the list of the author's videos. */
export function openAuthor() {
  const of = untracked(player.author);
  const platform = untracked(item)?.platform;
  if (!of || !platform) return;
  closePlayer();
  showAuthor(platform, of);
}

export function closePlayer() {
  if (untracked(isFullScreen)) toggleFullScreen();
  player.closeVideo();
}
