import { useEffect, useRef, useState } from "preact/hooks";
import {
  Archive, Compass, Download, Gauge, ListChecks, FolderOpen, Gamepad2, Globe, HardDrive, KeyRound, Layers, Library, Link, ListVideo, PackageOpen, Pause, Play, Plus,
  RefreshCw, Search, Settings2, Trash2,
} from "lucide-preact";
import * as api from "../../api/tauri";
import { focusById, useFocusable } from "../../nav/focus";
import { closeScreen, pushScreen } from "../../nav/router";
import type { ScreenProps } from "../../shell/Outlet";
import { games } from "../../state/appStore";
import { downloadDetail, downloadPercent, downloads, downloadSources, formatBytes, loadDownloads } from "../../state/downloads";
import type { DownloadFiles, DownloadItem, DownloadOption, DownloadSource, GameRecord } from "../../types";
import { iconStroke } from "../../ui/controls";
import { ActionRow, FormSection, PickerRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { askText } from "../../ui/keyboard";
import { openMenu, type MenuItem } from "../../ui/MenuSheet";
import { Page, SplitPage } from "../../ui/Page";
import { pushToast } from "../../ui/toast";
import { openGameDetails, playGame } from "../games/gameActions";
import { askConfirm } from "../system/ConfirmDialog";
import { chooseDownload, mirrorIcon, mirrorLabel, openInBrowser, quietly, uploadedLabel } from "./downloadActions";
import { Discover } from "./CatalogScreens";
import "../../ui/downloads.css";

const NAV = [
  { id: "queue", label: "Meus downloads", icon: Download },
  { id: "discover", label: "Descobrir", icon: Compass },
  { id: "search", label: "Procurar", icon: Search },
  { id: "sources", label: "Fontes", icon: Layers },
  { id: "settings", label: "Pasta e fila", icon: Settings2 },
];

/** Downloads: the queue, a search in the user's sources, the sources and the folder. */
export function DownloadsScreen({ entry }: ScreenProps) {
  const [section, setSection] = useState(String(entry.params.section ?? "queue"));
  useHints([]);
  useEffect(() => {
    void loadDownloads()
      .then(async () => {
        if (downloadSources.peek().length) downloadSources.value = await api.refreshDownloadSources(null, true);
      })
      .catch(() => {});
  }, []);
  const running = downloads.value.items.filter((i) => i.status !== "completed").length;
  return (
    <SplitPage
      title="Downloads"
      active={section}
      onSelect={setSection}
      nav={NAV.map((n) => (n.id === "queue" && running ? { ...n, badge: running } : n))}
    >
      {section === "queue" && <Queue />}
      {section === "discover" && <Discover />}
      {section === "search" && <SourceSearch />}
      {section === "sources" && <SourceList />}
      {section === "settings" && <FolderAndQueue />}
    </SplitPage>
  );
}

async function linkInstalledExecutable(
  item: DownloadItem,
  opts?: { onLinked?: (game: GameRecord) => void; setBusy?: (v: boolean) => void },
): Promise<GameRecord | null> {
  const chosen = await api.pickFile([{ name: "Executável", extensions: ["exe", "lnk"] }]);
  if (!chosen) return null;
  const title = (await askText({ title: "Nome na biblioteca", initial: item.title, maxLength: 200, submitLabel: "Vincular" }))?.trim();
  if (!title) return null;
  opts?.setBusy?.(true);
  let game: GameRecord;
  try {
    game = await api.linkDownloadExecutable(item.id, chosen, title);
  } catch (err) {
    if (!api.isTauriRuntime()) {
      pushToast({
        kind: "error",
        title: "Não foi possível vincular o jogo",
        body: err instanceof Error ? err.message : String(err),
      });
    }
    opts?.setBusy?.(false);
    return null;
  }

  try {
    const [gamesRes, downloadsRes] = await Promise.allSettled([api.listGames(), api.listDownloads()]);
    // In Tauri, read-only IPC commands degrade to empty fallback arrays on transient failure
    // instead of rejecting. Accept the refreshed list only when it includes the linked record.
    if (gamesRes.status === "fulfilled" && gamesRes.value.some((g) => g.id === game.id)) {
      games.value = gamesRes.value;
    } else {
      const current = games.peek();
      games.value = current.some((g) => g.id === game.id)
        ? current.map((g) => (g.id === game.id ? game : g))
        : [game, ...current];
    }
    if (
      downloadsRes.status === "fulfilled" &&
      downloadsRes.value.items.some((d) => d.id === item.id && d.libraryGameId === game.id)
    ) {
      downloads.value = {
        ...downloadsRes.value,
        freeBytes: downloadsRes.value.freeBytes ?? downloads.peek().freeBytes,
      };
    } else {
      const snap = downloads.peek();
      downloads.value = {
        ...snap,
        items: snap.items.map((d) => (d.id === item.id ? { ...d, libraryGameId: game.id } : d)),
      };
    }
    pushToast({ kind: "success", title: "Jogo vinculado à biblioteca", body: title });
    opts?.onLinked?.(game);
    return game;
  } finally {
    opts?.setBusy?.(false);
  }
}

function openItemMenu(item: DownloadItem): void {
  const items: MenuItem[] = [];
  const control = (action: "pause" | "resume" | "remove") => quietly(api.controlDownload(item.id, action));
  if (item.status === "queued" || item.status === "downloading") {
    items.push({ id: "pause", icon: Pause, label: "Pausar", onConfirm: () => control("pause") });
  }
  if (item.fileCount > 1 && item.status !== "completed" && item.status !== "extracting") {
    items.push({ id: "pick", icon: ListChecks, label: "Escolher arquivos", onConfirm: () => pushScreen("torrent-files", { downloadId: item.id }) });
  }
  if (item.status === "failed" && item.pageUrl) {
    items.push({ id: "page", icon: Globe, label: "Abrir no navegador", onConfirm: () => openInBrowser(item.pageUrl!, item.title) });
  }
  if (item.status === "paused" || item.status === "failed") {
    items.push({ id: "resume", icon: Play, label: item.status === "paused" ? "Continuar" : "Tentar de novo", onConfirm: () => control("resume") });
  }
  if (item.status === "completed") {
    const game = games.peek().find((g) => g.id === item.libraryGameId);
    if (game) {
      items.push({ id: "play", icon: Play, label: "Jogar agora", onConfirm: () => void playGame(game) });
      items.push({ id: "game", icon: Gamepad2, label: "Abrir ficha do jogo", onConfirm: () => openGameDetails(game) });
      items.push({ id: "folder", icon: FolderOpen, label: "Abrir pasta", onConfirm: () => quietly(api.openDownloadFolder(item.id)) });
      items.push({ id: "files", icon: PackageOpen, label: "Arquivos do download", onConfirm: () => pushScreen("download-files", { downloadId: item.id }) });
    } else {
      items.push({ id: "files", icon: PackageOpen, label: "Adicionar à biblioteca", onConfirm: () => pushScreen("download-files", { downloadId: item.id }) });
      items.push({
        id: "link-exe",
        icon: Link,
        label: "Escolher executável instalado (.exe)",
        onConfirm: () =>
          void linkInstalledExecutable(item, {
            onLinked: (linked) =>
              openMenu({
                kicker: "Vinculado à biblioteca",
                title: linked.title,
                items: [
                  { id: "play", icon: Play, label: "Jogar agora", onConfirm: () => void playGame(linked) },
                  { id: "game", icon: Gamepad2, label: "Abrir ficha do jogo", onConfirm: () => openGameDetails(linked) },
                ],
              }),
          }),
      });
      items.push({ id: "folder", icon: FolderOpen, label: "Abrir pasta", onConfirm: () => quietly(api.openDownloadFolder(item.id)) });
    }
    items.push({ id: "forget", icon: Trash2, label: "Tirar da lista (mantém os arquivos)", onConfirm: () => control("remove") });
  } else if (item.status !== "extracting") {
    items.push({
      id: "cancel",
      icon: Trash2,
      label: "Cancelar download",
      danger: true,
      onConfirm: () =>
        askConfirm({ title: "Cancelar o download?", body: `${item.title}\nO que já foi baixado será apagado.`, confirmLabel: "Cancelar download", onConfirm: () => control("remove") }),
    });
  }
  if (items.length) openMenu({ kicker: item.sourceName, title: item.title, items });
}

function QueueRow({ item }: { item: DownloadItem }) {
  // The menu shows the state of the moment it opens, not of when this row was drawn.
  const open = () => openItemMenu(downloads.peek().items.find((i) => i.id === item.id) ?? item);
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: `dl:i:${item.id}`, group: "dl-queue", onConfirm: open, onOptions: open });
  const pct = downloadPercent(item);
  const Icon = item.status === "completed" ? Gamepad2 : item.status === "paused" ? Pause : mirrorIcon(item.kind);
  return (
    <button ref={ref} {...props} type="button" class="form-row dl-row" data-status={item.status} data-hint-confirm="Opções">
      <Icon strokeWidth={iconStroke()} />
      <span class="form-text">
        <span class="form-label">{item.title}</span>
        <span class="form-desc">{downloadDetail(item)}</span>
        {item.status !== "completed" && item.status !== "failed" && item.status !== "choosing" && (
          <span class="progress" role="progressbar" aria-label={item.title} aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct ?? undefined}>
            <span style={{ width: `${pct ?? 0}%` }} />
          </span>
        )}
      </span>
      {pct !== null && item.status !== "completed" && <span class="form-value t-num">{pct}%</span>}
    </button>
  );
}

