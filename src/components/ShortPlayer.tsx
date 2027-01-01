import {
  PanResponder,
  Scroll,
  Text,
  View,
  Image,
  cleanup,
  createAnimatedValue,
  signal,
  untracked,
  windowSize,
  type JSX,
  type PressEvent,
  type ViewStyle,
} from "nsh";
import { Button } from "nsh/base";
import { PLATFORM_NAMES, leavePhone, lying, phone, phoneOnTop, save, saved, setPhoneOnTop, toggleLying, togglePhone } from "../stores/app";
import { PLAYS_FIRST, atHome, channel, channelsOf, entering, pickChannel } from "../stores/feeds";
import { signIn, signedIn } from "../stores/accounts";
import * as player from "../stores/player";
import { FITS, RATES, item, side } from "../stores/player";
import { hideAfter, holdRate, loopOne, playFirst, setSwitch } from "../stores/prefs";
import * as tools from "../stores/tools";
import { glass } from "../ui/glass";
import { ICONS, type IconName } from "../ui/icons";
import { Ambient, Icon, IconButton, Notice, LIGHTS, roomRight, Spinner, Tabs, TextButton, type Choice } from "../ui/kit";
import { Timeline } from "../ui/Scrubber";
import { clock, count, cover } from "../utils/format";
import { CastSheet, castOpen, openCast } from "./CastSheet";
import { Flow, scrub } from "./Flow";
import { StudyPanel } from "./StudyPanel";
import { LIGHTS_BARE } from "./TrafficLights";
import { BuddyTuning, DanmakuPanel, PictureTuning, PieceTuning, SkipTuning, SleepTuning, SubtitleSearch } from "./Tuning";
import { About, Comments, Episodes, OnPicture, Related, Surface, heldBackSays, closePlayer, handOff, inOrder, isFullScreen, openAuthor, pictureMark, toggleFullScreen } from "./VideoPlayer";

const FILL: ViewStyle = { position: "absolute", top: 0, left: 0, right: 0, bottom: 0 };
const SHADE = "0 0 5px rgba(0,0,0,0.9)";
const PANEL = 380;
const GAP = 16;
/** A second press this soon after the first is a double one; a single one waits this long. */
const TWICE_MS = 230;

// Where everything is

const bare = () => phone() || isFullScreen() || windowSize().width < 700;
/** The picture has all of the window: a phone on its side, a wide video in full screen. */
const spread = () => lying() || (isFullScreen() && player.shape() > 1);
function stage() {
  const { width, height } = windowSize();
  const edge = bare() ? 0 : 12;
  const tall = height - 2 * edge;
  const wide = spread() ? width : Math.min(width, Math.round((tall * 9) / 16));
  // The window's buttons and a rail at the left take the same room.
  const from = bare() ? 0 : LIGHTS;
  const until = width - (bare() ? 0 : roomRight() - 16);
  const free = until - (isFullScreen() ? LIGHTS : from);
  const beside = !spread() && free >= wide + GAP + PANEL + 12;
  const total = wide + (side() !== null && beside ? GAP + PANEL : 0);
  const left = Math.max(from, Math.min(Math.round((width - total) / 2), until - total));
  return { left, top: edge, width: phone() ? width : wide, height: tall, beside };
}
/** The panel comes up from below, over the lower part of the stage. */
const sheet = () => side() !== null && !lying() && !stage().beside;
/** On its side it comes in from the right, over the picture. */
const drawer = () => side() !== null && lying();
const DRAWER = 340;

/** The way out: a phone on its side is first held as before. */
const goBack = () => (untracked(lying) ? toggleLying() : closePlayer());
const backSays = () => (lying() ? "退出横屏" : "返回");

