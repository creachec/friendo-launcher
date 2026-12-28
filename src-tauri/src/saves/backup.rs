//! A backup is a `.zip` with the save folders and a manifest. Restoring never mixes files:
//! the new folder is prepared beside the current one, then they swap places.
use crate::downloads::files::safe_relative;
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;

const MANIFEST: &str = "friendo-save.json";
const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_FILES: usize = 20_000;
const MAX_SAMPLE_FILES: usize = 12;
/// Backups kept per game, besides the ones taken before a restore.
pub const KEEP: usize = 5;
const KEEP_BEFORE_RESTORE: usize = 2;

const DEFAULT_CACHE_DIRS: &[&str] = &[
    "cache",
    "caches",
    "qmlcache",
    "gpucache",
    "gpu_cache",
    "shadercache",
    "shader_cache",
    "code cache",
    "codecache",
    "dawngraphitecache",
    "dawnwebgpucache",
    "crashdumps",
    "crash_dumps",
    "crashes",
    "logs",
    "log",
    "temp",
    "tmp",
    "blob_storage",
    "telemetry",
    "webcache",
    "cefcache",
    "dxgi_cache",
    "vk_pipeline_cache",
    "nv_cache",
    "amdxc_cache",
    "media cache",
    "network",
    "service worker",
];

const DEFAULT_CACHE_DIR_PREFIXES: &[&str] = &["qmlcache-", "shadercache-", "gpucache-"];

const DEFAULT_CACHE_EXTENSIONS: &[&str] = &[
    "qmlc",
    "jsc",
    "log",
    "tmp",
    "temp",
    "lock",
    "lck",
    "dmp",
    "mdmp",
    "hdmp",
    "part",
    "crdownload",
    "cache",
    "etl",
];

const LIKELY_PROGRESS_EXTENSIONS: &[&str] = &[
    "sav", "save", "dat", "bin", "json", "xml", "ini", "cfg", "toml", "db", "sqlite", "sqlite3",
    "slot", "profile", "prof", "srm", "mcr", "ps2", "gci", "eep", "fla", "dsv", "state", "sol",
    "es3", "vdf", "rpgsave", "rvdata2", "rxdata", "lsd", "gme", "mc2", "usr", "plr", "wld", "chr",
    "bak", "txt",
];

const LIKELY_PROGRESS_KEYWORDS: &[&str] = &[
    "save",
    "slot",
    "profile",
    "progress",
    "player",
    "world",
    "campaign",
    "character",
    "autosave",
    "quicksave",
    "user",
    "config",
    "settings",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    Manual,
    Auto,
    BeforeRestore,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub files: usize,
    pub bytes: u64,
    /// When the newest file was written (ms).
    pub newest: Option<i64>,
    #[serde(default)]
    pub ignored_cache_files: usize,
    #[serde(default)]
    pub ignored_custom_files: usize,
    #[serde(default)]
    pub ignored_bytes: u64,
    #[serde(default)]
    pub likely_progress_files: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub files: usize,
    pub bytes: u64,
    pub newest: Option<i64>,
    pub sample_files: Vec<String>,
    pub ignored_cache_files: usize,
    pub ignored_custom_files: usize,
    pub ignored_bytes: u64,
    pub likely_progress_files: usize,
    pub only_cache: bool,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    folder: usize,
    path: String,
    size: u64,
    modified: i64,
    sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    version: u32,
    pub title: String,
    pub pc: String,
    pub reason: Reason,
    pub created_at: i64,
    pub stats: Stats,
    /// Same hash, same saves.
    pub hash: String,
    /// The folders in the form of [`super::Places::portable`].
    pub folders: Vec<String>,
    entries: Vec<Entry>,
    /// Empty folders, which some games expect.
    empty: Vec<(usize, String)>,
}

/// One backup kept on this PC.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub id: String,
    pub created_at: i64,
    pub reason: Reason,
    pub pc: String,
    pub stats: Stats,
    pub hash: String,
    #[serde(skip)]
    pub folders: Vec<String>,
}

struct Found {
    folder: usize,
    path: PathBuf,
    relative: String,
    size: u64,
    modified: i64,
}

fn ms(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn file_name_lower(path_or_name: &str) -> String {
    path_or_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path_or_name)
        .trim()
        .to_lowercase()
}

fn extension_lower(file_name: &str) -> Option<&str> {
    let (stem, ext) = file_name.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty()).then_some(ext)
}

/// Whether a single relative directory component is a known cache, log, crash, or temp folder.
pub fn is_default_cache_dir(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    DEFAULT_CACHE_DIRS.contains(&lower.as_str())
        || DEFAULT_CACHE_DIR_PREFIXES.iter().any(|p| lower.starts_with(p))
}

/// Whether a file name/path has a cache, log, lock, crash dump, or temp extension.
pub fn is_default_cache_file(path_or_name: &str) -> bool {
    let name = file_name_lower(path_or_name);
    if matches!(name.as_str(), ".lock" | ".lck") {
        return true;
    }
    extension_lower(&name).is_some_and(|ext| DEFAULT_CACHE_EXTENSIONS.contains(&ext))
}

/// LevelDB / IndexedDB stores recent write-ahead updates in `*.log` files alongside `CURRENT`
/// and `MANIFEST-*`. Preserve those journals so saves in Chromium/Electron/Unity IndexedDB are
/// never truncated.
fn is_leveldb_journal(path: &Path, relative: Option<&str>) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !name.to_ascii_lowercase().ends_with(".log") {
        return false;
    }
    if let Some(rel) = relative {
        let mut parts = rel.split('/');
        let _ = parts.next_back();
        if parts.any(|seg| matches!(seg.to_ascii_lowercase().as_str(), "indexeddb" | "leveldb")) {
            return true;
        }
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    if parent.join("CURRENT").is_file() {
        return true;
    }
    if let Ok(rd) = fs::read_dir(parent) {
        for item in rd.flatten().take(64) {
            let n = item.file_name().to_string_lossy().to_ascii_lowercase();
            if n.starts_with("manifest-") || n.ends_with(".ldb") || n.ends_with(".sst") {
                return true;
            }
        }
    }
    false
}