function Queue() {
  const items = downloads.value.items;
  const active = items.filter((i) => i.status !== "completed");
  const done = items.filter((i) => i.status === "completed").reverse();
  return (
    <>
      <FormSection title="Em andamento" desc="Continuam enquanto o launcher está aberto, também na bandeja e durante o jogo.">
        {active.map((i) => <QueueRow key={i.id} item={i} />)}
        {!active.length && (
          <>
            <p class="t-body">Nenhum download em andamento.</p>
            <ActionRow id="dl:go-search" icon={Search} label="Procurar nas minhas fontes" onConfirm={() => focusById("nav:search")} />
          </>
        )}
      </FormSection>
      {done.length > 0 && (
        <FormSection title="Concluídos" desc="Adicione à biblioteca, extraia ou abra a pasta.">
          {done.map((i) => <QueueRow key={i.id} item={i} />)}
        </FormSection>
      )}
    </>
  );
}

export function OptionRows(p: { options: DownloadOption[]; gameId: string | null; autoFocus?: boolean }) {
  return (
    <>
      {p.options.map((o, i) => {
        const links = o.mirrors.slice(0, 3).map(mirrorLabel).join(", ") + (o.mirrors.length > 3 ? ` e mais ${o.mirrors.length - 3}` : "");
        return (
          <ActionRow
            key={`${o.sourceId}:${o.index}`}
            id={`dlo:${o.sourceId}:${o.index}`}
            group="dl-options"
            autoFocus={p.autoFocus && i === 0}
            icon={mirrorIcon(o.mirrors[0]?.kind ?? "direct")}
            label={o.title}
            desc={[o.sourceName, uploadedLabel(o.uploadedAt), o.platform?.toUpperCase(), links].filter(Boolean).join(" · ")}
            value={o.fileSize || undefined}
            hint="Baixar"
            onConfirm={() => chooseDownload(o, p.gameId)}
          />
        );
      })}
    </>
  );
}

