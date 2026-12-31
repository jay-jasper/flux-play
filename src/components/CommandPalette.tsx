import { Scroll, Text, View, signal, untracked } from "nsh";
import { Button, Input } from "nsh/base";
import { api, message } from "../bridge/engine";
import { go, say, type Screen } from "../stores/app";
import { openUserGuide } from "../screens/SettingsScreen";
import { toggleDisguise, toggleOfficeMode } from "../stores/office";
import { item, openVideo } from "../stores/player";
import { addToPlaylist, createPlaylist, playPlaylist, playlists } from "../stores/playlists";
import { MOODS, spinBlindBox } from "../stores/entertainment";
import * as study from "../stores/study";
import { glass } from "../ui/glass";
import { FIELD, TextButton } from "../ui/kit";

export const paletteOpen = signal(false);

interface ActionItem {
  id: string;
  title: string;
  sub: string;
  run: () => void;
}

export function togglePalette() {
  paletteOpen.update((v) => !v);
}

/** Global Cmd+K / Ctrl+K Spotlight Command Palette. */
export function CommandPalette() {
  const q = signal("");
  const plName = signal("");

  const baseActions = (): ActionItem[] => [
    { id: "go-home", title: "前往首页", sub: "聚合推荐与搜索", run: () => go("home") },
    { id: "go-guide", title: "📖 打开新手使用说明", sub: "7 大核心场景图文指引 · 小白快速上手", run: () => openUserGuide() },
    { id: "go-anime", title: "前往番剧放送表", sub: "Bangumi 每日新番与一键追番", run: () => go("anime") },
    { id: "go-study", title: "打开 AI 外语学习中心", sub: `待复习 ${study.dueCards().length} 张 · 口语陪练 · 猜番挑战 · 成就徽章`, run: () => go("study") },
    { id: "go-wallpaper", title: "打开壁纸工坊 (WaifuX 风格)", sub: "4K/8K 二次元壁纸 · 色系筛选 · 一键设桌面 · 氛围时钟屏保", run: () => go("wallpaper") },
    { id: "go-plaza", title: "打开娱乐广场", sub: "全球 30,000+ 电台 · 全网热榜 · AI 跑团 · 2048/扫雷 · 本地电子书", run: () => go("plaza") },
    { id: "go-sources", title: "打开片源管理 & 规则调试器", sub: "Rule Playground · 死源自动巡检", run: () => go("sources") },
    { id: "go-local", title: "打开本地视频海报墙", sub: "智能刮削海报 · MKV 边放边转", run: () => go("local") },
    { id: "go-fav", title: "打开收藏夹 & 自定义片单", sub: `${playlists().length} 个自定义片单`, run: () => go("favorites") },
    { id: "go-settings", title: "打开设置", sub: "局域网 PWA · 公网穿透 · 同步 · 体检", run: () => go("settings") },
    { id: "boss-disguise", title: "一键老板键伪装 (Cmd+Shift+W)", sub: "立即切换为工作界面伪装", run: () => toggleDisguise() },
    ...MOODS.map((m) => ({
      id: `mood-${m.value}`,
      title: `今晚看什么盲盒：${m.title}`,
      sub: "从收藏/历史/新番中随机抽一部直接开播",
      run: () => void spinBlindBox(m.value),
    })),
    { id: "boss-office", title: "切换办公隐身模式 (Cmd+Shift+O)", sub: "Dock 隐身 + 防共享屏幕录屏", run: () => toggleOfficeMode() },
    {
      id: "lan-start",
      title: "一键启动局域网随身影院 (手机 PWA)",
      sub: "端口 18999 · 手机浏览器扫码即连",
      run: () => {
        void api
          .lanWebStart(18999, "")
          .then((st) => say(`随身影院已启动：${st.url}`))
          .catch((e) => say(message(e)));
      },
    },
    {
      id: "tunnel-cf",
      title: "开启 Cloudflare 公网 HTTPS 安全隧道",
      sub: "出门在外也能连家里电脑看片/复习",
      run: () => {
        void api
          .tunnelStart("cloudflared")
          .then((st) => say(`公网隧道已开启：${st.url}`))
          .catch((e) => say(message(e)));
      },
    },
    ...playlists().map((pl) => ({
      id: `pl-${pl.id}`,
      title: `播放片单：${pl.name}`,
      sub: `${pl.items.length} 个视频`,
      run: () => playPlaylist(pl),
    })),
    ...study
      .cards()
      .slice(0, 8)
      .map((c) => ({
        id: `word-${c.id}`,
        title: `生词朗读：${c.word}（${c.meaning}）`,
        sub: c.sentence || c.animeTitle,
        run: () => {
          api.nativeTtsSpeak(c.sentence || c.word);
          say(`正在朗读：${c.word}`);
        },
      })),
  ];

  const filtered = () => {
    const s = q().trim().toLowerCase();
    const all = baseActions();
    if (!s) return all.slice(0, 12);
    return all.filter((a) => a.title.toLowerCase().includes(s) || a.sub.toLowerCase().includes(s)).slice(0, 14);
  };

  function exec(a: ActionItem) {
    paletteOpen.set(false);
    q.set("");
    a.run();
  }

  return (
    <View
      style={{
        position: "absolute",
        top: 0,
        left: 0,
        right: 0,
        bottom: 0,
        backgroundColor: "rgba(3, 6, 12, 0.62)",
        alignItems: "center",
        paddingTop: 84,
        zIndex: 95,
      }}
    >
      <View style={{ ...glass("sheet"), width: 560, maxHeight: 520, borderRadius: 24, padding: 16, gap: 12 }}>
        <View class="flex-row items-center" style={{ gap: 8 }}>
          <Input
            class={FIELD}
            accessibilityLabel="命令面板搜索"
            placeholder="输入命令、页面、片单或生词… (Esc 关闭)"
            value={q()}
            onChange={(e) => q.set(e.value)}
            onSubmit={() => {
              const first = filtered()[0];
              if (first) exec(first);
            }}
          />
          <TextButton label="关闭" onPress={() => paletteOpen.set(false)} />
        </View>
        {item() ? (
          <View class="flex-row items-center bg-muted rounded-xl" style={{ padding: 8, gap: 8 }}>
            <Text class="text-[12px] text-muted-foreground">将当前视频加入片单：</Text>
            <Input
              class={FIELD}
              accessibilityLabel="新建片单名"
              placeholder="新建片单名…"
              value={plName()}
              onChange={(e) => plName.set(e.value)}
              onSubmit={() => {
                if (untracked(plName).trim()) {
                  createPlaylist(untracked(plName));
                  const newest = untracked(playlists)[0];
                  if (newest && untracked(item)) addToPlaylist(newest.id, untracked(item)!);
                  plName.set("");
                }
              }}
            />
            {playlists().slice(0, 2).map((pl) => (
              <TextButton
                label={`+ ${pl.name}`}
                onPress={() => {
                  const cur = untracked(item);
                  if (cur) addToPlaylist(pl.id, cur);
                }}
              />
            ))}
          </View>
        ) : null}
        <Scroll class="flex-1" contentStyle={{ gap: 4 }}>
          {filtered().map((a) => (
            <Button
              onPress={() => exec(a)}
              class="rounded-xl hover:bg-accent"
              style={{ paddingHorizontal: 12, paddingVertical: 10, alignItems: "flex-start", gap: 2 }}
            >
              <Text class="text-[14px] font-medium text-foreground">{a.title}</Text>
              <Text class="text-[12px] text-muted-foreground line-clamp-1">{a.sub}</Text>
            </Button>
          ))}
        </Scroll>
      </View>
    </View>
  );
}
