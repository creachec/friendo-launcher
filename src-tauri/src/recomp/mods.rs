//! Recomp mod manager: local mod listing, Thunderstore public community catalog, recursive
//! dependency installation, enable/disable toggling, removal, and local file import.
//!
//! Security invariants:
//! - Only file extensions listed in the catalog entry's `modExtensions` are accepted.
//! - Executables and scripts (`.exe`, `.dll`, `.bat`, `.ps1`, ...) are ALWAYS rejected, both
//!   as top-level files and inside `.zip` archives.
//! - Every read, write, rename, and delete is strictly confined to the resolved `mods_dir`
//!   (single safe filename components, canonical parent check, symlinks refused).

use super::{InstalledRecompState, RecompEntry};
use crate::downloads::files;
use crate::downloads::net::Net;
use crate::providers::win_util;
use anyhow::{anyhow, bail, Context, Result};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

fn mods_fs_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

const MODS_META_FILE: &str = ".friendo-mods.json";
const DISABLED_SUFFIX: &str = ".disabled";
const THUNDERSTORE_CACHE_TTL: Duration = Duration::from_secs(300);
const MAX_THUNDERSTORE_INDEX_BYTES: usize = 32 * 1024 * 1024;
const MAX_MOD_ARCHIVE_BYTES: usize = 256 * 1024 * 1024;
const MAX_MOD_EXTRACTED_BYTES: u64 = 512 * 1024 * 1024;
const MAX_DEPENDENCY_PACKAGES: usize = 32;

/// Extensions that are NEVER permitted as mods or inside mod archives.
const BANNED_EXEC_EXTS: &[&str] = &[
    "exe", "msi", "msp", "mst", "dll", "sys", "drv", "ocx", "cpl", "scr", "com", "pif", "bat",
    "cmd", "ps1", "psm1", "psd1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "lnk", "reg",
    "inf", "jar", "appx", "msix", "sh", "so", "dylib",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledRecompMod {
    pub file: String,
    pub name: String,
    pub version: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineRecompMod {
    pub name: String,
    pub owner: String,
    pub version: String,
    pub description: String,
    pub icon: Option<String>,
    pub downloads: u64,
    pub url: String,
    pub dependencies: Vec<String>,
}

/// External mod loaders / managers commonly declared in Thunderstore manifests that are not
/// downloadable mod archives in the target community (the host recompilation loads mod files
/// directly, so absent loader entries are harmless and preserved for compatibility).
const IGNORED_EXTERNAL_DEPS: &[&str] = &[
    "bepinex-bepinexpack",
    "ebkr-r2modman",
    "lavagang-melonloader",
];

fn is_ignored_external_dep(dep_str: &str) -> bool {
    let trimmed = dep_str.trim();
    let prefix = trimmed
        .rsplit_once('-')
        .map(|(p, _)| p)
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    IGNORED_EXTERNAL_DEPS
        .iter()
        .any(|exc| prefix == *exc || prefix.starts_with(&format!("{exc}_")))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecompModsView {
    pub dir: Option<String>,
    pub installed: Vec<InstalledRecompMod>,
    pub online: Vec<OnlineRecompMod>,
    /// Coded i18n error when fetching the online Thunderstore listing failed (local mods still load).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online_error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct StoredModMeta {
    name: String,
    version: Option<String>,
    owner: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct TsPackage {
    #[serde(default)]
    name: String,
    #[serde(default)]
    full_name: String,
    #[serde(default)]
    owner: String,
    #[serde(default)]
    package_url: String,
    #[serde(default)]
    is_deprecated: bool,
    #[serde(default)]
    versions: Vec<TsVersion>,
}

#[derive(Debug, Clone, Deserialize)]
struct TsVersion {
    #[serde(default)]
    version_number: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    download_url: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    dependencies: Vec<String>,
    #[serde(default = "default_true")]
    is_active: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Default)]
pub struct ThunderstoreCache {
    by_community: Mutex<HashMap<String, (Instant, Vec<TsPackage>)>>,
}

impl ThunderstoreCache {
    fn get(&self, community: &str) -> Option<Vec<TsPackage>> {
        let guard = self
            .by_community
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .get(community)
            .filter(|(at, _)| at.elapsed() < THUNDERSTORE_CACHE_TTL)
            .map(|(_, pkgs)| pkgs.clone())
    }

    fn put(&self, community: &str, pkgs: Vec<TsPackage>) {
        self.by_community
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(community.to_string(), (Instant::now(), pkgs));
    }
}

// ============================================================================
// Directory & Extension Policy Helpers
// ============================================================================

/// Resolves the mods folder for a recomp entry:
/// - `<install>\mods` -> substitutes the installed recomp directory
/// - `%LOCALAPPDATA%\...` -> expands standard Windows environment variables
/// - `null` with non-empty `modExtensions` -> `<install>\mods` when installed
pub fn resolve_mods_dir(
    entry: &RecompEntry,
    state: Option<&InstalledRecompState>,
) -> Option<PathBuf> {
    let install_dir = state.and_then(|s| s.install_dir.as_deref());
    if let Some(raw) = entry.mods_dir.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if raw.contains("<install>") {
            let inst = install_dir?;
            let replaced = raw.replace("<install>", inst);
            return Some(PathBuf::from(replaced));
        }
        let expanded = win_util::expand_env_vars(raw);
        if expanded.contains('%') {
            return None;
        }
        return Some(PathBuf::from(expanded));
    }
    if !entry.mod_extensions.is_empty() {
        return install_dir.map(|d| PathBuf::from(d).join("mods"));
    }
    None
}

/// Returns normalized allowed extensions (lowercase, without leading `.`), strictly excluding
/// all banned executable/script extensions.
pub fn allowed_extensions(entry: &RecompEntry) -> Vec<String> {
    let mut out = Vec::new();
    for raw in &entry.mod_extensions {
        let ext = raw.trim().trim_start_matches('.').to_ascii_lowercase();
        if ext.is_empty()
            || !ext.bytes().all(|b| b.is_ascii_alphanumeric())
            || is_banned_executable_ext(&ext)
        {
            continue;
        }
        if !out.contains(&ext) {
            out.push(ext);
        }
    }
    out
}

pub fn is_banned_executable_ext(ext: &str) -> bool {
    let low = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    BANNED_EXEC_EXTS.contains(&low.as_str())
}

fn path_ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Checks if a filename represents an enabled or disabled mod matching `allowed`.
/// Returns `Some((base_name_without_disabled, enabled))`.
fn classify_mod_filename<'a>(file_name: &'a str, allowed: &[String]) -> Option<(&'a str, bool)> {
    if file_name == MODS_META_FILE || file_name.starts_with('.') {
        return None;
    }
    let (base, enabled) = match file_name.strip_suffix(DISABLED_SUFFIX) {
        Some(stripped) => (stripped, false),
        None => (file_name, true),
    };
    let ext = path_ext_lower(Path::new(base));
    if ext.is_empty() || is_banned_executable_ext(&ext) {
        return None;
    }
    if allowed.iter().any(|a| a == &ext) {
        Some((base, enabled))
    } else {
        None
    }
}

fn require_mods_dir(
    entry: &RecompEntry,
    state: Option<&InstalledRecompState>,
) -> Result<(PathBuf, Vec<String>)> {
    let allowed = allowed_extensions(entry);
    if allowed.is_empty() {
        bail!("{}", crate::i18n::msg("err.mods.unsupported"));
    }
    let dir = resolve_mods_dir(entry, state)
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.mods.dir_unavailable")))?;
    fs::create_dir_all(&dir).context(crate::i18n::msg("err.mods.dir_create_failed"))?;
    let canon = dir
        .canonicalize()
        .context(crate::i18n::msg("err.mods.dir_unavailable"))?;
    Ok((canon, allowed))
}

/// Confines a user/caller filename strictly to a single regular file directly inside `canon_dir`.
fn resolve_mod_file_inside(canon_dir: &Path, file: &str) -> Result<PathBuf> {
    let trimmed = file.trim();
    if !files::is_safe_component(trimmed) || trimmed == MODS_META_FILE {
        bail!("{}", crate::i18n::msg("err.mods.invalid_file"));
    }
    let path = canon_dir.join(trimmed);
    let meta = fs::symlink_metadata(&path)
        .map_err(|_| anyhow!(crate::i18n::msg("err.mods.file_not_found")))?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        bail!("{}", crate::i18n::msg("err.mods.invalid_file"));
    }
    let canon_file = path
        .canonicalize()
        .map_err(|_| anyhow!(crate::i18n::msg("err.mods.file_not_found")))?;
    if canon_file.parent() != Some(canon_dir) {
        bail!("{}", crate::i18n::msg("err.mods.outside_folder"));
    }
    Ok(canon_file)
}

