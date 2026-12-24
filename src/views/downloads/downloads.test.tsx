import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import * as api from "../../api/tauri";
import { initRouter, topScreen } from "../../nav/router";
import { Outlet } from "../../shell/Outlet";
import { games } from "../../state/appStore";
import { downloadDetail, downloadPercent, downloads, downloadSources, formatBytes, startDownloads } from "../../state/downloads";
import type { DownloadItem, DownloadOption, DownloadsSnapshot, GameRecord } from "../../types";
import { MenuSheet } from "../../ui/MenuSheet";
import { dismissToast, toasts } from "../../ui/toast";
import { settleText } from "../../ui/keyboard";
import { ConfirmDialog } from "../system/ConfirmDialog";
import { GamePage } from "../games/GamePage";
import { DownloadFilesScreen, DownloadOptionsScreen, DownloadsScreen } from "./DownloadsScreen";

const root = document.createElement("div");
const GB = 1024 ** 3;
const item = (over: Partial<DownloadItem> = {}): DownloadItem => ({
  id: "d1", title: "Nave Livre", gameId: null, sourceName: "Livres", kind: "direct", label: "example.org", password: null,
  status: "downloading", checking: false, error: null, pageUrl: null, folder: null, doneBytes: GB, totalBytes: 4 * GB,
  speed: 10 * 1024 ** 2, peers: 0, finishedAt: null, libraryGameId: null, ...over,
});
const snapshot = (items: DownloadItem[]): DownloadsSnapshot => ({ items, folder: "D:\\Jogos", maxActive: 1, freeBytes: null });
const option: DownloadOption = {
  sourceId: "s1", sourceName: "Livres", index: 3, title: "Nave Livre v1.2", fileSize: "4 GB", uploadedAt: Date.UTC(2026, 0, 2), platform: null,
  mirrors: [
    { kind: "torrent", label: "Torrent", parts: 1, url: null },
    { kind: "page", label: "gofile.io", parts: 1, url: "https://gofile.io/d/x" },
  ],
};
const source = { id: "s1", url: "https://example.org/f.json", name: "Livres", count: 2, addedAt: 1, updatedAt: 1, error: null };
const game = { id: "g1", title: "Nave Livre", provider: "manual", platformLabel: "PC", genres: [], screenshots: [], scrapeState: "scraped", addedAt: 1 } as unknown as GameRecord;

const button = (id: string) => root.querySelector<HTMLButtonElement>(`[data-focus-id="${id}"]`);
const settle = () => act(async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); });
async function click(id: string) {
  expect(button(id), id).not.toBeNull();
  await act(async () => { button(id)!.click(); });
  await settle();
}
/** Answers the on-screen keyboard. */
async function type(text: string) {
  expect(topScreen.peek().id).toBe("keyboard");
  await act(async () => { settleText(String(topScreen.peek().params.reqId), text); });
  await settle();
}
async function show(route: string, params: Record<string, unknown> = {}) {
  initRouter(route, params);
  await act(async () => render(<Outlet screens={{
    downloads: DownloadsScreen, "download-options": DownloadOptionsScreen, "download-files": DownloadFilesScreen,
    game: GamePage, menu: MenuSheet, confirm: ConfirmDialog, keyboard: () => null,
  }} />, root));
  await settle();
}

beforeEach(() => {
  document.body.append(root);
  games.value = [game];
  vi.spyOn(api, "listDownloads").mockImplementation(async () => downloads.peek());
  vi.spyOn(api, "listDownloadSources").mockImplementation(async () => downloadSources.peek());
  vi.spyOn(api, "refreshDownloadSources").mockImplementation(async () => downloadSources.peek());
  vi.spyOn(api, "controlDownload").mockResolvedValue();
});
afterEach(() => {
  act(() => render(null, root));
  root.remove();
  games.value = [];
  downloads.value = snapshot([]);
  downloadSources.value = [];
  for (const t of toasts.peek()) dismissToast(t.id);
  vi.restoreAllMocks();
});

