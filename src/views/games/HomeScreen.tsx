import { computed, signal } from "@preact/signals";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "preact/hooks";
import {
  Bell,
  ArrowDownAZ, Clock3, Grid2X2, ListFilter, Star,
  BookOpen,
  Dices,
  Download,
  Gamepad2,
  MonitorPlay,
  Volume2,
  Wrench,
  AppWindow,
  Headphones,
  House,
  Images,
  Info,
  LibraryBig,
  Palette,
  Play,
  RefreshCw,
  Search,
  Settings,
  Trophy,
  UserRound,
} from "lucide-preact";
import type { ComponentChildren } from "preact";
import type { GameRecord } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import { compareLocale, locale, t, type TranslationKey } from "../../i18n";
import { useScreenActions } from "../../nav/dispatch";
import { activeScreenRoot, focusedId, focusById, rememberInGroup } from "../../nav/focus";
import { pushScreen, topScreen } from "../../nav/router";
import { soundEngine } from "../../audio/soundEngine";
import {
  appEntries,
  compactLibrary,
  type GameSortMode,
  favoriteGames,
  filteredGames,
  formatPlayTime,
  gameSortMode,
  isScanning,
  libraryGames,
  providerDisplayName,
  recentGames,
  resolveGameArtwork,
  resolvedTheme,
  homeLayout,
  selectedProviderFilter,
  settings,
} from "../../state/appStore";
import { stageGameId } from "../../shell/stage";
import { Dock, type DockSection } from "../../ui/Dock";
import { TopBar } from "../../ui/TopBar";
import { Button, Chip, iconStroke } from "../../ui/controls";
import { ActionRow } from "../../ui/form";
import { Shelf, Tile } from "../../ui/Tile";
import { useHints } from "../../ui/hints";
import { openEditMedia, openGameDetails, openGameOptions, playGame, scanLibraries } from "./gameActions";
import { openGamePicker } from "./GamePickerSheet";
import { activeDownloadsCount } from "../../state/downloads";
import { FACTORY_THEMES, themeName } from "../../theme/manifest";
import { AchievementsOverview } from "./Achievements";
import { MediaSection } from "../media/MediaScreens";
import { FriendsPlayingShelf, VoiceSection } from "../social/SocialScreens";
import { CrossBarHome } from "./CrossBarHome";
import { Action, ConsoleFrame, ConsoleHome, Welcome, consoleTab, stepConsoleTab } from "./ConsoleHome";
import { BubbleHome } from "./BubbleHome";
import { DeskHome } from "./DeskHome";
import { NukeInicio } from "./NukeHome";
import { GetGames } from "../downloads/GetGames";
import { Clip, useGameClip } from "../downloads/catalogUi";
import { achievementPct, lastPlayed, playTime } from "../../state/gameStats";

const HOME_SECTION_DEFS: Array<{ id: string; labelKey: TranslationKey; icon: typeof House }> = [
  { id: "inicio", labelKey: "nav.home", icon: House },
  { id: "biblioteca", labelKey: "nav.library", icon: LibraryBig },
  { id: "baixar", labelKey: "nav.getGames", icon: Download },
  { id: "conquistas", labelKey: "nav.achievements", icon: Trophy },
  { id: "voice", labelKey: "nav.voice", icon: Headphones },
  { id: "midia", labelKey: "nav.media", icon: Images },
  { id: "apps", labelKey: "nav.apps", icon: AppWindow },
  { id: "ajustes", labelKey: "nav.settings", icon: Settings },
];

export const HOME_SECTIONS: DockSection[] = HOME_SECTION_DEFS.map((s) => ({
  id: s.id,
  icon: s.icon,
  get label() {
    return t(s.labelKey);
  },
}));

/** Open dock section (module state so Guide / START can bring the user back to Início). */
export const homeSection = signal<string>("inicio");

function tileHandlers(game: GameRecord) {
  return {
    hintConfirm: t("common.play"),
    onConfirm: () => void playGame(game),
    onOptions: () => openGameOptions(game),
    onSelect: () => openEditMedia(game),
    onFocus: () => {
      stageGameId.value = game.id;
    },
  };
}

