import { colorScheme, type ViewStyle } from "nsh";

/**
 * The materials. Bars and panels are glass over what scrolls or plays under them; text always
 * sits on a tint strong enough to read it, also where the system draws no Liquid Glass.
 */
export type Material = "panel" | "bar" | "dock" | "sheet" | "video";

const dark = () => colorScheme() === "dark";

export function glass(material: Material): ViewStyle {
  // Over a video the ground is unknown: always dark, whatever the theme.
  if (material === "video") {
    return {
      glassEffect: "regular",
      glassTintColor: "rgba(8,14,26,0.62)",
      backdropFilter: "blur(28px) saturate(1.6)",
      backgroundColor: "rgba(8,14,26,0.34)",
      borderWidth: 1,
      borderColor: "rgba(255,255,255,0.16)",
      boxShadow: "0 12px 36px rgba(0,0,0,0.4)",
    };
  }
  const strong = material === "sheet";
  return dark()
    ? {
        glassEffect: "regular",
        glassTintColor: strong ? "rgba(14,22,38,0.86)" : "rgba(14,22,38,0.55)",
        backdropFilter: "blur(30px) saturate(1.7)",
        backgroundColor: strong ? "rgba(14,22,38,0.7)" : "rgba(16,26,44,0.42)",
        borderWidth: 1,
        borderColor: "rgba(170,220,255,0.16)",
        boxShadow: "0 14px 40px rgba(0,0,0,0.38), inset 0 1px 0 rgba(255,255,255,0.10)",
      }
    : {
        glassEffect: "regular",
        glassTintColor: strong ? "rgba(250,253,255,0.9)" : "rgba(248,252,255,0.6)",
        backdropFilter: "blur(30px) saturate(1.7)",
        backgroundColor: strong ? "rgba(250,253,255,0.78)" : "rgba(255,255,255,0.46)",
        borderWidth: 1,
        borderColor: "rgba(255,255,255,0.85)",
        boxShadow: "0 14px 40px rgba(40,80,130,0.16), inset 0 1px 0 rgba(255,255,255,0.9)",
      };
}

/** The light behind everything: a deep ground with a cold glow from two corners. */
export function aurora(): ViewStyle {
  return dark()
    ? {
        backgroundColor: "#060a13",
        backgroundImage:
          "radial-gradient(circle at 6% 0%, rgba(34,190,226,0.34), transparent 42%), " +
          "radial-gradient(circle at 98% 8%, rgba(58,96,255,0.26), transparent 44%), " +
          "radial-gradient(circle at 62% 108%, rgba(20,150,170,0.28), transparent 50%)",
      }
    : {
        backgroundColor: "#e6eef6",
        backgroundImage:
          "radial-gradient(circle at 4% 0%, rgba(110,214,240,0.62), transparent 44%), " +
          "radial-gradient(circle at 98% 6%, rgba(150,176,255,0.52), transparent 46%), " +
          "radial-gradient(circle at 60% 108%, rgba(150,232,226,0.55), transparent 50%)",
      };
}

/** The chosen item: lit from inside. */
export function lit(): ViewStyle {
  return dark()
    ? {
        backgroundImage: "linear-gradient(120deg, rgba(92,225,255,0.30), rgba(92,140,255,0.20))",
        borderWidth: 1,
        borderColor: "rgba(130,232,255,0.45)",
        boxShadow: "0 0 18px rgba(72,205,255,0.26)",
      }
    : {
        backgroundImage: "linear-gradient(120deg, rgba(255,255,255,0.95), rgba(222,244,255,0.9))",
        borderWidth: 1,
        borderColor: "rgba(0,126,170,0.32)",
        boxShadow: "0 3px 14px rgba(0,120,175,0.18)",
      };
}

/** What `lit` is while not chosen, so nothing moves by the border. */
export const unlit: ViewStyle = { borderWidth: 1, borderColor: "transparent" };

/** The main action. */
export function beam(): ViewStyle {
  return dark()
    ? { backgroundImage: "linear-gradient(120deg, #6fe9ff, #6fb4ff)", boxShadow: "0 4px 20px rgba(80,205,255,0.36)" }
    : { backgroundImage: "linear-gradient(120deg, #00789c, #2459c9)", boxShadow: "0 4px 18px rgba(0,100,180,0.28)" };
}
