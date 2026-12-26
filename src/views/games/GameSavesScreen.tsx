import { useEffect, useRef, useState } from "preact/hooks";
import { Cloud, CloudUpload, FolderCheck, FolderPlus, HardDriveDownload, History, Link2, Plus, Trash2, TriangleAlert } from "lucide-preact";
import * as api from "../../api/tauri";
import { focusById } from "../../nav/focus";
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

const when = (ms: number | null) => (ms ? new Date(ms).toLocaleString("pt-BR", { dateStyle: "short", timeStyle: "short" }) : "data desconhecida");
const REASON: Record<SaveBackup["reason"], string> = { manual: "Feito por você", auto: "Depois de jogar", beforeRestore: "Antes de restaurar" };
const MAX_PREVIEW_SAMPLES = 6;

const countWord = (n: number, singular: string, plural: string) => `${n} ${n === 1 ? singular : plural}`;

function isCacheOnlyStats(stats: SaveStats | null): boolean {
  if (!stats) return false;
  return stats.files === 0 && (stats.ignoredCacheFiles ?? 0) + (stats.ignoredCustomFiles ?? 0) > 0;
}

function folderDesc(f: SavesState["folders"][number]): string {
  if (f.error) return f.error;
  const s = f.stats;
  if (!s) return "Ainda sem nenhum save";
  const ignoredCache = s.ignoredCacheFiles ?? 0;
  const ignoredCustom = s.ignoredCustomFiles ?? 0;
  const ignoredTotal = ignoredCache + ignoredCustom;
  if (s.files === 0 && ignoredTotal > 0) {
    const parts = [ignoredCache > 0 ? "Só contém cache — nenhum progresso encontrado" : "Só contém arquivos ignorados — nenhum progresso encontrado"];
    if (ignoredCache > 0) parts.push(`${ignoredCache} de cache ignorados`);
    if (ignoredCustom > 0) parts.push(`${ignoredCustom} por exclusão ignorados`);
    return parts.join(" · ");
  }
  if (!s.files) return "Ainda sem nenhum save";
  const parts = [countWord(s.files, "arquivo", "arquivos"), formatBytes(s.bytes), `último save em ${when(s.newest)}`];
  if (ignoredCache > 0) parts.push(`${ignoredCache} de cache ignorados`);
  if (ignoredCustom > 0) parts.push(`${ignoredCustom} por exclusão ignorados`);
  if (s.likelyProgressFiles === 0) parts.push("nenhum arquivo típico de save identificado");
  return parts.join(" · ");
}

function suggestionDesc(s: SaveSuggestion): string {
  const parts = ["Parece ser deste jogo", countWord(s.stats.files, "arquivo", "arquivos"), `último em ${when(s.stats.newest)}`];
  if ((s.stats.ignoredCacheFiles ?? 0) > 0) parts.push(`${s.stats.ignoredCacheFiles} de cache ignorados`);
  return parts.join(" · ");
}

function formatPreviewBody(p: SavePreview): string {
  const lines = [`Serão guardados ${countWord(p.files, "arquivo", "arquivos")} (${formatBytes(p.bytes)}).`];
  const ignored: string[] = [];
  if (p.ignoredCacheFiles > 0) ignored.push(`${p.ignoredCacheFiles} de cache`);
  if (p.ignoredCustomFiles > 0) ignored.push(`${p.ignoredCustomFiles} por exclusão personalizada`);
  if (ignored.length > 0) {
    const sizeText = p.ignoredBytes > 0 ? ` (${formatBytes(p.ignoredBytes)})` : "";
    lines.push(`Ignorados: ${ignored.join(" e ")}${sizeText}.`);
  }
  if (p.warning) lines.push(`Atenção: ${p.warning}`);
  if (p.sampleFiles.length > 0) {
    const shown = p.sampleFiles.slice(0, MAX_PREVIEW_SAMPLES);
    const extra = Math.max(0, p.files - shown.length);
    // Keep bullet glued to the path so long filenames never leave an orphan "•" on its own line.
    lines.push("", "Arquivos incluídos:", ...shown.map((file) => `•\u00A0${file}`));
    if (extra > 0) lines.push(`… e mais ${countWord(extra, "arquivo", "arquivos")}`);
  }
  return lines.join("\n");
}

