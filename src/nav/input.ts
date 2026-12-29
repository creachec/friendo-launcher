import { signal } from "@preact/signals";
import {
  applyButtonSwap,
  fromKey,
  fromRustAction,
  isDirection,
  KEYS_TO_PREVENT,
  padFamilyFromName,
  shouldRepeat,
  STANDARD_GAMEPAD_BUTTONS,
  type Action,
  type PadFamily,
} from "./actions";
import { applyRemap, type Bindings } from "./remap";

// ============================================================================
// Unified input (ADR-0006). Each press arrives exactly once:
//  - window focused: the W3C Gamepad API of the WebView. Inside Tauri the Rust
//    reader (gilrs on Windows.Gaming.Input) gets nothing then, because the
//    focused WebView2 window belongs to another process; its copy is ignored;
//  - Tauri window NOT focused (the overlay over a running game): the Rust
//    thread, which also reads every button through XInput;
//  - Guide inside Tauri: always Rust (global, it also toggles the overlay).
// The old app listened to both at once, so every press arrived twice.
// ============================================================================

export type InputSource = "gamepad" | "keyboard" | "pointer";

export const inputSource = signal<InputSource>("keyboard");
export const padFamily = signal<PadFamily>("xbox");
/** A controller was used at least once: until then, hints show keyboard keys. */
export const padSeen = signal(false);
export const lastInputAt = signal<number>(Date.now());

export interface RustGamepadEvent {
  action: string;
  deviceKind?: string;
  gamepadName?: string;
}

export interface InputOptions {
  onAction: (action: Action) => void;
  isTauri: boolean;
  /** Subscribes to the Rust `gamepad-event` (Tauri only). */
  subscribeGamepad?: (cb: (ev: RustGamepadEvent) => void) => Promise<() => void>;
  /** Nintendo-style A/B swap, read on every press so the setting applies live. */
  swapConfirmBack: () => boolean;
  /** Launcher bindings (Ajustes › Controle › Remapear botões), read on every press. */
  bindings?: () => Bindings;
  /** F11. */
  onToggleFullscreen?: () => void;
  /** Does this window have focus? Defaults to `document.hasFocus()`. */
  windowFocused?: () => boolean;
  /**
   * Rust says the controller is busy elsewhere: Guide held (a combo such as
   * Guide + Start) or mouse mode on. The pad is ignored meanwhile (Tauri only).
   */
  subscribeSuppressed?: (cb: (on: boolean) => void) => Promise<() => void>;
  /**
   * Main launcher and in-game HUD: XInput pads (Xbox and compatibles) come from
   * the Rust reader even while this window has focus, and the WebView's W3C copy
   * of XInput pads is ignored (`isXInputPad(pad.id)`). This lets XInput work
   * immediately on launch/restore before any mouse click and keeps the HUD
   * responsive over games without double-firing.
   */
  rustXInput?: boolean;
}

function setSource(source: InputSource): void {
  lastInputAt.value = Date.now();
  if (source === "gamepad") padSeen.value = true;
  if (inputSource.value !== source) {
    inputSource.value = source;
    if (typeof document !== "undefined") document.documentElement.dataset.input = source;
  }
}

function isEditable(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === "TEXTAREA" || tag === "SELECT") return true;
  if (tag === "INPUT") {
    const type = (target as HTMLInputElement).type;
    return !["checkbox", "radio", "range", "button", "submit"].includes(type);
  }
  return target.isContentEditable;
}

/** A pad the Windows XInput API reads (Chromium names them "... (XInput STANDARD GAMEPAD)"). */
export function isXInputPad(id: string): boolean {
  return /xinput|xbox/i.test(id);
}

function familyFromRust(kind: string | undefined): PadFamily {
  if (kind === "playstation" || kind === "switch" || kind === "xbox") return kind;
  return "generic";
}

