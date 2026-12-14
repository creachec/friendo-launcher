import { describe, it, expect } from "vitest";
import { recentLines, recentTime, activityDays, localLines, platformLines, summarize, linkedGame, type VoiceGame } from "./player";
import type { GameRecord, GameAchievementsSummary } from "../types";

it("recentes unem o mesmo ID sem somar horas e descartam datas inválidas, apps, ocultos e listas de troféus", () => {
  const g = {id:"a",title:"ABC",provider:"steam",providerGameId:"1",lastPlayedAt:90,playTimeMs:4500000} as GameRecord;
  const r = {provider:"steam",external_id:"1",name:"ABC",last_played_at:40,total_ms:3000} as VoiceGame;
  const rows = recentLines([g,{...g,id:"b",hidden:true,providerGameId:"2"},{...g,provider:"windows_app"}],[
    r,{...r,external_id:"2"},{...r,external_id:"3",last_played_at:91,total_ms:null},
    {...r,external_id:"4",last_played_at:101},{...r,external_id:"5",last_played_at:null},
    {...r,provider:"playstation",external_id:"trophy:A"}
  ],100);
  expect(rows.map(g=>g.key)).toEqual(["steam:3","steam:1"]);
  expect(rows.map(recentTime)).toEqual(["—","1 h 15 min"]);
  expect(recentTime({...rows[1],ms:20000})).toBe("< 1 min");
  expect(recentLines([g],[])[0].last).toBe(90);
});

it("só aproxima o título sem ID na mesma plataforma se não houver ambiguidade",()=>{
  const g={id:"xb",title:"Abc",provider:"xbox",lastPlayedAt:20,playTimeMs:10} as GameRecord;
  const r={name:"ABC",provider:"xbox",external_id:"42",last_played_at:10,total_ms:50} as VoiceGame;
  expect(recentLines([g],[r])).toHaveLength(1);
  expect(recentLines([g],[r,{...r,external_id:"43"}])).toHaveLength(3);
  expect(recentLines([g],[{...r,provider:"steam"}])).toHaveLength(2);
  expect(recentLines([{...g,hidden:true}],[r])).toHaveLength(0);
});

describe("histórico e totais do jogador", () => {
  it("usa 14 dias de calendário local, atravessa o ano e exclui o futuro", () => {
    const at = (day: number, hour = 0) => +new Date(2026, 0, day, hour);
    const sessions = [-11, -10, 1, 1, 2, 3].map((day, i) => ({
      name: "Jogo",
      ms: 60_000,
      at: at(day, i === 5 ? 18 : 0),
    }));
    const result = activityDays(sessions, new Date(at(3, 13)));
    expect(result.bars).toHaveLength(14);
    expect(result.bars[0].ms).toBe(60_000);
    expect(+result.bars[0].date).toBe(at(-10));
    expect(result.total).toBe(240_000);
    expect(result.recent).toHaveLength(4);
    expect(result.active).toBe(3);
    expect(result.bars[11].ms).toBe(120_000);
  });
  it("conta sessões sem tempo medido como no Voice, sem inventar um dia ativo", () => {
    const now = new Date(2026, 11, 13, 13);
    const activity = activityDays([{ at: +now, ms: 0, name: "Jogo" }], now);
    expect(activity.recent).toHaveLength(1);
    expect(activity.active).toBe(0);
    expect(activity.total).toBe(0);
  });

  it("não soma as horas nem os troféus do PC aos das plataformas", () => {
    const g = {
      id: "1",
      provider: "steam",
      title: "CS",
      providerGameId: "730",
      playTimeMs: 12345,
      platformPlayTimeMs: 88888,
      achievementsTotal: 10,
      achievementsUnlocked: 3,
    } as GameRecord;
    const item = {
      name: "CS",
      provider: "steam",
      external_id: "730",
      total_ms: 88888,
      achievements: { earned: 4, total: 10 },
    } as VoiceGame;
    const local = localLines([g, { ...g, hidden: true, id: "hidden" }], [
      { gameId: g.id, total: 10, unlocked: 3 },
    ] as GameAchievementsSummary[]);
    const platform = platformLines([item], [g]);
    expect(platform[0].local).toBe(g);
    expect(summarize(local)).toMatchObject({ total_ms: 12345, played: 1, achievements_earned: 3 });
    expect(summarize(platform)).toMatchObject({ total_ms: 88888, played: 1, achievements_earned: 4 });
    expect(platformLines([item], [{ ...g, hidden: true }])[0].local).toBeUndefined();
  });
  it("vincula pelo jogo e pela plataforma, inclusive atualizações do Switch", () => {
    const title = {
      title: "Game",
      provider: "emulator",
      platformId: "switch",
      executablePath: "C:/Game [0100F2C0115B6800].nsp",
    } as GameRecord;
    const remote = { provider: "nintendo", external_id: "0100f2c0115b6000", name: "Game" } as VoiceGame;
    expect(linkedGame(title, [remote])).toBe(remote);
    expect(linkedGame({ ...title, platformId: "other" }, [remote])).toBeUndefined();
    expect(
      linkedGame({ ...title, provider: "xbox", titleId: "42", platformId: "xbox" }, [
        { ...remote, external_id: "42" },
      ]),
    ).toBeUndefined();
  });
});
