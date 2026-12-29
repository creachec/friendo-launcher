import { signal } from "@preact/signals";
import { useCallback, useRef } from "preact/hooks";
import type { Direction } from "./actions";
import { isCandidate, pickFirst, pickNext, type Rect } from "./spatial";
import { topScreen } from "./router";

// ============================================================================
// DOM focus manager (ADR-0006).
// - Exactly one focused element, always inside the top screen.
// - Focusables are elements with `data-focus-id` (use `useFocusable`).
// - `data-focus-group` gives a row/grid memory: entering a group again
//   restores the item that was focused there last.
// - The focused element is revealed inside every scrollable ancestor.
// The visual state is the `data-focused` attribute, set imperatively, so a
// move re-renders nothing (a 2,000-game grid stays smooth on a TV).
// ============================================================================

export interface FocusHandlers {
  /** A / Enter / click. Without it, A clicks the element. */
  onConfirm?: () => void;
  /** X: context menu for this item. */
  onOptions?: () => void;
  /** SELECT: edit media for this item. */
  onSelect?: () => void;
  /** Called whenever this element receives focus. */
  onFocus?: () => void;
  /**
   * Left / right on this element (slider, option picker). Return true to keep
   * the direction here instead of moving focus.
   */
  onAdjust?: (delta: -1 | 1) => boolean | void;
}

export interface FocusableOptions extends FocusHandlers {
  id: string;
  group?: string;
  autoFocus?: boolean;
  disabled?: boolean;
}

const handlers = new WeakMap<HTMLElement, { current: FocusHandlers }>();

/** Focus id of the focused element (for heroes, hint bars, previews). */
export const focusedId = signal<string | null>(null);
let focusedEl: HTMLElement | null = null;

const scopeMemory = new Map<string, string>();
const groupMemory = new Map<string, string>();

type FocusListener = (el: HTMLElement, dir: Direction | null) => void;
const focusListeners = new Set<FocusListener>();
const edgeListeners = new Set<(dir: Direction) => void>();

/** Called after a user-driven focus move (sound tick, haptics...). */
export function onFocusMoved(fn: FocusListener): () => void {
  focusListeners.add(fn);
  return () => focusListeners.delete(fn);
}

/** Called when a direction has nowhere to go (edge bump). */
export function onFocusEdge(fn: (dir: Direction) => void): () => void {
  edgeListeners.add(fn);
  return () => edgeListeners.delete(fn);
}

let reduceMotion = false;
export function setFocusReduceMotion(value: boolean): void {
  reduceMotion = value;
}

export function activeScreenRoot(): HTMLElement | null {
  const key = topScreen.value?.key;
  if (!key || typeof document === "undefined") return null;
  const roots = document.querySelectorAll<HTMLElement>("[data-screen-key]");
  for (const root of roots) {
    if (root.dataset.screenKey === key) return root;
  }
  return null;
}

function isShown(el: HTMLElement): boolean {
  return el.isConnected && el.getClientRects().length > 0;
}

function collect(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>("[data-focus-id]")).filter(
    (el) => !el.hasAttribute("data-disabled") && isShown(el),
  );
}

function rectOf(el: HTMLElement): Rect {
  const r = el.getBoundingClientRect();
  return { left: r.left, top: r.top, width: r.width, height: r.height };
}

function screenKeyOf(el: HTMLElement): string | undefined {
  return el.closest<HTMLElement>("[data-screen-key]")?.dataset.screenKey;
}

/** `data-scroll-pad-*` in px, or in rem ("4.5rem") so it scales with the TV. */
function padFrom(value: string | undefined): number {
  if (!value) return 0;
  const n = parseFloat(value);
  if (!Number.isFinite(n)) return 0;
  if (value.endsWith("rem")) return n * (parseFloat(getComputedStyle(document.documentElement).fontSize) || 16);
  return n;
}