/// Whether a non-cache file looks like real game progress, profile, or settings data.
pub fn is_likely_progress_file(path_or_name: &str) -> bool {
    let name = file_name_lower(path_or_name);
    if name.is_empty() || is_default_cache_file(&name) {
        return false;
    }
    if extension_lower(&name).is_some_and(|ext| LIKELY_PROGRESS_EXTENSIONS.contains(&ext)) {
        return true;
    }
    LIKELY_PROGRESS_KEYWORDS.iter().any(|kw| name.contains(kw))
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn matches_any_dir_prefix(pattern: &str, dir_parts: &[&str]) -> bool {
    let mut prefix = String::new();
    for (idx, part) in dir_parts.iter().enumerate() {
        if idx > 0 {
            prefix.push('/');
        }
        prefix.push_str(part);
        if glob_match(pattern, &prefix) {
            return true;
        }
    }
    false
}

/// Whether `relative` (normalized with `/`) matches any user-configured exclusion pattern.
pub fn matches_custom_exclusion(relative: &str, is_dir: bool, exclusions: &[String]) -> bool {
    let rel = relative.replace('\\', "/").trim_matches('/').to_lowercase();
    if rel.is_empty() {
        return false;
    }
    let parts: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return false;
    }
    let file_name = *parts.last().unwrap_or(&"");
    let dir_parts: &[&str] = if is_dir { &parts } else { &parts[..parts.len().saturating_sub(1)] };

    for raw in exclusions {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut pat = trimmed.replace('\\', "/");
        while let Some(rest) = pat.strip_prefix("./") {
            pat = rest.to_string();
        }
        let pat = pat.trim_start_matches('/');
        let dir_only = pat.ends_with('/');
        let pat = pat.trim_end_matches('/').to_lowercase();
        if pat.is_empty() {
            continue;
        }

        let has_slash = pat.contains('/');
        let has_wildcard = pat.contains('*') || pat.contains('?');
        let matched = if has_slash {
            if has_wildcard {
                (!dir_only && glob_match(&pat, &rel)) || matches_any_dir_prefix(&pat, dir_parts)
            } else {
                ((!dir_only || is_dir) && rel == pat) || rel.starts_with(&format!("{pat}/"))
            }
        } else if has_wildcard {
            if dir_only {
                dir_parts.iter().any(|p| glob_match(&pat, p))
            } else {
                parts.iter().any(|p| glob_match(&pat, p)) || glob_match(&pat, &rel)
            }
        } else if dir_only {
            dir_parts.iter().any(|p| *p == pat)
        } else if pat.starts_with('.') && pat.len() > 1 {
            (!is_dir && file_name.ends_with(&pat)) || parts.iter().any(|p| *p == pat)
        } else {
            parts.iter().any(|p| *p == pat)
        };
        if matched {
            return true;
        }
    }
    false
}

