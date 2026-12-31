import { List, Scroll, Text, View, effect, signal, untracked } from "nsh";
import { Button, Input } from "nsh/base";
import { api, message, type DavEntry, type MediaItem, type TvSite } from "../bridge/engine";
import { go, save, saved, say } from "../stores/app";
import { anyPicked, askFilters, chosenIn, forgetFilters, groupsIn } from "../stores/filters";
import { createPager, pagers } from "../stores/pager";
import { openVideo } from "../stores/player";
import { videoFace } from "../ui/items";
import { FilterButton } from "../ui/filters";
import { RuleActions, RuleAdder, RuleRow, SiteChoices } from "../components/AnimeSources";
import { removeAllRules, rules, setRules } from "../stores/rules";
import { glass } from "../ui/glass";
import { BOTTOM, BelowHeader, CardGrid, Header, Icon, IconButton, Loading, Notice, SearchBox, Tabs, TextButton, Slot, roomLeft, roomRight, underHeader } from "../ui/kit";

type Kind = "rules" | "tvbox" | "m3u" | "webdav" | "server";
const KINDS: { value: Kind; title: string; hint: string }[] = [
  { value: "rules", title: "动漫片源", hint: "" },
  { value: "server", title: "Jellyfin / Emby", hint: "http://192.168.1.10:8096" },
  { value: "m3u", title: "M3U 频道表", hint: "https://example.com/channels.m3u" },
  { value: "tvbox", title: "TVBox 订阅", hint: "https://example.com/tvbox.json" },
  { value: "webdav", title: "WebDAV 网盘", hint: "https://用户名:密码@主机/dav/" },
];
const EXPLAIN: Record<Kind, string> = {
  rules: "让追番和搜索多找一些网站。设置里的“动漫片源”是同一份。",
  server: "自己搭的影音库。它的封面、分季、字幕都能用，系统放不了的格式由它转码。密码只用来登录，不会保存。",
  m3u: "直播频道列表。频道会按表里的分组显示。",
  tvbox: "只支持返回 JSON 的采集站点；依赖 jar 或 js 爬虫的站点会被跳过。",
  webdav: "自己的网盘或 NAS，可以浏览文件夹并直接播放视频文件。",
};

const M3U = "m3u:";
const DAV = "dav:";
const SERVER = "jf";
const RULES = "rules:";
/** The kind the form begins with. */
const wanted = signal<Kind>("server");
/** Leads to where rules are added and kept. */
export function openRules() {
  wanted.set("rules");
  adding.set(true);
  query.set("");
  go("sources");
}
/** What the media server calls itself; empty when none is connected. */
const server = signal("");
const sites = signal<TvSite[]>([]);
const channels = signal(0);
const dav = signal("");
const ready = signal(false);
const failed = signal("");
const adding = signal(false);
const at = signal("");
const query = signal("");
export function searchSources(words: string) {
  query.set(words);
  go("sources");
}

/** The place of a source, as the engine names it. */
const scopeOf = (place: string) => (place === M3U ? "" : place);

// `search`, the words; or `feed`, the source and the chosen filters.
const lists = pagers<MediaItem>((key) => {
  const [kind, what, chosen] = key.split("\n") as [string, string, string];
  return createPager<MediaItem>(
    async (cursor) => {
      const page = await (kind === "search" ? api.search : api.feed)("mytv", what, chosen, cursor);
      return { items: page.items, next: page.has_more ? page.next_cursor : null };
    },
    (i) => i.id,
  );
});

async function refresh() {
  try {
    const s = await api.tvSources();
    sites.set(s.sites);
    setRules(s.rules);
    channels.set(s.channel_count);
    server.set(s.server ?? "");
    dav.set(saved("webdav"));
    failed.set("");
  } catch (e) {
    failed.set(message(e));
  }
  ready.set(true);
  const all = untracked(places);
  if (!all.some((p) => p.value === untracked(at))) at.set(all[0]?.value ?? "");
}

function places() {
  const out = sites().map((s) => ({ value: s.key, title: s.name }));
  if (channels() > 0) out.unshift({ value: M3U, title: `频道 ${channels()}` });
  if (server()) out.unshift({ value: SERVER, title: server() });
  if (dav()) out.push({ value: DAV, title: "WebDAV" });
  if (rules().length > 0) out.push({ value: RULES, title: `规则 ${rules().length}` });
  return out;
}

