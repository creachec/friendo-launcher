import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import * as api from "../../api/tauri";
import { applyLanguageSetting } from "../../i18n";
import { initRouter, popScreen, pushScreen } from "../../nav/router";
import { Outlet } from "../../shell/Outlet";
import { games, settings } from "../../state/appStore";
import { storeCards } from "../../state/catalog";
import { resolveTheme } from "../../theme/manifest";
import type { GameRecord, SavesState, StoreCard } from "../../types";
import { Backdrop } from "../../ui/Backdrop";
import { GamePage } from "./GamePage";

const root = document.createElement("div");

const makeGame = (id: string, appId: string, title: string, over: Partial<GameRecord> = {}): GameRecord => ({
  id,
  provider: "steam",
  providerGameId: appId,
  platformId: "pc",
  platformLabel: "Steam",
  title,
  sortKey: title.toLowerCase(),
  playCount: 3,
  playTimeMs: 7_200_000,
  lastPlayedAt: Date.now() - 60_000,
  favorite: false,
  hidden: false,
  linkedGameIds: [],
  discPaths: [],
  heroPath: `https://example.com/${appId}/hero.jpg`,
  screenshots: [],
  genres: ["Action"],
  developer: "Studio",
  releaseYear: "2024",
  artAlignX: 50,
  artAlignY: 50,
  artZoom: 1,
  achievementsUnlocked: 12,
  achievementsTotal: 40,
  masteredHardcore: false,
  scrapeState: "scraped",
  addedAt: Date.now(),
  lastSeenAt: Date.now(),
  ...over,
});

const makeCard = (appId: number, clip: string | null): StoreCard => ({
  appId,
  image: `https://example.com/${appId}/header.jpg`,
  cover: null,
  hero: `https://example.com/${appId}/hero.jpg`,
  price: null,
  discount: 0,
  clip,
});

const savesFixture: SavesState = {
  folders: [{ path: "C:\\Saves\\HK", stats: { files: 3, bytes: 4096, newest: Date.now() - 10_000 }, error: null }],
  auto: true,
  exclusions: [],
  driveConnected: false,
  backups: [
    {
      id: "b1.zip",
      createdAt: Date.now() - 10_000,
      reason: "manual",
      pc: "Desk",
      stats: { files: 3, bytes: 4096, newest: Date.now() - 10_000 },
      hash: "h1",
    },
  ],
};

const settle = () =>
  act(async () => {
    for (let i = 0; i < 8; i++) await Promise.resolve();
  });

let prevSettings = settings.value;

beforeEach(() => {
  vi.useFakeTimers();
  applyLanguageSetting("pt-BR");
  prevSettings = settings.value;
  settings.value = { ...api.createDefaultShellSettings(), reduceMotion: false };
  storeCards.value = new Map([
    [367520, makeCard(367520, "https://video.example/hk.mp4")],
    [1145360, makeCard(1145360, "https://video.example/hades.mp4")],
  ]);
  games.value = [
    makeGame("steam:367520", "367520", "Hollow Knight"),
    makeGame("steam:1145360", "1145360", "Hades"),
  ];
  vi.spyOn(api, "fetchGameInsights").mockResolvedValue({ gameId: "steam:367520", speedruns: [] });
  vi.spyOn(api, "savesState").mockResolvedValue(savesFixture);
  vi.spyOn(api, "gameStorage").mockResolvedValue({ folder: "D:\\Games\\HK", bytes: 9_600_000_000, shared: false });
  vi.spyOn(HTMLMediaElement.prototype, "play").mockImplementation(() => Promise.resolve());
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, "load").mockImplementation(() => {});
  document.body.append(root);
});