/** Scroll every scrollable ancestor just enough to show `el` with some margin. */
function reveal(el: HTMLElement): void {
  const behavior: ScrollBehavior = reduceMotion ? "auto" : "smooth";
  let node = el.parentElement;
  while (node && node !== document.body) {
    const style = getComputedStyle(node);
    const canX = /(auto|scroll)/.test(style.overflowX) && node.scrollWidth > node.clientWidth + 1;
    const canY = /(auto|scroll)/.test(style.overflowY) && node.scrollHeight > node.clientHeight + 1;
    if (canX || canY) {
      const box = node.getBoundingClientRect();
      const r = el.getBoundingClientRect();
      let dx = 0;
      let dy = 0;
      // When the item would still be fully shown with the content at its very
      // start, go there (hero title, a row's first tile) instead of stopping
      // just past the edge. Same margin as scrolling forward, so it never
      // flips back and forth.
      if (canX) {
        const pad = padFrom(node.dataset.scrollPadX) || Math.min(box.width * 0.1, r.width * 1.2);
        const fromStart = r.left - box.left + node.scrollLeft;
        if (node.scrollLeft > 0 && fromStart + r.width <= box.width - pad) dx = -node.scrollLeft;
        else if (r.left < box.left + pad) dx = r.left - (box.left + pad);
        else if (r.right > box.right - pad) dx = r.right - (box.right - pad);
      }
      if (canY) {
        const pad = padFrom(node.dataset.scrollPadY) || Math.min(box.height * 0.14, r.height);
        // The bottom padding of a page is where the hint bar sits and the
        // content fades out: a focused item must stop above it.
        const padBottom = Math.max(pad, parseFloat(style.paddingBottom) || 0);
        const fromStart = r.top - box.top + node.scrollTop;
        if (node.dataset.scrollAlign === "start") {
          dy = r.top - (box.top + pad);
        } else if (node.scrollTop > 0 && fromStart + r.height <= box.height - padBottom) dy = -node.scrollTop;
        else if (r.top < box.top + pad) dy = r.top - (box.top + pad);
        else if (r.bottom > box.bottom - padBottom) dy = r.bottom - (box.bottom - padBottom);
      }
      if (Math.abs(dx) > 0.5 || Math.abs(dy) > 0.5) node.scrollBy({ left: dx, top: dy, behavior });
    }
    node = node.parentElement;
  }
}

export interface FocusOptions {
  dir?: Direction | null;
  scroll?: boolean;
  /** Do not notify listeners (no sound): restoring focus, pointer hover... */
  silent?: boolean;
}

export function focusElement(el: HTMLElement, opts: FocusOptions = {}): void {
  if (focusedEl && focusedEl !== el) focusedEl.removeAttribute("data-focused");
  const changed = focusedEl !== el;
  focusedEl = el;
  el.setAttribute("data-focused", "");
  if (document.activeElement !== el) el.focus({ preventScroll: true });
  const id = el.dataset.focusId ?? null;
  focusedId.value = id;
  const screenKey = screenKeyOf(el);
  if (screenKey && id) {
    scopeMemory.set(screenKey, id);
    const group = el.dataset.focusGroup;
    if (group) groupMemory.set(`${screenKey}|${group}`, id);
  }
  if (opts.scroll !== false) reveal(el);
  if (changed) {
    handlers.get(el)?.current.onFocus?.();
    if (!opts.silent) for (const fn of focusListeners) fn(el, opts.dir ?? null);
  }
}

/** Makes sure something in the top screen is focused; returns it. */
export function ensureFocus(): HTMLElement | null {
  const root = activeScreenRoot();
  if (!root) return null;
  if (focusedEl && root.contains(focusedEl) && isShown(focusedEl) && !focusedEl.hasAttribute("data-disabled")) {
    return focusedEl;
  }
  const items = collect(root);
  if (items.length === 0) {
    focusedEl?.removeAttribute("data-focused");
    focusedEl = null;
    focusedId.value = null;
    return null;
  }
  const remembered = scopeMemory.get(root.dataset.screenKey ?? "");
  const target =
    (remembered ? items.find((el) => el.dataset.focusId === remembered) : undefined) ??
    items.find((el) => el.hasAttribute("data-autofocus")) ??
    pickFirst(items.map((el) => ({ id: el, rect: rectOf(el) })))?.id ??
    items[0];
  focusElement(target, { silent: true });
  return target;
}

function regionOf(el: HTMLElement): HTMLElement | null {
  return el.closest<HTMLElement>("[data-focus-region]");
}

