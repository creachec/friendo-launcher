import type { ThemePreset } from "../types";
import type { SoundPack } from "../audio/soundEngine";
import { isTranslationKey, t } from "../i18n";
import { BUILTIN_THEME_PRESETS, hexToRgba } from "./presets";

// ============================================================================
// Theme engine v2 (ADR-0005). A theme changes the whole launcher, not only
// colours: layout, tile shape, fonts, surfaces, focus style, background,
// sounds, icons, motion and boot. Colour palettes are *variants* inside a
// theme; the 18 old colour presets became variants of Cristal (light ones)
// and Palco (dark ones).
// ============================================================================

export type LayoutKind = "grade-dock" | "barra-cruzada" | "bolhas" | "capas" | "orbita" | "lumen" | "nuke" | "mesa";
export const LAYOUTS: LayoutKind[] = ["grade-dock", "barra-cruzada", "bolhas", "capas", "orbita", "lumen", "nuke", "mesa"];
export type TileShape = "square" | "portrait" | "landscape";
export type FocusStyle = "ring" | "glow" | "underline";
export type SurfaceKind = "glass" | "solid";
export type BackgroundKind = "streaks" | "silk" | "wave" | "crt" | "video" | "wallpaper" | "nuke";
export type MotionKind = "spring" | "fade";
export type IconStyle = "rounded" | "line";

export interface ThemePalette {
  id: string;
  name: string;
  isLight: boolean;
  bg: string;
  bgDeep: string;
  surface: string;
  surfaceStrong: string;
  border: string;
  text: string;
  textDim: string;
  accent: string;
  accentText: string;
  focus: string;
  glow: string;
  /** Background art colours (light streaks / silk waves). */
  artA: string;
  artB: string;
  artC: string;
  particle: string;
  /** Looping background video (`background.kind = "video"`), under /themes/. */
  video?: string;
}

export interface ThemeManifest {
  id: string;
  name: string;
  description: string;
  layout: LayoutKind;
  tiles: TileShape;
  palettes: ThemePalette[];
  defaultPalette: string;
  typography: {
    display: string;
    body: string;
    label: string;
    displayWeight: number;
    displayStyle: "normal" | "italic";
    labelCase: "uppercase" | "none";
    labelTracking: string;
  };
  shape: {
    radiusTile: string;
    radiusPanel: string;
    radiusPill: string;
    surface: SurfaceKind;
    blur: string;
    shadow: string;
  };
  focusStyle: FocusStyle;
  background: { kind: BackgroundKind; heroArt: boolean };
  sounds: SoundPack;
  icons: IconStyle;
  motion: MotionKind;
  boot: "bubble" | "curtain";
}

// ----------------------------------------------------------------------------
// Palettes
// ----------------------------------------------------------------------------
const CRISTAL_BASE: ThemePalette = {
  id: "cristal",
  name: "Cristal",
  isLight: true,
  bg: "#dfe9f5",
  bgDeep: "#c6d9ee",
  surface: "rgba(255, 255, 255, 0.72)",
  surfaceStrong: "rgba(255, 255, 255, 0.94)",
  border: "rgba(16, 33, 58, 0.16)",
  text: "#10213a",
  textDim: "#334663",
  accent: "#0a7cc9",
  accentText: "#ffffff",
  focus: "#0a7cc9",
  glow: "rgba(10, 124, 201, 0.36)",
  artA: "#7ec6f5",
  artB: "#b5dfff",
  artC: "#f4f9ff",
  particle: "#6ab9eb",
};

const PALCO_BASE: ThemePalette = {
  id: "palco",
  name: "Carmim",
  isLight: false,
  bg: "#0a0b0e",
  bgDeep: "#050608",
  surface: "rgba(16, 17, 21, 0.72)",
  surfaceStrong: "rgba(25, 27, 32, 0.95)",
  border: "rgba(243, 230, 209, 0.12)",
  text: "#f3e6d1",
  textDim: "#aeb3a2",
  accent: "#d8304b",
  accentText: "#ffffff",
  focus: "#f3e6d1",
  glow: "rgba(216, 48, 75, 0.55)",
  artA: "#5c0d1a",
  artB: "#d8304b",
  artC: "#f3e6d1",
  particle: "#f3e6d1",
};

