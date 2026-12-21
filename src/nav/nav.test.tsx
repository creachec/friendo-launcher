import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import {
  applyButtonSwap,
  fromKey,
  fromRustAction,
  padFamilyFromName,
  repeatIntervalMs,
  shouldRepeat,
  type Action,
} from "./actions";
import { pickFirst, pickNext, type Candidate, type Rect } from "./spatial";
import {
  closeScreen,
  initRouter,
  popScreen,
  pushScreen,
  resetToRoot,
  screenStack,
  screenVisibility,
  topScreen,
} from "./router";
import { dispatchAction, ScreenKeyContext, useGlobalActions, useScreenActions } from "./dispatch";
import { installInput, type RustGamepadEvent } from "./input";
import { adjustFocused, ensureFocus, focusById, focusedId, moveFocus, recoverFocus, useFocusable } from "./focus";
import { SplitPage } from "../ui/Page";
import { useState } from "preact/hooks";

const rect = (left: number, top: number, width = 100, height = 100): Rect => ({ left, top, width, height });

describe("actions: one vocabulary for every input source", () => {
  it("maps the Rust 'cancel' (B / Circle) to back — the old app ignored it", () => {
    expect(fromRustAction("cancel")).toBe("back");
    expect(fromRustAction("x")).toBe("options");
    expect(fromRustAction("y")).toBe("search");
    expect(fromRustAction("l2")).toBe("lt");
    expect(fromRustAction("hold_start")).toBeNull();
    expect(fromRustAction("nonsense")).toBeNull();
  });

  it("swaps A and B only when the Nintendo layout is on", () => {
    expect(applyButtonSwap("confirm", false)).toBe("confirm");
    expect(applyButtonSwap("confirm", true)).toBe("back");
    expect(applyButtonSwap("back", true)).toBe("confirm");
    expect(applyButtonSwap("up", true)).toBe("up");
  });

  it("keeps Escape working while typing and ignores other keys in a text field", () => {
    expect(fromKey({ key: "Escape" }, true)).toBe("back");
    expect(fromKey({ key: "a" }, true)).toBeNull();
    expect(fromKey({ key: "Backspace" }, true)).toBeNull();
    expect(fromKey({ key: "Backspace" }, false)).toBe("back");
    expect(fromKey({ key: "Enter" }, false)).toBe("confirm");
    expect(fromKey({ key: "y" }, false)).toBe("search");
    expect(fromKey({ key: "F4" }, false)).toBe("start");
    // M opens the menu from the keyboard (F4 alone was impossible to find).
    expect(fromKey({ key: "m" }, false)).toBe("start");
    expect(fromKey({ key: "M" }, false)).toBe("start");
    expect(fromKey({ key: "m" }, true)).toBeNull();
    expect(fromKey({ key: "ArrowLeft", ctrlKey: true }, false)).toBeNull();
  });

  it("waits before repeating, then accelerates the repeat", () => {
    expect(shouldRepeat(200, 200)).toBe(false);
    expect(repeatIntervalMs(340)).toBe(130);
    expect(repeatIntervalMs(5000)).toBe(45);
    expect(repeatIntervalMs(940)).toBeLessThan(130);
    expect(shouldRepeat(2000, 50)).toBe(true);
    expect(shouldRepeat(400, 50)).toBe(false);
  });

  it("recognises controller families for the button glyphs", () => {
    expect(padFamilyFromName("DualSense Wireless Controller (Vendor: 054c)")).toBe("playstation");
    expect(padFamilyFromName("Pro Controller (Vendor: 057e)")).toBe("switch");
    expect(padFamilyFromName("Xbox Wireless Controller (XInput STANDARD GAMEPAD)")).toBe("xbox");
    expect(padFamilyFromName("8BitDo Arcade Stick")).toBe("generic");
  });
});

