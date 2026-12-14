import { describe, expect, it } from "vitest";
import type { GameRecord } from "../types";
import { achievementPct, achievements, lastPlayed, playTime } from "./gameStats";

const base = {
  playTimeMs: 0,
  lastPlayedAt: null,
  achievementsUnlocked: 0,
  achievementsTotal: 0,
} as unknown as GameRecord;

describe("gameStats", () => {
  it("shows the larger playtime between the platform and the launcher", () => {
    expect(playTime({ ...base, playTimeMs: 1_000, platformPlayTimeMs: 36_000_000 })).toBe(36_000_000);
    expect(playTime({ ...base, playTimeMs: 50_000, platformPlayTimeMs: 10 })).toBe(50_000);
    expect(playTime(base)).toBe(0);
  });

  it("uses the platform's last played date when it is newer", () => {
    expect(lastPlayed({ ...base, lastPlayedAt: 5, platformLastPlayedAt: 9 })).toBe(9);
    expect(lastPlayed(base)).toBeNull();
  });

  it("prefers local achievements and falls back to the platform's", () => {
    expect(achievements({ ...base, achievementsUnlocked: 3, achievementsTotal: 10, platformAchievementsTotal: 50 })).toEqual({
      earned: 3,
      total: 10,
      source: "local",
    });
    const xbox = { ...base, platformProvider: "xbox", platformAchievementsEarned: 12, platformAchievementsTotal: 48 };
    expect(achievements(xbox)?.source).toBe("xbox");
    expect(achievementPct(xbox)).toBe(25);
    expect(achievements(base)).toBeNull();
    const onlyEarned = { ...base, platformProvider: "xbox", platformAchievementsEarned: 12 };
    expect(achievements(onlyEarned)).toEqual({ earned: 12, total: 0, source: "xbox" });
    expect(achievementPct(onlyEarned)).toBeNull();
  });
});