// ---------------------------------------------------------------------------
// Início
// ---------------------------------------------------------------------------
function ContinueHero({ game }: { game: GameRecord }) {
  const hero = resolveGameArtwork(game, "hero");
  const logo = resolveGameArtwork(game, "logo");
  const pct = achievementPct(game);
  const stage = () => {
    stageGameId.value = game.id;
  };
  const played = playTime(game) > 0 || lastPlayed(game);
  // Themes without full-screen hero art (Cristal, Fliperama) play the silent gameplay clip inside the hero card.
  const onHero = !resolvedTheme.value.manifest.background.heroArt && topScreen.value.id === "home" && homeSection.value === "inicio";
  const clip = useGameClip(game, { active: onHero, delayMs: 650 });
  return (
    <section class="hero glass" data-video={clip ? "" : undefined}>
      {(hero || clip) && (
        <div class="hero-art" style={hero ? { backgroundImage: `url("${hero}")` } : undefined}>
          {clip && <Clip key={`${game.id}:${clip}`} src={clip} paused={!onHero} class="hero-clip" />}
        </div>
      )}
      <div class="hero-text">
        <span class="t-label">{played ? t("home.continuePlaying") : t("home.startHere")}</span>
        {logo ? <img class="hero-logo" src={logo} alt={game.title} /> : <h1 class="t-hero">{game.title}</h1>}
        <div class="hero-meta">
          <span>{played ? t("home.playedTime", { time: formatPlayTime(playTime(game)) }) : t("home.notPlayedYet")}</span>
          {pct !== null && <span>{t("home.achievementsPct", { pct })}</span>}
          <span>{game.platformLabel || providerDisplayName(game.provider)}</span>
        </div>
        <div class="hero-actions">
          <Button id="hero:play" group="hero" label={t("common.play")} icon={Play} variant="primary" autoFocus onConfirm={() => void playGame(game)} onFocus={stage} />
          <Button id="hero:details" group="hero" label={t("common.details")} icon={Info} onConfirm={() => openGameDetails(game)} onFocus={stage} />
        </div>
      </div>
    </section>
  );
}

function EmptyLibrary() {
  return (
    <section class="empty glass">
      <LibraryBig class="big" strokeWidth={iconStroke()} />
      <h1 class="t-section">{isScanning.value ? t("home.scanningTitle") : t("home.emptyTitle")}</h1>
      <p class="t-body" style={{ margin: 0, color: "var(--text-dim)" }}>
        {t("home.emptyBody")}
      </p>
      <div class="hero-actions">
        <Button id="empty:scan" label={t("home.scanGames")} icon={RefreshCw} variant="primary" autoFocus onConfirm={() => void scanLibraries()} />
        <Button id="empty:downloads" label={t("nav.getGames")} icon={Download} onConfirm={() => (homeSection.value = "baixar")} />
      </div>
    </section>
  );
}

function Inicio() {
  const all = libraryGames.value;
  const recent = recentGames.value;
  const favorites = favoriteGames.value;
  const added = useMemo(
    () => [...all].sort((a, b) => (b.addedAt ?? 0) - (a.addedAt ?? 0)).slice(0, 15),
    // `all` (not `games`) so toggling hidden games refreshes this shelf too.
    [all],
  );
  const cont = recent[0] ?? all[0] ?? null;

  useEffect(() => {
    if (cont && !stageGameId.value) stageGameId.value = cont.id;
  }, [cont?.id]);

  if (!cont) return <EmptyLibrary />;
  return (
    <>
      <ContinueHero game={cont} />
      <FriendsPlayingShelf />
      {recent.length > 1 && (
        <Shelf title={t("home.recentlyPlayed")}>
          {recent.slice(1).map((g) => (
            <Tile key={g.id} id={`rec:${g.id}`} group="shelf-recent" game={g} {...tileHandlers(g)} />
          ))}
        </Shelf>
      )}
      <Shelf title={t("home.favorites")} count={favorites.length || undefined} empty={t("home.favoritesEmpty")}>
        {favorites.map((g) => (
          <Tile key={g.id} id={`fav:${g.id}`} group="shelf-fav" game={g} {...tileHandlers(g)} />
        ))}
      </Shelf>
      <Shelf title={t("home.recentlyAdded")}>
        {added.map((g) => (
          <Tile key={g.id} id={`new:${g.id}`} group="shelf-new" game={g} {...tileHandlers(g)} />
        ))}
      </Shelf>
    </>
  );
}

