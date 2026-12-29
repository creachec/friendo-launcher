//! Native PC Recompilations & Decompilations manager.
//!
//! - Catalog is embedded from `src-tauri/data/recomps.json` and tolerates `null` or missing
//!   fields everywhere.
//! - Packages are ONLY downloaded from `https://github.com/<repo>/releases/download/...`
//!   matching the embedded catalog entry's `repo`, with SHA-256 `digest` checked whenever the
//!   GitHub Releases API supplies one.
//! - Reuses `downloads/net.rs`, `downloads/http.rs`, `downloads/files.rs`, and
//!   `downloads/extract.rs` for SSRF-safe HTTP, resumable downloads, safe filenames, disk-space
//!   checks, and safe extraction.
//! - Game copies / ROMs always belong to the user: the launcher never links to or searches for
//!   ROMs; `set_recomp_rom` only validates and hashes a user-provided local file/folder.
//! - `uninstall_recomp` only deletes folders created by this app (verified by canonical root
//!   containment and `.friendo-recomp.json` marker) and never deletes user saves or ROMs.

pub mod hash;
pub mod mods;

use crate::db::Database;
use crate::downloads::extract::{self, Percent};
use crate::downloads::files;
use crate::downloads::http::{self, Part, Progress};
use crate::downloads::net::Net;
use crate::models::{GameProviderId, GameRecord};
use crate::providers::{loose, win_util};
use crate::system::updater::is_newer_semver;
use anyhow::{anyhow, bail, Context, Result};
use regex::Regex;
use reqwest::Url;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio_util::sync::CancellationToken;
use walkdir::WalkDir;

pub const EMBEDDED_RECOMPS_JSON: &str = include_str!("../../data/recomps.json");
pub const RECOMP_PROGRESS_EVENT: &str = "recomp-progress";
const RECOMPS_STATE_KEY: &str = "recomps_state_v1";
const MARKER_FILE: &str = ".friendo-recomp.json";
const MARKER_MAGIC: &str = "friendo-recomp-v1";
const RELEASE_CACHE_TTL: Duration = Duration::from_secs(600);

/// Folder names inside a recomp install directory that may hold user saves and must never be
/// deleted during uninstall or update.
const PRESERVED_SAVE_DIRS: &[&str] = &[
    "save",
    "saves",
    "savedata",
    "savegames",
    "save_data",
    "user",
];

/// Save file extensions at the root of a recomp install directory that must never be deleted
/// during uninstall (e.g. `default.sav` written next to the executable by libultraship ports).
const PRESERVED_SAVE_EXTS: &[&str] = &[
    "sav", "srm", "eep", "fla", "sra", "mpk", "save", "dsv", "gci", "mcr", "ps2",
];

fn null_as_default<'de, D, T>(d: D) -> std::result::Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

fn deserialize_opt_u64_lenient<'de, D>(d: D) -> std::result::Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(d)?;
    match val {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(n)) => Ok(n.as_u64()),
        Some(serde_json::Value::String(s)) => Ok(s.trim().parse::<u64>().ok()),
        _ => Ok(None),
    }
}

fn deserialize_opt_u32_lenient<'de, D>(d: D) -> std::result::Result<Option<u32>, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(d)?;
    match val {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(n)) => Ok(n.as_u64().and_then(|v| u32::try_from(v).ok())),
        Some(serde_json::Value::String(s)) => Ok(s.trim().parse::<u32>().ok()),
        _ => Ok(None),
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalizedText {
    #[serde(rename = "pt-BR", alias = "ptBr")]
    pub pt_br: Option<String>,
    pub en: Option<String>,
    #[serde(skip)]
    pub fallback: Option<String>,
}

impl LocalizedText {
    pub fn resolve(&self, locale: &str) -> Option<String> {
        let pick = if crate::i18n::is_english(locale) {
            self.en.as_deref().or(self.pt_br.as_deref()).or(self.fallback.as_deref())
        } else {
            self.pt_br.as_deref().or(self.en.as_deref()).or(self.fallback.as_deref())
        };
        pick.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
    }
}

fn deserialize_needs_text<'de, D>(d: D) -> std::result::Result<Option<LocalizedText>, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(d)?;
    match val {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) => {
            let trimmed = s.trim().to_string();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(LocalizedText {
                    pt_br: None,
                    en: None,
                    fallback: Some(trimmed),
                }))
            }
        }
        Some(serde_json::Value::Object(map)) => {
            let pt = map
                .get("pt-BR")
                .or_else(|| map.get("ptBr"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let en = map.get("en").and_then(|v| v.as_str()).map(|s| s.to_string());
            Ok(Some(LocalizedText {
                pt_br: pt,
                en,
                fallback: None,
            }))
        }
        _ => Ok(None),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RomHashSpec {
    #[serde(deserialize_with = "null_as_default")]
    pub algo: String,
    #[serde(deserialize_with = "null_as_default")]
    pub value: String,
}

fn deserialize_rom_hashes<'de, D>(d: D) -> std::result::Result<Vec<RomHashSpec>, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Option::<Vec<serde_json::Value>>::deserialize(d)?;
    let Some(arr) = val else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in arr {
        match item {
            serde_json::Value::Object(map) => {
                let algo = map
                    .get("algo")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                let value = map
                    .get("value")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                if !algo.is_empty() && !value.is_empty() {
                    out.push(RomHashSpec { algo, value });
                }
            }
            serde_json::Value::String(s) => {
                let trimmed = s.trim();
                if let Some((algo, val)) = trimmed.split_once(':') {
                    let a = algo.trim().to_ascii_lowercase();
                    let v = val.trim().to_ascii_lowercase();
                    if !a.is_empty() && !v.is_empty() {
                        out.push(RomHashSpec { algo: a, value: v });
                    }
                } else if !trimmed.is_empty() {
                    let inferred = match trimmed.len() {
                        8 => "crc32",
                        32 => "md5",
                        40 => "sha1",
                        64 => "sha256",
                        _ => continue,
                    };
                    out.push(RomHashSpec {
                        algo: inferred.into(),
                        value: trimmed.to_ascii_lowercase(),
                    });
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

fn deserialize_string_vec_lenient<'de, D>(d: D) -> std::result::Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Option::<Vec<serde_json::Value>>::deserialize(d)?;
    let Some(arr) = val else {
        return Ok(Vec::new());
    };
    Ok(arr
        .into_iter()
        .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .collect())
}

/// Embedded entry from `src-tauri/data/recomps.json` (tolerates `null` on every field).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RecompEntry {
    #[serde(deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(deserialize_with = "null_as_default")]
    pub title: String,
    #[serde(deserialize_with = "null_as_default")]
    pub game: String,
    pub platform: Option<String>,
    #[serde(deserialize_with = "deserialize_opt_u32_lenient")]
    pub year: Option<u32>,
    #[serde(deserialize_with = "deserialize_string_vec_lenient")]
    pub genres: Vec<String>,
    pub developer: Option<String>,
    pub publisher: Option<String>,
    #[serde(deserialize_with = "deserialize_opt_u32_lenient")]
    pub steam_app_id: Option<u32>,
    pub repo: Option<String>,
    pub license: Option<String>,
    pub asset_pattern: Option<String>,
    pub exe: Option<String>,
    pub needs: Option<String>,
    #[serde(deserialize_with = "deserialize_needs_text")]
    pub needs_text: Option<LocalizedText>,
    #[serde(deserialize_with = "deserialize_rom_hashes")]
    pub rom_hashes: Vec<RomHashSpec>,
    pub mods_dir: Option<String>,
    #[serde(deserialize_with = "deserialize_string_vec_lenient")]
    pub mod_extensions: Vec<String>,
    pub thunderstore: Option<String>,
    #[serde(deserialize_with = "deserialize_opt_u64_lenient")]
    pub gamebanana: Option<u64>,
    pub homepage: Option<String>,
    pub checked_tag: Option<String>,
}

/// Persisted local state per recomp ID in SQLite `kv_store`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstalledRecompState {
    pub id: String,
    pub installed: bool,
    pub version: Option<String>,
    pub install_dir: Option<String>,
    pub exe_path: Option<String>,
    pub game_id: Option<String>,
    pub rom_path: Option<String>,
    pub rom_hash: Option<String>,
    pub rom_verified: Option<bool>,
    pub installed_at: Option<i64>,
}

/// Marker written inside the app-created install folder so `uninstall_recomp` only ever
/// removes directories created and owned by Friendo Launcher.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecompMarker {
    marker: String,
    id: String,
    repo: String,
    version: String,
    installed_at: i64,
    game_id: String,
}

/// Public item returned by `recomp_catalog()` and `install_recomp()`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecompCatalogItem {
    pub id: String,
    pub title: String,
    pub game: String,
    pub platform: Option<String>,
    pub year: Option<u32>,
    pub genres: Vec<String>,
    pub developer: Option<String>,
    pub publisher: Option<String>,
    pub steam_app_id: Option<u32>,
    pub repo: Option<String>,
    pub license: Option<String>,
    pub exe: Option<String>,
    pub needs: Option<String>,
    pub needs_text: Option<String>,
    pub rom_hashes: Vec<RomHashSpec>,
    pub mods_dir: Option<String>,
    pub mod_extensions: Vec<String>,
    pub thunderstore: Option<String>,
    pub gamebanana: Option<u64>,
    pub homepage: Option<String>,
    pub checked_tag: Option<String>,
    pub installed: bool,
    pub installed_version: Option<String>,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub install_dir: Option<String>,
    pub exe_path: Option<String>,
    pub game_id: Option<String>,
    pub rom_path: Option<String>,
    pub rom_verified: Option<bool>,
}

/// Event payload for `recomp-progress`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecompProgress {
    pub id: String,
    pub phase: String,
    pub done: u64,
    pub total: Option<u64>,
    pub error: Option<String>,
}

