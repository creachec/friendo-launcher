import type { ChirperMascot, ThemePreset, VisualStyle } from "../types";
import { isTranslationKey, t } from "../i18n";

// ============================================================================
// Default Theme: Friendo Voice 2.0 ("Sala & Palco")
// + All 15 XOrA Wave Presets + MizuUI Liquid Glass + FlatUI
// ============================================================================

export const DEFAULT_THEME_ID = "friendo_sala_palco";

export const BUILTIN_THEME_PRESETS: ThemePreset[] = [
  {
    id: "friendo_sala_palco",
    name: "Friendo Sala & Palco",
    category: "friendo",
    isLight: false,
    bgBase: "#0a0b0e",
    bgPanel: "#101115",
    bgSurface: "#14161a",
    bgCard: "#191b20",
    accent: "#d8304b",
    accentSoft: "rgba(216, 48, 75, 0.16)",
    wine: "#5c0d1a",
    cream: "#f3e6d1",
    sage: "#aeb3a2",
    waveColorA: "#5c0d1a",
    waveColorB: "#d8304b",
    waveColorC: "#f3e6d1",
    particleColor: "#f3e6d1",
  },
  // --- 15 XOrA Wave Presets ---
  {
    id: "simple_clean",
    name: "Simple & Clean",
    category: "xora_wave",
    isLight: true,
    bgBase: "#edf2f8",
    bgPanel: "#f6f9fc",
    bgSurface: "#ffffff",
    bgCard: "#f0f4fa",
    accent: "#1967d2",
    accentSoft: "rgba(25, 103, 210, 0.14)",
    wine: "#1b4f9c",
    cream: "#ffffff",
    sage: "#567060",
    waveColorA: "#9cc9ff",
    waveColorB: "#4e94f4",
    waveColorC: "#ffffff",
    particleColor: "#2e74db",
  },
  {
    id: "usagi_reload",
    name: "Usagi Reload",
    category: "xora_wave",
    isLight: false,
    bgBase: "#0b1124",
    bgPanel: "#111936",
    bgSurface: "#172247",
    bgCard: "#1d2b57",
    accent: "#3fa7ff",
    accentSoft: "rgba(63, 167, 255, 0.18)",
    wine: "#173d7a",
    cream: "#e8f6ff",
    sage: "#93c5b8",
    waveColorA: "#0e3b8a",
    waveColorB: "#29a4ff",
    waveColorC: "#b4ecff",
    particleColor: "#8ed8ff",
  },
  {
    id: "usagishade_dark",
    name: "UsagiShade Dark",
    category: "xora_wave",
    isLight: false,
    bgBase: "#090a0f",
    bgPanel: "#10121b",
    bgSurface: "#161926",
    bgCard: "#1d2132",
    accent: "#8f78ff",
    accentSoft: "rgba(143, 120, 255, 0.18)",
    wine: "#352666",
    cream: "#eeeaff",
    sage: "#9ca8b0",
    waveColorA: "#2a1e5c",
    waveColorB: "#6e56e8",
    waveColorC: "#cfc4ff",
    particleColor: "#b8a8ff",
  },
  {
    id: "deep_ocean",
    name: "Deep Ocean",
    category: "xora_wave",
    isLight: false,
    bgBase: "#04121d",
    bgPanel: "#081c2c",
    bgSurface: "#0c263a",
    bgCard: "#113149",
    accent: "#14b8d4",
    accentSoft: "rgba(20, 184, 212, 0.18)",
    wine: "#0a4c66",
    cream: "#e3f9ff",
    sage: "#84c2bd",
    waveColorA: "#044966",
    waveColorB: "#0f9eb8",
    waveColorC: "#8ff2ff",
    particleColor: "#72e8ff",
  },
  {
    id: "violet_pulse",
    name: "Violet Pulse",
    category: "xora_wave",
    isLight: false,
    bgBase: "#12091d",
    bgPanel: "#1b0f2c",
    bgSurface: "#24153a",
    bgCard: "#2e1c4a",
    accent: "#c054ff",
    accentSoft: "rgba(192, 84, 255, 0.18)",
    wine: "#551c7d",
    cream: "#f8ecff",
    sage: "#b2a8c2",
    waveColorA: "#4b1678",
    waveColorB: "#a83ef2",
    waveColorC: "#f0c4ff",
    particleColor: "#df9cff",
  },
  {
    id: "silver_nebula",
    name: "Silver Nebula",
    category: "xora_wave",
    isLight: false,
    bgBase: "#101318",
    bgPanel: "#171b22",
    bgSurface: "#1f242e",
    bgCard: "#272d3a",
    accent: "#a9b7cc",
    accentSoft: "rgba(169, 183, 204, 0.18)",
    wine: "#3b4454",
    cream: "#f3f6fa",
    sage: "#adb8b0",
    waveColorA: "#3d4657",
    waveColorB: "#8998b0",
    waveColorC: "#eef3fa",
    particleColor: "#d9e3f0",
  },
  {
    id: "soft_pastel",
    name: "Soft Pastel",
    category: "xora_wave",
    isLight: true,
    bgBase: "#f7eff6",
    bgPanel: "#fbf6fa",
    bgSurface: "#ffffff",
    bgCard: "#f4e8f3",
    accent: "#b53f8a",
    accentSoft: "rgba(181, 63, 138, 0.14)",
    wine: "#8c2b69",
    cream: "#fff8fc",
    sage: "#597368",
    waveColorA: "#f2b8dc",
    waveColorB: "#bfa8f2",
    waveColorC: "#ffffff",
    particleColor: "#b53f8a",
  },
  {
    id: "bubble_gum",
    name: "Bubble Gum",
    category: "xora_wave",
    isLight: true,
    bgBase: "#fceef5",
    bgPanel: "#fff6fa",
    bgSurface: "#ffffff",
    bgCard: "#fae3ef",
    accent: "#d12677",
    accentSoft: "rgba(209, 38, 119, 0.14)",
    wine: "#9c1957",
    cream: "#fff7fb",
    sage: "#4d6e67",
    waveColorA: "#ff8ac2",
    waveColorB: "#6bc6ff",
    waveColorC: "#ffffff",
    particleColor: "#d12677",
  },
  {
    id: "ruby_rose",
    name: "Ruby Rose",
    category: "xora_wave",
    isLight: false,
    bgBase: "#16070d",
    bgPanel: "#200b14",
    bgSurface: "#2a101b",
    bgCard: "#351523",
    accent: "#e6396b",
    accentSoft: "rgba(230, 57, 107, 0.18)",
    wine: "#6d1230",
    cream: "#ffebf0",
    sage: "#b8a8ad",
    waveColorA: "#6e0e2e",
    waveColorB: "#db2c60",
    waveColorC: "#ffb8cc",
    particleColor: "#ff8fb0",
  },
  {
    id: "sunset_burst",
    name: "Sunset Burst",
    category: "xora_wave",
    isLight: false,
    bgBase: "#190c0a",
    bgPanel: "#24120f",
    bgSurface: "#2f1814",
    bgCard: "#3b1f1a",
    accent: "#f0652f",
    accentSoft: "rgba(240, 101, 47, 0.18)",
    wine: "#7c2614",
    cream: "#fff0e3",
    sage: "#b5b09a",
    waveColorA: "#8a2214",
    waveColorB: "#f26b29",
    waveColorC: "#ffd08a",
    particleColor: "#ffbe73",
  },
  {
    id: "golden_revival",
    name: "Golden Revival",
    category: "xora_wave",
    isLight: false,
    bgBase: "#141108",
    bgPanel: "#1d180c",
    bgSurface: "#262010",
    bgCard: "#312915",
    accent: "#d9a226",
    accentSoft: "rgba(217, 162, 38, 0.18)",
    wine: "#63460b",
    cream: "#fff6db",
    sage: "#b5b498",
    waveColorA: "#614409",
    waveColorB: "#d49c24",
    waveColorC: "#ffe9a6",
    particleColor: "#ffd975",
  },
  {
    id: "kiwi_lime",
    name: "Kiwi Lime",
    category: "xora_wave",
    isLight: false,
    bgBase: "#0a140a",
    bgPanel: "#101e10",
    bgSurface: "#162916",
    bgCard: "#1d351d",
    accent: "#6bc936",
    accentSoft: "rgba(107, 201, 54, 0.18)",
    wine: "#285715",
    cream: "#eefce6",
    sage: "#a8c4a0",
    waveColorA: "#235412",
    waveColorB: "#63c431",
    waveColorC: "#c8ff9e",
    particleColor: "#a8f279",
  },
  {
    id: "sweet_mint",
    name: "Sweet Mint",
    category: "xora_wave",
    isLight: true,
    bgBase: "#eaf7f3",
    bgPanel: "#f4fbf8",
    bgSurface: "#ffffff",
    bgCard: "#e1f3ec",
    accent: "#0d8a68",
    accentSoft: "rgba(13, 138, 104, 0.14)",
    wine: "#0a6149",
    cream: "#f5fffb",
    sage: "#416358",
    waveColorA: "#78dec1",
    waveColorB: "#36b898",
    waveColorC: "#ffffff",
    particleColor: "#0d8a68",
  },
  {
    id: "cold_space",
    name: "Cold Space",
    category: "xora_wave",
    isLight: false,
    bgBase: "#060a14",
    bgPanel: "#0b1121",
    bgSurface: "#10192e",
    bgCard: "#16213d",
    accent: "#4b8bff",
    accentSoft: "rgba(75, 139, 255, 0.18)",
    wine: "#17316b",
    cream: "#e8f0ff",
    sage: "#94a6be",
    waveColorA: "#10285e",
    waveColorB: "#3a78f2",
    waveColorC: "#b5d2ff",
    particleColor: "#8eb8ff",
  },
  {
    id: "pearl_white",
    name: "Pearl White",
    category: "xora_wave",
    isLight: true,
    bgBase: "#f2f3f7",
    bgPanel: "#f8f9fb",
    bgSurface: "#ffffff",
    bgCard: "#eceef4",
    accent: "#c42541",
    accentSoft: "rgba(196, 37, 65, 0.13)",
    wine: "#87192d",
    cream: "#ffffff",
    sage: "#56615a",
    waveColorA: "#d3dae8",
    waveColorB: "#aeb8cc",
    waveColorC: "#ffffff",
    particleColor: "#727e96",
  },
  // --- MizuUI Liquid Glass & FlatUI ---
  {
    id: "mizu_liquid_glass",
    name: "MizuUI Liquid Glass",
    category: "mizu",
    isLight: true,
    bgBase: "#e4f2fb",
    bgPanel: "#f0f8fd",
    bgSurface: "#ffffff",
    bgCard: "#e6f3fb",
    accent: "#0b72b9",
    accentSoft: "rgba(11, 114, 185, 0.15)",
    wine: "#095085",
    cream: "#ffffff",
    sage: "#4c6b70",
    waveColorA: "#7fd1ff",
    waveColorB: "#30a0e8",
    waveColorC: "#ffffff",
    particleColor: "#0b72b9",
  },
  {
    id: "flat_ui_obsidian",
    name: "FlatUI Obsidian",
    category: "custom",
    isLight: false,
    bgBase: "#0c0d11",
    bgPanel: "#13151b",
    bgSurface: "#191c24",
    bgCard: "#20242e",
    accent: "#d8304b",
    accentSoft: "rgba(216, 48, 75, 0.16)",
    wine: "#4c0e18",
    cream: "#f3e6d1",
    sage: "#aeb3a2",
    waveColorA: "#222633",
    waveColorB: "#343b4d",
    waveColorC: "#d8304b",
    particleColor: "#aeb3a2",
  },
];

