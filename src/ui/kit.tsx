import { Image, linkedSignal, List, Scroll, Text, View, colorScheme, effect, signal, untracked, windowSize, type InputRef, type JSX, type ViewRef } from "nsh";
import { Button, Input, Popover, Select, Tooltip, Switch } from "nsh/base";
import { PLACES, ICONS, type IconName } from "./icons";
import { beam, glass, lit, unlit } from "./glass";
import { lightUp } from "./hover";
import type { Pager } from "../stores/pager";
import { signIn, signedIn, wantsSignIn } from "../stores/accounts";
import { openProxy, unreached } from "../stores/reach";
import { railHides, railSide, type Side } from "../stores/prefs";
import { forgetSearches, recall, recent, remember } from "../stores/searches";
import { cover } from "../utils/format";

// The measures everything keeps to. Space: 4, 8, 12, 16, 20, 24, 32. Text: 11 (on pictures), 12 (notes),
// 13 (controls), 14 (reading), 16 (titles), 20 and 34 (the stage). Corners: 8, 12, 16, 20, 24, or round.
// Controls are 32 high, a main action 40, a bar 48.

/** Between floating panels. */
export const GUTTER = 12;
/** From the window's edges to what floats at them, and from the rail to the content. */
export const EDGE = 16;
/** The rail's width. */
export const RAIL = 56;
/** Kept free at the left of what is at the window's top, for its buttons. */
export const LIGHTS = EDGE + RAIL + EDGE;
/** Kept free at each side of the content: more where the rail stays. */
const roomAt = (side: Side) => (railSide() === side && !railHides() ? EDGE + RAIL + EDGE : EDGE);
export const roomLeft = () => roomAt("left");
export const roomRight = () => roomAt("right");
/** The header is this far from the top. */
const TOP = 12;
/** Kept free at the bottom of lists, where the audio dock floats. */
export const BOTTOM = 112;

/** The floating header's height, below which lists without a stage begin. */
export const headerHeight = signal(48);
export const underHeader = () => TOP + headerHeight() + EDGE;

type Tone = "text" | "muted" | "accent" | "onAccent" | "white" | "ink";
const TINTS: Record<Tone, string> = {
  text: "tint-foreground",
  muted: "tint-muted-foreground",
  accent: "tint-primary",
  onAccent: "tint-primary-foreground",
  white: "tint-white",
  ink: "tint-[#032330]",
};

export function Icon(p: { name: IconName; size?: number; tone?: Tone }) {
  return (
    <Image
      src={ICONS[p.name]}
      class={TINTS[p.tone ?? "text"]}
      style={{ width: p.size ?? 20, height: p.size ?? 20, flexShrink: 0 }}
    />
  );
}

/** The icon of a platform or other place, by the engine's name of it. */
export function Logo(p: { platform: string; size?: number }) {
  const fill = { width: "100%", height: "100%" } as const;
  return (
    <View style={{ width: p.size ?? 20, height: p.size ?? 20, flexShrink: 0 }}>
      <Image src={PLACES[p.platform]!.light} style={fill} />
      <Image src={PLACES[p.platform]!.line} class={TINTS.text} style={{ ...fill, position: "absolute", top: 0, left: 0 }} />
    </View>
  );
}

export function Hint(p: { text: string; side?: "left" | "right" }) {
  return (
    <Tooltip placement={p.side ?? "bottom"} delay={p.side ? 80 : 500} offset={p.side ? 12 : 4} class="bg-foreground rounded-md" style={{ paddingHorizontal: 8, paddingVertical: 4 }}>
      <Text class="text-background text-[12px]">{p.text}</Text>
    </Tooltip>
  );
}

export function IconButton(p: {
  icon: IconName;
  label: string;
  onPress: () => void;
  tone?: Tone;
  size?: number;
  box?: number;
  disabled?: boolean;
  selected?: boolean;
}) {
  return (
    <Button
      accessibilityLabel={p.label}
      tooltip={<Hint text={p.label} />}
      onPress={() => p.onPress()}
      disabled={p.disabled}
      selected={p.selected}
      class={`items-center justify-center rounded-full transition duration-150 active:scale-90 disabled:opacity-35 focus-visible:ring-2 focus-visible:ring-ring ${
        p.tone === "white" ? "hover:bg-white/15" : "hover:bg-accent"
      }`}
      style={{ width: p.box ?? 32, height: p.box ?? 32 }}
    >
      <Icon name={p.icon} size={p.size ?? 20} tone={p.tone} />
    </Button>
  );
}

