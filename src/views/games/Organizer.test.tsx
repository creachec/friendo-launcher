import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import * as api from "../../api/tauri";
import { applyLanguageSetting } from "../../i18n";
import * as keyboard from "../../ui/keyboard";
import { games, settings, filteredGames, gameSortMode } from "../../state/appStore";
import { initRouter, topScreen } from "../../nav/router";
import { emptyList, selectGames, sizeLabel, supportsOptions } from "../../state/organizer";
import { GameOptionsSheet } from "./GameOptionsSheet";
import { Organizer } from "./Organizer";
import type { GameRecord } from "../../types";

const defaults = settings.peek();
const root = document.createElement("div");
const game = (id:string,extra:Partial<GameRecord>={}) => ({
  id,title:id,sortKey:id,provider:"steam",providerGameId:"12",genres:["RPG"],screenshots:[],...extra,
} as GameRecord);
const button = (id:string) => root.querySelector<HTMLButtonElement>('[data-focus-id="'+id+'"]')!;
const click = async (id:string) => { await act(async()=>{button(id).click();}); };
beforeEach(()=>{
  applyLanguageSetting("pt-BR");
  document.body.append(root);
  initRouter("organizer");
  games.value=[game("a"),game("b"),game("c",{provider:"epic"})];
  vi.spyOn(api,"saveSettings").mockImplementation(async s => JSON.parse(JSON.stringify(s)));
});
afterEach(()=>{
  act(()=>render(null,root));root.remove();settings.value=defaults;games.value=[];
  gameSortMode.value="recent";
  vi.restoreAllMocks();vi.useRealTimers();
});

it("combina filtros e recalcula sem incluir apps ou jogos ocultos",()=>{
  const rule={...emptyList,state:"new",provider:"steam",genre:"RPG",favorites:true};
  const list=[...games.value,game("x",{hidden:true,favorite:true}),game("w",{provider:"windows_app",favorite:true})];
  list.forEach(g=>g.favorite=true);
  expect(selectGames(rule,list,defaults).map(g=>g.id)).toEqual(["a","b"]);
  list[0].lastPlayedAt=1;
  expect(selectGames(rule,list,defaults).map(g=>g.id)).toEqual(["b"]);
  expect(selectGames({...rule,provider:"",genre:""},list,defaults).map(g=>g.id)).toEqual(["b","c"]);
});

it("salva e reabre uma coleção, mesmo após uma alteração nos jogos",async()=>{
  vi.spyOn(keyboard,"askText").mockResolvedValue("Primeira vez");
  act(()=>render(<Organizer />,root));
  await click("nav:create");await click("org:name");await click("org:state");await click("org:save");
  expect(settings.value.smartLists[0]).toMatchObject({name:"Primeira vez",state:"new"});
  await vi.waitFor(()=>expect(root.textContent).toContain("Primeira vez · 3"));
  act(()=>{games.value=[game("a",{playTimeMs:1}),game("b")];});
  expect(root.textContent).toContain("Primeira vez · 1");
  await click("org:game:b");
  expect(topScreen.peek().params.gameId).toBe("b");
});

it("mantém a ordem da fila, zerados e notas independentes dos favoritos e troféus",async()=>{
  initRouter("game-options",{gameId:"b"});
  settings.value={...defaults,playLater:["c"],gameRatings:{a:2}};
  act(()=>render(<GameOptionsSheet entry={topScreen.peek()}/>,root));
  await click("go:later");await click("go:done");await click("go:rating");
  expect(settings.value.completedGames).toEqual(["b"]);
  expect(selectGames({...emptyList,state:"later"},games.value,settings.value).map(g=>g.id)).toEqual(["c","b"]);
  gameSortMode.value="rating";
  expect(filteredGames.value.map(g=>g.id)).toEqual(["a","b","c"]);
  await click("go:later");await click("go:done");
  expect(settings.value.playLater).toEqual(["c"]);
  expect(settings.value.completedGames).toEqual([]);
  expect(settings.value.gameRatings.b).toBe(1);
});

it("limita parâmetros aos jogos compatíveis e permite voltar ao padrão",async()=>{
  expect(supportsOptions(game("x",{provider:"xbox"}))).toBe(false);
  expect(supportsOptions(game("m",{provider:"manual",executablePath:"game.exe"}))).toBe(true);
  expect(supportsOptions(game("bat",{provider:"manual",executablePath:"game.bat"}))).toBe(false);
  initRouter("game-options",{gameId:"a"});
  vi.spyOn(keyboard,"askText").mockResolvedValueOnce("-windowed").mockResolvedValueOnce("");
  act(()=>render(<GameOptionsSheet entry={topScreen.peek()}/>,root));
  await click("go:args"); expect(settings.value.launchOptions).toEqual({a:"-windowed"});
  await click("go:args"); expect(settings.value.launchOptions).toEqual({});
});

it("ordena por tamanho, filtra por disco e abre a pasta pelo ID", async()=>{
  vi.useFakeTimers();
  vi.spyOn(api,"storageDrives").mockResolvedValue(["C:/","D:/"].map(root=>({root,free:100,total:500})));
  vi.spyOn(api,"gameStorage").mockImplementation(async id=>id==="c" ? null : {folder:id==="a"?"C:/a":"D:/b",bytes:id==="a"?500:1200,shared:false});
  const open=vi.spyOn(api,"openGameFolder").mockResolvedValue(undefined);
  act(()=>render(<Organizer />,root));await click("nav:storage");
  await act(async()=>{await vi.advanceTimersByTimeAsync(300);});
  expect(sizeLabel(1073741824)).toBe("1 GiB");
  expect(root.querySelector(".org-game")?.getAttribute("data-focus-id")).toBe("org:game:b");
  await click("org:disk");expect(root.querySelectorAll(".org-game")).toHaveLength(1);
  await click("org:game:a");expect(open).toHaveBeenCalledWith("a");
});

it("lista os jogos do sofá, filtra por número de pessoas e procura os modos de novo",async()=>{
  games.value=[
    game("a",{playModes:["coop_local","shared_screen"],maxLocalPlayers:4}),
    game("b",{playModes:["pvp_local","shared_screen"]}),
    game("c",{playModes:["single"]}),
  ];
  const fill=vi.spyOn(api,"fillPlayModes").mockResolvedValue(0);
  act(()=>render(<Organizer />,root));
  await click("nav:couch");
  expect(root.textContent).toContain("No sofá · 2");
  expect(root.textContent).toContain("Co-op no sofá · até 4");
  await click("org:couch-players");await click("org:couch-players");
  expect(root.textContent).toContain("No sofá · 1");
  await click("org:couch-controller");
  expect(root.textContent).toContain("No sofá · 0");
  await click("org:modes-refresh");
  expect(fill).toHaveBeenCalledWith(true);
});
