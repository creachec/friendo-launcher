import { describe, expect, it } from "vitest";
import type { GameRecord } from "../types";
import { emptyList, selectGames } from "./organizer";
import { fitsPlayers, matchesModeFilter, playModeBadges } from "./playModes";
import { createDefaultShellSettings } from "../api/tauri";

const game = (id: string, playModes: string[] = [], maxLocalPlayers: number | null = null) =>
  ({ id, title: id, sortKey: id, provider: "steam", providerGameId: "1", genres: [], screenshots: [], playModes, maxLocalPlayers } as unknown as GameRecord);

const couchCoop = game("Overcooked", ["coop_local", "coop_online", "shared_screen", "controller"], 4);
const fighter = game("Fighter", ["pvp_local", "shared_screen", "pvp_online"]);
const solo = game("Solo", ["single", "controller"]);
const online = game("Raid", ["coop_online", "mmo"]);
const unknown = game("Old");

describe("play-mode filters", () => {
  it("groups tags the way people think on the couch", () => {
    expect([couchCoop, fighter, solo, online, unknown].filter((g) => matchesModeFilter(g, "couch")).map((g) => g.id))
      .toEqual(["Overcooked", "Fighter"]);
    expect(matchesModeFilter(online, "coop_any")).toBe(true);
    expect(matchesModeFilter(online, "coop_local")).toBe(false);
    expect(matchesModeFilter(solo, "multiplayer")).toBe(false);
    expect(matchesModeFilter(unknown, "unknown")).toBe(true);
    expect(matchesModeFilter(solo, "unknown")).toBe(false);
    expect(matchesModeFilter(solo, "")).toBe(true);
  });

  it("counts players: 2+ trusts any local mode, 3+ needs the IGDB number", () => {
    expect(fitsPlayers(fighter, 2)).toBe(true);
    expect(fitsPlayers(fighter, 3)).toBe(false);
    expect(fitsPlayers(couchCoop, 4)).toBe(true);
    expect(fitsPlayers(online, 2)).toBe(false);
    expect(fitsPlayers(online, 0)).toBe(true);
  });

  it("combines with the other Organizer filters", () => {
    const s = createDefaultShellSettings();
    const list = [couchCoop, fighter, solo, online, unknown];
    expect(selectGames({ ...emptyList, mode: "couch", players: 3 }, list, s).map((g) => g.id)).toEqual(["Overcooked"]);
    expect(selectGames({ ...emptyList, controller: true }, list, s).map((g) => g.id)).toEqual(["Overcooked", "Solo"]);
    // Old saved collections have no mode fields: they keep working.
    const legacy = { name: "x", provider: "", genre: "", state: "", minRating: 0, favorites: false };
    expect(selectGames(legacy, list, s)).toHaveLength(5);
  });

  it("treats emulator console games as controller-ready in No sofá", () => {
    const emu = { ...game("Mario Party", ["multiplayer", "shared_screen"], 4), provider: "emulator" } as unknown as GameRecord;
    const s = createDefaultShellSettings();
    expect(selectGames({ ...emptyList, mode: "couch", players: 4, controller: true }, [emu, solo], s).map((g) => g.id)).toEqual(["Mario Party"]);
  });

  it("badges lead with what matters on the couch", () => {
    expect(playModeBadges(couchCoop, 4)).toEqual(["Co-op no sofá · até 4", "Co-op online", "Controle completo"]);
    expect(playModeBadges(solo)).toEqual(["Um jogador", "Controle completo"]);
    expect(playModeBadges(unknown)).toEqual([]);
  });
});
