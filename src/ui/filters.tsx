import { Scroll, Text, View, signal, windowSize } from "nsh";
import { Button, Popover } from "nsh/base";
import type { FilterGroup } from "../bridge/engine";
import { clearPicks, groupsIn, pick, picked } from "../stores/filters";
import { glass, lit, unlit } from "./glass";
import { Icon } from "./kit";

const isPicked = (at: string, g: FilterGroup) => picked(at, g) !== g.options[0]!.id;

/** One button for all filters of the list at `at`: it says what is chosen, and opens every choice at once. */
export function FilterButton(p: { at: string }) {
  const open = signal(false);
  const chosen = () => groupsIn(p.at).filter((g) => isPicked(p.at, g));
  const word = () => {
    const [one, ...others] = chosen();
    if (!one) return groupsIn(p.at).length === 1 ? groupsIn(p.at)[0]!.name : "筛选";
    if (others.length > 0) return `筛选 ${chosen().length}`;
    return one.options.find((o) => o.id === picked(p.at, one))?.name ?? one.name;
  };
  return (
    <Popover
      open={open()}
      onOpenChange={(e) => open.set(e.open)}
      placement="bottom"
      align="end"
      offset={16}
      popupStyle={{ ...glass("sheet"), width: 460, borderRadius: 24, overflow: "hidden" }}
      trigger={
        <View
          role="button"
          accessibilityLabel="筛选"
          class={`flex-row items-center gap-1.5 rounded-full px-3 h-8 ${chosen().length > 0 ? "" : "hover:bg-accent"}`}
          style={chosen().length > 0 || open() ? lit() : unlit}
        >
          <Icon name="filter" size={16} />
          <Text class={`text-[13px] text-foreground ${chosen().length > 0 ? "font-semibold" : ""}`}>{word()}</Text>
        </View>
      }
    >
      <View testID="filters">
        <View class="flex-row items-center" style={{ height: 48, paddingLeft: 20, paddingRight: 8 }}>
          <Text class="flex-1 text-[14px] font-semibold text-popover-foreground">筛选</Text>
          {chosen().length > 0 ? (
            <Button accessibilityLabel="清除筛选" onPress={() => clearPicks(p.at)} class="rounded-full px-3 h-8 justify-center hover:bg-accent">
              <Text class="text-[13px] text-primary">清除</Text>
            </Button>
          ) : null}
        </View>
        <Scroll style={{ maxHeight: Math.min(460, windowSize().height - 150) }} contentStyle={{ paddingHorizontal: 16, paddingBottom: 16, gap: 16 }}>
          {() =>
            groupsIn(p.at).map((g) => (
              <View style={{ gap: 6 }}>
                <Text class="text-[12px] text-muted-foreground" style={{ paddingLeft: 4 }}>{g.name}</Text>
                <View class="flex-row flex-wrap" style={{ gap: 4 }}>
                  {g.options.map((o) => {
                    const on = () => picked(p.at, g) === o.id;
                    return (
                      <Button
                        accessibilityLabel={o.name}
                        selected={on()}
                        onPress={() => pick(p.at, g, o.id)}
                        class={`rounded-full px-3 h-8 items-center justify-center transition duration-150 active:scale-95 ${on() ? "" : "hover:bg-accent"}`}
                        style={on() ? lit() : unlit}
                      >
                        <Text class={`text-[13px] text-popover-foreground ${on() ? "font-semibold" : ""}`}>{o.name}</Text>
                      </Button>
                    );
                  })}
                </View>
              </View>
            ))
          }
        </Scroll>
      </View>
    </Popover>
  );
}