it("descreve o andamento sem prometer 100% antes do fim", () => {
  expect(formatBytes(1536)).toBe("2 KB");
  expect(formatBytes(1.5 * GB)).toBe("1,5 GB");
  expect(downloadDetail(item())).toBe("1 GB de 4 GB · 10 MB/s · faltam 6 min · Livres");
  expect(downloadDetail(item({ kind: "torrent", checking: true, speed: 0, doneBytes: 0, totalBytes: null }))).toContain("Procurando quem compartilha");
  expect(downloadDetail(item({ status: "failed", error: "O arquivo não existe mais neste link." }))).toContain("não existe mais");
  expect(downloadPercent(item({ doneBytes: 4 * GB }))).toBe(99);
  expect(downloadPercent(item({ status: "completed" }))).toBe(100);
  expect(downloadPercent(item({ totalBytes: null }))).toBeNull();
});

it("pausa pela lista e só cancela depois de confirmar", async () => {
  downloads.value = snapshot([item()]);
  await show("downloads");
  expect(root.querySelector('[role="progressbar"]')?.getAttribute("aria-valuenow")).toBe("25");
  await click("dl:i:d1");
  await click("menu:pause");
  expect(api.controlDownload).toHaveBeenLastCalledWith("d1", "pause");
  await click("dl:i:d1");
  await click("menu:cancel");
  expect(api.controlDownload).toHaveBeenCalledTimes(1);
  await click("confirm:ok");
  expect(api.controlDownload).toHaveBeenLastCalledWith("d1", "remove");
});

it("a ficha do jogo mostra Baixar só quando uma fonte do usuário tem o jogo", async () => {
  const find = vi.spyOn(api, "gameDownloadOptions").mockResolvedValue([option]);
  await show("game", { gameId: "g1" });
  expect(find).not.toHaveBeenCalled();
  expect(button("gp:download")).toBeNull();
  await act(async () => { downloadSources.value = [source]; });
  await settle();
  expect(button("gp:download")?.textContent).toContain("Baixar (1)");
  await click("gp:download");
  expect(topScreen.value.id).toBe("download-options");
  expect(button("dlo:s1:3")?.textContent).toContain("02/01/2026");
});

it("escolhe o link, confirma e manda só a referência da opção", async () => {
  vi.spyOn(api, "gameDownloadOptions").mockResolvedValue([option]);
  const start = vi.spyOn(api, "startDownload").mockResolvedValue("d9");
  const browser = vi.spyOn(api, "openExternalUrl").mockResolvedValue();
  await show("download-options", { gameId: "g1" });
  await click("dlo:s1:3");
  await click("menu:m0");
  expect(start).not.toHaveBeenCalled();
  await click("confirm:ok");
  expect(start).toHaveBeenCalledExactlyOnceWith(option, 0, "g1");
  // A page of another site opens in the browser, also after a question.
  await click("dlo:s1:3");
  await click("menu:m1");
  expect(root.textContent).toContain("https://gofile.io/d/x");
  await click("confirm:ok");
  expect(browser).toHaveBeenCalledExactlyOnceWith("https://gofile.io/d/x");
  expect(start).toHaveBeenCalledTimes(1);
});

it("começa sem nenhuma fonte, avisa da responsabilidade e adiciona a do usuário", async () => {
  const add = vi.spyOn(api, "addDownloadSource").mockResolvedValue(source);
  await show("downloads", { section: "sources" });
  expect(root.textContent).toContain("não oferece nem indica fontes");
  expect(root.textContent).toContain("ter o direito de baixar");
  await click("dl:add");
  vi.mocked(api.listDownloadSources).mockResolvedValue([source]);
  await type(" https://example.org/f.json ");
  expect(add).toHaveBeenCalledExactlyOnceWith("https://example.org/f.json");
  expect(button("dl:s:s1")?.textContent).toContain("Livres");
});

it("procura nas fontes e mostra a última busca", async () => {
  downloadSources.value = [source];
  vi.spyOn(api, "searchDownloadSources").mockResolvedValueOnce([option]).mockResolvedValueOnce([]);
  await show("downloads", { section: "search" });
  await click("dl:query");
  await type("nave");
  expect(button("dlo:s1:3")).not.toBeNull();
  await click("dl:query");
  await type("nada");
  expect(root.textContent).toContain("Nada encontrado para “nada”");
});