describe("spatial: picking the next focus", () => {
  // Shelf A: 5 tiles at y=0; shelf B: 5 tiles at y=150, shifted by half a tile.
  const shelfA: Candidate[] = [0, 1, 2, 3, 4].map((i) => ({ id: `a${i}`, rect: rect(i * 120, 0) }));
  const shelfB: Candidate[] = [0, 1, 2, 3, 4].map((i) => ({ id: `b${i}`, rect: rect(60 + i * 120, 150) }));
  const all = [...shelfA, ...shelfB];

  it("moves along a row to the adjacent tile", () => {
    expect(pickNext(shelfA[1].rect, "right", all)?.id).toBe("a2");
    expect(pickNext(shelfA[1].rect, "left", all)?.id).toBe("a0");
  });

  it("goes down to the closest overlapping tile of the next row", () => {
    expect(pickNext(shelfA[2].rect, "down", all)?.id).toBe("b1");
    expect(pickNext(shelfB[3].rect, "up", all)?.id).toBe("a3");
  });

  it("returns null at the edges instead of jumping somewhere odd", () => {
    expect(pickNext(shelfA[0].rect, "left", all)).toBeNull();
    expect(pickNext(shelfA[0].rect, "up", all)).toBeNull();
    expect(pickNext(shelfB[4].rect, "down", all)).toBeNull();
  });

  it("prefers the item in the beam over a nearer diagonal one", () => {
    const from = rect(0, 0, 100, 100);
    const inBeam = { id: "beam", rect: rect(0, 200, 100, 100) };
    const diagonal = { id: "diag", rect: rect(300, 150, 100, 100) };
    expect(pickNext(from, "down", [diagonal, inBeam])?.id).toBe("beam");
  });

  it("from a wide hero card, lands on the dock item closest to its centre", () => {
    const hero = rect(0, 0, 1600, 500);
    const dock = [0, 1, 2, 3].map((i) => ({ id: `d${i}`, rect: rect(500 + i * 160, 900, 140, 80) }));
    expect(pickNext(hero, "down", dock)?.id).toBe("d1");
  });

  it("left/right stay on the row: no diagonal jump from the hero buttons into the shelf", () => {
    const details = rect(300, 400, 200, 60);
    const shelfBelow = [0, 1, 2, 3].map((i) => ({ id: `t${i}`, rect: rect(i * 220, 560, 180, 270) }));
    expect(pickNext(details, "right", shelfBelow)).toBeNull();
    expect(pickNext(details, "down", shelfBelow)?.id).toBe("t1");
  });

  it("a dock item lifted by its focus animation is not 'above' its neighbour", () => {
    // RB moved focus to d1 while d0 was still easing down from its raised, scaled state.
    const d1 = rect(300, 1000, 80, 80);
    const d0Lifted = rect(198, 990, 84, 84); // translateY(-6px) still easing out
    const content = { id: "tile", rect: rect(250, 600, 200, 300) };
    expect(pickNext(d1, "up", [{ id: "d0", rect: d0Lifted }])).toBeNull();
    expect(pickNext(d1, "up", [{ id: "d0", rect: d0Lifted }, content])?.id).toBe("tile");
  });

  it("first focus is the top-left item; zero-size items are ignored", () => {
    const items = [
      { id: "hidden", rect: rect(0, 0, 0, 0) },
      { id: "second", rect: rect(200, 10) },
      { id: "first", rect: rect(10, 10) },
    ];
    expect(pickFirst(items)?.id).toBe("first");
  });
});

describe("router: a single stack, B pops", () => {
  beforeEach(() => initRouter("home"));

  it("never pops the root screen", () => {
    expect(popScreen()).toBe(false);
    expect(screenStack.value).toHaveLength(1);
  });

  it("pushes, pops and reopens an already-open screen instead of stacking it twice", () => {
    pushScreen("settings");
    pushScreen("power", {}, { overlay: true });
    expect(topScreen.value.id).toBe("power");
    pushScreen("settings", { section: "som" });
    expect(screenStack.value.map((s) => s.id)).toEqual(["home", "settings"]);
    expect(topScreen.value.params.section).toBe("som");
    expect(popScreen()).toBe(true);
    expect(topScreen.value.id).toBe("home");
  });

  it("closes a screen with everything above it, and resets to the root", () => {
    const game = pushScreen("game");
    pushScreen("edit-media");
    closeScreen(game);
    expect(topScreen.value.id).toBe("home");
    pushScreen("a");
    pushScreen("b");
    resetToRoot();
    expect(screenStack.value).toHaveLength(1);
  });

  it("keeps the screen under an overlay painted but hides covered ones", () => {
    pushScreen("game");
    pushScreen("menu", {}, { overlay: true });
    expect(screenVisibility(screenStack.value)).toEqual(["hidden", "behind", "active"]);
  });
});

