import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import * as api from "../../api/tauri";
import { applyLanguageSetting } from "../../i18n";
import { dispatchAction } from "../../nav/dispatch";
import { focusById } from "../../nav/focus";
import { initRouter, pushScreen, topScreen } from "../../nav/router";
import { Outlet } from "../../shell/Outlet";
import { games } from "../../state/appStore";
import type { GameRecord, LocalSessionPage, LocalSessionSummary } from "../../types";
import { MenuSheet } from "../../ui/MenuSheet";
import { dismissToast, toasts } from "../../ui/toast";
import { ProfileScreen } from "../social/SocialScreens";
import { GameOptionsSheet } from "./GameOptionsSheet";
import { localPeriodStart, SessionHistoryScreen } from "./SessionHistoryScreen";

const root = document.createElement("div");
const game = { id: "j1", title: "Corrida", provider: "emulator", platformLabel: "SNES" } as GameRecord;
const first: LocalSessionSummary = {
  sessionId: "s1", gameId: "j1", gameTitle: "Corrida", platformLabel: "SNES",
  startedAt: new Date(2026, 11, 12, 22, 30).getTime(),
  endedAt: new Date(2026, 11, 12, 23, 9).getTime(),
  durationMs: 39 * 60_000, captureCount: 2, trophyCount: 1,
};
const cursor = { sessionId: first.sessionId, endedAt: first.endedAt };
const page: LocalSessionPage = {
  sessions: [first], nextCursor: cursor, sessionCount: 33, durationMs: 105 * 60_000, gameCount: 3,
};
const button = (id: string) => root.querySelector<HTMLButtonElement>(`[data-focus-id="${id}"]`);
const settle = () => act(async () => { await new Promise<void>(resolve => queueMicrotask(resolve)); });
async function click(id: string) {
  await act(async () => { button(id)!.click(); });
  await settle();
}
async function show(route = "session-history", params: Record<string, unknown> = {}) {
  initRouter(route, params);
  await act(async () => render(<Outlet screens={{
    "session-history": SessionHistoryScreen, menu: MenuSheet, profile: ProfileScreen,
    "game-options": GameOptionsSheet,
  }} />, root));
  await settle();
}

beforeEach(() => {
  applyLanguageSetting("pt-BR");
  document.body.append(root);
  games.value = [game];
  vi.spyOn(api, "listLocalSessions").mockResolvedValue(page);
  vi.spyOn(api, "localSessionCaptures").mockResolvedValue(["/images/session.png", "/images/replay.mp4"]);
  vi.spyOn(api, "playerSnapshot").mockResolvedValue({ offline: true, voice: null, local: [] });
});
afterEach(() => {
  act(() => render(null, root));
  root.remove();
  games.value = [];
  for (const t of toasts.peek()) dismissToast(t.id);
  vi.restoreAllMocks();
});

it("usa os dias locais e não perde a virada de mês ou ano", () => {
  const now = new Date(2026, 0, 3, 21, 57);
  expect(localPeriodStart("7", now)).toBe(+new Date(2025, 11, 28));
  expect(localPeriodStart("30", now)).toBe(+new Date(2025, 11, 5));
  expect(localPeriodStart("90", now)).toBe(+new Date(2025, 9, 6));
  expect(localPeriodStart("all", now)).toBeNull();
});

it("consulta dados só locais e mostra o total de todo o período, sem abrir capturas automaticamente", async () => {
  await show();
  expect(api.listLocalSessions).toHaveBeenCalledExactlyOnceWith({
    gameId: undefined, before: null, endedSince: localPeriodStart("30"),
  });
  expect(api.playerSnapshot).not.toHaveBeenCalled();
  expect(api.localSessionCaptures).not.toHaveBeenCalled();
  expect(root.textContent).toContain("1h 45min");
  expect(root.textContent).toContain("33sessões");
  expect(button("sh:s:s1")?.textContent).toContain("39 min");
  expect(button("sh:s:s1")?.textContent).toContain("2 capturas registradas");
});

