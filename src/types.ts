// ============================================================================
// Friendo Launcher — Shared TypeScript Contract (1:1 mirror of Rust models.rs)
// ============================================================================

import type { ButtonRemap, GuideChordRemap } from "./nav/remap";

export type GameProviderId =
  | "steam"
  | "epic"
  | "xbox"
  | "emulator"
  | "ubisoft"
  | "ea"
  | "gog"
  | "riot"
  | "battlenet"
  | "itch"
  | "manual"
  | "windows_app";

/** Home layout: Grade + Dock (default) or Barra Cruzada (Onda theme). */
export type LayoutMode = "grid" | "xmb";
export type VisualStyle = "friendo" | "xora_wave" | "mizu_glass" | "flat_ui";
export type PerformanceMode = "auto" | "quality" | "performance";
export type PresenceMode = "online" | "away" | "busy" | "invisible";
export type InputDeviceKind = "xbox" | "playstation" | "switch" | "keyboard";
export type LanguageSetting = "auto" | "pt-BR" | "en";

export interface SmartList {
  name: string;
  provider: string;
  genre: string;
  state: string;
  minRating: number;
  favorites: boolean;
  /** Play-mode filter id from `PLAY_MODE_FILTERS` (`couch`, `coop_online`...); "" = any. */
  mode?: string;
  /** Least players on one machine; 0 = any. */
  players?: number;
  /** Only games with full controller support. */
  controller?: boolean;
}

export interface GameRecord {
  id: string;
  provider: GameProviderId;
  providerGameId: string;
  platformId: string;
  platformLabel: string;
  title: string;
  sortKey: string;
  installDir?: string | null;
  executablePath?: string | null;
  launchUri?: string | null;
  launchArgs?: string | null;
  storeId?: string | null;
  titleId?: string | null;
  aumid?: string | null;
  emulatorId?: string | null;
  romHashRa?: string | null;
  raGameId?: number | null;
  playCount: number;
  playTimeMs: number;
  lastPlayedAt?: number | null;
  favorite: boolean;
  hidden: boolean;
  dedupGroupId?: string | null;
  linkedGameIds: string[];
  discPaths: string[];
  boxArtPath?: string | null;
  heroPath?: string | null;
  logoPath?: string | null;
  iconPath?: string | null;
  bubblePath?: string | null;
  bannerPath?: string | null;
  soundbitePath?: string | null;
  trailerUrl?: string | null;
  trailerStartSec?: number | null;
  trailerDurationSec?: number | null;
  manualPdfPath?: string | null;
  screenshots: string[];
  description?: string | null;
  genres: string[];
  developer?: string | null;
  releaseYear?: string | null;
  igdbRating?: number | null;
  artAlignX: number;
  artAlignY: number;
  artZoom: number;
  achievementsUnlocked: number;
  achievementsTotal: number;
  masteredHardcore: boolean;
  scrapeState: string;
  addedAt: number;
  lastSeenAt: number;
  /** Steam / Xbox / Nintendo numbers read from the Friendo Voice profile. */
  platformProvider?: string | null;
  platformPlayTimeMs?: number;
  platformLastPlayedAt?: number | null;
  platformAchievementsEarned?: number | null;
  platformAchievementsTotal?: number | null;
  platformSyncedAt?: number | null;
  /** How it can be played: `single`, `coop_local`, `shared_screen`, `pvp_online`, `controller`... (see `state/playModes.ts`). */
  playModes?: string[];
  /** Most players on one machine, when IGDB knows it. */
  maxLocalPlayers?: number | null;
  playModesCheckedAt?: number | null;
}

export interface LibraryScanResult {
  totalGames: number;
  byProvider: Record<string, number>;
  elapsedMs: number;
  warnings: string[];
}

