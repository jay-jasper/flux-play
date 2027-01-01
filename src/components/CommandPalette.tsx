import { Scroll, Text, View, cleanup, keymap, signal, untracked, windowSize, type ViewRef } from "nsh";
import { Button, Input } from "nsh/base";
import { api, message } from "../bridge/engine";
import { PAGES, findSettings, openSettings, openUserGuide, titleOf } from "../screens/settings/nav";
import { SCREEN_TITLES, go, hideNow, saved, say, setAppearance, shortcutsOpen, type Screen } from "../stores/app";
import { spinBlindBox } from "../stores/blindbox";
import { homeWords } from "../stores/home";
import { chooseFiles, chooseFolder } from "../stores/local";
import { HOTKEYS, hotkeyName, toggleDisguise, toggleOfficeMode } from "../stores/office";
import * as player from "../stores/player";
import { addToPlaylist, createPlaylist, playPlaylist, playlists } from "../stores/playlists";
import * as study from "../stores/study";
import { shoot } from "../stores/tools";
import { glass, lit, unlit } from "../ui/glass";
import type { IconName } from "../ui/icons";
import { Icon } from "../ui/kit";
import { PlaceMark, RAIL_GROUPS } from "./Rail";

export const paletteOpen = signal(false);

export function togglePalette() {
  paletteOpen.update((v) => !v);
}

interface Item {
  id: string;
  /** The heading it stands under. */
  group: string;
  title: string;
  sub?: string;
  /** What else it answers to. */
  words?: string;
  icon?: IconName;
  place?: Screen;
  run: () => void;
}

/** What people may call a place, beside its name. */
const CALLED: Partial<Record<Screen, string>> = {
  douyin: "douyin dy 短视频",
  bilibili: "bilibili b站 bz",
  youtube: "youtube yt 油管",
  tiktok: "tiktok 短视频",
  renren: "renren 美剧",
  hongguo: "hongguo 短剧",
  anime: "anime bangumi 番剧 新番 放送表 动漫",
  novel: "novel fanqie 看书 小说",
  audio: "ximalaya 有声书 听书",
  podcast: "podcast 播客",
  live: "live 虎牙 斗鱼 直播间",
  local: "local 文件 海报墙 漫画",
  sources: "jellyfin emby m3u tvbox webdav 网盘 影音库",
  study: "study 生词 复习 外语 日语 英语 口语",
  wallpaper: "wallpaper 桌面 图片",
  plaza: "radio 电台 热榜 跑团 游戏 2048 扫雷 电子书",
  history: "history 看过",
  favorites: "favorites 喜欢 片单",
  downloads: "downloads 离线",
};

function places(): Item[] {
  return [...RAIL_GROUPS.flat(), "settings" as Screen].map((s) => ({
    id: `go-${s}`,
    group: "页面",
    title: SCREEN_TITLES[s],
    sub: s === "study" && study.dueCards().length > 0 ? `${study.dueCards().length} 张卡片待复习` : undefined,
    words: CALLED[s],
    place: s,
    run: () => go(s),
  }));
}

const fail = (e: unknown) => say(message(e));