// ---------------------------------------------------------------------------
// Biblioteca
// ---------------------------------------------------------------------------
const SORT_DEFS: Array<{ id: GameSortMode; labelKey: TranslationKey }> = [
  { id: "recent", labelKey: "library.sort.recent" },
  { id: "title", labelKey: "library.sort.title" },
  { id: "playtime", labelKey: "library.sort.playtime" },
  { id: "achievements", labelKey: "library.sort.achievements" },
  { id: "rating", labelKey: "library.sort.rating" },
];

type Collection = "all" | "favorites" | "played";
/** Module state so returning to the console library restores collection, filters, scroll and focus. */
export const consoleCollection = signal<Collection>("all");
let consoleLibScroll = 0;
let consoleLibFocus: string | null = null;
const sectionScroll = new Map<string, number>();
const sectionFocus = new Map<string, string>();

export function resetHomeViewMemory(): void {
  consoleCollection.value = "all";
  consoleLibScroll = 0;
  consoleLibFocus = null;
  sectionScroll.clear();
  sectionFocus.clear();
}

function ConsoleLibrary({ lumen, openSection }: { lumen: boolean; openSection: (id: string) => void }) {
  const collection = consoleCollection.value;
  const setCollection = (next: Collection) => {
    consoleCollection.value = next;
  };
  const compact = compactLibrary.value;
  const grid = useRef<HTMLDivElement>(null);
  const games = libraryGames.value;
  const sources = useMemo(() => ["all" as const, ...new Set(games.map(g => g.provider))], [games]);
  const source = selectedProviderFilter.value;
  const sortDef = SORT_DEFS.find(s => s.id === gameSortMode.value) ?? SORT_DEFS[0];
  const sortLabel = t(sortDef.labelKey);
  const groups = [
    { id:"all", label:lumen ? t("library.collection.yours") : t("library.collection.all"), icon:Gamepad2, count:games.length },
    { id:"favorites", label:t("library.collection.favorites"), icon:Star, count:games.filter(g => g.favorite).length },
    { id:"played", label:t("library.collection.played"), icon:Clock3, count:games.filter(g => lastPlayed(g) || playTime(g)).length },
  ] as const;
  const selection = useMemo(() => {
    if (collection === "all") return filteredGames;
    return computed(() => filteredGames.value.filter(g =>
      collection === "favorites" ? g.favorite : lastPlayed(g) || playTime(g)));
  }, [collection]);
  const list = selection.value;
  const store = source === "all" ? t("library.allStores") : providerDisplayName(source);
  const activeDownloads = activeDownloadsCount.value;
  useLayoutEffect(() => {
    const el = grid.current;
    if (el) el.scrollTop = consoleLibScroll;
    return () => {
      if (el) consoleLibScroll = el.scrollTop;
    };
  }, []);
  const viewKey = `${source}|${sortDef.id}|${collection}|${compact}`;
  const lastViewKey = useRef(viewKey);
  useLayoutEffect(() => {
    if (lastViewKey.current === viewKey) return;
    lastViewKey.current = viewKey;
    consoleLibScroll = 0;
    if (grid.current) grid.current.scrollTop = 0;
  }, [viewKey]);
  useScreenActions((direction) => {
    if (direction !== "left" && direction !== "right" && direction !== "up" && direction !== "down") return;
    const el = activeScreenRoot()?.querySelector<HTMLElement>("[data-focused]");
    if (!el || !grid.current) return;
    const cell = el.closest(".collection-grid");
    const id = el.dataset.focusId ?? "";
    const move = (target: string) => focusById(target,{dir:direction});
    const tabs = id.startsWith("collection:");
    const tools = id.startsWith("flt:");
    if (cell) {
      // Do not jump diagonally into a different collection when the first
      // column is next to Apps or Manage. Return to the active collection.
      const columns = getComputedStyle(cell).gridTemplateColumns.split(" ").length;
      const pos = Array.prototype.indexOf.call(cell.children,el);
      if (!lumen && direction === "left" && (pos % columns === 0 || id === "lib:reset")) return move(`collection:${collection}`);
      if (direction === "up" && (pos < columns || id === "lib:reset")) return move(lumen ? `collection:${collection}` : "flt:source");
    }
    if (lumen && tools && direction === "up") return move(`collection:${collection}`);
    if (lumen && tabs && direction === "right" && id === "collection:played") return move("flt:source");
    if (!lumen && tools && direction === "left" && id === "flt:source") return move(`collection:${collection}`);
    if ((tabs && direction === (lumen ? "down" : "right")) || (tools && direction === "down")) {
      const target = grid.current.querySelector<HTMLElement>("[data-focus-id]");
      if (target?.dataset.focusId) return move(target.dataset.focusId);
    }
  });
  if (!games.length) return <EmptyLibrary />;
  const tabs = <nav class="collection-tabs" aria-label={t("nav.collections")} data-focus-region="collections">
    {groups.map(({id,label,icon:Icon,count}) =>
      <Action key={id} id={`collection:${id}`} current={collection === id} name={label} run={() => {
        setCollection(id);
        selectedProviderFilter.value = "all";
      }}>
        {!lumen && <Icon />}<span>{label}</span>{!lumen && <small>{count}</small>}
      </Action>)}
    {!lumen && <>
      <Action id="collection:apps" name={t("nav.applications")} run={() => openSection("apps")}><AppWindow />{t("nav.applications")}<small>{appEntries.value.length}</small></Action>
      <Action id="collection:manage" name={t("library.manageLibrary")} run={() => pushScreen("settings",{section:"bibliotecas"})}><Settings />{t("library.manage")}</Action>
    </>}
  </nav>;
  const actions = <div class="collection-actions" data-focus-region="tools">
    <Action id="flt:source" name={t("library.storeFilter", { store })} run={() => {
      selectedProviderFilter.value = sources[(sources.indexOf(source) + 1) % sources.length];
    }}><ListFilter /><span>{store}</span></Action>
    <Action id="flt:sort" name={t("library.sortBy", { label: sortLabel })} run={() => {
      gameSortMode.value = SORT_DEFS[(SORT_DEFS.indexOf(sortDef) + 1) % SORT_DEFS.length].id;
    }}><ArrowDownAZ /><span>{sortLabel}</span></Action>
    <Action id="flt:lists" name={t("library.listsAndStorage")} run={() => pushScreen("organizer")}><LibraryBig /><span>{t("library.lists")}</span></Action>
    {activeDownloads > 0 && <Action id="flt:downloads" name={t("nav.downloads")} run={() => pushScreen("downloads")}><Download /><span>{t("home.downloadsCount", { count: activeDownloads })}</span></Action>}
    {list.length > 0 && <Action id="flt:pick" name={t("library.pickRandomGame")} run={() => openGamePicker(selection)}><Dices /><span>{t("library.pickRandom")}</span></Action>}
    <Action id="flt:size" name={compact ? t("library.largerCovers") : t("library.smallerCovers")} run={() => { compactLibrary.value = !compact; }}>
      <Grid2X2 /><span>{compact ? t("library.compact") : t("library.standard")}</span>
    </Action>
  </div>;
  const focusTarget = list.some((g) => `lib:${g.id}` === consoleLibFocus)
    ? consoleLibFocus
    : list[0]
      ? `lib:${list[0].id}`
      : null;
  return <div class="console-library" data-compact={compact}>
    {tabs}
    <div class="collection-body">
      <div class="collection-heading" style={{ flexWrap: "wrap" }}>
        <h1>{lumen ? t("nav.gameLibrary") : t("nav.myGames")}</h1>
        <span>{t("common.gamesCount", { count: list.length })}</span>
        {actions}
      </div>
      <div
        ref={grid}
        class="collection-grid"
        data-focus-region="games"
        data-scroll-pad-y="1rem"
        onScroll={(e) => {
          consoleLibScroll = e.currentTarget.scrollTop;
        }}
      >
        {list.map((g) => (
          <Tile
            key={g.id}
            id={`lib:${g.id}`}
            group="lib-grid"
            autoFocus={focusTarget === `lib:${g.id}`}
            game={g}
            {...tileHandlers(g)}
            onFocus={() => {
              consoleLibFocus = `lib:${g.id}`;
              stageGameId.value = g.id;
            }}
          />
        ))}
        {!list.length && <div class="collection-empty">
          <p>{source !== "all" ? t("library.emptyStore", { store }) : collection === "favorites"
            ? t("library.emptyFavorites") : t("library.emptyPlayed")}</p>
          <Button id="lib:reset" label={t("library.showAll")} onConfirm={() => { setCollection("all"); selectedProviderFilter.value = "all"; }} />
        </div>}
      </div>
    </div>
  </div>;
}

