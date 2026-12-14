import { afterEach, describe, expect, it } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import { useGlobalActions } from "../nav/dispatch";
import type { Action } from "../nav/actions";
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
});
