import type { ComponentChildren, ComponentType } from "preact";
import { ChevronLeft, ChevronRight, ChevronRight as Go } from "lucide-preact";
import { t } from "../i18n";
import { useFocusable } from "../nav/focus";
import { soundEngine } from "../audio/soundEngine";
import { iconStroke } from "./controls";
import { askText } from "./keyboard";

// ============================================================================
// Controller-first form rows (Ajustes, onboarding, editors). No <select>, no
// checkbox, no text field to click: A toggles / opens, ← → change the value.
// ============================================================================

type Icon = ComponentType<{ size?: number | string; strokeWidth?: number | string }>;

interface RowBase {
  id: string;
  label: string;
  desc?: string;
  icon?: Icon;
  group?: string;
  autoFocus?: boolean;
  disabled?: boolean;
  onFocus?: () => void;
}

function RowText(p: { label: string; desc?: string; icon?: Icon }) {
  const I = p.icon;
  return (
    <>
      {I && <I strokeWidth={iconStroke()} />}
      <span class="form-text">
        <span class="form-label">{p.label}</span>
        {p.desc && <span class="form-desc">{p.desc}</span>}
      </span>
    </>
  );
}

export function ToggleRow(p: RowBase & { value: boolean; onChange: (next: boolean) => void }) {
  const set = (next: boolean) => {
    if (next === p.value) return;
    soundEngine.playConfirm();
    p.onChange(next);
  };
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: p.id,
    group: p.group ?? "form",
    autoFocus: p.autoFocus,
    disabled: p.disabled,
    onFocus: p.onFocus,
    onConfirm: () => set(!p.value),
    onAdjust: (d) => {
      set(d > 0);
      return true;
    },
  });
  return (
    <button ref={ref} {...props} type="button" class="form-row" role="switch" aria-checked={p.value} data-hint-confirm={p.value ? t("common.turnOff") : t("common.turnOn")}>
      <RowText {...p} />
      <span class="switch" data-on={p.value ? "" : undefined} aria-hidden="true">
        <span class="switch-knob" />
      </span>
    </button>
  );
}

export function SliderRow(
  p: RowBase & { value: number; min: number; max: number; step: number; format?: (v: number) => string; onChange: (next: number) => void },
) {
  const clamp = (v: number) => Math.min(p.max, Math.max(p.min, Math.round(v / p.step) * p.step));
  const set = (v: number) => {
    const next = clamp(v);
    if (next === p.value) return;
    soundEngine.playTick(1);
    p.onChange(Number(next.toFixed(4)));
  };
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: p.id,
    group: p.group ?? "form",
    autoFocus: p.autoFocus,
    disabled: p.disabled,
    onFocus: p.onFocus,
    onConfirm: () => set(p.value + p.step > p.max ? p.min : p.value + p.step),
    onAdjust: (d) => {
      set(p.value + d * p.step);
      return true;
    },
  });
  const pct = ((p.value - p.min) / (p.max - p.min || 1)) * 100;
  return (
    <button
      ref={ref}
      {...props}
      type="button"
      class="form-row"
      role="slider"
      aria-valuemin={p.min}
      aria-valuemax={p.max}
      aria-valuenow={p.value}
      data-hint-confirm={t("common.increase")}
    >
      <RowText {...p} />
      <span class="slider" aria-hidden="true">
        <span class="slider-track">
          <span class="slider-fill" style={{ width: `${pct}%` }} />
        </span>
        <span class="form-value t-num">{p.format ? p.format(p.value) : p.value}</span>
      </span>
    </button>
  );
}

export interface PickOption<T extends string> {
  id: T;
  label: string;
  lang?: string;
}

export function PickerRow<T extends string>(p: RowBase & { value: T; options: Array<PickOption<T>>; onChange: (next: T) => void }) {
  const idx = Math.max(
    0,
    p.options.findIndex((o) => o.id === p.value),
  );
  const step = (d: number) => {
    if (p.options.length < 2) return;
    const next = p.options[(idx + d + p.options.length) % p.options.length];
    soundEngine.playTick(1);
    p.onChange(next.id);
  };
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: p.id,
    group: p.group ?? "form",
    autoFocus: p.autoFocus,
    disabled: p.disabled,
    onFocus: p.onFocus,
    onConfirm: () => step(1),
    onAdjust: (d) => {
      step(d);
      return true;
    },
  });
  const current = p.options[idx];
  return (
    <button ref={ref} {...props} type="button" class="form-row" data-hint-confirm={t("common.nextOption")}>
      <RowText {...p} />
      <span class="picker" aria-hidden="true">
        <ChevronLeft />
        <span class="form-value" lang={current?.lang}>{current?.label ?? "—"}</span>
        <ChevronRight />
      </span>
    </button>
  );
}

export function ActionRow(p: RowBase & { value?: ComponentChildren; hint?: string; danger?: boolean; onConfirm: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: p.id,
    group: p.group ?? "form",
    autoFocus: p.autoFocus,
    disabled: p.disabled,
    onFocus: p.onFocus,
    onConfirm: p.onConfirm,
  });
  return (
    <button ref={ref} {...props} type="button" class={`form-row ${p.danger ? "danger" : ""}`} data-hint-confirm={p.hint ?? t("common.open")}>
      <RowText {...p} />
      <span class="picker" aria-hidden="true">
        {p.value !== undefined && <span class="form-value">{p.value}</span>}
        <Go />
      </span>
    </button>
  );
}

/** A text value edited with the on-screen keyboard. */
export function TextRow(
  p: RowBase & { value: string; placeholder?: string; secret?: boolean; title?: string; onChange: (next: string) => void },
) {
  const edit = async () => {
    const next = await askText({ title: p.title ?? p.label, initial: p.secret ? "" : p.value, placeholder: p.placeholder, secret: p.secret });
    if (next !== null) p.onChange(next);
  };
  const shown = p.secret ? (p.value ? "••••••••" : "") : p.value;
  return <ActionRow {...p} value={shown || <span class="form-placeholder">{p.placeholder ?? t("common.empty")}</span>} hint={t("common.edit")} onConfirm={() => void edit()} />;
}

export function FormSection(p: { title: string; desc?: string; children: ComponentChildren }) {
  return (
    <section class="form-section">
      <header class="form-section-head">
        <h2 class="t-title">{p.title}</h2>
        {p.desc && <p class="t-caption">{p.desc}</p>}
      </header>
      <div class="form-list">{p.children}</div>
    </section>
  );
}
