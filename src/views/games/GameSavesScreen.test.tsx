import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import * as api from "../../api/tauri";
import { applyLanguageSetting } from "../../i18n";
import { closeScreen, initRouter, topScreen } from "../../nav/router";
import { Outlet } from "../../shell/Outlet";
import { games } from "../../state/appStore";
import type { GameRecord, SaveBackupEvent, SavePreview, SavesState } from "../../types";
import * as keyboard from "../../ui/keyboard";
import { dismissToast, toasts } from "../../ui/toast";
import { ConfirmDialog } from "../system/ConfirmDialog";
import { GameSavesScreen, startSaveBackupNotices } from "./GameSavesScreen";

const root = document.createElement("div");
const game = { id: "g1", title: "Nave Livre", provider: "manual" } as unknown as GameRecord;
const stats = { files: 2, bytes: 10, newest: 5, ignoredCacheFiles: 0, ignoredCustomFiles: 0, ignoredBytes: 0, likelyProgressFiles: 2 };
const preview = (over: Partial<SavePreview> = {}): SavePreview => ({
  files: 2,
  bytes: 10,
  newest: 5,
  sampleFiles: ["SaveGames/slot1.sav", "config.ini"],
  ignoredCacheFiles: 0,
  ignoredCustomFiles: 0,
  ignoredBytes: 0,
  likelyProgressFiles: 2,
  onlyCache: false,
  warning: null,
  ...over,
});
const state = (over: Partial<SavesState> = {}): SavesState => ({
  folders: [{ path: "C:\\S", stats, error: null }], auto: true, exclusions: [], driveConnected: true,
  backups: [{ id: "1.zip", createdAt: 1, reason: "manual", pc: "Sala", stats, hash: "h" }], ...over,
});
const button = (id: string) => [...root.querySelectorAll<HTMLButtonElement>("[data-focus-id]")].find((b) => b.dataset.focusId === id) ?? null;
const settle = () => act(async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); });
async function click(id: string) {
  expect(button(id), id).not.toBeNull();
  await act(async () => { button(id)!.click(); });
  await settle();
}
async function show() {
  initRouter("game-saves", { gameId: "g1" });
  await act(async () => render(<Outlet screens={{ "game-saves": GameSavesScreen, confirm: ConfirmDialog, settings: () => null }} />, root));
  await settle();
}

beforeEach(() => {
  applyLanguageSetting("pt-BR");
  document.body.append(root);
  games.value = [game];
  vi.spyOn(api, "savesState").mockResolvedValue(state());
  vi.spyOn(api, "previewSaves").mockResolvedValue(preview());
  vi.spyOn(api, "saveSuggestions").mockResolvedValue([]);
  vi.spyOn(api, "cloudSaves").mockResolvedValue([{ id: "c1", createdAt: 9, newest: 8, pc: "Quarto", size: 3, hash: "x" }]);
});
afterEach(() => {
  render(null, root);
  root.remove();
  toasts.peek().forEach((t) => dismissToast(t.id));
  games.value = [];
  vi.restoreAllMocks();
});

it("nunca troca saves mais novos sem uma segunda confirmação", async () => {
  const restore = vi.spyOn(api, "restoreSaves").mockResolvedValueOnce({ state: "newer", current: 20, backup: 8 }).mockResolvedValueOnce({ state: "done" });
  await show();
  await click("gs:c:c1");
  expect(restore).not.toHaveBeenCalled();
  await click("confirm:ok");
  expect(restore).toHaveBeenCalledExactlyOnceWith("g1", "c1", true, false);
  expect(root.textContent).toContain("Os saves deste PC são mais novos");
  await click("confirm:ok");
  expect(restore).toHaveBeenLastCalledWith("g1", "c1", true, true);
  expect(toasts.value.map((t) => t.title)).toEqual(["Saves restaurados"]);
});

it("num PC novo, pergunta a pasta antes de restaurar", async () => {
  vi.mocked(api.savesState).mockResolvedValue(state({ folders: [], backups: [] }));
  const restore = vi.spyOn(api, "restoreSaves").mockResolvedValueOnce({ state: "needsFolder", folders: ["C:\\Novo"] }).mockResolvedValueOnce({ state: "done" });
  const set = vi.spyOn(api, "setSaveFolders").mockResolvedValue();
  await show();
  expect(button("gs:now")?.disabled || button("gs:now")?.hasAttribute("data-disabled")).toBe(true);
  await click("gs:c:c1");
  await click("confirm:ok");
  expect(set).not.toHaveBeenCalled();
  expect(root.textContent).toContain("C:\\Novo");
  await click("confirm:ok");
  expect(set).toHaveBeenCalledExactlyOnceWith("g1", ["C:\\Novo"], true);
  expect(restore).toHaveBeenCalledTimes(2);
});

it("só usa uma pasta sugerida quando o usuário escolhe", async () => {
  vi.mocked(api.savesState).mockResolvedValue(state({ folders: [], auto: false }));
  vi.mocked(api.saveSuggestions).mockResolvedValue([{ path: "C:\\Achada", stats }]);
  const set = vi.spyOn(api, "setSaveFolders").mockResolvedValue();
  await show();
  expect(set).not.toHaveBeenCalled();
  await click("gs:s:C:\\Achada");
  expect(set).toHaveBeenCalledExactlyOnceWith("g1", ["C:\\Achada"], true);
});

