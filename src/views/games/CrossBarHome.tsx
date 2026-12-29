import { useEffect, useLayoutEffect, useMemo, useRef } from "preact/hooks";
import {
  AppWindow,
  Bell,
  BookOpen,
  Compass,
  Download,
  Gamepad2,
  Headphones,
  Images,
  Joystick,
  Layers,
  LibraryBig,
  MonitorPlay,
  Music,
  Newspaper,
  Palette,
  RefreshCw,
  Settings,
  Sofa,
  Trophy,
  UserRound,
  Users,
  Volume2,
  WandSparkles,
  Wrench,
} from "lucide-preact";
import type { GameRecord } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import { compareLocale, locale, t, type TranslationKey } from "../../i18n";
import { useScreenActions } from "../../nav/dispatch";
import { focusById, focusedId, useFocusable } from "../../nav/focus";
import { pushScreen, topScreen } from "../../nav/router";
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
import { presetFilters } from "../../state/catalog";
import { steamActive } from "../../state/steam";
import { iconStroke } from "../../ui/controls";
import { useHints } from "../../ui/hints";
import { openEditMedia, openGameOptions, playGame, scanLibraries } from "./gameActions";
import { Clip, useGameClip } from "../downloads/catalogUi";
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

const XB_CATEGORY_DEFS: Array<{ id: string; labelKey: TranslationKey; icon: Icon }> = [
  { id: "inicio", labelKey: "nav.games", icon: Gamepad2 },
  { id: "baixar", labelKey: "nav.getGames", icon: Download },
  { id: "conquistas", labelKey: "nav.achievements", icon: Trophy },
  { id: "voice", labelKey: "nav.voice", icon: Headphones },
  { id: "midia", labelKey: "nav.media", icon: Images },
  { id: "apps", labelKey: "nav.apps", icon: AppWindow },
  { id: "ajustes", labelKey: "nav.settings", icon: Settings },
];

export const XB_CATEGORIES: XbCategory[] = XB_CATEGORY_DEFS.map((c) => ({
  id: c.id,
  icon: c.icon,
  get label() {
    return t(c.labelKey);
  },
}));

/** The dock's "biblioteca" is part of "Jogos" here. */
export function crossBarCategory(section: string): string {
  return XB_CATEGORIES.some((c) => c.id === section) ? section : "inicio";
}

/** Last item focused and scroll position in each category, to come back to it. */
const lastInCategory = new Map<string, string>();
const scrollByCategory = new Map<string, number>();

function gameMeta(g: GameRecord): string {
  const parts = [g.platformLabel || providerDisplayName(g.provider)];
  if (playTime(g) > 0) parts.push(t("home.playedTime", { time: formatPlayTime(playTime(g)) }));
  const pct = achievementPct(g);
  if (pct !== null) parts.push(t("home.achievementsPct", { pct }));
  return parts.join(" · ");
}

