import { context } from "nsh";

import type { BlockTheme } from "./blocks";
import type { CaptionMode } from "./captions";
import type { GeoTheme } from "./geo";
import type { SpringConfig } from "./math";
import { Schema, type SchemaType } from "./schema";

export type StyleId =
  | "editorial-folio"
  | "risograph-cobalt"
  | "atelier-bloom"
  | "neobrutal-zine"
  | "broadside-poster"
  | "signal-magazine"
  | "swiss-precision"
  | "drafting-vellum"
  | "kinetic-broadcast"
  | "tactile-candy";

export type StyleRegister = "editorial" | "print" | "soft" | "brutal" | "poster" | "magazine" | "swiss" | "technical" | "broadcast" | "playful";

export type StyleStatus = { positive: string; negative: string; warning: string; info: string };

export type StylePalette = {
  ground: string;
  groundAlt: string;
  surface: string;
  surfaceAlt: string;
  ink: string;
  inkMuted: string;
  border: string;
  accent: string;
  accentInk: string;
  status: StyleStatus;
  series: readonly string[];
};

export type StyleScale = { hero: number; h1: number; h2: number; body: number; label: number; caption: number };

export type StyleTypography = {
  displayFamily: string;
  displayWeight: number;
  displayTracking: number;
  displayLineHeight: number;
  displayCase: "none" | "uppercase";
  bodyFamily: string;
  bodyWeight: number;
  bodyLineHeight: number;
  monoFamily: string;
  monoTracking: number;
  scale: StyleScale;
};

export type StyleSurface = {
  radiusSm: number;
  radiusMd: number;
  radiusLg: number;
  radiusPill: number;
  borderWidth: number;
  shadow: string;
  accentRuleWidth: number;
};

export type StyleCut = "hard-cut" | "dissolve" | "wipe" | "slide" | "whip" | "match-cut";

export type CubicBezier = readonly [number, number, number, number];

export type StyleMotion = {
  enterSpring: SpringConfig;
  exitEasing: CubicBezier;
  exitDurationRatio: number;
  staggerFrames: number;
  titleHoldMinFrames: number;
  cutStyle: StyleCut;
};

export type StyleBackgroundKind = "solid" | "paper" | "grain" | "halftone" | "gradient" | "grid" | "scanlines";

export type StyleBackground = { kind: StyleBackgroundKind; params: Readonly<Record<string, number | string>> };

export type StyleCaption = {
  mode: CaptionMode;
  cardBg: string;
  cardBorder: string;
  cardShadow: string;
  cardRadius: number;
  fontFamily: string;
  fontWeight: number;
  uppercase: boolean;
  tracking: number;
  upcomingColor: string;
  activeColor: string;
  activeBg: string;
  activeInk: string;
  activeUnderlineColor: string;
  spokenColor: string;
};

export type StylePreset = {
  id: string;
  name: string;
  register: StyleRegister;
  palette: StylePalette;
  typography: StyleTypography;
  surface: StyleSurface;
  motion: StyleMotion;
  background: StyleBackground;
  caption: StyleCaption;
};

export type MotionTheme = StylePreset;

export type CustomChartPalette = {
  mode?: "light" | "dark";
  primary?: string;
  secondary?: string;
  grid?: string;
  axis?: string;
  surface?: string;
  neutral?: string;
  categorical?: readonly string[];
  negative?: string;
  positive?: string;
  fontFamily?: string;
};

export type CaptionTheme = StyleCaption & { fontSize: number };

export const STYLE_IDS: readonly StyleId[] = [
  "editorial-folio",
  "risograph-cobalt",
  "atelier-bloom",
  "neobrutal-zine",
  "broadside-poster",
  "signal-magazine",
  "swiss-precision",
  "drafting-vellum",
  "kinetic-broadcast",
  "tactile-candy",
];

export const DEFAULT_STYLE_ID: StyleId = "editorial-folio";