export function installInput(opts: InputOptions): () => void {
  if (typeof window === "undefined") return () => {};
  document.documentElement.dataset.input = inputSource.value;
  const focused = opts.windowFocused ?? (() => document.hasFocus());

  const emit = (action: Action, source: InputSource) => {
    setSource(source);
    opts.onAction(
      source === "keyboard"
        ? action
        : opts.bindings
          ? applyRemap(action, opts.bindings())
          : applyButtonSwap(action, opts.swapConfirmBack()),
    );
  };

  // --- Keyboard -------------------------------------------------------------
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "F11") {
      e.preventDefault();
      opts.onToggleFullscreen?.();
      return;
    }
    const typing = isEditable(e.target);
    if (typing && e.key === "Escape") {
      // First Escape leaves the text field; the next one goes back.
      e.preventDefault();
      (e.target as HTMLElement).blur();
      setSource("keyboard");
      return;
    }
    const action = fromKey(e, typing);
    if (!action) return;
    if (KEYS_TO_PREVENT.has(e.key) || action === "back") e.preventDefault();
    // OS key-repeat is fine for directions; other keys fire once per press.
    if (e.repeat && !isDirection(action)) return;
    emit(action, "keyboard");
  };

  // --- Mouse ------------------------------------------------------------------
  let lastX = -1;
  let lastY = -1;
  const onPointerMove = (e: PointerEvent) => {
    if (lastX >= 0 && Math.abs(e.clientX - lastX) + Math.abs(e.clientY - lastY) < 3) return;
    lastX = e.clientX;
    lastY = e.clientY;
    setSource("pointer");
  };
  const onWheel = () => setSource("pointer");

  window.addEventListener("keydown", onKeyDown);
  window.addEventListener("pointermove", onPointerMove, { capture: true, passive: true });
  window.addEventListener("pointerdown", onPointerMove, { capture: true, passive: true });
  window.addEventListener("wheel", onWheel, { passive: true });

  const cleanups: Array<() => void> = [];

  let suppressed = false;
  if (opts.isTauri && opts.subscribeSuppressed) {
    let disposed = false;
    void opts
      .subscribeSuppressed((on) => {
        suppressed = on === true;
      })
      .then((unsub) => {
        if (disposed) unsub();
        else cleanups.push(unsub);
      });
    cleanups.push(() => {
      disposed = true;
    });
  }

  // --- Gamepad: Rust inside Tauri -------------------------------------------
  if (opts.isTauri && opts.subscribeGamepad) {
    let disposed = false;
    void opts
      .subscribeGamepad((ev) => {
        const action = fromRustAction(ev.action);
        if (!action) return;
        // Focused: the WebView already delivered this press (see the header),
        // except for XInput pads in the HUD, which only Rust delivers there.
        const fromXInput = ev.gamepadName === "XInput";
        if (action !== "guide" && focused() && !(opts.rustXInput && fromXInput)) return;
        padFamily.value = familyFromRust(ev.deviceKind);
        emit(action, "gamepad");
      })
      .then((unsub) => {
        if (disposed) unsub();
        else cleanups.push(unsub);
      });
    cleanups.push(() => {
      disposed = true;
    });
  }

  // --- Gamepad: W3C API (browser preview, and Tauri while focused) ----------
  if (typeof navigator !== "undefined" && typeof navigator.getGamepads === "function") {
    const down = new Map<Action, { since: number; last: number }>();
    let raf = 0;
    const poll = (now: number) => {
      const pad = Array.from(navigator.getGamepads()).find((p) => p && p.connected) ?? null;
      if (pad) {
        const ax = pad.axes[0] ?? 0;
        const ay = pad.axes[1] ?? 0;
        const pressed = new Set<Action>();
        for (const [index, action] of STANDARD_GAMEPAD_BUTTONS) {
          const b = pad.buttons[index];
          if (b && (b.pressed || b.value > 0.55)) pressed.add(action);
        }
        if (Math.abs(ax) > 0.5 || Math.abs(ay) > 0.5) {
          if (Math.abs(ax) >= Math.abs(ay)) pressed.add(ax > 0 ? "right" : "left");
          else pressed.add(ay > 0 ? "down" : "up");
        }
        if (opts.isTauri) pressed.delete("guide");
        // Unfocused, the state is still tracked, so a button held while focus
        // comes back does not fire on its own.
        const rustOwnsPad = opts.isTauri && opts.rustXInput === true && isXInputPad(pad.id);
        const live = (!opts.isTauri || focused()) && !suppressed && !rustOwnsPad;
        for (const action of pressed) {
          const state = down.get(action);
          if (!state) {
            down.set(action, { since: now, last: now });
            if (!live) continue;
            padFamily.value = padFamilyFromName(pad.id);
            emit(action, "gamepad");
          } else if (live && isDirection(action) && shouldRepeat(now - state.since, now - state.last)) {
            state.last = now;
            emit(action, "gamepad");
          }
        }
        for (const action of Array.from(down.keys())) {
          if (!pressed.has(action)) down.delete(action);
        }
      } else {
        // A disconnected controller cannot report key-up; forget its presses.
        down.clear();
      }
      raf = window.requestAnimationFrame(poll);
    };
    raf = window.requestAnimationFrame(poll);
    cleanups.push(() => window.cancelAnimationFrame(raf));
  }

  return () => {
    window.removeEventListener("keydown", onKeyDown);
    window.removeEventListener("pointermove", onPointerMove, { capture: true });
    window.removeEventListener("pointerdown", onPointerMove, { capture: true });
    window.removeEventListener("wheel", onWheel);
    for (const fn of cleanups) fn();
  };
}
