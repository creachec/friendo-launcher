// ============================================================================
// Friendo Launcher — Typed Tauri v2 IPC Client + Safe Browser/Test Fallbacks
// ============================================================================

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open as dialogOpen, save as dialogSave } from "@tauri-apps/plugin-dialog";
import { open as shellOpen } from "@tauri-apps/plugin-shell";
import { createLocalizedError, detectBrowserLocale, normalizeLegacyLanguage } from "../i18n";
import type {
  AchievementRecord,
  ActiveGameSession,
  ChirperMascot,
  DashNotification,
  DirectMessage,
  CatalogDetails,
  CatalogFilters,
  CatalogFound,
  CatalogGame,
  CatalogShelf,
  DownloadFiles,
  DownloadOption,
  DownloadSource,
  DownloadsSnapshot,
  ExtractionOptions,
  ExtractMethod,
  TorrentFileChoice,
  CloudResult,
  CloudSave,
  DriveStatus,
  RestoreResult,
  SavePreview,
  SavesState,
  SaveSuggestion,
  EmulatorProfile,
  FriendEntry,
  GameAchievementsSummary,
  GameBarConflictStatus,
  ArtworkChoice,
  ArtworkSlot,
  GameInsights,
  GameRecord,
  GuildChannel,
  GuildSummary,
  LibraryRoot,
  LibraryScanResult,
  LocalSessionCursor,
  LocalSessionPage,
  LocalSessionSummary,
  LyricsLine,
  MediaGalleryItem,
  ModoGamerPreview,
  ModoGamerStatus,
  MusicTrack,
  NetplayRoom,
  PresenceMode,
  RaFriendComparison,
  RssArticle,
  RssFeed,
  SessionRecap,
  ShellSettings,
  SmtcMediaState,
  SocialProfile,
  StoreCard,
  Recomp,
  RecompMod,
  RecompMods,
  RecompRomResult,
  SteamLibrary,
  ThemePreset,
  VoiceCallState,
  VoiceJoin,
  VoiceMember,
} from "../types";

export interface SocialStateResponse {
  profile: SocialProfile;
  friends: FriendEntry[];
  voiceCall: VoiceCallState;
}

export interface PhotoCropRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface TailscaleStatus {
  installed: boolean;
  connected: boolean;
  selfIp: string | null;
  tailnetName: string | null;
  /** The native detector only includes peers currently marked online. */
  peers: NetplayRoom["peers"];
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  releaseUrl: string | null;
  notes: string;
}

export interface FileDialogFilter {
  name: string;
  extensions: string[];
}

export type SmtcCommandKind = "play_pause" | "next" | "prev";
export type AppPowerActionKind = "minimize" | "close" | "restart" | "sleep" | "shutdown" | "reboot";

// ----------------------------------------------------------------------------
// 12 Chirper Mascots (Friendo Voice signatures + XOrA-inspired roster)
// ----------------------------------------------------------------------------
export const CHIRPER_MASCOTS: ChirperMascot[] = [
  {
    id: "friendo_crimson",
    name: "Friendo Rubi",
    tagline: "Mascote oficial do Palco Friendo",
    accentColor: "#d8304b",
    glyph: "🎙",
    pitchHz: 660,
    pattern: [0, 80, 170],
  },
  {
    id: "friendo_sage",
    name: "Friendo Sálvia",
    tagline: "Calmo, fiel e sempre na call",
    accentColor: "#aeb3a2",
    glyph: "🌿",
    pitchHz: 523,
    pattern: [0, 110, 220],
  },
  {
    id: "usagishade",
    name: "UsagiShade",
    tagline: "Coelho noturno de neon obsidian",
    accentColor: "#9c6bff",
    glyph: "🐇",
    pitchHz: 784,
    pattern: [0, 60, 140, 210],
  },
  {
    id: "usagiishii",
    name: "Usagiishii",
    tagline: "Brilho retrô em 60 FPS",
    accentColor: "#54c7ff",
    glyph: "🐰",
    pitchHz: 880,
    pattern: [0, 75, 160],
  },
  {
    id: "sora",
    name: "Sora",
    tagline: "Céu aberto e ondas XMB",
    accentColor: "#3ea6ff",
    glyph: "☁",
    pitchHz: 587,
    pattern: [0, 120, 250],
  },
  {
    id: "tonic",
    name: "Tonic",
    tagline: "Energia arcade e combo infinito",
    accentColor: "#2fd47a",
    glyph: "⚡",
    pitchHz: 740,
    pattern: [0, 55, 115, 190],
  },
  {
    id: "makoto",
    name: "Makoto",
    tagline: "Foco total em troféus Hardcore",
    accentColor: "#f2b33d",
    glyph: "★",
    pitchHz: 622,
    pattern: [0, 95, 200],
  },
  {
    id: "lyn",
    name: "Lyn",
    tagline: "Lâmina rápida de speedrun",
    accentColor: "#ff6b9d",
    glyph: "✦",
    pitchHz: 830,
    pattern: [0, 65, 155],
  },
  {
    id: "marlix",
    name: "Marlix",
    tagline: "Explorador de discos e OSTs",
    accentColor: "#ff8c42",
    glyph: "♪",
    pitchHz: 494,
    pattern: [0, 90, 180, 280],
  },
  {
    id: "redead",
    name: "ReDead",
    tagline: "Guardião das masmorras 64-bit",
    accentColor: "#a0142c",
    glyph: "◈",
    pitchHz: 392,
    pattern: [0, 140, 290],
  },
  {
    id: "rubeme",
    name: "Rubeme",
    tagline: "Colecionador de raridades",
    accentColor: "#f26075",
    glyph: "❖",
    pitchHz: 698,
    pattern: [0, 70, 145],
  },
  {
    id: "furogii",
    name: "Furogii",
    tagline: "Sapo relaxado do lobby Netplay",
    accentColor: "#50d890",
    glyph: "🐸",
    pitchHz: 440,
    pattern: [0, 100, 195],
  },
];

export const DEFAULT_RSS_FEEDS: RssFeed[] = [
  {
    id: "ign",
    name: "IGN Gaming",
    url: "https://feeds.feedburner.com/ign/games-all",
    enabled: true,
  },
  {
    id: "nintendo_life",
    name: "Nintendo Life",
    url: "https://www.nintendolife.com/feeds/latest",
    enabled: true,
  },
  {
    id: "retro_game_corps",
    name: "Retro Game Corps",
    url: "https://retrogamecorps.com/feed/",
    enabled: true,
  },
  {
    id: "kotaku",
    name: "Kotaku",
    url: "https://kotaku.com/rss",
    enabled: true,
  },
];

export function createDefaultShellSettings(): ShellSettings {
  return {
    language: "auto",
    themeId: "friendo_sala_palco",
    visualStyle: "friendo",
    homeLanding: "xmb",
    platformLayouts: {},
    performanceMode: "quality",
    particlesEnabled: true,
    crtDimEnabled: false,
    idleClockEnabled: true,
    idleClockMinutes: 5,
    showPlaytime: true,
    showHiddenGames: false,
    gamesSecondarySlot: "continue",
    gridColumns: 5,
    uiTextScale: 1.0,
    bgmVolume: 0.35,
    gameThemesEnabled: true,
    downloadGameThemes: true,
    musicVolume: 0.75,
    sfxVolume: 0.7,
    allowMusicDuringStandby: false,
    autoScrapeAfterScan: true,
    sharedMetadataProxyEnabled: true,
    sharedMetadataProxyUrl: "",
    idleTrailersEnabled: true,
    idleTrailerDelaySec: 3,
    trailerSourcePreference: "auto",
    showSteamTools: false,
    raEnabled: true,
    raUsername: "",
    raHardcoreOnly: false,
    raUnlockNotifications: true,
    raBarMaximized: false,
    friendoVoiceApiUrl: "https://150-230-87-223.sslip.io/api/v9",
    friendoVoiceGatewayUrl: "wss://150-230-87-223.sslip.io/?encoding=json&v=9",
    friendoVoiceMediaUrl: "https://friendo.137-131-179-91.sslip.io",
    friendoVoiceEmail: "",
    discordRpcEnabled: true,
    notificationsEnabled: true,
    notificationSoundEnabled: true,
    doNotDisturb: false,
    friendOnlineNotifications: true,
    friendPlayingNotifications: true,
    quickOverlayEnabled: true,
    hudPauseGameIds: [],
    playLater: [], completedGames: [], gameRatings: {}, launchOptions: {}, smartLists: [],
    quickOverlayShortcut: "Alt+Shift+G",
    screenshotsFolder: "",
    modoGamerAutoBoost: false,
    modoGamerWslShutdown: false,
    modoGamerExcludedProcesses: [],
    instantReplayEnabled: false,
    instantReplaySeconds: 30,
    netplayPreferredTransport: "tailscale",
    wireguardRelayEndpoint: "",
    profileDisplayName: "Jogador",
    profileCustomStatus: "Explorando o Friendo Launcher",
    profileChirperId: "friendo_crimson",
    profileAvatarPath: null,
    profileFavoriteGameId: null,
    presenceMode: "online",
    onboardingComplete: false,
    bootAnimationEnabled: true,
    welcomeVoiceCueEnabled: true,
    unlockedHints: ["intro"],
    themeVariant: "",
    layoutOverride: "",
    wallpaperMode: "dynamic",
    interfaceHdrEnabled: true,
    safeAreaPercent: 5,
    reduceMotion: false,
    swapConfirmBack: false,
    startFullscreen: true,
    glyphStyle: "auto",
    buttonRemap: {},
    guideChordRemap: {},
  };
}

