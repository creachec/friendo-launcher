import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import * as api from "../../api/tauri";
import { applyLanguageSetting, localizeError } from "../../i18n";
import { initRouter, topScreen } from "../../nav/router";
import { Outlet } from "../../shell/Outlet";
import { games } from "../../state/appStore";
import { downloadDetail, downloadPercent, downloads, downloadSources, formatBytes, startDownloads } from "../../state/downloads";
import { recomps } from "../../state/steam";
import type { CatalogCard, DownloadItem, DownloadOption, DownloadsSnapshot, GameRecord, Recomp } from "../../types";
import { MenuSheet } from "../../ui/MenuSheet";
import { dismissToast, toasts } from "../../ui/toast";
import { settleText } from "../../ui/keyboard";
import { ConfirmDialog } from "../system/ConfirmDialog";
import { SettingsScreen } from "../system/SettingsScreen";
import { GamePage } from "../games/GamePage";
import { DownloadFilesScreen, DownloadOptionsScreen, DownloadsScreen } from "./DownloadsScreen";
import { CatalogGameScreen } from "./CatalogScreens";
import { ownedGame } from "./catalogUi";
import { ExtractDialog } from "./ExtractDialog";
import { RecompScreen } from "./RecompViews";
import { TorrentFilesScreen } from "./TorrentFilesScreen";

const root = document.createElement("div");
const GB = 1024 ** 3;
const item = (over: Partial<DownloadItem> = {}): DownloadItem => ({
  id: "d1", title: "Nave Livre", gameId: null, sourceName: "Livres", kind: "direct", label: "example.org", password: null,
  status: "downloading", checking: false, error: null, pageUrl: null, folder: null, doneBytes: GB, totalBytes: 4 * GB,
  speed: 10 * 1024 ** 2, peers: 0, finishedAt: null, libraryGameId: null, extractPercent: null, fileCount: 0, pickedCount: 0, ...over,
});
const snapshot = (items: DownloadItem[]): DownloadsSnapshot => ({ items, folder: "D:\\Jogos", maxActive: 1, limitKbps: 0, freeBytes: null });
const option: DownloadOption = {
  sourceId: "s1", sourceName: "Livres", index: 3, title: "Nave Livre v1.2", fileSize: "4 GB", uploadedAt: Date.UTC(2026, 0, 2), platform: null,
  mirrors: [
    { kind: "torrent", label: "Torrent", parts: 1, url: null },
    { kind: "page", label: "gofile.io", parts: 1, url: "https://gofile.io/d/x" },
  ],
};
const card: CatalogCard = { key: "7", appId: 7, title: "Nave Livre", year: 2026, image: "x.jpg", platform: null, platformName: null, players: 2, score: 80, reviews: 10, features: [], genres: ["Ação"], developer: "Estúdio", publisher: null, sources: [] };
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
    "torrent-files": TorrentFilesScreen, extract: ExtractDialog, "catalog-game": CatalogGameScreen,
    recomp: RecompScreen,
    settings: SettingsScreen,
    game: GamePage, menu: MenuSheet, confirm: ConfirmDialog, keyboard: () => null,
  }} />, root));
  await settle();
}

