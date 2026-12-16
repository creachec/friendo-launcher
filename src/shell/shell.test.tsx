import { afterEach, describe, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import { BootSplash } from "../views/BootSplash";

describe("BootSplash: loading direto sem flash de menu genérico", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("aguarda a hidratação antes de exibir botão de pular ou concluir o boot", () => {
    vi.useFakeTimers();
    const onComplete = vi.fn();
    const host = document.createElement("div");
    document.body.appendChild(host);
    try {
      act(() => {
        render(<BootSplash hydrated={false} displayName="Jogador" welcomeVoiceCueEnabled={false} onComplete={onComplete} />, host);
      });
      const splash = host.querySelector("[data-boot-splash]");
      expect(splash?.getAttribute("data-hydrated")).toBe("false");
      expect(host.querySelector("button")).toBeNull();

      // Even if hydration takes several seconds, boot must not finish prematurely.
      act(() => { vi.advanceTimersByTime(5000); });
      expect(onComplete).not.toHaveBeenCalled();

      // Once hydrated, skip button appears and skipTick from controller finishes boot once.
      act(() => {
        render(
          <BootSplash hydrated displayName="Jogador" welcomeVoiceCueEnabled={false} skipTick={0} onComplete={onComplete} />,
          host,
        );
      });
      expect(host.querySelector("[data-boot-splash]")?.getAttribute("data-hydrated")).toBe("true");
      expect(host.querySelector("button")).not.toBeNull();

      act(() => {
        render(
          <BootSplash hydrated displayName="Jogador" welcomeVoiceCueEnabled={false} skipTick={1} onComplete={onComplete} />,
          host,
        );
      });
      act(() => { vi.advanceTimersByTime(200); });
      expect(onComplete).toHaveBeenCalledTimes(1);
    } finally {
      act(() => render(null, host));
      host.remove();
    }
  });
});

describe("Shell: não renderiza menu genérico antes de hidratar tema e biblioteca", () => {
  it("monta somente a tela de loading enquanto hydrateStoreFromBackend está pendente", async () => {
    vi.resetModules();
    let releaseHydration!: () => void;
    const pendingHydration = new Promise<void>((resolve) => {
      releaseHydration = resolve;
    });

    vi.doMock("../state/appStore", async () => {
      const actual = await vi.importActual<typeof import("../state/appStore")>("../state/appStore");
      return {
        ...actual,
        hydrateStoreFromBackend: vi.fn(() => pendingHydration),
      };
    });

    const { Shell } = await import("./Shell");
    const host = document.createElement("div");
    document.body.appendChild(host);
    try {
      await act(async () => {
        render(<Shell />, host);
        await Promise.resolve();
      });

      // Frame 0: straight to BootSplash loading screen — zero generic Home/Outlet/HintBar/Backdrop flash!
      expect(host.querySelector("[data-boot-splash]")).not.toBeNull();
      expect(host.querySelector("[data-boot-splash]")?.getAttribute("data-hydrated")).toBe("false");
      expect(host.querySelector(".screen")).toBeNull();
      expect(host.querySelector(".hints")).toBeNull();
      expect(host.querySelector(".bg-layer")).toBeNull();

      // Release hydration -> BootSplash transitions smoothly into hydrated state while real screens mount underneath.
      await act(async () => {
        releaseHydration();
        await pendingHydration;
        await Promise.resolve();
      });
      expect(host.querySelector("[data-boot-splash]")?.getAttribute("data-hydrated")).toBe("true");
      expect(host.querySelector(".screen")).not.toBeNull();
    } finally {
      act(() => render(null, host));
      host.remove();
      vi.doUnmock("../state/appStore");
      vi.resetModules();
    }
  });

  it("marca bootDone automaticamente após hidratação quando bootAnimationEnabled está desativado", async () => {
    vi.resetModules();
    let releaseHydration!: () => void;
    const pendingHydration = new Promise<void>((resolve) => {
      releaseHydration = resolve;
    });

    vi.doMock("../state/appStore", async () => {
      const actual = await vi.importActual<typeof import("../state/appStore")>("../state/appStore");
      return {
        ...actual,
        hydrateStoreFromBackend: vi.fn(async () => {
          await pendingHydration;
          actual.settings.value = { ...actual.settings.value, bootAnimationEnabled: false };
        }),
      };
    });

    const store = await import("../state/appStore");
    store.bootDone.value = false;
    const { Shell } = await import("./Shell");
    const host = document.createElement("div");
    document.body.appendChild(host);
    try {
      await act(async () => {
        render(<Shell />, host);
        await Promise.resolve();
      });

      expect(host.querySelector("[data-boot-splash]")).not.toBeNull();
      expect(store.bootDone.value).toBe(false);

      await act(async () => {
        releaseHydration();
        await pendingHydration;
        await Promise.resolve();
        await Promise.resolve();
      });

      expect(host.querySelector("[data-boot-splash]")).toBeNull();
      expect(store.bootDone.value).toBe(true);
      expect(host.querySelector(".screen")).not.toBeNull();
    } finally {
      act(() => render(null, host));
      host.remove();
      vi.doUnmock("../state/appStore");
      vi.resetModules();
    }
  });
});