export function Toggle(p: { label: string; on: boolean; onChange: (on: boolean) => void }) {
  return (
    <Switch
      accessibilityLabel={p.label}
      checked={p.on}
      onChange={(e) => p.onChange(e.checked)}
      class="rounded-full focus-visible:ring-2 focus-visible:ring-ring"
      trackClass="w-[42px] h-[24px] rounded-full bg-input checked:bg-primary p-[3px] transition-colors duration-200"
      thumbClass="size-[18px] rounded-full bg-white checked:translate-x-[18px] transition-transform duration-200"
    />
  );
}

/** A line to type in, beside its button. */
export const FIELD =
  "flex-1 h-8 rounded-full border border-input bg-muted px-4 text-[13px] text-foreground placeholder:text-muted-foreground focus:border-ring";

/** A line for a password, key or code: dots until its eye is pressed. */
export function SecretField(p: { label: string; placeholder?: string; value: string; onChange: (value: string) => void; onSubmit?: () => void; wrong?: boolean; input?: (ref: InputRef) => void }) {
  const open = signal(false);
  return (
    <View class="flex-1 flex-row items-center">
      <Input
        ref={(r: InputRef) => p.input?.(r)}
        class={FIELD}
        style={{ paddingRight: 40, ...(p.wrong ? { borderColor: "#ef4444" } : {}) }}
        accessibilityLabel={p.label}
        placeholder={p.placeholder ?? p.label}
        value={p.value}
        masked={!open()}
        autoCorrect={false}
        autoCapitalize="none"
        autoComplete="off"
        onChange={(e) => p.onChange(e.value)}
        onSubmit={() => p.onSubmit?.()}
      />
      {p.value ? (
        <View style={{ position: "absolute", right: 4 }}>
          <IconButton icon={open() ? "eye-off" : "eye"} label={`${open() ? "隐藏" : "显示"}${p.label}`} size={16} box={24} tone="muted" onPress={() => open.update((o) => !o)} />
        </View>
      ) : null}
    </View>
  );
}

export function TextButton(p: {
  label: string;
  /** What it reads, where `label` says more to a screen reader. */
  shown?: string;
  onPress: () => void;
  icon?: IconName;
  kind?: "primary" | "plain" | "danger";
  disabled?: boolean;
}) {
  const primary = () => p.kind === "primary";
  return (
    <Button
      accessibilityLabel={p.label}
      onPress={() => p.onPress()}
      disabled={p.disabled}
      class={`flex-row items-center justify-center gap-1.5 rounded-full px-4 h-8 transition duration-150 active:scale-95 disabled:opacity-40 focus-visible:ring-2 focus-visible:ring-ring ${
        primary() ? "hover:opacity-90" : "bg-muted border border-border hover:bg-accent"
      }`}
      style={primary() ? beam() : undefined}
    >
      {p.icon ? <Icon name={p.icon} size={16} tone={primary() ? "onAccent" : "text"} /> : null}
      <Text
        class={`text-[13px] font-medium ${
          primary() ? "text-primary-foreground" : p.kind === "danger" ? "text-destructive" : "text-foreground"
        }`}
      >
        {p.shown ?? p.label}
      </Text>
    </Button>
  );
}

export interface Choice<T extends string = string> {
  value: T;
  title: string;
  icon?: IconName;
}

/** Channels: a row of words, the chosen one lit. */
export function Tabs<T extends string>(p: { items: Choice<T>[]; value: T; onChange: (value: T) => void; dark?: boolean }) {
  return (
    <View class="flex-row flex-wrap gap-1" role="tablist">
      {() =>
        p.items.map((c) => (
          <Button
            accessibilityLabel={c.title}
            selected={p.value === c.value}
            onPress={() => p.onChange(c.value)}
            class={
              `flex-row gap-1.5 rounded-full px-3 h-8 items-center justify-center transition duration-200 focus-visible:ring-2 focus-visible:ring-ring ${
                p.value === c.value ? "" : "hover:bg-accent"
              }`
            }
            style={p.value === c.value ? lit() : unlit}
          >
            {c.icon ? <Icon name={c.icon} size={16} tone={p.value === c.value ? "text" : "muted"} /> : null}
            <Text
              class={`text-[13px] ${p.value === c.value ? "text-foreground font-semibold" : "text-muted-foreground"}`}
            >
              {c.title}
            </Text>
          </Button>
        ))
      }
    </View>
  );
}

/** So many channels are in the strip; the menu beside it has all. */
const IN_STRIP = 24;

