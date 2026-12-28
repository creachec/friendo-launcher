import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import type { ActiveGameSession, GameRecord, SessionLaunchFailure } from "../../types";
import type { ScreenEntry } from "../../nav/router";
import { applyLanguageSetting } from "../../i18n";
import { initRouter } from "../../nav/router";
import { activeSession, games, notifications } from "../../state/appStore";
import { StandbyScreen } from "./StandbyScreen";
import { launchingGameId, playGame } from "./gameActions";
import type { ConfirmParams } from "../system/ConfirmDialog";

const STANDBY_ENTRY: ScreenEntry = {
  key: "standby#test",
  id: "standby",
  params: {},
  overlay: false,
};

function makeSession(overrides: Partial<ActiveGameSession> = {}): ActiveGameSession {
  return {
    sessionId: "sess-1",
    gameId: "emu:switch:tricky",
    gameTitle: "Tricky Towers",
    provider: "emulator",
    platformId: "switch",
    startedAt: Date.now() - 2_000,
    elapsedMs: 2_000,
    standbyActive: true,
    standbyRssMb: 32,
    achievementsAtStart: 0,
    achievementsNow: 0,
    screenshotsCount: 0,
    missedAlertsCount: 0,
    modoGamerActive: false,
    loadingStage: "running",
    loadingNote: null,
    ...overrides,
  };
}

function makeGame(overrides: Partial<GameRecord> = {}): GameRecord {
  return {
    id: "emu:switch:tricky",
    provider: "emulator",
    providerGameId: "switch:tricky",
    platformId: "switch",
    platformLabel: "Nintendo Switch",
    title: "Tricky Towers",
    sortKey: "tricky towers",
    executablePath: "E:\\ROMS Switch\\Tricky Towers.nsz",
    emulatorId: "eden",
    playCount: 0,
    playTimeMs: 0,
    favorite: false,
    hidden: false,
    linkedGameIds: [],
    discPaths: [],
    screenshots: [],
    genres: [],
    artAlignX: 0.5,
    artAlignY: 0.5,
    artZoom: 1,
    achievementsUnlocked: 0,
    achievementsTotal: 0,
    masteredHardcore: false,
    scrapeState: "local",
    addedAt: 1_700_000_000_000,
    lastSeenAt: 1_700_000_000_000,
    ...overrides,
  };
}

describe("StandbyScreen: feedback de abertura e carregamento", () => {
  let host: HTMLDivElement;

  beforeEach(() => {
    applyLanguageSetting("pt-BR");
    host = document.createElement("div");
    document.body.appendChild(host);
    initRouter("home");
    activeSession.value = null;
  });

  afterEach(() => {
    act(() => render(null, host));
    host.remove();
    activeSession.value = null;
  });

  it("exibe estado launching com progress indeterminado acessível e nota inicial", () => {
    activeSession.value = makeSession({
      loadingStage: "launching",
      loadingNote: "Aguardando a Steam abrir o jogo…",
      elapsedMs: 1_500,
    });

    act(() => {
      render(<StandbyScreen entry={STANDBY_ENTRY} />, host);
    });

    expect(host.textContent).toContain("Abrindo o jogo…");
    expect(host.textContent).toContain("Aguardando a Steam abrir o jogo…");
    const bar = host.querySelector<HTMLProgressElement>("progress.standby-progress");
    expect(bar).not.toBeNull();
    expect(bar?.hasAttribute("value")).toBe(false);
    expect(bar?.getAttribute("aria-label")).toContain("Tricky Towers");
    expect(bar?.hasAttribute("tabindex")).toBe(false);
    expect(host.querySelector("[aria-live]")).toBeNull();
  });

  it("exibe estado loading com nota de HD e aviso amigável após 12s de carregamento", () => {
    activeSession.value = makeSession({
      loadingStage: "loading",
      loadingNote: "Carregando o jogo… Jogos em HD podem levar alguns instantes.",
      startedAt: Date.now() - 15_000,
      elapsedMs: 15_000,
    });

    act(() => {
      render(<StandbyScreen entry={STANDBY_ENTRY} />, host);
    });

    expect(host.textContent).toContain("Carregando…");
    expect(host.textContent).toContain("Carregando o jogo… Jogos em HD podem levar alguns instantes.");
    expect(host.textContent).toContain("Ainda carregando…");
    expect(host.querySelector("progress.standby-progress")).not.toBeNull();
  });

  it("exibe Jogando agora sem barra de progresso no estado running ou omitido", () => {
    activeSession.value = makeSession({
      loadingStage: "running",
      loadingNote: null,
    });

    act(() => {
      render(<StandbyScreen entry={STANDBY_ENTRY} />, host);
    });

    expect(host.textContent).toContain("Jogando agora");
    expect(host.querySelector("progress.standby-progress")).toBeNull();

    const legacy = makeSession();
    delete legacy.loadingStage;
    activeSession.value = legacy;
    act(() => {
      render(<StandbyScreen entry={STANDBY_ENTRY} />, host);
    });
    expect(host.textContent).toContain("Jogando agora");
    expect(host.querySelector("progress.standby-progress")).toBeNull();
  });
});

