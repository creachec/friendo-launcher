//! IPC of the download sources and of the download queue. The screens send which entry was
//! picked, never an address or a full path: those are looked up and checked here.
use crate::downloads::files::{free_space, FoundFiles};
use crate::downloads::extract::Method;
use crate::downloads::manager::{FileChoice, Hooks, Manager, NewDownload, Saved, Snapshot};
use crate::downloads::matcher::GameKey;
use crate::downloads::net::Net;
use crate::downloads::sources::{OptionView, SourceInfo, Sources};
use crate::scrapers::catalog_index::{self, Catalog, Filters, Found, StoreCard};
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
    catalog: Arc<Catalog>,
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
        Ok(Self { manager: Manager::new(saved, data_dir, net, hooks, runtime), sources: Arc::new(sources), catalog: Arc::new(Catalog::new(data_dir)), app })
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
        other => Err(anyhow::anyhow!("{}", crate::i18n::msg_params("err.downloads.unknown_action", serde_json::json!({ "action": other })))),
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
pub async fn catalog_shelves(state: State<'_, AppState>) -> Result<Vec<Shelf>, String> {
    let locale = crate::i18n::resolve_locale(&state.db.get_settings().language);
    catalog::shelves(locale).await.map_err(err_str)
}

#[tauri::command]
pub async fn catalog_search(state: State<'_, AppState>, query: String) -> Result<Vec<CatalogGame>, String> {
    let locale = crate::i18n::resolve_locale(&state.db.get_settings().language);
    catalog::search(&query, locale).await.map_err(err_str)
}

#[tauri::command]
pub async fn catalog_details(state: State<'_, AppState>, app_id: u32) -> Result<Option<CatalogDetails>, String> {
    let locale = crate::i18n::resolve_locale(&state.db.get_settings().language);
    catalog::details(app_id, locale).await.map_err(err_str)
}

/// The games of the catalogue that pass the filters, with the counts of the panel.
#[tauri::command]
pub async fn catalog_browse(state: State<'_, AppState>, filters: Filters) -> Result<Found, String> {
    let locale = crate::i18n::resolve_locale(&state.db.get_settings().language);
    let (catalog, sources) = (state.downloads.catalog.clone(), state.downloads.sources.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let index = catalog.index()?;
        let presence = catalog.presence(&index, filters.mode, sources.all());
        Ok::<_, anyhow::Error>(index.find(&filters, locale, &presence))
    })
    .await
    .map_err(err_str)?
    .map_err(err_str)
}

/// Art, price and gameplay loop of the games on screen.
#[tauri::command]
pub async fn catalog_cards(state: State<'_, AppState>, app_ids: Vec<u32>) -> Result<Vec<StoreCard>, String> {
    let locale = crate::i18n::resolve_locale(&state.db.get_settings().language);
    // Offline the games stay on screen without them: nothing to tell the user.
    Ok(catalog_index::store_cards(&app_ids, locale).await.unwrap_or_else(|e| {
        eprintln!("store cards: {e}");
        vec![]
    }))
}

/// Adds the store's new games to the catalogue, once a day. True when something changed.
#[tauri::command]
pub async fn catalog_refresh(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.downloads.catalog.refresh().await.unwrap_or_else(|e| {
        eprintln!("catalogue not updated: {e}");
        false
    }))
}

/// What the user's own sources have for a game of the catalogue.
#[tauri::command]
pub async fn catalog_download_options(state: State<'_, AppState>, app_id: Option<u32>, title: String, platform: Option<String>) -> Result<Vec<OptionView>, String> {
    let sources = state.downloads.sources.clone();
    let key = match platform {
        Some(platform) => GameKey::console(&title, &platform),
        None => GameKey::pc(&title, app_id.map(|id| id.to_string()).as_deref()),
    };
    tauri::async_runtime::spawn_blocking(move || sources.for_game(&key)).await.map_err(err_str)
}

/// Adds the program the user picked to the library. It is not opened.
#[tauri::command]
pub async fn add_download_to_library(state: State<'_, AppState>, download_id: String, path: String, title: String) -> Result<GameRecord, String> {
    let program = state.downloads.manager.program(&download_id, &path).map_err(err_str)?;
    let title: String = title.trim().chars().take(200).collect();
    if title.is_empty() {
        return Err(crate::i18n::msg("err.downloads.pick_name"));
    }
    let game = providers::add_manual_game(&state.db, title, program.to_string_lossy().into_owned(), None, None).map_err(err_str)?;
    state.downloads.manager.set_library_game(&download_id, &game.id);
    Ok(game)
}