function Biblioteca() {
  const visible = libraryGames.value;
  const providers = useMemo(() => {
    const map = new Map<string, number>();
    for (const g of visible) map.set(g.provider, (map.get(g.provider) ?? 0) + 1);
    return Array.from(map.entries()).sort((a, b) => b[1] - a[1]);
  }, [visible]);
  const list = filteredGames.value;
  const sortDef = SORT_DEFS.find((s) => s.id === gameSortMode.value) ?? SORT_DEFS[0];
  const sortLabel = t(sortDef.labelKey);
  const activeDownloads = activeDownloadsCount.value;

  if (visible.length === 0) return <EmptyLibrary />;
  return (
    <>
      <div class="section-head">
        <h1 class="t-section">{t("nav.library")}</h1>
        <Button id="lib:lists" icon={LibraryBig} label={t("library.listsAndStorage")} onConfirm={() => pushScreen("organizer")} />
        {activeDownloads > 0 && <Button id="lib:downloads" icon={Download} label={t("home.downloadsCount", { count: activeDownloads })} onConfirm={() => pushScreen("downloads")} />}
        <Button id="lib:search" icon={Search} label={t("library.searchGame")} onConfirm={() => pushScreen("search")} />
        {list.length > 0 && <Button id="lib:pick" icon={Dices} label={t("library.pickForMe")} onConfirm={() => openGamePicker(filteredGames)} />}
        <span class="t-caption t-num">{t("common.gamesCount", { count: list.length })}</span>
      </div>
      <div class="section-head" role="toolbar" aria-label={t("library.filters")}>
        <Chip
          id="flt:all"
          group="lib-filters"
          label={t("common.all")}
          count={visible.length}
          pressed={selectedProviderFilter.value === "all"}
          onConfirm={() => {
            selectedProviderFilter.value = "all";
          }}
        />
        {providers.map(([id, count]) => (
          <Chip
            key={id}
            id={`flt:${id}`}
            group="lib-filters"
            label={providerDisplayName(id as GameRecord["provider"])}
            count={count}
            pressed={selectedProviderFilter.value === id}
            onConfirm={() => {
              selectedProviderFilter.value = id as GameRecord["provider"];
            }}
          />
        ))}
        <Chip
          id="flt:sort"
          group="lib-filters"
          label={t("library.sortPrefix", { label: sortLabel })}
          hint={t("library.changeSort")}
          onConfirm={() => {
            const i = SORT_DEFS.findIndex((s) => s.id === sortDef.id);
            gameSortMode.value = SORT_DEFS[(i + 1) % SORT_DEFS.length].id;
          }}
        />
      </div>
      <div class="grid">
        {list.map((g) => (
          <Tile key={g.id} id={`lib:${g.id}`} group="lib-grid" game={g} {...tileHandlers(g)} />
        ))}
      </div>
    </>
  );
}