const FIELD = "flex-1 h-8 rounded-full border border-input bg-muted px-4 text-[13px] text-foreground placeholder:text-muted-foreground focus:border-ring";

/** The added rules, over the whole page. */
function RuleList() {
  return (
    <View class="flex-1" style={{ gap: 8 }}>
      <RuleActions note="在上面搜索，或打开追番，会一起找这些网站" />
      <List class="flex-1" each={rules()} keyExtractor={(r) => r.name} estimatedItemSize={56} contentStyle={{ paddingBottom: BOTTOM }}>
        {(r) => <View class="rounded-2xl hover:bg-muted" style={{ paddingHorizontal: 12 }}>{() => <RuleRow of={r()} />}</View>}
      </List>
    </View>
  );
}

function AddForm() {
  const kind = signal<Kind>(untracked(wanted));
  const url = signal("");
  const user = signal("");
  const password = signal("");
  const busy = signal(false);
  async function add() {
    const to = url().trim();
    const as = kind();
    if (!/^https?:\/\//.test(to)) return say("请填写 http 或 https 开头的完整地址");
    busy.set(true);
    try {
      if (as === "server") {
        say(`已连接 ${await api.tvAddServer(to, user().trim(), password())}`);
        password.set("");
      } else if (as === "webdav") {
        await api.webdav(to);
        save("webdav", to);
        say("已连接网盘");
      } else if (as !== "rules") {
        const n = await api.tvAdd(as, to);
        say(as === "m3u" ? `已载入 ${n} 个频道` : `已载入 ${n} 个站点`);
      }
      url.set("");
      forgetFilters("mytv");
      lists(as === "server" ? `feed\n${SERVER}\n` : "feed\n\n").reload();
      await refresh();
      at.set(as === "server" ? SERVER : as === "webdav" ? DAV : as === "m3u" ? M3U : (untracked(sites)[0]?.key ?? ""));
      adding.set(false);
    } catch (e) {
      say(message(e));
    } finally {
      busy.set(false);
    }
  }
  function remove(k: Kind) {
    if (k === "server") api.tvForgetServer();
    else if (k === "rules") void removeAllRules();
    else if (k === "webdav") save("webdav", "");
    else api.tvClear(k);
    say("已移除");
    void refresh();
  }
  const has = (k: Kind) => (k === "rules" ? rules().length > 0 : k === "server" ? server() !== "" : k === "m3u" ? channels() > 0 : k === "tvbox" ? sites().length > 0 : dav() !== "");
  return (
    <View style={{ ...glass("panel"), borderRadius: 24, padding: 24, gap: 16, width: "100%", maxWidth: 680, alignSelf: "center" }}>
      <Text class="text-[14px] text-foreground" style={{ lineHeight: 22 }}>
        FluxPlay 不自带任何影视内容。连接你自己的影音库、频道表、订阅或网盘，就能在这里浏览和播放，追番里也会找它们。
      </Text>
      <Tabs items={KINDS} value={kind()} onChange={(k) => kind.set(k)} />
      <Text class="text-[13px] text-muted-foreground" style={{ lineHeight: 20 }}>
        {EXPLAIN[kind()]}
      </Text>
      {kind() === "server" ? (
        <View class="flex-row gap-2">
          <Input class={FIELD} accessibilityLabel="用户名" placeholder="用户名" value={user()} onChange={(e) => user.set(e.value)} />
          {/* NSH has no field for passwords: its text is clear and dots stand over it. */}
          <View class="flex-1">
            <Input class={FIELD} style={{ width: "100%", ...(password() ? { color: "transparent" } : {}) }} accessibilityLabel="密码" placeholder="密码" value={password()} onChange={(e) => password.set(e.value)} onSubmit={() => void add()} />
            {password() ? (
              <View class="justify-center" style={{ position: "absolute", left: 16, right: 16, top: 0, bottom: 0, pointerEvents: "none" }}>
                <Text class="text-[13px] text-foreground line-clamp-1">{"•".repeat(password().length)}</Text>
              </View>
            ) : null}
          </View>
        </View>
      ) : null}
      {kind() === "rules" ? (
        <>
          <Text class="text-[14px] font-semibold text-foreground">正版网站</Text>
          <SiteChoices />
          <Text class="text-[14px] font-semibold text-foreground">自己添加</Text>
          <RuleAdder
            onAdded={() => {
              at.set(RULES);
              adding.set(false);
            }}
          />
          <RulePlayground />
          <RulePatrol />
        </>
      ) : <View class="flex-row items-center gap-2">
        <Input
          class={FIELD}
          accessibilityLabel="片源地址"
          placeholder={KINDS.find((k) => k.value === kind())!.hint}
          value={url()}
          onChange={(e) => url.set(e.value)}
          onSubmit={() => void add()}
        />
        <TextButton kind="primary" label={busy() ? "正在读取" : kind() === "server" ? "连接" : "添加"} disabled={busy()} onPress={() => void add()} />
      </View>}
      {has(kind()) ? (
        <View class="flex-row items-center gap-3">
          <Text class="flex-1 text-[13px] text-muted-foreground">
            {kind() === "rules" ? `已添加 ${rules().length} 个，同名的会更新，其余保留。` : kind() === "server" ? `已连接 ${server()}，连接新的会替换它。` : kind() === "m3u" ? `现有 ${channels()} 个频道，添加新的会替换它。` : kind() === "tvbox" ? `现有 ${sites().length} 个站点，添加新的会替换它。` : "已连接一个网盘，添加新的会替换它。"}
          </Text>
          <TextButton kind="danger" label={kind() === "rules" ? "全部移除" : "移除"} onPress={() => remove(kind())} />
        </View>
      ) : null}
    </View>
  );
}

function RulePlayground() {
  const testUrl = signal("");
  const mode = signal<"css" | "regex" | "json">("css");
  const expr = signal("");
  const busy = signal(false);
  const result = signal<{ ok: boolean; count: number; matches: string[]; preview: string } | null>(null);
  const err = signal("");

  async function runTest() {
    const u = untracked(testUrl).trim();
    if (!u) return;
    busy.set(true);
    err.set("");
    try {
      const res = await api.testRuleSelector(u, untracked(mode), untracked(expr));
      result.set(res);
    } catch (e) {
      err.set(message(e));
      result.set(null);
    } finally {
      busy.set(false);
    }
  }

  return (
    <View style={{ ...glass("panel"), borderRadius: 18, padding: 14, gap: 10 }}>
      <Text class="text-[14px] font-semibold text-foreground">规则可视化调试器 (Rule Playground)</Text>
      <Text class="text-[12px] text-muted-foreground">输入目标网页或 API 地址，实时测试 CSS 选择器、正则表达式或 JSON 路径（如 list.*.vod_name）</Text>
      <View class="flex-row items-center gap-2">
        <Input
          class={FIELD}
          accessibilityLabel="测试网址"
          placeholder="https://example.com/search?wd=海贼王"
          value={testUrl()}
          onChange={(e) => testUrl.set(e.value)}
        />
        <TextButton kind="primary" label={busy() ? "抓取中…" : "运行测试"} disabled={busy()} onPress={() => void runTest()} />
      </View>
      <View class="flex-row items-center gap-2">
        <Tabs
          items={[
            { value: "css", title: "CSS" },
            { value: "regex", title: "Regex" },
            { value: "json", title: "JSON 路径" },
          ]}
          value={mode()}
          onChange={(v) => mode.set(v as "css" | "regex" | "json")}
        />
        <Input
          class={FIELD}
          accessibilityLabel="提取表达式"
          placeholder={mode() === "css" ? "例：.video-list a" : mode() === "regex" ? "例：\"url\":\"([^\"]+)\"" : "例：list.*.vod_name"}
          value={expr()}
          onChange={(e) => expr.set(e.value)}
          onSubmit={() => void runTest()}
        />
      </View>
      {err() ? <Text class="text-[12px] text-destructive">{err()}</Text> : null}
      {result() ? (
        <View style={{ gap: 6 }}>
          <Text class="text-[12px] font-medium text-foreground">{`命中 ${result()!.count} 条结果`}</Text>
          {result()!.matches.slice(0, 12).map((m, i) => (
            <Text class="text-[12px] text-muted-foreground line-clamp-2" style={{ userSelect: "text" }}>
              {`${i + 1}. ${m}`}
            </Text>
          ))}
          {result()!.matches.length === 0 && result()!.preview ? (
            <Text class="text-[11px] text-muted-foreground line-clamp-4" style={{ userSelect: "text" }}>
              {`页面前 600 字符预览：${result()!.preview}`}
            </Text>
          ) : null}
        </View>
      ) : null}
    </View>
  );
}

function RulePatrol() {
  const busy = signal(false);
  const results = signal<{ name: string; ok: boolean; ms: number; why: string; disabled: boolean }[]>([]);

  async function runPatrol(disableDead: boolean) {
    busy.set(true);
    try {
      const res = await api.patrolRules(disableDead);
      results.set(res);
      const dead = res.filter((r) => !r.ok).length;
      say(disableDead ? `巡检完成：已自动停用 ${dead} 个失效源` : `巡检完成：${res.length - dead} 个可用，${dead} 个异常`);
    } catch (e) {
      say(message(e));
    } finally {
      busy.set(false);
    }
  }

  return (
    <View style={{ ...glass("panel"), borderRadius: 18, padding: 14, gap: 10 }}>
      <View class="flex-row items-center justify-between">
        <Text class="text-[14px] font-semibold text-foreground">第三方片源自动巡检 & 死源淘汰</Text>
        <View class="flex-row" style={{ gap: 8 }}>
          <TextButton label={busy() ? "巡检中…" : "一键巡检"} disabled={busy()} onPress={() => void runPatrol(false)} />
          <TextButton kind="danger" label="巡检并停用死源" disabled={busy()} onPress={() => void runPatrol(true)} />
        </View>
      </View>
      {results().length > 0 ? (
        <View style={{ gap: 4 }}>
          {results().map((r) => (
            <Text class={`text-[12px] ${r.ok ? "text-foreground" : "text-destructive"}`}>
              {`${r.ok ? "✓" : "✕"} ${r.name} · ${r.ms}ms · ${r.why}${r.disabled ? "（已自动停用）" : ""}`}
            </Text>
          ))}
        </View>
      ) : (
        <Text class="text-[12px] text-muted-foreground">批量探测所有已启用片源的连通性与延迟，自动淘汰长期 404/超时的死源。</Text>
      )}
    </View>
  );
}

const PLAYS = /\.(mp4|mkv|mov|m4v|webm|avi|ts|flv|m3u8|mp3|m4a|flac)$/i;

/** An address without its account, for reading. */
function folderName(url: string): string {
  try {
    const u = new URL(url);
    return `${u.host}${decodeURIComponent(u.pathname)}`;
  } catch {
    return url;
  }
}

function DavBrowser() {
  const trail = signal<string[]>([dav()]);
  const entries = signal<DavEntry[]>([]);
  const busy = signal(true);
  const error = signal("");
  let run = 0;
  async function load() {
    const mine = ++run;
    busy.set(true);
    error.set("");
    entries.set([]);
    try {
      const list = await api.webdav(untracked(trail).at(-1)!);
      if (mine !== run) return;
      const useful = list.filter((e) => e.is_dir || PLAYS.test(e.name));
      useful.sort((a, b) => Number(b.is_dir) - Number(a.is_dir) || a.name.localeCompare(b.name, "zh", { numeric: true }));
      entries.set(useful);
    } catch (e) {
      if (mine === run) error.set(message(e));
    } finally {
      if (mine === run) busy.set(false);
    }
  }
  effect(() => {
    trail();
    void untracked(load);
  });
  function open(e: DavEntry) {
    if (e.is_dir) return trail.update((t) => [...t, e.href]);
    const files = entries().filter((f) => !f.is_dir);
    const asVideo = (f: DavEntry): MediaItem => ({
      id: `${DAV}${f.href}`,
      platform: "mytv",
      title: f.name,
      author: "WebDAV",
      author_id: "",
      cover_url: "",
      duration_secs: 0,
      like_count: 0,
      comment_count: 0,
      tags: [],
      episode_count: null,
    });
    openVideo(files.map(asVideo), files.indexOf(e));
  }
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2" style={{ paddingBottom: 8 }}>
        <IconButton icon="back" label="上一级" disabled={trail().length < 2} onPress={() => trail.update((t) => t.slice(0, -1))} />
        <Text class="flex-1 text-[13px] text-muted-foreground line-clamp-1">{folderName(trail().at(-1)!)}</Text>
      </View>
      <List
        class="flex-1"
        each={entries()}
        keyExtractor={(e) => e.href}
        estimatedItemSize={40}
        contentStyle={{ paddingBottom: BOTTOM }}
        empty={() => <Slot>{() => (busy() ? (
            <Loading />
          ) : error() ? (
            <Notice title="打不开这个文件夹" detail={error()} action="重试" onAction={() => void load()} />
          ) : (
            <Notice title="这里没有能播放的文件" />
          ))}</Slot>}
      >
        {(e) => (
          <Button
            accessibilityLabel={e().name}
            onPress={() => open(e())}
            class="flex-row items-center gap-3 rounded-xl px-3 hover:bg-muted"
            style={{ height: 40 }}
          >
            <Icon name={e().is_dir ? "folder" : "file"} size={18} tone="muted" />
            <Text class="flex-1 text-[14px] text-foreground line-clamp-1">{e().name}</Text>
          </Button>
        )}
      </List>
    </View>
  );
}