export const stylePresets: Readonly<Record<StyleId, StylePreset>> = {
  "editorial-folio": {
    id: "editorial-folio",
    name: "Editorial Folio",
    register: "editorial",
    palette: {
      ground: "#f3ede2",
      groundAlt: "#e9e0cf",
      surface: "#fbf8f1",
      surfaceAlt: "#e4d9c4",
      ink: "#1d1a16",
      inkMuted: "#6b6255",
      border: "#cbbfa8",
      accent: "#9e2a1f",
      accentInk: "#fbf8f1",
      status: { positive: "#3d6b3a", negative: "#9e2a1f", warning: "#b07a1c", info: "#2e5a78" },
      series: ["#9e2a1f", "#2e5a78", "#3d6b3a", "#b07a1c", "#6a4b78", "#1d1a16", "#8c6a45", "#4f7d86"],
    },
    typography: {
      displayFamily: "Newsreader",
      displayWeight: 600,
      displayTracking: -0.02,
      displayLineHeight: 1.04,
      displayCase: "none",
      bodyFamily: "Newsreader",
      bodyWeight: 400,
      bodyLineHeight: 1.42,
      monoFamily: "JetBrains Mono",
      monoTracking: 0.08,
      scale: { hero: 132, h1: 88, h2: 58, body: 34, label: 22, caption: 18 },
    },
    surface: { radiusSm: 2, radiusMd: 4, radiusLg: 6, radiusPill: 999, borderWidth: 1, shadow: "none", accentRuleWidth: 3 },
    motion: {
      enterSpring: { mass: 1, stiffness: 110, damping: 24 },
      exitEasing: [0.4, 0, 1, 1],
      exitDurationRatio: 0.6,
      staggerFrames: 5,
      titleHoldMinFrames: 54,
      cutStyle: "dissolve",
    },
    background: { kind: "paper", params: { grain: 0.035, vignette: 0.12 } },
    caption: {
      mode: "page",
      cardBg: "#fbf8f1",
      cardBorder: "#cbbfa8",
      cardShadow: "none",
      cardRadius: 4,
      fontFamily: "Newsreader",
      fontWeight: 600,
      uppercase: false,
      tracking: -0.01,
      upcomingColor: "#6b6255",
      activeColor: "#9e2a1f",
      activeInk: "#fbf8f1",
      activeBg: "#9e2a1f",
      activeUnderlineColor: "#9e2a1f",
      spokenColor: "#1d1a16",
    },
  },
  "risograph-cobalt": {
    id: "risograph-cobalt",
    name: "Risograph Cobalt",
    register: "print",
    palette: {
      ground: "#f1ece0",
      groundAlt: "#e6dfcd",
      surface: "#f7f3ea",
      surfaceAlt: "#d9def0",
      ink: "#1b3a9e",
      inkMuted: "#5367a7",
      border: "#1b3a9e",
      accent: "#ff4f7b",
      accentInk: "#102360",
      status: { positive: "#0f8a6a", negative: "#ff4f7b", warning: "#f2a516", info: "#1b3a9e" },
      series: ["#1b3a9e", "#ff4f7b", "#0f8a6a", "#f2a516", "#7a4fc9", "#2fa3d9", "#c4385e", "#56609a"],
    },
    typography: {
      displayFamily: "Space Grotesk",
      displayWeight: 700,
      displayTracking: -0.03,
      displayLineHeight: 0.98,
      displayCase: "none",
      bodyFamily: "Space Grotesk",
      bodyWeight: 500,
      bodyLineHeight: 1.36,
      monoFamily: "JetBrains Mono",
      monoTracking: 0.04,
      scale: { hero: 148, h1: 96, h2: 60, body: 34, label: 22, caption: 18 },
    },
    surface: { radiusSm: 0, radiusMd: 0, radiusLg: 0, radiusPill: 999, borderWidth: 3, shadow: "6px 6px 0 #ff4f7b", accentRuleWidth: 6 },
    motion: {
      enterSpring: { mass: 1, stiffness: 260, damping: 22 },
      exitEasing: [0.7, 0, 0.84, 0],
      exitDurationRatio: 0.45,
      staggerFrames: 3,
      titleHoldMinFrames: 42,
      cutStyle: "slide",
    },
    background: { kind: "halftone", params: { dot: 6, angle: 15, opacity: 0.08, misregister: 3 } },
    caption: {
      mode: "highlight",
      cardBg: "#f7f3ea",
      cardBorder: "#1b3a9e",
      cardShadow: "6px 6px 0 #ff4f7b",
      cardRadius: 0,
      fontFamily: "Space Grotesk",
      fontWeight: 700,
      uppercase: false,
      tracking: -0.01,
      upcomingColor: "#5367a7",
      activeColor: "#c23c5d",
      activeInk: "#102360",
      activeBg: "#ff4f7b",
      activeUnderlineColor: "",
      spokenColor: "#1b3a9e",
    },
  },
  "atelier-bloom": {
    id: "atelier-bloom",
    name: "Atelier Bloom",
    register: "soft",
    palette: {
      ground: "#fbf1ea",
      groundAlt: "#f4e2d8",
      surface: "#fffaf6",
      surfaceAlt: "#ecd9cf",
      ink: "#3b2a2f",
      inkMuted: "#7d6871",
      border: "#e3cabd",
      accent: "#ba4d69",
      accentInk: "#fffaf6",
      status: { positive: "#5e8a64", negative: "#c2506d", warning: "#c98a3d", info: "#6b7fa8" },
      series: ["#c2506d", "#5e8a64", "#c98a3d", "#6b7fa8", "#9a6aa8", "#d98c7a", "#4f7470", "#3b2a2f"],
    },
    typography: {
      displayFamily: "Newsreader",
      displayWeight: 400,
      displayTracking: -0.015,
      displayLineHeight: 1.08,
      displayCase: "none",
      bodyFamily: "Inter",
      bodyWeight: 400,
      bodyLineHeight: 1.5,
      monoFamily: "Inter",
      monoTracking: 0.06,
      scale: { hero: 124, h1: 84, h2: 56, body: 32, label: 22, caption: 18 },
    },
    surface: {
      radiusSm: 10,
      radiusMd: 20,
      radiusLg: 36,
      radiusPill: 999,
      borderWidth: 1,
      shadow: "0 18px 48px rgba(59, 42, 47, 0.14)",
      accentRuleWidth: 2,
    },
    motion: {
      enterSpring: { mass: 1, stiffness: 90, damping: 18 },
      exitEasing: [0.32, 0, 0.67, 0],
      exitDurationRatio: 0.7,
      staggerFrames: 6,
      titleHoldMinFrames: 60,
      cutStyle: "dissolve",
    },
    background: { kind: "gradient", params: { from: "#fbf1ea", to: "#f1dbe4", angle: 160, bloom: 0.35 } },
    caption: {
      mode: "reveal",
      cardBg: "#fffaf6",
      cardBorder: "#e3cabd",
      cardShadow: "0 12px 32px rgba(59, 42, 47, 0.16)",
      cardRadius: 28,
      fontFamily: "Newsreader",
      fontWeight: 400,
      uppercase: false,
      tracking: 0,
      upcomingColor: "#7d6871",
      activeColor: "#ba4d69",
      activeInk: "#3b2a2f",
      activeBg: "#f4e2d8",
      activeUnderlineColor: "",
      spokenColor: "#3b2a2f",
    },
  },
  "neobrutal-zine": {
    id: "neobrutal-zine",
    name: "Neobrutal Zine",
    register: "brutal",
    palette: {
      ground: "#ffe14a",
      groundAlt: "#ffd21f",
      surface: "#ffffff",
      surfaceAlt: "#a8e6ff",
      ink: "#0a0a0a",
      inkMuted: "#3d3d3d",
      border: "#0a0a0a",
      accent: "#ff3b21",
      accentInk: "#0a0a0a",
      status: { positive: "#00b86b", negative: "#ff3b21", warning: "#ff9f1a", info: "#3b6bff" },
      series: ["#ff3b21", "#3b6bff", "#00b86b", "#ff9f1a", "#c44dff", "#0a0a0a", "#ff6fb5", "#00c2d1"],
    },
    typography: {
      displayFamily: "Space Grotesk",
      displayWeight: 700,
      displayTracking: -0.02,
      displayLineHeight: 0.96,
      displayCase: "uppercase",
      bodyFamily: "Space Grotesk",
      bodyWeight: 500,
      bodyLineHeight: 1.3,
      monoFamily: "Space Grotesk",
      monoTracking: 0.02,
      scale: { hero: 156, h1: 100, h2: 62, body: 34, label: 24, caption: 18 },
    },
    surface: { radiusSm: 0, radiusMd: 6, radiusLg: 10, radiusPill: 999, borderWidth: 4, shadow: "8px 8px 0 #0a0a0a", accentRuleWidth: 10 },
    motion: {
      enterSpring: { mass: 1, stiffness: 420, damping: 24 },
      exitEasing: [1, 0, 1, 1],
      exitDurationRatio: 0.3,
      staggerFrames: 2,
      titleHoldMinFrames: 36,
      cutStyle: "hard-cut",
    },
    background: { kind: "solid", params: { stickers: 0 } },
    caption: {
      mode: "pill",
      cardBg: "#ffffff",
      cardBorder: "#0a0a0a",
      cardShadow: "6px 6px 0 #0a0a0a",
      cardRadius: 6,
      fontFamily: "Space Grotesk",
      fontWeight: 700,
      uppercase: true,
      tracking: 0,
      upcomingColor: "#6b6b6b",
      activeColor: "#db331c",
      activeInk: "#0a0a0a",
      activeBg: "#ff3b21",
      activeUnderlineColor: "",
      spokenColor: "#0a0a0a",
    },
  },
  "broadside-poster": {
    id: "broadside-poster",
    name: "Broadside Poster",
    register: "poster",
    palette: {
      ground: "#ece3cf",
      groundAlt: "#e0d4ba",
      surface: "#f5eedd",
      surfaceAlt: "#d8c9a8",
      ink: "#141210",
      inkMuted: "#5c5447",
      border: "#141210",
      accent: "#d1241a",
      accentInk: "#f5eedd",
      status: { positive: "#2f6b45", negative: "#d1241a", warning: "#d98e04", info: "#24476b" },
      series: ["#d1241a", "#141210", "#24476b", "#d98e04", "#2f6b45", "#8a3b2a", "#6b6355", "#b5651d"],
    },
    typography: {
      displayFamily: "Oswald",
      displayWeight: 700,
      displayTracking: 0.01,
      displayLineHeight: 0.92,
      displayCase: "uppercase",
      bodyFamily: "Newsreader",
      bodyWeight: 400,
      bodyLineHeight: 1.38,
      monoFamily: "Oswald",
      monoTracking: 0.12,
      scale: { hero: 200, h1: 128, h2: 72, body: 34, label: 24, caption: 18 },
    },
    surface: { radiusSm: 0, radiusMd: 0, radiusLg: 0, radiusPill: 0, borderWidth: 6, shadow: "none", accentRuleWidth: 14 },
    motion: {
      enterSpring: { mass: 1, stiffness: 340, damping: 30 },
      exitEasing: [0.55, 0, 1, 0.45],
      exitDurationRatio: 0.35,
      staggerFrames: 4,
      titleHoldMinFrames: 40,
      cutStyle: "hard-cut",
    },
    background: { kind: "paper", params: { grain: 0.06, inkBleed: 0.2 } },
    caption: {
      mode: "word",
      cardBg: "#141210",
      cardBorder: "#141210",
      cardShadow: "none",
      cardRadius: 0,
      fontFamily: "Oswald",
      fontWeight: 700,
      uppercase: true,
      tracking: 0.02,
      upcomingColor: "#8a8170",
      activeColor: "#f5eedd",
      activeInk: "#f5eedd",
      activeBg: "#d1241a",
      activeUnderlineColor: "",
      spokenColor: "#f5eedd",
    },
  },
  "signal-magazine": {
    id: "signal-magazine",
    name: "Signal Magazine",
    register: "magazine",
    palette: {
      ground: "#121110",
      groundAlt: "#1c1a18",
      surface: "#1f1d1a",
      surfaceAlt: "#2b2824",
      ink: "#f2ece2",
      inkMuted: "#a39b8e",
      border: "#3a3631",
      accent: "#ff5b1f",
      accentInk: "#121110",
      status: { positive: "#7ccf8a", negative: "#ff5b1f", warning: "#f2c14e", info: "#8fb8de" },
      series: ["#ff5b1f", "#f2c14e", "#8fb8de", "#7ccf8a", "#d98fd0", "#f2ece2", "#c9845b", "#6fa3a0"],
    },
    typography: {
      displayFamily: "Newsreader",
      displayWeight: 600,
      displayTracking: -0.025,
      displayLineHeight: 1.0,
      displayCase: "none",
      bodyFamily: "Inter",
      bodyWeight: 400,
      bodyLineHeight: 1.45,
      monoFamily: "Inter",
      monoTracking: 0.14,
      scale: { hero: 140, h1: 92, h2: 58, body: 32, label: 20, caption: 18 },
    },
    surface: {
      radiusSm: 2,
      radiusMd: 6,
      radiusLg: 12,
      radiusPill: 999,
      borderWidth: 1,
      shadow: "0 24px 60px rgba(0, 0, 0, 0.45)",
      accentRuleWidth: 4,
    },
    motion: {
      enterSpring: { mass: 1, stiffness: 160, damping: 26 },
      exitEasing: [0.5, 0, 0.75, 0],
      exitDurationRatio: 0.5,
      staggerFrames: 4,
      titleHoldMinFrames: 48,
      cutStyle: "match-cut",
    },
    background: { kind: "grain", params: { amount: 0.05, glow: "#ff5b1f", glowOpacity: 0.08 } },
    caption: {
      mode: "karaoke",
      cardBg: "#1f1d1a",
      cardBorder: "#3a3631",
      cardShadow: "0 12px 40px rgba(0, 0, 0, 0.5)",
      cardRadius: 8,
      fontFamily: "Inter",
      fontWeight: 600,
      uppercase: false,
      tracking: -0.01,
      upcomingColor: "#a39b8e",
      activeColor: "#ff5b1f",
      activeInk: "#121110",
      activeBg: "#ff5b1f",
      activeUnderlineColor: "",
      spokenColor: "#f2ece2",
    },
  },
  "swiss-precision": {
    id: "swiss-precision",
    name: "Swiss Precision",
    register: "swiss",
    palette: {
      ground: "#ffffff",
      groundAlt: "#f2f2f0",
      surface: "#ffffff",
      surfaceAlt: "#e8e8e5",
      ink: "#111111",
      inkMuted: "#6e6e6e",
      border: "#111111",
      accent: "#e2001a",
      accentInk: "#ffffff",
      status: { positive: "#00875a", negative: "#e2001a", warning: "#f5a300", info: "#0057b8" },
      series: ["#e2001a", "#111111", "#0057b8", "#f5a300", "#00875a", "#8c8c8c", "#7a1f8c", "#00a3c4"],
    },
    typography: {
      displayFamily: "Inter",
      displayWeight: 700,
      displayTracking: -0.035,
      displayLineHeight: 0.98,
      displayCase: "none",
      bodyFamily: "Inter",
      bodyWeight: 400,
      bodyLineHeight: 1.4,
      monoFamily: "JetBrains Mono",
      monoTracking: 0.02,
      scale: { hero: 144, h1: 96, h2: 56, body: 32, label: 20, caption: 16 },
    },
    surface: { radiusSm: 0, radiusMd: 0, radiusLg: 0, radiusPill: 0, borderWidth: 2, shadow: "none", accentRuleWidth: 8 },
    motion: {
      enterSpring: { mass: 1, stiffness: 300, damping: 34 },
      exitEasing: [0.65, 0, 0.35, 1],
      exitDurationRatio: 0.5,
      staggerFrames: 3,
      titleHoldMinFrames: 45,
      cutStyle: "wipe",
    },
    background: { kind: "grid", params: { columns: 12, gutter: 24, opacity: 0.06 } },
    caption: {
      mode: "page",
      cardBg: "#ffffff",
      cardBorder: "#111111",
      cardShadow: "none",
      cardRadius: 0,
      fontFamily: "Inter",
      fontWeight: 700,
      uppercase: false,
      tracking: -0.02,
      upcomingColor: "#6e6e6e",
      activeColor: "#e2001a",
      activeInk: "#ffffff",
      activeBg: "#e2001a",
      activeUnderlineColor: "#e2001a",
      spokenColor: "#111111",
    },
  },
  "drafting-vellum": {
    id: "drafting-vellum",
    name: "Drafting Vellum",
    register: "technical",
    palette: {
      ground: "#e9eeea",
      groundAlt: "#dde4df",
      surface: "#f4f7f4",
      surfaceAlt: "#cfdad6",
      ink: "#1f3a52",
      inkMuted: "#576c7d",
      border: "#8ea3b1",
      accent: "#b45224",
      accentInk: "#f4f7f4",
      status: { positive: "#3e7d5a", negative: "#c2412d", warning: "#d9982b", info: "#2c6a9a" },
      series: ["#2c6a9a", "#d9632b", "#3e7d5a", "#d9982b", "#7d5a9a", "#1f3a52", "#5aa0a8", "#a8735a"],
    },
    typography: {
      displayFamily: "Space Grotesk",
      displayWeight: 500,
      displayTracking: -0.01,
      displayLineHeight: 1.06,
      displayCase: "none",
      bodyFamily: "Inter",
      bodyWeight: 400,
      bodyLineHeight: 1.45,
      monoFamily: "JetBrains Mono",
      monoTracking: 0.1,
      scale: { hero: 120, h1: 80, h2: 52, body: 30, label: 20, caption: 16 },
    },
    surface: { radiusSm: 2, radiusMd: 4, radiusLg: 8, radiusPill: 999, borderWidth: 1, shadow: "none", accentRuleWidth: 2 },
    motion: {
      enterSpring: { mass: 1, stiffness: 140, damping: 28 },
      exitEasing: [0.45, 0, 0.55, 1],
      exitDurationRatio: 0.55,
      staggerFrames: 4,
      titleHoldMinFrames: 50,
      cutStyle: "wipe",
    },
    background: { kind: "grid", params: { minor: 24, major: 120, color: "#8ea3b1", opacity: 0.18 } },
    caption: {
      mode: "highlight",
      cardBg: "#f4f7f4",
      cardBorder: "#8ea3b1",
      cardShadow: "none",
      cardRadius: 4,
      fontFamily: "Space Grotesk",
      fontWeight: 500,
      uppercase: false,
      tracking: 0,
      upcomingColor: "#576c7d",
      activeColor: "#b45224",
      activeInk: "#f4f7f4",
      activeBg: "#b45224",
      activeUnderlineColor: "",
      spokenColor: "#1f3a52",
    },
  },
  "kinetic-broadcast": {
    id: "kinetic-broadcast",
    name: "Kinetic Broadcast",
    register: "broadcast",
    palette: {
      ground: "#0d0d0f",
      groundAlt: "#17171b",
      surface: "#1b1b20",
      surfaceAlt: "#26262d",
      ink: "#ffffff",
      inkMuted: "#a5a5b2",
      border: "#33333c",
      accent: "#c8ff2e",
      accentInk: "#0d0d0f",
      status: { positive: "#c8ff2e", negative: "#ff2e6e", warning: "#ffb800", info: "#2ee6ff" },
      series: ["#c8ff2e", "#ff2e6e", "#2ee6ff", "#ffb800", "#a46bff", "#ffffff", "#ff8a2e", "#2eff9a"],
    },
    typography: {
      displayFamily: "Oswald",
      displayWeight: 700,
      displayTracking: 0,
      displayLineHeight: 0.94,
      displayCase: "uppercase",
      bodyFamily: "Inter",
      bodyWeight: 600,
      bodyLineHeight: 1.3,
      monoFamily: "JetBrains Mono",
      monoTracking: 0.12,
      scale: { hero: 176, h1: 112, h2: 68, body: 34, label: 24, caption: 18 },
    },
    surface: { radiusSm: 2, radiusMd: 4, radiusLg: 8, radiusPill: 999, borderWidth: 0, shadow: "0 0 0 transparent", accentRuleWidth: 12 },
    motion: {
      enterSpring: { mass: 0.8, stiffness: 380, damping: 26 },
      exitEasing: [0.8, 0, 0.9, 0.3],
      exitDurationRatio: 0.3,
      staggerFrames: 2,
      titleHoldMinFrames: 30,
      cutStyle: "whip",
    },
    background: { kind: "scanlines", params: { spacing: 4, opacity: 0.06, sweep: "#c8ff2e" } },
    caption: {
      mode: "pop",
      cardBg: "#0d0d0f",
      cardBorder: "#c8ff2e",
      cardShadow: "none",
      cardRadius: 4,
      fontFamily: "Oswald",
      fontWeight: 700,
      uppercase: true,
      tracking: 0.01,
      upcomingColor: "#858594",
      activeColor: "#c8ff2e",
      activeInk: "#0d0d0f",
      activeBg: "#c8ff2e",
      activeUnderlineColor: "",
      spokenColor: "#ffffff",
    },
  },
  "tactile-candy": {
    id: "tactile-candy",
    name: "Tactile Candy",
    register: "playful",
    palette: {
      ground: "#f2e8ff",
      groundAlt: "#e6d6ff",
      surface: "#fffaff",
      surfaceAlt: "#d6f5ea",
      ink: "#2d1b4e",
      inkMuted: "#71628e",
      border: "#d2bdf2",
      accent: "#ff5fa2",
      accentInk: "#2d1b4e",
      status: { positive: "#24b386", negative: "#ff4d6d", warning: "#ffab2e", info: "#6a7dff" },
      series: ["#ff5fa2", "#6a7dff", "#24b386", "#ffab2e", "#a45fff", "#2dc4e0", "#ff8a5f", "#2d1b4e"],
    },
    typography: {
      displayFamily: "Space Grotesk",
      displayWeight: 700,
      displayTracking: -0.02,
      displayLineHeight: 1.0,
      displayCase: "none",
      bodyFamily: "Space Grotesk",
      bodyWeight: 500,
      bodyLineHeight: 1.4,
      monoFamily: "Space Grotesk",
      monoTracking: 0.04,
      scale: { hero: 136, h1: 92, h2: 60, body: 34, label: 22, caption: 18 },
    },
    surface: {
      radiusSm: 14,
      radiusMd: 26,
      radiusLg: 44,
      radiusPill: 999,
      borderWidth: 3,
      shadow: "0 10px 0 #d2bdf2",
      accentRuleWidth: 8,
    },
    motion: {
      enterSpring: { mass: 1, stiffness: 220, damping: 12 },
      exitEasing: [0.36, 0, 0.66, -0.56],
      exitDurationRatio: 0.45,
      staggerFrames: 3,
      titleHoldMinFrames: 40,
      cutStyle: "slide",
    },
    background: { kind: "gradient", params: { from: "#f2e8ff", to: "#d6f5ea", angle: 135, blobs: 3 } },
    caption: {
      mode: "pill",
      cardBg: "#fffaff",
      cardBorder: "#d2bdf2",
      cardShadow: "0 6px 0 #d2bdf2",
      cardRadius: 999,
      fontFamily: "Space Grotesk",
      fontWeight: 700,
      uppercase: false,
      tracking: 0,
      upcomingColor: "#71628e",
      activeColor: "#bf477a",
      activeInk: "#2d1b4e",
      activeBg: "#ff5fa2",
      activeUnderlineColor: "",
      spokenColor: "#2d1b4e",
    },
  },
};

