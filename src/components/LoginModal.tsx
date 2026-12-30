import { signal, Text, View, WebView, type WebViewRef } from "nsh";
import { Button } from "nsh/base";
import { bridge, type PlatformKey } from "../bridge/engine";
import { loginModalPlatform, showToast } from "../stores/appStore";
import { glass } from "../styles/glass";

const LOGIN_URLS: Partial<Record<PlatformKey, { name: string; url: string; secretKey: string }>> = {
  douyin: {
    name: "抖音",
    url: "https://www.douyin.com/user/self",
    secretKey: "douyin_cookie",
  },
  bilibili: {
    name: "哔哩哔哩",
    url: "https://passport.bilibili.com/login",
    secretKey: "bilibili_cookie",
  },
  tiktok: {
    name: "TikTok",
    url: "https://www.tiktok.com/login",
    secretKey: "tiktok_cookie",
  },
  youtube: {
    name: "YouTube",
    url: "https://accounts.google.com/ServiceLogin?service=youtube",
    secretKey: "youtube_cookie",
  },
  ximalaya: {
    name: "喜马拉雅",
    url: "https://www.ximalaya.com/passport/login",
    secretKey: "ximalaya_cookie",
  },
};

export function LoginModal() {
  const plat = loginModalPlatform();
  if (!plat) return <View />;
  const cfg = LOGIN_URLS[plat];
  if (!cfg) return <View />;

  let wvRef: WebViewRef | null = null;
  const tip = signal<string>(`请在下方 ${cfg.name} 官方页面扫码或账号登录，完成后点击「同步登录态」`);

  const captureCookie = async () => {
    if (!wvRef) {
      showToast("登录页面仍在初始化，请稍候");
      return;
    }
    try {
      const res = await wvRef.evaluate("document.cookie");
      const cookie = typeof res.value === "string" ? res.value.trim() : "";
      if (!cookie) {
        tip.set("暂未检测到有效 Cookie，请确认页面已登录成功后再点击同步");
        return;
      }
      const saved = bridge.saveSecret(cfg.secretKey, cookie);
      if (saved.ok) {
        showToast(`${cfg.name} 登录态已保存至本机（零遥测），正在解锁完整功能`);
        loginModalPlatform.set(null);
      } else {
        tip.set(`保存失败：${saved.error}`);
      }
    } catch (e) {
      tip.set(`读取会话失败：${String(e)}`);
    }
  };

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
          width: 780,
          height: 580,
          maxWidth: "100%",
          maxHeight: "100%",
          padding: 18,
          borderRadius: 24,
          gap: 12,
          ...g.modalSheet,
        }}
      >
        <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
          <View style={{ flex: 1, gap: 2 }}>
            <Text class="text-foreground" style={{ fontSize: 16, fontWeight: "700" }}>
              {`${cfg.name} · 内置 WebView 安全登录`}
            </Text>
            <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
              {tip()}
            </Text>
          </View>
          <View style={{ flexDirection: "row", gap: 8 }}>
            <Button
              onPress={() => void captureCookie()}
              style={{ paddingVertical: 7, paddingHorizontal: 14, borderRadius: 11, ...g.prismActive }}
            >
              <Text class="text-primary-foreground" style={{ fontSize: 12, fontWeight: "700" }}>
                已完成登录，同步会话
              </Text>
            </Button>
            <Button
              onPress={() => loginModalPlatform.set(null)}
              style={{ paddingVertical: 7, paddingHorizontal: 12, borderRadius: 11, ...g.glassPill }}
            >
              <Text class="text-foreground" style={{ fontSize: 12, fontWeight: "600" }}>
                关闭
              </Text>
            </Button>
          </View>
        </View>

        <View style={{ flex: 1, borderRadius: 14, overflow: "hidden", borderWidth: 1, borderColor: g.hairlineColor }}>
          <WebView
            ref={(r) => {
              wvRef = r;
            }}
            src={cfg.url}
            style={{ flex: 1 }}
          />
        </View>
      </View>
    </View>
  );
}
