import { existsSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { BUILTIN_THEME_PRESETS } from "./presets";
import {
  BOLHAS,
  CAPAS,
  CRISTAL,
  FACTORY_THEMES,
  FLIPERAMA,
  NUKE,
  ONDA,
  PALCO,
  applyTheme,
  legacyPresetFor,
  resolveTheme,
  themeCssVars,
  themeDataAttributes,
  themePicture,
} from "./manifest";

const OPTS = { safeAreaPercent: 5, reduceMotion: false };

describe("theme manifest v2", () => {
  it("ships Cristal (light) and Palco (dark) with different layouts of the same grid", () => {
    expect(FACTORY_THEMES.map((t) => t.id)).toEqual(["cristal", "palco", "onda", "bolhas", "capas", "fliperama", "orbita", "lumen", "nuke", "mesa"]);
    expect(CRISTAL.palettes[0].isLight).toBe(true);
    expect(PALCO.palettes[0].isLight).toBe(false);
    // A theme changes more than colour.
    expect(CRISTAL.tiles).not.toBe(PALCO.tiles);
    expect(CRISTAL.sounds).not.toBe(PALCO.sounds);
    expect(CRISTAL.typography.display).not.toBe(PALCO.typography.display);
    expect(CRISTAL.background.kind).not.toBe(PALCO.background.kind);
  });

  it("ships Onda on the cross bar and Fliperama on a CRT, each with its own look", () => {
    expect(ONDA.layout).toBe("barra-cruzada");
    expect(FLIPERAMA.layout).toBe("grade-dock");
    expect(FLIPERAMA.background.kind).toBe("crt");
    expect(FLIPERAMA.sounds).toBe("chiptune");
    expect(FLIPERAMA.shape.radiusTile).toBe("0");
    // No two themes share layout + background + sounds + fonts.
    const looks = FACTORY_THEMES.map((t) => [t.layout, t.background.kind, t.sounds, t.typography.display].join("|"));
    expect(new Set(looks).size).toBe(FACTORY_THEMES.length);
    // Variant ids are unique across themes, so a saved variant finds its theme.
    const ids = FACTORY_THEMES.flatMap((t) => t.palettes.map((p) => p.id));
    expect(new Set(ids).size).toBe(ids.length);
    const r = resolveTheme("onda", "onda-ametista");
    expect(r.manifest.id).toBe("onda");
    expect(r.palette.name).toBe("Ametista");
    const attrs = themeDataAttributes(r, { safeAreaPercent: 5, reduceMotion: false });
    expect(attrs["data-layout"]).toBe("barra-cruzada");
    expect(attrs["data-bg"]).toBe("wave");
    // The user can still put Onda on the grid.
    expect(themeDataAttributes(r, { safeAreaPercent: 5, reduceMotion: false, layoutOverride: "grade-dock" })["data-layout"]).toBe("grade-dock");
  });

  it("ships native WebGL wave palettes on Onda, Bolhas and Capas without bundled third-party videos", () => {
    const onda = resolveTheme("onda", undefined);
    expect(onda.palette.video).toBeUndefined();
    expect(themeDataAttributes(onda, OPTS)["data-bg"]).toBe("wave");
    expect(BOLHAS.layout).toBe("bolhas");
    expect(CAPAS.layout).toBe("capas");
    expect(CAPAS.tiles).toBe("portrait");
    expect(CAPAS.background.heroArt).toBe(true);
    for (const t of [ONDA, BOLHAS, CAPAS]) {
      expect(t.background.kind).toBe("wave");
      expect(t.palettes.every((p) => !p.video)).toBe(true);
    }
    // The bubbles theme can be put on Capas and back.
    const b = resolveTheme("bolhas", undefined);
    expect(themeDataAttributes(b, { ...OPTS, layoutOverride: "capas" })["data-layout"]).toBe("capas");
  });

  it("ships Nuke with its own scene, no blur over it and a picture per palette", () => {
    const attrs = themeDataAttributes(resolveTheme("nuke", "nuke-uranio"), OPTS);
    expect(attrs).toMatchObject({ "data-layout": "nuke", "data-bg": "nuke", "data-surface": "solid" });
    expect(NUKE.shape.blur).toBe("0px");
    for (const p of NUKE.palettes) expect(existsSync(`public${themePicture(NUKE, p.id)}`), p.id).toBe(true);
    expect(themePicture(PALCO)).toBeNull();
  });

  it("maps every legacy preset to a variant of the theme with the same lightness", () => {
    for (const preset of BUILTIN_THEME_PRESETS) {
      const resolved = resolveTheme(preset.id);
      const expected = preset.id === "friendo_sala_palco" ? "palco" : preset.isLight ? "cristal" : "palco";
      expect(resolved.manifest.id, preset.id).toBe(expected);
      expect(resolved.palette.isLight, preset.id).toBe(resolved.manifest.id === "cristal");
    }
  });

  it("picks a named variant and falls back to the default palette", () => {
    const dark = BUILTIN_THEME_PRESETS.find((p) => !p.isLight && p.id !== "friendo_sala_palco")!;
    expect(resolveTheme("palco", dark.id).palette.id).toBe(dark.id);
    expect(resolveTheme("palco", "nao-existe").palette.id).toBe("palco");
    expect(resolveTheme("cristal").palette.id).toBe("cristal");
    // A dark variant is never applied to the light theme.
    expect(resolveTheme("cristal", dark.id).palette.isLight).toBe(true);
  });

  it("uses distinct console layouts with full screen art and matching controls", () => {
    for (const id of ["orbita", "lumen"]) {
      const theme = resolveTheme(id);
      expect(theme.manifest.background.kind).toBe("wallpaper");
      expect(themeDataAttributes(theme, OPTS)["data-layout"]).toBe(id);
      expect(theme.manifest.background.heroArt).toBe(true);
    }
    expect(new Set(FACTORY_THEMES.map(t => t.sounds)).size).toBe(FACTORY_THEMES.length);
  });

  it("falls back to Palco for unknown themes", () => {
    expect(resolveTheme("tema-apagado").manifest.id).toBe("palco");
  });

  it("produces the CSS variables and data switches the stylesheet reads", () => {
    const palco = resolveTheme("palco");
    const vars = themeCssVars(palco, OPTS);
    expect(vars["--accent"]).toBe("#d8304b");
    expect(vars["--tile-ratio"]).toBe("2 / 3");
    expect(vars["--font-display"]).toContain("Newsreader");
    expect(vars["--safe"]).toBe("5");
    expect(themeCssVars(resolveTheme("cristal"), OPTS)["--tile-ratio"]).toBe("1 / 1");
    // Safe area is clamped to 0..10 %.
    expect(themeCssVars(palco, { ...OPTS, safeAreaPercent: 40 })["--safe"]).toBe("10");

    const attrs = themeDataAttributes(palco, OPTS);
    expect(attrs).toMatchObject({
      "data-theme": "palco",
      "data-mode": "dark",
      "data-layout": "grade-dock",
      "data-tiles": "portrait",
      "data-surface": "solid",
      "data-bg": "silk",
      "data-motion": "fade",
    });
    expect(themeDataAttributes(palco, { ...OPTS, reduceMotion: true })["data-motion"]).toBe("none");
    expect(themeDataAttributes(palco, { ...OPTS, layoutOverride: "barra-cruzada" })["data-layout"]).toBe("barra-cruzada");
    expect(themeDataAttributes(palco, { ...OPTS, layoutOverride: "vita" })["data-layout"]).toBe("grade-dock");
  });

  it("applies a theme to an element and swaps everything on change", () => {
    const el = document.createElement("div");
    applyTheme(resolveTheme("cristal"), OPTS, el);
    expect(el.getAttribute("data-theme")).toBe("cristal");
    expect(el.style.getPropertyValue("--tile-ratio")).toBe("1 / 1");
    applyTheme(resolveTheme("palco"), OPTS, el);
    expect(el.getAttribute("data-theme")).toBe("palco");
    expect(el.getAttribute("data-surface")).toBe("solid");
    expect(el.style.getPropertyValue("--tile-ratio")).toBe("2 / 3");
  });

  it("keeps a legacy preset in step for screens not migrated yet", () => {
    const resolved = resolveTheme("cristal");
    const legacy = legacyPresetFor(resolved);
    expect(legacy.isLight).toBe(true);
    expect(legacy.accent).toBe(resolved.palette.accent);
  });
});
