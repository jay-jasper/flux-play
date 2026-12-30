export interface SubtitleCue {
  startMs: number;
  endMs: number;
  text: string;
}

function parseTimestamp(raw: string): number | null {
  const clean = raw.trim().replace(",", ".");
  const [hms, msPart] = clean.split(".");
  if (!hms) return null;
  const parts = hms.split(":").map((n) => Number(n));
  if (parts.some((n) => Number.isNaN(n))) return null;
  const ms = msPart ? Number(msPart.slice(0, 3).padEnd(3, "0")) : 0;
  if (parts.length === 2) {
    return (parts[0] * 60 + parts[1]) * 1000 + ms;
  }
  if (parts.length === 3) {
    return (parts[0] * 3600 + parts[1] * 60 + parts[2]) * 1000 + ms;
  }
  return null;
}

export function parseWebVtt(vtt: string): SubtitleCue[] {
  const cues: SubtitleCue[] = [];
  const lines = vtt.split(/\r?\n/);
  let i = 0;
  while (i < lines.length) {
    const line = lines[i].trim();
    if (line.includes("-->")) {
      const [startRaw, endRaw] = line.split("-->");
      const startMs = parseTimestamp(startRaw);
      const endMs = parseTimestamp((endRaw ?? "").trim().split(/\s+/)[0] ?? "");
      i += 1;
      const body: string[] = [];
      while (i < lines.length && lines[i].trim() !== "") {
        body.push(lines[i].trim());
        i += 1;
      }
      if (startMs !== null && endMs !== null && body.length > 0) {
        cues.push({ startMs, endMs, text: body.join("\n") });
      }
    } else {
      i += 1;
    }
  }
  return cues;
}

export function findActiveCue(cues: SubtitleCue[], currentMs: number): SubtitleCue | null {
  let lo = 0;
  let hi = cues.length - 1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    const c = cues[mid];
    if (currentMs < c.startMs) {
      hi = mid - 1;
    } else if (currentMs > c.endMs) {
      lo = mid + 1;
    } else {
      return c;
    }
  }
  return null;
}
