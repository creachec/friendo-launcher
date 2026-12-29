import { computed, signal, useComputed } from "@preact/signals";
import type { ComponentChildren, JSX } from "preact";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "preact/hooks";
import {
  AppWindow, ArrowDownAZ, Bell, Bookmark, Clock3, CloudUpload, Copy, Dices, Download, FolderOpen, Headphones, Heart,
  Images, Info, LayoutGrid, LibraryBig, List, MoreHorizontal, Play, Rows3, Search, Settings, Sofa, Sparkles, Square, Star, Trophy, Users, X, Minus,
} from "lucide-preact";
import * as api from "../../api/tauri";
import { compareLocale, formatTime, t, type TranslationKey } from "../../i18n";
import { useScreenActions } from "../../nav/dispatch";
import { focusById, focusElement, useFocusable } from "../../nav/focus";
import { inputSource } from "../../nav/input";
import { pushScreen, topScreen } from "../../nav/router";
import { isFullscreen, toggleFullscreen } from "../../nav/window";
import type { ScreenProps } from "../../shell/Outlet";
import { stageGameId } from "../../shell/stage";
import { friendsOnline } from "../../social/socialService";
import {
  completedIds, formatPlayTime, gameSortMode, isScanning, libraryGames, loadLocalJson, playLaterIds, profile, providerDisplayName, resolveGameArtwork,
  saveLocalJson, settings, toggleFavoriteGame, unreadNotificationCount, updateSettingsPatch, type GameSortMode,
} from "../../state/appStore";
import { downloadPercent, downloads } from "../../state/downloads";
import { achievements, lastPlayed, playTime } from "../../state/gameStats";
import { cachedVoice } from "../../state/player";
import { hasLocalPlay } from "../../state/playModes";
import { searchGames } from "../../state/search";
import { steamActive, steamPercent } from "../../state/steam";
import type { GameRecord } from "../../types";
import { Mark } from "../../ui/Mark";
import { openMenu } from "../../ui/MenuSheet";
import { PadBattery } from "../../ui/PadBattery";
import { TextField } from "../../ui/TextField";
import { monogram, titleHue } from "../../ui/Tile";
import { useClock } from "../../ui/TopBar";
import { useHints } from "../../ui/hints";
import { Clip, useGameClip } from "../downloads/catalogUi";
import { openPalette } from "../system/Palette";
import { askConfirm } from "../system/ConfirmDialog";
import { launchingGameId, openGameDetails, openGameMenu, openGameOptions, playGame, playedWhen } from "./gameActions";
import { openGamePicker } from "./GamePickerSheet";
import { readableBackupDate } from "./GameSavesScreen";
import "../../ui/desk.css";

// ============================================================================
// Mesa: the library for who sits close, with a keyboard and a mouse. One click
// selects, two play, the right button opens the menu. The arrows walk the same
// covers, and what is selected is always described at the right.
// ============================================================================

type Group = "all" | "favorites" | "recent" | "unplayed" | "later" | "done" | "couch";
interface DeskView {
  /** Covers per row, from few and large (0) to many and small (3). */
  size: number;
  list: boolean;
}

const VIEW_KEY = "fl_desk_v1";
const SIZES = [15, 12, 9.6, 7.8];
const saved = loadLocalJson<Partial<DeskView> | null>(VIEW_KEY, null);
const view = signal<DeskView>({ size: Number.isInteger(saved?.size) ? Math.min(3, Math.max(0, saved!.size!)) : 1, list: saved?.list === true });
const setView = (patch: Partial<DeskView>) => {
  view.value = { ...view.peek(), ...patch };
  saveLocalJson(VIEW_KEY, view.peek());
};

// Module state: coming back from a game finds the same search, list and game.
const group = signal<Group>("all");
const store = signal<string | null>(null);
const query = signal("");
const selectedId = signal<string | null>(null);
let gridScroll = 0;

