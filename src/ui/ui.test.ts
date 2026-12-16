import { afterEach, describe, expect, it, vi } from "vitest";
import { Fragment, h, render } from "preact";
import { act } from "preact/test-utils";
import {
  focusRadius,
  focusVisual,
  HdrArt,
  HdrInterface,
  hdrStatus,
  makeHdrPqPngBytes,
  makeHdrPqPngDataUri,
  makeTintedHdrPqUri,
  nitsToPq16,
  toWideGamutP3,
} from "./HdrSurface";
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

describe("HDR unificado em toda a interface (ADR-0043)", () => {
  afterEach(() => {
    hdrStatus.value = "sdr";
    document.documentElement.removeAttribute("data-hdr");
  });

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

  it("gera PNG 16-bit válido com chunk cICP (BT.2020 + ST 2084 PQ)", () => {
    expect(nitsToPq16(0)).toBe(0);
    expect(nitsToPq16(203)).toBeGreaterThan(37500);
    expect(nitsToPq16(203)).toBeLessThan(38600);
    expect(nitsToPq16(420)).toBeGreaterThan(nitsToPq16(203));
    expect(nitsToPq16(10000)).toBe(65535);

    const bytes = makeHdrPqPngBytes(420);
    expect(bytes.length).toBe(91);
    // PNG magic signature
    expect(Array.from(bytes.slice(0, 8))).toEqual([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
    // cICP chunk header right after 25-byte IHDR (offset 33): length=4, type="cICP", payload=[9,16,0,1]
    expect(String.fromCharCode(...bytes.slice(37, 41))).toBe("cICP");
    expect(Array.from(bytes.slice(41, 45))).toEqual([9, 16, 0, 1]);

    const uri = makeHdrPqPngDataUri(420);
    expect(uri.startsWith("data:image/png;base64,")).toBe(true);
    expect(makeTintedHdrPqUri("#d8304b", 420).startsWith("data:image/png;base64,")).toBe(true);
  });

  it("promove cores de destaque para Display-P3 mantendo neutros sem desvio de matiz", () => {
    const crimson = toWideGamutP3("#d8304b");
    expect(crimson).toMatch(/^color\(display-p3 \d\.\d{4} \d\.\d{4} \d\.\d{4}\)$/);
    const white = toWideGamutP3("#ffffff");
    expect(white).toBe("color(display-p3 1.0000 1.0000 1.0000)");
    const gray = toWideGamutP3("#808080")!;
    const [, r, g, b] = gray.match(/color\(display-p3 ([\d.]+) ([\d.]+) ([\d.]+)\)/)!;
    expect(r).toBe(g);
    expect(g).toBe(b);
    expect(toWideGamutP3("rgba(10, 20, 30, 0.5)")).toBeNull();
  });

  it("ativa HDR sem nenhum canvas WebGPU inclusive no tema claro (Cristal) e desliga limpo", async () => {
    const origMatchMedia = window.matchMedia;
    window.matchMedia = vi.fn().mockReturnValue({
      matches: true,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }) as unknown as typeof window.matchMedia;
    const host = document.createElement("div");
    document.body.appendChild(host);
    try {
      await act(async () => {
        render(
          h(
            Fragment,
            null,
            h(HdrInterface, { enabled: true, lightMode: true, accentColor: "#0a7cc9", focusColor: "#0a7cc9" }),
            h(HdrArt, { src: "/themes/orbita.webp" }),
          ),
          host,
        );
        await Promise.resolve();
      });
      expect(hdrStatus.value).toBe("extended");
      expect(document.documentElement.dataset.hdr).toBe("on");
      expect(document.documentElement.style.getPropertyValue("--accent-hdr")).toContain("display-p3");
      expect(host.querySelector("img.hdr-anchor")).not.toBeNull();
      expect(host.querySelector("div.hdr-art-boost")).not.toBeNull();
      expect(host.querySelectorAll("canvas")).toHaveLength(0);

      // Switching theme palette/lightMode must NOT dip hdrStatus back to "sdr",
      // must keep the exact same img.hdr-anchor node mounted, and must update P3 CSS tokens.
      const anchor = host.querySelector("img.hdr-anchor");
      expect(anchor).not.toBeNull();
      const seenStatuses: string[] = [];
      const unsubStatus = hdrStatus.subscribe((v) => seenStatuses.push(v));
      seenStatuses.length = 0;
      await act(async () => {
        render(
          h(
            Fragment,
            null,
            h(HdrInterface, { enabled: true, lightMode: false, accentColor: "#d8304b", focusColor: "#ff5c7c" }),
            h(HdrArt, { src: "/themes/orbita.webp" }),
          ),
          host,
        );
        await Promise.resolve();
      });
      unsubStatus();
      expect(seenStatuses).not.toContain("sdr");
      expect(hdrStatus.value).toBe("extended");
      expect(host.querySelector("img.hdr-anchor")).toBe(anchor);
      expect(document.documentElement.style.getPropertyValue("--accent-hdr")).toBe(toWideGamutP3("#d8304b", 0.44));
      expect(document.documentElement.style.getPropertyValue("--focus-hdr")).toBe(toWideGamutP3("#ff5c7c", 0.44));

      await act(async () => {
        render(h(HdrInterface, { enabled: false, lightMode: true, accentColor: "#0a7cc9", focusColor: "#0a7cc9" }), host);
        await Promise.resolve();
      });
      expect(hdrStatus.value).toBe("sdr");
      expect(document.documentElement.dataset.hdr).toBe("off");
      expect(host.querySelector("img.hdr-anchor")).toBeNull();
    } finally {
      act(() => render(null, host));
      host.remove();
      window.matchMedia = origMatchMedia;
    }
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