function NoSources() {
  return (
    <>
      <p class="t-body">Você ainda não adicionou nenhuma fonte.</p>
      <ActionRow id="dl:first-source" icon={Plus} label="Adicionar uma fonte" onConfirm={() => void addSource()} />
    </>
  );
}

function SourceSearch() {
  const [query, setQuery] = useState("");
  const [result, setResult] = useState<{ query: string; options: DownloadOption[] } | null>(null);
  const latest = useRef("");
  const edit = async () => {
    const next = (await askText({ title: "Procurar nas fontes", initial: query, placeholder: "Nome do jogo", submitLabel: "Procurar" }))?.trim();
    if (!next) return;
    latest.current = next;
    setQuery(next);
    const options = await api.searchDownloadSources(next);
    if (latest.current === next) setResult({ query: next, options });
  };
  const found = result?.query === query ? result.options : null;
  return (
    <FormSection title="Procurar nas minhas fontes" desc="Mostra os downloads das fontes que você adicionou.">
      {!downloadSources.value.length ? <NoSources /> : (
        <>
          <ActionRow id="dl:query" icon={Search} label={query || "Nome do jogo"} hint="Digitar" onConfirm={() => void edit()} />
          {query && !found && <p class="t-body" role="status">Procurando…</p>}
          {found && !found.length && <p class="t-body" role="status">Nada encontrado para “{query}”.</p>}
          {found && <OptionRows options={found} gameId={null} />}
        </>
      )}
    </FormSection>
  );
}