fn load_meta(dir: &Path) -> HashMap<String, StoredModMeta> {
    let p = dir.join(MODS_META_FILE);
    fs::read_to_string(p)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_meta(dir: &Path, map: &HashMap<String, StoredModMeta>) {
    let p = dir.join(MODS_META_FILE);
    if let Ok(body) = serde_json::to_string_pretty(map) {
        let _ = fs::write(p, body);
    }
}

pub fn list_installed_mods(dir: &Path, allowed: &[String]) -> Vec<InstalledRecompMod> {
    if !dir.is_dir() || allowed.is_empty() {
        return Vec::new();
    }
    let meta_map = load_meta(dir);
    let mut out = Vec::new();

    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_file() || ft.is_symlink() {
            continue;
        }
        let file = entry.file_name().to_string_lossy().into_owned();
        let Some((base, enabled)) = classify_mod_filename(&file, allowed) else {
            continue;
        };
        let meta = meta_map.get(&file).or_else(|| meta_map.get(base));
        let fallback_name = Path::new(base)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(base)
            .to_string();
        out.push(InstalledRecompMod {
            file,
            name: meta
                .map(|m| m.name.clone())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(fallback_name),
            version: meta.and_then(|m| m.version.clone()),
            enabled,
        });
    }

    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.file.cmp(&b.file)));
    out
}

// ============================================================================
// Thunderstore Public API + Dependency Graph Resolution
// ============================================================================

fn valid_thunderstore_community(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 80
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn verify_thunderstore_download_url(raw: &str, allow_local_test: bool) -> Result<Url> {
    let url = Url::parse(raw.trim())
        .map_err(|_| anyhow!(crate::i18n::msg("err.mods.download_url_disallowed")))?;
    if !url.username().is_empty() || url.password().is_some() {
        bail!("{}", crate::i18n::msg("err.mods.download_url_disallowed"));
    }
    if allow_local_test && matches!(url.host_str(), Some("127.0.0.1" | "localhost")) {
        return Ok(url);
    }
    let host_ok = url.scheme() == "https"
        && url.host_str().is_some_and(|h| {
            let hl = h.to_ascii_lowercase();
            hl == "thunderstore.io" || hl.ends_with(".thunderstore.io")
        });
    if !host_ok {
        bail!("{}", crate::i18n::msg("err.mods.download_url_disallowed"));
    }
    Ok(url)
}

async fn fetch_community_packages(
    net: &Net,
    cache: &ThunderstoreCache,
    community: &str,
) -> Result<Vec<TsPackage>> {
    if !valid_thunderstore_community(community) {
        bail!("{}", crate::i18n::msg("err.mods.invalid_community"));
    }
    if let Some(cached) = cache.get(community) {
        return Ok(cached);
    }
    let url = Url::parse(&format!(
        "https://thunderstore.io/c/{community}/api/v1/package/"
    ))
    .map_err(|_| anyhow!(crate::i18n::msg("err.mods.invalid_community")))?;
    let pkgs = fetch_community_packages_from_url(net, url).await?;
    cache.put(community, pkgs.clone());
    Ok(pkgs)
}

async fn fetch_community_packages_from_url(net: &Net, url: Url) -> Result<Vec<TsPackage>> {
    let bytes = net
        .get_limited(url, MAX_THUNDERSTORE_INDEX_BYTES)
        .await
        .map_err(|_| anyhow!(crate::i18n::msg("err.mods.online_fetch_failed")))?;
    let pkgs: Vec<TsPackage> = serde_json::from_slice(&bytes)
        .map_err(|_| anyhow!(crate::i18n::msg("err.mods.online_fetch_failed")))?;
    Ok(pkgs)
}

fn to_online_mods(pkgs: &[TsPackage]) -> Vec<OnlineRecompMod> {
    let mut out = Vec::new();
    for pkg in pkgs {
        if pkg.is_deprecated || pkg.name.trim().is_empty() || pkg.owner.trim().is_empty() {
            continue;
        }
        let Some(ver) = pkg
            .versions
            .iter()
            .find(|v| v.is_active)
            .or_else(|| pkg.versions.first())
        else {
            continue;
        };
        let total_downloads: u64 = pkg.versions.iter().map(|v| v.downloads).sum();
        out.push(OnlineRecompMod {
            name: pkg.name.clone(),
            owner: pkg.owner.clone(),
            version: ver.version_number.clone(),
            description: ver.description.clone(),
            icon: ver
                .icon
                .as_deref()
                .map(str::trim)
                .filter(|s| s.starts_with("https://"))
                .map(str::to_string),
            downloads: total_downloads,
            url: {
                let u = pkg.package_url.trim();
                if u.starts_with("https://") || u.starts_with("http://") {
                    u.to_string()
                } else {
                    String::new()
                }
            },
            dependencies: ver.dependencies.clone(),
        });
    }
    out.sort_by(|a, b| {
        b.downloads
            .cmp(&a.downloads)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

fn find_pkg_in<'a>(pkgs: &'a [TsPackage], owner: &str, name: &str) -> Option<&'a TsPackage> {
    pkgs.iter()
        .find(|p| p.owner.eq_ignore_ascii_case(owner) && p.name.eq_ignore_ascii_case(name))
}

fn find_dep_in<'a, 'b>(
    pkgs: &'a [TsPackage],
    dep_str: &'b str,
) -> Option<(&'a TsPackage, Option<&'b str>)> {
    let trimmed = dep_str.trim();
    let (prefix, ver) = trimmed.rsplit_once('-')?;
    // Prefer exact `full_name` match (handles hyphens in package names).
    if let Some(p) = pkgs
        .iter()
        .find(|p| !p.full_name.is_empty() && p.full_name.eq_ignore_ascii_case(prefix))
    {
        return Some((p, Some(ver)));
    }
    let (o, n) = prefix.split_once('-')?;
    find_pkg_in(pkgs, o, n).map(|p| (p, Some(ver)))
}

fn pick_ver_in<'a>(pkg: &'a TsPackage, wanted: Option<&str>) -> Option<&'a TsVersion> {
    if let Some(w) = wanted.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(exact) = pkg.versions.iter().find(|v| v.version_number == w) {
            return Some(exact);
        }
    }
    pkg.versions
        .iter()
        .find(|v| v.is_active)
        .or_else(|| pkg.versions.first())
}