const GROUPS: Array<{ id: Group; label: TranslationKey; icon: typeof Play; has: (g: GameRecord) => boolean }> = [
  { id: "all", label: "desk.group.all", icon: LibraryBig, has: () => true },
  { id: "favorites", label: "library.collection.favorites", icon: Star, has: (g) => g.favorite },
  { id: "recent", label: "desk.group.recent", icon: Clock3, has: (g) => (lastPlayed(g) ?? 0) > Date.now() - 30 * 86_400_000 },
  { id: "unplayed", label: "desk.group.unplayed", icon: Sparkles, has: (g) => !lastPlayed(g) && !playTime(g) },
  { id: "couch", label: "explore.couch", icon: Sofa, has: hasLocalPlay },
  { id: "later", label: "tile.playLater", icon: Bookmark, has: (g) => playLaterIds.value.has(g.id) },
  { id: "done", label: "desk.group.done", icon: Trophy, has: (g) => completedIds.value.has(g.id) },
];

const SORTS: Record<GameSortMode, { label: TranslationKey; by: (a: GameRecord, b: GameRecord) => number }> = {
  recent: { label: "library.sort.recent", by: (a, b) => (lastPlayed(b) ?? 0) - (lastPlayed(a) ?? 0) },
  title: { label: "library.sort.title", by: () => 0 },
  playtime: { label: "library.sort.playtime", by: (a, b) => playTime(b) - playTime(a) },
  achievements: { label: "library.sort.achievements", by: (a, b) => share(b) - share(a) },
  rating: { label: "library.sort.rating", by: (a, b) => (settings.peek().gameRatings[b.id] ?? 0) - (settings.peek().gameRatings[a.id] ?? 0) },
};
function share(g: GameRecord): number {
  const a = achievements(g);
  return a && a.total > 0 ? a.earned / a.total : -1;
}

const openGroup = computed(() => GROUPS.find((x) => x.id === group.value) ?? GROUPS[0]);
/** The store picked, while it still has games. */
const openStore = computed(() => (libraryGames.value.some((x) => x.provider === store.value) ? store.value : null));
const shown = computed(() => {
  const g = openGroup.value;
  const from = openStore.value;
  const text = query.value.trim();
  const kept = libraryGames.value.filter((x) => (!from || x.provider === from) && g.has(x));
  if (text) return searchGames(kept, text);
  const by = SORTS[gameSortMode.value].by;
  return kept.sort((a, b) => by(a, b) || compareLocale(a.sortKey, b.sortKey));
});

/** The mouse passing over must not change what is selected: only the click does. */
function deskProps<T extends HTMLElement>(props: ReturnType<typeof useFocusable<T>>["props"]) {
  return { ...props, onMouseMove: undefined };
}

// ----------------------------------------------------------------------------
// Bar
// ----------------------------------------------------------------------------
const TABS: Array<{ id: string; label: TranslationKey; icon: typeof Play }> = [
  { id: "biblioteca", label: "nav.library", icon: LibraryBig },
  { id: "baixar", label: "nav.getGames", icon: Download },
  { id: "conquistas", label: "nav.achievements", icon: Trophy },
  { id: "midia", label: "nav.media", icon: Images },
  { id: "apps", label: "nav.apps", icon: AppWindow },
  { id: "voice", label: "nav.voice", icon: Headphones },
];
const tabOf = (section: string) => (TABS.some((x) => x.id === section) ? section : "biblioteca");

function BarButton(p: { id: string; label: string; class?: string; current?: boolean; onConfirm: () => void; children: ComponentChildren }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: "desk-bar", onConfirm: p.onConfirm });
  return (
    <button ref={ref} {...deskProps(props)} type="button" class={`desk-btn ${p.class ?? ""}`} aria-label={p.label} title={p.label} aria-current={p.current ? "page" : undefined} data-hint-confirm={p.label}>
      {p.children}
    </button>
  );
}

