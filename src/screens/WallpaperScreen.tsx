import { Image, Scroll, Text, Video, View, cleanup, effect, signal, untracked, windowSize } from "nsh";
import { Button } from "nsh/base";
import { FileDialog, openPath } from "nsh/desktop";
import { api, message, type WallpaperItem } from "../bridge/engine";
import { save, saved, say } from "../stores/app";
import { glass } from "../ui/glass";
import { BOTTOM, Header, IconButton, Loading, SearchBox, Tabs, TextButton, roomLeft, roomRight, underHeader } from "../ui/kit";

type WallTab = "browse" | "ambient" | "library";

const FAV_KEY = "waifu_wallpapers_fav_v1";
function readFavs(): WallpaperItem[] {
  try {
    return JSON.parse(saved(FAV_KEY) || "[]") as WallpaperItem[];
  } catch {
    return [];
  }
}

const SOURCES = [
  { value: "wallhaven", title: "Wallhaven 4K/8K" },
  { value: "bing", title: "Bing 每日 4K (直连)" },
  { value: "konachan", title: "Konachan 二次元" },
];

const RESOLUTIONS = [
  { value: "", title: "全分辨率" },
  { value: "1920x1080", title: "1080P+" },
  { value: "2560x1440", title: "2K+" },
  { value: "3840x2160", title: "4K UHD+" },
];

const RATIOS = [
  { value: "", title: "全比例" },
  { value: "16x9", title: "16:9 横屏" },
  { value: "21x9", title: "21:9 带鱼屏" },
  { value: "9x16", title: "9:16 竖屏" },
];

const COLORS = [
  { hex: "", name: "全部色系" },
  { hex: "424153", name: "暗夜" },
  { hex: "0066cc", name: "天蓝" },
  { hex: "663399", name: "紫罗兰" },
  { hex: "cc3366", name: "樱粉" },
  { hex: "ff9900", name: "暖橘" },
  { hex: "66cc66", name: "森绿" },
];

const tab = signal<WallTab>("browse");
const source = signal("wallhaven");
const query = signal("");
const category = signal("anime");
const sorting = signal("toplist");
const color = signal("");
const atleast = signal("1920x1080");
const ratios = signal("16x9");
const page = signal(1);
const items = signal<WallpaperItem[]>([]);
const loading = signal(false);
const error = signal("");
const selected = signal<WallpaperItem | null>(null);
const applying = signal(false);
const downloading = signal(false);
const favs = signal<WallpaperItem[]>(readFavs());
const localWalls = signal<string[]>([]);
const monitors = signal<{ index: number; name: string }[]>([{ index: -1, name: "所有显示器" }]);
const targetMonitor = signal(-1);
const rotateMins = signal(Number(saved("wallpaper_rotate_mins") || 0));

const ambientUrl = signal("");
const motionVideoPath = signal("");
const showAmbientClock = signal(true);
const clockText = signal("");
let motionRef: { seek: (s: number) => void } | null = null;
let rotateTimer: ReturnType<typeof setInterval> | undefined;

function toggleFavWall(w: WallpaperItem) {
  const cur = untracked(favs);
  const exists = cur.some((x) => x.id === w.id);
  const next = exists ? cur.filter((x) => x.id !== w.id) : [w, ...cur];
  favs.set(next);
  save(FAV_KEY, JSON.stringify(next.slice(0, 150)));
  say(exists ? "已取消壁纸收藏" : "已收藏到我的壁纸库");
}

function setupAutoRotate(mins: number) {
  rotateMins.set(mins);
  save("wallpaper_rotate_mins", String(mins));
  if (rotateTimer) {
    clearInterval(rotateTimer);
    rotateTimer = undefined;
  }
  if (mins > 0) {
    rotateTimer = setInterval(() => {
      const pool = [...untracked(favs).map((f) => f.url), ...untracked(localWalls)];
      if (pool.length === 0) return;
      const pick = pool[Math.floor(Math.random() * pool.length)]!;
      void api.setDesktopWallpaper(pick, "auto", untracked(targetMonitor)).catch(() => {});
    }, mins * 60_000);
    say(`已开启定时自动换壁纸：每 ${mins} 分钟轮换`);
  } else {
    say("已关闭定时自动换壁纸");
  }
}

