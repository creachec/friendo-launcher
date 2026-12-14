import { signal } from "@preact/signals";

export type ToastKind = "info" | "success" | "error" | "achievement" | "social";

export interface Toast {
  id: string;
  kind: ToastKind;
  title: string;
  body?: string;
}

export const toasts = signal<Toast[]>([]);

const TTL_MS = 5200;
const MAX = 3;
const timers = new Map<string, ReturnType<typeof setTimeout>>();

function clearTimer(id: string): void {
  const prev = timers.get(id);
  if (prev !== undefined) {
    clearTimeout(prev);
    timers.delete(id);
  }
}

export function pushToast(t: Omit<Toast, "id"> & { id?: string }): void {
  const id = t.id ?? `t-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
  const existingIdx = toasts.value.findIndex((x) => x.id === id);
  if (existingIdx >= 0) {
    // Update same-category toast in place (e.g. capture-toast:photo) instead of stacking.
    const next = [...toasts.value];
    next[existingIdx] = { ...t, id };
    toasts.value = next;
  } else {
    const combined = [{ ...t, id }, ...toasts.value];
    for (const dropped of combined.slice(MAX)) clearTimer(dropped.id);
    toasts.value = combined.slice(0, MAX);
  }
  clearTimer(id);
  timers.set(
    id,
    setTimeout(() => dismissToast(id), t.kind === "error" ? TTL_MS * 1.6 : TTL_MS),
  );
}

export function dismissToast(id: string): void {
  clearTimer(id);
  toasts.value = toasts.value.filter((x) => x.id !== id);
}