beforeEach(() => {
  applyLanguageSetting("pt-BR");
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
  recomps.value = null;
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
  expect(start).toHaveBeenCalledExactlyOnceWith(option, 0, "g1", false);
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

it("adiciona e remove uma fonte também pelos Ajustes", async () => {
  const add = vi.spyOn(api, "addDownloadSource").mockResolvedValue(source);
  const remove = vi.spyOn(api, "removeDownloadSource").mockResolvedValue([]);
  await show("settings", { section: "fontes" });
  expect(root.textContent).toContain("Fontes de download");
  expect(root.textContent).toContain("não oferece nem indica fontes");
  await click("dl:add");
  vi.mocked(api.listDownloadSources).mockResolvedValue([source]);
  await type("https://example.org/f.json");
  expect(add).toHaveBeenCalledExactlyOnceWith("https://example.org/f.json");
  await click("dl:s:s1");
  await click("menu:remove");
  await click("confirm:ok");
  expect(remove).toHaveBeenCalledExactlyOnceWith("s1");
  expect(button("dl:s:s1")).toBeNull();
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
    archives: [{ path: "extra.rar", size: 4 * GB, installer: false }],
    unfinished: null,
  });
  const add = vi.spyOn(api, "addDownloadToLibrary").mockResolvedValue(game);
  const run = vi.spyOn(api, "runDownloadInstaller").mockResolvedValue();
  vi.spyOn(api, "listGames").mockResolvedValue([game]);
  await show("download-files", { downloadId: "d1" });
  expect(root.querySelector('[data-focus-id^="dlf:p:"]')?.textContent).toContain("Provavelmente é o jogo");
  expect(button("dlf:z:extra.rar")).not.toBeNull();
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

it("explica 7-Zip e HatchZip na hora de extrair e usa o escolhido", async () => {
  const extract = vi.spyOn(api, "extractDownload").mockResolvedValue();
  vi.spyOn(api, "extractionOptions").mockResolvedValue({ sevenZip: true, freeBytes: 100 * GB });
  await show("extract", { downloadId: "d1", path: "jogo.rar", size: 40 * GB });
  expect(button("ex:7z")?.textContent).toContain("continua inteiro");
  expect(button("ex:7z")?.textContent).toContain("arquivo e para o jogo ao mesmo tempo");
  expect(button("ex:hatch")?.textContent).toContain("Só precisa de espaço para o jogo");
  expect(button("ex:hatch")?.textContent).toContain("baixar de novo");
  expect(root.textContent).not.toContain("pouco espaço");
  await click("ex:hatch");
  expect(extract).toHaveBeenCalledExactlyOnceWith("d1", "jogo.rar", "hatchZip");
});

it("sem 7-Zip, um .rar só pode ir pelo HatchZip e um .zip tem a extração simples", async () => {
  const extract = vi.spyOn(api, "extractDownload").mockResolvedValue();
  vi.spyOn(api, "extractionOptions").mockResolvedValue({ sevenZip: false, freeBytes: 10 * GB });
  await show("extract", { downloadId: "d1", path: "jogo.rar", size: 40 * GB });
  expect(root.textContent).toContain("pouco espaço");
  expect(button("ex:get")).not.toBeNull();
  await click("ex:7z");
  expect(extract).not.toHaveBeenCalled();
  await show("extract", { downloadId: "d1", path: "jogo.zip", size: GB });
  await click("ex:7z");
  expect(extract).toHaveBeenCalledExactlyOnceWith("d1", "jogo.zip", "simple");
});

it("baixa só os arquivos marcados do torrent", async () => {
  downloads.value = snapshot([item({ status: "choosing", fileCount: 3, pickedCount: 3 })]);
  vi.spyOn(api, "torrentFileChoice").mockResolvedValue({ files: [{ path: "jogo.bin", size: 2 * GB }, { path: "trilha.flac", size: GB }, { path: "leia.txt", size: 1 }], picked: [0, 1, 2] });
  const choose = vi.spyOn(api, "chooseTorrentFiles").mockResolvedValue();
  await show("torrent-files", { downloadId: "d1" });
  expect(root.textContent).toContain("3 de 3");
  await click("tf:1");
  expect(root.textContent).toContain("2 de 3");
  await click("tf:save");
  expect(choose).toHaveBeenCalledExactlyOnceWith("d1", [0, 2]);
});

it("guarda o limite de velocidade sem mexer no resto", async () => {
  const save = vi.spyOn(api, "saveDownloadSettings").mockImplementation(async (folder, maxActive, limitKbps) => ({ ...snapshot([]), folder, maxActive, limitKbps }));
  downloads.value = { ...snapshot([]), limitKbps: 777 };
  await show("downloads", { section: "settings" });
  expect(button("dl:limit")?.textContent).toContain("777 KB/s");
  await click("dl:limit");
  expect(save).toHaveBeenCalledExactlyOnceWith("D:\\Jogos", 1, 0);
});

it("o catálogo só oferece baixar o que está nas fontes do usuário", async () => {
  downloadSources.value = [source];
  games.value = [];
  vi.spyOn(api, "catalogDetails").mockResolvedValue({ appId: 7, title: "Nave Livre", description: "Uma nave.", hero: null, genres: ["Ação"], developer: "Estúdio", release: "2026", price: "R$ 10,00", score: 80, screenshots: [] });
  const options = vi.spyOn(api, "catalogDownloadOptions").mockResolvedValue([]);
  await show("catalog-game", { card });
  expect(options).toHaveBeenCalledWith(7, "Nave Livre", null);
  expect(root.textContent).toContain("Uma nave.");
  expect(root.textContent).toContain("Nenhuma das suas fontes tem este jogo");
  expect(button("cg:store")).not.toBeNull();
});

it("os filtros de sofá pedem 2, 3 ou 4 jogadores ao catálogo e limpam de volta", async () => {
  downloadSources.value = [];
  const browse = vi.spyOn(api, "catalogBrowse").mockImplementation(async (f) => ({ total: 1, page: f.page, pageSize: 60, items: [card], facets: { years: [], genres: [], tags: [], features: [], players: [9, 5, 3], platforms: [], sources: [], developers: [], developersTotal: 0, publishers: [], publishersTotal: 0 } }));
  await show("downloads", { section: "discover" });
  for (const players of [2, 3, 4]) {
    await click(`ff:players:${players}`);
    await vi.waitFor(() => expect(browse.mock.lastCall?.[0].players).toBe(players));
  }
  await click("ff:players:0");
  await vi.waitFor(() => expect(browse.mock.lastCall?.[0].players).toBe(0));
});

it("reconhece no catálogo o jogo que já está na biblioteca", () => {
  expect(ownedGame({ appId: 7, title: "NAVE: Livre" }, [game])).toBe(game);
  expect(ownedGame({ appId: 7, title: "Outra" }, [{ ...game, provider: "steam", providerGameId: "7" }])).toBeTruthy();
  expect(ownedGame({ appId: 7, title: "Nave Livre 2" }, [game])).toBeUndefined();
  expect(ownedGame({ appId: 7, title: "★" }, [{ ...game, title: "♥" }])).toBeUndefined();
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
    .mockResolvedValueOnce({ suggested: null, programs: [], archives: [], unfinished: null })
    .mockResolvedValueOnce({ suggested: "Extraido.exe", programs: [{ path: "Extraido.exe", size: 10, installer: false }], archives: [], unfinished: null });
  await show("download-files", { downloadId: "d1" });
  expect(button("dlf:p:Extraido.exe")).toBeNull();
  await act(async () => { window.dispatchEvent(new Event("focus")); });
  await settle();
  expect(filesSpy).toHaveBeenCalledTimes(2);
  expect(button("dlf:p:Extraido.exe")).not.toBeNull();
});

it("detecta o 7-Zip ao voltar para o diálogo de extração", async () => {
  const opts = vi
    .spyOn(api, "extractionOptions")
    .mockResolvedValueOnce({ sevenZip: false, freeBytes: 80 * GB })
    .mockResolvedValueOnce({ sevenZip: true, freeBytes: 80 * GB });
  const extract = vi.spyOn(api, "extractDownload").mockResolvedValue();
  await show("extract", { downloadId: "d1", path: "jogo.rar", size: 20 * GB });
  expect(button("ex:get")).not.toBeNull();
  await act(async () => { window.dispatchEvent(new Event("focus")); });
  await settle();
  expect(opts).toHaveBeenCalledTimes(2);
  expect(button("ex:get")).toBeNull();
  await click("ex:7z");
  expect(extract).toHaveBeenCalledExactlyOnceWith("d1", "jogo.rar", "sevenZip");
});

it("diferencia falha de consulta nas fontes de ausência de resultados no catálogo", async () => {
  downloadSources.value = [source];
  games.value = [];
  vi.spyOn(api, "catalogDetails").mockResolvedValue({ appId: 7, title: "Nave Livre", description: "Uma nave.", hero: null, genres: [], developer: null, release: null, price: "R$ 10,00", score: null, screenshots: [] });
  const opts = vi
    .spyOn(api, "catalogDownloadOptions")
    .mockRejectedValueOnce(new Error("falha interna"))
    .mockResolvedValueOnce([option]);
  await show("catalog-game", { card });
  expect(root.textContent).not.toContain("Nenhuma das suas fontes tem este jogo");
  expect(button("cg:retry-sources")).not.toBeNull();
  await click("cg:retry-sources");
  expect(opts).toHaveBeenCalledTimes(2);
  expect(button("dlo:s1:3")).not.toBeNull();
});

it("item concluído sem vínculo oferece Adicionar à biblioteca, Escolher executável instalado e Abrir pasta", async () => {
  const openttd = {
    id: "manual:openttd",
    title: "OpenTTD",
    provider: "manual",
    platformLabel: "PC / Manual",
    executablePath: "C:\\Program Files\\OpenTTD\\openttd.exe",
    genres: [],
    screenshots: [],
    scrapeState: "local",
    addedAt: 2,
  } as unknown as GameRecord;
  const completedItem = item({
    id: "d-ottd",
    title: "OpenTTD v15.3",
    status: "completed",
    folder: "D:\\Jogos\\OpenTTD v15.3",
    libraryGameId: null,
  });
  downloads.value = snapshot([completedItem]);
  const pick = vi.spyOn(api, "pickFile").mockResolvedValue("C:\\Program Files\\OpenTTD\\openttd.exe");
  const link = vi.spyOn(api, "linkDownloadExecutable").mockResolvedValue(openttd);
  vi.spyOn(api, "listGames").mockResolvedValue([game, openttd]);
  vi.spyOn(api, "listDownloads").mockResolvedValue(snapshot([{ ...completedItem, libraryGameId: openttd.id }]));

  await show("downloads");
  await click("dl:i:d-ottd");
  expect(button("menu:files")?.textContent).toContain("Adicionar à biblioteca");
  expect(button("menu:link-exe")?.textContent).toContain("Escolher executável instalado (.exe)");
  expect(button("menu:folder")?.textContent).toContain("Abrir pasta");
  expect(button("menu:play")).toBeNull();

  await click("menu:link-exe");
  expect(pick).toHaveBeenCalledWith([{ name: "Executável", extensions: ["exe", "lnk"] }]);
  await type("OpenTTD");

  expect(link).toHaveBeenCalledExactlyOnceWith("d-ottd", "C:\\Program Files\\OpenTTD\\openttd.exe", "OpenTTD");
  expect(games.value.some((g) => g.id === "manual:openttd")).toBe(true);
  expect(downloads.value.items[0].libraryGameId).toBe("manual:openttd");
  expect(toasts.value.some((t) => t.title === "Jogo vinculado à biblioteca")).toBe(true);
  expect(button("menu:play")?.textContent).toContain("Jogar agora");
  expect(button("menu:game")?.textContent).toContain("Abrir ficha do jogo");
});

it("item concluído já vinculado exibe Jogar agora e permite vincular executável instalado mesmo só com instalador", async () => {
  const linked = item({
    id: "d-linked",
    title: "Nave Livre",
    status: "completed",
    folder: "D:\\Jogos\\Nave Livre",
    libraryGameId: "g1",
  });
  downloads.value = snapshot([linked]);
  vi.spyOn(api, "downloadFiles").mockResolvedValue({
    suggested: null,
    programs: [{ path: "setup.exe", size: 12 * 1024 ** 2, installer: true }],
    archives: [],
    unfinished: null,
  });

  await show("downloads");
  await click("dl:i:d-linked");
  expect(button("menu:play")?.textContent).toContain("Jogar agora");
  expect(button("menu:game")?.textContent).toContain("Abrir ficha do jogo");
  expect(button("menu:folder")?.textContent).toContain("Abrir pasta");
  expect(button("menu:files")?.textContent).toContain("Arquivos do download");
  expect(button("menu:link-exe")).toBeNull();

  await click("menu:files");
  expect(topScreen.value.id).toBe("download-files");
  expect(button("dlf:play")?.textContent).toContain("Jogar agora");
  expect(button("dlf:game")?.textContent).toContain("Abrir ficha do jogo");
  expect(button("dlf:link-exe")?.textContent).toContain("Escolher executável já instalado no PC (.exe)");

  // Also verify installer-only unlinked download links in-place and reveals Jogar agora.
  const openttd = {
    id: "manual:openttd2",
    title: "OpenTTD",
    provider: "manual",
    platformLabel: "PC / Manual",
    genres: [],
    screenshots: [],
    scrapeState: "local",
    addedAt: 3,
  } as unknown as GameRecord;
  const unlinked = item({
    id: "d-inst",
    title: "OpenTTD v15.3",
    status: "completed",
    folder: "D:\\Jogos\\OpenTTD v15.3",
    libraryGameId: null,
  });
  downloads.value = snapshot([unlinked]);
  const run = vi.spyOn(api, "runDownloadInstaller").mockResolvedValue();
  vi.spyOn(api, "pickFile").mockResolvedValue("C:\\Program Files\\OpenTTD\\openttd.exe");
  const link = vi.spyOn(api, "linkDownloadExecutable").mockResolvedValue(openttd);
  vi.spyOn(api, "listGames").mockResolvedValue([game, openttd]);
  vi.spyOn(api, "listDownloads").mockResolvedValue(snapshot([{ ...unlinked, libraryGameId: openttd.id }]));

  await show("download-files", { downloadId: "d-inst" });
  expect(button("dlf:play")).toBeNull();
  expect(button("dlf:link-exe")?.textContent).toContain("Escolher executável já instalado no PC (.exe)");
  expect(root.textContent).toContain("Escolher executável já instalado no PC (.exe)");

  await click("dlf:i:setup.exe");
  await click("confirm:ok");
  expect(run).toHaveBeenCalledExactlyOnceWith("d-inst", "setup.exe");
  expect(toasts.value.some((t) => t.title === "Instalador iniciado")).toBe(true);

  await click("dlf:link-exe");
  await type("OpenTTD");
  expect(link).toHaveBeenCalledExactlyOnceWith("d-inst", "C:\\Program Files\\OpenTTD\\openttd.exe", "OpenTTD");
  expect(button("dlf:play")?.textContent).toContain("Jogar agora");
});

it("lista de mods mantém mods locais, mostra erro localizado PT/EN ao falhar rede e permite tentar de novo", async () => {
  const recomp: Recomp = {
    id: "zelda64-recomp",
    title: "Zelda 64: Recompiled",
    game: "Majora's Mask",
    platform: "n64",
    year: 2000,
    genres: ["Action"],
    developer: "Nintendo",
    publisher: "Nintendo",
    steamAppId: null,
    repo: "Zelda64Recomp/Zelda64Recomp",
    license: "GPL-3.0",
    needs: "rom",
    needsText: null,
    modsDir: "C:\\recomps\\zelda\\mods",
    modExtensions: [".nrm"],
    thunderstore: "zelda-64-recompiled",
    gamebanana: null,
    homepage: null,
    installed: true,
    installedVersion: "v1.2.2",
    latestVersion: "v1.2.2",
    updateAvailable: false,
    gameId: null,
    romPath: null,
    romVerified: null,
  };
  recomps.value = [recomp];

  const modsSpy = vi
    .spyOn(api, "recompMods")
    .mockResolvedValueOnce({
      dir: "C:\\recomps\\zelda\\mods",
      installed: [{ file: "local_hd.nrm", name: "Local HD", version: "1.0.0", enabled: true }],
      online: [],
      onlineError: "@@i18n:err.mods.online_fetch_failed",
    })
    .mockResolvedValueOnce({
      dir: "C:\\recomps\\zelda\\mods",
      installed: [{ file: "local_hd.nrm", name: "Local HD", version: "1.0.0", enabled: true }],
      online: [
        {
          name: "HD_Textures",
          owner: "AuthorB",
          version: "2.0.0",
          description: "HD pack",
          icon: null,
          downloads: 1200,
          url: "https://thunderstore.io/c/zelda-64-recompiled/p/AuthorB/HD_Textures/",
          dependencies: [],
        },
      ],
      onlineError: null,
    });

  await show("recomp", { id: "zelda64-recomp" });
  // Local mods remain usable even when Thunderstore fails.
  expect(button("rc:mod:local_hd.nrm")).not.toBeNull();
  expect(button("rc:mods:add")).not.toBeNull();
  // Online error is surfaced in PT-BR with retry button.
  expect(button("rc:mods:online-retry")?.textContent).toContain("Não deu para carregar os mods online agora");
  expect(button("rc:mods:online-retry")?.textContent).toContain("Não foi possível carregar os mods do Thunderstore.");

  // Switching locale to EN shows the English retry & error message.
  await act(async () => {
    applyLanguageSetting("en");
  });
  await settle();
  expect(button("rc:mods:online-retry")?.textContent).toContain("Could not load online mods right now. Try again");
  expect(button("rc:mods:online-retry")?.textContent).toContain("Couldn't load mods from Thunderstore.");

  // Clicking retry reloads and shows online mods while clearing the error row.
  await click("rc:mods:online-retry");
  expect(modsSpy).toHaveBeenCalledTimes(2);
  expect(button("rc:mods:online-retry")).toBeNull();
  expect(button("rc:on:AuthorB/HD_Textures")).not.toBeNull();

  // Also verify localized missing-dependency error (#37) in both PT-BR and EN.
  applyLanguageSetting("pt-BR");
  expect(localizeError('@@i18n:err.mods.missing_dependency|{"dep":"AuthorX-MissingLib-2.1.0"}')).toBe(
    "Falta uma dependência necessária no Thunderstore: AuthorX-MissingLib-2.1.0.",
  );
  applyLanguageSetting("en");
  expect(localizeError('@@i18n:err.mods.missing_dependency|{"dep":"AuthorX-MissingLib-2.1.0"}')).toBe(
    "Missing required dependency on Thunderstore: AuthorX-MissingLib-2.1.0.",
  );
});
