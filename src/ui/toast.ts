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

export function pushToast(t: Omit<Toast, "id"> & { id?: string }): void {
  const id = t.id ?? `t-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
  if (toasts.value.some((x) => x.id === id)) return;
  toasts.value = [{ ...t, id }, ...toasts.value].slice(0, MAX);
  window.setTimeout(() => dismissToast(id), t.kind === "error" ? TTL_MS * 1.6 : TTL_MS);
}

export function dismissToast(id: string): void {
  toasts.value = toasts.value.filter((x) => x.id !== id);
}
