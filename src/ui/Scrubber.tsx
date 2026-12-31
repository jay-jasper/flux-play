import { Text, View, signal } from "nsh";
import { clock } from "../utils/format";
import { glass } from "./glass";
import { Slider } from "nsh/base";

/** A slider that seeks once let go, and follows `value` otherwise. */
export function Scrubber(p: {
  label: string;
  value: number;
  max: number;
  onSeek: (value: number) => void;
  /** Reports while it is dragged, too. */
  live?: boolean;
  step?: number;
  white?: boolean;
  /** Inside a `group`: thicker while the pointer is over that. */
  grows?: boolean;
  /** Of what is behind; the theme's without it. */
  color?: string;
}) {
  const held = signal<number | null>(null);
  const read = (v: number | [number, number]) => (typeof v === "number" ? v : v[0]);
  return (
    <Slider
      accessibilityLabel={p.label}
      value={Math.min(held() ?? p.value, p.max || 1)}
      min={0}
      max={p.max || 1}
      step={p.step ?? 1}
      disabled={p.max <= 0}
      onChange={(e) => {
        held.set(read(e.value));
        if (p.live) p.onSeek(read(e.value));
      }}
      onChangeEnd={(e) => {
        p.onSeek(read(e.value));
        held.set(null);
      }}
      class="flex-1"
      trackClass="h-5 justify-center w-full"
      indicatorClass={`${p.grows ? "h-1 group-hover:h-2 transition-all duration-150" : "h-1"} rounded-full w-full ${p.white ? "bg-white/25" : "bg-input"}`}
      rangeClass={`${p.grows ? "h-full" : "h-1"} rounded-full ${p.white ? "bg-[#6be4ff]" : "bg-primary"}`}
      rangeStyle={p.color ? { backgroundColor: p.color } : undefined}
      thumbStyle={p.color ? { backgroundColor: p.color } : undefined}
      thumbClass={`${p.grows ? "size-3.5 opacity-0 group-hover:opacity-100 transition-opacity duration-150" : "size-3"} rounded-full ${p.white ? "bg-white" : "bg-primary"}`}
    />
  );
}

/** A video's progress: thicker under the pointer, with the time there above it. */
export function Timeline(p: { value: number; max: number; onSeek: (seconds: number) => void; color?: string; marks?: number[] }) {
  const width = signal(1);
  const at = signal<number | null>(null);
  const share = () => Math.min(1, Math.max(0, (at() ?? 0) / width()));
  return (
    <View
      class="flex-1 group flex-row items-center"
      onLayout={(e) => width.set(Math.max(1, e.bounds.size.width))}
      onMouseMove={(e) => at.set(e.position.x)}
      onMouseLeave={() => at.set(null)}
      style={{ height: 24 }}
    >
      <Scrubber label="播放进度" value={p.value} max={p.max} onSeek={p.onSeek} grows color={p.color} />
      {() => (p.max > 0 ? (p.marks ?? []) : []).map((m) => (
        <View style={{ position: "absolute", left: Math.min(1, m / p.max) * width() - 1.5, top: 6, width: 3, height: 12, borderRadius: 1.5, backgroundColor: "#ffb347", pointerEvents: "none" }} />
      ))}
      {at() !== null && p.max > 0 ? (
        <View
          style={{ ...glass("video"), position: "absolute", bottom: 30, left: share() * width() - 34, width: 68, height: 28, borderRadius: 14, alignItems: "center", justifyContent: "center", pointerEvents: "none" }}
        >
          <Text class="tabular-nums" style={{ color: "#fff", fontSize: 12, fontWeight: 600 }}>
            {clock(share() * p.max)}
          </Text>
        </View>
      ) : null}
    </View>
  );
}