/// Result returned by `set_recomp_rom(id, path)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecompRomResult {
    pub id: String,
    pub path: String,
    pub verified: Option<bool>,
    pub algo: Option<String>,
    pub hash: Option<String>,
    pub expected_hashes: Vec<String>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GitHubReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub digest: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GitHubRelease {
    pub tag_name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub assets: Vec<GitHubReleaseAsset>,
}

#[derive(Clone)]
struct CachedRelease {
    at: Instant,
    tag: String,
}

/// Stateful service owned by `AppState` for Recomp catalog, install, ROM check, uninstall, and mods.
pub struct RecompManager {
    app_data_dir: PathBuf,
    db: Arc<Database>,
    net: Net,
    entries: Vec<RecompEntry>,
    in_flight: Mutex<HashSet<String>>,
    state_lock: Mutex<()>,
    release_cache: Mutex<HashMap<String, CachedRelease>>,
    mods_cache: mods::ThunderstoreCache,
}

struct StagingDirGuard(PathBuf);

impl Drop for StagingDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct InFlightGuard<'a> {
    set: &'a Mutex<HashSet<String>>,
    id: String,
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        self.set
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.id);
    }
}

impl RecompManager {
    pub fn new(db: Arc<Database>, app_data_dir: PathBuf) -> Result<Self> {
        let net = Net::new()?;
        let entries = parse_recomps_json(EMBEDDED_RECOMPS_JSON)?;
        Ok(Self {
            app_data_dir,
            db,
            net,
            entries,
            in_flight: Mutex::new(HashSet::new()),
            state_lock: Mutex::new(()),
            release_cache: Mutex::new(HashMap::new()),
            mods_cache: mods::ThunderstoreCache::default(),
        })
    }

    #[cfg(test)]
    pub fn for_tests(db: Arc<Database>, app_data_dir: PathBuf, entries: Vec<RecompEntry>) -> Self {
        Self {
            app_data_dir,
            db,
            net: Net::for_tests(),
            entries,
            in_flight: Mutex::new(HashSet::new()),
            state_lock: Mutex::new(()),
            release_cache: Mutex::new(HashMap::new()),
            mods_cache: mods::ThunderstoreCache::default(),
        }
    }

