import { setTheme, type Theme } from "nsh";

export type ThemeMode = "dark" | "light";

export const DARK_BLACKHOLE_THEME: Theme = {
  cssVars: {
    dark: {
      background: "#08090c",
      foreground: "#f4f6fa",
      card: "#111319",
      "card-foreground": "#f4f6fa",
      popover: "#141720",
      "popover-foreground": "#f4f6fa",
      primary: "#fe2c55",
      "primary-foreground": "#ffffff",
      secondary: "#1a1e29",
      "secondary-foreground": "#e4e8f0",
      muted: "#151923",
      "muted-foreground": "#8b94a7",
      accent: "#23293a",
      "accent-foreground": "#ffffff",
      border: "#222736",
      input: "#1a1e29",
      ring: "#fe2c55",
    },
    light: {
      background: "#08090c",
      foreground: "#f4f6fa",
      card: "#111319",
      "card-foreground": "#f4f6fa",
      popover: "#141720",
      "popover-foreground": "#f4f6fa",
      primary: "#fe2c55",
      "primary-foreground": "#ffffff",
      secondary: "#1a1e29",
      "secondary-foreground": "#e4e8f0",
      muted: "#151923",
      "muted-foreground": "#8b94a7",
      accent: "#23293a",
      "accent-foreground": "#ffffff",
      border: "#222736",
      input: "#1a1e29",
      ring: "#fe2c55",
    },
  },
};

export const LIGHT_PORCELAIN_THEME: Theme = {
  cssVars: {
    light: {
      background: "#f7f8fa",
      foreground: "#12151c",
      card: "#ffffff",
      "card-foreground": "#12151c",
      popover: "#ffffff",
      "popover-foreground": "#12151c",
      primary: "#fe2c55",
      "primary-foreground": "#ffffff",
      secondary: "#eef0f5",
      "secondary-foreground": "#1d2230",
      muted: "#f1f3f8",
      "muted-foreground": "#646e82",
      accent: "#e6e9f2",
      "accent-foreground": "#12151c",
      border: "#e2e6ef",
      input: "#ffffff",
      ring: "#fe2c55",
    },
    dark: {
      background: "#f7f8fa",
      foreground: "#12151c",
      card: "#ffffff",
      "card-foreground": "#12151c",
      popover: "#ffffff",
      "popover-foreground": "#12151c",
      primary: "#fe2c55",
      "primary-foreground": "#ffffff",
      secondary: "#eef0f5",
      "secondary-foreground": "#1d2230",
      muted: "#f1f3f8",
      "muted-foreground": "#646e82",
      accent: "#e6e9f2",
      "accent-foreground": "#12151c",
      border: "#e2e6ef",
      input: "#ffffff",
      ring: "#fe2c55",
    },
  },
};

export function applyTheme(mode: ThemeMode) {
  setTheme(mode === "dark" ? DARK_BLACKHOLE_THEME : LIGHT_PORCELAIN_THEME);
}
