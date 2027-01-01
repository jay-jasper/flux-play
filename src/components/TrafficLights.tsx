import { View } from "nsh";
import { glass } from "../ui/glass";
import { item } from "../stores/player";
import { hoverIntent } from "../ui/hover";

const LIGHTS = [
  { control: "close", color: "#ff5f57", edge: "#e0443e" },
  { control: "minimize", color: "#febc2e", edge: "#dea123" },
  { control: "maximize", color: "#28c840", edge: "#1aab29" },
] as const;

/** The room the lights take; what is pressed starts past it. */
export const LIGHTS_BARE = 88;

/** The window's buttons: out of sight above the corner until the pointer comes there, then they slide down. Over a video they stand without a plate. */
export function TrafficLights() {
  const hover = hoverIntent();
  const over = () => Boolean(item());
  return (
    <View
      testID="lights-zone"
      onMouseEnter={() => hover.enter()}
      onMouseLeave={hover.leave}
      desktop={{ windowDrag: true }}
      style={{
        position: "absolute",
        top: 0,
        left: 0,
        width: LIGHTS_BARE,
        // The rail begins under it.
        height: 60,
        paddingTop: 20,
        paddingLeft: 16,
        // A disguised window can still be closed or put away.
        zIndex: 1001,
      }}
    >
      <View
        testID="lights"
        desktop={{ windowDrag: true }}
        class="transition-all duration-300 ease-out"
        style={{
          ...(over() ? {} : glass("bar")),
          // As wide as the rail under it.
          width: 56,
          height: 32,
          borderRadius: 16,
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "center",
          gap: 5,
          opacity: hover.open() ? 1 : 0,
          translate: [0, hover.open() ? 0 : -52],
        }}
      >
        {LIGHTS.map((l) => (
          <View desktop={{ windowControl: l.control, windowDrag: false }} style={{ width: 12, height: 12, borderRadius: 6, backgroundColor: l.color, borderWidth: 0.5, borderColor: l.edge }} />
        ))}
      </View>
    </View>
  );
}
