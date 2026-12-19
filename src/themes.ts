// The themes Settings offers, in the order of the swatch grid. The colours
// live in App.css, one [data-theme] block per theme; this file names them,
// groups them and picks the default.
//
// Contract: every id here except "auto" has a [data-theme="<id>"] block in
// App.css ("auto" removes the attribute and follows the system). The first
// five keep the order they had as pills (auto, light, dark, paper,
// paper-dark), so a saved choice and the e2e tests that pick by position
// still mean the same theme.

export const THEME_GROUPS = [
  { label: "basic", themes: ["auto", "light", "dark"] },
  { label: "paper", themes: ["paper", "paper-dark"] },
  { label: "cool", themes: ["neon", "plasma"] },
  { label: "calm", themes: ["fjord", "mist"] },
  { label: "trendy", themes: ["volt", "blush"] },
  { label: "classic", themes: ["ink", "navy"] },
  { label: "retro", themes: ["phosphor", "seventies"] },
  { label: "effects", themes: ["glass", "glass-light", "aurora"] },
] as const;

export type Theme = (typeof THEME_GROUPS)[number]["themes"][number];

export const THEMES: readonly Theme[] = THEME_GROUPS.flatMap((g) => g.themes);

/** English names, also the keys of their translations in i18n.ts */
export const THEME_LABEL: Record<Theme, string> = {
  auto: "auto",
  light: "light",
  dark: "dark",
  paper: "paper",
  "paper-dark": "paper dark",
  neon: "neon",
  plasma: "plasma",
  fjord: "fjord",
  mist: "mist",
  volt: "volt",
  blush: "blush",
  ink: "ink",
  navy: "navy",
  phosphor: "phosphor",
  seventies: "seventies",
  glass: "liquid glass",
  "glass-light": "light liquid glass",
  aurora: "aurora",
};

/// A fresh install, or a saved value that is not a theme, gets Paper Dark:
/// black and cinnabar, the colours of the app icon. Anyone who has run magpie
/// since themes arrived has a choice saved ("auto" if they never picked one).
export const DEFAULT_THEME: Theme = "paper-dark";

export function isTheme(value: string | null): value is Theme {
  return value !== null && (THEMES as readonly string[]).includes(value);
}
