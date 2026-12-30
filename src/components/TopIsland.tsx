import { LayoutAnimation, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import type { ModeKey } from "../bridge/engine";
import { AppIcon, MODE_ICONS, UI_ICONS } from "./AppIcons";
import {
  activeLiveSub,
  activeMode,
  activeSubSection,
  commandPaletteOpen,
  loginModalPlatform,
  platformSwitcherOpen,
  selectMode,
  shortcutsOpen,
  theaterMode,
  themeMode,
  toggleStealthMode,
  toggleTheme,
  videoViewMode,
} from "../stores/appStore";
import { glass } from "../styles/glass";

const trafficHover = signal<boolean>(false);
let hideTimer: ReturnType<typeof setTimeout> | null = null;

function setTrafficVisible(next: boolean) {
  if (hideTimer) {
    clearTimeout(hideTimer);
    hideTimer = null;
  }
  if (next) {
    if (!trafficHover()) {
      try {
        LayoutAnimation.configureNext(
          LayoutAnimation.create(180, LayoutAnimation.Types.easeInEaseOut, LayoutAnimation.Properties.opacity),
        );
      } catch {}
      trafficHover.set(true);
    }
  } else {
    hideTimer = setTimeout(() => {
      hideTimer = null;
      if (trafficHover()) {
        try {
          LayoutAnimation.configureNext(
            LayoutAnimation.create(200, LayoutAnimation.Types.easeInEaseOut, LayoutAnimation.Properties.opacity),
          );
        } catch {}
        trafficHover.set(false);
      }
    }, 220);
  }
}

const MODE_LABELS: Record<ModeKey, string> = {
  douyin: "抖音",
  tiktok: "TikTok",
  hongguo: "红果短剧",
  bilibili: "哔哩哔哩",
  youtube: "YouTube",
  renren: "人人视频",
  mytv: "影视 TVBox",
  mylive: "聚合直播",
  fanqie: "番茄小说",
  ximalaya: "喜马拉雅",
  library: "历史与收藏",
  downloads: "下载管理",
  plugins: "插件市场",
  settings: "设置与诊断",
};

interface SegmentItem {
  id: string;
  label: string;
  active: () => boolean;
  onPress: () => void;
}

function getCenterSegments(mode: ModeKey): SegmentItem[] {
  if (mode === "mylive") {
    return [
      { id: "douyu", label: "斗鱼", active: () => activeLiveSub() === "douyu", onPress: () => activeLiveSub.set("douyu") },
      { id: "huya", label: "虎牙", active: () => activeLiveSub() === "huya", onPress: () => activeLiveSub.set("huya") },
      { id: "bilibili", label: "B站直播", active: () => activeLiveSub() === "bilibili", onPress: () => activeLiveSub.set("bilibili") },
      { id: "douyin", label: "抖音直播", active: () => activeLiveSub() === "douyin", onPress: () => activeLiveSub.set("douyin") },
    ];
  }
  if (mode === "fanqie") {
    return [
      { id: "home", label: "免费书城", active: () => activeSubSection() === "home", onPress: () => activeSubSection.set("home") },
      { id: "shelf", label: "我的书架", active: () => false, onPress: () => selectMode("library") },
    ];
  }
  if (mode === "ximalaya") {
    return [
      { id: "home", label: "有声推荐", active: () => activeSubSection() === "home", onPress: () => activeSubSection.set("home") },
      { id: "albums", label: "收藏专辑", active: () => false, onPress: () => selectMode("library") },
    ];
  }
  if (mode === "library" || mode === "downloads" || mode === "plugins" || mode === "settings") {
    return [
      { id: "lib", label: "历史与收藏", active: () => mode === "library", onPress: () => selectMode("library") },
      { id: "dl", label: "下载管理", active: () => mode === "downloads", onPress: () => selectMode("downloads") },
      { id: "pl", label: "插件市场", active: () => mode === "plugins", onPress: () => selectMode("plugins") },
      { id: "st", label: "设置", active: () => mode === "settings", onPress: () => selectMode("settings") },
    ];
  }

  // Video / Drama / TV platforms: spatial 2-mode focus (Discover Gallery vs Fullscreen Stage)
  return [
    {
      id: "gravity",
      label: mode === "hongguo" ? "双星画廊" : "发现画廊",
      active: () => videoViewMode() === "gravity",
      onPress: () => {
        activeSubSection.set("home");
        videoViewMode.set("gravity");
      },
    },
    {
      id: "immersive",
      label: "沉浸播放",
      active: () => videoViewMode() === "immersive",
      onPress: () => videoViewMode.set("immersive"),
    },
  ];
}

/**
 * Spatial Top Floating Dynamic Island (replaces traditional left sidebar).
 * Gives 100% horizontal space to the media canvas while keeping platform switching,
 * view modes, and global utilities one click away in floating Liquid Glass capsules.
 */
export function TopIsland() {
  if (theaterMode()) {
    return <View />;
  }

  const mode = activeMode();
  const g = glass();
  const canLogin =
    mode === "douyin" ||
    mode === "bilibili" ||
    mode === "tiktok" ||
    mode === "youtube" ||
    mode === "ximalaya";

  return (
    <View
      style={{
        height: 52,
        flexShrink: 0,
        paddingHorizontal: 10,
        paddingTop: 8,
        paddingBottom: 4,
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "space-between",
        gap: 6,
      }}
    >
      {/* Left Cluster: Isolated Traffic-Light Hover Zone + Platform Orb Pill */}
      <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
        {/* Dedicated traffic-light hover capsule: strictly separate from clickable buttons */}
        <View
          desktop={{ windowDrag: true }}
          onMouseEnter={() => setTrafficVisible(true)}
          onMouseLeave={() => setTrafficVisible(false)}
          style={{
            height: 32,
            paddingHorizontal: 6,
            borderRadius: 999,
            flexDirection: "row",
            alignItems: "center",
            justifyContent: "center",
          }}
        >
          {() =>
            trafficHover() ? (
              <View style={{ flexDirection: "row", alignItems: "center", gap: 7 }}>
                <View
                  desktop={{ windowControl: "close", windowDrag: false }}
                  style={{ width: 12, height: 12, borderRadius: 6, backgroundColor: "#FF5F57", borderWidth: 0.5, borderColor: "#E0443E" }}
                />
                <View
                  desktop={{ windowControl: "minimize", windowDrag: false }}
                  style={{ width: 12, height: 12, borderRadius: 6, backgroundColor: "#FEBC2E", borderWidth: 0.5, borderColor: "#DEA123" }}
                />
                <View
                  desktop={{ windowControl: "maximize", windowDrag: false }}
                  style={{ width: 12, height: 12, borderRadius: 6, backgroundColor: "#28C840", borderWidth: 0.5, borderColor: "#1AAB29" }}
                />
              </View>
            ) : (
              <View style={{ flexDirection: "row", alignItems: "center", gap: 4 }}>
                <View style={{ width: 6, height: 6, borderRadius: 3, backgroundColor: g.hairlineColor }} />
                <View style={{ width: 6, height: 6, borderRadius: 3, backgroundColor: g.hairlineColor }} />
                <View style={{ width: 6, height: 6, borderRadius: 3, backgroundColor: g.hairlineColor }} />
              </View>
            )
          }
        </View>

        {/* Active Platform Switcher Orb: click ALWAYS opens Spatial Portal */}
        <Button
          accessibilityLabel="切换平台启动器"
          desktop={{ windowDrag: false }}
          onPress={() => platformSwitcherOpen.update((v) => !v)}
          style={{
            height: 34,
            paddingHorizontal: 10,
            borderRadius: 999,
            flexDirection: "row",
            alignItems: "center",
            gap: 6,
            ...g.sidebarPanel,
            borderColor: g.accentBorder,
          }}
        >
          <AppIcon src={MODE_ICONS[mode]} size={18} />
          <Text class="text-foreground" style={{ fontSize: 13, fontWeight: "700" }}>
            {MODE_LABELS[mode]}
          </Text>
          <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
            ▾ ⌘P
          </Text>
        </Button>
      </View>

      {/* Flexible empty window drag spacer */}
      <View desktop={{ windowDrag: true }} style={{ flex: 1, minWidth: 2, height: 32 }} />

      {/* Center Spatial Segmented Island: 100% tailored to the active platform */}
      <View
        style={{
          height: 34,
          padding: 3,
          borderRadius: 999,
          flexDirection: "row",
          alignItems: "center",
          gap: 2,
          ...g.sidebarPanel,
        }}
      >
        {getCenterSegments(mode).map((seg) => {
          const isActive = seg.active();
          return (
            <Button
              selected={isActive}
              desktop={{ windowDrag: false }}
              onPress={seg.onPress}
              style={{
                height: 26,
                paddingHorizontal: 10,
                borderRadius: 999,
                alignItems: "center",
                justifyContent: "center",
                ...(isActive ? g.prismActive : {}),
              }}
            >
              <Text
                class={isActive ? "text-primary-foreground" : "text-foreground"}
                style={{ fontSize: 12, fontWeight: isActive ? "700" : "500" }}
              >
                {seg.label}
              </Text>
            </Button>
          );
        })}
      </View>

      {/* Flexible empty window drag spacer */}
      <View desktop={{ windowDrag: true }} style={{ flex: 1, minWidth: 2, height: 32 }} />

      {/* Right Utility Glass Capsule */}
      <View style={{ flexDirection: "row", alignItems: "center", gap: 5 }}>
        {canLogin ? (
          <Button
            desktop={{ windowDrag: false }}
            onPress={() => loginModalPlatform.set(mode)}
            style={{
              height: 30,
              paddingHorizontal: 9,
              borderRadius: 999,
              alignItems: "center",
              justifyContent: "center",
              ...g.prismActive,
            }}
          >
            <Text class="text-primary-foreground" style={{ fontSize: 11, fontWeight: "700" }}>
              登录
            </Text>
          </Button>
        ) : null}

        <View
          style={{
            height: 34,
            paddingHorizontal: 4,
            borderRadius: 999,
            flexDirection: "row",
            alignItems: "center",
            gap: 2,
            ...g.sidebarPanel,
          }}
        >
          <Button
            accessibilityLabel="快捷命令面板"
            desktop={{ windowDrag: false }}
            onPress={() => commandPaletteOpen.set(true)}
            style={{ width: 25, height: 25, borderRadius: 13, alignItems: "center", justifyContent: "center" }}
          >
            <AppIcon src={UI_ICONS.search} size={13} />
          </Button>
          <Button
            accessibilityLabel="切换主题"
            desktop={{ windowDrag: false }}
            onPress={toggleTheme}
            style={{ width: 25, height: 25, borderRadius: 13, alignItems: "center", justifyContent: "center" }}
          >
            <AppIcon src={themeMode() === "dark" ? UI_ICONS.themeLight : UI_ICONS.themeDark} size={13} />
          </Button>
          <Button
            accessibilityLabel="快捷键速查"
            desktop={{ windowDrag: false }}
            onPress={() => shortcutsOpen.set(true)}
            style={{ width: 25, height: 25, borderRadius: 13, alignItems: "center", justifyContent: "center" }}
          >
            <AppIcon src={UI_ICONS.shortcuts} size={13} />
          </Button>
          <Button
            accessibilityLabel="隐身模式"
            desktop={{ windowDrag: false }}
            onPress={toggleStealthMode}
            style={{ width: 25, height: 25, borderRadius: 13, alignItems: "center", justifyContent: "center" }}
          >
            <AppIcon src={UI_ICONS.stealth} size={13} />
          </Button>
          <Button
            accessibilityLabel="设置与诊断"
            desktop={{ windowDrag: false }}
            selected={mode === "settings"}
            onPress={() => selectMode("settings")}
            style={{
              width: 25,
              height: 25,
              borderRadius: 13,
              alignItems: "center",
              justifyContent: "center",
              ...(mode === "settings" ? g.prismActive : {}),
            }}
          >
            <AppIcon src={UI_ICONS.settings} size={13} />
          </Button>
        </View>
      </View>
    </View>
  );
}