it("guarda aqui mesmo quando o Drive falha, e avisa", async () => {
  vi.spyOn(api, "backupSaves").mockResolvedValue({ changed: true, cloud: { state: "failed", error: "Sem internet." } });
  await show();
  await click("gs:now");
  await click("confirm:ok");
  expect(toasts.value).toHaveLength(1);
  expect(toasts.value[0].title).toContain("não foi para o Google Drive");
});

it("mostra prévia com arquivos, tamanho, cache ignorado e alerta antes de confirmar backup", async () => {
  vi.mocked(api.previewSaves).mockResolvedValue(
    preview({
      files: 8,
      bytes: 2048,
      sampleFiles: ["a.png", "b.png", "c.png", "d.png", "e.png", "f.png", "g.png"],
      ignoredCacheFiles: 14,
      ignoredCustomFiles: 3,
      ignoredBytes: 1024 * 1024,
      likelyProgressFiles: 0,
      onlyCache: false,
      warning: "Nenhum arquivo típico de save/progresso foi identificado nesta pasta. Confira a lista antes de confirmar o backup.",
    }),
  );
  const doBackup = vi.spyOn(api, "backupSaves").mockResolvedValue({ changed: true, cloud: { state: "off" } });
  await show();
  await click("gs:now");
  expect(doBackup).not.toHaveBeenCalled();
  expect(root.textContent).toContain("Confirmar backup dos saves?");
  expect(root.textContent).toContain("8 arquivos");
  expect(root.textContent).toContain("2 KB");
  expect(root.textContent).toContain("14 de cache");
  expect(root.textContent).toContain("3 por exclusão personalizada");
  expect(root.textContent).toContain("1 MB");
  expect(root.textContent).toContain("Nenhum arquivo típico de save/progresso");
  expect(root.textContent).toContain("•\u00A0a.png");
  expect(root.textContent).toContain("… e mais 2 arquivos");
  const dialogBody = root.querySelector<HTMLElement>(".dialog-body");
  expect(dialogBody).not.toBeNull();
  await click("confirm:ok");
  expect(doBackup).toHaveBeenCalledExactlyOnceWith("g1");
  expect(toasts.value.map((t) => t.title)).toEqual(["Saves guardados"]);
});

it("bloqueia backup e exibe aviso claro quando a pasta só contém cache", async () => {
  vi.mocked(api.savesState).mockResolvedValue(
    state({
      folders: [
        {
          path: "C:\\Users\\PC\\AppData\\Local\\PushFPS",
          stats: { files: 0, bytes: 0, newest: null, ignoredCacheFiles: 27, ignoredCustomFiles: 0, ignoredBytes: 4096, likelyProgressFiles: 0 },
          error: null,
        },
      ],
    }),
  );
  vi.mocked(api.previewSaves).mockResolvedValue(
    preview({
      files: 0,
      bytes: 0,
      newest: null,
      sampleFiles: [],
      ignoredCacheFiles: 27,
      ignoredCustomFiles: 0,
      ignoredBytes: 4096,
      likelyProgressFiles: 0,
      onlyCache: true,
      warning: "Esta pasta só contém arquivos de cache ou ignorados — nenhum arquivo real de progresso foi encontrado.",
    }),
  );
  const doBackup = vi.spyOn(api, "backupSaves").mockResolvedValue({ changed: true, cloud: { state: "off" } });
  await show();
  expect(root.textContent).toContain("Só contém cache — nenhum progresso encontrado");
  expect(root.textContent).toContain("27 de cache ignorados");
  await click("gs:now");
  expect(doBackup).not.toHaveBeenCalled();
  expect(button("confirm:ok")).toBeNull();
  const alert = root.querySelector<HTMLElement>('[role="alert"]');
  expect(alert).not.toBeNull();
  expect(alert?.textContent).toContain("27 arquivos de cache ignorados");
  expect(alert?.textContent).toContain("0 arquivos de progresso");
  expect(toasts.value[0]?.kind).toBe("error");
  expect(toasts.value[0]?.title).toContain("só contém cache");
});

it("permite adicionar e remover exclusões personalizadas", async () => {
  let currentExclusions = ["*.bak"];
  const states = vi.spyOn(api, "savesState").mockImplementation(async () => state({ exclusions: [...currentExclusions] }));
  const setExcl = vi.spyOn(api, "setSaveExclusions").mockImplementation(async (_gameId, next) => {
    currentExclusions = [...next];
    return [...next];
  });
  vi.spyOn(keyboard, "askText").mockResolvedValueOnce("screenshots, pasta/temp");

  await show();
  expect(root.textContent).toContain("Exclusões personalizadas");
  expect(button("gs:ex:*.bak")).not.toBeNull();

  await click("gs:ex:add");
  expect(setExcl).toHaveBeenNthCalledWith(1, "g1", ["*.bak", "screenshots", "pasta/temp"]);
  expect(button("gs:ex:screenshots")).not.toBeNull();
  expect(button("gs:ex:pasta/temp")).not.toBeNull();

  await click("gs:ex:*.bak");
  expect(root.textContent).toContain("Remover esta exclusão?");
  await click("confirm:ok");
  expect(setExcl).toHaveBeenNthCalledWith(2, "g1", ["screenshots", "pasta/temp"]);
  expect(states).toHaveBeenCalledTimes(3);
  expect(button("gs:ex:*.bak")).toBeNull();
  expect(button("gs:ex:screenshots")).not.toBeNull();
});

