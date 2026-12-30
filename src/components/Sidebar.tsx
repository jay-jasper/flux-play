import { Scroll, Text, View } from "nsh";
import { Button } from "nsh/base";
import { activeMode, NAV_GROUPS, selectMode } from "../stores/appStore";

export function Sidebar() {
  return (
    <View
      style={{
        width: 210,
        padding: 12,
        gap: 10,
        borderRightWidth: 1,
      }}
      class="bg-card border-border"
    >
      <View style={{ paddingVertical: 6, gap: 2 }}>
        <Text class="text-foreground" style={{ fontSize: 18, fontWeight: "700" }}>
          FluxPlay
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
          NSH + Rust 十合一原生客户端
        </Text>
      </View>

      <Scroll style={{ flex: 1 }}>
        <View style={{ gap: 10 }}>
          {NAV_GROUPS.map((group) => (
            <View style={{ gap: 4 }}>
              <View style={{ flexDirection: "row", justifyContent: "space-between" }}>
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
                    borderRadius: 8,
                    alignItems: "flex-start",
                  }}
                  class="bg-secondary selected:bg-primary"
                >
                  <Text class="text-foreground" style={{ fontSize: 13 }}>
                    {m.label}
                  </Text>
                </Button>
              ))}
            </View>
          ))}
        </View>
      </Scroll>

      <View style={{ gap: 6, paddingTop: 8, borderTopWidth: 1 }} class="border-border">
        <Button
          selected={activeMode() === "plugins"}
          onPress={() => selectMode("plugins")}
          style={{ paddingVertical: 7, paddingHorizontal: 10, borderRadius: 8, alignItems: "flex-start" }}
          class="bg-secondary selected:bg-primary"
        >
          <Text class="text-foreground" style={{ fontSize: 13 }}>
            插件市场
          </Text>
        </Button>
        <Button
          selected={activeMode() === "settings"}
          onPress={() => selectMode("settings")}
          style={{ paddingVertical: 7, paddingHorizontal: 10, borderRadius: 8, alignItems: "flex-start" }}
          class="bg-secondary selected:bg-primary"
        >
          <Text class="text-foreground" style={{ fontSize: 13 }}>
            设置与诊断
          </Text>
        </Button>
      </View>
    </View>
  );
}
