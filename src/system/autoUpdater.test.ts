import { afterEach, describe, expect, it, vi } from "vitest";
import type { DownloadEvent, Update } from "@tauri-apps/plugin-updater";
import { appUpdateState, checkForAppUpdate, installAppUpdate, setUpdaterAdapter } from "./autoUpdater";

afterEach(() => {
  setUpdaterAdapter(null);
});

describe("autoUpdater", () => {
  it("detects a signed Tauri update, reports download progress, installs and relaunches", async () => {
    const relaunch = vi.fn(async () => {});
    const downloadAndInstall = vi.fn(async (cb?: (ev: DownloadEvent) => void) => {
      cb?.({ event: "Started", data: { contentLength: 200 } });
      cb?.({ event: "Progress", data: { chunkLength: 100 } });
      expect(appUpdateState.value.progressPercent).toBe(50);
      cb?.({ event: "Finished" });
    });

    setUpdaterAdapter({
      isTauri: () => true,
      checkNative: async () =>
        ({
          currentVersion: "1.0.0",
          version: "1.1.0",
          body: "Melhorias no auto-updater.",
          downloadAndInstall,
        }) as unknown as Update,
      relaunch,
      checkFallback: vi.fn(),
      openExternal: vi.fn(),
    });

    const found = await checkForAppUpdate();
    expect(found.status).toBe("available");
    expect(found.latestVersion).toBe("1.1.0");
    expect(found.canAutoInstall).toBe(true);

    const installed = await installAppUpdate();
    expect(installed).toBe(true);
    expect(downloadAndInstall).toHaveBeenCalledOnce();
    expect(relaunch).toHaveBeenCalledOnce();
    expect(appUpdateState.value.progressPercent).toBe(100);
  });

  it("reports up-to-date when Tauri updater returns null", async () => {
    setUpdaterAdapter({
      isTauri: () => true,
      checkNative: async () => null,
      relaunch: vi.fn(),
      checkFallback: vi.fn(),
      openExternal: vi.fn(),
    });

    const res = await checkForAppUpdate();
    expect(res.status).toBe("up-to-date");
    expect(res.canAutoInstall).toBe(false);
  });

  it("falls back to GitHub Releases API when native updater throws and opens URL on install", async () => {
    const openExternal = vi.fn(async () => {});
    setUpdaterAdapter({
      isTauri: () => true,
      checkNative: async () => {
        throw new Error("manifest unreachable");
      },
      relaunch: vi.fn(),
      checkFallback: async () => ({
        currentVersion: "1.0.0",
        latestVersion: "1.2.0",
        updateAvailable: true,
        releaseUrl: "https://github.com/creachec/friendo-launcher/releases/tag/v1.2.0",
        notes: "Notas",
      }),
      openExternal,
    });

    const res = await checkForAppUpdate();
    expect(res.status).toBe("available");
    expect(res.canAutoInstall).toBe(false);
    expect(res.fallbackUrl).toContain("v1.2.0");

    const ok = await installAppUpdate();
    expect(ok).toBe(true);
    expect(openExternal).toHaveBeenCalledWith("https://github.com/creachec/friendo-launcher/releases/tag/v1.2.0");
  });
});
