import { Image, Scroll, Text, Video, View, cleanup, signal, untracked, windowSize } from "nsh";
import { Button } from "nsh/base";
import { FileDialog, openPath } from "nsh/desktop";
import { api, message, type WallpaperItem } from "../bridge/engine";
import { say } from "../stores/app";
import { openProxy, unreached } from "../stores/reach";
import { applyWallpaper, applying, chooseTarget, favs, forgetWalls, importWalls, loadMonitors, localWalls, monitors, pickWall, rotateMins, setRotate, targetMonitor, toggleFav } from "../stores/wallpaper";
import { glass } from "../ui/glass";
import { BOTTOM, Header, IconButton, Loading, Notice, SearchBox, Tabs, TextButton, roomLeft, roomRight, underHeader } from "../ui/kit";
import { fileUrl } from "../utils/format";

type WallTab = "browse" | "ambient" | "library";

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
const far = () => unreached(error(), source());
/** The one that is shown large. */
export const selected = signal<WallpaperItem | null>(null);
const downloading = signal(false);

const ambientUrl = signal("");
const motionVideoPath = signal("");
const showAmbientClock = signal(true);
const clockText = signal("");
let motionRef: { seek: (s: number) => void } | null = null;

let run = 0;
/** What was asked for last, to ask again when it failed. */
let last: [page: number, append: boolean] = [1, false];
async function fetchWalls(to = 1, append = false) {
  const mine = ++run;
  last = [to, append];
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
      to,
    );
    // The user chose otherwise meanwhile.
    if (mine !== run) return;
    page.set(to);
    items.set(append ? [...untracked(items), ...res] : res);
    if (!untracked(ambientUrl) && res[0]) ambientUrl.set(res[0].url);
  } catch (e) {
    if (mine === run) error.set(message(e));
  } finally {
    if (mine === run) loading.set(false);
  }
}

/** Others are wanted: those that are there do not stand for them. */
function anew() {
  items.set([]);
  return fetchWalls();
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
    importWalls(imgs);
    say(`已导入 ${imgs.length} 张本地壁纸`);
  } catch (e) {
    say(message(e));
  }
}