function DeskBar({ tab, open }: { tab: string; open: (id: string) => void }) {
  const now = useClock();
  const voice = cachedVoice.value;
  const connected = profile.value.connectedFriendoVoice;
  const name = voice?.player.name || profile.value.displayName || settings.value.profileDisplayName || t("common.playerDefault");
  const avatar = voice?.player.avatar || profile.value.avatarUrl;
  const unread = unreadNotificationCount.value;
  const close = () => {
    const quit = () => void api.appPowerAction("close");
    const busy = downloads.peek().items.some((i) => i.status === "downloading" || i.status === "extracting");
    if (busy) askConfirm({ title: t("power.quitTitle"), body: t("desk.quitBusy"), confirmLabel: t("common.close"), onConfirm: quit });
    else quit();
  };
  return (
    <header class="desk-bar" data-focus-region="top">
      <BarButton id="desk:brand" class="desk-brand" label={t("common.menu")} onConfirm={() => pushScreen("power", {}, { overlay: true })}>
        <Mark /><span>Friendo</span>
      </BarButton>
      <nav class="desk-tabs" aria-label={t("common.appName")}>
        {TABS.map(({ id, label, icon: Icon }) => (
          <BarButton key={id} id={`dock:${id}`} class="desk-tab" label={t(label)} current={tab === id} onConfirm={() => open(id)}>
            <Icon /><span>{t(label)}</span>
          </BarButton>
        ))}
      </nav>
      <BarButton id="desk:cmd" class="desk-cmd" label={t("palette.placeholder")} onConfirm={openPalette}>
        <Search /><span>{t("palette.open")}</span><kbd>Ctrl K</kbd>
      </BarButton>
      {connected && (
        <BarButton id="top:friends" label={t("nav.friends")} onConfirm={() => pushScreen("friends")}>
          <Users /><span class="t-num">{friendsOnline.value.length}</span>
        </BarButton>
      )}
      <BarButton id="top:notifications" label={t("nav.notifications")} onConfirm={() => pushScreen("profile", { section: "notificacoes" })}>
        <Bell />{unread > 0 && <span class="badge-count">{unread > 99 ? "99+" : unread}</span>}
      </BarButton>
      <BarButton id="desk:settings" label={t("nav.settings")} onConfirm={() => pushScreen("settings")}><Settings /></BarButton>
      <BarButton id="top:profile" class="desk-me" label={name} onConfirm={() => pushScreen("profile")}>
        <span class="avatar">{avatar ? <img src={avatar} alt="" /> : name.slice(0, 1).toUpperCase()}</span>
      </BarButton>
      <PadBattery />
      <span class="desk-clock t-num" aria-label={t("common.time")}>{formatTime(now, { hour: "2-digit", minute: "2-digit" })}</span>
      {isFullscreen.value && (
        <span class="desk-window">
          <BarButton id="desk:min" label={t("power.minimize")} onConfirm={() => void api.appPowerAction("minimize")}><Minus /></BarButton>
          <BarButton id="desk:window" label={t("desk.windowed")} onConfirm={() => void toggleFullscreen().then(() => updateSettingsPatch({ startFullscreen: isFullscreen.value }))}><Copy /></BarButton>
          <BarButton id="desk:close" class="desk-x" label={t("power.quit")} onConfirm={close}><X /></BarButton>
        </span>
      )}
      {!isFullscreen.value && (
        <BarButton id="desk:window" label={t("power.fullscreen")} onConfirm={() => void toggleFullscreen().then(() => updateSettingsPatch({ startFullscreen: isFullscreen.value }))}><Square /></BarButton>
      )}
    </header>
  );
}

// ----------------------------------------------------------------------------
// Library
// ----------------------------------------------------------------------------
function SideRow(p: { id: string; label: string; icon?: typeof Play; count: number; current: boolean; onConfirm: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: "desk-side", onConfirm: p.onConfirm });
  const I = p.icon;
  return (
    <button ref={ref} {...deskProps(props)} type="button" class="desk-row" aria-pressed={p.current} data-hint-confirm={t("common.filter")}>
      {I && <I />}<span>{p.label}</span><small class="t-num">{p.count}</small>
    </button>
  );
}

