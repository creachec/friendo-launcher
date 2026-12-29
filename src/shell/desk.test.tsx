import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import * as api from "../api/tauri";
import { applyLanguageSetting } from "../i18n";
import { initRouter, screenStack, topScreen } from "../nav/router";
import { Outlet } from "./Outlet";
import { bootDone, games, settings } from "../state/appStore";
import { rememberUndo, undoLast } from "../state/undo";
import type { GameRecord } from "../types";
import { HomeScreen, homeSection } from "../views/games/HomeScreen";
import { PaletteScreen } from "../views/system/Palette";
import { TourScreen } from "../views/system/Tour";
import { runShortcut } from "./shortcuts";

const root = document.createElement("div");
const game = (id: string, title: string, over = {}) => ({
  id, title, sortKey: title.toLowerCase(), provider: "steam", providerGameId: id, platformId: "pc", platformLabel: "PC", playCount: 0, playTimeMs: 0,
  favorite: false, hidden: false, linkedGameIds: [], discPaths: [], screenshots: [], genres: [], artAlignX: 50, artAlignY: 50, artZoom: 1,
  achievementsUnlocked: 0, achievementsTotal: 0, masteredHardcore: false, scrapeState: "", addedAt: 0, lastSeenAt: 0, ...over,
}) as unknown as GameRecord;
const at = (id: string) => root.querySelector<HTMLElement>(`[data-focus-id="${id}"]`);
const settle = () => act(async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); });
const press = (key: string, more: KeyboardEventInit = {}) => new KeyboardEvent("keydown", { key, ctrlKey: true, ...more });
let before = settings.value;

beforeEach(async () => {
  applyLanguageSetting("pt-BR");
  before = settings.value;
  settings.value = { ...before, themeId: "mesa", themeVariant: "", layoutOverride: "" };
  games.value = [game("1", "Celeste", { lastPlayedAt: 9, favorite: true }), game("2", "Hades", { lastPlayedAt: 1 })];
  homeSection.value = "biblioteca";
  bootDone.value = true;
  document.body.append(root);
  initRouter("home");
  await act(async () => render(<Outlet screens={{ home: HomeScreen, palette: PaletteScreen, tour: TourScreen }} />, root));
  await settle();
});
afterEach(() => {
  act(() => render(null, root));
  root.remove();
  games.value = [];
  settings.value = before;
  homeSection.value = "inicio";
  bootDone.value = false;
  vi.restoreAllMocks();
});

it("Mesa mostra a biblioteca inteira; um clique seleciona e não abre o jogo", async () => {
  const launch = vi.spyOn(api, "launchGame");
  expect(root.querySelectorAll(".desk-game")).toHaveLength(2);
  await act(async () => at("lib:2")!.click());
  await settle();
  expect(root.querySelector(".desk-detail")?.textContent).toContain("Hades");
  expect(launch).not.toHaveBeenCalled();
  expect(screenStack.value).toHaveLength(1);
});

it("Ctrl+K acha jogo e tela, e o texto digitado filtra", async () => {
  await act(async () => void runShortcut(press("k"), false));
  await settle();
  expect(topScreen.value.id).toBe("palette");
  const input = root.querySelector<HTMLInputElement>('[data-screen-id="palette"] input')!;
  await act(async () => {
    input.value = "hades";
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await settle();
  const text = root.querySelector('[data-screen-id="palette"]')!.textContent;
  expect(text).toContain("Hades");
  expect(text).not.toContain("Celeste");
});

it("desfaz só a última mudança e uma vez", async () => {
  const undo = vi.fn();
  rememberUndo("Celeste", undo);
  await undoLast();
  await undoLast();
  expect(undo).toHaveBeenCalledOnce();
});

it("o tutorial anda pelas seções e, ao pular, devolve a pessoa para onde estava", async () => {
  const { pushScreen } = await import("../nav/router");
  await act(async () => void pushScreen("tour", {}, { overlay: true }));
  await settle();
  await act(async () => at("tour:next")!.click());
  await settle();
  expect(homeSection.value).toBe("baixar");
  await act(async () => at("tour:skip")!.click());
  await settle();
  expect(homeSection.value).toBe("biblioteca");
  expect(topScreen.value.id).toBe("home");
});

it("usa placeholder curto na busca lateral Mesa e preserva busca/seleção ao voltar de um jogo", async () => {
  const { pushScreen, popScreen } = await import("../nav/router");
  const input = root.querySelector<HTMLInputElement>('.desk-search input')!;
  expect(input.placeholder).toBe("Buscar");

  await act(async () => {
    input.value = "hades";
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await settle();
  expect(root.querySelectorAll(".desk-game")).toHaveLength(1);
  expect(root.querySelector(".desk-detail")?.textContent).toContain("Hades");

  // Push another screen and return: search query and filtered selection stay intact.
  await act(async () => void pushScreen("tour", {}, { overlay: false }));
  await settle();
  await act(async () => void popScreen());
  await settle();
  expect(root.querySelector<HTMLInputElement>('.desk-search input')?.value).toBe("hades");
  expect(root.querySelectorAll(".desk-game")).toHaveLength(1);
  expect(root.querySelector(".desk-detail")?.textContent).toContain("Hades");

  // Clean up module search state for subsequent tests.
  await act(async () => {
    const inp = root.querySelector<HTMLInputElement>('.desk-search input')!;
    inp.value = "";
    inp.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await settle();
});