/** Turns one of the 18 legacy colour presets into a variant of Cristal / Palco. */
export function paletteFromLegacy(p: ThemePreset): ThemePalette {
  if (p.isLight) {
    return {
      ...CRISTAL_BASE,
      id: p.id,
      name: p.name,
      bg: p.bgBase,
      bgDeep: p.bgCard,
      text: "#10213a",
      textDim: "#43546f",
      accent: p.accent,
      focus: p.accent,
      glow: hexToRgba(p.accent, 0.36),
      artA: p.waveColorA,
      artB: p.waveColorB,
      artC: p.waveColorC,
      particle: p.particleColor,
    };
  }
  return {
    ...PALCO_BASE,
    id: p.id,
    name: p.name,
    bg: p.bgBase,
    bgDeep: p.bgPanel,
    surface: hexToRgba(p.bgPanel, 0.72),
    surfaceStrong: hexToRgba(p.bgCard, 0.95),
    border: hexToRgba(p.cream, 0.12),
    text: p.cream,
    textDim: p.sage,
    accent: p.accent,
    focus: p.cream,
    glow: hexToRgba(p.accent, 0.55),
    artA: p.waveColorA,
    artB: p.waveColorB,
    artC: p.waveColorC,
    particle: p.particleColor,
  };
}

const LEGACY_DEFAULT_ID = "friendo_sala_palco";
const legacyLight = BUILTIN_THEME_PRESETS.filter((p) => p.isLight).map(paletteFromLegacy);
const legacyDark = BUILTIN_THEME_PRESETS.filter((p) => !p.isLight && p.id !== LEGACY_DEFAULT_ID).map(
  paletteFromLegacy,
);

// ----------------------------------------------------------------------------
// Factory themes
// ----------------------------------------------------------------------------
export const CRISTAL: ThemeManifest = {
  id: "cristal",
  name: "Cristal",
  description: "Claro, vidro desfocado e faixas de luz. Capas quadradas e dock flutuante.",
  layout: "grade-dock",
  tiles: "square",
  palettes: [CRISTAL_BASE, ...legacyLight],
  defaultPalette: "cristal",
  typography: {
    display: '"Sora", "Segoe UI Variable Display", "Segoe UI", sans-serif',
    body: '"Sora", "Segoe UI Variable Text", "Segoe UI", sans-serif',
    label: '"Sora", "Segoe UI Variable Text", "Segoe UI", sans-serif',
    displayWeight: 700,
    displayStyle: "normal",
    labelCase: "none",
    labelTracking: "0.01em",
  },
  shape: {
    radiusTile: "1.75rem",
    radiusPanel: "2rem",
    radiusPill: "999px",
    surface: "glass",
    blur: "1.75rem",
    shadow: "0 1.25rem 3rem rgba(40, 80, 130, 0.18)",
  },
  focusStyle: "ring",
  background: { kind: "streaks", heroArt: false },
  sounds: "bubble",
  icons: "rounded",
  motion: "spring",
  boot: "bubble",
};

export const PALCO: ThemeManifest = {
  id: "palco",
  name: "Palco",
  description: "Escuro, identidade Friendo Voice. Arte do jogo em tela cheia e capas em pé.",
  layout: "grade-dock",
  tiles: "portrait",
  palettes: [PALCO_BASE, ...legacyDark],
  defaultPalette: "palco",
  typography: {
    display: '"Newsreader", Georgia, serif',
    body: '"Segoe UI Variable Text", "Segoe UI", sans-serif',
    label: '"Antonio", "Bahnschrift", "Segoe UI", sans-serif',
    displayWeight: 500,
    displayStyle: "normal",
    labelCase: "uppercase",
    labelTracking: "0.12em",
  },
  shape: {
    radiusTile: "0.75rem",
    radiusPanel: "1rem",
    radiusPill: "0.75rem",
    surface: "solid",
    blur: "0.75rem",
    shadow: "0 1.5rem 3.5rem rgba(0, 0, 0, 0.55)",
  },
  focusStyle: "glow",
  background: { kind: "silk", heroArt: true },
  sounds: "velvet",
  icons: "line",
  motion: "fade",
  boot: "curtain",
};

// Onda: the cross bar over a slow wave of light. Dark, with seasonal colours.
const ONDA_BASE: ThemePalette = {
  id: "onda",
  name: "Azul",
  isLight: false,
  bg: "#04122b",
  bgDeep: "#020a19",
  surface: "rgba(10, 30, 66, 0.55)",
  surfaceStrong: "rgba(12, 34, 74, 0.92)",
  border: "rgba(190, 220, 255, 0.16)",
  text: "#f2f7ff",
  textDim: "#a9bedc",
  accent: "#5fb4ff",
  accentText: "#04122b",
  focus: "#ffffff",
  glow: "rgba(130, 200, 255, 0.55)",
  artA: "#0b3a86",
  artB: "#4aa3ff",
  artC: "#e6f3ff",
  particle: "#cfe7ff",
};

// ----------------------------------------------------------------------------
// Curated gradient wave palettes (rendered natively by the WebGL wave shader).
// ----------------------------------------------------------------------------
const hex2 = (n: number) => Math.max(0, Math.min(255, Math.round(n))).toString(16).padStart(2, "0");
const rgbHex = (c: [number, number, number]) => `#${hex2(c[0])}${hex2(c[1])}${hex2(c[2])}`;
const rgba = (c: [number, number, number], a: number) => `rgba(${c[0]}, ${c[1]}, ${c[2]}, ${a})`;
const shade = (c: [number, number, number], k: number): [number, number, number] => [c[0] * k, c[1] * k, c[2] * k];