function menuAt(e: MouseEvent, game: GameRecord): void {
  e.preventDefault();
  openGameMenu(game, { x: e.clientX, y: e.clientY });
}

function DeskGame({ game: g, list, first }: { game: GameRecord; list: boolean; first: boolean }) {
  const el = useRef<HTMLButtonElement | null>(null);
  const selected = useComputed(() => selectedId.value === g.id).value;
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `lib:${g.id}`,
    group: "desk-games",
    autoFocus: selected || first,
    onConfirm: () => void playGame(g),
    onOptions: () => {
      // The keyboard opens the menu on the cover; the controller keeps its sheet.
      const r = el.current?.getBoundingClientRect();
      if (!r || inputSource.peek() === "gamepad") openGameOptions(g);
      else openGameMenu(g, { x: r.left + r.width * 0.6, y: r.top + r.height * 0.5 });
    },
    onSelect: () => openGameDetails(g),
    onFocus: () => {
      selectedId.value = g.id;
      stageGameId.value = g.id;
    },
  });
  const [failed, setFailed] = useState<string>();
  const art = resolveGameArtwork(g, "card");
  const time = playTime(g);
  const source = g.platformLabel || providerDisplayName(g.provider);
  const picture = art && failed !== art
    ? <img src={art} alt="" loading="lazy" decoding="async" draggable={false} onError={() => setFailed(art)} />
    : <span class="tile-fallback" style={{ "--hue": titleHue(g.title) }}><b aria-hidden="true">{monogram(g.title)}</b></span>;
  return (
    <button
      ref={(node) => {
        el.current = node;
        ref(node);
      }}
      {...deskProps(props)}
      type="button"
      class={list ? "desk-line" : "desk-game"}
      aria-pressed={selected}
      title={list ? undefined : g.title}
      data-hint-confirm={t("common.play")}
      data-hint-options={t("common.options")}
      data-hint-select={t("common.details")}
      onClick={(e) => {
        // Enter also arrives as a click with detail 0, but the shell already played it.
        e.preventDefault();
        if (el.current) focusElement(el.current, { scroll: false, silent: true });
      }}
      onDblClick={() => void playGame(g)}
      onContextMenu={(e) => {
        if (el.current) focusElement(el.current, { scroll: false, silent: true });
        menuAt(e, g);
      }}
    >
      <span class="desk-art">
        {picture}
        {!list && <i class="desk-ribbon" aria-hidden="true" />}
        {!list && g.favorite && <Star class="desk-fav" fill="currentColor" />}
      </span>
      <span class="desk-name">{g.title}</span>
      {list && (
        <>
          <span class="desk-cell">{source}</span>
          <span class="desk-cell t-num">{time > 0 ? formatPlayTime(time) : "–"}</span>
          <span class="desk-cell">{lastPlayed(g) ? playedWhen(lastPlayed(g)) : "–"}</span>
          <span class="desk-cell desk-line-fav">{g.favorite && <Star fill="currentColor" />}</span>
        </>
      )}
      {!list && (
        <span class="desk-more" role="presentation" onClick={(e) => { e.stopPropagation(); menuAt(e, g); }} onDblClick={(e) => e.stopPropagation()}>
          <MoreHorizontal />
        </span>
      )}
    </button>
  );
}

function ToolButton(p: { id: string; label: string; pressed?: boolean; onConfirm: (e?: DOMRect) => void; children: ComponentChildren }) {
  const el = useRef<HTMLButtonElement | null>(null);
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: "desk-tools", onConfirm: () => p.onConfirm(el.current?.getBoundingClientRect()) });
  return (
    <button ref={(n) => { el.current = n; ref(n); }} {...deskProps(props)} type="button" class="desk-btn" aria-pressed={p.pressed} aria-label={p.label} title={p.label} data-hint-confirm={p.label}>
      {p.children}
    </button>
  );
}

