// ============================================================================
// One vocabulary of controller actions for the whole launcher (ADR-0006).
// Every input source (Rust gamepad thread, browser Gamepad API, keyboard) is
// translated into these names exactly once, here.
// ============================================================================

export type Direction = "up" | "down" | "left" | "right";

export type Action =
  | Direction
  | "confirm" // A
  | "back" // B
  | "options" // X: context menu of the focused item
  | "search" // Y: search with the virtual keyboard
  | "lb" // previous dock section
  | "rb" // next dock section
  | "lt" // Friendo Voice and friends
  | "rt" // profile and notifications
  | "start" // quick menu / power
  | "select" // edit media of the focused game
  | "guide"; // in game: overlay (Rust) / in the launcher: back to Início

export const DIRECTIONS: readonly Direction[] = ["up", "down", "left", "right"];

export function isDirection(action: Action): action is Direction {
  return action === "up" || action === "down" || action === "left" || action === "right";
}

/** Names emitted by `src-tauri/src/input/gamepad.rs` (`gamepad-event`). */
const RUST_ACTIONS: Record<string, Action> = {
  up: "up",
  down: "down",
  left: "left",
  right: "right",
  confirm: "confirm",
  cancel: "back", // Rust sends "cancel" for B / Circle: the old App only knew "back"
  back: "back",
  x: "options",
  y: "search",
  l1: "lb",
  r1: "rb",
  l2: "lt",
  r2: "rt",
  select: "select",
  start: "start",
  guide: "guide",
};

export function fromRustAction(raw: string): Action | null {
  return RUST_ACTIONS[raw] ?? null;
}

/** Nintendo layout option: the bottom face button goes back, the right one confirms. */
export function applyButtonSwap(action: Action, swap: boolean): Action {
  if (!swap) return action;
  if (action === "confirm") return "back";
  if (action === "back") return "confirm";
  return action;
}

/** W3C "standard" gamepad mapping, used only by the browser preview (no Tauri). */
export const STANDARD_GAMEPAD_BUTTONS: ReadonlyArray<readonly [number, Action]> = [
  [0, "confirm"],
  [1, "back"],
  [2, "options"],
  [3, "search"],
  [4, "lb"],
  [5, "rb"],
  [6, "lt"],
  [7, "rt"],
  [8, "select"],
  [9, "start"],
  [16, "guide"],
  [12, "up"],
  [13, "down"],
  [14, "left"],
  [15, "right"],
];

export interface KeyLike {
  key: string;
  altKey?: boolean;
  ctrlKey?: boolean;
  metaKey?: boolean;
}

/**
 * Keyboard → action. While the user types in a text field only Escape is an
 * action (so a field never traps the user).
 */
export function fromKey(event: KeyLike, typing: boolean): Action | null {
  if (event.key === "Escape") return "back";
  if (typing) return null;
  if (event.ctrlKey || event.metaKey || event.altKey) return null;

  switch (event.key) {
    case "ArrowUp":
      return "up";
    case "ArrowDown":
      return "down";
    case "ArrowLeft":
      return "left";
    case "ArrowRight":
      return "right";
    case "Enter":
    case " ":
      return "confirm";
    case "Backspace":
      return "back";
    case "x":
    case "X":
    case "ContextMenu":
      return "options";
    case "y":
    case "Y":
    case "/":
      return "search";
    case "q":
    case "Q":
    case "PageUp":
      return "lb";
    case "e":
    case "E":
    case "PageDown":
      return "rb";
    case "F2":
      return "lt";
    case "F3":
      return "rt";
    case "m":
    case "M":
    case "F4":
      return "start";
    case "Tab":
      return "select";
    case "Home":
      return "guide";
    default:
      return null;
  }
}

/**
 * Keys the browser would otherwise use for scrolling, focus traversal or
 * activation. Enter must be here: the focused element is a real <button>
 * with DOM focus, and its native Enter-click would confirm a second time.
 */
export const KEYS_TO_PREVENT = new Set([
  "Enter",
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  " ",
  "Backspace",
  "PageUp",
  "PageDown",
  "Tab",
  "Home",
  "F2",
  "F3",
  "F4",
]);

// ----------------------------------------------------------------------------
// Hold-to-repeat with acceleration (browser preview; Rust has the same curve).
// ----------------------------------------------------------------------------
export const REPEAT_INITIAL_DELAY_MS = 340;
export const REPEAT_SLOW_MS = 130;
export const REPEAT_FAST_MS = 45;
export const REPEAT_RAMP_MS = 1200;

/** Interval between repeats after the key has been held for `heldMs`. */
export function repeatIntervalMs(heldMs: number): number {
  if (heldMs < REPEAT_INITIAL_DELAY_MS) return Number.POSITIVE_INFINITY;
  const t = Math.min(1, (heldMs - REPEAT_INITIAL_DELAY_MS) / REPEAT_RAMP_MS);
  return Math.round(REPEAT_SLOW_MS - t * (REPEAT_SLOW_MS - REPEAT_FAST_MS));
}

export function shouldRepeat(heldMs: number, sinceLastFireMs: number): boolean {
  return heldMs >= REPEAT_INITIAL_DELAY_MS && sinceLastFireMs >= repeatIntervalMs(heldMs);
}

export type PadFamily = "xbox" | "playstation" | "switch" | "generic";

export function padFamilyFromName(name: string): PadFamily {
  const lower = name.toLowerCase();
  // Vendor ids first, then names; "Xbox Wireless Controller" must not match
  // the generic "wireless controller" that Sony pads report.
  if (lower.includes("054c")) return "playstation";
  if (lower.includes("057e")) return "switch";
  if (lower.includes("045e") || /xbox|xinput|x-box/.test(lower)) return "xbox";
  if (/dualsense|dualshock|playstation|wireless controller|ps[45]/.test(lower)) return "playstation";
  if (/nintendo|joy-con|pro controller|switch/.test(lower)) return "switch";
  return "generic";
}