// ----------------------------------------------------------------------------
// Runtime Detection & Safe Asset URL Conversion
// ----------------------------------------------------------------------------
export function isTauriRuntime(): boolean {
  if (typeof window === "undefined") return false;
  const w = window as unknown as Record<string, unknown>;
  return Boolean(w.__TAURI_INTERNALS__ || w.__TAURI__);
}

export function toAssetUrl(path?: string | null): string | undefined {
  if (!path) return undefined;
  const trimmed = path.trim();
  if (!trimmed) return undefined;
  if (
    trimmed.startsWith("http://") ||
    trimmed.startsWith("https://") ||
    trimmed.startsWith("data:") ||
    trimmed.startsWith("blob:") ||
    trimmed.startsWith("asset:") ||
    trimmed.startsWith("/")
  ) {
    return trimmed;
  }
  if (isTauriRuntime()) {
    try {
      return convertFileSrc(trimmed);
    } catch {
      return trimmed;
    }
  }
  return trimmed;
}

/** Sends an event to every launcher window (the HUD asks the main window to act). */
export async function emitEvent<T>(eventName: string, payload: T): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    await emit(eventName, payload);
  } catch {
    // The other window is gone: nothing to tell.
  }
}

export async function subscribeEvent<T>(
  eventName: string,
  handler: (payload: T) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  try {
    const unlisten: UnlistenFn = await listen<T>(eventName, (event) => {
      handler(event.payload);
    });
    return () => {
      unlisten();
    };
  } catch {
    return () => {};
  }
}

// ----------------------------------------------------------------------------
// IPC error channel: backend failures are reported to the UI instead of being
// silently replaced by mock data (the mocks only serve the browser preview).
// ----------------------------------------------------------------------------
export interface IpcErrorReport {
  command: string;
  message: string;
  at: number;
}

type IpcErrorListener = (report: IpcErrorReport) => void;
const ipcErrorListeners = new Set<IpcErrorListener>();

export function onIpcError(listener: IpcErrorListener): () => void {
  ipcErrorListeners.add(listener);
  return () => {
    ipcErrorListeners.delete(listener);
  };
}

function reportIpcError(command: string, err: unknown): void {
  const message = err instanceof Error ? err.message : String(err);
  console.error(`[Friendo IPC] "${command}" failed:`, err);
  const report: IpcErrorReport = { command, message, at: Date.now() };
  for (const fn of ipcErrorListeners) {
    try {
      fn(report);
    } catch {
      // a broken listener must not hide the original error
    }
  }
}

/**
 * Commands whose failure must reach the caller: a fake success here would put the UI in a
 * wrong state (fake standby session, "backup restored", settings that were never saved...).
 */
const MUST_THROW_COMMANDS = new Set<string>([
  // The overlay must say when Windows volume is unavailable, not move a fake slider.
  "storage_drives", "game_storage", "open_game_folder",
  "get_system_volume",
  "set_system_volume",
  "set_system_mute",
  "launch_game",
  "force_end_session",
  "list_local_sessions",
  "local_session_captures",
  "end_game",
  "nvidia_replay",
  "nvidia_replay_available",
  "game_volume",
  "start_game_stream",
  "save_settings",
  "save_game",
  "add_manual_game",
  "scan_library",
  "restore_backup_zip",
  "export_backup_zip",
  "import_theme_zip",
  "friendo_login",
  "friendo_connect_from_app",
  "join_voice_channel",
  "create_netplay_room",
  "join_netplay_room",
  "launch_netplay_game",
  "get_netplay_room",
  "leave_netplay_room",
  "netplay_invite_code",
  "detect_tailscale",
  "get_messages",
  "send_message",
  "set_secret",
  "search_game_artwork",
  "app_power_action",
  "add_download_source",
  "remove_download_source",
  "refresh_download_sources",
  "start_download",
  "control_download",
  "save_download_settings",
  "download_files",
  "extract_download",
  "add_download_to_library",
  "link_download_executable",
  "run_download_installer",
  "open_download_folder",
  "torrent_file_choice",
  "saves_state",
  "preview_saves",
  "set_save_folders",
  "set_save_exclusions",
  "backup_saves",
  "cloud_saves",
  "restore_saves",
  "connect_drive",
  "disconnect_drive",
  "preview_modo_gamer",
  "configure_modo_gamer",
  "activate_modo_gamer_with_selection",
  "choose_torrent_files",
  "catalog_shelves",
  "catalog_search",
  "catalog_details",
  "catalog_download_options",
  "catalog_browse",
  "install_steam_game",
  "install_recomp",
  "set_recomp_rom",
  "uninstall_recomp",
  "install_recomp_mod",
  "toggle_recomp_mod",
  "remove_recomp_mod",
  "add_recomp_mod_file",
  "save_library_roots",
  "set_game_couch_players",
]);

async function safeInvoke<T>(
  command: string,
  args: Record<string, unknown> | undefined,
  fallback: () => T | Promise<T>,
): Promise<T> {
  if (!isTauriRuntime()) {
    return await fallback();
  }
  try {
    return await invoke<T>(command, args);
  } catch (err) {
    reportIpcError(command, err);
    if (MUST_THROW_COMMANDS.has(command)) {
      throw err instanceof Error ? err : new Error(String(err));
    }
    // Read-only commands degrade to an empty/default value, but the error is now visible.
    return await fallback();
  }
}

// ----------------------------------------------------------------------------
// In-Memory Browser / Vitest Fallback Store
// ----------------------------------------------------------------------------
let memSettings: ShellSettings = createDefaultShellSettings();
let memSecrets: string[] = [];
let memGames: GameRecord[] = [];
let memActiveSession: ActiveGameSession | null = null;
let memSessionSequence = 0;
const memSessionRecaps: LocalSessionSummary[] = [];
let memCustomThemes: ThemePreset[] = [];
let memRssFeeds: RssFeed[] = [...DEFAULT_RSS_FEEDS];
let memNetplayRoom: NetplayRoom | null = null;
let memNotifications: DashNotification[] = [];
let memVoiceCall: VoiceCallState = {
  connected: false,
  roomName: null,
  channelName: null,
  muted: false,
  deafened: false,
  participants: [],
};
let memProfile: SocialProfile = {
  userId: "local-user",
  displayName: memSettings.profileDisplayName,
  username: "player",
  avatarUrl: null,
  customStatus: memSettings.profileCustomStatus,
  presence: "online",
  chirperId: memSettings.profileChirperId,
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
};
const memFriends: FriendEntry[] = [];
const memMessages = new Map<string, DirectMessage[]>();
let memModoGamer: ModoGamerStatus = {
  enabled: true,
  active: false,
  suspendedProcesses: [],
  freedRamMb: 0,
  wslShutdownEnabled: false,
  targetProcesses: ["OneDrive.exe", "Teams.exe", "ms-teams.exe", "PhoneExperienceHost.exe", "Wallpaper64.exe"],
  excludedProcesses: [],
};
let memGameBar: GameBarConflictStatus = {
  gameBarGuideHijackEnabled: true,
  steamGuideFocusDetected: false,
};



// ============================================================================
// 1. Library & Stores
// ============================================================================
export function refreshLocalInstalls(): Promise<number> {
  return safeInvoke("refresh_local_installs", undefined, () => 0);
}

export function scanLibrary(): Promise<LibraryScanResult> {
  return safeInvoke("scan_library", undefined, () => ({
    totalGames: memGames.length,
    byProvider: {},
    elapsedMs: 12,
    warnings: [],
  }));
}

export function listGames(): Promise<GameRecord[]> {
  return safeInvoke("list_games", undefined, () => [...memGames]);
}

export function saveGame(game: GameRecord): Promise<GameRecord> {
  return safeInvoke("save_game", { game }, () => {
    const idx = memGames.findIndex((g) => g.id === game.id);
    if (idx >= 0) memGames[idx] = game;
    else memGames.push(game);
    return game;
  });
}

export function addManualGame(
  path: string,
  title?: string,
  platformId?: string,
): Promise<GameRecord> {
  return safeInvoke("add_manual_game", { path, title, platformId }, () => {
    const now = Date.now();
    const inferredTitle =
      title?.trim() ||
      path.split(/[\\/]/).pop()?.replace(/\.[^.]+$/, "") ||
      "Jogo Manual";
    const record: GameRecord = {
      id: `manual:${now}`,
      provider: "manual",
      providerGameId: String(now),
      platformId: platformId || "pc_manual",
      platformLabel: platformId || "PC",
      title: inferredTitle,
      sortKey: inferredTitle.toLowerCase(),
      executablePath: path,
      playCount: 0,
      playTimeMs: 0,
      favorite: false,
      hidden: false,
      linkedGameIds: [],
      discPaths: [],
      screenshots: [],
      genres: [],
      artAlignX: 0.5,
      artAlignY: 0.5,
      artZoom: 1,
      achievementsUnlocked: 0,
      achievementsTotal: 0,
      masteredHardcore: false,
      scrapeState: "local",
      addedAt: now,
      lastSeenAt: now,
    };
    memGames.push(record);
    return record;
  });
}

