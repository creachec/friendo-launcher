//! Tauri IPC commands for Steam library/installation and native PC Recompilations + Mods.

use crate::providers::steam_install::{
    self, SteamLibraryResponse,
};
use crate::recomp::mods::{InstalledRecompMod, RecompModsView};
use crate::recomp::{RecompCatalogItem, RecompRomResult};
use crate::AppState;
use tauri::{AppHandle, State};

fn err_str(e: impl std::fmt::Display) -> String {
    e.to_string()
}

// ============================================================================
// Steam Library & Install
// ============================================================================

#[tauri::command]
pub async fn steam_library(state: State<'_, AppState>) -> Result<SteamLibraryResponse, String> {
    let res = steam_install::load_steam_library(
        &state.db,
        &state.vault,
        &state.friendo_voice,
        &state.player_library,
    )
    .await;
    state.steam_watcher.nudge();
    Ok(res)
}

#[tauri::command]
pub async fn install_steam_game(state: State<'_, AppState>, app_id: u32) -> Result<(), String> {
    let watcher = state.steam_watcher.clone();
    tokio::task::spawn_blocking(move || steam_install::trigger_steam_install(app_id))
        .await
        .map_err(err_str)?
        .map_err(err_str)?;
    watcher.nudge();
    Ok(())
}

// ============================================================================
// Recomp Catalog, Install, ROM Verification & Uninstall
// ============================================================================

#[tauri::command]
pub async fn recomp_catalog(
    state: State<'_, AppState>,
    check_updates: Option<bool>,
) -> Result<Vec<RecompCatalogItem>, String> {
    Ok(state.recomps.catalog(check_updates.unwrap_or(false)).await)
}

#[tauri::command]
pub async fn install_recomp(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<RecompCatalogItem, String> {
    state
        .recomps
        .install(Some(&app), &id)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn set_recomp_rom(
    state: State<'_, AppState>,
    id: String,
    path: String,
) -> Result<RecompRomResult, String> {
    state.recomps.set_rom(&id, &path).await.map_err(err_str)
}

#[tauri::command]
pub async fn uninstall_recomp(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let recomps = state.recomps.clone();
    tokio::task::spawn_blocking(move || recomps.uninstall(Some(&app), &id))
        .await
        .map_err(err_str)?
        .map_err(err_str)
}

// ============================================================================
// Recomp Mods (Local + Thunderstore)
// ============================================================================

#[tauri::command]
pub async fn recomp_mods(
    state: State<'_, AppState>,
    id: String,
) -> Result<RecompModsView, String> {
    state.recomps.mods_view(&id).await.map_err(err_str)
}

#[tauri::command]
pub async fn install_recomp_mod(
    state: State<'_, AppState>,
    id: String,
    owner: String,
    name: String,
    version: Option<String>,
) -> Result<Vec<InstalledRecompMod>, String> {
    state
        .recomps
        .install_mod(&id, &owner, &name, version.as_deref())
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn toggle_recomp_mod(
    state: State<'_, AppState>,
    id: String,
    file: String,
    enabled: bool,
) -> Result<Vec<InstalledRecompMod>, String> {
    let recomps = state.recomps.clone();
    tokio::task::spawn_blocking(move || recomps.toggle_mod(&id, &file, enabled))
        .await
        .map_err(err_str)?
        .map_err(err_str)
}

#[tauri::command]
pub async fn remove_recomp_mod(
    state: State<'_, AppState>,
    id: String,
    file: String,
) -> Result<Vec<InstalledRecompMod>, String> {
    let recomps = state.recomps.clone();
    tokio::task::spawn_blocking(move || recomps.remove_mod(&id, &file))
        .await
        .map_err(err_str)?
        .map_err(err_str)
}

#[tauri::command]
pub async fn add_recomp_mod_file(
    state: State<'_, AppState>,
    id: String,
    path: String,
) -> Result<Vec<InstalledRecompMod>, String> {
    let recomps = state.recomps.clone();
    tokio::task::spawn_blocking(move || recomps.add_mod_file(&id, &path))
        .await
        .map_err(err_str)?
        .map_err(err_str)
}
