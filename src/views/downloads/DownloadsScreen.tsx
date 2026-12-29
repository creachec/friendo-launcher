import type { ComponentChildren } from "preact";
import { useEffect, useRef, useState } from "preact/hooks";
import {
  Archive, Compass, Download, Gauge, ListChecks, FolderOpen, Gamepad2, Globe, HardDrive, KeyRound, Layers, Library, Link, ListVideo, PackageOpen, Pause, Play, Plus,
  RefreshCw, Search, Settings2, Trash2, WandSparkles,
} from "lucide-preact";
import * as api from "../../api/tauri";
import { focusById, useFocusable } from "../../nav/focus";
import { closeScreen, pushScreen } from "../../nav/router";
import type { ScreenProps } from "../../shell/Outlet";
import { games, resolveGameArtwork } from "../../state/appStore";
import { downloadDetail, downloadPercent, downloads, downloadSources, formatBytes, loadDownloads } from "../../state/downloads";
import type { DownloadFiles, DownloadItem, DownloadOption, DownloadSource, GameRecord, SteamGame } from "../../types";
import { ActionRow, FormSection, PickerRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { askText } from "../../ui/keyboard";
import { openMenu, type MenuItem } from "../../ui/MenuSheet";
import { Page, TabPage, type NavEntry } from "../../ui/Page";
import { pushToast } from "../../ui/toast";
import { openGameDetails, playGame } from "../games/gameActions";
import { askConfirm } from "../system/ConfirmDialog";
import { formatDate, formatNumber, localizeBackendText, localizeError, t, type TranslationKey } from "../../i18n";
import { chooseDownload, mirrorIcon, mirrorLabel, openInBrowser, quietly, uploadedLabel } from "./downloadActions";
import { askStoreFor, cardByName, storeCards } from "../../state/catalog";
import { recompsWithUpdate, steamActive, steamPercent } from "../../state/steam";
import { Explore } from "./Explore";
import { RecompTab } from "./RecompViews";
import { SteamTab, steamHeader } from "./SteamTab";
import "../../ui/downloads.css";

function tabs(running: number): NavEntry[] {
  return [
    { id: "discover", label: t("downloads.nav.discover"), icon: Compass },
    { id: "steam", label: t("downloads.nav.steam"), icon: Library },
    { id: "recomps", label: t("downloads.nav.recomps"), icon: WandSparkles, badge: recompsWithUpdate.value || undefined },
    { id: "queue", label: t("downloads.nav.queue"), icon: Download, badge: running || undefined },
    { id: "sources", label: t("downloads.nav.sources"), icon: Layers },
    { id: "settings", label: t("downloads.nav.settings"), icon: Settings2 },
  ];
}

/** Baixar jogos: the catalogue, the Steam library, the recomps, the queue, the user's sources and the folder. */
export function DownloadsScreen({ entry }: ScreenProps) {
  const [section, setSection] = useState(() => {
    const asked = String(entry.params.section ?? "queue");
    // The search in the sources lives with the sources.
    return asked === "search" ? "sources" : asked;
  });
  useEffect(() => {
    void loadDownloads()
      .then(async () => {
        if (downloadSources.peek().length) downloadSources.value = await api.refreshDownloadSources(null, true);
      })
      .catch(() => {});
  }, []);
  const running = downloads.value.items.filter((i) => i.status !== "completed").length + steamActive.value.length;
  return (
    <TabPage title={t("nav.getGames")} tabs={tabs(running)} active={section} onSelect={setSection}>
      {section === "discover" ? <Explore /> : section === "steam" ? <SteamTab /> : section === "recomps" ? <RecompTab /> : (
        <Column>
          {section === "queue" && <Queue />}
          {section === "sources" && <Sources />}
          {section === "settings" && <FolderAndQueue />}
        </Column>
      )}
    </TabPage>
  );
}

function Column(p: { children: ComponentChildren }) {
  useHints([{ action: "lb", label: t("explore.tabs") }]);
  return <div class="tab-scroll tab-column" data-focus-region="content" data-scroll-pad-y="4rem">{p.children}</div>;
}

function Sources() {
  return (
    <>
      {downloadSources.value.length > 0 && <SourceSearch />}
      <SourceList />
    </>
  );
}

/** The game's picture, uncovered from the bottom as the bytes arrive. */
function DownloadArt({ title, gameId, pct, live }: { title: string; gameId: string | null; pct: number | null; live: boolean }) {
  const owned = games.value.find((g) => g.id === gameId);
  const card = owned ? null : cardByName(plainName(title));
  const src = owned ? resolveGameArtwork(owned, "card") : (card?.appId != null ? storeCards.value.get(card.appId)?.image : null) ?? card?.image;
  return (
    <span class="dl-art" data-live={live ? "" : undefined} style={{ "--fill": `${pct ?? 0}%` }} aria-hidden="true">
      {src ? <><img class="dl-art-dim" src={src} alt="" /><img class="dl-art-full" src={src} alt="" /></> : <Gamepad2 />}
      {live && <i class="dl-art-level" />}
    </span>
  );
}

/** "Game (v1.2 + DLCs) [Repack]" → "Game": what the catalogue knows it by. */
const plainName = (title: string) => title.replace(/[([{].*$/, "").replace(/\s+(v?\d+(\.\d+)+.*|[-–:]\s*(build|update)\b.*)$/i, "").trim() || title;

async function linkInstalledExecutable(
  item: DownloadItem,
  opts?: { onLinked?: (game: GameRecord) => void; setBusy?: (v: boolean) => void },
): Promise<GameRecord | null> {
  const chosen = await api.pickFile([{ name: t("downloads.executableFilter"), extensions: ["exe", "lnk"] }]);
  if (!chosen) return null;
  const title = (await askText({ title: t("downloads.libraryNameTitle"), initial: item.title, maxLength: 200, submitLabel: t("downloads.linkBtn") }))?.trim();
  if (!title) return null;
  opts?.setBusy?.(true);
  let game: GameRecord;
  try {
    game = await api.linkDownloadExecutable(item.id, chosen, title);
  } catch (err) {
    if (!api.isTauriRuntime()) {
      pushToast({
        kind: "error",
        title: t("downloads.linkFailedTitle"),
        body: localizeError(err),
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
    pushToast({ kind: "success", title: t("downloads.linkedSuccessTitle"), body: title });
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
    items.push({ id: "pause", icon: Pause, label: t("viewer.pause"), onConfirm: () => control("pause") });
  }
  if (item.fileCount > 1 && item.status !== "completed" && item.status !== "extracting") {
    items.push({ id: "pick", icon: ListChecks, label: t("downloads.chooseFiles"), onConfirm: () => pushScreen("torrent-files", { downloadId: item.id }) });
  }
  if (item.status === "failed" && item.pageUrl) {
    items.push({ id: "page", icon: Globe, label: t("downloads.openInBrowser"), onConfirm: () => openInBrowser(item.pageUrl!, item.title) });
  }
  if (item.status === "paused" || item.status === "failed") {
    items.push({ id: "resume", icon: Play, label: item.status === "paused" ? t("common.continue") : t("common.retry"), onConfirm: () => control("resume") });
  }
  if (item.status === "completed") {
    const game = games.peek().find((g) => g.id === item.libraryGameId);
    if (game) {
      items.push({ id: "play", icon: Play, label: t("downloads.playNow"), onConfirm: () => void playGame(game) });
      items.push({ id: "game", icon: Gamepad2, label: t("sessions.openGamePage"), onConfirm: () => openGameDetails(game) });
      items.push({ id: "folder", icon: FolderOpen, label: t("common.openFolder"), onConfirm: () => quietly(api.openDownloadFolder(item.id)) });
      items.push({ id: "files", icon: PackageOpen, label: t("downloads.downloadFiles"), onConfirm: () => pushScreen("download-files", { downloadId: item.id }) });
    } else {
      items.push({ id: "files", icon: PackageOpen, label: t("downloads.addToLibrary"), onConfirm: () => pushScreen("download-files", { downloadId: item.id }) });
      items.push({
        id: "link-exe",
        icon: Link,
        label: t("downloads.pickInstalledExe"),
        onConfirm: () =>
          void linkInstalledExecutable(item, {
            onLinked: (linked) =>
              openMenu({
                kicker: t("downloads.linkedKicker"),
                title: linked.title,
                items: [
                  { id: "play", icon: Play, label: t("downloads.playNow"), onConfirm: () => void playGame(linked) },
                  { id: "game", icon: Gamepad2, label: t("sessions.openGamePage"), onConfirm: () => openGameDetails(linked) },
                ],
              }),
          }),
      });
      items.push({ id: "folder", icon: FolderOpen, label: t("common.openFolder"), onConfirm: () => quietly(api.openDownloadFolder(item.id)) });
    }
    items.push({ id: "forget", icon: Trash2, label: t("downloads.removeFromListKeepFiles"), onConfirm: () => control("remove") });
  } else if (item.status !== "extracting") {
    items.push({
      id: "cancel",
      icon: Trash2,
      label: t("downloads.cancelDownload"),
      danger: true,
      onConfirm: () =>
        askConfirm({ title: t("downloads.cancelConfirmTitle"), body: t("downloads.cancelConfirmBody", { title: item.title }), confirmLabel: t("downloads.cancelDownload"), onConfirm: () => control("remove") }),
    });
  }
  if (items.length) openMenu({ kicker: item.sourceName, title: item.title, items });
}

export function QueueRow({ item }: { item: DownloadItem }) {
  // The menu shows the state of the moment it opens, not of when this row was drawn.
  const open = () => openItemMenu(downloads.peek().items.find((i) => i.id === item.id) ?? item);
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: `dl:i:${item.id}`, group: "dl-queue", onConfirm: open, onOptions: open });
  const pct = downloadPercent(item);
  return (
    <button ref={ref} {...props} type="button" class="form-row dl-row" data-status={item.status} data-hint-confirm={t("common.options")}>
      <DownloadArt title={item.title} gameId={item.libraryGameId ?? item.gameId} pct={pct} live={item.status === "downloading" || item.status === "extracting"} />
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

/** What the Steam client is downloading: shown here, controlled there. */
function SteamRow({ g }: { g: SteamGame }) {
  const pct = steamPercent(g);
  const art = storeCards.value.get(g.appId)?.image ?? steamHeader(g.appId);
  useEffect(() => void askStoreFor([g.appId]).catch(() => {}), [g.appId]);
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: `dl:steam:${g.appId}`, group: "dl-queue", onConfirm: () => quietly(api.installSteamGame(g.appId)) });
  return (
    <button ref={ref} {...props} type="button" class="form-row dl-row" data-status={g.state} data-hint-confirm={t("steam.openInSteam")}>
      <span class="dl-art" data-live={g.state === "downloading" ? "" : undefined} style={{ "--fill": `${pct ?? 0}%` }} aria-hidden="true">
        <img class="dl-art-dim" src={art} alt="" /><img class="dl-art-full" src={art} alt="" />
      </span>
      <span class="form-text">
        <span class="form-label">{g.title}</span>
        <span class="form-desc">{["Steam", t(`steam.state.${g.state}` as TranslationKey), g.totalBytes ? t("common.xOfY", { current: formatBytes(g.doneBytes), total: formatBytes(g.totalBytes) }) : t("steam.calculating")].join(" · ")}</span>
        <span class="progress" role="progressbar" aria-label={g.title} aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct ?? undefined}><span style={{ width: `${pct ?? 0}%` }} /></span>
      </span>
      {pct !== null && <span class="form-value t-num">{pct}%</span>}
    </button>
  );
}

function Queue() {
  const items = downloads.value.items;
  const active = items.filter((i) => i.status !== "completed");
  const done = items.filter((i) => i.status === "completed").reverse();
  const steam = steamActive.value;
  return (
    <>
      <FormSection title={t("downloads.inProgress")} desc={t("downloads.inProgressDesc")}>
        {active.map((i) => <QueueRow key={i.id} item={i} />)}
        {steam.map((g) => <SteamRow key={g.appId} g={g} />)}
        {!active.length && (
          <>
            {!steam.length && <p class="t-body">{t("downloads.noneInProgress")}</p>}
            {!steam.length && <ActionRow id="dl:go-explore" icon={Compass} label={t("getGames.explore")} onConfirm={() => focusById("nav:discover")} />}
          </>
        )}
      </FormSection>
      {done.length > 0 && (
        <FormSection title={t("downloads.completedSection")} desc={t("downloads.completedSectionDesc")}>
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
        const links = o.mirrors.slice(0, 3).map(mirrorLabel).join(", ") + (o.mirrors.length > 3 ? ` ${t("common.andMore", { count: o.mirrors.length - 3 })}` : "");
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
            hint={t("common.download")}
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
      <p class="t-body">{t("downloads.noSourcesYet")}</p>
      <ActionRow id="dl:first-source" icon={Plus} label={t("downloads.addOneSource")} onConfirm={() => void addSource()} />
    </>
  );
}

function SourceSearch() {
  const [query, setQuery] = useState("");
  const [result, setResult] = useState<{ query: string; options: DownloadOption[] } | null>(null);
  const latest = useRef("");
  const edit = async () => {
    const next = (await askText({ title: t("downloads.searchSourcesTitle"), initial: query, placeholder: t("playerHub.gameNamePlaceholder"), submitLabel: t("downloads.searchBtn") }))?.trim();
    if (!next) return;
    latest.current = next;
    setQuery(next);
    const options = await api.searchDownloadSources(next);
    if (latest.current === next) setResult({ query: next, options });
  };
  const found = result?.query === query ? result.options : null;
  return (
    <FormSection title={t("downloads.searchMySources")} desc={t("downloads.searchSourcesDesc")}>
      {!downloadSources.value.length ? <NoSources /> : (
        <>
          <ActionRow id="dl:query" icon={Search} label={query || t("playerHub.gameNamePlaceholder")} hint={t("common.type")} onConfirm={() => void edit()} />
          {query && !found && <p class="t-body" role="status">{t("editMedia.searching")}</p>}
          {found && !found.length && <p class="t-body" role="status">{t("search.noResults", { query })}</p>}
          {found && <OptionRows options={found} gameId={null} />}
        </>
      )}
    </FormSection>
  );
}

async function addSource(): Promise<void> {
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

function SourceList() {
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

function FolderAndQueue() {
  const d = downloads.value;
  const limits = [
    { id: "0", label: t("downloads.noLimit") },
    ...[1, 2, 5, 10, 25, 50].map((mb) => ({ id: String(mb * 1024), label: `${mb} MB/s` })),
  ];
  const save = async (folder: string, maxActive: number, limitKbps = d.limitKbps) => {
    try {
      downloads.value = await api.saveDownloadSettings(folder, maxActive, limitKbps);
    } catch {
      // The reason is already on screen.
    }
  };
  return (
    <FormSection title={t("downloads.nav.settings")} desc={t("downloads.folderQueueDesc")}>
      <ActionRow
        id="dl:folder"
        icon={HardDrive}
        label={t("downloads.downloadsFolder")}
        desc={d.folder}
        value={d.freeBytes !== null ? t("downloads.freeSpace", { size: formatBytes(d.freeBytes) }) : undefined}
        hint={t("common.chooseFolder")}
        onConfirm={() =>
          void api.pickFolder().then((folder) => {
            if (folder) return save(folder, d.maxActive);
          })
        }
      />
      <PickerRow
        id="dl:max"
        icon={ListVideo}
        label={t("downloads.maxConcurrent")}
        value={String(d.maxActive)}
        options={["1", "2", "3"].map((id) => ({ id, label: id }))}
        onChange={(v) => void save(d.folder, Number(v))}
      />
      <PickerRow
        id="dl:limit"
        icon={Gauge}
        label={t("downloads.speedLimit")}
        desc={t("downloads.speedLimitDesc")}
        value={String(d.limitKbps)}
        options={limits.some((l) => l.id === String(d.limitKbps)) ? limits : [...limits, { id: String(d.limitKbps), label: `${d.limitKbps} KB/s` }]}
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
    <Page kicker={t("downloads.inYourSources")} title={game?.title ?? t("nav.downloads")}>
      <FormSection title={t("downloads.optionsTitle")} desc={t("downloads.optionsDesc")}>
        {!options && <p class="t-body" role="status">{t("editMedia.searching")}</p>}
        {options && !options.length && <p class="t-body" role="status">{t("downloads.noSourceHasGame")}</p>}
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
      <Page title={t("common.download")}>
        <p class="t-body">{t("downloads.removedFromList")}</p>
      </Page>
    );
  }

  const linkedGame = item.libraryGameId ? games.value.find((g) => g.id === item.libraryGameId) ?? null : null;

  const add = async (path: string) => {
    const title = (await askText({ title: t("downloads.libraryNameTitle"), initial: item.title, maxLength: 200, submitLabel: t("common.add") }))?.trim();
    if (!title) return;
    setAdding(true);
    try {
      const game = await api.addDownloadToLibrary(id, path, title);
      games.value = await api.listGames();
      pushToast({ kind: "success", title: t("downloads.addedToLibrary"), body: title });
      closeScreen(entry.key);
      openGameDetails(game);
    } catch {
      setAdding(false);
    }
  };
  const runInstaller = (path: string) =>
    askConfirm({
      title: t("downloads.runInstallerTitle"),
      body: t("downloads.runInstallerBody", { path, source: item.sourceName }),
      confirmLabel: t("downloads.runBtn"),
      onConfirm: () => {
        void api.runDownloadInstaller(id, path).then(
          () => {
            pushToast({
              kind: "info",
              title: t("downloads.installerStartedTitle"),
              body: t("downloads.installerStartedBody"),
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
        <FormSection title={t("downloads.inYourLibrary")} desc={t("downloads.alreadyLinkedDesc")}>
          <ActionRow id="dlf:play" autoFocus icon={Play} label={t("downloads.playNow")} value={linkedGame.title} hint={t("common.play")} onConfirm={() => void playGame(linkedGame)} />
          <ActionRow id="dlf:game" icon={Gamepad2} label={t("sessions.openGamePage")} hint={t("common.open")} onConfirm={() => openGameDetails(linkedGame)} />
        </FormSection>
      )}
      {extracting && <p class="t-body" role="status">{t("downloads.extractingFiles", { pct: item.extractPercent ? `: ${item.extractPercent}%` : "" })}</p>}
      {!files && !extracting && <p class="t-body" role="status">{t("downloads.readingFolder")}</p>}
      {files === "error" && <p class="t-body" role="alert">{t("downloads.readFolderError")}</p>}
      {ready && !extracting && (
        <>
          <FormSection
            title={t("downloads.addToLibrary")}
            desc={
              programs.length > 0
                ? t("downloads.addLibraryDescWithPrograms")
                : t("downloads.addLibraryDescNoPrograms")
            }
          >
            {programs.map((f, i) => (
              <ActionRow key={f.path} id={`dlf:p:${f.path}`} autoFocus={!linkedGame && i === 0} icon={Library} label={f.path} desc={f.path === ready.suggested ? t("downloads.likelyTheGame") : undefined} value={formatBytes(f.size)} hint={t("common.add")} disabled={adding} onConfirm={() => void add(f.path)} />
            ))}
            <ActionRow
              id="dlf:link-exe"
              autoFocus={!linkedGame && programs.length === 0}
              icon={Link}
              label={t("downloads.pickInstalledExeFull")}
              desc={t("downloads.pickInstalledExeDesc")}
              hint={t("common.choose")}
              disabled={adding}
              onConfirm={() => void linkInstalledExecutable(item, { setBusy: setAdding })}
            />
          </FormSection>
          {(ready.archives.length > 0 || ready.unfinished) && (
            <FormSection title={t("downloads.extractSection")} desc={t("downloads.extractSectionDesc")}>
              {ready.unfinished && (
                <ActionRow
                  id="dlf:resume"
                  icon={Archive}
                  label={t("downloads.resumeExtract", { path: ready.unfinished })}
                  desc={t("downloads.resumeExtractDesc")}
                  hint={t("common.continue")}
                  onConfirm={() => quietly(api.extractDownload(id, ready.unfinished!, "hatchZip"))}
                />
              )}
              {ready.archives.filter((f) => f.path !== ready.unfinished).map((f) => (
                <ActionRow key={f.path} id={`dlf:z:${f.path}`} icon={Archive} label={f.path} value={formatBytes(f.size)} hint={t("extract.hint")} onConfirm={() => pushScreen("extract", { downloadId: id, path: f.path, size: f.size }, { overlay: true })} />
              ))}
            </FormSection>
          )}
          {installers.length > 0 && (
            <FormSection title={t("downloads.installersSection")} desc={t("downloads.installersSectionDesc")}>
              {installers.map((f) => (
                <ActionRow key={f.path} id={`dlf:i:${f.path}`} icon={PackageOpen} label={f.path} value={formatBytes(f.size)} hint={t("downloads.runBtn")} onConfirm={() => runInstaller(f.path)} />
              ))}
            </FormSection>
          )}
          <FormSection title={t("downloads.folderSection")}>
            {item.password && <ActionRow id="dlf:pass" icon={KeyRound} label={t("downloads.archivePassword")} value={item.password} hint={t("downloads.viewPasswordHint")} onConfirm={() => pushToast({ kind: "info", title: t("downloads.sourcePasswordToast"), body: item.password! })} />}
            <ActionRow id="dlf:folder" icon={FolderOpen} label={t("common.openFolder")} desc={item.folder ?? undefined} onConfirm={() => quietly(api.openDownloadFolder(id))} />
          </FormSection>
        </>
      )}
    </Page>
  );
}