afterEach(() => {
  act(() => render(null, root));
  root.remove();
  games.value = [];
  storeCards.value = new Map();
  settings.value = prevSettings;
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe("GamePage gameplay clip, Antes de jogar and Backdrop isolation", () => {
  it("plays muted gameplay clip on GamePage, pauses when covered, and respects reduced motion", async () => {
    initRouter("game", { gameId: "steam:367520" });
    await act(async () =>
      render(
        <Outlet screens={{ game: GamePage, "game-saves": () => <div data-testid="saves-page">Saves</div> }} />,
        root,
      ),
    );
    await settle();

    // Before delay settles, hero art is visible without a premature video.
    expect(root.querySelector(".game-page-art")).not.toBeNull();
    expect(root.querySelector("video.game-page-clip")).toBeNull();

    await act(async () => {
      vi.advanceTimersByTime(300);
    });
    const video = root.querySelector<HTMLVideoElement>("video.game-page-clip");
    expect(video).not.toBeNull();
    expect(video?.getAttribute("src")).toBe("https://video.example/hk.mp4");
    expect(video?.muted).toBe(true);

    // Covering GamePage with another screen unmounts/pauses the gameplay clip.
    await act(async () => {
      pushScreen("game-saves", { gameId: "steam:367520" });
    });
    await settle();
    expect(root.querySelector("video.game-page-clip")).toBeNull();

    // Returning resumes after settle delay.
    await act(async () => {
      popScreen();
    });
    await settle();
    await act(async () => {
      vi.advanceTimersByTime(300);
    });
    await settle();
    expect(root.querySelector("video.game-page-clip")).not.toBeNull();

    // Enabling reduceMotion removes the video while keeping the hero art.
    await act(async () => {
      settings.value = { ...settings.value, reduceMotion: true };
    });
    await settle();
    expect(root.querySelector("video.game-page-clip")).toBeNull();
    expect(root.querySelector(".game-page-art")).not.toBeNull();
  });

  it("shows discreet real 'Antes de jogar' data while keeping Jogar primary and auto-focused", async () => {
    settings.value = {
      ...settings.value,
      launchOptions: { "steam:367520": "-dx12" },
      hudPauseGameIds: ["steam:367520"],
    };
    initRouter("game", { gameId: "steam:367520" });
    await act(async () =>
      render(
        <Outlet screens={{ game: GamePage, "game-saves": () => <div>Saves</div> }} />,
        root,
      ),
    );
    await settle();

    const playBtn = root.querySelector<HTMLButtonElement>('[data-focus-id="gp:play"]');
    expect(playBtn).not.toBeNull();
    expect(playBtn?.classList.contains("btn-primary")).toBe(true);
    expect(playBtn?.hasAttribute("data-autofocus")).toBe(true);

    const before = root.querySelector(".before-play");
    expect(before).not.toBeNull();
    expect(before?.textContent).toContain("Antes de jogar");
    expect(before?.textContent).toContain("1 backup");
    expect(before?.textContent).toContain("Hoje às");
    expect(before?.textContent).toContain("Automático");
    expect(before?.textContent).toContain("Faltam 28 conquistas");
    expect(before?.textContent).toContain("-dx12");
    expect(before?.textContent).toContain("Ativada");
    expect(before?.textContent).toMatch(/GiB/);
  });

  it("Backdrop plays clip on Início, never behind system screens, and never shows stale clip on focus switch", async () => {
    const theme = resolveTheme("palco");
    const g1 = games.value[0];
    const g2 = games.value[1];

    await act(async () =>
      render(
        <Backdrop theme={theme} heroUrl={g1.heroPath} clipGame={g1} allowGameBackdrop={false} onHome onStart />,
        root,
      ),
    );
    await act(async () => {
      vi.advanceTimersByTime(800);
    });
    expect(root.querySelector("video.bg-hero-clip")).toBeNull();

    // Now on Início: clip starts after settle delay.
    await act(async () =>
      render(
        <Backdrop theme={theme} heroUrl={g1.heroPath} clipGame={g1} allowGameBackdrop onHome onStart />,
        root,
      ),
    );
    await act(async () => {
      vi.advanceTimersByTime(700);
    });
    expect(root.querySelector("video.bg-hero-clip")?.getAttribute("src")).toBe("https://video.example/hk.mp4");

    // Switching focus to g2 immediately drops g1's video before g2 settles (zero stale clip).
    await act(async () =>
      render(
        <Backdrop theme={theme} heroUrl={g2.heroPath} clipGame={g2} allowGameBackdrop onHome onStart />,
        root,
      ),
    );
    expect(root.querySelector("video.bg-hero-clip")).toBeNull();

    await act(async () => {
      vi.advanceTimersByTime(700);
    });
    expect(root.querySelector("video.bg-hero-clip")?.getAttribute("src")).toBe("https://video.example/hades.mp4");
  });
});
