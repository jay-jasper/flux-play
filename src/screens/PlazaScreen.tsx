import { Scroll, Text, Video, View, effect, openUrl, signal, untracked, windowSize } from "nsh";
import { Button, Input } from "nsh/base";
import { FileDialog } from "nsh/desktop";
import { api, message, type HotTopic, type LocalEbook, type RadioStation, type SubsonicSong } from "../bridge/engine";
import { generateWatchBuddyComment } from "../stores/ai";
import { save, saved, say } from "../stores/app";
import { glass } from "../ui/glass";
import { BOTTOM, FIELD, Header, Loading, SearchBox, Tabs, TextButton, roomLeft, roomRight, underHeader } from "../ui/kit";

type PlazaTab = "radio" | "news" | "trpg" | "games" | "ebook";

const RADIO_TAGS = [
  { id: "lofi", label: "🎧 Lo-fi 助眠" },
  { id: "anime", label: "🎌 动漫 Anison" },
  { id: "city pop", label: "🌆 City Pop" },
  { id: "jazz", label: "🎷 爵士 Jazz" },
  { id: "classical", label: "🎻 古典乐" },
  { id: "chillout", label: "🌙 放松 Chill" },
  { id: "news", label: "🗞️ 全球新闻" },
];

const TRPG_SCENARIOS = [
  { id: "isekai", title: "⚔️ 异世界转生", intro: "你在光芒中苏醒，身处一座浮空王国的冒险者公会门口，手里握着一把生锈的短剑与 50 枚银币。" },
  { id: "cyber", title: "🌆 赛博朋克侦探", intro: "2099 年暴雨夜的霓虹街区，你的义眼收到一封加密委托：寻找失踪的记忆芯片设计师。" },
  { id: "coc", title: "🐙 克苏鲁调查", intro: "1926 年雾气弥漫的阿卡姆小镇，你在已故叔父的阁楼里发现了一本散发海腥味的羊皮日记。" },
  { id: "school", title: "🌸 校园 Galgame", intro: "四月樱花纷飞的天台，转学第一天的你撞见了正在偷偷写轻小说的同班高冷班长。" },
];

// ---- Mini Game 1: 2048 Logic ----
function empty2048(): number[] {
  const b = new Array<number>(16).fill(0);
  addTile(b);
  addTile(b);
  return b;
}
function addTile(b: number[]) {
  const z: number[] = [];
  for (let i = 0; i < 16; i++) if (b[i] === 0) z.push(i);
  if (z.length) b[z[Math.floor(Math.random() * z.length)]!] = Math.random() < 0.9 ? 2 : 4;
}
function slideLine(line: number[]): { out: number[]; pts: number } {
  const nz = line.filter((x) => x !== 0);
  const out: number[] = [];
  let pts = 0;
  for (let i = 0; i < nz.length; i++) {
    if (i + 1 < nz.length && nz[i] === nz[i + 1]) {
      const v = nz[i]! * 2;
      out.push(v);
      pts += v;
      i++;
    } else {
      out.push(nz[i]!);
    }
  }
  while (out.length < 4) out.push(0);
  return { out, pts };
}
function move2048(board: number[], dir: "L" | "R" | "U" | "D"): { next: number[]; pts: number; moved: boolean } {
  const next = [...board];
  let pts = 0;
  for (let r = 0; r < 4; r++) {
    const idxs =
      dir === "L"
        ? [r * 4, r * 4 + 1, r * 4 + 2, r * 4 + 3]
        : dir === "R"
          ? [r * 4 + 3, r * 4 + 2, r * 4 + 1, r * 4]
          : dir === "U"
            ? [r, r + 4, r + 8, r + 12]
            : [r + 12, r + 8, r + 4, r];
    const { out, pts: p } = slideLine(idxs.map((i) => board[i]!));
    pts += p;
    idxs.forEach((i, k) => {
      next[i] = out[k]!;
    });
  }
  const moved = next.some((v, i) => v !== board[i]);
  if (moved) addTile(next);
  return { next, pts, moved };
}