/** Is the element's centre inside every clipping ancestor (not scrolled away)? */
function centreIsVisible(el: HTMLElement, root: HTMLElement): boolean {
  const r = el.getBoundingClientRect();
  const cx = r.left + r.width / 2;
  const cy = r.top + r.height / 2;
  const viewport = root.getBoundingClientRect();
  if (cx < viewport.left || cx > viewport.right || cy < viewport.top || cy > viewport.bottom) return false;
  for (let node = el.parentElement; node && node !== root; node = node.parentElement) {
    const st = getComputedStyle(node);
    if (st.overflowX === "visible" && st.overflowY === "visible") continue;
    const b = node.getBoundingClientRect();
    if (cx < b.left || cx > b.right || cy < b.top || cy > b.bottom) return false;
  }
  return true;
}

/**
 * Picks the next element in two passes. Regions (`data-focus-region`: the
 * home content, the dock, the top bar) keep moves inside them first, so a
 * shelf below the fold wins over the dock that is drawn in front of it.
 * Leaving a region only lands on what is actually visible.
 */
/** `r` clipped to `box`; an item fully outside becomes a line on the nearest edge. */
function clampTo(r: Rect, box: DOMRect): Rect {
  const left = Math.min(Math.max(r.left, box.left), box.right);
  const top = Math.min(Math.max(r.top, box.top), box.bottom);
  const right = Math.max(Math.min(r.left + r.width, box.right), box.left);
  const bottom = Math.max(Math.min(r.top + r.height, box.bottom), box.top);
  return { left, top, width: Math.max(0, right - left), height: Math.max(0, bottom - top) };
}

function pickInScreen(root: HTMLElement, current: HTMLElement, others: HTMLElement[], from: Rect, dir: Direction): HTMLElement | null {
  const region = regionOf(current);
  if (region) {
    const inside = others.filter((el) => region.contains(el));
    const picked = pickNext(from, dir, inside.map((el) => ({ id: el, rect: rectOf(el) })));
    if (picked) return picked.id;
    // Leaving the region: measure from the part of the item that is on screen,
    // so a press made while the list is still scrolling reaches the dock too.
    const edge = clampTo(from, region.getBoundingClientRect());
    const outside = others.filter((el) => !region.contains(el) && centreIsVisible(el, root));
    const across = pickNext(edge, dir, outside.map((el) => ({ id: el, rect: rectOf(el) })));
    return across?.id ?? null;
  }
  return pickNext(from, dir, others.map((el) => ({ id: el, rect: rectOf(el) })))?.id ?? null;
}

export function moveFocus(dir: Direction): boolean {
  const root = activeScreenRoot();
  if (!root) return false;
  const current = ensureFocus();
  if (!current) return false;
  const others = collect(root).filter((el) => el !== current);
  const from = rectOf(current);
  let target = pickInScreen(root, current, others, from, dir);
  if (!target) {
    for (const fn of edgeListeners) fn(dir);
    return false;
  }
  const toGroup = target.dataset.focusGroup;
  if (toGroup && toGroup !== current.dataset.focusGroup) {
    const rememberedId = groupMemory.get(`${root.dataset.screenKey}|${toGroup}`);
    if (rememberedId && rememberedId !== target.dataset.focusId) {
      const remembered = others.find((el) => el.dataset.focusId === rememberedId);
      if (remembered && regionOf(remembered) === regionOf(target) &&
          (regionOf(current) === regionOf(target) || centreIsVisible(remembered,root)) &&
          isCandidate(from, rectOf(remembered), dir)) target = remembered;
    }
  }
  focusElement(target, { dir });
  return true;
}

/**
 * After the DOM changed (list filtered, screen opened/closed): if the focused
 * element is gone or belongs to another screen, focus the top screen again.
 */
export function recoverFocus(): void {
  const root = activeScreenRoot();
  if (!root) return;
  if (!focusedEl || !focusedEl.isConnected || !root.contains(focusedEl) || !isShown(focusedEl) || focusedEl.hasAttribute("data-disabled")) {
    ensureFocus();
  }
}

