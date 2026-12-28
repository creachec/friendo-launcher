import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import type { GameRecord } from "../../types";
import { dispatchAction } from "../../nav/dispatch";
import { ensureFocus, focusById } from "../../nav/focus";
import { initRouter, screenStack, topScreen } from "../../nav/router";
import * as api from "../../api/tauri";
import { applyLanguageSetting } from "../../i18n";
import { stageGameId } from "../../shell/stage";
import { Outlet } from "../../shell/Outlet";
import { games, selectedProviderFilter, settings } from "../../state/appStore";
import * as keyboard from "../../ui/keyboard";
import * as actions from "./gameActions";
import { GamePage } from "./GamePage";
import { GamePickerSheet } from "./GamePickerSheet";
import { HomeScreen, homeSection } from "./HomeScreen";
import { SearchScreen } from "./SearchScreen";

const root = document.createElement("div");
const defaults = settings.peek();
const game = (id: string, extra: Partial<GameRecord> = {}) => ({
  id, title: id, sortKey: id, provider: "steam", genres: [], screenshots: [], ...extra,
} as GameRecord);
const button = (id: string) => root.querySelector<HTMLButtonElement>(`[data-focus-id="${id}"]`);
const click = (id: string) => act(() => button(id)!.click());
const title = () => root.querySelector('[role="dialog"] h2')?.textContent;
function mockLayout() {
  vi.spyOn(HTMLElement.prototype, "getClientRects").mockImplementation(function (this: HTMLElement) {
    return [this.getBoundingClientRect()] as unknown as DOMRectList;
  });
}
function show(page: "search" | "home" = "search", query = "") {
  initRouter(page, { query });
  act(() => render(<Outlet screens={{ search: SearchScreen, home: HomeScreen, game: GamePage, "game-picker": GamePickerSheet }} />, root));
}

beforeEach(() => {
  applyLanguageSetting("pt-BR");
  document.body.append(root);
  vi.spyOn(keyboard, "askText").mockResolvedValue(null);
  vi.spyOn(actions, "playGame").mockResolvedValue();
  games.value = [
    game("Drift", { favorite: true }), game("Drift 2"), game("Garden", { provider: "epic" }),
    game("Drift Hidden", { hidden: true }), game("Drift App", { provider: "windows_app" }),
  ];
});
afterEach(() => {
  act(() => render(null, root));
  root.remove();
  settings.value = defaults;
  selectedProviderFilter.value = "all";
  homeSection.value = "inicio";
  games.value = [];
  stageGameId.value = null;
  vi.restoreAllMocks();
});

it("na busca vazia percorre os jogos visíveis sem repetir na virada nem empilhar telas", () => {
  show();
  click("search:pick");
  const picks = [title()];
  for (let i = 0; i < 5; i++) {
    click("pick:another");
    picks.push(title());
  }
  const expected = ["Drift", "Drift 2", "Garden"];
  expect(picks.slice(0, 3).sort()).toEqual(expected);
  expect(picks.slice(3).sort()).toEqual(expected);
  expect(picks[2]).not.toBe(picks[3]);
  expect(screenStack.peek()).toHaveLength(2);
  expect(actions.playGame).not.toHaveBeenCalled();
});

it("respeita a busca, abre a ficha só ao confirmar e recupera o foco ao voltar pelo controle", () => {
  mockLayout();
  show("search", "drift");
  act(() => { focusById("search:pick"); });
  expect(topScreen.peek().id).toBe("search");
  act(() => dispatchAction("confirm"));
  const first = title();
  act(() => { focusById("pick:another"); dispatchAction("confirm"); });
  const second = title();
  expect([first, second].sort()).toEqual(["Drift", "Drift 2"]);
  act(() => { focusById("pick:details"); dispatchAction("confirm"); });
  expect(topScreen.peek()).toMatchObject({ id: "game", params: { gameId: second } });
  act(() => dispatchAction("back"));
  expect(title()).toBe(second);
  act(() => dispatchAction("back"));
  expect(ensureFocus()?.dataset.focusId).toBe("search:pick");
  expect(actions.playGame).not.toHaveBeenCalled();
});

