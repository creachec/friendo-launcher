import type { GameRecord } from "../types";

/** Time shown: the larger of the platform's (Steam/Nintendo via Friendo Voice) and the launcher's count. */
export function playTime(g: GameRecord): number {
  return Math.max(g.playTimeMs ?? 0, g.platformPlayTimeMs ?? 0);
}

export function lastPlayed(g: GameRecord): number | null {
  const a = g.lastPlayedAt ?? 0;
  const b = g.platformLastPlayedAt ?? 0;
  const v = Math.max(a, b);
  return v > 0 ? v : null;
}

export interface AchievementCount {
  earned: number;
  total: number;
  source: "local" | "steam" | "xbox" | "nintendo" | string;
}

/** Local achievements (RetroAchievements, Steam scan) win; otherwise the platform's. */
export function achievements(g: GameRecord): AchievementCount | null {
  if (g.achievementsTotal > 0) return { earned: g.achievementsUnlocked, total: g.achievementsTotal, source: "local" };
  const total = g.platformAchievementsTotal ?? 0;
  const earned = g.platformAchievementsEarned ?? 0;
  // Xbox reports only how many were unlocked: `total` 0 means "unknown total".
  if (total > 0 || earned > 0) return { earned, total, source: g.platformProvider ?? "platform" };
  return null;
}

export function achievementPct(g: GameRecord): number | null {
  const a = achievements(g);
  return a && a.total > 0 ? Math.round((a.earned / a.total) * 100) : null;
}