fn version_gt(a: &str, b: &str) -> bool {
    let ta = a.trim();
    let tb = b.trim();
    if ta == tb {
        return false;
    }
    crate::system::updater::is_newer_semver(ta, tb)
}

fn version_gte(a: &str, b: &str) -> bool {
    let ta = a.trim();
    let tb = b.trim();
    ta == tb || version_gt(ta, tb)
}

/// Resolves a `(owner, name, optional version)` and all its transitive Thunderstore
/// dependencies in topological install order (dependencies first, root last) with cycle
/// protection, highest-version conflict resolution across diamond dependencies, and an upper
/// package cap.
fn resolve_install_plan<'a>(
    pkgs: &'a [TsPackage],
    owner: &str,
    name: &str,
    version: Option<&str>,
) -> Result<Vec<(&'a TsPackage, &'a TsVersion)>> {
    let root_pkg = find_pkg_in(pkgs, owner.trim(), name.trim())
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.mods.package_not_found")))?;
    let root_ver = pick_ver_in(root_pkg, version)
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.mods.package_not_found")))?;

    // Pass 1: discover every reachable package and pick the highest requested version per package
    // (preserving the exact user-requested version for the root package).
    let root_key = (
        root_pkg.owner.to_ascii_lowercase(),
        root_pkg.name.to_ascii_lowercase(),
    );
    let mut chosen: HashMap<(String, String), (&'a TsPackage, &'a TsVersion)> = HashMap::new();
    let mut queue: std::collections::VecDeque<(&'a TsPackage, &'a TsVersion)> =
        std::collections::VecDeque::new();
    chosen.insert(root_key.clone(), (root_pkg, root_ver));
    queue.push_back((root_pkg, root_ver));

    while let Some((_, ver)) = queue.pop_front() {
        for dep in &ver.dependencies {
            let trimmed_dep = dep.trim();
            if trimmed_dep.is_empty() {
                continue;
            }
            let resolved = find_dep_in(pkgs, trimmed_dep)
                .and_then(|(dep_pkg, dep_ver_str)| pick_ver_in(dep_pkg, dep_ver_str).map(|v| (dep_pkg, v)));
            let Some((dep_pkg, dep_ver)) = resolved else {
                if is_ignored_external_dep(trimmed_dep) {
                    continue;
                }
                let safe_dep: String = trimmed_dep
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(120)
                    .collect();
                bail!(
                    "{}",
                    crate::i18n::msg_params(
                        "err.mods.missing_dependency",
                        serde_json::json!({ "dep": safe_dep })
                    )
                );
            };
            let key = (
                dep_pkg.owner.to_ascii_lowercase(),
                dep_pkg.name.to_ascii_lowercase(),
            );
            if key == root_key {
                continue;
            }
            let should_update = match chosen.get(&key) {
                None => true,
                Some((_, prev_ver)) => {
                    version_gt(&dep_ver.version_number, &prev_ver.version_number)
                }
            };
            if should_update {
                chosen.insert(key, (dep_pkg, dep_ver));
                if chosen.len() > MAX_DEPENDENCY_PACKAGES {
                    bail!("{}", crate::i18n::msg("err.mods.too_many_dependencies"));
                }
                queue.push_back((dep_pkg, dep_ver));
            }
        }
    }

    // Pass 2: emit topological order (dependencies first, root last) using the chosen versions.
    let mut plan: Vec<(&'a TsPackage, &'a TsVersion)> = Vec::new();
    let mut visited: HashSet<(String, String)> = HashSet::new();

    fn emit_order<'a>(
        pkgs: &'a [TsPackage],
        chosen: &HashMap<(String, String), (&'a TsPackage, &'a TsVersion)>,
        key: &(String, String),
        visited: &mut HashSet<(String, String)>,
        plan: &mut Vec<(&'a TsPackage, &'a TsVersion)>,
    ) {
        if !visited.insert(key.clone()) {
            return;
        }
        let Some(&(pkg, ver)) = chosen.get(key) else {
            return;
        };
        for dep in &ver.dependencies {
            if let Some((dep_pkg, _)) = find_dep_in(pkgs, dep) {
                let dep_key = (
                    dep_pkg.owner.to_ascii_lowercase(),
                    dep_pkg.name.to_ascii_lowercase(),
                );
                if chosen.contains_key(&dep_key) {
                    emit_order(pkgs, chosen, &dep_key, visited, plan);
                }
            }
        }
        plan.push((pkg, ver));
    }

    emit_order(pkgs, &chosen, &root_key, &mut visited, &mut plan);
    Ok(plan)
}

