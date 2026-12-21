import { options, render, type VNode } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "../api/tauri";
import type { GameRecord } from "../types";
import {
  compactLibrary, emulators, filteredGames, gameSortMode, games, hydrateStoreFromBackend, resolvedTheme, settings,
} from "../state/appStore";
import { Tile, monogram, titleHue } from "./Tile";

const game = (id: string, extra: Partial<GameRecord> = {}) =>
  ({ id, title: `Jogo ${id}`, sortKey: id, provider: "steam", genres: [], achievementsTotal: 0, achievementsUnlocked: 0, playTimeMs: 0, ...extra }) as unknown as GameRecord;

describe("capas", () => {
  const root = document.createElement("div");
  const defaults = settings.value;
  const drawn: string[] = [];
  const hook = options as unknown as { __r?: (v: VNode<{ game?: GameRecord }>) => void };
  const previous = hook.__r;
  beforeEach(() => {
    hook.__r = (v) => {
      previous?.(v);
      if (v.type === Tile) drawn.push(v.props.game!.id);
    };
  });
  afterEach(() => {
    act(() => render(null, root));
    hook.__r = previous;
    settings.value = defaults;
    games.value = [];
    gameSortMode.value = "recent";
    compactLibrary.value = false;
    vi.restoreAllMocks();
  });

  it("redesenha só a capa que mudou, e nenhuma por um ajuste sem relação", () => {
    act(() => render(<>{["a", "b", "c"].map((id) => <Tile key={id} id={id} game={game(id)} onConfirm={() => {}} />)}</>, root));
    drawn.length = 0;
    // The backend answers with fresh objects even when nothing in them changed.
    act(() => { settings.value = { ...settings.value, bgmVolume: 0.1, playLater: [], completedGames: [], gameRatings: {} }; });
    expect(drawn).toEqual([]);
    act(() => { settings.value = { ...settings.value, gameRatings: { b: 9 } }; });
    expect(drawn).toEqual(["b"]);
    expect(root.querySelectorAll(".tile-badge")).toHaveLength(1);
  });

  it("mostra a capa nova quando o registro do jogo é trocado", () => {
    const show = (boxArtPath: string) =>
      act(() => render(<Tile id="a" game={game("a", { boxArtPath })} onConfirm={() => {}} />, root));
    show("https://x.test/velha.jpg");
    expect(root.querySelector("img")?.getAttribute("src")).toContain("velha");
    show("https://x.test/nova.jpg");
    expect(root.querySelector("img")?.getAttribute("src")).toContain("nova");
  });

  it("não recalcula o tema nem a lista quando outro ajuste é salvo", () => {
    games.value = [game("a"), game("b")];
    const theme = resolvedTheme.value;
    const list = filteredGames.value;
    settings.value = { ...settings.value, sfxVolume: 0.2 };
    expect(resolvedTheme.value).toBe(theme);
    expect(filteredGames.value).toBe(list);
  });

  it("ordena por conquistas e lembra a ordem e o tamanho das capas", () => {
    games.value = [game("a", { achievementsTotal: 10, achievementsUnlocked: 2 }), game("b", { achievementsTotal: 10, achievementsUnlocked: 9 }), game("c")];
    gameSortMode.value = "achievements";
    compactLibrary.value = true;
    expect(filteredGames.value.map((g) => g.id)).toEqual(["b", "a", "c"]);
    expect(JSON.parse(localStorage.getItem("fl_library_view_v1")!)).toEqual({ sort: "achievements", compact: true });
  });

  it("dá a cada jogo sem arte uma capa própria e estável", () => {
    expect(monogram("Tricky Towers")).toBe("TT");
    expect(monogram("PushFPS")).toBe("PU");
    expect(monogram("Órbita: O Jogo")).toBe("ÓO");
    expect(monogram("…")).toBe("");
    expect(monogram("𠮷野 Adventure")).toBe("𠮷A");
    expect(titleHue("PushFPS")).toBe(titleHue("PushFPS"));
    expect(titleHue("PushFPS")).not.toBe(titleHue("Tricky Towers"));
    act(() => render(<Tile id="x" game={game("x")} onConfirm={() => {}} />, root));
    expect(root.querySelector(".tile-fallback span")?.textContent).toBe("Jogo x");
  });

  it("abre sem esperar a detecção de emuladores", async () => {
    let finish!: (list: never[]) => void;
    vi.spyOn(api, "detectEmulators").mockReturnValue(new Promise((r) => { finish = r; }));
    vi.spyOn(api, "listGames").mockResolvedValue([game("a")]);
    await hydrateStoreFromBackend();
    expect(games.value).toHaveLength(1);
    const found = [{ id: "retroarch" }] as unknown as never[];
    finish(found);
    await Promise.resolve();
    await Promise.resolve();
    expect(emulators.value).toBe(found);
  });
});
