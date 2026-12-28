import { ArtworkPickerScreen } from "./games/ArtworkPickerScreen";
import { GamePage } from "./games/GamePage";
// ============================================================================
// Friendo Launcher — Unit & Render Tests for Views, Catalogs & Tauri IPC
// ============================================================================

import { beforeEach, describe, expect, it, vi } from "vitest";
import { h, render } from "preact";
import { applyLanguageSetting } from "../i18n";

beforeEach(() => {
  applyLanguageSetting("pt-BR");
});
import {
  CHIRPER_MASCOTS,
  createNetplayRoom,
  detectTailscale,
  friendoLogin,
  friendoLogout,
  getMessages,
  getNetplayRoom,
  getSettings,
  getSocialState,
  isTauriRuntime,
  joinVoiceChannel,
  leaveNetplayRoom,
  leaveVoiceChannel,
  listChirpers,
  listNotifications,
  listRssFeeds,
  listSecretKeys,
  markAllNotificationsRead,
  saveSettings,
  sendMessage,
  setGameBarHijackDisabled,
  setSecret,
  subscribeEvent,
  toAssetUrl,
  toggleModoGamerBoost,
  toggleVoiceDeafen,
  toggleVoiceMute,
  triggerTestNotification,
  updateProfileStatus,
} from "../api/tauri";
import { OverlayApp } from "./overlay/OverlayApp";
import { listGuildChannels, listGuilds, netplayInviteCode, joinNetplayRoom } from "../api/tauri";
import { HINTS } from "./system/hints";

describe("Dicas", () => {
  it("explains the launcher without names of removed features", () => {
    const ids = new Set(HINTS.map((h) => h.id));
    expect(ids.size).toBe(HINTS.length);
    expect(HINTS.length).toBeGreaterThanOrEqual(8);
    const all = HINTS.map((h) => `${h.title} ${h.body} ${h.tip ?? ""}`).join(" ").toLowerCase();
    for (const gone of ["tuzi", "vita", "xmb", "links", "shopii", "widgets", "roda 3d"]) {
      expect(all, gone).not.toContain(gone);
    }
    for (const h of HINTS) expect(h.body.length).toBeGreaterThan(40);
  });
});