/** Focus an element of the top screen by its focus id. */
export function focusById(id: string, opts: FocusOptions = {}): boolean {
  const root = activeScreenRoot();
  if (!root) return false;
  // Match the id first: measuring every tile to find one is what made this slow.
  for (const el of root.querySelectorAll<HTMLElement>("[data-focus-id]")) {
    if (el.dataset.focusId !== id || el.hasAttribute("data-disabled") || !isShown(el)) continue;
    focusElement(el, opts);
    return true;
  }
  return false;
}

/** Pre-set which item a group returns to (e.g. the dock returns to the open section). */
export function rememberInGroup(screenKey: string, group: string, id: string): void {
  groupMemory.set(`${screenKey}|${group}`, id);
}

export function forgetScreen(screenKey: string): void {
  scopeMemory.delete(screenKey);
  for (const k of Array.from(groupMemory.keys())) {
    if (k.startsWith(`${screenKey}|`)) groupMemory.delete(k);
  }
}

export function activateFocused(kind: "confirm" | "options" | "select"): boolean {
  const el = ensureFocus();
  if (!el) return false;
  const h = handlers.get(el)?.current;
  if (kind === "confirm") {
    if (h?.onConfirm) h.onConfirm();
    else el.click();
    return true;
  }
  if (kind === "options" && h?.onOptions) {
    h.onOptions();
    return true;
  }
  if (kind === "select" && h?.onSelect) {
    h.onSelect();
    return true;
  }
  return false;
}

/** Left / right adjust the focused control when it has `onAdjust`. */
export function adjustFocused(dir: Direction): boolean {
  if (dir !== "left" && dir !== "right") return false;
  const el = focusedEl;
  const root = activeScreenRoot();
  if (!el || !root || !root.contains(el) || el.hasAttribute("data-disabled") || !isShown(el)) return false;
  const h = handlers.get(el)?.current;
  if (!h?.onAdjust) return false;
  return h.onAdjust(dir === "left" ? -1 : 1) === true;
}

/** True while the last input came from the mouse (hover may move focus). */
let lastPointer: {x:number;y:number} | null = null;
let pointerMode = (): boolean => false;
export function setPointerModeProbe(probe: () => boolean): void {
  pointerMode = probe;
}

/**
 * Makes an element focusable by controller, keyboard and mouse.
 * Spread `props` on the element and pass `ref`.
 */
export function useFocusable<T extends HTMLElement = HTMLElement>(opts: FocusableOptions) {
  const handlerRef = useRef<FocusHandlers>(opts);
  handlerRef.current = opts;
  const elRef = useRef<T | null>(null);

  const ref = useCallback((el: T | null) => {
    if (elRef.current && elRef.current !== el) {
      handlers.delete(elRef.current);
      if (focusedEl === elRef.current) {
        focusedEl.removeAttribute("data-focused");
        focusedEl = null;
        focusedId.value = null;
      }
    }
    elRef.current = el;
    if (el) handlers.set(el, handlerRef);
  }, []);

  const props = {
    "data-focus-id": opts.id,
    "data-focus-group": opts.group,
    "data-autofocus": opts.autoFocus ? "" : undefined,
    "data-disabled": opts.disabled ? "" : undefined,
    "aria-disabled": opts.disabled ? true : undefined,
    tabIndex: -1,
    onMouseMove: (e: MouseEvent) => {
      if (!pointerMode()) { lastPointer = null; return; }
      if (lastPointer?.x === e.clientX && lastPointer.y === e.clientY) return;
      lastPointer = { x:e.clientX, y:e.clientY };
      // The mouse passing over the screen must not take the text box from who is typing.
      if (document.activeElement instanceof HTMLInputElement) return;
      const el = elRef.current;
      if (el && focusedEl !== el && !opts.disabled) {
        focusElement(el, { scroll: false, silent: true });
      }
    },
    onClick: (e: MouseEvent) => {
      const el = elRef.current;
      if (!el || opts.disabled) return;
      focusElement(el, { scroll: false, silent: true });
      if (handlerRef.current.onConfirm) {
        e.preventDefault();
        handlerRef.current.onConfirm();
      }
    },
    onContextMenu: (e: MouseEvent) => {
      if (!opts.disabled && handlerRef.current.onOptions) {
        e.preventDefault();
        handlerRef.current.onOptions();
      }
    },
  };

  return { ref, props };
}