/** What a video says of itself, over its lower left. */
function caption(of: player.Beside, current: boolean, open: () => boolean, toggle: () => void) {
  if (of.gate) return <Gate cover={of.cover} />;
  if (sheet() || lying() || player.wholePage() || player.clean()) return <View />;
  return (
    <View style={{ position: "absolute", left: 0, right: 0, bottom: 0, paddingTop: 90, paddingLeft: 16, paddingRight: 76, paddingBottom: 38, gap: 6, pointerEvents: "box-none", backgroundImage: "linear-gradient(to top, rgba(0,0,0,0.62), rgba(0,0,0,0))" }}>
      {of.author ? (
        <Button
          accessibilityLabel={current && player.author() ? `${player.author()!.name} 的视频` : of.author}
          disabled={!current || !player.author()}
          onPress={openAuthor}
          class="flex-row items-center rounded-full hover:opacity-80 focus-visible:ring-2 focus-visible:ring-ring"
          style={{ alignSelf: "flex-start", gap: 2, maxWidth: "100%" }}
        >
          <Text class="line-clamp-1" style={{ color: "#fff", fontSize: 16, fontWeight: 700, textShadow: SHADE, flexShrink: 1 }}>{`@${of.author}`}</Text>
          {current && player.author() ? <Icon name="forward" size={14} tone="white" /> : null}
        </Button>
      ) : null}
      <View onPress={current ? toggle : undefined} accessibilityLabel={current ? (open() ? "收起标题" : "展开标题") : undefined}>
        <Text class={open() && current ? "line-clamp-12" : "line-clamp-2"} style={{ color: "#fff", fontSize: 14, lineHeight: 22, textShadow: SHADE }}>
          {of.title}
        </Text>
      </View>
    </View>
  );
}

/** In place of the next episode, where the platform gives no more of them. */
function Gate(p: { cover: string }) {
  const says = heldBackSays();
  return (
    <View testID="gate" style={{ ...FILL, backgroundColor: "#05080e", alignItems: "center", justifyContent: "center", gap: 12, padding: 32 }}>
      <Ambient url={p.cover} strength={0.6} />
      {p.cover && !lying() ? <Image src={cover(p.cover, 480)} style={{ width: 132, height: 176, borderRadius: 16, objectFit: "cover", marginBottom: 8 }} /> : null}
      <Text style={{ color: "#fff", fontSize: 20, fontWeight: 700 }}>{says.title}</Text>
      <Text style={{ color: "#c3d2e3", fontSize: 14, lineHeight: 22, textAlign: "center", maxWidth: 320 }}>{says.why.replace("。登录", "。\n登录")}</Text>
      <View style={{ gap: 8, marginTop: 8, width: 200 }}>
        {says.asks ? <OnPicture label="登录看全集" main onPress={() => void signIn(item()!.platform)} /> : null}
        {player.hasNext() ? <OnPicture label="看下一部" main={!says.asks} onPress={() => player.step(1)} /> : null}
      </View>
    </View>
  );
}

function Action(p: { icon: IconName; label: string; text: string; lit?: boolean; onPress: () => void }) {
  return (
    <Button
      accessibilityLabel={p.label}
      onPress={() => p.onPress()}
      class="group items-center transition duration-150 active:scale-90 rounded-2xl focus-visible:ring-2 focus-visible:ring-ring"
      style={{ width: 56, gap: 4 }}
    >
      <View class="items-center justify-center rounded-full transition duration-150 bg-[#0c1422]/50 group-hover:bg-white/25" style={{ width: 44, height: 44, borderWidth: 1, borderColor: "rgba(170,220,255,0.18)" }}>
        <Image src={ICONS[p.icon]} class={p.lit ? "tint-[#ff3b5c]" : "tint-white"} style={{ width: 22, height: 22 }} />
      </View>
      <Text class="line-clamp-1" style={{ color: "#fff", fontSize: 11, fontWeight: 600, textShadow: SHADE }}>{p.text}</Text>
    </Button>
  );
}

const show = (what: player.Side) => side.update((s) => (s === what ? null : what));

function Actions() {
  return (
    <View style={{ position: "absolute", right: 8, bottom: 44, gap: 12, alignItems: "center" }}>
      <Action
        icon={player.currentIsFavorite() ? "heart-filled" : "heart"}
        lit={player.currentIsFavorite()}
        label={player.currentIsFavorite() ? "取消收藏" : "收藏"}
        text={player.currentIsFavorite() ? "已收藏" : "收藏"}
        onPress={player.favoriteCurrent}
      />
      <Action icon="comment" label="评论" text={item()?.comment_count ? count(item()!.comment_count) : "评论"} onPress={() => show("comments")} />
      {player.episodes().length > 1 || player.heldBack() ? (
        <Action icon="list" label="选集" text="选集" onPress={() => show("episodes")} />
      ) : player.related() ? (
        <Action icon="film" label="相关" text="相关" onPress={() => show("related")} />
      ) : null}
      {player.hasDanmaku() ? <Action icon="danmaku" label="弹幕设置" text="弹幕" onPress={() => show("danmaku")} /> : null}
      <Action icon="eye-off" label="清屏" text="清屏" onPress={player.toggleClean} />
      <Action icon="more" label="更多" text="更多" onPress={() => show("more")} />
    </View>
  );
}

