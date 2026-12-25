import { useEffect, useMemo, useRef } from "preact/hooks";
import {
  AppWindow,
  Bell,
  BookOpen,
  Download,
  Gamepad2,
  Headphones,
  Images,
  LibraryBig,
  MonitorPlay,
  Music,
  Newspaper,
  Palette,
  RefreshCw,
  Settings,
  Trophy,
  UserRound,
  Users,
  Volume2,
  Wrench,
} from "lucide-preact";
import type { GameRecord } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import { useScreenActions } from "../../nav/dispatch";
import { focusById, focusedId, useFocusable } from "../../nav/focus";
import { pushScreen } from "../../nav/router";
import { soundEngine } from "../../audio/soundEngine";
import {
  achievements,
  appEntries,
  formatPlayTime,
  isScanning,
  libraryGames,
  providerDisplayName,
  resolveGameArtwork,
} from "../../state/appStore";
import { stageGameId } from "../../shell/stage";
import { connected, friendsOnline, guilds, loadGuilds } from "../../social/socialService";
import { TopBar } from "../../ui/TopBar";
import { activeDownloadsCount } from "../../state/downloads";
import { iconStroke } from "../../ui/controls";
import { useHints } from "../../ui/hints";
import { openEditMedia, openGameOptions, playGame, scanLibraries } from "./gameActions";
import { homeSection } from "./HomeScreen";
import { achievementPct, lastPlayed, playTime } from "../../state/gameStats";

// ============================================================================
// Barra Cruzada (layout of the Onda theme): categories in a horizontal bar,
// the items of the open category in a column under it. ← → (and LB / RB)
// change category, ↑ ↓ walk the column. Same sections as the dock.
// ============================================================================

type Icon = typeof Gamepad2;

interface XbItem {
  id: string;
  title: string;
  meta?: string;
  icon: Icon;
  art?: string;
  game?: GameRecord;
  hintConfirm?: string;
  onConfirm: () => void;
}

interface XbCategory {
  id: string;
  label: string;
  icon: Icon;
}

export const XB_CATEGORIES: XbCategory[] = [
  { id: "inicio", label: "Jogos", icon: Gamepad2 },
  { id: "conquistas", label: "Conquistas", icon: Trophy },
  { id: "voice", label: "Friendo Voice", icon: Headphones },
  { id: "midia", label: "Mídia", icon: Images },
  { id: "apps", label: "Apps", icon: AppWindow },
  { id: "ajustes", label: "Ajustes", icon: Settings },
];

/** The dock's "biblioteca" is part of "Jogos" here. */
export function crossBarCategory(section: string): string {
  return XB_CATEGORIES.some((c) => c.id === section) ? section : "inicio";
}

/** Last item focused in each category, to come back to it. */
const lastInCategory = new Map<string, string>();

function gameMeta(g: GameRecord): string {
  const parts = [g.platformLabel || providerDisplayName(g.provider)];
  if (playTime(g) > 0) parts.push(`${formatPlayTime(playTime(g))} jogadas`);
  const pct = achievementPct(g);
  if (pct !== null) parts.push(`${pct}% das conquistas`);
  return parts.join(" · ");
}

