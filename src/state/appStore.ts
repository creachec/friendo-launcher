import { searchGames } from "./search";
import { rememberUndo } from "./undo";
import { computed, effect, signal } from "@preact/signals";
import * as api from "../api/tauri";
import { applyLanguageSetting, compareLocale, formatNumber, localizeError, setSystemLocale, t } from "../i18n";
import { pushToast } from "../ui/toast";
import { soundEngine } from "../audio/soundEngine";
import {
  applyThemePreset,
  BUILTIN_THEME_PRESETS,
} from "../theme/presets";
import { legacyPresetFor, resolveTheme, type ResolvedTheme } from "../theme/manifest";
import { resolveBindings, type Bindings } from "../nav/remap";
import type {
  ActiveGameSession,
  DashNotification,
  DirectMessage,
  EmulatorProfile,
  FriendEntry,
  GameAchievementsSummary,
  GameCollection,
  GameProviderId,
  GameRecord,

  LyricsLine,
  MediaGalleryItem,
  ModoGamerStatus,
  MusicTrack,
  NetplayRoom,
  RaFriendComparison,
  RssArticle,
  RssFeed,
  SessionRecap,
  ShellSettings,
  SmtcMediaState,
  SocialProfile,
  ThemePreset,
  VoiceCallState,
} from "../types";
import { achievementPct, lastPlayed, playTime } from "./gameStats";

// ============================================================================
// Friendo Launcher — Central Reactive @preact/signals App Store
// ============================================================================

export type GameSortMode = "recent" | "title" | "playtime" | "achievements" | "rating";

// Local persistence helpers (collections)
export function loadLocalJson<T>(key: string, fallback: T): T {
  if (typeof window === "undefined") return fallback;
  try {
    const raw = window.localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

export function saveLocalJson<T>(key: string, data: T): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(key, JSON.stringify(data));
  } catch {
    // ignore storage quota errors
  }
}

// ----------------------------------------------------------------------------
// Core Signals
// ----------------------------------------------------------------------------
export const games = signal<GameRecord[]>([]);
export const searchQuery = signal<string>("");
export const selectedPlatformFilter = signal<string>("all");
export const selectedProviderFilter = signal<GameProviderId | "all">("all");

/** How the user left the library: kept between runs. The store filter is not,
 *  or the launcher could open looking like most games are gone. */
const LIBRARY_VIEW_KEY = "fl_library_view_v1";
const SORT_MODES: GameSortMode[] = ["recent", "title", "playtime", "achievements", "rating"];
const savedView = loadLocalJson<{ sort?: GameSortMode; compact?: boolean } | null>(LIBRARY_VIEW_KEY, null);
export const gameSortMode = signal<GameSortMode>(
  savedView?.sort && SORT_MODES.includes(savedView.sort) ? savedView.sort : "recent",
);
export const compactLibrary = signal<boolean>(savedView?.compact === true);
effect(() => saveLocalJson(LIBRARY_VIEW_KEY, { sort: gameSortMode.value, compact: compactLibrary.value }));

export const selectedGameId = signal<string | null>(null);

export const settings = signal<ShellSettings>(api.createDefaultShellSettings());

/**
 * One field of the settings. Saving any setting replaces the whole object, so
 * a screen that reads `settings.value.x` redraws for every other field too;
 * a slice only notifies when `x` itself changed.
 */
