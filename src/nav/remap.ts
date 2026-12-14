import type { Action } from "./actions";

// ============================================================================
// Button remapping (Ajustes › Controle). Pure model, no Preact, no Tauri.
//
// Two layers:
//  - launcher functions → physical pad buttons. Always a bijection (10 ↔ 10),
//    so no function is ever left without a button;
//  - Guide combos → the second button (d-pad, Start, Select). An injection
//    (4 → 6), applied by the Rust reader in `input/guide_chord.rs`.
//
// Physical buttons are named by POSITION, like the rest of the input stack:
// the hardware reports the bottom face button as the raw action "confirm",
// whatever is printed on it.
// ============================================================================

export type RemapFn = "confirm" | "back" | "options" | "search" | "lb" | "rb" | "lt" | "rt" | "start" | "select";
export type PadButton = "south" | "east" | "west" | "north" | "lb" | "rb" | "lt" | "rt" | "start" | "select";
export type Bindings = Record<RemapFn, PadButton>;
/** What is persisted: only the functions that differ from the default. */
export type ButtonRemap = Partial<Record<RemapFn, PadButton>>;

export type ChordFn = "screenshot" | "instantReplay" | "toggleMouse" | "altTab";
export type ChordButton = "up" | "down" | "left" | "right" | "start" | "select";
export type ChordBindings = Record<ChordFn, ChordButton>;
export type GuideChordRemap = Partial<ChordBindings>;

/** Fields to add to `ShellSettings` (src/types.ts) and to the Rust model. */
export interface RemapSettings {
  buttonRemap: ButtonRemap;
  guideChordRemap: GuideChordRemap;
}

export const REMAP_FNS: readonly RemapFn[] = ["confirm", "back", "options", "search", "lb", "rb", "lt", "rt", "start", "select"];
export const PAD_BUTTONS: readonly PadButton[] = ["south", "east", "west", "north", "lb", "rb", "lt", "rt", "start", "select"];
export const FACE_BUTTONS: readonly PadButton[] = ["south", "east", "west", "north"];
/** Must always sit on a face button, so every screen stays usable. */
export const CRITICAL_FNS: readonly RemapFn[] = ["confirm", "back"];

export const CHORD_FNS: readonly ChordFn[] = ["screenshot", "instantReplay", "toggleMouse", "altTab"];
export const CHORD_BUTTONS: readonly ChordButton[] = ["up", "down", "left", "right", "start", "select"];
/** Inside the window switcher the d-pad moves, so Alt+Tab keeps Start or Select. */
export const ALT_TAB_BUTTONS: readonly ChordButton[] = ["start", "select"];
export const DEFAULT_CHORDS: Readonly<ChordBindings> = {
  screenshot: "down",
  instantReplay: "up",
  toggleMouse: "select",
  altTab: "start",
};

const RAW_OF: Record<PadButton, RemapFn> = {
  south: "confirm",
  east: "back",
  west: "options",
  north: "search",
  lb: "lb",
  rb: "rb",
  lt: "lt",
  rt: "rt",
  start: "start",
  select: "select",
};

export function isRemapFn(action: Action): action is RemapFn {
  return (REMAP_FNS as readonly string[]).includes(action);
}

function isPadButton(v: unknown): v is PadButton {
  return typeof v === "string" && (PAD_BUTTONS as readonly string[]).includes(v);
}

function isChordButton(v: unknown): v is ChordButton {
  return typeof v === "string" && (CHORD_BUTTONS as readonly string[]).includes(v);
}

/** The raw positional action a button reports (feed it to `glyphFor(..., swap=false)`). */
export function rawActionOf(button: PadButton): RemapFn {
  return RAW_OF[button];
}

/** The physical button behind a raw action from the pad (null for d-pad and Guide). */
export function buttonOfRaw(raw: Action): PadButton | null {
  return PAD_BUTTONS.find((b) => RAW_OF[b] === raw) ?? null;
}

// ----------------------------------------------------------------------------
// Launcher buttons
// ----------------------------------------------------------------------------

export function defaultBindings(swapConfirmBack: boolean): Bindings {
  return {
    confirm: swapConfirmBack ? "east" : "south",
    back: swapConfirmBack ? "south" : "east",
    options: "west",
    search: "north",
    lb: "lb",
    rb: "rb",
    lt: "lt",
    rt: "rt",
    start: "start",
    select: "select",
  };
}

function holderOf(b: Bindings, button: PadButton): RemapFn {
  return REMAP_FNS.find((f) => b[f] === button) ?? "select";
}

/** `fn` takes `button`; whoever had it takes `fn`'s old button. */
function swapInto(b: Bindings, fn: RemapFn, button: PadButton): Bindings {
  if (b[fn] === button) return b;
  const holder = holderOf(b, button);
  return { ...b, [holder]: b[fn], [fn]: button };
}

