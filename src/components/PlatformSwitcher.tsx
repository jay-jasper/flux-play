import { Scroll, Text, View } from "nsh";
import { Button } from "nsh/base";
import { AppIcon, PLATFORM_ICONS, UI_ICONS } from "./AppIcons";
import {
  activeMode,
  NAV_GROUPS,
  platformSwitcherOpen,
  selectMode,
} from "../stores/appStore";

/**
 * Floating 10-platform + plugin launcher overlay (opened from the single-platform top pill or ⌘P).
 * Keeps the main workspace 100% focused on the active platform when closed.
 */
export function PlatformSwitcher() {
  if (!platformSwitcherOpen()) {
    return <View />;
  }

  return (
    <View
      style={{
        position: "absolute",
        top: 0,
        left: 0,
        right: 0,
        bottom: 0,
        alignItems: "center",
        justifyContent: "center",
        padding: 24,
      }}
      class="bg-background"
    >
      <View
        style={{
          width: 620,
          maxWidth: "100%",
          maxHeight: 520,
          padding: 18,
          borderRadius: 18,
          borderWidth: 1,
          gap: 14,
        }}
        class="bg-card border-border"
      >
        <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
            <AppIcon src={UI_ICONS.brand} size={24} />
            <View style={{ gap: 1 }}>
              <Text class="text-foreground" style={{ fontSize: 16, fontWeight: "700" }}>
                切换平台
              </Text>
              <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
                选择要停留使用的平台（支持 ⌘1–⌘6 快速切组 · ⌘P 随时呼出）
              </Text>
            </View>
          </View>
          <Button
            onPress={() => platformSwitcherOpen.set(false)}
            style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 8 }}
            class="bg-secondary"
          >
            <Text class="text-foreground" style={{ fontSize: 12 }}>
              关闭
            </Text>
          </Button>
        </View>

        <Scroll style={{ flex: 1 }}>
          <View style={{ gap: 12 }}>
            {NAV_GROUPS.map((group) => (
              <View style={{ gap: 6 }}>
                <View style={{ flexDirection: "row", justifyContent: "space-between", paddingHorizontal: 2 }}>
                  <Text class="text-muted-foreground" style={{ fontSize: 11, fontWeight: "600" }}>
                    {group.label}
                  </Text>
                  <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
                    {group.shortcut}
                  </Text>
                </View>
                <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
                  {group.modes.map((m) => (
                    <Button
                      selected={activeMode() === m.key}
                      onPress={() => selectMode(m.key)}
                      style={{
                        width: 175,
                        paddingVertical: 10,
                        paddingHorizontal: 12,
                        borderRadius: 12,
                        borderWidth: 1,
                        flexDirection: "row",
                        alignItems: "center",
                        justifyContent: "space-between",
                      }}
                      class="bg-secondary border-border selected:bg-primary"
                    >
                      <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
                        <AppIcon src={PLATFORM_ICONS[m.key]} size={22} />
                        <Text class="text-foreground" style={{ fontSize: 13, fontWeight: "600" }}>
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
              </View>
            ))}

            <View style={{ gap: 6, paddingTop: 6, borderTopWidth: 1 }} class="border-border">
              <Text class="text-muted-foreground" style={{ fontSize: 11, fontWeight: "600" }}>
                扩展与系统
              </Text>
              <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
                <Button
                  selected={activeMode() === "plugins"}
                  onPress={() => selectMode("plugins")}
                  style={{ paddingVertical: 8, paddingHorizontal: 12, borderRadius: 10, flexDirection: "row", alignItems: "center", gap: 6 }}
                  class="bg-secondary selected:bg-primary"
                >
                  <AppIcon src={UI_ICONS.plugins} size={16} />
                  <Text class="text-foreground" style={{ fontSize: 12 }}>
                    插件市场
                  </Text>
                </Button>
                <Button
                  selected={activeMode() === "library"}
                  onPress={() => selectMode("library")}
                  style={{ paddingVertical: 8, paddingHorizontal: 12, borderRadius: 10, flexDirection: "row", alignItems: "center", gap: 6 }}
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
                  style={{ paddingVertical: 8, paddingHorizontal: 12, borderRadius: 10, flexDirection: "row", alignItems: "center", gap: 6 }}
                  class="bg-secondary selected:bg-primary"
                >
                  <AppIcon src={UI_ICONS.downloads} size={16} />
                  <Text class="text-foreground" style={{ fontSize: 12 }}>
                    下载管理
                  </Text>
                </Button>
                <Button
                  selected={activeMode() === "settings"}
                  onPress={() => selectMode("settings")}
                  style={{ paddingVertical: 8, paddingHorizontal: 12, borderRadius: 10, flexDirection: "row", alignItems: "center", gap: 6 }}
                  class="bg-secondary selected:bg-primary"
                >
                  <AppIcon src={UI_ICONS.settings} size={16} />
                  <Text class="text-foreground" style={{ fontSize: 12 }}>
                    设置与诊断
                  </Text>
                </Button>
              </View>
            </View>
          </View>
        </Scroll>
      </View>
    </View>
  );
}