function settingsSlice<T>(read: (s: ShellSettings) => T, same: (a: T, b: T) => boolean = Object.is) {
  let last: { value: T } | undefined;
  return computed<T>(() => {
    const value = read(settings.value);
    if (!last || !same(last.value, value)) last = { value };
    return last.value;
  });
}
const sameSet = (a: Set<string>, b: Set<string>) => a.size === b.size && [...a].every((id) => b.has(id));
const sameRatings = (a: Record<string, number>, b: Record<string, number>) => {
  const keys = Object.keys(a);
  return keys.length === Object.keys(b).length && keys.every((k) => a[k] === b[k]);
};
export const gameRatings = settingsSlice<Record<string, number>>((s) => s.gameRatings, sameRatings);
export const playLaterIds = settingsSlice((s) => new Set(s.playLater), sameSet);
export const completedIds = settingsSlice((s) => new Set(s.completedGames), sameSet);
const showHiddenGames = settingsSlice((s) => s.showHiddenGames);
const language = settingsSlice((s) => s.language);
const themeId = settingsSlice((s) => s.themeId);
const themeVariant = settingsSlice((s) => s.themeVariant);
const layoutOverride = settingsSlice((s) => s.layoutOverride);
const visualStyle = settingsSlice((s) => s.visualStyle);
const uiTextScale = settingsSlice((s) => s.uiTextScale);
export const customThemes = signal<ThemePreset[]>([]);

export const activeSession = signal<ActiveGameSession | null>(null);
export const sessionRecap = signal<SessionRecap | null>(null);

export const achievements = signal<GameAchievementsSummary[]>([]);
export const raFriends = signal<RaFriendComparison[]>([]);

export const profile = signal<SocialProfile>({
  userId: "local-user",
  displayName: "Jogador",
  username: "player",
  avatarUrl: null,
  customStatus: "Explorando o Friendo Launcher",
  presence: "online",
  chirperId: "friendo_crimson",
  points: 0,
  favoriteGameId: null,
  favoriteGameTitle: null,
  favoriteGameHours: 0,
  friendsCount: 0,
  gamesCount: 0,
  achievementsCount: 0,
  masteredCount: 0,
  connectedFriendoVoice: false,
  connectedDiscordRpc: false,
  connectedRa: false,
  currentActivity: "No Friendo Launcher",
});

export const friends = signal<FriendEntry[]>([]);
export const messagesByChannel = signal<Record<string, DirectMessage[]>>({});
export const voiceCall = signal<VoiceCallState>({
  connected: false,
  roomName: null,
  channelName: null,
  muted: false,
  deafened: false,
  participants: [],
});
export const notifications = signal<DashNotification[]>([]);

export const musicTracks = signal<MusicTrack[]>([]);
export const currentTrack = signal<MusicTrack | null>(null);
export const musicPlaying = signal<boolean>(false);
export const musicPositionSec = signal<number>(0);
export const lyrics = signal<LyricsLine[]>([]);
export const smtc = signal<SmtcMediaState>({
  available: false,
  sourceApp: null,
  title: null,
  artist: null,
  album: null,
  playing: false,
  positionSec: 0,
  durationSec: 0,
});

export const gallery = signal<MediaGalleryItem[]>([]);

export const rssFeeds = signal<RssFeed[]>(api.DEFAULT_RSS_FEEDS);
export const rssArticles = signal<RssArticle[]>([]);
export const netplayRoom = signal<NetplayRoom | null>(null);
export const emulators = signal<EmulatorProfile[]>([]);
export const modoGamer = signal<ModoGamerStatus>({
  enabled: true,
  active: false,
  suspendedProcesses: [],
  freedRamMb: 0,
  wslShutdownEnabled: false,
  targetProcesses: ["OneDrive.exe", "SearchIndexer.exe", "Widgets.exe", "PhoneExperienceHost.exe"],
});

export const collections = signal<GameCollection[]>(
  loadLocalJson<GameCollection[]>("fl_collections_v1", [
    {
      id: "col_favoritos_retro",
      name: "Clássicos Favoritos",
      description: "Seleção especial de consoles & PC",
      pinnedToHome: true,
      accentColor: "#d8304b",
      gameIds: [],
    },
  ]),
);

export const bootDone = signal<boolean>(false);
export const isScanning = signal<boolean>(false);
export const scanMessage = signal<string | null>(null);
export const idleClockActive = signal<boolean>(false);

// ----------------------------------------------------------------------------
// Computed Derived State
// ----------------------------------------------------------------------------
export const allThemes = computed<ThemePreset[]>(() => [
  ...BUILTIN_THEME_PRESETS,
  ...customThemes.value,
]);