// ---- Mini Game 2: 8x8 Minesweeper ----
interface MineCell {
  mine: boolean;
  open: boolean;
  flag: boolean;
  adj: number;
}
function createMines(): MineCell[] {
  const cells: MineCell[] = Array.from({ length: 64 }, () => ({ mine: false, open: false, flag: false, adj: 0 }));
  let placed = 0;
  while (placed < 10) {
    const idx = Math.floor(Math.random() * 64);
    if (!cells[idx]!.mine) {
      cells[idx]!.mine = true;
      placed++;
    }
  }
  for (let r = 0; r < 8; r++) {
    for (let c = 0; c < 8; c++) {
      let n = 0;
      for (let dr = -1; dr <= 1; dr++) {
        for (let dc = -1; dc <= 1; dc++) {
          const nr = r + dr, nc = c + dc;
          if (nr >= 0 && nr < 8 && nc >= 0 && nc < 8 && cells[nr * 8 + nc]!.mine) n++;
        }
      }
      cells[r * 8 + c]!.adj = n;
    }
  }
  return cells;
}

const activeTab = signal<PlazaTab>("radio");
// Radio state
const radioTag = signal("lofi");
const radioQuery = signal("");
const stations = signal<RadioStation[]>([]);
const radioLoading = signal(false);
const playingRadio = signal<RadioStation | null>(null);
const radioPaused = signal(false);
const radioSubMode = signal<"global" | "subsonic">("global");
const subServer = signal(saved("subsonic_server") || "");
const subUser = signal(saved("subsonic_user") || "");
const subPass = signal(saved("subsonic_pass") || "");
const subQuery = signal("");
const subSongs = signal<SubsonicSong[]>([]);
const subLoading = signal(false);

// News & RSS state
const newsSource = signal("bangumi");
const topics = signal<HotTopic[]>([]);
const newsLoading = signal(false);
const rssUrl = signal(saved("custom_rss_url") || "");

async function loadSubsonic() {
  const srv = untracked(subServer).trim();
  const usr = untracked(subUser).trim();
  const pwd = untracked(subPass);
  if (!srv || !usr) return say("请先填写 Navidrome / Subsonic 服务器地址与用户名");
  save("subsonic_server", srv);
  save("subsonic_user", usr);
  save("subsonic_pass", pwd);
  subLoading.set(true);
  try {
    subSongs.set(await api.subsonicListSongs(srv, usr, pwd, untracked(subQuery)));
  } catch (e) {
    say(`连接私人音乐服失败：${message(e)}`);
  } finally {
    subLoading.set(false);
  }
}

async function loadCustomRss() {
  const u = untracked(rssUrl).trim();
  if (!u) return say("请输入 RSS / Atom 订阅链接");
  save("custom_rss_url", u);
  newsLoading.set(true);
  try {
    topics.set(await api.fetchRssFeed(u));
  } catch (e) {
    say(`RSS 解析失败：${message(e)}`);
  } finally {
    newsLoading.set(false);
  }
}

// TRPG state
const trpgScenario = signal(TRPG_SCENARIOS[0]!);
const trpgHp = signal(100);
const trpgSan = signal(100);
const trpgLastRoll = signal<number | null>(null);
const trpgLog = signal<{ role: string; text: string }[]>([{ role: "GM", text: TRPG_SCENARIOS[0]!.intro }]);
const trpgInput = signal("");
const trpgBusy = signal(false);

// Games state
const gameTab = signal<"2048" | "mines">("2048");
const g2048 = signal<number[]>(empty2048());
const g2048Score = signal(0);
const mines = signal<MineCell[]>(createMines());
const mineFlagMode = signal(false);
const mineStatus = signal<"play" | "boom" | "win">("play");

// Local Ebook state
const ebook = signal<LocalEbook | null>(null);
const ebookChap = signal(0);

async function loadRadio() {
  radioLoading.set(true);
  try {
    stations.set(await api.searchRadioStations(untracked(radioQuery), untracked(radioTag)));
  } catch (e) {
    say(message(e));
  } finally {
    radioLoading.set(false);
  }
}

async function loadNews() {
  newsLoading.set(true);
  try {
    topics.set(await api.fetchHotBoard(untracked(newsSource)));
  } catch (e) {
    say(message(e));
  } finally {
    newsLoading.set(false);
  }
}

