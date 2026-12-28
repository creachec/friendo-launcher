import { Globe, Link2, ListChecks, Magnet } from "lucide-preact";
import * as api from "../../api/tauri";
import { formatDate, t } from "../../i18n";
import { downloads } from "../../state/downloads";
import type { DownloadMirror, DownloadOption } from "../../types";
import { openMenu } from "../../ui/MenuSheet";
import { pushToast } from "../../ui/toast";
import { askConfirm } from "../system/ConfirmDialog";

export const mirrorIcon = (kind: DownloadMirror["kind"]) => (kind === "torrent" ? Magnet : kind === "page" ? Globe : Link2);

export function mirrorLabel(m: DownloadMirror): string {
  const parts = m.parts > 1 ? ` (${t("downloads.mirrorParts", { count: m.parts })})` : "";
  return m.kind === "page" ? `${m.label}${parts}${t("downloads.mirrorInBrowser")}` : `${m.label}${parts}`;
}

export function uploadedLabel(timestamp: number): string | null {
  return timestamp > 0 ? formatDate(timestamp, { timeZone: "UTC" }) : null;
}

/** Errors already became a toast in the IPC layer. */
export const quietly = (work: Promise<unknown>): void => void work.catch(() => {});

export function openInBrowser(url: string, title: string): void {
  askConfirm({
    title: t("downloads.openBrowserTitle"),
    body: t("downloads.openBrowserBody", { title, url }),
    confirmLabel: t("common.open"),
    onConfirm: () => api.openExternalUrl(url),
  });
}

function confirmDownload(option: DownloadOption, index: number, gameId: string | null, askFiles = false): void {
  const mirror = option.mirrors[index];
  if (mirror.kind === "page") {
    if (mirror.url) openInBrowser(mirror.url, option.title);
    return;
  }
  askConfirm({
    title: askFiles ? t("downloads.openTorrentTitle") : t("downloads.downloadGameTitle"),
    body: [
      option.title,
      t("downloads.confirmSize", { size: option.fileSize || t("common.notProvidedMasc") }),
      t("downloads.confirmSource", { source: option.sourceName, mirror: mirrorLabel(mirror) }),
      t("downloads.confirmFolder", { folder: downloads.peek().folder }),
      askFiles ? t("downloads.confirmAskFiles") : "",
    ].filter(Boolean).join("\n"),
    confirmLabel: askFiles ? t("common.open") : t("common.download"),
    onConfirm: async () => {
      try {
        await api.startDownload(option, index, gameId, askFiles);
      } catch {
        return;
      }
      pushToast({ kind: "info", title: t("downloads.queuedTitle"), body: t("downloads.queuedBody") });
    },
  });
}

/** One direct link: asks to confirm. Several, or a torrent: lets the user choose first. */
export function chooseDownload(option: DownloadOption, gameId: string | null): void {
  if (option.mirrors.length === 1 && option.mirrors[0].kind !== "torrent") {
    confirmDownload(option, 0, gameId);
    return;
  }
  openMenu({
    kicker: option.fileSize || option.sourceName,
    title: option.title,
    items: option.mirrors.flatMap((m, i) => {
      const all = {
        id: `m${i}`,
        icon: mirrorIcon(m.kind),
        label: m.kind === "torrent" ? t("downloads.mirrorAll", { mirror: mirrorLabel(m) }) : mirrorLabel(m),
        onConfirm: () => confirmDownload(option, i, gameId),
      };
      return m.kind === "torrent"
        ? [all, { id: `f${i}`, icon: ListChecks, label: t("downloads.torrentChooseFiles"), onConfirm: () => confirmDownload(option, i, gameId, true) }]
        : [all];
    }),
  });
}
