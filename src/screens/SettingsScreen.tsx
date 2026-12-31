import { Clipboard, Image, List, Scroll, Text, View, appInfo, openUrl, signal, windowSize, type JSX, type Signal } from "nsh";
import { Button, Input } from "nsh/base";
import { FileDialog, openPath } from "nsh/desktop";
import appIcon from "../../assets/icons/fluxplay-app.svg";
import { api, message } from "../bridge/engine";
import { RuleActions, RuleAdder, RuleRow, SiteChoices } from "../components/AnimeSources";
import { keyList } from "../components/Shortcuts";
import { LookTuning } from "../components/Tuning";
import { SIGN_INS, accountOf, checkAccount, signIn, signOut } from "../stores/accounts";
import { LAST, PLATFORM_NAMES, SCREEN_TITLES, appearance, go, save, saved, say, setAppearance, setStartScreen, startScreen, type Appearance, type Screen } from "../stores/app";
import { clearHistory, downloads, favorites, history, loadDownloads, loadFavorites, loadHistory } from "../stores/library";
import * as player from "../stores/player";
import * as prefs from "../stores/prefs";
import { fontSize, resizeText } from "../stores/reader";
import { forgetAllSearches } from "../stores/searches";
import { loadRules, removeAllRules, rules } from "../stores/rules";
import * as office from "../stores/office";
import * as ai from "../stores/ai";
import * as study from "../stores/study";
import * as cloudSync from "../stores/sync";
import * as tracker from "../stores/tracker";
import { resetSettings, restoreSettings } from "../stores/settings";
import { beam, glass, lit, unlit } from "../ui/glass";
import type { IconName } from "../ui/icons";
import { BOTTOM, FIELD, Header, Icon, roomLeft, Logo, Picker, roomRight, Spinner, TextButton, Toggle, underHeader, type Choice } from "../ui/kit";
import { Scrubber } from "../ui/Scrubber";
import { bytes } from "../utils/format";

const PAGES = [
  { id: "guide", title: "使用说明", icon: "file" },
  { id: "accounts", title: "账号", icon: "user" },
  { id: "general", title: "通用", icon: "settings" },
  { id: "playing", title: "播放", icon: "play" },
  { id: "player", title: "播放器外观", icon: "panel" },
  { id: "sources", title: "动漫片源", icon: "layers" },
  { id: "network", title: "网络", icon: "globe" },
  { id: "storage", title: "存储", icon: "folder" },
  { id: "keys", title: "快捷键", icon: "keyboard" },
  { id: "about", title: "关于", icon: "info" },
] as const satisfies readonly { id: string; title: string; icon: IconName }[];
type Page = (typeof PAGES)[number]["id"];
const page = signal<Page>("guide");

export function openUserGuide() {
  page.set("guide");
  go("settings");
}

// Parts

function Group(p: { title?: string; children?: JSX.Element }) {
  return (
    <View style={{ ...glass("panel"), borderRadius: 24, paddingHorizontal: 20, paddingVertical: 4 }}>
      {p.title ? <Text class="text-[13px] font-semibold text-foreground" style={{ paddingTop: 16, paddingBottom: 4 }}>{p.title}</Text> : null}
      {p.children}
    </View>
  );
}

/** What is set at the left, how at the right. */
function Row(p: { title: string; hint?: string; first?: boolean; children?: JSX.Element }) {
  return (
    <View class={`flex-row items-center ${p.first ? "" : "border-t border-border"}`} style={{ minHeight: 60, paddingVertical: 12, gap: 16 }}>
      <View class="flex-1" style={{ gap: 4 }}>
        <Text class="text-[14px] text-foreground">{p.title}</Text>
        {p.hint ? <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{p.hint}</Text> : null}
      </View>
      {p.children}
    </View>
  );
}

function PrefRow(p: { title: string; hint?: string; first?: boolean; of: Signal<boolean> }) {
  return (
    <Row title={p.title} hint={p.hint} first={p.first}>
      <Toggle label={p.title} on={p.of()} onChange={(on) => prefs.setSwitch(p.of, on)} />
    </Row>
  );
}

function Amount(p: { label: string; value: number; min?: number; max: number; step: number; shown: string; onChange: (v: number) => void }) {
  const min = p.min ?? 0;
  return (
    <View class="flex-row items-center" style={{ width: 230, gap: 12 }}>
      <Scrubber label={p.label} value={p.value - min} max={p.max - min} step={p.step} live onSeek={(v) => p.onChange(Number((v + min).toFixed(2)))} />
      <Text class="text-[13px] text-muted-foreground tabular-nums text-right" style={{ width: 48 }}>{p.shown}</Text>
    </View>
  );
}

function Pick(p: { label: string; items: Choice[]; value: string; onChange: (v: string) => void }) {
  return (
    <View class="rounded-full bg-muted border border-border">
      <Picker label={p.label} items={p.items} value={p.value} onChange={p.onChange} placement="bottom" />
    </View>
  );
}

function attempt(work: () => void, done: string) {
  try {
    work();
    say(done);
    return true;
  } catch (e) {
    say(message(e));
    return false;
  }
}

/** Something that cannot be undone: asks once more in place. */
function Sure(p: { label: string; confirm: string; icon?: IconName; disabled?: boolean; onPress: () => void }) {
  const sure = signal(false);
  return (
    <View class="flex-row" style={{ gap: 8 }}>
      {sure() ? (
        <>
          <TextButton label="取消" onPress={() => sure.set(false)} />
          <TextButton
            kind="danger"
            label={p.confirm}
            onPress={() => {
              sure.set(false);
              p.onPress();
            }}
          />
        </>
      ) : (
        <TextButton icon={p.icon} label={p.label} disabled={p.disabled} onPress={() => sure.set(true)} />
      )}
    </View>
  );
}

/** What the engine tells, or `other` when it cannot. */
function told<T>(ask: () => T, other: T): T {
  try {
    return ask();
  } catch {
    return other;
  }
}

// General

const LOOKS: { value: Appearance; title: string; ground: string[] }[] = [
  { value: "system", title: "跟随系统", ground: ["#dfeaf4", "#0d1626"] },
  { value: "light", title: "浅色", ground: ["#dfeaf4"] },
  { value: "dark", title: "深色", ground: ["#0d1626"] },
];

/** A small window in that look. */
function Look(p: { of: (typeof LOOKS)[number] }) {
  const on = () => appearance() === p.of.value;
  return (
    <Button
      accessibilityLabel={p.of.title}
      selected={on()}
      onPress={() => setAppearance(p.of.value)}
      class="flex-1 transition duration-200 hover:opacity-90 active:scale-[0.98] focus-visible:ring-2 focus-visible:ring-ring"
      style={{ ...(on() ? lit() : unlit), borderRadius: 16, padding: 8, gap: 8, alignItems: "stretch" }}
    >
      <View class="flex-row" style={{ height: 84, borderRadius: 12, overflow: "hidden" }}>
        {p.of.ground.map((color) => {
          const ink = color === "#0d1626" ? "rgba(190,225,255,0.24)" : "rgba(30,70,110,0.20)";
          return (
            <View class="flex-1 flex-row" style={{ backgroundColor: color, padding: 12, gap: 8 }}>
              <View style={{ width: 9, borderRadius: 5, backgroundColor: ink }} />
              <View class="flex-1" style={{ gap: 8 }}>
                <View style={{ height: 30, borderRadius: 8, backgroundImage: "linear-gradient(120deg, #6fe9ff, #6f8dff)" }} />
                <View style={{ height: 7, width: "80%", borderRadius: 4, backgroundColor: ink }} />
                <View style={{ height: 7, width: "50%", borderRadius: 4, backgroundColor: ink }} />
              </View>
            </View>
          );
        })}
      </View>
      <Text class={`text-[13px] text-center ${on() ? "text-foreground font-semibold" : "text-muted-foreground"}`}>{p.of.title}</Text>
    </Button>
  );
}