/** The covers' size: the mouse drags it, the arrows step it. */
function SizeSlider() {
  const size = view.value.size;
  const { ref, props } = useFocusable<HTMLLabelElement>({
    id: "desk:size", group: "desk-tools",
    onConfirm: () => setView({ size: (size + 1) % SIZES.length }),
    onAdjust: (d) => {
      const next = view.peek().size - d;
      if (next < 0 || next >= SIZES.length) return false;
      setView({ size: next });
      return true;
    },
  });
  return (
    <label ref={ref} {...deskProps(props)} onClick={undefined} class="desk-size" title={t("desk.size")} data-hint-confirm={t("desk.size")}>
      <LayoutGrid />
      <input type="range" tabIndex={-1} min={0} max={SIZES.length - 1} step={1} value={SIZES.length - 1 - size} aria-label={t("desk.size")}
        onInput={(e) => setView({ size: SIZES.length - 1 - Number(e.currentTarget.value) })} />
      <Square />
    </label>
  );
}

function DeskLibrary({ active }: { active: boolean }) {
  const all = libraryGames.value;
  const grid = useRef<HTMLDivElement>(null);
  const { size, list } = view.value;
  const sort = gameSortMode.value;
  const g = openGroup.value;
  const text = query.value.trim();
  const stores = useMemo(() => {
    const n = new Map<string, number>();
    for (const x of all) n.set(x.provider, (n.get(x.provider) ?? 0) + 1);
    return [...n].sort((a, b) => b[1] - a[1]);
  }, [all]);
  const from = openStore.value;
  const games = shown.value;
  const current = games.find((x) => x.id === selectedId.value) ?? games[0] ?? null;

  useEffect(() => {
    if (current) stageGameId.value = current.id;
    if (current && selectedId.peek() !== current.id) selectedId.value = current.id;
  }, [current?.id]);
  useLayoutEffect(() => {
    const el = grid.current;
    if (el) el.scrollTop = gridScroll;
    return () => {
      if (el) gridScroll = el.scrollTop;
    };
  }, []);
  useLayoutEffect(() => {
    if (!active) return;
    const el = grid.current;
    if (el && Math.abs(el.scrollTop - gridScroll) > 1) el.scrollTop = gridScroll;
  }, [active]);
  const place = `${g.id}|${from}|${text}|${sort}`;
  const lastPlace = useRef(place);
  useLayoutEffect(() => {
    if (lastPlace.current === place) return;
    lastPlace.current = place;
    if (grid.current) grid.current.scrollTop = 0;
  }, [place]);
  // Ctrl + wheel: the size of the covers, as in the Windows Explorer.
  useEffect(() => {
    const el = grid.current;
    if (!el) return;
    let at = 0;
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      if (view.peek().list || e.timeStamp - at < 120) return;
      at = e.timeStamp;
      setView({ size: Math.min(SIZES.length - 1, Math.max(0, view.peek().size + Math.sign(e.deltaY))) });
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

  const pickSort = (r?: DOMRect) => openMenu({
    title: t("library.changeSort"),
    at: r && inputSource.peek() !== "gamepad" ? { x: r.left, y: r.bottom + 6 } : undefined,
    items: (Object.keys(SORTS) as GameSortMode[]).map((id) => ({
      id, label: t(SORTS[id].label), icon: id === sort ? Star : undefined, onConfirm: () => (gameSortMode.value = id),
    })),
  });
  const enterGames = () => {
    const first = games[0];
    if (first) focusById(`lib:${first.id}`);
  };
  return (
    <div class="desk-library">
      <aside class="desk-side" data-focus-region="side" data-scroll-pad-y="1rem">
        <TextField id="desk:search" class="desk-search" value={query.value} placeholder={t("desk.search")} keys="Ctrl F" onInput={(v) => (query.value = v)} onEnter={enterGames} />
        <div class="desk-group" role="group" aria-label={t("nav.collections")}>
          {GROUPS.map((x) => (
            <SideRow key={x.id} id={`desk:g:${x.id}`} label={t(x.label)} icon={x.icon} count={x.id === "all" ? all.length : all.filter(x.has).length} current={g.id === x.id} onConfirm={() => (group.value = x.id)} />
          ))}
        </div>
        {stores.length > 1 && (
          <>
            <h2 class="desk-side-title">{t("desk.stores")}</h2>
            <div class="desk-group" role="group" aria-label={t("desk.stores")}>
              {stores.map(([id, count]) => (
                <SideRow key={id} id={`desk:s:${id}`} label={providerDisplayName(id as GameRecord["provider"])} count={count} current={from === id} onConfirm={() => (store.value = from === id ? null : id)} />
              ))}
            </div>
          </>
        )}
      </aside>
      <section class="desk-main">
        <header class="desk-tools" data-focus-region="tools">
          <h1>{text ? t("desk.found", { text }) : from ? `${t(g.label)} · ${providerDisplayName(from as GameRecord["provider"])}` : t(g.label)}</h1>
          <span class="desk-count t-num">{t("common.gamesCount", { count: games.length })}</span>
          <ToolButton id="desk:pick" label={t("library.pickForMe")} onConfirm={() => games.length && openGamePicker(shown)}><Dices /></ToolButton>
          <ToolButton id="desk:lists" label={t("library.listsAndStorage")} onConfirm={() => pushScreen("organizer")}><Rows3 /></ToolButton>
          <ToolButton id="desk:sort" label={t("library.changeSort")} onConfirm={pickSort}><ArrowDownAZ /><span>{t(SORTS[sort].label)}</span></ToolButton>
          {!list && <SizeSlider />}
          <ToolButton id="desk:view" label={list ? t("desk.viewCovers") : t("desk.viewList")} pressed={list} onConfirm={() => setView({ list: !list })}>{list ? <LayoutGrid /> : <List />}</ToolButton>
        </header>
        <div
          ref={grid}
          class={list ? "desk-lines" : "desk-grid"}
          style={{ "--cover": `${SIZES[size]}rem` }}
          data-focus-region="games"
          data-scroll-pad-y="1.5rem"
          data-search={text ? "" : undefined}
          onScroll={(e) => {
            gridScroll = e.currentTarget.scrollTop;
          }}
        >
          {games.map((x, i) => <DeskGame key={x.id} game={x} list={list} first={i === 0} />)}
          {!games.length && (
            <div class="desk-none">
              <p>{text ? t("desk.noneFound", { text }) : t("desk.noneHere")}</p>
              <ToolButton id="desk:reset" label={t("library.showAll")} onConfirm={() => { query.value = ""; group.value = "all"; store.value = null; }}><span>{t("library.showAll")}</span></ToolButton>
              {text && <ToolButton id="desk:getit" label={t("nav.getGames")} onConfirm={() => openPalette(text)}><Download /><span>{t("desk.lookToGet")}</span></ToolButton>}
            </div>
          )}
        </div>
      </section>
      {current && <Detail game={current} active={active} />}
    </div>
  );
}

// ----------------------------------------------------------------------------
// The selected game
// ----------------------------------------------------------------------------
function DetailButton(p: { id: string; label: string; class?: string; on?: boolean; disabled?: boolean; onConfirm: () => void; children: ComponentChildren }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: "desk-detail", disabled: p.disabled, onConfirm: p.onConfirm });
  return (
    <button ref={ref} {...deskProps(props)} type="button" class={`desk-btn ${p.class ?? ""}`} aria-pressed={p.on} aria-label={p.label} title={p.label} data-hint-confirm={p.label}>
      {p.children}
    </button>
  );
}

