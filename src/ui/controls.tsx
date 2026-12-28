import type { ComponentChildren, ComponentType } from "preact";
import { t } from "../i18n";
import { useFocusable } from "../nav/focus";
import { useState } from "preact/hooks";

type Icon = ComponentType<{ size?: number | string; strokeWidth?: number | string }>;

export function iconStroke(): number {
  // "line" icon sets (Palco) are thinner than the "rounded" ones (Cristal).
  return typeof document !== "undefined" && document.documentElement.dataset.icons === "line" ? 1.6 : 2.2;
}

export interface ButtonProps {
  id: string;
  label: string;
  icon?: Icon;
  variant?: "primary" | "secondary";
  group?: string;
  autoFocus?: boolean;
  disabled?: boolean;
  hint?: string;
  onConfirm: () => void;
  onFocus?: () => void;
}

export function Button(p: ButtonProps) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: p.id,
    group: p.group,
    autoFocus: p.autoFocus,
    disabled: p.disabled,
    onConfirm: p.onConfirm,
    onFocus: p.onFocus,
  });
  const Icon = p.icon;
  return (
    <button
      ref={ref}
      {...props}
      type="button"
      class={`btn ${p.variant === "primary" ? "btn-primary" : ""}`}
      data-hint-confirm={p.hint ?? p.label}
    >
      {Icon && <Icon strokeWidth={iconStroke()} />}
      {p.label}
    </button>
  );
}

export interface ChipProps {
  id: string;
  label: string;
  count?: number;
  pressed?: boolean;
  group?: string;
  hint?: string;
  onConfirm: () => void;
}

export function Chip(p: ChipProps) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: p.group, onConfirm: p.onConfirm });
  return (
    <button
      ref={ref}
      {...props}
      type="button"
      class="chip"
      aria-pressed={p.pressed ? "true" : "false"}
      data-hint-confirm={p.hint ?? t("common.filter")}
    >
      {p.label}
      {p.count !== undefined && <span class="count">{p.count}</span>}
    </button>
  );
}

export interface MenuRowProps {
  id: string;
  label: string;
  icon?: Icon;
  /** A picture in place of the icon (a server's photo); the label's initial when it has none or fails. */
  avatar?: { src?: string | null };
  value?: ComponentChildren;
  danger?: boolean;
  autoFocus?: boolean;
  disabled?: boolean;
  hint?: string;
  onConfirm: () => void;
}

function RowAvatar(p: { src?: string | null; label: string }) {
  const [failed, setFailed] = useState(false);
  const initial = p.label.trim().charAt(0).toUpperCase() || "?";
  return (
    <span class="menu-row-avatar" aria-hidden="true">
      {p.src && !failed ? <img src={p.src} alt="" loading="lazy" onError={() => setFailed(true)} /> : initial}
    </span>
  );
}

export function MenuRow(p: MenuRowProps) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: p.id,
    group: "menu",
    autoFocus: p.autoFocus,
    disabled: p.disabled,
    onConfirm: p.onConfirm,
  });
  const Icon = p.icon;
  return (
    <button
      ref={ref}
      {...props}
      type="button"
      class={`menu-row ${p.danger ? "danger" : ""}`}
      data-hint-confirm={p.hint ?? t("common.select")}
    >
      {p.avatar ? <RowAvatar src={p.avatar.src} label={p.label} /> : Icon && <Icon strokeWidth={iconStroke()} />}
      <span>{p.label}</span>
      {p.value !== undefined && <span class="value">{p.value}</span>}
    </button>
  );
}