/** A screen's channels in one line that slides sideways, the chosen one kept in view; a menu of all when they do not fit. */
function Channels(p: { items: Choice[]; value: string; onChange: (value: string) => void }) {
  const room = signal(0);
  const needed = signal(0);
  const over = () => needed() > room() + 2;
  const inStrip = () => {
    const all = p.items;
    const first = all.slice(0, IN_STRIP);
    const chosen = all.find((c) => c.value === p.value);
    return chosen && !first.includes(chosen) ? [chosen, ...first] : first;
  };
  const views = new Map<string, ViewRef>();
  effect(() => {
    const chosen = p.value;
    if (over()) views.get(chosen)?.reveal({ horizontal: "center", vertical: "nearest" });
  });
  return (
    <View class="flex-row items-center" style={{ flexShrink: 1, minWidth: 0, gap: 2 }}>
      <View style={{ flexShrink: 1, minWidth: 0 }} onLayout={(e) => room.set(e.bounds.size.width)}>
        <Scroll horizontal scrollbar={false} fadingEdgeLength={28} style={{ height: 48 }} contentStyle={{ flexDirection: "row", alignItems: "center" }}>
          <View class="flex-row gap-0.5" role="tablist" style={{ flexShrink: 0 }} onLayout={(e) => needed.set(e.bounds.size.width)}>
            {() =>
              inStrip().map((c) => (
                <Button
                  ref={(v: ViewRef) => views.set(c.value, v)}
                  accessibilityLabel={c.title}
                  selected={p.value === c.value}
                  onPress={() => p.onChange(c.value)}
                  class={`rounded-full px-3 h-8 items-center justify-center transition duration-200 focus-visible:ring-2 focus-visible:ring-ring ${p.value === c.value ? "" : "hover:bg-accent"}`}
                  style={{ ...(p.value === c.value ? lit() : unlit), flexShrink: 0 }}
                >
                  <Text class={`text-[13px] ${p.value === c.value ? "text-foreground font-semibold" : "text-foreground opacity-75"}`}>{c.title}</Text>
                </Button>
              ))
            }
          </View>
        </Scroll>
      </View>
      {over() || p.items.length > IN_STRIP ? (
        <Picker label="全部分类" items={p.items} value={p.value} shown="" onChange={(c) => p.onChange(c)} placement="bottom" searchable={p.items.length > 16} chevron />
      ) : null}
    </View>
  );
}

/** A pressed value that opens its choices. */
export function Picker(p: {
  label: string;
  items: Choice[];
  value: string;
  onChange: (value: string) => void;
  icon?: IconName;
  /** Shown in place of the chosen title. */
  shown?: string;
  onOpenChange?: (open: boolean) => void;
  /** Where the choices open; above by default, as the player's controls are at the bottom. */
  placement?: "top" | "bottom";
  /** For many choices: a field that filters them. */
  searchable?: boolean;
  /** Lit, as something other than the usual is chosen. */
  active?: boolean;
  chevron?: boolean;
}) {
  return (
    <Select
      searchable={p.searchable}
      searchPlaceholder="查找"
      searchAccessibilityLabel="查找"
      cover={false}
      onOpenChange={(e) => p.onOpenChange?.(e.open)}
      accessibilityLabel={p.label}
      items={p.items}
      value={p.value}
      onChange={(e) => {
        if (e.value !== null) p.onChange(e.value);
      }}
      placement={p.placement ?? "top"}
      popupClass="rounded-2xl p-1.5 min-w-[120px]"
      popupStyle={{ ...glass("sheet"), maxHeight: Math.min(420, windowSize().height * 0.4) }}
      itemClass="rounded-xl px-3 py-1.5 text-[13px] text-popover-foreground focus:bg-accent selected:font-semibold selected:text-primary"
      trigger={
        <View
          class={`flex-row items-center gap-1.5 rounded-full px-3 h-8 ${p.active ? "" : "hover:bg-accent"}`}
          style={p.active ? lit() : unlit}
        >
          {p.icon ? <Icon name={p.icon} size={18} /> : null}
          {p.shown === "" ? null : (
            <Text class={`text-[13px] text-foreground ${p.active ? "font-semibold" : ""}`}>
              {p.shown ?? p.items.find((i) => i.value === p.value)?.title ?? ""}
            </Text>
          )}
          {p.chevron ? <Icon name="down" size={14} tone="muted" /> : null}
        </View>
      }
    />
  );
}

/** A word of the search panel. */
function Word(p: { text: string; icon: IconName; onPress: () => void }) {
  return (
    <Button
      accessibilityLabel={`搜索 ${p.text}`}
      focusable={false}
      onPress={() => p.onPress()}
      class="flex-row items-center gap-3 rounded-xl px-3 hover:bg-accent"
      style={{ height: 32 }}
    >
      <Icon name={p.icon} size={15} tone="muted" />
      <Text class="flex-1 text-[13px] text-popover-foreground line-clamp-1">{p.text}</Text>
    </Button>
  );
}

