import { useEffect, useRef, useState } from "preact/hooks";
import { Cloud, CloudUpload, FolderCheck, FolderPlus, HardDriveDownload, History, Link2, Plus, RotateCcw, Trash2, TriangleAlert } from "lucide-preact";
import * as api from "../../api/tauri";
import { formatDateTime, formatTime, localizeBackendText, t, type TranslationKey } from "../../i18n";
import { focusById, useFocusable } from "../../nav/focus";
import { pushScreen, topScreen } from "../../nav/router";
import type { ScreenProps } from "../../shell/Outlet";
import { games } from "../../state/appStore";
import { formatBytes } from "../../state/downloads";
import type { CloudResult, CloudSave, SaveBackup, SaveBackupEvent, SavePreview, SavesState, SaveStats, SaveSuggestion } from "../../types";
import { Button, iconStroke } from "../../ui/controls";
import { ActionRow, FormSection, ToggleRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { askText } from "../../ui/keyboard";
import { Page } from "../../ui/Page";
import { pushToast } from "../../ui/toast";
import { askConfirm } from "../system/ConfirmDialog";

const when = (ms: number | null) => (ms ? formatDateTime(ms, { dateStyle: "short", timeStyle: "short" }) : t("common.unknownDate"));

/** Human-readable date/time for backup cards ("Hoje às 14:30", "Ontem às 21:05", or "29 de dez. de 2026, 14:30"). */
export function readableBackupDate(ms: number | null, now = Date.now()): string {
  if (!ms) return t("common.unknownDate");
  const startOfDay = (ts: number) => new Date(ts).setHours(0, 0, 0, 0);
  const diffDays = Math.round((startOfDay(now) - startOfDay(ms)) / 86_400_000);
  const clock = formatTime(ms, { hour: "2-digit", minute: "2-digit" });
  if (diffDays === 0) return t("saves.todayAt", { time: clock });
  if (diffDays === 1) return t("saves.yesterdayAt", { time: clock });
  return formatDateTime(ms, { dateStyle: "medium", timeStyle: "short" });
}

interface BackupCardEntry {
  id: string;
  focusId: string;
  createdAt: number;
  title: string;
  meta: string;
  size: string;
  tag: string;
  cloud: boolean;
  onRestore: () => void;
}

function BackupCard(p: { item: BackupCardEntry; index: number; total: number; group: string; disabled: boolean }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: p.item.focusId,
    group: p.group,
    disabled: p.disabled,
    onConfirm: p.item.onRestore,
  });
  const Icon = p.item.cloud ? CloudUpload : History;
  const depth = Math.min(p.index, 4);
  return (
    <button
      ref={ref}
      {...props}
      type="button"
      role="listitem"
      class="save-card"
      data-latest={p.index === 0 ? "" : undefined}
      style={{ "--depth": String(depth), zIndex: p.total - p.index } as preact.JSX.CSSProperties}
      data-hint-confirm={t("common.restore")}
    >
      <span class="save-card-icon" aria-hidden="true">
        <Icon strokeWidth={iconStroke()} />
      </span>
      <span class="save-card-main">
        <span class="save-card-head">
          <strong class="save-card-date">{p.item.title}</strong>
          {p.index === 0 && p.total > 1 && <span class="save-card-latest">{t("saves.latestBadge")}</span>}
        </span>
        <span class="save-card-meta">
          <span class="save-card-tag">{p.item.tag}</span>
          <span>{p.item.meta}</span>
        </span>
      </span>
      <span class="save-card-right">
        <span class="save-card-size t-num">{p.item.size}</span>
        <span class="save-card-cta">
          <RotateCcw aria-hidden="true" />
          {t("common.restore")}
        </span>
      </span>
    </button>
  );
}

