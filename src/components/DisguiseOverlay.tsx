import { Scroll, Text, View } from "nsh";
import { Button } from "nsh/base";
import { lastVisionNote, leaveDisguise } from "../stores/office";

const LINES = [
  "## Q4 Service Architecture & Latency Review",
  "",
  "### 1. Edge Gateway & Cache Invalidation",
  "- P99 read latency stabilized at 18.4ms after moving session lookup to local LRU.",
  "- Shard rebalancing window scheduled for Sunday 02:00 UTC (zero-downtime drain).",
  "- Action item: verify connection pool idle timeout under burst load (>12k req/s).",
  "",
  "### 2. Build & Verification Log",
  "  [INFO] Compiling workspace crates (release, lto=thin)...",
  "  [INFO] Running integration suite: 142 passed, 0 failed (3.41s)",
  "  [INFO] Checking schema migrations: up to date (rev 20261231_02)",
  "  [OK]   Artifact checksum verified: sha256:8f41c9e2a7d0...b319",
  "",
  "### 3. Follow-up Tasks",
  "- [x] Audit TLS cipher suites and ALPN negotiation on edge ingress",
  "- [x] Consolidate structured tracing spans across async worker pools",
  "- [ ] Benchmark incremental index compaction on cold NVMe volumes",
  "- [ ] Prepare quarterly capacity forecast for Q1 storage cluster",
];

/** Realistic work-notes / build-log screen shown instantly on Cmd+Shift+W, fist gesture, or multi-face peek. */
export function DisguiseOverlay() {
  return (
    <View
      testID="disguise"
      class="bg-background"
      style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, paddingTop: 48, paddingHorizontal: 32, paddingBottom: 24, gap: 12 }}
    >
      <View class="flex-row items-center border-b border-border" style={{ paddingBottom: 12, gap: 12 }}>
        <Text class="flex-1 text-[14px] font-semibold text-foreground">architecture-notes.md — Workspace</Text>
        <Text class="text-[12px] text-muted-foreground">UTF-8 · Markdown · Saved</Text>
      </View>
      <Scroll class="flex-1" contentStyle={{ gap: 6, paddingVertical: 8 }}>
        {LINES.map((line) => (
          <Text class={`text-[13px] ${line.startsWith("#") ? "font-semibold text-foreground" : "text-muted-foreground"}`} style={{ lineHeight: 22 }}>
            {line || " "}
          </Text>
        ))}
      </Scroll>
      <View class="flex-row items-center border-t border-border" style={{ paddingTop: 10, gap: 12 }}>
        <Text class="flex-1 text-[11px] text-muted-foreground">
          {lastVisionNote() ? `Status: ready (${lastVisionNote()})` : "Ln 18, Col 42 · main · 0 warnings"}
        </Text>
        <Button
          accessibilityLabel="恢复 FluxPlay"
          onPress={leaveDisguise}
          class="rounded-lg px-2 py-1 hover:bg-accent"
        >
          <Text class="text-[11px] text-muted-foreground">Cmd+Shift+W 返回</Text>
        </Button>
      </View>
    </View>
  );
}