/** Puts Confirm and Back back on face buttons, taking one from a non-critical function. */
function enforceCritical(b: Bindings, pinned: RemapFn | null): Bindings {
  let next = b;
  for (const fn of CRITICAL_FNS) {
    if (FACE_BUTTONS.includes(next[fn])) continue;
    const donor = REMAP_FNS.find((f) => f !== fn && f !== pinned && !CRITICAL_FNS.includes(f) && FACE_BUTTONS.includes(next[f]));
    if (donor) next = swapInto(next, fn, next[donor]);
  }
  return next;
}

/** Saved remap → full bijection. Tolerates junk and duplicates from old or edited saves. */
export function resolveBindings(remap: ButtonRemap | null | undefined, swapConfirmBack: boolean): Bindings {
  let b = defaultBindings(swapConfirmBack);
  if (remap && typeof remap === "object") {
    for (const fn of REMAP_FNS) {
      const want = remap[fn];
      if (isPadButton(want)) b = swapInto(b, fn, want);
    }
  }
  return enforceCritical(b, null);
}

/** Full bijection → what to persist (only differences from the default). */
export function toRemap(b: Bindings, swapConfirmBack: boolean): ButtonRemap {
  const d = defaultBindings(swapConfirmBack);
  const out: ButtonRemap = {};
  for (const fn of REMAP_FNS) if (b[fn] !== d[fn]) out[fn] = b[fn];
  return out;
}

export type AssignResult =
  | { ok: true; bindings: Bindings; moved: RemapFn[] }
  | { ok: false; reason: "critical-needs-face" };

/**
 * Gives `button` to `fn`. The function that had it takes `fn`'s old button;
 * if that would push Confirm or Back off the face buttons, one more function
 * steps aside. `moved` lists every other function whose button changed.
 */
export function assignButton(b: Bindings, fn: RemapFn, button: PadButton): AssignResult {
  if (CRITICAL_FNS.includes(fn) && !FACE_BUTTONS.includes(button)) return { ok: false, reason: "critical-needs-face" };
  if (b[fn] === button) return { ok: true, bindings: b, moved: [] };
  const next = enforceCritical(swapInto(b, fn, button), fn);
  return { ok: true, bindings: next, moved: REMAP_FNS.filter((f) => f !== fn && next[f] !== b[f]) };
}

/** Raw pad action → launcher action. Directions and Guide pass through untouched. */
export function applyRemap(raw: Action, b: Bindings): Action {
  const button = buttonOfRaw(raw);
  if (!button) return raw;
  return holderOf(b, button);
}

// ----------------------------------------------------------------------------
// Guide combos
// ----------------------------------------------------------------------------

export type ChordAssignResult =
  | { ok: true; chords: ChordBindings; moved: ChordFn[] }
  | { ok: false; reason: "alt-tab-needs-start-select" };

function chordHolder(c: ChordBindings, button: ChordButton): ChordFn | null {
  return CHORD_FNS.find((f) => c[f] === button) ?? null;
}

export function assignChord(c: ChordBindings, fn: ChordFn, button: ChordButton): ChordAssignResult {
  if (fn === "altTab" && !ALT_TAB_BUTTONS.includes(button)) return { ok: false, reason: "alt-tab-needs-start-select" };
  if (c[fn] === button) return { ok: true, chords: c, moved: [] };
  const holder = chordHolder(c, button);
  const next: ChordBindings = { ...c, [fn]: button };
  if (holder) next[holder] = c[fn];
  // Alt+Tab pushed onto the d-pad: it takes the other of Start / Select instead.
  if (!ALT_TAB_BUTTONS.includes(next.altTab)) {
    const other = ALT_TAB_BUTTONS.find((x) => x !== button) ?? "select";
    const holder2 = chordHolder(next, other);
    const freed = next.altTab;
    next.altTab = other;
    if (holder2 && holder2 !== "altTab") next[holder2] = freed;
  }
  return { ok: true, chords: next, moved: CHORD_FNS.filter((f) => f !== fn && next[f] !== c[f]) };
}

export function resolveChords(remap: GuideChordRemap | null | undefined): ChordBindings {
  let c: ChordBindings = { ...DEFAULT_CHORDS };
  if (remap && typeof remap === "object") {
    for (const fn of CHORD_FNS) {
      const want = remap[fn];
      if (!isChordButton(want)) continue;
      const r = assignChord(c, fn, want);
      if (r.ok) c = r.chords;
    }
  }
  return c;
}

export function toChordRemap(c: ChordBindings): GuideChordRemap {
  const out: GuideChordRemap = {};
  for (const fn of CHORD_FNS) if (c[fn] !== DEFAULT_CHORDS[fn]) out[fn] = c[fn];
  return out;
}

/** How many rows differ from the default (for "Restaurar padrões"). */
export function customCount(b: Bindings, c: ChordBindings, swapConfirmBack: boolean): number {
  return Object.keys(toRemap(b, swapConfirmBack)).length + Object.keys(toChordRemap(c)).length;
}