/** A curated palette over the WebGL wave shader: light palettes get dark text, others white text. */
export function wavePalette(
  id: string,
  name: string,
  top: [number, number, number],
  bottom: [number, number, number],
  light: boolean,
): ThemePalette {
  const deep = shade(top, 0.55);
  return {
    id,
    name,
    isLight: light,
    bg: rgbHex(top),
    bgDeep: rgbHex(deep),
    surface: light ? "rgba(255, 255, 255, 0.42)" : "rgba(0, 0, 0, 0.26)",
    surfaceStrong: light ? "rgba(255, 255, 255, 0.86)" : rgba(shade(top, 0.25), 0.92),
    border: light ? "rgba(255, 255, 255, 0.75)" : "rgba(255, 255, 255, 0.22)",
    text: light ? "#14202e" : "#ffffff",
    textDim: light ? "#3d4b5c" : "rgba(255, 255, 255, 0.78)",
    accent: light ? rgbHex(shade(top, 0.55)) : "#ffffff",
    accentText: light ? "#ffffff" : rgbHex(shade(top, 0.35)),
    focus: light ? rgbHex(shade(top, 0.45)) : "#ffffff",
    glow: light ? rgba(shade(top, 0.6), 0.45) : "rgba(255, 255, 255, 0.55)",
    artA: rgbHex(deep),
    artB: rgbHex(top),
    artC: rgbHex(bottom),
    particle: "#ffffff",
  };
}

const XMB_WAVE_PALETTES: ThemePalette[] = [
  wavePalette("xmb-oceano", "Oceano", [19, 159, 230], [95, 211, 245], false),
  wavePalette("xmb-ceu", "Céu", [100, 210, 237], [203, 242, 246], true),
  wavePalette("xmb-violeta", "Violeta", [168, 20, 250], [136, 82, 251], false),
  wavePalette("xmb-rubi", "Rubi", [233, 58, 65], [240, 131, 138], false),
  wavePalette("xmb-por-do-sol", "Pôr do sol", [240, 120, 40], [253, 194, 101], false),
  wavePalette("xmb-espaco", "Espaço", [37, 31, 56], [79, 73, 100], false),
  wavePalette("xmb-chiclete", "Chiclete", [238, 120, 165], [244, 176, 205], false),
  wavePalette("xmb-ouro", "Ouro", [244, 193, 51], [253, 221, 127], true),
  wavePalette("xmb-lima", "Lima", [129, 252, 138], [186, 253, 189], true),
  wavePalette("xmb-menta", "Menta", [150, 253, 208], [201, 253, 236], true),
  wavePalette("xmb-pastel", "Pastel", [245, 192, 216], [249, 224, 235], true),
  wavePalette("xmb-nebulosa", "Nebulosa", [162, 168, 239], [222, 215, 247], true),
  wavePalette("xmb-perola", "Pérola", [211, 224, 229], [244, 246, 247], true),
];

const ondaVariant = (id: string, name: string, c: Partial<ThemePalette>): ThemePalette => ({ ...ONDA_BASE, id, name, ...c });