const barHeight = () => (bare() ? 72 : 56);
/** Past the window's buttons where the stage reaches under them. */
const barStart = () => (bare() && !isFullScreen() ? LIGHTS_BARE : 8);
/** Large enough to hit without aiming, and seen on any picture. */
const OVER = { tone: "white", box: 40, size: 22 } as const;

/** All that is left over a picture that stands alone: the way out and the way back, while the pointer moves. It still drags the window. */
function CleanBar() {
  return (
    <View
      testID="clean-bar"
      class="flex-row items-center justify-between transition-opacity duration-300"
      desktop={{ windowDrag: true }}
      style={{ position: "absolute", top: 0, left: 0, right: 0, height: barHeight(), paddingLeft: barStart(), paddingRight: 8, opacity: player.awake() ? 1 : 0 }}
    >
      <IconButton icon="back" label={backSays()} {...OVER} onPress={goBack} />
      <IconButton icon="eye" label="显示控件" {...OVER} onPress={player.toggleClean} />
    </View>
  );
}

function TopBar() {
  const platform = () => item()?.platform ?? "";
  const channels = () => channelsOf(platform());
  return (
    <View
      class="flex-row items-center"
      desktop={{ windowDrag: true }}
      style={{ position: "absolute", top: 0, left: 0, right: 0, height: barHeight(), paddingLeft: barStart(), paddingRight: 8, gap: 2, backgroundImage: "linear-gradient(to bottom, rgba(0,0,0,0.5), rgba(0,0,0,0))" }}
    >
      <IconButton icon="back" label="返回" {...OVER} onPress={closePlayer} />
      {atHome() ? (
        <Scroll horizontal fadingEdgeLength={20} scrollbar={false} class="flex-1" style={{ height: 40 }} contentStyle={{ flexDirection: "row", alignItems: "center", gap: 2, paddingHorizontal: 4 }}>
          {() => channels().map((c) => {
            const on = () => (channel()[platform()] ?? "") === c.value;
            return (
              <Button
                accessibilityLabel={c.title}
                selected={on()}
                onPress={() => pickChannel(platform(), c.value)}
                class="items-center justify-center rounded-full hover:bg-white/15 focus-visible:ring-2 focus-visible:ring-ring"
                style={{ height: 32, paddingHorizontal: 8 }}
              >
                <Text style={{ color: on() ? "#fff" : "rgba(255,255,255,0.72)", fontSize: 14, fontWeight: on() ? 700 : 500, textShadow: SHADE }}>{c.title}</Text>
              </Button>
            );
          })}
        </Scroll>
      ) : (
        <Text class="flex-1 line-clamp-1" style={{ color: "#fff", fontSize: 14, fontWeight: 600, textShadow: SHADE, marginLeft: 4 }}>
          {PLATFORM_NAMES[platform()] ?? ""}
        </Text>
      )}
      {entering() === platform() && platform() ? <Spinner white /> : null}
      {player.wholePage() ? <TextButton label="只看画面" onPress={() => player.wholePage.set(false)} /> : null}
      {atHome() && PLAYS_FIRST.has(platform()) ? (
        <IconButton
          icon="grid"
          label="封面列表"
          {...OVER}
          onPress={() => {
            setSwitch(playFirst, false);
            closePlayer();
          }}
        />
      ) : null}
      {isFullScreen() ? null : <IconButton icon={phone() ? "window" : "phone"} label={phone() ? "恢复窗口" : "手机窗口"} {...OVER} onPress={togglePhone} />}
    </View>
  );
}

/** A choice in words in the bar of a phone on its side. */
function Word(p: { text: string; label: string; on?: boolean; onPress: () => void }) {
  return (
    <Button
      accessibilityLabel={p.label}
      onPress={() => p.onPress()}
      class="items-center justify-center rounded-full transition duration-150 hover:bg-white/15 active:scale-95 focus-visible:ring-2 focus-visible:ring-ring"
      style={{ height: 40, paddingHorizontal: 12 }}
    >
      <Text style={{ color: p.on ? "#6be4ff" : "#fff", fontSize: 13, fontWeight: 600, textShadow: SHADE }}>{p.text}</Text>
    </Button>
  );
}

