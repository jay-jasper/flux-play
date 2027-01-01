/** Finds the stream a page plays, for the app to play it itself, with danmaku and downloads and all. */

/** What a page tells of its video. */
export interface PageStream {
  /** The playlists it loaded, the latest first. */
  lists: string[];
  /** The video's own address, where it has one. */
  file: string;
  secs: number;
  /** It is locked to the page's player. */
  locked: boolean;
  page: string;
}

/**
 * Runs in the page that plays, and only looks: the page is loaded once and heard once. Whether one of
 * the playlists is the video, and not what was shown before it, its length tells.
 */
export const SNIFF_SCRIPT = `(() => {
  if (window.__fluxStream) return;
  const lists = new Set();
  const note = (e) => { if (/\\.m3u8([?#]|$)/i.test(e.name)) { lists.delete(e.name); lists.add(e.name); } };
  try {
    performance.setResourceTimingBufferSize(3000);
    new PerformanceObserver((l) => l.getEntries().forEach(note)).observe({ type: "resource", buffered: true });
  } catch {}
  window.__fluxStream = () => {
    const v = [...document.querySelectorAll("video")].find((v) => v.readyState > 0 && !v.ended && v.currentSrc);
    return {
      lists: [...lists].reverse().slice(0, 12),
      file: v && /^https?:/.test(v.currentSrc) ? v.currentSrc : "",
      secs: v && Number.isFinite(v.duration) ? v.duration : 0,
      locked: !!(v && (v.mediaKeys || v.webkitKeys)),
      page: location.href,
    };
  };
})();`;

/** What comes before a film is shorter. */
export const FILM_SECS = 300;
