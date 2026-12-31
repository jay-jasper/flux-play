import { View } from "nsh";
import { glass } from "../ui/glass";
import { item } from "../stores/player";
import { hoverIntent } from "../ui/hover";

const LIGHTS = [
  { control: "close", color: "#ff5f57", edge: "#e0443e" },
  { control: "minimize", color: "#febc2e", edge: "#dea123" },
  { control: "maximize", color: "#28c840", edge: "#1aab29" },
] as const;

/** The window's buttons: three quiet dots that open into the lights under the pointer. Auto-hides while playing video and reveals on hover. */
export function TrafficLights() {
  const hover = hoverIntent();
  const hidden = () => Boolean(item()) && !hover.open();
  return (
    <View
      onMouseEnter={() => hover.enter()}
      onMouseLeave={hover.leave}
      style={{
        position: "absolute",
        top: 0,
        left: 0,
        width: 104,
        height: 64,
        paddingTop: 20,
        paddingLeft: 16,
      }}
    >
      <View
        testID="lights"
        desktop={{ windowDrag: true }}
        class="transition-all duration-200"
        style={{
          ...glass("bar"),
          width: hover.open() ? 72 : 56,
          height: 32,
          borderRadius: 16,
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "center",
          gap: hover.open() ? 8 : 6,
          opacity: hidden() ? 0 : 1,
        }}
      >
        {LIGHTS.map((l) => (
          <View
            desktop={{ windowControl: l.control, windowDrag: false }}
            class={`transition-all duration-200 ${hover.open() ? "" : "bg-muted-foreground"}`}
            style={{
              width: hover.open() ? 13 : 6,
              height: hover.open() ? 13 : 6,
              borderRadius: 7,
              opacity: hover.open() ? 1 : 0.6,
              ...(hover.open() ? { backgroundColor: l.color, borderWidth: 0.5, borderColor: l.edge } : {}),
            }}
          />
        ))}
      </View>
    </View>
  );
}