    fn acquire_in_flight(&self, id: &str) -> Result<InFlightGuard<'_>> {
        let mut lock = self
            .in_flight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !lock.insert(id.to_string()) {
            bail!("{}", crate::i18n::msg("err.recomp.already_installing"));
        }
        Ok(InFlightGuard {
            set: &self.in_flight,
            id: id.to_string(),
        })
    }

    pub fn recomps_root(&self) -> PathBuf {
        self.app_data_dir.join("recomps")
    }

    pub fn entry(&self, id: &str) -> Result<&RecompEntry> {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.recomp.not_found")))
    }

    pub fn try_load_states(&self) -> Result<HashMap<String, InstalledRecompState>> {
        Ok(self
            .db
            .get_kv::<HashMap<String, InstalledRecompState>>(RECOMPS_STATE_KEY)?
            .unwrap_or_default())
    }

    pub fn load_states(&self) -> HashMap<String, InstalledRecompState> {
        self.try_load_states().unwrap_or_default()
    }

    fn save_states(&self, states: &HashMap<String, InstalledRecompState>) -> Result<()> {
        self.db.set_kv(RECOMPS_STATE_KEY, states)
    }

    fn update_states<F, R>(&self, f: F) -> Result<R>
    where
        F: FnOnce(&mut HashMap<String, InstalledRecompState>) -> Result<R>,
    {
        let _guard = self
            .state_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut states = self.try_load_states()?;
        let out = f(&mut states)?;
        self.save_states(&states)?;
        Ok(out)
    }

    fn verified_installed_state(state: &InstalledRecompState) -> bool {
        if !state.installed {
            return false;
        }
        let Some(dir) = state.install_dir.as_deref() else {
            return false;
        };
        let Some(exe) = state.exe_path.as_deref() else {
            return false;
        };
        Path::new(dir).join(MARKER_FILE).is_file() && Path::new(exe).is_file()
    }

    fn cached_latest_tag(&self, repo: &str) -> Option<String> {
        let guard = self
            .release_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .get(repo)
            .filter(|c| c.at.elapsed() < RELEASE_CACHE_TTL)
            .map(|c| c.tag.clone())
    }

    fn remember_latest_tag(&self, repo: &str, tag: String) {
        self.release_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                repo.to_string(),
                CachedRelease {
                    at: Instant::now(),
                    tag,
                },
            );
    }

    /// Returns the catalog with installed status, version, update flag, and resolved `needsText`.
    pub async fn catalog(&self, check_updates: bool) -> Vec<RecompCatalogItem> {
        let settings = self.db.get_settings();
        let locale = crate::i18n::resolve_locale(&settings.language);
        let states = self.load_states();

        if check_updates {
            for entry in &self.entries {
                let is_inst = states
                    .get(&entry.id)
                    .is_some_and(Self::verified_installed_state);
                if !is_inst {
                    continue;
                }
                if let Some(repo) = entry.repo.as_deref().filter(|r| valid_github_repo(r)) {
                    if self.cached_latest_tag(repo).is_none() {
                        if let Ok(rel) = fetch_github_release(&self.net, repo, entry.checked_tag.as_deref(), entry.asset_pattern.as_deref()).await {
                            self.remember_latest_tag(repo, rel.tag_name);
                        }
                    }
                }
            }
        }

        self.entries
            .iter()
            .map(|e| self.build_catalog_item(e, states.get(&e.id), locale))
            .collect()
    }

    fn build_catalog_item(
        &self,
        entry: &RecompEntry,
        state: Option<&InstalledRecompState>,
        locale: &str,
    ) -> RecompCatalogItem {
        let installed = state.is_some_and(Self::verified_installed_state);
        let installed_version = if installed {
            state.and_then(|s| s.version.clone())
        } else {
            None
        };
        let cached_latest = entry
            .repo
            .as_deref()
            .and_then(|r| self.cached_latest_tag(r));
        let from_checked_tag = cached_latest.is_none();
        let latest_version = cached_latest.or_else(|| entry.checked_tag.clone());
        let update_available = match (installed_version.as_deref(), latest_version.as_deref()) {
            (Some(inst), Some(lat)) => {
                if from_checked_tag {
                    looks_semver(lat) && looks_semver(inst) && is_newer_semver(lat, inst)
                } else {
                    is_tag_newer(lat, inst)
                }
            }
            _ => false,
        };
        let rom_path = state.and_then(|s| s.rom_path.clone());
        let rom_verified = if rom_path.is_some() {
            state.and_then(|s| s.rom_verified)
        } else {
            None
        };

        RecompCatalogItem {
            id: entry.id.clone(),
            title: entry.title.clone(),
            game: entry.game.clone(),
            platform: entry.platform.clone(),
            year: entry.year,
            genres: entry.genres.clone(),
            developer: entry.developer.clone(),
            publisher: entry.publisher.clone(),
            steam_app_id: entry.steam_app_id,
            repo: entry.repo.clone(),
            license: entry.license.clone(),
            exe: entry.exe.clone(),
            needs: entry.needs.clone(),
            needs_text: entry.needs_text.as_ref().and_then(|t| t.resolve(locale)),
            rom_hashes: entry.rom_hashes.clone(),
            mods_dir: mods::resolve_mods_dir(entry, state.filter(|_| installed))
                .map(|p| p.to_string_lossy().into_owned()),
            mod_extensions: entry.mod_extensions.clone(),
            thunderstore: entry.thunderstore.clone(),
            gamebanana: entry.gamebanana,
            homepage: entry.homepage.clone(),
            checked_tag: entry.checked_tag.clone(),
            installed,
            installed_version,
            latest_version,
            update_available,
            install_dir: if installed {
                state.and_then(|s| s.install_dir.clone())
            } else {
                None
            },
            exe_path: if installed {
                state.and_then(|s| s.exe_path.clone())
            } else {
                None
            },
            game_id: if installed {
                state.and_then(|s| s.game_id.clone())
            } else {
                None
            },
            rom_path,
            rom_verified,
        }
    }

    /// Downloads, verifies, extracts, marks, and registers a recomp in the library.
    pub async fn install(&self, app: Option<&AppHandle>, id: &str) -> Result<RecompCatalogItem> {
        let entry = self.entry(id)?.clone();
        let repo = entry
            .repo
            .as_deref()
            .filter(|r| valid_github_repo(r))
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.recomp.invalid_repo")))?
            .to_string();

        let _guard = self.acquire_in_flight(&entry.id)?;

        let emit = |phase: &str, done: u64, total: Option<u64>, error: Option<String>| {
            if let Some(h) = app {
                let _ = h.emit(
                    RECOMP_PROGRESS_EVENT,
                    RecompProgress {
                        id: entry.id.clone(),
                        phase: phase.to_string(),
                        done,
                        total,
                        error,
                    },
                );
            }
        };

        emit("checking", 0, None, None);
        let release = match fetch_github_release(
            &self.net,
            &repo,
            entry.checked_tag.as_deref(),
            entry.asset_pattern.as_deref(),
        )
        .await
        {
            Ok(rel) => rel,
            Err(e) => {
                emit("error", 0, None, Some(e.to_string()));
                return Err(e);
            }
        };
        self.remember_latest_tag(&repo, release.tag_name.clone());

        let asset = match pick_release_asset(&release, entry.asset_pattern.as_deref()) {
            Ok(a) => a.clone(),
            Err(e) => {
                emit("error", 0, None, Some(e.to_string()));
                return Err(e);
            }
        };

        if let Err(e) = verify_github_download_url(&asset.browser_download_url, &repo, self.net.is_local()) {
            emit("error", 0, None, Some(e.to_string()));
            return Err(e);
        }

        let res = self
            .download_verify_and_extract(&entry, &repo, &release.tag_name, &asset, &emit)
            .await;

        match res {
            Ok(item) => {
                emit("done", 100, Some(100), None);
                if let Some(h) = app {
                    let _ = h.emit("library-art-updated", 1usize);
                }
                Ok(item)
            }
            Err(e) => {
                emit("error", 0, None, Some(e.to_string()));
                Err(e)
            }
        }
    }

    async fn download_verify_and_extract<F>(
        &self,
        entry: &RecompEntry,
        repo: &str,
        tag_name: &str,
        asset: &GitHubReleaseAsset,
        emit: &F,
    ) -> Result<RecompCatalogItem>
    where
        F: Fn(&str, u64, Option<u64>, Option<String>) + Send + Sync,
    {
        let root = self.recomps_root();
        fs::create_dir_all(&root).context(crate::i18n::msg("err.recomp.folder_create_failed"))?;

        let safe_id = files::clean_name(&entry.id, "recomp");
        let staging = root.join(format!(".staging-{safe_id}-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&staging).context(crate::i18n::msg("err.recomp.folder_create_failed"))?;
        let _staging_guard = StagingDirGuard(staging.clone());

        let archive_name = files::clean_name(&asset.name, "package.zip");
        let mut parts = vec![Part {
            uri: asset.browser_download_url.clone(),
            name: Some(archive_name.clone()),
            total: asset.size,
            tag: None,
            done: false,
        }];

        struct EmitProgress<'a, F: Fn(&str, u64, Option<u64>, Option<String>) + Send + Sync> {
            emit: &'a F,
        }
        impl<F: Fn(&str, u64, Option<u64>, Option<String>) + Send + Sync> Progress for EmitProgress<'_, F> {
            fn parts(&self, _parts: &[Part]) {}
            fn bytes(&self, done: u64, total: Option<u64>) {
                (self.emit)("downloading", done, total, None);
            }
        }

        let stop = CancellationToken::new();
        let progress = EmitProgress { emit };
        http::download(&self.net, &staging, &mut parts, &progress, &stop).await?;

        let downloaded_name = parts[0]
            .name
            .clone()
            .unwrap_or_else(|| archive_name.clone());
        let archive_path = staging.join(&downloaded_name);
        if !archive_path.is_file() {
            bail!("{}", crate::i18n::msg("err.recomp.download_missing"));
        }

        // Verify SHA-256 digest reported by GitHub Releases API when present.
        if let Some(expected_sha256) = hash::parse_github_sha256_digest(asset.digest.as_deref()) {
            emit("verifying", 0, Some(100), None);
            let p_clone = archive_path.clone();
            let actual = tokio::task::spawn_blocking(move || hash::sha256_file(&p_clone))
                .await
                .map_err(|e| anyhow!(e))??;
            if !actual.eq_ignore_ascii_case(&expected_sha256) {
                bail!("{}", crate::i18n::msg("err.recomp.checksum_mismatch"));
            }
            emit("verifying", 100, Some(100), None);
        }

        // Extract archive inside staging.
        emit("extracting", 0, Some(100), None);
        let ext = archive_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let archive_for_extract = archive_path.clone();
        let extracted_dir = match ext.as_str() {
            "zip" => tokio::task::spawn_blocking(move || {
                files::extract_zip(&archive_for_extract, None, &|_, _| {})
            })
            .await
            .map_err(|e| anyhow!(e))??,
            "rar" | "7z" => {
                let pct = Percent::default();
                tokio::task::spawn_blocking(move || {
                    extract::hatch(&archive_for_extract, None, None, &pct, &|_| {}).or_else(
                        |hatch_err| {
                            if let Some(sz) = find_seven_zip() {
                                extract::seven_zip(&sz, &archive_for_extract, None, &pct)
                            } else {
                                Err(hatch_err)
                            }
                        },
                    )
                })
                .await
                .map_err(|e| anyhow!(e))??
            }
            _ => {
                bail!("{}", crate::i18n::msg("err.recomp.unsupported_archive"));
            }
        };
        emit("extracting", 100, Some(100), None);

        // Validate executable before touching `install_dir`, then copy payload on blocking pool
        // with rollback if an existing target file is locked or an I/O error occurs.
        let install_dir = root.join(&safe_id);
        let install_dir_for_copy = install_dir.clone();
        let backup_dir = staging.join(".rollback");
        let preferred_exe = entry.exe.clone();
        let exe_path = tokio::task::spawn_blocking(move || -> Result<PathBuf> {
            let payload_root = unwrap_single_subdir(&extracted_dir);
            if find_recomp_executable(&payload_root, preferred_exe.as_deref()).is_none() {
                bail!("{}", crate::i18n::msg("err.recomp.exe_not_found"));
            }
            install_payload_into_dir(&payload_root, &install_dir_for_copy, &backup_dir)?;
            find_recomp_executable(&install_dir_for_copy, preferred_exe.as_deref())
                .ok_or_else(|| anyhow!(crate::i18n::msg("err.recomp.exe_not_found")))
        })
        .await
        .map_err(|e| anyhow!(e))??;

        let now = chrono::Utc::now().timestamp_millis();
        let game_id = format!("recomp:{}", entry.id);

        // Write ownership marker inside `install_dir`.
        let marker = RecompMarker {
            marker: MARKER_MAGIC.to_string(),
            id: entry.id.clone(),
            repo: repo.to_string(),
            version: tag_name.to_string(),
            installed_at: now,
            game_id: game_id.clone(),
        };
        fs::write(
            install_dir.join(MARKER_FILE),
            serde_json::to_string_pretty(&marker)?,
        )
        .context(crate::i18n::msg("err.recomp.marker_write_failed"))?;

        // Register GameRecord in the library so it opens via the normal game session path.
        emit("registering", 0, Some(100), None);
        let game_rec = build_recomp_game_record(entry, &install_dir, &exe_path);
        self.db.upsert_game(&game_rec)?;

        let next = self.update_states(|states| {
            let prev = states.get(&entry.id).cloned().unwrap_or_default();
            let next = InstalledRecompState {
                id: entry.id.clone(),
                installed: true,
                version: Some(tag_name.to_string()),
                install_dir: Some(install_dir.to_string_lossy().into_owned()),
                exe_path: Some(exe_path.to_string_lossy().into_owned()),
                game_id: Some(game_id),
                rom_path: prev.rom_path,
                rom_hash: prev.rom_hash,
                rom_verified: prev.rom_verified,
                installed_at: Some(now),
            };
            states.insert(entry.id.clone(), next.clone());
            Ok(next)
        })?;

        let locale = crate::i18n::resolve_locale(&self.db.get_settings().language);
        Ok(self.build_catalog_item(entry, Some(&next), locale))
    }

    /// Validates a user-supplied ROM / disc dump path, checks hashes when the catalog specifies
    /// any, and warns if the hash does not match. Never searches for or downloads ROMs.
    pub async fn set_rom(&self, id: &str, raw_path: &str) -> Result<RecompRomResult> {
        let entry = self.entry(id)?.clone();
        let trimmed = raw_path.trim().trim_matches('"');
        if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
            bail!("{}", crate::i18n::msg("err.recomp.rom_invalid_path"));
        }
        let path = PathBuf::from(trimmed);
        if !path.is_absolute() {
            bail!("{}", crate::i18n::msg("err.recomp.rom_invalid_path"));
        }
        let is_disc = entry
            .needs
            .as_deref()
            .is_some_and(|n| n.eq_ignore_ascii_case("disc"));
        if !path.exists() || (!path.is_file() && !(is_disc && path.is_dir())) {
            bail!("{}", crate::i18n::msg("err.recomp.rom_not_found"));
        }

        let rom_hashes = entry.rom_hashes.clone();
        let path_for_hash = path.clone();
        let (verified, algo, computed_hash, expected_hashes, warning) =
            if !rom_hashes.is_empty() && path.is_file() {
                let needed_algos: Vec<String> = rom_hashes
                    .iter()
                    .map(|h| h.algo.to_ascii_lowercase())
                    .collect();
                let computed = tokio::task::spawn_blocking(move || {
                    let refs: Vec<&str> = needed_algos.iter().map(String::as_str).collect();
                    hash::hash_file_algos(&path_for_hash, &refs)
                })
                .await
                .map_err(|e| anyhow!(e))??;

                let mut matched_spec: Option<(String, String)> = None;
                for spec in &rom_hashes {
                    if let Some(got) = computed.get(&spec.algo) {
                        if got.eq_ignore_ascii_case(&spec.value) {
                            matched_spec = Some((spec.algo.clone(), got.to_string()));
                            break;
                        }
                    }
                }
                let expected: Vec<String> = rom_hashes
                    .iter()
                    .map(|h| format!("{}:{}", h.algo, h.value))
                    .collect();
                if let Some((a, h)) = matched_spec {
                    (Some(true), Some(a), Some(h), expected, None)
                } else {
                    let primary_algo = rom_hashes[0].algo.clone();
                    let primary_hash = computed.get(&primary_algo).map(str::to_string);
                    (
                        Some(false),
                        Some(primary_algo),
                        primary_hash,
                        expected,
                        Some(crate::i18n::msg("err.recomp.rom_hash_mismatch")),
                    )
                }
            } else {
                (None, None, None, Vec::new(), None)
            };

        self.update_states(|states| {
            let state = states.entry(entry.id.clone()).or_insert_with(|| InstalledRecompState {
                id: entry.id.clone(),
                ..Default::default()
            });
            state.rom_path = Some(trimmed.to_string());
            state.rom_hash = computed_hash.clone();
            state.rom_verified = verified;
            Ok(())
        })?;

        Ok(RecompRomResult {
            id: entry.id,
            path: trimmed.to_string(),
            verified,
            algo,
            hash: computed_hash,
            expected_hashes,
            warning,
        })
    }

    /// Removes a recomp installation ONLY if its folder is inside `<app_data_dir>/recomps/`
    /// and carries our `.friendo-recomp.json` marker for `id`. Never deletes user saves or ROMs.
    /// If the folder was already removed externally, still cleans up the library & DB state.
    pub fn uninstall(&self, app: Option<&AppHandle>, id: &str) -> Result<()> {
        let entry = self.entry(id)?.clone();
        let _guard = self.acquire_in_flight(&entry.id)?;

        let state = {
            let _lock = self
                .state_lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let states = self.try_load_states()?;
            states
                .get(&entry.id)
                .cloned()
                .ok_or_else(|| anyhow!(crate::i18n::msg("err.recomp.not_installed")))?
        };
        let Some(install_dir_str) = state.install_dir.as_deref() else {
            bail!("{}", crate::i18n::msg("err.recomp.not_installed"));
        };

        let install_dir = PathBuf::from(install_dir_str);
        if install_dir.exists() {
            let root = self.recomps_root();
            verify_managed_install_dir(&root, &install_dir, &entry.id)?;

            let rom_canon = state
                .rom_path
                .as_deref()
                .and_then(|p| Path::new(p).canonicalize().ok());
            remove_managed_dir_preserving_user_data(&install_dir, rom_canon.as_deref())?;
        }

        if let Some(gid) = state.game_id.as_deref() {
            let _ = self.db.delete_game(gid);
        }

        // Clear install fields while preserving rom_path metadata if the user keeps their ROM.
        self.update_states(|states| {
            let cur = states.get(&entry.id).cloned().unwrap_or(state.clone());
            if cur.rom_path.is_some() {
                states.insert(
                    entry.id.clone(),
                    InstalledRecompState {
                        id: entry.id.clone(),
                        installed: false,
                        version: None,
                        install_dir: None,
                        exe_path: None,
                        game_id: None,
                        rom_path: cur.rom_path,
                        rom_hash: cur.rom_hash,
                        rom_verified: cur.rom_verified,
                        installed_at: None,
                    },
                );
            } else {
                states.remove(&entry.id);
            }
            Ok(())
        })?;

        if let Some(h) = app {
            let _ = h.emit("library-art-updated", 1usize);
        }
        Ok(())
    }

    pub async fn mods_view(&self, id: &str) -> Result<mods::RecompModsView> {
        let entry = self.entry(id)?.clone();
        let states = self.load_states();
        let state = states.get(&entry.id).filter(|s| Self::verified_installed_state(s));
        mods::list_mods(&self.net, &self.mods_cache, &entry, state).await
    }

    pub async fn install_mod(
        &self,
        id: &str,
        owner: &str,
        name: &str,
        version: Option<&str>,
    ) -> Result<Vec<mods::InstalledRecompMod>> {
        let entry = self.entry(id)?.clone();
        let states = self.load_states();
        let state = states.get(&entry.id).filter(|s| Self::verified_installed_state(s));
        mods::install_online_mod(&self.net, &self.mods_cache, &entry, state, owner, name, version)
            .await
    }

    pub fn toggle_mod(
        &self,
        id: &str,
        file: &str,
        enabled: bool,
    ) -> Result<Vec<mods::InstalledRecompMod>> {
        let entry = self.entry(id)?.clone();
        let states = self.load_states();
        let state = states.get(&entry.id).filter(|s| Self::verified_installed_state(s));
        mods::toggle_mod(&entry, state, file, enabled)
    }

    pub fn remove_mod(&self, id: &str, file: &str) -> Result<Vec<mods::InstalledRecompMod>> {
        let entry = self.entry(id)?.clone();
        let states = self.load_states();
        let state = states.get(&entry.id).filter(|s| Self::verified_installed_state(s));
        mods::remove_mod(&entry, state, file)
    }

    pub fn add_mod_file(&self, id: &str, path: &str) -> Result<Vec<mods::InstalledRecompMod>> {
        let entry = self.entry(id)?.clone();
        let states = self.load_states();
        let state = states.get(&entry.id).filter(|s| Self::verified_installed_state(s));
        mods::add_mod_file(&entry, state, Path::new(path))
    }
}

