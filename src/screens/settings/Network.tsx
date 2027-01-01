import { unreached } from "../../stores/reach";
import { Clipboard, Text, View, openUrl, signal, untracked, type InputRef } from "nsh";
import { Input } from "nsh/base";
import { api, message } from "../../bridge/engine";
import { QrCode } from "../../components/QrCode";
import { PLATFORM_NAMES, save, saved, say } from "../../stores/app";
import { FIELD, Logo, SecretField, TextButton } from "../../ui/kit";
import { Group, attempt, told } from "./parts";

/** The least that shows each platform answers. */
const TESTS: [string, () => Promise<unknown>][] = [
  ...["douyin", "bilibili", "renren", "hongguo", "youtube", "tiktok"].map((p): [string, () => Promise<unknown>] => [p, () => api.feed(p, "", "", "")]),
  ["fanqie", () => api.books("", "", 1)],
  ["bangumi", () => api.feed("bangumi", "1", "", "")],
  ["ximalaya", () => api.audioCategories("ximalaya")],
  ["podcast", () => api.albums("podcast", "", "", 1)],
];

export function Network() {
  const proxy = signal(told(() => api.getSetting("overseas_proxy"), ""));
  const found = signal<Record<string, { text: string; ok: boolean }>>({});
  const testing = signal(false);

  async function check() {
    testing.set(true);
    found.set({});
    await Promise.all(
      TESTS.map(async ([platform, ask]) => {
        const from = Date.now();
        let said: { text: string; ok: boolean };
        try {
          await ask();
          said = { ok: true, text: `连得上，${((Date.now() - from) / 1000).toFixed(1)} 秒` };
        } catch (e) {
          said = { ok: false, text: unreached(message(e), platform)?.short ?? message(e) };
        }
        found.update((f) => ({ ...f, [platform]: said }));
      }),
    );
    testing.set(false);
  }

  const lanStatus = signal(told(() => api.lanWebStatus(), { running: false, port: 18999, url: "", has_pin: false, qr_svg: "" }));
  const lanPort = signal(saved("lan_web_port") || String(lanStatus().port || 18999));
  const lanPin = signal(saved("lan_web_pin") || "");
  const lanBusy = signal(false);
  const tunStatus = signal(
    told(() => api.tunnelStatus(), {
      running: false,
      provider: "",
      url: "",
      qr_svg: "",
      has_cloudflared: false,
      has_tailscale: false,
      note: "",
    }),
  );
  const tunBusy = signal(false);
  /** The public tunnel was asked for: it takes a PIN of at least that length. */
  const askedTunnel = signal(false);
  const PIN_LEAST = 6;
  const pinShort = () => [...lanPin().trim()].length < PIN_LEAST;
  let pinField: InputRef | null = null;

  async function startLan() {
    const port = Math.max(1024, Math.min(65535, Number.parseInt(untracked(lanPort).trim(), 10) || 18999));
    const pin = untracked(lanPin).trim();
    lanStatus.set(await api.lanWebStart(port, pin));
    // Kept once it runs with them: what is saved tells which PIN that is.
    save("lan_web_port", String(port));
    save("lan_web_pin", pin);
  }

  async function startTunnel(provider: "cloudflared" | "tailscale") {
    askedTunnel.set(true);
    if (untracked(pinShort)) {
      pinField?.focus();
      return say(`公网访问要先在上面设一个至少 ${PIN_LEAST} 位的 PIN 码`);
    }
    tunBusy.set(true);
    try {
      // Started again when another PIN was filled in since.
      const ran = untracked(lanStatus).running;
      const anew = !ran || !untracked(lanStatus).has_pin || untracked(lanPin).trim() !== saved("lan_web_pin");
      if (anew) await startLan();
      const st = await api.tunnelStart(provider);
      tunStatus.set(st);
      say(`公网隧道已开启：${st.url}${ran && anew ? "。PIN 码换了，手机上要重新输入" : ""}`);
    } catch (e) {
      say(message(e));
    } finally {
      tunBusy.set(false);
    }
  }

  function stopTunnel() {
    tunStatus.set(api.tunnelStop());
    say("公网隧道已停止");
  }

  async function toggleLanWeb() {
    lanBusy.set(true);
    try {
      if (lanStatus().running) {
        lanStatus.set(api.lanWebStop());
        tunStatus.set(api.tunnelStatus());
        say("局域网 Web 服务已停止");
      } else {
        await startLan();
        say(`局域网 Web 已启动：${lanStatus().url}`);
      }
    } catch (e) {
      say(message(e));
    } finally {
      lanBusy.set(false);
    }
  }

  return (
    <>
      <Group title="局域网 Web 访问">
        <View style={{ paddingTop: 4, paddingBottom: 16, gap: 12 }}>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            开启后，同一局域网的手机、iPad、电视或电脑浏览器打开下方地址即可直接搜番、换源、播 BT/本地视频（流媒体由本机代理，无需客户端）。
          </Text>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="端口" placeholder="端口（默认 18999）" value={lanPort()} onChange={(e) => lanPort.set(e.value)} />
            <SecretField label="访问 PIN 码" placeholder={`PIN 码，公网访问至少 ${PIN_LEAST} 位`} value={lanPin()} onChange={(v) => lanPin.set(v)} wrong={askedTunnel() && pinShort()} input={(r) => (pinField = r)} />
            <TextButton
              kind={lanStatus().running ? undefined : "primary"}
              label={lanBusy() ? "请稍等" : lanStatus().running ? "停止服务" : "开启服务"}
              disabled={lanBusy()}
              onPress={() => void toggleLanWeb()}
            />
          </View>
          {askedTunnel() && pinShort() ? <Text class="text-[12px] text-destructive">{`公网访问要至少 ${PIN_LEAST} 位的 PIN 码。`}</Text> : null}
          {() =>
            lanStatus().running ? (
              <View class="flex-row items-center" style={{ gap: 16 }}>
                <QrCode svg={lanStatus().qr_svg} label="局域网地址的二维码" />
                <View class="flex-1" style={{ gap: 8 }}>
                  <Text class="text-[13px] font-medium text-primary" style={{ userSelect: "text" }}>{lanStatus().url}</Text>
                  <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
                    {lanStatus().has_pin ? "用手机相机扫一扫，再输入 PIN 码。" : "用手机相机扫一扫就能打开。没有设 PIN 码，同一网络里的人也都能打开；要设的话，先停止服务，填好再开启。"}
                  </Text>
                  <View class="flex-row" style={{ gap: 8 }}>
                    <TextButton label="复制地址" onPress={() => void Clipboard.writeText(lanStatus().url).then(() => say("局域网地址已复制"))} />
                    <TextButton label="在浏览器打开" onPress={() => void openUrl(lanStatus().url)} />
                  </View>
                </View>
              </View>
            ) : null
          }
        </View>
      </Group>
      <Group title="公网访问">
        <View style={{ paddingTop: 4, paddingBottom: 16, gap: 10 }}>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            {`出门在外也能用手机浏览器看家里电脑上的片库、BT 缓存、生词本和一起看房间。链接在公网上谁都能打开，只靠 PIN 码挡着：先在上面设一个至少 ${PIN_LEAST} 位、别人猜不到的。`}
          </Text>
          <View class="flex-row flex-wrap items-center" style={{ gap: 8 }}>
            {tunStatus().running ? (
              <TextButton kind="danger" label="停止公网隧道" onPress={stopTunnel} />
            ) : (
              <>
                <TextButton kind="primary" label={tunBusy() ? "正在建立隧道…" : "Cloudflare HTTPS 隧道"} disabled={tunBusy()} onPress={() => void startTunnel("cloudflared")} />
                <TextButton label="Tailscale 组网地址" disabled={tunBusy()} onPress={() => void startTunnel("tailscale")} />
              </>
            )}
          </View>
          <Text class="text-[12px] text-muted-foreground">{tunStatus().note}</Text>
          {tunStatus().running ? (
            <View class="flex-row items-center" style={{ gap: 16 }}>
              <QrCode svg={tunStatus().qr_svg} label="公网链接的二维码" />
              <View class="flex-1" style={{ gap: 8 }}>
                <Text class="text-[13px] font-medium text-primary" style={{ userSelect: "text" }}>{tunStatus().url}</Text>
                <View class="flex-row" style={{ gap: 8 }}>
                  <TextButton label="复制公网链接" onPress={() => void Clipboard.writeText(tunStatus().url).then(() => say("公网链接已复制"))} />
                  <TextButton label="打开" onPress={() => void openUrl(tunStatus().url)} />
                </View>
              </View>
            </View>
          ) : null}
        </View>
      </Group>
      <Group title="海外代理">
        <View style={{ paddingTop: 4, paddingBottom: 16, gap: 12 }}>
          <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>
            用于 YouTube、TikTok，以及 Wallhaven、GitHub 等国外网站；国内平台始终直连。TikTok 的播放页和登录网页走系统代理。留空表示不使用。
          </Text>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="海外代理地址" placeholder="http://127.0.0.1:7890" value={proxy()} onChange={(e) => proxy.set(e.value)} />
            <TextButton label="保存" onPress={() => attempt(() => api.setProxy(proxy().trim()), proxy().trim() ? "代理已保存" : "已停用代理")} />
          </View>
        </View>
      </Group>
      <Group title="连接测试">
        {TESTS.map(([platform], i) => (
          <View class={`flex-row items-center ${i === 0 ? "" : "border-t border-border"}`} style={{ minHeight: 48, paddingVertical: 8, gap: 12 }}>
            <Logo platform={platform} size={24} />
            <Text class="text-[14px] text-foreground" style={{ width: 96 }}>{PLATFORM_NAMES[platform]!}</Text>
            <Text class={`flex-1 text-[12px] text-right ${found()[platform]?.ok ? "text-primary" : found()[platform] ? "text-destructive" : "text-muted-foreground"}`} style={{ lineHeight: 18 }}>
              {found()[platform]?.text ?? (testing() ? "正在连接" : "还没有测试")}
            </Text>
          </View>
        ))}
        <View class="flex-row justify-center border-t border-border" style={{ paddingVertical: 16 }}>
          <TextButton kind="primary" label={testing() ? "正在测试" : "测试连接"} disabled={testing()} onPress={() => void check()} />
        </View>
      </Group>
    </>
  );
}
