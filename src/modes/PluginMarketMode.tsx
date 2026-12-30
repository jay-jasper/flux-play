import { Scroll, Text, View } from "nsh";
import { Button } from "nsh/base";
import { plugins, togglePlugin } from "../stores/appStore";

export function PluginMarketMode() {
  return (
    <View style={{ flex: 1, padding: 16, gap: 12 }}>
      <View style={{ gap: 2 }}>
        <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
          插件市场 (HostGuard 沙箱)
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          未启用插件零加载、零后台请求；所有网络访问受 plugin.json 域名白名单强制拦截
        </Text>
      </View>

      <Scroll style={{ flex: 1 }}>
        <View style={{ gap: 10 }}>
          {plugins().map((p) => (
            <View
              style={{
                padding: 14,
                borderRadius: 12,
                borderWidth: 1,
                flexDirection: "row",
                justifyContent: "space-between",
                alignItems: "center",
                gap: 12,
              }}
              class="bg-card border-border"
            >
              <View style={{ flex: 1, gap: 4 }}>
                <Text class="text-foreground" style={{ fontSize: 15, fontWeight: "600" }}>
                  {`${p.manifest.name} v${p.manifest.version}`}
                </Text>
                <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                  {p.manifest.description}
                </Text>
                <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
                  {`HostGuard 白名单：${p.manifest.allowed_hosts.join(", ")}`}
                </Text>
              </View>
              <Button
                selected={p.enabled}
                onPress={() => togglePlugin(p.manifest.id, !p.enabled)}
                style={{ paddingVertical: 7, paddingHorizontal: 14, borderRadius: 8 }}
                class="bg-secondary selected:bg-primary"
              >
                <Text class="text-foreground" style={{ fontSize: 12 }}>
                  {p.enabled ? "已启用" : "启用插件"}
                </Text>
              </Button>
            </View>
          ))}
        </View>
      </Scroll>
    </View>
  );
}