// ---------------------------------------------------------------------------
// Sections still served by the previous screens (rebuilt in Onda 1)
// ---------------------------------------------------------------------------
function SectionCard(p: { icon: typeof House; title: string; text: string; children?: ComponentChildren }) {
  const Icon = p.icon;
  return (
    <section class="empty glass">
      <Icon class="big" strokeWidth={iconStroke()} />
      <h1 class="t-section">{p.title}</h1>
      <p class="t-body" style={{ margin: 0, color: "var(--text-dim)" }}>
        {p.text}
      </p>
      {p.children && <div class="hero-actions">{p.children}</div>}
    </section>
  );
}

function Conquistas() {
  return <AchievementsOverview embedded />;
}

function Voice() {
  return <VoiceSection />;
}

function Midia() {
  return <MediaSection />;
}

function Apps() {
  const list = appEntries.value;
  if (list.length === 0) {
    return (
      <SectionCard
        icon={AppWindow}
        title={t("nav.apps")}
        text={t("home.appsEmptyText")}
      >
        <Button id="apps:scan" label={t("home.scanApps")} icon={RefreshCw} variant="primary" onConfirm={() => void scanLibraries()} />
      </SectionCard>
    );
  }
  return (
    <>
      <div class="section-head">
        <h1 class="t-section">{t("nav.apps")}</h1>
        <span class="t-caption t-num">{list.length}</span>
      </div>
      <div class="grid">
        {list.map((g) => (
          <Tile key={g.id} id={`app:${g.id}`} group="apps-grid" game={g} {...tileHandlers(g)} hintConfirm={t("common.open")} />
        ))}
      </div>
    </>
  );
}

