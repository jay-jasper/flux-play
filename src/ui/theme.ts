import { setTheme } from "nsh";

/** Cold neutrals and one cyan accent, for text and controls on glass (`glass.ts`). */
export function applyTheme() {
  setTheme({
    cssVars: {
      light: {
        background: "#eef4f9",
        foreground: "#0d1826",
        card: "#ffffff",
        "card-foreground": "#0d1826",
        popover: "#f6fafd",
        "popover-foreground": "#0d1826",
        primary: "#006f94",
        "primary-foreground": "#ffffff",
        secondary: "#e4edf5",
        "secondary-foreground": "#0d1826",
        muted: "rgba(20,60,100,0.09)",
        "muted-foreground": "#46586c",
        accent: "rgba(20,60,100,0.15)",
        "accent-foreground": "#0d1826",
        destructive: "#b3202c",
        border: "rgba(30,70,110,0.14)",
        input: "rgba(30,70,110,0.28)",
        ring: "#0088b4",
      },
      dark: {
        background: "#080d18",
        foreground: "#eef6ff",
        card: "#101a2c",
        "card-foreground": "#eef6ff",
        popover: "#131f34",
        "popover-foreground": "#eef6ff",
        primary: "#6be4ff",
        "primary-foreground": "#032330",
        secondary: "#101a2c",
        "secondary-foreground": "#eef6ff",
        muted: "rgba(170,215,255,0.10)",
        "muted-foreground": "#a4b6cb",
        accent: "rgba(170,215,255,0.18)",
        "accent-foreground": "#eef6ff",
        destructive: "#ff8a8a",
        border: "rgba(170,215,255,0.14)",
        input: "rgba(170,215,255,0.28)",
        ring: "#6be4ff",
      },
    },
  });
}
