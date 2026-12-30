import type { ViewStyle } from "nsh";
import { themeMode } from "../stores/appStore";

export interface GlassPalette {
  /** Ambient aurora mesh background for the root canvas */
  canvasBg: ViewStyle;
  /** Floating sidebar / primary glass panel */
  sidebarPanel: ViewStyle;
  /** Frosted card surface (media cards, book cards, live cells, settings blocks) */
  glassCard: ViewStyle;
  /** Elevated glass surface (header bars, search pills, bottom utility dock) */
  glassPill: ViewStyle;
  /** Active / highlighted prism glass button */
  prismActive: ViewStyle;
  /** Modal / overlay dim + blur backdrop */
  modalBackdrop: ViewStyle;
  /** Modal / popover floating Liquid Glass sheet */
  modalSheet: ViewStyle;
  /** Floating mini audio dock */
  floatingDock: ViewStyle;
  /** Luminous hairline divider color */
  hairlineColor: string;
  /** Accent neon border color */
  accentBorder: string;
}

export function glass(): GlassPalette {
  const dark = themeMode() === "dark";

  if (dark) {
    return {
      canvasBg: {
        backgroundColor: "#06080F",
        backgroundImage:
          "radial-gradient(circle at 12% 10%, rgba(37, 244, 238, 0.14), transparent 40%), " +
          "radial-gradient(circle at 88% 14%, rgba(254, 44, 85, 0.13), transparent 42%), " +
          "radial-gradient(circle at 54% 92%, rgba(124, 92, 255, 0.13), transparent 48%)",
      },
      sidebarPanel: {
        backgroundColor: "rgba(15, 19, 32, 0.68)",
        glassEffect: "regular",
        glassTintColor: "rgba(14, 18, 30, 0.45)",
        backdropFilter: "blur(28px)",
        borderWidth: 1,
        borderColor: "rgba(255, 255, 255, 0.13)",
        boxShadow: "0 16px 40px rgba(0, 0, 0, 0.45)",
      },
      glassCard: {
        backgroundColor: "rgba(18, 22, 36, 0.62)",
        backdropFilter: "blur(20px)",
        borderWidth: 1,
        borderColor: "rgba(255, 255, 255, 0.11)",
        boxShadow: "0 10px 28px rgba(0, 0, 0, 0.34)",
      },
      glassPill: {
        backgroundColor: "rgba(255, 255, 255, 0.065)",
        backdropFilter: "blur(16px)",
        borderWidth: 1,
        borderColor: "rgba(255, 255, 255, 0.12)",
      },
      prismActive: {
        backgroundColor: "#FE2C55",
        backgroundImage: "linear-gradient(135deg, #FE2C55 0%, #FF5E62 55%, #7C5CFF 100%)",
        borderWidth: 1,
        borderColor: "rgba(255, 255, 255, 0.28)",
        boxShadow: "0 6px 20px rgba(254, 44, 85, 0.38)",
      },
      modalBackdrop: {
        backgroundColor: "rgba(4, 6, 12, 0.62)",
        backdropFilter: "blur(22px)",
      },
      modalSheet: {
        backgroundColor: "rgba(15, 19, 32, 0.84)",
        glassEffect: "regular",
        glassTintColor: "rgba(15, 19, 32, 0.55)",
        backdropFilter: "blur(32px)",
        borderWidth: 1,
        borderColor: "rgba(255, 255, 255, 0.16)",
        boxShadow: "0 24px 64px rgba(0, 0, 0, 0.58)",
      },
      floatingDock: {
        backgroundColor: "rgba(16, 21, 35, 0.78)",
        glassEffect: "regular",
        backdropFilter: "blur(26px)",
        borderWidth: 1,
        borderColor: "rgba(37, 244, 238, 0.24)",
        boxShadow: "0 12px 32px rgba(0, 0, 0, 0.48)",
      },
      hairlineColor: "rgba(255, 255, 255, 0.10)",
      accentBorder: "rgba(37, 244, 238, 0.45)",
    };
  }

  // Light Frosted Porcelain Liquid Glass
  return {
    canvasBg: {
      backgroundColor: "#EEF2F9",
      backgroundImage:
        "radial-gradient(circle at 12% 10%, rgba(37, 244, 238, 0.16), transparent 42%), " +
        "radial-gradient(circle at 88% 12%, rgba(254, 44, 85, 0.11), transparent 44%), " +
        "radial-gradient(circle at 50% 90%, rgba(124, 92, 255, 0.12), transparent 50%)",
    },
    sidebarPanel: {
      backgroundColor: "rgba(255, 255, 255, 0.68)",
      glassEffect: "regular",
      glassTintColor: "rgba(255, 255, 255, 0.5)",
      backdropFilter: "blur(28px)",
      borderWidth: 1,
      borderColor: "rgba(255, 255, 255, 0.85)",
      boxShadow: "0 14px 36px rgba(15, 23, 42, 0.10)",
    },
    glassCard: {
      backgroundColor: "rgba(255, 255, 255, 0.72)",
      glassEffect: "clear",
      backdropFilter: "blur(20px)",
      borderWidth: 1,
      borderColor: "rgba(255, 255, 255, 0.90)",
      boxShadow: "0 8px 24px rgba(15, 23, 42, 0.08)",
    },
    glassPill: {
      backgroundColor: "rgba(255, 255, 255, 0.62)",
      glassEffect: "clear interactive",
      backdropFilter: "blur(14px)",
      borderWidth: 1,
      borderColor: "rgba(15, 23, 42, 0.09)",
    },
    prismActive: {
      backgroundColor: "#FE2C55",
      backgroundImage: "linear-gradient(135deg, #FE2C55 0%, #FF5E62 55%, #7C5CFF 100%)",
      borderWidth: 1,
      borderColor: "rgba(255, 255, 255, 0.45)",
      boxShadow: "0 6px 18px rgba(254, 44, 85, 0.30)",
    },
    modalBackdrop: {
      backgroundColor: "rgba(15, 23, 42, 0.28)",
      backdropFilter: "blur(20px)",
    },
    modalSheet: {
      backgroundColor: "rgba(255, 255, 255, 0.86)",
      glassEffect: "regular",
      glassTintColor: "rgba(255, 255, 255, 0.65)",
      backdropFilter: "blur(32px)",
      borderWidth: 1,
      borderColor: "rgba(255, 255, 255, 0.95)",
      boxShadow: "0 24px 60px rgba(15, 23, 42, 0.18)",
    },
    floatingDock: {
      backgroundColor: "rgba(255, 255, 255, 0.82)",
      glassEffect: "regular",
      backdropFilter: "blur(24px)",
      borderWidth: 1,
      borderColor: "rgba(254, 44, 85, 0.22)",
      boxShadow: "0 10px 28px rgba(15, 23, 42, 0.12)",
    },
    hairlineColor: "rgba(15, 23, 42, 0.08)",
    accentBorder: "rgba(254, 44, 85, 0.42)",
  };
}