// ============================================================================
// Archive Validation & Safe Extraction into `mods_dir`
// ============================================================================

/// Inspects a `.zip` file to verify it contains no path traversal, no symlinks, and no banned
/// executable/script entries. Returns total uncompressed byte count.
fn validate_zip_clean(zip_bytes: &[u8]) -> Result<u64> {
    let cursor = std::io::Cursor::new(zip_bytes);
    let mut archive =
        zip::ZipArchive::new(cursor).map_err(|_| anyhow!(crate::i18n::msg("err.mods.invalid_archive")))?;
    let mut total = 0u64;
    for i in 0..archive.len() {
        let entry = archive
            .by_index_raw(i)
            .map_err(|_| anyhow!(crate::i18n::msg("err.mods.invalid_archive")))?;
        if entry.is_symlink() {
            bail!("{}", crate::i18n::msg("err.mods.zip_symlink"));
        }
        let raw = entry.name().replace('\\', "/");
        let trimmed = raw.trim_end_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        if files::safe_relative(trimmed.split('/').filter(|p| *p != ".")).is_none() {
            bail!("{}", crate::i18n::msg("err.mods.invalid_file"));
        }
        if !entry.is_dir() {
            let ext = path_ext_lower(Path::new(trimmed));
            if is_banned_executable_ext(&ext) {
                bail!("{}", crate::i18n::msg("err.mods.executable_blocked"));
            }
            total = total
                .checked_add(entry.size())
                .ok_or_else(|| anyhow!(crate::i18n::msg("err.mods.invalid_archive")))?;
            if total > MAX_MOD_EXTRACTED_BYTES {
                bail!("{}", crate::i18n::msg("err.mods.archive_too_large"));
            }
        }
    }
    Ok(total)
}

/// Extracts ONLY allowed mod files from a Thunderstore `.zip` archive directly into `canon_dir`.
/// Stages to temporary files before renaming, rejects duplicate basenames, preserves unrelated
/// user files, and removes obsolete files from earlier versions of the same `(owner, name)`.
fn extract_thunderstore_zip_into_mods_dir(
    zip_bytes: &[u8],
    canon_dir: &Path,
    allowed: &[String],
    pkg_owner: &str,
    pkg_name: &str,
    pkg_version: &str,
) -> Result<Vec<String>> {
    let _fs_guard = mods_fs_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    let total_uncompressed = validate_zip_clean(zip_bytes)?;
    if files::free_space(canon_dir).is_some_and(|free| free < total_uncompressed) {
        bail!("{}", crate::i18n::msg("err.downloads.no_disk_space_extract"));
    }

    let non_zip_allowed: Vec<&String> = allowed.iter().filter(|e| e.as_str() != "zip").collect();
    let allows_raw_zip = allowed.iter().any(|e| e == "zip");

    let cursor = std::io::Cursor::new(zip_bytes);
    let mut archive =
        zip::ZipArchive::new(cursor).map_err(|_| anyhow!(crate::i18n::msg("err.mods.invalid_archive")))?;

    let mut matching_indices = Vec::new();
    for i in 0..archive.len() {
        let entry = archive
            .by_index_raw(i)
            .map_err(|_| anyhow!(crate::i18n::msg("err.mods.invalid_archive")))?;
        if entry.is_dir() {
            continue;
        }
        let raw = entry.name().replace('\\', "/");
        let ext = path_ext_lower(Path::new(&raw));
        if non_zip_allowed.iter().any(|a| a.as_str() == ext) {
            matching_indices.push((i, raw));
        }
    }

    let mut meta = load_meta(canon_dir);
    let owned_by_pkg = |m: &StoredModMeta| {
        m.owner
            .as_deref()
            .is_some_and(|o| o.eq_ignore_ascii_case(pkg_owner))
            && m.name.eq_ignore_ascii_case(pkg_name)
    };

    let mut staged: Vec<(PathBuf, String)> = Vec::new();
    let cleanup_staged = |items: &[(PathBuf, String)]| {
        for (tmp, _) in items {
            let _ = fs::remove_file(tmp);
        }
    };

    if !matching_indices.is_empty() {
        let mut seen_lower: HashSet<String> = HashSet::new();
        let mut buf = vec![0u8; 128 * 1024];
        for (seq, (idx, raw_name)) in matching_indices.into_iter().enumerate() {
            let mut entry = archive
                .by_index(idx)
                .map_err(|_| anyhow!(crate::i18n::msg("err.mods.invalid_archive")))?;
            let base = Path::new(&raw_name)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("mod");
            let ext = path_ext_lower(Path::new(base));
            let safe_name = files::clean_name(base, &format!("{pkg_name}.{ext}"));
            if !files::is_safe_component(&safe_name) || classify_mod_filename(&safe_name, allowed).is_none() {
                cleanup_staged(&staged);
                bail!("{}", crate::i18n::msg("err.mods.invalid_file"));
            }
            if !seen_lower.insert(safe_name.to_ascii_lowercase()) {
                cleanup_staged(&staged);
                bail!("{}", crate::i18n::msg("err.mods.invalid_file"));
            }
            // Refuse overwriting a file that belongs to another mod or local user import.
            let target = canon_dir.join(&safe_name);
            let disabled_name = format!("{safe_name}{DISABLED_SUFFIX}");
            let disabled_target = canon_dir.join(&disabled_name);
            let target_conflict = (target.exists()
                && !meta.get(&safe_name).is_some_and(owned_by_pkg))
                || (disabled_target.exists()
                    && !meta.get(&disabled_name).is_some_and(owned_by_pkg));
            if target_conflict {
                cleanup_staged(&staged);
                bail!("{}", crate::i18n::msg("err.mods.target_exists"));
            }

            let tmp_path = canon_dir.join(format!(
                ".friendo-mod-tmp-{}-{seq}",
                uuid::Uuid::new_v4().simple()
            ));
            let declared = entry.size();
            let mut written = 0u64;
            let write_res: Result<()> = (|| {
                let mut out = File::create(&tmp_path)?;
                loop {
                    let n = entry.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    written += n as u64;
                    if written > declared {
                        bail!("{}", crate::i18n::msg("err.downloads.zip_overflow"));
                    }
                    out.write_all(&buf[..n])?;
                }
                out.flush()?;
                Ok(())
            })();
            if let Err(e) = write_res {
                let _ = fs::remove_file(&tmp_path);
                cleanup_staged(&staged);
                return Err(e);
            }
            staged.push((tmp_path, safe_name));
        }
    } else if allows_raw_zip {
        // Community stores mods directly as `.zip` packs (already validated executable-free above).
        let safe_name = files::clean_name(&format!("{pkg_owner}-{pkg_name}.zip"), "mod.zip");
        let target = canon_dir.join(&safe_name);
        let disabled_name = format!("{safe_name}{DISABLED_SUFFIX}");
        let disabled_target = canon_dir.join(&disabled_name);
        let target_conflict = (target.exists() && !meta.get(&safe_name).is_some_and(owned_by_pkg))
            || (disabled_target.exists() && !meta.get(&disabled_name).is_some_and(owned_by_pkg));
        if target_conflict {
            bail!("{}", crate::i18n::msg("err.mods.target_exists"));
        }
        let tmp_path = canon_dir.join(format!(".friendo-mod-tmp-{}", uuid::Uuid::new_v4().simple()));
        if let Err(e) = fs::write(&tmp_path, zip_bytes) {
            let _ = fs::remove_file(&tmp_path);
            return Err(e.into());
        }
        staged.push((tmp_path, safe_name));
    } else {
        bail!("{}", crate::i18n::msg("err.mods.no_valid_files"));
    }

    // Commit staged files atomically (removing previous target first on Windows where rename
    // does not overwrite an existing file).
    let mut installed_files = Vec::with_capacity(staged.len());
    for (idx, (tmp_path, safe_name)) in staged.iter().enumerate() {
        let target = canon_dir.join(safe_name);
        if target.exists() {
            let _ = fs::remove_file(&target);
        }
        if let Err(e) = fs::rename(tmp_path, &target) {
            cleanup_staged(&staged[idx..]);
            return Err(e.into());
        }
        installed_files.push(safe_name.clone());
    }

    // Remove obsolete files from previous versions of the same `(owner, name)` (including any
    // `.disabled` copies) so updates never leave duplicate or conflicting mod files behind.
    let installed_lower: HashSet<String> = installed_files
        .iter()
        .map(|f| f.to_ascii_lowercase())
        .collect();
    let stale_keys: Vec<String> = meta
        .iter()
        .filter(|(fname, m)| {
            owned_by_pkg(m) && !installed_lower.contains(&fname.to_ascii_lowercase())
        })
        .map(|(fname, _)| fname.clone())
        .collect();
    for stale in stale_keys {
        if files::is_safe_component(&stale) {
            let p = canon_dir.join(&stale);
            if p.is_file() {
                let _ = fs::remove_file(&p);
            }
        }
        meta.remove(&stale);
    }

    for file in &installed_files {
        meta.insert(
            file.clone(),
            StoredModMeta {
                name: pkg_name.to_string(),
                version: Some(pkg_version.to_string()),
                owner: Some(pkg_owner.to_string()),
            },
        );
    }
    save_meta(canon_dir, &meta);
    Ok(installed_files)
}