async function sendTrpgAction(customAction?: string) {
  const act = (customAction ?? untracked(trpgInput)).trim();
  if (!act || untracked(trpgBusy)) return;
  trpgInput.set("");
  const roll = Math.floor(Math.random() * 20) + 1;
  trpgLastRoll.set(roll);
  const verdict = roll >= 15 ? "大成功" : roll >= 8 ? "成功" : "受挫";
  trpgLog.update((l) => [...l, { role: "你", text: `${act}  [D20=${roll} ${verdict}]` }]);
  trpgBusy.set(true);
  try {
    const prompt = `你是精彩生动的 TRPG 跑团主持人。剧本：${untracked(trpgScenario).title}。玩家当前 HP=${untracked(trpgHp)} SAN=${untracked(trpgSan)}，行动「${act}」，D20骰子=${roll}(${verdict})。请用 80 字以内推进剧情并给出 2 个后续行动选项。`;
    const reply = await generateWatchBuddyComment(prompt, untracked(trpgScenario).title, act);
    if (roll <= 4) trpgHp.update((h) => Math.max(10, h - 10));
    if (roll <= 6) trpgSan.update((s) => Math.max(10, s - 8));
    trpgLog.update((l) => [...l, { role: "GM", text: reply || "夜色渐深，前方传来异响，你决定继续探索还是原地戒备？" }]);
  } catch (e) {
    say(`AI 主持人未响应：${message(e)}`);
  } finally {
    trpgBusy.set(false);
  }
}

function clickMine(idx: number) {
  if (untracked(mineStatus) !== "play") return;
  const list = untracked(mines).map((c) => ({ ...c }));
  const cell = list[idx]!;
  if (cell.open) return;
  if (untracked(mineFlagMode)) {
    cell.flag = !cell.flag;
    mines.set(list);
    return;
  }
  if (cell.flag) return;
  cell.open = true;
  if (cell.mine) {
    for (const c of list) if (c.mine) c.open = true;
    mines.set(list);
    mineStatus.set("boom");
    say("💥 踩到地雷了！");
    return;
  }
  // Flood-fill 0-adjacent cells
  const q = [idx];
  while (q.length) {
    const cur = q.pop()!;
    if (list[cur]!.adj !== 0) continue;
    const r = Math.floor(cur / 8), c = cur % 8;
    for (let dr = -1; dr <= 1; dr++) {
      for (let dc = -1; dc <= 1; dc++) {
        const nr = r + dr, nc = c + dc;
        if (nr >= 0 && nr < 8 && nc >= 0 && nc < 8) {
          const ni = nr * 8 + nc;
          if (!list[ni]!.open && !list[ni]!.mine) {
            list[ni]!.open = true;
            q.push(ni);
          }
        }
      }
    }
  }
  mines.set(list);
  if (list.every((c) => c.mine || c.open)) {
    mineStatus.set("win");
    say("🎉 扫雷通关！");
  }
}

async function importEbook() {
  try {
    const path = await FileDialog.openFile({
      title: "打开本地 EPUB / TXT / Markdown 电子书",
      buttonLabel: "打开",
      filters: [{ name: "电子书", extensions: ["epub", "txt", "md", "markdown"] }],
    });
    if (!path) return;
    const parsed = api.parseLocalEbook(path);
    ebook.set(parsed);
    ebookChap.set(0);
    say(`已打开《${parsed.title}》（共 ${parsed.chapters.length} 章）`);
  } catch (e) {
    say(message(e));
  }
}

