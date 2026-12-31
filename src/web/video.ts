/** What the script in a page tells about its video. */
export interface PageReport {
  at: number;
  total: number;
  ready: boolean;
  waiting: boolean;
  ended: boolean;
  width: number;
  height: number;
  /** Its frames are locked to its player: they cannot be copied. */
  locked: boolean;
}
/** The page itself has no video, but a frame of it that is another page. */
export interface PageFrame {
  frame: string;
  from: string;
}
export interface PageWish {
  paused: boolean;
  muted: boolean;
  volume: number;
  rate: number;
  fit: string;
  /** The width of the part in view, in the middle of the page. */
  width: number;
  /** The user's own look of the picture, as CSS. */
  filter: string;
  transform: string;
  /** The page shows all of itself, not only its video. */
  whole: boolean;
}

/** The page that plays now, for what is asked of it from elsewhere. */
export const pageNow: { shoot: (() => Promise<{ data?: string; why?: string }>) | null } = { shoot: null };

/** Safari's, which the web view is. */
export const SAFARI =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Safari/605.1.15";

/**
 * Runs in a page that plays a video: fills the page with it, does what `window.__flux.wish` says
 * and reports where it is. Everything else of the page is hidden, not removed, and comes back with `whole`.
 */
export const VIDEO_SCRIPT = `(() => {
  if (window.__flux) return;
  const flux = (window.__flux = { wish: null, seek: null });
  const style = document.createElement("style");
  style.textContent = "html.flux,html.flux body{background:#000!important;overflow:hidden!important}" +
    "html.flux *{visibility:hidden!important}" +
    "html.flux .flux-up{transform:none!important;filter:none!important;backdrop-filter:none!important;perspective:none!important;contain:none!important;will-change:auto!important;container-type:normal!important;clip-path:none!important;opacity:1!important}" +
    "html.flux .flux-video{visibility:visible!important;opacity:1!important;position:fixed!important;top:0!important;bottom:auto!important;right:auto!important;left:calc(50vw - var(--flux-width,100vw) / 2)!important;width:var(--flux-width,100vw)!important;height:100vh!important;max-width:none!important;max-height:none!important;margin:0!important;transform:var(--flux-transform,none)!important;filter:var(--flux-filter,none)!important;border-radius:0!important;background:#000!important;z-index:2147483646!important;object-fit:var(--flux-fit,contain)!important}" +
    "html.flux canvas.flux-video{z-index:2147483647!important}";
  document.documentElement.appendChild(style);
  let video = null;
  // Players often stand in frames. One of the same site is reached into; another site's is told of, for the app to open.
  function inFrames() {
    const found = [];
    for (const f of document.querySelectorAll("iframe")) {
      try { if (f.contentDocument) found.push(...[...f.contentDocument.querySelectorAll("video")].filter((v) => v.currentSrc || v.src || v.readyState > 0)); } catch {}
    }
    return found;
  }
  let since = Date.now();
  let told = "";
  function tellFrame() {
    if (Date.now() - since < 2500) return;
    const { innerWidth: w, innerHeight: h } = window;
    const big = [...document.querySelectorAll("iframe")]
      .map((f) => ({ src: f.src, r: f.getBoundingClientRect(), plays: f.allowFullscreen || /play|video|embed|m3u8/i.test(f.src) }))
      .filter((f) => /^https?:/.test(f.src) && f.r.width >= 240 && f.r.height >= 135 && (f.plays || f.r.width * f.r.height > w * h * 0.2))
      .sort((a, b) => b.plays - a.plays || b.r.width * b.r.height - a.r.width * a.r.height)[0];
    if (!big || big.src === told) return;
    told = big.src;
    window.nsh.postMessage(JSON.stringify({ frame: big.src, from: location.href }));
  }
  function find() {
    const all = [...document.querySelectorAll("video")].filter((v) => v.currentSrc || v.src || v.readyState > 0);
    const playing = all.find((v) => !v.paused && !v.ended);
    if (video && all.includes(video) && (!playing || playing === video)) return video;
    return playing || all[0] || inFrames()[0] || null;
  }
  // TikTok paints what its video decodes on a canvas beside it.
  function canvasOf(v) {
    let e = v.parentElement;
    for (let i = 0; e && i < 4; i++, e = e.parentElement) {
      const c = [...e.querySelectorAll("canvas")].find((c) => c.width >= 240 && c.height >= 240);
      if (c) return c;
    }
    return null;
  }
  // Again each time: the page's own scripts write classes anew.
  function take(v) {
    if (video && video !== v) document.querySelectorAll(".flux-video").forEach((e) => e.classList.remove("flux-video"));
    video = v;
    for (const shown of [v, canvasOf(v)]) {
      if (!shown) continue;
      shown.classList.add("flux-video");
      for (let e = shown.parentElement; e && e !== document.documentElement; e = e.parentElement) e.classList.add("flux-up");
    }
  }
  function tick() {
    const w = flux.wish;
    if (!w) return;
    const v = find();
    if (v && v.ownerDocument !== document) {
      // The same site's: its own page is opened too, where it can fill the window.
      const own = v.ownerDocument.location.href;
      if (/^https?:/.test(own) && own !== told) {
        told = own;
        window.nsh.postMessage(JSON.stringify({ frame: own, from: location.href }));
      }
      return;
    }
    if (v) take(v);
    else if (!w.whole) tellFrame();
    document.documentElement.classList.toggle("flux", !w.whole && !!v);
    if (!v) return;
    if (!w.whole) {
      v.loop = false;
      v.controls = false;
      if (v.muted !== w.muted) v.muted = w.muted;
      if (Math.abs(v.volume - w.volume) > 0.01) v.volume = w.volume;
      if (v.playbackRate !== w.rate) v.playbackRate = w.rate;
      document.documentElement.style.setProperty("--flux-fit", w.fit);
      document.documentElement.style.setProperty("--flux-filter", w.filter || "none");
      document.documentElement.style.setProperty("--flux-transform", w.transform || "none");
      document.documentElement.style.setProperty("--flux-width", w.width + "px");
      if (flux.seek !== null && v.readyState > 0) {
        v.currentTime = flux.seek;
        flux.seek = null;
      }
      if (w.paused && !v.paused) v.pause();
      if (!w.paused && v.paused && !v.ended) v.play().catch(() => {});
    }
    window.nsh.postMessage(JSON.stringify({
      at: v.currentTime, total: Number.isFinite(v.duration) ? v.duration : 0,
      ready: v.readyState >= 2, waiting: v.readyState < 3 && !v.ended, ended: v.ended,
      width: v.videoWidth, height: v.videoHeight, locked: !!(v.mediaKeys || v.webkitKeys),
    }));
  }
  // The frame in view as a PNG, or why there is none.
  flux.shoot = () => {
    const v = video;
    if (!v || v.readyState < 2) return { why: "画面还没有出来" };
    if (v.mediaKeys || v.webkitKeys) return { why: "这个视频有版权保护，网站不允许截图" };
    const from = canvasOf(v) || v;
    const c = document.createElement("canvas");
    c.width = v.videoWidth || from.width;
    c.height = v.videoHeight || from.height;
    try {
      c.getContext("2d").drawImage(from, 0, 0, c.width, c.height);
      return { data: c.toDataURL("image/png") };
    } catch (e) {
      return { why: e.name === "SecurityError" ? "视频来自另一个网站，浏览器不允许读取它的画面" : e.message };
    }
  };
  flux.set = (wish) => { flux.wish = wish; tick(); };
  const ticking = setInterval(tick, 250);
  flux.stop = () => {
    clearInterval(ticking);
    flux.wish = null;
    document.querySelectorAll("video").forEach((v) => { v.muted = true; v.pause(); });
  };
  window.nsh.postMessage("hello");
})();`;