function itemsFor(category: string): XbItem[] {
  const settingsItem = (section: string, title: string, meta: string, icon: Icon): XbItem => ({
    id: `xb:cfg:${section}`,
    title,
    meta,
    icon,
    hintConfirm: t("common.open"),
    onConfirm: () => pushScreen("settings", { section }),
  });
  switch (category) {
    case "inicio": {
      const list = [...libraryGames.value].sort(
        // `lastPlayed` also counts play in Steam and other stores, like the other layouts.
        (a, b) => (lastPlayed(b) ?? 0) - (lastPlayed(a) ?? 0) || compareLocale(a.sortKey, b.sortKey),
      );
      const activeDownloads = activeDownloadsCount.value;
      const getRow: XbItem = { id: "xb:get", title: t("nav.getGames"), meta: t("getGames.body"), icon: Download, hintConfirm: t("common.open"), onConfirm: () => (homeSection.value = "baixar") };
      const downloadsRow: XbItem = {
        id: "xb:downloads",
        title: t("home.downloadsCount", { count: activeDownloads }),
        meta: t("home.downloadsMeta"),
        icon: Download,
        hintConfirm: t("common.open"),
        onConfirm: () => pushScreen("downloads"),
      };
      if (list.length === 0) {
        return [
          {
            id: "xb:scan",
            title: isScanning.value ? t("home.scanningTitle") : t("home.scanGames"),
            meta: t("home.scanGamesMeta"),
            icon: RefreshCw,
            onConfirm: () => void scanLibraries(),
          },
          getRow,
        ];
      }
      return [...(activeDownloads ? [downloadsRow] : []), ...list.map((g) => ({
        id: `xb:g:${g.id}`,
        title: g.title,
        meta: gameMeta(g),
        icon: Gamepad2,
        art: resolveGameArtwork(g, "card"),
        game: g,
        hintConfirm: t("common.play"),
        onConfirm: () => void playGame(g),
      }))];
    }
    case "baixar": {
      const go = (id: string, title: string, meta: string, icon: Icon, section: string, before?: () => void): XbItem => ({
        id: `xb:get:${id}`, title, meta, icon, hintConfirm: t("common.open"),
        onConfirm: () => {
          before?.();
          pushScreen("downloads", { section });
        },
      });
      const running = activeDownloadsCount.value + steamActive.value.length;
      return [
        go("explore", t("getGames.explore"), t("getGames.body"), Compass, "discover"),
        go("couch", t("explore.couch"), t("getGames.couch"), Sofa, "discover", () => presetFilters({ players: 2 })),
        go("steam", t("getGames.steamTitle"), t("getGames.steam"), LibraryBig, "steam"),
        go("recomps", t("recomp.title"), t("getGames.recomp"), WandSparkles, "recomps"),
        go("classics", t("getGames.classicsTitle"), t("getGames.classics"), Joystick, "discover", () => presetFilters({ mode: "consoles" })),
        go("queue", running ? t("home.downloadsCount", { count: running }) : t("downloads.nav.queue"), t("home.downloadsMeta"), Download, "queue"),
        go("sources", t("downloads.mySources"), t("downloads.mySourcesDesc"), Layers, "sources"),
      ];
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
          title: t("home.overview"),
          meta: total > 0 ? t("home.unlockedOfTotal", { unlocked, total }) : t("home.steamAndRa"),
          icon: Trophy,
          hintConfirm: t("common.open"),
          onConfirm: () => pushScreen("achievements"),
        },
        ...summaries.map((s) => {
          const g = gamesById.get(s.gameId);
          return {
            id: `xb:ach:${s.gameId}`,
            title: s.gameTitle,
            meta: `${t("common.xOfY", { current: s.unlocked, total: s.total })} · ${Math.round((s.unlocked / s.total) * 100)}%`,
            icon: Trophy,
            art: resolveGameArtwork(g, "card"),
            hintConfirm: t("home.viewAchievements"),
            onConfirm: () => pushScreen("achievements", { gameId: s.gameId }, { single: false }),
          };
        }),
      ];
    }
    case "voice": {
      if (!connected.value) {
        return [settingsItem("contas", t("home.signInFriendoVoice"), t("home.signInFriendoVoiceMeta"), Headphones)];
      }
      return [
        {
          id: "xb:friends",
          title: t("nav.friends"),
          meta: t("home.onlineCount", { count: friendsOnline.value.length }),
          icon: Users,
          hintConfirm: t("common.open"),
          onConfirm: () => pushScreen("friends"),
        },
        ...guilds.value.map((g) => ({
          id: `xb:guild:${g.id}`,
          title: g.name,
          meta: t("home.channelsAndVoice"),
          icon: Headphones,
          art: g.iconUrl ?? undefined,
          hintConfirm: t("common.open"),
          onConfirm: () => pushScreen("guild", { guildId: g.id }),
        })),
        {
          id: "xb:profile",
          title: t("home.profileAndNotifs"),
          meta: t("home.profileAndNotifsMeta"),
          icon: UserRound,
          hintConfirm: t("common.open"),
          onConfirm: () => pushScreen("profile"),
        },
      ];
    }
    case "midia":
      return [
        { id: "xb:music", title: t("nav.music"), meta: t("home.musicMeta"), icon: Music, hintConfirm: t("common.open"), onConfirm: () => pushScreen("music") },
        { id: "xb:gallery", title: t("home.capturesAndVideos"), meta: t("home.galleryMeta"), icon: Images, hintConfirm: t("common.open"), onConfirm: () => pushScreen("gallery") },
        { id: "xb:news", title: t("nav.news"), meta: t("home.newsMeta"), icon: Newspaper, hintConfirm: t("common.open"), onConfirm: () => pushScreen("news") },
      ];
    case "apps": {
      const list = appEntries.value;
      if (list.length === 0) {
        return [
          {
            id: "xb:apps:scan",
            title: t("home.scanApps"),
            meta: t("home.scanAppsMeta"),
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
        hintConfirm: t("common.open"),
        onConfirm: () => void playGame(g),
      }));
    }
    default:
      return [
        settingsItem("aparencia", t("settings.section.aparencia"), t("home.settingsAppearanceMeta"), Palette),
        settingsItem("tela", t("settings.section.tela"), t("home.settingsDisplayMeta"), MonitorPlay),
        settingsItem("som", t("settings.section.som"), t("home.settingsSoundMeta"), Volume2),
        settingsItem("controle", t("settings.section.controle"), t("home.settingsControllerMeta"), Gamepad2),
        settingsItem("bibliotecas", t("settings.section.bibliotecas"), t("home.settingsLibrariesMeta"), LibraryBig),
        settingsItem("fontes", t("settings.section.fontes"), t("home.settingsSourcesMeta"), Layers),
        settingsItem("contas", t("settings.section.contas"), t("home.settingsAccountsMeta"), UserRound),
        settingsItem("notificacoes", t("settings.section.notificacoes"), t("home.settingsNotifsMeta"), Bell),
        settingsItem("sistema", t("settings.section.sistema"), t("home.settingsSystemMeta"), Wrench),
        settingsItem("dicas", t("settings.section.dicas"), t("home.settingsHintsMeta"), BookOpen),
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
      data-hint-confirm={item.hintConfirm ?? t("common.open")}
      data-hint-options={g ? t("common.options") : undefined}
      data-hint-select={g ? t("tile.editMedia") : undefined}
    >
      <span class="xb-thumb">{item.art ? <img src={item.art} alt="" loading="lazy" /> : <I strokeWidth={iconStroke()} />}</span>
      <span class="xb-text">
        <span class="xb-title">{item.title}</span>
        {item.meta && <span class="xb-meta">{item.meta}</span>}
      </span>
    </div>
  );
}

