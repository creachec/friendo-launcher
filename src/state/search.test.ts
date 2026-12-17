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

  it("preserva os sete níveis de relevância ao digitar uma palavra", () => {
    const ranked = [
      game("Planet"),
      game("Planet Explorer"),
      game("Platinum League Ace New Era Test"), // sigla PLANET
      game("Orbital Planet"),
      game("Exoplanet"),
      { ...game("Aventura"), developer: "Planet Studios" },
      game("Plnaet"),
    ];
    const input = [...ranked].reverse();
    expect(searchGames(input, "plánet")).toEqual(ranked);
    expect(searchGames(input, "plna")).toEqual([ranked[6]]);
    expect(input).toEqual([...ranked].reverse());
  });

  it("ordena empates pelo sortKey em pt-BR e mantém a ordem de chaves iguais", () => {
    const last = { ...game("Planeta Azul"), sortKey: "Zulu" };
    const first = { ...game("Planeta Verde"), sortKey: "Árvore" };
    const second = { ...game("Planeta Vermelho"), sortKey: "Árvore" };
    expect(searchGames([last, first, second], "plan")).toEqual([first, second, last]);
  });

  it("mantém siglas e erros de digitação como alternativas distintas", () => {
    expect(find("cs2 steam")).toEqual(["Counter-Strike 2"]);
    expect(find("steam coutner")).toEqual(["Counter-Strike 2"]);
    expect(find("cs2 coutner")).toEqual([]);
    expect(find("terstr ike")).toEqual(["Counter-Strike 2"]);
  });
});