function BackupDeck(p: { items: BackupCardEntry[]; group: string; disabled: boolean }) {
  if (!p.items.length) return null;
  return (
    <div class="save-deck" role="list" data-stacked={p.items.length > 1 ? "" : undefined}>
      {p.items.length > 1 && (
        <div class="save-deck-meta t-caption t-num">{t("saves.stackCount", { count: p.items.length })}</div>
      )}
      <div class="save-deck-cards">
        {p.items.map((item, i) => (
          <BackupCard key={item.id} item={item} index={i} total={p.items.length} group={p.group} disabled={p.disabled} />
        ))}
      </div>
    </div>
  );
}
const REASON_KEYS: Record<SaveBackup["reason"], TranslationKey> = {
  manual: "saves.reason.manual",
  auto: "saves.reason.auto",
  beforeRestore: "saves.reason.beforeRestore",
};
const MAX_PREVIEW_SAMPLES = 6;

const filesCount = (n: number) => t("common.filesCount", { count: n });

function isCacheOnlyStats(stats: SaveStats | null): boolean {
  if (!stats) return false;
  return stats.files === 0 && (stats.ignoredCacheFiles ?? 0) + (stats.ignoredCustomFiles ?? 0) > 0;
}

function folderDesc(f: SavesState["folders"][number]): string {
  if (f.error) return localizeBackendText(f.error);
  const s = f.stats;
  if (!s) return t("saves.noSavesYet");
  const ignoredCache = s.ignoredCacheFiles ?? 0;
  const ignoredCustom = s.ignoredCustomFiles ?? 0;
  const ignoredTotal = ignoredCache + ignoredCustom;
  if (s.files === 0 && ignoredTotal > 0) {
    const parts = [ignoredCache > 0 ? t("saves.onlyCacheFound") : t("saves.onlyIgnoredFound")];
    if (ignoredCache > 0) parts.push(t("saves.cacheIgnoredCount", { count: ignoredCache }));
    if (ignoredCustom > 0) parts.push(t("saves.customIgnoredCount", { count: ignoredCustom }));
    return parts.join(" · ");
  }
  if (!s.files) return t("saves.noSavesYet");
  const parts = [filesCount(s.files), formatBytes(s.bytes), t("saves.lastSaveAt", { when: when(s.newest) })];
  if (ignoredCache > 0) parts.push(t("saves.cacheIgnoredCount", { count: ignoredCache }));
  if (ignoredCustom > 0) parts.push(t("saves.customIgnoredCount", { count: ignoredCustom }));
  if (s.likelyProgressFiles === 0) parts.push(t("saves.noTypicalSaveFound"));
  return parts.join(" · ");
}

function suggestionDesc(s: SaveSuggestion): string {
  const parts = [t("saves.looksLikeGame"), filesCount(s.stats.files), t("saves.lastAt", { when: when(s.stats.newest) })];
  if ((s.stats.ignoredCacheFiles ?? 0) > 0) parts.push(t("saves.cacheIgnoredCount", { count: s.stats.ignoredCacheFiles ?? 0 }));
  return parts.join(" · ");
}

function formatPreviewBody(p: SavePreview): string {
  const lines = [t("saves.previewWillSave", { files: filesCount(p.files), size: formatBytes(p.bytes) })];
  const ignored: string[] = [];
  if (p.ignoredCacheFiles > 0) ignored.push(t("saves.previewCachePart", { count: p.ignoredCacheFiles }));
  if (p.ignoredCustomFiles > 0) ignored.push(t("saves.previewCustomPart", { count: p.ignoredCustomFiles }));
  if (ignored.length > 0) {
    const sizeText = p.ignoredBytes > 0 ? ` (${formatBytes(p.ignoredBytes)})` : "";
    lines.push(t("saves.previewIgnored", { items: ignored.join(" + "), size: sizeText }));
  }
  if (p.warning) lines.push(t("saves.previewWarning", { warning: localizeBackendText(p.warning) }));
  if (p.sampleFiles.length > 0) {
    const shown = p.sampleFiles.slice(0, MAX_PREVIEW_SAMPLES);
    const extra = Math.max(0, p.files - shown.length);
    // Keep bullet glued to the path so long filenames never leave an orphan "•" on its own line.
    lines.push("", t("saves.previewIncluded"), ...shown.map((file) => `•\u00A0${file}`));
    if (extra > 0) lines.push(t("saves.previewMoreFiles", { files: filesCount(extra) }));
  }
  return lines.join("\n");
}