/** What lies over the picture on a phone on its side: a bar above, the time and the choices below, gone while nothing moves. */
function LyingBars() {
  cleanup(() => player.onControls.set(false));
  const enter = () => player.onControls.set(true);
  const exit = () => player.onControls.set(false);
  const shown = (): ViewStyle => ({ opacity: player.chrome() ? 1 : 0, pointerEvents: player.chrome() ? "auto" : "none" });
  const title = () => {
    const list = player.episodes();
    const part = list.length > 1 ? list.find((e) => e.id === player.episodeId())?.title : "";
    return [item()?.title, part].filter(Boolean).join(" · ");
  };
  return (
    <View style={{ ...FILL, pointerEvents: "box-none" }}>
      <View
        testID="lying-top"
        class="flex-row items-center transition-opacity duration-300"
        desktop={{ windowDrag: true }}
        onMouseEnter={enter}
        onMouseLeave={exit}
        style={{ position: "absolute", top: 0, left: 0, right: 0, height: 72, paddingLeft: LIGHTS_BARE, paddingRight: 12, gap: 4, backgroundImage: "linear-gradient(to bottom, rgba(0,0,0,0.6), rgba(0,0,0,0))", ...shown() }}
      >
        <IconButton icon="back" label="退出横屏" {...OVER} onPress={toggleLying} />
        <Text class="flex-1 line-clamp-1" style={{ color: "#fff", fontSize: 14, fontWeight: 600, textShadow: SHADE, marginLeft: 4 }}>{title()}</Text>
        {player.wholePage() ? (
          <TextButton label="只看画面" onPress={() => player.wholePage.set(false)} />
        ) : (
          <View class="flex-row items-center" style={{ gap: 4 }}>
            <IconButton icon={player.currentIsFavorite() ? "heart-filled" : "heart"} label={player.currentIsFavorite() ? "取消收藏" : "收藏"} {...OVER} onPress={player.favoriteCurrent} />
            <IconButton icon="comment" label="评论" {...OVER} onPress={() => show("comments")} />
            <IconButton icon="more" label="更多" {...OVER} onPress={() => show("more")} />
          </View>
        )}
      </View>
      {player.wholePage() || player.gated() || player.pip() ? null : (
        <View
          testID="lying-bottom"
          class="transition-opacity duration-300"
          onMouseEnter={enter}
          onMouseLeave={exit}
          style={{ position: "absolute", left: 0, right: 0, bottom: 0, paddingTop: 28, paddingHorizontal: 16, paddingBottom: 8, backgroundImage: "linear-gradient(to top, rgba(0,0,0,0.66), rgba(0,0,0,0))", ...shown() }}
        >
          <View class="flex-row" style={{ height: 24 }}>
            {player.duration() > 0 ? <Timeline value={scrub() ?? player.position()} max={player.duration()} onSeek={player.seek} /> : null}
          </View>
          <View class="flex-row items-center" style={{ height: 44, gap: 4 }}>
            <IconButton icon={player.paused() ? "play" : "pause"} label={player.paused() ? "播放" : "暂停"} {...OVER} onPress={player.togglePlay} />
            <IconButton icon="next" label="下一个" {...OVER} disabled={!player.hasNext()} onPress={() => player.step(1)} />
            <Text class="flex-1 tabular-nums" style={{ color: "#fff", fontSize: 12, fontWeight: 600, textShadow: SHADE, marginLeft: 4 }}>
              {player.duration() > 0 ? `${clock(scrub() ?? player.position())} / ${clock(player.duration())}` : ""}
            </Text>
            {player.hasDanmaku() ? <Word text="弹幕" label="弹幕设置" on={player.danmakuOn()} onPress={() => show("danmaku")} /> : null}
            {player.episodes().length > 1 || player.heldBack() ? <Word text="选集" label="选集" onPress={() => show("episodes")} /> : null}
            <Word text={player.rate() === 1 ? "倍速" : `${player.rate()}×`} label="倍速" on={player.rate() !== 1} onPress={() => show("more")} />
            <IconButton icon="eye-off" label="清屏" {...OVER} onPress={player.toggleClean} />
            <IconButton icon="phone" label="恢复竖屏" {...OVER} onPress={toggleLying} />
          </View>
        </View>
      )}
    </View>
  );
}

