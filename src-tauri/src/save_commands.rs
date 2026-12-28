//! IPC of the save backups. The screens send a game and which backup was picked; every
//! folder is checked here, and nothing is replaced while the game is open.
use crate::db::Database;
use crate::downloads::files::clean_name;
use crate::models::{GameProviderId, GameRecord};
use crate::saves::backup::{self, Backup, Header, Reason, Stats, KEEP};
use crate::saves::drive::{valid_id, CloudBackup, Credentials, Drive, Expired, Label};
use crate::saves::{overlap, suggest, GameHints, Places, Suggestion};
use crate::session::SessionManager;
use crate::vault::SecretVault;
use crate::{providers, system, AppState};
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

const CONFIG_KEY: &str = "save_backups_v1";
const CLIENT_ID: &str = "google_drive_client_id";
const CLIENT_SECRET: &str = "google_drive_client_secret";
const REFRESH_TOKEN: &str = "google_drive_refresh_token";
const MAX_FOLDERS: usize = 5;
const MAX_EXCLUSIONS: usize = 32;
const MAX_EXCLUSION_CHARS: usize = 120;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct GameSaves {
    folders: Vec<String>,
    auto: bool,
    #[serde(default)]
    exclusions: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Config {
    /// By [`game_key`], so the same game in another store or after a new scan keeps its saves.
    games: HashMap<String, GameSaves>,
    pc_id: String,
    account: Option<String>,
    using_broker: bool,
    /// Exact broker URL bound when authorizing via the shared OAuth PKCE broker.
    broker_url: Option<String>,
}

pub struct Saves {
    db: Arc<Database>,
    vault: Arc<SecretVault>,
    sessions: Arc<SessionManager>,
    app_data: PathBuf,
    store: PathBuf,
    drive: Drive,
    /// One backup or restore at a time.
    busy: Mutex<()>,
    config_lock: Mutex<()>,
    /// Serializes credential persistence, disconnect, and Expired invalidation.
    auth_lock: Mutex<()>,
    uploading: tokio::sync::Mutex<()>,
    cancel_login: tokio::sync::Notify,
    login_gen: AtomicU64,
    /// Cached `(broker_url, checked_at, available)` probe for 1-click Google Drive login.
    broker_probe: Mutex<Option<(String, std::time::Instant, bool)>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderView {
    path: String,
    stats: Option<Stats>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavesView {
    folders: Vec<FolderView>,
    auto: bool,
    exclusions: Vec<String>,
    backups: Vec<Backup>,
    drive_connected: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupDone {
    /// Whether the saves had changed since the last backup.
    changed: bool,
    cloud: CloudResult,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "state", content = "error")]
pub enum CloudResult {
    Off,
    Sent,
    Failed(String),
}

/// What came of a restore, or what the user has to decide first.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum Restored {
    Done,
    Same,
    /// The saves of this PC were written after the backup.
    #[serde(rename_all = "camelCase")]
    Newer { current: Option<i64>, backup: Option<i64> },
    /// No folder was picked on this PC yet; these are where the backup says they go.
    NeedsFolder { folders: Vec<String> },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveStatus {
    has_client: bool,
    has_personal_client: bool,
    broker_available: bool,
    using_shared_broker: bool,
    connected: bool,
    account: Option<String>,
}

fn broker_origin(url: &str) -> String {
    if let Ok(parsed) = reqwest::Url::parse(url.trim()) {
        let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
        let port = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
        return format!("{}://{host}{port}", parsed.scheme().to_ascii_lowercase());
    }
    url.trim().trim_end_matches('/').to_ascii_lowercase()
}

fn err_str(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

fn sanitize_exclusions(exclusions: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in exclusions {
        let cleaned: String = raw
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>()
            .trim()
            .chars()
            .take(MAX_EXCLUSION_CHARS)
            .collect();
        let cleaned = cleaned.trim().to_string();
        if cleaned.is_empty() {
            continue;
        }
        if seen.insert(cleaned.to_lowercase()) {
            out.push(cleaned);
            if out.len() >= MAX_EXCLUSIONS {
                break;
            }
        }
    }
    out
}

fn game_key(game: &GameRecord) -> String {
    let platform = if game.provider == GameProviderId::Emulator { game.platform_id.as_str() } else { "pc" };
    let plain: String = game.title.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    let title = if plain.is_empty() { &game.title } else { &plain };
    format!("{:x}", Sha256::digest(format!("{platform}|{title}")))[..24].to_string()
}

fn install_dir(game: &GameRecord) -> Option<PathBuf> {
    // An emulator's "install" is the ROM or the emulator, not the game.
    if game.provider == GameProviderId::Emulator {
        return None;
    }
    let dir = game.install_dir.as_ref().map(PathBuf::from).or_else(|| Path::new(game.executable_path.as_ref()?).parent().map(Path::to_path_buf))?;
    (dir.is_absolute() && dir.parent().is_some()).then_some(dir)
}

fn places() -> Result<Places> {
    Places::of_this_pc(providers::steam::get_steam_path())
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.windows_folders")))
}

fn pc_name() -> String {
    std::env::var("COMPUTERNAME").ok().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Este PC".into())
}

impl Saves {
    pub fn new(db: Arc<Database>, vault: Arc<SecretVault>, sessions: Arc<SessionManager>, app_data: &Path) -> Result<Self> {
        Ok(Self {
            db,
            vault,
            sessions,
            app_data: app_data.to_path_buf(),
            store: app_data.join("save-backups"),
            drive: Drive::new(Default::default())?,
            busy: Mutex::default(),
            config_lock: Mutex::default(),
            auth_lock: Mutex::default(),
            uploading: Default::default(),
            cancel_login: Default::default(),
            login_gen: AtomicU64::new(0),
            broker_probe: Mutex::new(None),
        })
    }

    fn config(&self) -> Result<Config> {
        Ok(self.db.get_kv(CONFIG_KEY)?.unwrap_or_default())
    }

    fn change<T>(&self, f: impl FnOnce(&mut Config) -> T) -> Result<T> {
        let _guard = self.config_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut config = self.config()?;
        let out = f(&mut config);
        self.db.set_kv(CONFIG_KEY, &config)?;
        Ok(out)
    }

    fn pc_id(&self) -> Result<String> {
        self.change(|c| {
            if c.pc_id.is_empty() {
                c.pc_id = uuid::Uuid::new_v4().to_string();
            }
            c.pc_id.clone()
        })
    }

    fn game(&self, id: &str) -> Result<GameRecord> {
        self.db
            .get_game(id)?
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.game_not_found")))
    }

    fn saves_of(&self, game: &GameRecord) -> Result<GameSaves> {
        Ok(self.config()?.games.remove(&game_key(game)).unwrap_or_default())
    }

    fn store_of(&self, game: &GameRecord) -> PathBuf {
        self.store.join(game_key(game))
    }

    fn check(&self, game: &GameRecord, folders: &[PathBuf]) -> Result<()> {
        let places = places()?;
        for (i, folder) in folders.iter().enumerate() {
            places.check(folder, install_dir(game).as_deref(), &self.app_data).map_err(|e| anyhow!(e))?;
            if folders[..i].iter().any(|f| overlap(f, folder)) {
                bail!("{}", crate::i18n::msg("err.saves.folder_overlap"));
            }
        }
        Ok(())
    }

    fn preview_for(&self, game: &GameRecord) -> Result<backup::Preview> {
        let saves = self.saves_of(game)?;
        let folders: Vec<PathBuf> = saves.folders.into_iter().map(PathBuf::from).collect();
        if folders.is_empty() {
            bail!("{}", crate::i18n::msg("err.saves.pick_folder_first"));
        }
        self.check(game, &folders)?;
        backup::preview_with_exclusions(&folders, &saves.exclusions)
    }

    fn set_folders_for(&self, game: &GameRecord, folders: Vec<String>, auto: bool) -> Result<()> {
        if folders.len() > MAX_FOLDERS {
            bail!(
                "{}",
                crate::i18n::msg_params("err.saves.max_folders", serde_json::json!({ "max": MAX_FOLDERS }))
            );
        }
        let paths: Vec<PathBuf> = folders.iter().map(PathBuf::from).collect();
        self.check(game, &paths)?;
        let exclusions = self.saves_of(game)?.exclusions;
        backup::stats_with_exclusions(&paths, &exclusions)?;
        self.change(|c| {
            let key = game_key(game);
            let existing_exclusions = c.games.get(&key).map(|g| g.exclusions.clone()).unwrap_or_default();
            if folders.is_empty() && existing_exclusions.is_empty() {
                c.games.remove(&key);
            } else {
                let effective_auto = !folders.is_empty() && auto;
                c.games.insert(
                    key,
                    GameSaves { folders, auto: effective_auto, exclusions: existing_exclusions },
                );
            }
        })
    }

    fn set_exclusions_for(&self, game: &GameRecord, exclusions: Vec<String>) -> Result<Vec<String>> {
        let clean = sanitize_exclusions(exclusions);
        let saved = clean.clone();
        self.change(|c| {
            let key = game_key(game);
            let entry = c.games.entry(key.clone()).or_default();
            entry.exclusions = clean;
            if entry.folders.is_empty() && entry.exclusions.is_empty() {
                c.games.remove(&key);
            }
        })?;
        Ok(saved)
    }

    /// Backs up what changed. `Ok(false)` when the last backup already has it.
    fn back_up(&self, game: &GameRecord, reason: Reason) -> Result<bool> {
        let _busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        let _save_guard = self.sessions.begin_save_op(game, &self.db, "guardar")?;
        let saves = self.saves_of(game)?;
        let folders: Vec<PathBuf> = saves.folders.into_iter().map(PathBuf::from).collect();
        self.back_up_folders(game, &folders, &saves.exclusions, reason)
    }

    fn back_up_folders(&self, game: &GameRecord, folders: &[PathBuf], exclusions: &[String], reason: Reason) -> Result<bool> {
        if folders.is_empty() {
            bail!("{}", crate::i18n::msg("err.saves.pick_folder_first"));
        }
        self.check(game, folders)?;
        let (places, install) = (places()?, install_dir(game));
        let portable = folders.iter().map(|f| places.portable(f, install.as_deref())).collect();
        let store = self.store_of(game);
        let last = backup::list(&store).into_iter().find(|b| reason == Reason::BeforeRestore || b.reason != Reason::BeforeRestore);
        let header = Header { title: &game.title, pc: &pc_name(), reason };
        Ok(backup::create_with_exclusions(&store, &header, folders, portable, last.as_ref().map(|b| b.hash.as_str()), exclusions)?.is_some())
    }

    /// Restores the backup in `file`, a copy that this function may use up.
    fn put_back(&self, game: &GameRecord, file: &Path, overwrite_newer: bool) -> Result<Restored> {
        let _busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        let _save_guard = self.sessions.begin_save_op(game, &self.db, "restaurar")?;
        let chosen = backup::read(file)?;
        let (places, install) = (places()?, install_dir(game));
        let saves = self.saves_of(game)?;
        let exclusions = saves.exclusions;
        let folders: Vec<PathBuf> = saves.folders.into_iter().map(PathBuf::from).collect();
        if folders.is_empty() {
            let there: Option<Vec<PathBuf>> = chosen.folders.iter().map(|p| places.on_this_pc(p, install.as_deref())).collect();
            let there = there
                .filter(|f| !f.is_empty() && self.check(game, f).is_ok())
                .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.pick_folder_pc")))?;
            return Ok(Restored::NeedsFolder { folders: there.iter().map(|f| f.to_string_lossy().into_owned()).collect() });
        }
        self.check(game, &folders)?;
        let targets: Option<Vec<PathBuf>> = if folders.len() == 1 && chosen.folders.len() == 1 {
            Some(folders)
        } else {
            chosen.folders.iter().map(|p| folders.iter().find(|f| places.portable(f, install.as_deref()).eq_ignore_ascii_case(p)).cloned()).collect()
        };
        let targets = targets.ok_or_else(|| {
            anyhow!(crate::i18n::msg_params(
                "err.saves.folder_mismatch",
                serde_json::json!({ "folders": chosen.folders.join(", ") })
            ))
        })?;
        let now = backup::stats_with_exclusions(&targets, &exclusions)?;
        if now.files > 0 {
            if backup::current_hash_with_exclusions(&targets, &exclusions)? == chosen.hash {
                return Ok(Restored::Same);
            }
            if now.newest > chosen.stats.newest && !overwrite_newer {
                return Ok(Restored::Newer { current: now.newest, backup: chosen.stats.newest });
            }
            // Without a copy of the exact target folders about to be swapped, nothing is replaced.
            self.back_up_folders(game, &targets, &exclusions, Reason::BeforeRestore)?;
        }
        backup::restore_with_exclusions(file, &targets, &exclusions)?;
        Ok(Restored::Done)
    }

    fn has_personal_client(&self) -> bool {
        self.vault.has_secret(CLIENT_ID) && self.vault.has_secret(CLIENT_SECRET)
    }

    fn shared_broker_url(&self) -> Option<String> {
        let settings = self.db.get_settings();
        crate::scrapers::metadata_proxy::resolve_proxy_base_url(&settings)
    }

    async fn is_broker_available(&self) -> bool {
        let Some(url) = self.shared_broker_url() else {
            return false;
        };
        if let Some((cached_url, at, ok)) = self.broker_probe.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            if *cached_url == url && at.elapsed() < std::time::Duration::from_secs(60) {
                return *ok;
            }
        }
        match self.drive.broker_config(&url).await {
            Ok(opt) => {
                let ok = opt.is_some();
                *self.broker_probe.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some((url, std::time::Instant::now(), ok));
                ok
            }
            // Never cache transient network/5xx errors as permanent broker unavailability.
            Err(_) => false,
        }
    }

    fn bound_broker_url(&self, cfg: &Config) -> Option<String> {
        if !cfg.using_broker {
            return None;
        }
        let bound = cfg.broker_url.as_deref().map(str::trim).filter(|s| !s.is_empty())?;
        let current = self.shared_broker_url()?;
        (broker_origin(bound) == broker_origin(&current)).then(|| bound.to_string())
    }

    fn credentials(&self) -> Result<Option<Credentials>> {
        let _guard = self.auth_lock.lock().unwrap_or_else(|e| e.into_inner());
        let get = |k: &str| self.vault.get_secret(k).map(|v| v.unwrap_or_default().trim().to_string());
        let refresh = get(REFRESH_TOKEN)?;
        if refresh.is_empty() {
            return Ok(None);
        }
        let cfg = self.config().unwrap_or_default();
        if cfg.using_broker {
            let Some(broker) = self.bound_broker_url(&cfg) else {
                return Ok(None);
            };
            return Ok(Some(Credentials {
                client_id: String::new(),
                client_secret: String::new(),
                refresh_token: refresh,
                broker_url: Some(broker),
            }));
        }
        let who = Credentials {
            client_id: get(CLIENT_ID)?,
            client_secret: get(CLIENT_SECRET)?,
            refresh_token: refresh,
            broker_url: None,
        };
        Ok((!who.client_id.is_empty() && !who.client_secret.is_empty()).then_some(who))
    }

    fn connected(&self) -> bool {
        if !self.vault.has_secret(REFRESH_TOKEN) {
            return false;
        }
        let cfg = self.config().unwrap_or_default();
        if cfg.using_broker {
            self.bound_broker_url(&cfg).is_some()
        } else {
            self.has_personal_client()
        }
    }

    /// Forgets a connection that Google no longer accepts, only if it is still the active token.
    fn noticed<T>(&self, used_refresh: &str, result: Result<T>) -> Result<T> {
        if result.as_ref().err().is_some_and(|e| e.downcast_ref::<Expired>().is_some()) {
            let _guard = self.auth_lock.lock().unwrap_or_else(|e| e.into_inner());
            if self.vault.get_secret(REFRESH_TOKEN).ok().flatten().as_deref() == Some(used_refresh) {
                let _ = self.vault.set_secret(REFRESH_TOKEN, "");
                let _ = self.change(|c| {
                    c.account = None;
                    c.using_broker = false;
                    c.broker_url = None;
                });
                self.drive.clear_cache();
            }
        }
        result
    }

    /// Sends the last backup, unless this PC already sent it.
    async fn send_last(&self, game: &GameRecord) -> CloudResult {
        let who = match self.credentials() {
            Ok(Some(who)) => who,
            Ok(None) => return CloudResult::Off,
            Err(e) => return CloudResult::Failed(err_str(e)),
        };
        let sent = async {
            let _one = self.uploading.lock().await;
            let store = self.store_of(game);
            let Some(last) = backup::list(&store).into_iter().find(|b| b.reason != Reason::BeforeRestore) else { return Ok(CloudResult::Off) };
            let (key, pc_id) = (game_key(game), self.pc_id()?);
            let there = self.drive.list(&who, &key).await?;
            let mine = there.iter().filter(|b| b.pc_id == pc_id);
            if mine.clone().next().is_some_and(|b| b.hash == last.hash) {
                return Ok(CloudResult::Sent);
            }
            let when = chrono::DateTime::from_timestamp_millis(last.created_at).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %Hh%M").to_string()).unwrap_or_default();
            let label = Label {
                name: format!("{} - {when} - {}.zip", clean_name(&game.title, "Jogo"), last.pc),
                game: &key,
                pc: &last.pc,
                pc_id: &pc_id,
                created_at: last.created_at,
                newest: last.stats.newest,
                hash: &last.hash,
            };
            self.drive.upload(&who, &store.join(&last.id), &label).await?;
            // Only this PC's old ones: another PC looks after its own.
            for old in mine.skip(KEEP - 1) {
                let _ = self.drive.delete(&who, &old.id).await;
            }
            Ok(CloudResult::Sent)
        };
        let result = sent.await;
        self.noticed(&who.refresh_token, result).unwrap_or_else(|e| CloudResult::Failed(err_str(e)))
    }
}

/// After a game closes: backs up its saves when the user turned that on for it.
pub fn after_session(app: &AppHandle, game: &GameRecord) {
    let Some(state) = app.try_state::<AppState>() else { return };
    let saves = state.saves.clone();
    if !saves.saves_of(game).is_ok_and(|s| s.auto && !s.folders.is_empty()) {
        return;
    }
    let (app, game) = (app.clone(), game.clone());
    tauri::async_runtime::spawn(async move {
        // Some games write the last save while they close.
        let mut result = Ok(false);
        for wait in [5, 20, 60] {
            tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
            let (s, g) = (saves.clone(), game.clone());
            result = match tauri::async_runtime::spawn_blocking(move || s.back_up(&g, Reason::Auto)).await {
                Ok(r) => r,
                Err(e) => Err(e.into()),
            };
            if result.is_ok() {
                break;
            }
        }
        let (changed, error, cloud) = match result {
            Ok(changed) => (changed, None, saves.send_last(&game).await),
            Err(e) => (false, Some(err_str(e)), CloudResult::Off),
        };
        let _ = app.emit("save-backup", serde_json::json!({ "title": game.title, "changed": changed, "error": error, "cloud": cloud }));
    });
}

/// Runs disk work off the UI thread.
async fn blocking<T: Send + 'static>(state: &State<'_, AppState>, f: impl FnOnce(&Saves) -> Result<T> + Send + 'static) -> Result<T, String> {
    let saves = state.saves.clone();
    tauri::async_runtime::spawn_blocking(move || f(&saves)).await.map_err(err_str)?.map_err(err_str)
}

#[tauri::command]
pub async fn saves_state(state: State<'_, AppState>, game_id: String) -> Result<SavesView, String> {
    blocking(&state, move |s| {
        let game = s.game(&game_id)?;
        let saves = s.saves_of(&game)?;
        let exclusions = saves.exclusions;
        let folders = saves
            .folders
            .into_iter()
            .map(|path| match backup::stats_with_exclusions(&[PathBuf::from(&path)], &exclusions) {
                Ok(stats) => FolderView { path, stats: Some(stats), error: None },
                Err(e) => FolderView { path, stats: None, error: Some(err_str(e)) },
            })
            .collect();
        Ok(SavesView {
            folders,
            auto: saves.auto,
            exclusions,
            backups: backup::list(&s.store_of(&game)),
            drive_connected: s.connected(),
        })
    })
    .await
}

#[tauri::command]
pub async fn preview_saves(state: State<'_, AppState>, game_id: String) -> Result<backup::Preview, String> {
    blocking(&state, move |s| {
        let game = s.game(&game_id)?;
        s.preview_for(&game)
    })
    .await
}

#[tauri::command]
pub async fn save_suggestions(state: State<'_, AppState>, game_id: String) -> Result<Vec<Suggestion>, String> {
    blocking(&state, move |s| {
        let game = s.game(&game_id)?;
        if game.provider == GameProviderId::Emulator {
            // The saves are the emulator's: only the user knows the folder.
            return Ok(vec![]);
        }
        let hints = GameHints {
            title: game.title.clone(),
            developer: game.developer.clone(),
            install: install_dir(&game),
            exe_stem: game.executable_path.as_ref().and_then(|p| Path::new(p).file_stem()).map(|s| s.to_string_lossy().into_owned()),
            steam_app: (game.provider == GameProviderId::Steam).then(|| game.provider_game_id.clone()),
        };
        Ok(suggest(&places()?, &hints, &s.app_data))
    })
    .await
}

#[tauri::command]
pub async fn set_save_folders(state: State<'_, AppState>, game_id: String, folders: Vec<String>, auto: bool) -> Result<(), String> {
    blocking(&state, move |s| {
        let game = s.game(&game_id)?;
        s.set_folders_for(&game, folders, auto)
    })
    .await
}

#[tauri::command]
pub async fn set_save_exclusions(state: State<'_, AppState>, game_id: String, exclusions: Vec<String>) -> Result<Vec<String>, String> {
    blocking(&state, move |s| {
        let game = s.game(&game_id)?;
        s.set_exclusions_for(&game, exclusions)
    })
    .await
}

#[tauri::command]
pub async fn backup_saves(state: State<'_, AppState>, game_id: String) -> Result<BackupDone, String> {
    let (game, changed) = blocking(&state, move |s| {
        let game = s.game(&game_id)?;
        let changed = s.back_up(&game, Reason::Manual)?;
        Ok((game, changed))
    })
    .await?;
    Ok(BackupDone { changed, cloud: state.saves.send_last(&game).await })
}

#[tauri::command]
pub async fn cloud_saves(state: State<'_, AppState>, game_id: String) -> Result<Vec<CloudBackup>, String> {
    let saves = &state.saves;
    let key = game_key(&saves.game(&game_id).map_err(err_str)?);
    let Some(who) = saves.credentials().map_err(err_str)? else { return Ok(vec![]) };
    saves.noticed(&who.refresh_token, saves.drive.list(&who, &key).await).map_err(err_str)
}

#[tauri::command]
pub async fn restore_saves(state: State<'_, AppState>, game_id: String, backup_id: String, cloud: bool, overwrite_newer: bool) -> Result<Restored, String> {
    let saves = state.saves.clone();
    let game = saves.game(&game_id).map_err(err_str)?;
    // A copy: making room for the safety backup may remove the one being restored.
    let copy = saves.store.join(format!("restaurar-{}.tmp", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&saves.store).map_err(err_str)?;
    let ready = async {
        if cloud {
            let who = saves
                .credentials()?
                .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.drive_not_connected")))?;
            return saves.noticed(&who.refresh_token, saves.drive.download(&who, &backup_id, &copy).await);
        }
        if !valid_id(backup_id.strip_suffix(".zip").unwrap_or_default()) {
            bail!("{}", crate::i18n::msg("err.saves.invalid_backup"));
        }
        tokio::fs::copy(saves.store_of(&game).join(&backup_id), &copy)
            .await
            .map_err(|_| anyhow!(crate::i18n::msg("err.saves.backup_not_found")))?;
        Ok(())
    };
    let result = match ready.await {
        Ok(()) => {
            let file = copy.clone();
            blocking(&state, move |s| s.put_back(&game, &file, overwrite_newer)).await
        }
        Err(e) => Err(err_str(e)),
    };
    let _ = std::fs::remove_file(copy);
    result
}

async fn status_async(saves: &Saves) -> DriveStatus {
    let connected = saves.connected();
    let has_personal = saves.has_personal_client();
    let broker_available = if has_personal { false } else { saves.is_broker_available().await };
    let cfg = saves.config().ok();
    let using_shared_broker = if connected {
        cfg.as_ref().is_some_and(|c| c.using_broker)
    } else {
        !has_personal && broker_available
    };
    DriveStatus {
        has_client: has_personal || broker_available,
        has_personal_client: has_personal,
        broker_available,
        using_shared_broker,
        connected,
        account: cfg.and_then(|c| c.account).filter(|_| connected),
    }
}

#[tauri::command]
pub async fn drive_status(state: State<'_, AppState>) -> Result<DriveStatus, String> {
    Ok(status_async(&state.saves).await)
}

#[tauri::command]
pub async fn connect_drive(state: State<'_, AppState>) -> Result<DriveStatus, String> {
    let saves = &state.saves;
    let secret = |k: &str| saves.vault.get_secret(k).map(|v| v.unwrap_or_default().trim().to_string()).map_err(err_str);
    let (personal_id, personal_secret) = (secret(CLIENT_ID)?, secret(CLIENT_SECRET)?);
    let use_broker = personal_id.is_empty() || personal_secret.is_empty();
    let mut who = if use_broker {
        let Some(broker) = saves.shared_broker_url() else {
            return Err(crate::i18n::msg("err.saves.drive_needs_config"));
        };
        Credentials {
            client_id: String::new(),
            client_secret: String::new(),
            refresh_token: String::new(),
            broker_url: Some(broker),
        }
    } else {
        Credentials {
            client_id: personal_id,
            client_secret: personal_secret,
            refresh_token: String::new(),
            broker_url: None,
        }
    };
    let locale = crate::i18n::resolve_locale(&saves.db.get_settings().language);
    let my_gen = saves.login_gen.fetch_add(1, Ordering::SeqCst) + 1;
    saves.cancel_login.notify_waiters();
    let account = tokio::select! {
        r = async {
            who.refresh_token = saves.drive.connect_with_locale(&who, locale, system::open::open_target).await?;
            // Also proves that the Drive API is on before saying "connected".
            saves.drive.account(&who).await
        } => r.map_err(err_str)?,
        () = saves.cancel_login.notified() => return Err(crate::i18n::msg("err.saves.login_canceled")),
    };
    {
        let _guard = saves.auth_lock.lock().unwrap_or_else(|e| e.into_inner());
        if saves.login_gen.load(Ordering::SeqCst) != my_gen {
            return Err(crate::i18n::msg("err.saves.login_canceled"));
        }
        saves.vault.set_secret(REFRESH_TOKEN, &who.refresh_token).map_err(err_str)?;
        saves.change(|c| {
            c.account = Some(account);
            c.using_broker = use_broker;
            c.broker_url = if use_broker { who.broker_url.clone() } else { None };
        }).map_err(err_str)?;
    }
    Ok(status_async(saves).await)
}

#[tauri::command]
pub fn cancel_drive(state: State<'_, AppState>) {
    state.saves.login_gen.fetch_add(1, Ordering::SeqCst);
    state.saves.cancel_login.notify_waiters();
}

/// Forgets the account on this PC only. Backups in Google Drive and other PCs using the same
/// OAuth project keep working (we do not call Google's global `/revoke` endpoint).
#[tauri::command]
pub async fn disconnect_drive(state: State<'_, AppState>) -> Result<DriveStatus, String> {
    let saves = &state.saves;
    saves.login_gen.fetch_add(1, Ordering::SeqCst);
    saves.cancel_login.notify_waiters();
    {
        let _guard = saves.auth_lock.lock().unwrap_or_else(|e| e.into_inner());
        saves.vault.set_secret(REFRESH_TOKEN, "").map_err(err_str)?;
        saves.change(|c| {
            c.account = None;
            c.using_broker = false;
            c.broker_url = None;
        }).map_err(err_str)?;
        saves.drive.clear_cache();
    }
    Ok(status_async(saves).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_game_has_one_key_on_every_store_and_pc() {
        let game = |provider, platform: &str, title: &str| GameRecord { provider, platform_id: platform.into(), title: title.into(), ..Default::default() };
        let a = game_key(&game(GameProviderId::Steam, "steam", "Nave: Livre™"));
        assert_eq!(a, game_key(&game(GameProviderId::Epic, "epic", "nave livre")));
        assert_ne!(a, game_key(&game(GameProviderId::Emulator, "ps2", "Nave Livre")));
        assert_eq!(a.len(), 24);
    }

    #[test]
    fn stale_expired_does_not_wipe_a_newer_connection() {
        let dir = std::env::temp_dir().join(format!("friendo-saves-auth-{}", uuid::Uuid::new_v4()));
        let db = Arc::new(Database::open(&dir).unwrap());
        let vault = Arc::new(SecretVault::new(dir.clone()));
        let sessions = Arc::new(SessionManager::new());
        let saves = Saves::new(db, vault.clone(), sessions, &dir).unwrap();
        vault.set_secret(CLIENT_ID, "cid").unwrap();
        vault.set_secret(REFRESH_TOKEN, "R2").unwrap();

        let stale: Result<()> = Err(Expired.into());
        assert!(saves.noticed("R1", stale).is_err());
        assert_eq!(vault.get_secret(REFRESH_TOKEN).unwrap().as_deref(), Some("R2"), "newer token R2 must survive stale R1 error");

        let current: Result<()> = Err(Expired.into());
        assert!(saves.noticed("R2", current).is_err());
        assert!(vault.get_secret(REFRESH_TOKEN).unwrap().is_none(), "matching token R2 must be cleared");

        drop(saves);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn broker_refresh_token_is_bound_to_authorizing_origin() {
        let dir = std::env::temp_dir().join(format!("friendo-saves-broker-{}", uuid::Uuid::new_v4()));
        let db = Arc::new(Database::open(&dir).unwrap());
        let vault = Arc::new(SecretVault::new(dir.clone()));
        let sessions = Arc::new(SessionManager::new());
        let saves = Saves::new(db.clone(), vault.clone(), sessions, &dir).unwrap();

        let mut settings = db.get_settings();
        settings.shared_metadata_proxy_enabled = true;
        settings.shared_metadata_proxy_url = "https://broker-a.example".into();
        db.save_settings(&settings).unwrap();

        vault.set_secret(REFRESH_TOKEN, "tok-from-a").unwrap();
        saves.change(|c| {
            c.account = Some("gamer@example.com".into());
            c.using_broker = true;
            c.broker_url = Some("https://broker-a.example".into());
        }).unwrap();

        assert!(saves.connected());
        assert_eq!(saves.credentials().unwrap().unwrap().broker_url.as_deref(), Some("https://broker-a.example"));

        // Switching the proxy URL to a different origin must refuse to reuse broker A's token.
        settings.shared_metadata_proxy_url = "https://broker-b.example".into();
        db.save_settings(&settings).unwrap();
        assert!(!saves.connected());
        assert!(saves.credentials().unwrap().is_none());

        drop(saves);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn exclusions_are_sanitized_persisted_and_preserved_when_changing_folders() {
        let dir = std::env::temp_dir().join(format!("friendo-saves-excl-{}", uuid::Uuid::new_v4()));
        let app_dir = dir.join("app");
        let folder_a = dir.join("saves_a");
        let folder_b = dir.join("saves_b");
        std::fs::create_dir_all(folder_a.join("screenshots")).unwrap();
        std::fs::create_dir_all(&folder_b).unwrap();
        std::fs::write(folder_a.join("slot1.sav"), "progresso").unwrap();
        std::fs::write(folder_a.join("part1.replay"), "replay").unwrap();
        std::fs::write(folder_a.join("screenshots/shot.png"), "img").unwrap();
        std::fs::write(folder_b.join("slot2.sav"), "progresso-b").unwrap();

        let db = Arc::new(Database::open(&app_dir).unwrap());
        let vault = Arc::new(SecretVault::new(app_dir.clone()));
        let sessions = Arc::new(SessionManager::new());
        let saves = Saves::new(db, vault, sessions, &app_dir).unwrap();
        let game = GameRecord { provider: GameProviderId::Manual, platform_id: "pc".into(), title: "Excl Teste".into(), ..Default::default() };

        // Sanitization: trim, drop empty, deduplicate case-insensitively, cap length & count.
        let mut noisy = vec![
            "   ".into(),
            " *.replay ".into(),
            "*.REPLAY".into(),
            "a".repeat(160),
        ];
        for i in 0..40 {
            noisy.push(format!("pat-{i}"));
        }
        let clean = saves.set_exclusions_for(&game, noisy).unwrap();
        assert_eq!(clean.len(), MAX_EXCLUSIONS);
        assert_eq!(clean[0], "*.replay");
        assert_eq!(clean[1].chars().count(), MAX_EXCLUSION_CHARS);

        // Save simple custom exclusions and ensure set_folders_for preserves them.
        let saved = saves
            .set_exclusions_for(&game, vec![" *.replay ".into(), "screenshots".into(), "SCREENSHOTS".into(), "".into()])
            .unwrap();
        assert_eq!(saved, vec!["*.replay", "screenshots"]);

        saves.set_folders_for(&game, vec![folder_a.to_string_lossy().into_owned()], true).unwrap();
        let loaded = saves.saves_of(&game).unwrap();
        assert_eq!(loaded.exclusions, vec!["*.replay", "screenshots"]);
        assert!(loaded.auto);

        let preview = saves.preview_for(&game).unwrap();
        assert_eq!(preview.files, 1);
        assert_eq!(preview.ignored_custom_files, 2);
        assert_eq!(preview.sample_files, vec!["slot1.sav"]);

        // Switching folders must keep exclusions intact.
        saves.set_folders_for(&game, vec![folder_b.to_string_lossy().into_owned()], false).unwrap();
        let after_swap = saves.saves_of(&game).unwrap();
        assert_eq!(after_swap.exclusions, vec!["*.replay", "screenshots"]);
        assert!(!after_swap.auto);

        // Clearing folders preserves exclusions until exclusions themselves are cleared.
        saves.set_folders_for(&game, vec![], false).unwrap();
        assert_eq!(saves.saves_of(&game).unwrap().exclusions, vec!["*.replay", "screenshots"]);
        assert!(saves.set_exclusions_for(&game, vec![]).unwrap().is_empty());
        assert!(!saves.config().unwrap().games.contains_key(&game_key(&game)));

        drop(saves);
        let _ = std::fs::remove_dir_all(dir);
    }
}