// ============================================================================
// Parsing, Security & File Helpers
// ============================================================================

pub fn parse_recomps_json(raw: &str) -> Result<Vec<RecompEntry>> {
    let entries: Vec<RecompEntry> =
        serde_json::from_str(raw).context("failed to parse embedded recomps.json")?;
    Ok(entries
        .into_iter()
        .filter(|e| !e.id.trim().is_empty())
        .collect())
}

/// Validates `"owner/name"` GitHub repository identifier strictly.
pub fn valid_github_repo(repo: &str) -> bool {
    let trimmed = repo.trim();
    let Some((owner, name)) = trimmed.split_once('/') else {
        return false;
    };
    if owner.is_empty() || name.is_empty() || name.contains('/') {
        return false;
    }
    let ok_seg = |s: &str| {
        s != "."
            && s != ".."
            && s.len() <= 100
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    ok_seg(owner) && ok_seg(name)
}

/// Ensures download URLs strictly come from `https://github.com/<repo>/releases/download/...`.
pub fn verify_github_download_url(raw_url: &str, repo: &str, allow_local_test: bool) -> Result<()> {
    let url = Url::parse(raw_url.trim())
        .map_err(|_| anyhow!(crate::i18n::msg("err.recomp.download_url_disallowed")))?;
    if !url.username().is_empty() || url.password().is_some() {
        bail!("{}", crate::i18n::msg("err.recomp.download_url_disallowed"));
    }
    if allow_local_test && matches!(url.host_str(), Some("127.0.0.1" | "localhost")) {
        return Ok(());
    }
    let host_ok = url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|h| h.eq_ignore_ascii_case("github.com"));
    let expected_prefix = format!("/{}/releases/download/", repo.trim().to_ascii_lowercase());
    let path_lower = url.path().to_ascii_lowercase();
    let no_dotdot = !url.path().split('/').any(|seg| seg == ".." || seg == ".");
    if !host_ok || !path_lower.starts_with(&expected_prefix) || !no_dotdot {
        bail!("{}", crate::i18n::msg("err.recomp.download_url_disallowed"));
    }
    Ok(())
}