fn count_ignored_tree(dir: &Path) -> (usize, u64) {
    let mut count = 0usize;
    let mut bytes = 0u64;
    for entry in WalkDir::new(dir).follow_links(false).into_iter().flatten() {
        if entry.file_type().is_file() {
            count += 1;
            if let Ok(meta) = entry.metadata() {
                bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    (count, bytes)
}

type Scan = (Vec<Found>, Vec<(usize, String)>, Stats);

fn scan_with_exclusions(folders: &[PathBuf], exclusions: &[String]) -> Result<Scan> {
    let (mut files, mut empty, mut stats) = (vec![], vec![], Stats::default());
    for (folder, root) in folders.iter().enumerate() {
        if !root.exists() {
            continue;
        }
        if fs::symlink_metadata(root)?.file_type().is_symlink() {
            bail!(
                "{}",
                crate::i18n::msg_params(
                    "err.saves.symlink_root",
                    serde_json::json!({ "path": root.display().to_string() })
                )
            );
        }
        let mut seen_dirs: Vec<String> = vec![];
        let mut included_rel_files: Vec<String> = vec![];
        let mut it = WalkDir::new(root).follow_links(false).sort_by_file_name().into_iter();
        while let Some(next) = it.next() {
            let entry = next.with_context(|| format!("não deu para ler {}", root.display()))?;
            if entry.depth() == 0 {
                continue;
            }
            let is_dir = entry.file_type().is_dir();
            let is_symlink = entry.file_type().is_symlink();
            let relative: Option<String> = entry
                .path()
                .strip_prefix(root)?
                .components()
                .map(|c| c.as_os_str().to_str())
                .collect::<Option<Vec<_>>>()
                .map(|parts| parts.join("/"));

            if is_dir && is_default_cache_dir(&entry.file_name().to_string_lossy()) {
                let (count, bytes) = count_ignored_tree(entry.path());
                stats.ignored_cache_files += count;
                stats.ignored_bytes = stats.ignored_bytes.saturating_add(bytes);
                it.skip_current_dir();
                continue;
            }
            if !is_dir
                && is_default_cache_file(&entry.file_name().to_string_lossy())
                && !is_leveldb_journal(entry.path(), relative.as_deref())
            {
                if !is_symlink {
                    let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    stats.ignored_cache_files += 1;
                    stats.ignored_bytes = stats.ignored_bytes.saturating_add(bytes);
                }
                continue;
            }
            if let Some(rel) = relative.as_deref() {
                if is_dir && matches_custom_exclusion(rel, true, exclusions) {
                    let (count, bytes) = count_ignored_tree(entry.path());
                    stats.ignored_custom_files += count;
                    stats.ignored_bytes = stats.ignored_bytes.saturating_add(bytes);
                    it.skip_current_dir();
                    continue;
                }
                if !is_dir && matches_custom_exclusion(rel, false, exclusions) {
                    if !is_symlink {
                        let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                        stats.ignored_custom_files += 1;
                        stats.ignored_bytes = stats.ignored_bytes.saturating_add(bytes);
                    }
                    continue;
                }
            }

            let relative = relative.ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.invalid_filename")))?;
            if safe_relative(relative.split('/')).is_none() {
                // Restoring would refuse it, so better to say it now.
                bail!(
                    "{}",
                    crate::i18n::msg_params(
                        "err.saves.invalid_filename_path",
                        serde_json::json!({ "path": relative })
                    )
                );
            }
            if is_symlink {
                bail!(
                    "{}",
                    crate::i18n::msg_params(
                        "err.saves.nested_symlink",
                        serde_json::json!({ "path": relative })
                    )
                );
            } else if is_dir {
                seen_dirs.push(relative);
            } else {
                let meta = entry.metadata()?;
                let modified = meta.modified().map(ms).unwrap_or(0);
                stats.files += 1;
                stats.bytes += meta.len();
                stats.newest = stats.newest.max(Some(modified));
                if is_likely_progress_file(&relative) || is_leveldb_journal(entry.path(), Some(&relative)) {
                    stats.likely_progress_files += 1;
                }
                included_rel_files.push(relative.clone());
                files.push(Found { folder, path: entry.into_path(), relative, size: meta.len(), modified });
            }
            if stats.files > MAX_FILES || stats.bytes > MAX_BYTES {
                bail!("{}", crate::i18n::msg("err.saves.too_large"));
            }
        }
        // Compute empty directories over the filtered tree so removing an ignored temp file
        // inside a folder never changes the backup hash.
        for dir_rel in &seen_dirs {
            let prefix = format!("{dir_rel}/");
            let has_included_file = included_rel_files.iter().any(|f| f.starts_with(&prefix));
            let has_included_child_dir = seen_dirs.iter().any(|d| d.starts_with(&prefix));
            if !has_included_file && !has_included_child_dir {
                empty.push((folder, dir_rel.clone()));
            }
        }
    }
    Ok((files, empty, stats))
}

pub fn stats(folders: &[PathBuf]) -> Result<Stats> {
    stats_with_exclusions(folders, &[])
}

pub fn stats_with_exclusions(folders: &[PathBuf], exclusions: &[String]) -> Result<Stats> {
    Ok(scan_with_exclusions(folders, exclusions)?.2)
}

pub fn preview_with_exclusions(folders: &[PathBuf], exclusions: &[String]) -> Result<Preview> {
    let (files, _, stats) = scan_with_exclusions(folders, exclusions)?;
    let multi = folders.len() > 1;
    let label_for = |f: &Found| -> String {
        if !multi {
            return f.relative.clone();
        }
        let base = folders
            .get(f.folder)
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("pasta-{}", f.folder + 1));
        format!("{base}/{}", f.relative)
    };
    let mut sample_files: Vec<String> = files
        .iter()
        .filter(|f| is_likely_progress_file(&f.relative))
        .take(MAX_SAMPLE_FILES)
        .map(&label_for)
        .collect();
    let remaining = MAX_SAMPLE_FILES.saturating_sub(sample_files.len());
    if remaining > 0 {
        sample_files.extend(
            files
                .iter()
                .filter(|f| !is_likely_progress_file(&f.relative))
                .take(remaining)
                .map(&label_for),
        );
    }
    let ignored_total = stats.ignored_cache_files + stats.ignored_custom_files;
    let (only_cache, warning) = if stats.files == 0 && ignored_total > 0 {
        (true, Some(crate::i18n::msg("err.saves.warning_only_cache")))
    } else if stats.files > 0 && stats.likely_progress_files == 0 {
        (false, Some(crate::i18n::msg("err.saves.warning_no_typical")))
    } else {
        (false, None)
    };
    Ok(Preview {
        files: stats.files,
        bytes: stats.bytes,
        newest: stats.newest,
        sample_files,
        ignored_cache_files: stats.ignored_cache_files,
        ignored_custom_files: stats.ignored_custom_files,
        ignored_bytes: stats.ignored_bytes,
        likely_progress_files: stats.likely_progress_files,
        only_cache,
        warning,
    })
}

/// Copies and says what was copied.
fn copy_hashing(from: &mut dyn Read, to: &mut dyn Write) -> Result<(u64, String)> {
    let (mut hash, mut buf, mut total) = (Sha256::new(), vec![0u8; 128 * 1024], 0u64);
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            return Ok((total, format!("{:x}", hash.finalize())));
        }
        hash.update(&buf[..n]);
        to.write_all(&buf[..n])?;
        total += n as u64;
    }
}

fn hash_of(entries: &[Entry], empty: &[(usize, String)]) -> String {
    let mut lines: Vec<String> = entries
        .iter()
        .map(|e| format!("f\0{}/{}\0{}\n", e.folder, e.path, e.sha256))
        .chain(empty.iter().map(|(folder, path)| format!("d\0{folder}/{path}\n")))
        .collect();
    lines.sort();
    format!("{:x}", Sha256::digest(lines.concat()))
}

/// The hash of the saves as they are now, comparable with [`Backup::hash`].
pub fn current_hash(folders: &[PathBuf]) -> Result<String> {
    current_hash_with_exclusions(folders, &[])
}

/// The hash of the non-ignored saves as they are now, comparable with [`Backup::hash`].
pub fn current_hash_with_exclusions(folders: &[PathBuf], exclusions: &[String]) -> Result<String> {
    let (files, empty, _) = scan_with_exclusions(folders, exclusions)?;
    let mut entries = vec![];
    for f in files {
        let (size, sha256) = copy_hashing(&mut File::open(&f.path)?, &mut std::io::sink())?;
        entries.push(Entry { folder: f.folder, path: f.relative, size, modified: f.modified, sha256 });
    }
    Ok(hash_of(&entries, &empty))
}