describe("dispatch: only the top screen gets the controller", () => {
  let container: HTMLDivElement;
  beforeEach(() => {
    initRouter("home");
    container = document.createElement("div");
    document.body.appendChild(container);
  });
  afterEach(() => {
    act(() => render(null, container));
    container.remove();
  });

  function Listener({ name, log, consume }: { name: string; log: string[]; consume?: Action }) {
    useScreenActions((a) => {
      log.push(`${name}:${a}`);
      return a === consume;
    });
    return null;
  }

  function Global({ log }: { log: string[] }) {
    useGlobalActions((a) => {
      log.push(`global:${a}`);
      return true;
    });
    return null;
  }

  it("a screen below never sees the action, B pops the top, then the root falls back to global", () => {
    const log: string[] = [];
    const homeKey = screenStack.value[0].key;
    const menuKey = pushScreen("menu", {}, { overlay: true });
    act(() =>
      render(
        <>
          <ScreenKeyContext.Provider value={homeKey}>
            <Listener name="home" log={log} />
          </ScreenKeyContext.Provider>
          <ScreenKeyContext.Provider value={menuKey}>
            <Listener name="menu" log={log} consume="confirm" />
          </ScreenKeyContext.Provider>
          <Global log={log} />
        </>,
        container,
      ),
    );

    dispatchAction("confirm");
    expect(log).toEqual(["menu:confirm"]);

    dispatchAction("back");
    expect(topScreen.value.id).toBe("home");
    expect(log).toEqual(["menu:confirm", "menu:back"]);

    dispatchAction("start");
    expect(log).toEqual(["menu:confirm", "menu:back", "home:start", "global:start"]);
  });
});