/** What takes a moment to ask: only when the selection rests on a game. */
function useResting(id: string, ms: number): boolean {
  const [rest, setRest] = useState<string | null>(null);
  useEffect(() => {
    const timer = window.setTimeout(() => setRest(id), ms);
    return () => window.clearTimeout(timer);
  }, [id]);
  return rest === id;
}

function Detail({ game: g, active }: { game: GameRecord; active: boolean }) {
  const resting = useResting(g.id, 700);
  const clip = useGameClip(g, { active, delayMs: 650 });
  const [backups, setBackups] = useState<{ of: string; count: number; last: number | null } | null>(null);
  useEffect(() => {
    if (!resting) return;
    let alive = true;
    void api.savesState(g.id).then((s) => {
      if (alive) setBackups({ of: g.id, count: s.backups.length, last: s.backups.reduce((m, b) => Math.max(m, b.createdAt), 0) || null });
    }).catch(() => {});
    return () => {
      alive = false;
    };
  }, [resting, g.id]);
  const art = resolveGameArtwork(g, "banner") ?? resolveGameArtwork(g, "hero") ?? resolveGameArtwork(g, "card");
  const ach = achievements(g);
  const pct = ach && ach.total > 0 ? Math.round((ach.earned / ach.total) * 100) : null;
  const time = playTime(g);
  const opening = launchingGameId.value !== null;
  const facts = [g.developer, g.releaseYear, g.genres[0]].filter(Boolean).join(" · ");
  const saves = backups?.of === g.id ? backups : null;
  const later = playLaterIds.value.has(g.id);
  return (
    <aside class="desk-detail" data-focus-region="detail" data-scroll-pad-y="1rem" aria-label={g.title}>
      <div class="desk-hero" key={g.id}>
        {art && <img src={art} alt="" draggable={false} />}
        {clip && <Clip key={`${g.id}:${clip}`} src={clip} paused={!active} />}
        <i class="desk-hero-ribbon" aria-hidden="true" />
        <Mark class="desk-hero-mark" />
      </div>
      <h2>{g.title}</h2>
      {facts && <p class="desk-facts">{facts}</p>}
      <div class="desk-actions">
        <DetailButton id="desk:play" class="desk-play" label={t("common.play")} disabled={opening} onConfirm={() => void playGame(g)}><Play fill="currentColor" /><span>{t("common.play")}</span></DetailButton>
        <DetailButton id="desk:fav" label={g.favorite ? t("gameOptions.removeFavorite") : t("game.addFavorite")} on={g.favorite} onConfirm={() => void toggleFavoriteGame(g.id)}><Heart fill={g.favorite ? "currentColor" : "none"} /></DetailButton>
        <DetailButton id="desk:details" label={t("common.details")} onConfirm={() => openGameDetails(g)}><Info /></DetailButton>
        <DetailButton id="desk:more" label={t("common.options")} onConfirm={() => openGameOptions(g)}><MoreHorizontal /></DetailButton>
      </div>
      <dl class="desk-stats">
        <div><dt>{t("desk.source")}</dt><dd>{g.platformLabel || providerDisplayName(g.provider)}</dd></div>
        <div><dt>{t("desk.played")}</dt><dd class="t-num">{time > 0 ? formatPlayTime(time) : t("home.notPlayedYet")}</dd></div>
        <div><dt>{t("desk.lastTime")}</dt><dd>{playedWhen(lastPlayed(g))}</dd></div>
        {pct !== null && <div><dt>{t("nav.achievements")}</dt><dd class="t-num">{ach!.earned}/{ach!.total}<i class="desk-meter"><b style={{ width: `${pct}%` }} /></i></dd></div>}
        {later && <div><dt>{t("library.lists")}</dt><dd>{t("tile.playLater")}</dd></div>}
      </dl>
      <div class="desk-links">
        <DetailButton id="desk:saves" class="desk-link" label={t("gameOptions.saveBackups")} onConfirm={() => pushScreen("game-saves", { gameId: g.id }, { single: false })}>
          <CloudUpload /><span>{t("gameOptions.saveBackups")}</span>
          <small>{saves ? (saves.count ? `${saves.count} · ${readableBackupDate(saves.last)}` : t("desk.noBackup")) : ""}</small>
        </DetailButton>
        {g.installDir && (
          <DetailButton id="desk:folder" class="desk-link" label={t("desk.openFolder")} onConfirm={() => void api.openGameFolder(g.id).catch(() => {})}>
            <FolderOpen /><span>{t("desk.openFolder")}</span>
          </DetailButton>
        )}
      </div>
      {g.description && <p class="desk-desc">{g.description}</p>}
    </aside>
  );
}