pub struct Header<'a> {
    pub title: &'a str,
    pub pc: &'a str,
    pub reason: Reason,
}

/// Backs up the folders into `store`. `None` when they are equal to `last`.
pub fn create(store: &Path, header: &Header, folders: &[PathBuf], portable: Vec<String>, last: Option<&str>) -> Result<Option<Backup>> {
    create_with_exclusions(store, header, folders, portable, last, &[])
}

/// Backs up the folders into `store`, skipping default caches and `exclusions`. `None` when equal to `last`.
pub fn create_with_exclusions(
    store: &Path,
    header: &Header,
    folders: &[PathBuf],
    portable: Vec<String>,
    last: Option<&str>,
    exclusions: &[String],
) -> Result<Option<Backup>> {
    let (files, empty, stats) = scan_with_exclusions(folders, exclusions)?;
    if files.is_empty() {
        if stats.ignored_cache_files > 0 || stats.ignored_custom_files > 0 {
            bail!("{}", crate::i18n::msg("err.saves.only_cache"));
        }
        bail!("{}", crate::i18n::msg("err.saves.no_saves"));
    }
    fs::create_dir_all(store)?;
    let part = store.join(format!("{}.part", uuid::Uuid::new_v4()));
    let made = (|| -> Result<Manifest> {
        let mut zip = zip::ZipWriter::new(File::create(&part)?);
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut entries = Vec::with_capacity(files.len());
        for f in &files {
            zip.start_file(format!("{}/{}", f.folder, f.relative), options.large_file(f.size > u32::MAX as u64 / 2))?;
            let mut file = File::open(&f.path).with_context(|| format!("não deu para ler {}", f.relative))?;
            let (size, sha256) = copy_hashing(&mut file, &mut zip)?;
            let now = f.path.metadata()?;
            if size != f.size || now.modified().map(ms).unwrap_or(0) != f.modified {
                bail!("{}", crate::i18n::msg("err.saves.game_still_writing"));
            }
            entries.push(Entry { folder: f.folder, path: f.relative.clone(), size, modified: f.modified, sha256 });
        }
        let manifest = Manifest {
            version: 1,
            title: header.title.into(),
            pc: header.pc.into(),
            reason: header.reason,
            created_at: ms(SystemTime::now()),
            stats,
            hash: hash_of(&entries, &empty),
            folders: portable,
            entries,
            empty,
        };
        zip.start_file(MANIFEST, options)?;
        zip.write_all(&serde_json::to_vec(&manifest)?)?;
        zip.finish()?.sync_all()?;
        Ok(manifest)
    })();
    let manifest = match made {
        Ok(m) if last != Some(m.hash.as_str()) => m,
        other => {
            let _ = fs::remove_file(&part);
            return other.map(|_| None);
        }
    };
    let mut at = manifest.created_at;
    while store.join(format!("{at}.zip")).exists() {
        at += 1;
    }
    let id = format!("{at}.zip");
    fs::rename(&part, store.join(&id))?;
    prune(store);
    Ok(Some(view(id, manifest)))
}

fn view(id: String, m: Manifest) -> Backup {
    Backup { id, created_at: m.created_at, reason: m.reason, pc: m.pc, stats: m.stats, hash: m.hash, folders: m.folders }
}

pub fn read(file: &Path) -> Result<Backup> {
    let id = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(view(id, manifest(&mut open(file)?)?))
}

fn open(file: &Path) -> Result<zip::ZipArchive<File>> {
    zip::ZipArchive::new(
        File::open(file).context(crate::i18n::msg("err.saves.backup_not_found"))?,
    )
    .context(crate::i18n::msg("err.saves.backup_corrupted"))
}

fn manifest(zip: &mut zip::ZipArchive<File>) -> Result<Manifest> {
    let mut text = Vec::new();
    zip.by_name(MANIFEST)
        .context(crate::i18n::msg("err.saves.not_friendo_backup"))?
        .take(32 * 1024 * 1024)
        .read_to_end(&mut text)?;
    let m: Manifest = serde_json::from_slice(&text).context(crate::i18n::msg("err.saves.backup_corrupted"))?;
    if m.version != 1 {
        bail!("{}", crate::i18n::msg("err.saves.newer_launcher_version"));
    }
    let bytes = m.entries.iter().try_fold(0u64, |sum, e| sum.checked_add(e.size));
    if m.entries.len() > MAX_FILES || m.empty.len() > MAX_FILES || !bytes.is_some_and(|b| b <= MAX_BYTES) {
        bail!("{}", crate::i18n::msg("err.saves.backup_too_large"));
    }
    Ok(m)
}

/// The backups of one game, the newest first.
pub fn list(store: &Path) -> Vec<Backup> {
    let files = fs::read_dir(store).into_iter().flatten().flatten().map(|e| e.path());
    let mut all: Vec<Backup> = files.filter(|p| p.extension().is_some_and(|e| e == "zip")).filter_map(|p| read(&p).ok()).collect();
    all.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
    all
}

fn prune(store: &Path) {
    let all = list(store);
    let (before, normal): (Vec<_>, Vec<_>) = all.into_iter().partition(|b| b.reason == Reason::BeforeRestore);
    for old in normal.into_iter().skip(KEEP).chain(before.into_iter().skip(KEEP_BEFORE_RESTORE)) {
        let _ = fs::remove_file(store.join(old.id));
    }
}

fn copy_file_preserving_mtime(src: &Path, dst: &Path) -> Result<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(src, dst)?;
    if let Ok(meta) = fs::metadata(src) {
        if let Ok(mtime) = meta.modified() {
            if let Ok(f) = fs::OpenOptions::new().write(true).open(dst) {
                let _ = f.set_modified(mtime);
            }
        }
    }
    Ok(())
}

