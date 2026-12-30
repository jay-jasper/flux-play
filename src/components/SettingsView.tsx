import { Clipboard, Scroll, signal, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { bridge } from "../bridge/engine";
import {
  overseasProxy,
  showToast,
  themeMode,
  toggleTheme,
  updateOverseasProxy,
} from "../stores/appStore";

export function SettingsView() {
  const diag = bridge.getDiagnostics();
  const proxyInput = signal<string>(overseasProxy());
  const douyinCookie = signal<string>("");
  const biliCookie = signal<string>("");
  const biliQrUrl = signal<string>("");
  const biliQrKey = signal<string>("");
  const biliQrStatus = signal<string>("");
  const aiEndpoint = signal<string>(bridge.getSetting("ai_asr_endpoint") ?? "http://127.0.0.1:8178/inference");
  const aiApiKey = signal<string>("");

  const copyDiagnostics = () => {
    const text = JSON.stringify(diag, null, 2);
    try {
      Clipboard.writeText(text);
      showToast("诊断信息已复制到剪贴板");
    } catch {
      showToast("诊断信息已就绪");
    }
  };

  const saveCookie = (key: string, value: string, label: string) => {
    if (!value.trim()) {
      showToast(`请先输入 ${label} Cookie`);
      return;
    }
    const res = bridge.saveSecret(key, value.trim());
    if (res.ok) {
      showToast(`${label} 凭据已安全保存至本机（零遥测）`);
    } else {
      showToast(`保存失败：${res.error}`);
    }
  };

  return (
    <Scroll style={{ flex: 1 }}>
      <View style={{ padding: 20, gap: 14 }}>
        <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
          <Text class="text-foreground" style={{ fontSize: 20, fontWeight: "700" }}>
            设置与系统诊断
          </Text>
          <Button
            onPress={toggleTheme}
            style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
            class="bg-secondary"
          >
            <Text class="text-foreground" style={{ fontSize: 12 }}>
              {`切换主题：当前 ${themeMode() === "dark" ? "纯黑黑洞" : "极净瓷白"}`}
            </Text>
          </Button>
        </View>

        <View style={{ padding: 14, borderRadius: 12, gap: 8, borderWidth: 1 }} class="bg-card border-border">
          <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "600" }}>
            网络隔离策略（国内直连 / 海外独立代理）
          </Text>
          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            {`当前海外代理：${overseasProxy() || "未配置（国内 8 平台始终直连；TikTok / YouTube 走此处代理）"}`}
          </Text>
          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, alignItems: "center" }}>
            <View style={{ flex: 1, minWidth: 220 }}>
              <Input
                value={proxyInput()}
                placeholder="http://127.0.0.1:7890 或 socks5://127.0.0.1:7891"
                onChange={(e) => proxyInput.set(e.value)}
                style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8, borderWidth: 1, fontSize: 12 }}
                class="bg-input border-border text-foreground"
              />
            </View>
            <Button
              onPress={() => updateOverseasProxy(proxyInput().trim())}
              style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
              class="bg-primary"
            >
              <Text class="text-primary-foreground" style={{ fontSize: 12 }}>
                保存代理
              </Text>
            </Button>
            <Button
              onPress={() => {
                proxyInput.set("");
                updateOverseasProxy("");
              }}
              style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
              class="bg-secondary"
            >
              <Text class="text-foreground" style={{ fontSize: 12 }}>
                清空
              </Text>
            </Button>
          </View>
        </View>

        <View style={{ padding: 14, borderRadius: 12, gap: 8, borderWidth: 1 }} class="bg-card border-border">
          <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "600" }}>
            本机凭据存储（flux-auth · 仅存本机 · 零遥测）
          </Text>
          <View style={{ flexDirection: "row", gap: 8, alignItems: "center" }}>
            <View style={{ flex: 1 }}>
              <Input
                value={douyinCookie()}
                masked={true}
                placeholder="可选：粘贴抖音 Cookie（不填也可免登录刷推荐）"
                onChange={(e) => douyinCookie.set(e.value)}
                style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8, borderWidth: 1, fontSize: 12 }}
                class="bg-input border-border text-foreground"
              />
            </View>
            <Button
              onPress={() => saveCookie("douyin_cookie", douyinCookie(), "抖音")}
              style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
              class="bg-secondary"
            >
              <Text class="text-foreground" style={{ fontSize: 12 }}>
                保存抖音
              </Text>
            </Button>
          </View>
          <View style={{ flexDirection: "row", gap: 8, alignItems: "center" }}>
            <View style={{ flex: 1 }}>
              <Input
                value={biliCookie()}
                masked={true}
                placeholder="可选：粘贴 B 站 SESSDATA Cookie（解锁更高画质）"
                onChange={(e) => biliCookie.set(e.value)}
                style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8, borderWidth: 1, fontSize: 12 }}
                class="bg-input border-border text-foreground"
              />
            </View>
            <Button
              onPress={() => saveCookie("bilibili_cookie", biliCookie(), "B 站")}
              style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
              class="bg-secondary"
            >
              <Text class="text-foreground" style={{ fontSize: 12 }}>
                保存 B 站
              </Text>
            </Button>
          </View>
          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, alignItems: "center" }}>
            <Button
              onPress={() => {
                const res = bridge.bilibiliQrGenerate();
                if (res.ok) {
                  biliQrUrl.set(res.data.url);
                  biliQrKey.set(res.data.qrcode_key);
                  biliQrStatus.set("请用 B 站 App 扫描下方登录链接，然后点击「检查扫码状态」");
                } else {
                  biliQrStatus.set(`生成扫码失败：${res.error}`);
                }
              }}
              style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
              class="bg-secondary"
            >
              <Text class="text-foreground" style={{ fontSize: 12 }}>
                B 站扫码登录
              </Text>
            </Button>
            {biliQrKey() ? (
              <Button
                onPress={() => {
                  const res = bridge.bilibiliQrPoll(biliQrKey());
                  if (res.ok) {
                    biliQrStatus.set(
                      res.data.logged_in
                        ? "登录成功！SESSDATA 已自动安全保存至本机"
                        : `状态：${res.data.message}`,
                    );
                  } else {
                    biliQrStatus.set(`轮询失败：${res.error}`);
                  }
                }}
                style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
                class="bg-primary"
              >
                <Text class="text-primary-foreground" style={{ fontSize: 12 }}>
                  检查扫码状态
                </Text>
              </Button>
            ) : null}
          </View>
          {biliQrStatus() ? (
            <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
              {`${biliQrStatus()}${biliQrUrl() ? `\n${biliQrUrl()}` : ""}`}
            </Text>
          ) : null}
        </View>

        <View style={{ padding: 14, borderRadius: 12, gap: 8, borderWidth: 1 }} class="bg-card border-border">
          <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "600" }}>
            全局 AI 字幕转写（Whisper / OpenAI 兼容接口）
          </Text>
          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            支持接入本机 whisper-server 或任意 OpenAI 兼容 /v1/audio/transcriptions 接口，自动生成实时字幕
          </Text>
          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, alignItems: "center" }}>
            <View style={{ flex: 1, minWidth: 220 }}>
              <Input
                value={aiEndpoint()}
                placeholder="http://127.0.0.1:8178/inference"
                onChange={(e) => aiEndpoint.set(e.value)}
                style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8, borderWidth: 1, fontSize: 12 }}
                class="bg-input border-border text-foreground"
              />
            </View>
            <View style={{ flex: 1, minWidth: 160 }}>
              <Input
                value={aiApiKey()}
                masked={true}
                placeholder="可选：API Key（本机 whisper-server 留空）"
                onChange={(e) => aiApiKey.set(e.value)}
                style={{ paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8, borderWidth: 1, fontSize: 12 }}
                class="bg-input border-border text-foreground"
              />
            </View>
            <Button
              onPress={() => {
                bridge.setSetting("ai_asr_endpoint", aiEndpoint().trim());
                if (aiApiKey().trim()) {
                  bridge.saveSecret("ai_asr_api_key", aiApiKey().trim());
                }
                showToast("AI 字幕转写配置已保存至本机");
              }}
              style={{ paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8 }}
              class="bg-primary"
            >
              <Text class="text-primary-foreground" style={{ fontSize: 12 }}>
                保存 AI 字幕
              </Text>
            </Button>
          </View>
        </View>

        <View style={{ padding: 14, borderRadius: 12, gap: 6, borderWidth: 1 }} class="bg-card border-border">
          <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
            <Text class="text-foreground" style={{ fontSize: 14, fontWeight: "600" }}>
              运行环境与零遥测诊断
            </Text>
            <Button
              onPress={copyDiagnostics}
              style={{ paddingVertical: 5, paddingHorizontal: 10, borderRadius: 7 }}
              class="bg-secondary"
            >
              <Text class="text-foreground" style={{ fontSize: 11 }}>
                一键复制诊断
              </Text>
            </Button>
          </View>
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
    </Scroll>
  );
}
