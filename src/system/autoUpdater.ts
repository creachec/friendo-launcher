import { signal } from "@preact/signals";
import type { DownloadEvent, Update } from "@tauri-apps/plugin-updater";
import * as api from "../api/tauri";

export type UpdateStatus = "idle" | "checking" | "available" | "up-to-date" | "downloading" | "error";

export interface AppUpdateState {
  status: UpdateStatus;
  currentVersion: string;
  latestVersion: string | null;
  notes: string | null;
  progressPercent: number | null;
  canAutoInstall: boolean;
  fallbackUrl: string | null;
  error: string | null;
}

const INITIAL_STATE: AppUpdateState = {
  status: "idle",
  currentVersion: "1.0.6",
  latestVersion: null,
  notes: null,
  progressPercent: null,
  canAutoInstall: false,
  fallbackUrl: null,
  error: null,
};

export const appUpdateState = signal<AppUpdateState>({ ...INITIAL_STATE });

let pendingUpdate: Update | null = null;

export interface UpdaterAdapter {
  isTauri: () => boolean;
  checkNative: () => Promise<Update | null>;
  relaunch: () => Promise<void>;
  checkFallback: () => Promise<api.UpdateCheckResult>;
  openExternal: (url: string) => Promise<void>;
}

const defaultAdapter: UpdaterAdapter = {
  isTauri: () => api.isTauriRuntime(),
  checkNative: async () => {
    const mod = await import("@tauri-apps/plugin-updater");
    return mod.check();
  },
  relaunch: async () => {
    const mod = await import("@tauri-apps/plugin-process");
    await mod.relaunch();
  },
  checkFallback: () => api.checkForUpdates(),
  openExternal: (url) => api.openExternalUrl(url),
};

let adapter: UpdaterAdapter = defaultAdapter;

/** Test hook to swap Tauri plugin calls without hitting the network. */
export function setUpdaterAdapter(next: UpdaterAdapter | null): void {
  adapter = next ?? defaultAdapter;
  pendingUpdate = null;
  appUpdateState.value = { ...INITIAL_STATE };
}

export async function checkForAppUpdate(): Promise<AppUpdateState> {
  if (appUpdateState.value.status === "checking" || appUpdateState.value.status === "downloading") {
    return appUpdateState.value;
  }

  appUpdateState.value = {
    ...appUpdateState.value,
    status: "checking",
    error: null,
    progressPercent: null,
  };

  if (adapter.isTauri()) {
    try {
      const update = await adapter.checkNative();
      pendingUpdate = update;
      if (update) {
        const next: AppUpdateState = {
          status: "available",
          currentVersion: update.currentVersion || appUpdateState.value.currentVersion,
          latestVersion: update.version,
          notes: update.body ?? null,
          progressPercent: null,
          canAutoInstall: true,
          fallbackUrl: `https://github.com/creachec/friendo-launcher/releases/tag/v${update.version.replace(/^v/i, "")}`,
          error: null,
        };
        appUpdateState.value = next;
        return next;
      }
      const upToDate: AppUpdateState = {
        ...appUpdateState.value,
        status: "up-to-date",
        latestVersion: appUpdateState.value.currentVersion,
        canAutoInstall: false,
        error: null,
      };
      appUpdateState.value = upToDate;
      return upToDate;
    } catch {
      pendingUpdate = null;
      // Fall through to GitHub Releases API fallback so users still get version info.
    }
  }

  try {
    const fallback = await adapter.checkFallback();
    const next: AppUpdateState = {
      status: fallback.updateAvailable ? "available" : "up-to-date",
      currentVersion: fallback.currentVersion,
      latestVersion: fallback.latestVersion,
      notes: fallback.notes,
      progressPercent: null,
      canAutoInstall: false,
      fallbackUrl: fallback.releaseUrl,
      error: null,
    };
    appUpdateState.value = next;
    return next;
  } catch (e) {
    const failed: AppUpdateState = {
      ...appUpdateState.value,
      status: "error",
      error: e instanceof Error ? e.message : String(e),
    };
    appUpdateState.value = failed;
    return failed;
  }
}

export async function installAppUpdate(): Promise<boolean> {
  const st = appUpdateState.value;
  if (st.status === "downloading") return false;

  if (pendingUpdate) {
    let totalBytes = 0;
    let downloadedBytes = 0;
    appUpdateState.value = { ...st, status: "downloading", progressPercent: 0, error: null };
    try {
      await pendingUpdate.downloadAndInstall((event: DownloadEvent) => {
        if (event.event === "Started") {
          totalBytes = event.data.contentLength ?? 0;
          downloadedBytes = 0;
          appUpdateState.value = { ...appUpdateState.value, progressPercent: 0 };
        } else if (event.event === "Progress") {
          downloadedBytes += event.data.chunkLength;
          const pct = totalBytes > 0 ? Math.min(99, Math.round((downloadedBytes / totalBytes) * 100)) : null;
          appUpdateState.value = { ...appUpdateState.value, progressPercent: pct };
        } else if (event.event === "Finished") {
          appUpdateState.value = { ...appUpdateState.value, progressPercent: 100 };
        }
      });
      await adapter.relaunch();
      return true;
    } catch (e) {
      appUpdateState.value = {
        ...appUpdateState.value,
        status: "error",
        progressPercent: null,
        error: e instanceof Error ? e.message : String(e),
      };
      return false;
    }
  }

  if (st.fallbackUrl) {
    await adapter.openExternal(st.fallbackUrl);
    return true;
  }
  return false;
}
