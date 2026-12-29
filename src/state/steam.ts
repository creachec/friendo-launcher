import { computed, signal } from "@preact/signals";
import * as api from "../api/tauri";
import type { Recomp, RecompProgress, SteamGame, SteamLibrary } from "../types";
import { localizeBackendText, t } from "../i18n";
import { pushToast } from "../ui/toast";

// ============================================================================
// Games that come from an official place: the user's Steam library (the Steam
// client downloads) and the recomps (from their own releases on GitHub).
// ============================================================================

export const steamLibrary = signal<SteamLibrary | null>(null);
export const isSteamBusy = (g: SteamGame) => g.state !== "installed" && g.state !== "notInstalled";
export const steamActive = computed(() => steamLibrary.value?.games.filter(isSteamBusy) ?? []);
/** Null while there is no size to compare with. */
export const steamPercent = (g: SteamGame): number | null => (g.totalBytes > 0 ? Math.min(99, Math.floor((g.doneBytes / g.totalBytes) * 100)) : null);

export const recomps = signal<Recomp[] | null>(null);
export const recompProgress = signal<ReadonlyMap<string, RecompProgress>>(new Map());
export const recompsWithUpdate = computed(() => recomps.value?.filter((r) => r.updateAvailable).length ?? 0);

export async function loadSteam(): Promise<void> {
  steamLibrary.value = await api.steamLibrary();
}
export async function loadRecomps(checkUpdates = false): Promise<void> {
  recomps.value = await api.recompCatalog(checkUpdates);
}

export async function installRecomp(r: Recomp): Promise<void> {
  if (recompProgress.peek().has(r.id)) return;
  recompProgress.value = new Map(recompProgress.peek()).set(r.id, { id: r.id, phase: "queued", done: 0, total: null, error: null });
  try {
    await api.installRecomp(r.id);
    pushToast({ kind: "success", title: t("recomp.installedToast"), body: r.title });
  } catch {
    // The reason is already on screen.
  } finally {
    const next = new Map(recompProgress.peek());
    next.delete(r.id);
    recompProgress.value = next;
    void loadRecomps();
  }
}

/** Follows the Steam client and the recomps while the launcher is open. */
export function startOfficialInstalls(): () => void {
  let disposed = false;
  const stops: Array<() => void> = [];
  const keep = (off: () => void) => (disposed ? off() : void stops.push(off));
  void api.subscribeEvent<SteamGame[]>("steam-downloads-changed", (active) => {
    const lib = steamLibrary.peek();
    if (!lib) return;
    // A game that left the list ended (or was cancelled): only the library knows which.
    const byId = new Map(active.map((g) => [g.appId, g]));
    const gone = lib.games.some((g) => isSteamBusy(g) && !byId.has(g.appId));
    steamLibrary.value = { ...lib, games: lib.games.map((g) => byId.get(g.appId) ?? g) };
    if (gone) void loadSteam();
  }).then(keep);
  void api.subscribeEvent<RecompProgress>("recomp-progress", (p) => {
    if (p.error) pushToast({ id: `recomp-${p.id}`, kind: "error", title: t("recomp.failedToast"), body: localizeBackendText(p.error) });
    if (recompProgress.peek().has(p.id)) recompProgress.value = new Map(recompProgress.peek()).set(p.id, p);
  }).then(keep);
  return () => {
    disposed = true;
    stops.forEach((off) => off());
  };
}