export const ONDA: ThemeManifest = {
  id: "onda",
  name: "Onda",
  description: "Barra Cruzada: categorias na horizontal e jogos na vertical, sobre ondas animadas em WebGL (18 cores).",
  layout: "barra-cruzada",
  tiles: "square",
  palettes: [
    ...XMB_WAVE_PALETTES,
    ONDA_BASE,
    ondaVariant("onda-ametista", "Ametista", {
      bg: "#1a0b2e", bgDeep: "#0e0619", surface: "rgba(44, 20, 74, 0.55)", surfaceStrong: "rgba(50, 24, 82, 0.92)",
      accent: "#c58bff", accentText: "#1a0b2e", glow: "rgba(197, 139, 255, 0.5)", artA: "#4a1580", artB: "#b06bff", artC: "#f3e8ff", particle: "#ead6ff",
    }),
    ondaVariant("onda-esmeralda", "Esmeralda", {
      bg: "#03201a", bgDeep: "#01120e", surface: "rgba(8, 52, 42, 0.55)", surfaceStrong: "rgba(10, 58, 46, 0.92)",
      accent: "#4fe0b0", accentText: "#03201a", glow: "rgba(79, 224, 176, 0.45)", artA: "#0a5a45", artB: "#38c99a", artC: "#e3fff5", particle: "#c8f7e6",
    }),
    ondaVariant("onda-ocaso", "Ocaso", {
      bg: "#2a0f08", bgDeep: "#170703", surface: "rgba(70, 28, 14, 0.55)", surfaceStrong: "rgba(78, 32, 16, 0.92)",
      accent: "#ffad5c", accentText: "#2a0f08", glow: "rgba(255, 173, 92, 0.45)", artA: "#7a2a0c", artB: "#ff8a3d", artC: "#fff0e0", particle: "#ffe0c2",
    }),
    ondaVariant("onda-grafite", "Grafite", {
      bg: "#121418", bgDeep: "#08090b", surface: "rgba(34, 38, 46, 0.6)", surfaceStrong: "rgba(40, 44, 52, 0.94)",
      accent: "#d9dee8", accentText: "#121418", glow: "rgba(217, 222, 232, 0.35)", artA: "#2a2f3a", artB: "#8c96a8", artC: "#f4f6fa", particle: "#dfe4ee",
    }),
  ],
  defaultPalette: "xmb-oceano",
  typography: {
    display: '"Segoe UI Variable Display", "Segoe UI", sans-serif',
    body: '"Segoe UI Variable Text", "Segoe UI", sans-serif',
    label: '"Antonio", "Bahnschrift", "Segoe UI", sans-serif',
    displayWeight: 300,
    displayStyle: "normal",
    labelCase: "none",
    labelTracking: "0.02em",
  },
  shape: {
    radiusTile: "0.5rem",
    radiusPanel: "0.75rem",
    radiusPill: "0.5rem",
    surface: "glass",
    blur: "1.25rem",
    shadow: "0 1rem 2.5rem rgba(0, 0, 0, 0.45)",
  },
  focusStyle: "glow",
  background: { kind: "wave", heroArt: false },
  sounds: "classic",
  icons: "line",
  motion: "fade",
  boot: "curtain",
};

// Fliperama: arcade cabinet. CRT lines, hard corners, 8-bit sounds and a
// monospace face (no pixel font is bundled; Consolas ships with Windows).
const FLIPERAMA_BASE: ThemePalette = {
  id: "fliperama",
  name: "Neon",
  isLight: false,
  bg: "#0b0614",
  bgDeep: "#05020a",
  surface: "rgba(22, 10, 38, 0.86)",
  surfaceStrong: "rgba(30, 14, 52, 0.97)",
  border: "rgba(255, 60, 200, 0.35)",
  text: "#fdf4ff",
  textDim: "#c7a8e0",
  accent: "#ff3cc8",
  accentText: "#0b0614",
  focus: "#38f2ff",
  glow: "rgba(56, 242, 255, 0.55)",
  artA: "#2a0a4a",
  artB: "#ff3cc8",
  artC: "#38f2ff",
  particle: "#38f2ff",
};
const flipVariant = (id: string, name: string, c: Partial<ThemePalette>): ThemePalette => ({ ...FLIPERAMA_BASE, id, name, ...c });

export const FLIPERAMA: ThemeManifest = {
  id: "fliperama",
  name: "Fliperama",
  description: "Arcade: linhas de tubo CRT, cantos retos, letras de terminal e sons de 8 bits.",
  layout: "grade-dock",
  tiles: "portrait",
  palettes: [
    FLIPERAMA_BASE,
    flipVariant("fliperama-fosforo", "Fósforo", {
      bg: "#020a03", bgDeep: "#010501", surface: "rgba(6, 24, 8, 0.88)", surfaceStrong: "rgba(8, 32, 10, 0.97)", border: "rgba(80, 255, 120, 0.3)",
      text: "#d8ffd8", textDim: "#7fcf8a", accent: "#4dff6a", accentText: "#020a03", focus: "#d8ffd8", glow: "rgba(77, 255, 106, 0.5)",
      artA: "#06300c", artB: "#2fd14a", artC: "#b6ffbf", particle: "#7dff92",
    }),
    flipVariant("fliperama-ambar", "Âmbar", {
      bg: "#0d0700", bgDeep: "#060300", surface: "rgba(32, 18, 2, 0.88)", surfaceStrong: "rgba(40, 22, 2, 0.97)", border: "rgba(255, 176, 0, 0.32)",
      text: "#ffe9c2", textDim: "#d6a85c", accent: "#ffb000", accentText: "#0d0700", focus: "#ffe9c2", glow: "rgba(255, 176, 0, 0.5)",
      artA: "#3a2000", artB: "#ff9a00", artC: "#ffe1a0", particle: "#ffd27a",
    }),
  ],
  defaultPalette: "fliperama",
  typography: {
    display: 'Consolas, "Lucida Console", monospace',
    body: '"Segoe UI Variable Text", "Segoe UI", sans-serif',
    label: 'Consolas, "Lucida Console", monospace',
    displayWeight: 700,
    displayStyle: "normal",
    labelCase: "uppercase",
    labelTracking: "0.14em",
  },
  shape: {
    radiusTile: "0",
    radiusPanel: "0",
    radiusPill: "0",
    surface: "solid",
    blur: "0",
    shadow: "0.5rem 0.5rem 0 rgba(0, 0, 0, 0.6)",
  },
  focusStyle: "ring",
  background: { kind: "crt", heroArt: false },
  sounds: "chiptune",
  icons: "line",
  motion: "fade",
  boot: "curtain",
};