fn looks_semver(s: &str) -> bool {
    let core = s.trim().trim_start_matches(['v', 'V']).split('-').next().unwrap_or("");
    !core.is_empty()
        && core.contains('.')
        && core
            .split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Compares release tags: semver when both look numeric (`v1.2.3`), otherwise exact inequality.
pub fn is_tag_newer(latest: &str, installed: &str) -> bool {
    let l = latest.trim();
    let i = installed.trim();
    if l.is_empty() || l.eq_ignore_ascii_case(i) {
        return false;
    }
    if looks_semver(l) && looks_semver(i) {
        is_newer_semver(l, i)
    } else {
        l != i
    }
}

pub fn pick_release_asset<'a>(
    release: &'a GitHubRelease,
    asset_pattern: Option<&str>,
) -> Result<&'a GitHubReleaseAsset> {
    if let Some(pat) = asset_pattern.map(str::trim).filter(|s| !s.is_empty()) {
        let re = Regex::new(pat)
            .map_err(|_| anyhow!(crate::i18n::msg("err.recomp.invalid_asset_pattern")))?;
        if let Some(found) = release.assets.iter().find(|a| re.is_match(&a.name)) {
            return Ok(found);
        }
        bail!("{}", crate::i18n::msg("err.recomp.no_matching_asset"));
    }
    // Fallback when `assetPattern` is null: pick a Windows zip/rar/7z asset if unambiguous,
    // excluding macOS (`darwin` contains `"win"`) and Linux packages.
    release
        .assets
        .iter()
        .find(|a| {
            let low = a.name.to_ascii_lowercase();
            let is_non_win = low.contains("darwin")
                || low.contains("macos")
                || low.contains("osx")
                || low.contains("linux")
                || low.contains("appimage");
            !is_non_win
                && low.contains("win")
                && (low.ends_with(".zip") || low.ends_with(".rar") || low.ends_with(".7z"))
        })
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.recomp.no_matching_asset")))
}