describe("Chirper Mascots", () => {
  it("exposes 12 distinct Chirper mascots with valid audio synthesis patterns", async () => {
    expect(CHIRPER_MASCOTS).toHaveLength(12);
    const fromApi = await listChirpers();
    expect(fromApi).toHaveLength(12);

    const ids = new Set(fromApi.map((m) => m.id));
    expect(ids.size).toBe(12);
    expect(ids.has("friendo_crimson")).toBe(true);
    expect(ids.has("friendo_sage")).toBe(true);

    for (const mascot of fromApi) {
      expect(mascot.pitchHz).toBeGreaterThan(100);
      expect(mascot.pattern.length).toBeGreaterThanOrEqual(2);
      expect(mascot.accentColor).toMatch(/^#/);
    }
  });
});

describe("src/api/tauri.ts safe browser/non-Tauri fallbacks", () => {
  it("detects non-Tauri runtime cleanly and resolves asset URLs", async () => {
    expect(isTauriRuntime()).toBe(false);
    expect(toAssetUrl("https://example.com/art.png")).toBe("https://example.com/art.png");
    expect(toAssetUrl(null)).toBeUndefined();

    const unsub = await subscribeEvent("dash-notification", () => {});
    expect(typeof unsub).toBe("function");
    unsub();
  });

  it("round-trips settings, DPAPI secrets, Modo Gamer, and Game Bar flags", async () => {
    const initial = await getSettings();
    expect(initial.themeId).toBe("friendo_sala_palco");

    const updated = await saveSettings({ ...initial, crtDimEnabled: true });
    expect(updated.crtDimEnabled).toBe(true);

    const keys = await setSecret("ra_api_key", "secret-demo-123");
    expect(keys).toContain("ra_api_key");
    expect(await listSecretKeys()).toContain("ra_api_key");

    const boostOn = await toggleModoGamerBoost(true);
    expect(boostOn.active).toBe(true);
    expect(boostOn.freedRamMb).toBeGreaterThan(0);

    const gb = await setGameBarHijackDisabled(true);
    expect(gb.gameBarGuideHijackEnabled).toBe(false);
  });

  it("handles Friendo Voice social, chat sketches, voice call, and notifications safely", async () => {
    const logged = await friendoLogin(
      "https://voice.example/api/v9",
      "player@example.com",
      "demo-pass",
    );
    expect(logged.profile.connectedFriendoVoice).toBe(true);

    const prof = await updateProfileStatus("Jogando Chrono Trigger!", "online", "friendo_sage");
    expect(prof.customStatus).toBe("Jogando Chrono Trigger!");
    expect(prof.chirperId).toBe("friendo_sage");

    const msg = await sendMessage(
      "chan-test",
      "Bora Netplay!",
      "data:image/png;base64,iVBORw0KGgo=",
      "ABCD-1234",
      "Monster Hunter Freedom Unite",
    );
    expect(msg.netplayRoomCode).toBe("ABCD-1234");
    const history = await getMessages("chan-test");
    expect(history.some((m) => m.id === msg.id)).toBe(true);

    const joined = await joinVoiceChannel("room-1", "Palco Principal", "demo");
    expect(joined.call.connected).toBe(true);
    expect(joined.livekit).toBeNull(); // no media server in the browser preview
    const muted = await toggleVoiceMute();
    expect(muted.muted).toBe(true);
    const deaf = await toggleVoiceDeafen();
    expect(deaf.deafened).toBe(true);
    const left = await leaveVoiceChannel();
    expect(left.connected).toBe(false);

    const notif = await triggerTestNotification();
    expect(notif.read).toBe(false);
    await markAllNotificationsRead();
    const afterRead = await listNotifications();
    expect(afterRead.every((n) => n.read)).toBe(true);

    const out = await friendoLogout();
    expect(out.profile.connectedFriendoVoice).toBe(false);
    const socialNow = await getSocialState();
    expect(socialNow.profile.connectedFriendoVoice).toBe(false);
  });

  it("handles RSS feeds and Netplay rooms", async () => {
    const feeds = await listRssFeeds();
    expect(feeds.length).toBeGreaterThanOrEqual(4);

    const ts = await detectTailscale();
    expect(typeof ts.connected).toBe("boolean");

    const room = await createNetplayRoom("psp:mhfu");
    expect(room.roomCode).toMatch(/^[A-Z0-9]{4}-[A-Z0-9]{4}$/);
    expect(room.transport).toBe("tailscale");
    expect((await getNetplayRoom())?.roomCode).toBe(room.roomCode);
    // The invite carries the host address so the friend can connect.
    const code = await netplayInviteCode();
    expect(code).toBe(`${room.roomCode}@${room.hostVirtualIp}:${room.port}`);
    await leaveNetplayRoom();
    expect(await getNetplayRoom()).toBeNull();

    const joined = await joinNetplayRoom("WXYZ-2345@100.64.0.9:55435", "psp:mhfu");
    expect(joined.status).toBe("joined");
    expect(joined.hostVirtualIp).toBe("100.64.0.9");
    expect(joined.port).toBe(55435);
    await leaveNetplayRoom();
  });

  it("lists Friendo Voice servers with text channels and voice rooms", async () => {
    const guilds = await listGuilds();
    expect(guilds.length).toBeGreaterThan(0);
    const channels = await listGuildChannels(guilds[0].id);
    const kinds = new Set(channels.map((c) => c.kind));
    expect(kinds.has("text") && kinds.has("voice")).toBe(true);
    const room = channels.find((c) => c.kind === "voice" && c.members.length > 0);
    expect(room?.members[0].name).toBeTruthy();

  });
});

describe("View components smoke rendering", () => {
  it("renders all exported views cleanly in JSDOM", () => {
    const mount = document.createElement("div");
    document.body.appendChild(mount);

    render(h(OverlayApp, {}), mount);
    // HUD estilo guia: a aba Início abre primeiro; o volume fica na aba "Som".
    expect(mount.textContent).toContain("Voltar ao jogo");
    expect(mount.textContent).toContain("Encerrar jogo");

    render(null, mount);
    mount.remove();
  });
});

describe("session length in the recap", () => {
  it("drops the seconds and reads naturally", async () => {
    const { formatSessionShort, formatPlayTime } = await import("../state/appStore");
    expect(formatPlayTime(3_600_000)).toBe("1h");
    expect(formatPlayTime(2.3 * 3_600_000)).toBe("2,3h");
    expect(formatSessionShort(20_000)).toBe("menos de 1 min");
    expect(formatSessionShort(45 * 60_000 + 30_000)).toBe("45 min");
    expect(formatSessionShort(90 * 60_000)).toBe("1h 30min");
    expect(formatSessionShort(2 * 3600_000)).toBe("2h");
    expect(formatSessionShort(3600_000 + 5 * 60_000)).toBe("1h 05min");
  });
});

describe("Barra Cruzada home (Onda theme)", () => {
  it("shows categories across and the games of the open category down", async () => {
    const store = await import("../state/appStore");
    const { HomeScreen, homeSection } = await import("./games/HomeScreen");
    const prevSettings = store.settings.value;
    const prevGames = store.games.value;
    store.settings.value = { ...prevSettings, themeId: "onda", themeVariant: "", layoutOverride: "" };
    const base = {
      provider: "steam", providerGameId: "1", platformId: "pc", platformLabel: "PC", playCount: 0, playTimeMs: 0, favorite: false,
      hidden: false, linkedGameIds: [], discPaths: [], screenshots: [], genres: [], artAlignX: 50, artAlignY: 50, artZoom: 1,
      achievementsUnlocked: 0, achievementsTotal: 0, masteredHardcore: false, scrapeState: "", addedAt: 0, lastSeenAt: 0,
    };
    store.games.value = [
      { ...base, id: "a", title: "Antigo", sortKey: "antigo", lastPlayedAt: 1 },
      { ...base, id: "b", title: "Recente", sortKey: "recente", lastPlayedAt: 99, playTimeMs: 3_600_000 },
    ] as never;
    homeSection.value = "biblioteca"; // the dock section folds into "Jogos"
    const mount = document.createElement("div");
    document.body.appendChild(mount);
    try {
      render(h(HomeScreen, { entry: { key: "home#1", id: "home", params: {} } } as never), mount);

      expect(mount.querySelector(".xb")).not.toBeNull();
      expect(mount.querySelector(".dock")).toBeNull();
      const current = mount.querySelector('.xb-cat[aria-current="page"]');
      expect(current?.textContent).toContain("Jogos");
      const titles = Array.from(mount.querySelectorAll(".xb-title")).map((e) => e.textContent);
      expect(titles).toEqual(["Downloads", "Recente", "Antigo"]); // Downloads shortcut + last played first
      expect(mount.textContent).toContain("1h jogadas");
    } finally {
      render(null, mount);
      mount.remove();
      store.settings.value = prevSettings;
      store.games.value = prevGames;
      homeSection.value = "inicio";
    }
  });
});

describe("v1.0.1 QA regressions", () => {
  it("KeyboardScreen exposes Colar button and accepts clipboard paste events", async () => {
    const { KeyboardScreen } = await import("./system/KeyboardScreen");
    const mount = document.createElement("div");
    document.body.appendChild(mount);

    render(
      h(KeyboardScreen, {
        entry: {
          key: "kb#1",
          id: "keyboard",
          params: {
            reqId: "req-paste",
            title: "Chave API",
            initial: "",
            placeholder: "Cole sua chave",
            secret: false,
            maxLength: 200,
            submitLabel: "Salvar",
          },
        },
      } as never),
      mount,
    );

    expect(mount.textContent).toContain("Colar");
    expect(mount.textContent).toContain("Ctrl+V para colar");
    await new Promise((r) => setTimeout(r, 20));

    const ev = new Event("paste", { bubbles: true, cancelable: true }) as Event & {
      clipboardData?: { getData: (t: string) => string };
    };
    ev.clipboardData = { getData: () => "  sgdb-key-999\r\n" };
    window.dispatchEvent(ev);
    await new Promise((r) => setTimeout(r, 20));

    expect(mount.querySelector(".kb-field")?.textContent).toContain("sgdb-key-999");

    render(null, mount);
    mount.remove();
  });

  it("Backdrop suppresses game hero art when allowGameBackdrop is false", async () => {
    const { Backdrop } = await import("../ui/Backdrop");
    const { resolveTheme } = await import("../theme/manifest");
    const theme = resolveTheme("friendo_sala_palco");
    const mount = document.createElement("div");
    document.body.appendChild(mount);

    render(
      h(Backdrop, {
        theme,
        heroUrl: "https://example.com/game-hero.jpg",
        allowGameBackdrop: false,
      }),
      mount,
    );
    await new Promise((r) => setTimeout(r, 20));
    expect(mount.querySelector(".bg-hero")).toBeNull();

    render(null, mount);
    mount.remove();
  });

  it("OnboardingScreen does not switch theme on focus, isolates controller test, and configures official Friendo Voice + API guides", async () => {
    const store = await import("../state/appStore");
    const { OnboardingScreen } = await import("./system/OnboardingScreen");
    const prevSettings = store.settings.value;
    store.settings.value = { ...prevSettings, themeId: "friendo_sala_palco" };
    const mount = document.createElement("div");
    document.body.appendChild(mount);

    render(
      h(OnboardingScreen, { entry: { key: "ob#1", id: "onboarding", params: {} } } as never),
      mount,
    );

    // Go to Step 2 (Tema)
    const nextBtn1 = Array.from(mount.querySelectorAll("button")).find((b) =>
      b.textContent?.includes("Próximo"),
    );
    nextBtn1?.click();
    await new Promise((r) => setTimeout(r, 20));

    // Focus another theme card: theme must NOT change on focus
    const cristalBtn = Array.from(mount.querySelectorAll(".ob-theme")).find((b) =>
      b.textContent?.includes("Cristal"),
    ) as HTMLButtonElement | undefined;
    expect(cristalBtn).toBeTruthy();
    cristalBtn?.focus();
    await new Promise((r) => setTimeout(r, 20));
    expect(store.settings.value.themeId).toBe("friendo_sala_palco");

    // Confirm (click) DOES switch theme
    cristalBtn?.click();
    await new Promise((r) => setTimeout(r, 20));
    expect(store.settings.value.themeId).toBe("cristal");

    // Step 3 (Controle) has dedicated Testar controle button
    const nextBtn2 = Array.from(mount.querySelectorAll("button")).find((b) =>
      b.textContent?.includes("Próximo"),
    );
    nextBtn2?.click();
    await new Promise((r) => setTimeout(r, 20));
    expect(mount.textContent).toContain("Testar controle");

    // Step 4 (Bibliotecas) -> Step 5 (Contas)
    Array.from(mount.querySelectorAll("button"))
      .find((b) => b.textContent?.includes("Próximo"))
      ?.click();
    await new Promise((r) => setTimeout(r, 20));
    Array.from(mount.querySelectorAll("button"))
      .find((b) => b.textContent?.includes("Próximo"))
      ?.click();
    await new Promise((r) => setTimeout(r, 20));

    const text = mount.textContent ?? "";
    expect(text).toContain("Friendo Voice");
    expect(text).not.toContain("servidor próprio");
    expect(text).toContain("SteamGridDB");
    expect(text).toContain("IGDB");
    expect(text).toContain("Como pegar a chave do SteamGridDB?");
    expect(text).toContain("Como pegar as chaves da IGDB?");

    render(null, mount);
    mount.remove();
    store.settings.value = prevSettings;
  });
});

describe("SteamGridDB & IGDB deep integration UI", () => {
  it("GamePage displays IGDB rating and Trailer button when metadata is present", async () => {
    const store = await import("../state/appStore");
    const prevGames = store.games.value;
    store.games.value = [
      {
        id: "steam:367520",
        provider: "steam",
        providerGameId: "367520",
        platformId: "steam",
        platformLabel: "Steam",
        title: "Hollow Knight",
        sortKey: "hollow knight",
        playCount: 3,
        playTimeMs: 7_200_000,
        favorite: true,
        hidden: false,
        linkedGameIds: [],
        discPaths: [],
        screenshots: [],
        genres: ["Adventure", "Indie"],
        developer: "Team Cherry",
        releaseYear: "2017",
        igdbRating: 92,
        trailerUrl: "https://www.youtube.com/watch?v=Y2amTl5lBYM",
        artAlignX: 50,
        artAlignY: 50,
        artZoom: 1,
        achievementsUnlocked: 0,
        achievementsTotal: 0,
        masteredHardcore: false,
        scrapeState: "scraped",
        addedAt: Date.now(),
        lastSeenAt: Date.now(),
      },
    ];

    const apiMod = await import("../api/tauri");
    const openSpy = vi.spyOn(apiMod, "openExternalUrl").mockResolvedValue(undefined);
    const mount = document.createElement("div");
    document.body.appendChild(mount);
    try {
      render(
        h(GamePage, { entry: { key: "gp-test", id: "game", overlay: false, params: { gameId: "steam:367520" } } }),
        mount,
      );
      await vi.waitFor(() => {
        expect(mount.textContent ?? "").toContain("92/100");
      });
      const text = mount.textContent ?? "";
      expect(text).toContain("IGDB");
      const trailerBtn = Array.from(mount.querySelectorAll("button")).find(
        (btn) => btn.textContent?.trim() === "Trailer",
      );
      expect(trailerBtn).toBeTruthy();
      trailerBtn!.click();
      expect(openSpy).toHaveBeenCalledWith("https://www.youtube.com/watch?v=Y2amTl5lBYM");
    } finally {
      openSpy.mockRestore();
      render(null, mount);
      mount.remove();
      store.games.value = prevGames;
    }
  });

  it("ArtworkPickerScreen renders toolbar and empty guidance when no items returned", async () => {
    const store = await import("../state/appStore");
    const apiMod = await import("../api/tauri");
    const prevGames = store.games.value;
    const searchSpy = vi.spyOn(apiMod, "searchGameArtwork").mockResolvedValue([]);
    const mount = document.createElement("div");
    document.body.appendChild(mount);
    try {
      store.games.value = [
        {
          id: "emu:ct",
          provider: "emulator",
          providerGameId: "snes:ct",
          platformId: "snes",
          platformLabel: "SNES",
          title: "Chrono Trigger",
          sortKey: "chrono trigger",
          playCount: 0,
          playTimeMs: 0,
          favorite: false,
          hidden: false,
          linkedGameIds: [],
          discPaths: [],
          screenshots: [],
          genres: [],
          artAlignX: 50,
          artAlignY: 50,
          artZoom: 1,
          achievementsUnlocked: 0,
          achievementsTotal: 0,
          masteredHardcore: false,
          scrapeState: "local",
          addedAt: Date.now(),
          lastSeenAt: Date.now(),
        },
      ];

      render(
        h(ArtworkPickerScreen, {
          entry: {
            key: "ap-test",
            overlay: false,
            id: "artwork-picker",
            params: { gameId: "emu:ct", slotKey: "boxArtPath", apiSlot: "cover", label: "Capa" },
          },
        }),
        mount,
      );
      await vi.waitFor(() => {
        expect(mount.textContent ?? "").toContain("Nenhuma arte encontrada para");
      });
      const text = mount.textContent ?? "";
      expect(searchSpy).toHaveBeenCalledWith("emu:ct", "cover", undefined, 16);
      expect(text).toContain("Capa · Chrono Trigger");
      expect(text).toContain("Escolher arquivo do PC");
      expect(text).toContain("Buscar outro título");
      expect(text).not.toContain("Não foi possível carregar artes online");
    } finally {
      searchSpy.mockRestore();
      render(null, mount);
      mount.remove();
      store.games.value = prevGames;
    }
  });
});