export function SearchBox(p: {
  placeholder: string;
  value: string;
  onSubmit: (text: string) => void;
  width?: number;
  /** Searches with every letter, for what is already here. */
  live?: boolean;
  /** Where the searched words are kept and shown again. */
  memory?: string;
  /** Finds searches for what is typed so far; for nothing, what others search. */
  suggest?: (text: string) => Promise<string[]>;
  /** The one thing of its page: higher, and never folded. */
  large?: boolean;
}) {
  // Follows what is searched, as it may be cleared from elsewhere; what is typed holds until then.
  const text = p.live ? signal(untracked(() => p.value)) : linkedSignal(() => p.value);
  const open = signal(false);
  const found = signal<string[]>([]);
  const frame = signal<ViewRef | null>(null);
  /** In a small window it is only its icon until it is wanted. */
  const wanted = signal(false);
  const folded = () => !p.large && windowSize().width < 1100 && !wanted() && text() === "";
  let asked = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const past = () => (p.memory && text().trim() === "" ? recent(p.memory) : []);
  const filled = () => past().length > 0 || found().length > 0;

  function ask() {
    clearTimeout(timer);
    if (!p.suggest) return;
    const mine = ++asked;
    const words = untracked(text).trim();
    timer = setTimeout(async () => {
      const list = await p.suggest!(words).catch(() => []);
      if (mine === asked) found.set(list.filter((w) => w !== words).slice(0, 10));
    }, words ? 220 : 0);
  }
  function show() {
    if (p.memory) recall(p.memory);
    open.set(true);
    ask();
  }
  function submit(words: string) {
    text.set(words);
    asked++;
    clearTimeout(timer);
    open.set(false);
    if (p.memory) remember(p.memory, words);
    p.onSubmit(words);
  }
  return (
    <View>
      {folded() ? (
    <IconButton icon="search" label={p.placeholder} onPress={() => wanted.set(true)} />
  ) : (
    <View
      ref={(v: ViewRef) => frame.set(v)}
      class="flex-row items-center gap-2 rounded-full bg-muted border border-border focus-within:ring-2 focus-within:ring-ring"
      style={{ width: p.width ?? 220, height: p.large ? 48 : 32, paddingHorizontal: p.large ? 20 : 12 }}
    >
      <Icon name="search" size={p.large ? 20 : 16} tone="muted" />
      <Input
        class={`flex-1 ${p.large ? "text-[16px]" : "text-[13px]"} text-foreground placeholder:text-muted-foreground`}
        accessibilityLabel={p.placeholder}
        placeholder={p.placeholder}
        value={text()}
        returnKeyType="search"
        autoFocus={untracked(wanted)}
        onFocus={show}
        // A press on a word of the panel comes after the field lost the focus.
        onBlur={() =>
          setTimeout(() => {
            open.set(false);
            wanted.set(false);
          }, 180)
        }
        onChange={(e) => {
          text.set(e.value);
          if (p.live || (e.value === "" && p.value !== "")) p.onSubmit(e.value.trim());
          show();
        }}
        onSubmit={() => submit(text().trim())}
      />
      {text() ? (
        <Button
          accessibilityLabel="清除搜索"
          onPress={() => {
            text.set("");
            p.onSubmit("");
          }}
        >
          <Icon name="close" size={14} tone="muted" />
        </Button>
      ) : null}
      {p.memory || p.suggest ? (
        <Popover
          open={open() && filled()}
          onOpenChange={(e) => open.set(e.open)}
          anchor={frame()}
          placement="bottom"
          align="start"
          offset={10}
          popupStyle={{ ...glass("sheet"), width: Math.max(280, p.width ?? 220), borderRadius: 20, padding: 8 }}
        >
          <View>
            {past().length > 0 ? (
              <View class="flex-row items-center" style={{ paddingLeft: 12, height: 30 }}>
                <Text class="flex-1 text-[12px] text-muted-foreground">最近搜索</Text>
                <Button accessibilityLabel="清除搜索记录" focusable={false} onPress={() => forgetSearches(p.memory!)} class="rounded-full px-3 h-6 justify-center hover:bg-accent">
                  <Text class="text-[12px] text-muted-foreground">清除</Text>
                </Button>
              </View>
            ) : null}
            {() => past().map((w) => <Word text={w} icon="history" onPress={() => submit(w)} />)}
            {text().trim() === "" && found().length > 0 ? (
              <View class="justify-center" style={{ paddingLeft: 12, height: 30 }}>
                <Text class="text-[12px] text-muted-foreground">大家在搜</Text>
              </View>
            ) : null}
            {() => found().map((w) => <Word text={w} icon="search" onPress={() => submit(w)} />)}
          </View>
        </Popover>
      ) : null}
    </View>
      )}
    </View>
  );
}