/** Theme v2 (ADR-0005): manifest + colour variant chosen in the settings. */
export const resolvedTheme = computed<ResolvedTheme>(() =>
  resolveTheme(themeId.value, themeVariant.value, customThemes.value),
);

/** Home layout in use: the one chosen in the settings, else the theme's own. */
export const homeLayout = computed<string>(() => layoutOverride.value || resolvedTheme.value.manifest.layout);

/** Same colours as a legacy preset, for WebGL and screens not migrated yet. */
export const activeTheme = computed<ThemePreset>(() => legacyPresetFor(resolvedTheme.value));

/** Active controller button bindings (bijection) resolved from remap + A/B swap. */
export const padBindings = computed<Bindings>(() =>
  resolveBindings(settings.value.buttonRemap, settings.value.swapConfirmBack),
);

export const standbyActive = computed<boolean>(() => Boolean(activeSession.value?.standbyActive));

export const unreadNotificationCount = computed<number>(
  () => notifications.value.filter((n) => !n.read).length,
);

/** Apps (Discord, Spotify, browsers...) live in the Apps section, not among the games. */
export function isAppEntry(g: GameRecord): boolean {
  return g.provider === "windows_app";
}

/** Games shown in Início / Biblioteca / search (no apps; hidden ones only when asked). */
export const libraryGames = computed<GameRecord[]>(() =>
  games.value.filter((g) => !isAppEntry(g) && (!g.hidden || showHiddenGames.value)),
);

export const appEntries = computed<GameRecord[]>(() =>
  games.value.filter((g) => isAppEntry(g) && !g.hidden).sort((a, b) => compareLocale(a.sortKey, b.sortKey)),
);

export const filteredGames = computed<GameRecord[]>(() => {
  const q = searchQuery.value.trim().toLowerCase();
  const plat = selectedPlatformFilter.value;
  const prov = selectedProviderFilter.value;
  const showHidden = showHiddenGames.value;
  const sort = gameSortMode.value;
  const ratings = sort === "rating" ? gameRatings.value : {};

  const list = (q ? searchGames(games.value, q) : games.value).filter((g) => {
    if (isAppEntry(g)) return false;
    if (!showHidden && g.hidden) return false;
    if (plat !== "all" && g.platformId !== plat) return false;
    if (prov !== "all" && g.provider !== prov) return false;
    return true;
  });

  return list.sort((a, b) => {
    if (sort === "rating") return (ratings[b.id] || 0) - (ratings[a.id] || 0) || compareLocale(a.sortKey, b.sortKey);
    if (sort === "title") return compareLocale(a.sortKey, b.sortKey);
    if (sort === "playtime") return playTime(b) - playTime(a) || compareLocale(a.sortKey, b.sortKey);
    if (sort === "achievements") {
      const pctA = achievementPct(a) ?? -1;
      const pctB = achievementPct(b) ?? -1;
      return pctB - pctA || compareLocale(a.sortKey, b.sortKey);
    }
    // default "recent": recently played first, then favorites, then title
    const lpA = lastPlayed(a) ?? 0;
    const lpB = lastPlayed(b) ?? 0;
    if (lpA !== lpB) return lpB - lpA;
    if (a.favorite !== b.favorite) return a.favorite ? -1 : 1;
    return compareLocale(a.sortKey, b.sortKey);
  });
});

export const selectedGame = computed<GameRecord | null>(() => {
  const id = selectedGameId.value;
  if (id) {
    const found = games.value.find((g) => g.id === id);
    if (found) return found;
  }
  return filteredGames.value[0] ?? games.value[0] ?? null;
});

export const recentGames = computed<GameRecord[]>(() =>
  [...games.value]
    .filter((g) => !g.hidden && !isAppEntry(g) && (lastPlayed(g) || playTime(g) > 0))
    .sort((a, b) => (lastPlayed(b) ?? 0) - (lastPlayed(a) ?? 0))
    .slice(0, 12),
);