// ----------------------------------------------------------------------------
// Foot
// ----------------------------------------------------------------------------
function DeskFoot() {
  const active = downloads.value.items.filter((i) => i.status === "downloading" || i.status === "extracting");
  const steam = steamActive.value;
  const first = active[0];
  const title = first?.title ?? steam[0]?.title;
  const pct = first ? downloadPercent(first) : steam[0] ? steamPercent(steam[0]) : null;
  const more = active.length + steam.length - 1;
  return (
    <footer class="desk-foot">
      {isScanning.value ? <span>{t("shell.scanningLibraries")}</span> : null}
      {title && (
        <button type="button" tabIndex={-1} onClick={() => pushScreen("downloads", { section: "queue" })}>
          <Download /><span>{title}</span>
          <i class="desk-meter"><b style={{ width: `${pct ?? 0}%` }} /></i>
          <span class="t-num">{pct !== null ? `${pct}%` : ""}{more > 0 ? ` +${more}` : ""}</span>
        </button>
      )}
    </footer>
  );
}

export function DeskHome({ entry, section, open, content, empty: Empty }: ScreenProps & {
  section: string;
  open: (id: string) => void;
  content: Record<string, () => JSX.Element>;
  empty: () => JSX.Element;
}) {
  const tab = tabOf(section);
  const active = topScreen.value.key === entry.key;
  const none = libraryGames.value.length === 0;
  const Content = tab === "biblioteca" ? null : content[tab];
  useScreenActions((action) => {
    if (action === "lb" || action === "rb") {
      const i = TABS.findIndex((x) => x.id === tab);
      const next = TABS[(i + (action === "rb" ? 1 : -1) + TABS.length) % TABS.length].id;
      open(next);
      focusById(`dock:${next}`, { silent: true });
      return true;
    }
    if (action === "search") {
      // Typing finds in the library; anywhere else it finds everything.
      if (inputSource.peek() === "gamepad") return false;
      if (tab === "biblioteca" && !none) focusDeskSearch();
      else openPalette();
      return true;
    }
    if (action === "back" && tab === "biblioteca" && (query.peek() || group.peek() !== "all" || store.peek())) {
      query.value = "";
      group.value = "all";
      store.value = null;
      return true;
    }
    if (action === "back" && tab !== "biblioteca") {
      open("biblioteca");
      return true;
    }
    return false;
  });
  useHints([{ action: "search", label: t("common.search") }, { action: "start", label: t("common.menu") }]);
  return (
    <div class="desk" data-section={tab}>
      <DeskBar tab={tab} open={open} />
      {Content ? (
        <main class="home-content desk-page" data-focus-region="content" data-scroll-pad-y="4.5rem"><Content key={tab} /></main>
      ) : none ? (
        <main class="home-content desk-page" data-focus-region="content"><Empty /></main>
      ) : <DeskLibrary active={active} />}
      <DeskFoot />
    </div>
  );
}

/** Ctrl+F: the search box of the library. False when it is not on screen. */
export function focusDeskSearch(): boolean {
  if (!focusById("desk:search", { silent: true })) return false;
  document.querySelector<HTMLInputElement>(".desk-search input")?.focus();
  document.querySelector<HTMLInputElement>(".desk-search input")?.select();
  return true;
}
