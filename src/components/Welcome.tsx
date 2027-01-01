import { Text, View } from "nsh";
import { Button } from "nsh/base";
import { SCREEN_TITLES, type Screen } from "../stores/app";
import { hotkeyName } from "../stores/office";
import { CHOICES, choose, chosen, endWelcome } from "../stores/welcome";
import { glass, lit, unlit } from "../ui/glass";
import { Icon, TextButton } from "../ui/kit";
import { PlaceMark } from "./Rail";

function Choice(p: { of: Screen }) {
  const on = () => chosen().includes(p.of);
  return (
    <Button
      accessibilityLabel={`常用：${SCREEN_TITLES[p.of]}`}
      selected={on()}
      onPress={() => choose(p.of)}
      class="flex-row items-center transition duration-150 hover:opacity-90 active:scale-[0.97] focus-visible:ring-2 focus-visible:ring-ring"
      style={{ ...(on() ? lit() : unlit), width: 148, height: 52, borderRadius: 16, paddingHorizontal: 12, gap: 10 }}
    >
      <PlaceMark of={p.of} size={24} />
      <Text class={`flex-1 text-[14px] line-clamp-1 ${on() ? "text-foreground font-semibold" : "text-foreground"}`}>{SCREEN_TITLES[p.of]}</Text>
      {on() ? <Icon name="check" size={16} tone="accent" /> : null}
    </Button>
  );
}

/** Asked once, at the first start: what the rail begins with. */
export function Welcome() {
  return (
    <View style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, alignItems: "center", justifyContent: "center", padding: 24, zIndex: 90, backgroundColor: "rgba(3,6,12,0.5)" }}>
      <View testID="welcome" style={{ ...glass("sheet"), width: 680, maxWidth: "100%", borderRadius: 28, padding: 28, gap: 20 }}>
        <View style={{ gap: 6 }}>
          <Text class="text-[22px] font-bold text-foreground">平时常看哪些？</Text>
          <Text class="text-[13px] text-muted-foreground" style={{ lineHeight: 20 }}>{`选中的放进侧栏，其他的先收起来。收起来的仍能用 ${hotkeyName("mod+k")} 打开，以后在「设置 → 通用 → 侧栏里显示哪些」里随时能改。`}</Text>
        </View>
        <View class="flex-row flex-wrap" style={{ gap: 8 }}>{CHOICES.map((s) => <Choice of={s} />)}</View>
        <View class="flex-row items-center justify-end" style={{ gap: 8 }}>
          {chosen().length > 0 ? <TextButton label="全部都要" onPress={() => endWelcome(true)} /> : null}
          <TextButton kind="primary" label={chosen().length > 0 ? `就用这 ${chosen().length} 个` : "全部都要"} onPress={() => endWelcome()} />
        </View>
      </View>
    </View>
  );
}