// ============================================================================
// Public Operations
// ============================================================================

fn build_mods_view(
    entry: &RecompEntry,
    state: Option<&InstalledRecompState>,
    online_fetch: Option<Result<Vec<TsPackage>>>,
) -> RecompModsView {
    let dir = resolve_mods_dir(entry, state);
    let allowed = allowed_extensions(entry);
    let installed = match &dir {
        Some(d) => list_installed_mods(d, &allowed),
        None => Vec::new(),
    };
    let (online, online_error) = match online_fetch {
        Some(Ok(pkgs)) => (to_online_mods(&pkgs), None),
        Some(Err(_)) => (
            Vec::new(),
            Some(crate::i18n::msg("err.mods.online_fetch_failed")),
        ),
        None => (Vec::new(), None),
    };
    RecompModsView {
        dir: dir.map(|d| d.to_string_lossy().into_owned()),
        installed,
        online,
        online_error,
    }
}

pub async fn list_mods(
    net: &Net,
    cache: &ThunderstoreCache,
    entry: &RecompEntry,
    state: Option<&InstalledRecompState>,
) -> Result<RecompModsView> {
    let online_fetch = match entry
        .thunderstore
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(community) => Some(fetch_community_packages(net, cache, community).await),
        None => None,
    };
    Ok(build_mods_view(entry, state, online_fetch))
}

pub async fn install_online_mod(
    net: &Net,
    cache: &ThunderstoreCache,
    entry: &RecompEntry,
    state: Option<&InstalledRecompState>,
    owner: &str,
    name: &str,
    version: Option<&str>,
) -> Result<Vec<InstalledRecompMod>> {
    let community = entry
        .thunderstore
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.mods.no_online_source")))?;
    let pkgs = fetch_community_packages(net, cache, community).await?;
    install_from_package_list(net, entry, state, &pkgs, owner, name, version).await
}

async fn install_from_package_list(
    net: &Net,
    entry: &RecompEntry,
    state: Option<&InstalledRecompState>,
    pkgs: &[TsPackage],
    owner: &str,
    name: &str,
    version: Option<&str>,
) -> Result<Vec<InstalledRecompMod>> {
    let (canon_dir, allowed) = require_mods_dir(entry, state)?;
    let plan = resolve_install_plan(pkgs, owner, name, version)?;

    let existing_meta = {
        let _fs_guard = mods_fs_lock()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        load_meta(&canon_dir)
    };
    for (pkg, ver) in plan {
        let is_root = pkg.owner.eq_ignore_ascii_case(owner.trim())
            && pkg.name.eq_ignore_ascii_case(name.trim());
        // Root package checks exact requested version; dependencies skip when an equal or newer
        // version is already installed on disk so newer shared deps are never downgraded.
        let already_installed = existing_meta.iter().any(|(fname, m)| {
            let same_pkg = m
                .owner
                .as_deref()
                .is_some_and(|o| o.eq_ignore_ascii_case(&pkg.owner))
                && m.name.eq_ignore_ascii_case(&pkg.name);
            let ver_ok = m.version.as_deref().is_some_and(|inst_v| {
                if is_root {
                    inst_v == ver.version_number.as_str()
                } else {
                    version_gte(inst_v, &ver.version_number)
                }
            });
            same_pkg
                && ver_ok
                && (canon_dir.join(fname).is_file()
                    || canon_dir.join(format!("{fname}{DISABLED_SUFFIX}")).is_file())
        });
        if already_installed {
            continue;
        }

        let dl_url = verify_thunderstore_download_url(&ver.download_url, net.is_local())?;
        let zip_bytes = net
            .get_limited(dl_url, MAX_MOD_ARCHIVE_BYTES)
            .await
            .map_err(|_| anyhow!(crate::i18n::msg("err.mods.download_failed")))?;

        let dir_clone = canon_dir.clone();
        let allowed_clone = allowed.clone();
        let pkg_owner = pkg.owner.clone();
        let pkg_name = pkg.name.clone();
        let pkg_ver = ver.version_number.clone();
        tokio::task::spawn_blocking(move || {
            extract_thunderstore_zip_into_mods_dir(
                &zip_bytes,
                &dir_clone,
                &allowed_clone,
                &pkg_owner,
                &pkg_name,
                &pkg_ver,
            )
        })
        .await
        .map_err(|e| anyhow!(e))??;
    }

    Ok(list_installed_mods(&canon_dir, &allowed))
}

