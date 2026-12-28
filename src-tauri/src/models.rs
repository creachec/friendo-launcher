use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum GameProviderId {
    Steam,
    Epic,
    Xbox,
    Emulator,
    Ubisoft,
    Ea,
    Gog,
    Riot,
    Battlenet,
    Itch,
    #[default]
    Manual,
    WindowsApp,
}

impl GameProviderId {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Steam => "steam",
            Self::Epic => "epic",
            Self::Xbox => "xbox",
            Self::Emulator => "emulator",
            Self::Ubisoft => "ubisoft",
            Self::Ea => "ea",
            Self::Gog => "gog",
            Self::Riot => "riot",
            Self::Battlenet => "battlenet",
            Self::Itch => "itch",
            Self::Manual => "manual",
            Self::WindowsApp => "windows_app",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Self {
        match s {
            "steam" => Self::Steam,
            "epic" => Self::Epic,
            "xbox" => Self::Xbox,
            "emulator" => Self::Emulator,
            "ubisoft" => Self::Ubisoft,
            "ea" => Self::Ea,
            "gog" => Self::Gog,
            "riot" => Self::Riot,
            "battlenet" => Self::Battlenet,
            "itch" => Self::Itch,
            "windows_app" => Self::WindowsApp,
            _ => Self::Manual,
        }
    }
}

/// Persisted as JSON in SQLite: `#[serde(default)]` keeps old rows readable when fields are
/// added or removed (a failed parse used to drop the game from the library silently).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameRecord {
    pub id: String,
    pub provider: GameProviderId,
    pub provider_game_id: String,
    pub platform_id: String,
    pub platform_label: String,
    pub title: String,
    pub sort_key: String,
    pub install_dir: Option<String>,
    pub executable_path: Option<String>,
    pub launch_uri: Option<String>,
    pub launch_args: Option<String>,
    pub store_id: Option<String>,
    pub title_id: Option<String>,
    pub aumid: Option<String>,
    pub emulator_id: Option<String>,
    pub rom_hash_ra: Option<String>,
    pub ra_game_id: Option<u64>,
    pub play_count: u32,
    pub play_time_ms: u64,
    pub last_played_at: Option<i64>,
    pub favorite: bool,
    pub hidden: bool,
    pub dedup_group_id: Option<String>,
    pub linked_game_ids: Vec<String>,
    pub disc_paths: Vec<String>,
    pub box_art_path: Option<String>,
    pub hero_path: Option<String>,
    pub logo_path: Option<String>,
    pub icon_path: Option<String>,
    pub bubble_path: Option<String>,
    pub banner_path: Option<String>,
    pub soundbite_path: Option<String>,
    pub trailer_url: Option<String>,
    pub trailer_start_sec: Option<u32>,
    pub trailer_duration_sec: Option<u32>,
    pub manual_pdf_path: Option<String>,
    pub screenshots: Vec<String>,
    pub description: Option<String>,
    pub genres: Vec<String>,
    pub developer: Option<String>,
    pub release_year: Option<String>,
    pub igdb_rating: Option<u8>,
    pub art_align_x: f32,
    pub art_align_y: f32,
    pub art_zoom: f32,
    pub achievements_unlocked: u32,
    pub achievements_total: u32,
    pub mastered_hardcore: bool,
    pub scrape_state: String,
    pub added_at: i64,
    pub last_seen_at: i64,
    /// Steam / Xbox / Nintendo data read from the Friendo Voice profile (`platform-games`).
    /// `0` / `None` when the platform has no record of this game: the local count is used.
    pub platform_provider: Option<String>,
    pub platform_play_time_ms: u64,
    pub platform_last_played_at: Option<i64>,
    pub platform_achievements_earned: Option<u32>,
    pub platform_achievements_total: Option<u32>,
    pub platform_synced_at: Option<i64>,
    /// How the game can be played (`scrapers::play_modes` tags: `single`, `coop_local`,
    /// `shared_screen`, `pvp_online`, `controller`...). Empty = not known yet.
    pub play_modes: Vec<String>,
    /// Most players on one machine, when IGDB knows it (Steam doesn't say).
    pub max_local_players: Option<u8>,
    /// When the play modes were last looked up (so the background fill asks once).
    pub play_modes_checked_at: Option<i64>,
}