describe("gameActions: launchingGameId e proteção de pré-voo em playGame", () => {
  beforeEach(() => {
    initRouter("home");
    launchingGameId.value = null;
    activeSession.value = null;
    notifications.value = [];
    games.value = [];
  });

  afterEach(() => {
    vi.restoreAllMocks();
    launchingGameId.value = null;
    activeSession.value = null;
    notifications.value = [];
    games.value = [];
  });

  it("bloqueia duplo clique enquanto playGame está em andamento e limpa launchingGameId ao finalizar", async () => {
    vi.resetModules();
    let releaseLaunch!: (session: ActiveGameSession | null) => void;
    const pendingLaunch = new Promise<ActiveGameSession | null>((resolve) => {
      releaseLaunch = resolve;
    });
    const launchSpy = vi.fn(() => pendingLaunch);

    vi.doMock("../../state/appStore", async () => {
      const actual = await vi.importActual<typeof import("../../state/appStore")>("../../state/appStore");
      return {
        ...actual,
        launchGameWithHandoff: launchSpy,
      };
    });

    try {
      const actions = await import("./gameActions");
      const game = makeGame();

      const first = actions.playGame(game);
      expect(actions.launchingGameId.value).toBe(game.id);

      // Second trigger while first launch is in flight must be ignored.
      const second = actions.playGame(game);
      await second;
      expect(launchSpy).toHaveBeenCalledTimes(1);

      releaseLaunch(makeSession({ loadingStage: "launching" }));
      await first;
      expect(actions.launchingGameId.value).toBeNull();
    } finally {
      vi.doUnmock("../../state/appStore");
      vi.resetModules();
    }
  });

  it("abre diálogo com botão Conferir emuladores quando o pré-voo do emulador falha", async () => {
    vi.resetModules();
    const preflightError =
      '@@i18n:err.emulator.nsz_unsupported|{"ext":"nsz","emulator":"Eden / Yuzu"}';

    vi.doMock("../../api/tauri", async () => {
      const actual = await vi.importActual<typeof import("../../api/tauri")>("../../api/tauri");
      return {
        ...actual,
        launchGame: vi.fn(async () => {
          throw new Error(preflightError);
        }),
      };
    });

    try {
      const store = await import("../../state/appStore");
      const i18n = await import("../../i18n");
      i18n.applyLanguageSetting("pt-BR");
      const router = await import("../../nav/router");
      const actions = await import("./gameActions");
      const game = makeGame();

      router.initRouter("home");
      store.games.value = [game];
      store.notifications.value = [];

      await actions.playGame(game);

      expect(actions.launchingGameId.value).toBeNull();
      const top = router.topScreen.value;
      expect(top.id).toBe("confirm");
      const params = top.params as unknown as ConfirmParams;
      expect(params.title).toContain("Tricky Towers");
      expect(params.body).toContain(".nsz");
      expect(params.confirmLabel).toBe("Conferir emuladores");

      await params.onConfirm();
      expect(router.topScreen.value.id).toBe("settings");
      expect(router.topScreen.value.params).toEqual({ section: "bibliotecas" });
    } finally {
      vi.doUnmock("../../api/tauri");
      vi.resetModules();
    }
  });

  it("não exibe toast duplicado de IPC ou notificação launch-err quando o diálogo Falha ao abrir aparece", async () => {
    vi.resetModules();
    let ipcListener: ((report: { command: string; message: string; at: number }) => void) | null = null;
    const preflightError = 'Arquivo da ROM não encontrado em "E:\\ROMS Switch\\Tricky Towers.nsz".';

    const game = makeGame();
    let ipcDelivered = false;
    const launchSpy = vi.fn(async () => {
      expect(ipcListener).not.toBeNull();
      ipcListener!({ command: "launch_game", message: preflightError, at: Date.now() });
      ipcDelivered = true;
      throw new Error(preflightError);
    });

    vi.doMock("../../api/tauri", async () => {
      const actual = await vi.importActual<typeof import("../../api/tauri")>("../../api/tauri");
      return {
        ...actual,
        getSettings: vi.fn(async () => ({ ...actual.createDefaultShellSettings(), onboardingComplete: true })),
        listGames: vi.fn(async () => [game]),
        listCustomThemes: vi.fn(async () => []),
        listNotifications: vi.fn(async () => []),
        getActiveSession: vi.fn(async () => null),
        subscribeEvent: vi.fn(async () => () => {}),
        onIpcError: vi.fn((cb: (report: { command: string; message: string; at: number }) => void) => {
          ipcListener = cb;
          return () => {
            ipcListener = null;
          };
        }),
        launchGame: launchSpy,
      };
    });

    vi.doMock("../../audio/soundEngine", async () => {
      const actual = await vi.importActual<typeof import("../../audio/soundEngine")>("../../audio/soundEngine");
      return {
        ...actual,
        soundEngine: {
          ...actual.soundEngine,
          fadeOutAndRememberPosition: vi.fn(() => undefined),
          resumeExactPosition: vi.fn(),
          playLaunch: vi.fn(),
          playError: vi.fn(),
          setSoundPack: vi.fn(),
          setVolumes: vi.fn(),
          startAmbientBgm: vi.fn(),
          stopAmbientBgm: vi.fn(),
          playOpen: vi.fn(),
          playClose: vi.fn(),
          playBack: vi.fn(),
          playConfirm: vi.fn(),
          playTick: vi.fn(),
        },
      };
    });

    const host = document.createElement("div");
    document.body.appendChild(host);
    try {
      const store = await import("../../state/appStore");
      const router = await import("../../nav/router");
      const toastMod = await import("../../ui/toast");
      const actions = await import("./gameActions");
      const { Shell } = await import("../../shell/Shell");

      router.initRouter("home");
      store.bootDone.value = true;
      store.games.value = [game];
      store.notifications.value = [];
      toastMod.toasts.peek().forEach((t) => toastMod.dismissToast(t.id));

      await act(async () => {
        render(<Shell />, host);
        for (let i = 0; i < 12; i++) await Promise.resolve();
      });

      expect(ipcListener).not.toBeNull();

      await act(async () => {
        await actions.playGame(game);
        for (let i = 0; i < 6; i++) await Promise.resolve();
      });

      expect(launchSpy).toHaveBeenCalledTimes(1);
      expect(ipcDelivered).toBe(true);
      expect(router.topScreen.value.id).toBe("confirm");
      expect(toastMod.toasts.value.some((t) => t.title === "Algo deu errado")).toBe(false);
      expect(toastMod.toasts.value.some((t) => t.id.startsWith("launch-err-"))).toBe(false);
      expect(toastMod.toasts.value.some((t) => t.id === "launch-opening")).toBe(false);
    } finally {
      act(() => render(null, host));
      host.remove();
      vi.doUnmock("../../api/tauri");
      vi.doUnmock("../../audio/soundEngine");
      vi.resetModules();
    }
  }, 30_000);
});