export function SourcesScreen() {
  void refresh();
  const place = () => `mytv\n${scopeOf(at())}`;
  const list = () => lists(query() ? `search\n${query()}\n` : `feed\n${scopeOf(at())}\n${chosenIn(place())}`);
  const browsing = () => ready() && places().length > 0 && !adding();
  effect(() => {
    if (browsing() && (query() || (at() && at() !== DAV))) list().start();
  });
  effect(() => {
    const of = scopeOf(at());
    if (browsing() && at() && at() !== DAV && at() !== RULES) void askFilters(place(), () => api.filters("mytv", of));
  });
  return (
    <View class="flex-1">
      <Header
        title="我的片源"
        channels={browsing() ? places() : null}
        channel={at()}
        onChannel={(v) => at.set(v)}
        note={query() ? <Text class="text-[13px] text-foreground">{`“${query()}” 的搜索结果`}</Text> : null}
        filters={browsing() && !query() && at() !== DAV && at() !== RULES && groupsIn(place()).length > 0 ? <FilterButton at={place()} /> : null}
      >
        {browsing() ? <SearchBox placeholder="搜索频道和影片" value={query()} memory="mytv" onSubmit={(q) => query.set(q)} /> : null}
        {places().length > 0 ? (
          <TextButton label={adding() ? "完成" : "管理片源"} onPress={() => { wanted.set("server"); adding.update((a) => !a); }} />
        ) : null}
      </Header>
      {!ready() ? (
        <BelowHeader><Loading page label="读取片源" /></BelowHeader>
      ) : failed() ? (
        <BelowHeader><Notice page title="片源没能读取" detail={failed()} action="重试" onAction={() => void refresh()} /></BelowHeader>
      ) : !browsing() ? (
        <Scroll class="flex-1" contentStyle={{ paddingTop: underHeader(), paddingLeft: roomLeft(), paddingRight: roomRight(), paddingBottom: BOTTOM }}><AddForm /></Scroll>
      ) : at() === DAV && !query() ? (
        <BelowHeader><DavBrowser /></BelowHeader>
      ) : at() === RULES && !query() ? (
        <BelowHeader><RuleList /></BelowHeader>
      ) : (
        <CardGrid
          pager={list()}
          face={videoFace}
          keyOf={(i) => i.id}
          ratio={at() === M3U && !query() ? 16 / 9 : 3 / 4}
          min={at() === M3U && !query() ? 180 : 150}
          empty={query() ? "没有搜到" : anyPicked(place()) ? "这一类没有内容" : "这个片源没有内容"}
          onOpen={(_, i) => openVideo(list().items(), i)}
        />
      )}
    </View>
  );
}
