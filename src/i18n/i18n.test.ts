import fs from "node:fs";
import path from "node:path";
import { h, render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  applyLanguageSetting,
  compareLocale,
  createLocalizedError,
  en,
  formatDate,
  formatNumber,
  languageOptions,
  locale,
  localizeBackendText,
  localizeError,
  ptBR,
  resolveLocale,
  setSystemLocale,
  t,
  tFor,
  type TranslationKey,
} from "./index";
import * as api from "../api/tauri";
import { createDefaultShellSettings, normalizeLoadedSettings } from "../api/tauri";
import { OverlayApp } from "../views/overlay/OverlayApp";
import { ToastWindowApp } from "../views/overlay/ToastWindowApp";
import { searchGames } from "../state/search";
import type { GameRecord } from "../types";

function extractVariables(template: string): Set<string> {
  const vars = new Set<string>();
  let i = 0;
  while (i < template.length) {
    const open = template.indexOf("{", i);
    if (open < 0) break;
    let depth = 0;
    let close = -1;
    for (let j = open; j < template.length; j++) {
      if (template[j] === "{") depth++;
      else if (template[j] === "}") {
        depth--;
        if (depth === 0) {
          close = j;
          break;
        }
      }
    }
    if (close < 0) break;
    const expr = template.slice(open + 1, close);
    const comma = expr.indexOf(",");
    if (comma < 0) {
      vars.add(expr.trim());
    } else {
      const name = expr.slice(0, comma).trim();
      vars.add(name);
      // Recurse into plural sub-blocks to capture nested placeholders like {otherVar}.
      const rest = expr.slice(comma + 1);
      const secondComma = rest.indexOf(",");
      if (secondComma >= 0) {
        const body = rest.slice(secondComma + 1);
        let k = 0;
        while (k < body.length) {
          const bOpen = body.indexOf("{", k);
          if (bOpen < 0) break;
          let d = 0;
          let bClose = -1;
          for (let m = bOpen; m < body.length; m++) {
            if (body[m] === "{") d++;
            else if (body[m] === "}") {
              d--;
              if (d === 0) {
                bClose = m;
                break;
              }
            }
          }
          if (bClose < 0) break;
          for (const nested of extractVariables(body.slice(bOpen + 1, bClose))) {
            vars.add(nested);
          }
          k = bClose + 1;
        }
      }
    }
    i = close + 1;
  }
  return vars;
}

function walkRustFiles(dir: string): string[] {
  const out: string[] = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walkRustFiles(full));
    else if (entry.name.endsWith(".rs")) out.push(full);
  }
  return out;
}