function Line(p: { title: string; children: JSX.Element }) {
  return (
    <View style={{ gap: 6 }}>
      <Text class="text-[12px] text-muted-foreground">{p.title}</Text>
      {p.children}
    </View>
  );
}

function More() {
  const qualities = () => player.playable()?.qualities ?? [];
  const subtitles = () => player.playable()?.subtitles ?? [];
  return (
    <Scroll class="flex-1" contentStyle={{ paddingHorizontal: 16, paddingBottom: 24, gap: 16 }}>
      <Line title="倍速">
        <Tabs items={RATES.map((r) => ({ value: String(r), title: `${r}×` }))} value={String(player.rate())} onChange={(v) => player.setRate(Number(v))} />
      </Line>
      {qualities().length > 1 ? (
        <Line title="清晰度">
          <Tabs items={[{ value: "", title: "自动" }, ...qualities().map((q) => ({ value: q.id, title: q.locked ? `${q.label}（${signedIn(item()?.platform ?? "") ? "需会员" : "需登录"}）` : q.label }))]} value={player.quality()} onChange={player.setQuality} />
        </Line>
      ) : null}
      {subtitles().length > 0 ? (
        <Line title="字幕">
          <Tabs items={[{ value: "", title: "不显示" }, ...inOrder(subtitles()).map((s) => ({ value: s.lang, title: s.label }))]} value={player.shownSubtitle()?.lang ?? ""} onChange={player.pickSubtitle} />
        </Line>
      ) : null}
      <Line title="放完以后">
        <Tabs items={[{ value: "next", title: "放下一个" }, { value: "loop", title: "循环这一个" }]} value={loopOne() ? "loop" : "next"} onChange={(v) => setSwitch(loopOne, v === "loop")} />
      </Line>
      <Line title="画面">
        <Tabs items={FITS} value={player.fit()} onChange={player.setFit} />
      </Line>
      <PictureTuning />
      <SkipTuning />
      <PieceTuning />
      <SubtitleSearch />
      <BuddyTuning />
      <SleepTuning />
      <View class="flex-row flex-wrap" style={{ gap: 8 }}>
        <TextButton icon="cast" label="投屏到电视" onPress={openCast} />
        <TextButton icon="phone" label="在手机上接着看" onPress={() => void handOff()} />
        <TextButton icon="cap" label="AI 学习" onPress={() => side.set("study")} />
        <TextButton icon={player.muted() ? "volume" : "muted"} label={player.muted() ? "取消静音" : "静音"} onPress={player.toggleMute} />
        {player.playable() && !player.playable()!.page ? <TextButton icon="download" label="下载" onPress={player.downloadCurrent} /> : null}
        {phone() ? <TextButton icon="up" label={phoneOnTop() ? "取消窗口置顶" : "窗口置顶"} onPress={() => setPhoneOnTop(!phoneOnTop())} /> : null}
        <TextButton icon="pip" label="小窗播放" onPress={() => player.pip.set(true)} />
        {isFullScreen() ? <TextButton icon="shrink" label="退出全屏" onPress={toggleFullScreen} /> : <TextButton icon={lying() ? "phone" : "phone-wide"} label={lying() ? "退出横屏" : "横屏"} onPress={toggleLying} />}
        {player.playable()?.page ? (
          <TextButton
            icon="globe"
            label="原网页"
            onPress={() => {
              side.set(null);
              player.showWholePage();
            }}
          />
        ) : null}
      </View>
    </Scroll>
  );
}

function titles(): Choice<player.Side>[] {
  const out: Choice<player.Side>[] = [];
  if (player.episodes().length > 1 || player.heldBack()) out.push({ value: "episodes", title: "选集" });
  if (player.comments()) out.push({ value: "comments", title: "评论" });
  if (player.related()) out.push({ value: "related", title: "相关" });
  out.push({ value: "about", title: "简介" });
  return out;
}