// Bolhas: the PS Vita home. Round bubbles in pages (LB/RB), page dots, Vita
// sounds, over the pastel Usagi video or the light sky wave.
export const BOLHAS: ThemeManifest = {
  id: "bolhas",
  name: "Bolhas",
  description: "Jogos em bolhas e páginas com LB/RB.",
  layout: "bolhas",
  tiles: "square",
  palettes: [
    wavePalette("bolhas-usagi", "Usagi", [228, 185, 214], [250, 231, 242], true),
    wavePalette("bolhas-ceu", "Céu", [100, 210, 237], [203, 242, 246], true),
    wavePalette("bolhas-menta", "Menta", [150, 253, 208], [201, 253, 236], true),
    wavePalette("bolhas-noite", "Noite", [37, 31, 56], [79, 73, 100], false),
  ],
  defaultPalette: "bolhas-usagi",
  typography: {
    display: '"Sora", "Segoe UI Variable Display", "Segoe UI", sans-serif',
    body: '"Sora", "Segoe UI Variable Text", "Segoe UI", sans-serif',
    label: '"Sora", "Segoe UI Variable Text", "Segoe UI", sans-serif',
    displayWeight: 600,
    displayStyle: "normal",
    labelCase: "none",
    labelTracking: "0",
  },
  shape: {
    radiusTile: "999px",
    radiusPanel: "1.5rem",
    radiusPill: "999px",
    surface: "glass",
    blur: "1.5rem",
    shadow: "0 0.75rem 2rem rgba(60, 30, 70, 0.22)",
  },
  focusStyle: "glow",
  background: { kind: "wave", heroArt: false },
  sounds: "vita",
  icons: "rounded",
  motion: "spring",
  boot: "bubble",
};

// Capas: the iiSU / handheld frontends look. Big portrait covers in a row, the
// focused one grows, a large dock at the bottom, over a dark grid video.
export const CAPAS: ThemeManifest = {
  id: "capas",
  name: "Capas",
  description: "Capas em destaque sobre uma grade animada.",
  layout: "capas",
  tiles: "portrait",
  palettes: [
    {
      ...wavePalette("capas-grade", "Grade", [12, 11, 20], [42, 41, 48], false),
      accent: "#7ee0ff",
      accentText: "#061018",
      focus: "#ffffff",
      glow: "rgba(126, 224, 255, 0.55)",
    },
    wavePalette("capas-oceano", "Oceano", [19, 159, 230], [95, 211, 245], false),
    wavePalette("capas-violeta", "Violeta", [168, 20, 250], [136, 82, 251], false),
    wavePalette("capas-espaco", "Espaço", [37, 31, 56], [79, 73, 100], false),
  ],
  defaultPalette: "capas-grade",
  typography: {
    display: '"Sora", "Segoe UI Variable Display", "Segoe UI", sans-serif',
    body: '"Segoe UI Variable Text", "Segoe UI", sans-serif',
    label: '"Sora", "Segoe UI Variable Text", "Segoe UI", sans-serif',
    displayWeight: 800,
    displayStyle: "normal",
    labelCase: "uppercase",
    labelTracking: "0.08em",
  },
  shape: {
    radiusTile: "1.1rem",
    radiusPanel: "1.25rem",
    radiusPill: "1rem",
    surface: "glass",
    blur: "1.25rem",
    shadow: "0 1.5rem 3rem rgba(0, 0, 0, 0.55)",
  },
  focusStyle: "ring",
  background: { kind: "wave", heroArt: true },
  sounds: "covers",
  icons: "rounded",
  motion: "spring",
  boot: "curtain",
};

const emerald: ThemePalette = {
  ...PALCO_BASE, id: "orbita-verde", name: "Esmeralda", bg: "#071611", bgDeep: "#030c09",
  surface: "rgba(10,28,22,.8)", surfaceStrong: "#183028", border: "#ffffff29",
  text: "#f6fff9", textDim: "#ccddd6", focus: "#37c63b", glow: "#37ec804a",
  accent: "#82f599", accentText: "#062214", artA: "#0e6649", artB: "#0e362d", artC: "#76eed4",
};
const ice: ThemePalette = {
  ...PALCO_BASE, id: "lumen-azul", name: "Polar", bg: "#070e20", bgDeep: "#040612",
  surface: "rgba(13,23,40,.74)", surfaceStrong: "#18263d", border: "#c1ddff33",
  text: "#f9fbff", textDim: "#d2dfef", focus: "#ffffff", glow: "#90c0ff63",
  accent: "#eff6ff", accentText: "#101934", artA: "#395f9b", artB: "#0c254a", artC: "#b9dbff",
};