describe("input: exactly one gamepad source", () => {
  it("does not carry pressed buttons across gamepad disconnection", () => {
    const gamepads = Object.getOwnPropertyDescriptor(navigator, "getGamepads");
    const buttons = [{ pressed: true, value: 1 }];
    const pad = { id: "Wireless Controller", index: 0, connected: true, axes: [0, 0], buttons };
    let connected = true;
    Object.defineProperty(navigator, "getGamepads", { value: () => [connected ? pad : null], configurable: true });
    let frame: FrameRequestCallback;
    const raf = vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => { frame = cb; return 1; });
    const actions: Action[] = [];
    const teardown = installInput({ isTauri: false, onAction: action => actions.push(action), swapConfirmBack: () => false });
    try {
      frame!(10);
      expect(actions).toEqual(["confirm"]);
      connected = false;
      frame!(20);
      // The controller reconnects and A is pressed before the first poll.
      connected = true;
      frame!(30);
      frame!(40);
      expect(actions).toEqual(["confirm", "confirm"]);
    } finally {
      teardown();
      raf.mockRestore();
      if (gamepads) Object.defineProperty(navigator, "getGamepads", gamepads);
      else Reflect.deleteProperty(navigator, "getGamepads");
    }
  });

  it("in Tauri reads the pad through the WebView while the window has focus, and Rust's copy only when it does not", async () => {
    // The Rust reader (gilrs on Windows.Gaming.Input) gets nothing while the
    // WebView2 window has focus: that window belongs to another process. So the
    // focused window reads the W3C Gamepad API, and each press still arrives once.
    const buttons = Array.from({ length: 17 }, () => ({ pressed: false, value: 0 }));
    const pad = { id: "Xbox 360 Controller (XInput STANDARD GAMEPAD)", index: 0, connected: true, axes: [0, 0, 0, 0], buttons };
    Object.defineProperty(navigator, "getGamepads", { value: () => [pad], configurable: true });
    let frame: FrameRequestCallback | null = null;
    const rafSpy = vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => {
      frame = cb;
      return 1;
    });
    const tick = () => frame!(performance.now());
    const press = (i: number) => {
      buttons[i] = { pressed: true, value: 1 };
      tick();
      buttons[i] = { pressed: false, value: 0 };
      tick();
    };

    let focused = true;
    let emitRust: ((ev: RustGamepadEvent) => void) | null = null;
    const actions: Action[] = [];
    const teardown = installInput({
      isTauri: true,
      onAction: (a) => actions.push(a),
      subscribeGamepad: async (cb) => {
        emitRust = cb;
        return () => {
          emitRust = null;
        };
      },
      swapConfirmBack: () => false,
      windowFocused: () => focused,
    });
    await Promise.resolve();

    press(0); // A through the WebView
    emitRust!({ action: "confirm" }); // the same press, if Rust ever sees it
    press(16); // Guide is Rust's alone (it also opens the overlay)
    emitRust!({ action: "guide" });
    expect(actions).toEqual(["confirm", "guide"]);
    expect(document.documentElement.dataset.input).toBe("gamepad");

    focused = false; // e.g. the overlay over a running game
    press(2);
    emitRust!({ action: "cancel", deviceKind: "playstation" });
    expect(actions).toEqual(["confirm", "guide", "back"]);

    // A button held while focus comes back does not fire on its own.
    buttons[1] = { pressed: true, value: 1 };
    tick();
    focused = true;
    tick();
    expect(actions).toEqual(["confirm", "guide", "back"]);

    teardown();
    rafSpy.mockRestore();
  });

  it("in the HUD, XInput pads come from Rust even with focus, and the WebView copy is ignored", async () => {
    const buttons = Array.from({ length: 17 }, () => ({ pressed: false, value: 0 }));
    const pad = { id: "Xbox 360 Controller (XInput STANDARD GAMEPAD)", index: 0, connected: true, axes: [0, 0, 0, 0], buttons };
    Object.defineProperty(navigator, "getGamepads", { value: () => [pad], configurable: true });
    let frame: FrameRequestCallback | null = null;
    const rafSpy = vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => {
      frame = cb;
      return 1;
    });
    let emitRust: ((ev: RustGamepadEvent) => void) | null = null;
    const actions: Action[] = [];
    const teardown = installInput({
      isTauri: true,
      rustXInput: true,
      onAction: (a) => actions.push(a),
      subscribeGamepad: async (cb) => {
        emitRust = cb;
        return () => {};
      },
      swapConfirmBack: () => false,
      windowFocused: () => true,
    });
    await Promise.resolve();
    buttons[0] = { pressed: true, value: 1 };
    frame!(performance.now());
    buttons[0] = { pressed: false, value: 0 };
    frame!(performance.now());
    emitRust!({ action: "confirm", deviceKind: "xbox", gamepadName: "XInput" });
    expect(actions).toEqual(["confirm"]);
    // Other pads (DualSense through gilrs) still come from the WebView when focused.
    emitRust!({ action: "cancel", deviceKind: "playstation", gamepadName: "DualSense" });
    expect(actions).toEqual(["confirm"]);
    teardown();
    rafSpy.mockRestore();
  });

  it("in the main launcher with rustXInput, XInput works immediately even before the first mouse click and never double-fires with W3C when focused", async () => {
    const buttons = Array.from({ length: 17 }, () => ({ pressed: false, value: 0 }));
    const pad = { id: "Xbox 360 Controller (XInput STANDARD GAMEPAD)", index: 0, connected: true, axes: [0, 0, 0, 0], buttons };
    Object.defineProperty(navigator, "getGamepads", { value: () => [pad], configurable: true });
    let frame: FrameRequestCallback | null = null;
    const rafSpy = vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => {
      frame = cb;
      return 1;
    });
    let focused = false;
    let emitRust: ((ev: RustGamepadEvent) => void) | null = null;
    const actions: Action[] = [];
    const teardown = installInput({
      isTauri: true,
      rustXInput: true,
      onAction: (a) => actions.push(a),
      subscribeGamepad: async (cb) => {
        emitRust = cb;
        return () => {};
      },
      swapConfirmBack: () => false,
      windowFocused: () => focused,
    });
    await Promise.resolve();
    // Before any click (document.hasFocus() === false): Rust XInput drives navigation right away.
    emitRust!({ action: "right", deviceKind: "xbox", gamepadName: "XInput" });
    emitRust!({ action: "confirm", deviceKind: "xbox", gamepadName: "XInput" });
    // After focus arrives: W3C sees the same XInput pad pressing down + confirm, yet only Rust fires once.
    focused = true;
    buttons[13] = { pressed: true, value: 1 };
    frame!(performance.now());
    buttons[13] = { pressed: false, value: 0 };
    frame!(performance.now());
    emitRust!({ action: "down", deviceKind: "xbox", gamepadName: "XInput" });
    expect(actions).toEqual(["right", "confirm", "down"]);
    teardown();
    rafSpy.mockRestore();
  });

  it("ignores the controller while Guide is held for a combo or mouse mode is on", async () => {
    const buttons = Array.from({ length: 17 }, () => ({ pressed: false, value: 0 }));
    const pad = { id: "Xbox 360 Controller (XInput STANDARD GAMEPAD)", index: 0, connected: true, axes: [0, 0, 0, 0], buttons };
    Object.defineProperty(navigator, "getGamepads", { value: () => [pad], configurable: true });
    let frame: FrameRequestCallback | null = null;
    const rafSpy = vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => {
      frame = cb;
      return 1;
    });
    const tick = () => frame!(performance.now());
    let setSuppressed: ((on: boolean) => void) | null = null;
    const actions: Action[] = [];
    const teardown = installInput({
      isTauri: true,
      onAction: (a) => actions.push(a),
      subscribeSuppressed: async (cb) => {
        setSuppressed = cb;
        return () => {};
      },
      swapConfirmBack: () => false,
      windowFocused: () => true,
    });
    await Promise.resolve();

    setSuppressed!(true); // Guide + Start: Alt+Tab, not the START menu
    buttons[9] = { pressed: true, value: 1 };
    tick();
    setSuppressed!(false); // Guide released while Start is still down
    tick();
    expect(actions).toEqual([]);
    buttons[9] = { pressed: false, value: 0 };
    tick();
    buttons[9] = { pressed: true, value: 1 };
    tick();
    expect(actions).toEqual(["start"]);
    buttons[9] = { pressed: false, value: 0 };
    tick();

    teardown();
    rafSpy.mockRestore();
  });

  it("applies the A/B swap to the controller but not to the keyboard", async () => {
    let emitRust: ((ev: RustGamepadEvent) => void) | null = null;
    const actions: Action[] = [];
    const teardown = installInput({
      isTauri: true,
      onAction: (a) => actions.push(a),
      subscribeGamepad: async (cb) => {
        emitRust = cb;
        return () => {};
      },
      swapConfirmBack: () => true,
    });
    await Promise.resolve();
    emitRust!({ action: "confirm" });
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    expect(actions).toEqual(["back", "confirm"]);
    teardown();
  });

  it("stops the native Enter-click on a focused button (confirm fired twice), but not in a text field", () => {
    const actions: Action[] = [];
    const teardown = installInput({ isTauri: true, onAction: (a) => actions.push(a), swapConfirmBack: () => false });
    const button = document.createElement("button");
    const field = document.createElement("input");
    document.body.append(button, field);

    const onButton = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
    button.dispatchEvent(onButton);
    expect(onButton.defaultPrevented).toBe(true);
    expect(actions).toEqual(["confirm"]);

    const inField = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
    field.dispatchEvent(inField);
    expect(inField.defaultPrevented).toBe(false);
    expect(actions).toEqual(["confirm"]);

    // Escape in a field leaves the field first; only the next one goes back.
    field.focus();
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    expect(document.activeElement).not.toBe(field);
    expect(actions).toEqual(["confirm"]);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", cancelable: true }));
    expect(actions).toEqual(["confirm", "back"]);

    button.remove();
    field.remove();
    teardown();
  });
});

