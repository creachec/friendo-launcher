import type { ScreenProps } from "../../shell/Outlet";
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
  useHints([]);
  return (
    <>
      <div class="screen-overlay" />
      <div class="dialog panel-strong" role="alertdialog" aria-label={p.title}>
        <h2 class="t-title">{p.title}</h2>
        {p.body && <p class="t-body" style={{ margin: 0, color: "var(--text-dim)", whiteSpace: "pre-line" }}>{p.body}</p>}
        <div class="hero-actions" style={{ justifyContent: "flex-end" }}>
          <Button id="confirm:cancel" label="Cancelar" autoFocus onConfirm={() => closeScreen(entry.key)} />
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