async function fetchWalls(resetPage = false, append = false) {
  if (resetPage) page.set(1);
  loading.set(true);
  error.set("");
  try {
    const res = await api.searchWallpapers(
      untracked(source),
      untracked(query),
      untracked(category),
      untracked(sorting),
      untracked(color),
      untracked(atleast),
      untracked(ratios),
      untracked(page),
    );
    items.set(append ? [...untracked(items), ...res] : res);
    if (!untracked(ambientUrl) && res[0]) ambientUrl.set(res[0].url);
  } catch (e) {
    error.set(message(e));
  } finally {
    loading.set(false);
  }
}

async function applyWallpaper(urlOrPath: string, name: string) {
  applying.set(true);
  const mon = untracked(targetMonitor);
  const monLabel = untracked(monitors).find((m) => m.index === mon)?.name ?? "所有显示器";
  say(`正在设置壁纸到 ${monLabel}…`);
  try {
    const savedPath = await api.setDesktopWallpaper(urlOrPath, name, mon);
    say(`已设为 ${monLabel} 壁纸：${savedPath}`);
  } catch (e) {
    say(`设置失败：${message(e)}`);
  } finally {
    applying.set(false);
  }
}

async function downloadOnly(url: string, name: string) {
  downloading.set(true);
  try {
    const path = await api.downloadWallpaper(url, name);
    say(`原图已保存到：${path}`);
  } catch (e) {
    say(`下载失败：${message(e)}`);
  } finally {
    downloading.set(false);
  }
}

async function importLocalWallFolder() {
  try {
    const dir = await FileDialog.openFolder({ title: "选择本地壁纸文件夹", buttonLabel: "导入" });
    if (!dir) return;
    const imgs = api.listComicImages(dir);
    if (!imgs.length) return say("文件夹内没有找到图片");
    localWalls.set(imgs);
    say(`已导入 ${imgs.length} 张本地壁纸`);
  } catch (e) {
    say(message(e));
  }
}

async function pickMotionVideo() {
  try {
    const path = await FileDialog.openFile({
      title: "选择动态视频壁纸（MP4 / MOV / WebM）",
      buttonLabel: "设为动态壁纸",
      filters: [{ name: "动态壁纸视频", extensions: ["mp4", "mov", "webm", "m4v"] }],
    });
    if (!path) return;
    motionVideoPath.set(`file://${path}`);
    tab.set("ambient");
    say("已载入动态视频壁纸");
  } catch (e) {
    say(message(e));
  }
}

function stepSelected(delta: -1 | 1) {
  const cur = untracked(selected);
  if (!cur) return;
  const pool = untracked(tab) === "library" ? untracked(favs) : untracked(items);
  const idx = pool.findIndex((x) => x.id === cur.id);
  if (idx < 0) return;
  const next = pool[(idx + delta + pool.length) % pool.length];
  if (next) selected.set(next);
}