function tellCloud(title: string, cloud: CloudResult) {
  if (cloud.state === "failed") {
    pushToast({
      kind: "error",
      title: t("saves.driveUploadFailedTitle"),
      body: t("saves.driveUploadFailedBody", { title, error: localizeBackendText(cloud.error) }),
    });
  }
}

/** Notices of the backups made by themselves when a game closes. */
export function startSaveBackupNotices(): () => void {
  let stop: (() => void) | null = null;
  let disposed = false;
  void api
    .subscribeEvent<SaveBackupEvent>("save-backup", (e) => {
      if (e.error) {
        pushToast({ kind: "error", title: t("saves.autoBackupFailedTitle"), body: `${e.title} · ${localizeBackendText(e.error)}` });
      } else if (e.changed && e.cloud.state !== "failed") {
        pushToast({
          kind: "success",
          title: t("saves.autoBackupSavedTitle"),
          body: `${e.title}${e.cloud.state === "sent" ? t("saves.alsoOnDrive") : ""}`,
        });
      }
      tellCloud(e.title, e.cloud);
    })
    .then((off) => {
      if (disposed) off();
      else stop = off;
    });
  return () => {
    disposed = true;
    stop?.();
  };
}

/** The saves of one game: folders, backups on this PC and in Google Drive, restore. */
export function GameSavesScreen({ entry }: ScreenProps) {
  const id = String(entry.params.gameId ?? "");
  const game = games.value.find((g) => g.id === id);
  const [saves, setSaves] = useState<SavesState | null>(null);
  const [suggestions, setSuggestions] = useState<SaveSuggestion[] | null>(null);
  const [cloud, setCloud] = useState<CloudSave[] | "error" | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState("");
  const busyRef = useRef(false);
  const bodyRef = useRef<HTMLDivElement>(null);
  const savesRef = useRef<SavesState | null>(null);
  savesRef.current = saves;
  const active = topScreen.value.key === entry.key;
  useHints([]);

  const load = async () => {
    const next = await api.savesState(id);
    savesRef.current = next;
    setSaves(next);
  };
  const loadCloud = () => {
    setCloud(null);
    api.cloudSaves(id).then(setCloud, () => {
      setCloud("error");
      // If Google returned invalid_grant, the backend cleared the token: refresh driveConnected.
      void load().catch(() => {});
    });
  };
  useEffect(() => {
    if (active && !busyRef.current) void load().catch(() => {});
  }, [active, id]);
  useEffect(() => {
    let alive = true;
    void api.saveSuggestions(id).then((list) => alive && setSuggestions(list));
    return () => {
      alive = false;
    };
  }, [id]);
  const connected = saves?.driveConnected ?? false;
  useEffect(() => {
    if (connected) loadCloud();
  }, [connected, id]);

  const work = async (text: string, run: () => Promise<void>) => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(text);
    try {
      await run();
    } catch {
      // The reason is already on screen.
    } finally {
      await load().catch(() => {});
      busyRef.current = false;
      setBusy("");
    }
  };
  const folders = saves?.folders.map((f) => f.path) ?? [];
  const exclusions = saves?.exclusions ?? [];
  const setFolders = (next: string[], auto = saves?.auto || !folders.length, focusTarget?: string) =>
    work(t("saves.checkingFolder"), async () => {
      setNotice(null);
      await api.setSaveFolders(id, next, auto);
    }).then(() => {
      if (!focusTarget) return;
      window.requestAnimationFrame(() => {
        if (!focusById(focusTarget, { silent: true })) {
          focusById("gs:now", { silent: true });
        }
      });
    });

  const updateExclusions = (next: string[]) =>
    work(t("saves.updatingExclusions"), async () => {
      setNotice(null);
      await api.setSaveExclusions(id, next);
    });

  const addExclusion = async () => {
    if (busyRef.current || savesRef.current === null) return;
    const raw = await askText({
      title: t("saves.addExclusionTitle"),
      placeholder: t("saves.addExclusionPlaceholder"),
      maxLength: 240,
      submitLabel: t("common.add"),
    });
    if (raw === null) return;
    const additions = raw
      .split(/[,\n;]+/)
      .map((item) => item.trim())
      .filter(Boolean);
    if (!additions.length) return;
    const current = savesRef.current?.exclusions ?? [];
    const seen = new Set(current.map((item) => item.toLowerCase()));
    const merged = [...current];
    for (const item of additions) {
      if (!seen.has(item.toLowerCase())) {
        seen.add(item.toLowerCase());
        merged.push(item);
      }
    }
    if (merged.length === current.length) {
      pushToast({ kind: "info", title: t("saves.exclusionExists") });
      return;
    }
    await updateExclusions(merged);
  };

  const runBackup = () =>
    work(t("saves.savingNow"), async () => {
      const r = await api.backupSaves(id);
      if (r.cloud.state === "sent") loadCloud();
      if (r.cloud.state !== "failed") {
        pushToast({
          kind: "success",
          title: r.changed ? t("saves.savedTitle") : t("saves.unchangedTitle"),
          body: r.cloud.state === "sent" ? t("saves.alsoInDriveBody") : game?.title,
        });
      }
      tellCloud(game?.title ?? "", r.cloud);
    });

  const backup = async () => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(t("saves.analyzingFiles"));
    let preview: SavePreview | null = null;
    try {
      preview = await api.previewSaves(id);
    } catch {
      // The reason is already on screen.
    } finally {
      busyRef.current = false;
      setBusy("");
    }
    if (!preview) return;
    if (preview.files === 0) {
      const ignoredParts: string[] = [];
      if (preview.ignoredCacheFiles > 0) {
        ignoredParts.push(t("saves.cacheIgnoredFiles", { files: filesCount(preview.ignoredCacheFiles) }));
      }
      if (preview.ignoredCustomFiles > 0) {
        ignoredParts.push(t("saves.customIgnoredFiles", { files: filesCount(preview.ignoredCustomFiles) }));
      }
      const countsLine = ignoredParts.length
        ? t("saves.zeroProgressSummary", { ignored: ignoredParts.join(" · ") })
        : t("saves.zeroProgressFound");
      const warnText = preview.warning ? localizeBackendText(preview.warning) : t("saves.defaultNoProgressWarning");
      const message = `${warnText} ${countsLine}`;
      setNotice(message);
      if (bodyRef.current) bodyRef.current.scrollTop = 0;
      window.requestAnimationFrame(() => focusById("gs:now", { silent: true }));
      pushToast({
        kind: "error",
        title: preview.onlyCache ? t("saves.folderOnlyCacheTitle") : t("saves.noSaveFoundTitle"),
        body: message,
      });
      return;
    }
    setNotice(null);
    askConfirm({
      title: t("saves.confirmBackupTitle"),
      body: formatPreviewBody(preview),
      confirmLabel: t("saves.confirmBackupBtn"),
      onConfirm: () => void runBackup(),
    });
  };

  const restore = (backupId: string, fromCloud: boolean, overwriteNewer = false): Promise<void> =>
    work(fromCloud ? t("saves.downloadingAndRestoring") : t("saves.restoring"), async () => {
      const r = await api.restoreSaves(id, backupId, fromCloud, overwriteNewer);
      if (r.state === "done") pushToast({ kind: "success", title: t("saves.restoredTitle"), body: t("saves.restoredBody") });
      if (r.state === "same") pushToast({ kind: "info", title: t("saves.sameAsBackup") });
      if (r.state === "newer") {
        askConfirm({
          title: t("saves.newerTitle"),
          body: t("saves.newerBody", { current: when(r.current), backup: when(r.backup) }),
          confirmLabel: t("saves.revertToBackup"),
          onConfirm: () => restore(backupId, fromCloud, true),
        });
      }
      if (r.state === "needsFolder") {
        askConfirm({
          title: t("saves.needsFolderTitle"),
          body: t("saves.needsFolderBody", { folders: r.folders.join("\n") }),
          confirmLabel: t("saves.useThisFolder"),
          onConfirm: () =>
            work(t("saves.restoring"), async () => {
              await api.setSaveFolders(id, r.folders, true);
              const next = await api.restoreSaves(id, backupId, fromCloud, false);
              if (next.state === "done") pushToast({ kind: "success", title: t("saves.restoredTitle"), body: t("saves.restoredBody") });
              if (next.state === "same") pushToast({ kind: "info", title: t("saves.sameAsBackup") });
              if (next.state === "newer") {
                askConfirm({
                  title: t("saves.newerTitle"),
                  body: t("saves.newerBody", { current: when(next.current), backup: when(next.backup) }),
                  confirmLabel: t("saves.revertToBackup"),
                  onConfirm: () => restore(backupId, fromCloud, true),
                });
              }
            }),
        });
      }
    });
  const askRestore = (b: { id: string; createdAt: number; pc: string }, fromCloud: boolean) =>
    askConfirm({
      title: t("saves.askRestoreTitle"),
      body: t("saves.askRestoreBody", { when: when(b.createdAt), pc: b.pc || t("common.otherPc") }),
      confirmLabel: t("common.restore"),
      onConfirm: () => void restore(b.id, fromCloud),
    });

  const chosen = new Set(folders.map((f) => f.toLowerCase()));
  const fresh = (suggestions ?? []).filter((s) => !chosen.has(s.path.toLowerCase()));
  if (!game) return <Page title={t("common.gameNotFound")}>{null}</Page>;
  return (
    <Page class="cat-page" bodyRef={bodyRef} kicker={t("saves.title")} title={game.title} aside={busy ? <span role="status">{busy}</span> : undefined}>
      <div class="hero-actions">
        <Button id="gs:now" icon={HardDriveDownload} variant="primary" autoFocus label={t("saves.backupNow")} disabled={!folders.length || busy !== ""} onConfirm={() => void backup()} />
      </div>
      {notice && (
        <div
          role="alert"
          class="form-row danger"
          style={{ cursor: "default", borderColor: "var(--danger, var(--fv2-danger, #ff5a63))", marginBottom: "1.25rem" }}
        >
          <TriangleAlert strokeWidth={iconStroke()} />
          <span class="form-text">
            <span class="form-label">{t("saves.backupNotCreated")}</span>
            <span class="form-desc">{notice}</span>
          </span>
        </div>
      )}
      <FormSection title={t("saves.folderSection")} desc={game.provider === "emulator" ? t("saves.folderDescEmulator") : t("saves.folderDescPc")}>
        {saves?.folders.map((f) => {
          const cacheOnly = isCacheOnlyStats(f.stats);
          return (
            <ActionRow
              key={f.path}
              id={`gs:f:${f.path}`}
              icon={cacheOnly ? TriangleAlert : FolderCheck}
              label={f.path}
              desc={folderDesc(f)}
              hint={t("saves.removeFolderHint")}
              danger={cacheOnly}
              disabled={busy !== ""}
              onConfirm={() =>
                askConfirm({
                  title: t("saves.removeFolderTitle"),
                  body: t("saves.removeFolderBody", { path: f.path }),
                  confirmLabel: t("saves.removeFolderHint"),
                  onConfirm: () => void setFolders(folders.filter((p) => p !== f.path), saves.auto),
                })
              }
            />
          );
        })}
        {fresh.map((s) => (
          <ActionRow key={s.path} id={`gs:s:${s.path}`} icon={FolderPlus} label={s.path} desc={suggestionDesc(s)} hint={t("saves.useHint")} disabled={busy !== ""} onConfirm={() => void setFolders([...folders, s.path], saves?.auto || !folders.length, `gs:f:${s.path}`)} />
        ))}
        {suggestions === null && <p class="t-body" role="status">{t("saves.searchingFolders")}</p>}
        <ActionRow id="gs:pick" icon={FolderPlus} label={t("saves.pickOtherFolder")} hint={t("common.choose")} disabled={busy !== ""} onConfirm={() => void api.pickFolder().then((path) => { if (path) void setFolders([...folders, path], saves?.auto || !folders.length, `gs:f:${path}`); })} />
        <ToggleRow id="gs:auto" label={t("saves.autoBackupToggle")} desc={t("saves.autoBackupDesc")} value={saves?.auto ?? false} disabled={!folders.length || busy !== ""} onChange={(on) => void setFolders(folders, on)} />
      </FormSection>
      <FormSection
        title={t("saves.exclusionsSection")}
        desc={t("saves.exclusionsDesc")}
      >
        {saves && !exclusions.length && <p class="t-body">{t("saves.noExclusions")}</p>}
        {exclusions.map((pattern) => (
          <ActionRow
            key={pattern}
            id={`gs:ex:${pattern}`}
            icon={Trash2}
            label={pattern}
            desc={t("saves.exclusionDesc")}
            hint={t("common.remove")}
            danger
            disabled={busy !== ""}
            onConfirm={() =>
              askConfirm({
                title: t("saves.removeExclusionTitle"),
                body: t("saves.removeExclusionBody", { pattern }),
                confirmLabel: t("common.remove"),
                onConfirm: () => void updateExclusions(exclusions.filter((item) => item !== pattern)),
              })
            }
          />
        ))}
        <ActionRow
          id="gs:ex:add"
          icon={Plus}
          label={t("saves.addExclusionTitle")}
          desc={t("saves.exclusionsHintExample")}
          hint={t("common.add")}
          disabled={busy !== "" || saves === null}
          onConfirm={() => void addExclusion()}
        />
      </FormSection>
      <FormSection title={t("common.thisPc")} desc={t("saves.localSectionDesc")}>
        {saves && !saves.backups.length && <p class="t-body">{t("saves.noLocalBackups")}</p>}
        {saves && saves.backups.length > 0 && (
          <BackupDeck
            group="saves-local"
            disabled={busy !== ""}
            items={[...saves.backups]
              .sort((a, b) => b.createdAt - a.createdAt)
              .map((b) => ({
                id: b.id,
                focusId: `gs:b:${b.id}`,
                createdAt: b.createdAt,
                title: readableBackupDate(b.createdAt),
                tag: t(REASON_KEYS[b.reason]),
                meta: [filesCount(b.stats.files), b.pc ? t("saves.pcLabel", { pc: b.pc }) : null].filter(Boolean).join(" · "),
                size: formatBytes(b.stats.bytes),
                cloud: false,
                onRestore: () => askRestore(b, false),
              }))}
          />
        )}
      </FormSection>
      <FormSection title={t("saves.driveSection")} desc={connected ? t("saves.driveSectionDesc") : undefined}>
        {saves && !connected && <ActionRow id="gs:connect" icon={Link2} label={t("saves.connectDrive")} desc={t("saves.connectDriveDesc")} disabled={busy !== ""} onConfirm={() => pushScreen("settings", { section: "contas" })} />}
        {connected && cloud === null && <p class="t-body" role="status">{t("saves.loadingDrive")}</p>}
        {connected && cloud === "error" && <ActionRow id="gs:retry" icon={Cloud} label={t("saves.driveLoadError")} hint={t("common.retry")} disabled={busy !== ""} onConfirm={loadCloud} />}
        {connected && Array.isArray(cloud) && !cloud.length && <p class="t-body">{t("saves.noDriveBackups")}</p>}
        {connected && Array.isArray(cloud) && cloud.length > 0 && (
          <BackupDeck
            group="saves-cloud"
            disabled={busy !== ""}
            items={[...cloud]
              .sort((a, b) => b.createdAt - a.createdAt)
              .map((b) => ({
                id: b.id,
                focusId: `gs:c:${b.id}`,
                createdAt: b.createdAt,
                title: readableBackupDate(b.createdAt),
                tag: b.pc || t("common.otherPc"),
                meta: t("saves.progressUpdatedAt", { when: readableBackupDate(b.newest) }),
                size: formatBytes(b.size),
                cloud: true,
                onRestore: () => askRestore(b, true),
              }))}
          />
        )}
      </FormSection>
    </Page>
  );
}