it("adiciona o programa escolhido e só roda instalador depois de confirmar", async () => {
  downloads.value = snapshot([item({ status: "completed", folder: "D:\\Jogos\\Nave Livre", password: "abc" })]);
  vi.spyOn(api, "downloadFiles").mockResolvedValue({
    suggested: "Nave.exe",
    programs: [{ path: "aux.exe", size: 1, installer: false }, { path: "Nave.exe", size: 2, installer: false }, { path: "setup.exe", size: 3, installer: true }],
    zips: [{ path: "extra.zip", size: 4, installer: false }],
    otherArchives: 1,
  });
  const add = vi.spyOn(api, "addDownloadToLibrary").mockResolvedValue(game);
  const run = vi.spyOn(api, "runDownloadInstaller").mockResolvedValue();
  vi.spyOn(api, "listGames").mockResolvedValue([game]);
  await show("download-files", { downloadId: "d1" });
  expect(root.querySelector('[data-focus-id^="dlf:p:"]')?.textContent).toContain("Provavelmente é o jogo");
  expect(root.textContent).toContain(".rar ou .7z");
  await click("dlf:i:setup.exe");
  expect(run).not.toHaveBeenCalled();
  await click("confirm:cancel");
  expect(run).not.toHaveBeenCalled();
  await click("dlf:p:Nave.exe");
  await type("Nave Livre");
  expect(add).toHaveBeenCalledExactlyOnceWith("d1", "Nave.exe", "Nave Livre");
});

it("avisa uma vez quando um download termina", async () => {
  let push!: (s: DownloadsSnapshot) => void;
  vi.spyOn(api, "subscribeEvent").mockImplementation(async (_name, handler) => {
    push = handler as typeof push;
    return () => {};
  });
  downloads.value = snapshot([item({ status: "completed", id: "antigo" })]);
  const stop = startDownloads();
  await settle();
  push(snapshot([item()]));
  expect(toasts.value).toHaveLength(0);
  push(snapshot([item({ status: "completed" })]));
  push(snapshot([item({ status: "completed" })]));
  expect(toasts.value.map((t) => t.title)).toEqual(["Download concluído"]);
  stop();
});

it("preserva as fontes existentes quando atualizar ou remover falha e mostra erro fora do app", async () => {
  downloadSources.value = [source];
  vi.spyOn(api, "refreshDownloadSources").mockRejectedValue(new Error("falha de rede"));
  vi.spyOn(api, "removeDownloadSource").mockRejectedValue(new Error("falha ao remover"));
  await show("downloads", { section: "sources" });
  await click("dl:refresh");
  expect(downloadSources.value).toEqual([source]);
  expect(toasts.value.some((t) => t.title === "Fontes atualizadas")).toBe(false);
  await click("dl:s:s1");
  await click("menu:remove");
  await click("confirm:ok");
  expect(downloadSources.value).toEqual([source]);
  // Outside Tauri, addDownloadSource throws onlyInApp without IPC toast: UI must surface it.
  await click("dl:add");
  await type("https://example.org/nova.json");
  expect(toasts.value.some((t) => t.id === "dl-source" && t.kind === "error")).toBe(true);
});

it("releia a pasta ao recuperar foco da janela após extração externa", async () => {
  downloads.value = snapshot([item({ status: "completed", folder: "D:\\Jogos\\Nave Livre" })]);
  const filesSpy = vi
    .spyOn(api, "downloadFiles")
    .mockResolvedValueOnce({ suggested: null, programs: [], zips: [], otherArchives: 1 })
    .mockResolvedValueOnce({ suggested: "Extraido.exe", programs: [{ path: "Extraido.exe", size: 10, installer: false }], zips: [], otherArchives: 1 });
  await show("download-files", { downloadId: "d1" });
  expect(button("dlf:p:Extraido.exe")).toBeNull();
  await act(async () => { window.dispatchEvent(new Event("focus")); });
  await settle();
  expect(filesSpy).toHaveBeenCalledTimes(2);
  expect(button("dlf:p:Extraido.exe")).not.toBeNull();
});