pub fn toggle_mod(
    entry: &RecompEntry,
    state: Option<&InstalledRecompState>,
    file: &str,
    enabled: bool,
) -> Result<Vec<InstalledRecompMod>> {
    let _fs_guard = mods_fs_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (canon_dir, allowed) = require_mods_dir(entry, state)?;
    let target = resolve_mod_file_inside(&canon_dir, file)?;
    let fname = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.mods.invalid_file")))?
        .to_string();
    let Some((base, currently_enabled)) = classify_mod_filename(&fname, &allowed) else {
        bail!("{}", crate::i18n::msg("err.mods.unsupported_ext"));
    };

    if currently_enabled != enabled {
        let next_name = if enabled {
            base.to_string()
        } else {
            format!("{base}{DISABLED_SUFFIX}")
        };
        if !files::is_safe_component(&next_name) {
            bail!("{}", crate::i18n::msg("err.mods.invalid_file"));
        }
        let next_path = canon_dir.join(&next_name);
        if next_path.exists() {
            bail!("{}", crate::i18n::msg("err.mods.target_exists"));
        }
        fs::rename(&target, &next_path).context(crate::i18n::msg("err.mods.toggle_failed"))?;

        let mut meta = load_meta(&canon_dir);
        if let Some(m) = meta.remove(&fname) {
            meta.insert(next_name, m);
            save_meta(&canon_dir, &meta);
        }
    }

    Ok(list_installed_mods(&canon_dir, &allowed))
}

pub fn remove_mod(
    entry: &RecompEntry,
    state: Option<&InstalledRecompState>,
    file: &str,
) -> Result<Vec<InstalledRecompMod>> {
    let _fs_guard = mods_fs_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (canon_dir, allowed) = require_mods_dir(entry, state)?;
    let target = resolve_mod_file_inside(&canon_dir, file)?;
    let fname = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.mods.invalid_file")))?
        .to_string();
    if classify_mod_filename(&fname, &allowed).is_none() {
        bail!("{}", crate::i18n::msg("err.mods.unsupported_ext"));
    }
    fs::remove_file(&target).context(crate::i18n::msg("err.mods.remove_failed"))?;

    let mut meta = load_meta(&canon_dir);
    if meta.remove(&fname).is_some() {
        save_meta(&canon_dir, &meta);
    }
    Ok(list_installed_mods(&canon_dir, &allowed))
}