function actions(): Item[] {
  const it = player.item();
  const act = (id: string, title: string, icon: IconName, run: () => void, words = "", sub?: string): Item => ({ id, group: "操作", title, icon, run, words, sub });
  return [
    ...(it
      ? [
          act("play", player.paused() ? "继续播放" : "暂停", player.paused() ? "play" : "pause", player.togglePlay, "播放"),
          act("next", "播放下一个", "next", () => player.step(1), "下一集"),
          act("favorite", player.currentIsFavorite() ? "取消收藏这个视频" : "收藏这个视频", "heart", player.favoriteCurrent, "喜欢"),
          act("shot", "截图", "camera", () => void shoot(), "画面"),
          act("download", "下载这个视频", "download", player.downloadCurrent, "离线"),
          ...(player.flows() ? [act("clean", player.clean() ? "显示播放控件" : "清屏，只看画面", player.clean() ? "eye" : "eye-off", player.toggleClean, "隐藏 控件 沉浸 纯净", "H")] : []),
          act("pip", "小窗播放", "pip", () => player.pip.set(true), "画中画"),
          ...playlists().map((l) => act(`add-${l.id}`, `加入片单：${l.name}`, "list", () => addToPlaylist(l.id, it), "收藏 列表")),
        ]
      : []),
    act("open", "打开本地视频", "file", () => void chooseFiles(), "文件", hotkeyName("mod+o")),
    act("folder", "添加视频文件夹", "folder", () => void chooseFolder(), "本地 目录"),
    act("guide", "使用说明", "help", openUserGuide, "帮助 教程 新手"),
    act("keys", "快捷键", "keyboard", () => shortcutsOpen.set(true), "键盘", hotkeyName("mod+/")),
    act("dark", "换成深色", "settings", () => setAppearance("dark"), "外观 夜间 主题"),
    act("light", "换成浅色", "settings", () => setAppearance("light"), "外观 白天 主题"),
    act("disguise", "伪装成工作界面", "lock", toggleDisguise, "老板键 隐藏", hotkeyName(HOTKEYS.disguise)),
    act("hide", "静音并收起窗口", "lock", hideNow, "老板键 隐藏 最小化", hotkeyName("mod+shift+h")),
    act("office", "办公隐私模式", "lock", toggleOfficeMode, "隐身", hotkeyName(HOTKEYS.office)),
    act(
      "lan",
      "打开手机访问",
      "phone",
      () => {
        // The address and its PIN stand there; a video that plays is not left for it.
        const told = (st: { url: string; has_pin: boolean }) => {
          if (!player.item() || player.pip()) openSettings("network", "局域网 Web 访问");
          say(`手机浏览器打开 ${st.url}${st.has_pin ? "" : "。没有设 PIN，同一网络里的人都能打开"}`);
        };
        const now = api.lanWebStatus();
        if (now.running) return told(now);
        void api.lanWebStart(Number(saved("lan_web_port")) || 18999, saved("lan_web_pin") || "").then(told).catch(fail);
      },
      "局域网 平板 电视 pwa",
    ),
    act("random", "随便看一个", "dice", () => void spinBlindBox(), "盲盒 今晚看什么 随机"),
    ...playlists().map((l) => act(`list-${l.id}`, `播放片单：${l.name}`, "list", () => playPlaylist(l), "列表", `${l.items.length} 个视频`)),
  ];
}

const settingItem = (page: (typeof PAGES)[number]["id"], title: string): Item => ({
  id: `set-${page}-${title}`,
  group: "设置",
  title,
  sub: title === titleOf(page) ? undefined : titleOf(page),
  icon: PAGES.find((p) => p.id === page)!.icon,
  run: () => openSettings(page, title),
});

const saidOf = (i: Item) => `${i.title} ${i.sub ?? ""} ${i.words ?? ""}`.toLowerCase();

/** What there is for the words, the best first in each group; without words, where one can go and the settings' pages. */
function find(text: string): Item[] {
  const words = text.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [...actions().slice(0, player.item() ? 6 : 4), ...places(), ...PAGES.map((p) => settingItem(p.id, p.title))];
  const has = (i: Item) => words.every((w) => saidOf(i).includes(w));
  const rank = (i: Item) => (i.title.toLowerCase().startsWith(words[0]!) ? 0 : words.every((w) => i.title.toLowerCase().includes(w)) ? 1 : 2);
  const best = (all: Item[]) => all.filter(has).sort((a, b) => rank(a) - rank(b));
  const pages = PAGES.filter((p) => words.every((w) => p.title.toLowerCase().includes(w))).map((p) => settingItem(p.id, p.title));
  const settings = findSettings(text).filter((e) => !pages.some((p) => p.id === `set-${e.page}-${e.title}`)).map((e) => settingItem(e.page, e.title));
  const cards = study
    .cards()
    .filter((c) => words.every((w) => `${c.word} ${c.meaning}`.toLowerCase().includes(w)))
    .slice(0, 5)
    .map((c): Item => ({ id: `word-${c.id}`, group: "生词", title: c.word, sub: c.meaning, icon: "cap", run: () => go("study") }));
  return [
    ...best(places()),
    ...best(actions()),
    ...[...pages, ...settings].slice(0, 12),
    ...cards,
    { id: "search", group: "搜索", title: `在所有平台搜 “${text.trim()}”`, icon: "search", run: () => (homeWords.set(text.trim()), go("home")) },
  ];
}

const ROW = 40;

