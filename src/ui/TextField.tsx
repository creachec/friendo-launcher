import type { ComponentType } from "preact";
import { useRef } from "preact/hooks";
import { Search, X } from "lucide-preact";
import { t } from "../i18n";
import { focusById, useFocusable } from "../nav/focus";
import { inputSource } from "../nav/input";
import { iconStroke } from "./controls";
import { askText } from "./keyboard";

type Icon = ComponentType<{ size?: number | string; strokeWidth?: number | string }>;

/**
 * A text box that suits who is using it: a real field for the mouse and the
 * keyboard, the on-screen keyboard for the controller.
 */
export function TextField(p: {
  id: string;
  value: string;
  placeholder: string;
  group?: string;
  icon?: Icon;
  class?: string;
  autoFocus?: boolean;
  /** Shown at the right while empty (Ctrl K...). */
  keys?: string;
  onInput: (text: string) => void;
  /** Enter, or ↓: into the results. */
  onEnter?: () => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const edit = () => {
    if (inputSource.peek() !== "gamepad") {
      input.current?.focus();
      input.current?.select();
      return;
    }
    void askText({ title: p.placeholder, initial: p.value, submitLabel: t("common.search"), onInput: p.onInput }).then((text) => {
      if (text !== null) p.onInput(text);
    });
  };
  const { ref, props } = useFocusable<HTMLDivElement>({ id: p.id, group: p.group, autoFocus: p.autoFocus, onConfirm: edit });
  const I = p.icon ?? Search;
  return (
    <div ref={ref} {...props} class={`text-field ${p.class ?? ""}`} role="search" data-hint-confirm={t("common.type")}>
      <I strokeWidth={iconStroke()} />
      <input
        ref={input}
        type="text"
        value={p.value}
        placeholder={p.placeholder}
        aria-label={p.placeholder}
        autocomplete="off"
        spellcheck={false}
        tabIndex={-1}
        onInput={(e) => p.onInput(e.currentTarget.value)}
        onKeyDown={(e) => {
          if (e.key !== "Enter" && e.key !== "ArrowDown") return;
          e.preventDefault();
          e.currentTarget.blur();
          focusById(p.id, { silent: true });
          p.onEnter?.();
        }}
      />
      {p.value ? (
        <button
          type="button"
          tabIndex={-1}
          class="text-field-clear"
          aria-label={t("common.clear")}
          onClick={(e) => {
            e.stopPropagation();
            p.onInput("");
            input.current?.focus();
          }}
        >
          <X />
        </button>
      ) : p.keys ? <kbd>{p.keys}</kbd> : null}
    </div>
  );
}
