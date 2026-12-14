import { describe, expect, it } from "vitest";
import { searchGames } from "./search";
import type { GameRecord } from "../types";

const game = (title: string, provider = "steam") =>
  ({ title, sortKey: title, provider, genres: ["Ação"] }) as GameRecord;
const list = [game("Silver Palace","epic"),game("Petit Planet","manual"),game("Counter-Strike 2"),game("Planet")];
const find = (q: string) => searchGames(list,q).map(g => g.title);

describe("Busca da biblioteca", () => {
  it("combina termos e fontes fora de ordem", () => {
    expect(find("epic ação silver")).toEqual(["Silver Palace"]);
    expect(find("plan solto")).toEqual(["Petit Planet"]);
    expect(find("planet petit")).toEqual(["Petit Planet"]);
  });
  it("aceita pontuação, siglas, digitação próxima e prioriza títulos exatos", () => {
    expect(find("CS2")).toEqual(["Counter-Strike 2"]);
    expect(find("counterstrike")).toEqual(find("CS2"));
    expect(find("sliver")).toEqual(["Silver Palace"]);
    expect(find("planet")).toEqual(["Planet","Petit Planet"]);
    expect(find("  ... ")).toEqual([]);
  });
});