export interface ActiveGameSession {
  sessionId: string;
  gameId: string;
  gameTitle: string;
  provider: GameProviderId;
  platformId: string;
  startedAt: number;
  elapsedMs: number;
  standbyActive: boolean;
  standbyRssMb: number;
  achievementsAtStart: number;
  achievementsNow: number;
  screenshotsCount: number;
  missedAlertsCount: number;
  modoGamerActive: boolean;
  loadingStage?: "launching" | "loading" | "running" | string;
  loadingNote?: string | null;
}

export interface SessionLaunchFailure {
  gameId: string;
  gameTitle: string;
  provider: GameProviderId;
  emulatorId?: string | null;
  emulatorName?: string | null;
  exitCode?: number | null;
  durationMs: number;
  reason: string;
  hint?: string | null;
  isNsz: boolean;
  missingRom: boolean;
}

export interface SessionRecap {
  sessionId: string;
  gameId: string;
  gameTitle: string;
  platformLabel: string;
  heroPath?: string | null;
  boxArtPath?: string | null;
  startedAt: number;
  endedAt: number;
  durationMs: number;
  totalPlayTimeMs: number;
  trophiesEarned: AchievementRecord[];
  newScreenshots: string[];
  missedAlertsCount: number;
  resumeMusicTimestampSec?: number | null;
}

export interface LocalSessionCursor {
  endedAt: number;
  sessionId: string;
}

export interface LocalSessionSummary extends LocalSessionCursor {
  gameId: string;
  gameTitle: string;
  platformLabel: string;
  startedAt: number;
  durationMs: number;
  trophyCount: number;
  captureCount: number;
}

export interface LocalSessionPage {
  sessions: LocalSessionSummary[];
  nextCursor: LocalSessionCursor | null;
  sessionCount: number;
  durationMs: number;
  gameCount: number;
}

export interface AchievementRecord {
  id: string;
  gameId: string;
  gameTitle: string;
  provider: "retroachievements" | "steam" | "xbox" | "epic";
  title: string;
  description: string;
  iconUrl?: string | null;
  iconLockedUrl?: string | null;
  points: number;
  rarityPct?: number | null;
  unlocked: boolean;
  hardcore: boolean;
  unlockedAt?: number | null;
}

export interface GameAchievementsSummary {
  gameId: string;
  gameTitle: string;
  platformId: string;
  provider: string;
  unlocked: number;
  total: number;
  pointsEarned: number;
  pointsTotal: number;
  completionPct: number;
  masteredHardcore: boolean;
  beaten: boolean;
  achievements: AchievementRecord[];
}

export interface RaFriendComparison {
  username: string;
  avatarUrl?: string | null;
  points: number;
  unlockedCount: number;
  totalCount: number;
  masteredTitles: string[];
}

export interface EmulatorProfile {
  id: string;
  name: string;
  executablePath: string;
  installed: boolean;
  platforms: string[];
  argsTemplate: string;
  saveDir?: string | null;
  stateDir?: string | null;
  cores: string[];
}

export interface LibraryRoot {
  id: string;
  path: string;
  kind: "roms" | "games" | "music" | "photos" | "videos" | "manual";
  label: string;
  forcedPlatformId?: string | null;
  recursive: boolean;
}

export interface GameCollection {
  id: string;
  name: string;
  description?: string | null;
  pinnedToHome: boolean;
  accentColor?: string | null;
  gameIds: string[];
}

export interface SpeedrunEntry {
  category: string;
  runner: string;
  timeFormatted: string;
  videoUrl?: string | null;
  date?: string | null;
}

export interface GameInsights {
  gameId: string;
  wikipediaSummary?: string | null;
  wikipediaUrl?: string | null;
  speedruns: SpeedrunEntry[];
}

export type ArtworkSlot = "cover" | "hero" | "logo" | "banner" | "icon";

export interface ArtworkChoice {
  id: string;
  url: string;
  thumb: string;
  width: number;
  height: number;
  source: string;
  style?: string | null;
  author?: string | null;
}

