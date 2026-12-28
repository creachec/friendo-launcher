import { beforeEach, afterEach, describe, it, expect, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import * as keyboard from "../../ui/keyboard";
import * as api from "../../api/tauri";
import { applyLanguageSetting } from "../../i18n";
import { profile, games } from "../../state/appStore";
import { cachedVoice, loadPlayer, type PlayerSnapshot } from "../../state/player";
import { initRouter, topScreen } from "../../nav/router";
import type { GameRecord } from "../../types";
import { PlayerHub } from "./PlayerHub";
import { AchievementsScreen } from "./Achievements";

function fixture(): PlayerSnapshot {
  return {
    local: [],
    offline: false,
    voice: {
      player: {
        id: "17",
        name: "Lia",
        username: "lia",
        accent: "#afe163",
        avatar: "/photo.png",
        decoration: "/frame.png",
        banner: "/banner.png",
        tag: "OK",
      },
      accounts: [{ provider: "steam", name: "Jogadora", state: "connected" }],
      current: "Jogo de teste",
      partial: false,
      hidden: false,
      library: {
        total: 2,
        summary: { played: 2, total_ms: 10800000, recent_ms: 60000, achievements_earned: 12, achievements_total: 20 },
        items: [
          { provider: "steam", external_id: "730", name: "CS", total_ms: 7200000, last_played_at: null },
          {
            provider: "playstation",
            external_id: "trophy:ABC:trophy2",
            name: "AB",
            total_ms: 3600000,
            last_played_at: null,
            achievements: { earned: 12, total: 20 },
          },
        ],
      },
      stats: { games: 1, ms: 3600000, sessions: 16 },
      history: [{ name: "Último", at: Date.now() - 1000, ms: 5_400_000 }],
    },
  };
}
describe("Troféus e perfil", () => {
  const initial = profile.peek();
  const root = document.createElement("div");
  const byId = (id: string) => root.querySelector<HTMLButtonElement>(`[data-focus-id="${id}"]`)!;
  const click = (id: string) => act(() => byId("ph:" + id).click());
  const mount = async () => {
    act(() => render(<PlayerHub />, root));
    await act(async () => {
      await Promise.resolve();
    });
  };
  beforeEach(() => {
    applyLanguageSetting("pt-BR");
    initRouter("home");
    document.body.append(root);
    profile.value = { ...initial, connectedFriendoVoice: true, userId: "17" };
    vi.spyOn(api, "playerSnapshot").mockResolvedValue(fixture());
  });
  afterEach(() => {
    act(() => render(null, root));
    root.remove();
    profile.value = initial;
    games.value = [];
    vi.restoreAllMocks();
  });
  it("mostra a identidade equipada, períodos separados e conexões filtráveis sem login adicional", async () => {
    await mount();
    expect(root.querySelector("h1")?.textContent).toBe("Lia");
    expect(root.querySelector(".ph-decoration")?.getAttribute("src")).toBe("/frame.png");
    expect(root.querySelector(".ph-score")?.textContent).toContain("12 de 20");
    expect(root.querySelector(".ph-metrics")?.textContent).toContain("3 h");
    expect(root.querySelector(".ph-daily")?.textContent).toContain("1,5 h");
    click("3");
    expect(root.querySelectorAll(".ph-graph i")).toHaveLength(14);
    expect(root.textContent).toContain("Último");
    click("4");
    click("account:steam");
    expect(byId("ph:2").getAttribute("aria-pressed")).toBe("true");
    expect(root.querySelectorAll(".ph-game")).toHaveLength(1);
    expect(byId("ph:game:steam:730")).toBeTruthy();
    expect(api.playerSnapshot).toHaveBeenCalledTimes(1);
  });
  it("consulta a Steam ao abrir um jogo sem total prévio e restaura a lista de conquistas", async () => {
    vi.spyOn(api, "playerTrophies").mockResolvedValue([{ title: "Começo", unlocked: true }]);
    await mount();
    click("1");
    expect(root.querySelector(".ph-earned")?.textContent).toContain("60%");
    click("game:steam:730");
    expect(topScreen.peek().params).toEqual({ voiceKey: "steam:730", owner: "17" });
    act(() => render(<AchievementsScreen entry={topScreen.peek()} />, root));
    await act(async () => {
      await Promise.resolve();
    });
    expect(api.playerTrophies).toHaveBeenCalledWith("17", "steam", "730");
    expect(root.textContent).toContain("Começo");
    act(() => byId("af:locked").click());
    expect(root.textContent).not.toContain("Começo");
  });
  it("funciona com a biblioteca local e sem conta", async () => {
    profile.value = initial;
    games.value = [
      {
        id: "1",
        provider: "epic",
        title: "Jogo local",
        playTimeMs: 3600000,
        achievementsTotal: 7,
        achievementsUnlocked: 2,
      } as GameRecord,
    ];
    vi.mocked(api.playerSnapshot).mockResolvedValue({ voice: null, local: [], offline: false });
    await mount();
    expect(root.textContent).toContain("2 de 7");
    click("1");
    expect(root.textContent).toContain("Jogo local");
    click("4");
    click("settings");
    expect(topScreen.peek().params.section).toBe("contas");
  });
  it("busca jogos pelo teclado da TV e limpa o filtro sem nova consulta", async () => {
    vi.spyOn(keyboard, "askText").mockResolvedValue("cs");
    await mount();
    click("2");
    click("search");
    await act(async () => {
      await Promise.resolve();
    });
    expect(root.querySelectorAll(".ph-game")).toHaveLength(1);
    click("clear");
    expect(root.querySelectorAll(".ph-game")).toHaveLength(2);
    expect(api.playerSnapshot).toHaveBeenCalledTimes(1);
  });
  it("descarta uma resposta tardia quando muda a conta", async () => {
    let finish!: (s: PlayerSnapshot) => void;
    vi.mocked(api.playerSnapshot).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    );
    const pending = loadPlayer(true);
    profile.value = { ...initial, userId: "99", connectedFriendoVoice: true };
    finish(fixture());
    await pending;
    expect(cachedVoice.peek()).toBeNull();
    await loadPlayer(true);
    expect(cachedVoice.peek()).toBeNull();
  });
  it("separa a atividade PlayStation dos conjuntos de troféus com o mesmo nome", async () => {
    const data = fixture();
    data.voice!.library!.items.push({
      provider: "playstation",
      external_id: "title:AB",
      name: "AB",
      total_ms: 12000,
      last_played_at: null,
    });
    vi.mocked(api.playerSnapshot).mockResolvedValue(data);
    await mount();
    click("1");
    click("source:playstation");
    expect(root.querySelectorAll(".ph-game")).toHaveLength(1);
    click("2");
    click("game:playstation:title:ab");
    act(() => render(<AchievementsScreen entry={topScreen.peek()} />, root));
    act(() => byId("ach:set:0").click());
    expect(topScreen.peek().params.voiceKey).toBe("playstation:trophy:abc:trophy2");
  });
  it("um histórico oculto não usa a atividade do PC como se fosse do Voice", async () => {
    const report = fixture();
    report.voice!.hidden = true;
    report.voice!.history = null;
    report.voice!.stats = null;
    report.local = [{ name: "Pessoal", ms: 45000, at: Date.now() - 1000 }];
    vi.mocked(api.playerSnapshot).mockResolvedValue(report);
    await mount();
    click("3");
    expect(root.textContent).toContain("Histórico privado");
    expect(root.textContent).not.toContain("Pessoal");
  });
});