const SIDES: Choice[] = [{ value: "left", title: "左边" }, { value: "right", title: "右边" }];
const STARTS: Choice[] = [
  { value: "home", title: "首页" },
  { value: LAST, title: "上次离开的页面" },
  ...(["douyin", "bilibili", "youtube", "tiktok", "renren", "hongguo", "anime", "novel", "audio", "podcast", "live", "local", "sources"] as Screen[]).map((s) => ({ value: s, title: SCREEN_TITLES[s] })),
];

function General() {
  return (
    <>
      <Group title="外观">
        <View class="flex-row" style={{ paddingVertical: 12, marginHorizontal: -8, gap: 8 }}>{LOOKS.map((l) => <Look of={l} />)}</View>
      </Group>
      <Group title="侧栏">
        <Row first title="位置">
          <Pick label="侧栏位置" items={SIDES} value={prefs.railSide()} onChange={(v) => prefs.setRailSide(v as prefs.Side)} />
        </Row>
        <PrefRow title="收到边缘" hint="平时只留一条短线，鼠标移到那一侧边缘时滑出；关掉后一直显示图标" of={prefs.railHides} />
        <View class="border-t border-border" style={{ paddingVertical: 12, gap: 8 }}>
          <Text class="text-[13px] font-medium text-foreground">模块按需开关（点击显示或隐藏侧栏图标）</Text>
          <View class="flex-row flex-wrap" style={{ gap: 6 }}>
            {(["wallpaper", "plaza", "study", "anime", "bilibili", "youtube", "douyin", "tiktok", "renren", "hongguo", "novel", "audio", "podcast", "live", "local", "sources"] as Screen[]).map((id) => (
              <TextButton
                kind={prefs.isModuleVisible(id) ? "primary" : undefined}
                label={SCREEN_TITLES[id]}
                onPress={() => prefs.toggleModuleVisible(id)}
              />
            ))}
          </View>
        </View>
      </Group>
      <Group title="办公隐私与摄像头手势">
        <Row first title="办公隐私模式（Cmd+Shift+O）" hint="一键隐藏于会议共享屏幕、无痕不写历史、伪装标题并将音量限制在 25% 以内">
          <Toggle label="办公隐私模式" on={office.officeMode()} onChange={() => office.toggleOfficeMode()} />
        </Row>
        <Row title="一键伪装工作界面（Cmd+Shift+W）" hint="瞬间静音暂停并切换为逼真的工作界面，支持 4 套岗位伪装皮肤">
          <View class="flex-row" style={{ gap: 6 }}>
            {([["notes", "笔记"], ["terminal", "终端"], ["spreadsheet", "报表"], ["json", "JSON"]] as const).map(([id, label]) => (
              <TextButton
                kind={office.disguiseSkin() === id ? "primary" : undefined}
                label={label}
                onPress={() => office.setDisguiseSkin(id)}
              />
            ))}
            <TextButton label="立即伪装" onPress={office.toggleDisguise} />
          </View>
        </Row>
        <Row title="隐藏 Dock 栏与调度中心" hint="从 macOS Dock / 调度中心（四指上划）/ Cmd+Tab 或 Windows 任务栏与 Win+Tab 隐身，菜单栏不变">
          <Toggle label="隐藏 Dock 栏与调度中心" on={office.dockHidden()} onChange={office.setDockHidden} />
        </Row>
        <Row title="窗口鼠标穿透（Cmd+Shift+T）" hint="半透明浮窗下可直接操作底层 IDE/文档，按 Cmd+Shift+T 或点菜单栏圆点恢复点击">
          <Toggle label="窗口鼠标穿透" on={office.clickThrough()} onChange={office.setClickThrough} />
        </Row>
        <Row title="防共享屏幕隐形" hint="腾讯会议 / 飞书 / Zoom 共享整个屏幕或系统录屏时窗口完全不可见（macOS / Windows）">
          <Toggle label="防共享屏幕隐形" on={office.screenShareHidden()} onChange={office.setScreenShareHidden} />
        </Row>
        <Row title="会议软件自动隐形" hint="检测到 Zoom / 腾讯会议 / 飞书 / Teams / OBS 运行时自动开启防共享屏幕隐形">
          <Toggle label="会议软件自动隐形" on={office.meetingAutoHide()} onChange={office.setMeetingAutoHide} />
        </Row>
        <Row title="耳机断开自动静音暂停" hint="蓝牙耳机断连或拔出有线耳机切回外放的瞬间立刻静音暂停，防止办公室社死">
          <Toggle label="耳机断开防外放" on={office.audioDisconnectGuard()} onChange={office.setAudioDisconnectGuard} />
        </Row>
        <Row title="窗口失焦自动伪装" hint="切换到其他工作软件瞬间自动暂停并切入伪装工作界面">
          <Toggle label="窗口失焦自动伪装" on={office.blurAutoStealth()} onChange={office.setBlurAutoStealth} />
        </Row>
        <Row title="无痕办公（不留痕迹）" hint="开启期间不写入观看历史与搜索记录">
          <Toggle label="无痕办公" on={office.incognito()} onChange={office.setIncognito} />
        </Row>
        <Row title="纯听剧 / 极简字幕条模式" hint="隐藏视频画面为低调深色背景，仅保留底部一行清晰字幕与进度条，适合边写代码边听剧">
          <Toggle label="纯听剧字幕条" on={office.subtitleOnly()} onChange={office.setSubtitleOnly} />
        </Row>
        <Row title="鼠标移出自动半透明" hint="鼠标离开窗口自动降至 25% 透明度，移回窗口瞬间清晰">
          <Toggle label="鼠标移出自动半透明" on={office.hoverPeek()} onChange={office.setHoverPeek} />
        </Row>
        <Row title="窗口透明度">
          <View class="flex-row" style={{ gap: 6 }}>
            {[0.4, 0.6, 0.8, 1.0].map((v) => (
              <TextButton
                kind={Math.abs(office.windowOpacity() - v) < 0.05 ? "primary" : undefined}
                label={`${Math.round(v * 100)}%`}
                onPress={() => office.setWindowOpacity(v)}
              />
            ))}
          </View>
        </Row>
        <Row
          title="摄像头隔空手势（本地离线）"
          hint="macOS 走 Apple Vision，Windows/Linux 自动切 MediaPipe：✋暂停/播放 · 👆👇切集 · ✌️静音 · 👍收藏 · ✊一键伪装"
        >
          <Toggle label="摄像头隔空手势" on={office.cameraGestures()} onChange={office.setCameraGestures} />
        </Row>
        <Row
          title="背后多人防窥守护"
          hint={office.cameraRunning() ? "摄像头运行中 · 检测到 ≥2 张人脸自动静音暂停并切入工作伪装" : "检测到背后出现第二张人脸时 0.3 秒内自动切入伪装界面"}
        >
          <Toggle label="背后防窥守护" on={office.faceGuard()} onChange={office.setFaceGuard} />
        </Row>
      </Group>
      <Group title="AI 外语学习与 Anki（兼容 OpenAI / DeepSeek / Gemini / Ollama）">
        <View style={{ paddingTop: 4, paddingBottom: 16, gap: 10 }}>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            在播放器点击「AI 学习」即可逐句拆解假名/音标/语法、盲听复读、一键截取原片画面与原声制作 SM-2 闪卡。
          </Text>
          <View class="flex-row flex-wrap" style={{ gap: 6 }}>
            {ai.AI_PRESETS.map((p) => (
              <TextButton
                kind={ai.aiBaseUrl() === p.baseUrl ? "primary" : undefined}
                label={p.name}
                onPress={() => ai.applyAiPreset(p)}
              />
            ))}
          </View>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="AI Base URL" placeholder="Base URL（如 https://api.deepseek.com/v1）" value={ai.aiBaseUrl()} onChange={(e) => ai.aiBaseUrl.set(e.value)} />
            <Input class={FIELD} accessibilityLabel="AI 模型名" placeholder="模型名（如 deepseek-chat）" value={ai.aiModel()} onChange={(e) => ai.aiModel.set(e.value)} />
          </View>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="AI API Key" placeholder="API Key（本地 Ollama 可留空）" value={ai.aiApiKey()} onChange={(e) => ai.aiApiKey.set(e.value)} />
            <TextButton kind="primary" label="保存 AI 配置" onPress={() => ai.saveAiConfig(ai.aiBaseUrl(), ai.aiApiKey(), ai.aiModel())} />
          </View>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="AnkiConnect 地址" placeholder="AnkiConnect 地址（默认 http://127.0.0.1:8765）" value={study.ankiUrl()} onChange={(e) => study.ankiUrl.set(e.value)} />
            <Input class={FIELD} accessibilityLabel="Anki 牌组名" placeholder="牌组名（默认 FluxPlay）" value={study.ankiDeck()} onChange={(e) => study.ankiDeck.set(e.value)} />
            <TextButton label="保存 Anki" onPress={() => study.saveAnkiConfig(study.ankiUrl(), study.ankiDeck())} />
          </View>
          <View class="border-t border-border" style={{ paddingTop: 10, gap: 8 }}>
            <Text class="text-[12px] text-muted-foreground">生肉无字幕语音识别（Whisper ASR，支持 Groq / OpenAI / 本地 whisper.cpp）</Text>
            <View class="flex-row flex-wrap" style={{ gap: 6 }}>
              {ai.WHISPER_PRESETS.map((p) => (
                <TextButton
                  kind={ai.whisperUrl() === p.baseUrl ? "primary" : undefined}
                  label={p.name}
                  onPress={() => ai.applyWhisperPreset(p)}
                />
              ))}
            </View>
            <View class="flex-row items-center gap-2">
              <Input class={FIELD} accessibilityLabel="Whisper 接口地址" placeholder="Whisper Endpoint URL" value={ai.whisperUrl()} onChange={(e) => ai.whisperUrl.set(e.value)} />
              <Input class={FIELD} accessibilityLabel="Whisper 模型" placeholder="模型名（如 whisper-large-v3-turbo）" value={ai.whisperModel()} onChange={(e) => ai.whisperModel.set(e.value)} />
            </View>
            <View class="flex-row items-center gap-2">
              <Input class={FIELD} accessibilityLabel="Whisper Key" placeholder="Whisper API Key（本地留空）" value={ai.whisperKey()} onChange={(e) => ai.whisperKey.set(e.value)} />
              <Input class={FIELD} accessibilityLabel="识别语言" placeholder="语言代码（ja/en/ko，留空自动）" value={ai.whisperLang()} onChange={(e) => ai.whisperLang.set(e.value)} />
              <TextButton label="保存 Whisper" onPress={() => ai.saveWhisperConfig(ai.whisperUrl(), ai.whisperKey(), ai.whisperModel(), ai.whisperLang())} />
            </View>
          </View>
        </View>
      </Group>
      <Group title="启动与阅读">
        <Row first title="打开应用时显示">
          <Pick label="打开应用时显示" items={STARTS} value={startScreen()} onChange={(v) => setStartScreen(v as Screen | typeof LAST)} />
        </Row>
        <Row title="小说字号" hint="14 到 30，读小说时也能调">
          <View class="flex-row items-center gap-1">
            <TextButton label="A−" disabled={fontSize() <= 14} onPress={() => resizeText(-1)} />
            <Text class="text-[13px] text-foreground tabular-nums text-center" style={{ width: 40 }}>{String(fontSize())}</Text>
            <TextButton label="A+" disabled={fontSize() >= 30} onPress={() => resizeText(1)} />
          </View>
        </Row>
      </Group>
    </>
  );
}

