import { Scroll, Text, View } from "nsh";
import { Button } from "nsh/base";
import { AppIcon, PLATFORM_ICONS, UI_ICONS } from "./AppIcons";
import {
  activeMode,
  NAV_GROUPS,
  platformSwitcherOpen,
  selectMode,
} from "../stores/appStore";
import { glass } from "../styles/glass";

/**
 * Floating Liquid Glass 10-platform + plugin launcher overlay (opened from the single-platform pill or ⌘P).
 */
export function PlatformSwitcher() {
  if (!platformSwitcherOpen()) {
    return <View />;
  }

  const g = glass();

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
        ...g.modalBackdrop,
      }}
    >
      <View
        macos={{ backdrop: { material: "hudWindow", blending: "withinWindow", state: "active" } }}
        style={{
          width: 640,
          maxWidth: "100%",
          maxHeight: 540,
          padding: 22,
          borderRadius: 26,
          gap: 16,
          ...g.modalSheet,
        }}
      >
        <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: 10 }}>
            <AppIcon src={UI_ICONS.brand} size={28} />
            <View style={{ gap: 2 }}>
              <Text class="text-foreground" style={{ fontSize: 17, fontWeight: "700" }}>
                切换平台
              </Text>
              <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
                Liquid Glass 启动台 · 选择要专注停留的平台（⌘1–⌘6 快速切组 · ⌘P 随时呼出）
              </Text>
            </View>
          </View>
          <Button
            onPress={() => platformSwitcherOpen.set(false)}
            style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 10, ...g.glassPill }}
          >
            <Text class="text-foreground" style={{ fontSize: 12, fontWeight: "600" }}>
              关闭
            </Text>
          </Button>
        </View>

        <Scroll style={{ flex: 1 }}>
          <View style={{ gap: 14 }}>
            {NAV_GROUPS.map((group) => (
              <View style={{ gap: 7 }}>
                <View style={{ flexDirection: "row", justifyContent: "space-between", paddingHorizontal: 4 }}>
                  <Text class="text-muted-foreground" style={{ fontSize: 11, fontWeight: "700" }}>
                    {group.label}
                  </Text>
                  <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
                    {group.shortcut}
                  </Text>
                </View>
                <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 10 }}>
                  {group.modes.map((m) => {
                    const isActive = activeMode() === m.key;
                    return (
                      <Button
                        selected={isActive}
                        onPress={() => selectMode(m.key)}
                        style={{
                          width: 184,
                          paddingVertical: 11,
                          paddingHorizontal: 13,
                          borderRadius: 15,
                          flexDirection: "row",
                          alignItems: "center",
                          justifyContent: "space-between",
                          ...(isActive ? g.prismActive : g.glassPill),
                        }}
                      >
                        <View style={{ flexDirection: "row", alignItems: "center", gap: 9 }}>
                          <AppIcon src={PLATFORM_ICONS[m.key]} size={24} />
                          <Text
                            class={isActive ? "text-primary-foreground" : "text-foreground"}
                            style={{ fontSize: 13, fontWeight: "700" }}
                          >
                            {m.label}
                          </Text>
                        </View>
                        {m.badge ? (
                          <Text
                            class={isActive ? "text-primary-foreground" : "text-muted-foreground"}
                            style={{ fontSize: 10 }}
                          >
                            {m.badge}
                          </Text>
                        ) : null}
                      </Button>
                    );
                  })}
                </View>
              </View>
            ))}

            <View style={{ gap: 8, paddingTop: 10, borderTopWidth: 1, borderTopColor: g.hairlineColor }}>
              <Text class="text-muted-foreground" style={{ fontSize: 11, fontWeight: "700", paddingHorizontal: 4 }}>
                扩展与系统
              </Text>
              <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
                {[
                  { key: "plugins" as const, label: "插件市场", icon: UI_ICONS.plugins },
                  { key: "library" as const, label: "历史与收藏", icon: UI_ICONS.library },
                  { key: "downloads" as const, label: "下载管理", icon: UI_ICONS.downloads },
                  { key: "settings" as const, label: "设置与诊断", icon: UI_ICONS.settings },
                ].map((ext) => {
                  const isActive = activeMode() === ext.key;
                  return (
                    <Button
                      selected={isActive}
                      onPress={() => selectMode(ext.key)}
                      style={{
                        paddingVertical: 8,
                        paddingHorizontal: 13,
                        borderRadius: 12,
                        flexDirection: "row",
                        alignItems: "center",
                        gap: 7,
                        ...(isActive ? g.prismActive : g.glassPill),
                      }}
                    >
                      <AppIcon src={ext.icon} size={16} />
                      <Text
                        class={isActive ? "text-primary-foreground" : "text-foreground"}
                        style={{ fontSize: 12, fontWeight: "600" }}
                      >
                        {ext.label}
                      </Text>
                    </Button>
                  );
                })}
              </View>
            </View>
          </View>
        </Scroll>
      </View>
    </View>
  );
}
