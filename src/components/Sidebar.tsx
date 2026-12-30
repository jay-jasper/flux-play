import { Scroll, Text, View } from "nsh";
import { Button } from "nsh/base";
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

export function Sidebar() {
  if (theaterMode()) {
    return <View />;
  }

  return (
    <View
      style={{
        width: 196,
        padding: 10,
        gap: 8,
        borderRightWidth: 1,
      }}
      class="bg-card border-border"
    >
      <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center", paddingVertical: 4 }}>
        <View style={{ gap: 2 }}>
          <Text class="text-foreground" style={{ fontSize: 18, fontWeight: "700" }}>
            FluxPlay
          </Text>
          <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
            NSH 0.11 · Rust 原生硬解
          </Text>
        </View>
        <Button
          onPress={toggleTheme}
          style={{ paddingVertical: 4, paddingHorizontal: 8, borderRadius: 8 }}
          class="bg-secondary"
        >
          <Text class="text-foreground" style={{ fontSize: 11 }}>
            {themeMode() === "dark" ? "瓷白" : "黑洞"}
          </Text>
        </Button>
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
                    paddingVertical: 7,
                    paddingHorizontal: 10,
                    borderRadius: 9,
                    flexDirection: "row",
                    justifyContent: "space-between",
                    alignItems: "center",
                  }}
                  class="bg-secondary selected:bg-primary"
                >
                  <Text class="text-foreground" style={{ fontSize: 13, fontWeight: "500" }}>
                    {m.label}
                  </Text>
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
          style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 9, alignItems: "flex-start" }}
          class="bg-secondary selected:bg-primary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            历史与收藏
          </Text>
        </Button>
        <Button
          selected={activeMode() === "downloads"}
          onPress={() => selectMode("downloads")}
          style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 9, alignItems: "flex-start" }}
          class="bg-secondary selected:bg-primary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            下载管理
          </Text>
        </Button>
        <Button
          selected={activeMode() === "plugins"}
          onPress={() => selectMode("plugins")}
          style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 9, alignItems: "flex-start" }}
          class="bg-secondary selected:bg-primary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            插件市场
          </Text>
        </Button>
        <Button
          selected={activeMode() === "settings"}
          onPress={() => selectMode("settings")}
          style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 9, alignItems: "flex-start" }}
          class="bg-secondary selected:bg-primary"
        >
          <Text class="text-foreground" style={{ fontSize: 12 }}>
            设置与诊断
          </Text>
        </Button>
        <View style={{ flexDirection: "row", gap: 4 }}>
          <Button
            onPress={() => commandPaletteOpen.set(true)}
            style={{ flex: 1, paddingVertical: 5, borderRadius: 8, alignItems: "center" }}
            class="bg-secondary"
          >
            <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
              ⌘K 速搜
            </Text>
          </Button>
          <Button
            onPress={() => shortcutsOpen.set(true)}
            style={{ flex: 1, paddingVertical: 5, borderRadius: 8, alignItems: "center" }}
            class="bg-secondary"
          >
            <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
              快捷键 ?
            </Text>
          </Button>
          <Button
            onPress={toggleStealthMode}
            style={{ flex: 1, paddingVertical: 5, borderRadius: 8, alignItems: "center" }}
            class="bg-secondary"
          >
            <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
              隐身模式
            </Text>
          </Button>
        </View>
      </View>
    </View>
  );
}
