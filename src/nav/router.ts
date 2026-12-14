import { computed, signal } from "@preact/signals";

// ============================================================================
// One screen stack for the whole launcher (ADR-0006). B always pops the top
// screen; only the top screen receives input; screens below stay mounted
// (hidden) so they keep their scroll position and state.
// ============================================================================

export interface ScreenEntry {
  /** Unique per push: used as the focus scope and the DOM key. */
  key: string;
  /** Which screen component renders this entry. */
  id: string;
  params: Record<string, unknown>;
  /** Overlays (menus, dialogs, drawers) leave the screen below visible. */
  overlay: boolean;
}

export interface PushOptions {
  overlay?: boolean;
  /** When the same screen id is already open, go back to it (default true). */
  single?: boolean;
}

let seq = 0;
const nextKey = (id: string) => `${id}#${++seq}`;

export const screenStack = signal<ScreenEntry[]>([
  { key: nextKey("home"), id: "home", params: {}, overlay: false },
]);

export const topScreen = computed(() => screenStack.value[screenStack.value.length - 1]);

export function initRouter(rootId: string, params: Record<string, unknown> = {}): void {
  screenStack.value = [{ key: nextKey(rootId), id: rootId, params, overlay: false }];
}

export function pushScreen(id: string, params: Record<string, unknown> = {}, opts: PushOptions = {}): string {
  const stack = screenStack.value;
  const single = opts.single ?? true;
  if (single) {
    const existing = stack.findIndex((s) => s.id === id);
    if (existing >= 0) {
      const entry = { ...stack[existing], params };
      screenStack.value = [...stack.slice(0, existing), entry];
      return entry.key;
    }
  }
  const entry: ScreenEntry = { key: nextKey(id), id, params, overlay: Boolean(opts.overlay) };
  screenStack.value = [...stack, entry];
  return entry.key;
}

/** Pops the top screen. The root screen is never popped. */
export function popScreen(): boolean {
  const stack = screenStack.value;
  if (stack.length <= 1) return false;
  screenStack.value = stack.slice(0, -1);
  return true;
}

/** Closes a specific screen (and everything opened on top of it). */
export function closeScreen(key: string): void {
  const stack = screenStack.value;
  const idx = stack.findIndex((s) => s.key === key);
  if (idx > 0) screenStack.value = stack.slice(0, idx);
}

export function resetToRoot(): void {
  const stack = screenStack.value;
  if (stack.length > 1) screenStack.value = stack.slice(0, 1);
}

export function replaceTop(id: string, params: Record<string, unknown> = {}, opts: PushOptions = {}): string {
  const stack = screenStack.value;
  const entry: ScreenEntry = { key: nextKey(id), id, params, overlay: Boolean(opts.overlay) };
  screenStack.value = stack.length <= 1 ? [entry] : [...stack.slice(0, -1), entry];
  return entry.key;
}

export function isScreenOpen(id: string): boolean {
  return screenStack.value.some((s) => s.id === id);
}

/**
 * Visibility of each entry: the top one is interactive; an entry is still
 * painted when everything above it is an overlay.
 */
export function screenVisibility(stack: ScreenEntry[]): Array<"active" | "behind" | "hidden"> {
  const out: Array<"active" | "behind" | "hidden"> = new Array(stack.length).fill("hidden");
  for (let i = stack.length - 1; i >= 0; i--) {
    if (i === stack.length - 1) {
      out[i] = "active";
    } else {
      out[i] = "behind";
    }
    if (!stack[i].overlay) break;
  }
  return out;
}
