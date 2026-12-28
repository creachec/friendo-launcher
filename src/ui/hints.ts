import { signal } from "@preact/signals";
import { useContext, useEffect } from "preact/hooks";
import { t } from "../i18n";
import type { Action } from "../nav/actions";
import { ScreenKeyContext } from "../nav/dispatch";

export interface Hint {
  action: Action;
  label: string;
}

/** Screen-level hints, keyed by router screen key. */
export const screenHints = signal<Record<string, Hint[]>>({});

/**
 * Declares the button hints of the current screen. The focused element can
 * add its own with `data-hint-confirm`, `data-hint-options`, `data-hint-select`.
 */
export function useHints(hints: Hint[]): void {
  const key = useContext(ScreenKeyContext);
  const serialized = JSON.stringify(hints);
  useEffect(() => {
    if (!key) return;
    screenHints.value = { ...screenHints.value, [key]: JSON.parse(serialized) as Hint[] };
    return () => {
      const next = { ...screenHints.value };
      delete next[key];
      screenHints.value = next;
    };
  }, [key, serialized]);
}

const ORDER: Action[] = ["confirm", "options", "select", "search", "back", "lb", "rb", "lt", "rt", "start", "guide"];

/** Pure: merges screen hints with the focused element's own hints. */
export function mergeHints(screen: Hint[], focused: Partial<Record<Action, string>>, canGoBack: boolean): Hint[] {
  const map = new Map<Action, string>();
  for (const h of screen) map.set(h.action, h.label);
  for (const [action, label] of Object.entries(focused) as Array<[Action, string]>) {
    if (label) map.set(action, label);
  }
  if (canGoBack && !map.has("back")) map.set("back", t("common.back"));
  return ORDER.filter((a) => map.has(a)).map((a) => ({ action: a, label: map.get(a)! }));
}
