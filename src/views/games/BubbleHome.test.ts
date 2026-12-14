import { describe, expect, it } from "vitest";
import type { GameRecord } from "../../types";
import { BUBBLES_PER_PAGE, bubblePages } from "./BubbleHome";

const game = (id: string, lastPlayedAt: number | null) =>
  ({ id, title: id, sortKey: id, playTimeMs: 0, lastPlayedAt, achievementsUnlocked: 0, achievementsTotal: 0 }) as unknown as GameRecord;

describe("bubblePages", () => {
  it("puts the apps first, then the most recently played games, in pages of ten", () => {
    const games = Array.from({ length: 15 }, (_, i) => game(`g${String(i).padStart(2, "0")}`, i === 7 ? 999 : null));
    const pages = bubblePages(games);
    const flat = pages.flat();
    expect(pages.every((p) => p.length <= BUBBLES_PER_PAGE)).toBe(true);
    expect(flat.length).toBe(15 + flat.filter((b) => b.kind === "app").length);
    const firstGame = flat.find((b) => b.kind === "game");
    expect(firstGame?.id).toBe("g07");
    expect(flat[0].kind).toBe("app");
  });

  it("always has one page, even with no games", () => {
    expect(bubblePages([]).length).toBeGreaterThanOrEqual(1);
    expect(bubblePages([], 3).every((p) => p.length <= 3)).toBe(true);
  });
});