export const favoriteGames = computed<GameRecord[]>(() =>
  games.value.filter((g) => !g.hidden && !isAppEntry(g) && g.favorite),
);

export const availablePlatforms = computed<{ id: string; label: string; count: number }[]>(() => {
  const map = new Map<string, { label: string; count: number }>();
  for (const g of games.value) {
    if (g.hidden && !showHiddenGames.value) continue;
    const prev = map.get(g.platformId);
    map.set(g.platformId, {
      label: g.platformLabel || g.platformId,
      count: (prev?.count ?? 0) + 1,
    });
  }
  return Array.from(map.entries())
    .map(([id, v]) => ({ id, label: v.label, count: v.count }))
    .sort((a, b) => b.count - a.count);
});

// ----------------------------------------------------------------------------
// Reactive DOM & Audio Sync Effect
// ----------------------------------------------------------------------------
effect(() => {
  applyLanguageSetting(language.value);
});
effect(() => {
  applyThemePreset(activeTheme.value, visualStyle.value, uiTextScale.value);
});
effect(() => {
  const s = settings.value;
  soundEngine.setVolumes(s.sfxVolume, s.bgmVolume);
});

// ----------------------------------------------------------------------------
// Store Action Helpers
// ----------------------------------------------------------------------------
export function selectGame(gameId: string | null): void {
  selectedGameId.value = gameId;
}

export function setActiveTheme(themeId: string): void {
  void updateSettingsPatch({ themeId });
}

/** Last settings the backend accepted: a failed save reverts to these. */
let savedSettings: ShellSettings | null = null;
// Rapid controller adjustments must reach disk in the order they were made.
let pendingSave: Promise<ShellSettings> | undefined;

export async function updateSettingsPatch(patch: Partial<ShellSettings>): Promise<ShellSettings> {
  // Onboarding, the quick menu and Settings must activate the same console layout.
  if (patch.themeId && patch.themeId !== settings.value.themeId && ["orbita", "lumen", "nuke", "mesa"].includes(patch.themeId)) {
    patch = { layoutOverride: "", ...(patch.themeId !== "nuke" && { wallpaperMode: patch.themeId === "lumen" ? "focus" : patch.themeId === "mesa" ? "theme" : "dynamic" }), ...patch };
  }
  savedSettings ??= settings.value;
  const next: ShellSettings = { ...settings.value, ...patch };
  settings.value = next;
  const write = () => api.saveSettings(next);
  const saving: Promise<ShellSettings> = pendingSave ? pendingSave.then(write,write) : write();
  pendingSave = saving;
  try {
    const saved = await saving;
    savedSettings = saved;
    // Keep newer optimistic changes made while this save was in flight.
    settings.value = { ...saved, ...diffFrom(next, settings.value) };
    return saved;
  } catch (e) {
    // Not saved (e.g. an invalid shortcut): these keys go back to what is in effect.
    const base = savedSettings;
    const revert: Partial<ShellSettings> = {};
    for (const k of Object.keys(patch) as Array<keyof ShellSettings>) (revert as Record<string, unknown>)[k] = base[k];
    settings.value = { ...settings.value, ...revert };
    pushToast({ kind: "error", title: t("shell.settingNotSaved"), body: localizeError(e) });
    return settings.value;
  } finally {
    if (pendingSave === saving) pendingSave = undefined;
  }
}

/** Keys whose value changed from `before` to `after`. */
function diffFrom(before: ShellSettings, after: ShellSettings): Partial<ShellSettings> {
  const out: Partial<ShellSettings> = {};
  for (const k of Object.keys(after) as Array<keyof ShellSettings>) {
    if (after[k] !== before[k]) (out as Record<string, unknown>)[k] = after[k];
  }
  return out;
}

export async function saveGameRecord(game: GameRecord): Promise<GameRecord> {
  const saved = await api.saveGame(game);
  const idx = games.value.findIndex((g) => g.id === saved.id);
  if (idx >= 0) {
    const copy = [...games.value];
    copy[idx] = saved;
    games.value = copy;
  } else {
    games.value = [saved, ...games.value];
  }
  return saved;
}

