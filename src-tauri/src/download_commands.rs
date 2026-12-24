//! IPC of the download sources and of the download queue. The screens send which entry was
//! picked, never an address or a full path: those are looked up and checked here.
use crate::downloads::files::{free_space, FoundFiles};
use crate::downloads::extract::Method;
use crate::downloads::manager::{FileChoice, Hooks, Manager, NewDownload, Saved, Snapshot};
use crate::downloads::matcher::GameKey;
use crate::downloads::net::Net;
use crate::downloads::sources::{OptionView, SourceInfo, Sources};
use crate::scrapers::catalog::{self, CatalogDetails, CatalogGame, Shelf};
use crate::models::{GameProviderId, GameRecord};
use crate::{providers, system, AppState};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use tauri::{AppHandle, Emitter, State};

const SOURCES_KEY: &str = "download_sources_v1";
const DOWNLOADS_KEY: &str = "downloads_v1";

fn err_str(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub struct Downloads {
    pub manager: Arc<Manager>,
    sources: Arc<Sources>,
    app: Arc<OnceLock<AppHandle>>,
}

impl Downloads {
    pub fn new(db: Arc<crate::db::Database>, data_dir: &Path) -> anyhow::Result<Self> {
        let net = Net::new()?;
        let app: Arc<OnceLock<AppHandle>> = Arc::default();
        let (db_sources, db_items, emitter) = (db.clone(), db.clone(), app.clone());
        let (list, can_save_sources): (Vec<SourceInfo>, bool) = match db.get_kv(SOURCES_KEY) {
            Ok(Some(v)) => (v, true),
            Ok(None) => (Vec::new(), true),
            Err(e) => {
                eprintln!("download sources could not be read (preserving stored data): {e}");
                (Vec::new(), false)
            }
        };
        let (saved, can_save_items): (Saved, bool) = match db.get_kv(DOWNLOADS_KEY) {
            Ok(Some(v)) => (v, true),
            Ok(None) => (Saved::default(), true),
            Err(e) => {
                eprintln!("downloads could not be read (preserving stored data): {e}");
                (Saved::default(), false)
            }
        };
        let sources = Sources::new(
            list,
            data_dir.join("download-sources"),
            net.clone(),
            Box::new(move |list| {
                if !can_save_sources {
                    return;
                }
                if let Err(e) = db_sources.set_kv(SOURCES_KEY, &list) {
                    eprintln!("download sources not saved: {e}");
                }
            }),
        );
        let hooks = Hooks {
            save: Box::new(move |saved| {
                if !can_save_items {
                    return;
                }
                if let Err(e) = db_items.set_kv(DOWNLOADS_KEY, saved) {
                    eprintln!("downloads not saved: {e}");
                }
            }),
            changed: Box::new(move |snapshot| {
                if let Some(app) = emitter.get() {
                    let _ = app.emit("downloads-changed", snapshot);
                }
            }),
        };
        let runtime = tauri::async_runtime::handle().inner().clone();
        Ok(Self { manager: Manager::new(saved, data_dir, net, hooks, runtime), sources: Arc::new(sources), app })
    }

    /// Continues what was running when the launcher closed.
    pub fn start(&self, app: AppHandle) {
        let _ = self.app.set(app);
        self.manager.schedule();
    }
}

fn game_key(game: &GameRecord) -> GameKey {
    match game.provider {
        GameProviderId::Emulator => GameKey::console(&game.title, &game.platform_id),
        GameProviderId::Steam => GameKey::pc(&game.title, Some(&game.provider_game_id)),
        _ => GameKey::pc(&game.title, None),
    }
}

#[tauri::command]
pub fn list_download_sources(state: State<'_, AppState>) -> Vec<SourceInfo> {
    state.downloads.sources.list()
}

#[tauri::command]
pub async fn add_download_source(state: State<'_, AppState>, url: String) -> Result<SourceInfo, String> {
    state.downloads.sources.add(&url).await.map_err(err_str)
}

#[tauri::command]
pub fn remove_download_source(state: State<'_, AppState>, source_id: String) -> Vec<SourceInfo> {
    state.downloads.sources.remove(&source_id);
    state.downloads.sources.list()
}

#[tauri::command]
pub async fn refresh_download_sources(state: State<'_, AppState>, source_id: Option<String>, old_only: bool) -> Result<Vec<SourceInfo>, String> {
    state.downloads.sources.refresh(source_id.as_deref(), old_only).await;
    Ok(state.downloads.sources.list())
}

/// What the user's sources have for a game of the library.
#[tauri::command]
pub async fn game_download_options(state: State<'_, AppState>, game_id: String) -> Result<Vec<OptionView>, String> {
    let Some(game) = state.db.get_game(&game_id).map_err(err_str)? else { return Ok(vec![]) };
    if game.provider == GameProviderId::WindowsApp {
        return Ok(vec![]);
    }
    let sources = state.downloads.sources.clone();
    tauri::async_runtime::spawn_blocking(move || sources.for_game(&game_key(&game))).await.map_err(err_str)
}

#[tauri::command]
pub async fn search_download_sources(state: State<'_, AppState>, query: String) -> Result<Vec<OptionView>, String> {
    let sources = state.downloads.sources.clone();
    tauri::async_runtime::spawn_blocking(move || sources.search(&query)).await.map_err(err_str)
}

#[tauri::command]
pub async fn list_downloads(state: State<'_, AppState>) -> Result<Snapshot, String> {
    let manager = state.downloads.manager.clone();
    tauri::async_runtime::spawn_blocking(move || manager.snapshot_with_space()).await.map_err(err_str)
}

#[tauri::command]
pub async fn start_download(
    state: State<'_, AppState>,
    source_id: String,
    index: usize,
    title: String,
    mirror: usize,
    game_id: Option<String>,
    ask_files: bool,
) -> Result<String, String> {
    let (source_name, entry, mirror) = state.downloads.sources.pick(&source_id, index, &title, mirror).map_err(err_str)?;
    // The folder gets the library's name when it was started from a game.
    let game = game_id.as_deref().and_then(|id| state.db.get_game(id).ok().flatten());
    let title = game.as_ref().map(|g| g.title.clone()).unwrap_or(entry.title);
    let new = NewDownload { title, game_id: game.map(|g| g.id), source_name, mirror, password: entry.password, ask_files };
    state.downloads.manager.start(new).map_err(err_str)
}

#[tauri::command]
pub async fn control_download(state: State<'_, AppState>, download_id: String, action: String) -> Result<(), String> {
    let manager = &state.downloads.manager;
    match action.as_str() {
        "pause" => manager.pause(&download_id),
        "resume" => manager.resume(&download_id),
        "remove" => manager.remove(&download_id).await,
        other => Err(anyhow::anyhow!("Ação desconhecida: {other}")),
    }
    .map_err(err_str)
}

#[tauri::command]
pub async fn save_download_settings(state: State<'_, AppState>, folder: String, max_active: usize, limit_kbps: u32) -> Result<Snapshot, String> {
    state.downloads.manager.set_settings(&folder, max_active, limit_kbps).map_err(err_str)?;
    list_downloads(state).await
}

/// Programs and archives of a finished download.
#[tauri::command]
pub async fn download_files(state: State<'_, AppState>, download_id: String) -> Result<FoundFiles, String> {
    let manager = state.downloads.manager.clone();
    tauri::async_runtime::spawn_blocking(move || manager.files(&download_id, providers::loose::pick_executable))
        .await
        .map_err(err_str)?
        .map_err(err_str)
}

#[tauri::command]
pub async fn extract_download(state: State<'_, AppState>, download_id: String, path: String, method: Method) -> Result<(), String> {
    let manager = state.downloads.manager.clone();
    manager.extract(&download_id, &path, method, seven_zip()).await.map_err(err_str)
}

/// The 7-Zip installed on this PC.
fn seven_zip() -> Option<PathBuf> {
    let registry = providers::win_util::reg_read_string_hklm(r"SOFTWARE\7-Zip", "Path");
    let folders = registry.into_iter().map(PathBuf::from).chain(
        ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(std::env::var_os).map(|p| PathBuf::from(p).join("7-Zip")),
    );
    folders.map(|f| f.join("7z.exe")).find(|p| p.is_file())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractionOptions {
    seven_zip: bool,
    free_bytes: Option<u64>,
}

/// What the user needs to know to pick how to extract.
#[tauri::command]
pub async fn extraction_options(state: State<'_, AppState>, download_id: String) -> Result<ExtractionOptions, String> {
    let folder = state.downloads.manager.folder(&download_id).map_err(err_str)?;
    tauri::async_runtime::spawn_blocking(move || ExtractionOptions { seven_zip: seven_zip().is_some(), free_bytes: free_space(&folder) }).await.map_err(err_str)
}

#[tauri::command]
pub fn torrent_file_choice(state: State<'_, AppState>, download_id: String) -> Result<FileChoice, String> {
    state.downloads.manager.file_choice(&download_id).map_err(err_str)
}

#[tauri::command]
pub async fn choose_torrent_files(state: State<'_, AppState>, download_id: String, picked: Vec<usize>) -> Result<(), String> {
    state.downloads.manager.choose_files(&download_id, picked).await.map_err(err_str)
}

#[tauri::command]
pub async fn catalog_shelves() -> Result<Vec<Shelf>, String> {
    catalog::shelves().await.map_err(err_str)
}

#[tauri::command]
pub async fn catalog_search(query: String) -> Result<Vec<CatalogGame>, String> {
    catalog::search(&query).await.map_err(err_str)
}

#[tauri::command]
pub async fn catalog_details(app_id: u32) -> Result<Option<CatalogDetails>, String> {
    catalog::details(app_id).await.map_err(err_str)
}

/// What the user's own sources have for a game of the catalogue.
#[tauri::command]
pub async fn catalog_download_options(state: State<'_, AppState>, app_id: u32, title: String) -> Result<Vec<OptionView>, String> {
    let sources = state.downloads.sources.clone();
    tauri::async_runtime::spawn_blocking(move || sources.for_game(&GameKey::pc(&title, Some(&app_id.to_string())))).await.map_err(err_str)
}

/// Adds the program the user picked to the library. It is not opened.
#[tauri::command]
pub async fn add_download_to_library(state: State<'_, AppState>, download_id: String, path: String, title: String) -> Result<GameRecord, String> {
    let program = state.downloads.manager.program(&download_id, &path).map_err(err_str)?;
    let title: String = title.trim().chars().take(200).collect();
    if title.is_empty() {
        return Err("escolha um nome para o jogo".into());
    }
    let game = providers::add_manual_game(&state.db, title, program.to_string_lossy().into_owned(), None, None).map_err(err_str)?;
    state.downloads.manager.set_library_game(&download_id, &game.id);
    Ok(game)
}

/// Opens an installer the user picked and confirmed. Windows asks its own questions
/// (SmartScreen, administrator) as for any downloaded program.
#[tauri::command]
pub async fn run_download_installer(state: State<'_, AppState>, download_id: String, path: String) -> Result<(), String> {
    let program = state.downloads.manager.program(&download_id, &path).map_err(err_str)?;
    system::open::run_program(&program).map_err(err_str)
}

#[tauri::command]
pub async fn open_download_folder(state: State<'_, AppState>, download_id: String) -> Result<(), String> {
    let folder = state.downloads.manager.folder(&download_id).map_err(err_str)?;
    system::open::open_target(&folder.to_string_lossy()).map_err(err_str)
}
