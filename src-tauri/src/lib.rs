pub mod achievements;
pub mod db;
mod download_commands;
pub mod i18n;
pub mod recomp;
mod recomp_commands;
mod save_commands;
pub mod saves;
pub mod downloads;
pub mod input;
pub mod media;
pub mod models;
pub mod netplay;
pub mod providers;
pub mod scrapers;
pub mod session;
pub mod social;
pub mod system;
pub mod vault;

use crate::db::Database;
use crate::input::gamepad::GamepadService;
use crate::media::capture::{self, PhotoEditParams};
use crate::media::links_rss;
use crate::media::music;
use crate::models::*;
use crate::session::SessionManager;
use crate::social::chirper;
use crate::social::discord_rpc::DiscordRpcManager;
use crate::social::friendo_voice::{FriendoVoiceManager, SendMessageOptions};
use crate::social::win_notifs::NotificationHub;
use crate::vault::SecretVault;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Listener, Manager, State};

#[cfg(debug_assertions)]
#[derive(Debug, PartialEq, Eq)]
enum QaProfileResolution {
    NotRequested,
    Valid(PathBuf),
    Invalid(&'static str),
}

/// Debug-only isolated QA profile helper.
/// Active ONLY in debug builds when BOTH `FRIENDO_QA_ISOLATED=1` and an explicit absolute
/// `FRIENDO_QA_DATA_DIR` without `..` traversal and distinct from the real LocalAppData folder
/// are provided. Never compiled into release builds and never falls back silently to the real
/// profile when QA isolation was explicitly requested with an invalid path.
#[cfg(debug_assertions)]
fn resolve_qa_profile(
    isolated: Option<&str>,
    raw_dir: Option<&std::ffi::OsStr>,
    real_default: Option<&std::path::Path>,
) -> QaProfileResolution {
    if isolated != Some("1") {
        return QaProfileResolution::NotRequested;
    }
    let Some(raw) = raw_dir else {
        return QaProfileResolution::Invalid("FRIENDO_QA_DATA_DIR is required when FRIENDO_QA_ISOLATED=1");
    };
    let path = PathBuf::from(raw);
    if !path.is_absolute() {
        return QaProfileResolution::Invalid("FRIENDO_QA_DATA_DIR must be an absolute path");
    }
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return QaProfileResolution::Invalid("FRIENDO_QA_DATA_DIR must not contain '..' components");
    }
    if let Some(real) = real_default {
        let norm = |p: &std::path::Path| -> String {
            let s = p.to_string_lossy().replace('/', "\\");
            let trimmed = s.trim_end_matches('\\');
            if cfg!(windows) {
                trimmed.to_ascii_lowercase()
            } else {
                trimmed.to_string()
            }
        };
        let p_norm = norm(&path);
        let r_norm = norm(real);
        if p_norm == r_norm
            || p_norm.starts_with(&format!("{r_norm}\\"))
            || path.starts_with(real)
        {
            return QaProfileResolution::Invalid("FRIENDO_QA_DATA_DIR must not point inside the real profile");
        }
    }
    QaProfileResolution::Valid(path)
}

#[cfg(debug_assertions)]
fn qa_profile_state() -> QaProfileResolution {
    let isolated = std::env::var("FRIENDO_QA_ISOLATED").ok();
    let raw_dir = std::env::var_os("FRIENDO_QA_DATA_DIR");
    let real_default = dirs::data_local_dir().map(|d| d.join("Friendo Launcher"));
    resolve_qa_profile(
        isolated.as_deref(),
        raw_dir.as_deref(),
        real_default.as_deref(),
    )
}

#[cfg(debug_assertions)]
fn qa_isolated_data_dir() -> Option<PathBuf> {
    match qa_profile_state() {
        QaProfileResolution::Valid(path) => Some(path),
        _ => None,
    }
}

#[cfg(not(debug_assertions))]
fn qa_isolated_data_dir() -> Option<PathBuf> {
    None
}

pub fn is_qa_isolated() -> bool {
    qa_isolated_data_dir().is_some()
}

