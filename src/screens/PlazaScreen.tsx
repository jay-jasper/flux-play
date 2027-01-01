import { List, Text, View, cleanup, openUrl, signal, untracked, windowSize } from "nsh";
import { Button, Input } from "nsh/base";
import { api, message, type HotTopic, type SubsonicSong } from "../bridge/engine";
import { continueStory } from "../stores/ai";
import { save, saved, say } from "../stores/app";
import { chooseEbook, ebook, ebookChapter, ebookOpening, plazaTab, turnEbook, type PlazaTab } from "../stores/ebook";
import * as radio from "../stores/radio";
import { speak, speaking, stopVoice } from "../stores/voice";
import { glass } from "../ui/glass";
import { screenKeys } from "../ui/keys";
import { Column, FIELD, Failure, Header, Icon, Loading, Notice, SearchBox, SecretField, Tabs, TextButton, roomLeft, roomRight } from "../ui/kit";


const RADIO_TAGS = [
  { value: "lofi", title: "Lo-fi" },
  { value: "anime", title: "动漫" },
  { value: "city pop", title: "City Pop" },
  { value: "jazz", title: "爵士" },
  { value: "classical", title: "古典" },
  { value: "chillout", title: "放松" },
  { value: "news", title: "新闻" },
];

const TRPG_SCENARIOS = [
  { id: "isekai", title: "异世界转生", intro: "你在光芒中苏醒，身处一座浮空王国的冒险者公会门口，手里握着一把生锈的短剑与 50 枚银币。" },
  { id: "cyber", title: "赛博朋克侦探", intro: "2099 年暴雨夜的霓虹街区，你的义眼收到一封加密委托：寻找失踪的记忆芯片设计师。" },
  { id: "coc", title: "克苏鲁调查", intro: "1926 年雾气弥漫的阿卡姆小镇，你在已故叔父的阁楼里发现了一本散发海腥味的羊皮日记。" },
  { id: "school", title: "校园故事", intro: "四月樱花纷飞的天台，转学第一天的你撞见了正在偷偷写轻小说的同班高冷班长。" },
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


// The user's own music server
const radioSubMode = signal<"global" | "subsonic">("global");
const subServer = signal(saved("subsonic_server"));
const subUser = signal(saved("subsonic_user"));
const subPass = signal(saved("subsonic_pass"));
const subQuery = signal("");
const subSongs = signal<SubsonicSong[] | null>(null);
const subLoading = signal(false);

async function loadSubsonic() {
  const [server, user, pass] = [untracked(subServer).trim(), untracked(subUser).trim(), untracked(subPass)];
  if (!server || !user) return say("请先填写服务器地址和用户名");
  subLoading.set(true);
  try {
    subSongs.set(await api.subsonicListSongs(server, user, pass, untracked(subQuery)));
    // Kept once they are right.
    save("subsonic_server", server);
    save("subsonic_user", user);
    save("subsonic_pass", pass);
  } catch (e) {
    say(message(e));
  } finally {
    subLoading.set(false);
  }
}

// What is talked about, and feeds
const newsSource = signal("bangumi");
const topics = signal<HotTopic[]>([]);
const newsLoading = signal(false);
const newsError = signal("");
const rssUrl = signal(saved("custom_rss_url"));
let newsRun = 0;

async function loadNews() {
  const mine = ++newsRun;
  const source = untracked(newsSource);
  const feed = untracked(rssUrl).trim();
  topics.set([]);
  newsError.set("");
  if (source === "rss" && !feed) return newsLoading.set(false);
  newsLoading.set(true);
  try {
    const list = source === "rss" ? await api.fetchRssFeed(feed) : await api.fetchHotBoard(source);
    // Another one may have been chosen meanwhile.
    if (mine !== newsRun) return;
    topics.set(list);
    if (source === "rss") save("custom_rss_url", feed);
  } catch (e) {
    if (mine === newsRun) newsError.set(message(e));
  } finally {
    if (mine === newsRun) newsLoading.set(false);
  }
}

// The story
const FULL = 100;
const trpgScenario = signal(TRPG_SCENARIOS[0]!);
const trpgHp = signal(FULL);
const trpgSan = signal(FULL);
const trpgLastRoll = signal<number | null>(null);
const trpgLog = signal<{ role: string; text: string }[]>([{ role: "GM", text: TRPG_SCENARIOS[0]!.intro }]);
const trpgInput = signal("");
const trpgBusy = signal(false);
const trpgOver = () => trpgHp() <= 0 || trpgSan() <= 0;
let story = 0;

function startStory(scene: (typeof TRPG_SCENARIOS)[number]) {
  story++;
  trpgScenario.set(scene);
  trpgHp.set(FULL);
  trpgSan.set(FULL);
  trpgLastRoll.set(null);
  trpgBusy.set(false);
  trpgLog.set([{ role: "GM", text: scene.intro }]);
}

async function sendTrpgAction() {
  const act = untracked(trpgInput).trim();
  if (!act || untracked(trpgBusy) || untracked(trpgOver)) return;
  const mine = story;
  const before = untracked(trpgLog);
  const roll = Math.floor(Math.random() * 20) + 1;
  const verdict = roll === 20 ? "大成功" : roll >= 10 ? "成功" : roll === 1 ? "大失败" : "失败";
  const [hp, san] = [Math.max(0, untracked(trpgHp) - (roll <= 4 ? 20 : 0)), Math.max(0, untracked(trpgSan) - (roll <= 6 ? 15 : 0))];
  trpgInput.set("");
  trpgLastRoll.set(roll);
  trpgLog.set([...before, { role: "你", text: `${act}（D20=${roll}，${verdict}）` }]);
  trpgBusy.set(true);
  try {
    const reply = await continueStory(untracked(trpgScenario), { hp, san }, before, { act, roll, verdict });
    if (mine !== story) return;
    if (!reply) throw new Error("主持人没有说话");
    trpgHp.set(hp);
    trpgSan.set(san);
    trpgLog.update((l) => [...l, { role: "GM", text: reply }, ...(hp <= 0 || san <= 0 ? [{ role: "GM", text: hp <= 0 ? "你倒下了。故事到此结束。" : "你失去了理智。故事到此结束。" }] : [])]);
  } catch (e) {
    if (mine !== story) return;
    // The turn did not happen: it can be tried again.
    trpgLog.set(before);
    trpgLastRoll.set(null);
    trpgInput.set(act);
    say(`主持人没有回应：${message(e)}`);
  } finally {
    if (mine === story) trpgBusy.set(false);
  }
}

// The games
const gameTab = signal<"2048" | "mines">("2048");
const g2048 = signal<number[]>(empty2048());
const g2048Score = signal(0);
const stuck = () => (["L", "R", "U", "D"] as const).every((dir) => !move2048(g2048(), dir).moved);
const mines = signal<MineCell[]>(createMines());
const mineFlagMode = signal(false);
const mineStatus = signal<"play" | "boom" | "win">("play");

function clickMine(idx: number): void {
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
  // The first press is never a mine.
  if (cell.mine && !list.some((c) => c.open)) {
    let fresh = createMines();
    while (fresh[idx]!.mine) fresh = createMines();
    mines.set(fresh.map((c, i) => ({ ...c, flag: list[i]!.flag })));
    return clickMine(idx);
  }
  cell.open = true;
  if (cell.mine) {
    for (const c of list) if (c.mine) c.open = true;
    mines.set(list);
    mineStatus.set("boom");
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
          if (!list[ni]!.open && !list[ni]!.mine && !list[ni]!.flag) {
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
  }
}

// Books
/** Reads a chapter from its beginning, a paragraph after the other. */
async function readChapter() {
  const text = untracked(ebook)?.chapters[untracked(ebookChapter)]?.paragraphs ?? [];
  for (const p of text) if (!(await speak(p))) return;
}

const panel = () => ({ ...glass("panel"), borderRadius: 24, padding: 20, gap: 14 });

function RadioTab() {
  return (
    <View style={{ gap: 12 }}>
      <Tabs
        items={[{ value: "global", title: "网络电台" }, { value: "subsonic", title: "我的音乐服务器" }]}
        value={radioSubMode()}
        onChange={(v) => radioSubMode.set(v as "global" | "subsonic")}
      />
      {() =>
        radioSubMode() === "subsonic" ? (
          <View style={{ gap: 12 }}>
            <View style={{ ...glass("panel"), borderRadius: 18, padding: 14, gap: 8 }}>
              <Text class="text-[12px] text-muted-foreground">连接 Navidrome、Subsonic 或 Airsonic。地址是 http 时，密码会明文经过你的网络。</Text>
              <View class="flex-row items-center" style={{ gap: 8 }}>
                <Input class={FIELD} accessibilityLabel="服务器地址" placeholder="http://192.168.1.10:4533" value={subServer()} onChange={(e) => subServer.set(e.value)} />
                <Input class={FIELD} accessibilityLabel="用户名" placeholder="用户名" value={subUser()} onChange={(e) => subUser.set(e.value)} />
                <SecretField label="密码" value={subPass()} onChange={(v) => subPass.set(v)} />
              </View>
              <View class="flex-row items-center" style={{ gap: 8 }}>
                <Input class={FIELD} accessibilityLabel="搜索曲目" placeholder="歌名或歌手；不填就随机来 30 首" value={subQuery()} onChange={(e) => subQuery.set(e.value)} onSubmit={() => void loadSubsonic()} />
                <TextButton kind="primary" label={subLoading() ? "正在连接" : "找歌"} disabled={subLoading()} onPress={() => void loadSubsonic()} />
              </View>
            </View>
            {subSongs()?.length === 0 ? <Notice title="没有找到歌曲" /> : null}
            <View class="flex-row flex-wrap" style={{ gap: 10 }}>
              {(subSongs() ?? []).map((s) => (
                <Button
                  accessibilityLabel={`播放 ${s.title}`}
                  onPress={() => radio.playStation({ id: s.id, name: `${s.title} - ${s.artist}`, url: s.stream_url, country: s.album, tags: "", favicon: "", bitrate: 0 })}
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
            <Tabs
              items={RADIO_TAGS}
              value={radio.radioQuery() ? "" : radio.radioTag()}
              onChange={(v) => {
                radio.radioTag.set(v);
                radio.radioQuery.set("");
                // Those of the other kind would stand under this one's name.
                radio.stations.set([]);
                void radio.loadStations();
              }}
            />
            {radio.radioLoading() && radio.stations().length === 0 ? (
              <Loading label="正在找电台" />
            ) : radio.radioError() && radio.stations().length === 0 ? (
              <Failure title="没能读取电台目录" error={radio.radioError()} onRetry={() => void radio.loadStations()} />
            ) : radio.stations().length === 0 ? (
              <Notice title="没有找到电台" action="再试一次" onAction={() => void radio.loadStations()} />
            ) : (
              <View class="flex-row flex-wrap" style={{ gap: 10 }}>
                {radio.stations().map((s) => (
                  <Button accessibilityLabel={`收听 ${s.name}`} onPress={() => radio.playStation(s)} style={{ ...glass("panel"), width: "49%", borderRadius: 16, padding: 14, alignItems: "flex-start", gap: 4 }}>
                    <Text class="text-[14px] font-semibold text-foreground line-clamp-1">{s.name}</Text>
                    <Text class="text-[12px] text-muted-foreground line-clamp-1">{[s.country, s.bitrate ? `${s.bitrate} kbps` : "", s.tags].filter(Boolean).join(" · ")}</Text>
                  </Button>
                ))}
              </View>
            )}
            {radio.stations().length > 0 && radio.moreStations() ? (
              <View class="flex-row justify-center"><TextButton label={radio.radioLoading() ? "正在加载" : "更多电台"} disabled={radio.radioLoading()} onPress={() => void radio.loadStations(true)} /></View>
            ) : null}
          </View>
        )
      }
    </View>
  );
}

function NewsTab() {
  return (
    <View style={{ gap: 12 }}>
      <Tabs
        items={[{ value: "bangumi", title: "Bangumi 新番" }, { value: "hn", title: "Hacker News" }, { value: "github", title: "GitHub Trending" }, { value: "v2ex", title: "V2EX" }, { value: "rss", title: "我的订阅" }]}
        value={newsSource()}
        onChange={(v) => {
          newsSource.set(v);
          void loadNews();
        }}
      />
      {newsSource() === "rss" ? (
        <View class="flex-row items-center" style={{ gap: 8 }}>
          <Input class={FIELD} accessibilityLabel="订阅地址" placeholder="RSS 或 Atom 地址，如 https://sspai.com/feed" value={rssUrl()} onChange={(e) => rssUrl.set(e.value)} onSubmit={() => void loadNews()} />
          <TextButton kind="primary" label="读取" onPress={() => void loadNews()} />
        </View>
      ) : null}
      {newsLoading() ? (
        <Loading label="正在读取" />
      ) : newsError() ? (
        <Failure title="没能读取" error={newsError()} platform={newsSource()} onRetry={() => void loadNews()} />
      ) : topics().length === 0 && (newsSource() !== "rss" || saved("custom_rss_url")) ? (
        <Notice title="现在没有内容" action="再读一次" onAction={() => void loadNews()} />
      ) : (
        <View style={{ gap: 8 }}>
          {topics().map((t, i) => (
            <Button
              accessibilityLabel={t.title}
              disabled={!t.url}
              onPress={() => void openUrl(t.url)}
              class="flex-row items-center justify-between"
              style={{ ...glass("panel"), borderRadius: 16, paddingHorizontal: 16, paddingVertical: 12, gap: 12 }}
            >
              <Text class="text-[13px] font-bold text-primary tabular-nums" style={{ width: 26 }}>{String(i + 1)}</Text>
              <View class="flex-1" style={{ gap: 2, minWidth: 0 }}>
                <Text class="text-[14px] font-medium text-foreground line-clamp-1">{t.title}</Text>
                {t.sub && t.source !== "RSS" ? <Text class="text-[12px] text-muted-foreground line-clamp-1">{t.sub}</Text> : null}
              </View>
              <Text class="text-[12px] text-muted-foreground">{t.hot}</Text>
            </Button>
          ))}
        </View>
      )}
    </View>
  );
}

function StoryTab() {
  /** The scene that was chosen while a story goes on: it ends only when that is meant. */
  const other = signal<(typeof TRPG_SCENARIOS)[number] | null>(null);
  function choose(id: string) {
    const scene = TRPG_SCENARIOS.find((s) => s.id === id)!;
    if (scene === untracked(trpgScenario)) return other.set(null);
    if (untracked(trpgLog).length > 1 && !untracked(trpgOver)) return other.set(scene);
    other.set(null);
    startStory(scene);
  }
  return (
    <View style={panel()}>
      <View class="flex-row flex-wrap items-center justify-between" style={{ gap: 8 }}>
        <Tabs items={TRPG_SCENARIOS.map((s) => ({ value: s.id, title: s.title }))} value={trpgScenario().id} onChange={choose} />
        <Text class="text-[13px] font-semibold text-primary tabular-nums">{`生命 ${trpgHp()} · 理智 ${trpgSan()}${trpgLastRoll() !== null ? ` · D20=${trpgLastRoll()}` : ""}`}</Text>
      </View>
      {other() ? (
        <View class="flex-row items-center" style={{ gap: 8 }}>
          <Text class="flex-1 text-[13px] text-foreground">{`换成「${other()!.title}」，现在的故事就没有了。`}</Text>
          <TextButton label="接着玩" onPress={() => other.set(null)} />
          <TextButton
            kind="danger"
            label="换剧本"
            onPress={() => {
              startStory(untracked(other)!);
              other.set(null);
            }}
          />
        </View>
      ) : null}
      <View style={{ gap: 8 }}>
        {trpgLog().map((m) => (
          <View class={m.role === "GM" ? "bg-muted rounded-2xl" : "bg-primary/15 rounded-2xl"} style={{ padding: 12, gap: 4 }}>
            <Text class="text-[11px] font-semibold text-muted-foreground">{m.role === "GM" ? "主持人" : m.role}</Text>
            <Text class="text-[14px] text-foreground" style={{ lineHeight: 22, userSelect: "text" }}>{m.text}</Text>
          </View>
        ))}
      </View>
      {trpgOver() ? (
        <View class="flex-row"><TextButton kind="primary" label="重新开始" onPress={() => startStory(untracked(trpgScenario))} /></View>
      ) : (
        <View class="flex-row items-center" style={{ gap: 8 }}>
          <Input class={FIELD} accessibilityLabel="输入你的行动" placeholder="你要做什么？如：查看柜台后面的暗门" value={trpgInput()} onChange={(e) => trpgInput.set(e.value)} onSubmit={() => void sendTrpgAction()} />
          <TextButton kind="primary" icon="dice" label={trpgBusy() ? "主持人在想" : "掷骰行动"} disabled={trpgBusy()} onPress={() => void sendTrpgAction()} />
        </View>
      )}
      <Text class="text-[12px] text-muted-foreground">由你在设置里选的 AI 模型主持；离开应用后故事不保存。</Text>
    </View>
  );
}

function GamesTab() {
  const slide = (dir: "L" | "R" | "U" | "D") => {
    const r = move2048(untracked(g2048), dir);
    if (!r.moved) return;
    g2048.set(r.next);
    g2048Score.update((s) => s + r.pts);
  };
  const arrows: Record<string, () => void> = { left: () => slide("L"), right: () => slide("R"), up: () => slide("U"), down: () => slide("D") };
  screenKeys(() => (gameTab() === "2048" ? arrows : {}));
  return (
    <View style={{ ...panel(), alignItems: "center" }}>
      <Tabs items={[{ value: "2048", title: "2048" }, { value: "mines", title: "扫雷" }]} value={gameTab()} onChange={(v) => gameTab.set(v as "2048" | "mines")} />
      {() =>
        gameTab() === "2048" ? (
          <View style={{ alignItems: "center", gap: 14 }}>
            <View class="flex-row items-center" style={{ gap: 16 }}>
              <Text class="text-[16px] font-bold text-primary tabular-nums">{`${stuck() ? "没有能走的了 · " : ""}得分 ${g2048Score()}`}</Text>
              <TextButton label="重新开局" onPress={() => (g2048.set(empty2048()), g2048Score.set(0))} />
            </View>
            <View testID="g2048" class="flex-row flex-wrap" style={{ width: 296, gap: 8 }}>
              {g2048().map((v) => (
                <View style={{ width: 68, height: 68, borderRadius: 14, alignItems: "center", justifyContent: "center", backgroundColor: v === 0 ? "rgba(140,160,190,0.14)" : v >= 128 ? "rgba(56,189,248,0.45)" : "rgba(99,102,241,0.32)" }}>
                  <Text class="text-[20px] font-bold text-foreground tabular-nums">{v > 0 ? String(v) : ""}</Text>
                </View>
              ))}
            </View>
            <View class="flex-row" style={{ gap: 8 }}>
              {([["L", "左"], ["U", "上"], ["D", "下"], ["R", "右"]] as const).map(([dir, title]) => <TextButton label={title} onPress={() => slide(dir)} />)}
            </View>
            <Text class="text-[12px] text-muted-foreground">也可以按方向键</Text>
          </View>
        ) : (
          <View style={{ alignItems: "center", gap: 12 }}>
            <View class="flex-row items-center" style={{ gap: 10 }}>
              <Text class="text-[14px] font-semibold text-foreground">{mineStatus() === "boom" ? "踩到了" : mineStatus() === "win" ? "全部找到了" : "找出 10 颗地雷"}</Text>
              <TextButton icon="flag" kind={mineFlagMode() ? "primary" : undefined} label={mineFlagMode() ? "正在插旗" : "插旗"} onPress={() => mineFlagMode.update((v) => !v)} />
              <TextButton label="重开一局" onPress={() => (mines.set(createMines()), mineStatus.set("play"))} />
            </View>
            <View class="flex-row flex-wrap" style={{ width: 312, gap: 4 }}>
              {mines().map((c, idx) => (
                <Button
                  accessibilityLabel={`第 ${Math.floor(idx / 8) + 1} 行第 ${(idx % 8) + 1} 格${c.open ? (c.mine ? "，地雷" : `，周围 ${c.adj} 颗`) : c.flag ? "，已插旗" : ""}`}
                  onPress={() => clickMine(idx)}
                  style={{ width: 35, height: 35, borderRadius: 8, alignItems: "center", justifyContent: "center", backgroundColor: c.open ? (c.mine ? "rgba(248,113,113,0.55)" : "rgba(140,160,190,0.24)") : "rgba(56,189,248,0.16)" }}
                >
                  {c.open && c.mine ? <Icon name="bomb" size={16} /> : !c.open && c.flag ? <Icon name="flag" size={16} /> : <Text class="text-[13px] font-bold text-foreground">{c.open && c.adj > 0 ? String(c.adj) : ""}</Text>}
                </Button>
              ))}
            </View>
          </View>
        )
      }
    </View>
  );
}

function BookTab(p: { height: number }) {
  const chapter = () => ebook()?.chapters[ebookChapter()];
  return (
    <View>
      {() =>
        !chapter() ? (
          <Notice title="打开电脑里的电子书" detail="支持 EPUB、TXT 和 Markdown。有版权保护的书打不开。" icon="book" action={ebookOpening() ? "正在打开" : "选择文件"} onAction={() => void chooseEbook()} />
        ) : (
          <View style={{ ...panel(), height: p.height }}>
            <View class="flex-row items-center justify-between" style={{ gap: 8 }}>
              <Text class="flex-1 text-[17px] font-bold text-foreground line-clamp-1">{`${ebook()!.title} · ${chapter()!.title}`}</Text>
              <TextButton label={speaking() ? "停止朗读" : "朗读这一章"} onPress={() => (speaking() ? stopVoice() : void readChapter())} />
              <TextButton label="上一章" disabled={ebookChapter() <= 0} onPress={() => turnEbook(untracked(ebookChapter) - 1)} />
              <Text class="text-[12px] text-muted-foreground tabular-nums">{`${ebookChapter() + 1} / ${ebook()!.chapters.length}`}</Text>
              <TextButton kind="primary" label="下一章" disabled={ebookChapter() >= ebook()!.chapters.length - 1} onPress={() => turnEbook(untracked(ebookChapter) + 1)} />
            </View>
            {() => {
              ebookChapter();
              return (
                <List class="flex-1" each={chapter()?.paragraphs ?? []} keyExtractor={(_, i) => String(i)} estimatedItemSize={60} contentStyle={{ paddingBottom: 24 }}>
                  {(text) => <Text class={`text-[15px] ${speaking() === text() ? "text-primary" : "text-foreground"}`} style={{ lineHeight: 28, paddingBottom: 8, userSelect: "text" }}>{`　　${text()}`}</Text>}
                </List>
              );
            }}
          </View>
        )
      }
    </View>
  );
}

/** Radio and the user's music, what is talked about, a story with dice, two games, and books. */
export function PlazaScreen() {
  const width = () => Math.min(1040, windowSize().width - roomLeft() - roomRight());
  const fill = (tab: PlazaTab) => {
    if (tab === "radio" && radio.stations().length === 0 && !radio.radioLoading()) void radio.loadStations();
    if (tab === "news" && topics().length === 0 && !newsLoading()) void loadNews();
  };
  untracked(() => fill(plazaTab()));
  cleanup(stopVoice);
  return (
    <View class="flex-1 items-center" style={{ paddingLeft: roomLeft(), paddingRight: roomRight() }}>
      <Header
        title="娱乐广场"
        lead={
          <Tabs<PlazaTab>
            items={[{ value: "radio", title: "电台", icon: "radio" }, { value: "news", title: "热榜", icon: "news" }, { value: "trpg", title: "AI 跑团", icon: "dice" }, { value: "games", title: "小游戏", icon: "gamepad" }, { value: "ebook", title: "电子书", icon: "book" }]}
            value={plazaTab()}
            onChange={(v) => {
              stopVoice();
              plazaTab.set(v);
              untracked(() => fill(v));
            }}
          />
        }
      >
        {plazaTab() === "radio" && radioSubMode() === "global" ? (
          <SearchBox
            placeholder="搜索电台"
            value={radio.radioQuery()}
            memory="radio"
            onSubmit={(q) => {
              radio.radioQuery.set(q);
              // A name is looked for among all of them.
              radio.radioTag.set(q ? "" : "lofi");
              void radio.loadStations();
            }}
            width={200}
          />
        ) : plazaTab() === "ebook" && ebook() ? (
          <TextButton icon="folder" label={ebookOpening() ? "正在打开" : "换一本"} disabled={ebookOpening()} onPress={() => void chooseEbook()} />
        ) : null}
      </Header>
      <Column width={width()} gap={14}>
        {() => (plazaTab() === "radio" ? <RadioTab /> : plazaTab() === "news" ? <NewsTab /> : plazaTab() === "trpg" ? <StoryTab /> : plazaTab() === "games" ? <GamesTab /> : <BookTab height={Math.max(360, windowSize().height - 220)} />)}
      </Column>
    </View>
  );
}