/** Covers pass right under the header's words, so its glass is less clear than other bars'. */
const headerGlass = () => {
  const ground = colorScheme() === "dark" ? "rgba(14,22,38,0.74)" : "rgba(248,252,255,0.78)";
  return { ...glass("bar"), backgroundColor: ground, glassTintColor: ground };
};

/** Whether the header is out of the way, as the list under it is scrolled down. */
const away = signal(false);

/** Follows a list's scrolling: down puts the header away, up brings it back. */
function headerFollows() {
  let last = 0;
  return (y: number) => {
    const by = y - last;
    if (y < 160) away.set(false);
    else if (Math.abs(by) < 6) return;
    else away.set(by > 0);
    last = y;
  };
}

/**
 * One bar of glass over the content: where you are, its channels, then filters, search and tools.
 * What is searched or whose videos these are (`note`) takes the channels' place. The window moves by it.
 */
export function Header(p: {
  title: string;
  /** In place of the title: a choice that comes before the channels. */
  lead?: JSX.Element;
  channels?: Choice<any>[] | null;
  channel?: string;
  onChannel?: (value: any) => void;
  note?: JSX.Element;
  filters?: JSX.Element;
  children?: JSX.Element;
}) {
  away.set(false);
  return (
    <View style={{ position: "absolute", top: 0, left: LIGHTS, right: EDGE, zIndex: 2, pointerEvents: "box-none" }}>
      <View desktop={{ windowDrag: true }} style={{ height: TOP }} />
      <View
        testID="header"
        desktop={{ windowDrag: true }}
        onLayout={(e) => headerHeight.set(e.bounds.size.height)}
        class="flex-row items-center transition-all duration-300"
        style={{ ...headerGlass(), height: 48, borderRadius: 24, paddingLeft: p.lead ? 7 : 20, paddingRight: 8, gap: 8, translate: [0, away() ? -76 : 0], opacity: away() ? 0 : 1, pointerEvents: away() ? "none" : "auto" }}
        accessibilityElementsHidden={away()}
      >
        {p.lead ?? <Text class="text-foreground text-[16px] font-bold" style={{ flexShrink: 0 }}>{p.title}</Text>}
        {p.note || (p.channels?.length ?? 0) > 1 ? <View class="bg-border" style={{ width: 1, height: 18, marginHorizontal: 4, flexShrink: 0 }} /> : null}
        {p.note ? (
          <View style={{ flexShrink: 1, minWidth: 0 }}>{p.note}</View>
        ) : (p.channels?.length ?? 0) > 1 ? (
          <Channels items={p.channels!} value={p.channel ?? ""} onChange={(c) => p.onChannel?.(c)} />
        ) : null}
        <View class="flex-1" />
        <View class="flex-row items-center" style={{ gap: 4, flexShrink: 0 }}>
          {p.filters}
          {p.children}
        </View>
      </View>
    </View>
  );
}

export function Spinner(p: { white?: boolean }) {
  return (
    <View
      class={`size-5 rounded-full border-2 animate-spin ${p.white ? "border-white/30 border-t-white" : "border-input border-t-primary"}`}
    />
  );
}

/** A list's header, footer or empty state that follows what it reads. */
export function Slot(p: { children?: JSX.Element }) {
  return <View style={{ flexGrow: 1 }}>{p.children}</View>;
}

/** In the middle of what is under the header (`page`), or of the panel it is in. */
const middle = (page?: boolean) => (page ? Math.max(240, windowSize().height - underHeader() - BOTTOM) : 240);

export function Notice(p: { title: string; detail?: string; icon?: IconName; page?: boolean; action?: string; onAction?: () => void; other?: string; onOther?: () => void }) {
  return (
    <View class="items-center justify-center" style={{ padding: 32, gap: 8, flexGrow: 1, minHeight: middle(p.page) }}>
      {p.icon ? (
        <View class="items-center justify-center bg-muted" style={{ width: 64, height: 64, borderRadius: 32, marginBottom: 8 }}>
          <Icon name={p.icon} size={28} />
        </View>
      ) : null}
      <Text class="text-foreground text-[16px] font-semibold text-center">{p.title}</Text>
      {p.detail ? (
        <Text class={`text-[13px] text-center ${p.page ? "text-foreground opacity-75" : "text-muted-foreground"}`} style={{ maxWidth: 440, lineHeight: 20 }}>
          {p.detail}
        </Text>
      ) : null}
      {p.action ? (
        <View class="flex-row" style={{ marginTop: 8, gap: 8 }}>
          <TextButton label={p.action} onPress={() => p.onAction?.()} />
          {p.other ? <TextButton label={p.other} onPress={() => p.onOther?.()} /> : null}
        </View>
      ) : null}
    </View>
  );
}

/** Something did not load. Where an account helps, it offers to sign in; where the network does not let a platform through, it says so.
 * `web`: it is a web page. */
