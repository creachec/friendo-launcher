import { afterEach, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import * as api from "../../api/tauri";
import { initRouter, topScreen } from "../../nav/router";
import { games, settings } from "../../state/appStore";
import type { GameRecord } from "../../types";
import { GameOptionsSheet } from "./GameOptionsSheet";

const root = document.createElement("div");
const defaults = settings.peek();
function show(provider: GameRecord["provider"]) {
  initRouter("game-options", { gameId: "teste" });
  games.value = [{ provider, id: "teste", title: "Teste" } as GameRecord];
  act(() => render(<GameOptionsSheet entry={topScreen.peek()} />, root));
  return root.querySelector<HTMLButtonElement>('[data-focus-id="go:hud-pause"]');
}

afterEach(() => {
  act(() => render(null, root));
  settings.value = defaults;
  games.value = [];
  vi.restoreAllMocks();
});

it("persiste a pausa só no jogo selecionado e preserva os demais", async () => {
  const save = vi.spyOn(api, "saveSettings").mockImplementation(async s => s);
  settings.value = { ...defaults, hudPauseGameIds: ["outro"] };
  const button = show("manual")!;
  expect(button.getAttribute("aria-checked")).toBe("false");
  await act(async () => button.click());
  expect(save.mock.calls[0][0].hudPauseGameIds).toEqual(["outro", "teste"]);
  expect(button.getAttribute("aria-checked")).toBe("true");
  await act(async () => button.click());
  expect(save.mock.calls[1][0].hudPauseGameIds).toEqual(["outro"]);
});

it.each(["windows_app", "emulator"] as const)("não oferece pausa manual para %s", provider => {
  expect(show(provider)).toBeNull();
});