/** Beside the stage where there is room, else a sheet that a pull on its top closes. */
function Panel() {
  const pulled = createAnimatedValue(0);
  const pan = PanResponder.create({
    onMoveShouldSetPanResponder: (_, g) => untracked(sheet) && g.dy > 6 && g.dy > Math.abs(g.dx),
    onPanResponderMove: (_, g) => pulled.set(Math.max(0, g.dy)),
    onPanResponderRelease: (_, g) => {
      if (g.dy > 80 || g.vy > 600) side.set(null);
      else void pulled.spring(0);
    },
    onPanResponderTerminate: () => void pulled.spring(0),
  });
  /** These stand alone: they set the picture, the others tell of it. */
  const alone = () => (side() === "danmaku" ? "弹幕" : side() === "more" ? "更多" : side() === "study" ? "AI 学习" : "");
  const shown = () => titles().find((t) => t.value === side())?.value ?? "about";
  const place = (): ViewStyle => {
    const s = stage();
    if (lying()) return { left: s.left + s.width - DRAWER, top: s.top, width: DRAWER, height: s.height, borderTopLeftRadius: 22, borderBottomLeftRadius: 22 };
    if (s.beside) return { left: s.left + s.width + GAP, top: s.top, width: PANEL, height: s.height, borderRadius: 24 };
    return { left: s.left, top: s.top + Math.round(s.height * 0.4), width: s.width, height: Math.round(s.height * 0.6), borderTopLeftRadius: 22, borderTopRightRadius: 22 };
  };
  return (
    <View testID="panel" style={{ ...glass("sheet"), position: "absolute", overflow: "hidden", ...place(), translate: [0, pulled] }}>
      <View {...pan.panHandlers} style={{ paddingHorizontal: 12, paddingTop: 8, paddingBottom: 8, gap: 6 }}>
        {sheet() ? <View class="bg-muted-foreground" style={{ width: 38, height: 4, borderRadius: 2, alignSelf: "center", opacity: 0.6 }} /> : null}
        <View class="flex-row items-center">
          <View class="flex-1">
            {alone() ? <Text class="text-[16px] font-semibold text-foreground" style={{ paddingLeft: 8 }}>{alone()}</Text> : <Tabs items={titles()} value={shown()} onChange={(s) => side.set(s)} />}
          </View>
          <IconButton icon="close" label="收起" onPress={() => side.set(null)} />
        </View>
      </View>
      {side() === "danmaku" ? <DanmakuPanel /> : side() === "more" ? <More /> : side() === "study" ? <StudyPanel /> : shown() === "episodes" ? <Episodes /> : shown() === "comments" ? <Comments /> : shown() === "related" ? <Related /> : <About />}
    </View>
  );
}