async function setGameField(gameId: string, patch: Partial<GameRecord>): Promise<void> {
  const now = games.peek().find((g) => g.id === gameId);
  if (now) await saveGameRecord({ ...now, ...patch });
}

/** Out of the library, or back to it. Can be undone. */
export async function setGameHidden(gameId: string, hidden: boolean): Promise<void> {
  const target = games.peek().find((g) => g.id === gameId);
  if (!target || target.hidden === hidden) return;
  await setGameField(gameId, { hidden });
  rememberUndo(target.title, () => setGameField(gameId, { hidden: !hidden }));
}

export async function toggleFavoriteGame(gameId: string): Promise<void> {
  const target = games.value.find((g) => g.id === gameId);
  if (!target) return;
  soundEngine.playConfirm();
  const favorite = !target.favorite;
  await saveGameRecord({ ...target, favorite });
  // The record may have changed meanwhile: only this field goes back.
  rememberUndo(target.title, () => setGameField(gameId, { favorite: !favorite }));
}

let rescanQueued = false;
let mediaPrefetchRunning = false;

export async function runLibraryScan(opts?: { queueIfBusy?: boolean }): Promise<void> {
  if (isScanning.value) {
    if (opts?.queueIfBusy) rescanQueued = true;
    return;
  }
  isScanning.value = true;
  scanMessage.value = t("shell.scanningLibraries");
  try {
    const res = await api.scanLibrary();
    const list = await api.listGames();
    games.value = list;
    // Sync any game-ID migrations persisted in `shell_settings` during emulator reconciliation
    // (playLater, completedGames, gameRatings, launchOptions) without clobbering concurrent edits.
    if (!pendingSave) {
      const before = settings.peek();
      const fresh = await api.getSettings().catch(() => null);
      if (fresh && !pendingSave) {
        savedSettings = fresh;
        settings.value = { ...fresh, ...diffFrom(before, settings.peek()) };
      }
    }
    if (!selectedGameId.value && list.length > 0) {
      selectedGameId.value = list[0].id;
    }
    scanMessage.value = t("shell.scanFound", { count: res.totalGames, ms: res.elapsedMs });
    pushNotification({
      id: `scan-${Date.now()}`,
      kind: "system",
      title: t("shell.libraryUpdatedTitle"),
      body: t("shell.libraryUpdatedBody", { count: res.totalGames }),
      timestamp: Date.now(),
      read: false,
    });
    if (api.isTauriRuntime() && settings.value.autoScrapeAfterScan) {
      void syncLibraryMediaAfterScan();
    }
  } catch (err) {
    scanMessage.value = t("shell.scanFailed", { error: localizeError(err) });
  } finally {
    isScanning.value = false;
    if (rescanQueued) {
      rescanQueued = false;
      void runLibraryScan();
    }
  }
}

/** Downloads missing covers, icons, HD wallpapers and (if enabled) game themes right after a library sync. */
export async function syncLibraryMediaAfterScan(force = false): Promise<void> {
  if (mediaPrefetchRunning) return;
  mediaPrefetchRunning = true;
  try {
    await fillMissingArt(force);
    if (settings.value.gameThemesEnabled && settings.value.downloadGameThemes) {
      await api.prefetchGameThemes(10).catch(() => 0);
    }
  } finally {
    mediaPrefetchRunning = false;
  }
}

/** `performance.now()` of the last launch press; the Nuke background detonates on it. */
export const launchedAt = signal(0);

const endedSessionIds = new Set<string>();
let launchSeq = 0;
const failedGameLaunchSeq = new Map<string, number>();

function rememberEndedSession(sessionId?: string | null): void {
  if (!sessionId) return;
  endedSessionIds.add(sessionId);
  if (endedSessionIds.size > 32) {
    const oldest = endedSessionIds.values().next().value;
    if (oldest) endedSessionIds.delete(oldest);
  }
}