export const ThemeContext = context<StylePreset | null>(null);
const HEX = /^#[0-9a-fA-F]{6}$/;
const PRESET_KEYS: readonly (keyof StylePreset)[] = ["id", "name", "register", "palette", "typography", "surface", "motion", "background", "caption"];
const OBJECT_KEYS: readonly (keyof StylePreset)[] = ["palette", "typography", "surface", "motion", "background", "caption"];
const CAPTION_COLORS: readonly (keyof StyleCaption)[] = ["cardBg", "upcomingColor", "activeColor", "activeBg", "activeInk", "spokenColor"];
const PALETTE_COLORS: readonly (keyof Omit<StylePalette, "status" | "series">)[] = [
  "ground",
  "groundAlt",
  "surface",
  "surfaceAlt",
  "ink",
  "inkMuted",
  "border",
  "accent",
  "accentInk",
];
const STATUS_COLORS: readonly (keyof StyleStatus)[] = ["positive", "negative", "warning", "info"];

export function useTheme(): StylePreset {
  return ThemeContext() ?? stylePresets[DEFAULT_STYLE_ID];
}

export function ambientStyle(): StylePreset | null {
  return ThemeContext();
}

export function isStylePreset(value: unknown): value is StylePreset {
  return typeof value === "object" && value !== null && "palette" in value && "typography" in value;
}