export function importPlaynite(): Promise<LibraryScanResult> {
  return safeInvoke("import_playnite", undefined, () => ({
    totalGames: memGames.length,
    byProvider: {},
    elapsedMs: 5,
    warnings: ["Modo navegador: importação Playnite requer runtime desktop Windows."],
  }));
}

export function linkDuplicateGames(a: string, b: string): Promise<GameRecord | null> {
  return safeInvoke("link_duplicate_games", { gameA: a, gameB: b }, () => {
    const ga = memGames.find((g) => g.id === a) ?? null;
    if (ga && !ga.linkedGameIds.includes(b)) {
      ga.linkedGameIds = [...ga.linkedGameIds, b];
    }
    return ga;
  });
}

export interface PlatformSyncReport {
  fetched: number;
  matched: number;
  providers: string[];
  error?: string | null;
}

/** Steam / Xbox / Nintendo playtime and achievements from the Friendo Voice profile. */
/** Covers, heroes, logos and HD widescreen backdrops for games missing artwork. */
export function fillMissingArt(force = false): Promise<number> {
  return safeInvoke("fill_missing_art", { force }, () => 0);
}

/**
 * Looks up play modes (co-op, split screen, online...) for games that don't have them.
 * `refresh` asks again for every game. Resolves to how many games got new modes.
 */
export function fillPlayModes(refresh = false): Promise<number> {
  return safeInvoke("fill_play_modes", { refresh }, () => 0);
}

/** Lets the user set or clear local couch-multiplayer players for any game. */
export function setGameCouchPlayers(gameId: string, maxPlayers: number | null): Promise<GameRecord> {
  return safeInvoke("set_game_couch_players", { gameId, maxPlayers }, () => {
    const base = memGames.find((g) => g.id === gameId) ?? memGames[0];
    const tags = (base.playModes ?? []).filter((t: string) => !["coop_local", "pvp_local", "shared_screen"].includes(t));
    if (maxPlayers && maxPlayers >= 2) tags.push("multiplayer", "shared_screen");
    else if (maxPlayers === 1 && !tags.includes("single")) tags.push("single");
    const updated: GameRecord = {
      ...base,
      id: gameId,
      playModes: tags,
      maxLocalPlayers: maxPlayers && maxPlayers >= 2 ? maxPlayers : null,
      playModesCheckedAt: maxPlayers !== null ? Date.now() : null,
    };
    const idx = memGames.findIndex((g) => g.id === gameId);
    if (idx >= 0) memGames[idx] = updated;
    return updated;
  });
}

/** Prefetches short game music themes in the background after library sync. */
export function prefetchGameThemes(limit = 10): Promise<number> {
  return safeInvoke("prefetch_game_themes", { limit }, () => 0);
}

export interface DriveInfo { root:string; free:number; total:number }
export interface InstallInfo { folder:string; bytes:number|null; shared:boolean }
export const storageDrives = () => safeInvoke<DriveInfo[]>("storage_drives", undefined, () => []);
export const gameStorage = (gameId:string) => safeInvoke<InstallInfo|null>("game_storage", {gameId}, () => null);
export const openGameFolder = (gameId:string) => safeInvoke<void>("open_game_folder", {gameId}, () => { throw createLocalizedError("common.desktopOnly"); });

export function playerSnapshot(refresh = false): Promise<import("../state/player").PlayerSnapshot> {
  return safeInvoke("player_snapshot", { refresh }, () => ({ offline:false, voice:null, local:[] }));
}

export function playerTrophies(owner:string, provider:string, external:string): Promise<import("../state/player").VoiceTrophy[] | null> {
  return safeInvoke("player_trophies", { owner, provider, external }, () => null);
}

export function syncPlatformStats(refresh = false): Promise<PlatformSyncReport> {
  return safeInvoke("sync_platform_stats", { refresh }, () => ({ fetched: 0, matched: 0, providers: [], error: "offline" }));
}

/** Sends an emulator session to the Friendo Voice profile (other games are counted by the platforms). */
export function reportVoiceSession(recap: SessionRecap): Promise<boolean> {
  return safeInvoke("report_voice_session", { recap }, () => false);
}

export function detectEmulators(): Promise<EmulatorProfile[]> {
  return safeInvoke("detect_emulators", undefined, () => []);
}

export interface GameTheme { path: string; title: string }

export type GameArtwork = {hero:string | null; card:string | null};
export function getGameBackdrop(gameId: string): Promise<GameArtwork | null> {
  return safeInvoke("game_backdrop", { gameId }, () => null);
}

export function getGameTheme(gameId: string, download = false, retry = false): Promise<GameTheme | null> {
  return safeInvoke("game_theme", { gameId, download, retry }, () => null);
}

export function scrapeGameMedia(gameId: string, source = "auto"): Promise<GameRecord | null> {
  return safeInvoke("scrape_game_media", { gameId, source }, () => {
    return memGames.find((g) => g.id === gameId) ?? null;
  });
}

export function searchGameArtwork(
  gameId: string,
  slot: ArtworkSlot,
  query?: string,
  limit = 16,
): Promise<ArtworkChoice[]> {
  return safeInvoke("search_game_artwork", { gameId, slot, query: query?.trim() || null, limit }, () => []);
}

export function fetchGameInsights(gameId: string): Promise<GameInsights> {
  return safeInvoke("fetch_game_insights", { gameId }, () => ({
    gameId,
    wikipediaSummary: null,
    wikipediaUrl: null,
    speedruns: [],
  }));
}

// ============================================================================
// 2. Launch & Standby
// ============================================================================
export function launchGame(
  gameId: string,
  musicTimestampSec?: number,
): Promise<ActiveGameSession> {
  return safeInvoke("launch_game", { gameId, musicTimestampSec }, () => {
    const game = memGames.find((g) => g.id === gameId);
    const session: ActiveGameSession = {
      sessionId: `sess-${Date.now()}-${String(++memSessionSequence).padStart(8, "0")}`,
      gameId,
      gameTitle: game?.title ?? gameId,
      provider: game?.provider ?? "manual",
      platformId: game?.platformId ?? "pc",
      startedAt: Date.now(),
      elapsedMs: 0,
      standbyActive: true,
      standbyRssMb: 38.4,
      achievementsAtStart: game?.achievementsUnlocked ?? 0,
      achievementsNow: game?.achievementsUnlocked ?? 0,
      screenshotsCount: 0,
      missedAlertsCount: 0,
      modoGamerActive: memModoGamer.active,
    };
    memActiveSession = session;
    return session;
  });
}

export function getActiveSession(): Promise<ActiveGameSession | null> {
  return safeInvoke("get_active_session", undefined, () => memActiveSession);
}

/** "Encerrar jogo": closes the game itself, then ends the session (recap). */
export function endGame(): Promise<SessionRecap | null> {
  return safeInvoke("end_game", undefined, () => forceEndSession());
}

export function forceEndSession(): Promise<SessionRecap | null> {
  return safeInvoke("force_end_session", undefined, () => {
    if (!memActiveSession) return null;
    const endedAt = Date.now();
    const durationMs = Math.max(1000, endedAt - memActiveSession.startedAt);
    const recap: SessionRecap = {
      sessionId: memActiveSession.sessionId,
      gameId: memActiveSession.gameId,
      gameTitle: memActiveSession.gameTitle,
      platformLabel: memGames.find((g) => g.id === memActiveSession?.gameId)?.platformLabel ?? memActiveSession.platformId,
      startedAt: memActiveSession.startedAt,
      endedAt,
      durationMs,
      totalPlayTimeMs: durationMs,
      trophiesEarned: [],
      newScreenshots: [],
      missedAlertsCount: memActiveSession.missedAlertsCount,
      resumeMusicTimestampSec: null,
    };
    memActiveSession = null;
    const { sessionId, gameId, gameTitle, platformLabel, startedAt } = recap;
    memSessionRecaps.push({ sessionId, gameId, gameTitle, platformLabel, startedAt, endedAt, durationMs, trophyCount: 0, captureCount: 0 });
    return recap;
  });
}