/**
 * Records that a session launch failed so a late-resolving `api.launchGame` promise can never
 * resurrect `activeSession` or Standby mode after `session-launch-failed` already cleared it.
 */
export function markSessionLaunchFailed(gameId: string): void {
  const prev = failedGameLaunchSeq.get(gameId) ?? 0;
  failedGameLaunchSeq.set(gameId, Math.max(prev, launchSeq));
  activeSession.value = null;
}

export async function launchGameWithHandoff(gameId: string): Promise<ActiveGameSession | null> {
  const game = games.value.find((g) => g.id === gameId);
  if (!game) return null;

  soundEngine.playLaunch();
  launchedAt.value = performance.now();
  const seq = ++launchSeq;
  const rememberedSec = settings.value.allowMusicDuringStandby
    ? undefined
    : soundEngine.fadeOutAndRememberPosition();

  try {
    const session = await api.launchGame(gameId, rememberedSec);
    if ((failedGameLaunchSeq.get(gameId) ?? 0) >= seq || endedSessionIds.has(session.sessionId)) {
      return null;
    }
    activeSession.value = session;
    return session;
  } catch (err) {
    soundEngine.resumeExactPosition();
    pushNotification({
      id: `launch-err-${Date.now()}`,
      kind: "system",
      title: t("shell.launchErrorTitle", { title: game.title }),
      body: localizeError(err),
      timestamp: Date.now(),
      read: false,
    });
    return null;
  }
}

/**
 * Covers for games no store gives art to (emulated, Riot, EA, manual), from Steam's
 * store and Wikipedia. The launcher tries each game at most once a week.
 */
export async function fillMissingArt(force = false): Promise<number> {
  const filled = await api.fillMissingArt(force).catch(() => 0);
  if (filled > 0) games.value = await api.listGames();
  return filled;
}

/** Co-op, split screen, online... for the Organizer filters. Reloads the library when something new came in. */
export async function fillPlayModes(refresh = false): Promise<number> {
  const found = await api.fillPlayModes(refresh).catch(() => 0);
  if (found > 0) games.value = await api.listGames();
  return found;
}

let platformFollowUp: ReturnType<typeof setTimeout> | null = null;

/**
 * Reads the platform numbers from Friendo Voice and reloads the library when something matched.
 * With `refresh`, the server re-reads Steam/Xbox/Nintendo in the background, so a second read
 * a minute later picks up the new numbers.
 */
export async function syncPlatformStats(refresh = false): Promise<api.PlatformSyncReport> {
  const report = await api.syncPlatformStats(refresh).catch(
    (e): api.PlatformSyncReport => ({ fetched: 0, matched: 0, providers: [], error: String(e) }),
  );
  if (report.matched > 0) games.value = await api.listGames();
  if (refresh && !report.error) {
    if (platformFollowUp) clearTimeout(platformFollowUp);
    platformFollowUp = setTimeout(() => void syncPlatformStats(false), 60_000);
  }
  return report;
}

// The final poll can add trophies earned just before the game closed.
// Only announce those that did not already arrive during the session.
const announcedTrophies = new Set<string>();
let lastRecapId: string | undefined;

export function announceTrophies(items: SessionRecap["trophiesEarned"]): void {
  const fresh = items.filter(t => !announcedTrophies.has(t.id));
  for (const t of fresh) announcedTrophies.add(t.id);
  const s = settings.peek();
  if (fresh.length && s.notificationSoundEnabled && !s.doNotDisturb) {
    soundEngine.playTrophy(fresh.some(t => t.hardcore));
  }
}