// ============================================================================
// 12 Chirper Mascots (1:1 IDs with Rust social/chirper.rs)
// ============================================================================
export const CHIRPER_MASCOTS: ChirperMascot[] = [
  {
    id: "friendo_crimson",
    name: "Friendo Carmim",
    tagline: "Assinatura oficial Sala & Palco",
    accentColor: "#d8304b",
    glyph: "◈",
    pitchHz: 587.33,
    pattern: [1, 1.25, 1.5],
  },
  {
    id: "friendo_sage",
    name: "Friendo Sálvia",
    tagline: "Calmo, sereno e retrô",
    accentColor: "#aeb3a2",
    glyph: "✦",
    pitchHz: 493.88,
    pattern: [1, 1.2, 1.5, 1.33],
  },
  {
    id: "usagishade",
    name: "UsagiShade",
    tagline: "Coelho noturno de neon",
    accentColor: "#8f78ff",
    glyph: "☾",
    pitchHz: 659.25,
    pattern: [1, 1.18, 1.49],
  },
  {
    id: "usagiishii",
    name: "Usagiishii",
    tagline: "Energia arcade em dobro",
    accentColor: "#3fa7ff",
    glyph: "⚡",
    pitchHz: 740.0,
    pattern: [1, 1.25, 1.5, 2.0],
  },
  {
    id: "sora",
    name: "Sora",
    tagline: "Brisa celeste de console",
    accentColor: "#4fd1f5",
    glyph: "☁",
    pitchHz: 523.25,
    pattern: [1, 1.125, 1.5],
  },
  {
    id: "tonic",
    name: "Tonic",
    tagline: "Chirp elétrico de velocidade",
    accentColor: "#2fd47a",
    glyph: "▲",
    pitchHz: 698.46,
    pattern: [1, 1.33, 1.66],
  },
  {
    id: "makoto",
    name: "Makoto",
    tagline: "Acorde cristalino de JRPG",
    accentColor: "#5e8bff",
    glyph: "✧",
    pitchHz: 554.37,
    pattern: [1, 1.25, 1.49, 1.88],
  },
  {
    id: "lyn",
    name: "Lyn",
    tagline: "Lâmina rápida e precisa",
    accentColor: "#38c793",
    glyph: "❖",
    pitchHz: 622.25,
    pattern: [1, 1.5, 1.25],
  },
  {
    id: "marlix",
    name: "Marlix",
    tagline: "Eco cósmico em sintonia",
    accentColor: "#c054ff",
    glyph: "◎",
    pitchHz: 440.0,
    pattern: [1, 1.2, 1.6],
  },
  {
    id: "redead",
    name: "Redead",
    tagline: "Grave sombrio de masmorra",
    accentColor: "#e6396b",
    glyph: "◆",
    pitchHz: 329.63,
    pattern: [1, 0.89, 1.19],
  },
  {
    id: "rubeme",
    name: "Rubeme",
    tagline: "Rubi cintilante das conquistas",
    accentColor: "#f0652f",
    glyph: "★",
    pitchHz: 783.99,
    pattern: [1, 1.25, 1.5, 1.25],
  },
  {
    id: "furogii",
    name: "Furogii",
    tagline: "Sapo saltitante 8-bit",
    accentColor: "#6bc936",
    glyph: "●",
    pitchHz: 466.16,
    pattern: [1, 1.41, 1.12],
  },
];

