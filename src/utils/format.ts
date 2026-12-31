/** `3725` → `1:02:05`. */
export function clock(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "0:00";
  const s = Math.floor(seconds);
  const mm = Math.floor(s / 60) % 60;
  const ss = String(s % 60).padStart(2, "0");
  const h = Math.floor(s / 3600);
  return h > 0 ? `${h}:${String(mm).padStart(2, "0")}:${ss}` : `${mm}:${ss}`;
}

/** `123456` → `12.3万`. */
export function count(n: number): string {
  if (n >= 1e8) return `${trim(n / 1e8)}亿`;
  if (n >= 1e4) return `${trim(n / 1e4)}万`;
  return String(n);
}

function trim(n: number): string {
  return n >= 100 ? String(Math.round(n)) : n.toFixed(1).replace(/\.0$/, "");
}

export function bytes(n: number): string {
  if (n >= 1 << 30) return `${(n / (1 << 30)).toFixed(2)} GB`;
  if (n >= 1 << 20) return `${(n / (1 << 20)).toFixed(1)} MB`;
  return `${Math.round(n / 1024)} KB`;
}

/** Seconds since the epoch → `刚刚`, `5 分钟前`, `3 天前`, `2026-12-30`. */
export function ago(secs: number, now = Date.now()): string {
  const d = Math.floor(now / 1000) - secs;
  if (d < 60) return "刚刚";
  if (d < 3600) return `${Math.floor(d / 60)} 分钟前`;
  if (d < 86400) return `${Math.floor(d / 3600)} 小时前`;
  if (d < 86400 * 7) return `${Math.floor(d / 86400)} 天前`;
  const t = new Date(secs * 1000);
  return `${t.getFullYear()}-${String(t.getMonth() + 1).padStart(2, "0")}-${String(t.getDate()).padStart(2, "0")}`;
}

/** A cover the app can load at the size it shows: https, and Bilibili's scaled down. */
export function cover(url: string, width = 480): string {
  if (!url) return "";
  let u = url.startsWith("//") ? `https:${url}` : url;
  if (/^http:\/\/[^/]*(hdslb\.com|xmcdn\.com|huya\.com|msstatic\.com|byteimg\.com)/.test(u)) u = `https:${u.slice(5)}`;
  if (/hdslb\.com\/bfs\//.test(u) && !u.includes("@")) u += `@${width}w.jpg`;
  return u;
}