export function completeSessionWithRecap(recap: SessionRecap): void {
  // Force-end may return a recap and deliver the same one over IPC.
  if (lastRecapId === recap.sessionId) return;
  lastRecapId = recap.sessionId;
  rememberEndedSession(recap.sessionId);
  activeSession.value = null;
  sessionRecap.value = recap;
  if (!settings.value.allowMusicDuringStandby) {
    soundEngine.resumeExactPosition(undefined, recap.resumeMusicTimestampSec ?? null);
  }
  announceTrophies(recap.trophiesEarned);
  announcedTrophies.clear();
  // Refresh local game record playtime optimistically
  const g = games.value.find((item) => item.id === recap.gameId);
  if (g) {
    const updated: GameRecord = {
      ...g,
      playCount: g.playCount + 1,
      playTimeMs: Math.max(g.playTimeMs, recap.totalPlayTimeMs),
      lastPlayedAt: recap.endedAt,
    };
    games.value = games.value.map((x) => (x.id === g.id ? updated : x));
  }
}

export function pushNotification(notif: DashNotification): void {
  if (settings.value.doNotDisturb && notif.kind !== "system") return;
  notifications.value = [notif, ...notifications.value].slice(0, 60);
  if (settings.value.notificationsEnabled && settings.value.notificationSoundEnabled && !settings.value.doNotDisturb) {
    if (notif.id.startsWith("launch-err-")) soundEngine.playError();
    else if (notif.kind === "achievement") soundEngine.playTrophy(false);
    else if (notif.kind === "dm" || notif.kind === "netplay_invite") soundEngine.playChirper(settings.value.profileChirperId);
    else if (notif.chirperId) soundEngine.playChirper(notif.chirperId);
    else soundEngine.playNotify("banner");
  }
}

export function saveCollectionsList(next: GameCollection[]): void {
  collections.value = next;
  saveLocalJson("fl_collections_v1", next);
}

/**
 * Hydrates local theme, library and system state immediately from Rust/Tauri IPC
 * so the boot splash never stalls on remote network calls, then syncs social state
 * asynchronously in the background.
 */
export async function hydrateStoreFromBackend(): Promise<void> {
  const socialPromise = api
    .getSocialState()
    .then((loadedSocial) => {
      profile.value = loadedSocial.profile;
      friends.value = loadedSocial.friends;
      voiceCall.value = loadedSocial.voiceCall;
    })
    .catch(() => {
      // Offline / unreachable social server must never block launcher startup.
    });

  const [
    osLocale,
    loadedSettings,
    loadedGames,
    loadedThemes,
    loadedNotifs,
    loadedSession,
  ] = await Promise.all([
    api.getSystemLocale().catch(() => ""),
    api.getSettings(),
    api.listGames(),
    api.listCustomThemes(),
    api.listNotifications(),
    api.getActiveSession(),
  ]);

  if (osLocale) setSystemLocale(osLocale);
  applyLanguageSetting(loadedSettings.language, osLocale || undefined);
  settings.value = loadedSettings;
  customThemes.value = loadedThemes;
  games.value = loadedGames;
  if (loadedGames.length > 0 && !selectedGameId.value) {
    selectedGameId.value = loadedGames[0].id;
  }
  notifications.value = loadedNotifs;
  activeSession.value = loadedSession;
  // Home does not need these to open: emulator detection walks the disk, and
  // the boot used to wait for it. Each one lands on its own when it is ready.
  void api.detectEmulators().then((list) => (emulators.value = list)).catch(() => {});
  void api.getModoGamerStatus().then((status) => (modoGamer.value = status)).catch(() => {});
  void api.listAllAchievements().then((list) => (achievements.value = list)).catch(() => {});

  if (!loadedSettings.bootAnimationEnabled) {
    bootDone.value = true;
  }

  void socialPromise;
}

// ----------------------------------------------------------------------------
// Formatting & Asset Utilities
// ----------------------------------------------------------------------------
export function formatPlayTime(ms: number): string {
  if (!ms || ms <= 0) return t("common.new");
  const mins = Math.floor(ms / 60000);
  if (mins < 60) return t("common.minutesShort", { count: Math.max(1, mins) });
  const hours = mins / 60;
  return hours >= 10
    ? t("common.hoursShort", { value: Math.round(hours) })
    : t("common.hoursShort", { value: formatNumber(hours, { maximumFractionDigits: 1 }) });
}