export function CrossBarHome({ entry }: ScreenProps) {
  const category = crossBarCategory(homeSection.value);
  const index = XB_CATEGORIES.findIndex((c) => c.id === category);
  const active = topScreen.value.key === entry.key;
  const items = useMemo(() => itemsFor(category), [
    category,
    locale.value,
    libraryGames.value,
    achievements.value,
    appEntries.value,
    guilds.value,
    connected.value,
    friendsOnline.value,
    isScanning.value,
    activeDownloadsCount.value,
    steamActive.value,
  ]);
  const focusedItem = items.find((i) => i.id === focusedId.value) ?? null;
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (connected.value && guilds.value.length === 0) void loadGuilds();
  }, [connected.value]);

  // Coming to a category: restore its last item and scroll position.
  const want = lastInCategory.get(category);
  const startId =
    want && items.some((i) => i.id === want)
      ? want
      : (category === "inicio" ? items.find((i) => i.game)?.id : undefined) ?? items[0]?.id;
  useLayoutEffect(() => {
    if (listRef.current) listRef.current.scrollTop = scrollByCategory.get(category) ?? 0;
  }, [category]);
  useEffect(() => {
    const id = startId;
    if (id) window.requestAnimationFrame(() => focusById(id, { silent: true, scroll: false }));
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
    { action: "lb", label: t("nav.category") },
    { action: "search", label: t("common.search") },
    { action: "start", label: t("common.menu") },
  ]);

  const previewGame = category === "inicio" ? focusedItem?.game ?? null : null;
  const preview = previewGame ? resolveGameArtwork(previewGame, "hero") : undefined;
  const clip = useGameClip(previewGame, { active: active && category === "inicio", delayMs: 650 });
  return (
    <div class="home xb" data-category={category}>
      <TopBar
        onOpenProfile={() => pushScreen("profile")}
        onOpenFriends={() => pushScreen("friends")}
        onOpenNotifications={() => pushScreen("profile", { section: "notificacoes" })}
      />
      {(preview || clip) && (
        <div class="xb-preview" key={previewGame?.id ?? preview} style={preview ? { backgroundImage: `url("${preview}")` } : undefined} aria-hidden="true">
          {clip && <Clip key={`${previewGame?.id}:${clip}`} src={clip} paused={!active} class="xb-preview-clip" />}
        </div>
      )}
      <nav class="xb-bar" aria-label={t("nav.categories")} style={{ "--xb-index": String(index) }}>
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
      <div
        class="xb-list"
        ref={listRef}
        key={category}
        data-focus-region="content"
        data-scroll-pad-y="9rem"
        onScroll={(e) => {
          scrollByCategory.set(category, e.currentTarget.scrollTop);
        }}
      >
        {items.map((it) => (
          <XbRow key={it.id} item={it} category={category} autoFocus={it.id === startId} />
        ))}
      </div>
    </div>
  );
}
