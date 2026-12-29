import { useState } from "preact/hooks";
import { Link, Plus, RefreshCw, Trash2 } from "lucide-preact";
import * as api from "../../api/tauri";
import { formatDate, formatNumber, localizeBackendText, localizeError, t } from "../../i18n";
import { downloadSources } from "../../state/downloads";
import type { DownloadSource } from "../../types";
import { ActionRow, FormSection } from "../../ui/form";
import { askText } from "../../ui/keyboard";
import { openMenu } from "../../ui/MenuSheet";
import { pushToast } from "../../ui/toast";
import { askConfirm } from "../system/ConfirmDialog";

export async function addSource(): Promise<void> {
  const url = (await askText({ title: t("downloads.sourceUrlTitle"), placeholder: t("downloads.sourceUrlPlaceholder"), maxLength: 2048, submitLabel: t("common.add") }))?.trim();
  if (!url) return;
  pushToast({ id: "dl-source", kind: "info", title: t("downloads.readingSource") });
  try {
    const added = await api.addDownloadSource(url);
    downloadSources.value = await api.listDownloadSources();
    pushToast({ id: "dl-source", kind: "success", title: added.name, body: t("downloads.availableDownloads", { count: formatNumber(added.count) }) });
  } catch (err) {
    if (!api.isTauriRuntime()) {
      pushToast({
        id: "dl-source",
        kind: "error",
        title: t("downloads.addSourceFailed"),
        body: err instanceof Error ? localizeError(err) : t("common.desktopOnly"),
      });
    }
  }
}

/** The user's download sources: add, refresh and remove. Shown in Baixar jogos and in Ajustes. */
export function SourceList() {
  const [busy, setBusy] = useState(false);
  const refresh = async (id: string | null) => {
    setBusy(true);
    try {
      downloadSources.value = await api.refreshDownloadSources(id);
      const failed = downloadSources.peek().find((s) => s.error && (!id || s.id === id));
      pushToast(
        failed
          ? { kind: "error", title: t("downloads.sourceNotUpdated", { name: failed.name }), body: failed.error ? localizeBackendText(failed.error) : undefined }
          : { kind: "success", title: t("downloads.sourcesUpdated") },
      );
    } catch {
      // Keep the previous source list; the IPC layer already showed the error.
    } finally {
      setBusy(false);
    }
  };
  const open = (s: DownloadSource) =>
    openMenu({
      kicker: new URL(s.url).host,
      title: s.name,
      items: [
        { id: "refresh", icon: RefreshCw, label: t("common.refresh"), disabled: busy, onConfirm: () => void refresh(s.id) },
        {
          id: "remove",
          icon: Trash2,
          label: t("downloads.removeSource"),
          danger: true,
          onConfirm: () =>
            askConfirm({
              title: t("downloads.removeSourceTitle"),
              body: t("downloads.removeSourceBody", { name: s.name }),
              confirmLabel: t("common.remove"),
              onConfirm: async () => {
                try {
                  downloadSources.value = await api.removeDownloadSource(s.id);
                } catch {
                  // Keep the previous source list; the IPC layer already showed the error.
                }
              },
            }),
        },
      ],
    });
  const sources = downloadSources.value;
  return (
    <FormSection title={t("downloads.mySources")} desc={t("downloads.mySourcesDesc")}>
      <p class="t-caption dl-note">{t("downloads.sourcesDisclaimer")}</p>
      <ActionRow id="dl:add" icon={Plus} label={t("downloads.addSource")} desc={t("downloads.addSourceDesc")} onConfirm={() => void addSource()} />
      {sources.length > 0 && <ActionRow id="dl:refresh" icon={RefreshCw} label={busy ? t("playerHub.updating") : t("downloads.refreshAll")} disabled={busy} hint={t("common.refresh")} onConfirm={() => void refresh(null)} />}
      {sources.map((s) => (
        <ActionRow
          key={s.id}
          id={`dl:s:${s.id}`}
          icon={Link}
          label={s.name}
          desc={s.error ? t("downloads.sourceErrorDesc", { error: localizeBackendText(s.error) }) : t("downloads.sourceReadOn", { host: new URL(s.url).host, date: formatDate(s.updatedAt) })}
          value={formatNumber(s.count)}
          hint={t("common.options")}
          onConfirm={() => open(s)}
        />
      ))}
    </FormSection>
  );
}