/// Copies a user-provided local mod file into `mods_dir` after validating its extension against
/// `entry.mod_extensions`, blocking executables (including inside `.zip`), and keeping the
/// destination strictly inside `mods_dir`.
pub fn add_mod_file(
    entry: &RecompEntry,
    state: Option<&InstalledRecompState>,
    src_path: &Path,
) -> Result<Vec<InstalledRecompMod>> {
    let _fs_guard = mods_fs_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (canon_dir, allowed) = require_mods_dir(entry, state)?;
    if !src_path.is_absolute() {
        bail!("{}", crate::i18n::msg("err.mods.invalid_file"));
    }
    let meta = fs::metadata(src_path)
        .map_err(|_| anyhow!(crate::i18n::msg("err.mods.file_not_found")))?;
    if !meta.is_file() {
        bail!("{}", crate::i18n::msg("err.mods.invalid_file"));
    }
    let ext = path_ext_lower(src_path);
    if is_banned_executable_ext(&ext) {
        bail!("{}", crate::i18n::msg("err.mods.executable_blocked"));
    }
    if !allowed.iter().any(|a| a == &ext) {
        bail!("{}", crate::i18n::msg("err.mods.unsupported_ext"));
    }

    // If `.zip` is allowed for this recomp, still verify no executables or traversal live inside.
    if ext == "zip" {
        if meta.len() as usize > MAX_MOD_ARCHIVE_BYTES {
            bail!("{}", crate::i18n::msg("err.mods.archive_too_large"));
        }
        let raw = fs::read(src_path)?;
        validate_zip_clean(&raw)?;
    }

    if files::free_space(&canon_dir).is_some_and(|free| free < meta.len()) {
        bail!("{}", crate::i18n::msg("err.downloads.no_disk_space"));
    }

    let orig_name = src_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.mods.invalid_file")))?;
    let safe_base = files::clean_name(orig_name, &format!("mod.{ext}"));
    let stem = Path::new(&safe_base)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("mod");

    let dest_name = (1u32..)
        .map(|n| {
            if n == 1 {
                safe_base.clone()
            } else {
                format!("{stem} ({n}).{ext}")
            }
        })
        .find(|cand| {
            !canon_dir.join(cand).exists()
                && !canon_dir.join(format!("{cand}{DISABLED_SUFFIX}")).exists()
        })
        .unwrap_or(safe_base);

    if !files::is_safe_component(&dest_name) {
        bail!("{}", crate::i18n::msg("err.mods.invalid_file"));
    }
    let dest = canon_dir.join(&dest_name);
    fs::copy(src_path, &dest).context(crate::i18n::msg("err.mods.copy_failed"))?;
    Ok(list_installed_mods(&canon_dir, &allowed))
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let cursor = std::io::Cursor::new(Vec::new());
        let mut w = zip::ZipWriter::new(cursor);
        for (name, data) in entries {
            w.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    async fn serve_routes(routes: HashMap<String, Vec<u8>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = format!("http://{}", listener.local_addr().unwrap());
        let routes = std::sync::Arc::new(routes);
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let routes = routes.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req.split_whitespace().nth(1).unwrap_or("");
                    if let Some(body) = routes.get(path) {
                        let head = format!(
                            "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = sock.write_all(head.as_bytes()).await;
                        let _ = sock.write_all(body).await;
                    } else {
                        let _ = sock
                            .write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                            .await;
                    }
                });
            }
        });
        addr
    }

    #[tokio::test]
    async fn installs_mod_with_dependencies_toggles_removes_and_blocks_escapes_and_executables() {
        let tmp = std::env::temp_dir().join(format!("friendo-mods-{}", uuid::Uuid::new_v4()));
        let install_dir = tmp.join("recomp");
        fs::create_dir_all(&install_dir).unwrap();

        let entry = RecompEntry {
            id: "zelda64-recomp".into(),
            title: "Zelda 64: Recompiled".into(),
            mods_dir: Some("<install>\\mods".into()),
            mod_extensions: vec![".nrm".into()],
            thunderstore: Some("zelda-64-recompiled".into()),
            ..Default::default()
        };
        let state = InstalledRecompState {
            id: "zelda64-recomp".into(),
            installed: true,
            install_dir: Some(install_dir.to_string_lossy().into_owned()),
            ..Default::default()
        };

        let dep_zip = make_zip(&[
            ("manifest.json", b"{}"),
            ("recomp_utils.nrm", b"NRM-DEP"),
        ]);
        let main_zip = make_zip(&[
            ("manifest.json", b"{}"),
            ("mods/hd_textures.nrm", b"NRM-MAIN"),
        ]);
        let evil_zip = make_zip(&[
            ("evil.nrm", b"NRM"),
            ("trojan.exe", b"MZ"),
        ]);

        let mut routes = HashMap::new();
        routes.insert("/dep.zip".to_string(), dep_zip);
        routes.insert("/main.zip".to_string(), main_zip);
        routes.insert("/evil.zip".to_string(), evil_zip);
        let base = serve_routes(routes).await;

        let pkgs = vec![
            TsPackage {
                name: "RecompUtils".into(),
                full_name: "AuthorA-RecompUtils".into(),
                owner: "AuthorA".into(),
                package_url: "https://thunderstore.io/c/zelda-64-recompiled/p/AuthorA/RecompUtils/".into(),
                is_deprecated: false,
                versions: vec![TsVersion {
                    version_number: "1.0.0".into(),
                    description: "Shared library".into(),
                    icon: None,
                    download_url: format!("{base}/dep.zip"),
                    downloads: 500,
                    dependencies: vec!["AuthorB-HDTextures-2.0.0".into()], // cycle to verify cycle safety!
                    is_active: true,
                }],
            },
            TsPackage {
                name: "HDTextures".into(),
                full_name: "AuthorB-HDTextures".into(),
                owner: "AuthorB".into(),
                package_url: "https://thunderstore.io/c/zelda-64-recompiled/p/AuthorB/HDTextures/".into(),
                is_deprecated: false,
                versions: vec![TsVersion {
                    version_number: "2.0.0".into(),
                    description: "HD pack".into(),
                    icon: None,
                    download_url: format!("{base}/main.zip"),
                    downloads: 1200,
                    dependencies: vec!["AuthorA-RecompUtils-1.0.0".into()],
                    is_active: true,
                }],
            },
            TsPackage {
                name: "BadMod".into(),
                full_name: "Evil-BadMod".into(),
                owner: "Evil".into(),
                package_url: "https://thunderstore.io/c/zelda-64-recompiled/p/Evil/BadMod/".into(),
                is_deprecated: false,
                versions: vec![TsVersion {
                    version_number: "1.0.0".into(),
                    description: "Has exe".into(),
                    icon: None,
                    download_url: format!("{base}/evil.zip"),
                    downloads: 1,
                    dependencies: vec![],
                    is_active: true,
                }],
            },
        ];

        // 1. Install main mod -> installs dependency first AND handles cycle safely
        let installed = install_from_package_list(
            &Net::for_tests(),
            &entry,
            Some(&state),
            &pkgs,
            "AuthorB",
            "HDTextures",
            Some("2.0.0"),
        )
        .await
        .unwrap();
        assert_eq!(installed.len(), 2);
        assert!(installed.iter().any(|m| m.file == "recomp_utils.nrm" && m.enabled && m.version.as_deref() == Some("1.0.0")));
        assert!(installed.iter().any(|m| m.file == "hd_textures.nrm" && m.enabled && m.version.as_deref() == Some("2.0.0")));

        // 2. Archive containing executable is rejected before writing anything
        let evil_err = install_from_package_list(
            &Net::for_tests(),
            &entry,
            Some(&state),
            &pkgs,
            "Evil",
            "BadMod",
            None,
        )
        .await
        .unwrap_err();
        assert!(evil_err.to_string().contains("err.mods.executable_blocked"));
        assert!(!install_dir.join("mods").join("trojan.exe").exists());
        assert!(!install_dir.join("mods").join("evil.nrm").exists());

        // 3. Toggle disable & re-enable
        let after_disable = toggle_mod(&entry, Some(&state), "hd_textures.nrm", false).unwrap();
        assert!(after_disable.iter().any(|m| m.file == "hd_textures.nrm.disabled" && !m.enabled && m.name == "HDTextures"));
        let after_enable = toggle_mod(&entry, Some(&state), "hd_textures.nrm.disabled", true).unwrap();
        assert!(after_enable.iter().any(|m| m.file == "hd_textures.nrm" && m.enabled));

        // 4. Path traversal outside mods_dir is refused
        fs::write(install_dir.join("outside.nrm"), b"KEEP").unwrap();
        assert!(remove_mod(&entry, Some(&state), "../outside.nrm").is_err());
        assert!(toggle_mod(&entry, Some(&state), r"..\outside.nrm", false).is_err());
        assert!(install_dir.join("outside.nrm").is_file());

        // 5. Add user local mod file: allowed extension works, disallowed / exe refused
        let good_local = tmp.join("user_custom.nrm");
        let bad_ext = tmp.join("notes.txt");
        let bad_exe = tmp.join("payload.exe");
        fs::write(&good_local, b"LOCAL-NRM").unwrap();
        fs::write(&bad_ext, b"txt").unwrap();
        fs::write(&bad_exe, b"MZ").unwrap();

        let after_add = add_mod_file(&entry, Some(&state), &good_local).unwrap();
        assert!(after_add.iter().any(|m| m.file == "user_custom.nrm" && m.enabled));
        assert!(add_mod_file(&entry, Some(&state), &bad_ext)
            .unwrap_err()
            .to_string()
            .contains("err.mods.unsupported_ext"));
        assert!(add_mod_file(&entry, Some(&state), &bad_exe)
            .unwrap_err()
            .to_string()
            .contains("err.mods.executable_blocked"));

        // 6. Remove mod deletes only that mod file
        let after_remove = remove_mod(&entry, Some(&state), "user_custom.nrm").unwrap();
        assert!(!after_remove.iter().any(|m| m.file == "user_custom.nrm"));
        assert!(good_local.is_file(), "original user file must not be deleted");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn thunderstore_download_url_origin_check_rejects_external_hosts() {
        assert!(verify_thunderstore_download_url(
            "https://thunderstore.io/package/download/Owner/Mod/1.0.0/",
            false
        )
        .is_ok());
        assert!(verify_thunderstore_download_url(
            "https://gcdn.thunderstore.io/live/repository/packages/Owner-Mod-1.0.0.zip",
            false
        )
        .is_ok());
        assert!(verify_thunderstore_download_url("https://evil.example/mod.zip", false).is_err());
        assert!(verify_thunderstore_download_url("http://thunderstore.io/mod.zip", false).is_err());
    }

    #[tokio::test]
    async fn missing_dependency_fails_with_name_while_documented_loader_exception_is_allowed() {
        let tmp = std::env::temp_dir().join(format!("friendo-mods-dep-{}", uuid::Uuid::new_v4()));
        let install_dir = tmp.join("recomp");
        fs::create_dir_all(&install_dir).unwrap();

        let entry = RecompEntry {
            id: "zelda64-recomp".into(),
            title: "Zelda 64: Recompiled".into(),
            mods_dir: Some("<install>\\mods".into()),
            mod_extensions: vec![".nrm".into()],
            thunderstore: Some("zelda-64-recompiled".into()),
            ..Default::default()
        };
        let state = InstalledRecompState {
            id: "zelda64-recomp".into(),
            installed: true,
            install_dir: Some(install_dir.to_string_lossy().into_owned()),
            ..Default::default()
        };

        let ok_zip = make_zip(&[("ok_mod.nrm", b"NRM-OK")]);
        let mut routes = HashMap::new();
        routes.insert("/ok.zip".to_string(), ok_zip);
        let base = serve_routes(routes).await;

        let pkgs = vec![
            TsPackage {
                name: "NeedsMissing".into(),
                full_name: "AuthorA-NeedsMissing".into(),
                owner: "AuthorA".into(),
                package_url: "https://thunderstore.io/p/AuthorA/NeedsMissing/".into(),
                is_deprecated: false,
                versions: vec![TsVersion {
                    version_number: "1.0.0".into(),
                    description: "Depends on absent library".into(),
                    icon: None,
                    download_url: format!("{base}/ok.zip"),
                    downloads: 10,
                    dependencies: vec!["AuthorX-MissingLib-2.1.0".into()],
                    is_active: true,
                }],
            },
            TsPackage {
                name: "WithLoaderDep".into(),
                full_name: "AuthorB-WithLoaderDep".into(),
                owner: "AuthorB".into(),
                package_url: "https://thunderstore.io/p/AuthorB/WithLoaderDep/".into(),
                is_deprecated: false,
                versions: vec![TsVersion {
                    version_number: "1.0.0".into(),
                    description: "Declares external loader".into(),
                    icon: None,
                    download_url: format!("{base}/ok.zip"),
                    downloads: 20,
                    dependencies: vec!["BepInEx-BepInExPack-5.4.2100".into()],
                    is_active: true,
                }],
            },
        ];

        // Missing real dependency -> fails loudly with dependency name and installs nothing.
        let err = install_from_package_list(
            &Net::for_tests(),
            &entry,
            Some(&state),
            &pkgs,
            "AuthorA",
            "NeedsMissing",
            Some("1.0.0"),
        )
        .await
        .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("err.mods.missing_dependency"), "unexpected error: {msg}");
        assert!(msg.contains("AuthorX-MissingLib-2.1.0"), "missing dep name in error: {msg}");
        assert!(list_installed_mods(&install_dir.join("mods"), &["nrm".into()]).is_empty());

        // Documented external loader dependency not in community index -> still installs cleanly.
        let installed = install_from_package_list(
            &Net::for_tests(),
            &entry,
            Some(&state),
            &pkgs,
            "AuthorB",
            "WithLoaderDep",
            Some("1.0.0"),
        )
        .await
        .unwrap();
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].file, "ok_mod.nrm");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn list_mods_keeps_local_mods_and_surfaces_safe_online_error_on_failure() {
        let tmp = std::env::temp_dir().join(format!("friendo-mods-err-{}", uuid::Uuid::new_v4()));
        let mods_dir = tmp.join("recomp").join("mods");
        fs::create_dir_all(&mods_dir).unwrap();
        fs::write(mods_dir.join("local_pack.nrm"), b"LOCAL").unwrap();

        let entry = RecompEntry {
            id: "zelda64-recomp".into(),
            mods_dir: Some("<install>\\mods".into()),
            mod_extensions: vec![".nrm".into()],
            thunderstore: Some("zelda-64-recompiled".into()),
            ..Default::default()
        };
        let state = InstalledRecompState {
            id: "zelda64-recomp".into(),
            installed: true,
            install_dir: Some(tmp.join("recomp").to_string_lossy().into_owned()),
            ..Default::default()
        };

        let failed = build_mods_view(
            &entry,
            Some(&state),
            Some(Err(anyhow!("raw internal socket error 10.0.0.1:443"))),
        );
        assert_eq!(failed.installed.len(), 1);
        assert_eq!(failed.installed[0].file, "local_pack.nrm");
        assert!(failed.online.is_empty());
        assert_eq!(
            failed.online_error.as_deref(),
            Some("@@i18n:err.mods.online_fetch_failed"),
            "must expose only safe coded error, never raw internal network details"
        );

        let ok_empty = build_mods_view(&entry, Some(&state), Some(Ok(Vec::new())));
        assert_eq!(ok_empty.installed.len(), 1);
        assert!(ok_empty.online.is_empty());
        assert_eq!(ok_empty.online_error, None);
        // Wire compatibility: `onlineError` is omitted when None.
        let serialized = serde_json::to_string(&ok_empty).unwrap();
        assert!(!serialized.contains("onlineError"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