function Ajustes() {
  const themeManifest = FACTORY_THEMES.find((m) => m.id === settings.value.themeId);
  const theme = themeManifest ? themeName(themeManifest) : t("themes.palco.name");
  const open = (section: string) => pushScreen("settings", { section });
  return (
    <div class="section-pad">
      <div class="section-head" style={{ padding: "1rem 0 0.5rem" }}>
        <h1 class="t-section">{t("nav.settings")}</h1>
      </div>
      <div class="settings-grid">
        <ActionRow id="cfg:aparencia" icon={Palette} label={t("settings.section.aparencia")} desc={t("home.settingsAppearanceWithTheme", { theme })} onConfirm={() => open("aparencia")} />
        <ActionRow id="cfg:tela" icon={MonitorPlay} label={t("settings.section.tela")} desc={t("home.settingsDisplayMeta")} onConfirm={() => open("tela")} />
        <ActionRow id="cfg:som" icon={Volume2} label={t("settings.section.som")} desc={t("home.settingsSoundMeta")} onConfirm={() => open("som")} />
        <ActionRow id="cfg:controle" icon={Gamepad2} label={t("settings.section.controle")} desc={t("home.settingsControllerMeta")} onConfirm={() => open("controle")} />
        <ActionRow id="cfg:bibliotecas" icon={LibraryBig} label={t("settings.section.bibliotecas")} desc={t("home.settingsLibrariesMeta")} onConfirm={() => open("bibliotecas")} />
        <ActionRow id="cfg:contas" icon={UserRound} label={t("settings.section.contas")} desc={t("home.settingsAccountsMeta")} onConfirm={() => open("contas")} />
        <ActionRow id="cfg:notificacoes" icon={Bell} label={t("settings.section.notificacoes")} desc={t("home.settingsNotifsMeta")} onConfirm={() => open("notificacoes")} />
        <ActionRow id="cfg:sistema" icon={Wrench} label={t("settings.section.sistema")} desc={t("home.settingsSystemMeta")} onConfirm={() => open("sistema")} />
        <ActionRow id="cfg:dicas" icon={BookOpen} label={t("settings.section.dicas")} desc={t("home.settingsHintsMeta")} onConfirm={() => open("dicas")} />
      </div>
    </div>
  );
}

/** Capas (iiSU): one big row of portrait covers; the focused one grows and its art fills the back. */
function CoverInicio() {
  const lang = locale.value;
  const list = useMemo(
    () => [...libraryGames.value].sort((a, b) => (lastPlayed(b) ?? 0) - (lastPlayed(a) ?? 0) || compareLocale(a.sortKey, b.sortKey)),
    [libraryGames.value, lang],
  );
  const staged = list.find((g) => g.id === stageGameId.value) ?? list[0];
  useEffect(() => {
    if (list[0] && !stageGameId.value) stageGameId.value = list[0].id;
  }, [list[0]?.id]);
  if (!staged) return <EmptyLibrary />;
  const pct = achievementPct(staged);
  const time = playTime(staged);
  return (
    <div class="cover-home">
      <section class="cover-info" key={staged.id}>
        <span class="t-label">{staged.platformLabel || providerDisplayName(staged.provider)}</span>
        <h1 class="t-hero cover-title">{staged.title}</h1>
        <div class="hero-meta">
          <span>{time > 0 ? t("home.playedTime", { time: formatPlayTime(time) }) : t("home.notPlayedYet")}</span>
          {pct !== null && <span>{t("home.achievementsPct", { pct })}</span>}
          {staged.genres[0] && <span>{staged.genres[0]}</span>}
        </div>
      </section>
      <div class="cover-row" role="list">
        {list.map((g, i) => (
          <Tile key={g.id} id={`cov:${g.id}`} group="covers" game={g} autoFocus={i === 0} {...tileHandlers(g)} />
        ))}
      </div>
    </div>
  );
}

const CONTENT: Record<string, () => preact.JSX.Element> = {
  inicio: Inicio,
  biblioteca: Biblioteca,
  baixar: GetGames,
  conquistas: Conquistas,
  voice: Voice,
  midia: Midia,
  apps: Apps,
  ajustes: Ajustes,
};

