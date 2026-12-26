import { afterEach, describe, expect, it } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import { useGlobalActions } from "../nav/dispatch";
import type { Action } from "../nav/actions";
import { focusElement } from "../nav/focus";
import { resetToRoot, topScreen } from "../nav/router";
import { glyphFor } from "./glyphs";
import { HintBar } from "./HintBar";
import { screenHints } from "./hints";

describe("hint bar with the mouse", () => {
  let host: HTMLDivElement | null = null;
  afterEach(() => {
    if (host) render(null, host);
    host?.remove();
    host = null;
  });

  it("each hint is a button that sends its action (the Menu hint opens the menu)", () => {
    resetToRoot();
    const got: Action[] = [];
    function Catch() {
      useGlobalActions((a) => {
        got.push(a);
        return true;
      });
      return null;
    }
    host = document.createElement("div");
    document.body.appendChild(host);
    act(() => {
      screenHints.value = { [topScreen.value.key]: [{ action: "start", label: "Menu" }] };
      render(
        <>
          <Catch />
          <HintBar />
        </>,
        host!,
      );
    });
    const menu = [...host.querySelectorAll<HTMLButtonElement>("button.hint")].find((b) => b.textContent?.includes("Menu"));
    expect(menu).toBeTruthy();
    act(() => menu!.click());
    expect(got).toEqual(["start"]);
  });

  it("shows M as the keyboard key for the menu", () => {
    expect(glyphFor("start", "keyboard").label).toBe("M");
  });

  it("updates confirm hint immediately when the focused element changes data-hint-confirm in place", async () => {
    resetToRoot();
    const key = topScreen.value.key;
    host = document.createElement("div");
    document.body.appendChild(host);
    act(() => {
      screenHints.value = { [key]: [{ action: "guide", label: "Menu no jogo" }] };
      render(
        <div data-screen-key={key}>
          <button type="button" data-focus-id="sb:stream" data-hint-confirm="Transmitir em teste">
            Transmitir em teste
          </button>
          <HintBar />
        </div>,
        host!,
      );
      const el = host!.querySelector<HTMLButtonElement>('[data-focus-id="sb:stream"]')!;
      focusElement(el, { scroll: false, silent: true });
    });
    const hintsBar = () => host!.querySelector<HTMLElement>(".hints")!;
    expect(hintsBar().textContent).toContain("Transmitir em teste");

    const btn = host.querySelector<HTMLButtonElement>('[data-focus-id="sb:stream"]')!;
    await act(async () => {
      btn.setAttribute("data-hint-confirm", "Parar transmissão");
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(hintsBar().textContent).toContain("Parar transmissão");
    expect(hintsBar().textContent).not.toContain("Transmitir em teste");
  });
});