fn copy_dir_tree_preserving(src_dir: &Path, dst_dir: &Path) -> Result<()> {
    fs::create_dir_all(dst_dir)?;
    for next in WalkDir::new(src_dir).follow_links(false) {
        let entry = next.with_context(|| {
            format!("não deu para copiar pasta excluída {}", src_dir.display())
        })?;
        if entry.depth() == 0 {
            continue;
        }
        if entry.file_type().is_symlink() {
            bail!(
                "{}",
                crate::i18n::msg_params(
                    "err.saves.excluded_symlink",
                    serde_json::json!({ "path": src_dir.display().to_string() })
                )
            );
        }
        let Ok(rel) = entry.path().strip_prefix(src_dir) else {
            continue;
        };
        let target_path = dst_dir.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target_path)?;
        } else if entry.file_type().is_file() {
            copy_file_preserving_mtime(entry.path(), &target_path)?;
        }
    }
    Ok(())
}

/// Copies files and directories matching custom `exclusions` from the existing destination folder
/// into the staged `new` folder so atomic swap restoration never deletes excluded user files
/// (such as `screenshots/`).
fn preserve_excluded_paths(target: &Path, new: &Path, exclusions: &[String]) -> Result<()> {
    if exclusions.is_empty() || !target.exists() {
        return Ok(());
    }
    let mut it = WalkDir::new(target).follow_links(false).sort_by_file_name().into_iter();
    while let Some(next) = it.next() {
        let entry = next.with_context(|| format!("não deu para preservar itens excluídos em {}", target.display()))?;
        if entry.depth() == 0 {
            continue;
        }
        let is_symlink = entry.file_type().is_symlink();
        let is_dir = entry.file_type().is_dir();
        let rel_path = entry.path().strip_prefix(target)?;
        let Some(rel_str) = rel_path
            .components()
            .map(|c| c.as_os_str().to_str())
            .collect::<Option<Vec<_>>>()
            .map(|parts| parts.join("/"))
        else {
            continue;
        };
        if is_symlink {
            if matches_custom_exclusion(&rel_str, false, exclusions)
                || matches_custom_exclusion(&rel_str, true, exclusions)
            {
                bail!(
                    "{}",
                    crate::i18n::msg_params(
                        "err.saves.excluded_symlink",
                        serde_json::json!({ "path": rel_str })
                    )
                );
            }
            continue;
        }
        if matches_custom_exclusion(&rel_str, is_dir, exclusions) {
            let dst = new.join(rel_path);
            if is_dir {
                copy_dir_tree_preserving(entry.path(), &dst)?;
                it.skip_current_dir();
            } else if entry.file_type().is_file() {
                copy_file_preserving_mtime(entry.path(), &dst)?;
            }
        }
    }
    Ok(())
}

/// Puts the saves of a backup in `targets` (one per folder of the backup, in its order).
/// Everything is unpacked and checked first; on any error the current saves stay as they were.
pub fn restore(file: &Path, targets: &[PathBuf]) -> Result<()> {
    restore_with_exclusions(file, targets, &[])
}