/** Opens anything by a few letters of its name. */
export function CommandPalette() {
  const words = signal("");
  const at = signal(0);
  const list = signal<Item[]>(untracked(() => find("")));
  const views = new Map<number, ViewRef>();
  const close = () => paletteOpen.set(false);

  function look(text: string) {
    words.set(text);
    list.set(untracked(() => find(text)));
    at.set(0);
    views.get(0)?.reveal({ vertical: "end", animated: false });
  }
  function move(by: number) {
    const n = untracked(list).length;
    if (n === 0) return;
    const to = (untracked(at) + by + n) % n;
    at.set(to);
    views.get(to)?.reveal({ vertical: "nearest", animated: false });
  }
  function run(i: Item | undefined) {
    if (!i) return;
    close();
    i.run();
  }
  // While it is open these are its own: neither the field nor the player gets them.
  const free = keymap.bind({ up: () => move(-1), down: () => move(1), "ctrl+p": () => move(-1), "ctrl+n": () => move(1), pageup: () => move(-6), pagedown: () => move(6) }, { when: "always", repeat: true });
  cleanup(free);

  return (
    <View style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, alignItems: "center", paddingTop: Math.min(96, windowSize().height * 0.11), zIndex: 95 }}>
      <Button accessibilityLabel="关闭命令面板" focusable={false} onPress={close} style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, backgroundColor: "rgba(3,6,12,0.5)" }} />
      <View testID="palette" style={{ ...glass("sheet"), width: 600, borderRadius: 24, overflow: "hidden" }}>
        <View class="flex-row items-center border-b border-border" style={{ height: 56, paddingHorizontal: 20, gap: 12 }}>
          <Icon name="search" size={20} tone="muted" />
          <Input
            class="flex-1 text-[16px] text-foreground placeholder:text-muted-foreground"
            accessibilityLabel="命令面板搜索"
            placeholder="打开页面、设置，或做点什么"
            autoFocus
            autoCorrect={false}
            autoCapitalize="none"
            submitBehavior="submit"
            value={words()}
            onChange={(e) => look(e.value)}
            onSubmit={() => run(untracked(list)[untracked(at)])}
          />
          {player.item() && words().trim() ? (
            <Button accessibilityLabel="用这个名字新建片单并加入" onPress={() => (createPlaylist(untracked(words)), addToPlaylist(untracked(playlists)[0]!.id, untracked(player.item)!), close())} class="rounded-full px-3 h-7 justify-center hover:bg-accent">
              <Text class="text-[12px] text-primary">存成新片单</Text>
            </Button>
          ) : null}
        </View>
        <Scroll testID="palette-list" style={{ height: Math.min(440, windowSize().height * 0.62) }} contentStyle={{ padding: 8 }}>
          {() =>
            list().map((i, n, all) => (
              <View ref={(v: ViewRef) => views.set(n, v)}>
                {n === 0 || all[n - 1]!.group !== i.group ? (
                  <Text class="text-[12px] text-muted-foreground" style={{ paddingHorizontal: 12, paddingTop: n === 0 ? 4 : 12, paddingBottom: 4 }}>{i.group}</Text>
                ) : null}
                <Button
                  accessibilityLabel={i.title}
                  selected={at() === n}
                  focusable={false}
                  onMouseMove={() => untracked(at) !== n && at.set(n)}
                  onPress={() => run(i)}
                  class="flex-row items-center"
                  style={{ ...(at() === n ? lit() : unlit), height: ROW, borderRadius: 12, paddingHorizontal: 12, gap: 12 }}
                >
                  {i.place ? <PlaceMark of={i.place} size={20} /> : <Icon name={i.icon ?? "settings"} size={18} tone="muted" />}
                  <Text class="text-[14px] text-foreground line-clamp-1" style={{ flexShrink: 1 }}>{i.title}</Text>
                  <View class="flex-1" />
                  {i.sub ? <Text class="text-[12px] text-muted-foreground line-clamp-1" style={{ flexShrink: 0, maxWidth: 220 }}>{i.sub}</Text> : null}
                </Button>
              </View>
            ))
          }
        </Scroll>
        <View class="flex-row items-center border-t border-border" style={{ height: 34, paddingHorizontal: 20, gap: 16 }}>
          {["↑↓ 选择", "回车 打开", "Esc 关闭"].map((t) => <Text class="text-[12px] text-muted-foreground">{t}</Text>)}
        </View>
      </View>
    </View>
  );
}
