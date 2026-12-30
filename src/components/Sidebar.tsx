import { LayoutAnimation, Scroll, signal, Text, View } from "nsh";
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
          LayoutAnimation.create(200, LayoutAnimation.Types.easeInEaseOut, LayoutAnimation.Properties.opacity),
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
            LayoutAnimation.create(220, LayoutAnimation.Types.easeInEaseOut, LayoutAnimation.Properties.opacity),
          );
        } catch {}
        trafficHover.set(false);
      }
    }, 180);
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

interface SideItem {
  id: string;
  label: string;
  active: () => boolean;
  onPress: () => void;
}

function getCurrentPlatformNav(mode: ModeKey): SideItem[] {
  if (mode === "mylive") {
    return [
      { id: "douyu", label: "斗鱼直播", active: () => activeLiveSub() === "douyu", onPress: () => activeLiveSub.set("douyu") },
      { id: "huya", label: "虎牙直播", active: () => activeLiveSub() === "huya", onPress: () => activeLiveSub.set("huya") },
      { id: "bilibili", label: "B 站直播", active: () => activeLiveSub() === "bilibili", onPress: () => activeLiveSub.set("bilibili") },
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
      { id: "back_dy", label: "返回抖音", active: () => false, onPress: () => selectMode("douyin") },
      { id: "back_bili", label: "前往哔哩哔哩", active: () => false, onPress: () => selectMode("bilibili") },
      { id: "back_live", label: "前往聚合直播", active: () => false, onPress: () => selectMode("mylive") },
      { id: "back_fq", label: "前往番茄小说", active: () => false, onPress: () => selectMode("fanqie") },
    ];
  }

  return [
    {
      id: "gravity",
      label: mode === "hongguo" ? "双星引力场" : "引力场首页",
      active: () => videoViewMode() === "gravity" && activeSubSection() === "home",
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
    {
      id: "hot",
      label: mode === "hongguo" ? "热播榜单" : "热门发现",
      active: () => activeSubSection() === "hot",
      onPress: () => {
        activeSubSection.set("hot");
        videoViewMode.set("gravity");
      },
    },
  ];
}

export function Sidebar() {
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
      macos={{ backdrop: { material: "sidebar", blending: "behindWindow", state: "active" } }}
      style={{
        width: 196,
        margin: 8,
        borderRadius: 20,
        paddingHorizontal: 10,
        paddingBottom: 10,
        paddingTop: 4,
        gap: 8,
        ...g.sidebarPanel,
      }}
    >
      {/* Dedicated hover-only traffic light zone: NEVER wraps buttons, so clicks are never intercepted */}
      <View
        desktop={{ windowDrag: true }}
        onMouseEnter={() => setTrafficVisible(true)}
        onMouseLeave={() => setTrafficVisible(false)}
        style={{ flexShrink: 0 }}
      >
        {() =>
          trafficHover() ? (
            <View
              desktop={{ windowDrag: true }}
              style={{
                height: 28,
                flexDirection: "row",
                alignItems: "center",
                gap: 8,
                paddingHorizontal: 4,
              }}
            >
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
            <View
              desktop={{ windowDrag: true }}
              style={{
                height: 14,
                alignItems: "center",
                justifyContent: "center",
              }}
            >
              <View
                style={{
                  width: 34,
                  height: 3,
                  borderRadius: 2,
                  backgroundColor: g.hairlineColor,
                }}
              />
            </View>
          )
        }
      </View>

      {/* Single-Platform Glass Switcher Pill: strictly outside windowDrag so every click fires cleanly */}
      <Button
        accessibilityLabel="切换平台启动器"
        desktop={{ windowDrag: false }}
        onPress={() => platformSwitcherOpen.update((v) => !v)}
        style={{
          paddingVertical: 10,
          paddingHorizontal: 11,
          borderRadius: 15,
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "space-between",
          ...g.glassPill,
          borderColor: g.accentBorder,
        }}
      >
        <View style={{ flexDirection: "row", alignItems: "center", gap: 9 }}>
          <AppIcon src={MODE_ICONS[mode]} size={24} />
          <View style={{ gap: 1 }}>
            <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "700" }}>
              {MODE_LABELS[mode]}
            </Text>
            <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
              切换平台 ▾
            </Text>
          </View>
        </View>
        <View
          style={{
            paddingVertical: 2,
            paddingHorizontal: 6,
            borderRadius: 6,
            backgroundColor: g.hairlineColor,
          }}
        >
          <Text class="text-muted-foreground" style={{ fontSize: 10, fontWeight: "600" }}>
            ⌘P
          </Text>
        </View>
      </Button>

      {/* Platform-scoped navigation: 100% dedicated to the active platform */}
      <Scroll style={{ flex: 1 }}>
        <View style={{ gap: 7 }}>
          <Text class="text-muted-foreground" style={{ fontSize: 10, fontWeight: "700", paddingHorizontal: 6 }}>
            {`${MODE_LABELS[mode]} · 导航`}
          </Text>
          {getCurrentPlatformNav(mode).map((item) => {
            const isActive = item.active();
            return (
              <Button
                selected={isActive}
                onPress={item.onPress}
                style={{
                  paddingVertical: 9,
                  paddingHorizontal: 12,
                  borderRadius: 12,
                  alignItems: "flex-start",
                  ...(isActive ? g.prismActive : g.glassPill),
                }}
              >
                <Text
                  class={isActive ? "text-primary-foreground" : "text-foreground"}
                  style={{ fontSize: 13, fontWeight: isActive ? "700" : "500" }}
                >
                  {item.label}
                </Text>
              </Button>
            );
          })}

          <View style={{ height: 1, marginVertical: 4, backgroundColor: g.hairlineColor }} />

          <Text class="text-muted-foreground" style={{ fontSize: 10, fontWeight: "700", paddingHorizontal: 6 }}>
            我的空间
          </Text>
          {[
            { key: "library" as ModeKey, label: "历史与收藏", icon: UI_ICONS.library },
            { key: "downloads" as ModeKey, label: "下载管理", icon: UI_ICONS.downloads },
            { key: "plugins" as ModeKey, label: "插件市场", icon: UI_ICONS.plugins },
          ].map((entry) => {
            const isActive = mode === entry.key;
            return (
              <Button
                selected={isActive}
                onPress={() => selectMode(entry.key)}
                style={{
                  paddingVertical: 8,
                  paddingHorizontal: 11,
                  borderRadius: 12,
                  flexDirection: "row",
                  alignItems: "center",
                  gap: 8,
                  ...(isActive ? g.prismActive : g.glassPill),
                }}
              >
                <AppIcon src={entry.icon} size={15} />
                <Text
                  class={isActive ? "text-primary-foreground" : "text-foreground"}
                  style={{ fontSize: 12, fontWeight: isActive ? "700" : "500" }}
                >
                  {entry.label}
                </Text>
              </Button>
            );
          })}
        </View>
      </Scroll>

      {/* Bottom floating glass utility dock */}
      <View style={{ gap: 8, paddingTop: 8, borderTopWidth: 1, borderTopColor: g.hairlineColor }}>
        {canLogin ? (
          <Button
            onPress={() => loginModalPlatform.set(mode)}
            style={{
              paddingVertical: 8,
              paddingHorizontal: 12,
              borderRadius: 12,
              alignItems: "center",
              ...g.prismActive,
            }}
          >
            <Text class="text-primary-foreground" style={{ fontSize: 12, fontWeight: "700" }}>
              {`登录 ${MODE_LABELS[mode]}`}
            </Text>
          </Button>
        ) : null}

        <View style={{ flexDirection: "row", gap: 5 }}>
          <Button
            accessibilityLabel="快捷命令面板"
            onPress={() => commandPaletteOpen.set(true)}
            style={{ flex: 1, paddingVertical: 7, borderRadius: 11, alignItems: "center", ...g.glassPill }}
          >
            <AppIcon src={UI_ICONS.search} size={14} />
          </Button>
          <Button
            accessibilityLabel="切换主题"
            onPress={toggleTheme}
            style={{ flex: 1, paddingVertical: 7, borderRadius: 11, alignItems: "center", ...g.glassPill }}
          >
            <AppIcon src={themeMode() === "dark" ? UI_ICONS.themeLight : UI_ICONS.themeDark} size={14} />
          </Button>
          <Button
            accessibilityLabel="快捷键速查"
            onPress={() => shortcutsOpen.set(true)}
            style={{ flex: 1, paddingVertical: 7, borderRadius: 11, alignItems: "center", ...g.glassPill }}
          >
            <AppIcon src={UI_ICONS.shortcuts} size={14} />
          </Button>
          <Button
            accessibilityLabel="隐身模式"
            onPress={toggleStealthMode}
            style={{ flex: 1, paddingVertical: 7, borderRadius: 11, alignItems: "center", ...g.glassPill }}
          >
            <AppIcon src={UI_ICONS.stealth} size={14} />
          </Button>
          <Button
            accessibilityLabel="设置与诊断"
            selected={mode === "settings"}
            onPress={() => selectMode("settings")}
            style={{
              flex: 1,
              paddingVertical: 7,
              borderRadius: 11,
              alignItems: "center",
              ...(mode === "settings" ? g.prismActive : g.glassPill),
            }}
          >
            <AppIcon src={UI_ICONS.settings} size={14} />
          </Button>
        </View>
      </View>
    </View>
  );
}