export function formatSessionHms(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  if (h > 0) return `${h}h ${String(m).padStart(2, "0")}m ${String(s).padStart(2, "0")}s`;
  if (m > 0) return `${m}m ${String(s).padStart(2, "0")}s`;
  return `${s}s`;
}

/** Finished session length, without seconds: "1h 30min", "45 min". */
export function formatSessionShort(ms: number): string {
  const min = Math.floor(Math.max(0, ms) / 60000);
  if (min < 1) return t("common.lessThanOneMin");
  const h = Math.floor(min / 60);
  const m = min % 60;
  if (h === 0) return t("common.minutesShort", { count: m });
  return m === 0 ? t("common.hoursShort", { value: h }) : t("common.hoursMinutes", { hours: h, minutes: String(m).padStart(2, "0") });
}

// Store paths only, never decoded image data. A change of source or title
// invalidates the match immediately, including while a download is in flight.
const wideArt = signal(new Map<string,api.GameArtwork>());
const pendingArt = new Set<string>();
const missedArt = new Map<string,number>();
// Records are replaced, never edited, so the key of one record never changes.
const artKeys = new WeakMap<GameRecord, string>();
function artKey(game: GameRecord): string {
  let key = artKeys.get(game);
  if (key === undefined) {
    key = JSON.stringify([game.id, game.title, game.heroPath, game.bannerPath, game.boxArtPath]);
    artKeys.set(game, key);
  }
  return key;
}
export async function loadWideArt(game: GameRecord) {
  const key = artKey(game);
  if (wideArt.peek().has(key) || pendingArt.has(key) || (missedArt.get(key) ?? 0) > Date.now()) return;
  pendingArt.add(key);
  try {
    const art = await api.getGameBackdrop(game.id);
    if (!art?.hero && !art?.card) {
      if (missedArt.size >= 256) missedArt.delete(missedArt.keys().next().value!);
      missedArt.set(key,Date.now() + 900_000);
      return;
    }
    const next = new Map(wideArt.peek());
    if (next.size >= 128) next.delete(next.keys().next().value!);
    next.set(key,art);
    wideArt.value = next;
  } catch {
    // Keep the existing backdrop when the provider is unavailable.
  } finally {
    pendingArt.delete(key);
  }
}

export function resolveGameArtwork(
  game: GameRecord | null | undefined,
  slot: "card" | "hero" | "bubble" | "logo" | "banner" = "card",
): string | undefined {
  if (!game) return undefined;
  if (slot === "hero") {
    return api.toAssetUrl(wideArt.value.get(artKey(game))?.hero || game.heroPath || game.bannerPath);
  }
  if (slot === "bubble") {
    return api.toAssetUrl(game.bubblePath || game.iconPath || game.boxArtPath || game.bannerPath);
  }
  if (slot === "logo") {
    return api.toAssetUrl(game.logoPath);
  }
  if (slot === "banner") {
    return api.toAssetUrl(game.bannerPath || wideArt.value.get(artKey(game))?.hero || game.heroPath || game.boxArtPath);
  }
  const hd = wideArt.value.get(artKey(game));
  return api.toAssetUrl(hd?.card || game.boxArtPath || game.bannerPath || hd?.hero || game.heroPath || game.iconPath);
}

export function providerDisplayName(provider: GameProviderId): string {
  switch (provider) {
    case "steam": return t("provider.steam");
    case "epic": return t("provider.epic");
    case "xbox": return t("provider.xbox");
    case "emulator": return t("provider.emulator");
    case "ubisoft": return t("provider.ubisoft");
    case "ea": return t("provider.ea");
    case "gog": return t("provider.gog");
    case "riot": return t("provider.riot");
    case "battlenet": return t("provider.battlenet");
    case "itch": return t("provider.itch");
    case "manual": return t("provider.manual");
    case "windows_app": return t("provider.windows_app");
    default: return provider;
  }
}