describe("focus cost", () => {
  it("measures each focusable once per move and only the target when focusing by id", () => {
    initRouter("home");
    const screen = document.createElement("section");
    screen.dataset.screenKey = topScreen.value.key;
    screen.innerHTML = Array.from({ length: 40 }, (_, i) => `<button data-focus-id="t${i}" data-x="${i * 100}"></button>`).join("");
    document.body.append(screen);
    const box = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      const left = Number(this.dataset.x ?? 0);
      return { left, top: 0, width: 80, height: 80, right: left + 80, bottom: 80 } as DOMRect;
    });
    const shown = vi.spyOn(HTMLElement.prototype, "getClientRects").mockImplementation(() => [{}] as unknown as DOMRectList);
    try {
      expect(focusById("t5", { scroll: false })).toBe(true);
      expect(shown).toHaveBeenCalledTimes(1);
      shown.mockClear();
      expect(moveFocus("right")).toBe(true);
      expect(focusedId.value).toBe("t6");
      // 40 items plus the check that the current one is still on screen.
      expect(shown.mock.calls.length).toBeLessThanOrEqual(41);
    } finally {
      box.mockRestore();
      shown.mockRestore();
      screen.remove();
    }
  });
});

describe("disabled controls", () => {
  it("stops changing a control as soon as it is disabled, even before focus recovery", () => {
    initRouter("home");
    const key = topScreen.value.key;
    const host = document.createElement("div");
    document.body.append(host);
    const rects = vi.spyOn(HTMLElement.prototype, "getClientRects").mockImplementation(function (this: HTMLElement) {
      return [this.getBoundingClientRect()] as unknown as DOMRectList;
    });
    const adjust = vi.fn(() => true);
    const options = vi.fn();
    function TestControl({ disabled }: { disabled: boolean }) {
      const { ref, props } = useFocusable<HTMLButtonElement>({ id: "slider", disabled, onAdjust: adjust, onOptions: options });
      return <button ref={ref} {...props}>Volume</button>;
    }
    const show = (disabled: boolean) => act(() => render(<section data-screen-key={key}><TestControl disabled={disabled} /></section>, host));
    const contextClick = (element: Element | null) => element?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    try {
      show(false);
      expect(focusById("slider")).toBe(true);
      expect(adjustFocused("right")).toBe(true);
      contextClick(host.querySelector("button"));
      expect(adjust).toHaveBeenCalledExactlyOnceWith(1);
      expect(options).toHaveBeenCalledTimes(1);
      show(true);
      expect(focusedId.value).toBe("slider");
      expect(adjustFocused("left")).toBe(false);
      contextClick(host.querySelector("button"));
      expect(adjust).toHaveBeenCalledTimes(1);
      expect(options).toHaveBeenCalledTimes(1);
    } finally {
      act(() => render(null, host));
      host.remove();
      rects.mockRestore();
    }
  });
});