it("depois de jogar, avisa só o que importa", async () => {
  let push!: (e: SaveBackupEvent) => void;
  vi.spyOn(api, "subscribeEvent").mockImplementation(async (_n, handler) => {
    push = handler as typeof push;
    return () => {};
  });
  const stop = startSaveBackupNotices();
  push({ title: "Nave", changed: false, error: null, cloud: { state: "sent" } });
  expect(toasts.value).toHaveLength(0);
  push({ title: "Nave", changed: true, error: null, cloud: { state: "sent" } });
  push({ title: "Nave", changed: false, error: "Pasta sumiu.", cloud: { state: "off" } });
  expect(toasts.value.map((t) => t.kind).sort()).toEqual(["error", "success"]);
  stop();
});

it("recarrega a conexão do Drive ao voltar dos Ajustes e após falha por sessão vencida", async () => {
  const states = vi
    .spyOn(api, "savesState")
    .mockResolvedValueOnce(state({ driveConnected: false }))
    .mockResolvedValueOnce(state({ driveConnected: true }))
    .mockResolvedValueOnce(state({ driveConnected: false }));
  const cloud = vi
    .spyOn(api, "cloudSaves")
    .mockRejectedValueOnce(new Error("A ligação com o Google Drive venceu."));
  await show();
  expect(button("gs:connect")).not.toBeNull();
  await click("gs:connect");
  expect(topScreen.peek().id).toBe("settings");
  await act(async () => { closeScreen(topScreen.peek().key); });
  await settle();
  await settle();
  // Returning from Settings refreshed savesState (connected -> true), cloudSaves failed,
  // and the failure handler refreshed savesState again (expired -> false) showing Connect.
  expect(states).toHaveBeenCalledTimes(3);
  expect(cloud).toHaveBeenCalledTimes(1);
  expect(button("gs:connect")).not.toBeNull();
});

it("desabilita Conectar Google Drive enquanto salva pasta e não rouba o foco para o rodapé", async () => {
  let resolveSet!: () => void;
  const pendingSet = new Promise<void>((resolve) => {
    resolveSet = resolve;
  });
  vi.mocked(api.savesState)
    .mockResolvedValueOnce(state({ folders: [], backups: [], driveConnected: false }))
    .mockResolvedValueOnce(state({ folders: [{ path: "C:\\NovaPasta", stats, error: null }], backups: [], driveConnected: false }));
  vi.spyOn(api, "pickFolder").mockResolvedValueOnce("C:\\NovaPasta");
  vi.spyOn(api, "setSaveFolders").mockImplementationOnce(() => pendingSet);

  await show();
  expect(button("gs:connect")?.hasAttribute("data-disabled")).toBe(false);

  await act(async () => {
    button("gs:pick")!.click();
  });
  await settle();

  // While busy, gs:connect must also be disabled so Outlet focus recovery cannot jump to the footer.
  expect(button("gs:connect")?.hasAttribute("data-disabled")).toBe(true);
  expect(button("gs:connect")?.hasAttribute("data-focused")).toBe(false);

  await act(async () => {
    resolveSet();
    await pendingSet;
  });
  await settle();
  expect(button("gs:f:C:\\NovaPasta")).not.toBeNull();
  expect(button("gs:connect")?.hasAttribute("data-focused")).toBe(false);
});

it("exibe backups locais em cartas empilhadas com data legível, selo Mais recente e navegação por controle", async () => {
  const now = Date.now();
  vi.mocked(api.savesState).mockResolvedValueOnce(
    state({
      backups: [
        { id: "old.zip", createdAt: now - 86_400_000, reason: "auto", pc: "Sala", stats, hash: "h0" },
        { id: "new.zip", createdAt: now - 60_000, reason: "manual", pc: "Sala", stats, hash: "h1" },
      ],
    }),
  );
  await show();

  const deck = root.querySelector(".save-deck[data-stacked]");
  expect(deck).not.toBeNull();
  const cards = [...deck!.querySelectorAll<HTMLButtonElement>(".save-card")];
  expect(cards).toHaveLength(2);
  // Newest backup is placed on top of the stack.
  expect(cards[0].dataset.focusId).toBe("gs:b:new.zip");
  expect(cards[0].hasAttribute("data-latest")).toBe(true);
  expect(cards[0].textContent).toContain("Mais recente");
  expect(cards[0].textContent).toContain("Hoje às");
  expect(cards[1].dataset.focusId).toBe("gs:b:old.zip");
  expect(cards[1].textContent).toContain("Ontem às");
});