export interface ThemePreset {
  id: string;
  name: string;
  category: "friendo" | "xora_wave" | "mizu" | "custom";
  isLight: boolean;
  bgBase: string;
  bgPanel: string;
  bgSurface: string;
  bgCard: string;
  accent: string;
  accentSoft: string;
  wine: string;
  cream: string;
  sage: string;
  waveColorA: string;
  waveColorB: string;
  waveColorC: string;
  particleColor: string;
  wallpaperPath?: string | null;
  bgmPath?: string | null;
  trayBgmPath?: string | null;
  bootVideoPath?: string | null;
  launchVideoPath?: string | null;
}

export interface ChirperMascot {
  id: string;
  name: string;
  tagline: string;
  accentColor: string;
  glyph: string;
  pitchHz: number;
  pattern: number[];
}

export interface SocialProfile {
  userId: string;
  displayName: string;
  username: string;
  avatarUrl?: string | null;
  customStatus: string;
  presence: PresenceMode;
  chirperId: string;
  points: number;
  favoriteGameId?: string | null;
  favoriteGameTitle?: string | null;
  favoriteGameHours: number;
  friendsCount: number;
  gamesCount: number;
  achievementsCount: number;
  masteredCount: number;
  connectedFriendoVoice: boolean;
  connectedDiscordRpc: boolean;
  connectedRa: boolean;
  currentActivity?: string | null;
}

export interface FriendEntry {
  id: string;
  username: string;
  displayName: string;
  avatarUrl?: string | null;
  presence: PresenceMode | "offline";
  activityText?: string | null;
  playingGameTitle?: string | null;
  listeningTrack?: string | null;
  chirperId: string;
  pinned: boolean;
  channelId?: string | null;
  inVoiceChannel?: string | null;
  netplayRoomCode?: string | null;
}

export interface DirectMessage {
  id: string;
  channelId: string;
  authorId: string;
  authorName: string;
  authorAvatar?: string | null;
  content: string;
  sketchDataUrl?: string | null;
  netplayRoomCode?: string | null;
  netplayGameTitle?: string | null;
  timestamp: number;
  reactions: string[];
}

export interface VoiceCallState {
  connected: boolean;
  roomName?: string | null;
  channelName?: string | null;
  muted: boolean;
  deafened: boolean;
  participants: { id: string; name: string; speaking: boolean; muted: boolean }[];
}

/** A Friendo Voice server. */
export interface GuildSummary {
  id: string;
  name: string;
  iconUrl?: string | null;
}

/** Someone in a voice room. */
export interface VoiceMember {
  userId: string;
  name: string;
  avatarUrl?: string | null;
  muted: boolean;
  deafened: boolean;
}

/** Text channel, voice room or category of a server. */
export interface GuildChannel {
  id: string;
  guildId: string;
  name: string;
  kind: "text" | "voice" | "category";
  parentId?: string | null;
  position: number;
  members: VoiceMember[];
}

/** Result of joining a voice room: call state + LiveKit access for the WebView. */
export interface VoiceJoin {
  call: VoiceCallState;
  livekit: { token: string; url: string } | null;
}

export interface DashNotification {
  id: string;
  kind:
    | "achievement"
    | "friend_online"
    | "friend_playing"
    | "chirper"
    | "dm"
    | "music"
    | "netplay_invite"
    | "windows_toast"
    | "system";
  isError?: boolean;
  title: string;
  body: string;
  sourceApp?: string | null;
  chirperId?: string | null;
  iconUrl?: string | null;
  timestamp: number;
  read: boolean;
}

export interface MusicTrack {
  id: string;
  title: string;
  artist: string;
  album: string;
  folderName: string;
  filePath: string;
  durationSec: number;
  coverPath?: string | null;
}

export interface LyricsLine {
  timeSec: number;
  text: string;
}

export interface SmtcMediaState {
  available: boolean;
  sourceApp?: string | null;
  title?: string | null;
  artist?: string | null;
  album?: string | null;
  playing: boolean;
  positionSec: number;
  durationSec: number;
}