const consoleType: ThemeManifest["typography"] = {
  display: '"Segoe UI Variable Display", "Segoe UI", sans-serif',
  body: '"Segoe UI Variable Text", "Segoe UI", sans-serif',
  label: '"Sora", sans-serif', displayWeight: 650, displayStyle: "normal",
  labelCase: "none", labelTracking: "0.01em",
};
export const ORBITA: ThemeManifest = {
  id: "orbita", name: "Órbita", description: "Xbox Series · Faixa de jogos na base e fundos em rotação.",
  tiles: "square", layout: "orbita", typography: consoleType,
  palettes: [emerald, { ...emerald, id: "orbita-gelo", name: "Glacial", accent: "#75e7ef", focus: "#b9f5ff" }],
  defaultPalette: emerald.id, sounds: "orbit", motion: "spring", icons: "rounded", boot: "curtain",
  shape: { radiusTile: "0.65rem", radiusPanel: "1rem", radiusPill: "0.7rem", surface: "solid", blur: "0px", shadow: "0 .8rem 2rem #0004" },
  focusStyle: "ring", background: { kind: "wallpaper", heroArt: true },
};
export const LUMEN: ThemeManifest = {
  id: "lumen", name: "Lúmen", description: "PS5 · Jogos no topo, arte em tela cheia e atalhos de mídia.",
  tiles: "square", layout: "lumen", typography: { ...consoleType, displayWeight: 350 },
  palettes: [ice, { ...ice, id: "lumen-ouro", name: "Champanhe", accent: "#ffe5b6", focus: "#ffe5b6", glow: "#f6c37750" }],
  defaultPalette: ice.id, sounds: "lumen", motion: "fade", icons: "line", boot: "curtain",
  shape: { radiusTile: "1.4rem", radiusPanel: "1.5rem", radiusPill: "999px", surface: "glass", blur: "1rem", shadow: "0 1rem 2rem #02091655" },
  focusStyle: "glow", background: { kind: "wallpaper", heroArt: true },
};

