import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import type { GameRecord } from "../../types";
import { applyLanguageSetting } from "../../i18n";
import { games, launchedAt, settings } from "../../state/appStore";
import { stageGameId } from "../../shell/stage";
import { Outlet } from "../../shell/Outlet";
import { dispatchAction } from "../../nav/dispatch";
import { focusById, focusedId } from "../../nav/focus";
import { initRouter } from "../../nav/router";
import { HomeScreen, homeSection } from "./HomeScreen";
import { lastPlayedLabel, slotStyle } from "./NukeHome";

describe("início do tema Nuke", () => {
  const root = document.createElement("div");
  const defaults = settings.value;
  const press = (action: Parameters<typeof dispatchAction>[0]) => act(() => { dispatchAction(action); });

  beforeEach(() => {
    applyLanguageSetting("pt-BR");
    vi.spyOn(HTMLElement.prototype, "getClientRects").mockReturnValue([{}] as unknown as DOMRectList);
    games.value = Array.from({ length: 400 }, (_, i) => ({
      id: String(i), provider: "steam", title: `Jogo ${i}`, sortKey: String(i), genres: [], lastPlayedAt: 1000 - i, playTimeMs: 500,
      achievementsTotal: 10, achievementsUnlocked: 4,
    } as unknown as GameRecord));
    settings.value = { ...defaults, themeId: "nuke", themeVariant: "", layoutOverride: "" };
    document.body.appendChild(root);
    initRouter("home");
    act(() => render(<Outlet screens={{ home: HomeScreen }} />, root));
    act(() => { focusById("nuke:0"); });
  });
  afterEach(() => {
    vi.restoreAllMocks();
    act(() => render(null, root));
    root.remove();
    settings.value = defaults;
    games.value = [];
    stageGameId.value = null;
    homeSection.value = "inicio";
  });

  it("anda pela biblioteca inteira com poucas capas montadas", () => {
    for (let i = 0; i < 30; i++) press("right");
    expect(focusedId.value).toBe("nuke:30");
    expect(root.querySelector(".nuke-title")?.textContent).toBe("Jogo 30");
    expect(root.querySelectorAll(".nuke-slot").length).toBeLessThanOrEqual(11);
    press("left");
    expect(focusedId.value).toBe("nuke:29");
    expect(root.querySelector(".nuke-ach")?.textContent).toContain("4 / 10");
    expect(root.querySelector(".nuke-ach .on")?.getAttribute("stroke-dasharray")).toBe("40 100");
  });

  it("para na primeira capa em vez de pular para outro lugar da tela", () => {
    press("left");
    expect(focusedId.value).toBe("nuke:0");
  });

  it("sobe para Jogar e volta para a mesma capa", () => {
    press("right");
    press("up");
    expect(focusedId.value).toBe("nuke-play");
    press("down");
    expect(focusedId.value).toBe("nuke:1");
  });

  it("o clique numa capa de trás só a traz para a frente", () => {
    act(() => { root.querySelectorAll<HTMLElement>(".nuke-slot")[2].click(); });
    expect(stageGameId.value).toBe("2");
    act(() => { root.querySelector<HTMLElement>('[data-focus-id="nuke:3"]')!.click(); });
    expect(stageGameId.value).toBe("3");
    expect(launchedAt.value).toBe(0);
    expect(root.querySelector(".nuke-slot[data-current=true] .tile")?.getAttribute("aria-label")).toBe("Jogo 3");
  });

  it("a fila recua em direção à explosão e a data é a do dia", () => {
    expect(slotStyle(0).transform).toBe("translate3d(0, 0, 0)");
    expect([slotStyle(8).opacity, slotStyle(-2).opacity]).toEqual([0, 0]);
    const now = new Date(2026, 11, 21, 0, 30).getTime();
    expect(lastPlayedLabel(now - 3_600_000, now)).toBe("Ontem");
    expect(lastPlayedLabel(now - 60_000, now)).toBe("Hoje");
    expect(lastPlayedLabel(now - 7 * 86_400_000, now)).toBe("Há 7 dias");
    expect(lastPlayedLabel(null, now)).toBe("Nunca");
  });
});