export interface MediaGalleryItem {
  id: string;
  kind: "photo" | "screenshot" | "video" | "clip";
  title: string;
  filePath: string;
  folderLabel: string;
  gameId?: string | null;
  favorite: boolean;
  createdAt: number;
  sizeBytes: number;
}

export interface RssFeed {
  id: string;
  name: string;
  url: string;
  iconUrl?: string | null;
  enabled: boolean;
}

export interface RssArticle {
  id: string;
  feedName: string;
  title: string;
  summary: string;
  link: string;
  imageUrl?: string | null;
  publishedAt?: string | null;
}

export interface NetplayRoom {
  roomCode: string;
  hostName: string;
  gameId: string;
  gameTitle: string;
  emulatorId: string;
  emulatorVersion: string;
  romHash?: string | null;
  transport: string;
  hostVirtualIp: string;
  port: number;
  peers: { name: string; virtualIp: string; hashMatch: "same_build" | "different_build" | "unknown"; pingMs?: number | null }[];
  status: "idle" | "hosting" | "joined" | "relay_ready";
  createdAt: number;
}

export interface HintChapter {
  id: string;
  number: number;
  title: string;
  subtitle: string;
  unlocked: boolean;
  pages: { heading: string; body: string; tip: string }[];
}

export interface ModoGamerCandidate {
  name: string;
  running: boolean;
  instanceCount: number;
  ramMb: number;
  selected: boolean;
  protected: boolean;
}

export interface ModoGamerPreview {
  candidates: ModoGamerCandidate[];
  runningSelectedCount: number;
  estimatedRamMb: number;
  protectedExamples: string[];
  wslShutdownEnabled: boolean;
}

export interface ModoGamerStatus {
  enabled: boolean;
  active: boolean;
  suspendedProcesses: string[];
  freedRamMb: number;
  wslShutdownEnabled: boolean;
  targetProcesses: string[];
  excludedProcesses?: string[];
}

export interface GameBarConflictStatus {
  gameBarGuideHijackEnabled: boolean;
  steamGuideFocusDetected: boolean;
}

