import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import type { GameRecord } from "../../types";
import { dispatchAction } from "../../nav/dispatch";
import { ensureFocus, focusById } from "../../nav/focus";
import { initRouter, screenStack, topScreen } from "../../nav/router";
import { Outlet } from "../../shell/Outlet";
import { games, selectedProviderFilter, settings } from "../../state/appStore";
import * as keyboard from "../../ui/keyboard";
import * as actions from "./gameActions";
import { GamePickerSheet } from "./GamePickerSheet";
import { HomeScreen, homeSection } from "./HomeScreen";
import { SearchScreen } from "./SearchScreen";

const root = document.createElement("div");
const defaults = settings.peek();
const game = (id: string, extra: Partial<GameRecord> = {}) => ({
  id, title: id, sortKey: id, provider: "steam", genres: [], ...extra,
} as GameRecord);
const button = (id: string) => root.querySelector<HTMLButtonElement>(`[data-focus-id="${id}"]`);
const click = (id: string) => act(() => button(id)!.click());
const title = () => root.querySelector('[role="dialog"] h2')?.textContent;
function show(page: "search" | "home" = "search", query = "") {
  initRouter(page, { query });
  act(() => render(<Outlet screens={{ search: SearchScreen, home: HomeScreen, "game-picker": GamePickerSheet }} />, root));
}

beforeEach(() => {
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
  vi.spyOn(HTMLElement.prototype, "getClientRects").mockImplementation(function (this: HTMLElement) {
    return [this.getBoundingClientRect()] as unknown as DOMRectList;
  });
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
