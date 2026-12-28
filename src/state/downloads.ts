import { computed, signal } from "@preact/signals";
import * as api from "../api/tauri";
import { formatNumber, localizeBackendText, t } from "../i18n";
import type { DownloadItem, DownloadsSnapshot, DownloadSource } from "../types";
import { pushToast } from "../ui/toast";

// ============================================================================
// Download sources and queue: what the Rust side last said, plus the texts.
// ============================================================================

export const downloads = signal<DownloadsSnapshot>({ items: [], folder: "", maxActive: 1, limitKbps: 0, freeBytes: null });
export const downloadSources = signal<DownloadSource[]>([]);
/** Derived count of active downloads so library grids only re-render when the count changes. */
export const activeDownloadsCount = computed(
  () => downloads.value.items.filter((i) => i.status === "downloading" || i.status === "queued" || i.status === "extracting").length,
);

function receive(next: DownloadsSnapshot): void {
  const before = new Map(downloads.peek().items.map((i) => [i.id, i.status]));
  // Progress events do not measure the disk: keep the last value.
  downloads.value = { ...next, freeBytes: next.freeBytes ?? downloads.peek().freeBytes };
  for (const item of next.items) {
    if (before.get(item.id) !== "downloading") continue;
    if (item.status === "completed") {
      pushToast({ id: `dl-${item.id}`, kind: "success", title: t("downloads.toastCompletedTitle"), body: t("downloads.toastCompletedBody", { title: item.title }) });
    } else if (item.status === "choosing") {
      pushToast({ id: `dl-${item.id}`, kind: "info", title: t("downloads.toastChoosingTitle"), body: t("downloads.toastChoosingBody", { title: item.title }) });
    } else if (item.status === "failed") {
      pushToast({ id: `dl-${item.id}`, kind: "error", title: t("downloads.toastFailedTitle", { title: item.title }), body: item.error ? localizeBackendText(item.error) : undefined });
    }
  }
}

export async function loadDownloads(): Promise<void> {
  const [snapshot, sources] = await Promise.all([api.listDownloads(), api.listDownloadSources()]);
  receive(snapshot);
  downloadSources.value = sources;
}

/** Follows the queue while the launcher is open. Returns the unsubscribe. */
export function startDownloads(): () => void {
  let stop: (() => void) | null = null;
  let disposed = false;
  void api.subscribeEvent<DownloadsSnapshot>("downloads-changed", receive).then((off) => {
    if (disposed) off();
    else stop = off;
  });
  void loadDownloads().catch(() => {});
  return () => {
    disposed = true;
    stop?.();
  };
}

export function formatBytes(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = Math.max(0, bytes);
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${formatNumber(value, { maximumFractionDigits: unit < 2 || value >= 100 ? 0 : 1 })} ${units[unit]}`;
}

export function downloadPercent(item: DownloadItem): number | null {
  if (item.status === "completed") return 100;
  if (item.status === "extracting") return item.extractPercent;
  if (item.status === "choosing") return null;
  if (!item.totalBytes) return null;
  // 100% is only for what ended.
  return Math.min(99, Math.floor((item.doneBytes / item.totalBytes) * 100));
}

function timeLeft(item: DownloadItem): string | null {
  if (!item.totalBytes || item.speed <= 0) return null;
  const minutes = Math.ceil((item.totalBytes - item.doneBytes) / item.speed / 60);
  if (minutes <= 1) return t("downloads.etaOneMin");
  if (minutes < 60) return t("downloads.etaMinutes", { count: minutes });
  const hours = Math.floor(minutes / 60);
  if (hours >= 48) return t("downloads.etaDays", { count: Math.round(hours / 24) });
  return t("downloads.etaHoursMinutes", { hours, minutes: minutes % 60 });
}

/** The line under a download's name. */
export function downloadDetail(item: DownloadItem): string {
  const size = item.totalBytes
    ? t("common.xOfY", { current: formatBytes(item.doneBytes), total: formatBytes(item.totalBytes) })
    : item.doneBytes ? formatBytes(item.doneBytes) : null;
  const parts: Array<string | null> = [];
  switch (item.status) {
    case "queued":
      parts.push(t("downloads.status.queued"), item.doneBytes ? size : null);
      break;
    case "choosing":
      parts.push(t("downloads.status.choosing", { count: item.fileCount }));
      break;
    case "downloading":
      if (item.checking && !item.speed) {
        parts.push(item.doneBytes ? t("downloads.status.checkingExisting") : t("downloads.status.findingPeers"));
        break;
      }
      parts.push(size ?? t("downloads.status.connecting"), item.speed ? `${formatBytes(item.speed)}/s` : null, timeLeft(item));
      if (item.kind === "torrent") parts.push(t("downloads.status.peers", { count: item.peers }));
      break;
    case "paused":
      parts.push(t("downloads.status.paused"), size);
      break;
    case "failed":
      parts.push(item.error ? localizeBackendText(item.error) : t("downloads.status.stopped"));
      break;
    case "extracting":
      parts.push(
        item.extractPercent
          ? t("downloads.status.extractingPct", { pct: item.extractPercent })
          : t("downloads.status.extracting"),
      );
      break;
    case "completed":
      parts.push(item.libraryGameId ? t("downloads.status.inLibrary") : t("downloads.status.completed"), item.totalBytes ? formatBytes(item.totalBytes) : null);
  }
  if (item.pickedCount < item.fileCount && item.status !== "choosing") {
    parts.push(t("downloads.pickedFiles", { picked: item.pickedCount, total: item.fileCount }));
  }
  parts.push(item.sourceName);
  return parts.filter(Boolean).join(" · ");
}