export function resolveStyle(idOrPreset: StyleId | StylePreset): StylePreset {
  if (typeof idOrPreset === "string") {
    const preset = Object.hasOwn(stylePresets, idOrPreset) ? (stylePresets as Record<string, StylePreset>)[idOrPreset] : undefined;
    if (preset === undefined) {
      throw new Error(`resolveStyle: "${idOrPreset}" is not a style; use one of ${STYLE_IDS.join(", ")}`);
    }
    return preset;
  }
  if (typeof idOrPreset !== "object" || idOrPreset === null || Array.isArray(idOrPreset)) {
    throw new Error(`resolveStyle: takes a style id or a style preset object, got ${JSON.stringify(idOrPreset)}`);
  }
  for (const key of PRESET_KEYS) {
    const value: unknown = idOrPreset[key];
    const missing = OBJECT_KEYS.includes(key) ? typeof value !== "object" || value === null || Array.isArray(value) : value === undefined;
    if (missing) throw new Error(`resolveStyle: the preset "${String(idOrPreset.id)}" has no ${key}`);
  }
  const where = `resolveStyle: preset "${idOrPreset.id}"`;
  for (const key of PALETTE_COLORS) hexOf(where, `palette.${key}`, idOrPreset.palette[key]);
  for (const key of STATUS_COLORS) hexOf(where, `palette.status.${key}`, idOrPreset.palette.status?.[key]);
  const series = idOrPreset.palette.series;
  if (!Array.isArray(series) || series.length === 0) throw new Error(`${where}: palette.series must list at least one #rrggbb color`);
  series.forEach((color, index) => hexOf(where, `palette.series[${index}]`, color));
  for (const key of CAPTION_COLORS) hexOf(where, `caption.${key}`, idOrPreset.caption[key]);
  return idOrPreset;
}