/** Unified Non-Video Entertainment Plaza: Global Radio, Hot Boards, AI TRPG, Mini-Games & Local Ebook Reader. */
export function PlazaScreen() {
  const width = () => Math.min(1040, windowSize().width - roomLeft() - roomRight());

  effect(() => {
    if (activeTab() === "radio" && untracked(stations).length === 0 && !untracked(radioLoading)) void loadRadio();
    if (activeTab() === "news" && untracked(topics).length === 0 && !untracked(newsLoading)) void loadNews();
  });

  return (
    <View class="flex-1 items-center" style={{ paddingLeft: roomLeft(), paddingRight: roomRight() }}>
      <Header
        title="娱乐广场"
        lead={
          <Tabs
            items={[
              { value: "radio", title: "🌍 全球电台" },
              { value: "news", title: "📰 全网热榜" },
              { value: "trpg", title: "🎲 AI 跑团" },
              { value: "games", title: "🕹️ 摸鱼游戏" },
              { value: "ebook", title: "📖 电子书" },
            ]}
            value={activeTab()}
            onChange={(v) => activeTab.set(v as PlazaTab)}
          />
        }
      >
        {activeTab() === "radio" ? (
          <SearchBox
            placeholder="搜索全球 30,000+ 电台…"
            value={radioQuery()}
            memory="radio"
            onSubmit={(q) => {
              radioQuery.set(q);
              void loadRadio();
            }}
            width={200}
          />
        ) : activeTab() === "ebook" ? (
          <TextButton kind="primary" label="打开 EPUB / TXT / MD 电子书" onPress={() => void importEbook()} />
        ) : null}
      </Header>

      {playingRadio() ? (
        <View style={{ position: "absolute", width: 1, height: 1, opacity: 0.01, pointerEvents: "none" }}>
          <Video src={playingRadio()!.url} paused={radioPaused()} style={{ width: 1, height: 1 }} />
        </View>
      ) : null}

      <Scroll class="flex-1" style={{ width: width() }} contentStyle={{ paddingTop: underHeader(), paddingBottom: BOTTOM, gap: 14 }}>
        {() =>
          activeTab() === "radio" ? (
            <View style={{ gap: 12 }}>
              {playingRadio() ? (
                <View class="flex-row items-center justify-between" style={{ ...glass("sheet"), borderRadius: 20, padding: 14, gap: 12 }}>
                  <View style={{ gap: 2 }}>
                    <Text class="text-[14px] font-semibold text-primary">{`💿 正在收听：${playingRadio()!.name}`}</Text>
                    <Text class="text-[12px] text-muted-foreground">{`${playingRadio()!.country || "Global"} · ${playingRadio()!.bitrate || 128} kbps · ${playingRadio()!.tags.slice(0, 40)}`}</Text>
                  </View>
                  <View class="flex-row" style={{ gap: 8 }}>
                    <TextButton kind="primary" label={radioPaused() ? "▶ 继续" : "⏸ 暂停"} onPress={() => radioPaused.update((p) => !p)} />
                    <TextButton label="关闭电台" onPress={() => playingRadio.set(null)} />
                  </View>
                </View>
              ) : null}
              <Tabs
                items={[
                  { value: "global", title: "🌍 全球 30,000+ 电台" },
                  { value: "subsonic", title: "🎵 Navidrome / Subsonic 私人音乐服" },
                ]}
                value={radioSubMode()}
                onChange={(v) => radioSubMode.set(v as "global" | "subsonic")}
              />
              {() =>
                radioSubMode() === "subsonic" ? (
                  <View style={{ gap: 12 }}>
                    <View style={{ ...glass("panel"), borderRadius: 18, padding: 14, gap: 8 }}>
                      <Text class="text-[13px] font-semibold text-foreground">直连 NAS 私人无损音乐服（Navidrome / Subsonic / Airsonic）</Text>
                      <View class="flex-row items-center" style={{ gap: 8 }}>
                        <Input class={FIELD} accessibilityLabel="服务器地址" placeholder="http://192.168.1.10:4533" value={subServer()} onChange={(e) => subServer.set(e.value)} />
                        <Input class={FIELD} accessibilityLabel="用户名" placeholder="用户名" value={subUser()} onChange={(e) => subUser.set(e.value)} />
                        <Input class={FIELD} accessibilityLabel="密码" placeholder="密码" value={subPass()} onChange={(e) => subPass.set(e.value)} />
                        <TextButton kind="primary" label={subLoading() ? "连接中…" : "连接/随机曲库"} disabled={subLoading()} onPress={() => void loadSubsonic()} />
                      </View>
                      <View class="flex-row items-center" style={{ gap: 8 }}>
                        <Input class={FIELD} accessibilityLabel="搜索曲目" placeholder="搜索私人音乐库中的歌曲或歌手…" value={subQuery()} onChange={(e) => subQuery.set(e.value)} onSubmit={() => void loadSubsonic()} />
                        <TextButton label="搜索" onPress={() => void loadSubsonic()} />
                      </View>
                    </View>
                    <View class="flex-row flex-wrap" style={{ gap: 10 }}>
                      {subSongs().map((s) => (
                        <Button
                          onPress={() => {
                            playingRadio.set({ id: s.id, name: `${s.title} - ${s.artist}`, url: s.stream_url, country: s.album || "Navidrome", tags: "无损直连", favicon: "", bitrate: 320 });
                            radioPaused.set(false);
                            say(`正在播放：${s.title}`);
                          }}
                          style={{ ...glass("panel"), width: "49%", borderRadius: 16, padding: 14, alignItems: "flex-start", gap: 4 }}
                        >
                          <Text class="text-[14px] font-semibold text-foreground line-clamp-1">{s.title}</Text>
                          <Text class="text-[12px] text-muted-foreground line-clamp-1">{`${s.artist} · ${s.album}`}</Text>
                        </Button>
                      ))}
                    </View>
                  </View>
                ) : (
                  <View style={{ gap: 12 }}>
                    <View class="flex-row flex-wrap" style={{ gap: 8 }}>
                      {RADIO_TAGS.map((t) => (
                        <TextButton
                          kind={radioTag() === t.id ? "primary" : undefined}
                          label={t.label}
                          onPress={() => {
                            radioTag.set(t.id);
                            radioQuery.set("");
                            void loadRadio();
                          }}
                        />
                      ))}
                    </View>
                    {radioLoading() ? (
                      <Loading label="正在连接全球网络电台目录…" />
                    ) : (
                      <View class="flex-row flex-wrap" style={{ gap: 10 }}>
                        {stations().map((s) => (
                          <Button
                            onPress={() => {
                              playingRadio.set(s);
                              radioPaused.set(false);
                              say(`正在播放电台：${s.name}`);
                            }}
                            style={{ ...glass("panel"), width: "49%", borderRadius: 16, padding: 14, alignItems: "flex-start", gap: 4 }}
                          >
                            <Text class="text-[14px] font-semibold text-foreground line-clamp-1">{s.name}</Text>
                            <Text class="text-[12px] text-muted-foreground line-clamp-1">{`${s.country || "全球"} · ${s.bitrate || 128}k · ${s.tags}`}</Text>
                          </Button>
                        ))}
                      </View>
                    )}
                  </View>
                )
              }
            </View>
          ) : activeTab() === "news" ? (
            <View style={{ gap: 12 }}>
              <Tabs
                items={[
                  { value: "bangumi", title: "Bangumi 新番" },
                  { value: "hn", title: "Hacker News" },
                  { value: "github", title: "GitHub Trending" },
                  { value: "v2ex", title: "V2EX 热门" },
                  { value: "rss", title: "📡 自定义 RSS" },
                ]}
                value={newsSource()}
                onChange={(v) => {
                  newsSource.set(v);
                  if (v === "rss") {
                    if (untracked(rssUrl).trim()) void loadCustomRss();
                  } else {
                    void loadNews();
                  }
                }}
              />
              {newsSource() === "rss" ? (
                <View class="flex-row items-center" style={{ gap: 8 }}>
                  <Input
                    class={FIELD}
                    accessibilityLabel="RSS 订阅地址"
                    placeholder="输入任意 RSS / Atom XML 订阅地址（如 https://sspai.com/feed）…"
                    value={rssUrl()}
                    onChange={(e) => rssUrl.set(e.value)}
                    onSubmit={() => void loadCustomRss()}
                  />
                  <TextButton kind="primary" label="拉取订阅" onPress={() => void loadCustomRss()} />
                </View>
              ) : null}
              {newsLoading() ? (
                <Loading label="正在抓取实时热榜…" />
              ) : (
                <View style={{ gap: 8 }}>
                  {topics().map((t, i) => (
                    <Button
                      onPress={() => void openUrl(t.url)}
                      class="flex-row items-center justify-between"
                      style={{ ...glass("panel"), borderRadius: 16, paddingHorizontal: 16, paddingVertical: 12, gap: 12 }}
                    >
                      <Text class="text-[13px] font-bold text-primary tabular-nums" style={{ width: 26 }}>{String(i + 1)}</Text>
                      <View class="flex-1" style={{ gap: 2 }}>
                        <Text class="text-[14px] font-medium text-foreground line-clamp-1">{t.title}</Text>
                        {t.sub ? <Text class="text-[12px] text-muted-foreground line-clamp-1">{t.sub}</Text> : null}
                      </View>
                      <Text class="text-[12px] text-muted-foreground">{t.hot}</Text>
                    </Button>
                  ))}
                </View>
              )}
            </View>
          ) : activeTab() === "trpg" ? (
            <View style={{ ...glass("panel"), borderRadius: 24, padding: 20, gap: 14 }}>
              <View class="flex-row flex-wrap items-center justify-between" style={{ gap: 8 }}>
                <View class="flex-row flex-wrap" style={{ gap: 6 }}>
                  {TRPG_SCENARIOS.map((sc) => (
                    <TextButton
                      kind={trpgScenario().id === sc.id ? "primary" : undefined}
                      label={sc.title}
                      onPress={() => {
                        trpgScenario.set(sc);
                        trpgHp.set(100);
                        trpgSan.set(100);
                        trpgLastRoll.set(null);
                        trpgLog.set([{ role: "GM", text: sc.intro }]);
                      }}
                    />
                  ))}
                </View>
                <Text class="text-[13px] font-semibold text-primary tabular-nums">
                  {`❤️ HP ${trpgHp()}  ·  🧠 SAN ${trpgSan()}${trpgLastRoll() !== null ? `  ·  🎲 D20=${trpgLastRoll()}` : ""}`}
                </Text>
              </View>
              <View style={{ gap: 8 }}>
                {trpgLog().map((m) => (
                  <View class={m.role === "GM" ? "bg-muted rounded-2xl" : "bg-primary/15 rounded-2xl"} style={{ padding: 12, gap: 4 }}>
                    <Text class="text-[11px] font-semibold text-muted-foreground">{m.role}</Text>
                    <Text class="text-[14px] text-foreground" style={{ lineHeight: 22, userSelect: "text" }}>{m.text}</Text>
                  </View>
                ))}
              </View>
              <View class="flex-row items-center" style={{ gap: 8 }}>
                <Input
                  class={FIELD}
                  accessibilityLabel="输入你的行动"
                  placeholder="输入你的行动（如：调查柜台后面的暗门、拔剑迎战、尝试说服对方）…"
                  value={trpgInput()}
                  onChange={(e) => trpgInput.set(e.value)}
                  onSubmit={() => void sendTrpgAction()}
                />
                <TextButton kind="primary" label={trpgBusy() ? "检定中…" : "🎲 掷 D20 行动"} disabled={trpgBusy()} onPress={() => void sendTrpgAction()} />
              </View>
            </View>
          ) : activeTab() === "games" ? (
            <View style={{ ...glass("panel"), borderRadius: 24, padding: 20, gap: 16, alignItems: "center" }}>
              <Tabs
                items={[
                  { value: "2048", title: "2048 数字合成" },
                  { value: "mines", title: "💣 经典扫雷 (8×8)" },
                ]}
                value={gameTab()}
                onChange={(v) => gameTab.set(v as "2048" | "mines")}
              />
              {() =>
                gameTab() === "2048" ? (
                  <View style={{ alignItems: "center", gap: 14 }}>
                    <View class="flex-row items-center" style={{ gap: 16 }}>
                      <Text class="text-[16px] font-bold text-primary tabular-nums">{`得分：${g2048Score()}`}</Text>
                      <TextButton label="重新开局" onPress={() => (g2048.set(empty2048()), g2048Score.set(0))} />
                    </View>
                    <View class="flex-row flex-wrap" style={{ width: 296, gap: 8 }}>
                      {g2048().map((v) => (
                        <View
                          style={{
                            width: 68,
                            height: 68,
                            borderRadius: 14,
                            alignItems: "center",
                            justifyContent: "center",
                            backgroundColor: v === 0 ? "rgba(255,255,255,0.06)" : v >= 128 ? "rgba(56,189,248,0.45)" : "rgba(99,102,241,0.32)",
                          }}
                        >
                          <Text class="text-[20px] font-bold text-foreground tabular-nums">{v > 0 ? String(v) : ""}</Text>
                        </View>
                      ))}
                    </View>
                    <View class="flex-row" style={{ gap: 8 }}>
                      {(["L", "U", "D", "R"] as const).map((dir) => (
                        <TextButton
                          label={dir === "L" ? "← 左" : dir === "R" ? "右 →" : dir === "U" ? "↑ 上" : "↓ 下"}
                          onPress={() => {
                            const r = move2048(untracked(g2048), dir);
                            if (r.moved) {
                              g2048.set(r.next);
                              g2048Score.update((s) => s + r.pts);
                            }
                          }}
                        />
                      ))}
                    </View>
                  </View>
                ) : (
                  <View style={{ alignItems: "center", gap: 12 }}>
                    <View class="flex-row items-center" style={{ gap: 10 }}>
                      <Text class="text-[14px] font-semibold text-foreground">
                        {mineStatus() === "boom" ? "💥 游戏结束" : mineStatus() === "win" ? "🎉 扫雷胜利！" : "找出 10 颗地雷"}
                      </Text>
                      <TextButton kind={mineFlagMode() ? "primary" : undefined} label={mineFlagMode() ? "🚩 插旗模式：开" : "🚩 插旗模式：关"} onPress={() => mineFlagMode.update((v) => !v)} />
                      <TextButton label="重开一局" onPress={() => (mines.set(createMines()), mineStatus.set("play"))} />
                    </View>
                    <View class="flex-row flex-wrap" style={{ width: 312, gap: 4 }}>
                      {mines().map((c, idx) => (
                        <Button
                          onPress={() => clickMine(idx)}
                          style={{
                            width: 35,
                            height: 35,
                            borderRadius: 8,
                            alignItems: "center",
                            justifyContent: "center",
                            backgroundColor: c.open ? (c.mine ? "rgba(248,113,113,0.55)" : "rgba(255,255,255,0.14)") : "rgba(56,189,248,0.16)",
                          }}
                        >
                          <Text class="text-[13px] font-bold text-foreground">
                            {c.open ? (c.mine ? "💣" : c.adj > 0 ? String(c.adj) : "") : c.flag ? "🚩" : ""}
                          </Text>
                        </Button>
                      ))}
                    </View>
                  </View>
                )
              }
            </View>
          ) : (
            (() => {
              const b = ebook();
              if (!b) {
                return (
                  <View class="items-center" style={{ ...glass("panel"), borderRadius: 24, padding: 40, gap: 12 }}>
                    <Text class="text-[17px] font-semibold text-foreground">本地 TXT / Markdown 电子书 & 轻小说书架</Text>
                    <Text class="text-[13px] text-muted-foreground">自动识别章节目录，支持一键调用离线原生 TTS 朗读听书。</Text>
                    <TextButton kind="primary" label="选择本地电子书文件" onPress={() => void importEbook()} />
                  </View>
                );
              }
              const ch = b.chapters[ebookChap()] ?? b.chapters[0]!;
              return (
                <View style={{ ...glass("panel"), borderRadius: 24, padding: 24, gap: 12 }}>
                  <View class="flex-row items-center justify-between">
                    <Text class="text-[18px] font-bold text-foreground">{`${b.title} · ${ch.title}`}</Text>
                    <View class="flex-row" style={{ gap: 8 }}>
                      <TextButton label="🔊 朗读本章开头" onPress={() => api.nativeTtsSpeak(ch.paragraphs.slice(0, 3).join("。"))} />
                      <TextButton label="上一章" disabled={ebookChap() <= 0} onPress={() => ebookChap.update((i) => Math.max(0, i - 1))} />
                      <TextButton kind="primary" label="下一章" disabled={ebookChap() >= b.chapters.length - 1} onPress={() => ebookChap.update((i) => Math.min(b.chapters.length - 1, i + 1))} />
                    </View>
                  </View>
                  {ch.paragraphs.map((p) => (
                    <Text class="text-[15px] text-foreground" style={{ lineHeight: 28, userSelect: "text" }}>{`　　${p}`}</Text>
                  ))}
                </View>
              );
            })()
          )
        }
      </Scroll>
    </View>
  );
}