describe("focus regions: the dock never steals a move from content below the fold", () => {
  // Fake layout: jsdom has no geometry, so elements carry data-rect="l,t,w,h".
  const realRect = HTMLElement.prototype.getBoundingClientRect;
  const realRects = HTMLElement.prototype.getClientRects;
  let screen: HTMLElement;

  beforeEach(() => {
    HTMLElement.prototype.getBoundingClientRect = function (this: HTMLElement) {
      const [l, t, w, h] = (this.dataset.rect ?? "0,0,1920,1080").split(",").map(Number);
      return { left: l, top: t, width: w, height: h, right: l + w, bottom: t + h, x: l, y: t, toJSON() {} } as DOMRect;
    };
    HTMLElement.prototype.getClientRects = function (this: HTMLElement) {
      return [this.getBoundingClientRect()] as unknown as DOMRectList;
    };
    initRouter("home");
    screen = document.createElement("section");
    screen.dataset.screenKey = screenStack.value[0].key;
    const tile = (id: string, l: number, t: number) =>
      `<button data-focus-id="${id}" data-focus-group="${id[0]}" data-rect="${l},${t},180,200"></button>`;
    screen.innerHTML = `
      <main data-focus-region="content" data-rect="0,100,1920,500" style="overflow-x: hidden; overflow-y: auto">
        ${[0, 1, 2].map((i) => tile(`a${i}`, 100 + i * 220, 150)).join("")}
        ${[0, 1, 2].map((i) => tile(`b${i}`, 100 + i * 220, 700)).join("")}
      </main>
      <nav data-focus-region="dock" data-rect="0,600,1920,120">
        ${[0, 1, 2].map((i) => `<button data-focus-id="d${i}" data-focus-group="dock" data-rect="${120 + i * 220},620,100,60"></button>`).join("")}
      </nav>`;
    document.body.appendChild(screen);
  });

  afterEach(() => {
    screen.remove();
    HTMLElement.prototype.getBoundingClientRect = realRect;
    HTMLElement.prototype.getClientRects = realRects;
  });

  const focused = () => document.querySelector<HTMLElement>("[data-focused]")?.dataset.focusId;

  it("does not drop from the dock into an invisible shelf", () => {
    focusById("d1", {silent:true});
    expect(moveFocus("down")).toBe(false);
    expect(focused()).toBe("d1");
  });

  it("does not restore an offscreen group member", () => {
    focusById("a2", {silent:true});
    focusById("d1", {silent:true});
    screen.querySelector<HTMLElement>('[data-focus-id="a2"]')!.dataset.rect = "-450,150,180,200";
    moveFocus("up");
    expect(focused()).toBe("a1");
  });

  it("recovers a disabled focus", () => {
    focusById("a1", {silent:true});
    screen.querySelector<HTMLElement>("[data-focused]")!.dataset.disabled = "";
    recoverFocus();
    expect(focused()).toBe("a0");
    expect(screen.querySelectorAll("[data-focused]")).toHaveLength(1);
  });

  it("goes down to the next shelf (scrolled out of view), not to the dock drawn in front of it", () => {
    focusById("a1", { silent: true });
    moveFocus("down");
    expect(focused()).toBe("b1");
  });

  it("from the dock, goes back up to what is visible, never to a row scrolled away", () => {
    // Row B peeks out from under the dock: its centre is below the content's edge.
    screen.querySelectorAll<HTMLElement>("[data-focus-id^='b']").forEach((el, i) => (el.dataset.rect = `${100 + i * 220},560,180,100`));
    focusById("d1", { silent: true });
    moveFocus("up");
    // b1 is nearer the dock but hidden below the fold: the visible row wins.
    expect(focused()).toBe("a1");
  });

  it("reaches the dock from the last row even while the list is still scrolling to it", () => {
    // Row B is the last row and still below the fold (the smooth scroll has not caught up).
    focusById("b1", { silent: true });
    moveFocus("down");
    expect(focused()).toBe("d1");
  });

  it("leaves the content for the dock from its last row", () => {
    // Content scrolled: row A is above the viewport, row B visible.
    screen.querySelectorAll<HTMLElement>("[data-focus-id^='a']").forEach((el, i) => (el.dataset.rect = `${100 + i * 220},-170,180,200`));
    screen.querySelectorAll<HTMLElement>("[data-focus-id^='b']").forEach((el, i) => (el.dataset.rect = `${100 + i * 220},380,180,200`));
    focusById("b1", { silent: true });
    moveFocus("down");
    expect(focused()).toBe("d1");
    moveFocus("up");
    expect(focused()).toBe("b1");
  });
});

