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
import { useScreenActions } from "../../nav/dispatch";
import { activeScreenRoot, focusedId, focusById, rememberInGroup } from "../../nav/focus";
import { pushScreen } from "../../nav/router";
import { soundEngine } from "../../audio/soundEngine";
import {
  appEntries,
  compactLibrary,
  type GameSortMode,
  favoriteGames,
  filteredGames,
  formatPlayTime,
  gameSortMode,
  games,
  isScanning,
  libraryGames,
  providerDisplayName,
  recentGames,
  resolveGameArtwork,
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
import { FACTORY_THEMES } from "../../theme/manifest";
import { AchievementsOverview } from "./Achievements";
import { MediaSection } from "../media/MediaScreens";
import { FriendsPlayingShelf, VoiceSection } from "../social/SocialScreens";
import { CrossBarHome } from "./CrossBarHome";
import { Action, ConsoleFrame, ConsoleHome, Welcome, consoleTab, stepConsoleTab } from "./ConsoleHome";
import { BubbleHome } from "./BubbleHome";
import { NukeInicio } from "./NukeHome";
import { achievementPct, lastPlayed, playTime } from "../../state/gameStats";

export const HOME_SECTIONS: DockSection[] = [
  { id: "inicio", label: "Início", icon: House },
  { id: "biblioteca", label: "Biblioteca", icon: LibraryBig },
  { id: "conquistas", label: "Conquistas", icon: Trophy },
  { id: "voice", label: "Friendo Voice", icon: Headphones },
  { id: "midia", label: "Mídia", icon: Images },
  { id: "apps", label: "Apps", icon: AppWindow },
  { id: "ajustes", label: "Ajustes", icon: Settings },
];

/** Open dock section (module state so Guide / START can bring the user back to Início). */
export const homeSection = signal<string>("inicio");

function tileHandlers(game: GameRecord) {
  return {
    hintConfirm: "Jogar",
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
  return (
    <section class="hero glass">
      {hero && <div class="hero-art" style={{ backgroundImage: `url("${hero}")` }} />}
      <div class="hero-text">
        <span class="t-label">{played ? "Continuar jogando" : "Comece por aqui"}</span>
        {logo ? <img class="hero-logo" src={logo} alt={game.title} /> : <h1 class="t-hero">{game.title}</h1>}
        <div class="hero-meta">
          <span>{played ? `${formatPlayTime(playTime(game))} jogadas` : "Ainda não jogado"}</span>
          {pct !== null && <span>{pct}% das conquistas</span>}
          <span>{game.platformLabel || providerDisplayName(game.provider)}</span>
        </div>
        <div class="hero-actions">
          <Button id="hero:play" group="hero" label="Jogar" icon={Play} variant="primary" autoFocus onConfirm={() => void playGame(game)} onFocus={stage} />
          <Button id="hero:details" group="hero" label="Detalhes" icon={Info} onConfirm={() => openGameDetails(game)} onFocus={stage} />
        </div>
      </div>
    </section>
  );
}

function EmptyLibrary() {
  return (
    <section class="empty glass">
      <LibraryBig class="big" strokeWidth={iconStroke()} />
      <h1 class="t-section">{isScanning.value ? "Procurando seus jogos…" : "Nenhum jogo por aqui ainda"}</h1>
      <p class="t-body" style={{ margin: 0, color: "var(--text-dim)" }}>
        O launcher encontra jogos da Steam, Epic, Xbox, GOG, EA, Ubisoft, Battle.net, emuladores e C:\Games.
      </p>
      <div class="hero-actions">
        <Button id="empty:scan" label="Procurar jogos" icon={RefreshCw} variant="primary" autoFocus onConfirm={() => void scanLibraries()} />
        <Button id="empty:downloads" label="Downloads" icon={Download} onConfirm={() => pushScreen("downloads")} />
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
        <Shelf title="Jogados recentemente">
          {recent.slice(1).map((g) => (
            <Tile key={g.id} id={`rec:${g.id}`} group="shelf-recent" game={g} {...tileHandlers(g)} />
          ))}
        </Shelf>
      )}
      <Shelf title="Favoritos" count={favorites.length || undefined} empty="Aperte X em um jogo e escolha Favoritar.">
        {favorites.map((g) => (
          <Tile key={g.id} id={`fav:${g.id}`} group="shelf-fav" game={g} {...tileHandlers(g)} />
        ))}
      </Shelf>
      <Shelf title="Adicionados recentemente">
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
const SORTS: Array<{ id: GameSortMode; label: string }> = [
  { id: "recent", label: "Recentes" },
  { id: "title", label: "A–Z" },
  { id: "playtime", label: "Tempo de jogo" },
  { id: "achievements", label: "Conquistas" },
  { id: "rating", label: "Minha nota" },
];

type Collection = "all" | "favorites" | "played";

function ConsoleLibrary({ lumen, openSection }: { lumen: boolean; openSection: (id: string) => void }) {
  const [collection, setCollection] = useState<Collection>("all");
  const compact = compactLibrary.value;
  const grid = useRef<HTMLDivElement>(null);
  const games = libraryGames.value;
  const sources = useMemo(() => ["all" as const, ...new Set(games.map(g => g.provider))], [games]);
  const source = selectedProviderFilter.value;
  const sort = SORTS.find(s => s.id === gameSortMode.value) ?? SORTS[0];
  const groups = [
    { id:"all", label:lumen ? "Sua coleção" : "Todos os jogos", icon:Gamepad2, count:games.length },
    { id:"favorites", label:"Favoritos", icon:Star, count:games.filter(g => g.favorite).length },
    { id:"played", label:"Histórico", icon:Clock3, count:games.filter(g => lastPlayed(g) || playTime(g)).length },
  ] as const;
  const selection = useMemo(() => {
    if (collection === "all") return filteredGames;
    return computed(() => filteredGames.value.filter(g =>
      collection === "favorites" ? g.favorite : lastPlayed(g) || playTime(g)));
  }, [collection]);
  const list = selection.value;
  const store = source === "all" ? "Todas as lojas" : providerDisplayName(source);
  const activeDownloads = activeDownloadsCount.value;
  useLayoutEffect(() => {
    if (grid.current) grid.current.scrollTop = 0;
  }, [source, sort.id, collection, compact]);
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
  const tabs = <nav class="collection-tabs" aria-label="Coleções" data-focus-region="collections">
    {groups.map(({id,label,icon:Icon,count}) =>
      <Action key={id} id={`collection:${id}`} current={collection === id} name={label} run={() => {
        setCollection(id);
        selectedProviderFilter.value = "all";
      }}>
        {!lumen && <Icon />}<span>{label}</span>{!lumen && <small>{count}</small>}
      </Action>)}
    {!lumen && <>
      <Action id="collection:apps" name="Aplicativos" run={() => openSection("apps")}><AppWindow />Aplicativos<small>{appEntries.value.length}</small></Action>
      <Action id="collection:manage" name="Gerenciar biblioteca" run={() => pushScreen("settings",{section:"bibliotecas"})}><Settings />Gerenciar</Action>
    </>}
  </nav>;
  const actions = <div class="collection-actions" data-focus-region="tools">
    <Action id="flt:source" name={`Loja, ${store}`} run={() => {
      selectedProviderFilter.value = sources[(sources.indexOf(source) + 1) % sources.length];
    }}><ListFilter /><span>{store}</span></Action>
    <Action id="flt:sort" name={`Ordenar por ${sort.label}`} run={() => {
      gameSortMode.value = SORTS[(SORTS.indexOf(sort) + 1) % SORTS.length].id;
    }}><ArrowDownAZ /><span>{sort.label}</span></Action>
    <Action id="flt:lists" name="Listas e armazenamento" run={() => pushScreen("organizer")}><LibraryBig /><span>Listas</span></Action>
    <Action id="flt:downloads" name="Downloads" run={() => pushScreen("downloads")}><Download /><span>{activeDownloads ? `Downloads (${activeDownloads})` : "Downloads"}</span></Action>
    {list.length > 0 && <Action id="flt:pick" name="Sortear jogo" run={() => openGamePicker(selection)}><Dices /><span>Sortear</span></Action>}
    <Action id="flt:size" name={compact ? "Aumentar capas" : "Diminuir capas"} run={() => { compactLibrary.value = !compact; }}>
      <Grid2X2 /><span>{compact ? "Compacta" : "Padrão"}</span>
    </Action>
  </div>;
  return <div class="console-library" data-compact={compact}>
    {tabs}
    <div class="collection-body">
      <div class="collection-heading" style={{ flexWrap: "wrap" }}>
        <h1>{lumen ? "Biblioteca de jogos" : "Meus jogos"}</h1>
        <span>{list.length} {list.length === 1 ? "jogo" : "jogos"}</span>
        {actions}
      </div>
      <div ref={grid} class="collection-grid" data-focus-region="games" data-scroll-pad-y="1rem">
        {list.map((g,i) => <Tile key={g.id} id={`lib:${g.id}`} group="lib-grid" autoFocus={i===0} game={g} {...tileHandlers(g)} />)}
        {!list.length && <div class="collection-empty">
          <p>{source !== "all" ? `Nenhum jogo de ${store} nesta seleção.` : collection === "favorites"
            ? "Abra as opções de um jogo e escolha Favoritar." : "Os jogos que você abrir aparecerão aqui."}</p>
          <Button id="lib:reset" label="Mostrar todos" onConfirm={() => { setCollection("all"); selectedProviderFilter.value = "all"; }} />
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
  const sort = SORTS.find((s) => s.id === gameSortMode.value) ?? SORTS[0];
  const activeDownloads = activeDownloadsCount.value;

  if (visible.length === 0) return <EmptyLibrary />;
  return (
    <>
      <div class="section-head">
        <h1 class="t-section">Biblioteca</h1>
        <Button id="lib:lists" icon={LibraryBig} label="Listas e armazenamento" onConfirm={() => pushScreen("organizer")} />
        <Button id="lib:downloads" icon={Download} label={activeDownloads ? `Downloads (${activeDownloads})` : "Downloads"} onConfirm={() => pushScreen("downloads")} />
        <Button id="lib:search" icon={Search} label="Buscar jogo" onConfirm={() => pushScreen("search")} />
        {list.length > 0 && <Button id="lib:pick" icon={Dices} label="Escolhe por mim" onConfirm={() => openGamePicker(filteredGames)} />}
        <span class="t-caption t-num">{list.length} jogos</span>
      </div>
      <div class="section-head" role="toolbar" aria-label="Filtros">
        <Chip
          id="flt:all"
          group="lib-filters"
          label="Todos"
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
          label={`Ordenar: ${sort.label}`}
          hint="Mudar ordem"
          onConfirm={() => {
            const i = SORTS.findIndex((s) => s.id === sort.id);
            gameSortMode.value = SORTS[(i + 1) % SORTS.length].id;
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
        title="Apps"
        text="Discord, Spotify, navegadores e o app do Friendo Voice aparecem aqui quando estão instalados, separados dos jogos."
      >
        <Button id="apps:scan" label="Procurar apps" icon={RefreshCw} variant="primary" onConfirm={() => void scanLibraries()} />
      </SectionCard>
    );
  }
  return (
    <>
      <div class="section-head">
        <h1 class="t-section">Apps</h1>
        <span class="t-caption t-num">{list.length}</span>
      </div>
      <div class="grid">
        {list.map((g) => (
          <Tile key={g.id} id={`app:${g.id}`} group="apps-grid" game={g} {...tileHandlers(g)} hintConfirm="Abrir" />
        ))}
      </div>
    </>
  );
}

function Ajustes() {
  const theme = FACTORY_THEMES.find((t) => t.id === settings.value.themeId)?.name ?? "Palco";
  const open = (section: string) => pushScreen("settings", { section });
  return (
    <div class="section-pad">
      <div class="section-head" style={{ padding: "1rem 0 0.5rem" }}>
        <h1 class="t-section">Ajustes</h1>
      </div>
      <div class="settings-grid">
        <ActionRow id="cfg:aparencia" icon={Palette} label="Aparência" desc={`Tema ${theme}, cores e layout`} onConfirm={() => open("aparencia")} />
        <ActionRow id="cfg:tela" icon={MonitorPlay} label="Tela" desc="Tela cheia, área segura da TV, descanso" onConfirm={() => open("tela")} />
        <ActionRow id="cfg:som" icon={Volume2} label="Som" desc="Efeitos, música e volume" onConfirm={() => open("som")} />
        <ActionRow id="cfg:controle" icon={Gamepad2} label="Controle" desc="Botões, troca A/B, Guide no jogo" onConfirm={() => open("controle")} />
        <ActionRow id="cfg:bibliotecas" icon={LibraryBig} label="Bibliotecas" desc="Lojas, pastas de ROMs e emuladores" onConfirm={() => open("bibliotecas")} />
        <ActionRow id="cfg:contas" icon={UserRound} label="Contas" desc="Friendo Voice, RetroAchievements, Steam" onConfirm={() => open("contas")} />
        <ActionRow id="cfg:notificacoes" icon={Bell} label="Notificações" desc="Avisos e não perturbe" onConfirm={() => open("notificacoes")} />
        <ActionRow id="cfg:sistema" icon={Wrench} label="Sistema" desc="Modo Gamer, backup e atualizações" onConfirm={() => open("sistema")} />
        <ActionRow id="cfg:dicas" icon={BookOpen} label="Dicas" desc="Como o launcher funciona" onConfirm={() => open("dicas")} />
      </div>
    </div>
  );
}

/** Capas (iiSU): one big row of portrait covers; the focused one grows and its art fills the back. */
function CoverInicio() {
  const list = useMemo(
    () => [...libraryGames.value].sort((a, b) => (lastPlayed(b) ?? 0) - (lastPlayed(a) ?? 0) || a.sortKey.localeCompare(b.sortKey)),
    [libraryGames.value],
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
          <span>{time > 0 ? `${formatPlayTime(time)} jogadas` : "Ainda não jogado"}</span>
          {pct !== null && <span>{pct}% das conquistas</span>}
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
  return <GridDockHome {...props} layout={layout} />;
}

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
    contentRef.current?.scrollTo({ top: 0 });
  };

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
    { action:"back", label:inSubpage ? "Mais" : "Início" }, { action:"start", label:"Menu" },
  ] : [
    { action: "search", label: "Buscar" },
    { action: "start", label: "Menu" },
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
      <main class="home-content" ref={contentRef} data-section={section} data-focus-region="content" data-scroll-pad-y="4.5rem">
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
          // Move into the content: the first focusable item of the section.
          window.requestAnimationFrame(() => {
            const first = contentRef.current?.querySelector<HTMLElement>("[data-focus-id]");
            if (first?.dataset.focusId) focusById(first.dataset.focusId);
          });
        }}
      />
    </div>
  );
}
