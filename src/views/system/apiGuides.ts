import * as api from "../../api/tauri";
import { t } from "../../i18n";
import { askConfirm } from "./ConfirmDialog";

export function showSteamGridDbGuide(): void {
  askConfirm({
    title: t("guides.sgdb.title"),
    body: t("guides.sgdb.body"),
    confirmLabel: t("guides.sgdb.btn"),
    onConfirm: () => api.openExternalUrl("https://www.steamgriddb.com/profile/preferences/api"),
  });
}

export function showGoogleDriveGuide(): void {
  askConfirm({
    title: t("guides.drive.title"),
    body: t("guides.drive.body"),
    confirmLabel: t("guides.drive.btn"),
    onConfirm: () => api.openExternalUrl("https://console.cloud.google.com/projectcreate"),
  });
}

export function showIgdbGuide(): void {
  askConfirm({
    title: t("guides.igdb.title"),
    body: t("guides.igdb.body"),
    confirmLabel: t("guides.igdb.btn"),
    onConfirm: () => api.openExternalUrl("https://dev.twitch.tv/console/apps"),
  });
}
