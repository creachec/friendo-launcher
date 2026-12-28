import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import * as api from "../../api/tauri";
import { applyLanguageSetting } from "../../i18n";
import { initRouter, topScreen } from "../../nav/router";
import { Outlet } from "../../shell/Outlet";
import { modoGamer, settings } from "../../state/appStore";
import type { ModoGamerPreview, ModoGamerStatus } from "../../types";
import { dismissToast, toasts } from "../../ui/toast";
import { ConfirmDialog } from "./ConfirmDialog";
import { SettingsScreen } from "./SettingsScreen";

const root = document.createElement("div");

const samplePreview = (over: Partial<ModoGamerPreview> = {}): ModoGamerPreview => ({
  candidates: [
    { name: "OneDrive.exe", running: true, instanceCount: 1, ramMb: 180, selected: true, protected: false },
    { name: "Teams.exe", running: true, instanceCount: 2, ramMb: 340, selected: true, protected: false },
    { name: "Wallpaper64.exe", running: false, instanceCount: 0, ramMb: 0, selected: true, protected: false },
  ],
  runningSelectedCount: 2,
  estimatedRamMb: 520,
  protectedExamples: ["explorer.exe", "dwm.exe", "audiodg.exe", "friendo-launcher.exe", "Friendo Voice.exe"],
  wslShutdownEnabled: false,
  ...over,
});

const baseStatus = (over: Partial<ModoGamerStatus> = {}): ModoGamerStatus => ({
  enabled: false,
  active: false,
  suspendedProcesses: [],
  freedRamMb: 0,
  wslShutdownEnabled: false,
  targetProcesses: ["OneDrive.exe", "Teams.exe", "Wallpaper64.exe"],
  excludedProcesses: [],
  ...over,
});

const button = (id: string) => root.querySelector<HTMLButtonElement>(`[data-focus-id="${id}"]`);
const settle = () =>
  act(async () => {
    for (let i = 0; i < 6; i++) await Promise.resolve();
  });

async function click(id: string) {
  expect(button(id), id).not.toBeNull();
  await act(async () => {
    button(id)!.click();
  });
  await settle();
}

async function showSistema() {
  initRouter("settings", { section: "sistema" });
  await act(async () =>
    render(
      <Outlet
        screens={{
          settings: SettingsScreen,
          confirm: ConfirmDialog,
          keyboard: () => null,
        }}
      />,
      root,
    ),
  );
  await settle();
}

beforeEach(() => {
  applyLanguageSetting("pt-BR");
  document.body.append(root);
  settings.value = api.createDefaultShellSettings();
  modoGamer.value = baseStatus();
  vi.spyOn(api, "saveSettings").mockImplementation(async (next) => next);
  vi.spyOn(api, "getModoGamerStatus").mockImplementation(async () => modoGamer.peek());
  vi.spyOn(api, "previewModoGamer").mockResolvedValue(samplePreview());
});

afterEach(() => {
  act(() => render(null, root));
  root.remove();
  settings.value = api.createDefaultShellSettings();
  modoGamer.value = baseStatus();
  for (const t of toasts.peek()) dismissToast(t.id);
  vi.restoreAllMocks();
});

it("lista processos do previewModoGamer com status de execução, RAM e aviso de processos protegidos", async () => {
  await showSistema();

  expect(root.textContent).toContain(
    "Processos essenciais (Windows, drivers de vídeo/áudio, Friendo Launcher e Friendo Voice) são sempre protegidos e nunca encerrados.",
  );

  const onedrive = button("sy:mg:onedrive-exe");
  const teams = button("sy:mg:teams-exe");
  const wallpaper = button("sy:mg:wallpaper64-exe");

  expect(onedrive?.textContent).toContain("OneDrive.exe");
  expect(onedrive?.textContent).toContain("Em execução · 180 MB");
  expect(onedrive?.getAttribute("aria-checked")).toBe("true");

  expect(teams?.textContent).toContain("Teams.exe");
  expect(teams?.textContent).toContain("Em execução (2 instâncias) · 340 MB");
  expect(teams?.getAttribute("aria-checked")).toBe("true");

  expect(wallpaper?.textContent).toContain("Wallpaper64.exe");
  expect(wallpaper?.textContent).toContain("Fechado agora");
  expect(wallpaper?.getAttribute("aria-checked")).toBe("true");
});