async fn fetch_github_release(
    net: &Net,
    repo: &str,
    checked_tag: Option<&str>,
    asset_pattern: Option<&str>,
) -> Result<GitHubRelease> {
    if !valid_github_repo(repo) {
        bail!("{}", crate::i18n::msg("err.recomp.invalid_repo"));
    }

    // 1. Try `/releases/latest` (covers standard non-prerelease releases).
    let latest_url = format!("https://api.github.com/repos/{repo}/releases/latest");
    match fetch_github_release_url(net, &latest_url).await {
        Ok(rel) if !rel.draft && pick_release_asset(&rel, asset_pattern).is_ok() => return Ok(rel),
        // Out of requests for this hour: the other addresses would only refuse too.
        Err(e) if e.to_string().contains(RATE_LIMITED) => return Err(e),
        _ => {}
    }

    // 2. Fallback to `/releases?per_page=10` (covers repos that only ship beta/dev prereleases).
    let list_url = format!("https://api.github.com/repos/{repo}/releases?per_page=10");
    match fetch_github_release_list(net, &list_url).await {
        Ok(list) => {
            if let Some(rel) = list
                .into_iter()
                .find(|r| !r.draft && pick_release_asset(r, asset_pattern).is_ok())
            {
                return Ok(rel);
            }
        }
        Err(e) if e.to_string().contains(RATE_LIMITED) => return Err(e),
        Err(_) => {}
    }

    // 3. Last fallback: pinned `checkedTag` from `recomps.json`.
    if let Some(tag) = checked_tag.map(str::trim).filter(|t| !t.is_empty()) {
        let tag_url = format!(
            "https://api.github.com/repos/{repo}/releases/tags/{}",
            win_util::url_encode_component(tag)
        );
        match fetch_github_release_url(net, &tag_url).await {
            Ok(rel) if pick_release_asset(&rel, asset_pattern).is_ok() => return Ok(rel),
            Err(e) if e.to_string().contains(RATE_LIMITED) => return Err(e),
            _ => {}
        }
    }

    bail!("{}", crate::i18n::msg("err.recomp.release_fetch_failed"))
}

const RATE_LIMITED: &str = "err.recomp.rate_limited";

/// GitHub answers 60 anonymous requests an hour, then 403 or 429.
fn github_refusal(status: u16) -> Option<&'static str> {
    match status {
        200..=299 => None,
        403 | 429 => Some(RATE_LIMITED),
        _ => Some("err.recomp.release_fetch_failed"),
    }
}

async fn fetch_github_release_url(net: &Net, url: &str) -> Result<GitHubRelease> {
    let resp = net
        .client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .context(crate::i18n::msg("err.recomp.release_fetch_failed"))?;
    if let Some(key) = github_refusal(resp.status().as_u16()) {
        bail!("{}", crate::i18n::msg(key));
    }
    resp.json::<GitHubRelease>()
        .await
        .context(crate::i18n::msg("err.recomp.release_fetch_failed"))
}

async fn fetch_github_release_list(net: &Net, url: &str) -> Result<Vec<GitHubRelease>> {
    let resp = net
        .client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .context(crate::i18n::msg("err.recomp.release_fetch_failed"))?;
    if let Some(key) = github_refusal(resp.status().as_u16()) {
        bail!("{}", crate::i18n::msg(key));
    }
    resp.json::<Vec<GitHubRelease>>()
        .await
        .context(crate::i18n::msg("err.recomp.release_fetch_failed"))
}

fn find_seven_zip() -> Option<PathBuf> {
    let registry = win_util::reg_read_string_hklm(r"SOFTWARE\7-Zip", "Path");
    let folders = registry.into_iter().map(PathBuf::from).chain(
        ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"]
            .iter()
            .filter_map(std::env::var_os)
            .map(|p| PathBuf::from(p).join("7-Zip")),
    );
    folders.map(|f| f.join("7z.exe")).find(|p| p.is_file())
}

/// If the archive unpacked into a single wrapper directory, unwrap it so `install_dir` stays flat.
fn unwrap_single_subdir(dir: &Path) -> PathBuf {
    let entries: Vec<PathBuf> = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    if entries.len() == 1 && entries[0].is_dir() && !entries[0].is_symlink() {
        entries[0].clone()
    } else {
        dir.to_path_buf()
    }
}

/// Copies/overlays extracted release files into `install_dir` without deleting existing user
/// saves or mods when upgrading in place. Propagates walk/path errors, verifies existing targets
/// are writable first, and rolls back overwritten files if any copy fails mid-update.
fn install_payload_into_dir(src_root: &Path, dst_root: &Path, backup_dir: &Path) -> Result<()> {
    let mut dirs_to_create: Vec<PathBuf> = Vec::new();
    let mut files_to_copy: Vec<(PathBuf, PathBuf)> = Vec::new();

    for entry in WalkDir::new(src_root).follow_links(false) {
        let entry = entry?;
        if entry.depth() == 0 || entry.path_is_symlink() {
            continue;
        }
        let rel = entry.path().strip_prefix(src_root)?;
        let parts: Vec<&str> = rel
            .components()
            .map(|c| {
                c.as_os_str()
                    .to_str()
                    .ok_or_else(|| anyhow!(crate::i18n::msg("err.recomp.folder_create_failed")))
            })
            .collect::<Result<Vec<_>>>()?;
        let safe_rel = files::safe_relative(parts)
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.recomp.folder_create_failed")))?;
        let target = dst_root.join(safe_rel);
        if entry.file_type().is_dir() {
            dirs_to_create.push(target);
        } else if entry.file_type().is_file() {
            files_to_copy.push((entry.into_path(), target));
        }
    }

    // Fail fast before modifying anything if any existing target file (e.g. running `.exe`) is locked.
    for (_, target) in &files_to_copy {
        if target.is_file() {
            fs::OpenOptions::new().write(true).open(target)?;
        }
    }

    fs::create_dir_all(dst_root).context(crate::i18n::msg("err.recomp.folder_create_failed"))?;
    for dir in &dirs_to_create {
        fs::create_dir_all(dir)?;
    }

    let mut backed_up: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut newly_created: Vec<PathBuf> = Vec::new();

    let copy_all: Result<()> = (|| {
        for (idx, (src, target)) in files_to_copy.iter().enumerate() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            if target.is_file() {
                fs::create_dir_all(backup_dir)?;
                let bak = backup_dir.join(format!("bak-{idx}"));
                fs::copy(target, &bak)?;
                backed_up.push((bak, target.clone()));
            } else {
                newly_created.push(target.clone());
            }
            fs::copy(src, target)?;
        }
        Ok(())
    })();

    if let Err(err) = copy_all {
        for (bak, orig) in backed_up.into_iter().rev() {
            let _ = fs::copy(&bak, &orig);
        }
        for added in newly_created.into_iter().rev() {
            let _ = fs::remove_file(&added);
        }
        return Err(err);
    }

    Ok(())
}

/// Finds the recomp executable inside `install_dir`: exact `exe` match (case-insensitive,
/// shallowest first), else `providers::loose::pick_executable`, else shallowest `.exe`.
pub fn find_recomp_executable(install_dir: &Path, preferred_exe: Option<&str>) -> Option<PathBuf> {
    if let Some(wanted) = preferred_exe.map(str::trim).filter(|s| !s.is_empty()) {
        let mut best: Option<(usize, PathBuf)> = None;
        for entry in WalkDir::new(install_dir)
            .max_depth(5)
            .follow_links(false)
            .into_iter()
            .flatten()
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let fname = entry.file_name().to_string_lossy();
            if fname.eq_ignore_ascii_case(wanted) {
                let d = entry.depth();
                if best.as_ref().is_none_or(|(bd, bp)| d < *bd || (d == *bd && entry.path() < bp.as_path())) {
                    best = Some((d, entry.into_path()));
                }
            }
        }
        if let Some((_, p)) = best {
            return Some(p);
        }
    }

    if let Some(p) = loose::pick_executable(install_dir) {
        return Some(p);
    }

    // Fallback for short/unusual exe names like `HD.exe` or `ge.exe`
    let mut candidates: Vec<(usize, PathBuf)> = WalkDir::new(install_dir)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .flatten()
        .filter(|e| {
            e.file_type().is_file()
                && e.path()
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| x.eq_ignore_ascii_case("exe"))
        })
        .map(|e| (e.depth(), e.into_path()))
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    candidates.into_iter().next().map(|(_, p)| p)
}