impl Default for GameRecord {
    fn default() -> Self {
        Self {
            id: String::new(),
            provider: GameProviderId::Manual,
            provider_game_id: String::new(),
            platform_id: String::new(),
            platform_label: String::new(),
            title: String::new(),
            sort_key: String::new(),
            install_dir: None,
            executable_path: None,
            launch_uri: None,
            launch_args: None,
            store_id: None,
            title_id: None,
            aumid: None,
            emulator_id: None,
            rom_hash_ra: None,
            ra_game_id: None,
            play_count: 0,
            play_time_ms: 0,
            last_played_at: None,
            favorite: false,
            hidden: false,
            dedup_group_id: None,
            linked_game_ids: Vec::new(),
            disc_paths: Vec::new(),
            box_art_path: None,
            hero_path: None,
            logo_path: None,
            icon_path: None,
            bubble_path: None,
            banner_path: None,
            soundbite_path: None,
            trailer_url: None,
            trailer_start_sec: None,
            trailer_duration_sec: None,
            manual_pdf_path: None,
            screenshots: Vec::new(),
            description: None,
            genres: Vec::new(),
            developer: None,
            release_year: None,
            igdb_rating: None,
            art_align_x: 0.5,
            art_align_y: 0.5,
            art_zoom: 1.0,
            achievements_unlocked: 0,
            achievements_total: 0,
            mastered_hardcore: false,
            scrape_state: "local".into(),
            added_at: 0,
            last_seen_at: 0,
            platform_provider: None,
            platform_play_time_ms: 0,
            platform_last_played_at: None,
            platform_achievements_earned: None,
            platform_achievements_total: None,
            platform_synced_at: None,
            play_modes: Vec::new(),
            max_local_players: None,
            play_modes_checked_at: None,
        }
    }
}