export function Failure(p: { title?: string; error: string; platform?: string; page?: boolean; web?: boolean; onRetry: () => void }) {
  const wants = () => wantsSignIn(p.error, p.platform);
  const far = () => unreached(p.error, p.platform, p.web);
  return (
    <Notice
      page={p.page}
      icon={wants() ? "user" : far() ? "globe" : undefined}
      title={wants() ? "登录后就能看" : (far()?.title ?? p.title ?? "没能加载")}
      detail={wants() ? p.error.replace(/^需要登录：/, "") : (far()?.detail ?? p.error)}
      action={wants() ? "登录" : "重试"}
      onAction={() => (wants() ? void signIn(p.platform!) : p.onRetry())}
      other={far() && !p.web ? "代理设置" : undefined}
      onOther={openProxy}
    />
  );
}

export function Loading(p: { label?: string; page?: boolean }) {
  return (
    <View class="items-center justify-center" style={{ padding: 32, gap: 12, flexGrow: 1, minHeight: middle(p.page) }}>
      <Spinner />
      <Text class={`text-[13px] ${p.page ? "text-foreground opacity-75" : "text-muted-foreground"}`}>{p.label ?? "加载中"}</Text>
    </View>
  );
}

/** A picture on a neutral ground, which shows while it loads or when there is none. */
export function Cover(p: { url: string; ratio: number; children?: JSX.Element; radius?: number }) {
  return (
    <View
      class="bg-muted overflow-hidden"
      style={{ width: "100%", aspectRatio: p.ratio, borderRadius: p.radius ?? 16, justifyContent: "flex-end" }}
    >
      {cover(p.url) ? (
        <Image
          src={cover(p.url)}
          style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, objectFit: "cover" }}
        />
      ) : null}
      <View
        style={{
          position: "absolute",
          top: 0,
          left: 0,
          right: 0,
          bottom: 0,
          borderRadius: p.radius ?? 16,
          borderWidth: 1,
          borderColor: "rgba(255,255,255,0.2)",
          pointerEvents: "none",
        }}
      />
      {p.children}
    </View>
  );
}

/** A cover's own light, blurred to fill what is around it; a new one fades in over the old. */
export function Ambient(p: { url: string; strength?: number }) {
  const layers = [signal(""), signal("")];
  const front = signal(0);
  effect(() => {
    const url = cover(p.url);
    untracked(() => {
      if (!url || layers[front()]!() === url) return;
      const next = 1 - front();
      layers[next]!.set(url);
      front.set(next);
    });
  });
  return (
    <View style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, overflow: "hidden", pointerEvents: "none" }}>
      {layers.map((url, i) => (
        <View
          class="transition-opacity duration-700"
          style={{ position: "absolute", top: -80, left: -80, right: -80, bottom: -80, opacity: front() === i && url() ? (p.strength ?? (colorScheme() === "dark" ? 0.4 : 0.32)) : 0 }}
        >
          {url() ? (
            <Image src={url()} style={{ width: "100%", height: "100%", objectFit: "cover", filter: "blur(70px) saturate(1.6)" }} />
          ) : null}
        </View>
      ))}
    </View>
  );
}

/** The room a column that scrolls needs around its cards, so that their shadows are not cut at its edges. */
export const SHADE = 28;
/** A column of cards in the middle of the page, `width` wide, that scrolls with their shadows whole. */
export function Column(p: { width: number; gap?: number; testID?: string; children?: JSX.Element }) {
  return (
    <Scroll
      testID={p.testID}
      class="flex-1"
      style={{ width: p.width + SHADE * 2, marginHorizontal: -SHADE }}
      contentStyle={{ paddingTop: underHeader(), paddingBottom: BOTTOM, paddingHorizontal: SHADE, gap: p.gap ?? 16 }}
    >
      {p.children}
    </Scroll>
  );
}

/** Holds a screen's content that does not scroll by itself clear of the header and the rail. */
export function BelowHeader(p: { children?: JSX.Element }) {
  return (
    <View class="flex-1" style={{ paddingTop: underHeader(), paddingLeft: roomLeft(), paddingRight: roomRight(), minHeight: 0 }}>
      {p.children}
    </View>
  );
}

/** A small note in a cover's corner (a duration, viewers). */
export function Tag(p: { text: string }) {
  return (
    <View
      style={{
        alignSelf: "flex-end",
        margin: 6,
        paddingHorizontal: 8,
        paddingVertical: 2,
        borderRadius: 999,
        borderWidth: 1,
        borderColor: "rgba(255,255,255,0.18)",
        backgroundColor: "rgba(6,12,24,0.72)",
      }}
    >
      <Text style={{ color: "#fff", fontSize: 11, fontVariant: ["tabular-nums"] }}>{p.text}</Text>
    </View>
  );
}

