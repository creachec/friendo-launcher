import { useEffect, useLayoutEffect, useState } from "preact/hooks";
import * as api from "../../api/tauri";
import { applyTheme, resolveTheme } from "../../theme/manifest";
import type { DashNotification } from "../../types";

/** How long each notification stays on screen over the game. */
export const TOAST_MS = 5_000;

/** Notifications waiting to be shown, one at a time (newest last, at most 4 kept). */
export function enqueueToast(queue: DashNotification[], n: DashNotification): DashNotification[] {
  const idx = queue.findIndex((q) => q.id === n.id);
  if (idx >= 0) {
    const next = [...queue];
    next[idx] = n;
    return next;
  }
  return [...queue, n].slice(-4);
}

/**
 * The small window in the top-right corner over a running game. It never takes
 * focus and lets clicks through; the launcher and the HUD show their own toasts.
 */
export function ToastWindowApp() {
  const [queue, setQueue] = useState<DashNotification[]>([]);
  // The main window owns notification audio, even when this window is visible.
  const current = queue[0] ?? null;

  useLayoutEffect(() => {
    document.documentElement.dataset.window = "toast";
    void api.getSettings().then((s) => {
      const theme = resolveTheme(s.themeId, s.themeVariant, []);
      applyTheme(theme, {
        safeAreaPercent: 0,
        reduceMotion: s.reduceMotion,
        layoutOverride: s.layoutOverride,
      });
    });
  }, []);

  useEffect(() => {
    const add = (n: DashNotification) => setQueue((q) => enqueueToast(q, n));
    const unsubs = [
      api.subscribeEvent<DashNotification>("dash-notification", add),
      // The launcher's own short messages (Guide combos).
      api.subscribeEvent<DashNotification>("quick-toast", add),
    ];
    return () => unsubs.forEach((u) => void u.then((off) => off()));
  }, []);

  useEffect(() => {
    if (!current) {
      void api.hideToastWindow();
      return;
    }
    let alive = true;
    void api.showToastWindow().then((shown) => {
      if (!alive) return;
      if (!shown) {
        // The launcher or the HUD is in front and already showed it.
        setQueue((q) => q.slice(1));
        return;
      }
    });
    const timer = window.setTimeout(() => setQueue((q) => q.slice(1)), TOAST_MS);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [current?.id, current?.timestamp]);

  if (!current) return null;
  return (
    <div class="toastwin" data-error={current.isError ? "" : undefined} key={`${current.id}:${current.timestamp}`} role="status">
      {current.iconUrl ? (
        <img class="toastwin-icon" src={current.iconUrl} alt="" />
      ) : (
        <div class="toastwin-icon toastwin-initial">{(current.sourceApp ?? "F").slice(0, 1)}</div>
      )}
      <div class="toastwin-text">
        <div class="toastwin-app">{current.sourceApp ?? "Friendo Launcher"}</div>
        <div class="toastwin-title">{current.title}</div>
        {current.body && <div class="toastwin-body">{current.body}</div>}
      </div>
      <div class="toastwin-bar" style={{ animationDuration: `${TOAST_MS}ms` }} />
    </div>
  );
}
