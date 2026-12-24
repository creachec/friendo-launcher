import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import * as api from "../../api/tauri";
import { closeScreen, initRouter, topScreen } from "../../nav/router";
import { Outlet } from "../../shell/Outlet";
import { games } from "../../state/appStore";
import type { GameRecord, SaveBackupEvent, SavesState } from "../../types";
import { dismissToast, toasts } from "../../ui/toast";
import { ConfirmDialog } from "../system/ConfirmDialog";
import { GameSavesScreen, startSaveBackupNotices } from "./GameSavesScreen";

const root = document.createElement("div");
const game = { id: "g1", title: "Nave Livre", provider: "manual" } as unknown as GameRecord;
const stats = { files: 2, bytes: 10, newest: 5 };
const state = (over: Partial<SavesState> = {}): SavesState => ({
  folders: [{ path: "C:\\S", stats, error: null }], auto: true, driveConnected: true,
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
  document.body.append(root);
  games.value = [game];
  vi.spyOn(api, "savesState").mockResolvedValue(state());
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
  expect(toasts.value).toHaveLength(1);
  expect(toasts.value[0].title).toContain("não foi para o Google Drive");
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
