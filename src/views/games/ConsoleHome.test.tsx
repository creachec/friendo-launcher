import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import type { GameRecord } from "../../types";
import { compactLibrary, games, settings } from "../../state/appStore";
import { stageGameId } from "../../shell/stage";
import { Outlet } from "../../shell/Outlet";
import { dispatchAction } from "../../nav/dispatch";
import { initRouter } from "../../nav/router";
import { HomeScreen, homeSection, resetHomeViewMemory } from "./HomeScreen";
import { controllerBattery } from "../../input/battery";
import { ConsoleFrame, ConsoleHome } from "./ConsoleHome";

describe("telas de console", () => {
  const root = document.createElement("div");
  const defaults = settings.value;
  beforeEach(() => {
    games.value = Array.from({length:14}, (_,i) => ({
      id:String(i), provider:"steam", title:"Jogo "+i, sortKey:String(i),
      genres:[], lastPlayedAt:200-i, playTimeMs:500, hidden:i===0, favorite:i===2,
    } as unknown as GameRecord));
    document.body.appendChild(root);
  });
  afterEach(() => {
    act(() => render(null,root));
    root.remove();
    homeSection.value = "inicio";
    resetHomeViewMemory();
    settings.value = defaults;
    compactLibrary.value = false;
    games.value=[];
    stageGameId.value=null;
  });

  it("Órbita mostra nove jogos, quatro painéis e abre a biblioteca", () => {
    const open = vi.fn();
    act(()=> render(<ConsoleHome lumen={false} openSection={open} />,root));
    expect(root.querySelectorAll(".xb-main .tile")).toHaveLength(9);
    expect(root.querySelectorAll(".xb-cards .pad-action")).toHaveLength(4);
    expect(root.querySelector(".pad-slot[data-current=true] .tile")?.getAttribute("aria-label")).toBe("Jogo 1");
    root.querySelector<HTMLButtonElement>('[data-focus-id="console-library"]')!.click();
    expect(open).toHaveBeenCalledWith("biblioteca");
  });

  it("Lúmen acompanha o jogo selecionado e oferece uma aba de mídia", () => {
    const open = vi.fn();
    act(()=> render(<ConsoleFrame section="inicio" lumen openSection={open}>
      <ConsoleHome lumen openSection={open} />
    </ConsoleFrame>,root));
    expect(root.querySelectorAll(".ps-strip .tile")).toHaveLength(11);
    expect(root.querySelectorAll(".ps-cards .pad-action")).toHaveLength(3);
    act(()=> {stageGameId.value="3";});
    expect(root.querySelector(".ps-caption")?.textContent).toContain("Jogo 3");
    root.querySelector<HTMLButtonElement>('[data-focus-id="dock:midia"]')!.click();
    expect(open).toHaveBeenCalledWith("midia");
  });

  it.each(["orbita", "lumen"])("%s mantém o mesmo topo ao filtrar a biblioteca e voltar", themeId => {
    initRouter("home");
    settings.value = { ...defaults, themeId, themeVariant:"", layoutOverride:"" };
    act(() => render(<Outlet screens={{home:HomeScreen}} />,root));
    const header = root.querySelector(".pad-header");
    const select = (id:string) => act(() => root.querySelector<HTMLButtonElement>(`[data-focus-id="${id}"]`)!.click());
    expect(header).not.toBeNull();
    select("console-library");
    expect(root.querySelector(".pad-header")).toBe(header);
    expect(root.querySelector(".dock")).toBeNull();
    expect(root.querySelectorAll(".collection-grid .tile")).toHaveLength(13);
    select("collection:favorites");
    expect(root.querySelectorAll(".collection-grid .tile")).toHaveLength(1);
    expect(root.querySelector(".collection-grid .tile")?.getAttribute("aria-label")).toBe("Jogo 2");
    select("flt:size");
    expect(root.querySelector(".console-library")?.getAttribute("data-compact")).toBe("true");
    act(() => dispatchAction("back"));
    expect(homeSection.value).toBe("inicio");
    expect(root.querySelector(".pad-header")).toBe(header);
    expect(root.querySelector(".collection-grid")).toBeNull();
  });
  for (const [themeId,tabs] of [
    ["orbita",["inicio","biblioteca","baixar","apps","conquistas","midia","voice"]],
    ["lumen",["inicio","biblioteca","baixar","midia","welcome"]],
  ] as const) {
    it(`${themeId}: L1/R1 percorrem só as abas na ordem do cabeçalho, nos dois sentidos`, () => {
      initRouter("home");
      settings.value = { ...defaults, themeId, layoutOverride:"" };
      act(() => render(<Outlet screens={{home:HomeScreen}} />,root));
      const tab = () => root.querySelector(".pad-header nav [aria-current]")?.getAttribute("data-focus-id");
      const header = root.querySelectorAll<HTMLElement>(".pad-header nav [data-focus-id]");
      expect(Array.from(header,x=>x.dataset.focusId)).toEqual(tabs.map(t=>"dock:"+t));
      for (const direction of ["rb","lb"] as const) {
        for (let step=1;step<=tabs.length;++step) {
          act(() => dispatchAction(direction));
          const expected = tabs[(tabs.length + (direction==="rb"?step:-step))%tabs.length];
          expect(homeSection.value).toBe(expected);
          expect(tab()).toBe("dock:"+expected);
        }
      }
      if (themeId==="lumen") {
        act(()=>dispatchAction("lb"));
        for (const id of ["apps","conquistas","voice"]) {
          act(()=>root.querySelector<HTMLButtonElement>(`[data-focus-id="more:${id}"]`)!.click());
          expect(homeSection.value).toBe(id);
          expect(tab()).toBe("dock:welcome");
          expect(root.querySelector(".ps-subnav [aria-current]")?.getAttribute("data-focus-id")).toBe("more:"+id);
        }
        act(()=>dispatchAction("rb"));
        expect(homeSection.value).toBe("inicio");
      }
    });
  }

  it("mostra bateria do controle no cabeçalho de console, com Baixar jogos ao lado da Biblioteca", () => {
    initRouter("home");
    controllerBattery.value = [{ slot: 0, source: "battery", level: "medium", percent: 55, name: "DualSense", exactPercent: true }];
    settings.value = { ...defaults, themeId: "orbita", layoutOverride: "" };
    homeSection.value = "biblioteca";
    act(() => render(<Outlet screens={{ home: HomeScreen }} />, root));
    expect(root.querySelector(".pad-header .pad-battery")?.textContent).toContain("55%");
    expect(root.querySelector('[data-focus-id="dock:baixar"]')).not.toBeNull();
    controllerBattery.value = [];
  });
});