it("permite desmarcar um processo específico e persiste em settings e configureModoGamer", async () => {
  const configureSpy = vi.spyOn(api, "configureModoGamer").mockImplementation(async (enabled, wsl, excluded) =>
    baseStatus({ enabled, wslShutdownEnabled: wsl, excludedProcesses: excluded }),
  );
  const previewSpy = vi.spyOn(api, "previewModoGamer");
  previewSpy.mockResolvedValueOnce(samplePreview());
  previewSpy.mockResolvedValueOnce(
    samplePreview({
      candidates: [
        { name: "OneDrive.exe", running: true, instanceCount: 1, ramMb: 180, selected: true, protected: false },
        { name: "Teams.exe", running: true, instanceCount: 2, ramMb: 340, selected: false, protected: false },
        { name: "Wallpaper64.exe", running: false, instanceCount: 0, ramMb: 0, selected: true, protected: false },
      ],
      runningSelectedCount: 1,
      estimatedRamMb: 180,
    }),
  );

  await showSistema();
  await click("sy:mg:teams-exe");

  expect(button("sy:mg:teams-exe")?.getAttribute("aria-checked")).toBe("false");
  expect(settings.value.modoGamerExcludedProcesses).toEqual(["Teams.exe"]);
  expect(api.saveSettings).toHaveBeenCalledWith(
    expect.objectContaining({ modoGamerExcludedProcesses: ["Teams.exe"] }),
  );
  expect(configureSpy).toHaveBeenCalledWith(false, false, ["Teams.exe"]);
});

it("Ligar agora abre confirmação explícita listando processos antes de ativar e nunca ativa sem confirmar", async () => {
  const activateSelected = vi.spyOn(api, "activateModoGamerWithSelection").mockResolvedValue(
    baseStatus({
      enabled: true,
      active: true,
      suspendedProcesses: ["OneDrive.exe", "Teams.exe"],
      freedRamMb: 520,
    }),
  );
  const toggleBoost = vi.spyOn(api, "toggleModoGamerBoost").mockResolvedValue(baseStatus());

  await showSistema();
  await click("sy:boostnow");

  // Must open confirmation dialog without activating anything yet!
  expect(topScreen.value.id).toBe("confirm");
  expect(activateSelected).not.toHaveBeenCalled();
  expect(toggleBoost).not.toHaveBeenCalled();
  expect(root.textContent).toContain("Ligar Modo Gamer agora?");
  expect(root.textContent).toContain("OneDrive.exe (180 MB)");
  expect(root.textContent).toContain("Teams.exe (340 MB)");
  expect(root.textContent).toContain("pausados de forma reversível");
  expect(root.textContent).toContain("restaurados automaticamente");

  // Cancelling keeps Modo Gamer off.
  await click("confirm:cancel");
  expect(activateSelected).not.toHaveBeenCalled();
  expect(modoGamer.value.active).toBe(false);

  // Confirming activates with the selected processes and reveals restore action.
  await click("sy:boostnow");
  await click("confirm:ok");
  expect(activateSelected).toHaveBeenCalledExactlyOnceWith(["OneDrive.exe", "Teams.exe", "Wallpaper64.exe"]);
  expect(modoGamer.value.active).toBe(true);
  expect(button("sy:boostnow")?.textContent).toContain("Desligar e restaurar agora");
  expect(button("sy:boostnow")?.textContent).toContain("2 processos pausados: OneDrive.exe, Teams.exe");
  expect(button("sy:boostnow")?.textContent).toContain("520 MB livres");

  // Clicking restore turns Modo Gamer off cleanly.
  await click("sy:boostnow");
  expect(toggleBoost).toHaveBeenCalledExactlyOnceWith(false);
  expect(modoGamer.value.active).toBe(false);
});

