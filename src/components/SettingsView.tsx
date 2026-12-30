import { Text, View } from "nsh";
import { Button } from "nsh/base";
import { bridge } from "../bridge/engine";
import { overseasProxy, updateOverseasProxy } from "../stores/appStore";

export function SettingsView() {
  const diag = bridge.getDiagnostics();

  return (
    <View style={{ flex: 1, padding: 20, gap: 16 }}>
      <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
        设置与系统诊断
      </Text>

      <View style={{ padding: 14, borderRadius: 12, gap: 8, borderWidth: 1 }} class="bg-card border-border">
        <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "600" }}>
          网络隔离策略（国内直连 / 海外独立代理）
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {`当前海外代理：${overseasProxy() || "未配置（TikTok / YouTube 将使用独立代理通道）"}`}
        </Text>
        <View style={{ flexDirection: "row", gap: 8 }}>
          <Button
            onPress={() => updateOverseasProxy("http://127.0.0.1:7890")}
            style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
            class="bg-secondary"
          >
            <Text class="text-foreground" style={{ fontSize: 12 }}>
              设为本地代理 127.0.0.1:7890
            </Text>
          </Button>
          <Button
            onPress={() => updateOverseasProxy("")}
            style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
            class="bg-secondary"
          >
            <Text class="text-foreground" style={{ fontSize: 12 }}>
              清空代理
            </Text>
          </Button>
        </View>
      </View>

      <View style={{ padding: 14, borderRadius: 12, gap: 6, borderWidth: 1 }} class="bg-card border-border">
        <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "600" }}>
          运行环境与零遥测诊断
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {`版本：FluxPlay ${diag?.version ?? "0.1.0"} · NSH ${diag?.nsh_version ?? "0.11.1"}`}
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {`目标平台：${diag?.target_os ?? "unknown"} / ${diag?.target_arch ?? "unknown"}`}
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {`本地流式代理（零写盘 + CENC）：${diag?.stream_proxy_addr ?? "offline"}`}
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {`已注册平台：${diag?.platform_count ?? 10} 个 · 插件市场：${diag?.plugin_count ?? 3} 个 · 零遥测：${diag?.zero_telemetry ? "已开启" : "未知"}`}
        </Text>
      </View>
    </View>
  );
}