export function getThemePresetById(id: string, customThemes: ThemePreset[] = []): ThemePreset {
  return (
    customThemes.find((t) => t.id === id) ??
    BUILTIN_THEME_PRESETS.find((t) => t.id === id) ??
    BUILTIN_THEME_PRESETS[0]
  );
}

export function getChirperById(id: string): ChirperMascot {
  return CHIRPER_MASCOTS.find((c) => c.id === id) ?? CHIRPER_MASCOTS[0];
}

/** Localized display name for a built-in Chirper mascot. */
export function chirperName(chirper: Pick<ChirperMascot, "id" | "name">): string {
  const key = `chirpers.${chirper.id}.name`;
  return isTranslationKey(key) ? t(key) : chirper.name;
}

/** Localized tagline for a built-in Chirper mascot. */
export function chirperTagline(chirper: Pick<ChirperMascot, "id" | "tagline">): string {
  const key = `chirpers.${chirper.id}.tagline`;
  return isTranslationKey(key) ? t(key) : chirper.tagline;
}

/**
 * Applies a ThemePreset + VisualStyle + UI text scale to document.documentElement.
 * Safe in SSR/jsdom environments.
 */
export function applyThemePreset(
  preset: ThemePreset,
  visualStyle: VisualStyle = "friendo",
  uiTextScale = 1.0,
): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  const mode = preset.isLight ? "light" : "dark";
  root.setAttribute("data-theme-id", preset.id);
  root.setAttribute("data-theme-mode", mode);
  root.setAttribute("data-visual-style", preset.category === "mizu" ? "mizu_glass" : visualStyle);

  root.style.setProperty("--fl-bg-app", preset.bgBase);
  root.style.setProperty("--fl-bg-panel", preset.bgPanel);
  root.style.setProperty("--fl-bg-surface", preset.bgSurface);
  root.style.setProperty("--fl-bg-card", preset.bgCard);
  root.style.setProperty("--fl-accent", preset.accent);
  root.style.setProperty("--fl-accent-soft", preset.accentSoft);
  root.style.setProperty("--fl-wine", preset.wine);
  root.style.setProperty("--fl-cream", preset.cream);
  root.style.setProperty("--fl-sage", preset.sage);
  root.style.setProperty("--fl-selected", preset.accentSoft);
  root.style.setProperty("--fl-text-scale", String(Math.max(0.85, Math.min(1.3, uiTextScale || 1))));

  if (!preset.isLight) {
    root.style.setProperty("--fl-focus", preset.cream || "#f3e6d1");
    root.style.setProperty("--fl-glass-bg", hexToRgba(preset.bgPanel, visualStyle === "flat_ui" ? 0.98 : 0.78));
    root.style.setProperty("--fl-glass-strong", hexToRgba(preset.bgPanel, 0.94));
  } else {
    root.style.setProperty("--fl-focus", preset.accent);
    root.style.setProperty("--fl-glass-bg", visualStyle === "flat_ui" ? preset.bgPanel : "rgba(255, 255, 255, 0.78)");
    root.style.setProperty("--fl-glass-strong", "rgba(255, 255, 255, 0.94)");
  }
}

export function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace("#", "").trim();
  if (clean.length === 3) {
    const r = parseInt(clean[0] + clean[0], 16) || 0;
    const g = parseInt(clean[1] + clean[1], 16) || 0;
    const b = parseInt(clean[2] + clean[2], 16) || 0;
    return [r, g, b];
  }
  const num = parseInt(clean.slice(0, 6), 16);
  if (Number.isNaN(num)) return [216, 48, 75];
  return [(num >> 16) & 255, (num >> 8) & 255, num & 255];
}

export function hexToRgbNormalized(hex: string): [number, number, number] {
  const [r, g, b] = hexToRgb(hex);
  return [r / 255, g / 255, b / 255];
}

export function hexToRgba(hex: string, alpha: number): string {
  const [r, g, b] = hexToRgb(hex);
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}