it("omite processo desmarcado na confirmação e informa quando o desligamento do WSL está ativo", async () => {
  vi.spyOn(api, "configureModoGamer").mockImplementation(async (enabled, wsl, excluded) =>
    baseStatus({ enabled, wslShutdownEnabled: wsl, excludedProcesses: excluded }),
  );
  const previewSpy = vi.spyOn(api, "previewModoGamer");
  const finalPreview = samplePreview({
    candidates: [
      { name: "OneDrive.exe", running: true, instanceCount: 1, ramMb: 180, selected: true, protected: false },
      { name: "Teams.exe", running: true, instanceCount: 2, ramMb: 340, selected: false, protected: false },
      { name: "Wallpaper64.exe", running: false, instanceCount: 0, ramMb: 0, selected: true, protected: false },
    ],
    runningSelectedCount: 1,
    estimatedRamMb: 180,
    wslShutdownEnabled: true,
  });
  previewSpy
    .mockResolvedValueOnce(samplePreview())
    .mockResolvedValueOnce(
      samplePreview({
        candidates: [
          { name: "OneDrive.exe", running: true, instanceCount: 1, ramMb: 180, selected: true, protected: false },
          { name: "Teams.exe", running: true, instanceCount: 2, ramMb: 340, selected: false, protected: false },
          { name: "Wallpaper64.exe", running: false, instanceCount: 0, ramMb: 0, selected: true, protected: false },
        ],
        runningSelectedCount: 1,
        estimatedRamMb: 180,
      }),
    )
    .mockResolvedValue(finalPreview);
  const activateSelected = vi.spyOn(api, "activateModoGamerWithSelection").mockResolvedValue(
    baseStatus({
      enabled: true,
      active: true,
      wslShutdownEnabled: true,
      suspendedProcesses: ["OneDrive.exe"],
      excludedProcesses: ["Teams.exe"],
      freedRamMb: 180,
    }),
  );

  await showSistema();
  await click("sy:mg:teams-exe");
  await click("sy:wsl");
  await click("sy:boostnow");

  expect(topScreen.value.id).toBe("confirm");
  expect(root.textContent).toContain("OneDrive.exe (180 MB)");
  expect(root.textContent).not.toContain("Teams.exe (340 MB)");
  expect(root.textContent).toContain("wsl --shutdown");

  await click("confirm:ok");
  expect(activateSelected).toHaveBeenCalledExactlyOnceWith(["OneDrive.exe", "Wallpaper64.exe"]);
});

it("ignora resposta antiga de previewModoGamer e mostra erro com tentar novamente se a prévia falhar", async () => {
  vi.spyOn(api, "configureModoGamer").mockImplementation(async (enabled, wsl, excluded) =>
    baseStatus({ enabled, wslShutdownEnabled: wsl, excludedProcesses: excluded }),
  );
  let resolveStale!: (p: ModoGamerPreview) => void;
  const stalePromise = new Promise<ModoGamerPreview>((res) => {
    resolveStale = res;
  });

  const previewSpy = vi.spyOn(api, "previewModoGamer");
  previewSpy
    .mockRejectedValueOnce(new Error("falha temporária"))
    .mockResolvedValueOnce(samplePreview())
    .mockReturnValueOnce(stalePromise)
    .mockResolvedValueOnce(
      samplePreview({
        candidates: [
          { name: "OneDrive.exe", running: true, instanceCount: 1, ramMb: 180, selected: false, protected: false },
          { name: "Teams.exe", running: true, instanceCount: 2, ramMb: 340, selected: false, protected: false },
          { name: "Wallpaper64.exe", running: false, instanceCount: 0, ramMb: 0, selected: true, protected: false },
        ],
        runningSelectedCount: 0,
        estimatedRamMb: 0,
      }),
    );

  await showSistema();
  expect(root.textContent).toContain("Não foi possível carregar os processos");
  expect(root.textContent).not.toContain("Verificando processos em execução…");

  await click("sy:mg:retry");
  expect(button("sy:mg:onedrive-exe")?.getAttribute("aria-checked")).toBe("true");

  // Uncheck OneDrive (triggers stalePromise), then uncheck Teams (resolves immediately).
  await click("sy:mg:onedrive-exe");
  await click("sy:mg:teams-exe");

  // Resolve the older response that still had Teams selected: it must NOT re-select Teams!
  await act(async () => {
    resolveStale(
      samplePreview({
        candidates: [
          { name: "OneDrive.exe", running: true, instanceCount: 1, ramMb: 180, selected: false, protected: false },
          { name: "Teams.exe", running: true, instanceCount: 2, ramMb: 340, selected: true, protected: false },
          { name: "Wallpaper64.exe", running: false, instanceCount: 0, ramMb: 0, selected: true, protected: false },
        ],
        runningSelectedCount: 1,
        estimatedRamMb: 340,
      }),
    );
    await Promise.resolve();
  });
  await settle();

  expect(button("sy:mg:teams-exe")?.getAttribute("aria-checked")).toBe("false");
  expect(button("sy:mg:onedrive-exe")?.getAttribute("aria-checked")).toBe("false");
});