export interface CardFace {
  title: string;
  line: string;
  cover: string;
  tag?: string;
  font?: string;
}

const GAP = 16;

/** How many tiles of at least `min` points fit beside the rail. */
export function columnsFor(min: number): number {
  const width = windowSize().width - roomLeft() - roomRight();
  return Math.max(2, Math.floor((width + GAP) / (min + GAP)));
}

/** A list's first item as a stage across the window, which melts into the light around it. */
function Stage(p: { face: CardFace; ratio: number; action: string; onPress: () => void }) {
  const height = () => Math.max(360, Math.min(520, windowSize().height * 0.52));
  const wide = () => p.ratio > 1.3;
  return (
    <View style={{ height: height(), marginLeft: -roomLeft(), marginRight: -roomRight(), marginBottom: 8 }}>
      {wide() ? (
        <View style={{ position: "absolute", top: 0, right: 0, bottom: 0, width: "78%", maskImage: "linear-gradient(to bottom, black 60%, transparent)" }}>
          <View style={{ width: "100%", height: "100%", overflow: "hidden", maskImage: "linear-gradient(to right, transparent, black 52%)" }}>
            <Image src={cover(p.face.cover, 1280)} style={{ width: "100%", height: "100%", objectFit: "cover" }} />
          </View>
        </View>
      ) : null}
      <View
        style={{
          position: "absolute",
          top: 0,
          left: 0,
          right: 0,
          bottom: 0,
          backgroundImage: "linear-gradient(90deg, rgba(3,8,18,0.72), rgba(3,8,18,0.42) 45%, rgba(3,8,18,0) 80%)",
          maskImage: "linear-gradient(to bottom, black 55%, transparent)",
        }}
      />
      {wide() ? null : (
        <View
          style={{
            position: "absolute",
            right: roomRight(),
            bottom: 32,
            height: height() - underHeader() - 32,
            aspectRatio: p.ratio,
            boxShadow: "0 30px 70px rgba(0,0,0,0.55)",
            borderRadius: 20,
          }}
        >
          <Cover url={p.face.cover} ratio={p.ratio} radius={20} />
        </View>
      )}
      <View style={{ position: "absolute", left: roomLeft(), bottom: 40, width: "50%", maxWidth: 620, gap: 12, alignItems: "flex-start" }}>
        <Text
          class="line-clamp-2"
          style={{ color: "#fff", fontSize: 34, lineHeight: 44, fontWeight: 700, letterSpacing: -0.4, fontFamily: p.face.font, textShadow: "0 2px 18px rgba(0,0,0,0.5)" }}
        >
          {p.face.title}
        </Text>
        <Text class="line-clamp-1" style={{ color: "#d3e2f2", fontSize: 14, fontFamily: p.face.font }}>
          {[p.face.line, p.face.tag].filter(Boolean).join(" · ")}
        </Text>
        <Button
          accessibilityLabel={`${p.action}：${p.face.title}`}
          onPress={() => p.onPress()}
          class="flex-row items-center gap-2 rounded-full transition duration-200 hover:scale-105 active:scale-95 focus-visible:ring-2 focus-visible:ring-ring"
          style={{ height: 40, paddingHorizontal: 24, backgroundImage: "linear-gradient(120deg, #6fe9ff, #6fb4ff)", boxShadow: "0 6px 28px rgba(80,205,255,0.45)" }}
        >
          <Text style={{ color: "#032330", fontSize: 14, fontWeight: 700 }}>{p.action}</Text>
        </Button>
      </View>
    </View>
  );
}

/** A stage and tiles, with loading, failure, emptiness and paging. */
/** What is missing at the end of a list without an account. */
const MORE_WITH_ACCOUNT: Record<string, string> = {
  douyin: "没有登录时抖音只给出这些，登录后能看到更多",
};

