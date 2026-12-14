import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import type { GameRecord } from "../types";
import { games, settings, loadWideArt, resolveGameArtwork } from "../state/appStore";
import { stageGameId } from "../shell/stage";
import { initRouter } from "../nav/router";
import { focusedId } from "../nav/focus";
import { soundEngine } from "./soundEngine";
import * as api from "../api/tauri";
import { GameThemePlayer } from "./GameThemePlayer";

describe("mídia por jogo", () => {
  const root = document.createElement("div");
  const original = settings.peek();
  const select = (id: string) => act(() => {
    stageGameId.value = id;
    focusedId.value = "console:" + id;
  });
  beforeEach(() => {
    initRouter("home");
    vi.useFakeTimers();
    vi.spyOn(soundEngine,"playSoundbite").mockImplementation(() => {});
    vi.spyOn(soundEngine,"stopSoundbite").mockImplementation(() => {});
    vi.spyOn(api,"getGameTheme").mockResolvedValue(null);
    settings.value = { ...original, gameThemesEnabled:true, downloadGameThemes:true, bgmVolume:.35 };
    games.value = ["a","b","c"].map(id=>({ id, title:id, provider:"steam", hidden:false,
      soundbitePath:id==="b" ? "/b.mp3" : null } as GameRecord));
    select("a");
    document.body.appendChild(root);
  });
  afterEach(() => {
    act(() => render(null,root));
    root.remove();
    stageGameId.value = focusedId.value = null;
    settings.value = original;
    games.value = [];
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("pula capas atravessadas e prioriza trilha escolhida, sem pesquisa", async () => {
    act(() => render(<GameThemePlayer enabled />,root));
    await vi.advanceTimersByTimeAsync(820);
    select("b");
    await vi.advanceTimersByTimeAsync(900);
    expect(api.getGameTheme).not.toHaveBeenCalled();
    expect(soundEngine.playSoundbite).toHaveBeenCalledWith("/b.mp3",true);
    vi.mocked(soundEngine.stopSoundbite).mockClear();
    act(() => { focusedId.value = "dock:inicio"; });
    expect(soundEngine.stopSoundbite).toHaveBeenCalled();
  });

  it("somente cache com downloads desativados e silêncio durante a reprodução de mídia", async () => {
    settings.value = { ...settings.peek(), downloadGameThemes:false };
    vi.mocked(api.getGameTheme).mockResolvedValue({ title:"A",path:"/a.mp3" });
    act(() => render(<GameThemePlayer enabled />,root));
    await vi.advanceTimersByTimeAsync(850);
    expect(api.getGameTheme).toHaveBeenCalledExactlyOnceWith("a");
    expect(soundEngine.playSoundbite).toHaveBeenCalledWith("/a.mp3",true);
    act(() => render(<GameThemePlayer enabled={false} />,root));
    select("b");
    await vi.advanceTimersByTimeAsync(950);
    expect(soundEngine.playSoundbite).toHaveBeenCalledTimes(1);
    expect(soundEngine.stopSoundbite).toHaveBeenCalled();
  });

  it("mantém a música ao atravessar outra capa e não toca a intermediária", async () => {
    vi.mocked(api.getGameTheme).mockResolvedValue({title:"C",path:"/c.mp3"});
    select("b");
    act(() => render(<GameThemePlayer enabled />,root));
    await vi.advanceTimersByTimeAsync(860);
    select("a");
    await vi.advanceTimersByTimeAsync(250);
    select("c");
    await vi.advanceTimersByTimeAsync(860);
    expect(soundEngine.stopSoundbite).not.toHaveBeenCalled();
    expect(soundEngine.playSoundbite).toHaveBeenCalledTimes(2);
    expect(soundEngine.playSoundbite).toHaveBeenLastCalledWith("/c.mp3",true);
    expect(api.getGameTheme).toHaveBeenCalledExactlyOnceWith("c");
  });

  it("não toca uma resposta atrasada sobre o próximo jogo", async () => {
    let finish!: (track:api.GameTheme) => void;
    vi.mocked(api.getGameTheme).mockImplementation(async (_id,download) => download ?
      new Promise<api.GameTheme>(r=>{finish=r;}) : null);
    act(() => render(<GameThemePlayer enabled />,root));
    await vi.advanceTimersByTimeAsync(900);
    expect(api.getGameTheme).toHaveBeenCalledWith("a",true);
    select("b");
    finish({title:"A",path:"/late.mp3"});
    await vi.advanceTimersByTimeAsync(900);
    expect(soundEngine.playSoundbite).toHaveBeenCalledExactlyOnceWith("/b.mp3",true);
  });

  it("não consulta o catálogo com música em zero", async () => {
    settings.value = { ...settings.peek(), bgmVolume:0 };
    act(() => render(<GameThemePlayer enabled />,root));
    await vi.advanceTimersByTimeAsync(1200);
    expect(api.getGameTheme).not.toHaveBeenCalled();
    expect(soundEngine.playSoundbite).not.toHaveBeenCalled();
  });

  it("não estica a capa e descarta o fundo automático ao definir um personalizado", async () => {
    const g = { ...games.peek()[0],boxArtPath:"/capa.jpg" };
    expect(resolveGameArtwork(g,"hero")).toBeUndefined();
    vi.spyOn(api,"getGameBackdrop").mockResolvedValue({hero:"/hd.jpg",card:null});
    await Promise.all([loadWideArt(g),loadWideArt(g)]);
    expect(api.getGameBackdrop).toHaveBeenCalledTimes(1);
    expect(resolveGameArtwork(g,"hero")).toBe("/hd.jpg");
    expect(resolveGameArtwork(g,"card")).toBe("/capa.jpg");
    expect(resolveGameArtwork({...g,heroPath:"/meu.jpg"},"hero")).toBe("/meu.jpg");
  });
});