/** Short videos and dramas as on a phone: an upright stage, swiped through, with everything on the picture. */
export function ShortPlayer() {
  side.set(null);
  /** The one whose title is shown whole. */
  const opened = signal("");
  const open = () => opened() === player.playingKey();

  const heart = signal({ x: 0, y: 0 });
  const beat = createAnimatedValue(1);
  let pressed: ReturnType<typeof setTimeout> | undefined;
  function press(e: PressEvent) {
    if (untracked(sheet) || untracked(drawer)) return side.set(null);
    if (pressed === undefined) {
      pressed = setTimeout(() => {
        pressed = undefined;
        player.togglePlay();
      }, TWICE_MS);
      return;
    }
    clearTimeout(pressed);
    pressed = undefined;
    if (!untracked(player.currentIsFavorite)) player.favoriteCurrent();
    heart.set({ x: e.position.x, y: e.position.y });
    beat.set(0);
    void beat.timing(1, { duration: 750 });
  }
  const calm = () => player.boost.set(false);
  let resting: ReturnType<typeof setTimeout> | undefined;
  function wake(after = untracked(hideAfter) * 1000) {
    player.awake.set(true);
    clearTimeout(resting);
    resting = setTimeout(() => player.awake.set(false), after);
  }
  wake();
  cleanup(() => {
    clearTimeout(resting);
    clearTimeout(pressed);
    calm();
    leavePhone();
  });

  if (!saved("flow_told")) {
    save("flow_told", "yes");
    player.flash(`上下滑动切换，双击收藏，按住 ${untracked(holdRate)} 倍速`, 3200);
  }

  const touch = () => (
    <View
      role="button"
      accessibilityLabel={player.paused() ? "播放画面" : "暂停画面"}
      onPress={press}
      delayLongPress={350}
      onLongPress={() => !untracked(player.paused) && !untracked(sheet) && player.boost.set(true)}
      onPressUp={calm}
      onTouchEnd={calm}
      onTouchCancel={calm}
      style={{ ...FILL, alignItems: "center", justifyContent: "center" }}
    >
      {pictureMark()}
    </View>
  );

  return (
    <View
      onMouseMove={() => wake()}
      onMouseLeave={() => wake(700)}
      style={{ ...FILL, backgroundColor: "#03060c", cursor: side() === null && (player.clean() ? !player.awake() : lying() && !player.chrome()) ? "none" : "auto" }}
    >
      {spread() ? null : <Ambient url={item()?.cover_url ?? ""} strength={0.5} />}
      {/* All that is around the stage moves the window. */}
      <View testID="backdrop" desktop={{ windowDrag: true }} style={FILL} />
      <View
        testID="stage"
        class="transition-all duration-300"
        style={{ position: "absolute", left: stage().left, top: stage().top, width: stage().width, height: stage().height, borderRadius: bare() ? 0 : 22, overflow: "hidden", backgroundColor: "#05080e" }}
      >
        <View class="transition-all duration-300" style={{ ...FILL, bottom: sheet() ? Math.round(stage().height * 0.6) : 0 }}>
          {player.pip() ? (
            <Notice title="正在小窗里播放" action="回到这里" onAction={() => player.pip.set(false)} />
          ) : (
            <Flow over={(of, current) => caption(of, current, open, () => opened.set(untracked(open) ? "" : untracked(player.playingKey)))}>
              <Surface touch={touch} />
            </Flow>
          )}
          <View style={{ position: "absolute", left: heart().x - 48, top: heart().y - 58, pointerEvents: "none", opacity: beat.interpolate({ inputRange: [0, 0.1, 0.65, 1], outputRange: [0, 1, 1, 0] }), scale: beat.interpolate({ inputRange: [0, 0.2, 0.35, 0.65, 1], outputRange: [0.3, 1.25, 1, 1, 1.5] }) }}>
            <Image src={ICONS["heart-filled"]} class="tint-[#ff3b5c]" style={{ width: 96, height: 96 }} />
          </View>
          {player.boost() || scrub() !== null ? (
            <View style={{ position: "absolute", top: scrub() !== null ? "42%" : 72, left: 0, right: 0, alignItems: "center", pointerEvents: "none" }}>
              <View style={{ ...glass("video"), borderRadius: 20, paddingHorizontal: 16, height: 40, justifyContent: "center" }}>
                <Text class="tabular-nums" style={{ color: "#fff", fontSize: scrub() !== null ? 20 : 14, fontWeight: 700 }}>
                  {scrub() !== null ? `${clock(scrub()!)} / ${clock(player.duration())}` : `${holdRate()} 倍速播放中`}
                </Text>
              </View>
            </View>
          ) : null}
          {player.shape() > 1 && !player.gated() && !isFullScreen() && !lying() && !sheet() && !player.wholePage() && !player.pip() && !player.clean() ? (
            <View style={{ position: "absolute", left: 0, right: 0, top: "50%", marginTop: Math.round(stage().width / player.shape() / 2) + 14, alignItems: "center", pointerEvents: "box-none" }}>
              <Button accessibilityLabel="横屏观看" onPress={toggleLying} class="flex-row items-center rounded-full hover:bg-white/15 active:scale-95" style={{ ...glass("video"), height: 32, paddingHorizontal: 16, gap: 6, borderRadius: 16 }}>
                <Icon name="phone-wide" size={16} tone="white" />
                <Text style={{ color: "#fff", fontSize: 13, fontWeight: 600 }}>横屏观看</Text>
              </Button>
            </View>
          ) : null}
        </View>
        {sheet() || lying() || player.wholePage() || player.pip() || player.gated() || player.clean() ? null : <Actions />}
        {player.duration() > 0 && !player.gated() && !sheet() && !lying() && !player.wholePage() && !player.clean() ? (
          <View class="flex-row" style={{ position: "absolute", left: 14, right: 14, bottom: 6 }}>
            <Timeline value={scrub() ?? player.position()} max={player.duration()} onSeek={player.seek} />
          </View>
        ) : null}
        {player.clean() ? <CleanBar /> : lying() ? <LyingBars /> : <TopBar />}
      </View>
      {side() !== null ? <Panel /> : null}
      {castOpen() ? <CastSheet /> : null}
    </View>
  );
}