function itemsFor(category: string): XbItem[] {
  const settingsItem = (section: string, title: string, meta: string, icon: Icon): XbItem => ({
    id: `xb:cfg:${section}`,
    title,
    meta,
    icon,
    hintConfirm: "Abrir",
    onConfirm: () => pushScreen("settings", { section }),
  });
  switch (category) {
    case "inicio": {
      const list = [...libraryGames.value].sort(
        // `lastPlayed` also counts play in Steam and other stores, like the other layouts.
        (a, b) => (lastPlayed(b) ?? 0) - (lastPlayed(a) ?? 0) || a.sortKey.localeCompare(b.sortKey),
      );
      const activeDownloads = activeDownloadsCount.value;
      const downloadsRow: XbItem = {
        id: "xb:downloads",
        title: activeDownloads ? `Downloads (${activeDownloads})` : "Downloads",
        meta: "Fila, fontes e descobrir jogos",
        icon: Download,
        hintConfirm: "Abrir",
        onConfirm: () => pushScreen("downloads"),
      };
      if (list.length === 0) {
        return [
          {
            id: "xb:scan",
            title: isScanning.value ? "Procurando seus jogos…" : "Procurar jogos",
            meta: "Steam, Epic, Xbox, GOG, EA, Ubisoft, Battle.net e emuladores",
            icon: RefreshCw,
            onConfirm: () => void scanLibraries(),
          },
          downloadsRow,
        ];
      }
      return [downloadsRow, ...list.map((g) => ({
        id: `xb:g:${g.id}`,
        title: g.title,
        meta: gameMeta(g),
        icon: Gamepad2,
        art: resolveGameArtwork(g, "card"),
        game: g,
        hintConfirm: "Jogar",
        onConfirm: () => void playGame(g),
      }))];
    }
    case "conquistas": {
      const summaries = [...achievements.value].filter((s) => s.total > 0).sort((a, b) => b.completionPct - a.completionPct);
      const unlocked = summaries.reduce((n, s) => n + s.unlocked, 0);
      const total = summaries.reduce((n, s) => n + s.total, 0);
      // One lookup table instead of a full library scan per summary.
      const gamesById = new Map(libraryGames.value.map((g) => [g.id, g] as const));
      return [
        {
          id: "xb:ach:all",
          title: "Visão geral",
          meta: total > 0 ? `${unlocked} de ${total} desbloqueadas` : "Steam e RetroAchievements",
          icon: Trophy,
          hintConfirm: "Abrir",
          onConfirm: () => pushScreen("achievements"),
        },
        ...summaries.map((s) => {
          const g = gamesById.get(s.gameId);
          return {
            id: `xb:ach:${s.gameId}`,
            title: s.gameTitle,
            meta: `${s.unlocked} de ${s.total} · ${Math.round((s.unlocked / s.total) * 100)}%`,
            icon: Trophy,
            art: resolveGameArtwork(g, "card"),
            hintConfirm: "Ver conquistas",
            onConfirm: () => pushScreen("achievements", { gameId: s.gameId }, { single: false }),
          };
        }),
      ];
    }
    case "voice": {
      if (!connected.value) {
        return [settingsItem("contas", "Entrar no Friendo Voice", "Veja servidores, salas de voz e amigos", Headphones)];
      }
      return [
        {
          id: "xb:friends",
          title: "Amigos",
          meta: `${friendsOnline.value.length} online`,
          icon: Users,
          hintConfirm: "Abrir",
          onConfirm: () => pushScreen("friends"),
        },
        ...guilds.value.map((g) => ({
          id: `xb:guild:${g.id}`,
          title: g.name,
          meta: "Canais e salas de voz",
          icon: Headphones,
          art: g.iconUrl ?? undefined,
          hintConfirm: "Abrir",
          onConfirm: () => pushScreen("guild", { guildId: g.id }),
        })),
        {
          id: "xb:profile",
          title: "Perfil e notificações",
          meta: "Status, presença e mascotes",
          icon: UserRound,
          hintConfirm: "Abrir",
          onConfirm: () => pushScreen("profile"),
        },
      ];
    }
    case "midia":
      return [
        { id: "xb:music", title: "Música", meta: "Suas músicas, tocando em todo o launcher", icon: Music, hintConfirm: "Abrir", onConfirm: () => pushScreen("music") },
        { id: "xb:gallery", title: "Capturas e vídeos", meta: "Fotos tiradas durante os jogos", icon: Images, hintConfirm: "Abrir", onConfirm: () => pushScreen("gallery") },
        { id: "xb:news", title: "Notícias", meta: "Dos feeds que você segue", icon: Newspaper, hintConfirm: "Abrir", onConfirm: () => pushScreen("news") },
      ];
    case "apps": {
      const list = appEntries.value;
      if (list.length === 0) {
        return [
          {
            id: "xb:apps:scan",
            title: "Procurar apps",
            meta: "Discord, Spotify, navegadores e o Friendo Voice aparecem aqui",
            icon: RefreshCw,
            onConfirm: () => void scanLibraries(),
          },
        ];
      }
      return list.map((g) => ({
        id: `xb:app:${g.id}`,
        title: g.title,
        meta: providerDisplayName(g.provider),
        icon: AppWindow,
        art: resolveGameArtwork(g, "card"),
        game: g,
        hintConfirm: "Abrir",
        onConfirm: () => void playGame(g),
      }));
    }
    default:
      return [
        settingsItem("aparencia", "Aparência", "Tema, cores e layout", Palette),
        settingsItem("tela", "Tela", "Tela cheia, área segura da TV, descanso", MonitorPlay),
        settingsItem("som", "Som", "Efeitos, música e volume", Volume2),
        settingsItem("controle", "Controle", "Botões, troca A/B, Guide no jogo", Gamepad2),
        settingsItem("bibliotecas", "Bibliotecas", "Lojas, pastas de ROMs e emuladores", LibraryBig),
        settingsItem("contas", "Contas", "Friendo Voice, RetroAchievements, Steam", UserRound),
        settingsItem("notificacoes", "Notificações", "Avisos e não perturbe", Bell),
        settingsItem("sistema", "Sistema", "Modo Gamer, backup e atualizações", Wrench),
        settingsItem("dicas", "Dicas", "Como o launcher funciona", BookOpen),
      ];
  }
}

