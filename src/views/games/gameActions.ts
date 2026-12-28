import { signal } from "@preact/signals";
import { localizeError, t } from "../../i18n";
import type { GameRecord } from "../../types";
import { pushScreen } from "../../nav/router";
import { launchGameWithHandoff, notifications, runLibraryScan, isScanning } from "../../state/appStore";
import { dismissToast, pushToast } from "../../ui/toast";
import { askConfirm } from "../system/ConfirmDialog";

/** Game currently going through pre-flight / launch handoff (prevents double-click). */
export const launchingGameId = signal<string | null>(null);

function formatLaunchError(err: unknown): string {
  const msg = localizeError(err);
  return msg || t("shell.launchFailedFallback");
}

function showPreFlightErrorDialog(game: GameRecord, detail: string): void {
  const isEmulator = game.provider === "emulator";
  askConfirm({
    title: t("shell.launchFailedTitle", { title: game.title }),
    body: detail,
    confirmLabel: isEmulator ? t("shell.checkEmulators") : t("common.gotIt"),
    onConfirm: () => {
      if (isEmulator) {
        pushScreen("settings", { section: "bibliotecas" });
      }
    },
  });
}

export async function playGame(game: GameRecord): Promise<void> {
  if (launchingGameId.value) return;
  launchingGameId.value = game.id;
  const seenNotifIds = new Set(notifications.peek().map((n) => n.id));
  pushToast({ id: "launch-opening", kind: "info", title: t("shell.openingGameTitle", { title: game.title }), body: t("shell.openingGameBody") });
  try {
    let errorBody: string | null = null;
    let session = null;
    try {
      session = await launchGameWithHandoff(game.id);
    } catch (err) {
      errorBody = formatLaunchError(err);
    }
    if (!session) {
      if (!errorBody) {
        const launchErr = notifications
          .peek()
          .find((n) => !seenNotifIds.has(n.id) && n.id.startsWith("launch-err-"));
        if (launchErr?.body) {
          errorBody = launchErr.body;
        }
      }
      if (errorBody) {
        dismissToast("launch-opening");
        showPreFlightErrorDialog(game, errorBody);
      }
    }
  } finally {
    if (launchingGameId.value === game.id) {
      launchingGameId.value = null;
    }
  }
}

export function openGameOptions(game: GameRecord): void {
  pushScreen("game-options", { gameId: game.id }, { overlay: true });
}

export function openGameDetails(game: GameRecord): void {
  pushScreen("game", { gameId: game.id }, { single: false });
}

export function openEditMedia(game: GameRecord): void {
  pushScreen("edit-media", { gameId: game.id });
}

export async function scanLibraries(opts?: { queueIfBusy?: boolean }): Promise<void> {
  if (isScanning.value) {
    if (opts?.queueIfBusy) await runLibraryScan({ queueIfBusy: true });
    return;
  }
  pushToast({ kind: "info", title: t("shell.scanningToastTitle"), body: t("shell.scanningToastBody") });
  await runLibraryScan(opts);
}
