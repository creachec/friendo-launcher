import { h, type JSX } from "preact";
import type { InputDeviceKind } from "../types";

export type PromptAction =
  | "confirm"
  | "back"
  | "options"
  | "shortcuts"
  | "lb"
  | "rb"
  | "lt"
  | "rt"
  | "start"
  | "select"
  | "guide"
  | "dpad";

export interface GlyphSpec {
  label: string;
  accent?: string;
  shape: "circle" | "pill" | "key";
}

const GLYPH_MAP: Record<InputDeviceKind, Record<PromptAction, GlyphSpec>> = {
  xbox: {
    confirm: { label: "A", accent: "#2fd47a", shape: "circle" },
    back: { label: "B", accent: "#ff5a63", shape: "circle" },
    options: { label: "X", accent: "#3fa7ff", shape: "circle" },
    shortcuts: { label: "Y", accent: "#f2b33d", shape: "circle" },
    lb: { label: "LB", shape: "pill" },
    rb: { label: "RB", shape: "pill" },
    lt: { label: "LT", shape: "pill" },
    rt: { label: "RT", shape: "pill" },
    start: { label: "≡", shape: "circle" },
    select: { label: "⧉", shape: "circle" },
    guide: { label: "GUIDE", accent: "#2fd47a", shape: "pill" },
    dpad: { label: "D-PAD", shape: "pill" },
  },
  playstation: {
    confirm: { label: "✕", accent: "#6aa8ff", shape: "circle" },
    back: { label: "◯", accent: "#ff6b7a", shape: "circle" },
    options: { label: "□", accent: "#e48bff", shape: "circle" },
    shortcuts: { label: "△", accent: "#3fd9a8", shape: "circle" },
    lb: { label: "L1", shape: "pill" },
    rb: { label: "R1", shape: "pill" },
    lt: { label: "L2", shape: "pill" },
    rt: { label: "R2", shape: "pill" },
    start: { label: "OPT", shape: "pill" },
    select: { label: "SHARE", shape: "pill" },
    guide: { label: "PS", accent: "#6aa8ff", shape: "pill" },
    dpad: { label: "D-PAD", shape: "pill" },
  },
  switch: {
    confirm: { label: "A", accent: "#d8304b", shape: "circle" },
    back: { label: "B", accent: "#f2b33d", shape: "circle" },
    options: { label: "Y", accent: "#2fd47a", shape: "circle" },
    shortcuts: { label: "X", accent: "#3fa7ff", shape: "circle" },
    lb: { label: "L", shape: "pill" },
    rb: { label: "R", shape: "pill" },
    lt: { label: "ZL", shape: "pill" },
    rt: { label: "ZR", shape: "pill" },
    start: { label: "+", shape: "circle" },
    select: { label: "−", shape: "circle" },
    guide: { label: "HOME", shape: "pill" },
    dpad: { label: "D-PAD", shape: "pill" },
  },
  keyboard: {
    confirm: { label: "Enter", shape: "key" },
    back: { label: "Esc", shape: "key" },
    options: { label: "X", shape: "key" },
    shortcuts: { label: "Y", shape: "key" },
    lb: { label: "Q", shape: "key" },
    rb: { label: "E", shape: "key" },
    lt: { label: "F2", shape: "key" },
    rt: { label: "F3", shape: "key" },
    start: { label: "F4", shape: "key" },
    select: { label: "Tab", shape: "key" },
    guide: { label: "Alt+Shift+G", shape: "key" },
    dpad: { label: "↑↓←→", shape: "key" },
  },
};

export function getGlyphSpec(device: InputDeviceKind, action: PromptAction): GlyphSpec {
  return GLYPH_MAP[device]?.[action] ?? GLYPH_MAP.keyboard[action];
}

export function getGlyphText(device: InputDeviceKind, action: PromptAction): string {
  return getGlyphSpec(device, action).label;
}

export interface ButtonGlyphProps {
  device: InputDeviceKind;
  action: PromptAction;
  text?: string;
  onClick?: () => void;
}

export function ButtonGlyph({ device, action, text, onClick }: ButtonGlyphProps): JSX.Element {
  const spec = getGlyphSpec(device, action);
  const badgeStyle: JSX.CSSProperties = {
    display: "inline-flex",
    alignItems: "center",
    justifyContent: "center",
    minWidth: spec.shape === "circle" ? "22px" : "26px",
    height: "22px",
    padding: spec.shape === "circle" ? "0" : "0 7px",
    borderRadius: spec.shape === "circle" ? "50%" : spec.shape === "pill" ? "999px" : "5px",
    border: `1.5px solid ${spec.accent ?? "var(--fl-border-strong)"}`,
    background: spec.accent ? `${spec.accent}22` : "var(--fl-hover)",
    color: spec.accent ?? "var(--fl-text-1)",
    fontSize: "11px",
    fontWeight: 700,
    fontFamily: "var(--fv2-font-mono)",
    lineHeight: 1,
    flexShrink: 0,
  };

  const badgeEl = h("span", { style: badgeStyle, "aria-hidden": "true" }, spec.label);
  const labelEl = text ? h("span", null, text) : null;

  if (onClick) {
    return h(
      "button",
      {
        type: "button",
        onClick,
        style: {
          display: "inline-flex",
          alignItems: "center",
          gap: "6px",
          background: "transparent",
          border: "none",
          padding: "4px 6px",
          borderRadius: "8px",
          cursor: "pointer",
          color: "var(--fl-text-2)",
          fontSize: "12px",
          fontWeight: 500,
        },
      },
      badgeEl,
      labelEl,
    );
  }

  return h(
    "span",
    {
      style: {
        display: "inline-flex",
        alignItems: "center",
        gap: "6px",
        color: "var(--fl-text-2)",
        fontSize: "12px",
        fontWeight: 500,
      },
    },
    badgeEl,
    labelEl,
  );
}
