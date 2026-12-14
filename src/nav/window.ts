import { signal } from "@preact/signals";

// ============================================================================
// Full screen for the TV (ADR-0004). The main window starts fullscreen and
// borderless (tauri.conf.json); F11 / Ajustes / START switch to a normal
// window with decorations. In the browser preview the Fullscreen API is used.
// ============================================================================

export const isFullscreen = signal<boolean>(true);

function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function setFullscreen(on: boolean): Promise<void> {
  if (typeof window === "undefined") return;
  if (inTauri()) {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    const win = getCurrentWindow();
    // Order matters: leaving fullscreen first, then restoring the frame,
    // avoids a frame drawn on top of a fullscreen surface.
    if (on) {
      await win.setDecorations(false);
      await win.setFullscreen(true);
    } else {
      await win.setFullscreen(false);
      await win.setDecorations(true);
    }
    isFullscreen.value = await win.isFullscreen();
    return;
  }
  try {
    if (on && !document.fullscreenElement) await document.documentElement.requestFullscreen();
    if (!on && document.fullscreenElement) await document.exitFullscreen();
  } catch {
    // Browsers only allow it after a user gesture; the preview simply stays windowed.
  }
  isFullscreen.value = Boolean(document.fullscreenElement);
}

export async function syncFullscreenState(): Promise<void> {
  if (inTauri()) {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    isFullscreen.value = await getCurrentWindow().isFullscreen();
  } else if (typeof document !== "undefined") {
    isFullscreen.value = Boolean(document.fullscreenElement);
  }
}

export function toggleFullscreen(): Promise<void> {
  return setFullscreen(!isFullscreen.value);
}
