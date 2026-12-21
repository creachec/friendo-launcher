import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { activeSession, launchedAt, settings } from "../../../state/appStore";
import { Backdrop } from "../../../ui/Backdrop";
import { resolveTheme } from "../../manifest";
import { DETONATION, blastAt } from "./NukeStage";
import { NUKE_TIERS, NukeRenderer, nextRung, noiseVolume, type NukeState } from "./renderer";

const live = { created: 0, deleted: 0 };
const loseContext = vi.fn();
let refuse = false;

/** A WebGL2 context that only counts what is created and deleted. */
function fakeGl(): WebGL2RenderingContext {
  const plain: Record<string, unknown> = {
    getExtension: (name: string) => (name === "WEBGL_lose_context" ? { loseContext } : name === "EXT_color_buffer_float" ? {} : null),
    getProgramParameter: () => !refuse,
    getShaderInfoLog: () => "", getProgramInfoLog: () => "",
    getUniformLocation: () => ({}),
    isContextLost: () => false,
  };
  return new Proxy(plain, {
    has: (target, key) => key in target,
    get: (target, key: string) => {
      if (key in target) return target[key];
      if (key.startsWith("create")) return () => { live.created++; return {}; };
      if (key.startsWith("delete")) return (it: unknown) => { if (it) live.deleted++; };
      return /^[A-Z0-9_]+$/.test(key) ? 1 : () => undefined;
    },
    set: () => true,
  }) as unknown as WebGL2RenderingContext;
}

const state = (): NukeState => ({
  time: 1, palette: { bg: [0, 0, 0], deep: [0, 0, 0], mid: [1, 0, 0], hot: [1, 1, 1] },
  pulses: [-1, -1, -1, -1], charge: 0, flash: 0, lean: 0, aside: 1, embers: true,
});

describe("Nuke: pesado no menu, zero durante o jogo", () => {
  const root = document.createElement("div");
  const defaults = settings.value;
  let frames: Array<FrameRequestCallback | undefined> = [];
  const pending = () => frames.filter(Boolean).length;
  const play = (now: number) => act(() => {
    const due = frames;
    frames = [];
    for (const f of due) f?.(now);
  });

  beforeEach(() => {
    live.created = live.deleted = 0;
    refuse = false;
    loseContext.mockClear();
    frames = [];
    vi.useFakeTimers();
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation((() => fakeGl()) as never);
    vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => frames.push(f));
    vi.stubGlobal("cancelAnimationFrame", (id: number) => { frames[id - 1] = undefined; });
    settings.value = { ...defaults, performanceMode: "quality", reduceMotion: false };
  });
  afterEach(() => {
    act(() => render(null, root));
    activeSession.value = null;
    launchedAt.value = 0;
    settings.value = defaults;
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  const show = async (props = {}) => {
    act(() => render(<Backdrop theme={resolveTheme("nuke")} onHome onStart {...props} />, root));
    // The scene is a download of its own.
    await act(async () => { await vi.dynamicImportSettled(); });
  };
  const game = { gameId: "a", standbyActive: true } as unknown as NonNullable<typeof activeSession.value>;

  it("devolve cada objeto da placa de vídeo e o próprio contexto", () => {
    const canvas = document.createElement("canvas");
    const r = new NukeRenderer(canvas, "quality");
    expect(r.ready()).toBe(true);
    r.resize(1920, 1080, 1);
    r.render(state());
    r.resize(2560, 1440, 1);
    r.render(state());
    expect(live.created).toBeGreaterThan(30);
    r.dispose();
    r.dispose();
    expect(live.deleted).toBe(live.created);
    expect(loseContext).toHaveBeenCalledTimes(1);
    expect([canvas.width, canvas.height]).toEqual([1, 1]);
  });

  it("some por inteiro quando o jogo assume e não pede mais nenhum quadro", async () => {
    await show();
    await play(20);
    expect(root.querySelector(".nuke-canvas")?.getAttribute("data-shown")).toBe("true");
    expect(pending()).toBe(1);
    await act(async () => { activeSession.value = game; });
    expect(root.querySelector("canvas")).toBeNull();
    expect(pending()).toBe(0);
    expect(live.deleted).toBe(live.created);
    expect(loseContext).toHaveBeenCalledTimes(1);
  });

  it("deixa a detonação terminar, e só ela, depois que o jogo abre", async () => {
    await show();
    await play(20);
    await act(async () => { launchedAt.value = 5; });
    await act(async () => { activeSession.value = game; });
    expect(root.querySelector("canvas")).not.toBeNull();
    await act(async () => { vi.advanceTimersByTime(1300); });
    expect(root.querySelector("canvas")).toBeNull();
    expect(pending()).toBe(0);
  });

  it("com movimento reduzido ou no modo leve desenha um quadro e para", async () => {
    settings.value = { ...settings.value, performanceMode: "performance" };
    await show();
    await play(20);
    expect(root.querySelector(".nuke-canvas")?.getAttribute("data-shown")).toBe("true");
    expect(pending()).toBe(0);
    await act(async () => { launchedAt.value = 5; activeSession.value = game; });
    expect(root.querySelector("canvas")).toBeNull();
  });

  it("mostra a imagem do tema quando não há WebGL", async () => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    await show();
    expect(root.querySelector<HTMLElement>(".nuke-still")?.style.backgroundImage).toContain("/themes/nuke-fissao.webp");
    expect(pending()).toBe(0);
  });

  it("depois de um shader recusado fica com a imagem e não volta a pedir quadros", async () => {
    refuse = true;
    await show();
    await play(20);
    act(() => { window.dispatchEvent(new Event("resize")); });
    expect(pending()).toBe(0);
    expect(root.querySelector(".nuke-canvas")?.getAttribute("data-shown")).toBe("false");
    expect(live.deleted).toBe(live.created);
  });

  it("acende junto com o som de abrir jogo e apaga sozinha", () => {
    expect(blastAt(-1)).toEqual({ charge: 0, flash: 0 });
    expect(blastAt(DETONATION / 2).charge).toBeCloseTo(0.25);
    expect(blastAt(DETONATION)).toEqual({ charge: 0, flash: 1 });
    expect(blastAt(4)).toEqual({ charge: 0, flash: 0 });
  });

  it("baixa a resolução antes de atrapalhar o menu e só volta com folga", () => {
    const { budgetMs } = NUKE_TIERS.quality;
    expect(nextRung(0, budgetMs * 2, budgetMs)).toBe(1);
    expect(nextRung(4, budgetMs * 2, budgetMs)).toBe(4);
    expect(nextRung(2, budgetMs * 0.8, budgetMs)).toBe(2);
    expect(nextRung(2, budgetMs * 0.3, budgetMs)).toBe(1);
    const noise = noiseVolume(16);
    expect(noise).toHaveLength(16 ** 3);
    expect(noise).toEqual(noiseVolume(16));
  });
});