export function CardGrid<T>(p: {
  pager: Pager<T>;
  face: (item: T) => CardFace;
  keyOf: (item: T) => string;
  onOpen: (item: T, index: number) => void;
  /** A cover's width over its height. */
  ratio: number;
  /** The least width of a tile. */
  min: number;
  empty: string;
  emptyDetail?: string;
  /** What the stage's button says; without it there is no stage (search results). */
  stage?: string;
  /** Whose list it is, where people can sign in. */
  platform?: string;
}) {
  const tileWidth = () => (windowSize().width - roomLeft() - roomRight() + GAP) / columnsFor(p.min) - GAP;
  const first = () => (p.stage && p.pager.items()[0] && p.face(p.pager.items()[0]!).cover ? p.pager.items()[0]! : null);
  effect(() => {
    const top = p.pager.items()[0];
    if (top) lightUp(p.face(top).cover);
  });
  // A short first page leaves nothing to scroll, so nothing would ask for the next.
  effect(() => {
    const count = p.pager.items().length;
    if (count > 0 && count < columnsFor(p.min) * 3) setTimeout(() => p.pager.more(), 0);
  });
  const follow = headerFollows();
  // Another list starts at its top.
  effect(() => {
    p.pager;
    queueMicrotask(() => away.set(false));
  });
  return (
    <List
      testID="cards"
      onScroll={(e) => follow(e.offset.y)}
      class="flex-1"
      each={first() ? p.pager.items().slice(1) : p.pager.items()}
      numColumns={columnsFor(p.min)}
      keyExtractor={(i) => p.keyOf(i)}
      estimatedItemSize={tileWidth() / p.ratio + GAP}
      contentStyle={{
        paddingLeft: roomLeft(),
        paddingRight: roomRight(),
        paddingTop: first() ? 0 : underHeader(),
        paddingBottom: BOTTOM,
        columnGap: GAP,
        rowGap: GAP,
      }}
      onLoadMore={() => p.pager.more()}
      header={() => (
        <Slot>
          {() =>
            first() ? (
              <Stage face={p.face(first()!)} ratio={p.ratio} action={p.stage!} onPress={() => p.onOpen(first()!, 0)} />
            ) : null
          }
        </Slot>
      )}
      empty={() => (
        <Slot>
          {() =>
            first() ? null : p.pager.loading() ? (
              <Loading page />
            ) : p.pager.error() ? (
              <Failure page error={p.pager.error()} platform={p.platform} onRetry={() => p.pager.reload()} />
            ) : (
              <Notice page title={p.empty} detail={p.emptyDetail} />
            )
          }
        </Slot>
      )}
      footer={() => (
        <Slot>
          {() =>
            p.pager.items().length === 0 ? null : p.pager.loadingMore() ? (
              <View class="items-center py-4">
                <Spinner />
              </View>
            ) : p.pager.error() ? (
              <View class="items-center py-4 gap-2">
                <Text class="text-muted-foreground text-[13px]">{unreached(p.pager.error(), p.platform)?.short ?? p.pager.error()}</Text>
                <TextButton label="继续加载" onPress={() => p.pager.more()} />
              </View>
            ) : p.platform && MORE_WITH_ACCOUNT[p.platform] && !signedIn(p.platform) && !p.pager.hasMore() ? (
              <View class="items-center py-4 gap-2">
                <Text class="text-muted-foreground text-[13px]">{MORE_WITH_ACCOUNT[p.platform]!}</Text>
                <TextButton label="登录" onPress={() => void signIn(p.platform!)} />
              </View>
            ) : null
          }
        </Slot>
      )}
    >
      {(it: () => T) => (
        <Tile face={p.face(it())} ratio={p.ratio} onPress={() => p.onOpen(it(), p.pager.items().indexOf(it()))} />
      )}
    </List>
  );
}

/** A cover with its words on it; under the pointer it rises and lights the window. */
export function Tile(p: { face: CardFace; ratio: number; onPress: () => void }) {
  return (
    <Button
      accessibilityLabel={p.face.title}
      onPress={() => p.onPress()}
      onMouseEnter={() => lightUp(p.face.cover)}
      class="transition-all duration-300 active:scale-[0.98] focus-visible:ring-2 focus-visible:ring-ring"
      style={{ width: "100%", borderRadius: 16, alignItems: "stretch" }}
      hoverStyle={{ scale: 1.035, zIndex: 1, boxShadow: "0 18px 44px rgba(0,0,0,0.42), 0 0 0 1.5px rgba(111,233,255,0.85), 0 0 34px rgba(80,205,255,0.35)" }}
    >
      <Cover url={p.face.cover} ratio={p.ratio} radius={16}>
        {p.face.tag ? (
          <View style={{ position: "absolute", top: 4, right: 4 }}>
            <Tag text={p.face.tag} />
          </View>
        ) : null}
        <View
          style={{
            paddingHorizontal: 12,
            paddingTop: 40,
            paddingBottom: 12,
            gap: 4,
            backgroundImage: "linear-gradient(to bottom, transparent, rgba(3,8,18,0.72) 48%, rgba(3,8,18,0.9))",
          }}
        >
          <Text class="line-clamp-2" style={{ color: "#fff", fontSize: 14, fontWeight: 600, lineHeight: 20, fontFamily: p.face.font }}>
            {p.face.title}
          </Text>
          <Text class="line-clamp-1" style={{ color: "#c3d2e3", fontSize: 12, fontFamily: p.face.font }}>
            {p.face.line}
          </Text>
        </View>
      </Cover>
    </Button>
  );
}
