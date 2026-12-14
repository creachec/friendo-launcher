import { createContext } from "preact";
import { useContext, useEffect, useRef } from "preact/hooks";
import { isDirection, type Action } from "./actions";
import { activateFocused, adjustFocused, moveFocus } from "./focus";
import { popScreen, topScreen } from "./router";

// ============================================================================
// Where an action goes (ADR-0006), in this order:
//  1. handlers of the TOP screen only (newest first) — a menu or dialog on top
//     therefore always captures the controller;
//  2. the focused element (directions move focus; A / X / SELECT activate);
//  3. B pops the top screen;
//  4. shell-wide handlers (START, Guide, LT/RT, Y...).
// ============================================================================

export type ActionHandler = (action: Action) => boolean | void;

/** Key of the screen a component is rendered in (set by the router outlet). */
export const ScreenKeyContext = createContext<string>("");

const screenHandlers = new Map<string, Array<{ current: ActionHandler }>>();
const globalHandlers: Array<{ current: ActionHandler }> = [];
const backListeners = new Set<() => void>();

/** Called after B closed a screen (back sound). */
export function onScreenPopped(fn: () => void): () => void {
  backListeners.add(fn);
  return () => backListeners.delete(fn);
}

/** Handle actions while this component's screen is on top. Return true to consume. */
export function useScreenActions(handler: ActionHandler): void {
  const key = useContext(ScreenKeyContext);
  const ref = useRef(handler);
  ref.current = handler;
  useEffect(() => {
    if (!key) return;
    const list = screenHandlers.get(key) ?? [];
    list.push(ref);
    screenHandlers.set(key, list);
    return () => {
      const current = screenHandlers.get(key);
      if (!current) return;
      const idx = current.indexOf(ref);
      if (idx >= 0) current.splice(idx, 1);
      if (current.length === 0) screenHandlers.delete(key);
    };
  }, [key]);
}

/** Shell-wide fallback handlers (run only when the screen and focus did not consume). */
export function useGlobalActions(handler: ActionHandler): void {
  const ref = useRef(handler);
  ref.current = handler;
  useEffect(() => {
    globalHandlers.push(ref);
    return () => {
      const idx = globalHandlers.indexOf(ref);
      if (idx >= 0) globalHandlers.splice(idx, 1);
    };
  }, []);
}

export function dispatchAction(action: Action): void {
  const top = topScreen.value;
  const list = top ? screenHandlers.get(top.key) : undefined;
  if (list) {
    for (let i = list.length - 1; i >= 0; i--) {
      if (list[i].current(action) === true) return;
    }
  }

  if (isDirection(action)) {
    if (adjustFocused(action)) return;
    moveFocus(action);
    return;
  }
  if (action === "confirm" && activateFocused("confirm")) return;
  if (action === "options" && activateFocused("options")) return;
  if (action === "select" && activateFocused("select")) return;

  if (action === "back" && popScreen()) {
    for (const fn of backListeners) fn();
    return;
  }

  for (let i = globalHandlers.length - 1; i >= 0; i--) {
    if (globalHandlers[i].current(action) === true) return;
  }
}