// ---------------------------------------------------------------------------
// Home: the theme picks the layout (Grade + Dock or Barra Cruzada)
// ---------------------------------------------------------------------------
export function HomeScreen(props: ScreenProps) {
  const layout = homeLayout.value;
  if (layout === "barra-cruzada") return <CrossBarHome {...props} />;
  if (layout === "bolhas") return <BubbleHome {...props} />;
  if (layout === "mesa") return <DeskHome {...props} section={homeSection.value} open={openDeskSection} content={CONTENT} empty={EmptyLibrary} />;
  return <GridDockHome {...props} layout={layout} />;
}

const openDeskSection = (id: string) => {
  if (homeSection.peek() === id) return;
  homeSection.value = id;
  soundEngine.playCategory();
};

/** Grade + Dock: top bar + section + dock. */
function GridDockHome({ entry, layout }: ScreenProps & { layout: string }) {
  const covers = layout === "capas";
  const nuke = layout === "nuke";
  const consoleLayout = layout === "orbita" || layout === "lumen";
  const section = homeSection.value;
  const contentRef = useRef<HTMLDivElement>(null);
  const switchTimer = useRef(0);

  const nextFocus = useRef<string | null>(null);
  const homeTarget = useRef<string | null>(null);
  const homeGame = useRef<string | null>(null);
  const lumen = layout === "lumen";
  const empty = libraryGames.value.length === 0;
  // Reconcile focus only after the section is mounted. A header button may
  // survive a section change and would otherwise keep the controller there.
  useLayoutEffect(() => {
    if (!consoleLayout || activeScreenRoot()?.dataset.screenKey !== entry.key) return;
    const root = activeScreenRoot()?.querySelector(".console-home");
    if (!root) return;
    const target = section === "inicio" ? homeTarget.current : null;
    const initial = root.querySelector<HTMLElement>("main [data-autofocus]") ??
      root.querySelector<HTMLElement>("main [data-focus-id]:not([data-disabled])");
    const silent = { silent:true };
    const requested = nextFocus.current;
    nextFocus.current = null;
    if (requested && focusById(requested,silent)) return;
    if (target && focusById(target,silent)) return;
    if (initial?.dataset.focusId && focusById(initial.dataset.focusId,silent)) return;
    if (!focusById(`dock:${consoleTab(lumen,section)}`,silent)) focusById("dock:inicio",silent);
  }, [consoleLayout, lumen, section, empty, entry.key]);

  const setSection = (id: string) => {
    if (homeSection.value === id) {
      if (consoleLayout) {
        if (lumen && id === "welcome" && focusedId.peek() === "dock:welcome" && focusById("more:welcome",{silent:true})) return;
        const first = activeScreenRoot()?.querySelector<HTMLElement>("main [data-autofocus]") ??
          activeScreenRoot()?.querySelector<HTMLElement>("main [data-focus-id]");
        if (first?.dataset.focusId) focusById(first.dataset.focusId,{silent:true});
      }
      return;
    }
    const prev = homeSection.peek();
    if (contentRef.current) sectionScroll.set(prev, contentRef.current.scrollTop);
    const curFocus = focusedId.peek();
    if (curFocus && !curFocus.startsWith("dock:") && !curFocus.startsWith("top:")) {
      sectionFocus.set(prev, curFocus);
    }
    if (consoleLayout && homeSection.value === "inicio") {
      homeTarget.current = focusedId.peek();
      homeGame.current = stageGameId.peek();
    }
    if (consoleLayout && id === "inicio") stageGameId.value = homeGame.current;
    if (lumen && !nextFocus.current && consoleTab(true,id) === "welcome" &&
        (id === "welcome" || focusedId.peek()?.startsWith("more:"))) nextFocus.current = `more:${id}`;
    homeSection.value = id;
    rememberInGroup(entry.key, "dock", `dock:${id}`);
    soundEngine.playCategory();
  };

  useLayoutEffect(() => {
    if (consoleLayout) return;
    const el = contentRef.current;
    if (!el) return;
    const savedScroll = sectionScroll.get(section) ?? 0;
    el.scrollTop = savedScroll;
  }, [consoleLayout, section]);

  useEffect(() => {
    rememberInGroup(entry.key, "dock", `dock:${homeSection.value}`);
  }, [entry.key]);
  useEffect(() => () => window.clearTimeout(switchTimer.current), []);

  useScreenActions((action) => {
    if (action === "lb" || action === "rb") {
      if (consoleLayout) {
        const next = stepConsoleTab(lumen,homeSection.peek(),action === "rb" ? 1 : -1);
        if (activeScreenRoot()?.querySelector(".pad-header nav [data-focused]")) nextFocus.current = `dock:${next}`;
        setSection(next);
        return true;
      }
      const i = Math.max(0,HOME_SECTIONS.findIndex((s) => s.id === homeSection.value));
      const next = HOME_SECTIONS[(i + (action === "rb" ? 1 : -1) + HOME_SECTIONS.length) % HOME_SECTIONS.length];
      setSection(next.id);
      focusById(`dock:${next.id}`, { silent: true });
      return true;
    }
    if (lumen && consoleTab(true,section) === "welcome") {
      const onSubnav = focusedId.peek()?.startsWith("more:");
      if (onSubnav && action === "up") return focusById("dock:welcome",{dir:"up"});
      if (focusedId.peek() === "dock:welcome" && action === "down") return focusById(`more:${section}`,{dir:"down"});
      if (action === "back" && !onSubnav && !focusedId.peek()?.startsWith("dock:")) {
        return focusById(`more:${section}`);
      }
    }
    if (action === "back" && homeSection.value !== "inicio") {
      setSection("inicio");
      if (!consoleLayout) focusById("dock:inicio", { silent: true });
      return true;
    }
    return false;
  });

  const inSubpage = lumen && consoleTab(true,section) === "welcome" &&
    !focusedId.value?.startsWith("more:") && !focusedId.value?.startsWith("dock:");
  useHints(consoleLayout && section !== "inicio" ? [
    { action:"back", label:inSubpage ? t("nav.more") : t("nav.home") }, { action:"start", label:t("common.menu") },
  ] : [
    { action: "search", label: t("common.search") },
    { action: "start", label: t("common.menu") },
  ]);

  if (consoleLayout) {
    const Content = CONTENT[section] ?? Inicio;
    const home = section === "inicio" && !empty;
    return <ConsoleFrame lumen={lumen} section={section} openSection={setSection}>
      {home ? <ConsoleHome lumen={lumen} openSection={setSection} /> :
        <main key={section} class="console-page" data-focus-region="content" data-scroll-pad-y="1.4rem">
          {section === "biblioteca" ? <ConsoleLibrary lumen={lumen} openSection={setSection} /> :
            section === "welcome" ? <Welcome openSection={setSection} /> : <Content />}
        </main>}
    </ConsoleFrame>;
  }
  const Content = section === "inicio" && covers ? CoverInicio : section === "inicio" && nuke && !empty ? NukeInicio : (CONTENT[section] ?? Inicio);
  return (
    <div class={`home${covers ? " home-covers" : nuke ? " home-nuke" : ""}`}>
      <TopBar
        onOpenProfile={() => pushScreen("profile")}
        onOpenFriends={() => pushScreen("friends")}
        onOpenNotifications={() => pushScreen("profile", { section: "notificacoes" })}
      />
      <main
        class="home-content"
        ref={contentRef}
        data-section={section}
        data-focus-region="content"
        data-scroll-pad-y="4.5rem"
        onScroll={(e) => {
          sectionScroll.set(section, e.currentTarget.scrollTop);
        }}
      >
        <Content key={section} />
      </main>
      <Dock
        sections={HOME_SECTIONS}
        active={section}
        onFocusSection={(id) => {
          window.clearTimeout(switchTimer.current);
          switchTimer.current = window.setTimeout(() => setSection(id), 140);
        }}
        onEnterSection={(id) => {
          window.clearTimeout(switchTimer.current);
          setSection(id);
          // Move into the content: restore the last focused item of the section, else its first focusable.
          window.requestAnimationFrame(() => {
            const remembered = sectionFocus.get(id);
            if (remembered && focusById(remembered, { scroll: false })) return;
            const first = contentRef.current?.querySelector<HTMLElement>("[data-focus-id]");
            if (first?.dataset.focusId) focusById(first.dataset.focusId);
          });
        }}
      />
    </div>
  );
}