// Playing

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

function Playing() {
  const spoken = () => SUBTITLES.find((s) => s.value && s.value.slice(0, 2) === player.subtitle().slice(0, 2))?.value ?? "";
  return (
    <>
      <Group title="连续观看">
        <PrefRow first title="自动播放下一集" hint="剧集和短视频放完后接着放下一个" of={prefs.autoNext} />
        <PrefRow title="从上次的位置继续" hint="关掉后每次都从头播放，历史仍会记录" of={prefs.resume} />
        <PrefRow title="提前加载下一个" hint="切换更快，会多用一点流量" of={prefs.loadAhead} />
        <PrefRow title="抖音和 TikTok 打开就播放" hint="像手机上那样直接看推荐，关掉后先显示封面列表" of={prefs.playFirst} />
        <PrefRow title="循环播放短视频" hint="放完后重放这一个，不放下一个" of={prefs.loopOne} />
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

// The look of the player

/** The marks of the controls' parts in the preview; the others are words there. */
const MARKS: Partial<Record<prefs.BarPart, IconName>> = { danmaku: "danmaku", loop: "loop", frames: "frame-next", shot: "camera", timer: "timer", download: "download", pip: "pip", tune: "filter", full: "fullscreen" };
const SHORT: Partial<Record<prefs.BarPart, string>> = { source: "片源", subtitle: "字幕", rate: "倍速", fit: "画面" };

function PlayerPage() {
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

// Accounts

const STATES = { checking: "正在确认", valid: "已登录", expired: "已过期", unknown: "已登录" } as const;

function AccountRow(p: { platform: string; first?: boolean }) {
  const { platform } = p;
  const account = () => accountOf(platform);
  const expired = () => account()?.state === "expired";
  const line = () => {
    const a = account();
    if (!a) return `登录后有：${SIGN_INS[platform]!.gives}`;
    if (a.state === "expired") return "平台不再认可这次登录，重新登录后就能恢复。";
    if (a.state === "unknown") return `登录信息还在，暂时查不到资料：${a.why}`;
    return a.note || SIGN_INS[platform]!.gives;
  };
  return (
    <View class={`flex-row items-center ${p.first ? "" : "border-t border-border"}`} style={{ minHeight: 76, paddingVertical: 16, gap: 16 }}>
      <View style={{ width: 44, height: 44 }}>
        {account()?.avatar ? (
          <>
            <Image src={account()!.avatar} style={{ width: 44, height: 44, borderRadius: 22, objectFit: "cover" }} />
            <View class="bg-background items-center justify-center" style={{ position: "absolute", right: -6, bottom: -6, width: 24, height: 24, borderRadius: 12 }}><Logo platform={platform} size={16} /></View>
          </>
        ) : (
          <View class="bg-muted items-center justify-center" style={{ width: 44, height: 44, borderRadius: 22 }}><Logo platform={platform} size={26} /></View>
        )}
      </View>
      <View class="flex-1" style={{ gap: 4 }}>
        <View class="flex-row items-center" style={{ gap: 8 }}>
          <Text class="text-[14px] font-semibold text-foreground line-clamp-1" style={{ flexShrink: 1 }}>{account()?.name || PLATFORM_NAMES[platform]!}</Text>
          {account() ? <Text class={`text-[12px] ${expired() ? "text-destructive" : "text-primary"} font-semibold`} style={{ flexShrink: 0 }}>{STATES[account()!.state]}</Text> : null}
        </View>
        <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{line()}</Text>
      </View>
      <View class="flex-row items-center" style={{ gap: 8, flexShrink: 0 }}>
        {account()?.state === "checking" ? <Spinner /> : null}
        {account()?.state === "unknown" ? <TextButton label="再查一次" onPress={() => void checkAccount(platform)} /> : null}
        {account() ? <Sure label="退出登录" confirm="确认退出" onPress={() => void signOut(platform)} /> : null}
        {!account() || expired() ? <Login platform={platform} again={expired()} /> : null}
      </View>
    </View>
  );
}

function Login(p: { platform: string; again: boolean }) {
  return (
    <Button
      accessibilityLabel={`登录${PLATFORM_NAMES[p.platform]}`}
      onPress={() => void signIn(p.platform)}
      class="items-center justify-center rounded-full transition duration-150 hover:opacity-90 active:scale-95 focus-visible:ring-2 focus-visible:ring-ring"
      style={{ ...beam(), height: 32, paddingHorizontal: 16 }}
    >
      <Text class="text-[13px] font-medium text-primary-foreground">{p.again ? "重新登录" : "登录"}</Text>
    </Button>
  );
}

const WITHOUT: [string, string][] = [
  ["youtube", "Google 不允许在应用内的网页里登录，所以这里只看公开视频。"],
  ["renren", "还没有接入登录，只能看不登录就开放的剧集。"],
  ["ximalaya", "还没有接入登录，只能听免费的节目和试听。"],
];

function Accounts() {
  return (
    <>
      <Group>{Object.keys(SIGN_INS).map((platform, i) => <AccountRow first={i === 0} platform={platform} />)}</Group>
      <Group title="不能登录的平台">
        {WITHOUT.map(([platform, why], i) => (
          <View class={`flex-row items-center ${i === 0 ? "" : "border-t border-border"}`} style={{ minHeight: 60, paddingVertical: 12, gap: 16 }}>
            <View style={{ width: 44, alignItems: "center" }}><Logo platform={platform} size={28} /></View>
            <View class="flex-1" style={{ gap: 4 }}>
              <Text class="text-[14px] text-foreground">{PLATFORM_NAMES[platform]!}</Text>
              <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{why}</Text>
            </View>
          </View>
        ))}
      </Group>
      <Text class="text-[12px] text-foreground opacity-75 text-center" style={{ lineHeight: 18 }}>
        密码只在平台自己的网页里输入。登录信息存在这台电脑上，只发给对应的平台，备份里也没有。
      </Text>
    </>
  );
}

// Network

/** The least that shows each platform answers. */
const TESTS: [string, () => Promise<unknown>][] = [
  ...["douyin", "bilibili", "renren", "hongguo", "youtube", "tiktok"].map((p): [string, () => Promise<unknown>] => [p, () => api.feed(p, "", "", "")]),
  ["fanqie", () => api.books("", "", 1)],
  ["bangumi", () => api.feed("bangumi", "1", "", "")],
  ["ximalaya", () => api.audioCategories("ximalaya")],
  ["podcast", () => api.albums("podcast", "", "", 1)],
];

function Network() {
  const proxy = signal(told(() => api.getSetting("overseas_proxy"), ""));
  const found = signal<Record<string, { text: string; ok: boolean }>>({});
  const testing = signal(false);

  async function check() {
    testing.set(true);
    found.set({});
    await Promise.all(
      TESTS.map(async ([platform, ask]) => {
        const from = Date.now();
        let said: { text: string; ok: boolean };
        try {
          await ask();
          said = { ok: true, text: `连得上，${((Date.now() - from) / 1000).toFixed(1)} 秒` };
        } catch (e) {
          said = { ok: false, text: message(e) };
        }
        found.update((f) => ({ ...f, [platform]: said }));
      }),
    );
    testing.set(false);
  }

  const lanStatus = signal(told(() => api.lanWebStatus(), { running: false, port: 18999, url: "", has_pin: false, qr_svg: "" }));
  const lanPort = signal(saved("lan_web_port") || String(lanStatus().port || 18999));
  const lanPin = signal(saved("lan_web_pin") || "");
  const lanBusy = signal(false);
  const tunStatus = signal(
    told(() => api.tunnelStatus(), {
      running: false,
      provider: "",
      url: "",
      qr_svg: "",
      has_cloudflared: false,
      has_tailscale: false,
      note: "",
    }),
  );
  const tunBusy = signal(false);

  async function startTunnel(provider: "cloudflared" | "tailscale") {
    tunBusy.set(true);
    try {
      if (!lanStatus().running) {
        const portNum = Math.max(1024, Math.min(65535, Number.parseInt(lanPort().trim(), 10) || 18999));
        lanStatus.set(await api.lanWebStart(portNum, lanPin().trim()));
      }
      const st = await api.tunnelStart(provider);
      tunStatus.set(st);
      say(`公网安全隧道已开启：${st.url}`);
    } catch (e) {
      say(message(e));
    } finally {
      tunBusy.set(false);
    }
  }

  function stopTunnel() {
    tunStatus.set(api.tunnelStop());
    say("公网隧道已停止");
  }

  async function toggleLanWeb() {
    lanBusy.set(true);
    try {
      if (lanStatus().running) {
        lanStatus.set(api.lanWebStop());
        say("局域网 Web 服务已停止");
      } else {
        const portNum = Math.max(1024, Math.min(65535, Number.parseInt(lanPort().trim(), 10) || 18999));
        save("lan_web_port", String(portNum));
        save("lan_web_pin", lanPin().trim());
        const st = await api.lanWebStart(portNum, lanPin().trim());
        lanStatus.set(st);
        say(`局域网 Web 已启动：${st.url}`);
      }
    } catch (e) {
      say(message(e));
    } finally {
      lanBusy.set(false);
    }
  }

  return (
    <>
      <Group title="局域网 Web 访问">
        <View style={{ paddingTop: 4, paddingBottom: 16, gap: 12 }}>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            开启后，同一局域网的手机、iPad、电视或电脑浏览器打开下方地址即可直接搜番、换源、播 BT/本地视频（流媒体由本机代理，无需客户端）。
          </Text>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="端口" placeholder="端口（默认 18999）" value={lanPort()} onChange={(e) => lanPort.set(e.value)} />
            <Input class={FIELD} accessibilityLabel="访问 PIN 码" placeholder="可选 PIN 码（留空免密）" value={lanPin()} onChange={(e) => lanPin.set(e.value)} />
            <TextButton
              kind={lanStatus().running ? undefined : "primary"}
              label={lanBusy() ? "请稍等" : lanStatus().running ? "停止服务" : "开启服务"}
              disabled={lanBusy()}
              onPress={() => void toggleLanWeb()}
            />
          </View>
          {() =>
            lanStatus().running ? (
              <View class="flex-row items-center" style={{ gap: 8 }}>
                <Text class="flex-1 text-[13px] font-medium text-primary">{`${lanStatus().url}${lanStatus().has_pin ? "（已启用 PIN 保护）" : ""}`}</Text>
                <TextButton label="复制地址" onPress={() => void Clipboard.writeText(lanStatus().url).then(() => say("局域网地址已复制"))} />
                <TextButton label="在浏览器打开" onPress={() => void openUrl(lanStatus().url)} />
              </View>
            ) : null
          }
        </View>
      </Group>
      <Group title="出门公网安全穿透（Cloudflare Tunnel / Tailscale）">
        <View style={{ paddingTop: 4, paddingBottom: 16, gap: 10 }}>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            出门在外也能用手机浏览器安全连接家里电脑的 4K 本地片库、BT 缓存、AI 生词本与一起看房间。开启前建议在上方设置 PIN 码。
          </Text>
          <View class="flex-row flex-wrap items-center" style={{ gap: 8 }}>
            {tunStatus().running ? (
              <TextButton kind="danger" label="停止公网隧道" onPress={stopTunnel} />
            ) : (
              <>
                <TextButton kind="primary" label={tunBusy() ? "正在建立隧道…" : "Cloudflare HTTPS 隧道"} disabled={tunBusy()} onPress={() => void startTunnel("cloudflared")} />
                <TextButton label="Tailscale 组网地址" disabled={tunBusy()} onPress={() => void startTunnel("tailscale")} />
              </>
            )}
          </View>
          <Text class="text-[12px] text-muted-foreground">{tunStatus().note}</Text>
          {tunStatus().running ? (
            <View class="flex-row items-center" style={{ gap: 8 }}>
              <Text class="flex-1 text-[13px] font-medium text-primary" style={{ userSelect: "text" }}>{tunStatus().url}</Text>
              <TextButton label="复制公网链接" onPress={() => void Clipboard.writeText(tunStatus().url).then(() => say("公网链接已复制"))} />
              <TextButton label="打开" onPress={() => void openUrl(tunStatus().url)} />
            </View>
          ) : null}
        </View>
      </Group>
      <Group title="海外代理">
        <View style={{ paddingTop: 4, paddingBottom: 16, gap: 12 }}>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            只用于 YouTube 和 TikTok，国内平台始终直连。留空表示不使用。
          </Text>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="海外代理地址" placeholder="http://127.0.0.1:7890" value={proxy()} onChange={(e) => proxy.set(e.value)} />
            <TextButton label="保存" onPress={() => attempt(() => api.setProxy(proxy().trim()), proxy().trim() ? "代理已保存" : "已停用代理")} />
          </View>
        </View>
      </Group>
      <Group title="连接测试">
        {TESTS.map(([platform], i) => (
          <View class={`flex-row items-center ${i === 0 ? "" : "border-t border-border"}`} style={{ minHeight: 48, paddingVertical: 8, gap: 12 }}>
            <Logo platform={platform} size={24} />
            <Text class="text-[14px] text-foreground" style={{ width: 96 }}>{PLATFORM_NAMES[platform]!}</Text>
            <Text class={`flex-1 text-[12px] text-right ${found()[platform]?.ok ? "text-primary" : found()[platform] ? "text-destructive" : "text-muted-foreground"}`} style={{ lineHeight: 18 }}>
              {found()[platform]?.text ?? (testing() ? "正在连接" : "还没有测试")}
            </Text>
          </View>
        ))}
        <View class="flex-row justify-center border-t border-border" style={{ paddingVertical: 16 }}>
          <TextButton kind="primary" label={testing() ? "正在测试" : "测试连接"} disabled={testing()} onPress={() => void check()} />
        </View>
      </Group>
    </>
  );
}

// Storage

const NOWHERE = { data_path: "", download_dir: "" };
const BACKUP = [{ name: "FluxPlay 备份", extensions: ["json"] }];

async function backUp() {
  try {
    const file = await FileDialog.saveFile({ title: "导出备份", fileName: `FluxPlay 备份 ${new Date().toISOString().slice(0, 10)}.json`, filters: BACKUP });
    if (!file) return;
    api.exportData(file);
    say("备份已导出");
  } catch (e) {
    say(message(e));
  }
}

async function takeBack() {
  try {
    const file = await FileDialog.openFile({ title: "导入备份", filters: BACKUP });
    if (!file) return;
    const [seen, kept] = api.importData(file);
    loadHistory();
    loadFavorites();
    restoreSettings();
    say(`已导入：新增 ${seen} 条历史、${kept} 个收藏`);
  } catch (e) {
    say(message(e));
  }
}

function Storage() {
  loadDownloads();
  const where = signal(told(() => api.paths(), NOWHERE));
  const kept = () => downloads().filter((d) => d.status === "completed");
  const size = () => kept().reduce((sum, d) => sum + d.downloaded_bytes, 0);
  const cStats = signal(told(() => api.cacheStats(), { total_bytes: 0, total_files: 0, categories: [] }));
  const diags = signal<{ name: string; ok: boolean; detail: string }[]>([]);
  const diagBusy = signal(false);

  function refreshCache() {
    cStats.set(told(() => api.cacheStats(), { total_bytes: 0, total_files: 0, categories: [] }));
  }

  function cleanLru(maxMb: number) {
    try {
      const r = api.clearCacheLru(maxMb);
      refreshCache();
      say(`已释放 ${bytes(r.freed_bytes)}（清理 ${r.removed_files} 个临时缓存文件）`);
    } catch (e) {
      say(message(e));
    }
  }

  async function runDiag() {
    diagBusy.set(true);
    try {
      diags.set(await api.runDiagnostics());
    } catch (e) {
      say(message(e));
    } finally {
      diagBusy.set(false);
    }
  }

  async function move() {
    try {
      const dir = await FileDialog.openFolder({ title: "选择下载文件夹", directory: where().download_dir });
      if (!dir) return;
      api.setDownloadDir(dir);
      where.set(api.paths());
      say("以后的下载会存到这里");
    } catch (e) {
      say(message(e));
    }
  }

  return (
    <>
      <Group title="下载">
        <Row first title="已下载的视频" hint={kept().length > 0 ? `${kept().length} 个，共 ${bytes(size())}` : "还没有下载"}>
          <TextButton label="管理" onPress={() => go("downloads")} />
        </Row>
        <Row title="下载文件夹" hint={where().download_dir}>
          <View class="flex-row" style={{ gap: 8 }}>
            <TextButton label="更改" onPress={() => void move()} />
            <TextButton icon="folder" label="打开" onPress={() => openPath(where().download_dir).catch((e) => say(message(e)))} />
          </View>
        </Row>
      </Group>
      <Group title="记录">
        <PrefRow first title="记录观看历史" hint="关掉后不再记新的，也不会记住新看的内容看到哪里" of={prefs.keepHistory} />
        <Row title="观看历史" hint={`${history().length} 条。清空后，上次看到的位置也会丢失`}>
          <Sure icon="trash" label="清空历史" confirm="确认清空" disabled={history().length === 0} onPress={clearHistory} />
        </Row>
        <Row title="搜索记录" hint="每个平台最近搜过的词">
          <Sure icon="trash" label="清除搜索记录" confirm="确认清除" onPress={() => (forgetAllSearches(), say("搜索记录已清除"))} />
        </Row>
        <Row title="收藏" hint={`${favorites().length} 个`}>
          <TextButton label="查看" onPress={() => go("favorites")} />
        </Row>
      </Group>
      <Group title="多端云同步（WebDAV / GitHub Gist）">
        <View style={{ paddingTop: 4, paddingBottom: 16, gap: 10 }}>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            把片源规则、AI 生词本、学习打卡与追番进度加密同步到个人 WebDAV（坚果云 / Alist / NAS）或私有 GitHub Gist。
          </Text>
          <View class="flex-row" style={{ gap: 6 }}>
            <TextButton kind={cloudSync.syncKind() === "webdav" ? "primary" : undefined} label="WebDAV" onPress={() => cloudSync.syncKind.set("webdav")} />
            <TextButton kind={cloudSync.syncKind() === "gist" ? "primary" : undefined} label="GitHub Gist" onPress={() => cloudSync.syncKind.set("gist")} />
          </View>
          <View class="flex-row items-center gap-2">
            <Input
              class={FIELD}
              accessibilityLabel="同步地址"
              placeholder={cloudSync.syncKind() === "webdav" ? "WebDAV 目录地址（如 https://dav.jianguoyun.com/dav/FluxPlay）" : "私有 Gist ID（或完整 Gist 链接）"}
              value={cloudSync.syncUrl()}
              onChange={(e) => cloudSync.syncUrl.set(e.value)}
            />
          </View>
          <View class="flex-row items-center gap-2">
            {cloudSync.syncKind() === "webdav" ? (
              <Input class={FIELD} accessibilityLabel="WebDAV 用户名" placeholder="用户名" value={cloudSync.syncUser()} onChange={(e) => cloudSync.syncUser.set(e.value)} />
            ) : null}
            <Input
              class={FIELD}
              accessibilityLabel="密码或 Token"
              placeholder={cloudSync.syncKind() === "webdav" ? "应用密码" : "GitHub Personal Access Token (gist 权限)"}
              value={cloudSync.syncSecret()}
              onChange={(e) => cloudSync.syncSecret.set(e.value)}
            />
            <TextButton label="保存" onPress={() => cloudSync.saveSyncConfig(cloudSync.syncKind(), cloudSync.syncUrl(), cloudSync.syncUser(), cloudSync.syncSecret())} />
          </View>
          <View class="flex-row items-center" style={{ gap: 8 }}>
            <TextButton kind="primary" label={cloudSync.syncBusy() ? "同步中…" : "上传到云端"} disabled={cloudSync.syncBusy()} onPress={() => void cloudSync.pushCloudSync()} />
            <TextButton label="从云端合并恢复" disabled={cloudSync.syncBusy()} onPress={() => void cloudSync.pullCloudSync()} />
            {cloudSync.lastSyncAt() ? <Text class="text-[11px] text-muted-foreground">{`上次同步：${cloudSync.lastSyncAt()}`}</Text> : null}
          </View>
        </View>
      </Group>
      <Group title="磁盘缓存与 LRU 回收">
        <Row first title="缓存与媒体总占用" hint={`${cStats().total_files} 个文件，共 ${bytes(cStats().total_bytes)}`}>
          <View class="flex-row" style={{ gap: 8 }}>
            <TextButton label="刷新" onPress={refreshCache} />
            <TextButton label="保留最近 2GB" onPress={() => cleanLru(2048)} />
            <TextButton label="清空临时缓存" onPress={() => cleanLru(0)} />
          </View>
        </Row>
        {cStats().categories.map((c) => (
          <Row title={c.name} hint={`${c.files} 个文件 · ${bytes(c.bytes)}`}>
            <TextButton label="打开目录" onPress={() => openPath(c.path).catch(() => {})} />
          </Row>
        ))}
      </Group>
      <Group title="跨平台追番同步（AniList / MAL / Simkl）">
        <View style={{ paddingTop: 4, paddingBottom: 16, gap: 10 }}>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            单集观看进度超过 85% 时，自动将集数同步到已配置的 AniList / MyAnimeList / Simkl 追番列表。
          </Text>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="AniList Token" placeholder="AniList OAuth Token" value={tracker.anilistToken()} onChange={(e) => tracker.anilistToken.set(e.value)} />
            <Input class={FIELD} accessibilityLabel="Simkl Token" placeholder="Simkl OAuth Token" value={tracker.simklToken()} onChange={(e) => tracker.simklToken.set(e.value)} />
          </View>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="MAL Token" placeholder="MyAnimeList OAuth Token (可选)" value={tracker.malToken()} onChange={(e) => tracker.malToken.set(e.value)} />
            <Toggle label="自动同步" on={tracker.trackerAutoSync()} onChange={(v) => tracker.trackerAutoSync.set(v)} />
            <Text class="text-[12px] text-muted-foreground">自动同步</Text>
            <TextButton kind="primary" label="保存" onPress={() => tracker.saveTrackerConfig(tracker.anilistToken(), tracker.malToken(), tracker.simklToken(), tracker.trackerAutoSync())} />
          </View>
          {tracker.lastSyncNote() ? <Text class="text-[11px] text-muted-foreground">{`最近同步：${tracker.lastSyncNote()}`}</Text> : null}
        </View>
      </Group>
      <Group title="系统诊断中心">
        <Row first title="一键环境体检" hint="检测 FFmpeg 媒体引擎、局域网 PWA、AI Key、存储权限与第三方规则状态">
          <TextButton kind="primary" label={diagBusy() ? "检测中…" : "开始体检"} disabled={diagBusy()} onPress={() => void runDiag()} />
        </Row>
        {diags().map((d) => (
          <Row title={`${d.ok ? "✓" : "✕"} ${d.name}`} hint={d.detail} />
        ))}
      </Group>
      <Group title="备份">
        <Row first title="导出和导入" hint="包含历史、收藏、设置和片源地址（地址里的密码也在内），不含账号登录。导入会补上缺少的记录，并换成备份里的设置">
          <View class="flex-row" style={{ gap: 8 }}>
            <TextButton label="导入" onPress={() => void takeBack()} />
            <TextButton label="导出" onPress={() => void backUp()} />
          </View>
        </Row>
      </Group>
    </>
  );
}

// About

function About() {
  const where = told(() => api.paths(), NOWHERE);
  const repo = signal(saved("update_repo") || "");
  const checking = signal(false);
  const info = signal<{ has_update: boolean; current: string; latest: string; name: string; url: string; notes: string } | null>(null);

  async function checkNow() {
    const r = repo().trim();
    if (!r) return say("请先填写 GitHub 仓库（如 owner/fluxplay）");
    save("update_repo", r);
    checking.set(true);
    try {
      const res = await api.checkUpdate(r, appInfo().version ?? "0.2.0");
      info.set(res);
      say(res.has_update ? `发现新版本 v${res.latest}` : `当前已是最新版本 (v${res.current})`);
    } catch (e) {
      say(`检查更新失败：${message(e)}`);
    } finally {
      checking.set(false);
    }
  }

  return (
    <>
      <View class="items-center" style={{ ...glass("panel"), borderRadius: 24, padding: 32, gap: 8 }}>
        <Image src={appIcon} style={{ width: 72, height: 72, marginBottom: 8 }} />
        <Text class="text-[20px] font-bold text-foreground">FluxPlay</Text>
        <Text class="text-[13px] text-muted-foreground">{`版本 ${appInfo().version ?? "0.2.0"}`}</Text>
      </View>
      <Group title="软件更新（GitHub Releases）">
        <View style={{ paddingTop: 4, paddingBottom: 16, gap: 10 }}>
          <View class="flex-row items-center" style={{ gap: 8 }}>
            <Input class={FIELD} accessibilityLabel="GitHub 仓库" placeholder="owner/fluxplay" value={repo()} onChange={(e) => repo.set(e.value)} onSubmit={() => void checkNow()} />
            <TextButton kind="primary" label={checking() ? "检查中…" : "检查更新"} disabled={checking()} onPress={() => void checkNow()} />
          </View>
          {info() ? (
            <View class="bg-muted rounded-xl" style={{ padding: 12, gap: 6 }}>
              <View class="flex-row items-center justify-between">
                <Text class="text-[13px] font-semibold text-foreground">
                  {info()!.has_update ? `新版本可用：${info()!.name} (v${info()!.latest})` : `已是最新版本 (v${info()!.current})`}
                </Text>
                {info()!.url ? <TextButton label="前往下载" onPress={() => void openUrl(info()!.url)} /> : null}
              </View>
              {info()!.notes ? <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{info()!.notes}</Text> : null}
            </View>
          ) : null}
        </View>
      </Group>
      <Group>
        <Row first title="数据文件" hint={where.data_path}>
          <TextButton icon="folder" label="打开所在文件夹" onPress={() => openPath(where.data_path.replace(/[\\/][^\\/]*$/, "")).catch((e) => say(message(e)))} />
        </Row>
        <Row title="动漫数据" hint="番剧资料来自番组计划。各番在哪些网站有正版，来自 bangumi-data（CC BY 4.0）">
          <TextButton icon="globe" label="bangumi-data" onPress={() => void openUrl("https://github.com/bangumi-data/bangumi-data")} />
        </Row>
        <Row title="恢复默认设置" hint="外观、侧栏、播放、弹幕和字号回到最初的样子。账号、代理、片源、下载文件夹和记录都不变">
          <Sure
            label="恢复默认"
            confirm="确认恢复"
            onPress={() => {
              resetSettings();
              say("已恢复默认设置");
            }}
          />
        </Row>
      </Group>
      <Group title="安全声明、免责声明与开源协议">
        <View style={{ paddingTop: 6, paddingBottom: 16, gap: 10 }}>
          <Text class="text-[12px] font-semibold text-foreground">🔒 隐私与本地优先安全声明</Text>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            FluxPlay 无任何后台遥测或广告追踪。账号 Cookie、AI Key、同步 Token、观看历史与生词卡仅保存在本机。摄像头手势与多人防偷窥 100% 离线端侧运行，绝不录制、缓存或上传任何画面。开启局域网或公网隧道时，请务必设置强 PIN 码保护。
          </Text>
          <Text class="text-[12px] font-semibold text-foreground">⚖️ 内容免责声明</Text>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            本软件为中立的本地媒体播放与外语学习工具，本身不提供、不存储任何受版权保护的影视或磁力内容。所有第三方规则、脚本与网盘源均由用户自行配置，请严格遵守当地版权法律法规并支持正版。
          </Text>
          <Text class="text-[12px] font-semibold text-foreground">📄 开源许可证与第三方致谢</Text>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            本项目基于 MIT License 开源。核心依赖及协议：nsh / Tokio / Axum / Serde / QuickJS / Capacitor (MIT/Apache-2.0)、librqbit / hls.js / MediaPipe (Apache-2.0)、bangumi-data (CC BY 4.0)；外部可选调用 FFmpeg (LGPL/GPL)、cloudflared、Tailscale。详情见仓库根目录 LICENSE、SECURITY.md、DISCLAIMER.md 与 THIRD_PARTY_NOTICES.md。
          </Text>
        </View>
      </Group>
    </>
  );
}

// Keys

function Keys() {
  return (
    <Group>
      {keyList().map(([key, does], i) => (
        <View class={`flex-row items-center ${i === 0 ? "" : "border-t border-border"}`} style={{ minHeight: 40, gap: 16 }}>
          <Text class="flex-1 text-[13px] text-foreground">{does}</Text>
          <View class="rounded-lg bg-muted border border-border" style={{ paddingHorizontal: 12, paddingVertical: 4 }}>
            <Text class="text-[12px] font-semibold text-foreground">{key}</Text>
          </View>
        </View>
      ))}
    </Group>
  );
}

// Not a component: under `nsh run` one's body runs once, and the page would never change.
/** The same sources as in 我的片源 and beside every anime. */
function AnimeSourcesPage() {
  void loadRules();
  const danmuApi = signal(saved("danmaku_api") || "");
  const bgmToken = signal(saved("bangumi_token") || "");
  const rdToken = signal(told(() => api.getSetting("debrid_rd_token") ?? "", ""));
  const tbToken = signal(told(() => api.getSetting("debrid_tb_token") ?? "", ""));
  const dbgUrl = signal("");
  const dbgExpr = signal("");
  const dbgOut = signal<string[]>([]);
  const dbgBusy = signal(false);

  async function runDebug() {
    if (!dbgUrl().trim()) return;
    dbgBusy.set(true);
    try {
      dbgOut.set(await api.ruleDebug(dbgUrl().trim(), dbgExpr().trim()));
    } catch (e) {
      dbgOut.set([`错误：${message(e)}`]);
    } finally {
      dbgBusy.set(false);
    }
  }

  return (
    <>
      <Group title="追番增强（弹幕源 & Bangumi 同步）">
        <View style={{ paddingTop: 4, paddingBottom: 16, gap: 12 }}>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            当 B 站无弹幕时自动回退到弹弹play 兼容接口；绑定 Bangumi Personal Access Token 后看满 85% 自动同步已看进度（点格子）。
          </Text>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="弹幕接口地址" placeholder="弹弹play 兼容弹幕源地址（如 https://api.dandanplay.net）" value={danmuApi()} onChange={(e) => danmuApi.set(e.value)} />
            <TextButton label="保存" onPress={() => (save("danmaku_api", danmuApi().trim()), say(danmuApi().trim() ? "弹幕接口已保存" : "已恢复默认弹幕"))} />
          </View>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="Bangumi Token" placeholder="Bangumi Access Token（next.bgm.tv/demo/access-token 获取）" value={bgmToken()} onChange={(e) => bgmToken.set(e.value)} />
            <TextButton label="保存" onPress={() => (save("bangumi_token", bgmToken().trim()), say(bgmToken().trim() ? "Bangumi 同步已启用" : "已关闭 Bangumi 同步"))} />
          </View>
        </View>
      </Group>
      <Group title="Debrid 云端秒播加速（可选）">
        <View style={{ paddingTop: 4, paddingBottom: 16, gap: 12 }}>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            配置 Real-Debrid 或 TorBox 密钥后，磁力源将优先转为云端高速直链秒播；未命中时自动无缝回退内置本地 BT 引擎。
          </Text>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="Real-Debrid Token" placeholder="Real-Debrid API Token（留空不用）" value={rdToken()} onChange={(e) => rdToken.set(e.value)} />
            <TextButton label="保存" onPress={() => attempt(() => api.setSetting("debrid_rd_token", rdToken().trim()), rdToken().trim() ? "Real-Debrid 已启用" : "已停用 Real-Debrid")} />
          </View>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="TorBox Key" placeholder="TorBox API Key（留空不用）" value={tbToken()} onChange={(e) => tbToken.set(e.value)} />
            <TextButton label="保存" onPress={() => attempt(() => api.setSetting("debrid_tb_token", tbToken().trim()), tbToken().trim() ? "TorBox 已启用" : "已停用 TorBox")} />
          </View>
        </View>
      </Group>
      <Group title="内置规则调试器">
        <View style={{ paddingTop: 4, paddingBottom: 16, gap: 10 }}>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            输入任意网页/接口地址和提取表达式（css: / xpath: / json: / regex:），实时预览提取结果，方便调试或修复片源规则。
          </Text>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="测试网址" placeholder="https://example.com/search?wd=..." value={dbgUrl()} onChange={(e) => dbgUrl.set(e.value)} />
            <Input class={FIELD} accessibilityLabel="提取表达式" placeholder="css:a@href / xpath://a / json:$.data[*] / regex:..." value={dbgExpr()} onChange={(e) => dbgExpr.set(e.value)} />
            <TextButton kind="primary" label={dbgBusy() ? "测试中" : "测试提取"} disabled={dbgBusy() || !dbgUrl().trim()} onPress={() => void runDebug()} />
          </View>
          {() =>
            dbgOut().length > 0 ? (
              <View class="bg-muted rounded-xl" style={{ padding: 10, gap: 4 }}>
                {dbgOut().slice(0, 8).map((line) => (
                  <Text class="text-[12px] text-foreground line-clamp-2">{line}</Text>
                ))}
              </View>
            ) : null
          }
        </View>
      </Group>
      <Group title="正版网站">
        <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18, paddingBottom: 4 }}>添加后会出现在每部动漫的片源里，在应用内打开它的搜索。能不能看以各网站的规定为准。</Text>
        <SiteChoices />
      </Group>
      <Group title="自己添加">
        <View style={{ paddingTop: 4, paddingBottom: 16 }}><RuleAdder /></View>
      </Group>
      {() => rules().length > 0 ? (
        <Group title={`已添加的片源 ${rules().length}`}>
          <RuleActions note="追番和搜索会一起找启用的片源" />
          <List style={{ height: Math.min(8, rules().length) * 57, marginVertical: 8 }} each={rules()} keyExtractor={(r) => r.name} estimatedItemSize={56}>
            {(r) => <View>{() => <RuleRow of={r()} />}</View>}
          </List>
          <View class="flex-row justify-end border-t border-border" style={{ paddingVertical: 12 }}>
            <Sure label="全部移除" confirm="确定移除" onPress={() => void removeAllRules()} />
          </View>
        </Group>
      ) : null}
    </>
  );
}

function UserGuide() {
  const steps: { title: string; desc: string; action?: string; onAction?: () => void }[] = [
    {
      title: "1. 三分钟快速上手（找不到入口按 Cmd+K）",
      desc: "任意页面按 Cmd+K（Windows 为 Ctrl+K）即可搜索跳转全部功能、片单与生词；看视频时侧栏与红绿灯会自动隐藏，鼠标移到屏幕最左边缘或左上角即可浮现。侧栏觉得图标太多，可去「通用 → 侧栏」按需关闭不用的模块。",
      action: "去精简侧栏",
      onAction: () => page.set("general"),
    },
    {
      title: "2. 免费追番与第三方片源",
      desc: "左侧「追番」看每日新番表；去「动漫片源」可一键导入 Kazumi / Animeko / Stremio / MacCMS / RSS 磁力 / JS 脚本 / Alist 网盘，内置 BT 边下边播、AniSkip 自动跳片头、弹幕高能波形图、防剧透护盾、AI 陪看搭子与电影台词长图拼接。",
      action: "去管理片源",
      onAction: () => page.set("sources"),
    },
    {
      title: "3. 手机 / 平板 / 电视随身影院 & 一起看",
      desc: "在「网络」开启局域网 Web 访问（建议设 PIN 码），手机浏览器打开地址即可无缝追番、DLNA 投屏、双屏遥控+查词、建 Watch Party 一起看房间；出门在外点「Cloudflare HTTPS 隧道」或「Tailscale」即可 5G 远程连家里电脑。",
      action: "去开随身影院",
      onAction: () => page.set("network"),
    },
    {
      title: "4. AI 外语学习闭环（看番学日/英/韩语）",
      desc: "在「通用」配置 DeepSeek / Gemini / OpenAI 或本地 Ollama Key（离线朗读免费免 Key）。播片时点右下角「AI 学」可逐句拆解语法并一键截画面+原声挖闪卡，支持 Whisper 生肉出字幕、AI 视频总结、口语情景陪练、猜番挑战、28 天热力图、成就徽章与 Obsidian 导出。",
      action: "打开学习中心",
      onAction: () => go("study"),
    },
    {
      title: "5. 办公隐身与一键老板键",
      desc: "Cmd+Shift+W 瞬间切换 4 套逼真工作伪装界面；Cmd+Shift+O 开启办公隐身（隐藏 Dock / 防会议共享屏幕录屏 / 无痕 / 限音 25%）；Cmd+Shift+T 鼠标穿透。支持会议软件自动隐身、耳机断开静音与 100% 离线摄像头防偷窥手势。",
      action: "去配隐私选项",
      onAction: () => page.set("general"),
    },
    {
      title: "6. 壁纸工坊（WaifuX 风格）& 娱乐广场",
      desc: "「壁纸工坊」支持 Wallhaven 4K/8K、Bing 每日 4K 直连与 Konachan，支持分辨率/比例/色系筛选、多显示器分别设壁纸、定时轮换与动态视频壁纸。「娱乐广场」集合 30,000+ 全球电台、Navidrome 私人音乐服、全网热榜 & RSS、AI 跑团、2048/扫雷与 EPUB/TXT 电子书；「本地视频」支持海报墙刮削与漫画阅读。",
      action: "去逛壁纸工坊",
      onAction: () => go("wallpaper"),
    },
    {
      title: "7. 环境体检与常见问题",
      desc: "若 MKV 播放、截图、GIF 或音频切片报错，请安装 FFmpeg（macOS 运行 brew install ffmpeg）；YouTube / Wallhaven 等海外源可在「网络 → 海外代理」填写代理地址。随时可在「存储 → 系统诊断中心」一键体检并清理临时缓存。",
      action: "去一键体检",
      onAction: () => page.set("storage"),
    },
  ];

  return (
    <Group title="FluxPlay 新手使用说明（完整文档见仓库 docs/USER_GUIDE.md）">
      <View style={{ paddingTop: 6, paddingBottom: 16, gap: 12 }}>
        {steps.map((s) => (
          <View class="bg-muted rounded-2xl" style={{ padding: 14, gap: 6 }}>
            <View class="flex-row items-center justify-between" style={{ gap: 8 }}>
              <Text class="flex-1 text-[14px] font-semibold text-foreground">{s.title}</Text>
              {s.action && s.onAction ? <TextButton kind="primary" label={s.action} onPress={s.onAction} /> : null}
            </View>
            <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 19, userSelect: "text" }}>{s.desc}</Text>
          </View>
        ))}
      </View>
    </Group>
  );
}

