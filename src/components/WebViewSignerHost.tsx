import { signal, View, WebView } from "nsh";
import { showToast } from "../stores/appStore";

export const activeSignerUrl = signal<string | null>(null);
let idleTimer: ReturnType<typeof setTimeout> | null = null;

/**
 * Lazily mounts a hidden WebView signer for Douyin/YouTube anti-bot challenges,
 * then destroys it automatically after 15 seconds idle to keep memory footprint minimal.
 */
export function triggerLazyWebViewSigner(targetUrl: string) {
  activeSignerUrl.set(targetUrl);
  showToast("检测到风控，已按需拉起低内存 WebView 签名器（15 秒闲置自动销毁）");
  if (idleTimer) clearTimeout(idleTimer);
  idleTimer = setTimeout(() => {
    activeSignerUrl.set(null);
    idleTimer = null;
  }, 15_000);
}

export function WebViewSignerHost() {
  const url = activeSignerUrl();
  if (!url) {
    return <View />;
  }
  return (
    <View style={{ position: "absolute", width: 1, height: 1, opacity: 0 }}>
      <WebView
        src={url}
        style={{ width: 1, height: 1 }}
        onLoad={() => {
          showToast("按需签名页已就绪，可重新点击加载");
        }}
      />
    </View>
  );
}