describe("split pages (Ajustes) with the controller", () => {
  const realRects = HTMLElement.prototype.getClientRects;
  const realRaf = window.requestAnimationFrame;
  let host: HTMLElement;

  beforeEach(() => {
    // jsdom draws nothing: give every element a box, and run frames at once.
    HTMLElement.prototype.getClientRects = function () {
      return [{ left: 0, top: 0, width: 10, height: 10 }] as unknown as DOMRectList;
    };
    window.requestAnimationFrame = (cb: FrameRequestCallback) => {
      cb(0);
      return 0;
    };
    initRouter("home");
    host = document.createElement("div");
    document.body.appendChild(host);
  });

  afterEach(() => {
    render(null, host);
    host.remove();
    HTMLElement.prototype.getClientRects = realRects;
    window.requestAnimationFrame = realRaf;
  });

  function Harness(p: { start: string }) {
    const [active, setActive] = useState(p.start);
    return (
      <SplitPage title="Ajustes" nav={[{ id: "aparencia", label: "Aparência" }, { id: "dicas", label: "Dicas" }]} active={active} onSelect={setActive}>
        <button data-focus-id={`item:${active}`}>item</button>
      </SplitPage>
    );
  }

  it("opens on the section asked for, → enters it, B goes back to the list, B again closes", () => {
    const key = pushScreen("settings", { section: "dicas" });
    act(() =>
      render(
        <section data-screen-key={key}>
          <ScreenKeyContext.Provider value={key}>
            <Harness start="dicas" />
          </ScreenKeyContext.Provider>
        </section>,
        host,
      ),
    );
    act(() => void ensureFocus());
    // Focusing a section selects it: starting on the first one would lose "dicas".
    expect(focusedId.value).toBe("nav:dicas");

    act(() => dispatchAction("right"));
    expect(focusedId.value).toBe("item:dicas");

    act(() => dispatchAction("back"));
    expect(focusedId.value).toBe("nav:dicas");
    expect(topScreen.value.id).toBe("settings");

    act(() => dispatchAction("back"));
    expect(topScreen.value.id).toBe("home");
  });
});
