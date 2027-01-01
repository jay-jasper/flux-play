import { Text, View } from "nsh";
import { Button } from "nsh/base";
import { LAST, SCREEN_TITLES, appearance, setAppearance, setStartScreen, startScreen, type Appearance, type Screen } from "../../stores/app";
import { hotkeyName } from "../../stores/office";
import * as prefs from "../../stores/prefs";
import { fontSize, resizeText } from "../../stores/reader";
import { lit, unlit } from "../../ui/glass";
import { Icon, TextButton, type Choice } from "../../ui/kit";
import { PlaceMark, RAIL_GROUPS } from "../../components/Rail";
import { Group, Note, Pick, PrefRow, Row } from "./parts";

const LOOKS: { value: Appearance; title: string; ground: string[] }[] = [
  { value: "system", title: "跟随系统", ground: ["#dfeaf4", "#0d1626"] },
  { value: "light", title: "浅色", ground: ["#dfeaf4"] },
  { value: "dark", title: "深色", ground: ["#0d1626"] },
];

/** A small window in that look. */
function Look(p: { of: (typeof LOOKS)[number] }) {
  const on = () => appearance() === p.of.value;
  return (
    <Button
      accessibilityLabel={p.of.title}
      selected={on()}
      onPress={() => setAppearance(p.of.value)}
      class="flex-1 transition duration-200 hover:opacity-90 active:scale-[0.98] focus-visible:ring-2 focus-visible:ring-ring"
      style={{ ...(on() ? lit() : unlit), borderRadius: 16, padding: 8, gap: 8, alignItems: "stretch" }}
    >
      <View class="flex-row" style={{ height: 84, borderRadius: 12, overflow: "hidden" }}>
        {p.of.ground.map((color) => {
          const ink = color === "#0d1626" ? "rgba(190,225,255,0.24)" : "rgba(30,70,110,0.20)";
          return (
            <View class="flex-1 flex-row" style={{ backgroundColor: color, padding: 12, gap: 8 }}>
              <View style={{ width: 9, borderRadius: 5, backgroundColor: ink }} />
              <View class="flex-1" style={{ gap: 8 }}>
                <View style={{ height: 30, borderRadius: 8, backgroundImage: "linear-gradient(120deg, #6fe9ff, #6f8dff)" }} />
                <View style={{ height: 7, width: "80%", borderRadius: 4, backgroundColor: ink }} />
                <View style={{ height: 7, width: "50%", borderRadius: 4, backgroundColor: ink }} />
              </View>
            </View>
          );
        })}
      </View>
      <Text class={`text-[13px] text-center ${on() ? "text-foreground font-semibold" : "text-muted-foreground"}`}>{p.of.title}</Text>
    </Button>
  );
}

const SIDES: Choice[] = [{ value: "left", title: "左边" }, { value: "right", title: "右边" }];
/** What the rail can leave out: all but the home page and the settings. */
const PLACES = RAIL_GROUPS.flat().filter((s) => s !== "home" && s !== "settings");
const STARTS: Choice[] = [
  { value: "home", title: "首页" },
  { value: LAST, title: "上次离开的页面" },
  ...PLACES.map((s) => ({ value: s, title: SCREEN_TITLES[s] })),
];

/** A place of the rail, there or not. */
function Place(p: { of: Screen }) {
  const on = () => prefs.isModuleVisible(p.of);
  return (
    <Button
      accessibilityLabel={`${on() ? "从侧栏拿掉" : "放回侧栏"}：${SCREEN_TITLES[p.of]}`}
      selected={on()}
      onPress={() => prefs.toggleModuleVisible(p.of)}
      class={`flex-row items-center rounded-full transition duration-150 active:scale-95 focus-visible:ring-2 focus-visible:ring-ring ${on() ? "" : "hover:bg-accent opacity-60"}`}
      style={{ ...(on() ? lit() : unlit), height: 32, paddingLeft: 8, paddingRight: 12, gap: 6 }}
    >
      <PlaceMark of={p.of} size={18} />
      <Text class={`text-[13px] ${on() ? "text-foreground" : "text-muted-foreground"}`}>{SCREEN_TITLES[p.of]}</Text>
      {on() ? <Icon name="check" size={14} tone="accent" /> : null}
    </Button>
  );
}

export function General() {
  return (
    <>
      <Group title="外观">
        <View class="flex-row" style={{ paddingVertical: 12, marginHorizontal: -8, gap: 8 }}>{LOOKS.map((l) => <Look of={l} />)}</View>
      </Group>
      <Group title="侧栏">
        <Row first title="侧栏位置">
          <Pick label="侧栏位置" items={SIDES} value={prefs.railSide()} onChange={(v) => prefs.setRailSide(v as prefs.Side)} />
        </Row>
        <PrefRow title="收到边缘" hint="平时只留一条短线，鼠标移到那一侧边缘时滑出；关掉后一直显示图标" of={prefs.railHides} />
      </Group>
      <Group title="侧栏里显示哪些">
        <Note text={`点一下拿掉或放回。拿掉的仍能用 ${hotkeyName("mod+k")} 打开。`} />
        <View class="flex-row flex-wrap" style={{ gap: 8, paddingTop: 8, paddingBottom: 16 }}>{PLACES.map((s) => <Place of={s} />)}</View>
      </Group>
      <Group title="启动和阅读">
        <Row first title="打开应用时显示">
          <Pick label="打开应用时显示" items={STARTS} value={startScreen()} onChange={(v) => setStartScreen(v as Screen | typeof LAST)} />
        </Row>
        <Row title="小说字号" hint="14 到 30，读小说时也能调">
          <View class="flex-row items-center gap-1">
            <TextButton label="A−" disabled={fontSize() <= 14} onPress={() => resizeText(-1)} />
            <Text class="text-[13px] text-foreground tabular-nums text-center" style={{ width: 40 }}>{String(fontSize())}</Text>
            <TextButton label="A+" disabled={fontSize() >= 30} onPress={() => resizeText(1)} />
          </View>
        </Row>
      </Group>
    </>
  );
}
