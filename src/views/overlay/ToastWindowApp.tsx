import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import * as api from "../../api/tauri";
import { applyLanguageSetting, locale, localizeBackendText, setSystemLocale, t } from "../../i18n";
import { applyTheme, resolveTheme } from "../../theme/manifest";
import type { DashNotification, ShellSettings } from "../../types";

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
  const settingsRev = useRef(0);
  // The main window owns notification audio, even when this window is visible.
  const current = queue[0] ?? null;

  // Subscribe to locale changes so open toasts re-render immediately when language switches.
  void locale.value;

  const applyWindowSettings = (s: ShellSettings, osLocale?: string) => {
    applyLanguageSetting(s.language, osLocale);
    const theme = resolveTheme(s.themeId, s.themeVariant, []);
    applyTheme(theme, {
      safeAreaPercent: 0,
      reduceMotion: s.reduceMotion,
      layoutOverride: s.layoutOverride,
    });
  };

  useLayoutEffect(() => {
    document.documentElement.dataset.window = "toast";
    const rev = settingsRev.current;
    void Promise.all([api.getSystemLocale().catch(() => ""), api.getSettings()]).then(([osLocale, s]) => {
      if (osLocale) setSystemLocale(osLocale);
      if (settingsRev.current === rev) {
        applyWindowSettings(s, osLocale || undefined);
      }
    });
  }, []);

  useEffect(() => {
    const add = (n: DashNotification) => setQueue((q) => enqueueToast(q, n));
    const unsubs = [
      api.subscribeEvent<ShellSettings>("settings-changed", (next) => {
        settingsRev.current += 1;
        const normalized = api.normalizeLoadedSettings(next as Partial<ShellSettings> & Record<string, unknown>);
        applyWindowSettings(normalized);
      }),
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
  const title = localizeBackendText(current.title);
  const body = localizeBackendText(current.body);
  return (
    <div class="toastwin" data-error={current.isError ? "" : undefined} key={`${current.id}:${current.timestamp}`} role="status">
      {current.iconUrl ? (
        <img class="toastwin-icon" src={current.iconUrl} alt="" />
      ) : (
        <div class="toastwin-icon toastwin-initial">{(current.sourceApp ?? "F").slice(0, 1)}</div>
      )}
      <div class="toastwin-text">
        <div class="toastwin-app">{current.sourceApp ?? t("common.appName")}</div>
        <div class="toastwin-title">{title}</div>
        {body && <div class="toastwin-body">{body}</div>}
      </div>
      <div class="toastwin-bar" style={{ animationDuration: `${TOAST_MS}ms` }} />
    </div>
  );
}
