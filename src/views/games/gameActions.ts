import { signal } from "@preact/signals";
import { Bookmark, CloudUpload, EyeOff, FolderOpen, Heart, HeartOff, Image, Info, MoreHorizontal, Play } from "lucide-preact";
import { formatDate, localizeError, t } from "../../i18n";
import * as api from "../../api/tauri";
import type { GameRecord } from "../../types";
import { pushScreen } from "../../nav/router";
import { launchGameWithHandoff, notifications, runLibraryScan, isScanning, setGameHidden, settings, toggleFavoriteGame, updateSettingsPatch } from "../../state/appStore";
import { rememberUndo } from "../../state/undo";
import { inputSource } from "../../nav/input";
import { openMenu, type MenuItem, type MenuParams } from "../../ui/MenuSheet";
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

/** "Played today", "3 days ago"... */
export function playedWhen(ts?: number | null): string {
  if (!ts) return t("game.neverPlayed");
  const now = new Date();
  const then = new Date(ts);
  const startToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startThen = new Date(then.getFullYear(), then.getMonth(), then.getDate()).getTime();
  const days = Math.round((startToday - startThen) / 86_400_000);
  if (days <= 0) return t("game.playedToday");
  if (days === 1) return t("game.playedYesterday");
  if (days < 30) return t("game.playedDaysAgo", { days });
  return t("game.playedOn", { date: formatDate(ts) });
}

/** Puts the game in one of the two lists, or takes it out. Can be undone. */
export function toggleInList(game: GameRecord, list: "playLater" | "completedGames"): void {
  const flip = () => {
    const now = settings.peek()[list];
    return updateSettingsPatch({ [list]: now.includes(game.id) ? now.filter((id) => id !== game.id) : [...now, game.id] });
  };
  void flip();
  rememberUndo(game.title, flip);
}

export async function hideGame(game: GameRecord, hidden: boolean): Promise<void> {
  await setGameHidden(game.id, hidden);
  const body = inputSource.peek() === "gamepad" ? game.title : `${game.title} · ${t("undo.hint")}`;
  pushToast({ kind: "success", title: hidden ? t("gameOptions.hiddenToast") : t("gameOptions.unhiddenToast"), body });
}

/** The right button on a game: the few things done most, where the mouse is. */
export function openGameMenu(game: GameRecord, at: MenuParams["at"]): void {
  const later = settings.peek().playLater.includes(game.id);
  const items: MenuItem[] = [
    { id: "play", icon: Play, label: t("common.play"), onConfirm: () => void playGame(game) },
    { id: "details", icon: Info, label: t("common.details"), onConfirm: () => openGameDetails(game) },
    { id: "fav", icon: game.favorite ? HeartOff : Heart, label: game.favorite ? t("gameOptions.removeFavorite") : t("game.addFavorite"), onConfirm: () => void toggleFavoriteGame(game.id) },
    { id: "later", icon: Bookmark, label: later ? t("gameOptions.removePlayLater") : t("tile.playLater"), onConfirm: () => toggleInList(game, "playLater") },
    { id: "saves", icon: CloudUpload, label: t("gameOptions.saveBackups"), onConfirm: () => void pushScreen("game-saves", { gameId: game.id }, { single: false }) },
  ];
  if (game.installDir) items.push({ id: "folder", icon: FolderOpen, label: t("desk.openFolder"), onConfirm: () => void api.openGameFolder(game.id).catch(() => {}) });
  items.push(
    { id: "media", icon: Image, label: t("tile.editMedia"), onConfirm: () => openEditMedia(game) },
    { id: "hide", icon: EyeOff, label: t("gameOptions.hideFromLibrary"), onConfirm: () => void hideGame(game, true) },
    { id: "more", icon: MoreHorizontal, label: t("desk.moreOptions"), onConfirm: () => openGameOptions(game) },
  );
  openMenu({ title: game.title, items, at });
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