/// Same as [`restore`], preserving any files/folders in `targets` that match custom `exclusions`
/// and preventing older backups from overwriting currently excluded paths.
pub fn restore_with_exclusions(file: &Path, targets: &[PathBuf], exclusions: &[String]) -> Result<()> {
    let mut zip = open(file)?;
    let m = manifest(&mut zip)?;
    if m.folders.len() != targets.len() {
        bail!(
            "{}",
            crate::i18n::msg_params(
                "err.saves.folder_count_mismatch",
                serde_json::json!({ "backup": m.folders.len(), "current": targets.len() })
            )
        );
    }
    let tag = uuid::Uuid::new_v4().simple().to_string();
    let beside = |target: &Path, what: &str| -> Result<PathBuf> {
        let (parent, name) = target
            .parent()
            .zip(target.file_name())
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.invalid_folder")))?;
        Ok(parent.join(format!("{}.{what}-{}", name.to_string_lossy(), &tag[..8])))
    };
    let mut plan = vec![];
    for target in targets {
        plan.push((target.clone(), beside(target, "friendo-novo")?, beside(target, "friendo-antigo")?));
    }
    let clean = || {
        for (_, new, _) in &plan {
            let _ = fs::remove_dir_all(new);
        }
    };
    let unpacked = (|| -> Result<()> {
        for (_, new, _) in &plan {
            fs::create_dir_all(new).context(crate::i18n::msg("err.saves.cannot_write_beside"))?;
        }
        let place = |folder: usize, relative: &str| -> Result<PathBuf> {
            let new = &plan
                .get(folder)
                .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.backup_corrupted")))?
                .1;
            Ok(new.join(
                safe_relative(relative.split('/'))
                    .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.backup_bad_entry")))?,
            ))
        };
        for (folder, relative) in &m.empty {
            if !exclusions.is_empty() && matches_custom_exclusion(relative, true, exclusions) {
                continue;
            }
            fs::create_dir_all(place(*folder, relative)?)?;
        }
        for e in &m.entries {
            if !exclusions.is_empty() && matches_custom_exclusion(&e.path, false, exclusions) {
                continue;
            }
            let path = place(e.folder, &e.path)?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let entry = zip
                .by_name(&format!("{}/{}", e.folder, e.path))
                .context(crate::i18n::msg("err.saves.backup_incomplete"))?;
            let mut out = File::create_new(&path)?;
            let (size, sha256) = copy_hashing(&mut entry.take(e.size + 1), &mut out)?;
            if size != e.size || sha256 != e.sha256 {
                bail!("{}", crate::i18n::msg("err.saves.backup_corrupted_untouched"));
            }
            let _ = out.set_modified(UNIX_EPOCH + Duration::from_millis(e.modified.max(0) as u64));
        }
        for (target, new, _) in &plan {
            preserve_excluded_paths(target, new, exclusions)?;
        }
        Ok(())
    })();
    if let Err(e) = unpacked {
        clean();
        return Err(e);
    }
    // Swap; undo everything if one folder cannot be moved.
    let mut done: Vec<(&PathBuf, &PathBuf, bool)> = vec![];
    for (target, new, old) in &plan {
        let had = target.exists();
        let moved = if had { fs::rename(target, old) } else { Ok(()) };
        let swapped = moved.and_then(|()| {
            fs::rename(new, target).inspect_err(|_| {
                if had {
                    let _ = fs::rename(old, target);
                }
            })
        });
        if let Err(e) = swapped {
            for (target, old, had) in done.into_iter().rev() {
                let _ = fs::remove_dir_all(target);
                if had {
                    let _ = fs::rename(old, target);
                }
            }
            clean();
            return Err(anyhow!(e).context(crate::i18n::msg("err.saves.folder_in_use")));
        }
        done.push((target, old, had));
    }
    for (_, old, had) in done {
        if had {
            let _ = fs::remove_dir_all(old);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        std::env::temp_dir().join(format!("friendo-backup-{}", uuid::Uuid::new_v4()))
    }
    fn write(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    const HEADER: Header = Header { title: "Nave", pc: "PC", reason: Reason::Manual };

    #[test]
    fn backs_up_only_changes_and_restores_exactly_what_was_there() {
        let dir = temp();
        let (store, a, b) = (dir.join("store"), dir.join("a"), dir.join("b"));
        write(a.join("slot/1.sav"), "um");
        write(b.join("config.ini"), "x=1");
        fs::create_dir_all(a.join("vazia")).unwrap();
        let folders = [a.clone(), b.clone()];
        let tokens = || vec!["%APPDATA%\\a".to_string(), "%APPDATA%\\b".to_string()];
        let first = create(&store, &HEADER, &folders, tokens(), None).unwrap().unwrap();
        assert_eq!(first.stats.files, 2);
        assert_eq!(current_hash(&folders).unwrap(), first.hash);
        assert!(create(&store, &HEADER, &folders, tokens(), Some(&first.hash)).unwrap().is_none());
        assert_eq!(fs::read_dir(&store).unwrap().count(), 1, "no leftovers");

        let when = a.join("slot/1.sav").metadata().unwrap().modified().unwrap();
        write(a.join("slot/1.sav"), "dois");
        write(a.join("slot/2.sav"), "novo");
        restore(&store.join(&first.id), &folders).unwrap();
        assert_eq!(fs::read_to_string(a.join("slot/1.sav")).unwrap(), "um");
        assert_eq!(ms(a.join("slot/1.sav").metadata().unwrap().modified().unwrap()), ms(when));
        assert!(!a.join("slot/2.sav").exists());
        assert!(a.join("vazia").is_dir());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3, "nothing left beside the folders");
        // On a PC that never ran the game.
        restore(&store.join(&first.id), &[dir.join("outro/a"), dir.join("outro/b")]).unwrap();
        assert_eq!(fs::read_to_string(dir.join("outro/b/config.ini")).unwrap(), "x=1");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_bad_backup_never_touches_the_saves() {
        let dir = temp();
        let (store, a) = (dir.join("store"), dir.join("a"));
        write(a.join("1.sav"), "um");
        let good = create(&store, &HEADER, std::slice::from_ref(&a), vec!["x".into()], None).unwrap().unwrap();
        write(a.join("1.sav"), "atual");
        let mut m = manifest(&mut open(&store.join(&good.id)).unwrap()).unwrap();
        let mut forge = |name: &str, change: &dyn Fn(&mut Manifest)| {
            change(&mut m);
            let mut zip = zip::ZipWriter::new(File::create(store.join(name)).unwrap());
            let o = SimpleFileOptions::default();
            for e in &m.entries {
                zip.start_file(format!("{}/{}", e.folder, e.path), o).unwrap();
                zip.write_all(b"um").unwrap();
            }
            zip.start_file(MANIFEST, o).unwrap();
            zip.write_all(&serde_json::to_vec(&m).unwrap()).unwrap();
            zip.finish().unwrap();
            restore(&store.join(name), std::slice::from_ref(&a))
        };
        assert!(forge("hash.zip", &|m| m.entries[0].sha256 = "0".into()).is_err());
        assert!(forge("fora.zip", &|m| m.entries[0].path = "../fora.sav".into()).is_err());
        assert!(forge("pasta.zip", &|m| { m.entries[0].path = "1.sav".into(); m.entries[0].folder = 9; }).is_err());
        assert!(restore(&store.join(&good.id), &[a.clone(), dir.join("b")]).is_err());
        assert_eq!(fs::read_to_string(a.join("1.sav")).unwrap(), "atual");
        assert!(!dir.join("fora.sav").exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keeps_the_last_ones_and_never_backs_up_nothing() {
        let dir = temp();
        let (store, a) = (dir.join("store"), dir.join("a"));
        fs::create_dir_all(&a).unwrap();
        assert!(create(&store, &HEADER, std::slice::from_ref(&a), vec!["x".into()], None).is_err());
        for n in 0..8 {
            write(a.join("1.sav"), &n.to_string());
            let reason = if n < 1 { Reason::BeforeRestore } else { Reason::Auto };
            create(&store, &Header { reason, ..HEADER }, std::slice::from_ref(&a), vec!["x".into()], None).unwrap();
        }
        let left = list(&store);
        assert_eq!(left.iter().filter(|b| b.reason == Reason::Auto).count(), KEEP);
        assert_eq!(left.len(), KEEP + 1);
        assert_eq!(left[0].hash, current_hash(&[a]).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn empty_folder_changes_affect_snapshot_hash() {
        let dir = temp();
        let (store, a) = (dir.join("store"), dir.join("a"));
        write(a.join("1.sav"), "um");
        fs::create_dir_all(a.join("vazia")).unwrap();
        let first = create(&store, &HEADER, std::slice::from_ref(&a), vec!["x".into()], None).unwrap().unwrap();
        assert_eq!(current_hash(std::slice::from_ref(&a)).unwrap(), first.hash);

        fs::remove_dir(a.join("vazia")).unwrap();
        assert_ne!(current_hash(std::slice::from_ref(&a)).unwrap(), first.hash);
        let second = create(&store, &HEADER, std::slice::from_ref(&a), vec!["x".into()], Some(&first.hash)).unwrap();
        assert!(second.is_some(), "removing an empty folder must trigger a new snapshot");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ignores_pushfps_qmlcache_and_refuses_cache_only_backup() {
        let dir = temp();
        let (store, root) = (dir.join("store"), dir.join("PushFPS"));
        write(root.join("PushFPS/cache/qmlcache-26cbfa12/Main.qmlc"), "qml-bytecode");
        write(root.join("PushFPS/cache/qmlcache-26cbfa12/Runtime.jsc"), "js-bytecode");
        write(root.join("GPUCache/data_0"), "gpu-cache-blob");

        let st = stats_with_exclusions(std::slice::from_ref(&root), &[]).unwrap();
        assert_eq!(st.files, 0);
        assert_eq!(st.bytes, 0);
        assert_eq!(st.ignored_cache_files, 3);
        assert_eq!(st.ignored_custom_files, 0);
        assert!(st.ignored_bytes > 0);
        assert_eq!(st.likely_progress_files, 0);

        let prev = preview_with_exclusions(std::slice::from_ref(&root), &[]).unwrap();
        assert_eq!(prev.files, 0);
        assert!(prev.sample_files.is_empty());
        assert_eq!(prev.ignored_cache_files, 3);
        assert!(prev.only_cache);
        assert!(prev.warning.as_deref().is_some_and(|w| w.contains("only_cache")));

        let err = create_with_exclusions(
            &store,
            &HEADER,
            std::slice::from_ref(&root),
            vec!["%LOCALAPPDATA%\\PushFPS".into()],
            None,
            &[],
        )
        .unwrap_err();
        assert!(err.to_string().contains("only_cache"), "{err}");
        assert!(!store.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mixed_folder_excludes_cache_and_custom_patterns_from_hash_preview_and_zip() {
        let dir = temp();
        let (store, root) = (dir.join("store"), dir.join("Jogo"));
        write(root.join("SaveGames/slot1.sav"), "progresso-v1");
        write(root.join("config.ini"), "volume=80");
        write(root.join("ShaderCache/pipeline.bin"), "shader-cache");
        write(root.join("Logs/game.log"), "boot ok");
        write(root.join("autosave.tmp"), "parcial");
        write(root.join("match1.replay"), "replay-bytes");
        write(root.join("screenshots/shot1.png"), "png-bytes");

        let exclusions = vec!["*.replay".to_string(), "screenshots".to_string()];
        let prev = preview_with_exclusions(std::slice::from_ref(&root), &exclusions).unwrap();
        assert_eq!(prev.files, 2);
        assert_eq!(prev.likely_progress_files, 2);
        assert_eq!(prev.ignored_cache_files, 3);
        assert_eq!(prev.ignored_custom_files, 2);
        assert!(prev.ignored_bytes > 0);
        assert!(!prev.only_cache);
        assert!(prev.warning.is_none());
        assert_eq!(prev.sample_files, vec!["SaveGames/slot1.sav", "config.ini"]);

        let created = create_with_exclusions(
            &store,
            &HEADER,
            std::slice::from_ref(&root),
            vec!["%LOCALAPPDATA%\\Jogo".into()],
            None,
            &exclusions,
        )
        .unwrap()
        .unwrap();
        assert_eq!(created.stats.files, 2);
        assert_eq!(created.stats.ignored_cache_files, 3);
        assert_eq!(created.stats.ignored_custom_files, 2);
        assert_eq!(current_hash_with_exclusions(std::slice::from_ref(&root), &exclusions).unwrap(), created.hash);

        // Changing caches or custom-excluded files must not alter the snapshot hash.
        write(root.join("ShaderCache/pipeline.bin"), "shader-cache-v2");
        write(root.join("Logs/game.log"), "mais logs");
        write(root.join("match1.replay"), "replay-v2");
        write(root.join("screenshots/shot2.png"), "png-2");
        assert_eq!(current_hash_with_exclusions(std::slice::from_ref(&root), &exclusions).unwrap(), created.hash);
        assert!(
            create_with_exclusions(
                &store,
                &HEADER,
                std::slice::from_ref(&root),
                vec!["%LOCALAPPDATA%\\Jogo".into()],
                Some(&created.hash),
                &exclusions,
            )
            .unwrap()
            .is_none()
        );

        let mut zip = open(&store.join(&created.id)).unwrap();
        let mut names: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().to_string()).collect();
        names.sort();
        assert_eq!(names, vec!["0/SaveGames/slot1.sav", "0/config.ini", MANIFEST]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preview_warns_when_only_non_progress_files_are_found() {
        let dir = temp();
        let root = dir.join("Media");
        write(root.join("poster.png"), "png");
        write(root.join("intro.mp4"), "mp4");

        let prev = preview_with_exclusions(std::slice::from_ref(&root), &[]).unwrap();
        assert_eq!(prev.files, 2);
        assert_eq!(prev.likely_progress_files, 0);
        assert!(!prev.only_cache);
        assert!(prev.warning.as_deref().is_some_and(|w| w.contains("warning_no_typical")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_and_restores_v1_manifest_without_new_stats_fields() {
        let dir = temp();
        let (zip_path, target) = (dir.join("legacy.zip"), dir.join("restored"));
        fs::create_dir_all(&dir).unwrap();
        let payload = b"save-v1";
        let sha = format!("{:x}", Sha256::digest(payload));
        let legacy_manifest = serde_json::json!({
            "version": 1,
            "title": "Antigo",
            "pc": "PC-Velho",
            "reason": "manual",
            "createdAt": 1700000000000i64,
            "stats": { "files": 1, "bytes": payload.len(), "newest": 1700000000000i64 },
            "hash": "abc",
            "folders": ["%APPDATA%\\Antigo"],
            "entries": [{ "folder": 0, "path": "slot1.sav", "size": payload.len(), "modified": 1700000000000i64, "sha256": sha }],
            "empty": []
        });
        let mut zip = zip::ZipWriter::new(File::create(&zip_path).unwrap());
        let opts = SimpleFileOptions::default();
        zip.start_file("0/slot1.sav", opts).unwrap();
        zip.write_all(payload).unwrap();
        zip.start_file(MANIFEST, opts).unwrap();
        zip.write_all(&serde_json::to_vec(&legacy_manifest).unwrap()).unwrap();
        zip.finish().unwrap();

        let backup = read(&zip_path).unwrap();
        assert_eq!(backup.stats.files, 1);
        assert_eq!(backup.stats.ignored_cache_files, 0);
        assert_eq!(backup.stats.ignored_custom_files, 0);
        assert_eq!(backup.stats.ignored_bytes, 0);
        assert_eq!(backup.stats.likely_progress_files, 0);

        restore(&zip_path, std::slice::from_ref(&target)).unwrap();
        assert_eq!(fs::read(target.join("slot1.sav")).unwrap(), payload);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cache_and_custom_exclusion_helpers_cover_expected_patterns() {
        assert!(is_default_cache_dir("Cache"));
        assert!(is_default_cache_dir("qmlcache-26cbfa12"));
        assert!(is_default_cache_dir("ShaderCache-dx12"));
        assert!(is_default_cache_dir("GPUCache-01"));
        assert!(is_default_cache_dir("CrashDumps"));
        assert!(!is_default_cache_dir("IndexedDB"));
        assert!(!is_default_cache_dir("SaveGames"));

        assert!(is_default_cache_file("Main.QMLC"));
        assert!(is_default_cache_file("crash.dmp"));
        assert!(is_default_cache_file("game.log"));
        assert!(!is_default_cache_file("progress.db"));
        assert!(!is_default_cache_file("slot1.sav"));

        assert!(is_likely_progress_file("slot1.sav"));
        assert!(is_likely_progress_file("progress.db"));
        assert!(is_likely_progress_file("autosave"));
        assert!(!is_likely_progress_file("autosave.log"));
        assert!(!is_likely_progress_file("banner.png"));

        let rules = vec![
            "".to_string(),
            "   ".to_string(),
            "*.bak".to_string(),
            "screenshots/".to_string(),
            "cache/*".to_string(),
            "pasta/arquivo.dat".to_string(),
            "slot?.tmpdata".to_string(),
        ];
        assert!(matches_custom_exclusion("dir/save.BAK", false, &rules));
        assert!(matches_custom_exclusion("screenshots", true, &rules));
        assert!(matches_custom_exclusion("screenshots/shot1.png", false, &rules));
        assert!(!matches_custom_exclusion("screenshots", false, &rules));
        assert!(matches_custom_exclusion("cache/sub/item.bin", false, &rules));
        assert!(matches_custom_exclusion("pasta/arquivo.dat", false, &rules));
        assert!(matches_custom_exclusion("slot1.tmpdata", false, &rules));
        assert!(!matches_custom_exclusion("slot10.tmpdata", false, &rules));
        assert!(!matches_custom_exclusion("SaveGames/slot1.sav", false, &rules));
    }

    #[test]
    fn preserves_leveldb_log_journals_and_keeps_hash_stable_across_ignored_temp_files() {
        let dir = temp();
        let save = dir.join("save");
        write(save.join("IndexedDB").join("game_0.indexeddb.leveldb").join("CURRENT"), "MANIFEST-000001\n");
        write(save.join("IndexedDB").join("game_0.indexeddb.leveldb").join("000003.log"), "recent-progress");
        write(save.join("debug.log"), "diagnostic-log");
        write(save.join("extra").join("temp.tmp"), "ephemeral");

        let s1 = stats_with_exclusions(std::slice::from_ref(&save), &[]).unwrap();
        assert_eq!(s1.files, 2, "CURRENT and LevelDB 000003.log must both be included");
        assert_eq!(s1.ignored_cache_files, 2, "debug.log and temp.tmp must be ignored");
        let h1 = current_hash_with_exclusions(std::slice::from_ref(&save), &[]).unwrap();

        fs::remove_file(save.join("extra").join("temp.tmp")).unwrap();
        let h2 = current_hash_with_exclusions(std::slice::from_ref(&save), &[]).unwrap();
        assert_eq!(h1, h2, "removing an ignored temp file must not alter the filtered backup hash");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn restore_with_exclusions_preserves_excluded_files_even_from_older_backups() {
        let dir = temp();
        let (store, save) = (dir.join("store"), dir.join("save"));
        write(save.join("slot1.sav"), "old-progress");
        write(save.join("screenshots").join("shot.png"), "old-shot");

        // Older backup created BEFORE screenshots/ was excluded.
        let old_backup = create_with_exclusions(
            &store,
            &HEADER,
            std::slice::from_ref(&save),
            vec!["%APPDATA%\\Game".into()],
            None,
            &[],
        )
        .unwrap()
        .unwrap();

        // User updates both save and screenshot, then excludes screenshots/.
        write(save.join("slot1.sav"), "new-progress");
        write(save.join("screenshots").join("shot.png"), "current-shot");
        write(save.join("screenshots").join("extra.png"), "keep-me");
        let exclusions = vec!["screenshots/".to_string()];

        restore_with_exclusions(&store.join(&old_backup.id), std::slice::from_ref(&save), &exclusions).unwrap();
        assert_eq!(fs::read_to_string(save.join("slot1.sav")).unwrap(), "old-progress");
        assert_eq!(fs::read_to_string(save.join("screenshots").join("shot.png")).unwrap(), "current-shot");
        assert_eq!(fs::read_to_string(save.join("screenshots").join("extra.png")).unwrap(), "keep-me");
        fs::remove_dir_all(dir).unwrap();
    }
}