describe("Shell: tratamento do evento session-launch-failed", () => {
  it("fecha standby, retoma áudio, toca som de erro e abre diálogo com detalhe de crash", async () => {
    vi.resetModules();
    const listeners = new Map<string, (payload: unknown) => void>();
    const resumeSpy = vi.fn();
    const errorSfxSpy = vi.fn();

    vi.doMock("../../api/tauri", async () => {
      const actual = await vi.importActual<typeof import("../../api/tauri")>("../../api/tauri");
      return {
        ...actual,
        subscribeEvent: vi.fn(async (event: string, cb: (payload: unknown) => void) => {
          listeners.set(event, cb);
          return () => {
            listeners.delete(event);
          };
        }),
      };
    });

    vi.doMock("../../audio/soundEngine", async () => {
      const actual = await vi.importActual<typeof import("../../audio/soundEngine")>("../../audio/soundEngine");
      return {
        ...actual,
        soundEngine: {
          ...actual.soundEngine,
          resumeExactPosition: resumeSpy,
          playError: errorSfxSpy,
          setSoundPack: vi.fn(),
          setVolumes: vi.fn(),
          startAmbientBgm: vi.fn(),
          stopAmbientBgm: vi.fn(),
          playOpen: vi.fn(),
          playClose: vi.fn(),
          playBack: vi.fn(),
          playConfirm: vi.fn(),
          playTick: vi.fn(),
        },
      };
    });

    const host = document.createElement("div");
    document.body.appendChild(host);
    try {
      const store = await import("../../state/appStore");
      const i18n = await import("../../i18n");
      i18n.applyLanguageSetting("pt-BR");
      const router = await import("../../nav/router");
      const { Shell } = await import("../../shell/Shell");

      router.initRouter("home");
      store.bootDone.value = true;
      store.activeSession.value = makeSession({ loadingStage: "loading" });

      await act(async () => {
        render(<Shell />, host);
        await Promise.resolve();
        await Promise.resolve();
      });

      const failHandler = listeners.get("session-launch-failed");
      expect(failHandler).toBeDefined();

      const failure: SessionLaunchFailure = {
        gameId: "emu:switch:tricky",
        gameTitle: "Tricky Towers",
        provider: "emulator",
        emulatorId: "eden",
        emulatorName: "Eden / Yuzu",
        exitCode: 0xc0000005,
        durationMs: 5_200,
        reason: "Eden / Yuzu fechou inesperadamente após 5.2s (0xC0000005 — falha de acesso à memória / crash).",
        hint: "Confira as configurações do emulador em Ajustes › Bibliotecas.",
        isNsz: true,
        missingRom: true,
      };

      await act(async () => {
        failHandler?.(failure);
        await Promise.resolve();
      });

      expect(store.activeSession.value).toBeNull();
      expect(resumeSpy).toHaveBeenCalledTimes(1);
      expect(errorSfxSpy).toHaveBeenCalledTimes(1);
      expect(router.screenStack.value.some((e) => e.id === "standby")).toBe(false);
      expect(router.topScreen.value.id).toBe("confirm");

      const params = router.topScreen.value.params as unknown as ConfirmParams;
      expect(params.title).toBe("Falha ao abrir Tricky Towers");
      expect(params.body).toContain("0xC0000005");
      expect(params.body).toContain("Ajustes › Bibliotecas");
      expect(params.confirmLabel).toBe("Conferir emuladores");

      await act(async () => {
        await params.onConfirm();
      });
      expect(router.topScreen.value.id).toBe("settings");
      expect(router.topScreen.value.params).toEqual({ section: "bibliotecas" });
    } finally {
      act(() => render(null, host));
      host.remove();
      vi.doUnmock("../../api/tauri");
      vi.doUnmock("../../audio/soundEngine");
      vi.resetModules();
    }
  }, 30_000);
});
