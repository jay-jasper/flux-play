import { View, WebView, cleanup, effect, signal, untracked, type ViewStyle, type WebViewRef } from "nsh";
import { api } from "../bridge/engine";
import * as player from "../stores/player";
import * as tools from "../stores/tools";
import { FILM_SECS, SNIFF_SCRIPT, type PageStream } from "../web/sniff";
import { SAFARI, VIDEO_SCRIPT, pageNow, type PageFrame, type PageReport, type PageWish } from "../web/video";

/** A page without a video for this long has something to ask, such as a login: it is shown whole. */
const PATIENCE_MS = 12_000;
/** In a narrower page 红果 loads no video and TikTok shows a black one: the page is this wide, and its middle in view. */
const PAGE_WIDTH = 1180;
/** Players stand in frames of frames; more than these are a circle. */
const MOST_FRAMES = 4;

/** The pages whose stream was looked for: where the app could not play it, the page goes on doing so. */
const sniffed = new Set<string>();

/** A video that only its own web page plays: the page is reduced to it and follows the app's controls. */
export function PageVideo(p: { url: string; style: ViewStyle }) {
  let view: WebViewRef | null = null;
  let ready = false;
  let ended = false;
  const width = signal(PAGE_WIDTH);
  const height = signal(1);
  const been = new Set([p.url]);
  const pageWidth = () => (player.wholePage() ? width() : Math.max(width(), PAGE_WIDTH));
  const wish = (): PageWish => ({
    paused: player.paused(),
    muted: player.muted(),
    volume: player.volume(),
    rate: player.speed(),
    fit: player.fit(),
    width: width(),
    filter: tools.brightness() === 1 ? "" : `brightness(${tools.brightness()})`,
    transform: tools.transformOf({ width: width(), height: height() }, player.shape()) ?? "",
    whole: player.wholePage(),
  });
  const tell = () => view?.injectJavaScript(`window.__flux && window.__flux.set(${JSON.stringify(untracked(wish))})`);
  effect(() => {
    wish();
    tell();
  });
  let late: ReturnType<typeof setTimeout>;
  function wait() {
    clearTimeout(late);
    late = setTimeout(() => {
      if (ready) return;
      // A frame alone may refuse to play: the page around it is what the user knows.
      if (been.size > 1) view?.load({ src: p.url });
      player.showWholePage("没有找到能直接控制的视频，已显示完整网页");
    }, PATIENCE_MS);
  }
  wait();
  const shoot = async () => (await view!.evaluate("window.__flux ? window.__flux.shoot() : { why: '网页还没有准备好' }", { timeout: 10_000 })).value as { data?: string; why?: string };
  pageNow.shoot = shoot;
  let gone = false;
  cleanup(() => {
    gone = true;
    clearTimeout(late);
    if (pageNow.shoot === shoot) pageNow.shoot = null;
    // A page may live on for a while after its view is gone, and be heard.
    view?.injectJavaScript("window.__flux && window.__flux.stop()");
  });

  /** Goes over to the page's own stream where the app can play it: this view goes then, and with it its sound. */
  async function goOver() {
    sniffed.add(p.url);
    try {
      const found = (await view!.evaluate("window.__fluxStream ? window.__fluxStream() : null", { timeout: 10_000 })).value as PageStream | null;
      if (!found || found.locked || found.secs < FILM_SECS) return;
      const stream = await api.openFromPage(found, SAFARI);
      const now = untracked(player.playable);
      if (gone || !now?.page || now.url !== p.url || untracked(player.wholePage)) return api.release(stream.session_id);
      player.playInstead(stream);
    } catch {
      // The page plays on.
    }
  }

  function hear(data: string) {
    if (gone) return;
    if (data === "hello") return tell();
    let r: PageReport | PageFrame;
    try {
      r = JSON.parse(data) as PageReport | PageFrame;
    } catch {
      return;
    }
    if ("frame" in r) {
      if (ready || untracked(player.wholePage) || been.has(r.frame) || been.size > MOST_FRAMES) return;
      been.add(r.frame);
      wait();
      // As the page around it would open it.
      return view?.load({ src: r.frame, headers: { Referer: r.from } });
    }
    if (typeof r.at !== "number") return;
    // Black until it moves: the cover stays that long.
    if (r.ready && !ready && r.at > 0.05) {
      ready = true;
      clearTimeout(late);
      player.onLoad(r.total, r.width, r.height);
    }
    if (!ready) return;
    // The pages of the user's own sources; the platforms' are looked after by themselves.
    if (r.total >= FILM_SECS && r.at > 1 && !r.locked && !sniffed.has(p.url) && untracked(player.item)?.platform === "mytv") void goOver();
    player.onBuffer(r.waiting && !untracked(player.paused));
    player.onProgress(r.at, r.total || null);
    if (r.ended && !ended) player.onEnd();
    ended = r.ended;
  }

  return (
    <View onLayout={(e) => {
        width.set(Math.max(1, Math.round(e.bounds.size.width)));
        height.set(Math.max(1, Math.round(e.bounds.size.height)));
      }} style={{ ...p.style, overflow: "hidden" }}>
      <WebView
        ref={(v: WebViewRef) => {
          view = v;
          player.attachVideo({ seek: (s) => view?.injectJavaScript(`window.__flux && (window.__flux.seek = ${s})`) });
        }}
        src={p.url}
        userAgent={SAFARI}
        injectedJavaScript={`${VIDEO_SCRIPT}\n${SNIFF_SCRIPT}`}
        onMessage={(e) => hear(e.data)}
        onError={(e) => player.onError(e.message)}
        style={{ position: "absolute", top: 0, bottom: 0, width: pageWidth(), left: (width() - pageWidth()) / 2 }}
      />
    </View>
  );
}