async function pickMotionVideo() {
  try {
    const path = await FileDialog.openFile({
      title: "选择要循环播放的视频",
      buttonLabel: "播放",
      filters: [{ name: "视频", extensions: ["mp4", "mov", "m4v"] }],
    });
    if (!path) return;
    motionVideoPath.set(fileUrl(path));
    tab.set("ambient");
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

/** Wallpapers of several sites and of this computer, set on the desktop or changing by themselves; and a clock page with a picture or a video behind it. */
export function WallpaperScreen() {
  const width = () => Math.min(1140, windowSize().width - roomLeft() - roomRight());

  void loadMonitors();
  if (untracked(items).length === 0 && !untracked(loading)) void anew();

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
              { value: "browse", title: "找壁纸" },
              { value: "ambient", title: "时钟页" },
              { value: "library", title: `我的壁纸 ${favs().length + localWalls().length}` },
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
                void anew();
              }}
              width={210}
            />
            <IconButton icon="refresh" label="刷新" onPress={() => void fetchWalls()} />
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
          <TextButton kind="primary" label="选择背景视频" onPress={() => void pickMotionVideo()} />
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
                    <TextButton label="用视频作背景" onPress={() => void pickMotionVideo()} />
                    {motionVideoPath() ? (
                      <TextButton label="换回图片" onPress={() => motionVideoPath.set("")} />
                    ) : null}
                    <TextButton
                      label="换一张背景"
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
                      <TextButton kind="primary" label="设为桌面壁纸" disabled={applying()} onPress={() => void applyWallpaper(untracked(ambientUrl), "ambient")} />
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
                  label="随机换一张桌面壁纸"
                  disabled={applying() || (favs().length === 0 && localWalls().length === 0)}
                  onPress={() => {
                    const pick = pickWall();
                    if (pick) void applyWallpaper(pick.url, pick.name);
                  }}
                />
                {localWalls().length > 0 ? <TextButton label="清空导入列表" onPress={forgetWalls} /> : null}
              </View>
              <View class="flex-row flex-wrap items-center" style={{ gap: 8 }}>
                <Text class="text-[12px] text-muted-foreground">自动更换（应用开着时）：</Text>
                {[0, 15, 30, 60].map((m) => (
                  <TextButton
                    kind={rotateMins() === m ? "primary" : undefined}
                    label={m === 0 ? "关闭" : `每 ${m} 分钟`}
                    onPress={() => setRotate(m)}
                  />
                ))}
                <Text class="text-[12px] text-muted-foreground" style={{ marginLeft: 8 }}>目标显示器：</Text>
                {monitors().map((mon) => (
                  <TextButton
                    kind={targetMonitor() === mon.index ? "primary" : undefined}
                    label={mon.name}
                    onPress={() => chooseTarget(mon.index)}
                  />
                ))}
              </View>
            </View>
            <View class="flex-row flex-wrap" style={{ gap: 12 }}>
              {favs().map((w) => (
                <Button
                  accessibilityLabel={`${w.resolution} 详情`}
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
                  accessibilityLabel={`把 ${p.split(/[\\/]/).at(-1) ?? p} 设为壁纸`}
                  onPress={() => void applyWallpaper(p, "local")}
                  style={{ ...glass("panel"), width: "32%", borderRadius: 16, overflow: "hidden" }}
                >
                  <Image src={fileUrl(p)} style={{ width: "100%", height: 170, objectFit: "cover" }} />
                  <View class="flex-row items-center justify-between" style={{ padding: 10 }}>
                    <Text class="text-[12px] text-foreground line-clamp-1">{p.split(/[\\/]/).at(-1) ?? p}</Text>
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
                    void anew();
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
                      void anew();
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
                        void anew();
                      }}
                    />
                    <Tabs
                      items={RESOLUTIONS}
                      value={atleast()}
                      onChange={(v) => {
                        atleast.set(v);
                        void anew();
                      }}
                    />
                    <Tabs
                      items={RATIOS}
                      value={ratios()}
                      onChange={(v) => {
                        ratios.set(v);
                        void anew();
                      }}
                    />
                  </View>
                  <View class="flex-row flex-wrap items-center" style={{ gap: 8 }}>
                    <Text class="text-[12px] text-muted-foreground">主色调：</Text>
                    {COLORS.map((c) => (
                      <Button
                        accessibilityLabel={`主色调：${c.name}`}
                        selected={color() === c.hex}
                        onPress={() => {
                          color.set(c.hex);
                          void anew();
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
            ) : error() && items().length === 0 ? (
              <View style={{ ...glass("panel"), borderRadius: 20, padding: 24, alignItems: "center", gap: 8 }}>
                <Text class="text-[14px] font-semibold text-foreground">{far()?.title ?? "壁纸没能加载"}</Text>
                <Text class="text-[13px] text-muted-foreground text-center" style={{ maxWidth: 440, lineHeight: 20 }}>{far() ? `${far()!.detail}Bing 的壁纸可以直接看。` : error()}</Text>
                <View class="flex-row" style={{ gap: 8 }}>
                  <TextButton kind="primary" label="看 Bing 的壁纸" onPress={() => { source.set("bing"); void anew(); }} />
                  <TextButton label="重试" onPress={() => void fetchWalls(...last)} />
                  {far() ? <TextButton label="代理设置" onPress={openProxy} /> : null}
                </View>
              </View>
            ) : items().length === 0 ? (
              <Notice title="没有找到壁纸" detail="换个词或放宽筛选再试。" />
            ) : (
              <>
                <View class="flex-row flex-wrap" style={{ gap: 12 }}>
                  {items().map((w) => (
                    <Button
                      accessibilityLabel={`${w.resolution} ${w.category}`}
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
                {error() ? (
                  <View class="flex-row items-center justify-center" style={{ gap: 10 }}>
                    <Text class="text-[13px] text-destructive">{far()?.short ?? error()}</Text>
                    <TextButton label="重试" onPress={() => void fetchWalls(...last)} />
                  </View>
                ) : null}
                <View class="flex-row items-center justify-center" style={{ gap: 10, paddingTop: 6 }}>
                  <TextButton label="上一页" disabled={page() <= 1 || loading()} onPress={() => void fetchWalls(untracked(page) - 1)} />
                  <Text class="text-[13px] text-muted-foreground tabular-nums">{`第 ${page()} 页`}</Text>
                  <TextButton label="下一页" disabled={loading()} onPress={() => void fetchWalls(untracked(page) + 1)} />
                  <TextButton kind="primary" label={loading() ? "加载中…" : "追加加载更多"} disabled={loading()} onPress={() => void fetchWalls(untracked(page) + 1, true)} />
                </View>
              </>
            )}
          </Scroll>
        )
      }

      {selected() ? (
        <View
          testID="wallpaper"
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
                    onPress={() => chooseTarget(mon.index)}
                  />
                ))}
                {selected()!.colors.map((hex) => (
                  <View style={{ width: 18, height: 18, borderRadius: 9, backgroundColor: hex, borderWidth: 1, borderColor: "rgba(255,255,255,0.2)" }} />
                ))}
              </View>
              <View class="flex-row flex-wrap" style={{ gap: 8 }}>
                <TextButton
                  label={favs().some((f) => f.id === selected()!.id) ? "取消收藏" : "收藏"}
                  onPress={() => toggleFav(untracked(selected)!)}
                />
                <TextButton
                  label={downloading() ? "正在下载" : "只下载原图"}
                  disabled={downloading()}
                  onPress={() => void downloadOnly(selected()!.url, selected()!.id)}
                />
                <TextButton
                  label="放到时钟页"
                  onPress={() => {
                    ambientUrl.set(selected()!.url);
                    motionVideoPath.set("");
                    selected.set(null);
                    tab.set("ambient");
                  }}
                />
                <TextButton
                  kind="primary"
                  label={applying() ? "正在设置" : "设为桌面壁纸"}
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