async function addSource(): Promise<void> {
  const url = (await askText({ title: "Endereço da fonte", placeholder: "https://…/fonte.json", maxLength: 2048, submitLabel: "Adicionar" }))?.trim();
  if (!url) return;
  pushToast({ id: "dl-source", kind: "info", title: "Lendo a fonte" });
  try {
    const added = await api.addDownloadSource(url);
    downloadSources.value = await api.listDownloadSources();
    pushToast({ id: "dl-source", kind: "success", title: added.name, body: `${added.count.toLocaleString("pt-BR")} downloads disponíveis.` });
  } catch (err) {
    if (!api.isTauriRuntime()) {
      pushToast({
        id: "dl-source",
        kind: "error",
        title: "Não foi possível adicionar a fonte",
        body: err instanceof Error ? err.message : "Disponível só no aplicativo.",
      });
    }
  }
}

function SourceList() {
  const [busy, setBusy] = useState(false);
  const refresh = async (id: string | null) => {
    setBusy(true);
    try {
      downloadSources.value = await api.refreshDownloadSources(id);
      const failed = downloadSources.peek().find((s) => s.error && (!id || s.id === id));
      pushToast(failed ? { kind: "error", title: `${failed.name} não atualizou`, body: failed.error ?? undefined } : { kind: "success", title: "Fontes atualizadas" });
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
        { id: "refresh", icon: RefreshCw, label: "Atualizar", disabled: busy, onConfirm: () => void refresh(s.id) },
        {
          id: "remove",
          icon: Trash2,
          label: "Remover fonte",
          danger: true,
          onConfirm: () =>
            askConfirm({
              title: "Remover esta fonte?",
              body: `${s.name}\nOs downloads já feitos continuam no PC.`,
              confirmLabel: "Remover",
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
    <FormSection title="Minhas fontes" desc="Listas de downloads em JSON, no mesmo formato que o Hydra lê. As fontes ficam só neste PC.">
      <p class="t-caption dl-note">O Friendo Launcher não oferece nem indica fontes. Você é responsável por ter o direito de baixar o que uma fonte oferece.</p>
      <ActionRow id="dl:add" icon={Plus} label="Adicionar fonte" desc="Cole o endereço com Ctrl+V ou pelo botão Colar do teclado." onConfirm={() => void addSource()} />
      {sources.length > 0 && <ActionRow id="dl:refresh" icon={RefreshCw} label={busy ? "Atualizando…" : "Atualizar todas"} disabled={busy} hint="Atualizar" onConfirm={() => void refresh(null)} />}
      {sources.map((s) => (
        <ActionRow
          key={s.id}
          id={`dl:s:${s.id}`}
          icon={Link}
          label={s.name}
          desc={s.error ? `Não atualizou: ${s.error}. A lista anterior continua valendo.` : `${new URL(s.url).host} · lida em ${new Date(s.updatedAt).toLocaleDateString("pt-BR")}`}
          value={s.count.toLocaleString("pt-BR")}
          hint="Opções"
          onConfirm={() => open(s)}
        />
      ))}
    </FormSection>
  );
}

const LIMITS = [
  { id: "0", label: "Sem limite" },
  ...[1, 2, 5, 10, 25, 50].map((mb) => ({ id: String(mb * 1024), label: `${mb} MB/s` })),
];

function FolderAndQueue() {
  const d = downloads.value;
  const save = async (folder: string, maxActive: number, limitKbps = d.limitKbps) => {
    try {
      downloads.value = await api.saveDownloadSettings(folder, maxActive, limitKbps);
    } catch {
      // The reason is already on screen.
    }
  };
  return (
    <FormSection title="Pasta e fila" desc="Vale para os próximos downloads. Os que já começaram continuam onde estão.">
      <ActionRow
        id="dl:folder"
        icon={HardDrive}
        label="Pasta dos downloads"
        desc={d.folder}
        value={d.freeBytes !== null ? `${formatBytes(d.freeBytes)} livres` : undefined}
        hint="Escolher pasta"
        onConfirm={() =>
          void api.pickFolder().then((folder) => {
            if (folder) return save(folder, d.maxActive);
          })
        }
      />
      <PickerRow
        id="dl:max"
        icon={ListVideo}
        label="Downloads ao mesmo tempo"
        value={String(d.maxActive)}
        options={["1", "2", "3"].map((id) => ({ id, label: id }))}
        onChange={(v) => void save(d.folder, Number(v))}
      />
      <PickerRow
        id="dl:limit"
        icon={Gauge}
        label="Limite de velocidade"
        desc="Soma de todos os downloads. Bom para jogar online ou ver vídeo enquanto baixa."
        value={String(d.limitKbps)}
        options={LIMITS.some((l) => l.id === String(d.limitKbps)) ? LIMITS : [...LIMITS, { id: String(d.limitKbps), label: `${d.limitKbps} KB/s` }]}
        onChange={(v) => void save(d.folder, d.maxActive, Number(v))}
      />
    </FormSection>
  );
}

/** The options of a library game, from its page. */
export function DownloadOptionsScreen({ entry }: ScreenProps) {
  const gameId = String(entry.params.gameId ?? "");
  const game = games.value.find((g) => g.id === gameId);
  const [options, setOptions] = useState<DownloadOption[] | null>(null);
  useHints([]);
  useEffect(() => {
    let alive = true;
    void api.gameDownloadOptions(gameId).then((o) => alive && setOptions(o));
    return () => {
      alive = false;
    };
  }, [gameId]);
  return (
    <Page kicker="Nas suas fontes" title={game?.title ?? "Downloads"}>
      <FormSection title="Opções de download" desc="Encontradas pelo nome do jogo. Confira o título antes de baixar.">
        {!options && <p class="t-body" role="status">Procurando…</p>}
        {options && !options.length && <p class="t-body" role="status">Nenhuma das suas fontes tem este jogo.</p>}
        {options && <OptionRows options={options} gameId={gameId} autoFocus />}
      </FormSection>
    </Page>
  );
}

/** What came in a finished download: add the game, extract, run an installer. */
export function DownloadFilesScreen({ entry }: ScreenProps) {
  const id = String(entry.params.downloadId ?? "");
  const item = downloads.value.items.find((i) => i.id === id);
  const [files, setFiles] = useState<DownloadFiles | "error" | null>(null);
  const [adding, setAdding] = useState(false);
  const [reloadTick, setReloadTick] = useState(0);
  useHints([]);
  const extracting = item?.status === "extracting";
  useEffect(() => {
    const onFocus = () => setReloadTick((n) => n + 1);
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);
  useEffect(() => {
    if (extracting) return;
    let alive = true;
    api.downloadFiles(id).then((f) => alive && setFiles(f), () => alive && setFiles("error"));
    return () => {
      alive = false;
    };
  }, [id, extracting, reloadTick]);

  if (!item) {
    return (
      <Page title="Download">
        <p class="t-body">Este download saiu da lista.</p>
      </Page>
    );
  }

  const linkedGame = item.libraryGameId ? games.value.find((g) => g.id === item.libraryGameId) ?? null : null;

  const add = async (path: string) => {
    const title = (await askText({ title: "Nome na biblioteca", initial: item.title, maxLength: 200, submitLabel: "Adicionar" }))?.trim();
    if (!title) return;
    setAdding(true);
    try {
      const game = await api.addDownloadToLibrary(id, path, title);
      games.value = await api.listGames();
      pushToast({ kind: "success", title: "Adicionado à biblioteca", body: title });
      closeScreen(entry.key);
      openGameDetails(game);
    } catch {
      setAdding(false);
    }
  };
  const runInstaller = (path: string) =>
    askConfirm({
      title: "Executar este instalador?",
      body: `${path}\nEle veio da fonte “${item.sourceName}”. O Friendo Launcher não verifica o conteúdo: só continue se confia nela.\nDepois de instalar, basta clicar em “Escolher executável já instalado no PC (.exe)” aqui mesmo para vincular o jogo à biblioteca.`,
      confirmLabel: "Executar",
      onConfirm: () => {
        void api.runDownloadInstaller(id, path).then(
          () => {
            pushToast({
              kind: "info",
              title: "Instalador iniciado",
              body: "Ao terminar a instalação, clique em “Escolher executável já instalado no PC (.exe)” aqui mesmo para vincular o jogo à biblioteca.",
            });
          },
          () => {},
        );
      },
    });

  const ready = files && files !== "error" ? files : null;
  const programs = ready ? ready.programs.filter((f) => !f.installer) : [];
  const installers = ready ? ready.programs.filter((f) => f.installer) : [];
  // The likely game first.
  programs.sort((a, b) => Number(b.path === ready?.suggested) - Number(a.path === ready?.suggested));
  return (
    <Page kicker={item.sourceName} title={item.title}>
      {linkedGame && (
        <FormSection title="Na sua biblioteca" desc="Este download já está vinculado a um jogo instalado.">
          <ActionRow id="dlf:play" autoFocus icon={Play} label="Jogar agora" value={linkedGame.title} hint="Jogar" onConfirm={() => void playGame(linkedGame)} />
          <ActionRow id="dlf:game" icon={Gamepad2} label="Abrir ficha do jogo" hint="Abrir" onConfirm={() => openGameDetails(linkedGame)} />
        </FormSection>
      )}
      {extracting && <p class="t-body" role="status">Extraindo os arquivos{item.extractPercent ? `: ${item.extractPercent}%` : ""}. Isto pode demorar em jogos grandes.</p>}
      {!files && !extracting && <p class="t-body" role="status">Lendo a pasta…</p>}
      {files === "error" && <p class="t-body" role="alert">Não deu para ler a pasta deste download.</p>}
      {ready && !extracting && (
        <>
          <FormSection
            title="Adicionar à biblioteca"
            desc={
              programs.length > 0
                ? "Escolha o programa que abre o jogo ou vincule um executável já instalado no PC. Nada é executado agora."
                : "Já instalou este jogo no PC? Escolha o executável (.exe ou .lnk) instalado para vincular à biblioteca."
            }
          >
            {programs.map((f, i) => (
              <ActionRow key={f.path} id={`dlf:p:${f.path}`} autoFocus={!linkedGame && i === 0} icon={Library} label={f.path} desc={f.path === ready.suggested ? "Provavelmente é o jogo" : undefined} value={formatBytes(f.size)} hint="Adicionar" disabled={adding} onConfirm={() => void add(f.path)} />
            ))}
            <ActionRow
              id="dlf:link-exe"
              autoFocus={!linkedGame && programs.length === 0}
              icon={Link}
              label="Escolher executável já instalado no PC (.exe)"
              desc="Use após rodar um instalador (ex.: Arquivos de Programas) para vincular o jogo a este download."
              hint="Escolher"
              disabled={adding}
              onConfirm={() => void linkInstalledExecutable(item, { setBusy: setAdding })}
            />
          </FormSection>
          {(ready.archives.length > 0 || ready.unfinished) && (
            <FormSection title="Extrair" desc="Você escolhe entre 7-Zip e HatchZip. Os arquivos vão para uma pasta nova ao lado.">
              {ready.unfinished && (
                <ActionRow
                  id="dlf:resume"
                  icon={Archive}
                  label={`Continuar ${ready.unfinished}`}
                  desc="Esta extração parou no meio. O HatchZip continua de onde parou."
                  hint="Continuar"
                  onConfirm={() => quietly(api.extractDownload(id, ready.unfinished!, "hatchZip"))}
                />
              )}
              {ready.archives.filter((f) => f.path !== ready.unfinished).map((f) => (
                <ActionRow key={f.path} id={`dlf:z:${f.path}`} icon={Archive} label={f.path} value={formatBytes(f.size)} hint="Extrair" onConfirm={() => pushScreen("extract", { downloadId: id, path: f.path, size: f.size }, { overlay: true })} />
              ))}
            </FormSection>
          )}
          {installers.length > 0 && (
            <FormSection title="Instaladores" desc="Depois de instalar, basta clicar em “Escolher executável já instalado no PC (.exe)” aqui mesmo para vincular o jogo à biblioteca.">
              {installers.map((f) => (
                <ActionRow key={f.path} id={`dlf:i:${f.path}`} icon={PackageOpen} label={f.path} value={formatBytes(f.size)} hint="Executar" onConfirm={() => runInstaller(f.path)} />
              ))}
            </FormSection>
          )}
          <FormSection title="Pasta">
            {item.password && <ActionRow id="dlf:pass" icon={KeyRound} label="Senha do arquivo" value={item.password} hint="Ver senha" onConfirm={() => pushToast({ kind: "info", title: "Senha informada pela fonte", body: item.password! })} />}
            <ActionRow id="dlf:folder" icon={FolderOpen} label="Abrir pasta" desc={item.folder ?? undefined} onConfirm={() => quietly(api.openDownloadFolder(id))} />
          </FormSection>
        </>
      )}
    </Page>
  );
}
