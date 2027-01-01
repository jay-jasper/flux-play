import { Text, View, effect, signal, untracked, type JSX, type Signal, type ViewRef } from "nsh";
import { message } from "../../bridge/engine";
import { say } from "../../stores/app";
import * as prefs from "../../stores/prefs";
import { glass } from "../../ui/glass";
import type { IconName } from "../../ui/icons";
import { Picker, TextButton, Toggle, type Choice } from "../../ui/kit";
import { Scrubber } from "../../ui/Scrubber";
import { target } from "./nav";

/** The parts all pages of the settings are made of. */

/** Brings what was looked for into view once it is there. */
function sought(title: () => string) {
  let view: ViewRef | null = null;
  effect(() => {
    if (target() === "" || target() !== title()) return;
    setTimeout(() => untracked(target) === title() && view?.reveal({ vertical: "center" }), 80);
  });
  return { ref: (v: ViewRef) => (view = v), found: () => target() !== "" && target() === title() };
}

export function Group(p: { title?: string; note?: string; children?: JSX.Element }) {
  const { ref, found } = sought(() => p.title ?? "");
  return (
    <View ref={ref} style={{ ...glass("panel"), ...(found() ? { borderColor: "#38bdf8" } : {}), borderRadius: 24, paddingHorizontal: 20, paddingVertical: 4 }}>
      {p.title ? <Text class="text-[13px] font-semibold text-foreground" style={{ paddingTop: 16, paddingBottom: 4 }}>{p.title}</Text> : null}
      {p.note ? <Note text={p.note} /> : null}
      {p.children}
    </View>
  );
}

export const Note = (p: { text: string }) => <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18, paddingBottom: 4 }}>{p.text}</Text>;

/** Fields and buttons under a group's title. */
export const Fields = (p: { children?: JSX.Element }) => <View style={{ paddingTop: 6, paddingBottom: 16, gap: 10 }}>{p.children}</View>;

/** What is set at the left, how at the right. */
export function Row(p: { title: string; hint?: string; first?: boolean; children?: JSX.Element }) {
  const { ref, found } = sought(() => p.title);
  return (
    <View ref={ref} class={`flex-row items-center ${p.first ? "" : "border-t border-border"}`} style={{ minHeight: 60, paddingVertical: 12, gap: 16 }}>
      <View class="flex-1" style={{ gap: 4, minWidth: 0 }}>
        <Text class={`text-[14px] transition-colors duration-300 ${found() ? "text-primary font-semibold" : "text-foreground"}`}>{p.title}</Text>
        {p.hint ? <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{p.hint}</Text> : null}
      </View>
      {p.children}
    </View>
  );
}

export function SwitchRow(p: { title: string; hint?: string; first?: boolean; on: boolean; onChange: (on: boolean) => void }) {
  return (
    <Row title={p.title} hint={p.hint} first={p.first}>
      <Toggle label={p.title} on={p.on} onChange={(on) => p.onChange(on)} />
    </Row>
  );
}

export function PrefRow(p: { title: string; hint?: string; first?: boolean; of: Signal<boolean> }) {
  return <SwitchRow title={p.title} hint={p.hint} first={p.first} on={p.of()} onChange={(on) => prefs.setSwitch(p.of, on)} />;
}

export function Amount(p: { label: string; value: number; min?: number; max: number; step: number; shown: string; onChange: (v: number) => void }) {
  const min = p.min ?? 0;
  return (
    <View class="flex-row items-center" style={{ width: 230, gap: 12 }}>
      <Scrubber label={p.label} value={p.value - min} max={p.max - min} step={p.step} live onSeek={(v) => p.onChange(Number((v + min).toFixed(2)))} />
      <Text class="text-[13px] text-muted-foreground tabular-nums text-right" style={{ width: 48 }}>{p.shown}</Text>
    </View>
  );
}

export function Pick(p: { label: string; items: Choice[]; value: string; onChange: (v: string) => void }) {
  return (
    <View class="rounded-full bg-muted border border-border">
      <Picker label={p.label} items={p.items} value={p.value} onChange={p.onChange} placement="bottom" chevron />
    </View>
  );
}

export function attempt(work: () => void, done: string) {
  try {
    work();
    say(done);
    return true;
  } catch (e) {
    say(message(e));
    return false;
  }
}

/** Something that cannot be undone: asks once more in place. `shown` where the label says more than fits. */
export function Sure(p: { label: string; shown?: string; confirm: string; icon?: IconName; disabled?: boolean; onPress: () => void }) {
  const sure = signal(false);
  return (
    <View class="flex-row" style={{ gap: 8 }}>
      {sure() ? (
        <>
          <TextButton label="取消" onPress={() => sure.set(false)} />
          <TextButton
            kind="danger"
            label={p.confirm}
            onPress={() => {
              sure.set(false);
              p.onPress();
            }}
          />
        </>
      ) : (
        <TextButton icon={p.icon} label={p.label} shown={p.shown} disabled={p.disabled} onPress={() => sure.set(true)} />
      )}
    </View>
  );
}

/** What the engine tells, or `other` when it cannot. */
export function told<T>(ask: () => T, other: T): T {
  try {
    return ask();
  } catch {
    return other;
  }
}

export const NOWHERE = { data_path: "", download_dir: "" };