it("pagina pelo cursor, preserva os totais e reinicia ao escolher outro período pelo controle", async () => {
  vi.mocked(api.listLocalSessions).mockResolvedValueOnce(page).mockResolvedValueOnce({
    ...page, nextCursor: null, sessions: [{ ...first, sessionId: "s2", gameTitle: "Torneio" }],
  });
  vi.spyOn(HTMLElement.prototype, "getClientRects").mockImplementation(function (this: HTMLElement) {
    return [this.getBoundingClientRect()] as unknown as DOMRectList;
  });
  await show();
  await click("sh:next");
  expect(api.listLocalSessions).toHaveBeenLastCalledWith({ gameId: undefined, endedSince: localPeriodStart("30"), before: cursor });
  expect(root.textContent).toContain("Torneio");
  expect(root.textContent).toContain("33sessões");
  expect(root.textContent).toContain("Página 2");
  await act(async () => {
    focusById("sh:period");
    dispatchAction("left");
  });
  await settle();
  expect(api.listLocalSessions).toHaveBeenLastCalledWith({ gameId: undefined, endedSince: localPeriodStart("7"), before: null });
  expect(root.textContent).toContain("Corrida");
  expect(root.textContent).not.toContain("Torneio");
});

it("não apresenta resultado atrasado de outro período", async () => {
  let reply!: (p: LocalSessionPage) => void;
  vi.mocked(api.listLocalSessions).mockImplementationOnce(() => new Promise(resolve => { reply = resolve; }));
  await show();
  expect(root.textContent).toContain("Carregando");
  await click("sh:period");
  expect(root.textContent).toContain("Corrida");
  await act(async () => reply({ ...page, sessions: [{ ...first, gameTitle: "Resposta antiga" }] }));
  expect(root.textContent).not.toContain("Resposta antiga");
});

it("mostra falha real da leitura, permite tentar de novo e distingue vazio", async () => {
  vi.mocked(api.listLocalSessions)
    .mockRejectedValueOnce(new Error("SQLite indisponível"))
    .mockResolvedValueOnce({ sessions: [], nextCursor: null, sessionCount: 0, durationMs: 0, gameCount: 0 });
  await show();
  expect(root.querySelector('[role="alert"]')?.textContent).toContain("Não foi possível ler");
  expect(root.textContent).not.toContain("Nenhuma sessão");
  await click("sh:refresh");
  expect(root.textContent).toContain("Nenhuma sessão");
  expect(root.querySelector('[role="alert"]')).toBeNull();
});

it("capturas são lidas pelo ID da sessão somente quando selecionadas e abrem no player local", async () => {
  await show();
  await click("sh:s:s1");
  expect(topScreen.peek().id).toBe("menu");
  expect(api.localSessionCaptures).not.toHaveBeenCalled();
  await click("menu:captures");
  expect(api.localSessionCaptures).toHaveBeenCalledExactlyOnceWith("s1");
  expect(topScreen.peek()).toMatchObject({
    id: "viewer", overlay: true,
    params: { images: ["/images/session.png", "/images/replay.mp4"], index: 0 },
  });
});

it("a sessão continua registrada quando as capturas e o jogo não estão mais disponíveis", async () => {
  games.value = [];
  vi.mocked(api.localSessionCaptures).mockResolvedValue([]);
  await show();
  await click("sh:s:s1");
  expect(button("menu:game")).toBeNull();
  await click("menu:captures");
  expect(toasts.peek()[0].title).toBe("Capturas indisponíveis");
  expect(topScreen.peek().id).toBe("session-history");
  expect(button("sh:s:s1")).not.toBeNull();
});

it("liga o Perfil e as Opções do jogo ao histórico sem abrir uma partida", async () => {
  await show("profile");
  await click("pf:history");
  expect(topScreen.peek().id).toBe("session-history");
  act(() => { pushScreen("game-options", { gameId: "j1" }, { overlay: true }); });
  await click("go:history");
  expect(topScreen.peek()).toMatchObject({ id: "session-history", params: { gameId: "j1" } });
  expect(api.listLocalSessions).toHaveBeenLastCalledWith({ gameId: "j1", endedSince: localPeriodStart("30"), before: null });
  expect(root.textContent).toContain("Minhas sessões · Corrida");
  await click("sh:all");
  expect(topScreen.peek().params).toEqual({});
});
