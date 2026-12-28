import { useRef } from "preact/hooks";
import type { ScreenProps } from "../../shell/Outlet";
import { t } from "../../i18n";
import { useScreenActions } from "../../nav/dispatch";
import { closeScreen, pushScreen } from "../../nav/router";
import { Button } from "../../ui/controls";
import { useHints } from "../../ui/hints";

export interface ConfirmParams {
  title: string;
  body?: string;
  confirmLabel: string;
  onConfirm: () => void | Promise<void>;
  [key: string]: unknown;
}

/** Asks before anything irreversible (power, quit, delete). Cancel is focused first. */
export function askConfirm(params: ConfirmParams): void {
  pushScreen("confirm", params, { overlay: true, single: false });
}

export function ConfirmDialog({ entry }: ScreenProps) {
  const p = entry.params as unknown as ConfirmParams;
  const dialogRef = useRef<HTMLDivElement>(null);
  // Allow gamepad Up/Down to scroll tall confirmation bodies (e.g. save previews) without a mouse.
  useScreenActions((action) => {
    if (action !== "up" && action !== "down") return false;
    const el = dialogRef.current;
    if (!el || el.scrollHeight <= el.clientHeight + 2) return false;
    const step = Math.max(96, Math.round(el.clientHeight * 0.35));
    el.scrollTop = Math.max(0, el.scrollTop + (action === "down" ? step : -step));
    return true;
  });
  useHints([]);
  return (
    <>
      <div class="screen-overlay" />
      <div ref={dialogRef} class="dialog panel-strong" role="alertdialog" aria-label={p.title}>
        <h2 class="t-title">{p.title}</h2>
        {p.body && <p class="t-body dialog-body">{p.body}</p>}
        <div class="hero-actions" style={{ justifyContent: "flex-end" }}>
          <Button id="confirm:cancel" label={t("common.cancel")} autoFocus onConfirm={() => closeScreen(entry.key)} />
          <Button
            id="confirm:ok"
            label={p.confirmLabel}
            variant="primary"
            onConfirm={() => {
              closeScreen(entry.key);
              void p.onConfirm();
            }}
          />
        </div>
      </div>
    </>
  );
}