/** A platform whose search only its own page can do. */
export interface PageSearch {
  url: (words: string) => string;
  /** Part of the link of a video, and what follows it is the video's id. */
  link: string;
}

export const PAGE_SEARCH: Record<string, PageSearch> = {
  // For a visitor: its search asks for an account, a tag's page does not.
  tiktok: { url: (q) => `https://www.tiktok.com/tag/${encodeURIComponent(q.replace(/[\s#]+/g, ""))}`, link: "/video/(\\d+)" },
  hongguo: { url: (q) => `https://hongguoduanju.com/search/${encodeURIComponent(q)}`, link: "series_id=(\\d+)" },
  douyin: { url: (q) => `https://www.douyin.com/search/${encodeURIComponent(q)}?type=video`, link: "/video/(\\d+)" },
};

/** TikTok's own search, for an account. */
export const TIKTOK_SEARCH: PageSearch = { url: (q) => `https://www.tiktok.com/search/video?q=${encodeURIComponent(q)}`, link: "/video/(\\d+)" };

/** Tells the app of a press on a video's link instead of following it: `{ id, title, cover }`; the page's own previews stay still. */
export const linkScript = (link: string) => `(() => {
  if (window.__fluxLinks) return;
  window.__fluxLinks = true;
  const link = new RegExp(${JSON.stringify(link)});
  document.addEventListener("play", (e) => e.target.pause && e.target.pause(), true);
  addEventListener("click", (e) => {
    const a = e.target.closest && e.target.closest("a[href]");
    const found = a && link.exec(a.href);
    if (!found) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    const img = a.querySelector("img") || (a.parentElement && a.parentElement.querySelector("img"));
    const text = (a.innerText || (img && img.alt) || "").trim();
    const lines = ((img && img.alt) || text).split("\\n").map((l) => l.trim());
    const title = (lines.find((l) => l && !/^[\\d.,]+\\s*[万亿KMB]?(热度)?$/.test(l)) || "").slice(0, 120);
    window.nsh.postMessage(JSON.stringify({ id: found[1], title, cover: (img && img.src) || "" }));
  }, true);
})();`;
