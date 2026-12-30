import { LayoutAnimation, Scroll, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { AppIcon, PLATFORM_ICONS, UI_ICONS } from "./AppIcons";
import {
  activeMode,
  commandPaletteOpen,
  NAV_GROUPS,
  selectMode,
  shortcutsOpen,
  theaterMode,
  themeMode,
  toggleStealthMode,
  toggleTheme,
} from "../stores/appStore";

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
          LayoutAnimation.create(220, LayoutAnimation.Types.easeInEaseOut, LayoutAnimation.Properties.opacity),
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
            LayoutAnimation.create(240, LayoutAnimation.Types.easeInEaseOut, LayoutAnimation.Properties.opacity),
          );
        } catch {}
        trafficHover.set(false);
      }
    }, 180);
  }
}

export function Sidebar() {
  if (theaterMode()) {
    return <View />;
  }

  return (
    <View
      style={{
        width: 204,
        paddingHorizontal: 10,
        paddingBottom: 10,
        paddingTop: 0,
        gap: 6,
        borderRightWidth: 1,
      }}
      class="bg-card border-border"
    >
      {/* Smooth spring/easeInEaseOut hover zone: reveals traffic lights and glides sidebar content down/up */}
      <View
        desktop={{ windowDrag: true }}
        onMouseEnter={() => setTrafficVisible(true)}
        onMouseLeave={() => setTrafficVisible(false)}
      >
        {() =>
          trafficHover() ? (
            <View
              desktop={{ windowDrag: true }}
              style={{
                height: 32,
                flexDirection: "row",
                alignItems: "center",
                gap: 8,
                paddingHorizontal: 4,
                opacity: 1,
              }}
            >
              <View
                desktop={{ windowControl: "close", windowDrag: false }}
                style={{
                  width: 12,
                  height: 12,
                  borderRadius: 6,
                  backgroundColor: "#FF5F57",
                  borderWidth: 0.5,
                  borderColor: "#E0443E",
                }}
              />
              <View
                desktop={{ windowControl: "minimize", windowDrag: false }}
                style={{
                  width: 12,
                  height: 12,
                  borderRadius: 6,
                  backgroundColor: "#FEBC2E",
                  borderWidth: 0.5,
                  borderColor: "#DEA123",
                }}
              />
              <View
                desktop={{ windowControl: "maximize", windowDrag: false }}
                style={{
                  width: 12,
                  height: 12,
                  borderRadius: 6,
                  backgroundColor: "#28C840",
                  borderWidth: 0.5,
                  borderColor: "#1AAB29",
                }}
              />
            </View>
          ) : (
            <View desktop={{ windowDrag: true }} style={{ height: 8 }} />
          )
        }

        <View
          desktop={{ windowDrag: true }}
          style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center", paddingVertical: 4 }}
        >
          <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
            <AppIcon src={UI_ICONS.brand} size={28} />
            <View style={{ gap: 1 }}>
              <Text class="text-foreground" style={{ fontSize: 16, fontWeight: "700" }}>
                FluxPlay
              </Text>
              <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
                NSH 0.11 · Rust 硬解
              </Text>
            </View>
          </View>
          <Button
            onPress={toggleTheme}
            style={{
              paddingVertical: 4,
              paddingHorizontal: 7,
              borderRadius: 8,
              flexDirection: "row",
              alignItems: "center",
              gap: 4,
            }}
            class="bg-secondary"
          >
            <AppIcon src={themeMode() === "dark" ? UI_ICONS.themeLight : UI_ICONS.themeDark} size={13} />
            <Text class="text-foreground" style={{ fontSize: 11 }}>
              {themeMode() === "dark" ? "瓷白" : "黑洞"}
            </Text>
          </Button>
        </View>
      </View>

      <Scroll style={{ flex: 1 }}>
        <View style={{ gap: 10 }}>
          {NAV_GROUPS.map((group) => (
            <View style={{ gap: 4 }}>
              <View style={{ flexDirection: "row", justifyContent: "space-between", paddingHorizontal: 4 }}>
                <Text class="text-muted-foreground" style={{ fontSize: 11, fontWeight: "600" }}>
                  {group.label}
                </Text>
                <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
                  {group.shortcut}
                </Text>
              </View>
              {group.modes.map((m) => (
                <Button
                  selected={activeMode() === m.key}
                  onPress={() => selectMode(m.key)}
                  style={{
                    paddingVertical: 6,
                    paddingHorizontal: 8,
                    borderRadius: 9,
                    flexDirection: "row",
                    justifyContent: "space-between",
                    alignItems: "center",
                  }}
                  class="bg-secondary selected:bg-primary"
                >
                  <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
                    <AppIcon src={PLATFORM_ICONS[m.key]} size={18} />
                    <Text class="text-foreground" style={{ fontSize: 13, fontWeight: "500" }}>
                      {m.label}
                    </Text>
                  </View>
                  {m.badge ? (
                    <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
                      {m.badge}
                    </Text>
                  ) : null}
                </Button>
              ))}
            </View>
          ))}
        </View>
      </Scroll>

      <View style={{ gap: 5, paddingTop: 6, borderTopWidth: 1 }} class="border-border">
        <Button
          selected={activeMode() === "library"}
          onPress={() => selectMode("library")}
          style={{ paddingVertical: 6, paddingHorizontal: 8, borderRadius: 9, flexDirection: "row", alignItems: "center", gap: 8 }}
          class="bg-secondary selected:bg-primary"
        >
          <AppIcon src={UI_ICONS.library} size={16} />
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            历史与收藏
          </Text>
        </Button>
        <Button
          selected={activeMode() === "downloads"}
          onPress={() => selectMode("downloads")}
          style={{ paddingVertical: 6, paddingHorizontal: 8, borderRadius: 9, flexDirection: "row", alignItems: "center", gap: 8 }}
          class="bg-secondary selected:bg-primary"
        >
          <AppIcon src={UI_ICONS.downloads} size={16} />
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            下载管理
          </Text>
        </Button>
        <Button
          selected={activeMode() === "plugins"}
          onPress={() => selectMode("plugins")}
          style={{ paddingVertical: 6, paddingHorizontal: 8, borderRadius: 9, flexDirection: "row", alignItems: "center", gap: 8 }}
          class="bg-secondary selected:bg-primary"
        >
          <AppIcon src={UI_ICONS.plugins} size={16} />
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            插件市场
          </Text>
        </Button>
        <Button
          selected={activeMode() === "settings"}
          onPress={() => selectMode("settings")}
          style={{ paddingVertical: 6, paddingHorizontal: 8, borderRadius: 9, flexDirection: "row", alignItems: "center", gap: 8 }}
          class="bg-secondary selected:bg-primary"
        >
          <AppIcon src={UI_ICONS.settings} size={16} />
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            设置与诊断
          </Text>
        </Button>
        <View style={{ flexDirection: "row", gap: 4 }}>
          <Button
            onPress={() => commandPaletteOpen.set(true)}
            style={{ flex: 1, paddingVertical: 5, borderRadius: 8, flexDirection: "row", justifyContent: "center", alignItems: "center", gap: 3 }}
            class="bg-secondary"
          >
            <AppIcon src={UI_ICONS.search} size={12} />
            <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
              ⌘K 速搜
            </Text>
          </Button>
          <Button
            onPress={() => shortcutsOpen.set(true)}
            style={{ flex: 1, paddingVertical: 5, borderRadius: 8, flexDirection: "row", justifyContent: "center", alignItems: "center", gap: 3 }}
            class="bg-secondary"
          >
            <AppIcon src={UI_ICONS.shortcuts} size={12} />
            <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
              快捷键 ?
            </Text>
          </Button>
          <Button
            onPress={toggleStealthMode}
            style={{ flex: 1, paddingVertical: 5, borderRadius: 8, flexDirection: "row", justifyContent: "center", alignItems: "center", gap: 3 }}
            class="bg-secondary"
          >
            <AppIcon src={UI_ICONS.stealth} size={12} />
            <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
              隐身模式
            </Text>
          </Button>
        </View>
      </View>
    </View>
  );
}