it.each(["orbita", "lumen"])("%s usa só os favoritos quando essa coleção está ativa", themeId => {
  settings.value = { ...defaults, themeId, layoutOverride: "" };
  homeSection.value = "biblioteca";
  show("home");
  click("collection:favorites");
  click("flt:pick");
  expect(title()).toBe("Drift");
  expect(button("pick:another")).toBeNull();
  click("pick:back");
  expect(topScreen.peek().id).toBe("home");
});

it("a biblioteca clássica usa o filtro de loja e não abre um substituto após reescaneamento", () => {
  settings.value = { ...defaults, themeId: "cristal", layoutOverride: "" };
  homeSection.value = "biblioteca";
  show("home");
  click("flt:epic");
  click("lib:pick");
  expect(title()).toBe("Garden");
  act(() => { games.value = [game("Outro")]; });
  expect(button("pick:details")).toBeNull();
  expect(button("pick:another")).toBeNull();
  click("pick:back");
  expect(button("lib:pick")).toBeNull();
});

it("não oferece sorteio com resultados só de aplicativos", () => {
  show("search", "Drift App");
  expect(button("sra:Drift App")).not.toBeNull();
  expect(button("search:pick")).toBeNull();
});

it("descarta o jogo removido de Favoritos na ficha e só sugere outro ao confirmar", async () => {
  mockLayout();
  vi.spyOn(api, "saveGame").mockImplementation(async g => g);
  settings.value = { ...defaults, themeId: "orbita", layoutOverride: "" };
  homeSection.value = "biblioteca";
  games.value = [game("A", { favorite: true }), game("B", { favorite: true }), game("C")];
  show("home");
  click("collection:favorites");
  click("flt:pick");
  const chosen = title();
  act(() => { focusById("pick:details"); dispatchAction("confirm"); });
  await act(async () => { button("gp:fav")!.click(); });
  act(() => dispatchAction("back"));
  expect(games.peek().find(g => g.id === chosen)?.favorite).toBe(false);
  expect(button("pick:details")).toBeNull();
  expect(ensureFocus()?.dataset.focusId).toBe("pick:another");
  act(() => dispatchAction("confirm"));
  expect(title()).toBe(chosen === "A" ? "B" : "A");
  expect(root.querySelector('[role="dialog"] .t-label')?.textContent).toContain("1 de 1");
  expect(button("pick:another")).toBeNull();
  expect(actions.playGame).not.toHaveBeenCalled();
});

it("revalida a busca após mudar o título sem incluir jogos encontrados depois do sorteio", () => {
  show("search", "Garden");
  click("search:pick");
  expect(title()).toBe("Garden");
  act(() => { games.value = [game("Garden", { title: "Novo nome" }), game("Garden 2")]; });
  expect(button("pick:details")).toBeNull();
  expect(button("pick:another")).toBeNull();
  click("pick:back");
  expect(button("sr:Garden 2")).not.toBeNull();
});

it("revalida Histórico e loja quando um reescaneamento atualiza um jogo com o mesmo ID", () => {
  settings.value = { ...defaults, themeId: "lumen", layoutOverride: "" };
  homeSection.value = "biblioteca";
  games.value = [
    game("A", { platformLastPlayedAt: 123 }),
    game("B", { provider: "epic", playTimeMs: 234 }),
    game("C"),
  ];
  show("home");
  click("collection:played");
  click("flt:source");
  click("flt:pick");
  expect(title()).toBe("A");
  expect(button("pick:another")).toBeNull();
  act(() => { games.value = [game("A")]; });
  expect(button("pick:details")).toBeNull();
  act(() => { games.value = [game("A", { provider: "epic", lastPlayedAt: 123 })]; });
  expect(button("pick:details")).toBeNull();
});

it("trata só espaços como busca vazia sem informar zero resultados ao oferecer sorteio", () => {
  show("search", "   ");
  expect(button("search:pick")).not.toBeNull();
  expect(root.textContent).not.toContain("Nada encontrado");
  expect(root.textContent).not.toContain("0 resultados");
});
