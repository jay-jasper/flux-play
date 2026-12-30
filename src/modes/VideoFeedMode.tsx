import { cleanup, effect, Image, Scroll, signal, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { bridge, type CommentItem, type MediaItem, type PlatformKey } from "../bridge/engine";
import { AppIcon, PLATFORM_ICONS } from "../components/AppIcons";
import { VideoStage } from "../components/VideoStage";
import { triggerLazyWebViewSigner } from "../components/WebViewSignerHost";
import {
  drawerOpen,
  drawerTab,
  navSignalSeq,
  recordWatchHistory,
  showToast,
  toggleFavoriteItem,
  videoViewMode,
  type DrawerTab,
} from "../stores/appStore";
import { glass } from "../styles/glass";

const PLATFORM_META: Record<
  PlatformKey,
  { name: string; subtitle: string; routeNote: string; channels: string[]; sampleDanmaku: string[] }
> = {
  douyin: {
    name: "抖音",
    subtitle: "引力场首页 · 1080p 原生硬解 · 无水印直连 · 双层抗风控签名",
    routeNote: "国内直连",
    channels: ["推荐", "热榜", "科技", "影视", "知识"],
    sampleDanmaku: ["60fps 原生硬解太丝滑了", "零写盘内存占用超低", "双击空格点赞支持"],
  },
  tiktok: {
    name: "TikTok",
    subtitle: "For You · WebVTT 多语言字幕 · 海外代理严格隔离",
    routeNote: "海外代理",
    channels: ["For You", "Following", "Live", "Tech"],
    sampleDanmaku: ["WebVTT auto-translate ready", "Isolated overseas proxy pool"],
  },
  hongguo: {
    name: "红果短剧",
    subtitle: "免登录匿名设备 · 真人短剧/漫剧 · CENC 实时流式解密（零写盘）",
    routeNote: "国内直连",
    channels: ["热播短剧", "精品漫剧", "新剧上新", "排行榜"],
    sampleDanmaku: ["CENC 实时解密秒拖不卡", "免登录直接连播下一季", "画质很清晰"],
  },
  bilibili: {
    name: "哔哩哔哩",
    subtitle: "WBI 签名 · 多清晰度 / 多 CDN 容灾 · XML 分段弹幕",
    routeNote: "国内直连",
    channels: ["推荐", "热门", "动画", "科技", "游戏"],
    sampleDanmaku: ["前方高能预警", "多 CDN 并发起播极快", "名场面打卡"],
  },
  youtube: {
    name: "YouTube",
    subtitle: "InnerTube · 多语言字幕 · 章节抽屉 · 海外代理独立通道",
    routeNote: "海外代理",
    channels: ["Home", "Tech", "Music", "Podcasts"],
    sampleDanmaku: ["Chapters parsed from description", "Dual subtitles enabled"],
  },
  renren: {
    name: "人人视频",
    subtitle: "美剧 / 韩剧 / 日剧 / 电影 / 动漫 · 多 CDN 容灾与选集",
    routeNote: "国内直连",
    channels: ["全部", "美剧", "韩剧", "日剧", "动漫"],
    sampleDanmaku: ["阿里云 CDN 自动容灾", "中英双语字幕同步"],
  },
  mytv: {
    name: "影视 TVBox",
    subtitle: "用户自配 TVBox 订阅 / M3U 直播 / OpenList WebDAV（零内置片源）",
    routeNote: "直连/自定义",
    channels: ["订阅站点", "M3U 频道", "WebDAV 网盘"],
    sampleDanmaku: ["纯本地解析，零内置片源"],
  },
  mylive: { name: "聚合直播", subtitle: "", routeNote: "国内直连", channels: [], sampleDanmaku: [] },
  fanqie: { name: "番茄小说", subtitle: "", routeNote: "国内直连", channels: [], sampleDanmaku: [] },
  ximalaya: { name: "喜马拉雅", subtitle: "", routeNote: "国内直连", channels: [], sampleDanmaku: [] },
};

function fmtCount(n: number): string {
  if (n >= 10000) return `${(n / 10000).toFixed(1)}w`;
  return String(n);
}

export function VideoFeedMode(props: { platform: PlatformKey }) {
  const items = signal<MediaItem[]>([]);
  const activeIndex = signal<number>(0);
  const activeChannel = signal<string>(PLATFORM_META[props.platform].channels[0] ?? "推荐");
  const searchQuery = signal<string>("");
  const subUrl = signal<string>("");
  const statusMsg = signal<string>("按需懒加载：未操作前零后台请求，支持搜索或点击「加载推荐流」");
  const currentTitle = signal<string>(`${PLATFORM_META[props.platform].name} 待播区`);
  const currentStreamUrl = signal<string>("本地 flux-stream 代理就绪（零写盘硬解）");
  const episodes = signal<{ id: string; index: number; title: string }[]>([]);
  const comments = signal<CommentItem[]>([]);
  const commentCursor = signal<string>("");
  const liveDanmaku = signal<string[]>(PLATFORM_META[props.platform].sampleDanmaku);

  const meta = () => PLATFORM_META[props.platform];

  const loadComments = (itemId: string, append = false) => {
    const res = bridge.fetchComments(props.platform, itemId, append ? commentCursor() : "");
    if (res.ok) {
      comments.set(append ? [...comments(), ...res.data.items] : res.data.items);
      commentCursor.set(res.data.next_cursor ?? "");
    }
  };

  const playAt = (idx: number) => {
    const list = items();
    if (list.length === 0) return;
    const bounded = ((idx % list.length) + list.length) % list.length;
    activeIndex.set(bounded);
    const item = list[bounded];
    currentTitle.set(item.title);
    videoViewMode.set("immersive");
    recordWatchHistory(props.platform, item.id, item.title);

    const res = bridge.resolvePlayback(props.platform, item.id);
    if (res.ok) {
      currentStreamUrl.set(res.data.local_url);
      bridge.loadPlayer("main", res.data.local_url);
      statusMsg.set(
        `已接入本地流代理（${res.data.quality_label}${res.data.has_cenc ? " · CENC 实时解密" : ""}）`,
      );
    } else {
      statusMsg.set(`解析播放源提示：${res.error}`);
      if (res.error.includes("anti-bot") || res.error.includes("webview")) {
        triggerLazyWebViewSigner(
          props.platform === "douyin" ? "https://www.douyin.com/" : "https://www.youtube.com/",
        );
      }
    }

    loadComments(item.id, false);

    if (props.platform === "hongguo" || props.platform === "bilibili" || props.platform === "renren") {
      const epRes = bridge.listEpisodes(props.platform, item.id);
      if (epRes.ok) {
        episodes.set(epRes.data);
        if (props.platform === "bilibili" && epRes.data.length > 0) {
          const dmRes = bridge.fetchDanmaku("bilibili", epRes.data[0].id);
          if (dmRes.ok && dmRes.data.length > 0) {
            liveDanmaku.set(dmRes.data.slice(0, 30).map((d) => d.text));
          }
        }
      }
    }
  };

  // React to global ↑ / ↓ keyboard shortcuts
  let lastSeq = navSignalSeq().seq;
  effect(() => {
    const sig = navSignalSeq();
    if (sig.seq !== lastSeq && items().length > 0) {
      lastSeq = sig.seq;
      playAt(activeIndex() + (sig.dir === "next" ? 1 : -1));
    }
  });

  const loadFeed = () => {
    statusMsg.set(`正在通过 Rust 内核拉取 ${meta().name} 推荐流...`);
    const res = bridge.fetchFeed(props.platform);
    if (res.ok) {
      items.set(res.data.items);
      statusMsg.set(`已加载 ${res.data.items.length} 条内容`);
      if (res.data.items.length > 0) {
        currentTitle.set(res.data.items[0].title);
      }
    } else {
      statusMsg.set(`提示：${res.error}`);
    }
  };

  const runSearch = () => {
    const q = searchQuery().trim();
    if (!q) {
      loadFeed();
      return;
    }
    statusMsg.set(`正在搜索「${q}」...`);
    const res = bridge.search(props.platform, q);
    if (res.ok) {
      items.set(res.data.items);
      statusMsg.set(`搜索「${q}」找到 ${res.data.items.length} 条结果`);
    } else {
      statusMsg.set(`搜索提示：${res.error}`);
    }
  };

  const importTvBoxSub = () => {
    const url = subUrl().trim();
    if (!url) {
      showToast("请先输入 TVBox 订阅 JSON 地址");
      return;
    }
    const res = bridge.mytvLoadSubscription(url);
    if (res.ok) {
      statusMsg.set(`已导入 TVBox 订阅：共 ${res.data.site_count} 个站点`);
      showToast(`导入成功：${res.data.site_count} 个站点`);
    } else {
      statusMsg.set(`订阅导入失败：${res.error}`);
    }
  };

  // Auto-load real feed shortly after entering a platform (cancelled if unmounted quickly).
  const autoTimer = setTimeout(() => {
    if (items().length === 0 && (props.platform === "bilibili" || props.platform === "douyin")) {
      loadFeed();
    }
  }, 150);
  cleanup(() => clearTimeout(autoTimer));

  return (
    <View style={{ flex: 1, padding: videoViewMode() === "immersive" ? 10 : 16, gap: 12 }}>
      {/* Discover Mode: Floating Search + Channel Ribbon (Hidden completely in Immersive Watch Mode for 100% cinema) */}
      {() =>
        videoViewMode() === "gravity" ? (
          <View style={{ gap: 8 }}>
            <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, alignItems: "center" }}>
              <View style={{ flex: 1, minWidth: 220 }}>
                <Input
                  value={searchQuery()}
                  placeholder={`探索 ${meta().name} · 输入关键词回车即搜...`}
                  onChange={(e) => searchQuery.set(e.value)}
                  onSubmit={() => runSearch()}
                  style={{
                    paddingVertical: 9,
                    paddingHorizontal: 16,
                    borderRadius: 999,
                    fontSize: 13,
                    ...glass().glassPill,
                  }}
                  class="text-foreground"
                />
              </View>
              <Button
                onPress={runSearch}
                style={{ paddingVertical: 8, paddingHorizontal: 14, borderRadius: 999, ...glass().glassPill }}
              >
                <Text class="text-foreground" style={{ fontSize: 12, fontWeight: "600" }}>
                  搜索
                </Text>
              </Button>
              <Button
                onPress={loadFeed}
                style={{ paddingVertical: 8, paddingHorizontal: 15, borderRadius: 999, ...glass().prismActive }}
              >
                <Text class="text-primary-foreground" style={{ fontSize: 12, fontWeight: "700" }}>
                  刷新推荐
                </Text>
              </Button>

              {meta().channels.map((ch) => (
                <Button
                  selected={activeChannel() === ch}
                  onPress={() => {
                    activeChannel.set(ch);
                    showToast(`${meta().name} · 切换频道：${ch}`);
                  }}
                  style={{
                    paddingVertical: 7,
                    paddingHorizontal: 12,
                    borderRadius: 999,
                    ...(activeChannel() === ch ? glass().prismActive : glass().glassPill),
                  }}
                >
                  <Text
                    class={activeChannel() === ch ? "text-primary-foreground" : "text-foreground"}
                    style={{ fontSize: 11, fontWeight: "600" }}
                  >
                    {ch}
                  </Text>
                </Button>
              ))}
            </View>

            {/* TVBox custom subscription bar */}
            {props.platform === "mytv" ? (
              <View style={{ flexDirection: "row", gap: 8, alignItems: "center" }}>
                <View style={{ flex: 1 }}>
                  <Input
                    value={subUrl()}
                    placeholder="输入用户自配 TVBox 订阅 JSON 或 M3U 地址 (https://...)"
                    onChange={(e) => subUrl.set(e.value)}
                    onSubmit={() => importTvBoxSub()}
                    style={{
                      paddingVertical: 8,
                      paddingHorizontal: 14,
                      borderRadius: 999,
                      fontSize: 12,
                      ...glass().glassPill,
                    }}
                    class="text-foreground"
                  />
                </View>
                <Button
                  onPress={importTvBoxSub}
                  style={{ paddingVertical: 8, paddingHorizontal: 13, borderRadius: 999, ...glass().prismActive }}
                >
                  <Text class="text-primary-foreground" style={{ fontSize: 12, fontWeight: "600" }}>
                    导入 JSON
                  </Text>
                </Button>
                <Button
                  onPress={() => {
                    const url = subUrl().trim();
                    if (!url) return showToast("请先输入 M3U 直播源地址");
                    const res = bridge.mytvLoadM3u(url);
                    if (res.ok) {
                      statusMsg.set(`已导入 M3U 频道：共 ${res.data.channel_count} 个`);
                      loadFeed();
                    } else {
                      statusMsg.set(`M3U 导入失败：${res.error}`);
                    }
                  }}
                  style={{ paddingVertical: 8, paddingHorizontal: 13, borderRadius: 999, ...glass().glassPill }}
                >
                  <Text class="text-foreground" style={{ fontSize: 12 }}>
                    导入 M3U
                  </Text>
                </Button>
                <Button
                  onPress={() => {
                    const url = subUrl().trim();
                    if (!url) return showToast("请先输入 OpenList / WebDAV 地址");
                    const res = bridge.mytvListWebdav(url);
                    if (res.ok) {
                      statusMsg.set(`WebDAV 目录读取成功：共 ${res.data.length} 项`);
                    } else {
                      statusMsg.set(`WebDAV 读取失败：${res.error}`);
                    }
                  }}
                  style={{ paddingVertical: 8, paddingHorizontal: 13, borderRadius: 999, ...glass().glassPill }}
                >
                  <Text class="text-foreground" style={{ fontSize: 12 }}>
                    浏览 WebDAV
                  </Text>
                </Button>
              </View>
            ) : null}
          </View>
        ) : null
      }

      {/* Main Spatial Canvas: Cinematic Hero + Poster Gallery vs 100% Full-Bleed Watch Stage */}
      {() =>
        videoViewMode() === "gravity" ? (
          <Scroll style={{ flex: 1 }}>
            <View style={{ gap: 16 }}>
              {() => {
                const list = items();
                if (list.length === 0) {
                  return (
                    <View
                      style={{
                        padding: 32,
                        borderRadius: 24,
                        gap: 14,
                        ...glass().glassCard,
                        backgroundImage:
                          "linear-gradient(135deg, rgba(37, 244, 238, 0.10) 0%, rgba(254, 44, 85, 0.10) 55%, rgba(124, 92, 255, 0.12) 100%)",
                      }}
                    >
                      <View style={{ flexDirection: "row", alignItems: "center", gap: 10 }}>
                        <AppIcon src={PLATFORM_ICONS[props.platform]} size={34} />
                        <View style={{ gap: 2 }}>
                          <Text class="text-foreground" style={{ fontSize: 22, fontWeight: "700" }}>
                            {`${meta().name} · 空间影院已就绪`}
                          </Text>
                          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                            {`${meta().routeNote} · ${meta().subtitle}`}
                          </Text>
                        </View>
                      </View>
                      <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                        {statusMsg()}
                      </Text>
                      <View style={{ flexDirection: "row", gap: 10 }}>
                        <Button
                          onPress={loadFeed}
                          style={{ paddingVertical: 10, paddingHorizontal: 20, borderRadius: 999, ...glass().prismActive }}
                        >
                          <Text class="text-primary-foreground" style={{ fontSize: 13, fontWeight: "700" }}>
                            立即探索推荐流
                          </Text>
                        </Button>
                        <Button
                          onPress={() => videoViewMode.set("immersive")}
                          style={{ paddingVertical: 10, paddingHorizontal: 20, borderRadius: 999, ...glass().glassPill }}
                        >
                          <Text class="text-foreground" style={{ fontSize: 13, fontWeight: "600" }}>
                            进入无界舞台
                          </Text>
                        </Button>
                      </View>
                    </View>
                  );
                }

                const hero = list[0];
                const rest = list.slice(1);
                return (
                  <View style={{ gap: 16 }}>
                    {/* Cinematic Hero Spotlight Card */}
                    <Button
                      onPress={() => playAt(0)}
                      style={{
                        padding: 18,
                        borderRadius: 24,
                        flexDirection: "row",
                        alignItems: "center",
                        gap: 18,
                        ...glass().glassCard,
                        backgroundImage:
                          "linear-gradient(125deg, rgba(37, 244, 238, 0.12) 0%, rgba(254, 44, 85, 0.12) 60%, rgba(124, 92, 255, 0.14) 100%)",
                      }}
                    >
                      {hero.cover_url ? (
                        <Image
                          src={hero.cover_url}
                          style={{ width: 320, height: 180, borderRadius: 16 }}
                        />
                      ) : null}
                      <View style={{ flex: 1, minWidth: 200, gap: 8, alignItems: "flex-start" }}>
                        <View style={{ paddingVertical: 3, paddingHorizontal: 10, borderRadius: 999, ...glass().glassPill }}>
                          <Text class="text-primary" style={{ fontSize: 11, fontWeight: "700" }}>
                            {`精选聚焦 · ${meta().name}`}
                          </Text>
                        </View>
                        <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
                          {hero.title}
                        </Text>
                        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                          {`${hero.author} · 赞 ${fmtCount(hero.like_count)}${hero.episode_count ? ` · 共 ${hero.episode_count} 集` : ""}`}
                        </Text>
                        <View style={{ paddingVertical: 7, paddingHorizontal: 16, borderRadius: 999, ...glass().prismActive }}>
                          <Text class="text-primary-foreground" style={{ fontSize: 12, fontWeight: "700" }}>
                            立即播放 ▶
                          </Text>
                        </View>
                      </View>
                    </Button>

                    {/* Edge-to-Edge Visual Poster Grid */}
                    <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 14 }}>
                      {rest.map((item, idx) => (
                        <Button
                          onPress={() => playAt(idx + 1)}
                          style={{
                            width: 256,
                            padding: 10,
                            borderRadius: 20,
                            alignItems: "flex-start",
                            gap: 8,
                            ...glass().glassCard,
                          }}
                        >
                          <View style={{ gap: 7, width: 234 }}>
                            {item.cover_url ? (
                              <Image
                                src={item.cover_url}
                                style={{ width: 234, height: 132, borderRadius: 13 }}
                              />
                            ) : null}
                            <Text class="text-foreground" style={{ fontSize: 13, fontWeight: "600" }}>
                              {item.title}
                            </Text>
                            <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
                              {`${item.author} · 赞 ${fmtCount(item.like_count)}`}
                            </Text>
                            {item.episode_count ? (
                              <Text class="text-primary" style={{ fontSize: 11, fontWeight: "600" }}>
                                {`共 ${item.episode_count} 集 · 免登录连播`}
                              </Text>
                            ) : null}
                          </View>
                        </Button>
                      ))}
                    </View>
                  </View>
                );
              }}
            </View>
          </Scroll>
        ) : (
          <View style={{ flex: 1, flexDirection: "row", gap: 10, minWidth: 0, minHeight: 0 }}>
            <View style={{ flex: 2, minWidth: 0, minHeight: 0, overflow: "hidden" }}>
              <VideoStage
                playerId="main"
                platformLabel={meta().name}
                title={currentTitle()}
                streamUrl={currentStreamUrl()}
                danmaku={liveDanmaku()}
                onPrev={() => playAt(activeIndex() - 1)}
                onNext={() => playAt(activeIndex() + 1)}
                onFavorite={() => {
                  const cur = items()[activeIndex()];
                  const cat = props.platform === "hongguo" || props.platform === "renren" ? "drama" : "video";
                  toggleFavoriteItem(
                    cat,
                    props.platform,
                    cur?.id ?? `${props.platform}-pinned`,
                    cur?.title ?? currentTitle(),
                    cur?.author ?? meta().name,
                  );
                }}
                onDownload={() => {
                  const url = currentStreamUrl();
                  if (!url.startsWith("http://") && !url.startsWith("https://")) {
                    showToast("请先点击条目解析播放流后再下载无水印视频");
                    return;
                  }
                  const res = bridge.startDownload(props.platform, currentTitle(), url);
                  if (res.ok) {
                    showToast(`已加入下载队列：${res.data.title}`);
                  } else {
                    showToast(`下载失败：${res.error}`);
                  }
                }}
              />
            </View>

            {() =>
              drawerOpen() ? (
                <View
                  style={{ flex: 1, minWidth: 0, maxWidth: 240, minHeight: 0, padding: 12, borderRadius: 18, gap: 10, ...glass().glassCard }}
                >
                  <View style={{ flexDirection: "row", gap: 4, flexWrap: "wrap" }}>
                    {(
                      [
                        { id: "playlist", label: "队列" },
                        { id: "episodes", label: "选集" },
                        { id: "comments", label: "评论" },
                        { id: "danmaku", label: "弹幕" },
                      ] as { id: DrawerTab; label: string }[]
                    ).map((t) => (
                      <Button
                        selected={drawerTab() === t.id}
                        onPress={() => drawerTab.set(t.id)}
                        style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 7 }}
                        class="bg-secondary selected:bg-primary"
                      >
                        <Text class="text-foreground" style={{ fontSize: 11 }}>
                          {t.label}
                        </Text>
                      </Button>
                    ))}
                  </View>

                  <Scroll style={{ flex: 1 }}>
                    {() =>
                      drawerTab() === "playlist" ? (
                        <View style={{ gap: 6 }}>
                          {items().length === 0 ? (
                            <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                              播放队列为空，点击「加载推荐流」填充列表。
                            </Text>
                          ) : (
                            items().map((item, idx) => (
                              <Button
                                selected={activeIndex() === idx}
                                onPress={() => playAt(idx)}
                                style={{ padding: 9, borderRadius: 8, alignItems: "flex-start" }}
                                class="bg-secondary selected:bg-primary"
                              >
                                <View style={{ gap: 2 }}>
                                  <Text class="text-foreground" style={{ fontSize: 12, fontWeight: "500" }}>
                                    {item.title}
                                  </Text>
                                  <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
                                    {item.author}
                                  </Text>
                                </View>
                              </Button>
                            ))
                          )}
                        </View>
                      ) : drawerTab() === "episodes" ? (
                        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
                          {episodes().length === 0 ? (
                            <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                              当前条目暂无分集目录（红果短剧 / B 站多 P / 人人剧集加载后自动展示）。
                            </Text>
                          ) : (
                            episodes().map((ep) => (
                              <Button
                                onPress={() => {
                                  const cur = items()[activeIndex()];
                                  if (!cur) return;
                                  const res = bridge.resolvePlayback(props.platform, cur.id, ep.id);
                                  if (res.ok) {
                                    currentTitle.set(`${cur.title} · ${ep.title}`);
                                    currentStreamUrl.set(res.data.local_url);
                                    bridge.loadPlayer("main", res.data.local_url);
                                    showToast(`已切换至 ${ep.title}`);
                                  }
                                }}
                                style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8 }}
                                class="bg-secondary"
                              >
                                <Text class="text-foreground" style={{ fontSize: 12 }}>
                                  {ep.title}
                                </Text>
                              </Button>
                            ))
                          )}
                        </View>
                      ) : drawerTab() === "danmaku" ? (
                        <View style={{ gap: 6 }}>
                          {meta().sampleDanmaku.map((d) => (
                            <View style={{ padding: 8, borderRadius: 8 }} class="bg-secondary">
                              <Text class="text-foreground" style={{ fontSize: 12 }}>
                                {d}
                              </Text>
                            </View>
                          ))}
                        </View>
                      ) : (
                        <View style={{ gap: 8 }}>
                          {comments().length === 0 ? (
                            <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                              评论区按需拉取，播放条目后自动展示热门评论与点赞数。
                            </Text>
                          ) : (
                            comments().map((c) => (
                              <View style={{ padding: 8, borderRadius: 8, gap: 2 }} class="bg-secondary">
                                <Text class="text-foreground" style={{ fontSize: 12, fontWeight: "600" }}>
                                  {`${c.author} · 赞 ${c.like_count}`}
                                </Text>
                                <Text class="text-foreground" style={{ fontSize: 12 }}>
                                  {c.text}
                                </Text>
                              </View>
                            ))
                          )}
                          {commentCursor() ? (
                            <Button
                              onPress={() => {
                                const cur = items()[activeIndex()];
                                if (cur) loadComments(cur.id, true);
                              }}
                              style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 7 }}
                              class="bg-secondary"
                            >
                              <Text class="text-foreground" style={{ fontSize: 11 }}>
                                加载更多评论
                              </Text>
                            </Button>
                          ) : null}
                        </View>
                      )
                    }
                  </Scroll>
                </View>
              ) : null
            }
          </View>
        )
      }
    </View>
  );
}