// Nuke: a live 3D detonation over a reactor floor (src/theme/webgl/nuke). The
// scene reads bg and the three art colours; the interface keeps blur off,
// because blurring a moving picture costs more than drawing it.
type Hex = string;
function fission(id: string, name: string, [bg, deep, mid, hot]: [Hex, Hex, Hex, Hex], ui: Pick<ThemePalette, "accent" | "accentText" | "focus" | "text" | "textDim">): ThemePalette {
  return {
    id, name, isLight: false, bg, bgDeep: "#020202",
    surface: hexToRgba(bg, 0.68), surfaceStrong: hexToRgba(bg, 0.93), border: hexToRgba(hot, 0.2),
    glow: hexToRgba(mid, 0.55), artA: deep, artB: mid, artC: hot, particle: hot, ...ui,
  };
}
export const NUKE: ThemeManifest = {
  id: "nuke",
  name: "Nuke",
  description: "Explosão 3D ao vivo sobre um piso de reator. Desliga inteira quando o jogo abre.",
  layout: "nuke",
  tiles: "portrait",
  palettes: [
    fission("nuke-fissao", "Fissão", ["#0a0604", "#8a1c06", "#ff6a13", "#ffe2a8"],
      { accent: "#ff7a1a", accentText: "#160600", focus: "#ffd08a", text: "#fff4e6", textDim: "#dcc3ab" }),
    fission("nuke-cherenkov", "Cherenkov", ["#02060d", "#0a34a0", "#1e9bff", "#d8f4ff"],
      { accent: "#39b6ff", accentText: "#001221", focus: "#c9efff", text: "#f0f9ff", textDim: "#adc8de" }),
    fission("nuke-uranio", "Urânio", ["#030803", "#12621a", "#62e02a", "#efffc4"],
      { accent: "#9cf23c", accentText: "#0a1600", focus: "#e6ffa8", text: "#f6ffe9", textDim: "#bcd3ab" }),
    fission("nuke-fusao", "Fusão", ["#08030c", "#5a0a86", "#f03ab8", "#ffe0f4"],
      { accent: "#ff5fc8", accentText: "#1f0016", focus: "#ffd3f0", text: "#fff1fb", textDim: "#d8b8d6" }),
  ],
  defaultPalette: "nuke-fissao",
  typography: {
    display: '"Antonio", "Bahnschrift Condensed", "Arial Narrow", sans-serif',
    body: '"Segoe UI Variable Text", "Segoe UI", sans-serif',
    label: '"Antonio", "Bahnschrift", "Segoe UI", sans-serif',
    displayWeight: 700,
    displayStyle: "normal",
    labelCase: "uppercase",
    labelTracking: "0.16em",
  },
  shape: { radiusTile: "0.35rem", radiusPanel: "0.5rem", radiusPill: "0.35rem", surface: "solid", blur: "0px", shadow: "0 1.2rem 3rem rgba(0, 0, 0, 0.6)" },
  focusStyle: "glow",
  background: { kind: "nuke", heroArt: true },
  sounds: "nuke",
  icons: "line",
  motion: "spring",
  boot: "curtain",
};
// ----------------------------------------------------------------------------
// Mesa: for who sits close, with a keyboard and a mouse (src/views/games/DeskHome.tsx)
// ----------------------------------------------------------------------------
const desk = (id: string, name: string, accent: string, ui: Partial<ThemePalette> = {}): ThemePalette => ({
  id, name, isLight: false, bg: "#0a0b0e", bgDeep: "#050608",
  surface: "rgba(21, 22, 27, 0.86)", surfaceStrong: "rgba(27, 28, 34, 0.97)", border: "rgba(243, 230, 209, 0.11)",
  text: "#f3e6d1", textDim: "#beb5a9", accent, accentText: "#ffffff", focus: "#f3e6d1", glow: hexToRgba(accent, 0.4),
  artA: "#29242a", artB: accent, artC: "#f3e6d1", particle: "#f3e6d1", ...ui,
});
export const MESA: ThemeManifest = {
  id: "mesa",
  name: "Mesa",
  description: "Para teclado e mouse: a biblioteca inteira de uma vez, clique duplo para jogar e Ctrl+K para tudo.",
  layout: "mesa",
  tiles: "portrait",
  palettes: [
    desk("mesa-carmim", "Carmim", "#d8304b"),
    desk("mesa-cobre", "Cobre", "#e0813c", { accentText: "#190c02" }),
    desk("mesa-salvia", "Sálvia", "#7fae86", { accentText: "#07130a" }),
    desk("mesa-aco", "Aço", "#6f9fd8", { accentText: "#04101f" }),
  ],
  defaultPalette: "mesa-carmim",
  typography: {
    display: '"Newsreader", "Georgia", serif',
    body: '"Sora", "Segoe UI Variable Text", "Segoe UI", sans-serif',
    label: '"Sora", "Segoe UI", sans-serif',
    displayWeight: 500,
    displayStyle: "normal",
    labelCase: "none",
    labelTracking: "0",
  },
  shape: { radiusTile: "0.4rem", radiusPanel: "0.75rem", radiusPill: "0.5rem", surface: "solid", blur: "0px", shadow: "0 1rem 2.5rem rgba(0, 0, 0, 0.42)" },
  focusStyle: "ring",
  background: { kind: "wallpaper", heroArt: true },
  sounds: "desk",
  icons: "line",
  motion: "fade",
  boot: "curtain",
};
export const FACTORY_THEMES: ThemeManifest[] = [CRISTAL, PALCO, ONDA, BOLHAS, CAPAS, FLIPERAMA, ORBITA, LUMEN, NUKE, MESA];

/** Localized display name for a factory theme (falls back to raw `.name` for custom themes). */
export function themeName(theme: Pick<ThemeManifest, "id" | "name">): string {
  const key = `themes.${theme.id}.name`;
  return isTranslationKey(key) ? t(key) : theme.name;
}

/** Localized description for a factory theme (falls back to raw `.description` for custom themes). */
export function themeDescription(theme: Pick<ThemeManifest, "id" | "description">): string {
  const key = `themes.${theme.id}.desc`;
  return isTranslationKey(key) ? t(key) : theme.description;
}

/** Localized display name for a built-in theme palette (falls back to raw `.name` for custom/legacy themes). */
export function paletteName(palette: Pick<ThemePalette, "id" | "name">): string {
  const key = `palettes.${palette.id}`;
  return isTranslationKey(key) ? t(key) : palette.name;
}
/** Picture that stands for a theme (theme cards, and Nuke until its scene is ready). */
export const themePicture = (t: ThemeManifest, palette = t.defaultPalette): string | null =>
  t.background.kind === "wallpaper" ? `/themes/${t.id}.webp` : t.background.kind === "nuke" ? `/themes/${palette}.webp` : null;

export interface ResolvedTheme {
  manifest: ThemeManifest;
  palette: ThemePalette;
}

/**
 * Maps the saved `themeId` + `themeVariant` to a manifest and palette.
 * Old installs saved a legacy preset id as `themeId`: it becomes the matching
 * variant (light presets → Cristal, dark presets → Palco).
 */