pub fn app_data_dir() -> PathBuf {
    let dir = qa_isolated_data_dir().unwrap_or_else(|| {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Friendo Launcher")
    });
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub struct AppState {
    pub app_data_dir: PathBuf,
    pub db: Arc<Database>,
    pub vault: Arc<SecretVault>,
    pub sessions: Arc<SessionManager>,
    pub friendo_voice: Arc<FriendoVoiceManager>,
    pub player_library: social::player::LibraryCache,
    pub discord_rpc: Arc<DiscordRpcManager>,
    pub notif_hub: Arc<NotificationHub>,
    pub game_running_flag: Arc<AtomicBool>,
    pub tray_ready: Arc<AtomicBool>,
    pub art_fill_tried_lock: Arc<Mutex<u64>>,
    pub game_stream: Arc<media::game_stream::GameStreamManager>,
    pub gamepad_service: Mutex<Option<GamepadService>>,
    pub active_netplay_room: Mutex<Option<NetplayRoom>>,
    pub downloads: download_commands::Downloads,
    pub saves: Arc<save_commands::Saves>,
    pub steam_watcher: Arc<providers::steam_install::SteamDownloadWatcher>,
    pub recomps: Arc<recomp::RecompManager>,
}

fn err_str(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SocialStatePayload {
    profile: SocialProfile,
    friends: Vec<FriendEntry>,
    voice_call: VoiceCallState,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HashRomPayload {
    game_id: String,
    rom_hash_ra: Option<String>,
    ra_game_id: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TailscaleUiStatus {
    installed: bool,
    connected: bool,
    self_ip: Option<String>,
    tailnet_name: Option<String>,
    peers: Vec<NetplayPeer>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BackupExportPayload {
    path: String,
    size_bytes: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BackupRestorePayload {
    restored: bool,
    message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateCheckUiPayload {
    current_version: String,
    latest_version: String,
    update_available: bool,
    release_url: Option<String>,
    notes: Option<String>,
}

// ============================================================================
// 1. Library, Stores, Emulators & Scrapers
// ============================================================================


// ----------------------------------------------------------------------------
// Asset protocol: the UI can only read files the launcher handed it. The static
// scope (tauri.conf.json) covers the launcher's data and the user's media
// folders; game art found elsewhere (store caches, ROM folders) is allowed file
// by file when the games are sent to the UI.
// ----------------------------------------------------------------------------
fn allow_asset_files<'a>(app: &AppHandle, paths: impl IntoIterator<Item = &'a String>) {
    let scope = app.asset_protocol_scope();
    for p in paths {
        let p = p.trim();
        if p.is_empty() || p.starts_with("http") || p.starts_with("data:") {
            continue;
        }
        let _ = scope.allow_file(p);
    }
}

fn allow_game_assets(app: &AppHandle, games: &[GameRecord]) {
    for g in games {
        let arts = [&g.box_art_path, &g.hero_path, &g.logo_path, &g.icon_path, &g.bubble_path, &g.banner_path, &g.soundbite_path];
        allow_asset_files(app, arts.into_iter().flatten());
        allow_asset_files(app, g.screenshots.iter());
    }
}

static PLAY_MODES_RUNNING: AtomicBool = AtomicBool::new(false);

/// Looks up play modes (co-op, split screen, online...) for games that don't have
/// them yet. `refresh` asks again for every game (e.g. after the proxy learned modes).
#[tauri::command]
async fn fill_play_modes(
    app: AppHandle,
    state: State<'_, AppState>,
    refresh: Option<bool>,
) -> Result<usize, String> {
    if PLAY_MODES_RUNNING.swap(true, Ordering::SeqCst) {
        return Ok(0); // a fill is already running; its result reloads the library
    }
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            PLAY_MODES_RUNNING.store(false, Ordering::SeqCst);
        }
    }
    let _done = Done;
    let (db, vault) = (state.db.clone(), state.vault.clone());
    let limit = if refresh.unwrap_or(false) {
        let db = db.clone();
        tokio::task::spawn_blocking(move || db.reset_play_modes_checked())
            .await
            .map_err(err_str)?
            .map_err(err_str)?;
        2000
    } else {
        250
    };
    let changed = scrapers::fill_play_modes(&db, &vault, limit).await.map_err(err_str)?;
    if changed > 0 {
        let _ = app.emit("library-art-updated", changed);
    }
    Ok(changed)
}

/// Lets the user set or clear local couch-multiplayer players for any game (especially ROMs).
#[tauri::command]
fn set_game_couch_players(
    state: State<'_, AppState>,
    game_id: String,
    max_players: Option<u8>,
) -> Result<GameRecord, String> {
    state
        .db
        .set_manual_couch_players(&game_id, max_players)
        .map_err(err_str)
}

/// Last battery reading of the connected XInput pads (empty when none).
#[tauri::command]
fn get_controller_battery() -> Vec<input::battery::ControllerBattery> {
    input::battery::latest()
}

#[tauri::command]
async fn refresh_local_installs(state: State<'_, AppState>) -> Result<usize, String> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || providers::refresh_local_installs(&db))
        .await.map_err(err_str)?.map_err(err_str)
}

#[tauri::command]
async fn scan_library(state: State<'_, AppState>) -> Result<LibraryScanResult, String> {
    let settings = state.db.get_settings();
    providers::scan_all_providers(&state.db, &settings)
        .await
        .map_err(err_str)
}

#[tauri::command]
fn list_games(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<GameRecord>, String> {
    let games = state.db.list_games().map_err(err_str)?;
    allow_game_assets(&app, &games);
    Ok(games)
}

#[tauri::command]
async fn storage_drives() -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(system::storage::drives).await.map_err(err_str)
}

#[tauri::command]
async fn game_storage(state: State<'_, AppState>, game_id: String) -> Result<Option<serde_json::Value>, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let games = db.list_games().map_err(err_str)?;
        Ok(system::storage::measure(&games, &game_id))
    }).await.map_err(err_str)?
}

#[tauri::command]
fn open_game_folder(state: State<'_, AppState>, game_id: String) -> Result<(), String> {
    let game = state
        .db
        .get_game(&game_id)
        .map_err(err_str)?
        .ok_or_else(|| crate::i18n::msg("err.saves.game_not_found"))?;
    let folder = system::storage::folder(&game)
        .ok_or_else(|| crate::i18n::msg("err.provider.folder_unavailable"))?;
    system::open::open_target(&folder.to_string_lossy()).map_err(err_str)
}

#[tauri::command]
fn save_game(app: AppHandle, state: State<'_, AppState>, game: GameRecord) -> Result<GameRecord, String> {
    state.db.save_game_exact(&game).map_err(err_str)?;
    allow_game_assets(&app, std::slice::from_ref(&game));
    Ok(game)
}

#[tauri::command]
fn add_manual_game(
    state: State<'_, AppState>,
    path: String,
    title: Option<String>,
    platform_id: Option<String>,
) -> Result<GameRecord, String> {
    let inferred = title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| {
            std::path::Path::new(&path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Jogo Manual")
                .to_string()
        });
    providers::add_manual_game(&state.db, inferred, path, None, platform_id).map_err(err_str)
}

#[tauri::command]
async fn import_playnite(state: State<'_, AppState>) -> Result<LibraryScanResult, String> {
    let db = state.db.clone();
    let started = std::time::Instant::now();
    let count = tokio::task::spawn_blocking(move || providers::import_playnite(&db, None))
        .await
        .map_err(err_str)?
        .map_err(err_str)?;
    let mut by_provider = HashMap::new();
    by_provider.insert("playnite".into(), count);
    Ok(LibraryScanResult {
        total_games: count,
        by_provider,
        elapsed_ms: started.elapsed().as_millis() as u64,
        warnings: vec![],
    })
}

#[tauri::command]
fn link_duplicate_games(
    state: State<'_, AppState>,
    game_a: String,
    game_b: String,
) -> Result<Option<GameRecord>, String> {
    providers::link_duplicate_games(&state.db, &game_a, &game_b)
        .map(Some)
        .map_err(err_str)
}

#[tauri::command]
async fn detect_emulators() -> Result<Vec<EmulatorProfile>, String> {
    tokio::task::spawn_blocking(providers::detect_emulators)
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn game_backdrop(app: AppHandle, state: State<'_, AppState>, game_id: String) -> Result<Option<scrapers::backdrops::Art>, String> {
    let Some(game) = state.db.get_game(&game_id).map_err(err_str)? else { return Ok(None) };
    let art = scrapers::backdrops::lookup(&state.app_data_dir, &game).await.map_err(err_str)?;
    allow_asset_files(&app, art.hero.iter().chain(art.card.iter()));
    Ok(Some(art))
}

#[tauri::command]
async fn game_theme(app: AppHandle, state: State<'_, AppState>, game_id: String, download: bool, retry: bool) -> Result<Option<media::game_theme::Theme>, String> {
    let Some(game) = state.db.get_game(&game_id).map_err(err_str)? else { return Ok(None) };
    let theme = media::game_theme::lookup(&state.app_data_dir, &game, download, retry).await.map_err(err_str)?;
    if let Some(track) = &theme {
        allow_asset_files(&app, [&track.path]);
    }
    Ok(theme)
}

#[tauri::command]
async fn scrape_game_media(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    _source: Option<String>,
) -> Result<Option<GameRecord>, String> {
    let db = state.db.clone();
    let vault = state.vault.clone();
    let game = scrapers::scrape_game_metadata(&db, &vault, &game_id).await.map_err(err_str)?;
    allow_game_assets(&app, std::slice::from_ref(&game));
    Ok(Some(game))
}

#[tauri::command]
async fn search_game_artwork(
    state: State<'_, AppState>,
    game_id: String,
    slot: String,
    query: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<ArtworkChoice>, String> {
    let db = state.db.clone();
    let vault = state.vault.clone();
    scrapers::search_game_artwork(&db, &vault, &game_id, &slot, query, limit)
        .await
        .map_err(err_str)
}

/// Covers, heroes, logos and HD widescreen backdrops for games missing artwork.
/// Runs automatically after library sync and at boot; clears retry cache whenever API keys change.
#[tauri::command]
async fn fill_missing_art(
    app: AppHandle,
    state: State<'_, AppState>,
    force: Option<bool>,
) -> Result<usize, String> {
    const WEEK_MS: i64 = 7 * 24 * 3600 * 1000;
    let (db, vault) = (state.db.clone(), state.vault.clone());
    let now = chrono::Utc::now().timestamp_millis();
    let (start_gen, mut tried): (u64, HashMap<String, i64>) = {
        let gen = state.art_fill_tried_lock.lock().unwrap_or_else(|e| e.into_inner());
        let map = if force.unwrap_or(false) {
            HashMap::new()
        } else {
            db.get_kv("art_fill_tried_v3").ok().flatten().unwrap_or_default()
        };
        (*gen, map)
    };
    let settings = db.get_settings();
    let has_rich_source = scrapers::metadata_proxy::has_metadata_source(&vault, &settings);
    let mut games = db.list_games().map_err(err_str)?;
    // Prioritize favorites and most recently played games so top titles populate first.
    games.sort_by(|a, b| {
        b.favorite
            .cmp(&a.favorite)
            .then_with(|| b.last_played_at.cmp(&a.last_played_at))
            .then_with(|| b.play_time_ms.cmp(&a.play_time_ms))
    });

    let mut filled = 0usize;
    for g in games.iter().filter(|g| !g.hidden && g.provider != GameProviderId::WindowsApp) {
        let needs_cover = scrapers::has_no_cover(g) && (has_rich_source || scrapers::wants_public_art(&g.provider));
        let needs_extras = has_rich_source && scrapers::needs_metadata_enrichment(g);
        if !needs_cover && !needs_extras {
            continue;
        }
        if !force.unwrap_or(false) && tried.get(&g.id).is_some_and(|t| now - t < WEEK_MS) {
            continue;
        }
        if let Ok(outcome) = scrapers::scrape_game_metadata_with_outcome(&db, &vault, &g.id).await {
            let updated = outcome.game;
            if outcome.complete {
                tried.insert(g.id.clone(), now);
            }
            let gained = updated.box_art_path != g.box_art_path
                || updated.hero_path != g.hero_path
                || updated.logo_path != g.logo_path
                || updated.banner_path != g.banner_path
                || updated.icon_path != g.icon_path
                || updated.description != g.description
                || updated.genres != g.genres
                || updated.developer != g.developer
                || updated.release_year != g.release_year
                || updated.screenshots != g.screenshots
                || updated.igdb_rating != g.igdb_rating
                || updated.trailer_url != g.trailer_url;
            if gained {
                filled += 1;
                allow_game_assets(&app, std::slice::from_ref(&updated));
                if filled.is_multiple_of(3) {
                    let _ = app.emit("library-art-updated", filled);
                }
            }
        }
        // Space requests >= 350ms to stay comfortably below IGDB 4 req/s even on cold cache.
        let delay_ms = if has_rich_source { 350 } else { 550 };
        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
    }

    // Pass 2: prefetch native widescreen HD backdrops for top installed games.
    let mut backdrop_count = 0usize;
    let refreshed = db.list_games().unwrap_or(games);
    for g in refreshed
        .iter()
        .filter(|g| !g.hidden && g.provider != GameProviderId::WindowsApp)
        .take(24)
    {
        if let Ok(art) = scrapers::backdrops::lookup(&state.app_data_dir, g).await {
            if art.hero.is_some() || art.card.is_some() {
                allow_asset_files(&app, art.hero.iter().chain(art.card.iter()));
                backdrop_count += 1;
            }
        }
    }

    {
        let gen = state.art_fill_tried_lock.lock().unwrap_or_else(|e| e.into_inner());
        if *gen == start_gen {
            let _ = db.set_kv("art_fill_tried_v3", &tried);
        }
    }
    if filled > 0 || backdrop_count > 0 {
        let _ = app.emit("library-art-updated", filled + backdrop_count);
    }
    system::diag::log(format!("art: {filled} jogos ganharam arte, {backdrop_count} wallpapers HD prontos"));
    Ok(filled + backdrop_count)
}

/// Prefetches short game music themes in the background after sync (within the 160 MB LRU budget).
#[tauri::command]
async fn prefetch_game_themes(
    app: AppHandle,
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<usize, String> {
    let settings = state.db.get_settings();
    if !settings.game_themes_enabled || !settings.download_game_themes {
        return Ok(0);
    }
    let max_items = limit.unwrap_or(10).clamp(1, 20);
    let mut games = state.db.list_games().map_err(err_str)?;
    games.sort_by(|a, b| {
        b.favorite
            .cmp(&a.favorite)
            .then_with(|| b.last_played_at.cmp(&a.last_played_at))
            .then_with(|| b.play_time_ms.cmp(&a.play_time_ms))
    });
    let mut ready = 0usize;
    for g in games
        .into_iter()
        .filter(|g| !g.hidden && g.provider != GameProviderId::WindowsApp && g.soundbite_path.is_none())
        .take(max_items)
    {
        if state.game_running_flag.load(Ordering::Relaxed) {
            break;
        }
        if let Ok(Some(track)) = media::game_theme::lookup(&state.app_data_dir, &g, true, false).await {
            allow_asset_files(&app, [&track.path]);
            ready += 1;
        }
    }
    Ok(ready)
}

#[tauri::command]
async fn fetch_game_insights(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<GameInsights, String> {
    let game = state
        .db
        .get_game(&game_id)
        .map_err(err_str)?
        .ok_or_else(|| crate::i18n::msg("err.saves.game_not_found"))?;
    scrapers::fetch_game_insights(&game)
        .await
        .map_err(err_str)
}

// ============================================================================
// 2. Game Launch, Standby Mode, Playtime & Quick Overlay
// ============================================================================

#[tauri::command]
async fn launch_game(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    music_timestamp_sec: Option<f64>,
) -> Result<ActiveGameSession, String> {
    let game = state
        .db
        .get_game(&game_id)
        .map_err(err_str)?
        .ok_or_else(|| crate::i18n::msg("err.saves.game_not_found"))?;
    let settings = state.db.get_settings();

    let title = game.title.clone();
    let platform_label = game.platform_label.clone();
    let presence_mode = settings.presence_mode.clone();
    let discord_rpc_enabled = settings.discord_rpc_enabled;

    // Only a game that really started counts as running: a failed launch used to
    // leave the flag on, so Guide opened an empty overlay over the launcher and
    // the controller was held back as if a game had it.
    let session = state
        .sessions
        .launch_game(
            Some(app),
            state.db.clone(),
            state.vault.clone(),
            game,
            settings,
            music_timestamp_sec,
        )
        .await
        .map_err(err_str)?;

    // Broadcast playing presence to Friendo Voice Gateway & Local Discord RPC
    state.game_running_flag.store(true, Ordering::Relaxed);
    state
        .friendo_voice
        .update_presence(&presence_mode, Some(&title), 0);
    if discord_rpc_enabled {
        state.discord_rpc.set_enabled(true);
        state.discord_rpc.set_playing(
            &title,
            &format!("{platform_label} · Friendo Launcher"),
            Some(chrono::Utc::now().timestamp()),
        );
    }

    Ok(session)
}

/// The Nuke background finishes its detonation 1.3 s after the launch press.
const MEMORY_SAVING_DELAY: std::time::Duration = std::time::Duration::from_secs(3);

/// `standby-changed` carries the active session, or `null` when it ended.
fn game_running_after_standby_event(payload: &str) -> Option<bool> {
    match serde_json::from_str::<serde_json::Value>(payload) {
        Ok(serde_json::Value::Null) => Some(false),
        Ok(_) => Some(true),
        Err(_) => None,
    }
}

#[tauri::command]
async fn list_local_sessions(
    state: State<'_, AppState>,
    game_id: Option<String>,
    ended_since: Option<i64>,
    before: Option<LocalSessionCursor>,
) -> Result<LocalSessionPage, String> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || {
        let show_hidden = db.get_settings().show_hidden_games;
        db.local_session_page(game_id.as_deref(), ended_since, before.as_ref(), show_hidden).map_err(err_str)
    }).await.map_err(err_str)?
}

/// Read only captures still in the launcher's configured gallery. The renderer
/// supplies a session ID, not a file path or a directory to grant access to.
#[tauri::command]
async fn local_session_captures(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Vec<String>, String> {
    let db = state.db.clone();
    let captures = tokio::task::spawn_blocking(move || -> Result<Vec<String>, String> {
        let settings = db.get_settings();
        let paths = db.session_capture_paths(&session_id, settings.show_hidden_games).map_err(err_str)?;
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let root = capture::friendo_screenshots_root(&settings.screenshots_folder);
        let mut seen = std::collections::HashSet::new();
        Ok(paths.into_iter().filter(|p| {
            capture::checked_capture(&root, std::path::Path::new(p))
                .map(|checked| seen.insert(checked))
                .unwrap_or(false)
        }).collect())
    }).await.map_err(err_str)??;
    allow_asset_files(&app, &captures);
    Ok(captures)
}

#[tauri::command]
fn get_active_session(state: State<'_, AppState>) -> Option<ActiveGameSession> {
    let active = state.sessions.get_active_session();
    state
        .game_running_flag
        .store(active.is_some(), Ordering::Relaxed);
    active
}

#[tauri::command]
fn force_end_session(app: AppHandle, state: State<'_, AppState>) -> Option<SessionRecap> {
    system::hud_focus::release();
    state.game_running_flag.store(false, Ordering::Relaxed);
    let settings = state.db.get_settings();
    state
        .friendo_voice
        .update_presence(&settings.presence_mode, Some("No Friendo Launcher"), 0);
    if settings.discord_rpc_enabled {
        state.discord_rpc.set_browsing(&settings.profile_custom_status);
    }
    state
        .sessions
        .force_end_session_with_app(Some(&app), &state.db)
}

/// "Encerrar jogo" (HUD): closes the game's processes, then ends the session like
/// `force_end_session`. Runs off the UI thread: the game gets a few seconds to close.
#[tauri::command]
async fn end_game(app: AppHandle, state: State<'_, AppState>) -> Result<Option<SessionRecap>, String> {
    // A game paused by the HUD must run again to close by itself.
    system::hud_focus::release();
    state.game_running_flag.store(false, Ordering::Relaxed);
    let settings = state.db.get_settings();
    state
        .friendo_voice
        .update_presence(&settings.presence_mode, Some("No Friendo Launcher"), 0);
    if settings.discord_rpc_enabled {
        state.discord_rpc.set_browsing(&settings.profile_custom_status);
    }
    let sessions = Arc::clone(&state.sessions);
    let db = Arc::clone(&state.db);
    let app2 = app.clone();
    tokio::task::spawn_blocking(move || sessions.end_game_with_app(Some(&app2), &db))
        .await
        .map_err(err_str)
}

/// Shows the notification window over the game (not when the launcher or the HUD is in front).
#[tauri::command]
fn show_toast_window(app: AppHandle) -> bool {
    system::toast_window::show(&app)
}

#[tauri::command]
fn hide_toast_window(app: AppHandle) {
    system::toast_window::hide(&app);
}

#[tauri::command]
async fn toggle_quick_overlay(app: AppHandle) -> bool {
    #[cfg(windows)]
    if let Some(ticket) = system::hud_focus::current_ticket() {
        let _ = tokio::task::spawn_blocking(input::gamepad::wait_for_hud_release).await;
        if system::hud_focus::current_ticket() != Some(ticket) {
            return system::hud_focus::is_open();
        }
    }
    let state = app.state::<AppState>();
    if let Ok(guard) = state.gamepad_service.lock() {
        if let Some(svc) = guard.as_ref() {
            return svc.toggle_overlay(&app);
        }
    }
    if let Some(ov) = app.get_webview_window("overlay") {
        let visible = ov.is_visible().unwrap_or(false);
        if visible {
            crate::system::hud_focus::before_hide();
            let _ = ov.hide();
            let _ = app.emit("overlay-toggled", false);
            false
        } else {
            input::gamepad::fit_overlay_to_screen(&app);
            let _ = ov.show();
            let _ = ov.set_focus();
            let _ = app.emit("overlay-toggled", true);
            true
        }
    } else {
        false
    }
}

// ============================================================================
// 3. Achievements (RetroAchievements + Steam + Xbox + Epic)
// ============================================================================

#[tauri::command]
async fn fetch_game_achievements(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<GameAchievementsSummary, String> {
    let game = state
        .db
        .get_game(&game_id)
        .map_err(err_str)?
        .ok_or_else(|| crate::i18n::msg("err.saves.game_not_found"))?;
    let settings = state.db.get_settings();
    achievements::fetch_game_achievements(&state.db, &state.vault, &settings, &game)
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn list_all_achievements(
    state: State<'_, AppState>,
    game_id: Option<String>,
) -> Result<Vec<GameAchievementsSummary>, String> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || {
        achievements::list_all_achievement_summaries(&db, game_id.as_deref())
    }).await.map_err(err_str)?.map_err(err_str)
}

#[tauri::command]
async fn hash_rom(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<HashRomPayload, String> {
    let mut game = state
        .db
        .get_game(&game_id)
        .map_err(err_str)?
        .ok_or_else(|| crate::i18n::msg("err.saves.game_not_found"))?;
    let path_str = game
        .executable_path
        .clone()
        .ok_or_else(|| crate::i18n::msg("err.provider.rom_path_missing"))?;
    let platform = game.platform_id.clone();
    let hash = tokio::task::spawn_blocking(move || {
        achievements::rcheevos_hash::hash_rom_for_platform(std::path::Path::new(&path_str), &platform)
    })
    .await
    .map_err(err_str)?
    .map_err(err_str)?;

    game.rom_hash_ra = Some(hash.clone());
    let ra_id = achievements::resolve_ra_game_id(&hash).await.ok().flatten();
    if ra_id.is_some() {
        game.ra_game_id = ra_id;
    }
    let _ = state.db.save_game_exact(&game);

    Ok(HashRomPayload {
        game_id,
        rom_hash_ra: Some(hash),
        ra_game_id: game.ra_game_id,
    })
}

#[tauri::command]
async fn fetch_ra_friends(state: State<'_, AppState>) -> Result<Vec<RaFriendComparison>, String> {
    let settings = state.db.get_settings();
    achievements::fetch_ra_friends(&state.vault, &settings)
        .await
        .map_err(err_str)
}

// ============================================================================
// 4. Social (Friendo Voice Native + Discord RPC + Chirpers + Notifications)
// ============================================================================

#[tauri::command]
async fn friendo_login(
    app: AppHandle,
    state: State<'_, AppState>,
    api_url: String,
    email: String,
    password: String,
) -> Result<SocialStatePayload, String> {
    let mut settings = state.db.get_settings();
    if !api_url.trim().is_empty() {
        settings.friendo_voice_api_url = api_url.trim().to_string();
    } else if settings.friendo_voice_api_url.trim().is_empty() {
        settings.friendo_voice_api_url = social::friendo_voice::DEFAULT_SPACEBAR_API.into();
    }
    if settings.friendo_voice_gateway_url.trim().is_empty() {
        settings.friendo_voice_gateway_url = social::friendo_voice::DEFAULT_SPACEBAR_GATEWAY.into();
    }
    if settings.friendo_voice_media_url.trim().is_empty() {
        settings.friendo_voice_media_url = social::friendo_voice::DEFAULT_FRIENDO_VOZ_BASE.into();
    }
    settings.friendo_voice_email = email.trim().to_string();

    let user = state
        .friendo_voice
        .login(&settings.friendo_voice_api_url, &email, &password, &state.vault)
        .await
        .map_err(err_str)?;
    state.player_library.clear();
    settings.profile_display_name = user.display_name();
    let _ = state.db.save_settings(&settings);

    if let Some(token) = state.friendo_voice.load_token(&state.vault) {
        state.friendo_voice.start_gateway(
            token,
            settings.friendo_voice_gateway_url.clone(),
            settings.friendo_voice_api_url.clone(),
            Some(app),
            state.db.clone(),
            state.notif_hub.clone(),
        );
    }

    let friends = state
        .friendo_voice
        .sync_friends(&state.db, &state.vault, &settings)
        .await;
    let active_title = state.sessions.get_active_session().map(|s| s.game_title);
    let profile = state.friendo_voice.build_profile(
        &state.db,
        &settings,
        state.discord_rpc.is_connected(),
        active_title,
    );
    let voice_call = state.friendo_voice.voice_state();
    Ok(SocialStatePayload {
        profile,
        friends,
        voice_call,
    })
}

#[tauri::command]
fn detect_friendo_voice_app() -> bool {
    social::friendo_voice::detect_installed_app()
}

#[tauri::command]
async fn friendo_connect_from_app(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SocialStatePayload, String> {
    let imported = tokio::task::spawn_blocking(social::friendo_voice::extract_installed_app_session)
        .await
        .map_err(err_str)?
        .ok_or_else(|| crate::i18n::msg("err.social.voice_app_no_session"))?;

    let user = state
        .friendo_voice
        .get_me(&imported.api_url, &imported.token)
        .await
        .map_err(|_| crate::i18n::msg("err.social.voice_app_session_expired"))?;

    state
        .vault
        .set_secret(social::friendo_voice::VAULT_TOKEN_KEY, &imported.token)
        .map_err(err_str)?;
    state.player_library.clear();

    let mut settings = state.db.get_settings();
    settings.friendo_voice_api_url = imported.api_url.clone();
    settings.friendo_voice_gateway_url = imported.gateway_url.clone();
    settings.friendo_voice_media_url = imported.media_url.clone();
    if let Some(email) = imported.email {
        settings.friendo_voice_email = email;
    }
    settings.profile_display_name = user.display_name();
    let _ = state.db.save_settings(&settings);

    state.friendo_voice.start_gateway(
        imported.token,
        settings.friendo_voice_gateway_url.clone(),
        settings.friendo_voice_api_url.clone(),
        Some(app),
        state.db.clone(),
        state.notif_hub.clone(),
    );

    let friends = state
        .friendo_voice
        .sync_friends(&state.db, &state.vault, &settings)
        .await;
    let active_title = state.sessions.get_active_session().map(|s| s.game_title);
    let profile = state.friendo_voice.build_profile(
        &state.db,
        &settings,
        state.discord_rpc.is_connected(),
        active_title,
    );
    let voice_call = state.friendo_voice.voice_state();
    Ok(SocialStatePayload {
        profile,
        friends,
        voice_call,
    })
}

#[tauri::command]
fn friendo_logout(state: State<'_, AppState>) -> Result<SocialStatePayload, String> {
    state.friendo_voice.logout(&state.vault).map_err(err_str)?;
    state.player_library.clear();
    let settings = state.db.get_settings();
    let profile = state.friendo_voice.build_profile(
        &state.db,
        &settings,
        state.discord_rpc.is_connected(),
        None,
    );
    Ok(SocialStatePayload {
        profile,
        friends: vec![],
        voice_call: state.friendo_voice.voice_state(),
    })
}

#[tauri::command]
async fn get_social_state(state: State<'_, AppState>) -> Result<SocialStatePayload, String> {
    let settings = state.db.get_settings();
    let identify = async {
        if !state.friendo_voice.has_identity() {
            if let Some(token) = state.friendo_voice.load_token(&state.vault) {
                let _ = state.friendo_voice.get_me(&settings.friendo_voice_api_url, &token).await;
            }
        }
    };
    let (_, friends) = tokio::join!(identify,
        state.friendo_voice.sync_friends(&state.db, &state.vault, &settings));
    let active_title = state.sessions.get_active_session().map(|s| s.game_title);
    let profile = state.friendo_voice.build_profile(
        &state.db,
        &settings,
        state.discord_rpc.is_connected(),
        active_title,
    );
    let voice_call = state.friendo_voice.voice_state();
    Ok(SocialStatePayload {
        profile,
        friends,
        voice_call,
    })
}

#[tauri::command]
fn update_profile_status(
    state: State<'_, AppState>,
    custom_status: String,
    presence: String,
    chirper_id: String,
) -> Result<SocialProfile, String> {
    let mut settings = state.db.get_settings();
    settings.profile_custom_status = custom_status.clone();
    settings.presence_mode = presence.clone();
    settings.profile_chirper_id = chirper_id;
    state.db.save_settings(&settings).map_err(err_str)?;

    state
        .friendo_voice
        .update_presence(&presence, Some(&custom_status), 4);
    if settings.discord_rpc_enabled && state.sessions.get_active_session().is_none() {
        state.discord_rpc.set_browsing(&custom_status);
    }

    Ok(state.friendo_voice.build_profile(
        &state.db,
        &settings,
        state.discord_rpc.is_connected(),
        state.sessions.get_active_session().map(|s| s.game_title),
    ))
}

#[tauri::command]
async fn get_messages(
    state: State<'_, AppState>,
    channel_id: String,
) -> Result<Vec<DirectMessage>, String> {
    let settings = state.db.get_settings();
    Ok(state
        .friendo_voice
        .load_messages(&state.db, &state.vault, &settings, &channel_id, 50)
        .await)
}

#[tauri::command]
async fn send_message(
    state: State<'_, AppState>,
    channel_id: String,
    content: String,
    sketch_data_url: Option<String>,
    netplay_room_code: Option<String>,
    netplay_game_title: Option<String>,
) -> Result<DirectMessage, String> {
    let settings = state.db.get_settings();
    let opts = SendMessageOptions {
        channel_id,
        content,
        sketch_data_url,
        netplay_room_code,
        netplay_game_title,
    };
    state
        .friendo_voice
        .send_message(&state.db, &state.vault, &settings, &opts)
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn join_voice_channel(
    state: State<'_, AppState>,
    channel_id: String,
    channel_name: String,
    guild_id: Option<String>,
) -> Result<VoiceJoin, String> {
    let settings = state.db.get_settings();
    let (call, livekit) = state
        .friendo_voice
        .join_voice_channel(&state.vault, &settings, &channel_id, &channel_name, guild_id.as_deref())
        .await
        .map_err(err_str)?;
    Ok(VoiceJoin { call, livekit })
}

/// What the UI needs to join a room: the call state and the LiveKit access
/// (server URL + token) used by livekit-client in the WebView. `livekit` is
/// None when the media server refused or is offline (the room still shows).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct VoiceJoin {
    call: VoiceCallState,
    livekit: Option<social::VoiceTokenResponse>,
}

#[tauri::command]
async fn player_snapshot(state: State<'_, AppState>, refresh: bool) -> Result<serde_json::Value, String> {
    let settings = state.db.get_settings();
    let voice = social::player::snapshot(&state.player_library, &state.friendo_voice,
        &state.vault, &settings, refresh).await;
    let local: Vec<_> = if matches!(voice, Ok(Some(_))) {
        Vec::new()
    } else {
        state.db.recent_sessions(500).unwrap_or_default().into_iter().map(|s|
            serde_json::json!({"name":s.game_title,"ms":s.duration_ms,"at":s.started_at,"gameId":s.game_id})
        ).collect()
    };
    Ok(serde_json::json!({"offline":voice.is_err(),"voice":voice.ok().flatten(),"local":local}))
}

#[tauri::command]
async fn player_trophies(state: State<'_, AppState>, owner:String, provider:String, external:String) -> Result<Option<Vec<serde_json::Value>>, String> {
    Ok(social::player::details(&state.friendo_voice, &state.vault, &state.db.get_settings(),
        &owner, &provider, &external).await.ok())
}

/// Pulls Steam / Xbox / Nintendo playtime and achievements from the Friendo Voice profile and
/// stores them on the matching games. `refresh` also asks the server to re-read the platforms
/// (it does that in the background, so the new numbers arrive on the next sync).
#[tauri::command]
async fn sync_platform_stats(
    state: State<'_, AppState>,
    refresh: Option<bool>,
) -> Result<social::platform_stats::PlatformSyncReport, String> {
    use social::platform_stats as ps;
    let settings = state.db.get_settings();
    let Some(token) = state.friendo_voice.load_token(&state.vault) else {
        return Ok(ps::PlatformSyncReport {
            error: Some(crate::i18n::msg("err.social.voice_not_connected")),
            ..Default::default()
        });
    };
    let me = state
        .friendo_voice
        .get_me(&settings.friendo_voice_api_url, &token)
        .await
        .map_err(err_str)?;
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(err_str)?;
    if refresh.unwrap_or(false) {
        ps::request_sync(&http, &settings.friendo_voice_media_url, &token).await;
    }
    let items = state.player_library.get(&http, &settings.friendo_voice_media_url, &token, &me.id, !refresh.unwrap_or(false))
        .await
        .map_err(err_str)?.items;
    if state.friendo_voice.load_token(&state.vault).as_ref() != Some(&token) {
        return Err(crate::i18n::msg("err.social.voice_account_changed"));
    }
    let mut providers: Vec<String> = items.iter().map(|i| i.provider.clone()).collect();
    providers.sort();
    providers.dedup();
    let db = state.db.clone();
    let fetched = items.len();
    let matched = tokio::task::spawn_blocking(move || -> Result<usize, String> {
        let mut games = db.list_games().map_err(err_str)?;
        let now = chrono::Utc::now().timestamp_millis();
        let n = ps::apply_platform_games(&mut games, &items, now);
        for g in games.iter().filter(|g| g.platform_synced_at == Some(now)) {
            db.save_game_exact(g).map_err(err_str)?;
        }
        Ok(n)
    })
    .await
    .map_err(err_str)??;
    Ok(ps::PlatformSyncReport { fetched, matched, providers, error: None })
}

/// Sends a finished emulator session to the Friendo Voice profile. `Ok(false)` when there is
/// nothing to send (not connected, or a game the platforms already count).
#[tauri::command]
async fn report_voice_session(state: State<'_, AppState>, recap: SessionRecap) -> Result<bool, String> {
    use social::platform_stats as ps;
    let Some(token) = state.friendo_voice.load_token(&state.vault) else { return Ok(false) };
    let Some(game) = state.db.get_game(&recap.game_id).map_err(err_str)? else { return Ok(false) };
    let Some(body) = ps::session_body(&game, &recap) else { return Ok(false) };
    let settings = state.db.get_settings();
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(err_str)?;
    ps::post_session(&http, &settings.friendo_voice_media_url, &token, &body)
        .await
        .map_err(err_str)?;
    Ok(true)
}

#[tauri::command]
fn game_stream_state(state: State<'_, AppState>) -> media::game_stream::GameStreamState {
    state.game_stream.state()
}

/// Streams the running game's window to a Friendo Voice room, like "Transmitir" in the app.
#[tauri::command]
async fn start_game_stream(
    app: AppHandle,
    state: State<'_, AppState>,
    channel_id: String,
    channel_name: String,
    audio: bool,
    whole_screen: Option<bool>,
) -> Result<media::game_stream::GameStreamState, String> {
    system::diag::log(format!("stream: start channel={channel_id} audio={audio} whole_screen={whole_screen:?}"));
    let res = start_game_stream_inner(&app, &state, channel_id, channel_name, audio, whole_screen).await;
    match &res {
        Ok(s) => system::diag::log(format!("stream: started {s:?}")),
        Err(e) => system::diag::log(format!("stream: error {e}")),
    }
    res
}

async fn start_game_stream_inner(
    app: &AppHandle,
    state: &State<'_, AppState>,
    channel_id: String,
    channel_name: String,
    audio: bool,
    whole_screen: Option<bool>,
) -> Result<media::game_stream::GameStreamState, String> {
    use media::game_stream as gs;
    let token = state
        .friendo_voice
        .load_token(&state.vault)
        .ok_or_else(|| crate::i18n::msg("err.stream.login_required"))?;
    let whole_screen = whole_screen.unwrap_or(false);
    // Only the game needs its window; the whole screen uses the game's monitor (or the main one).
    let hwnd = match session::main_window_of(&state.sessions.active_game_pids()) {
        Some(h) => h,
        None if whole_screen => 0,
        None => return Err(crate::i18n::msg("err.stream.no_game_window")),
    };
    let exe = gs::find_stream_exe().ok_or_else(|| crate::i18n::msg("err.stream.exe_missing"))?;
    let (ffmpeg, audio_exe) = gs::find_voice_tools();
    let ffmpeg = ffmpeg.ok_or_else(|| crate::i18n::msg("err.stream.ffmpeg_missing"))?;
    let settings = state.db.get_settings();
    let vt = state
        .friendo_voice
        .fetch_voice_token(&settings.friendo_voice_media_url, &token, &channel_id, Some("screen"))
        .await
        .map_err(err_str)?;
    let req = gs::StreamRequest {
        livekit_url: vt.url,
        token: vt.token,
        hwnd,
        whole_screen,
        channel_id,
        channel_name,
        audio_exe: if audio { audio_exe } else { None },
        ffmpeg,
    };
    let app2 = app.clone();
    let s = state.game_stream.start(&exe, req, move |s| {
        let _ = app2.emit("game-stream-state", &s);
    })?;
    let _ = app.emit("game-stream-state", &s);
    Ok(s)
}

#[tauri::command]
async fn stop_game_stream(app: AppHandle, state: State<'_, AppState>) -> Result<media::game_stream::GameStreamState, String> {
    let gs = state.game_stream.clone();
    let s = tokio::task::spawn_blocking(move || gs.stop()).await.map_err(err_str)?;
    let _ = app.emit("game-stream-state", &s);
    Ok(s)
}

#[tauri::command]
async fn list_guilds(state: State<'_, AppState>) -> Result<Vec<social::friendo_voice::GuildSummary>, String> {
    let settings = state.db.get_settings();
    let token = state
        .friendo_voice
        .load_token(&state.vault)
        .ok_or_else(|| crate::i18n::msg("err.social.voice_sign_in_settings"))?;
    state
        .friendo_voice
        .list_guilds(&settings.friendo_voice_api_url, &token)
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn list_guild_channels(
    state: State<'_, AppState>,
    guild_id: String,
) -> Result<Vec<social::friendo_voice::GuildChannel>, String> {
    let settings = state.db.get_settings();
    let token = state
        .friendo_voice
        .load_token(&state.vault)
        .ok_or_else(|| crate::i18n::msg("err.social.voice_sign_in_settings"))?;
    state
        .friendo_voice
        .list_guild_channels(&settings.friendo_voice_api_url, &token, &guild_id)
        .await
        .map_err(err_str)
}

#[tauri::command]
fn voice_rooms(
    state: State<'_, AppState>,
) -> std::collections::HashMap<String, Vec<social::friendo_voice::VoiceMember>> {
    state.friendo_voice.voice_rooms_snapshot()
}

// Voice state changes are broadcast so the launcher window (which plays the
// room's audio) follows mute/deafen/leave done from the in-game overlay.
#[tauri::command]
fn leave_voice_channel(app: AppHandle, state: State<'_, AppState>) -> VoiceCallState {
    let vc = state.friendo_voice.leave_voice_channel();
    let _ = app.emit("social-voice-state", &vc);
    vc
}

#[tauri::command]
fn toggle_voice_mute(app: AppHandle, state: State<'_, AppState>) -> VoiceCallState {
    let vc = state.friendo_voice.toggle_mute();
    let _ = app.emit("social-voice-state", &vc);
    vc
}

#[tauri::command]
fn toggle_voice_deafen(app: AppHandle, state: State<'_, AppState>) -> VoiceCallState {
    let vc = state.friendo_voice.toggle_deafen();
    let _ = app.emit("social-voice-state", &vc);
    vc
}

#[tauri::command]
fn list_chirpers() -> Vec<chirper::ChirperDef> {
    chirper::catalog()
}

#[tauri::command]
fn trigger_test_notification(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DashNotification, String> {
    let settings = state.db.get_settings();
    let notif = DashNotification {
        id: format!("test-{}", uuid::Uuid::new_v4()),
        kind: "chirper".into(),
        title: crate::i18n::msg_params(
            "toast.testNotifTitleUser",
            serde_json::json!({ "name": settings.profile_display_name }),
        ),
        body: crate::i18n::msg("toast.testNotifBody"),
        source_app: Some("Friendo Voice".into()),
        chirper_id: Some(settings.profile_chirper_id.clone()),
        icon_url: None,
        timestamp: chrono::Utc::now().timestamp_millis(),
        read: false,
    };
    let _ = state
        .notif_hub
        .publish(&state.db, Some(&app), notif.clone(), false, true);
    state.sessions.record_missed_alert();
    Ok(notif)
}

#[tauri::command]
fn list_notifications(state: State<'_, AppState>) -> Result<Vec<DashNotification>, String> {
    state.notif_hub.list(&state.db, 60).map_err(err_str)
}

#[tauri::command]
fn mark_all_notifications_read(state: State<'_, AppState>) -> Result<(), String> {
    state.notif_hub.mark_all_read(&state.db).map_err(err_str)
}

/// Deletes the given notifications, or every read one when `ids` is missing.
#[tauri::command]
fn delete_notifications(state: State<'_, AppState>, ids: Option<Vec<String>>) -> Result<usize, String> {
    state.db.delete_notifications(ids.as_deref()).map_err(err_str)
}

// ============================================================================
// 5. Music, Lyrics, SMTC, Gallery, Captures & RSS
// ============================================================================

#[tauri::command]
async fn scan_music(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<MusicTrack>, String> {
    let cover_cache = state.app_data_dir.join("music_covers");
    let mut folders = Vec::new();
    if let Some(m) = dirs::audio_dir() {
        folders.push(m);
    }
    if let Ok(Some(roots)) = state.db.get_kv::<Vec<LibraryRoot>>("library_roots") {
        for r in roots {
            if r.kind == "music" {
                folders.push(PathBuf::from(r.path));
            }
        }
    }
    // Music folders the user added may be anywhere (another drive).
    for f in &folders {
        let _ = app.asset_protocol_scope().allow_directory(f, true);
    }
    tokio::task::spawn_blocking(move || music::scan_music_folders(&folders, &cover_cache))
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn fetch_lyrics(artist: String, title: String) -> Result<Vec<LyricsLine>, String> {
    music::fetch_synced_lyrics(&title, &artist, None, None)
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn get_smtc_state() -> Result<SmtcMediaState, String> {
    Ok(music::read_smtc_state().await)
}

#[tauri::command]
async fn smtc_command(cmd: String) -> Result<SmtcMediaState, String> {
    let _ = music::send_media_control(&cmd);
    Ok(music::read_smtc_state().await)
}

#[tauri::command]
async fn scan_gallery(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<MediaGalleryItem>, String> {
    // Only the captures folder: screenshots and replays are all copied into it.
    let data_dir = state.app_data_dir.clone();
    let root = capture::friendo_screenshots_root(&state.db.get_settings().screenshots_folder);
    let _ = app.asset_protocol_scope().allow_directory(&root, true);
    tokio::task::spawn_blocking(move || capture::scan_media_gallery_with_root(&data_dir, Some(&root), &[]))
        .await
        .map_err(err_str)
}

#[tauri::command]
async fn gallery_preview(
    state: State<'_, AppState>,
    file_path: String,
) -> Result<media::previews::Preview, String> {
    let root = capture::friendo_screenshots_root(&state.db.get_settings().screenshots_folder);
    let file = capture::checked_capture(&root, std::path::Path::new(&file_path)).map_err(err_str)?;
    let preview = media::previews::preview(state.app_data_dir.clone(), file).await.map_err(err_str)?;
    Ok(preview)
}

/// Windows master volume for the in-game overlay (blocking COM calls off the async pool).
#[tauri::command]
async fn get_system_volume() -> Result<system::volume::SystemVolume, String> {
    tokio::task::spawn_blocking(system::volume::get_volume).await.map_err(err_str)?.map_err(err_str)
}

/// `delta_steps` moves in 5% steps (overlay ← →); `level` sets it directly.
#[tauri::command]
async fn set_system_volume(level: Option<f32>, delta_steps: Option<i32>) -> Result<system::volume::SystemVolume, String> {
    tokio::task::spawn_blocking(move || {
        let target = match (level, delta_steps) {
            (Some(l), _) => l,
            (None, Some(d)) => system::volume::step_level(system::volume::get_volume()?.level, d),
            (None, None) => return system::volume::get_volume(),
        };
        system::volume::set_volume(target)
    })
    .await
    .map_err(err_str)?
    .map_err(err_str)
}

/// The running game's own volume (Windows mixer). `level` 0–1 or `muted`; neither = read.
#[tauri::command]
async fn game_volume(
    state: State<'_, AppState>,
    level: Option<f32>,
    muted: Option<bool>,
) -> Result<Option<system::volume::SystemVolume>, String> {
    let sessions = Arc::clone(&state.sessions);
    tokio::task::spawn_blocking(move || {
        let pids = sessions.active_game_pids();
        match (level, muted) {
            (Some(l), _) => system::volume::set_app_volume(&pids, l),
            (None, Some(m)) => system::volume::set_app_muted(&pids, m),
            (None, None) => system::volume::get_app_volume(&pids),
        }
    })
    .await
    .map_err(err_str)?
    .map_err(err_str)
}

#[tauri::command]
async fn set_system_mute(muted: bool) -> Result<system::volume::SystemVolume, String> {
    tokio::task::spawn_blocking(move || system::volume::set_muted(muted)).await.map_err(err_str)?.map_err(err_str)
}

/// The game a capture belongs to: the one asked for, else the one running.
fn capture_game_title(state: &AppState, game_id: Option<&str>) -> Option<String> {
    if let Some(id) = game_id {
        if let Ok(Some(g)) = state.db.get_game(id) {
            return Some(g.title);
        }
    }
    state.sessions.get_active_session().map(|s| s.game_title)
}

/// Guards against concurrent / rapid double-triggered captures (Guide combos + HUD).
static SCREENSHOT_BUSY: AtomicBool = AtomicBool::new(false);
static REPLAY_BUSY: AtomicBool = AtomicBool::new(false);

struct AtomicFlagGuard(&'static AtomicBool);

impl AtomicFlagGuard {
    fn try_acquire(flag: &'static AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self(flag))
    }
}

impl Drop for AtomicFlagGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct ReplayInFlightGuard;

impl ReplayInFlightGuard {
    fn enter() -> Self {
        system::toast_window::set_replay_in_flight(true);
        Self
    }
}

impl Drop for ReplayInFlightGuard {
    fn drop(&mut self) {
        system::toast_window::set_replay_in_flight(false);
    }
}

fn try_debounce_guide_chord(is_replay: bool) -> bool {
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};
    let cooldown = if is_replay {
        Duration::from_millis(1200)
    } else {
        Duration::from_millis(600)
    };
    static LAST: OnceLock<Mutex<(Option<Instant>, Option<Instant>)>> = OnceLock::new();
    let mu = LAST.get_or_init(|| Mutex::new((None, None)));
    let Ok(mut guard) = mu.lock() else {
        return true;
    };
    let slot = if is_replay { &mut guard.1 } else { &mut guard.0 };
    let now = Instant::now();
    if let Some(prev) = *slot {
        if now.saturating_duration_since(prev) < cooldown {
            return false;
        }
    }
    *slot = Some(now);
    true
}

fn screenshot_save_slots() -> &'static Arc<tokio::sync::Semaphore> {
    use std::sync::OnceLock;
    static SLOTS: OnceLock<Arc<tokio::sync::Semaphore>> = OnceLock::new();
    // Bounded in-flight encode slots (acquired BEFORE grabbing pixels so bursts
    // never retain unbounded 30-60 MB raw HDR frames in RAM).
    SLOTS.get_or_init(|| Arc::new(tokio::sync::Semaphore::new(4)))
}

fn hud_is_visible(app: &AppHandle) -> bool {
    system::hud_focus::is_open()
        || app
            .get_webview_window("overlay")
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false)
}

/// Ensures the DWM has composited at least one frame after the HUD hid so the
/// overlay never leaks into a HUD-triggered screenshot, without relying on a
/// throttled JS `setTimeout` inside a hidden WebView2.
async fn settle_after_hud_hide() {
    const MIN_SETTLE: std::time::Duration = std::time::Duration::from_millis(55);
    if let Some(elapsed) = system::hud_focus::elapsed_since_hidden() {
        if let Some(rem) = MIN_SETTLE.checked_sub(elapsed) {
            tokio::time::sleep(rem).await;
        }
    }
    #[cfg(windows)]
    let _ = tokio::task::spawn_blocking(|| unsafe {
        let _ = windows::Win32::Graphics::Dwm::DwmFlush();
    })
    .await;
}

/// Two-phase screenshot pipeline:
/// 1. Reserves a bounded background-save slot BEFORE touching screen memory, grabs
///    raw pixels into RAM (~15-40 ms via native DXGI or GDI), and immediately shows
///    one instant capture toast ("Tela capturada").
/// 2. Encodes and writes HDR10 AVIF / fast PNG in background, emitting `capture-saved`
///    on success or surfacing an error toast if the disk write fails.
async fn start_fast_screenshot(
    app: AppHandle,
    game_id: Option<String>,
    settle_hud: bool,
) -> Result<tokio::task::JoinHandle<Result<MediaGalleryItem, String>>, String> {
    use std::time::Instant;
    use system::toast_window::{emit_capture_save_error, emit_capture_toast, CaptureToastKind};

    let Some(busy) = AtomicFlagGuard::try_acquire(&SCREENSHOT_BUSY) else {
        return Err(crate::i18n::msg("err.capture.in_progress"));
    };
    let Ok(save_permit) = Arc::clone(screenshot_save_slots()).try_acquire_owned() else {
        let msg = crate::i18n::msg("err.capture.too_many");
        let _ = emit_capture_toast(
            &app,
            CaptureToastKind::Photo,
            None,
            true,
            &crate::i18n::msg("toast.capture.tooManyTitle"),
            &msg,
        );
        return Err(msg);
    };

    let hud_gen = if settle_hud {
        let g = system::hud_focus::state_generation();
        settle_after_hud_hide().await;
        if hud_is_visible(&app) || system::hud_focus::state_generation() != g {
            let msg = crate::i18n::msg("err.capture.hud_reopened");
            let _ = emit_capture_toast(
                &app,
                CaptureToastKind::Photo,
                None,
                true,
                &crate::i18n::msg("toast.capture.canceledTitle"),
                &msg,
            );
            return Err(msg);
        }
        Some(g)
    } else {
        None
    };

    let (root, title) = {
        let state = app.state::<AppState>();
        let root = capture::friendo_screenshots_root(&state.db.get_settings().screenshots_folder);
        (root, capture_game_title(&state, game_id.as_deref()))
    };
    let _ = app.asset_protocol_scope().allow_directory(&root, true);

    let t0 = Instant::now();
    let grab_res = tokio::task::spawn_blocking(move || {
        capture::grab_screenshot_frame(&root, game_id.as_deref(), title.as_deref())
    })
    .await
    .map_err(err_str)
    .and_then(|inner| inner.map_err(err_str));

    // If the HUD reopened while grabbing the screen, discard the frame instead of saving the HUD.
    if let Some(g) = hud_gen {
        if hud_is_visible(&app) || system::hud_focus::state_generation() != g {
            let msg = crate::i18n::msg("err.capture.hud_reopened");
            let _ = emit_capture_toast(
                &app,
                CaptureToastKind::Photo,
                None,
                true,
                &crate::i18n::msg("toast.capture.canceledTitle"),
                &msg,
            );
            return Err(msg);
        }
    }

    let prepared = match grab_res {
        Ok(p) => p,
        Err(e) => {
            let _ = emit_capture_toast(
                &app,
                CaptureToastKind::Photo,
                None,
                true,
                &crate::i18n::msg("toast.capture.notSavedTitle"),
                &e,
            );
            return Err(e);
        }
    };

    let shot_key = prepared.base_stem.clone();
    let label = prepared.label.clone();
    let kind_tag = if prepared.is_hdr() { "HDR" } else { "SDR" };
    system::diag::log(format!(
        "screenshot grab: {}ms ({kind_tag})",
        t0.elapsed().as_millis()
    ));

    // Frame is safely in RAM and save slot is reserved: show one immediate toast
    // without blocking on AVIF/PNG encoding or flashing a second progress toast.
    let _ = emit_capture_toast(
        &app,
        CaptureToastKind::Photo,
        Some(&shot_key),
        false,
        &crate::i18n::msg("toast.capture.savedTitle"),
        &label,
    );
    drop(busy);

    let save_handle = tokio::spawn(async move {
        let _permit = save_permit;
        let t_save = Instant::now();
        let res = tokio::task::spawn_blocking(move || capture::save_prepared_screenshot(prepared))
            .await
            .map_err(err_str)
            .and_then(|inner| inner.map_err(err_str));
        match &res {
            Ok(item) => {
                system::diag::log(format!(
                    "screenshot save: {}ms ({})",
                    t_save.elapsed().as_millis(),
                    item.file_path
                ));
                let _ = app.emit("capture-saved", item);
            }
            Err(e) => {
                system::diag::log(format!("screenshot save falhou: {e}"));
                let _ = emit_capture_save_error(
                    &app,
                    CaptureToastKind::Photo,
                    &shot_key,
                    &crate::i18n::msg("toast.capture.notSavedTitle"),
                    e,
                );
            }
        }
        res
    });

    Ok(save_handle)
}

/// Screenshot into `Friendo Screenshots\<Jogo>`.
#[tauri::command]
async fn capture_screenshot(
    app: AppHandle,
    game_id: Option<String>,
) -> Result<MediaGalleryItem, String> {
    let save_handle = start_fast_screenshot(app, game_id, true).await?;
    save_handle.await.map_err(err_str)?
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct NvidiaReplayResult {
    /// Active video capture provider ("nvidia" | "amd" | "gamebar" | "none").
    provider: media::replay::ReplayProvider,
    /// Human-readable provider label ("NVIDIA App", "AMD Adrenalin", "Xbox Game Bar"...).
    provider_label: String,
    /// The selected provider is running/enabled.
    running: bool,
    /// Instant Replay state after the action, when the provider reports it.
    instant_replay_on: Option<bool>,
    /// Manual recording state after the action, when the provider reports it.
    recording: Option<bool>,
    /// Whether the provider's own capture notifications are enabled, when reported.
    notifications_enabled: Option<bool>,
    /// False when the provider already shows its own capture notification.
    friendo_should_notify: bool,
    /// Whether the provider supports toggling Instant Replay from the HUD.
    supports_toggle: bool,
    /// Whether the provider supports starting/stopping manual recording from the HUD.
    supports_record: bool,
    /// The saved clip, copied into Friendo Screenshots (save only; None if it did not show up).
    item: Option<MediaGalleryItem>,
    /// Why nothing happened (Instant Replay off, hotkey disabled, no provider...).
    message: Option<String>,
}

/// Single notification path for Instant Replay saves and manual recordings (Guide + Up
/// and HUD buttons). When the active provider's native notifications are active, stays
/// silent on success so only one toast appears; always shows a single Friendo toast on
/// errors or when native notifications are disabled.
fn notify_replay_outcome(app: &AppHandle, action: &str, res: &Result<NvidiaReplayResult, String>) {
    use system::toast_window::{emit_capture_toast, CaptureToastKind};
    let is_record = action == "record";
    let err_title = if is_record {
        crate::i18n::msg("toast.replay.recordNotStarted")
    } else {
        crate::i18n::msg("toast.replay.notSaved")
    };
    match res {
        Ok(r) if !r.running => {
            let fallback = crate::i18n::msg("err.replay.no_recorder");
            let body = r.message.as_deref().unwrap_or(&fallback);
            let _ = emit_capture_toast(
                app,
                CaptureToastKind::Clip,
                None,
                true,
                &crate::i18n::msg("toast.replay.recorderNotFound"),
                body,
            );
        }
        Ok(r) => match (&r.message, &r.item) {
            (Some(msg), _) => {
                let _ = emit_capture_toast(app, CaptureToastKind::Clip, None, true, &err_title, msg);
            }
            (None, _) if is_record && r.friendo_should_notify => {
                let title = match r.recording {
                    Some(true) => crate::i18n::msg("toast.replay.recordingStarted"),
                    Some(false) => crate::i18n::msg("toast.replay.recordingStopped"),
                    None => crate::i18n::msg("toast.replay.recordingToggled"),
                };
                let _ = emit_capture_toast(
                    app,
                    CaptureToastKind::Clip,
                    None,
                    false,
                    &title,
                    &r.provider_label,
                );
            }
            (None, Some(item)) if r.friendo_should_notify => {
                let _ = emit_capture_toast(
                    app,
                    CaptureToastKind::Clip,
                    Some(&item.id),
                    false,
                    &crate::i18n::msg("toast.replay.clipSaved"),
                    &item.folder_label,
                );
            }
            (None, None) if !is_record && r.provider == media::replay::ReplayProvider::Amd => {
                let _ = emit_capture_toast(
                    app,
                    CaptureToastKind::Clip,
                    None,
                    true,
                    &crate::i18n::msg("toast.replay.amdNoClipTitle"),
                    &crate::i18n::msg("toast.replay.amdNoClipBody"),
                );
            }
            (None, None) if !is_record && r.friendo_should_notify => {
                let title = crate::i18n::msg_params(
                    "toast.replay.requestedTitle",
                    serde_json::json!({ "provider": r.provider_label }),
                );
                let _ = emit_capture_toast(
                    app,
                    CaptureToastKind::Clip,
                    None,
                    false,
                    &title,
                    &crate::i18n::msg("toast.replay.requestedBody"),
                );
            }
            (None, _) => {}
        },
        Err(e) => {
            let _ = emit_capture_toast(app, CaptureToastKind::Clip, None, true, &err_title, e);
        }
    }
}

/// HUD: universal Instant Replay & recording (`action` = "save", "toggle", or "record").
/// Routes automatically to NVIDIA App (MCP/hotkeys), AMD Adrenalin (ReLive), or Xbox Game Bar.
#[tauri::command]
async fn nvidia_replay(app: AppHandle, action: String, game_id: Option<String>) -> Result<NvidiaReplayResult, String> {
    let is_save = action == "save";
    let is_record = action == "record";
    let _busy = if is_save {
        match AtomicFlagGuard::try_acquire(&REPLAY_BUSY) {
            Some(g) => Some(g),
            None => return Err(crate::i18n::msg("err.replay.in_progress")),
        }
    } else {
        None
    };
    let res = run_nvidia_replay(&app, &action, game_id).await;
    if is_save || is_record {
        notify_replay_outcome(&app, &action, &res);
    }
    res
}

/// The HUD buttons and the Guide + Up combo.
async fn run_nvidia_replay(app: &AppHandle, action: &str, game_id: Option<String>) -> Result<NvidiaReplayResult, String> {
    use media::{nvidia, replay};
    let state = app.state::<AppState>();
    let act = nvidia::ReplayAction::parse(action).ok_or_else(|| {
        crate::i18n::msg_params("err.replay.unknown_action", serde_json::json!({ "action": action }))
    })?;
    let root = capture::friendo_screenshots_root(&state.db.get_settings().screenshots_folder);
    let _ = app.asset_protocol_scope().allow_directory(&root, true);
    let title = capture_game_title(&state, game_id.as_deref());

    let _in_flight = if act == nvidia::ReplayAction::Save {
        Some(ReplayInFlightGuard::enter())
    } else {
        None
    };
    // Ensure the HUD overlay is hidden and foreground focus has returned to the game
    // before sending keyboard shortcuts (Xbox Game Bar acts on the foreground window,
    // and Ctrl+Shift+R would otherwise hit an open WebView2).
    if matches!(act, nvidia::ReplayAction::Save | nvidia::ReplayAction::Record) {
        if let Some(ov) = app.get_webview_window("overlay") {
            if ov.is_visible().unwrap_or(false) {
                system::hud_focus::before_hide();
                let _ = ov.hide();
                let _ = app.emit("overlay-toggled", false);
                tokio::time::sleep(std::time::Duration::from_millis(160)).await;
            }
        }
    }
    let since = std::time::SystemTime::now();
    let outcome = replay::dispatch_action(act).await.map_err(err_str)?;
    let st = outcome.status;

    if !outcome.dispatched || act != nvidia::ReplayAction::Save {
        return Ok(NvidiaReplayResult {
            provider: st.provider,
            provider_label: st.provider_label,
            running: st.running,
            instant_replay_on: outcome.instant_replay_on,
            recording: outcome.recording,
            notifications_enabled: st.notifications_enabled,
            friendo_should_notify: outcome.friendo_should_notify,
            supports_toggle: st.supports_toggle,
            supports_record: st.supports_record,
            item: None,
            message: outcome.message,
        });
    }

    // The clip watcher copies the new clip into the captures folder (game subfolder);
    // wait for it so the HUD can say where it went.
    let _ = (&root, &title, &game_id);
    let mut item = None;
    for _ in 0..50 {
        if let Some(found) = media::clip_watcher::imported_since(since) {
            item = Some(found);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    Ok(NvidiaReplayResult {
        provider: st.provider,
        provider_label: st.provider_label,
        running: st.running,
        instant_replay_on: outcome.instant_replay_on,
        recording: outcome.recording,
        notifications_enabled: st.notifications_enabled,
        friendo_should_notify: outcome.friendo_should_notify,
        supports_toggle: st.supports_toggle,
        supports_record: st.supports_record,
        item,
        message: outcome.message,
    })
}

/// Guide + Up (instant replay) and Guide + Down (screenshot), from the controller
/// anywhere: over a game, in the launcher or on the desktop.
async fn run_guide_capture(app: AppHandle, what: String) {
    let is_replay = what == "replay";
    if !try_debounce_guide_chord(is_replay) {
        return;
    }
    let game_id = app.state::<AppState>().sessions.get_active_session().map(|s| s.game_id);
    if is_replay {
        let Some(_busy) = AtomicFlagGuard::try_acquire(&REPLAY_BUSY) else {
            return;
        };
        let res = run_nvidia_replay(&app, "save", game_id).await;
        notify_replay_outcome(&app, "save", &res);
        return;
    }
    let _ = start_fast_screenshot(app, game_id, false).await;
}

#[tauri::command]
async fn nvidia_replay_available() -> media::replay::ReplayStatus {
    media::replay::status().await
}

#[tauri::command]
async fn save_instant_replay(
    state: State<'_, AppState>,
    seconds: u32,
    game_id: Option<String>,
) -> Result<MediaGalleryItem, String> {
    capture::save_instant_replay(&state.app_data_dir, seconds, game_id.as_deref())
        .await
        .map_err(err_str)
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
async fn edit_photo_copy(
    state: State<'_, AppState>,
    file_path: String,
    crop_x: Option<u32>,
    crop_y: Option<u32>,
    crop_width: Option<u32>,
    crop_height: Option<u32>,
    brightness: i32,
    contrast: f32,
) -> Result<MediaGalleryItem, String> {
    let out_dir = state.app_data_dir.join("captures").join("edited");
    let params = PhotoEditParams {
        crop_x,
        crop_y,
        crop_width,
        crop_height,
        brightness,
        contrast,
    };
    tokio::task::spawn_blocking(move || {
        capture::edit_photo_copy(std::path::Path::new(&file_path), &out_dir, &params)
    })
    .await
    .map_err(err_str)?
    .map_err(err_str)
}

#[tauri::command]
fn list_rss_feeds(state: State<'_, AppState>) -> Vec<RssFeed> {
    state
        .db
        .get_kv::<Vec<RssFeed>>("rss_feeds")
        .ok()
        .flatten()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(links_rss::default_rss_feeds)
}

#[tauri::command]
fn save_rss_feeds(state: State<'_, AppState>, feeds: Vec<RssFeed>) -> Result<Vec<RssFeed>, String> {
    state.db.set_kv("rss_feeds", &feeds).map_err(err_str)?;
    Ok(feeds)
}

#[tauri::command]
async fn fetch_rss_articles(state: State<'_, AppState>) -> Result<Vec<RssArticle>, String> {
    let feeds = state
        .db
        .get_kv::<Vec<RssFeed>>("rss_feeds")
        .ok()
        .flatten()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(links_rss::default_rss_feeds);
    Ok(links_rss::fetch_all_rss_feeds(&feeds).await)
}

// ============================================================================
// 6. Friendo Play Netplay
// ============================================================================

fn resolve_netplay_emulator_id(db: &Database, game: &GameRecord) -> Option<String> {
    if let Some(id) = game.emulator_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(id.to_string());
    }
    if game.provider != GameProviderId::Emulator {
        return None;
    }
    let (emulators, refreshed) = providers::emulators::usable_emulators(
        db.get_kv::<Vec<EmulatorProfile>>("detected_emulators").ok().flatten(),
    );
    if refreshed {
        let _ = db.set_kv("detected_emulators", &emulators);
    }
    providers::emulators::pick_best_emulator(&game.platform_id, &emulators)
        .filter(|e| providers::emulators::is_usable_emulator(e))
        .map(|e| e.id.clone())
}

#[tauri::command]
async fn create_netplay_room(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<NetplayRoom, String> {
    let settings = state.db.get_settings();
    let game = state
        .db
        .get_game(&game_id)
        .map_err(err_str)?
        .ok_or_else(|| crate::i18n::msg("err.saves.game_not_found"))?;
    let db_for_emu = state.db.clone();
    let game_for_emu = game.clone();
    let emu_id = tokio::task::spawn_blocking(move || resolve_netplay_emulator_id(&db_for_emu, &game_for_emu))
        .await
        .map_err(err_str)?
        .ok_or_else(|| crate::i18n::msg("err.netplay.emulator_only"))?;
    let room = netplay::create_room(
        &settings.profile_display_name,
        &game_id,
        &game.title,
        &emu_id,
        game.rom_hash_ra.clone(),
    )
    .await
    .map_err(err_str)?;
    if let Ok(mut guard) = state.active_netplay_room.lock() {
        *guard = Some(room.clone());
    }
    Ok(room)
}

/// Joins from an invite (`ABCD-1234@100.64.0.7:55435`). The host address comes
/// from the invite itself; a bare code cannot be reached, so it is refused.
#[tauri::command]
async fn join_netplay_room(
    state: State<'_, AppState>,
    room_code: String,
    game_id: String,
) -> Result<NetplayRoom, String> {
    let (code, host) = netplay::parse_invite_code(&room_code).map_err(err_str)?;
    let (host_ip, port) = host.ok_or_else(|| crate::i18n::msg("err.netplay.invite_needs_host"))?;
    let settings = state.db.get_settings();
    let game = state
        .db
        .get_game(&game_id)
        .map_err(err_str)?
        .ok_or_else(|| crate::i18n::msg("err.saves.game_not_found"))?;
    let ts = netplay::detect_tailscale_status().await;
    let my_ip = match (ts.running, ts.self_ip) {
        (true, Some(ip)) => ip,
        _ => return Err(crate::i18n::msg("err.netplay.tailscale_join_required")),
    };
    let db_for_emu = state.db.clone();
    let game_for_emu = game.clone();
    let resolved_emu_id = tokio::task::spawn_blocking(move || resolve_netplay_emulator_id(&db_for_emu, &game_for_emu))
        .await
        .map_err(err_str)?
        .unwrap_or_default();
    let room = NetplayRoom {
        room_code: code,
        host_name: "Host".into(),
        game_id: game_id.clone(),
        game_title: game.title.clone(),
        emulator_id: resolved_emu_id,
        emulator_version: "auto".into(),
        rom_hash: game.rom_hash_ra.clone(),
        transport: "tailscale".into(),
        host_virtual_ip: host_ip,
        port,
        peers: vec![NetplayPeer {
            name: settings.profile_display_name,
            virtual_ip: my_ip,
            hash_match: "unknown".into(),
            ping_ms: None,
        }],
        status: "joined".into(),
        created_at: chrono::Utc::now().timestamp_millis(),
    };
    if let Ok(mut guard) = state.active_netplay_room.lock() {
        *guard = Some(room.clone());
    }
    Ok(room)
}

/// Code to paste in the chat invite (room + host address).
#[tauri::command]
fn netplay_invite_code(state: State<'_, AppState>) -> Option<String> {
    state
        .active_netplay_room
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(netplay::invite_code))
}

/// Starts the room's game with the emulator's netplay arguments (host or client),
/// as a normal session (standby, overlay and recap work the same).
#[tauri::command]
async fn launch_netplay_game(app: AppHandle, state: State<'_, AppState>) -> Result<ActiveGameSession, String> {
    let room = state
        .active_netplay_room
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .ok_or_else(|| crate::i18n::msg("err.netplay.no_active_room"))?;
    let game = state
        .db
        .get_game(&room.game_id)
        .map_err(err_str)?
        .ok_or_else(|| crate::i18n::msg("err.netplay.game_not_in_library"))?;
    let is_host = room.status != "joined";
    let launch = netplay::build_netplay_launch_args(
        &room.emulator_id,
        "{rom}",
        is_host,
        &room.host_virtual_ip,
        room.port,
        &room.room_code,
        Some("{core}"),
        None,
    );
    // An emulator without netplay options opens normally (its own arguments).
    let args_for_this_run = if launch.args.len() <= 1 {
        None
    } else {
        let quoted: Vec<String> = launch
            .args
            .iter()
            .map(|a| if a.contains(' ') || a.contains('{') { format!("\"{a}\"") } else { a.clone() })
            .collect();
        Some(quoted.join(" "))
    };
    let settings = state.db.get_settings();
    let presence_mode = settings.presence_mode.clone();
    let title = game.title.clone();
    // Only mark a game as running after the emulator actually launches so a failed
    // netplay launch never leaves game_running_flag stuck true and blocks XInput.
    let session = state
        .sessions
        .launch_game_with_args(Some(app), state.db.clone(), state.vault.clone(), game, settings, None, args_for_this_run, true)
        .await
        .map_err(err_str)?;
    state.game_running_flag.store(true, Ordering::Relaxed);
    state
        .friendo_voice
        .update_presence(&presence_mode, Some(&title), 0);
    Ok(session)
}

#[tauri::command]
fn get_netplay_room(state: State<'_, AppState>) -> Option<NetplayRoom> {
    state
        .active_netplay_room
        .lock()
        .ok()
        .and_then(|g| g.clone())
}

#[tauri::command]
fn leave_netplay_room(state: State<'_, AppState>) {
    if let Ok(mut guard) = state.active_netplay_room.lock() {
        *guard = None;
    }
}

#[tauri::command]
async fn detect_tailscale() -> Result<TailscaleUiStatus, String> {
    let ts = netplay::detect_tailscale_status().await;
    Ok(TailscaleUiStatus {
        installed: ts.installed,
        connected: ts.running,
        self_ip: ts.self_ip,
        tailnet_name: ts.self_name,
        peers: ts.peers,
    })
}

// ============================================================================
// 7. Settings, Secrets Vault, Themes, Modo Gamer, Game Bar, Backup & Updater
// ============================================================================

/// Accepts "Alt+Shift+G", "ctrl + alt + o", "F10"…; refuses a lone letter, which
/// would stop that key from working in every game.
fn parse_overlay_shortcut(raw: &str) -> Result<tauri_plugin_global_shortcut::Shortcut, String> {
    let norm: String = raw.split('+').map(|p| p.trim()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("+");
    let sc = norm
        .parse::<tauri_plugin_global_shortcut::Shortcut>()
        .map_err(|_| {
            crate::i18n::msg_params("err.system.shortcut_invalid", serde_json::json!({ "raw": raw }))
        })?;
    let upper = norm.to_ascii_uppercase();
    let parts: Vec<&str> = upper.split('+').collect();
    let key = parts.last().copied().unwrap_or("");
    let is_fkey = key.starts_with('F') && key[1..].parse::<u8>().map(|n| (1..=24).contains(&n)).unwrap_or(false);
    // Shift+letter is just a capital letter while typing in a game: it needs Ctrl or Alt.
    let strong_modifier = parts[..parts.len().saturating_sub(1)]
        .iter()
        .any(|m| matches!(*m, "CTRL" | "CONTROL" | "ALT" | "OPTION" | "SUPER" | "CMD" | "COMMAND" | "COMMANDORCONTROL" | "CMDORCTRL"));
    if !strong_modifier && !is_fkey {
        return Err(crate::i18n::msg("err.system.shortcut_modifier"));
    }
    Ok(sc)
}

/// Settings that act outside the database: the overlay shortcut and Modo Gamer.
/// Runs at startup and after every save.
fn apply_runtime_settings(app: &AppHandle, settings: &ShellSettings) {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
    let state = app.state::<AppState>();
    state
        .sessions
        .modo_gamer
        .configure_with_exclusions(
            settings.modo_gamer_auto_boost,
            settings.modo_gamer_wsl_shutdown,
            settings.modo_gamer_excluded_processes.clone(),
        );
    if let Ok(guard) = state.gamepad_service.lock() {
        if let Some(svc) = guard.as_ref() {
            svc.set_chord_map(input::guide_chord::ChordMap::from_settings(
                &settings.guide_chord_remap,
            ));
        }
    }
    i18n::update_tray_menu(app, i18n::resolve_locale(&settings.language));
    if is_qa_isolated() {
        return;
    }

    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    if !settings.quick_overlay_enabled {
        return;
    }
    let shortcut = match parse_overlay_shortcut(&settings.quick_overlay_shortcut) {
        Ok(sc) => sc,
        Err(e) => {
            eprintln!("overlay shortcut ignored: {e}");
            return;
        }
    };
    let h2 = app.clone();
    let res = gs.on_shortcut(shortcut, move |_app, _sc, ev| {
        if ev.state() != ShortcutState::Pressed {
            return;
        }
        let state = h2.state::<AppState>();
        if let Ok(guard) = state.gamepad_service.lock() {
            if let Some(svc) = guard.as_ref() {
                let _ = svc.toggle_overlay(&h2);
                return;
            }
        }
        if let Some(ov) = h2.get_webview_window("overlay") {
            if ov.is_visible().unwrap_or(false) {
                crate::system::hud_focus::before_hide();
                let _ = ov.hide();
                let _ = h2.emit("overlay-toggled", false);
            } else {
                input::gamepad::fit_overlay_to_screen(&h2);
                let _ = ov.show();
                let _ = ov.set_focus();
                let _ = h2.emit("overlay-toggled", true);
            }
        }
    });
    if let Err(e) = res {
        eprintln!("overlay shortcut not registered (another app may own it): {e}");
    }
}

#[tauri::command]
fn get_system_locale() -> String {
    i18n::detect_os_locale()
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> ShellSettings {
    state.db.get_settings()
}

#[tauri::command]
fn save_settings(app: AppHandle, state: State<'_, AppState>, settings: ShellSettings) -> Result<ShellSettings, String> {
    let before = state.db.get_settings();
    // A typo in the shortcut must not be saved: it would leave the overlay with no key.
    if settings.quick_overlay_shortcut != before.quick_overlay_shortcut {
        parse_overlay_shortcut(&settings.quick_overlay_shortcut)?;
    }
    state.db.save_settings(&settings).map_err(err_str)?;
    if (settings.shared_metadata_proxy_enabled && !before.shared_metadata_proxy_enabled)
        || (settings.shared_metadata_proxy_url != before.shared_metadata_proxy_url)
    {
        let mut gen = state.art_fill_tried_lock.lock().unwrap_or_else(|e| e.into_inner());
        *gen = gen.wrapping_add(1);
        let empty: HashMap<String, i64> = HashMap::new();
        let _ = state.db.set_kv("art_fill_tried_v3", &empty);
    }
    apply_runtime_settings(&app, &settings);
    let _ = app.emit("settings-changed", &settings);
    if !is_qa_isolated() {
        state.discord_rpc.set_enabled(settings.discord_rpc_enabled);
        if settings.discord_rpc_enabled && state.sessions.get_active_session().is_none() {
            state.discord_rpc.set_browsing(&settings.profile_custom_status);
        }
    }
    Ok(settings)
}

#[tauri::command]
fn set_secret(state: State<'_, AppState>, key: String, value: String) -> Result<Vec<String>, String> {
    state.vault.set_secret(&key, &value).map_err(err_str)?;
    if matches!(
        key.as_str(),
        "steamgriddb_key" | "igdb_client_id" | "igdb_client_secret" | "igdb_access_token"
    ) && !value.trim().is_empty()
    {
        let mut gen = state.art_fill_tried_lock.lock().unwrap_or_else(|e| e.into_inner());
        *gen = gen.wrapping_add(1);
        let empty: HashMap<String, i64> = HashMap::new();
        let _ = state.db.set_kv("art_fill_tried_v3", &empty);
    }
    Ok(state.vault.list_keys())
}

#[tauri::command]
fn read_clipboard_text() -> Option<String> {
    system::clipboard::read_text()
}

/// Folders the user added (ROMs, music, photos, videos). The auto-detected ROM
/// folders are listed too, marked with an `auto:` id, so the settings screen
/// shows everything the scan will read.
#[tauri::command]
fn list_library_roots(state: State<'_, AppState>) -> Vec<LibraryRoot> {
    let mut roots = state
        .db
        .get_kv::<Vec<LibraryRoot>>("library_roots")
        .ok()
        .flatten()
        .unwrap_or_default();
    let known: std::collections::HashSet<String> = roots.iter().map(|r| r.path.to_lowercase()).collect();
    let games = LibraryRoot {
        id: "auto:games".into(),
        path: providers::loose::ROOT.into(),
        kind: "games".into(),
        label: "Games".into(),
        forced_platform_id: None,
        recursive: true,
    };
    let games = std::path::Path::new(providers::loose::ROOT).is_dir().then_some(games);
    for auto in games.into_iter().chain(providers::emulators::default_rom_roots()) {
        if !known.contains(&auto.path.to_lowercase()) {
            roots.push(auto);
        }
    }
    roots
}

#[tauri::command]
fn save_library_roots(state: State<'_, AppState>, roots: Vec<LibraryRoot>) -> Result<Vec<LibraryRoot>, String> {
    // Auto-detected folders are not stored: they are found again on every scan.
    let user: Vec<LibraryRoot> = roots.into_iter().filter(|r| !r.id.starts_with("auto:")).collect();
    let before: std::collections::HashSet<String> = list_library_roots(state.clone()).into_iter().map(|r| r.id).collect();
    for new in user.iter().filter(|r| r.kind == "games" && !before.contains(&r.id)) {
        providers::loose::check_folder(std::path::Path::new(&new.path))?;
    }
    state.db.set_kv("library_roots", &user).map_err(err_str)?;
    Ok(list_library_roots(state))
}

#[tauri::command]
fn list_secret_keys(state: State<'_, AppState>) -> Vec<String> {
    state.vault.list_keys()
}

#[tauri::command]
fn list_custom_themes(state: State<'_, AppState>) -> Vec<ThemePreset> {
    system::themes::list_all_themes(&state.app_data_dir)
        .into_iter()
        // Imported .zip themes are stored as "imported" (the old filter only
        // kept "custom", so an imported theme never showed up).
        .filter(|t| t.category == "imported" || t.category == "custom")
        .collect()
}

#[tauri::command]
fn import_theme_zip(state: State<'_, AppState>, zip_path: String) -> Result<ThemePreset, String> {
    system::themes::import_theme_zip(std::path::Path::new(&zip_path), &state.app_data_dir)
        .map_err(err_str)
}

#[tauri::command]
fn get_modo_gamer_status(state: State<'_, AppState>) -> ModoGamerStatus {
    state.sessions.modo_gamer.status()
}

#[tauri::command]
async fn preview_modo_gamer(state: State<'_, AppState>) -> Result<ModoGamerPreview, String> {
    let mg = state.sessions.modo_gamer.clone();
    tokio::task::spawn_blocking(move || mg.preview())
        .await
        .map_err(err_str)
}

#[tauri::command]
fn configure_modo_gamer(
    state: State<'_, AppState>,
    enabled: bool,
    wsl_shutdown_enabled: bool,
    excluded_processes: Vec<String>,
) -> Result<ModoGamerStatus, String> {
    let mut settings = state.db.get_settings();
    settings.modo_gamer_auto_boost = enabled;
    settings.modo_gamer_wsl_shutdown = wsl_shutdown_enabled;
    settings.modo_gamer_excluded_processes = excluded_processes.clone();
    state.db.save_settings(&settings).map_err(err_str)?;
    Ok(state.sessions.modo_gamer.configure_with_exclusions(
        enabled,
        wsl_shutdown_enabled,
        excluded_processes,
    ))
}

#[tauri::command]
async fn activate_modo_gamer_with_selection(
    state: State<'_, AppState>,
    selected_processes: Vec<String>,
) -> Result<ModoGamerStatus, String> {
    let mg = state.sessions.modo_gamer.clone();
    tokio::task::spawn_blocking(move || mg.activate_selected(&selected_processes))
        .await
        .map_err(err_str)
}

#[tauri::command]
fn toggle_modo_gamer_boost(state: State<'_, AppState>, activate: bool) -> ModoGamerStatus {
    if activate {
        state.sessions.modo_gamer.activate()
    } else {
        state.sessions.modo_gamer.restore()
    }
}

#[tauri::command]
fn check_game_bar_conflicts() -> GameBarConflictStatus {
    input::gamebar_helper::check_gamebar_conflicts()
}

#[tauri::command]
fn set_game_bar_hijack_disabled(disabled: bool) -> Result<GameBarConflictStatus, String> {
    input::gamebar_helper::set_gamebar_guide_hijack(!disabled).map_err(err_str)
}

#[tauri::command]
async fn export_backup_zip(
    state: State<'_, AppState>,
    out_path: String,
) -> Result<BackupExportPayload, String> {
    let dir = state.app_data_dir.clone();
    let db = state.db.clone();
    let summary = tokio::task::spawn_blocking(move || -> anyhow::Result<system::backup::BackupSummary> {
        let dest = if out_path.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(out_path))
        };
        // Consistent copy first: the live file may lack what is still in the WAL.
        let snap = std::env::temp_dir().join(format!("friendo_backup_{}.db", std::process::id()));
        db.snapshot_to(&snap)?;
        let res = system::backup::export_backup_zip(&dir, dest.as_deref(), Some(&snap));
        let _ = std::fs::remove_file(&snap);
        res
    })
    .await
    .map_err(err_str)?
    .map_err(err_str)?;
    Ok(BackupExportPayload {
        path: summary.zip_path,
        size_bytes: summary.total_bytes,
    })
}

#[tauri::command]
async fn restore_backup_zip(
    app: AppHandle,
    state: State<'_, AppState>,
    zip_path: String,
) -> Result<BackupRestorePayload, String> {
    let dir = state.app_data_dir.clone();
    let summary = tokio::task::spawn_blocking(move || {
        system::backup::restore_backup_zip(std::path::Path::new(&zip_path), &dir)
    })
    .await
    .map_err(err_str)?
    .map_err(err_str)?;
    // The database is swapped in on the next start: restart shortly after the
    // UI has shown the result.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1800));
        system::single_instance::release();
        app.restart();
    });
    Ok(BackupRestorePayload {
        restored: true,
        message: format!(
            "Backup restaurado ({} arquivos, {:.1} MB). Reiniciando…",
            summary.files_count,
            summary.total_bytes as f64 / (1024.0 * 1024.0)
        ),
    })
}

#[tauri::command]
async fn check_for_updates() -> Result<UpdateCheckUiPayload, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    match system::updater::check_github_release(system::updater::DEFAULT_GITHUB_REPO, &current).await {
        Ok(res) => Ok(UpdateCheckUiPayload {
            current_version: res.current_version,
            latest_version: res.latest_version,
            update_available: res.update_available,
            release_url: res.download_url,
            notes: res.release_notes,
        }),
        Err(_) => Ok(UpdateCheckUiPayload {
            current_version: current.clone(),
            latest_version: current.clone(),
            update_available: false,
            release_url: None,
            notes: Some(crate::i18n::msg_params(
                "err.system.update_current_version",
                serde_json::json!({ "version": current }),
            )),
        }),
    }
}

/// Async: ShellExecute may wait on the target app, and must not freeze the UI.
#[tauri::command]
async fn open_external_url(url: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || system::open::open_target(&url))
        .await
        .map_err(err_str)?
        .map_err(err_str)
}

/// Policy for `WindowEvent::CloseRequested`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CloseWindowPolicy {
    /// Hide `"main"` to the system tray (only when the tray icon was built).
    HideMain,
    /// Hide `"overlay"` so the in-game Guide button can always reopen it.
    HideOverlay,
    /// Exit the whole app when `"main"` closes without an active tray icon so
    /// hidden helper windows (`overlay`/`toast`) cannot leave a zombie process.
    ExitApp,
    /// Let Tauri close auxiliary windows normally.
    Default,
}

pub(crate) fn close_window_policy(label: &str, tray_ready: bool) -> CloseWindowPolicy {
    match label {
        "overlay" => CloseWindowPolicy::HideOverlay,
        "main" if tray_ready => CloseWindowPolicy::HideMain,
        "main" => CloseWindowPolicy::ExitApp,
        _ => CloseWindowPolicy::Default,
    }
}

/// Hides the main launcher window to the system tray and notifies the frontend
/// so ambient BGM and HDR surfaces pause cleanly.
pub(crate) fn hide_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
        let _ = app.emit("main-window-hidden", true);
    }
}

/// Restores and focuses `"main"` from the system tray, Guide button, game exit,
/// or initial startup without breaking borderless fullscreen or WebView2 focus.
pub(crate) fn restore_main_window(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(w) = handle.get_webview_window("main") else {
            system::diag::log("restore_main_window: main window missing");
            return;
        };
        let was_minimized = w.is_minimized().unwrap_or(false);
        if was_minimized {
            let _ = w.unminimize();
        }
        let _ = w.show();
        if was_minimized && handle.state::<AppState>().db.get_settings().start_fullscreen {
            let _ = w.set_decorations(false);
            let _ = w.set_fullscreen(true);
        }
        #[cfg(windows)]
        if let Ok(raw) = w.hwnd() {
            system::hud_focus::bring_to_front(raw.0 as isize);
        }
        let _ = w.set_focus();
        system::webview_permissions::focus_webview(&w);
        let _ = handle.emit("main-window-restored", true);
    });
}

/// Moves Win32 & WebView2 focus into `"main"` after frontend hydration so
/// controller and keyboard inputs work immediately without a mouse click.
#[tauri::command]
fn focus_main_window(app: AppHandle, state: State<'_, AppState>, force: Option<bool>) {
    if state.game_running_flag.load(Ordering::Relaxed) {
        return;
    }
    let force_front = force.unwrap_or(false);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(w) = handle.get_webview_window("main") else {
            return;
        };
        if !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false) {
            return;
        }
        #[cfg(windows)]
        let is_foreground = w.is_focused().unwrap_or(false)
            || w.hwnd()
                .ok()
                .is_some_and(|raw| system::hud_focus::is_window_or_descendant_foreground(raw.0 as isize));
        #[cfg(not(windows))]
        let is_foreground = w.is_focused().unwrap_or(false);

        if !force_front && !is_foreground {
            return;
        }
        #[cfg(windows)]
        if force_front {
            if let Ok(raw) = w.hwnd() {
                system::hud_focus::bring_to_front(raw.0 as isize);
            }
        }
        let _ = w.set_focus();
        system::webview_permissions::focus_webview(&w);
    });
}

#[tauri::command]
fn app_power_action(app: AppHandle, action: String) -> Result<(), String> {
    match action.as_str() {
        "minimize" | "minimize_tray" => {
            if app.state::<AppState>().tray_ready.load(Ordering::Relaxed) {
                hide_main_window(&app);
            } else if let Some(w) = app.get_webview_window("main") {
                let _ = w.minimize();
            }
        }
        "restart" => {
            system::single_instance::release();
            app.restart();
        }
        "close" | "quit" => {
            app.exit(0);
        }
        "sleep" => {
            #[cfg(windows)]
            {
                let _ = std::process::Command::new("rundll32.exe")
                    .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                    .spawn();
            }
        }
        "shutdown" => {
            #[cfg(windows)]
            {
                let _ = std::process::Command::new("shutdown")
                    .args(["/s", "/t", "5"])
                    .spawn();
            }
        }
        // Restart the PC (the old "restart" only restarts the launcher).
        "reboot" => {
            #[cfg(windows)]
            {
                let _ = std::process::Command::new("shutdown")
                    .args(["/r", "/t", "5"])
                    .spawn();
            }
        }
        _ => return Err(crate::i18n::msg("err.system.power_unknown")),
    }
    Ok(())
}

// ============================================================================
// Tauri Application Bootstrap
// ============================================================================

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(debug_assertions)]
    if let QaProfileResolution::Invalid(reason) = qa_profile_state() {
        eprintln!("Refusing to start with invalid isolated QA profile: {reason}");
        return;
    }
    let qa_isolated = is_qa_isolated();
    let lock_ok = if qa_isolated {
        system::single_instance::install_with_suffix(Some("qa"))
    } else {
        system::single_instance::install()
    };
    if !lock_ok {
        return;
    }
    let data_dir = app_data_dir();
    let db = Arc::new(Database::open(&data_dir).expect("failed to open Friendo Launcher SQLite DB"));
    let vault = Arc::new(SecretVault::new(data_dir.clone()));
    let sessions = Arc::new(SessionManager::new());
    let friendo_voice = Arc::new(
        FriendoVoiceManager::new().expect("failed to initialize Friendo Voice client"),
    );
    let discord_rpc = Arc::new(DiscordRpcManager::default_client());
    let notif_hub = Arc::new(NotificationHub::new());
    let game_running_flag = Arc::new(AtomicBool::new(false));

    let settings = db.get_settings();
    if !qa_isolated && settings.discord_rpc_enabled {
        discord_rpc.set_enabled(true);
        discord_rpc.set_browsing(&settings.profile_custom_status);
    }

    let downloads = download_commands::Downloads::new(db.clone(), &data_dir).expect("failed to start the download manager");
    let saves = Arc::new(save_commands::Saves::new(db.clone(), vault.clone(), sessions.clone(), &data_dir).expect("failed to start the save backups"));
    let steam_watcher = Arc::new(providers::steam_install::SteamDownloadWatcher::new());
    let recomps = Arc::new(recomp::RecompManager::new(db.clone(), data_dir.clone()).expect("failed to start the recomp manager"));
    let app_state = AppState {
        app_data_dir: data_dir,
        db: db.clone(),
        vault: vault.clone(),
        sessions,
        friendo_voice: friendo_voice.clone(),
        player_library: Default::default(),
        discord_rpc,
        notif_hub: notif_hub.clone(),
        game_running_flag: game_running_flag.clone(),
        tray_ready: Arc::new(AtomicBool::new(false)),
        art_fill_tried_lock: Arc::new(Mutex::new(0)),
        game_stream: Arc::new(media::game_stream::GameStreamManager::default()),
        gamepad_service: Mutex::new(None),
        active_netplay_room: Mutex::new(None),
        downloads,
        saves,
        steam_watcher,
        recomps,
    };

    tauri::Builder::default()
        .manage(app_state)
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(move |app| {
            // An emulator a crashed launcher left paused behind the HUD runs again.
            if !qa_isolated {
                system::hud_focus::recover();
            }
            // Notifications over a running game (the HUD window takes focus; this one does not).
            if let Err(e) = system::toast_window::create(app.handle()) {
                eprintln!("toast window not created: {e}");
            }
            // Pre-warm D3D11 on HDR displays so even the first screenshot grabs in ~20-40 ms.
            std::thread::spawn(media::hdr::warm_up);
            let handle = app.handle().clone();
            if !qa_isolated {
                app.state::<AppState>().downloads.start(handle.clone());
                app.state::<AppState>()
                    .steam_watcher
                    .start(handle.clone(), app.state::<AppState>().db.clone());
            }

            // Captures (replay, recordings, screenshots) from NVIDIA App, AMD Adrenalin
            // and Xbox Game Bar go to the captures folder as soon as they are saved.
            if !qa_isolated {
                let st = app.state::<AppState>();
                let (db, sessions, h) = (st.db.clone(), st.sessions.clone(), handle.clone());
                media::clip_watcher::spawn(media::clip_watcher::WatchContext {
                    root: Box::new(move || capture::friendo_screenshots_root(&db.get_settings().screenshots_folder)),
                    game_title: Box::new(move || sessions.get_active_session().map(|s| s.game_title)),
                    on_import: Box::new(move |item, source| {
                        let _ = h.emit("capture-saved", item);
                        // Guide/HUD replay saves handle their own outcome; avoid competing alerts.
                        if system::toast_window::is_replay_in_flight() {
                            return;
                        }
                        // When the provider that created the file already displays its own native
                        // notification, import silently so print/clip alerts never overlap.
                        if media::replay::provider_notifications_active_blocking(source) {
                            return;
                        }
                        let kind = if item.kind == "clip" {
                            system::toast_window::CaptureToastKind::Clip
                        } else {
                            system::toast_window::CaptureToastKind::Photo
                        };
                        let title = if item.kind == "clip" { "Clipe salvo" } else { "Captura salva" };
                        let _ = system::toast_window::emit_capture_toast(
                            &h,
                            kind,
                            Some(&item.id),
                            false,
                            title,
                            &item.folder_label,
                        );
                    }),
                });
            }

            // 1. Start native Gamepad + Xbox Guide button (ordinal 100) listener
            let initial_chord_map = input::guide_chord::ChordMap::from_settings(
                &app.state::<AppState>().db.get_settings().guide_chord_remap,
            );
            let gp_service = GamepadService::start(
                handle.clone(),
                game_running_flag.clone(),
                initial_chord_map,
            );
            // Controller battery: gauge in the top bar/HUD and a warning when it runs low.
            input::battery::start(handle.clone());
            let hud_visible = gp_service.overlay_flag();
            if let Ok(mut guard) = app.state::<AppState>().gamepad_service.lock() {
                *guard = Some(gp_service);
            }
            // Voice rooms: the microphone without WebView2's mouse-only bubble.
            for label in ["main", "overlay"] {
                if let Some(w) = app.get_webview_window(label) {
                    system::webview_permissions::install(&w);
                }
            }
            // A game that ends by itself (the session monitor sees it exit) also
            // clears the flag; otherwise Guide kept opening an empty overlay.
            let flag_on_end = game_running_flag.clone();
            // The controller goes to the HUD only while it is open (see system::hud_focus).
            let hud_handle = handle.clone();
            app.listen_any("overlay-toggled", move |event| {
                let open = event.payload().trim() == "true";
                hud_visible.store(open, Ordering::Relaxed);
                if open {
                    let ticket = system::hud_focus::begin_open();
                    let h = hud_handle.clone();
                    std::thread::spawn(move || {
                        let state = h.state::<AppState>();
                        let (pids, enabled) = state.sessions.hud_target().unwrap_or_default();
                        system::hud_focus::hud_shown(&h, ticket, pids, enabled);
                    });
                } else {
                    system::hud_focus::hud_hidden(&hud_handle);
                }
            });
            let chord_handle = handle.clone();
            app.listen_any("guide-chord", move |event| {
                let what = event.payload().trim().trim_matches('"').to_string();
                tauri::async_runtime::spawn(run_guide_capture(chord_handle.clone(), what));
            });
            let memory_handle = handle.clone();
            app.listen_any("standby-changed", move |event| {
                match game_running_after_standby_event(event.payload()) {
                    Some(false) => {
                        system::hud_focus::release();
                        flag_on_end.store(false, Ordering::Relaxed);
                        let st_app = memory_handle.state::<AppState>();
                        let s = st_app.db.get_settings();
                        st_app
                            .friendo_voice
                            .update_presence(&s.presence_mode, Some("No Friendo Launcher"), 0);
                        if s.discord_rpc_enabled {
                            st_app.discord_rpc.set_browsing(&s.profile_custom_status);
                        }
                        if let Some(w) = memory_handle.get_webview_window("main") {
                            system::webview_permissions::save_memory(&w, false, || true);
                        }
                    }
                    Some(true) => {
                        // After the menu has closed its scene: only then is there memory to return.
                        let h = memory_handle.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(MEMORY_SAVING_DELAY);
                            if let Some(w) = h.get_webview_window("main") {
                                let playing = move || h.state::<AppState>().sessions.get_active_session().is_some();
                                system::webview_permissions::save_memory(&w, true, playing);
                            }
                        });
                    }
                    None => {}
                }
            });

            // 2. Auto-reconnect Friendo Voice Gateway if token is saved in DPAPI vault
            if !qa_isolated {
                if let Some(token) = friendo_voice.load_token(&vault) {
                    let st = db.get_settings();
                    friendo_voice.start_gateway(
                        token,
                        st.friendo_voice_gateway_url,
                        st.friendo_voice_api_url,
                        Some(handle.clone()),
                        db.clone(),
                        notif_hub.clone(),
                    );
                }
            }

            // 3. System Tray (keeps Friendo Launcher alive cleanly in Standby!)
            let initial_locale = i18n::resolve_locale(&db.get_settings().language);
            let menu = i18n::build_tray_menu(&handle, initial_locale)?;

            if let Some(icon) = app.default_window_icon().cloned() {
                let tray_res = TrayIconBuilder::with_id(i18n::MAIN_TRAY_ID)
                    .icon(icon)
                    .tooltip("Friendo Launcher")
                    .menu(&menu)
                    .on_menu_event(|app_h, event| match event.id.as_ref() {
                        "show" => restore_main_window(app_h),
                        "overlay" => {
                            if let Some(ov) = app_h.get_webview_window("overlay") {
                                // Both windows follow this event: the hidden one ignores the controller.
                                if ov.is_visible().unwrap_or(false) {
                                    crate::system::hud_focus::before_hide();
                                    let _ = ov.hide();
                                    let _ = app_h.emit("overlay-toggled", false);
                                } else {
                                    input::gamepad::fit_overlay_to_screen(app_h);
                                    let _ = ov.show();
                                    let _ = ov.set_focus();
                                    let _ = app_h.emit("overlay-toggled", true);
                                }
                            }
                        }
                        "quit" => app_h.exit(0),
                        _ => {}
                    })
                    .on_tray_icon_event(|tray, event| match event {
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                        | TrayIconEvent::DoubleClick {
                            button: MouseButton::Left,
                            ..
                        } => {
                            restore_main_window(tray.app_handle());
                        }
                        _ => {}
                    })
                    .build(app);
                if tray_res.is_ok() {
                    app.state::<AppState>().tray_ready.store(true, Ordering::Relaxed);
                }
            }

            // 4. Keyboard shortcut for the in-game overlay and Modo Gamer, from the settings.
            apply_runtime_settings(&handle, &app.state::<AppState>().db.get_settings());

            // 5. Bring main window and its WebView2 controller to foreground focus on launch.
            restore_main_window(&handle);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            save_commands::saves_state,
            save_commands::preview_saves,
            save_commands::save_suggestions,
            save_commands::set_save_folders,
            save_commands::set_save_exclusions,
            save_commands::backup_saves,
            save_commands::cloud_saves,
            save_commands::restore_saves,
            save_commands::drive_status,
            save_commands::connect_drive,
            save_commands::cancel_drive,
            save_commands::disconnect_drive,
            download_commands::torrent_file_choice,
            download_commands::choose_torrent_files,
            download_commands::extraction_options,
            download_commands::catalog_shelves,
            download_commands::catalog_search,
            download_commands::catalog_details,
            download_commands::catalog_browse,
            download_commands::catalog_cards,
            download_commands::catalog_refresh,
            download_commands::catalog_download_options,
            download_commands::list_download_sources,
            download_commands::add_download_source,
            download_commands::remove_download_source,
            download_commands::refresh_download_sources,
            download_commands::game_download_options,
            download_commands::search_download_sources,
            download_commands::list_downloads,
            download_commands::start_download,
            download_commands::control_download,
            download_commands::save_download_settings,
            download_commands::download_files,
            download_commands::extract_download,
            download_commands::add_download_to_library,
            download_commands::link_download_executable,
            download_commands::run_download_installer,
            download_commands::open_download_folder,
            recomp_commands::steam_library,
            recomp_commands::install_steam_game,
            recomp_commands::recomp_catalog,
            recomp_commands::install_recomp,
            recomp_commands::set_recomp_rom,
            recomp_commands::uninstall_recomp,
            recomp_commands::recomp_mods,
            recomp_commands::install_recomp_mod,
            recomp_commands::toggle_recomp_mod,
            recomp_commands::remove_recomp_mod,
            recomp_commands::add_recomp_mod_file,
            get_controller_battery,
            fill_play_modes,
            set_game_couch_players,
            refresh_local_installs,
            scan_library,
            list_games,
            storage_drives, game_storage, open_game_folder,
            save_game,
            add_manual_game,
            import_playnite,
            link_duplicate_games,
            detect_emulators,
            sync_platform_stats,
            player_snapshot,
            player_trophies,
            game_stream_state,
            start_game_stream,
            stop_game_stream,
            report_voice_session,
            scrape_game_media,
            search_game_artwork,
            fill_missing_art,
            prefetch_game_themes,
            game_backdrop,
            game_theme,
            fetch_game_insights,
            launch_game,
            get_active_session,
            list_local_sessions,
            local_session_captures,
            force_end_session,
            end_game,
            game_volume,
            nvidia_replay,
            nvidia_replay_available,
            toggle_quick_overlay,
            show_toast_window,
            hide_toast_window,
            fetch_game_achievements,
            list_all_achievements,
            hash_rom,
            fetch_ra_friends,
            friendo_login,
            detect_friendo_voice_app,
            friendo_connect_from_app,
            friendo_logout,
            get_social_state,
            update_profile_status,
            get_messages,
            send_message,
            join_voice_channel,
            list_guilds,
            list_guild_channels,
            voice_rooms,
            leave_voice_channel,
            toggle_voice_mute,
            toggle_voice_deafen,
            list_chirpers,
            trigger_test_notification,
            list_notifications,
            mark_all_notifications_read,
            delete_notifications,
            scan_music,
            fetch_lyrics,
            get_smtc_state,
            smtc_command,
            scan_gallery,
            gallery_preview,
            media::hdr::primary_hdr_active,
            capture_screenshot,
            get_system_volume,
            set_system_volume,
            set_system_mute,
            save_instant_replay,
            edit_photo_copy,
            list_rss_feeds,
            save_rss_feeds,
            fetch_rss_articles,
            create_netplay_room,
            join_netplay_room,
            netplay_invite_code,
            launch_netplay_game,
            get_netplay_room,
            leave_netplay_room,
            detect_tailscale,
            get_system_locale,
            get_settings,
            save_settings,
            set_secret,
            read_clipboard_text,
            list_secret_keys,
            list_library_roots,
            save_library_roots,
            list_custom_themes,
            import_theme_zip,
            get_modo_gamer_status,
            preview_modo_gamer,
            configure_modo_gamer,
            activate_modo_gamer_with_selection,
            toggle_modo_gamer_boost,
            check_game_bar_conflicts,
            set_game_bar_hijack_disabled,
            export_backup_zip,
            restore_backup_zip,
            check_for_updates,
            open_external_url,
            focus_main_window,
            app_power_action,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let tray_ready = window
                    .try_state::<AppState>()
                    .is_some_and(|st| st.tray_ready.load(Ordering::Relaxed));
                match close_window_policy(window.label(), tray_ready) {
                    CloseWindowPolicy::HideOverlay => {
                        // Alt+F4 must release the game and keep the HUD available next time.
                        api.prevent_close();
                        system::hud_focus::before_hide();
                        let _ = window.hide();
                        let _ = window.app_handle().emit("overlay-toggled", false);
                    }
                    CloseWindowPolicy::HideMain => {
                        // Keep main alive in the system tray so clicking the tray icon reopens it.
                        api.prevent_close();
                        hide_main_window(window.app_handle());
                    }
                    CloseWindowPolicy::ExitApp => {
                        // Without a tray icon, exit cleanly so hidden overlay/toast cannot strand the app.
                        api.prevent_close();
                        window.app_handle().exit(0);
                    }
                    CloseWindowPolicy::Default => {}
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while running Friendo Launcher")
        .run(|app, event| {
            // Never leave a game paused by the HUD when the launcher closes.
            if let tauri::RunEvent::Exit = event {
                system::hud_focus::release();
                // Never leave background apps (OneDrive, Teams...) frozen by Modo Gamer either.
                if let Some(state) = app.try_state::<AppState>() {
                    state.sessions.modo_gamer.restore();
                }
                system::single_instance::release();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::{
        close_window_policy, game_running_after_standby_event, parse_overlay_shortcut,
        CloseWindowPolicy,
    };

    #[test]
    fn closing_main_or_overlay_respects_tray_availability() {
        assert_eq!(close_window_policy("main", true), CloseWindowPolicy::HideMain);
        assert_eq!(close_window_policy("main", false), CloseWindowPolicy::ExitApp);
        assert_eq!(close_window_policy("overlay", true), CloseWindowPolicy::HideOverlay);
        assert_eq!(close_window_policy("overlay", false), CloseWindowPolicy::HideOverlay);
        assert_eq!(close_window_policy("toast", true), CloseWindowPolicy::Default);
        assert_eq!(close_window_policy("other", false), CloseWindowPolicy::Default);
    }

    #[test]
    fn a_game_that_ends_clears_the_running_flag() {
        assert_eq!(game_running_after_standby_event("null"), Some(false));
        assert_eq!(game_running_after_standby_event(r#"{"gameId":"steam:1","standbyActive":true}"#), Some(true));
        assert_eq!(game_running_after_standby_event("not json"), None);
    }

    #[test]
    fn overlay_shortcut_needs_a_modifier_or_function_key() {
        assert!(parse_overlay_shortcut("Alt+Shift+G").is_ok());
        assert!(parse_overlay_shortcut(" ctrl + alt + o ").is_ok());
        assert!(parse_overlay_shortcut("F10").is_ok());
        assert!(parse_overlay_shortcut("G").is_err(), "a lone letter would break typing in games");
        assert!(parse_overlay_shortcut("Shift+G").is_err(), "Shift+letter is a capital letter in chat");
        assert!(parse_overlay_shortcut("Shift+F10").is_ok());
        assert!(parse_overlay_shortcut("Alt+Banana").is_err());
        assert!(parse_overlay_shortcut("").is_err());
    }

    #[cfg(debug_assertions)]
    #[test]
    fn qa_isolated_data_dir_requires_flag_and_distinct_absolute_path() {
        use super::{resolve_qa_profile, QaProfileResolution};
        use std::ffi::OsStr;
        use std::path::Path;

        let real = if cfg!(windows) {
            Path::new(r"C:\Users\demo\AppData\Local\Friendo Launcher")
        } else {
            Path::new("/home/demo/.local/share/Friendo Launcher")
        };
        let qa = if cfg!(windows) {
            Path::new(r"C:\Temp\friendo-qa-profile\data")
        } else {
            Path::new("/tmp/friendo-qa-profile/data")
        };
        let nested_in_real = real.join("sub");
        let traversal = if cfg!(windows) {
            OsStr::new(r"C:\Temp\..\Users\demo\AppData\Local\Friendo Launcher")
        } else {
            OsStr::new("/tmp/../home/demo/.local/share/Friendo Launcher")
        };

        assert_eq!(resolve_qa_profile(None, Some(qa.as_os_str()), Some(real)), QaProfileResolution::NotRequested);
        assert_eq!(resolve_qa_profile(Some("0"), Some(qa.as_os_str()), Some(real)), QaProfileResolution::NotRequested);
        assert!(matches!(resolve_qa_profile(Some("1"), None, Some(real)), QaProfileResolution::Invalid(_)));
        assert!(matches!(resolve_qa_profile(Some("1"), Some(OsStr::new("relative/qa")), Some(real)), QaProfileResolution::Invalid(_)));
        assert!(matches!(resolve_qa_profile(Some("1"), Some(traversal), Some(real)), QaProfileResolution::Invalid(_)));
        assert!(matches!(resolve_qa_profile(Some("1"), Some(real.as_os_str()), Some(real)), QaProfileResolution::Invalid(_)));
        assert!(matches!(resolve_qa_profile(Some("1"), Some(nested_in_real.as_os_str()), Some(real)), QaProfileResolution::Invalid(_)));
        assert_eq!(
            resolve_qa_profile(Some("1"), Some(qa.as_os_str()), Some(real)),
            QaProfileResolution::Valid(qa.to_path_buf())
        );
    }
}