export function styleSchema(options: { default?: StyleId; description?: string } = {}): SchemaType<StyleId> {
  return Schema.enum(STYLE_IDS, {
    default: options.default ?? DEFAULT_STYLE_ID,
    description: options.description ?? "Art style: palette, type, surfaces, motion and captions",
  });
}

export function toBlockTheme(style: StyleId | StylePreset): BlockTheme {
  const preset = resolveStyle(style);
  return {
    accent: preset.palette.accent,
    foreground: preset.palette.ink,
    background: preset.palette.surface,
    fontFamily: preset.typography.displayFamily,
  };
}

export function toChartTheme(style: StyleId | StylePreset): Required<CustomChartPalette> {
  const { palette, typography } = resolveStyle(style);
  return {
    mode: luminance(palette.ground) > 0.5 ? "light" : "dark",
    primary: palette.ink,
    secondary: palette.inkMuted,
    grid: mixHex(palette.border, palette.ground, 0.6),
    axis: palette.border,
    surface: palette.ground,
    neutral: palette.surfaceAlt,
    categorical: palette.series,
    negative: palette.status.negative,
    positive: palette.status.positive,
    fontFamily: typography.bodyFamily,
  };
}

export function toGeoTheme(style: StyleId | StylePreset): GeoTheme {
  const { palette } = resolveStyle(style);
  return {
    ink: palette.ink,
    muted: palette.inkMuted,
    surface: palette.surface,
    line: palette.border,
    accents: palette.series,
    ocean: palette.groundAlt,
    land: mixHex(palette.surfaceAlt, palette.ink, 0.32),
    border: palette.ground,
    graticule: mixHex(palette.border, palette.groundAlt, 0.5),
    glow: palette.accent,
    ramp: [0, 0.25, 0.5, 0.75, 1].map((t) => mixHex(palette.surfaceAlt, palette.accent, t)),
  };
}