export function resolveTheme(
  themeId: string,
  variant = "",
  customPresets: ThemePreset[] = [],
): ResolvedTheme {
  const manifest = FACTORY_THEMES.find((t) => t.id === themeId);
  if (manifest) {
    const custom = customPresets.find((c) => c.id === variant);
    const palette =
      manifest.palettes.find((p) => p.id === variant) ??
      (custom && custom.isLight === Boolean(manifest.palettes[0]?.isLight) ? paletteFromLegacy(custom) : undefined) ??
      manifest.palettes.find((p) => p.id === manifest.defaultPalette) ??
      manifest.palettes[0];
    return { manifest, palette };
  }
  if (themeId === LEGACY_DEFAULT_ID) return { manifest: PALCO, palette: PALCO_BASE };
  const legacy = [...BUILTIN_THEME_PRESETS, ...customPresets].find((p) => p.id === themeId);
  if (legacy) {
    const target = legacy.isLight ? CRISTAL : PALCO;
    return { manifest: target, palette: paletteFromLegacy(legacy) };
  }
  return { manifest: PALCO, palette: PALCO_BASE };
}

export interface ApplyOptions {
  safeAreaPercent: number;
  reduceMotion: boolean;
  layoutOverride?: string;
}

/** Pure: the CSS custom properties a theme sets on <html>. */
export function themeCssVars(theme: ResolvedTheme, opts: ApplyOptions): Record<string, string> {
  const { manifest: m, palette: p } = theme;
  const tileRatio = m.tiles === "portrait" ? "2 / 3" : m.tiles === "landscape" ? "16 / 9" : "1 / 1";
  return {
    "--bg": p.bg,
    "--bg-deep": p.bgDeep,
    "--surface": p.surface,
    "--surface-strong": p.surfaceStrong,
    "--border": p.border,
    "--text": p.text,
    "--text-dim": p.textDim,
    "--accent": p.accent,
    "--accent-text": p.accentText,
    "--accent-soft": hexToRgba(p.accent, p.isLight ? 0.14 : 0.2),
    "--focus": p.focus,
    "--glow": p.glow,
    "--art-a": p.artA,
    "--art-b": p.artB,
    "--art-c": p.artC,
    "--font-display": m.typography.display,
    "--font-body": m.typography.body,
    "--font-label": m.typography.label,
    "--display-weight": String(m.typography.displayWeight),
    "--display-style": m.typography.displayStyle,
    "--label-case": m.typography.labelCase,
    "--label-tracking": m.typography.labelTracking,
    "--r-tile": m.shape.radiusTile,
    "--r-panel": m.shape.radiusPanel,
    "--r-pill": m.shape.radiusPill,
    "--blur": m.shape.blur,
    "--shadow": m.shape.shadow,
    "--tile-ratio": tileRatio,
    "--safe": String(Math.max(0, Math.min(10, opts.safeAreaPercent))),
  };
}

/** Pure: the data attributes a theme sets on <html> (CSS switches on them). */
export function themeDataAttributes(theme: ResolvedTheme, opts: ApplyOptions): Record<string, string> {
  const { manifest: m, palette: p } = theme;
  const layout = (LAYOUTS as string[]).includes(opts.layoutOverride ?? "") ? (opts.layoutOverride as LayoutKind) : m.layout;
  return {
    "data-theme": m.id,
    "data-mode": p.isLight ? "light" : "dark",
    "data-layout": layout,
    "data-tiles": m.tiles,
    "data-focus-style": m.focusStyle,
    "data-surface": m.shape.surface,
    // A video theme on a palette without a video falls back to the shader wave.
    "data-bg": m.background.kind === "video" && !p.video ? "wave" : m.background.kind,
    "data-icons": m.icons,
    "data-motion": opts.reduceMotion ? "none" : m.motion,
  };
}

export function applyTheme(theme: ResolvedTheme, opts: ApplyOptions, root?: HTMLElement): void {
  const el = root ?? (typeof document !== "undefined" ? document.documentElement : null);
  if (!el) return;
  for (const [k, v] of Object.entries(themeCssVars(theme, opts))) el.style.setProperty(k, v);
  for (const [k, v] of Object.entries(themeDataAttributes(theme, opts))) el.setAttribute(k, v);
}

/** A legacy ThemePreset with the same colours, for screens not migrated yet and WebGL. */
export function legacyPresetFor(theme: ResolvedTheme): ThemePreset {
  const p = theme.palette;
  const legacy = BUILTIN_THEME_PRESETS.find((x) => x.id === p.id);
  if (legacy) return legacy;
  const base = p.isLight ? BUILTIN_THEME_PRESETS.find((x) => x.id === "simple_clean")! : BUILTIN_THEME_PRESETS[0];
  return {
    ...base,
    id: p.id,
    name: p.name,
    isLight: p.isLight,
    bgBase: p.bg,
    accent: p.accent,
    accentSoft: hexToRgba(p.accent, 0.16),
    waveColorA: p.artA,
    waveColorB: p.artB,
    waveColorC: p.artC,
    particleColor: p.particle,
  };
}
