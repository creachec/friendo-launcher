import type { GameRecord } from "../../types";
import { pushScreen } from "../../nav/router";
import { launchGameWithHandoff, runLibraryScan, isScanning } from "../../state/appStore";
import { pushToast } from "../../ui/toast";

export async function playGame(game: GameRecord): Promise<void> {
  pushToast({ kind: "info", title: `Abrindo ${game.title}`, body: "O launcher entra em standby enquanto você joga." });
  await launchGameWithHandoff(game.id);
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
  pushToast({ kind: "info", title: "Procurando jogos", body: "Lojas, emuladores e suas pastas de ROMs." });
  await runLibraryScan(opts);
}
