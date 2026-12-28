import { useEffect, useState } from "preact/hooks";
import { CheckCheck, Download } from "lucide-preact";
import * as api from "../../api/tauri";
import { t } from "../../i18n";
import { closeScreen } from "../../nav/router";
import type { ScreenProps } from "../../shell/Outlet";
import { downloads, formatBytes } from "../../state/downloads";
import type { TorrentFileChoice } from "../../types";
import { Button } from "../../ui/controls";
import { FormSection, ToggleRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { Page } from "../../ui/Page";

const PAGE = 100;

/** Which files of a torrent to download. */
export function TorrentFilesScreen({ entry }: ScreenProps) {
  const id = String(entry.params.downloadId ?? "");
  const item = downloads.value.items.find((i) => i.id === id);
  const [choice, setChoice] = useState<TorrentFileChoice | null>(null);
  const [picked, setPicked] = useState<Set<number>>(new Set());
  const [shown, setShown] = useState(PAGE);
  const [saving, setSaving] = useState(false);
  useHints([]);
  useEffect(() => {
    let alive = true;
    api.torrentFileChoice(id).then(
      (c) => {
        if (!alive) return;
        setChoice(c);
        setPicked(new Set(c.picked));
      },
      () => alive && closeScreen(entry.key),
    );
    return () => {
      alive = false;
    };
  }, [id]);
  const files = choice?.files ?? [];
  const total = files.reduce((sum, f, i) => sum + (picked.has(i) ? f.size : 0), 0);
  const toggle = (i: number, on: boolean) => {
    const next = new Set(picked);
    if (on) next.add(i);
    else next.delete(i);
    setPicked(next);
  };
  const save = async () => {
    setSaving(true);
    try {
      await api.chooseTorrentFiles(id, [...picked]);
      closeScreen(entry.key);
    } catch {
      setSaving(false);
    }
  };
  return (
    <Page class="cat-page" kicker={t("torrentFiles.kicker")} title={item?.title ?? t("torrentFiles.defaultTitle")} aside={<span class="t-num">{t("common.xOfY", { current: picked.size, total: files.length })} · {formatBytes(total)}</span>}>
      <div class="hero-actions">
        <Button id="tf:save" icon={Download} variant="primary" autoFocus label={item?.status === "paused" ? t("torrentFiles.saveChoice") : t("torrentFiles.downloadChecked")} disabled={!picked.size || saving} onConfirm={() => void save()} />
        <Button id="tf:all" icon={CheckCheck} label={picked.size === files.length ? t("torrentFiles.uncheckAll") : t("torrentFiles.checkAll")} onConfirm={() => setPicked(picked.size === files.length ? new Set() : new Set(files.keys()))} />
      </div>
      <FormSection title={t("torrentFiles.section")} desc={t("torrentFiles.sectionDesc")}>
        {!choice && <p class="t-body" role="status">{t("torrentFiles.readingList")}</p>}
        {files.slice(0, shown).map((f, i) => (
          <ToggleRow key={i} id={`tf:${i}`} label={f.path} desc={formatBytes(f.size)} value={picked.has(i)} onChange={(on) => toggle(i, on)} />
        ))}
        {files.length > shown && <Button id="tf:more" label={t("torrentFiles.showMore", { count: Math.min(PAGE, files.length - shown) })} onConfirm={() => setShown(shown + PAGE)} />}
      </FormSection>
    </Page>
  );
}
