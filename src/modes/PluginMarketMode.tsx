import { Scroll, signal, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import type { PluginState } from "../bridge/engine";
import { AppIcon, PLUGIN_ICONS, UI_ICONS } from "../components/AppIcons";
import { plugins, showToast, togglePlugin } from "../stores/appStore";

export function PluginMarketMode() {
  const activePlugin = signal<PluginState | null>(null);
  const pluginQuery = signal<string>("");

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

      {activePlugin() ? (
        <View style={{ flex: 1, padding: 16, borderRadius: 14, borderWidth: 1, gap: 10 }} class="bg-card border-border">
          <View style={{ gap: 4 }}>
            <Text class="text-foreground" style={{ fontSize: 17, fontWeight: "700" }}>
              {`${activePlugin()!.manifest.name} · 沙箱视图`}
            </Text>
            <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
              {`入口：${activePlugin()!.manifest.entry} · 白名单：${activePlugin()!.manifest.allowed_hosts.join(", ")}`}
            </Text>
          </View>
          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
            <Button
              onPress={() => activePlugin.set(null)}
              style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 7 }}
              class="bg-secondary"
            >
              <Text class="text-foreground" style={{ fontSize: 12 }}>
                返回插件市场
              </Text>
            </Button>
          </View>

          <View style={{ flexDirection: "row", gap: 8 }}>
            <View style={{ flex: 1 }}>
              <Input
                value={pluginQuery()}
                placeholder={`在 ${activePlugin()!.manifest.name} 内搜索...`}
                onChange={(e) => pluginQuery.set(e.value)}
                style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8, borderWidth: 1, fontSize: 12 }}
                class="bg-input border-border text-foreground"
              />
            </View>
            <Button
              onPress={() => showToast(`已通过 HostGuard 向 ${activePlugin()!.manifest.name} 发送请求`)}
              style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
              class="bg-primary"
            >
              <Text class="text-primary-foreground" style={{ fontSize: 12 }}>
                拉取数据
              </Text>
            </Button>
          </View>

          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            {activePlugin()!.manifest.description}
          </Text>
        </View>
      ) : (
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
                <View style={{ flex: 1, flexDirection: "row", alignItems: "center", gap: 12 }}>
                  <AppIcon src={PLUGIN_ICONS[p.manifest.id] ?? UI_ICONS.plugins} size={28} />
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
                </View>
                <View style={{ flexDirection: "row", gap: 6 }}>
                  {p.enabled ? (
                    <Button
                      onPress={() => activePlugin.set(p)}
                      style={{ paddingVertical: 7, paddingHorizontal: 12, borderRadius: 8 }}
                      class="bg-primary"
                    >
                      <Text class="text-primary-foreground" style={{ fontSize: 12 }}>
                        打开视图
                      </Text>
                    </Button>
                  ) : null}
                  <Button
                    selected={p.enabled}
                    onPress={() => togglePlugin(p.manifest.id, !p.enabled)}
                    style={{ paddingVertical: 7, paddingHorizontal: 12, borderRadius: 8 }}
                    class="bg-secondary selected:bg-primary"
                  >
                    <Text class="text-foreground" style={{ fontSize: 12 }}>
                      {p.enabled ? "停用" : "启用插件"}
                    </Text>
                  </Button>
                </View>
              </View>
            ))}
          </View>
        </Scroll>
      )}
    </View>
  );
}