export interface ShellSettings {
  language: LanguageSetting;
  themeId: string;
  visualStyle: VisualStyle;
  homeLanding: LayoutMode;
  platformLayouts: Record<string, LayoutMode>;
  performanceMode: PerformanceMode;
  particlesEnabled: boolean;
  crtDimEnabled: boolean;
  idleClockEnabled: boolean;
  idleClockMinutes: number;
  showPlaytime: boolean;
  showHiddenGames: boolean;
  gamesSecondarySlot: "continue" | "favorite";
  gridColumns: number;
  uiTextScale: number;
  bgmVolume: number;
  gameThemesEnabled: boolean;
  downloadGameThemes: boolean;
  musicVolume: number;
  sfxVolume: number;
  allowMusicDuringStandby: boolean;
  autoScrapeAfterScan: boolean;
  sharedMetadataProxyEnabled: boolean;
  sharedMetadataProxyUrl: string;
  idleTrailersEnabled: boolean;
  idleTrailerDelaySec: number;
  trailerSourcePreference: "auto" | "steam" | "youtube" | "igdb";
  showSteamTools: boolean;
  raEnabled: boolean;
  raUsername: string;
  raHardcoreOnly: boolean;
  raUnlockNotifications: boolean;
  raBarMaximized: boolean;
  friendoVoiceApiUrl: string;
  friendoVoiceGatewayUrl: string;
  friendoVoiceMediaUrl: string;
  friendoVoiceEmail: string;
  discordRpcEnabled: boolean;
  notificationsEnabled: boolean;
  notificationSoundEnabled: boolean;
  doNotDisturb: boolean;
  friendOnlineNotifications: boolean;
  friendPlayingNotifications: boolean;
  quickOverlayEnabled: boolean;
  hudPauseGameIds: string[];
  playLater: string[];
  completedGames: string[];
  gameRatings: Record<string,number>;
  launchOptions: Record<string,string>;
  smartLists: SmartList[];
  quickOverlayShortcut: string;
  /** Captures and replays; empty = Imagens\Friendo Screenshots. */
  screenshotsFolder: string;
  modoGamerAutoBoost: boolean;
  modoGamerWslShutdown: boolean;
  modoGamerExcludedProcesses?: string[];
  instantReplayEnabled: boolean;
  instantReplaySeconds: number;
  netplayPreferredTransport: "tailscale" | "wireguard_nt" | "emulator_native";
  wireguardRelayEndpoint: string;
  profileDisplayName: string;
  profileCustomStatus: string;
  profileChirperId: string;
  profileAvatarPath?: string | null;
  profileFavoriteGameId?: string | null;
  presenceMode: PresenceMode;
  onboardingComplete: boolean;
  bootAnimationEnabled: boolean;
  welcomeVoiceCueEnabled: boolean;
  unlockedHints: string[];
  // --- TV / controller redesign (ADR-0004..0006) ---
  /** Color variant inside the active theme ("" = the theme's default palette). */
  themeVariant: string;
  /** "" follows the theme's layout; otherwise "grade-dock" | "barra-cruzada". */
  layoutOverride: string;
  wallpaperMode: "dynamic" | "focus" | "theme";
  interfaceHdrEnabled: boolean;
  /** TV overscan margin, percent of the screen on each edge (0–10). */
  safeAreaPercent: number;
  reduceMotion: boolean;
  /** Nintendo-style layout: A goes back, B confirms. */
  swapConfirmBack: boolean;
  startFullscreen: boolean;
  /** "auto" follows the controller in use; otherwise a fixed glyph family. */
  glyphStyle: "auto" | "xbox" | "playstation" | "switch";
  /** Controller launcher button overrides (only differences from the default). */
  buttonRemap: ButtonRemap;
  /** Controller Guide-chord overrides (`screenshot`, `instantReplay`, `toggleMouse`, `altTab`). */
  guideChordRemap: GuideChordRemap;
}

// ----------------------------------------------------------------------------
// Download sources and queue (src-tauri/src/downloads)
// ----------------------------------------------------------------------------
export interface DownloadSource {
  id: string;
  url: string;
  name: string;
  count: number;
  addedAt: number;
  updatedAt: number;
  /** Why the last refresh failed; the previous list still works. */
  error: string | null;
}

/** `page` links only work in the browser. */
export type DownloadLinkKind = "torrent" | "direct" | "page";

export interface DownloadMirror {
  kind: DownloadLinkKind;
  label: string;
  parts: number;
  url: string | null;
}

export interface DownloadOption {
  sourceId: string;
  sourceName: string;
  index: number;
  title: string;
  fileSize: string;
  uploadedAt: number;
  platform: string | null;
  mirrors: DownloadMirror[];
}

export type DownloadStatus = "queued" | "choosing" | "downloading" | "paused" | "extracting" | "completed" | "failed";

export interface DownloadItem {
  id: string;
  title: string;
  gameId: string | null;
  sourceName: string;
  kind: DownloadLinkKind;
  label: string;
  password: string | null;
  status: DownloadStatus;
  /** Looking for the torrent, or checking what is already on disk. */
  checking: boolean;
  error: string | null;
  pageUrl: string | null;
  folder: string | null;
  doneBytes: number;
  totalBytes: number | null;
  speed: number;
  peers: number;
  finishedAt: number | null;
  libraryGameId: string | null;
  extractPercent: number | null;
  /** Files inside the torrent (0 until known) and how many are picked. */
  fileCount: number;
  pickedCount: number;
}

export interface DownloadsSnapshot {
  items: DownloadItem[];
  folder: string;
  maxActive: number;
  /** KB/s for all downloads together; 0 is no limit. */
  limitKbps: number;
  /** Only when asked for, not in the progress events. */
  freeBytes: number | null;
}

