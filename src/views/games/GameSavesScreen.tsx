import { useEffect, useRef, useState } from "preact/hooks";
import { Cloud, CloudUpload, FolderCheck, FolderPlus, HardDriveDownload, History, Link2 } from "lucide-preact";
import * as api from "../../api/tauri";
import { pushScreen, topScreen } from "../../nav/router";
import type { ScreenProps } from "../../shell/Outlet";
import { games } from "../../state/appStore";
import { formatBytes } from "../../state/downloads";
import type { CloudResult, CloudSave, SaveBackup, SaveBackupEvent, SavesState, SaveSuggestion } from "../../types";
import { Button } from "../../ui/controls";
import { ActionRow, FormSection, ToggleRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { Page } from "../../ui/Page";
import { pushToast } from "../../ui/toast";
import { askConfirm } from "../system/ConfirmDialog";

const when = (ms: number | null) => (ms ? new Date(ms).toLocaleString("pt-BR", { dateStyle: "short", timeStyle: "short" }) : "data desconhecida");
const REASON: Record<SaveBackup["reason"], string> = { manual: "Feito por você", auto: "Depois de jogar", beforeRestore: "Antes de restaurar" };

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
  const [busy, setBusy] = useState("");
  const busyRef = useRef(false);
  const active = topScreen.value.key === entry.key;
  useHints([]);

  const load = async () => setSaves(await api.savesState(id));
  const loadCloud = () => {
    setCloud(null);
    api.cloudSaves(id).then(setCloud, () => {
      setCloud("error");
      // If Google returned invalid_grant, the backend cleared the token: refresh driveConnected.
      void load().catch(() => {});
    });
  };
  useEffect(() => {
    if (active) void load().catch(() => {});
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
  const setFolders = (next: string[], auto = saves?.auto || !folders.length) => work("Conferindo a pasta…", () => api.setSaveFolders(id, next, auto));

  const backup = () =>
    work("Guardando os saves…", async () => {
      const r = await api.backupSaves(id);
      if (r.cloud.state === "sent") loadCloud();
      if (r.cloud.state !== "failed") {
        pushToast({ kind: "success", title: r.changed ? "Saves guardados" : "Nada mudou desde o último backup", body: r.cloud.state === "sent" ? "Também estão no Google Drive." : game?.title });
      }
      tellCloud(game?.title ?? "", r.cloud);
    });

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
    <Page class="cat-page" kicker="Backup dos saves" title={game.title} aside={busy ? <span role="status">{busy}</span> : undefined}>
      <div class="hero-actions">
        <Button id="gs:now" icon={HardDriveDownload} variant="primary" autoFocus label="Guardar agora" disabled={!folders.length || busy !== ""} onConfirm={() => void backup()} />
      </div>
      <FormSection title="Pasta dos saves" desc={game.provider === "emulator" ? "Os saves são do emulador. Escolha a pasta em que ele guarda os deste jogo." : "Só entram no backup as pastas que você escolher."}>
        {saves?.folders.map((f) => (
          <ActionRow
            key={f.path}
            id={`gs:f:${f.path}`}
            icon={FolderCheck}
            label={f.path}
            desc={f.error ?? (f.stats?.files ? `${f.stats.files} arquivos · ${formatBytes(f.stats.bytes)} · último save em ${when(f.stats.newest)}` : "Ainda sem nenhum save")}
            hint="Tirar"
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
        ))}
        {fresh.map((s) => (
          <ActionRow key={s.path} id={`gs:s:${s.path}`} icon={FolderPlus} label={s.path} desc={`Parece ser deste jogo · ${s.stats.files} arquivos · último em ${when(s.stats.newest)}`} hint="Usar" disabled={busy !== ""} onConfirm={() => void setFolders([...folders, s.path])} />
        ))}
        {suggestions === null && <p class="t-body" role="status">Procurando onde este jogo guarda os saves…</p>}
        <ActionRow id="gs:pick" icon={FolderPlus} label="Escolher outra pasta" hint="Escolher" disabled={busy !== ""} onConfirm={() => void api.pickFolder().then((path) => { if (path) void setFolders([...folders, path]); })} />
        <ToggleRow id="gs:auto" label="Guardar sozinho quando o jogo fechar" desc="Só faz um backup novo se algum save mudou." value={saves?.auto ?? false} disabled={!folders.length || busy !== ""} onChange={(on) => void setFolders(folders, on)} />
      </FormSection>
      <FormSection title="Neste PC" desc="Ficam os 5 últimos, e mais 2 feitos antes de restaurar.">
        {saves && !saves.backups.length && <p class="t-body">Nenhum backup ainda.</p>}
        {saves?.backups.map((b) => (
          <ActionRow key={b.id} id={`gs:b:${b.id}`} icon={History} label={when(b.createdAt)} desc={`${REASON[b.reason]} · ${b.stats.files} arquivos`} value={formatBytes(b.stats.bytes)} hint="Restaurar" disabled={busy !== ""} onConfirm={() => askRestore(b, false)} />
        ))}
      </FormSection>
      <FormSection title="No Google Drive" desc={connected ? "De todos os seus PCs. Ficam os 5 últimos de cada um." : undefined}>
        {saves && !connected && <ActionRow id="gs:connect" icon={Link2} label="Conectar o Google Drive" desc="Para ter os saves em outro PC ou depois de formatar." onConfirm={() => pushScreen("settings", { section: "contas" })} />}
        {connected && cloud === null && <p class="t-body" role="status">Vendo o que está no Drive…</p>}
        {connected && cloud === "error" && <ActionRow id="gs:retry" icon={Cloud} label="Não deu para ver o Drive" hint="Tentar de novo" onConfirm={loadCloud} />}
        {connected && Array.isArray(cloud) && !cloud.length && <p class="t-body">Nenhum backup deste jogo no Drive.</p>}
        {connected && Array.isArray(cloud) && cloud.map((b) => (
          <ActionRow key={b.id} id={`gs:c:${b.id}`} icon={CloudUpload} label={when(b.createdAt)} desc={`Feito em ${b.pc || "outro PC"} · último save em ${when(b.newest)}`} value={formatBytes(b.size)} hint="Restaurar" disabled={busy !== ""} onConfirm={() => askRestore(b, true)} />
        ))}
      </FormSection>
    </Page>
  );
}