/** Read-only history of games recorded by this launcher, never an online profile. */
export function listLocalSessions(query: { gameId?: string; endedSince?: number | null; before?: LocalSessionCursor | null } = {}): Promise<LocalSessionPage> {
  const { gameId = null, endedSince = null, before = null } = query;
  return safeInvoke("list_local_sessions", { gameId, endedSince, before }, () => {
    const known = new Map(memGames.map((g) => [g.id, g]));
    const matches = memSessionRecaps.filter((s) => {
      const game = known.get(s.gameId);
      return (!gameId || s.gameId === gameId) && (endedSince === null || s.endedAt >= endedSince) &&
        game?.provider !== "windows_app" && (!game?.hidden || memSettings.showHiddenGames);
    }).sort((a, b) => b.endedAt - a.endedAt || (a.sessionId > b.sessionId ? -1 : a.sessionId < b.sessionId ? 1 : 0));
    const page = matches.filter((s) => !before || s.endedAt < before.endedAt ||
      (s.endedAt === before.endedAt && s.sessionId < before.sessionId));
    const sessions = page.slice(0, 30);
    const last = page.length > 30 ? sessions.at(-1) : null;
    return {
      sessions,
      nextCursor: last ? { endedAt: last.endedAt, sessionId: last.sessionId } : null,
      sessionCount: matches.length,
      durationMs: matches.reduce((sum, s) => sum + s.durationMs, 0),
      gameCount: new Set(matches.map((s) => s.gameId)).size,
    };
  });
}

export function localSessionCaptures(sessionId: string): Promise<string[]> {
  return safeInvoke("local_session_captures", { sessionId }, () => []);
}

export function toggleQuickOverlay(): Promise<boolean> {
  return safeInvoke("toggle_quick_overlay", undefined, () => true);
}

/** Shows the notification window over the game; false when the launcher or the HUD is in front. */
export async function showToastWindow(): Promise<boolean> {
  return safeInvoke("show_toast_window", undefined, () => false);
}

export async function hideToastWindow(): Promise<void> {
  return safeInvoke("hide_toast_window", undefined, () => undefined);
}

// ============================================================================
// 3. Achievements (RetroAchievements + Steam + Xbox + Epic)
// ============================================================================
export function fetchGameAchievements(gameId: string): Promise<GameAchievementsSummary> {
  return safeInvoke("fetch_game_achievements", { gameId }, () => ({
    gameId,
    gameTitle: memGames.find((g) => g.id === gameId)?.title ?? gameId,
    platformId: memGames.find((g) => g.id === gameId)?.platformId ?? "pc",
    provider: "retroachievements",
    unlocked: 0,
    total: 0,
    pointsEarned: 0,
    pointsTotal: 0,
    completionPct: 0,
    masteredHardcore: false,
    beaten: false,
    achievements: [],
  }));
}

/** Overview by default, with individual achievements only for a specified game. */
export function listAllAchievements(gameId?: string): Promise<GameAchievementsSummary[]> {
  return safeInvoke("list_all_achievements", { gameId: gameId ?? null }, () => []);
}

export function hashRom(
  gameId: string,
): Promise<{ gameId: string; romHashRa: string | null; raGameId: number | null }> {
  return safeInvoke("hash_rom", { gameId }, () => ({
    gameId,
    romHashRa: null,
    raGameId: null,
  }));
}

export function fetchRaFriends(): Promise<RaFriendComparison[]> {
  return safeInvoke("fetch_ra_friends", undefined, () => []);
}

// ============================================================================
// 4. Social (Friendo Voice + Discord RPC + Chirpers)
// ============================================================================
export function friendoLogin(
  apiUrl: string,
  email: string,
  password: string,
): Promise<SocialStateResponse> {
  return safeInvoke("friendo_login", { apiUrl, email, password }, () => {
    memSettings = {
      ...memSettings,
      friendoVoiceApiUrl: apiUrl || memSettings.friendoVoiceApiUrl,
      friendoVoiceEmail: email,
    };
    memProfile = {
      ...memProfile,
      username: email.split("@")[0] || memProfile.username,
      connectedFriendoVoice: true,
    };
    return {
      profile: { ...memProfile },
      friends: [...memFriends],
      voiceCall: { ...memVoiceCall },
    };
  });
}

export function friendoLogout(): Promise<SocialStateResponse> {
  return safeInvoke("friendo_logout", undefined, () => {
    memProfile = { ...memProfile, connectedFriendoVoice: false };
    memVoiceCall = {
      connected: false,
      roomName: null,
      channelName: null,
      muted: false,
      deafened: false,
      participants: [],
    };
    return {
      profile: { ...memProfile },
      friends: [...memFriends],
      voiceCall: { ...memVoiceCall },
    };
  });
}

export function getSocialState(): Promise<SocialStateResponse> {
  return safeInvoke("get_social_state", undefined, () => ({
    profile: { ...memProfile },
    friends: [...memFriends],
    voiceCall: { ...memVoiceCall },
  }));
}

export function updateProfileStatus(
  customStatus: string,
  presence: PresenceMode,
  chirperId: string,
): Promise<SocialProfile> {
  return safeInvoke("update_profile_status", { customStatus, presence, chirperId }, () => {
    memProfile = { ...memProfile, customStatus, presence, chirperId };
    memSettings = {
      ...memSettings,
      profileCustomStatus: customStatus,
      presenceMode: presence,
      profileChirperId: chirperId,
    };
    return { ...memProfile };
  });
}

export function getMessages(channelId: string): Promise<DirectMessage[]> {
  return safeInvoke("get_messages", { channelId }, () => {
    return [...(memMessages.get(channelId) ?? [])];
  });
}