fn build_recomp_game_record(entry: &RecompEntry, install_dir: &Path, exe_path: &Path) -> GameRecord {
    let plat_suffix = entry
        .platform
        .as_deref()
        .map(|p| p.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty());
    let platform_label = match plat_suffix {
        Some(p) => format!("Recomp · {p}"),
        None => "Recomp".to_string(),
    };
    let mut rec = win_util::base_game_record(
        format!("recomp:{}", entry.id),
        GameProviderId::Manual,
        format!("recomp:{}", entry.id),
        "pc_recomp",
        &platform_label,
        if entry.title.trim().is_empty() {
            entry.game.clone()
        } else {
            entry.title.clone()
        },
    );
    rec.install_dir = Some(install_dir.to_string_lossy().into_owned());
    rec.executable_path = Some(exe_path.to_string_lossy().into_owned());
    rec.developer = entry.developer.clone();
    rec.genres = entry.genres.clone();
    rec.release_year = entry.year.map(|y| y.to_string());
    rec
}

fn verify_managed_install_dir(root: &Path, install_dir: &Path, expected_id: &str) -> Result<()> {
    if !install_dir.is_dir() {
        bail!("{}", crate::i18n::msg("err.recomp.not_installed"));
    }
    if install_dir
        .symlink_metadata()
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(true)
    {
        bail!("{}", crate::i18n::msg("err.recomp.unmanaged_folder"));
    }
    let canon_root = root
        .canonicalize()
        .map_err(|_| anyhow!(crate::i18n::msg("err.recomp.unmanaged_folder")))?;
    let canon_dir = install_dir
        .canonicalize()
        .map_err(|_| anyhow!(crate::i18n::msg("err.recomp.unmanaged_folder")))?;
    if canon_dir == canon_root || !canon_dir.starts_with(&canon_root) {
        bail!("{}", crate::i18n::msg("err.recomp.unmanaged_folder"));
    }

    let marker_path = canon_dir.join(MARKER_FILE);
    let raw = fs::read_to_string(&marker_path)
        .map_err(|_| anyhow!(crate::i18n::msg("err.recomp.unmanaged_folder")))?;
    let marker: RecompMarker = serde_json::from_str(&raw)
        .map_err(|_| anyhow!(crate::i18n::msg("err.recomp.unmanaged_folder")))?;
    if marker.marker != MARKER_MAGIC || marker.id != expected_id {
        bail!("{}", crate::i18n::msg("err.recomp.unmanaged_folder"));
    }
    Ok(())
}