export function toCaptionTheme(style: StyleId | StylePreset): CaptionTheme {
  const preset = resolveStyle(style);
  return { ...preset.caption, fontSize: preset.typography.scale.h2 };
}

function hexOf(where: string, field: string, value: unknown): string {
  if (typeof value !== "string" || !HEX.test(value)) {
    throw new Error(`${where}: ${field} must be a #rrggbb color, got ${JSON.stringify(value)}`);
  }
  return value;
}

function channels(hex: string): [number, number, number] {
  return [parseInt(hex.slice(1, 3), 16), parseInt(hex.slice(3, 5), 16), parseInt(hex.slice(5, 7), 16)];
}

function luminance(hex: string): number {
  const [red, green, blue] = channels(hex);
  return (0.2126 * red + 0.7152 * green + 0.0722 * blue) / 255;
}

export function contrastRatio(a: string, b: string): number {
  const [light, dark] = [relativeLuminance(hexOf("contrastRatio", "a", a)), relativeLuminance(hexOf("contrastRatio", "b", b))].sort((x, y) => y - x);
  return (light + 0.05) / (dark + 0.05);
}

export function readableInk(background: string, style: StyleId | StylePreset): string {
  const { ink, ground, surface, accentInk } = resolveStyle(style).palette;
  const best = (colors: string[]) => colors.reduce((a, b) => (contrastRatio(b, background) > contrastRatio(a, background) ? b : a));
  const own = best([ink, ground, surface, accentInk]);
  return contrastRatio(own, background) >= 4.5 ? own : best(["#000000", "#ffffff"]);
}

function relativeLuminance(hex: string): number {
  const [red, green, blue] = channels(hex).map((value) => {
    const channel = value / 255;
    return channel <= 0.03928 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

function mixHex(from: string, to: string, t: number): string {
  const a = channels(from);
  const b = channels(to);
  return "#" + a.map((value, index) => Math.round(value + (b[index] - value) * t).toString(16).padStart(2, "0")).join("");
}