impl GameRecord {
    pub fn normalize_sort_key(title: &str) -> String {
        let lower = title.trim().to_lowercase();
        lower
            .strip_prefix("the ")
            .or_else(|| lower.strip_prefix("a "))
            .unwrap_or(&lower)
            .chars()
            .filter(|c| c.is_alphanumeric() || c.is_whitespace())
            .collect::<String>()
            .trim()
            .to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryScanResult {
    pub total_games: usize,
    pub by_provider: HashMap<String, usize>,
    pub elapsed_ms: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActiveGameSession {
    pub session_id: String,
    pub game_id: String,
    pub game_title: String,
    pub provider: GameProviderId,
    pub platform_id: String,
    pub started_at: i64,
    pub elapsed_ms: u64,
    pub standby_active: bool,
    pub standby_rss_mb: f32,
    pub achievements_at_start: u32,
    pub achievements_now: u32,
    pub screenshots_count: u32,
    pub missed_alerts_count: u32,
    pub modo_gamer_active: bool,
    /// Current lifecycle stage while starting or playing: `"launching" | "loading" | "running"`.
    pub loading_stage: String,
    /// Optional progress note shown on Standby while a slow game or emulator initializes.
    pub loading_note: Option<String>,
}

impl Default for ActiveGameSession {
    fn default() -> Self {
        Self {
            session_id: String::new(),
            game_id: String::new(),
            game_title: String::new(),
            provider: GameProviderId::Manual,
            platform_id: String::new(),
            started_at: 0,
            elapsed_ms: 0,
            standby_active: false,
            standby_rss_mb: 0.0,
            achievements_at_start: 0,
            achievements_now: 0,
            screenshots_count: 0,
            missed_alerts_count: 0,
            modo_gamer_active: false,
            loading_stage: "launching".into(),
            loading_note: None,
        }
    }
}

/// Emitted when a game or emulator fails to start or crashes right after launch.
/// Such runs are not counted as playtime and are excluded from session history.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionLaunchFailure {
    pub game_id: String,
    pub game_title: String,
    pub provider: GameProviderId,
    pub emulator_id: Option<String>,
    pub emulator_name: Option<String>,
    pub exit_code: Option<u32>,
    pub duration_ms: u64,
    pub reason: String,
    pub hint: Option<String>,
    pub is_nsz: bool,
    pub missing_rom: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecap {
    pub session_id: String,
    pub game_id: String,
    pub game_title: String,
    pub platform_label: String,
    pub hero_path: Option<String>,
    pub box_art_path: Option<String>,
    pub started_at: i64,
    pub ended_at: i64,
    pub duration_ms: u64,
    pub total_play_time_ms: u64,
    pub trophies_earned: Vec<AchievementRecord>,
    pub new_screenshots: Vec<String>,
    pub missed_alerts_count: u32,
    pub resume_music_timestamp_sec: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSessionCursor {
    pub ended_at: i64,
    pub session_id: String,
}

// The list doesn't send file paths, screenshots, trophy metadata or data from
// connected accounts to the frontend. Captures are loaded only on request.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSessionSummary {
    pub session_id: String,
    pub game_id: String,
    pub game_title: String,
    pub platform_label: String,
    pub started_at: i64,
    pub ended_at: i64,
    pub duration_ms: u64,
    pub trophy_count: usize,
    pub capture_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSessionPage {
    pub sessions: Vec<LocalSessionSummary>,
    pub next_cursor: Option<LocalSessionCursor>,
    pub session_count: u64,
    pub duration_ms: u64,
    pub game_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementRecord {
    pub id: String,
    pub game_id: String,
    pub game_title: String,
    pub provider: String,
    pub title: String,
    pub description: String,
    pub icon_url: Option<String>,
    pub icon_locked_url: Option<String>,
    pub points: u32,
    pub rarity_pct: Option<f32>,
    pub unlocked: bool,
    pub hardcore: bool,
    pub unlocked_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameAchievementsSummary {
    pub game_id: String,
    pub game_title: String,
    pub platform_id: String,
    pub provider: String,
    pub unlocked: u32,
    pub total: u32,
    pub points_earned: u32,
    pub points_total: u32,
    pub completion_pct: f32,
    pub mastered_hardcore: bool,
    pub beaten: bool,
    pub achievements: Vec<AchievementRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RaFriendComparison {
    pub username: String,
    pub avatar_url: Option<String>,
    pub points: u32,
    pub unlocked_count: u32,
    pub total_count: u32,
    pub mastered_titles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorProfile {
    pub id: String,
    pub name: String,
    pub executable_path: String,
    pub installed: bool,
    pub platforms: Vec<String>,
    pub args_template: String,
    pub save_dir: Option<String>,
    pub state_dir: Option<String>,
    pub cores: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryRoot {
    pub id: String,
    pub path: String,
    pub kind: String,
    pub label: String,
    pub forced_platform_id: Option<String>,
    pub recursive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameCollection {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub pinned_to_home: bool,
    pub accent_color: Option<String>,
    pub game_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutItem {
    pub id: String,
    pub kind: String,
    pub target_id: String,
    pub label: String,
    pub icon_path: Option<String>,
    pub page: u32,
    pub slot_index: u32,
    pub col_span: u32,
    pub row_span: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetCard {
    pub id: String,
    pub page: u32,
    pub kind: String,
    pub title: String,
    pub target_id: Option<String>,
    pub image_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeedrunEntry {
    pub category: String,
    pub runner: String,
    pub time_formatted: String,
    pub video_url: Option<String>,
    pub date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameInsights {
    pub game_id: String,
    pub wikipedia_summary: Option<String>,
    pub wikipedia_url: Option<String>,
    pub speedruns: Vec<SpeedrunEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtworkChoice {
    pub id: String,
    pub url: String,
    pub thumb: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    pub source: String,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemePreset {
    pub id: String,
    pub name: String,
    pub category: String,
    pub is_light: bool,
    pub bg_base: String,
    pub bg_panel: String,
    pub bg_surface: String,
    pub bg_card: String,
    pub accent: String,
    pub accent_soft: String,
    pub wine: String,
    pub cream: String,
    pub sage: String,
    pub wave_color_a: String,
    pub wave_color_b: String,
    pub wave_color_c: String,
    pub particle_color: String,
    pub wallpaper_path: Option<String>,
    pub bgm_path: Option<String>,
    pub tray_bgm_path: Option<String>,
    pub boot_video_path: Option<String>,
    pub launch_video_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SocialProfile {
    pub user_id: String,
    pub display_name: String,
    pub username: String,
    pub avatar_url: Option<String>,
    pub custom_status: String,
    pub presence: String,
    pub chirper_id: String,
    pub points: u32,
    pub favorite_game_id: Option<String>,
    pub favorite_game_title: Option<String>,
    pub favorite_game_hours: f32,
    pub friends_count: u32,
    pub games_count: u32,
    pub achievements_count: u32,
    pub mastered_count: u32,
    pub connected_friendo_voice: bool,
    pub connected_discord_rpc: bool,
    pub connected_ra: bool,
    pub current_activity: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendEntry {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub presence: String,
    pub activity_text: Option<String>,
    pub playing_game_title: Option<String>,
    pub listening_track: Option<String>,
    pub chirper_id: String,
    pub pinned: bool,
    pub channel_id: Option<String>,
    pub in_voice_channel: Option<String>,
    pub netplay_room_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectMessage {
    pub id: String,
    pub channel_id: String,
    pub author_id: String,
    pub author_name: String,
    pub author_avatar: Option<String>,
    pub content: String,
    pub sketch_data_url: Option<String>,
    pub netplay_room_code: Option<String>,
    pub netplay_game_title: Option<String>,
    pub timestamp: i64,
    pub reactions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceParticipant {
    pub id: String,
    pub name: String,
    pub speaking: bool,
    pub muted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct VoiceCallState {
    pub connected: bool,
    pub room_name: Option<String>,
    pub channel_name: Option<String>,
    pub muted: bool,
    pub deafened: bool,
    pub participants: Vec<VoiceParticipant>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashNotification {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub source_app: Option<String>,
    pub chirper_id: Option<String>,
    pub icon_url: Option<String>,
    pub timestamp: i64,
    pub read: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub folder_name: String,
    pub file_path: String,
    pub duration_sec: f64,
    pub cover_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsLine {
    pub time_sec: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SmtcMediaState {
    pub available: bool,
    pub source_app: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub playing: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaGalleryItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub file_path: String,
    pub folder_label: String,
    pub game_id: Option<String>,
    pub favorite: bool,
    pub created_at: i64,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RssFeed {
    pub id: String,
    pub name: String,
    pub url: String,
    pub icon_url: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RssArticle {
    pub id: String,
    pub feed_name: String,
    pub title: String,
    pub summary: String,
    pub link: String,
    pub image_url: Option<String>,
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetplayPeer {
    pub name: String,
    pub virtual_ip: String,
    pub hash_match: String,
    pub ping_ms: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetplayRoom {
    pub room_code: String,
    pub host_name: String,
    pub game_id: String,
    pub game_title: String,
    pub emulator_id: String,
    pub emulator_version: String,
    pub rom_hash: Option<String>,
    pub transport: String,
    pub host_virtual_ip: String,
    pub port: u16,
    pub peers: Vec<NetplayPeer>,
    pub status: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModoGamerCandidate {
    pub name: String,
    pub running: bool,
    pub instance_count: u32,
    pub ram_mb: u64,
    pub selected: bool,
    pub protected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModoGamerPreview {
    pub candidates: Vec<ModoGamerCandidate>,
    pub running_selected_count: usize,
    pub estimated_ram_mb: u64,
    pub protected_examples: Vec<String>,
    pub wsl_shutdown_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModoGamerStatus {
    pub enabled: bool,
    pub active: bool,
    pub suspended_processes: Vec<String>,
    pub freed_ram_mb: u64,
    pub wsl_shutdown_enabled: bool,
    pub target_processes: Vec<String>,
    #[serde(default)]
    pub excluded_processes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameBarConflictStatus {
    pub game_bar_guide_hijack_enabled: bool,
    pub steam_guide_focus_detected: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SmartList {
    pub name: String,
    pub provider: String,
    pub genre: String,
    pub state: String,
    pub min_rating: u8,
    pub favorites: bool,
    /// Organizer play-mode filter id (`couch`, `coop_online`, `single`...); empty = any.
    pub mode: String,
    /// Least players on one machine (0 = any).
    pub players: u8,
    /// Only games with full controller support.
    pub controller: bool,
}

fn default_legacy_language() -> String {
    "pt-BR".into()
}

/// Persisted as one JSON blob: `#[serde(default)]` fills missing fields from `Default` and
/// unknown (removed) fields are ignored, so a schema change no longer resets every setting.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShellSettings {
    /// "auto" | "pt-BR" | "en".
    /// Legacy saved settings without this field stay in "pt-BR"; fresh installs default to "auto".
    #[serde(default = "default_legacy_language")]
    pub language: String,
    pub theme_id: String,
    pub visual_style: String,
    pub home_landing: String,
    pub platform_layouts: HashMap<String, String>,
    pub performance_mode: String,
    pub particles_enabled: bool,
    pub crt_dim_enabled: bool,
    pub idle_clock_enabled: bool,
    pub idle_clock_minutes: u32,
    pub show_playtime: bool,
    pub show_hidden_games: bool,
    pub games_secondary_slot: String,
    pub grid_columns: u32,
    pub ui_text_scale: f32,
    pub bgm_volume: f32,
    pub game_themes_enabled: bool,
    pub download_game_themes: bool,
    pub music_volume: f32,
    pub sfx_volume: f32,
    pub allow_music_during_standby: bool,
    pub auto_scrape_after_scan: bool,
    /// Uses Friendo Launcher's shared Cloudflare Worker proxy for SteamGridDB + IGDB when no personal keys are set.
    pub shared_metadata_proxy_enabled: bool,
    /// Optional HTTPS override for a self-hosted metadata proxy (empty = official Worker).
    pub shared_metadata_proxy_url: String,
    pub idle_trailers_enabled: bool,
    pub idle_trailer_delay_sec: u32,
    pub trailer_source_preference: String,
    pub show_steam_tools: bool,
    pub ra_enabled: bool,
    pub ra_username: String,
    pub ra_hardcore_only: bool,
    pub ra_unlock_notifications: bool,
    pub ra_bar_maximized: bool,
    pub friendo_voice_api_url: String,
    pub friendo_voice_gateway_url: String,
    pub friendo_voice_media_url: String,
    pub friendo_voice_email: String,
    pub discord_rpc_enabled: bool,
    pub notifications_enabled: bool,
    pub notification_sound_enabled: bool,
    pub do_not_disturb: bool,
    pub friend_online_notifications: bool,
    pub friend_playing_notifications: bool,
    pub quick_overlay_enabled: bool,
    pub hud_pause_game_ids: Vec<String>,
    pub play_later: Vec<String>,
    pub completed_games: Vec<String>,
    pub game_ratings: HashMap<String, u8>,
    pub launch_options: HashMap<String, String>,
    pub smart_lists: Vec<SmartList>,
    pub quick_overlay_shortcut: String,
    /// Where captures and replays go; empty = `Imagens\Friendo Screenshots`.
    pub screenshots_folder: String,
    pub modo_gamer_auto_boost: bool,
    /// Also runs `wsl --shutdown` when Modo Gamer turns on.
    pub modo_gamer_wsl_shutdown: bool,
    /// Processes the user explicitly unchecked from Modo Gamer.
    pub modo_gamer_excluded_processes: Vec<String>,
    pub instant_replay_enabled: bool,
    pub instant_replay_seconds: u32,
    pub netplay_preferred_transport: String,
    pub wireguard_relay_endpoint: String,
    pub profile_display_name: String,
    pub profile_custom_status: String,
    pub profile_chirper_id: String,
    pub profile_avatar_path: Option<String>,
    pub profile_favorite_game_id: Option<String>,
    pub presence_mode: String,
    pub onboarding_complete: bool,
    pub boot_animation_enabled: bool,
    pub welcome_voice_cue_enabled: bool,
    pub unlocked_hints: Vec<String>,
    // --- Redesign TV (ADR-0004/0005/0006) ---
    /// Colour variant inside the theme ("" = theme default palette).
    pub theme_variant: String,
    /// "" (theme decides) | "grade-dock" | "barra-cruzada".
    pub layout_override: String,
    pub wallpaper_mode: String,
    pub interface_hdr_enabled: bool,
    /// TV overscan margin, 0–10 % of each edge.
    pub safe_area_percent: f32,
    pub reduce_motion: bool,
    /// Nintendo layout: A goes back and B confirms.
    pub swap_confirm_back: bool,
    pub start_fullscreen: bool,
    /// "auto" | "xbox" | "playstation" | "switch".
    pub glyph_style: String,
    /// Controller launcher button overrides (only differences from the default).
    pub button_remap: std::collections::BTreeMap<String, String>,
    /// Controller Guide-chord overrides (`screenshot`, `instantReplay`, `toggleMouse`, `altTab`).
    pub guide_chord_remap: std::collections::BTreeMap<String, String>,
}

impl Default for ShellSettings {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            theme_id: "friendo_sala_palco".into(),
            visual_style: "friendo".into(),
            home_landing: "xmb".into(),
            platform_layouts: HashMap::new(),
            performance_mode: "quality".into(),
            particles_enabled: true,
            crt_dim_enabled: false,
            idle_clock_enabled: true,
            idle_clock_minutes: 5,
            show_playtime: true,
            show_hidden_games: false,
            games_secondary_slot: "continue".into(),
            grid_columns: 5,
            ui_text_scale: 1.0,
            bgm_volume: 0.35,
            game_themes_enabled: true,
            download_game_themes: true,
            music_volume: 0.75,
            sfx_volume: 0.70,
            allow_music_during_standby: false,
            auto_scrape_after_scan: true,
            shared_metadata_proxy_enabled: true,
            shared_metadata_proxy_url: String::new(),
            idle_trailers_enabled: true,
            idle_trailer_delay_sec: 3,
            trailer_source_preference: "auto".into(),
            show_steam_tools: false,
            ra_enabled: true,
            ra_username: String::new(),
            ra_hardcore_only: false,
            ra_unlock_notifications: true,
            ra_bar_maximized: false,
            friendo_voice_api_url: crate::social::friendo_voice::DEFAULT_SPACEBAR_API.into(),
            friendo_voice_gateway_url: crate::social::friendo_voice::DEFAULT_SPACEBAR_GATEWAY.into(),
            friendo_voice_media_url: crate::social::friendo_voice::DEFAULT_FRIENDO_VOZ_BASE.into(),
            friendo_voice_email: String::new(),
            discord_rpc_enabled: true,
            notifications_enabled: true,
            notification_sound_enabled: true,
            do_not_disturb: false,
            friend_online_notifications: true,
            friend_playing_notifications: true,
            quick_overlay_enabled: true,
            hud_pause_game_ids: Vec::new(),
            play_later: Vec::new(),
            completed_games: Vec::new(),
            game_ratings: HashMap::new(),
            launch_options: HashMap::new(),
            smart_lists: Vec::new(),
            quick_overlay_shortcut: "Alt+Shift+G".into(),
            screenshots_folder: String::new(),
            modo_gamer_auto_boost: false,
            modo_gamer_wsl_shutdown: false,
            modo_gamer_excluded_processes: Vec::new(),
            instant_replay_enabled: false,
            instant_replay_seconds: 30,
            netplay_preferred_transport: "tailscale".into(),
            wireguard_relay_endpoint: String::new(),
            profile_display_name: "Jogador".into(),
            profile_custom_status: "Explorando o Friendo Launcher".into(),
            profile_chirper_id: "friendo_crimson".into(),
            profile_avatar_path: None,
            profile_favorite_game_id: None,
            presence_mode: "online".into(),
            onboarding_complete: false,
            boot_animation_enabled: true,
            welcome_voice_cue_enabled: true,
            unlocked_hints: vec!["intro".into()],
            theme_variant: String::new(),
            layout_override: String::new(),
            wallpaper_mode: "dynamic".into(),
            interface_hdr_enabled: true,
            safe_area_percent: 5.0,
            reduce_motion: false,
            swap_confirm_back: false,
            start_fullscreen: true,
            glyph_style: "auto".into(),
            button_remap: std::collections::BTreeMap::new(),
            guide_chord_remap: std::collections::BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod schema_migration_tests {
    use super::*;

    #[test]
    fn settings_with_missing_and_removed_fields_keep_known_values() {
        // Old blob: lacks most fields and carries a field that no longer exists.
        let raw = r#"{"themeId":"cristal","sfxVolume":0.2,"tuziRemovedField":true}"#;
        let s: ShellSettings = serde_json::from_str(raw).expect("settings must still parse");
        assert_eq!(s.theme_id, "cristal");
        assert!((s.sfx_volume - 0.2).abs() < f32::EPSILON);
        assert_eq!(s.bgm_volume, ShellSettings::default().bgm_volume);
        // Fields added by the TV redesign come from Default on an old blob.
        assert!((s.safe_area_percent - 5.0).abs() < f32::EPSILON);
        assert!(s.start_fullscreen);
        assert_eq!(s.glyph_style, "auto");
        assert_eq!(s.language, "pt-BR", "legacy saved settings without language must stay in pt-BR");
        assert_eq!(ShellSettings::default().language, "auto", "fresh installs default to auto");
        assert!(s.shared_metadata_proxy_enabled);
        assert!(s.button_remap.is_empty());
        assert!(s.guide_chord_remap.is_empty());

        let with_en = r#"{"themeId":"palco","language":"en"}"#;
        let parsed_en: ShellSettings = serde_json::from_str(with_en).expect("en language parses");
        assert_eq!(parsed_en.language, "en");
        assert_eq!(parsed_en.theme_id, "palco");

        let with_auto = r#"{"themeId":"nuke","language":"auto"}"#;
        let parsed_auto: ShellSettings = serde_json::from_str(with_auto).expect("auto language parses");
        assert_eq!(parsed_auto.language, "auto");
        assert_eq!(parsed_auto.theme_id, "nuke");

        let with_remap = r#"{"buttonRemap":{"search":"west","options":"north"},"guideChordRemap":{"screenshot":"left"}}"#;
        let parsed: ShellSettings = serde_json::from_str(with_remap).expect("remap settings parse");
        assert_eq!(parsed.button_remap.get("search").map(String::as_str), Some("west"));
        assert_eq!(parsed.guide_chord_remap.get("screenshot").map(String::as_str), Some("left"));
    }

    #[test]
    fn game_record_with_partial_json_is_not_dropped() {
        let raw = r#"{"id":"steam-10","provider":"steam","title":"Half-Life","playTimeMs":42}"#;
        let g: GameRecord = serde_json::from_str(raw).expect("game must still parse");
        assert_eq!(g.provider, GameProviderId::Steam);
        assert_eq!(g.play_time_ms, 42);
        assert_eq!(g.art_zoom, 1.0);
    }
}
