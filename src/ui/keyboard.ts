import { t } from "../i18n";
import { pushScreen } from "../nav/router";

// ============================================================================
// On-screen keyboard as a promise: `await askText({...})` opens the keyboard
// screen (an overlay on the router stack) and resolves with the text, or null
// when the user backs out. Used by search, chat, settings and the onboarding.
// ============================================================================

export interface AskTextOptions {
  title: string;
  initial?: string;
  placeholder?: string;
  secret?: boolean;
  maxLength?: number;
  /** Label of the confirm key (OK, Buscar, Enviar...). */
  submitLabel?: string;
  /** Called on every change (live search). */
  onInput?: (text: string) => void;
}

const pending = new Map<string, { resolve: (v: string | null) => void; onInput?: (t: string) => void }>();
let seq = 0;

export function askText(opts: AskTextOptions): Promise<string | null> {
  const reqId = `kb-${++seq}`;
  return new Promise((resolve) => {
    pending.set(reqId, { resolve, onInput: opts.onInput });
    pushScreen(
      "keyboard",
      {
        reqId,
        title: opts.title,
        initial: opts.initial ?? "",
        placeholder: opts.placeholder ?? "",
        secret: Boolean(opts.secret),
        maxLength: opts.maxLength ?? 0,
        submitLabel: opts.submitLabel ?? t("common.ok"),
      },
      { overlay: true, single: false },
    );
  });
}

/** Called by the keyboard screen. Resolving twice is a no-op. */
export function settleText(reqId: string, value: string | null): void {
  const p = pending.get(reqId);
  if (!p) return;
  pending.delete(reqId);
  p.resolve(value);
}

export function reportTextInput(reqId: string, value: string): void {
  pending.get(reqId)?.onInput?.(value);
}