export function sendMessage(
  channelId: string,
  content: string,
  sketchDataUrl?: string | null,
  netplayRoomCode?: string | null,
  netplayGameTitle?: string | null,
): Promise<DirectMessage> {
  return safeInvoke(
    "send_message",
    {
      channelId,
      content,
      sketchDataUrl: sketchDataUrl ?? null,
      netplayRoomCode: netplayRoomCode ?? null,
      netplayGameTitle: netplayGameTitle ?? null,
    },
    () => {
      const msg: DirectMessage = {
        id: `msg-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
        channelId,
        authorId: memProfile.userId,
        authorName: memProfile.displayName,
        authorAvatar: memProfile.avatarUrl,
        content,
        sketchDataUrl: sketchDataUrl ?? null,
        netplayRoomCode: netplayRoomCode ?? null,
        netplayGameTitle: netplayGameTitle ?? null,
        timestamp: Date.now(),
        reactions: [],
      };
      const existing = memMessages.get(channelId) ?? [];
      memMessages.set(channelId, [...existing, msg]);
      return msg;
    },
  );
}

export function joinVoiceChannel(
  channelId: string,
  channelName: string,
  guildId?: string | null,
): Promise<VoiceJoin> {
  return safeInvoke("join_voice_channel", { channelId, channelName, guildId: guildId ?? null }, () => {
    memVoiceCall = {
      connected: true,
      roomName: channelId,
      channelName,
      muted: false,
      deafened: false,
      participants: [{ id: memProfile.userId, name: memProfile.displayName, speaking: false, muted: false }],
    };
    return { call: { ...memVoiceCall }, livekit: null };
  });
}

// Servers, channels and voice rooms. The browser preview shows a small demo server.
const DEMO_GUILD: GuildSummary = { id: "demo", name: "Friendo", iconUrl: null };
const DEMO_CHANNELS: GuildChannel[] = [
  { id: "demo-geral", guildId: "demo", name: "geral", kind: "text", parentId: null, position: 0, members: [] },
  { id: "demo-cat", guildId: "demo", name: "Jogatina", kind: "category", parentId: null, position: 1, members: [] },
  { id: "demo-jogos", guildId: "demo", name: "jogos", kind: "text", parentId: "demo-cat", position: 0, members: [] },
  {
    id: "demo-sala",
    guildId: "demo",
    name: "Sala principal",
    kind: "voice",
    parentId: "demo-cat",
    position: 1,
    members: [
      { userId: "f1", name: "Ana", muted: false, deafened: false },
      { userId: "f2", name: "Rafa", muted: true, deafened: false },
    ],
  },
  { id: "demo-sala2", guildId: "demo", name: "Retrô", kind: "voice", parentId: "demo-cat", position: 2, members: [] },
];

export function listGuilds(): Promise<GuildSummary[]> {
  return safeInvoke("list_guilds", undefined, () => [DEMO_GUILD]);
}

export function listGuildChannels(guildId: string): Promise<GuildChannel[]> {
  return safeInvoke("list_guild_channels", { guildId }, () => (guildId === DEMO_GUILD.id ? DEMO_CHANNELS : []));
}

export function getVoiceRooms(): Promise<Record<string, VoiceMember[]>> {
  return safeInvoke("voice_rooms", undefined, () => ({}));
}

export function leaveVoiceChannel(): Promise<VoiceCallState> {
  return safeInvoke("leave_voice_channel", undefined, () => {
    memVoiceCall = {
      connected: false,
      roomName: null,
      channelName: null,
      muted: false,
      deafened: false,
      participants: [],
    };
    return { ...memVoiceCall };
  });
}

export function toggleVoiceMute(): Promise<VoiceCallState> {
  return safeInvoke("toggle_voice_mute", undefined, () => {
    memVoiceCall = {
      ...memVoiceCall,
      muted: !memVoiceCall.muted,
      participants: memVoiceCall.participants.map((p) =>
        p.id === memProfile.userId ? { ...p, muted: !memVoiceCall.muted, speaking: false } : p,
      ),
    };
    return { ...memVoiceCall };
  });
}

export function toggleVoiceDeafen(): Promise<VoiceCallState> {
  return safeInvoke("toggle_voice_deafen", undefined, () => {
    const nextDeafen = !memVoiceCall.deafened;
    memVoiceCall = {
      ...memVoiceCall,
      deafened: nextDeafen,
      muted: nextDeafen ? true : memVoiceCall.muted,
    };
    return { ...memVoiceCall };
  });
}

export function listChirpers(): Promise<ChirperMascot[]> {
  return safeInvoke("list_chirpers", undefined, () => [...CHIRPER_MASCOTS]);
}

export function triggerTestNotification(): Promise<DashNotification> {
  return safeInvoke("trigger_test_notification", undefined, () => {
    const notif: DashNotification = {
      id: `notif-${Date.now()}`,
      kind: "chirper",
      title: `${memProfile.displayName} via Chirper`,
      body: memProfile.customStatus || "Teste da Dash Notification Bar do Friendo Launcher!",
      sourceApp: "Friendo Voice",
      chirperId: memProfile.chirperId,
      iconUrl: null,
      timestamp: Date.now(),
      read: false,
    };
    memNotifications = [notif, ...memNotifications].slice(0, 50);
    return notif;
  });
}

// ============================================================================
// 5. Notifications
// ============================================================================
export function listNotifications(): Promise<DashNotification[]> {
  return safeInvoke("list_notifications", undefined, () => [...memNotifications]);
}

/** Deletes the given notifications, or every read one when `ids` is missing. */
export function deleteNotifications(ids?: string[]): Promise<number> {
  return safeInvoke("delete_notifications", { ids: ids ?? null }, () => {
    const before = memNotifications.length;
    memNotifications = memNotifications.filter((n) => (ids ? !ids.includes(n.id) : !n.read));
    return before - memNotifications.length;
  });
}

export function markAllNotificationsRead(): Promise<void> {
  return safeInvoke("mark_all_notifications_read", undefined, () => {
    memNotifications = memNotifications.map((n) => ({ ...n, read: true }));
  });
}

// ============================================================================
// 6. Media / Music / Captures / LiNKS / RSS
// ============================================================================
export function scanMusic(): Promise<MusicTrack[]> {
  return safeInvoke("scan_music", undefined, () => []);
}

export function fetchLyrics(artist: string, title: string): Promise<LyricsLine[]> {
  return safeInvoke("fetch_lyrics", { artist, title }, () => []);
}

export function getSmtcState(): Promise<SmtcMediaState> {
  return safeInvoke("get_smtc_state", undefined, () => ({
    available: false,
    sourceApp: null,
    title: null,
    artist: null,
    album: null,
    playing: false,
    positionSec: 0,
    durationSec: 0,
  }));
}

export function smtcCommand(cmd: SmtcCommandKind): Promise<SmtcMediaState> {
  return safeInvoke("smtc_command", { cmd }, () => ({
    available: false,
    sourceApp: null,
    title: null,
    artist: null,
    album: null,
    playing: false,
    positionSec: 0,
    durationSec: 0,
  }));
}

export function scanGallery(): Promise<MediaGalleryItem[]> {
  return safeInvoke("scan_gallery", undefined, () => []);
}

export function primaryHdrActive(): Promise<boolean> {
  return safeInvoke("primary_hdr_active", undefined, () => window.matchMedia?.("(dynamic-range: high)")?.matches ?? false);
}

export interface GalleryPreview {
  path: string;
  hdr: boolean;
  duration: number | null;
}

export async function galleryPreview(filePath: string): Promise<GalleryPreview | null> {
  if (!isTauriRuntime()) return null;
  try {
    // A missing codec is local to the card, never a cascade of error toasts.
    return await invoke<GalleryPreview>("gallery_preview", { filePath });
  } catch {
    return null;
  }
}

export interface SystemVolume {
  level: number;
  muted: boolean;
}
let memVolume: SystemVolume = { level: 0.6, muted: false };

/** Windows master volume (the overlay's volume control). */
export function getSystemVolume(): Promise<SystemVolume> {
  return safeInvoke("get_system_volume", undefined, () => ({ ...memVolume }));
}

/** `deltaSteps` moves in 5% steps; `level` (0–1) sets it directly. */
export function setSystemVolume(opts: { level?: number; deltaSteps?: number }): Promise<SystemVolume> {
  return safeInvoke("set_system_volume", { level: opts.level ?? null, deltaSteps: opts.deltaSteps ?? null }, () => {
    const steps = Math.round(memVolume.level * 20) + (opts.deltaSteps ?? 0);
    const level = opts.level ?? Math.max(0, Math.min(20, steps)) / 20;
    memVolume = { level, muted: level > 0 ? false : memVolume.muted };
    return { ...memVolume };
  });
}

export function setSystemMute(muted: boolean): Promise<SystemVolume> {
  return safeInvoke("set_system_mute", { muted }, () => {
    memVolume = { ...memVolume, muted };
    return { ...memVolume };
  });
}

/** The running game's own volume in the Windows mixer (null: the game has no audio yet). */
export function getGameVolume(): Promise<SystemVolume | null> {
  return safeInvoke("game_volume", {}, () => null);
}

export function setGameVolume(v: { level?: number; muted?: boolean }): Promise<SystemVolume | null> {
  return safeInvoke("game_volume", { level: v.level ?? null, muted: v.muted ?? null }, () => null);
}

export type ReplayProvider = "nvidia" | "amd" | "gamebar" | "none";

export interface NvidiaReplayResult {
  /** Active capture provider detected on Windows. */
  provider?: ReplayProvider;
  /** Human-readable provider name ("NVIDIA App", "AMD Adrenalin", "Xbox Game Bar"...). */
  providerLabel?: string;
  /** The detected capture provider is running/enabled. */
  running: boolean;
  instantReplayOn: boolean | null;
  recording?: boolean | null;
  /** Whether the provider's own capture notifications are enabled, when reported. */
  notificationsEnabled?: boolean | null;
  /** False when the provider already shows its own capture notification. */
  friendoShouldNotify?: boolean;
  supportsToggle?: boolean;
  supportsRecord?: boolean;
  /** The saved clip, copied into Friendo Screenshots. */
  item: MediaGalleryItem | null;
  message: string | null;
}

export interface NvidiaStatus {
  provider?: ReplayProvider;
  providerLabel?: string;
  running: boolean;
  /** The NVIDIA App's MCP server answered (127.0.0.1:13508). */
  mcp: boolean;
  instantReplayOn: boolean | null;
  recording: boolean | null;
  notificationsEnabled?: boolean | null;
  supportsToggle?: boolean;
  supportsRecord?: boolean;
  saveShortcut?: string | null;
  recordShortcut?: string | null;
}

/** Universal video replay & recording ("save", "toggle", or "record") across NVIDIA, AMD Adrenalin, and Xbox Game Bar. */
export function nvidiaReplay(action: "save" | "toggle" | "record", gameId?: string): Promise<NvidiaReplayResult> {
  return safeInvoke("nvidia_replay", { action, gameId: gameId ?? null }, () => ({
    provider: "none",
    providerLabel: "Nenhum gravador",
    running: false,
    instantReplayOn: null,
    recording: null,
    notificationsEnabled: null,
    friendoShouldNotify: true,
    supportsToggle: false,
    supportsRecord: false,
    item: null,
    message: null,
  }));
}

export function nvidiaStatus(): Promise<NvidiaStatus> {
  return safeInvoke("nvidia_replay_available", undefined, () => ({
    provider: "none",
    providerLabel: "Nenhum gravador",
    running: false,
    mcp: false,
    instantReplayOn: null,
    recording: null,
    notificationsEnabled: null,
    supportsToggle: false,
    supportsRecord: false,
    saveShortcut: null,
    recordShortcut: null,
  }));
}

/** The game going out to a Friendo Voice room (native capture, published as "<id>~tela"). */
/** One connected XInput pad's power (see `src-tauri/src/input/battery.rs`). */
export interface ControllerBattery {
  /** Player slot 0-3 (player 1-4). */
  slot: number;
  source: "wired" | "battery" | "unknown";
  level: "empty" | "low" | "medium" | "full" | null;
  percent: number | null;
  name?: string;
  exactPercent?: boolean;
}

/** Battery of the connected pads. Outside Tauri (preview/tests) there are none. */
export function getControllerBattery(): Promise<ControllerBattery[]> {
  return safeInvoke("get_controller_battery", undefined, () => []);
}

export type GameStreamPhase = "idle" | "connecting" | "live" | "reconnecting" | "error";

export interface GameStreamState {
  live: boolean;
  /** Lifecycle stage: idle, connecting, live, reconnecting, or error. */
  status?: GameStreamPhase;
  channelId?: string | null;
  channelName?: string | null;
  audio: boolean;
  /** The whole screen instead of only the game window. */
  wholeScreen?: boolean;
  /** Window being captured. */
  source?: string | null;
  startedAt?: number | null;
  error?: string | null;
  /** Waiting for the first frames. */
  starting?: boolean;
  /** Hardware encoder in use (h264_nvenc...). */
  encoder?: string | null;
  /** True once at least one encoded video frame/stats tick has been confirmed. */
  firstFrameSent?: boolean;
  firstFrameAt?: number | null;
  sourceResolution?: string | null;
  width?: number | null;
  height?: number | null;
  fps?: number | null;
  bitrateKbps?: number | null;
  configuredBitrateKbps?: number | null;
  configuredFps?: number | null;
  warnings?: string[];
  lastWarning?: string | null;
  reconnectCount?: number;
  packetLossWarnings?: number;
  connectionNote?: string | null;
}

export function getGameStream(): Promise<GameStreamState> {
  return safeInvoke("game_stream_state", undefined, () => ({ live: false, audio: false }));
}

/** Streams the running game to a voice room (the current one by default). */
export function startGameStream(opts: { channelId: string; channelName: string; audio: boolean; wholeScreen?: boolean }): Promise<GameStreamState> {
  return safeInvoke("start_game_stream", opts, () => ({ live: false, audio: false, error: "@@i18n:common.desktopOnly" }));
}

export function stopGameStream(): Promise<GameStreamState> {
  return safeInvoke("stop_game_stream", undefined, () => ({ live: false, audio: false }));
}

export function captureScreenshot(gameId?: string): Promise<MediaGalleryItem> {
  return safeInvoke("capture_screenshot", { gameId: gameId ?? null }, () => {
    const now = Date.now();
    return {
      id: `shot-${now}`,
      kind: "screenshot",
      title: `Captura_${new Date(now).toISOString().slice(11, 19).replace(/:/g, "-")}.png`,
      filePath: "",
      folderLabel: "Friendo Captures",
      gameId: gameId ?? null,
      favorite: false,
      createdAt: now,
      sizeBytes: 0,
    };
  });
}

export function saveInstantReplay(seconds: number, gameId?: string): Promise<MediaGalleryItem> {
  return safeInvoke("save_instant_replay", { seconds, gameId: gameId ?? null }, () => {
    const now = Date.now();
    return {
      id: `clip-${now}`,
      kind: "clip",
      title: `Replay_${seconds}s_${new Date(now).toISOString().slice(11, 19).replace(/:/g, "-")}.mp4`,
      filePath: "",
      folderLabel: "Friendo Captures",
      gameId: gameId ?? null,
      favorite: false,
      createdAt: now,
      sizeBytes: 0,
    };
  });
}

export function editPhotoCopy(
  filePath: string,
  crop: PhotoCropRect,
  brightness: number,
  contrast: number,
): Promise<MediaGalleryItem> {
  return safeInvoke(
    "edit_photo_copy",
    {
      filePath,
      cropX: crop.x,
      cropY: crop.y,
      cropWidth: crop.width,
      cropHeight: crop.height,
      crop,
      brightness,
      contrast,
    },
    () => {
      const now = Date.now();
      return {
        id: `edit-${now}`,
        kind: "photo",
        title: `Editada_${now}.png`,
        filePath,
        folderLabel: "Friendo Edições",
        gameId: null,
        favorite: false,
        createdAt: now,
        sizeBytes: 0,
      };
    },
  );
}




export function listRssFeeds(): Promise<RssFeed[]> {
  return safeInvoke("list_rss_feeds", undefined, () => [...memRssFeeds]);
}

export function saveRssFeeds(feeds: RssFeed[]): Promise<RssFeed[]> {
  return safeInvoke("save_rss_feeds", { feeds }, () => {
    memRssFeeds = [...feeds];
    return [...memRssFeeds];
  });
}

export function fetchRssArticles(): Promise<RssArticle[]> {
  return safeInvoke("fetch_rss_articles", undefined, () => []);
}

// ============================================================================
// 7. Netplay (Friendo Play)
// ============================================================================

export function createNetplayRoom(gameId: string): Promise<NetplayRoom> {
  return safeInvoke("create_netplay_room", { gameId }, () => {
    const chars = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    const part = () => Array.from({ length: 4 }, () => chars[Math.floor(Math.random() * chars.length)]).join("");
    const game = memGames.find((g) => g.id === gameId);
    const room: NetplayRoom = {
      roomCode: `${part()}-${part()}`,
      hostName: memProfile.displayName,
      gameId,
      gameTitle: game?.title ?? gameId,
      emulatorId: game?.emulatorId ?? "retroarch",
      emulatorVersion: "auto",
      romHash: game?.romHashRa ?? null,
      transport: "tailscale",
      hostVirtualIp: "100.64.0.1",
      port: 55435,
      peers: [{ name: memProfile.displayName, virtualIp: "100.64.0.1", hashMatch: "same_build", pingMs: null }],
      status: "hosting",
      createdAt: Date.now(),
    };
    memNetplayRoom = room;
    return room;
  });
}

/** `inviteCode` is the code from a chat invite: `ABCD-1234@100.64.0.7:55435`. */
export function joinNetplayRoom(inviteCode: string, gameId: string): Promise<NetplayRoom> {
  return safeInvoke("join_netplay_room", { roomCode: inviteCode, gameId }, () => {
    const [code, host = "100.64.0.1:55435"] = inviteCode.split("@");
    const [ip, port] = host.split(":");
    const game = memGames.find((g) => g.id === gameId);
    const room: NetplayRoom = {
      roomCode: code.toUpperCase(),
      hostName: "Host",
      gameId,
      gameTitle: game?.title ?? gameId,
      emulatorId: game?.emulatorId ?? "retroarch",
      emulatorVersion: "auto",
      romHash: game?.romHashRa ?? null,
      transport: "tailscale",
      hostVirtualIp: ip,
      port: Number(port) || 55435,
      peers: [{ name: memProfile.displayName, virtualIp: "100.64.0.3", hashMatch: "unknown", pingMs: null }],
      status: "joined",
      createdAt: Date.now(),
    };
    memNetplayRoom = room;
    return room;
  });
}

export function netplayInviteCode(): Promise<string | null> {
  return safeInvoke("netplay_invite_code", undefined, () =>
    memNetplayRoom ? `${memNetplayRoom.roomCode}@${memNetplayRoom.hostVirtualIp}:${memNetplayRoom.port}` : null,
  );
}

export function launchNetplayGame(): Promise<ActiveGameSession> {
  return safeInvoke("launch_netplay_game", undefined, () => {
    throw createLocalizedError("common.desktopOnly");
  });
}

export function getNetplayRoom(): Promise<NetplayRoom | null> {
  return safeInvoke("get_netplay_room", undefined, () => memNetplayRoom);
}

export function leaveNetplayRoom(): Promise<void> {
  return safeInvoke("leave_netplay_room", undefined, () => {
    memNetplayRoom = null;
  });
}

export function detectTailscale(): Promise<TailscaleStatus> {
  return safeInvoke("detect_tailscale", undefined, () => ({
    installed: false,
    connected: false,
    selfIp: null,
    tailnetName: null,
    peers: [],
  }));
}

// ============================================================================
// 8. Settings, Themes, Vault, Modo Gamer, Backup, Game Bar, Updater, OS Helpers
// ============================================================================
export function getSystemLocale(): Promise<string> {
  return safeInvoke("get_system_locale", undefined, () => detectBrowserLocale());
}

/**
 * Ensures any legacy settings payload missing `language` stays in `"pt-BR"`
 * while preserving all other fields intact.
 */
export function normalizeLoadedSettings(raw: Partial<ShellSettings> & Record<string, unknown>): ShellSettings {
  return {
    ...createDefaultShellSettings(),
    ...raw,
    language: normalizeLegacyLanguage(raw.language),
  };
}

export async function getSettings(): Promise<ShellSettings> {
  const loaded = await safeInvoke<ShellSettings>("get_settings", undefined, () => ({ ...memSettings }));
  return normalizeLoadedSettings(loaded as Partial<ShellSettings> & Record<string, unknown>);
}

export function saveSettings(settings: ShellSettings): Promise<ShellSettings> {
  return safeInvoke("save_settings", { settings }, () => {
    memSettings = { ...settings };
    memProfile = {
      ...memProfile,
      displayName: settings.profileDisplayName,
      customStatus: settings.profileCustomStatus,
      chirperId: settings.profileChirperId,
      presence: settings.presenceMode,
    };
    return { ...memSettings };
  });
}

export function detectFriendoVoiceApp(): Promise<boolean> {
  return safeInvoke("detect_friendo_voice_app", undefined, () => false);
}

export function friendoConnectFromApp(): Promise<SocialStateResponse> {
  return safeInvoke("friendo_connect_from_app", undefined, () => {
    memProfile = { ...memProfile, connectedFriendoVoice: true };
    return { profile: { ...memProfile }, friends: [...memFriends], voiceCall: { ...memVoiceCall } };
  });
}

export function readClipboardText(): Promise<string | null> {
  return safeInvoke("read_clipboard_text", undefined, async () => {
    try {
      return (await navigator.clipboard?.readText?.()) || null;
    } catch {
      return null;
    }
  });
}

export function setSecret(key: string, value: string): Promise<string[]> {
  return safeInvoke("set_secret", { key, value }, () => {
    if (value.trim()) {
      if (!memSecrets.includes(key)) memSecrets = [...memSecrets, key];
    } else {
      memSecrets = memSecrets.filter((k) => k !== key);
    }
    return [...memSecrets];
  });
}

export function listSecretKeys(): Promise<string[]> {
  return safeInvoke("list_secret_keys", undefined, () => [...memSecrets]);
}

export function listLibraryRoots(): Promise<LibraryRoot[]> {
  return safeInvoke("list_library_roots", undefined, () => [...memRoots]);
}

export function saveLibraryRoots(roots: LibraryRoot[]): Promise<LibraryRoot[]> {
  return safeInvoke("save_library_roots", { roots }, () => {
    memRoots = roots.filter((r) => !r.id.startsWith("auto:"));
    return [...memRoots];
  });
}

let memRoots: LibraryRoot[] = [];

export function listCustomThemes(): Promise<ThemePreset[]> {
  return safeInvoke("list_custom_themes", undefined, () => [...memCustomThemes]);
}

export function importThemeZip(zipPath: string): Promise<ThemePreset> {
  return safeInvoke("import_theme_zip", { zipPath }, () => {
    const baseName =
      zipPath.split(/[\\/]/).pop()?.replace(/_THEME\.zip$/i, "").replace(/\.zip$/i, "") ||
      "Tema Importado";
    const theme: ThemePreset = {
      id: `custom_${Date.now()}`,
      name: baseName,
      category: "custom",
      isLight: false,
      bgBase: "#0a0b0e",
      bgPanel: "#101115",
      bgSurface: "#14161a",
      bgCard: "#191b20",
      accent: "#d8304b",
      accentSoft: "rgba(216, 48, 75, 0.16)",
      wine: "#5c0d1a",
      cream: "#f3e6d1",
      sage: "#aeb3a2",
      waveColorA: "#5c0d1a",
      waveColorB: "#d8304b",
      waveColorC: "#f3e6d1",
      particleColor: "#f3e6d1",
    };
    memCustomThemes = [...memCustomThemes, theme];
    return theme;
  });
}

export function getModoGamerStatus(): Promise<ModoGamerStatus> {
  return safeInvoke("get_modo_gamer_status", undefined, () => ({ ...memModoGamer }));
}

export function previewModoGamer(): Promise<ModoGamerPreview> {
  return safeInvoke("preview_modo_gamer", undefined, () => {
    const excluded = new Set((memModoGamer.excludedProcesses ?? []).map((p) => p.toLowerCase()));
    const candidates = memModoGamer.targetProcesses.map((name, i) => ({
      name,
      running: i < 2,
      instanceCount: i < 2 ? 1 : 0,
      ramMb: i < 2 ? 180 + i * 60 : 0,
      selected: !excluded.has(name.toLowerCase()),
      protected: false,
    }));
    const runningSelected = candidates.filter((c) => c.running && c.selected);
    return {
      candidates,
      runningSelectedCount: runningSelected.length,
      estimatedRamMb: runningSelected.reduce((sum, c) => sum + c.ramMb, 0),
      protectedExamples: ["explorer.exe", "dwm.exe", "audiodg.exe", "friendo-launcher.exe", "Friendo Voice.exe"],
      wslShutdownEnabled: memModoGamer.wslShutdownEnabled,
    };
  });
}

export function configureModoGamer(
  enabled: boolean,
  wslShutdownEnabled: boolean,
  excludedProcesses: string[],
): Promise<ModoGamerStatus> {
  return safeInvoke(
    "configure_modo_gamer",
    { enabled, wslShutdownEnabled, excludedProcesses },
    () => {
      memModoGamer = {
        ...memModoGamer,
        enabled,
        wslShutdownEnabled,
        excludedProcesses: [...excludedProcesses],
      };
      return { ...memModoGamer };
    },
  );
}

export function activateModoGamerWithSelection(selectedProcesses: string[]): Promise<ModoGamerStatus> {
  return safeInvoke("activate_modo_gamer_with_selection", { selectedProcesses }, () => {
    memModoGamer = {
      ...memModoGamer,
      active: true,
      suspendedProcesses: [...selectedProcesses],
      freedRamMb: selectedProcesses.length * 180,
    };
    return { ...memModoGamer };
  });
}

export function toggleModoGamerBoost(activate: boolean): Promise<ModoGamerStatus> {
  return safeInvoke("toggle_modo_gamer_boost", { activate }, () => {
    const excluded = new Set((memModoGamer.excludedProcesses ?? []).map((p) => p.toLowerCase()));
    const activeTargets = memModoGamer.targetProcesses.filter((p) => !excluded.has(p.toLowerCase()));
    memModoGamer = {
      ...memModoGamer,
      active: activate,
      suspendedProcesses: activate ? activeTargets.slice(0, 2) : [],
      freedRamMb: activate ? activeTargets.slice(0, 2).length * 210 : 0,
    };
    return { ...memModoGamer };
  });
}

export function checkGameBarConflicts(): Promise<GameBarConflictStatus> {
  return safeInvoke("check_game_bar_conflicts", undefined, () => ({ ...memGameBar }));
}

export function setGameBarHijackDisabled(disabled: boolean): Promise<GameBarConflictStatus> {
  return safeInvoke("set_game_bar_hijack_disabled", { disabled }, () => {
    memGameBar = {
      ...memGameBar,
      gameBarGuideHijackEnabled: !disabled,
    };
    return { ...memGameBar };
  });
}

export function exportBackupZip(
  outPath: string,
): Promise<{ path: string; sizeBytes: number }> {
  return safeInvoke("export_backup_zip", { outPath }, () => ({
    path: outPath,
    sizeBytes: 0,
  }));
}

export function restoreBackupZip(
  zipPath: string,
): Promise<{ restored: boolean; message: string }> {
  return safeInvoke("restore_backup_zip", { zipPath }, () => ({
    restored: true,
    message: `Backup selecionado: ${zipPath}`,
  }));
}

export function checkForUpdates(): Promise<UpdateCheckResult> {
  return safeInvoke("check_for_updates", undefined, () => ({
    currentVersion: "1.0.0",
    latestVersion: "1.0.0",
    updateAvailable: false,
    releaseUrl: null,
    notes: "Você já está na versão mais recente do Friendo Launcher.",
  }));
}

export async function pickFile(filters?: FileDialogFilter[]): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  try {
    const selected = await dialogOpen({
      multiple: false,
      directory: false,
      filters,
    });
    return typeof selected === "string" ? selected : null;
  } catch {
    // There is no `pick_file` backend command: treat a failed dialog as "nothing picked".
    return null;
  }
}

export async function pickSaveFile(
  defaultPath: string,
  filters?: FileDialogFilter[],
): Promise<string | null> {
  if (!isTauriRuntime()) return defaultPath;
  try {
    const selected = await dialogSave({ defaultPath, filters });
    return selected ?? null;
  } catch {
    // Never write somewhere the user didn't choose (a bare file name lands in the process folder).
    return null;
  }
}

export async function pickFolder(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  try {
    const selected = await dialogOpen({
      multiple: false,
      directory: true,
    });
    if (typeof selected === "string") return selected;
    return null;
  } catch {
    // There is no `pick_folder` backend command: treat a failed dialog as "nothing picked".
    return null;
  }
}

export async function openExternalUrl(url: string): Promise<void> {
  if (!url) return;
  if (isTauriRuntime()) {
    try {
      await shellOpen(url);
      return;
    } catch {
      await safeInvoke("open_external_url", { url }, () => undefined);
      return;
    }
  }
  if (typeof window !== "undefined") {
    window.open(url, "_blank", "noopener,noreferrer");
  }
}

export function focusMainWindow(force = false): Promise<void> {
  return safeInvoke("focus_main_window", { force }, () => undefined);
}

export function appPowerAction(action: AppPowerActionKind): Promise<void> {
  return safeInvoke("app_power_action", { action }, () => undefined);
}

// Re-export useful type guard helper
export function formatDurationMs(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(totalSec / 3600);
  const mins = Math.floor((totalSec % 3600) / 60);
  const secs = totalSec % 60;
  if (hours > 0) return `${hours}h ${String(mins).padStart(2, "0")}m`;
  if (mins > 0) return `${mins}m ${String(secs).padStart(2, "0")}s`;
  return `${secs}s`;
}

export function formatClockSec(sec: number): string {
  const safe = Math.max(0, Math.floor(Number.isFinite(sec) ? sec : 0));
  const m = Math.floor(safe / 60);
  const s = safe % 60;
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function countMasteredSummaries(summaries: GameAchievementsSummary[]): number {
  return summaries.filter((s) => s.masteredHardcore).length;
}

export function countUnlockedRecords(records: AchievementRecord[]): number {
  return records.filter((r) => r.unlocked).length;
}

// ============================================================================
// Download sources and queue
// ============================================================================
const emptyDownloads = (): DownloadsSnapshot => ({ items: [], folder: "", maxActive: 1, limitKbps: 0, freeBytes: null });
const onlyInApp = (): never => {
  throw createLocalizedError("common.desktopOnly");
};

export function listDownloadSources(): Promise<DownloadSource[]> {
  return safeInvoke("list_download_sources", undefined, () => []);
}

export function addDownloadSource(url: string): Promise<DownloadSource> {
  return safeInvoke("add_download_source", { url }, onlyInApp);
}

export function removeDownloadSource(sourceId: string): Promise<DownloadSource[]> {
  return safeInvoke("remove_download_source", { sourceId }, () => []);
}

/** Reads one source again, or all; `oldOnly` skips the ones read in the last day. */
export function refreshDownloadSources(sourceId: string | null = null, oldOnly = false): Promise<DownloadSource[]> {
  return safeInvoke("refresh_download_sources", { sourceId, oldOnly }, () => []);
}

export function gameDownloadOptions(gameId: string): Promise<DownloadOption[]> {
  return safeInvoke("game_download_options", { gameId }, () => []);
}

export function searchDownloadSources(query: string): Promise<DownloadOption[]> {
  return safeInvoke("search_download_sources", { query }, () => []);
}

export function listDownloads(): Promise<DownloadsSnapshot> {
  return safeInvoke("list_downloads", undefined, emptyDownloads);
}

export function startDownload(option: DownloadOption, mirror: number, gameId: string | null, askFiles = false): Promise<string> {
  const { sourceId, index, title } = option;
  return safeInvoke("start_download", { sourceId, index, title, mirror, gameId, askFiles }, onlyInApp);
}

export function controlDownload(downloadId: string, action: "pause" | "resume" | "remove"): Promise<void> {
  return safeInvoke("control_download", { downloadId, action }, () => undefined);
}

export function saveDownloadSettings(folder: string, maxActive: number, limitKbps: number): Promise<DownloadsSnapshot> {
  return safeInvoke("save_download_settings", { folder, maxActive, limitKbps }, () => ({ ...emptyDownloads(), folder, maxActive, limitKbps }));
}

export function downloadFiles(downloadId: string): Promise<DownloadFiles> {
  return safeInvoke("download_files", { downloadId }, () => ({ suggested: null, programs: [], archives: [], unfinished: null }));
}

export function extractDownload(downloadId: string, path: string, method: ExtractMethod): Promise<void> {
  return safeInvoke("extract_download", { downloadId, path, method }, () => undefined);
}

export function extractionOptions(downloadId: string): Promise<ExtractionOptions> {
  return safeInvoke("extraction_options", { downloadId }, () => ({ sevenZip: false, freeBytes: null }));
}

export function torrentFileChoice(downloadId: string): Promise<TorrentFileChoice> {
  return safeInvoke("torrent_file_choice", { downloadId }, () => ({ files: [], picked: [] }));
}

export function chooseTorrentFiles(downloadId: string, picked: number[]): Promise<void> {
  return safeInvoke("choose_torrent_files", { downloadId, picked }, () => undefined);
}

const driveOff = (): DriveStatus => ({ hasClient: false, hasPersonalClient: false, brokerAvailable: false, usingSharedBroker: false, connected: false, account: null });

export function savesState(gameId: string): Promise<SavesState> {
  return safeInvoke("saves_state", { gameId }, () => ({ folders: [], auto: false, exclusions: [], backups: [], driveConnected: false }));
}

export function previewSaves(gameId: string): Promise<SavePreview> {
  return safeInvoke("preview_saves", { gameId }, () => ({
    files: 0,
    bytes: 0,
    newest: null,
    sampleFiles: [],
    ignoredCacheFiles: 0,
    ignoredCustomFiles: 0,
    ignoredBytes: 0,
    likelyProgressFiles: 0,
    onlyCache: false,
    warning: null,
  }));
}

export function saveSuggestions(gameId: string): Promise<SaveSuggestion[]> {
  return safeInvoke("save_suggestions", { gameId }, () => []);
}

export function setSaveFolders(gameId: string, folders: string[], auto: boolean): Promise<void> {
  return safeInvoke("set_save_folders", { gameId, folders, auto }, () => undefined);
}

export function setSaveExclusions(gameId: string, exclusions: string[]): Promise<string[]> {
  return safeInvoke("set_save_exclusions", { gameId, exclusions }, () => [...exclusions]);
}

export function backupSaves(gameId: string): Promise<{ changed: boolean; cloud: CloudResult }> {
  return safeInvoke("backup_saves", { gameId }, () => ({ changed: false, cloud: { state: "off" as const } }));
}

export function cloudSaves(gameId: string): Promise<CloudSave[]> {
  return safeInvoke("cloud_saves", { gameId }, () => []);
}

export function restoreSaves(gameId: string, backupId: string, cloud: boolean, overwriteNewer: boolean): Promise<RestoreResult> {
  return safeInvoke("restore_saves", { gameId, backupId, cloud, overwriteNewer }, () => ({ state: "same" as const }));
}

export function driveStatus(): Promise<DriveStatus> {
  return safeInvoke("drive_status", undefined, driveOff);
}

export function connectDrive(): Promise<DriveStatus> {
  return safeInvoke("connect_drive", undefined, driveOff);
}

export function cancelDrive(): Promise<void> {
  return safeInvoke("cancel_drive", undefined, () => undefined);
}

export function disconnectDrive(): Promise<DriveStatus> {
  return safeInvoke("disconnect_drive", undefined, driveOff);
}

export function steamLibrary(): Promise<SteamLibrary> {
  return safeInvoke("steam_library", undefined, () => ({ available: false, games: [] }));
}

/** Opens the official client on its install window: Steam does the download. */
export function installSteamGame(appId: number): Promise<void> {
  return safeInvoke("install_steam_game", { appId }, onlyInApp);
}

export function recompCatalog(checkUpdates = false): Promise<Recomp[]> {
  return safeInvoke("recomp_catalog", { checkUpdates }, () => []);
}

export function installRecomp(id: string): Promise<Recomp> {
  return safeInvoke("install_recomp", { id }, onlyInApp);
}

export function setRecompRom(id: string, path: string): Promise<RecompRomResult> {
  return safeInvoke("set_recomp_rom", { id, path }, onlyInApp);
}

export function uninstallRecomp(id: string): Promise<void> {
  return safeInvoke("uninstall_recomp", { id }, onlyInApp);
}

export function recompMods(id: string): Promise<RecompMods> {
  return safeInvoke("recomp_mods", { id }, () => ({ dir: null, installed: [], online: [] }));
}

export function installRecompMod(id: string, name: string, owner: string, version: string): Promise<RecompMod[]> {
  return safeInvoke("install_recomp_mod", { id, name, owner, version }, onlyInApp);
}

export function toggleRecompMod(id: string, file: string, enabled: boolean): Promise<RecompMod[]> {
  return safeInvoke("toggle_recomp_mod", { id, file, enabled }, onlyInApp);
}

export function removeRecompMod(id: string, file: string): Promise<RecompMod[]> {
  return safeInvoke("remove_recomp_mod", { id, file }, onlyInApp);
}

export function addRecompModFile(id: string, path: string): Promise<RecompMod[]> {
  return safeInvoke("add_recomp_mod_file", { id, path }, onlyInApp);
}

export function catalogShelves(): Promise<CatalogShelf[]> {
  return safeInvoke("catalog_shelves", undefined, () => []);
}

export function catalogSearch(query: string): Promise<CatalogGame[]> {
  return safeInvoke("catalog_search", { query }, () => []);
}

export function catalogDetails(appId: number): Promise<CatalogDetails | null> {
  return safeInvoke("catalog_details", { appId }, () => null);
}

export function catalogDownloadOptions(appId: number | null, title: string, platform: string | null = null): Promise<DownloadOption[]> {
  return safeInvoke("catalog_download_options", { appId, title, platform }, () => []);
}

const nothingFound = (filters: CatalogFilters): CatalogFound => ({
  total: 0,
  page: filters.page,
  pageSize: 30,
  items: [],
  facets: { years: [], genres: [], tags: [], features: [], players: [0, 0, 0], platforms: [], sources: [], developers: [], developersTotal: 0, publishers: [], publishersTotal: 0 },
});

export function catalogBrowse(filters: CatalogFilters): Promise<CatalogFound> {
  return safeInvoke("catalog_browse", { filters }, () => nothingFound(filters));
}

export function catalogCards(appIds: number[]): Promise<StoreCard[]> {
  return safeInvoke("catalog_cards", { appIds }, () => []);
}

export function catalogRefresh(): Promise<boolean> {
  return safeInvoke("catalog_refresh", undefined, () => false);
}

export function addDownloadToLibrary(downloadId: string, path: string, title: string): Promise<GameRecord> {
  return safeInvoke("add_download_to_library", { downloadId, path, title }, onlyInApp);
}

export function linkDownloadExecutable(downloadId: string, path: string, title: string): Promise<GameRecord> {
  return safeInvoke("link_download_executable", { downloadId, path, title }, onlyInApp);
}

export function runDownloadInstaller(downloadId: string, path: string): Promise<void> {
  return safeInvoke("run_download_installer", { downloadId, path }, () => undefined);
}

export function openDownloadFolder(downloadId: string): Promise<void> {
  return safeInvoke("open_download_folder", { downloadId }, () => undefined);
}
