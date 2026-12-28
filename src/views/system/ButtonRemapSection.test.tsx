import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { applyLanguageSetting } from "../../i18n";
import { render } from "preact";
import { act } from "preact/test-utils";
import { createDefaultShellSettings } from "../../api/tauri";
import { inputSource, padFamily } from "../../nav/input";
import { resetToRoot } from "../../nav/router";
import { settings } from "../../state/appStore";
import { Glyph } from "../../ui/Glyph";
import { ButtonRemapSection } from "./ButtonRemapSection";

describe("ButtonRemapSection & remapped Glyph", () => {
  let host: HTMLDivElement | null = null;

  beforeEach(() => {
    applyLanguageSetting("pt-BR");
  });

  afterEach(() => {
    if (host) render(null, host);
    host?.remove();
    host = null;
    settings.value = createDefaultShellSettings();
    inputSource.value = "keyboard";
    padFamily.value = "xbox";
    delete document.documentElement.dataset.remap;
  });

  it("renders all 10 launcher buttons + 4 Guide chords and opens/cancels capture cleanly", () => {
    resetToRoot();
    settings.value = createDefaultShellSettings();
    host = document.createElement("div");
    document.body.appendChild(host);

    act(() => {
      render(<ButtonRemapSection />, host!);
    });

    const rows = host.querySelectorAll<HTMLButtonElement>("button.remap-row");
    expect(rows.length).toBe(14);
    expect(document.documentElement.dataset.remap).toBeUndefined();

    // Clicking "Buscar" opens the capture modal and hides the hint bar via data-remap.
    const searchRow = host.querySelector<HTMLButtonElement>('[data-focus-id="ct:remap:search"]');
    expect(searchRow).toBeTruthy();
    act(() => searchRow!.click());
    expect(host.querySelector('[role="dialog"]')).toBeTruthy();
    expect(document.documentElement.dataset.remap).toBe("capture");

    // Clicking "Cancelar" closes capture and cleans up data-remap.
    const cancelBtn = [...host.querySelectorAll<HTMLButtonElement>("button")].find((b) =>
      b.textContent?.includes("Cancelar"),
    );
    expect(cancelBtn).toBeTruthy();
    act(() => cancelBtn!.click());
    expect(host.querySelector('[role="dialog"]')).toBeNull();
    expect(document.documentElement.dataset.remap).toBeUndefined();
  });

  it("Glyph reflects remapped controller bindings while keeping keyboard glyphs unchanged", () => {
    settings.value = {
      ...createDefaultShellSettings(),
      glyphStyle: "xbox",
      buttonRemap: { search: "west", options: "north" },
    };
    host = document.createElement("div");
    document.body.appendChild(host);

    // Controller glyph shows the remapped physical button (west = X on Xbox).
    act(() => {
      inputSource.value = "gamepad";
      render(<Glyph action="search" />, host!);
    });
    expect(host.textContent?.trim()).toBe("X");

    // Keyboard mode stays unremapped (Y for search).
    act(() => {
      settings.value = { ...settings.value, glyphStyle: "auto" };
      inputSource.value = "keyboard";
      render(<Glyph action="search" />, host!);
    });
    expect(host.textContent?.trim()).toBe("Y");
  });
});
