import { Globe, Link2, ListChecks, Magnet } from "lucide-preact";
import * as api from "../../api/tauri";
import { downloads } from "../../state/downloads";
import type { DownloadMirror, DownloadOption } from "../../types";
import { openMenu } from "../../ui/MenuSheet";
import { pushToast } from "../../ui/toast";
import { askConfirm } from "../system/ConfirmDialog";

export const mirrorIcon = (kind: DownloadMirror["kind"]) => (kind === "torrent" ? Magnet : kind === "page" ? Globe : Link2);

export function mirrorLabel(m: DownloadMirror): string {
  const parts = m.parts > 1 ? ` (${m.parts} partes)` : "";
  return m.kind === "page" ? `${m.label}${parts} · no navegador` : `${m.label}${parts}`;
}

export function uploadedLabel(timestamp: number): string | null {
  return timestamp > 0 ? new Date(timestamp).toLocaleDateString("pt-BR", { timeZone: "UTC" }) : null;
}

/** Errors already became a toast in the IPC layer. */
export const quietly = (work: Promise<unknown>): void => void work.catch(() => {});

export function openInBrowser(url: string, title: string): void {
  askConfirm({
    title: "Abrir no navegador?",
    body: `${title}\nEste link é uma página de outro site. O download é feito por lá, fora do launcher.\n${url}`,
    confirmLabel: "Abrir",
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
    title: askFiles ? "Abrir este torrent?" : "Baixar este jogo?",
    body: [option.title, `Tamanho: ${option.fileSize || "não informado"}`, `Fonte: ${option.sourceName} · ${mirrorLabel(mirror)}`, `Pasta: ${downloads.peek().folder}`, askFiles ? "Você escolhe os arquivos assim que a lista chegar. Nada é baixado antes." : ""].filter(Boolean).join("\n"),
    confirmLabel: askFiles ? "Abrir" : "Baixar",
    onConfirm: async () => {
      try {
        await api.startDownload(option, index, gameId, askFiles);
      } catch {
        return;
      }
      pushToast({ kind: "info", title: "Download na fila", body: "Acompanhe em Menu rápido › Downloads." });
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
      const all = { id: `m${i}`, icon: mirrorIcon(m.kind), label: m.kind === "torrent" ? `${mirrorLabel(m)} · tudo` : mirrorLabel(m), onConfirm: () => confirmDownload(option, i, gameId) };
      return m.kind === "torrent" ? [all, { id: `f${i}`, icon: ListChecks, label: "Torrent · escolher os arquivos", onConfirm: () => confirmDownload(option, i, gameId, true) }] : [all];
    }),
  });
}
