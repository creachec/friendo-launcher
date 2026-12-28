import { useEffect, useState } from "preact/hooks";
import { locale, t } from "../i18n";
import type { Action } from "../nav/actions";
import { dispatchAction } from "../nav/dispatch";
import { activeScreenRoot, focusedId } from "../nav/focus";
import { screenStack, topScreen } from "../nav/router";
import { Glyph } from "./Glyph";
import { mergeHints, screenHints } from "./hints";

function focusedElementHints(): Partial<Record<Action, string>> {
  // Subscribe to focus changes; the element itself is read from the DOM.
  void focusedId.value;
  const root = activeScreenRoot();
  const el = root?.querySelector<HTMLElement>("[data-focused]");
  if (!el) return {};
  return {
    confirm: el.dataset.hintConfirm,
    options: el.dataset.hintOptions,
    select: el.dataset.hintSelect,
  };
}

export function HintBar() {
  const key = topScreen.value?.key ?? "";
  const currentFocus = focusedId.value;
  // Subscribe to locale changes so default hints (e.g. Back) and focused attributes update live.
  void locale.value;
  const [, setHintTick] = useState(0);

  // Refresh the hint bar when the currently focused control updates its label/hint in place
  // (for example Standby changing "Transmitir em ..." to "Parar transmissão" on the same id).
  useEffect(() => {
    const root = activeScreenRoot();
    if (!root || typeof MutationObserver === "undefined") return;
    const observer = new MutationObserver((records) => {
      if (records.some((r) => (r.target as HTMLElement).hasAttribute?.("data-focused"))) {
        setHintTick((n) => n + 1);
      }
    });
    observer.observe(root, {
      subtree: true,
      attributes: true,
      attributeFilter: ["data-hint-confirm", "data-hint-options", "data-hint-select"],
    });
    return () => observer.disconnect();
  }, [key, currentFocus]);

  const hints = mergeHints(screenHints.value[key] ?? [], focusedElementHints(), screenStack.value.length > 1);
  if (hints.length === 0) return null;
  return (
    <div class="hints" role="status" aria-label={t("common.buttons")}>
      {hints.map((h) => (
        // A real button: with mouse or touch the hints are how you reach Menu, Back...
        <button type="button" class="hint" key={h.action} tabIndex={-1} onClick={() => dispatchAction(h.action)}>
          <Glyph action={h.action} />
          {h.label}
        </button>
      ))}
    </div>
  );
}
