import { describe, expect, it } from "vitest";
import { focusRadius, focusVisual } from "./HdrSurface";
import { glyphFor } from "./glyphs";
import { mergeHints } from "./hints";
import { dismissToast, pushToast, toasts } from "./toast";

describe("button glyphs", () => {
  it("labels face buttons by family", () => {
    expect(glyphFor("confirm", "xbox").label).toBe("A");
    expect(glyphFor("back", "xbox").label).toBe("B");
    expect(glyphFor("confirm", "playstation").label).toBe("✕");
    expect(glyphFor("options", "playstation").label).toBe("□");
    expect(glyphFor("lb", "playstation").label).toBe("L1");
    expect(glyphFor("rt", "switch").label).toBe("ZR");
  });

  it("follows the button position on Switch and the A/B swap", () => {
    // Bottom button confirms: on a Switch pad that button is printed "B".
    expect(glyphFor("confirm", "switch").label).toBe("B");
    expect(glyphFor("confirm", "switch", true).label).toBe("A");
    expect(glyphFor("back", "xbox", true).label).toBe("A");
  });

  it("shows keys for the keyboard and pills for long labels", () => {
    expect(glyphFor("confirm", "keyboard")).toEqual({ label: "Enter", shape: "key" });
    expect(glyphFor("back", "keyboard").label).toBe("Esc");
    expect(glyphFor("start", "playstation").shape).toBe("pill");
    expect(glyphFor("confirm", "xbox").shape).toBe("face");
  });
});

describe("hint bar", () => {
  it("merges screen and focused hints in a fixed order and adds Voltar", () => {
    const out = mergeHints(
      [
        { action: "start", label: "Menu" },
        { action: "search", label: "Buscar" },
      ],
      { confirm: "Jogar", options: "Opções" },
      true,
    );
    expect(out.map((h) => h.action)).toEqual(["confirm", "options", "search", "back", "start"]);
    expect(out.find((h) => h.action === "back")?.label).toBe("Voltar");
  });

  it("lets the focused element override a screen hint and hides Voltar on the root", () => {
    const out = mergeHints([{ action: "confirm", label: "Abrir" }], { confirm: "Jogar" }, false);
    expect(out).toEqual([{ action: "confirm", label: "Jogar" }]);
  });

  it("keeps a screen's own back label", () => {
    const out = mergeHints([{ action: "back", label: "Início" }], {}, true);
    expect(out).toEqual([{ action: "back", label: "Início" }]);
  });
});

describe("contorno HDR", () => {
  it("acompanha o raio real em botões quadrados, círculos e capas ampliadas", () => {
    expect(focusRadius("50%",160,160,1)).toBe(80);
    expect(focusRadius("0px",100,100,1)).toBe(0);
    expect(focusRadius("16px",240,320,1.22)).toBeCloseTo(19.52);
  });

  it.each(["media-card-art", "dock-bubble", "bubble-disc"])("isola a arte do texto em %s", className => {
    const button = document.createElement("button");
    expect(focusVisual(button)).toBe(button);
    const art = document.createElement("span");
    art.className = className;
    button.append(art, "Legenda");
    expect(focusVisual(button)).toBe(art);
  });
});

describe("toast deduplication", () => {
  it("replaces capture toasts with the same id in place instead of stacking", () => {
    toasts.value = [];
    pushToast({ id: "capture-toast:photo", kind: "info", title: "Captura salva", body: "Jogo A" });
    pushToast({ id: "capture-toast:photo", kind: "info", title: "Captura salva", body: "Jogo B" });
    pushToast({ id: "capture-toast:clip", kind: "info", title: "Clipe salvo", body: "Jogo B" });
    expect(toasts.value).toHaveLength(2);
    expect(toasts.value.find((t) => t.id === "capture-toast:photo")?.body).toBe("Jogo B");
    expect(toasts.value.find((t) => t.id === "capture-toast:clip")?.body).toBe("Jogo B");
    dismissToast("capture-toast:photo");
    dismissToast("capture-toast:clip");
    expect(toasts.value).toHaveLength(0);
  });
});