/** WaifuX-inspired Multi-Source 4K/8K Wallpaper Studio, Multi-Monitor Setter, Motion Wallpaper & Auto-Rotate Library. */
export function WallpaperScreen() {
  const width = () => Math.min(1140, windowSize().width - roomLeft() - roomRight());

  effect(() => {
    try {
      monitors.set(api.listDesktopMonitors());
    } catch {
      // keep default
    }
    if (untracked(items).length === 0 && !untracked(loading)) {
      void fetchWalls(true);
    }
  });

  const tick = () => {
    const d = new Date();
    clockText.set(
      `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}:${String(d.getSeconds()).padStart(2, "0")}`,
    );
  };
  tick();
  const timer = setInterval(tick, 1000);
  cleanup(() => clearInterval(timer));

  return (
    <View class="flex-1 items-center" style={{ paddingLeft: roomLeft(), paddingRight: roomRight() }}>
      <Header
        title="壁纸工坊"
        lead={
          <Tabs
            items={[
              { value: "browse", title: "多源 4K 壁纸" },
              { value: "ambient", title: "动态壁纸 / 屏保" },
              { value: "library", title: `我的壁纸库 (${favs().length + localWalls().length})` },
            ]}
            value={tab()}
            onChange={(v) => tab.set(v as WallTab)}
          />
        }
      >
        {tab() === "browse" ? (
          <>
            <SearchBox
              placeholder="搜角色/标签 (如 frieren, cyberpunk)…"
              value={query()}
              memory="wallpaper"
              onSubmit={(q) => {
                query.set(q);
                void fetchWalls(true);
              }}
              width={210}
            />
            <IconButton icon="refresh" label="刷新" onPress={() => void fetchWalls(false)} />
          </>
        ) : tab() === "library" ? (
          <View class="flex-row" style={{ gap: 8 }}>
            <TextButton
              label="打开壁纸目录"
              onPress={() => {
                const dir = `${api.paths().download_dir}/壁纸`;
                void openPath(dir).catch(() => void openPath(api.paths().download_dir));
              }}
            />
            <TextButton kind="primary" label="导入本地壁纸" onPress={() => void importLocalWallFolder()} />
          </View>
        ) : (
          <TextButton kind="primary" label="导入动态视频 (MP4/MOV)" onPress={() => void pickMotionVideo()} />
        )}
      </Header>

      {() =>
        tab() === "ambient" ? (
          <View class="flex-1" style={{ width: width(), paddingTop: underHeader(), paddingBottom: BOTTOM }}>
            <View style={{ ...glass("sheet"), flex: 1, borderRadius: 28, overflow: "hidden", alignItems: "center", justifyContent: "center" }}>
              {motionVideoPath() ? (
                <Video
                  ref={(r) => { motionRef = r; }}
                  src={motionVideoPath()}
                  paused={false}
                  muted
                  onEnd={() => motionRef?.seek(0)}
                  style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, objectFit: "cover" }}
                />
              ) : ambientUrl() ? (
                <Image src={ambientUrl()} style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, objectFit: "cover" }} />
              ) : null}
              {showAmbientClock() ? (
                <View style={{ ...glass("panel"), borderRadius: 28, paddingHorizontal: 40, paddingVertical: 28, alignItems: "center", gap: 8 }}>
                  <Text class="text-[64px] font-bold text-foreground tabular-nums">{clockText()}</Text>
                  <Text class="text-[14px] text-muted-foreground">{new Date().toLocaleDateString("zh-CN", { year: "numeric", month: "long", day: "numeric", weekday: "long" })}</Text>
                  <View class="flex-row flex-wrap justify-center" style={{ gap: 10, marginTop: 10 }}>
                    <TextButton label="🎬 导入动态视频壁纸" onPress={() => void pickMotionVideo()} />
                    {motionVideoPath() ? (
                      <TextButton label="切回静态背景" onPress={() => motionVideoPath.set("")} />
                    ) : null}
                    <TextButton
                      label="随机切换背景"
                      onPress={() => {
                        motionVideoPath.set("");
                        const pool = [...favs(), ...items()];
                        if (pool.length) {
                          const pick = pool[Math.floor(Math.random() * pool.length)]!;
                          ambientUrl.set(pick.url);
                        }
                      }}
                    />
                    <TextButton label="隐藏时钟" onPress={() => showAmbientClock.set(false)} />
                    {ambientUrl() && !motionVideoPath() ? (
                      <TextButton kind="primary" label="设为桌面壁纸" disabled={applying()} onPress={() => void applyWallpaper(ambientUrl(), "ambient")} />
                    ) : null}
                  </View>
                </View>
              ) : (
                <View style={{ position: "absolute", right: 20, bottom: 20 }}>
                  <TextButton label="显示时钟与控制" onPress={() => showAmbientClock.set(true)} />
                </View>
              )}
            </View>
          </View>
        ) : tab() === "library" ? (
          <Scroll class="flex-1" style={{ width: width() }} contentStyle={{ paddingTop: underHeader(), paddingBottom: BOTTOM, gap: 16 }}>
            <View style={{ ...glass("panel"), borderRadius: 20, padding: 14, gap: 10 }}>
              <View class="flex-row flex-wrap items-center justify-between" style={{ gap: 8 }}>
                <Text class="text-[14px] font-semibold text-foreground">{`已收藏壁纸 (${favs().length}) · 本地导入 (${localWalls().length})`}</Text>
                <TextButton
                  kind="primary"
                  label="🎲 立即随机换桌面壁纸"
                  disabled={applying() || (favs().length === 0 && localWalls().length === 0)}
                  onPress={() => {
                    const all = [...favs().map((f) => f.url), ...localWalls()];
                    if (!all.length) return;
                    const pick = all[Math.floor(Math.random() * all.length)]!;
                    void applyWallpaper(pick, "random");
                  }}
                />
              </View>
              <View class="flex-row flex-wrap items-center" style={{ gap: 8 }}>
                <Text class="text-[12px] text-muted-foreground">定时自动轮换：</Text>
                {[0, 15, 30, 60].map((m) => (
                  <TextButton
                    kind={rotateMins() === m ? "primary" : undefined}
                    label={m === 0 ? "关闭" : `每 ${m} 分钟`}
                    onPress={() => setupAutoRotate(m)}
                  />
                ))}
                <Text class="text-[12px] text-muted-foreground" style={{ marginLeft: 8 }}>目标显示器：</Text>
                {monitors().map((mon) => (
                  <TextButton
                    kind={targetMonitor() === mon.index ? "primary" : undefined}
                    label={mon.name}
                    onPress={() => targetMonitor.set(mon.index)}
                  />
                ))}
              </View>
            </View>
            <View class="flex-row flex-wrap" style={{ gap: 12 }}>
              {favs().map((w) => (
                <Button
                  onPress={() => selected.set(w)}
                  style={{ ...glass("panel"), width: "32%", borderRadius: 16, overflow: "hidden" }}
                >
                  <Image src={w.thumb} style={{ width: "100%", height: 170, objectFit: "cover" }} />
                  <View class="flex-row items-center justify-between" style={{ padding: 10 }}>
                    <Text class="text-[12px] text-foreground">{w.resolution}</Text>
                    <Text class="text-[11px] text-primary">详情 / 设壁纸</Text>
                  </View>
                </Button>
              ))}
              {localWalls().map((p) => (
                <Button
                  onPress={() => void applyWallpaper(p, "local")}
                  style={{ ...glass("panel"), width: "32%", borderRadius: 16, overflow: "hidden" }}
                >
                  <Image src={`file://${p}`} style={{ width: "100%", height: 170, objectFit: "cover" }} />
                  <View class="flex-row items-center justify-between" style={{ padding: 10 }}>
                    <Text class="text-[12px] text-foreground line-clamp-1">{p.slice(p.lastIndexOf("/") + 1)}</Text>
                    <Text class="text-[11px] text-primary">设为壁纸</Text>
                  </View>
                </Button>
              ))}
            </View>
          </Scroll>
        ) : (
          <Scroll class="flex-1" style={{ width: width() }} contentStyle={{ paddingTop: underHeader(), paddingBottom: BOTTOM, gap: 14 }}>
            <View style={{ ...glass("panel"), borderRadius: 20, padding: 14, gap: 10 }}>
              <View class="flex-row flex-wrap items-center justify-between" style={{ gap: 8 }}>
                <Tabs
                  items={SOURCES}
                  value={source()}
                  onChange={(v) => {
                    source.set(v);
                    void fetchWalls(true);
                  }}
                />
                {source() === "wallhaven" ? (
                  <Tabs
                    items={[
                      { value: "anime", title: "二次元动漫" },
                      { value: "general", title: "综合精选" },
                      { value: "people", title: "人物摄影" },
                      { value: "all", title: "全部" },
                    ]}
                    value={category()}
                    onChange={(v) => {
                      category.set(v);
                      void fetchWalls(true);
                    }}
                  />
                ) : null}
              </View>
              {source() === "wallhaven" ? (
                <>
                  <View class="flex-row flex-wrap items-center justify-between" style={{ gap: 8 }}>
                    <Tabs
                      items={[
                        { value: "toplist", title: "热门榜" },
                        { value: "random", title: "随机盲盒" },
                        { value: "favorites", title: "最多收藏" },
                        { value: "date_added", title: "最新" },
                      ]}
                      value={sorting()}
                      onChange={(v) => {
                        sorting.set(v);
                        void fetchWalls(true);
                      }}
                    />
                    <Tabs
                      items={RESOLUTIONS}
                      value={atleast()}
                      onChange={(v) => {
                        atleast.set(v);
                        void fetchWalls(true);
                      }}
                    />
                    <Tabs
                      items={RATIOS}
                      value={ratios()}
                      onChange={(v) => {
                        ratios.set(v);
                        void fetchWalls(true);
                      }}
                    />
                  </View>
                  <View class="flex-row flex-wrap items-center" style={{ gap: 8 }}>
                    <Text class="text-[12px] text-muted-foreground">主色调：</Text>
                    {COLORS.map((c) => (
                      <Button
                        onPress={() => {
                          color.set(c.hex);
                          void fetchWalls(true);
                        }}
                        class="flex-row items-center rounded-full"
                        style={{
                          paddingHorizontal: 10,
                          paddingVertical: 4,
                          gap: 6,
                          backgroundColor: color() === c.hex ? "rgba(56,189,248,0.22)" : "rgba(255,255,255,0.06)",
                          borderWidth: 1,
                          borderColor: color() === c.hex ? "#38bdf8" : "rgba(255,255,255,0.08)",
                        }}
                      >
                        {c.hex ? <View style={{ width: 10, height: 10, borderRadius: 5, backgroundColor: `#${c.hex}` }} /> : null}
                        <Text class="text-[12px] text-foreground">{c.name}</Text>
                      </Button>
                    ))}
                  </View>
                </>
              ) : null}
            </View>

            {loading() && items().length === 0 ? (
              <Loading label="正在拉取高清壁纸…" />
            ) : error() ? (
              <View style={{ ...glass("panel"), borderRadius: 20, padding: 24, alignItems: "center", gap: 8 }}>
                <Text class="text-[14px] font-semibold text-foreground">拉取壁纸失败</Text>
                <Text class="text-[12px] text-muted-foreground">{`${error()}（可切换到「Bing 每日 4K (直连)」免代理秒开，或在设置中配置海外代理）`}</Text>
                <View class="flex-row" style={{ gap: 8 }}>
                  <TextButton kind="primary" label="切换到 Bing 4K 直连" onPress={() => { source.set("bing"); void fetchWalls(true); }} />
                  <TextButton label="重试" onPress={() => void fetchWalls(false)} />
                </View>
              </View>
            ) : (
              <>
                <View class="flex-row flex-wrap" style={{ gap: 12 }}>
                  {items().map((w) => (
                    <Button
                      onPress={() => selected.set(w)}
                      style={{ ...glass("panel"), width: "32%", borderRadius: 18, overflow: "hidden" }}
                    >
                      <Image src={w.thumb} style={{ width: "100%", height: 180, objectFit: "cover" }} />
                      <View class="flex-row items-center justify-between" style={{ paddingHorizontal: 12, paddingVertical: 8 }}>
                        <Text class="text-[12px] font-medium text-foreground tabular-nums line-clamp-1">{w.resolution}</Text>
                        <Text class="text-[11px] text-muted-foreground line-clamp-1">{w.views > 0 ? `${w.views} 热度` : w.category}</Text>
                      </View>
                    </Button>
                  ))}
                </View>
                <View class="flex-row items-center justify-center" style={{ gap: 10, paddingTop: 6 }}>
                  <TextButton label="上一页" disabled={page() <= 1 || loading()} onPress={() => { page.update((p) => Math.max(1, p - 1)); void fetchWalls(false); }} />
                  <Text class="text-[13px] text-muted-foreground tabular-nums">{`第 ${page()} 页`}</Text>
                  <TextButton label="下一页" disabled={loading()} onPress={() => { page.update((p) => p + 1); void fetchWalls(false); }} />
                  <TextButton kind="primary" label={loading() ? "加载中…" : "追加加载更多"} disabled={loading()} onPress={() => { page.update((p) => p + 1); void fetchWalls(false, true); }} />
                </View>
              </>
            )}
          </Scroll>
        )
      }

      {selected() ? (
        <View
          style={{
            position: "absolute",
            top: 0,
            left: 0,
            right: 0,
            bottom: 0,
            backgroundColor: "rgba(3,6,12,0.8)",
            alignItems: "center",
            justifyContent: "center",
            padding: 28,
            zIndex: 88,
          }}
        >
          <View style={{ ...glass("sheet"), width: "100%", maxWidth: 900, borderRadius: 24, padding: 20, gap: 12 }}>
            <View class="flex-row items-center justify-between">
              <Text class="text-[15px] font-semibold text-foreground">{`壁纸详情 · ${selected()!.resolution} · ${selected()!.category}`}</Text>
              <View class="flex-row" style={{ gap: 8 }}>
                <TextButton label="← 上一张" onPress={() => stepSelected(-1)} />
                <TextButton label="下一张 →" onPress={() => stepSelected(1)} />
                <TextButton label="关闭" onPress={() => selected.set(null)} />
              </View>
            </View>
            <Image src={selected()!.url} style={{ width: "100%", height: 420, borderRadius: 16, objectFit: "contain", backgroundColor: "#050810" }} />
            <View class="flex-row flex-wrap items-center justify-between" style={{ gap: 8 }}>
              <View class="flex-row flex-wrap items-center" style={{ gap: 6 }}>
                <Text class="text-[12px] text-muted-foreground">显示器：</Text>
                {monitors().map((mon) => (
                  <TextButton
                    kind={targetMonitor() === mon.index ? "primary" : undefined}
                    label={mon.name}
                    onPress={() => targetMonitor.set(mon.index)}
                  />
                ))}
                {selected()!.colors.map((hex) => (
                  <View style={{ width: 18, height: 18, borderRadius: 9, backgroundColor: hex, borderWidth: 1, borderColor: "rgba(255,255,255,0.2)" }} />
                ))}
              </View>
              <View class="flex-row flex-wrap" style={{ gap: 8 }}>
                <TextButton
                  label={favs().some((f) => f.id === selected()!.id) ? "★ 已收藏" : "☆ 收藏"}
                  onPress={() => toggleFavWall(selected()!)}
                />
                <TextButton
                  label={downloading() ? "下载中…" : "⬇️ 仅下载原图"}
                  disabled={downloading()}
                  onPress={() => void downloadOnly(selected()!.url, selected()!.id)}
                />
                <TextButton
                  label="🕒 设为屏保"
                  onPress={() => {
                    ambientUrl.set(selected()!.url);
                    motionVideoPath.set("");
                    selected.set(null);
                    tab.set("ambient");
                  }}
                />
                <TextButton
                  kind="primary"
                  label={applying() ? "设置中…" : "⚡️ 一键设为桌面壁纸"}
                  disabled={applying()}
                  onPress={() => void applyWallpaper(selected()!.url, selected()!.id)}
                />
              </View>
            </View>
          </View>
        </View>
      ) : null}
    </View>
  );
}
