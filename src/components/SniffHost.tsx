import { View, WebView, signal, untracked, type WebViewRef } from "nsh";
import { say } from "../stores/app";
import * as player from "../stores/player";
import { SAFARI } from "../web/video";

const SNIFF_JS = `
(function() {
  if (window.__fluxSniffed) return;
  window.__fluxSniffed = true;
  var sent = false;
  var MEDIA = /\\.(m3u8|mp4|flv|webm)(\\?|#|$)/i;
  function report(u) {
    if (sent || !u || typeof u !== "string") return;
    if (!/^https?:\\/\\//i.test(u)) return;
    if (!MEDIA.test(u) || /\\.ts(\\?|$)/i.test(u)) return;
    sent = true;
    try { window.nsh?.postMessage?.(JSON.stringify({ fluxSniff: u })); } catch {}
    try { window.webkit?.messageHandlers?.nsh?.postMessage?.(JSON.stringify({ fluxSniff: u })); } catch {}
  }
  var origFetch = window.fetch;
  if (origFetch) {
    window.fetch = function(input) {
      try { report(typeof input === "string" ? input : input && input.url); } catch {}
      return origFetch.apply(this, arguments);
    };
  }
  var origOpen = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function(m, url) {
    try { report(url); } catch {}
    return origOpen.apply(this, arguments);
  };
  setInterval(function() {
    if (sent) return;
    var vids = document.querySelectorAll("video, source");
    for (var i = 0; i < vids.length; i++) {
      var s = vids[i].currentSrc || vids[i].src;
      if (s) report(s);
    }
  }, 600);
})();
`;

/** Silently sniffs direct .m3u8 / .mp4 streams from JS-encrypted web-only playback pages. */
export function SniffHost() {
  const sniffedFor = signal("");
  const current = () => {
    const p = player.playable();
    if (!p || !p.page || !p.url.startsWith("http")) return "";
    if (sniffedFor() === p.url) return "";
    return p.url;
  };
  const target = current();
  if (!target) return null;

  return (
    <View style={{ position: "absolute", width: 1, height: 1, opacity: 0.01, overflow: "hidden", pointerEvents: "none" }}>
      <WebView
        ref={(_v: WebViewRef) => undefined}
        src={target}
        userAgent={SAFARI}
        injectedJavaScript={SNIFF_JS}
        onMessage={(e) => {
          try {
            const msg = JSON.parse(e.data) as { fluxSniff?: string };
            if (!msg.fluxSniff) return;
            const now = untracked(player.playable);
            if (!now || now.url !== target || !now.page) return;
            sniffedFor.set(target);
            player.playable.set({ ...now, url: msg.fluxSniff, page: false });
            say("已嗅探到直链，已切换原生播放");
          } catch {}
        }}
      />
    </View>
  );
}