export interface DownloadFile {
  path: string;
  size: number;
  installer: boolean;
}

export interface DownloadFiles {
  suggested: string | null;
  programs: DownloadFile[];
  archives: DownloadFile[];
  /** The archive a HatchZip extraction left halfway. */
  unfinished: string | null;
}

export interface TorrentFileChoice {
  files: Array<{ path: string; size: number }>;
  picked: number[];
}

/** `simple` is the launcher's own `.zip` reader, for a PC without 7-Zip. */
export type ExtractMethod = "sevenZip" | "hatchZip" | "simple";

export interface ExtractionOptions {
  sevenZip: boolean;
  freeBytes: number | null;
}

// ----------------------------------------------------------------------------
// Catalogue (src-tauri/src/scrapers/catalog.rs)
// ----------------------------------------------------------------------------
export interface CatalogGame {
  appId: number;
  title: string;
  image: string;
  price: string | null;
  discount: number;
}

export interface CatalogShelf {
  id: string;
  title: string;
  games: CatalogGame[];
}

/** Filters of "Baixar jogos" (src-tauri/src/scrapers/catalog_index.rs). */
export type CatalogMode = "pc" | "consoles";
export type CatalogSort = "popular" | "newest" | "oldest" | "az" | "za" | "bestRated" | "worstRated";

export interface CatalogFilters {
  mode: CatalogMode;
  text: string;
  sort: CatalogSort;
  yearFrom: number | null;
  yearTo: number | null;
  genres: number[];
  tags: number[];
  features: string[];
  platforms: string[];
  developers: string[];
  publishers: string[];
  sources: string[];
  /** At least this many players on one PC; 0 = does not matter. */
  players: number;
  page: number;
  pageSize?: number;
  developerText: string;
  publisherText: string;
}

export interface CatalogCard {
  key: string;
  appId: number | null;
  title: string;
  year: number | null;
  image: string | null;
  platform: string | null;
  platformName: string | null;
  /** 0 = not on one PC, 1 = yes but nobody says how many, 2+ = up to that many. */
  players: number;
  score: number | null;
  reviews: number;
  features: string[];
  genres: string[];
  developer: string | null;
  publisher: string | null;
  /** Names of the user's sources that have it. */
  sources: string[];
}

export interface CatalogCount<T extends string | number = string> {
  id: T;
  name: string;
  count: number;
}

export interface CatalogFacets {
  years: Array<[number, number]>;
  genres: CatalogCount<number>[];
  tags: CatalogCount<number>[];
  features: CatalogCount[];
  players: [number, number, number];
  platforms: Array<CatalogCount & { maker: string }>;
  sources: CatalogCount[];
  developers: CatalogCount[];
  developersTotal: number;
  publishers: CatalogCount[];
  publishersTotal: number;
}

export interface CatalogFound {
  total: number;
  page: number;
  pageSize: number;
  items: CatalogCard[];
  facets: CatalogFacets;
}

/** What only the store knows of a game on screen. */
export interface StoreCard {
  appId: number;
  image: string | null;
  cover: string | null;
  hero: string | null;
  price: string | null;
  discount: number;
  clip: string | null;
}

export interface CatalogDetails {
  appId: number;
  title: string;
  description: string;
  hero: string | null;
  genres: string[];
  developer: string | null;
  release: string | null;
  price: string | null;
  score: number | null;
  screenshots: string[];
}

// ----------------------------------------------------------------------------
// The user's own Steam library, installed by the official client (src-tauri/src/providers/steam_install.rs)
// ----------------------------------------------------------------------------
export interface SteamGame {
  appId: number;
  title: string;
  state: "installed" | "notInstalled" | "queued" | "downloading" | "paused" | "updating";
  doneBytes: number;
  totalBytes: number;
  sizeOnDisk: number;
  playTimeMs: number;
  lastPlayedAt: number | null;
}

