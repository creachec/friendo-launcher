import type { Action, PadFamily } from "../nav/actions";

// Button glyphs for hints. Face buttons are mapped by POSITION (the Rust thread
// and the W3C mapping both report the bottom button as "confirm"), so a Switch
// pad shows "B" for confirm unless the Nintendo A/B swap is on.

export type GlyphShape = "face" | "pill" | "key";
export type GlyphDevice = PadFamily | "keyboard";

export interface GlyphInfo {
  label: string;
  shape: GlyphShape;
  color?: string;
}

type Position = "bottom" | "right" | "left" | "top";

const FACE: Record<PadFamily, Record<Position, { label: string; color?: string }>> = {
  xbox: {
    bottom: { label: "A", color: "#2fd47a" },
    right: { label: "B", color: "#ff5a63" },
    left: { label: "X", color: "#3fa7ff" },
    top: { label: "Y", color: "#f2b33d" },
  },
  generic: {
    bottom: { label: "A", color: "#2fd47a" },
    right: { label: "B", color: "#ff5a63" },
    left: { label: "X", color: "#3fa7ff" },
    top: { label: "Y", color: "#f2b33d" },
  },
  playstation: {
    bottom: { label: "✕", color: "#7aa7ff" },
    right: { label: "○", color: "#ff6b7a" },
    left: { label: "□", color: "#e48bff" },
    top: { label: "△", color: "#3fd9a8" },
  },
  switch: {
    bottom: { label: "B" },
    right: { label: "A" },
    left: { label: "Y" },
    top: { label: "X" },
  },
};

const OTHER: Record<PadFamily, Partial<Record<Action, string>>> = {
  xbox: { lb: "LB", rb: "RB", lt: "LT", rt: "RT", start: "☰", select: "⧉", guide: "Xbox" },
  generic: { lb: "LB", rb: "RB", lt: "LT", rt: "RT", start: "☰", select: "⧉", guide: "Guide" },
  playstation: { lb: "L1", rb: "R1", lt: "L2", rt: "R2", start: "Options", select: "Create", guide: "PS" },
  switch: { lb: "L", rb: "R", lt: "ZL", rt: "ZR", start: "+", select: "−", guide: "Home" },
};

const KEYBOARD: Partial<Record<Action, string>> = {
  confirm: "Enter",
  back: "Esc",
  options: "X",
  search: "Y",
  lb: "Q",
  rb: "E",
  lt: "F2",
  rt: "F3",
  start: "M",
  select: "Tab",
  guide: "Home",
  up: "↑",
  down: "↓",
  left: "←",
  right: "→",
};

function facePosition(action: Action, swap: boolean): Position | null {
  if (action === "confirm") return swap ? "right" : "bottom";
  if (action === "back") return swap ? "bottom" : "right";
  if (action === "options") return "left";
  if (action === "search") return "top";
  return null;
}

export function glyphFor(action: Action, device: GlyphDevice, swap = false): GlyphInfo {
  if (device === "keyboard") {
    return { label: KEYBOARD[action] ?? action, shape: "key" };
  }
  const pos = facePosition(action, swap);
  if (pos) {
    const face = FACE[device][pos];
    return { label: face.label, shape: "face", color: face.color };
  }
  const label = OTHER[device][action] ?? (action === "start" ? "☰" : action.toUpperCase());
  return { label, shape: label.length <= 1 ? "face" : "pill" };
}
