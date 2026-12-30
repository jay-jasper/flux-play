import { Scroll, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { bridge, type MediaItem, type PlatformKey } from "../bridge/engine";
import { VideoStage } from "../components/VideoStage";

const PLATFORM_META: Record<
  PlatformKey,
  { name: string; subtitle: string; routeNote: string }
> = {
  douyin: {
    name: "抖音",
    subtitle: "引力场首页 · 1080p 原生硬解 · 无水印直连 · 双层抗风控签名",
    routeNote: "国内直连",
  },
  tiktok: {
    name: "TikTok",
    subtitle: "For You · WebVTT 多语言字幕 · 海外代理严格隔离",
    routeNote: "海外代理",
  },
  hongguo: {
    name: "红果短剧",
    subtitle: "免登录匿名设备 · 真人短剧/漫剧 · CENC 实时流式解密（零写盘）",
    routeNote: "国内直连",
  },
  bilibili: {
    name: "哔哩哔哩",
    subtitle: "WBI 签名 · 多清晰度 / 多 CDN 容灾 · XML 分段弹幕",
    routeNote: "国内直连",
  },
  youtube: {
    name: "YouTube",
    subtitle: "InnerTube · 多语言字幕 · 章节抽屉 · 海外代理独立通道",
    routeNote: "海外代理",
  },
  renren: {
    name: "人人视频",
    subtitle: "美剧 / 韩剧 / 日剧 / 电影 / 动漫 · 多 CDN 容灾与选集",
    routeNote: "国内直连",
  },
  mytv: {
    name: "影视 TVBox",
    subtitle: "用户自配 TVBox 订阅 / M3U 直播 / OpenList WebDAV（零内置片源）",
    routeNote: "直连/自定义",
  },
  mylive: { name: "聚合直播", subtitle: "", routeNote: "国内直连" },
  fanqie: { name: "番茄小说", subtitle: "", routeNote: "国内直连" },
  ximalaya: { name: "喜马拉雅", subtitle: "", routeNote: "国内直连" },
};

export function VideoFeedMode(props: { platform: PlatformKey }) {
  const items = signal<MediaItem[]>([]);
  const statusMsg = signal<string>("按需懒加载：点击「加载推荐流」发起请求，未操作前零后台流量");
  const currentTitle = signal<string>(`${PLATFORM_META[props.platform].name} 待播区`);
  const currentStreamUrl = signal<string>("本地 flux-stream 代理就绪（零写盘硬解）");

  const meta = PLATFORM_META[props.platform];

  const loadFeed = () => {
    statusMsg.set("正在通过 Rust 内核拉取推荐流...");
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

  const playItem = (item: MediaItem) => {
    currentTitle.set(item.title);
    const res = bridge.resolvePlayback(props.platform, item.id);
    if (res.ok) {
      currentStreamUrl.set(res.data.local_url);
      bridge.loadPlayer("main", res.data.local_url);
      statusMsg.set(
        `已接入本地流代理（${res.data.quality_label}${res.data.has_cenc ? " · CENC 实时解密" : ""}）`,
      );
    } else {
      statusMsg.set(`解析播放源失败：${res.error}`);
    }
  };

  return (
    <View style={{ flex: 1, padding: 18, gap: 12 }}>
      <View style={{ gap: 4 }}>
        <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
          {meta.name}
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {meta.subtitle}
        </Text>
      </View>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, alignItems: "center" }}>
        <Button
          onPress={loadFeed}
          style={{ paddingVertical: 7, paddingHorizontal: 14, borderRadius: 8 }}
          class="bg-primary"
        >
          <Text class="text-primary-foreground" style={{ fontSize: 12 }}>
            加载推荐流
          </Text>
        </Button>
        <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
          {`路由策略：${meta.routeNote}`}
        </Text>
      </View>

      <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
        {statusMsg()}
      </Text>

      <View style={{ flex: 1, flexDirection: "row", gap: 14 }}>
        <View style={{ flex: 2 }}>
          <VideoStage
            playerId="main"
            platformLabel={meta.name}
            title={currentTitle()}
            streamUrl={currentStreamUrl()}
          />
        </View>

        <View
          style={{ flex: 1, padding: 12, borderRadius: 12, borderWidth: 1, gap: 8 }}
          class="bg-card border-border"
        >
          <Text class="text-foreground" style={{ fontSize: 13, fontWeight: "600" }}>
            内容列表
          </Text>
          <Scroll style={{ flex: 1 }}>
            <View style={{ gap: 8 }}>
              {items().length === 0 ? (
                <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                  暂无列表项，点击右上角「加载推荐流」拉取实时数据。
                </Text>
              ) : (
                items().map((item) => (
                  <Button
                    onPress={() => playItem(item)}
                    style={{
                      padding: 10,
                      borderRadius: 8,
                      alignItems: "flex-start",
                    }}
                    class="bg-secondary"
                  >
                    <View style={{ gap: 2 }}>
                      <Text class="text-foreground" style={{ fontSize: 13, fontWeight: "500" }}>
                        {item.title}
                      </Text>
                      <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
                        {item.author}
                      </Text>
                    </View>
                  </Button>
                ))
              )}
            </View>
          </Scroll>
        </View>
      </View>
    </View>
  );
}