/// Deletes files in a managed recomp directory while strictly preserving any save directory,
/// root save files, or user ROM file that happens to sit inside it. Removes the ownership marker
/// last so an interrupted uninstall (e.g. running `.exe`) can always be retried cleanly.
fn remove_managed_dir_preserving_user_data(
    install_dir: &Path,
    rom_canon: Option<&Path>,
) -> Result<()> {
    let canon_dir = install_dir.canonicalize()?;
    let rom_inside = rom_canon.is_some_and(|r| r.starts_with(&canon_dir));
    let mut kept_anything = false;
    let mut marker_path: Option<PathBuf> = None;

    for entry in fs::read_dir(&canon_dir)? {
        let entry = entry?;
        let p = entry.path();
        let name_lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name_lower == MARKER_FILE {
            marker_path = Some(p);
            continue;
        }
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        let is_save_dir = is_dir && PRESERVED_SAVE_DIRS.contains(&name_lower.as_str());
        let is_save_file = !is_dir
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| PRESERVED_SAVE_EXTS.contains(&ext.to_ascii_lowercase().as_str()));
        if is_save_dir || is_save_file {
            kept_anything = true;
            continue;
        }
        if rom_inside {
            if let Ok(cp) = p.canonicalize() {
                if let Some(rc) = rom_canon {
                    if rc == cp || rc.starts_with(&cp) {
                        kept_anything = true;
                        continue;
                    }
                }
            }
        }
        if is_dir {
            fs::remove_dir_all(&p)?;
        } else {
            fs::remove_file(&p)?;
        }
    }

    if let Some(mp) = marker_path {
        fs::remove_file(&mp)?;
    }

    if !kept_anything {
        let _ = fs::remove_dir(&canon_dir);
    }
    Ok(())
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn make_zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let cursor = std::io::Cursor::new(Vec::new());
        let mut w = zip::ZipWriter::new(cursor);
        for (name, data) in entries {
            w.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    async fn serve_bytes(body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let body = body.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let _ = sock.read(&mut buf).await;
                    let head = format!(
                        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = sock.write_all(head.as_bytes()).await;
                    let _ = sock.write_all(&body).await;
                });
            }
        });
        addr
    }

    #[test]
    fn parses_embedded_recomps_json_and_handles_all_null_entry() {
        let entries = parse_recomps_json(EMBEDDED_RECOMPS_JSON).unwrap();
        assert!(entries.len() >= 20, "expected full curated catalog, got {}", entries.len());
        assert!(entries.iter().any(|e| e.id == "zelda64-recomp"));
        assert!(entries.iter().any(|e| e.id == "ship-of-harkinian"));
        for e in &entries {
            if let Some(repo) = e.repo.as_deref() {
                assert!(valid_github_repo(repo), "invalid repo in recomps.json for {}: {repo}", e.id);
            }
            if let Some(pat) = e.asset_pattern.as_deref() {
                assert!(Regex::new(pat).is_ok(), "invalid assetPattern regex for {}: {pat}", e.id);
            }
        }

        // Entry with null on every optional field must deserialize cleanly
        let null_heavy = r#"[{
            "id": "null-test",
            "title": null,
            "game": null,
            "platform": null,
            "year": null,
            "genres": null,
            "developer": null,
            "publisher": null,
            "steamAppId": null,
            "repo": null,
            "license": null,
            "assetPattern": null,
            "exe": null,
            "needs": null,
            "needsText": null,
            "romHashes": null,
            "modsDir": null,
            "modExtensions": null,
            "thunderstore": null,
            "gamebanana": null,
            "homepage": null,
            "checkedTag": null
        }]"#;
        let parsed = parse_recomps_json(null_heavy).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "null-test");
        assert!(parsed[0].rom_hashes.is_empty());
        assert!(parsed[0].mod_extensions.is_empty());
    }

    #[test]
    fn enforces_github_release_origin_lock() {
        assert!(verify_github_download_url(
            "https://github.com/Zelda64Recomp/Zelda64Recomp/releases/download/v1.2.2/Zelda.zip",
            "Zelda64Recomp/Zelda64Recomp",
            false
        )
        .is_ok());
        // Different repo on GitHub -> rejected!
        assert!(verify_github_download_url(
            "https://github.com/evil/repo/releases/download/v1.0/Zelda.zip",
            "Zelda64Recomp/Zelda64Recomp",
            false
        )
        .is_err());
        // Non-GitHub host -> rejected!
        assert!(verify_github_download_url(
            "https://evil.example/Zelda64Recomp/Zelda64Recomp/releases/download/v1/Zelda.zip",
            "Zelda64Recomp/Zelda64Recomp",
            false
        )
        .is_err());
        // HTTP instead of HTTPS -> rejected!
        assert!(verify_github_download_url(
            "http://github.com/Zelda64Recomp/Zelda64Recomp/releases/download/v1/Zelda.zip",
            "Zelda64Recomp/Zelda64Recomp",
            false
        )
        .is_err());
        // Path traversal -> rejected!
        assert!(verify_github_download_url(
            "https://github.com/Zelda64Recomp/Zelda64Recomp/releases/download/../evil.zip",
            "Zelda64Recomp/Zelda64Recomp",
            false
        )
        .is_err());
    }

    #[tokio::test]
    async fn install_verifies_sha256_registers_game_and_uninstall_preserves_saves_and_rom() {
        let tmp = std::env::temp_dir().join(format!("friendo-recomp-{}", uuid::Uuid::new_v4()));
        let db = Arc::new(Database::open(&tmp.join("db")).unwrap());

        let rom_path = tmp.join("my_rom.z64");
        fs::write(&rom_path, b"abc").unwrap();

        let entry = RecompEntry {
            id: "test-recomp".into(),
            title: "Test Recompiled".into(),
            game: "Test Game 64".into(),
            platform: Some("n64".into()),
            repo: Some("ExampleOrg/TestRecomp".into()),
            asset_pattern: Some(r"^TestRecomp-Win\.zip$".into()),
            exe: Some("TestRecomp.exe".into()),
            needs: Some("rom".into()),
            rom_hashes: vec![RomHashSpec {
                algo: "sha1".into(),
                value: "a9993e364706816aba3e25717850c26c9cd0d89d".into(),
            }],
            mods_dir: Some("<install>\\mods".into()),
            mod_extensions: vec![".nrm".into()],
            checked_tag: Some("v1.0.0".into()),
            ..Default::default()
        };

        let mgr = RecompManager::for_tests(db.clone(), tmp.clone(), vec![entry.clone()]);

        // 1. ROM check: matching hash -> verified = Some(true), no warning
        let rom_ok = mgr
            .set_rom("test-recomp", rom_path.to_str().unwrap())
            .await
            .unwrap();
        assert_eq!(rom_ok.verified, Some(true));
        assert!(rom_ok.warning.is_none());

        // Mismatching hash -> verified = Some(false) + coded warning
        let bad_rom = tmp.join("wrong_rom.z64");
        fs::write(&bad_rom, b"different-region").unwrap();
        let rom_bad = mgr
            .set_rom("test-recomp", bad_rom.to_str().unwrap())
            .await
            .unwrap();
        assert_eq!(rom_bad.verified, Some(false));
        assert_eq!(
            rom_bad.warning.as_deref(),
            Some("@@i18n:err.recomp.rom_hash_mismatch")
        );
        // Restore good ROM path
        mgr.set_rom("test-recomp", rom_path.to_str().unwrap())
            .await
            .unwrap();

        // 2. Serve a real zip archive locally
        let zip_bytes = make_zip_bytes(&[
            ("TestRecomp/TestRecomp.exe", b"MZ-TEST"),
            ("TestRecomp/data.bin", b"payload"),
        ]);
        let actual_sha256 = {
            use sha2::Digest;
            let mut h = sha2::Sha256::new();
            h.update(&zip_bytes);
            format!("{:x}", h.finalize())
        };
        let base = serve_bytes(zip_bytes).await;

        // 3. Tampered digest must fail cleanly before extracting
        let bad_asset = GitHubReleaseAsset {
            name: "TestRecomp-Win.zip".into(),
            browser_download_url: format!("{base}/TestRecomp-Win.zip"),
            size: None,
            digest: Some("sha256:0000000000000000000000000000000000000000000000000000000000000000".into()),
        };
        let err = mgr
            .download_verify_and_extract(
                &entry,
                "ExampleOrg/TestRecomp",
                "v1.0.0",
                &bad_asset,
                &|_, _, _, _| {},
            )
            .await
            .unwrap_err();
        assert!(err.to_string().contains("err.recomp.checksum_mismatch"));

        // 4. Correct digest installs, creates marker, registers GameRecord
        let good_asset = GitHubReleaseAsset {
            name: "TestRecomp-Win.zip".into(),
            browser_download_url: format!("{base}/TestRecomp-Win.zip"),
            size: None,
            digest: Some(format!("sha256:{actual_sha256}")),
        };
        let installed = mgr
            .download_verify_and_extract(
                &entry,
                "ExampleOrg/TestRecomp",
                "v1.0.0",
                &good_asset,
                &|_, _, _, _| {},
            )
            .await
            .unwrap();
        assert!(installed.installed);
        assert_eq!(installed.installed_version.as_deref(), Some("v1.0.0"));
        assert!(!installed.update_available);
        let install_dir = PathBuf::from(installed.install_dir.as_ref().unwrap());
        assert!(install_dir.join(MARKER_FILE).is_file());
        assert!(Path::new(installed.exe_path.as_ref().unwrap()).is_file());
        let game = db.get_game("recomp:test-recomp").unwrap().unwrap();
        assert_eq!(game.title, "Test Recompiled");
        assert_eq!(game.executable_path, installed.exe_path);

        // 5. Simulate user save folder inside install_dir -> uninstall must preserve saves & ROM
        let save_dir = install_dir.join("saves");
        fs::create_dir_all(&save_dir).unwrap();
        fs::write(save_dir.join("slot1.sav"), b"my-save").unwrap();

        mgr.uninstall(None, "test-recomp").unwrap();
        assert!(db.get_game("recomp:test-recomp").unwrap().is_none());
        assert!(!install_dir.join("TestRecomp.exe").exists(), "exe removed");
        assert!(!install_dir.join(MARKER_FILE).exists(), "marker removed");
        assert!(save_dir.join("slot1.sav").is_file(), "saves preserved!");
        assert!(rom_path.is_file(), "user ROM preserved!");

        // 6. Uninstall refuses an unmanaged folder lacking our marker
        let unmanaged = tmp.join("recomps").join("other");
        fs::create_dir_all(&unmanaged).unwrap();
        assert!(verify_managed_install_dir(&mgr.recomps_root(), &unmanaged, "test-recomp").is_err());

        drop(db);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn github_rate_limit_is_not_a_missing_release() {
        assert_eq!(github_refusal(200), None);
        assert_eq!(github_refusal(403), Some(RATE_LIMITED));
        assert_eq!(github_refusal(429), Some(RATE_LIMITED));
        assert_eq!(github_refusal(404), Some("err.recomp.release_fetch_failed"));
    }

    /// Every recomp of the catalogue still has a Windows package. Spends about half of GitHub's hourly limit.
    #[tokio::test]
    #[ignore = "asks GitHub about every recomp"]
    async fn live_every_release_answers() {
        let net = Net::for_tests();
        let entries = parse_recomps_json(EMBEDDED_RECOMPS_JSON).unwrap();
        let checks = entries.iter().map(|e| {
            let net = &net;
            async move {
                let repo = e.repo.as_deref().unwrap_or("");
                let release = fetch_github_release(net, repo, e.checked_tag.as_deref(), e.asset_pattern.as_deref()).await;
                (e.id.clone(), release.map(|r| r.tag_name).map_err(|e| e.to_string()))
            }
        });
        let results = futures_util::future::join_all(checks).await;
        println!("{results:#?}");
        assert!(results.iter().all(|(_, r)| r.is_ok()));
    }

    /// The real thing, in a temporary folder: one recomp and one mod.
    #[tokio::test]
    #[ignore = "downloads from GitHub and Thunderstore"]
    async fn live_install_and_mod() {
        let tmp = std::env::temp_dir().join(format!("friendo-recomp-live-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&tmp).unwrap();
        let db = Arc::new(Database::open(&tmp.join("live.db")).unwrap());
        let mgr = RecompManager::new(db.clone(), tmp.clone()).unwrap();
        let id = "starship";
        let done = mgr.install(None, id).await.unwrap();
        assert!(done.installed && Path::new(done.exe_path.as_ref().unwrap()).is_file());
        let online = mgr.mods_view(id).await.unwrap().online;
        let pick = online.iter().min_by_key(|m| m.dependencies.len()).unwrap();
        let have = mgr.install_mod(id, &pick.owner, &pick.name, Some(&pick.version)).await;
        println!("{:?} {} {have:?}", done.exe_path, pick.name);
        mgr.uninstall(None, id).unwrap();
        drop(mgr);
        drop(db);
        let _ = fs::remove_dir_all(&tmp);
        assert!(!have.unwrap().is_empty());
    }
}
