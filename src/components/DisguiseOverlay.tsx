import { Scroll, Text, View } from "nsh";
import { Button } from "nsh/base";
import { shortcutsOpen } from "../stores/app";
import { paletteOpen } from "./CommandPalette";
import { HOTKEYS, disguiseSkin, hotkeyName, leaveDisguise, setDisguiseSkin, type DisguiseSkin } from "../stores/office";

const SKINS: Record<DisguiseSkin, { title: string; meta: string; lines: string[] }> = {
  notes: {
    title: "architecture-notes.md — Workspace",
    meta: "UTF-8 · Markdown · Saved",
    lines: [
      "## Q4 Service Architecture & Latency Review",
      "",
      "### 1. Edge Gateway & Cache Invalidation",
      "- P99 read latency stabilized at 18.4ms after moving session lookup to local LRU.",
      "- Shard rebalancing window scheduled for Sunday 02:00 UTC (zero-downtime drain).",
      "- Action item: verify connection pool idle timeout under burst load (>12k req/s).",
      "",
      "### 2. Follow-up Tasks",
      "- [x] Audit TLS cipher suites and ALPN negotiation on edge ingress",
      "- [x] Consolidate structured tracing spans across async worker pools",
      "- [ ] Benchmark incremental index compaction on cold NVMe volumes",
      "- [ ] Prepare quarterly capacity forecast for Q1 storage cluster",
    ],
  },
  terminal: {
    title: "zsh — cargo test --workspace --release",
    meta: "PID 48219 · 0 errors",
    lines: [
      "$ cargo build --workspace --release --locked",
      "   Compiling core-runtime v2.4.1 (/workspace/crates/core-runtime)",
      "   Compiling gateway-http v2.4.1 (/workspace/crates/gateway-http)",
      "   Compiling storage-wal v2.4.1 (/workspace/crates/storage-wal)",
      "    Finished `release` profile [optimized] target(s) in 14.82s",
      "$ cargo test --workspace --quiet",
      "running 142 tests",
      "................................................................................",
      "..............................................................",
      "test result: ok. 142 passed; 0 failed; 0 ignored; finished in 2.19s",
      "$ git status -s",
      " M crates/gateway-http/src/router.rs",
      " M docs/rfc/0042-cache-tiering.md",
      "$ _",
    ],
  },
  spreadsheet: {
    title: "Q4_Operating_Metrics.xlsx — Sheet1",
    meta: "AutoSave On · 100%",
    lines: [
      "Region        | Active Nodes | Avg Latency | Error Rate | Monthly Cost | YoY Delta",
      "--------------|--------------|-------------|------------|--------------|----------",
      "ap-east-1     |       1,284  |     14.2 ms |     0.012% |     $18,420  |    -6.4%",
      "ap-northeast  |         960  |     16.8 ms |     0.009% |     $14,110  |    -4.1%",
      "us-west-2     |       2,140  |     19.5 ms |     0.018% |     $29,850  |    -8.2%",
      "eu-central-1  |       1,512  |     17.1 ms |     0.011% |     $21,340  |    -5.0%",
      "--------------|--------------|-------------|------------|--------------|----------",
      "TOTAL / AVG   |       5,896  |     16.9 ms |     0.013% |     $83,720  |    -6.1%",
      "",
      "Notes: Storage tiering savings reflected starting Nov 15 billing cycle.",
    ],
  },
  json: {
    title: "GET /v2/metrics/summary — 200 OK (19ms)",
    meta: "application/json · Pretty",
    lines: [
      "{",
      '  "service": "edge-gateway",',
      '  "version": "2.4.1-rc3",',
      '  "status": "healthy",',
      '  "uptime_secs": 1842910,',
      '  "cluster": {',
      '    "nodes_ready": 48,',
      '    "nodes_total": 48,',
      '    "p50_ms": 4.2,',
      '    "p99_ms": 18.4,',
      '    "cache_hit_ratio": 0.964',
      "  },",
      '  "alerts": []',
      "}",
    ],
  },
};

const SKIN_CHOICES: { id: DisguiseSkin; label: string }[] = [
  { id: "notes", label: "笔记" },
  { id: "terminal", label: "终端" },
  { id: "spreadsheet", label: "报表" },
  { id: "json", label: "JSON" },
];

/** A screen that looks like work, over everything in the window: also over the comic and the command palette, which lie high themselves. */
export function DisguiseOverlay() {
  // Both hear keys of their own while they are open.
  paletteOpen.set(false);
  shortcutsOpen.set(false);
  const skin = () => SKINS[disguiseSkin()];
  return (
    <View
      testID="disguise"
      class="bg-background"
      style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, paddingTop: 76, paddingHorizontal: 32, paddingBottom: 24, gap: 12, zIndex: 1000 }}
    >
      <View class="flex-row items-center border-b border-border" style={{ paddingBottom: 12, gap: 12 }}>
        <Text class="flex-1 text-[14px] font-semibold text-foreground">{skin().title}</Text>
        <View class="flex-row" style={{ gap: 4 }}>
          {SKIN_CHOICES.map((c) => (
            <Button
              accessibilityLabel={`切换伪装为${c.label}`}
              onPress={() => setDisguiseSkin(c.id)}
              class={`rounded-md px-2 py-0.5 ${disguiseSkin() === c.id ? "bg-accent" : "hover:bg-accent/50"}`}
            >
              <Text class="text-[11px] text-muted-foreground">{c.label}</Text>
            </Button>
          ))}
        </View>
        <Text class="text-[12px] text-muted-foreground">{skin().meta}</Text>
      </View>
      <Scroll class="flex-1" contentStyle={{ gap: 6, paddingVertical: 8 }}>
        {() =>
          skin().lines.map((line) => (
            <Text class={`text-[13px] ${line.startsWith("#") || line.startsWith("$") ? "font-semibold text-foreground" : "text-muted-foreground"}`} style={{ lineHeight: 22 }}>
              {line || " "}
            </Text>
          ))
        }
      </Scroll>
      <View class="flex-row items-center border-t border-border" style={{ paddingTop: 10, gap: 12 }}>
        <Text class="flex-1 text-[11px] text-muted-foreground">
          Ln 18, Col 42 · main · 0 warnings
        </Text>
        <Button
          accessibilityLabel="离开伪装"
          onPress={leaveDisguise}
          class="rounded-lg px-2 py-1 hover:bg-accent"
        >
          <Text class="text-[11px] text-muted-foreground">{hotkeyName(HOTKEYS.disguise)}</Text>
        </Button>
      </View>
    </View>
  );
}