export interface SteamLibrary {
  /** False without the Steam client on this PC. */
  available: boolean;
  games: SteamGame[];
}

// ----------------------------------------------------------------------------
// Recomps: old games rebuilt for the PC by their fans (src-tauri/src/recomp/)
// ----------------------------------------------------------------------------
export interface Recomp {
  id: string;
  title: string;
  game: string;
  platform: string | null;
  year: number | null;
  genres: string[];
  developer: string | null;
  publisher: string | null;
  steamAppId: number | null;
  repo: string | null;
  license: string | null;
  /** What the user must already own: "rom", "disc" or "steam". */
  needs: string | null;
  needsText: string | null;
  modsDir: string | null;
  modExtensions: string[];
  thunderstore: string | null;
  gamebanana: number | null;
  homepage: string | null;
  installed: boolean;
  installedVersion: string | null;
  latestVersion: string | null;
  updateAvailable: boolean;
  gameId: string | null;
  romPath: string | null;
  romVerified: boolean | null;
}

export interface RecompProgress {
  id: string;
  phase: string;
  done: number;
  total: number | null;
  error: string | null;
}

export interface RecompRomResult {
  id: string;
  path: string;
  verified: boolean | null;
  warning: string | null;
}

export interface RecompMod {
  file: string;
  name: string;
  version: string | null;
  enabled: boolean;
}

export interface OnlineRecompMod {
  name: string;
  owner: string;
  version: string;
  description: string;
  icon: string | null;
  downloads: number;
  url: string;
  dependencies: string[];
}

export interface RecompMods {
  dir: string | null;
  installed: RecompMod[];
  online: OnlineRecompMod[];
  onlineError?: string | null;
}

// ----------------------------------------------------------------------------
// Save backups (src-tauri/src/save_commands.rs)
// ----------------------------------------------------------------------------
export interface SaveStats {
  files: number;
  bytes: number;
  newest: number | null;
  ignoredCacheFiles?: number;
  ignoredCustomFiles?: number;
  ignoredBytes?: number;
  likelyProgressFiles?: number;
}

export interface SavePreview {
  files: number;
  bytes: number;
  newest: number | null;
  sampleFiles: string[];
  ignoredCacheFiles: number;
  ignoredCustomFiles: number;
  ignoredBytes: number;
  likelyProgressFiles: number;
  onlyCache: boolean;
  warning: string | null;
}

export interface SaveBackup {
  id: string;
  createdAt: number;
  reason: "manual" | "auto" | "beforeRestore";
  pc: string;
  stats: SaveStats;
  hash: string;
}

export interface CloudSave {
  id: string;
  createdAt: number;
  newest: number | null;
  pc: string;
  size: number;
  hash: string;
}

export interface SavesState {
  folders: Array<{ path: string; stats: SaveStats | null; error: string | null }>;
  auto: boolean;
  exclusions?: string[];
  backups: SaveBackup[];
  driveConnected: boolean;
}

export interface SaveSuggestion {
  path: string;
  stats: SaveStats;
}

export type CloudResult = { state: "off" } | { state: "sent" } | { state: "failed"; error: string };

export type RestoreResult =
  | { state: "done" }
  | { state: "same" }
  /** This PC's saves were written after the backup: the user decides. */
  | { state: "newer"; current: number | null; backup: number | null }
  /** No folder picked on this PC yet; these are where the backup says they go. */
  | { state: "needsFolder"; folders: string[] };

export interface DriveStatus {
  hasClient: boolean;
  hasPersonalClient?: boolean;
  brokerAvailable?: boolean;
  usingSharedBroker?: boolean;
  connected: boolean;
  account: string | null;
}

/** `save-backup` event, after a game closes. */
export interface SaveBackupEvent {
  title: string;
  changed: boolean;
  error: string | null;
  cloud: CloudResult;
}