fn validate_linked_executable(raw_path: &str, raw_title: &str) -> Result<(String, Option<String>, String), String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(crate::i18n::msg("err.downloads.pick_executable"));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(crate::i18n::msg("err.downloads.invalid_executable_path"));
    }
    let path = Path::new(trimmed);
    if !path.is_absolute() {
        return Err(crate::i18n::msg("err.downloads.full_executable_path"));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext != "exe" && ext != "lnk" {
        return Err(crate::i18n::msg("err.downloads.exe_or_lnk_only"));
    }
    if !path.is_file() {
        return Err(crate::i18n::msg("err.downloads.executable_not_found"));
    }
    let (resolved_exe, launch_args) = if ext == "lnk" {
        let Some((target, lnk_args)) = providers::win_util::parse_lnk_file(path) else {
            return Err(crate::i18n::msg("err.downloads.invalid_shortcut"));
        };
        let expanded = providers::win_util::expand_env_vars(target.trim());
        let target_path = Path::new(&expanded);
        let resolved_target = if target_path.is_absolute() {
            target_path.to_path_buf()
        } else if let Some(parent) = path.parent() {
            parent.join(target_path)
        } else {
            target_path.to_path_buf()
        };
        let target_ext = resolved_target
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !resolved_target.is_absolute() || target_ext != "exe" || !resolved_target.is_file() {
            return Err(crate::i18n::msg("err.downloads.shortcut_target_missing"));
        }
        let cleaned_args = lnk_args.and_then(|a| {
            let t = a.trim();
            (!t.is_empty()).then(|| t.to_string())
        });
        (resolved_target.to_string_lossy().into_owned(), cleaned_args)
    } else {
        (trimmed.to_string(), None)
    };
    let clean_title: String = raw_title.trim().chars().take(200).collect();
    if clean_title.is_empty() {
        return Err(crate::i18n::msg("err.downloads.pick_name"));
    }
    let record_input = if ext == "lnk" {
        // Keep the `.lnk` path as the manual-game identity so distinct shortcuts targeting the
        // same executable with different arguments (e.g. different WADs/mods) keep distinct IDs,
        // while `build_manual_game_record` still resolves the target `.exe` and arguments.
        trimmed.to_string()
    } else {
        resolved_exe
    };
    Ok((record_input, launch_args, clean_title))
}

fn link_download_executable_inner(
    db: &crate::db::Database,
    manager: &Manager,
    download_id: &str,
    path: &str,
    title: &str,
) -> Result<GameRecord, String> {
    manager.require_completed(download_id).map_err(err_str)?;
    let (record_path, launch_args, clean_title) = validate_linked_executable(path, title)?;
    let game = providers::add_manual_game(db, clean_title, record_path, launch_args, None).map_err(err_str)?;
    manager.set_library_game(download_id, &game.id);
    Ok(game)
}

/// Links an executable already installed anywhere on this PC (for example after running an
/// installer downloaded via the queue) to a completed download and adds it to the library.
#[tauri::command]
pub async fn link_download_executable(
    state: State<'_, AppState>,
    download_id: String,
    path: String,
    title: String,
) -> Result<GameRecord, String> {
    link_download_executable_inner(&state.db, &state.downloads.manager, &download_id, &path, &title)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::downloads::manager::{Item, Settings, Status};
    use std::sync::Mutex;

    #[tokio::test]
    async fn link_download_executable_validates_and_persists_library_link() {
        let dir = std::env::temp_dir().join(format!("friendo-link-dl-{}", uuid::Uuid::new_v4()));
        let dl_folder = dir.join("downloads").join("OpenTTD");
        let install_folder = dir.join("ProgramFiles").join("OpenTTD");
        std::fs::create_dir_all(&dl_folder).unwrap();
        std::fs::create_dir_all(&install_folder).unwrap();

        let exe = install_folder.join("openttd.exe");
        let script = install_folder.join("launch.bat");
        let bad_lnk = install_folder.join("broken.lnk");
        std::fs::write(&exe, b"MZ").unwrap();
        std::fs::write(&script, b"@echo off").unwrap();
        std::fs::write(&bad_lnk, b"not a valid lnk").unwrap();

        let db = Database::open(&dir.join("db")).unwrap();
        let saved = Saved {
            settings: Settings {
                folder: dir.join("downloads"),
                max_active: 1,
                limit_kbps: 0,
            },
            items: vec![Item {
                id: "dl-openttd".into(),
                title: "OpenTTD v15.3".into(),
                status: Status::Completed,
                folder: Some(dl_folder),
                complete: true,
                ..Default::default()
            }],
        };
        let persisted = Arc::new(Mutex::new(saved.clone()));
        let p_save = persisted.clone();
        let hooks = Hooks {
            save: Box::new(move |s| *p_save.lock().unwrap() = s.clone()),
            changed: Box::new(|_| {}),
        };
        let manager = Manager::new(
            saved,
            &dir,
            Net::for_tests(),
            hooks,
            tokio::runtime::Handle::current(),
        );

        assert!(link_download_executable_inner(
            &db,
            &manager,
            "missing-id",
            exe.to_str().unwrap(),
            "OpenTTD",
        )
        .is_err());
        assert!(link_download_executable_inner(&db, &manager, "dl-openttd", "", "OpenTTD").is_err());
        assert!(link_download_executable_inner(&db, &manager, "dl-openttd", "openttd.exe", "OpenTTD").is_err());
        assert!(link_download_executable_inner(
            &db,
            &manager,
            "dl-openttd",
            install_folder.join("missing.exe").to_str().unwrap(),
            "OpenTTD",
        )
        .is_err());
        assert!(link_download_executable_inner(
            &db,
            &manager,
            "dl-openttd",
            script.to_str().unwrap(),
            "OpenTTD",
        )
        .is_err());
        assert!(link_download_executable_inner(
            &db,
            &manager,
            "dl-openttd",
            bad_lnk.to_str().unwrap(),
            "OpenTTD",
        )
        .is_err());
        assert!(link_download_executable_inner(
            &db,
            &manager,
            "dl-openttd",
            exe.to_str().unwrap(),
            "   ",
        )
        .is_err());

        let linked = link_download_executable_inner(
            &db,
            &manager,
            "dl-openttd",
            exe.to_str().unwrap(),
            "OpenTTD",
        )
        .unwrap();
        assert_eq!(linked.title, "OpenTTD");
        assert_eq!(linked.executable_path.as_deref(), exe.to_str());
        assert!(db.get_game(&linked.id).unwrap().is_some());

        let snap = manager.snapshot();
        assert_eq!(snap.items[0].library_game_id.as_deref(), Some(linked.id.as_str()));
        assert_eq!(
            persisted.lock().unwrap().items[0].library_game_id.as_deref(),
            Some(linked.id.as_str())
        );

        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