function contentOf(at: Page) {
  switch (at) {
    case "guide":
      return <UserGuide />;
    case "general":
      return <General />;
    case "playing":
      return <Playing />;
    case "player":
      return <PlayerPage />;
    case "accounts":
      return <Accounts />;
    case "sources":
      return <AnimeSourcesPage />;
    case "network":
      return <Network />;
    case "storage":
      return <Storage />;
    case "keys":
      return <Keys />;
    case "about":
      return <About />;
  }
}

/** The pages' names beside the chosen one, together in the middle of the content's room. */
export function SettingsScreen() {
  const width = () => Math.min(900, windowSize().width - roomLeft() - roomRight());
  return (
    <View class="flex-1 items-center" style={{ paddingLeft: roomLeft(), paddingRight: roomRight() }}>
      <Header title="设置" />
      <View class="flex-row flex-1" style={{ width: width(), gap: 12, minHeight: 0 }}>
        <View style={{ paddingTop: underHeader() }}>
          <View testID="settings-pages" role="tablist" style={{ ...glass("panel"), width: 172, borderRadius: 24, padding: 8, gap: 4 }}>
            {PAGES.map((s) => (
              <Button
                accessibilityLabel={s.title}
                selected={page() === s.id}
                onPress={() => page.set(s.id)}
                class={`flex-row items-center transition duration-200 focus-visible:ring-2 focus-visible:ring-ring ${page() === s.id ? "" : "hover:bg-accent"}`}
                style={{ ...(page() === s.id ? lit() : unlit), height: 40, borderRadius: 16, paddingHorizontal: 12, gap: 12 }}
              >
                <Icon name={s.icon} size={18} tone={page() === s.id ? "accent" : "muted"} />
                <Text class={`text-[13px] ${page() === s.id ? "text-foreground font-semibold" : "text-muted-foreground"}`}>{s.title}</Text>
              </Button>
            ))}
          </View>
        </View>
        {/* Wider than its cards, so that their shadows are not cut at its edges. */}
        <Scroll
          class="flex-1"
          style={{ marginLeft: -14, marginRight: -44 }}
          contentStyle={{ paddingTop: underHeader(), paddingBottom: BOTTOM, paddingLeft: 18, paddingRight: 44 }}
        >
          <View style={{ gap: 16 }}>{() => contentOf(page())}</View>
        </Scroll>
      </View>
    </View>
  );
}