describe("i18n dictionaries, variables, and glossary parity", () => {
  it("pt-BR.ts and en.ts have identical keys and non-empty translations", () => {
    const ptKeys = Object.keys(ptBR).sort();
    const enKeys = Object.keys(en).sort();
    expect(enKeys).toEqual(ptKeys);
    for (const k of ptKeys as TranslationKey[]) {
      expect(ptBR[k].trim().length, `pt-BR key "${k}" is empty`).toBeGreaterThan(0);
      expect(en[k].trim().length, `en key "${k}" is empty`).toBeGreaterThan(0);
    }
  });

  it("pt-BR.ts and en.ts use identical placeholders and plural variables in every entry", () => {
    const mismatches: string[] = [];
    for (const k of Object.keys(ptBR) as TranslationKey[]) {
      const ptVars = [...extractVariables(ptBR[k])].sort();
      const enVars = [...extractVariables(en[k])].sort();
      if (JSON.stringify(ptVars) !== JSON.stringify(enVars)) {
        mismatches.push(`${k}: pt=[${ptVars.join(",")}] en=[${enVars.join(",")}]`);
      }
      const ptHasPlural = ptBR[k].includes(", plural,");
      const enHasPlural = en[k].includes(", plural,");
      if (ptHasPlural !== enHasPlural) {
        mismatches.push(`${k}: plural mismatch (pt=${ptHasPlural}, en=${enHasPlural})`);
      }
      if (enHasPlural && !en[k].includes("other {")) {
        mismatches.push(`${k}: en plural missing "other {...}" form`);
      }
    }
    expect(mismatches).toEqual([]);
  });

  it("every @@i18n: key referenced in Rust exists in both pt-BR.ts and en.ts", () => {
    const rustRoot = path.resolve(process.cwd(), "src-tauri", "src");
    const used = new Set<string>();
    const msgRe = /msg(?:_params)?\s*\(\s*"([A-Za-z0-9_.-]+)"/g;
    const markerRe = /@@i18n:([A-Za-z0-9_.-]+)/g;

    for (const file of walkRustFiles(rustRoot)) {
      const src = fs.readFileSync(file, "utf8");
      for (const m of src.matchAll(msgRe)) used.add(m[1]);
      for (const m of src.matchAll(markerRe)) used.add(m[1]);
    }

    expect(used.size).toBeGreaterThan(50);
    const missing = [...used].filter((k) => !Object.prototype.hasOwnProperty.call(ptBR, k)).sort();
    expect(missing).toEqual([]);
  });

  it("matches the mandatory English glossary verbatim", () => {
    expect(en["nav.home"]).toBe("Home");
    expect(en["nav.games"]).toBe("Games");
    expect(en["nav.library"]).toBe("Library");
    expect(en["nav.media"]).toBe("Media");
    expect(en["nav.more"]).toBe("More");
    expect(en["nav.settings"]).toBe("Settings");
    expect(en["settings.section.contas"]).toBe("Accounts");
    expect(en["common.play"]).toBe("Play");
    expect(en["common.search"]).toBe("Search");
    expect(en["common.options"]).toBe("Options");
    expect(en["common.back"]).toBe("Back");
    expect(en["settings.section.controle"]).toBe("Controller");
    expect(en["nav.trophies"]).toBe("Trophies");
    expect(en["nav.achievements"]).toBe("Achievements");
    expect(en["overlay.instantReplay"]).toBe("Instant replay");
    expect(en["nuke.playTime"]).toBe("Play time");
    expect(en["nuke.lastPlayed"]).toBe("Last played");
    expect(en["organizer.tab.couch"]).toBe("Couch");
    expect(en["downloads.nav.sources"]).toBe("My sources");

    // 9 themes + 4 Nuke palettes
    expect(en["themes.cristal.name"]).toBe("Crystal");
    expect(en["themes.palco.name"]).toBe("Stage");
    expect(en["themes.onda.name"]).toBe("Wave");
    expect(en["themes.bolhas.name"]).toBe("Bubbles");
    expect(en["themes.capas.name"]).toBe("Covers");
    expect(en["themes.fliperama.name"]).toBe("Arcade");
    expect(en["themes.orbita.name"]).toBe("Orbit");
    expect(en["themes.lumen.name"]).toBe("Lumen");
    expect(en["themes.nuke.name"]).toBe("Nuke");
    expect(en["palettes.nuke-fissao"]).toBe("Fission");
    expect(en["palettes.nuke-cherenkov"]).toBe("Cherenkov");
    expect(en["palettes.nuke-uranio"]).toBe("Uranium");
    expect(en["palettes.nuke-fusao"]).toBe("Fusion");
  });

  it("language selector keeps native names in both locales", () => {
    applyLanguageSetting("pt-BR");
    expect(languageOptions()).toEqual([
      { id: "auto", label: "Automático" },
      { id: "pt-BR", label: "Português (Brasil)", lang: "pt-BR" },
      { id: "en", label: "English", lang: "en" },
    ]);
    applyLanguageSetting("en");
    expect(languageOptions()).toEqual([
      { id: "auto", label: "Automatic" },
      { id: "pt-BR", label: "Português (Brasil)", lang: "pt-BR" },
      { id: "en", label: "English", lang: "en" },
    ]);
  });
});

describe("auto locale resolution, legacy settings, and formatting", () => {
  afterEach(() => {
    setSystemLocale("pt-BR");
    applyLanguageSetting("pt-BR");
  });

  it("resolves auto mode for Portuguese (any country), English, and Spanish Windows locales", () => {
    expect(resolveLocale("auto", "pt-BR")).toBe("pt-BR");
    expect(resolveLocale("auto", "pt-PT")).toBe("pt-BR");
    expect(resolveLocale("auto", "pt_BR")).toBe("pt-BR");
    expect(resolveLocale("auto", "pt")).toBe("pt-BR");
    expect(resolveLocale("auto", "en-US")).toBe("en");
    expect(resolveLocale("auto", "en-GB")).toBe("en");
    expect(resolveLocale("auto", "es-ES")).toBe("en");
    expect(resolveLocale("auto", "es-MX")).toBe("en");
    expect(resolveLocale("pt-BR", "en-US")).toBe("pt-BR");
    expect(resolveLocale("en", "pt-BR")).toBe("en");
  });

  it("applies system locale changes live when language setting is auto", () => {
    setSystemLocale("es-ES");
    applyLanguageSetting("auto");
    expect(locale.value).toBe("en");
    expect(document.documentElement.lang).toBe("en");

    setSystemLocale("pt-PT");
    expect(locale.value).toBe("pt-BR");
    expect(document.documentElement.lang).toBe("pt-BR");

    setSystemLocale("en-US");
    expect(locale.value).toBe("en");
    expect(document.documentElement.lang).toBe("en");
  });

  it("keeps legacy saved settings without language in pt-BR without losing any field", () => {
    setSystemLocale("en-US");
    const fresh = createDefaultShellSettings();
    expect(fresh.language).toBe("auto");

    const legacy = normalizeLoadedSettings({
      themeId: "onda",
      profileDisplayName: "Binho",
      safeAreaPercent: 4,
      swapConfirmBack: true,
      bgmVolume: 0.42,
      playLater: ["steam:123"],
    });
    expect(legacy.language).toBe("pt-BR");
    expect(legacy.themeId).toBe("onda");
    expect(legacy.profileDisplayName).toBe("Binho");
    expect(legacy.safeAreaPercent).toBe(4);
    expect(legacy.swapConfirmBack).toBe(true);
    expect(legacy.bgmVolume).toBe(0.42);
    expect(legacy.playLater).toEqual(["steam:123"]);

    const explicitEn = normalizeLoadedSettings({ language: "en", themeId: "nuke" });
    expect(explicitEn.language).toBe("en");
    expect(explicitEn.themeId).toBe("nuke");
  });

  it("formats plurals, numbers, dates, and collation per active locale", () => {
    expect(tFor("pt-BR", "common.gamesCount", { count: 1 })).toBe("1 jogo");
    expect(tFor("pt-BR", "common.gamesCount", { count: 3 })).toBe("3 jogos");
    expect(tFor("en", "common.gamesCount", { count: 1 })).toBe("1 game");
    expect(tFor("en", "common.gamesCount", { count: 3 })).toBe("3 games");
    expect(tFor("en", "common.gamesCount", { count: 0 })).toBe("0 games");

    applyLanguageSetting("pt-BR");
    expect(formatNumber(1234.5)).toBe((1234.5).toLocaleString("pt-BR"));
    expect(formatDate(new Date(2026, 4, 10))).toBe(new Date(2026, 4, 10).toLocaleDateString("pt-BR"));
    expect(compareLocale("á", "b")).toBeLessThan(0);

    applyLanguageSetting("en");
    expect(formatNumber(1234.5)).toBe((1234.5).toLocaleString("en"));
    expect(formatDate(new Date(2026, 4, 10))).toBe(new Date(2026, 4, 10).toLocaleDateString("en"));
    expect(compareLocale("á", "b")).toBeLessThan(0);
  });

  it("search.ts keeps accent-insensitivity and typo tolerance across live locale switches", () => {
    const sample: GameRecord[] = [
      {
        id: "emu:gba:pokemon",
        provider: "emulator",
        providerGameId: "pokemon",
        platformId: "gba",
        platformLabel: "Game Boy Advance",
        title: "Pokémon Emerald",
        sortKey: "pokemon emerald",
        playTimeMs: 0,
        playCount: 0,
        favorite: false,
        hidden: false,
        linkedGameIds: [],
        discPaths: [],
        screenshots: [],
        genres: ["RPG"],
        achievementsTotal: 0,
        achievementsUnlocked: 0,
        masteredHardcore: false,
        scrapeState: "local",
        addedAt: 1,
        lastSeenAt: 1,
        artAlignX: 50,
        artAlignY: 50,
        artZoom: 1,
        playModes: [],
      },
      {
        id: "emu:n64:zelda",
        provider: "emulator",
        providerGameId: "zelda",
        platformId: "n64",
        platformLabel: "Nintendo 64",
        title: "The Legend of Zelda: Ocarina of Time",
        sortKey: "legend of zelda ocarina of time",
        playTimeMs: 0,
        playCount: 0,
        favorite: false,
        hidden: false,
        linkedGameIds: [],
        discPaths: [],
        screenshots: [],
        genres: ["Adventure"],
        achievementsTotal: 0,
        achievementsUnlocked: 0,
        masteredHardcore: false,
        scrapeState: "local",
        addedAt: 1,
        lastSeenAt: 1,
        artAlignX: 50,
        artAlignY: 50,
        artZoom: 1,
        playModes: [],
      },
    ];

    for (const loc of ["pt-BR", "en"] as const) {
      applyLanguageSetting(loc);
      expect(searchGames(sample, "pokemon").map((g) => g.id)).toEqual(["emu:gba:pokemon"]);
      expect(searchGames(sample, "zleda").map((g) => g.id)).toEqual(["emu:n64:zelda"]);
    }
  });
});

describe("coded Rust errors and live multi-window switching", () => {
  let host: HTMLDivElement;

  beforeEach(() => {
    host = document.createElement("div");
    document.body.appendChild(host);
    applyLanguageSetting("pt-BR");
  });

  afterEach(() => {
    render(null, host);
    host.remove();
    vi.restoreAllMocks();
  });

  it("decodes coded Rust messages, nested params, anyhow chains, and multi-line hints in both locales", () => {
    const nested =
      '@@i18n:session.reason.crashed|{"actor":"Eden","secs":"1.2","detail":"@@i18n:session.exit.access_violation|{\\"hex\\":\\"C0000005\\"}"}';
    const chained = "@@i18n:err.saves.folder_in_use: The process cannot access the file (os error 32)";
    const multiline =
      '@@i18n:session.hint.nsz_compressed|{"emulator":"Eden"}\n@@i18n:session.hint.check_emulator';

    const errSpy = vi.spyOn(console, "error").mockImplementation(() => {});

    applyLanguageSetting("pt-BR");
    expect(localizeBackendText(nested)).toBe(
      "Eden fechou inesperadamente após 1.2s (0xC0000005 — falha de acesso à memória / crash).",
    );
    expect(localizeError(new Error(chained))).toBe(
      "A pasta dos saves está em uso. Feche o jogo e tente de novo. Nada foi trocado.",
    );
    expect(localizeBackendText(multiline)).toContain("Ajustes › Bibliotecas");
    expect(localizeBackendText(multiline)).toContain("Eden");

    applyLanguageSetting("en");
    expect(localizeBackendText(nested)).toBe(
      "Eden closed unexpectedly after 1.2s (0xC0000005 — memory access violation / crash).",
    );
    expect(localizeError(new Error(chained))).toBe(
      "The save folder is in use. Close the game and try again. Nothing was changed.",
    );
    expect(localizeBackendText(multiline)).toContain("Settings › Libraries");
    expect(localizeBackendText(multiline)).toContain("Eden");

    // LocalizedError passes through without falling back to errors.generic
    const localErr = createLocalizedError("netplay.roomUnavailable");
    expect(localizeError(localErr)).toBe(en["netplay.roomUnavailable"]);

    // Unrecognized raw backend text falls back to errors.generic and logs detail
    errSpy.mockClear();
    expect(localizeError(new Error("raw sqlite panic"))).toBe(en["errors.generic"]);
    expect(errSpy).toHaveBeenCalledWith("[Friendo Launcher error detail]", "raw sqlite panic");
  });

  it("switches UI text live without losing controller focus", async () => {
    function SampleView() {
      return h("div", null, [
        h("button", { id: "focus-btn", type: "button" }, t("common.play")),
        h("span", { id: "status-txt" }, t("home.continuePlaying")),
      ]);
    }

    await act(async () => {
      render(h(SampleView, null), host);
    });
    const btn = host.querySelector("#focus-btn") as HTMLButtonElement;
    btn.focus();
    expect(document.activeElement).toBe(btn);
    expect(btn.textContent).toBe("Jogar");
    expect(host.querySelector("#status-txt")?.textContent).toBe("Continuar jogando");

    await act(async () => {
      applyLanguageSetting("en");
    });
    expect(document.activeElement).toBe(btn);
    expect(document.documentElement.lang).toBe("en");
    expect(btn.textContent).toBe("Play");
    expect(host.querySelector("#status-txt")?.textContent).toBe("Continue playing");
  });

  it("updates OverlayApp and ToastWindowApp live when settings-changed fires", async () => {
    const listeners = new Map<string, Array<(payload: unknown) => void>>();
    const emitMock = (event: string, payload: unknown) => {
      for (const cb of listeners.get(event) ?? []) cb(payload);
    };
    const defaults = { ...createDefaultShellSettings(), language: "pt-BR" as const };

    vi.spyOn(api, "getSettings").mockResolvedValue(defaults);
    vi.spyOn(api, "getSystemLocale").mockResolvedValue("pt-BR");
    vi.spyOn(api, "getActiveSession").mockResolvedValue(null);
    vi.spyOn(api, "getSocialState").mockResolvedValue({
      profile: {
        userId: "local",
        displayName: "Friendo",
        username: "friendo",
        customStatus: "",
        chirperId: "friendo_crimson",
        avatarUrl: null,
        presence: "online",
        points: 0,
        favoriteGameHours: 0,
        friendsCount: 0,
        gamesCount: 0,
        achievementsCount: 0,
        masteredCount: 0,
        connectedFriendoVoice: false,
        connectedDiscordRpc: false,
        connectedRa: false,
      },
      friends: [],
      voiceCall: { connected: false, muted: false, deafened: false, participants: [] },
    });
    vi.spyOn(api, "listNotifications").mockResolvedValue([]);
    vi.spyOn(api, "nvidiaStatus").mockResolvedValue({
      provider: "none",
      providerLabel: "",
      running: false,
      mcp: false,
      instantReplayOn: null,
      recording: null,
      supportsToggle: false,
      supportsRecord: false,
    });
    vi.spyOn(api, "getGameStream").mockResolvedValue({
      live: false,
      starting: false,
      status: "idle",
      audio: false,
      wholeScreen: false,
      firstFrameSent: false,
      reconnectCount: 0,
      packetLossWarnings: 0,
      warnings: [],
    });
    vi.spyOn(api, "getSystemVolume").mockResolvedValue({ level: 0.7, muted: false });
    vi.spyOn(api, "getSmtcState").mockResolvedValue({
      available: false,
      playing: false,
      positionSec: 0,
      durationSec: 0,
    });
    vi.spyOn(api, "showToastWindow").mockResolvedValue(true);
    vi.spyOn(api, "hideToastWindow").mockResolvedValue(undefined);
    vi.spyOn(api, "subscribeEvent").mockImplementation(async (event: string, cb: (payload: unknown) => void) => {
      const list = listeners.get(event) ?? [];
      list.push(cb);
      listeners.set(event, list);
      return () => {
        const cur = listeners.get(event);
        if (cur) listeners.set(event, cur.filter((x) => x !== cb));
      };
    });

    applyLanguageSetting("pt-BR");

    const overlayHost = document.createElement("div");
    const toastHost = document.createElement("div");
    document.body.appendChild(overlayHost);
    document.body.appendChild(toastHost);

    try {
      await act(async () => {
        render(h(OverlayApp, null), overlayHost);
        for (let i = 0; i < 8; i++) await Promise.resolve();
      });
      expect(listeners.has("settings-changed")).toBe(true);
      expect(overlayHost.textContent).toContain("Voltar ao jogo");

      await act(async () => {
        emitMock("settings-changed", { ...defaults, language: "en" });
        for (let i = 0; i < 4; i++) await Promise.resolve();
      });
      expect(locale.value).toBe("en");
      expect(document.documentElement.lang).toBe("en");
      expect(overlayHost.textContent).toContain("Back to game");

      // Now verify ToastWindowApp receives coded Rust toasts and updates live on settings-changed.
      await act(async () => {
        render(h(ToastWindowApp, null), toastHost);
        for (let i = 0; i < 8; i++) await Promise.resolve();
      });
      await act(async () => {
        emitMock("settings-changed", { ...defaults, language: "en" });
        emitMock("quick-toast", {
          id: "mouse-1",
          kind: "system",
          title: "@@i18n:toast.mouse.onTitle",
          body: '@@i18n:toast.mouse.onBody|{"button":"Select"}',
          timestamp: Date.now(),
          read: false,
          isError: false,
        });
        for (let i = 0; i < 4; i++) await Promise.resolve();
      });
      expect(toastHost.textContent).toContain("Mouse mode on");
      expect(toastHost.textContent).toContain("Guide + Select turns off");

      await act(async () => {
        emitMock("settings-changed", { ...defaults, language: "pt-BR" });
        for (let i = 0; i < 4; i++) await Promise.resolve();
      });
      expect(toastHost.textContent).toContain("Modo mouse ligado");
      expect(toastHost.textContent).toContain("Guide + Select desliga");
    } finally {
      render(null, overlayHost);
      render(null, toastHost);
      overlayHost.remove();
      toastHost.remove();
    }
  });
});