function tellCloud(title: string, cloud: CloudResult) {
  if (cloud.state === "failed") pushToast({ kind: "error", title: "O save não foi para o Google Drive", body: `${title} · ${cloud.error} O backup deste PC está guardado.` });
}

/** Notices of the backups made by themselves when a game closes. */
export function startSaveBackupNotices(): () => void {
  let stop: (() => void) | null = null;
  let disposed = false;
  void api
    .subscribeEvent<SaveBackupEvent>("save-backup", (e) => {
      if (e.error) pushToast({ kind: "error", title: "Backup do save não feito", body: `${e.title} · ${e.error}` });
      else if (e.changed && e.cloud.state !== "failed") {
        pushToast({ kind: "success", title: "Save guardado", body: `${e.title}${e.cloud.state === "sent" ? " · também no Google Drive" : ""}` });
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
    work("Conferindo a pasta…", async () => {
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
    work("Atualizando exclusões…", async () => {
      setNotice(null);
      await api.setSaveExclusions(id, next);
    });

  const addExclusion = async () => {
    if (busyRef.current || savesRef.current === null) return;
    const raw = await askText({
      title: "Adicionar exclusão",
      placeholder: "*.bak, screenshots, pasta/temp",
      maxLength: 240,
      submitLabel: "Adicionar",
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
      pushToast({ kind: "info", title: "Exclusão já cadastrada" });
      return;
    }
    await updateExclusions(merged);
  };

  const runBackup = () =>
    work("Guardando os saves…", async () => {
      const r = await api.backupSaves(id);
      if (r.cloud.state === "sent") loadCloud();
      if (r.cloud.state !== "failed") {
        pushToast({ kind: "success", title: r.changed ? "Saves guardados" : "Nada mudou desde o último backup", body: r.cloud.state === "sent" ? "Também estão no Google Drive." : game?.title });
      }
      tellCloud(game?.title ?? "", r.cloud);
    });

  const backup = async () => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy("Analisando arquivos…");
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
        ignoredParts.push(`${countWord(preview.ignoredCacheFiles, "arquivo", "arquivos")} de cache ignorados`);
      }
      if (preview.ignoredCustomFiles > 0) {
        ignoredParts.push(`${countWord(preview.ignoredCustomFiles, "arquivo", "arquivos")} por exclusão personalizada ignorados`);
      }
      const countsLine = ignoredParts.length
        ? `${ignoredParts.join(" · ")} · 0 arquivos de progresso.`
        : "0 arquivos de progresso encontrados.";
      const message = `${preview.warning ?? "Nenhum arquivo de progresso foi encontrado nas pastas escolhidas."} ${countsLine}`;
      setNotice(message);
      if (bodyRef.current) bodyRef.current.scrollTop = 0;
      window.requestAnimationFrame(() => focusById("gs:now", { silent: true }));
      pushToast({
        kind: "error",
        title: preview.onlyCache ? "Pasta só contém cache" : "Nenhum save encontrado",
        body: message,
      });
      return;
    }
    setNotice(null);
    askConfirm({
      title: "Confirmar backup dos saves?",
      body: formatPreviewBody(preview),
      confirmLabel: "Confirmar backup",
      onConfirm: () => void runBackup(),
    });
  };

  const restore = (backupId: string, fromCloud: boolean, overwriteNewer = false): Promise<void> =>
    work(fromCloud ? "Baixando e restaurando…" : "Restaurando…", async () => {
      const r = await api.restoreSaves(id, backupId, fromCloud, overwriteNewer);
      if (r.state === "done") pushToast({ kind: "success", title: "Saves restaurados", body: "Os que estavam aqui foram guardados antes." });
      if (r.state === "same") pushToast({ kind: "info", title: "Os saves já são iguais aos deste backup" });
      if (r.state === "newer") {
        askConfirm({
          title: "Os saves deste PC são mais novos",
          body: `Neste PC: ${when(r.current)}\nNo backup: ${when(r.backup)}\n\nSe continuar, o jogo volta para o ponto do backup. Os saves atuais são guardados antes, em “Neste PC”.`,
          confirmLabel: "Voltar ao backup",
          onConfirm: () => restore(backupId, fromCloud, true),
        });
      }
      if (r.state === "needsFolder") {
        askConfirm({
          title: "Restaurar nesta pasta?",
          body: `${r.folders.join("\n")}\n\nÉ onde este jogo guarda os saves, segundo o backup.`,
          confirmLabel: "Usar esta pasta",
          onConfirm: () =>
            work("Restaurando…", async () => {
              await api.setSaveFolders(id, r.folders, true);
              const next = await api.restoreSaves(id, backupId, fromCloud, false);
              if (next.state === "done") pushToast({ kind: "success", title: "Saves restaurados", body: "Os que estavam aqui foram guardados antes." });
              if (next.state === "same") pushToast({ kind: "info", title: "Os saves já são iguais aos deste backup" });
              if (next.state === "newer") {
                askConfirm({
                  title: "Os saves deste PC são mais novos",
                  body: `Neste PC: ${when(next.current)}\nNo backup: ${when(next.backup)}\n\nSe continuar, o jogo volta para o ponto do backup. Os saves atuais são guardados antes, em “Neste PC”.`,
                  confirmLabel: "Voltar ao backup",
                  onConfirm: () => restore(backupId, fromCloud, true),
                });
              }
            }),
        });
      }
    });
  const askRestore = (b: { id: string; createdAt: number; pc: string }, fromCloud: boolean) =>
    askConfirm({
      title: "Restaurar estes saves?",
      body: `Backup de ${when(b.createdAt)}, feito em ${b.pc || "outro PC"}.\nOs saves que estão aqui são guardados antes.`,
      confirmLabel: "Restaurar",
      onConfirm: () => void restore(b.id, fromCloud),
    });

  const chosen = new Set(folders.map((f) => f.toLowerCase()));
  const fresh = (suggestions ?? []).filter((s) => !chosen.has(s.path.toLowerCase()));
  if (!game) return <Page title="Jogo não encontrado">{null}</Page>;
  return (
    <Page class="cat-page" bodyRef={bodyRef} kicker="Backup dos saves" title={game.title} aside={busy ? <span role="status">{busy}</span> : undefined}>
      <div class="hero-actions">
        <Button id="gs:now" icon={HardDriveDownload} variant="primary" autoFocus label="Guardar agora" disabled={!folders.length || busy !== ""} onConfirm={() => void backup()} />
      </div>
      {notice && (
        <div
          role="alert"
          class="form-row danger"
          style={{ cursor: "default", borderColor: "var(--danger, var(--fv2-danger, #ff5a63))", marginBottom: "1.25rem" }}
        >
          <TriangleAlert strokeWidth={iconStroke()} />
          <span class="form-text">
            <span class="form-label">Backup não criado</span>
            <span class="form-desc">{notice}</span>
          </span>
        </div>
      )}
      <FormSection title="Pasta dos saves" desc={game.provider === "emulator" ? "Os saves são do emulador. Escolha a pasta em que ele guarda os deste jogo." : "Só entram no backup as pastas que você escolher."}>
        {saves?.folders.map((f) => {
          const cacheOnly = isCacheOnlyStats(f.stats);
          return (
            <ActionRow
              key={f.path}
              id={`gs:f:${f.path}`}
              icon={cacheOnly ? TriangleAlert : FolderCheck}
              label={f.path}
              desc={folderDesc(f)}
              hint="Tirar"
              danger={cacheOnly}
              disabled={busy !== ""}
              onConfirm={() =>
                askConfirm({
                  title: "Tirar esta pasta do backup?",
                  body: `${f.path}\nNada é apagado. Os backups já feitos continuam.`,
                  confirmLabel: "Tirar",
                  onConfirm: () => void setFolders(folders.filter((p) => p !== f.path), saves.auto),
                })
              }
            />
          );
        })}
        {fresh.map((s) => (
          <ActionRow key={s.path} id={`gs:s:${s.path}`} icon={FolderPlus} label={s.path} desc={suggestionDesc(s)} hint="Usar" disabled={busy !== ""} onConfirm={() => void setFolders([...folders, s.path], saves?.auto || !folders.length, `gs:f:${s.path}`)} />
        ))}
        {suggestions === null && <p class="t-body" role="status">Procurando onde este jogo guarda os saves…</p>}
        <ActionRow id="gs:pick" icon={FolderPlus} label="Escolher outra pasta" hint="Escolher" disabled={busy !== ""} onConfirm={() => void api.pickFolder().then((path) => { if (path) void setFolders([...folders, path], saves?.auto || !folders.length, `gs:f:${path}`); })} />
        <ToggleRow id="gs:auto" label="Guardar sozinho quando o jogo fechar" desc="Só faz um backup novo se algum save mudou." value={saves?.auto ?? false} disabled={!folders.length || busy !== ""} onChange={(on) => void setFolders(folders, on)} />
      </FormSection>
      <FormSection
        title="Exclusões personalizadas"
        desc="Pastas e arquivos de cache, logs e temporários já são ignorados automaticamente. Adicione aqui outros padrões para ignorar neste jogo."
      >
        {saves && !exclusions.length && <p class="t-body">Nenhuma exclusão personalizada.</p>}
        {exclusions.map((pattern) => (
          <ActionRow
            key={pattern}
            id={`gs:ex:${pattern}`}
            icon={Trash2}
            label={pattern}
            desc="Ignorado automaticamente nos backups deste jogo"
            hint="Remover"
            danger
            disabled={busy !== ""}
            onConfirm={() =>
              askConfirm({
                title: "Remover esta exclusão?",
                body: `${pattern}\nArquivos que combinarem com este padrão voltarão a entrar no backup.`,
                confirmLabel: "Remover",
                onConfirm: () => void updateExclusions(exclusions.filter((item) => item !== pattern)),
              })
            }
          />
        ))}
        <ActionRow
          id="gs:ex:add"
          icon={Plus}
          label="Adicionar exclusão"
          desc="Ex.: *.bak, screenshots, pasta/temp"
          hint="Adicionar"
          disabled={busy !== "" || saves === null}
          onConfirm={() => void addExclusion()}
        />
      </FormSection>
      <FormSection title="Neste PC" desc="Ficam os 5 últimos, e mais 2 feitos antes de restaurar.">
        {saves && !saves.backups.length && <p class="t-body">Nenhum backup ainda.</p>}
        {saves?.backups.map((b) => (
          <ActionRow key={b.id} id={`gs:b:${b.id}`} icon={History} label={when(b.createdAt)} desc={`${REASON[b.reason]} · ${b.stats.files} arquivos`} value={formatBytes(b.stats.bytes)} hint="Restaurar" disabled={busy !== ""} onConfirm={() => askRestore(b, false)} />
        ))}
      </FormSection>
      <FormSection title="No Google Drive" desc={connected ? "De todos os seus PCs. Ficam os 5 últimos de cada um." : undefined}>
        {saves && !connected && <ActionRow id="gs:connect" icon={Link2} label="Conectar o Google Drive" desc="Para ter os saves em outro PC ou depois de formatar." disabled={busy !== ""} onConfirm={() => pushScreen("settings", { section: "contas" })} />}
        {connected && cloud === null && <p class="t-body" role="status">Vendo o que está no Drive…</p>}
        {connected && cloud === "error" && <ActionRow id="gs:retry" icon={Cloud} label="Não deu para ver o Drive" hint="Tentar de novo" disabled={busy !== ""} onConfirm={loadCloud} />}
        {connected && Array.isArray(cloud) && !cloud.length && <p class="t-body">Nenhum backup deste jogo no Drive.</p>}
        {connected && Array.isArray(cloud) && cloud.map((b) => (
          <ActionRow key={b.id} id={`gs:c:${b.id}`} icon={CloudUpload} label={when(b.createdAt)} desc={`Feito em ${b.pc || "outro PC"} · último save em ${when(b.newest)}`} value={formatBytes(b.size)} hint="Restaurar" disabled={busy !== ""} onConfirm={() => askRestore(b, true)} />
        ))}
      </FormSection>
    </Page>
  );
}