function XbRow({ item, category, autoFocus }: { item: XbItem; category: string; autoFocus: boolean }) {
  const I = item.icon;
  const g = item.game;
  const { ref, props } = useFocusable<HTMLDivElement>({
    id: item.id,
    group: `xb-${category}`,
    autoFocus,
    onConfirm: item.onConfirm,
    onOptions: g ? () => openGameOptions(g) : undefined,
    onSelect: g ? () => openEditMedia(g) : undefined,
    onFocus: () => {
      lastInCategory.set(category, item.id);
      if (g) stageGameId.value = g.id;
    },
  });
  return (
    <div
      ref={ref}
      {...props}
      class="xb-item"
      role="button"
      aria-label={item.title}
      data-hint-confirm={item.hintConfirm ?? "Abrir"}
      data-hint-options={g ? "Opções" : undefined}
      data-hint-select={g ? "Editar mídia" : undefined}
    >
      <span class="xb-thumb">{item.art ? <img src={item.art} alt="" loading="lazy" /> : <I strokeWidth={iconStroke()} />}</span>
      <span class="xb-text">
        <span class="xb-title">{item.title}</span>
        {item.meta && <span class="xb-meta">{item.meta}</span>}
      </span>
    </div>
  );
}

export function CrossBarHome({ entry: _entry }: ScreenProps) {
  const category = crossBarCategory(homeSection.value);
  const index = XB_CATEGORIES.findIndex((c) => c.id === category);
  const items = useMemo(() => itemsFor(category), [
    category,
    libraryGames.value,
    achievements.value,
    appEntries.value,
    guilds.value,
    connected.value,
    friendsOnline.value,
    isScanning.value,
    activeDownloadsCount.value,
  ]);
  const focusedItem = items.find((i) => i.id === focusedId.value) ?? null;
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (connected.value && guilds.value.length === 0) void loadGuilds();
  }, [connected.value]);

  // Coming to a category: its last item, or the first game (keeping Downloads one tap up).
  const want = lastInCategory.get(category);
  const startId =
    want && items.some((i) => i.id === want)
      ? want
      : (category === "inicio" ? items.find((i) => i.game)?.id : undefined) ?? items[0]?.id;
  useEffect(() => {
    const id = startId;
    if (id) window.requestAnimationFrame(() => focusById(id, { silent: true }));
    listRef.current?.scrollTo?.({ top: 0 });
  }, [category]);

  const go = (delta: number) => {
    const next = index + delta;
    if (next < 0 || next >= XB_CATEGORIES.length) return;
    homeSection.value = XB_CATEGORIES[next].id;
    soundEngine.playCategory();
  };

  useScreenActions((action) => {
    // ← → change category only from the item column: in the top bar they move
    // between profile, friends and notifications.
    const inColumn = focusedId.value?.startsWith("xb:") ?? false;
    if (action === "lb" || (action === "left" && inColumn)) {
      go(-1);
      return true;
    }
    if (action === "rb" || (action === "right" && inColumn)) {
      go(1);
      return true;
    }
    if (action === "back" && category !== "inicio") {
      homeSection.value = "inicio";
      soundEngine.playCategory();
      return true;
    }
    return false;
  });

  useHints([
    { action: "lb", label: "Categoria" },
    { action: "search", label: "Buscar" },
    { action: "start", label: "Menu" },
  ]);

  const preview = focusedItem?.game ? resolveGameArtwork(focusedItem.game, "hero") : undefined;
  return (
    <div class="home xb" data-category={category}>
      <TopBar
        onOpenProfile={() => pushScreen("profile")}
        onOpenFriends={() => pushScreen("friends")}
        onOpenNotifications={() => pushScreen("profile", { section: "notificacoes" })}
      />
      {preview && <div class="xb-preview" key={preview} style={{ backgroundImage: `url("${preview}")` }} aria-hidden="true" />}
      <nav class="xb-bar" aria-label="Categorias" style={{ "--xb-index": String(index) }}>
        {XB_CATEGORIES.map((c, i) => {
          const I = c.icon;
          return (
            <button
              key={c.id}
              type="button"
              tabIndex={-1}
              class="xb-cat"
              aria-current={i === index ? "page" : undefined}
              data-dist={String(Math.min(3, Math.abs(i - index)))}
              onClick={() => {
                homeSection.value = c.id;
                soundEngine.playCategory();
              }}
            >
              <I strokeWidth={iconStroke()} />
              <span class="xb-cat-label">{c.label}</span>
            </button>
          );
        })}
      </nav>
      <div class="xb-list" ref={listRef} key={category} data-focus-region="content" data-scroll-pad-y="9rem">
        {items.map((it) => (
          <XbRow key={it.id} item={it} category={category} autoFocus={it.id === startId} />
        ))}
      </div>
    </div>
  );
}
