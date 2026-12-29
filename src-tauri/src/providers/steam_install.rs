//! Steam user library discovery (including not-yet-installed games), `steam://install/<id>`
//! launcher integration, and live download progress watcher (`appmanifest_*.acf`).
//!
//! # Coverage & Ownership Guarantees per Source
//!
//! We never present a game as owned ("tem") unless a source can genuinely confirm it for the
//! active account:
//!
//! 1. **Local manifests (`steamapps/appmanifest_*.acf` across `libraryfolders.vdf`)**
//!    - Covers every game currently installed, queued, downloading, paused, or updating on disk.
//!    - Authoritative for install/download state (`StateFlags`), progress (`BytesDownloaded`,
//!      `BytesToDownload`, `BytesStaged`, `BytesToStage`), `SizeOnDisk`, and manifest `LastPlayed`.
//!
//! 2. **Per-account offline license cache (`userdata/<account_id>/config/licensecache`)
//!    joined with `appcache/packageinfo.vdf` and `appcache/appinfo` (v42 sharded
//!    `appinfo_XX.vdf` or legacy monolithic `appinfo.vdf`)**
//!    - Works 100% locally and offline without any API key.
//!    - `licensecache` is per-account, validated with its trailing CRC-32 and decoded as
//!      `CMsgClientLicenseList`. Expired, cancelled, pending, refunded, and unactivated licenses
//!      are excluded, as is universal Steam Sub `0` (`package_id == 0`, which holds built-in SDKs
//!      and free base tools).
//!    - Active Steam Family Sharing (`Borrowed`, `0x4000`) licenses cached for the account are
//!      included because Steam allows installing and playing them directly from the user's library.
//!    - `packageinfo.vdf` and `appinfo` are **never** used alone to claim ownership because they
//!      are shared across all local Steam accounts and cache viewed/expired store items; they are
//!      strictly queried for packages already confirmed in the active account's `licensecache`.
//!    - Limitation without an API key: games whose `appinfo` metadata has never been fetched by
//!      the local Steam client (no title/type in `appinfo`) cannot be titled offline and are not
//!      fabricated.
//!
//! 3. **Per-account `userdata/<account_id>/config/localconfig.vdf`**
//!    - Used **only** to enrich `playTimeMs` and `lastPlayedAt` on already-confirmed games.
//!    - Never used as standalone proof of ownership because Steam retains entries for expired
//!      free weekends, refunded games, demos, and previously shared titles.
//!
//! 4. **Online complements (optional, used automatically when already configured in the app)**
//!    - **Steam Web API (`IPlayerService/GetOwnedGames/v0001/`)** when `steam_api_key` is stored
//!      in `SecretVault` and `steam_id64` is available (vault or active local Steam account):
//!      returns the authoritative server-side list of directly owned games (including titles
//!      never cached locally in `appinfo`) with playtime and last-played timestamps.
//!    - **Friendo Voice `platform_stats` (`player_library` / `platform-games`)** when the user is
//!      signed into Friendo Voice: adds Steam games synced to their Friendo Voice profile with
//!      playtime and last-played timestamps (works even if Steam is not installed locally or
//!      without a personal `steam_api_key`).

use crate::db::Database;
use crate::models::ShellSettings;
use crate::providers::steam;
use crate::social::friendo_voice::FriendoVoiceManager;
use crate::social::platform_stats;
use crate::social::player::LibraryCache;
use crate::system;
use crate::vault::SecretVault;
use anyhow::{bail, Result};
use keyvalues_parser::{Obj, Parser};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::sync::Notify;

// Steam EAppState bitmasks (`appmanifest_*.acf` StateFlags)
const STATE_UNINSTALLED: u32 = 1;
const STATE_UPDATE_REQUIRED: u32 = 2;
const STATE_FULLY_INSTALLED: u32 = 4;
const STATE_UPDATE_RUNNING: u32 = 256;
const STATE_UPDATE_PAUSED: u32 = 512;
const STATE_UPDATE_STARTED: u32 = 1024;
const STATE_UNINSTALLING: u32 = 2048;
const STATE_RECONFIGURING: u32 = 65536;

// Steam ELicenseFlags bitmasks that indicate a non-active / revoked / expired license
const LICENSE_FLAG_PENDING: u32 = 0x0004;
const LICENSE_FLAG_EXPIRED: u32 = 0x0008;
const LICENSE_FLAG_CANCELLED_BY_USER: u32 = 0x0010;
const LICENSE_FLAG_CANCELLED_BY_ADMIN: u32 = 0x0020;
const LICENSE_FLAG_CANCELLED_FRAUD: u32 = 0x0400;
const LICENSE_FLAG_NOT_ACTIVATED: u32 = 0x0800;
const LICENSE_FLAG_PENDING_REFUND: u32 = 0x2000;

const INACTIVE_LICENSE_FLAGS: u32 = LICENSE_FLAG_PENDING
    | LICENSE_FLAG_EXPIRED
    | LICENSE_FLAG_CANCELLED_BY_USER
    | LICENSE_FLAG_CANCELLED_BY_ADMIN
    | LICENSE_FLAG_CANCELLED_FRAUD
    | LICENSE_FLAG_NOT_ACTIVATED
    | LICENSE_FLAG_PENDING_REFUND;

/// Event emitted only while Steam has active downloads (and once with an empty list when the
/// last active download finishes).
pub const STEAM_DOWNLOADS_EVENT: &str = "steam-downloads-changed";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SteamGameState {
    Installed,
    NotInstalled,
    Queued,
    Downloading,
    Paused,
    Updating,
}

impl SteamGameState {
    pub fn is_active_download(self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Downloading | Self::Paused | Self::Updating
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamLibraryGame {
    pub app_id: u32,
    pub title: String,
    pub state: SteamGameState,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub size_on_disk: u64,
    pub play_time_ms: u64,
    pub last_played_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamLibraryResponse {
    pub available: bool,
    pub games: Vec<SteamLibraryGame>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamManifestProgress {
    pub app_id: u32,
    pub name: String,
    pub install_dir: String,
    pub state_flags: u32,
    pub state: SteamGameState,
    pub bytes_downloaded: u64,
    pub bytes_to_download: u64,
    pub bytes_staged: u64,
    pub bytes_to_stage: u64,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub size_on_disk: u64,
    pub last_played_at: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppInfoMeta {
    pub name: Option<String>,
    pub app_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComplementSteamGame {
    pub app_id: u32,
    pub title: String,
    pub play_time_ms: u64,
    pub last_played_at: Option<i64>,
}

// ============================================================================
// Shared Windows file reading (`FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`)
// ============================================================================

/// Opens a file with full Windows sharing flags so reading Steam files while the Steam client
/// is actively writing them never fails with sharing violations or blocks Steam.
pub fn read_bytes_shared(path: &Path) -> std::io::Result<Vec<u8>> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        const FILE_SHARE_WRITE: u32 = 2;
        const FILE_SHARE_DELETE: u32 = 4;
        let mut f = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .open(path)?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        Ok(buf)
    }
    #[cfg(not(windows))]
    {
        let mut f = std::fs::File::open(path)?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        Ok(buf)
    }
}

pub fn read_string_shared(path: &Path) -> std::io::Result<String> {
    let bytes = read_bytes_shared(path)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

// ============================================================================
// `steam://install/<id>` validation & launch
// ============================================================================

/// Validates a numeric Steam AppID string (`1..=u32::MAX`) and returns `steam://install/<id>`.
pub fn build_install_uri(app_id: u32) -> Result<String> {
    if app_id == 0 {
        bail!("{}", crate::i18n::msg("err.steam.invalid_app_id"));
    }
    let uri = format!("steam://install/{app_id}");
    system::open::check_target(&uri)?;
    Ok(uri)
}

/// Validates a raw numeric AppID string (helper for parsing external IDs safely).
pub fn parse_numeric_app_id(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    trimmed.parse::<u32>().ok().filter(|&id| id > 0)
}

/// Asks the official Steam client to install `app_id` via `steam://install/<id>`.
pub fn trigger_steam_install(app_id: u32) -> Result<()> {
    if steam::get_steam_path().is_none() {
        bail!("{}", crate::i18n::msg("err.steam.not_installed"));
    }
    let uri = build_install_uri(app_id)?;
    system::open::open_target(&uri)
        .map_err(|_| anyhow::anyhow!("{}", crate::i18n::msg("err.steam.install_launch_failed")))
}

// ============================================================================
// `appmanifest_*.acf` parsing & StateFlags classification
// ============================================================================

/// Maps Steam `StateFlags` + byte counters onto our 6 normalized states.
pub fn classify_manifest_state(
    state_flags: u32,
    bytes_downloaded: u64,
    bytes_to_download: u64,
) -> SteamGameState {
    let has = |mask: u32| (state_flags & mask) != 0;
    let active_bits = STATE_UPDATE_RUNNING | STATE_UPDATE_PAUSED | STATE_UPDATE_STARTED | STATE_UPDATE_REQUIRED;

    if has(STATE_UNINSTALLING) || (has(STATE_UNINSTALLED) && !has(active_bits)) {
        return SteamGameState::NotInstalled;
    }
    if has(STATE_UPDATE_PAUSED) {
        return SteamGameState::Paused;
    }
    if has(STATE_UPDATE_RUNNING) {
        return if has(STATE_FULLY_INSTALLED) {
            SteamGameState::Updating
        } else {
            SteamGameState::Downloading
        };
    }
    if has(STATE_UPDATE_STARTED) {
        if has(STATE_FULLY_INSTALLED) {
            return SteamGameState::Updating;
        }
        return if bytes_downloaded > 0 || bytes_to_download > 0 {
            SteamGameState::Downloading
        } else {
            SteamGameState::Queued
        };
    }
    if has(STATE_UPDATE_REQUIRED) {
        return if has(STATE_FULLY_INSTALLED) {
            // StateFlags = 6 (installed + update pending, not running/started/paused) is a
            // scheduled update, not an active download.
            SteamGameState::Installed
        } else {
            SteamGameState::Queued
        };
    }
    if has(STATE_FULLY_INSTALLED) {
        return SteamGameState::Installed;
    }
    if has(STATE_RECONFIGURING) {
        return SteamGameState::Updating;
    }
    SteamGameState::NotInstalled
}

/// Parses an `appmanifest_<appid>.acf` payload including download/staging byte counters.
pub fn parse_manifest_progress(acf_text: &str) -> Option<SteamManifestProgress> {
    let vdf = parse_vdf_tolerant(acf_text)?;
    let root = vdf.value.get_obj()?;

    let app_id = obj_get_str_ci(root, "appid")
        .and_then(parse_numeric_app_id)?;
    let name = obj_get_str_ci(root, "name")
        .unwrap_or_default()
        .trim()
        .to_string();
    let install_dir = obj_get_str_ci(root, "installdir")
        .unwrap_or_default()
        .trim()
        .to_string();
    let state_flags = obj_get_str_ci(root, "StateFlags")
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let bytes_downloaded = obj_get_str_ci(root, "BytesDownloaded")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let bytes_to_download = obj_get_str_ci(root, "BytesToDownload")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let bytes_staged = obj_get_str_ci(root, "BytesStaged")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let bytes_to_stage = obj_get_str_ci(root, "BytesToStage")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let size_on_disk = obj_get_str_ci(root, "SizeOnDisk")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let last_played_at = obj_get_str_ci(root, "LastPlayed")
        .and_then(|s| s.trim().parse::<i64>().ok())
        .filter(|&secs| secs > 0)
        .map(|secs| secs * 1000);

    let state = classify_manifest_state(state_flags, bytes_downloaded, bytes_to_download);
    let (done_bytes, total_bytes) = if state.is_active_download() {
        if bytes_to_download > 0 {
            (bytes_downloaded.min(bytes_to_download), bytes_to_download)
        } else if bytes_to_stage > 0 {
            (bytes_staged.min(bytes_to_stage), bytes_to_stage)
        } else {
            (bytes_downloaded, bytes_to_download)
        }
    } else {
        // Finished manifests keep historical BytesDownloaded/BytesToDownload from the last patch.
        (0, 0)
    };

    Some(SteamManifestProgress {
        app_id,
        name,
        install_dir,
        state_flags,
        state,
        bytes_downloaded,
        bytes_to_download,
        bytes_staged,
        bytes_to_stage,
        done_bytes,
        total_bytes,
        size_on_disk,
        last_played_at,
    })
}

/// Reads every `appmanifest_*.acf` across all configured Steam library folders using shared reads.
pub fn scan_manifests(steam_path: &Path) -> Vec<SteamManifestProgress> {
    let lib_vdf_path = steam_path.join("steamapps").join("libraryfolders.vdf");
    let lib_vdf_raw = read_string_shared(&lib_vdf_path).unwrap_or_else(|_| {
        let alt = steam_path.join("config").join("libraryfolders.vdf");
        read_string_shared(&alt).unwrap_or_default()
    });
    let libraries = steam::parse_library_folders(&lib_vdf_raw, steam_path);

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for lib in libraries {
        let steamapps = lib.join("steamapps");
        let Ok(entries) = std::fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                continue;
            }
            let Ok(raw) = read_string_shared(&path) else {
                continue;
            };
            if let Some(m) = parse_manifest_progress(&raw) {
                if seen.insert(m.app_id) {
                    out.push(m);
                }
            }
        }
    }
    out
}

// ============================================================================
// Steam local binary caches: `licensecache`, `packageinfo.vdf`, `appinfo` (v27..v42)
// ============================================================================

/// Minimal Numerical Recipes `ran1` / Valve `CUniformRandomStream` PRNG used by Steam's
/// `userdata/<account_id>/config/licensecache` XOR layer.
struct ValveRandomStream {
    idum: i32,
    iy: i32,
    iv: [i32; 32],
}

impl ValveRandomStream {
    const IA: i32 = 16807;
    const IM: i32 = 2_147_483_647;
    const IQ: i32 = 127773;
    const IR: i32 = 2836;
    const NTAB: usize = 32;
    const NDIV: i32 = 1 + (Self::IM - 1) / (Self::NTAB as i32);

    fn new(account_id: u32) -> Self {
        let signed = account_id as i32;
        let idum = if signed < 0 { signed } else { signed.wrapping_neg() };
        Self {
            idum,
            iy: 0,
            iv: [0; Self::NTAB],
        }
    }

    fn next_raw(&mut self) -> i32 {
        if self.idum <= 0 || self.iy == 0 {
            let neg = self.idum.wrapping_neg();
            self.idum = if neg < 1 { 1 } else { neg };
            for j in (0..(Self::NTAB + 8)).rev() {
                let k = self.idum / Self::IQ;
                self.idum = Self::IA * (self.idum - k * Self::IQ) - Self::IR * k;
                if self.idum < 0 {
                    self.idum += Self::IM;
                }
                if j < Self::NTAB {
                    self.iv[j] = self.idum;
                }
            }
            self.iy = self.iv[0];
        }
        let k = self.idum / Self::IQ;
        self.idum = Self::IA * (self.idum - k * Self::IQ) - Self::IR * k;
        if self.idum < 0 {
            self.idum += Self::IM;
        }
        let j = (self.iy / Self::NDIV) as usize;
        self.iy = self.iv[j];
        self.iv[j] = self.idum;
        self.iy
    }

    /// `RandomInt(32, 126)` (inclusive), matching Steam's licensecache XOR byte stream.
    fn next_xor_byte(&mut self) -> u8 {
        const RANGE: u32 = 95; // 126 - 32 + 1
        const MAX_ACCEPTABLE: u32 = 0x7FFF_FFFF - ((0x8000_0000u32) % RANGE) - 1;
        loop {
            let n = self.next_raw() as u32;
            if n <= MAX_ACCEPTABLE {
                return (32 + (n % RANGE)) as u8;
            }
        }
    }
}

/// Applies the symmetric XOR stream used by Steam's `licensecache`.
pub fn xor_licensecache(data: &[u8], account_id: u32) -> Vec<u8> {
    let mut rng = ValveRandomStream::new(account_id);
    data.iter().map(|&b| b ^ rng.next_xor_byte()).collect()
}

/// Decodes `userdata/<account_id>/config/licensecache` and returns active `package_id`s
/// owned or actively playable (e.g. Steam Families) by `account_id`.
/// Returns `None` if the file is missing, truncated, fails its trailing CRC-32 check, or
/// fails protobuf parsing — never guesses on corrupt/unverified data.
pub fn parse_licensecache_active_packages(raw: &[u8], account_id: u32) -> Option<HashSet<u32>> {
    if raw.len() < 8 {
        return None;
    }
    let decoded = xor_licensecache(raw, account_id);
    let split = decoded.len().checked_sub(4)?;
    let payload = &decoded[..split];
    let stored_crc = u32::from_le_bytes([
        decoded[split],
        decoded[split + 1],
        decoded[split + 2],
        decoded[split + 3],
    ]);
    let computed_crc = crc32fast::hash(payload);
    if stored_crc != computed_crc {
        return None;
    }

    parse_client_license_list_protobuf(payload)
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut val = 0u64;
    let mut shift = 0u32;
    while *pos < buf.len() && shift < 64 {
        let b = buf[*pos];
        *pos += 1;
        val |= u64::from(b & 0x7F) << shift;
        if (b & 0x80) == 0 {
            return Some(val);
        }
        shift += 7;
    }
    None
}

fn skip_pb_field(buf: &[u8], pos: &mut usize, wire_type: u64) -> Option<()> {
    match wire_type {
        0 => {
            read_varint(buf, pos)?;
            Some(())
        }
        1 => {
            *pos = pos.checked_add(8)?;
            (*pos <= buf.len()).then_some(())
        }
        2 => {
            let len = read_varint(buf, pos)? as usize;
            *pos = pos.checked_add(len)?;
            (*pos <= buf.len()).then_some(())
        }
        5 => {
            *pos = pos.checked_add(4)?;
            (*pos <= buf.len()).then_some(())
        }
        _ => None,
    }
}

/// Parses `CMsgClientLicenseList` protobuf payload:
/// - field 1 (varint): `eresult` (must be 1 = OK when present)
/// - field 2 (len-delimited, repeated): `License`
///   - field 1 (varint): `package_id`
///   - field 7 (varint): `flags` (`ELicenseFlags`)
///   - field 9 (varint): `license_type` (`ELicenseType`; 0 = NoLicense)
fn parse_client_license_list_protobuf(payload: &[u8]) -> Option<HashSet<u32>> {
    let mut pos = 0usize;
    let mut eresult: Option<u64> = None;
    let mut packages = HashSet::new();

    while pos < payload.len() {
        let tag = read_varint(payload, &mut pos)?;
        let field_num = tag >> 3;
        let wire_type = tag & 7;
        match (field_num, wire_type) {
            (1, 0) => {
                eresult = Some(read_varint(payload, &mut pos)?);
            }
            (2, 2) => {
                let len = read_varint(payload, &mut pos)? as usize;
                let end = pos.checked_add(len)?;
                if end > payload.len() {
                    return None;
                }
                let sub = &payload[pos..end];
                pos = end;
                if let Some(pkg) = parse_license_entry_protobuf(sub)? {
                    if pkg > 0 {
                        packages.insert(pkg);
                    }
                }
            }
            _ => skip_pb_field(payload, &mut pos, wire_type)?,
        }
    }

    if eresult.is_some_and(|e| e != 1) {
        return None;
    }
    Some(packages)
}

fn parse_license_entry_protobuf(sub: &[u8]) -> Option<Option<u32>> {
    let mut pos = 0usize;
    let mut package_id: Option<u32> = None;
    let mut flags: u32 = 0;
    let mut license_type: u32 = 1;

    while pos < sub.len() {
        let tag = read_varint(sub, &mut pos)?;
        let field_num = tag >> 3;
        let wire_type = tag & 7;
        match (field_num, wire_type) {
            (1, 0) => {
                package_id = u32::try_from(read_varint(sub, &mut pos)?).ok();
            }
            (7, 0) => {
                flags = read_varint(sub, &mut pos)? as u32;
            }
            (9, 0) => {
                license_type = read_varint(sub, &mut pos)? as u32;
            }
            _ => skip_pb_field(sub, &mut pos, wire_type)?,
        }
    }

    if license_type == 0 || (flags & INACTIVE_LICENSE_FLAGS) != 0 {
        return Some(None);
    }
    Some(package_id)
}

/// Parses `appcache/packageinfo.vdf` (magic `0x06565527` or `0x06565528`) into `package_id -> app_ids`.
pub fn parse_packageinfo_bytes(bytes: &[u8]) -> HashMap<u32, Vec<u32>> {
    let mut out = HashMap::new();
    if bytes.len() < 8 {
        return out;
    }
    let magic = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    // 0x06565527: sha1(20) + change_number(4) = 24 bytes
    // 0x06565528: sha1(20) + change_number(4) + token(8) = 32 bytes
    let header_skip = match magic {
        0x0656_5527 => 24usize,
        0x0656_5528 => 32usize,
        _ => return out,
    };

    let mut pos = 8usize;
    while pos + 4 <= bytes.len() {
        let pkg_id = u32::from_le_bytes([
            bytes[pos],
            bytes[pos + 1],
            bytes[pos + 2],
            bytes[pos + 3],
        ]);
        pos += 4;
        if pkg_id == 0xFFFF_FFFF {
            break;
        }
        let Some(after_hdr) = pos.checked_add(header_skip) else {
            break;
        };
        if after_hdr >= bytes.len() {
            break;
        }
        pos = after_hdr;
        let Some(app_ids) = parse_packageinfo_bvdf_entry(bytes, &mut pos) else {
            break;
        };
        if !app_ids.is_empty() {
            out.insert(pkg_id, app_ids);
        }
    }
    out
}

fn parse_packageinfo_bvdf_entry(bytes: &[u8], pos: &mut usize) -> Option<Vec<u32>> {
    let mut stack: Vec<String> = Vec::new();
    let mut app_ids = Vec::new();

    while *pos < bytes.len() {
        let tag = bytes[*pos];
        *pos += 1;
        if tag == 0x08 {
            if stack.is_empty() {
                return Some(app_ids);
            }
            stack.pop();
            continue;
        }
        let key = read_cstr_lossy(bytes, pos)?;
        match tag {
            0x00 => {
                if stack.len() > 24 {
                    return None;
                }
                stack.push(key.to_ascii_lowercase());
            }
            0x01 => {
                read_cstr_lossy(bytes, pos)?;
            }
            0x02 => {
                if *pos + 4 > bytes.len() {
                    return None;
                }
                let val = u32::from_le_bytes([
                    bytes[*pos],
                    bytes[*pos + 1],
                    bytes[*pos + 2],
                    bytes[*pos + 3],
                ]);
                *pos += 4;
                if stack.last().is_some_and(|s| s == "appids") && val > 0 {
                    app_ids.push(val);
                }
            }
            0x03 | 0x04 | 0x06 => {
                if *pos + 4 > bytes.len() {
                    return None;
                }
                *pos += 4;
            }
            0x05 => {
                while *pos + 1 < bytes.len() {
                    let ch = u16::from_le_bytes([bytes[*pos], bytes[*pos + 1]]);
                    *pos += 2;
                    if ch == 0 {
                        break;
                    }
                }
            }
            0x07 | 0x0A => {
                if *pos + 8 > bytes.len() {
                    return None;
                }
                *pos += 8;
            }
            _ => return None,
        }
    }
    None
}

/// Loads `appid -> AppInfoMeta { name, app_type }` from either modern sharded
/// `appcache/appinfo/appinfo_*.vdf` (v42, magic `0x0756442A`) or legacy monolithic
/// `appcache/appinfo.vdf` (v27/v28/v29), using shared file reads.
pub fn load_appinfo_meta(steam_path: &Path) -> HashMap<u32, AppInfoMeta> {
    let mut out = HashMap::new();

    // 1. Modern sharded directory (`appcache/appinfo/appinfo_00.vdf` .. `appinfo_ff.vdf`, v42)
    let shard_dir = steam_path.join("appcache").join("appinfo");
    if let Ok(entries) = std::fs::read_dir(&shard_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !name.starts_with("appinfo_") || !name.ends_with(".vdf") {
                continue;
            }
            if let Ok(bytes) = read_bytes_shared(&path) {
                parse_appinfo_v42_shard(&bytes, &mut out);
            }
        }
    }

    // 2. Legacy monolithic `appcache/appinfo.vdf` (v27/v28/v29) if shards weren't present
    if out.is_empty() {
        let legacy = steam_path.join("appcache").join("appinfo.vdf");
        if let Ok(bytes) = read_bytes_shared(&legacy) {
            parse_appinfo_legacy(&bytes, &mut out);
        }
    }

    out
}

/// Parses a single Steam v42 (`0x0756442A`) shard file (`appcache/appinfo/appinfo_XX.vdf`).
pub fn parse_appinfo_v42_shard(bytes: &[u8], out: &mut HashMap<u32, AppInfoMeta>) {
    const HEADER_LEN: usize = 44;
    if bytes.len() < HEADER_LEN {
        return;
    }
    let read_u32 = |off: usize| -> u32 {
        u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    };
    let magic = read_u32(0);
    if magic != 0x0756_442A {
        return;
    }
    let app_count = read_u32(16) as usize;
    let index_bytes = read_u32(20) as usize;
    let string_count = read_u32(24) as usize;
    let string_bytes = read_u32(28) as usize;
    let data_bytes = read_u32(32) as usize;

    if app_count == 0 || index_bytes < app_count.saturating_mul(12) {
        return;
    }
    let entry_size = index_bytes / app_count;
    if entry_size < 12 || entry_size.saturating_mul(app_count) != index_bytes {
        return;
    }

    let Some(str_off) = HEADER_LEN.checked_add(index_bytes) else {
        return;
    };
    let Some(data_off) = str_off.checked_add(string_bytes) else {
        return;
    };
    let Some(end_off) = data_off.checked_add(data_bytes) else {
        return;
    };
    if end_off > bytes.len() {
        return;
    }

    // Parse string table (`string_count` NUL-terminated strings in `bytes[str_off..data_off]`)
    let mut strings = Vec::with_capacity(string_count.min(250_000));
    let mut sp = str_off;
    while sp < data_off && strings.len() < string_count {
        let start = sp;
        while sp < data_off && bytes[sp] != 0 {
            sp += 1;
        }
        strings.push(String::from_utf8_lossy(&bytes[start..sp]).into_owned());
        if sp < data_off {
            sp += 1;
        }
    }

    // Each app payload in `bytes[data_off..end_off]` starts with a 20-byte binary VDF SHA-1.
    for i in 0..app_count {
        let eoff = HEADER_LEN + i * entry_size;
        let app_id = read_u32(eoff);
        let rel_off = read_u32(eoff + 4) as usize;
        let size = read_u32(eoff + 8) as usize;
        if app_id == 0 || size <= 20 {
            continue;
        }
        let Some(vdf_start) = data_off.checked_add(rel_off).and_then(|v| v.checked_add(20)) else {
            continue;
        };
        let Some(vdf_end) = data_off.checked_add(rel_off).and_then(|v| v.checked_add(size)) else {
            continue;
        };
        if vdf_end > end_off {
            continue;
        }
        let meta = extract_common_meta(&bytes[vdf_start..vdf_end], Some(&strings));
        if meta.name.is_some() || meta.app_type.is_some() {
            out.insert(app_id, meta);
        }
    }
}

/// Parses legacy monolithic `appcache/appinfo.vdf` (v27 `0x07564427`, v28 `0x07564428`, v29 `0x07564429`).
pub fn parse_appinfo_legacy(bytes: &[u8], out: &mut HashMap<u32, AppInfoMeta>) {
    if bytes.len() < 16 {
        return;
    }
    let magic = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let (version, mut pos, string_table): (u32, usize, Option<Vec<String>>) = match magic {
        0x0756_4427 => (27, 8, None),
        0x0756_4428 => (28, 8, None),
        0x0756_4429 => {
            let table_offset = u64::from_le_bytes([
                bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14],
                bytes[15],
            ]) as usize;
            let table = parse_v29_string_table(bytes, table_offset);
            (29, 16, table)
        }
        _ => return,
    };

    let header_skip = if version >= 28 { 60usize } else { 40usize };
    while pos + 8 <= bytes.len() {
        let app_id = u32::from_le_bytes([
            bytes[pos],
            bytes[pos + 1],
            bytes[pos + 2],
            bytes[pos + 3],
        ]);
        pos += 4;
        if app_id == 0 {
            break;
        }
        let entry_size = u32::from_le_bytes([
            bytes[pos],
            bytes[pos + 1],
            bytes[pos + 2],
            bytes[pos + 3],
        ]) as usize;
        pos += 4;
        let Some(next_pos) = pos.checked_add(entry_size) else {
            break;
        };
        if next_pos > bytes.len() {
            break;
        }
        if pos + header_skip < next_pos {
            let vdf_slice = &bytes[pos + header_skip..next_pos];
            let meta = extract_common_meta(vdf_slice, string_table.as_deref());
            if meta.name.is_some() || meta.app_type.is_some() {
                out.insert(app_id, meta);
            }
        }
        pos = next_pos;
    }
}

fn parse_v29_string_table(bytes: &[u8], offset: usize) -> Option<Vec<String>> {
    if offset + 4 > bytes.len() {
        return None;
    }
    let count = u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ]) as usize;
    let mut table = Vec::with_capacity(count.min(250_000));
    let mut pos = offset + 4;
    for _ in 0..count {
        if pos >= bytes.len() {
            break;
        }
        let start = pos;
        while pos < bytes.len() && bytes[pos] != 0 {
            pos += 1;
        }
        table.push(String::from_utf8_lossy(&bytes[start..pos]).into_owned());
        if pos < bytes.len() {
            pos += 1;
        }
    }
    Some(table)
}

fn read_cstr_lossy(bytes: &[u8], pos: &mut usize) -> Option<String> {
    if *pos >= bytes.len() {
        return None;
    }
    let start = *pos;
    while *pos < bytes.len() && bytes[*pos] != 0 {
        *pos += 1;
    }
    let s = String::from_utf8_lossy(&bytes[start..*pos]).into_owned();
    if *pos < bytes.len() {
        *pos += 1;
    }
    Some(s)
}

fn read_bvdf_key_lossy(
    bytes: &[u8],
    pos: &mut usize,
    string_table: Option<&[String]>,
) -> Option<String> {
    if let Some(table) = string_table {
        if *pos + 4 > bytes.len() {
            return None;
        }
        let idx = u32::from_le_bytes([
            bytes[*pos],
            bytes[*pos + 1],
            bytes[*pos + 2],
            bytes[*pos + 3],
        ]) as usize;
        *pos += 4;
        table.get(idx).cloned()
    } else {
        read_cstr_lossy(bytes, pos)
    }
}

/// Extracts `common.name` and `common.type` from a Steam binary VDF payload.
fn extract_common_meta(bytes: &[u8], string_table: Option<&[String]>) -> AppInfoMeta {
    let mut meta = AppInfoMeta::default();
    let mut pos = 0usize;
    let mut stack: Vec<String> = Vec::new();

    while pos < bytes.len() {
        let tag = bytes[pos];
        pos += 1;
        if tag == 0x08 {
            if stack.is_empty() {
                break;
            }
            stack.pop();
            continue;
        }
        let Some(key) = read_bvdf_key_lossy(bytes, &mut pos, string_table) else {
            break;
        };
        let key_l = key.to_ascii_lowercase();
        match tag {
            0x00 => {
                if stack.len() > 24 {
                    break;
                }
                stack.push(key_l);
            }
            0x01 => {
                let Some(val) = read_cstr_lossy(bytes, &mut pos) else {
                    break;
                };
                let in_common = (stack.len() == 2 && stack[0] == "appinfo" && stack[1] == "common")
                    || (stack.len() == 1 && stack[0] == "common");
                if in_common {
                    if key_l == "name" && !val.trim().is_empty() {
                        meta.name = Some(val.trim().to_string());
                    } else if key_l == "type" && !val.trim().is_empty() {
                        meta.app_type = Some(val.trim().to_ascii_lowercase());
                    }
                    if meta.name.is_some() && meta.app_type.is_some() {
                        break;
                    }
                }
            }
            0x02 | 0x03 | 0x04 | 0x06 => {
                if pos + 4 > bytes.len() {
                    break;
                }
                pos += 4;
            }
            0x05 => {
                while pos + 1 < bytes.len() {
                    let ch = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]);
                    pos += 2;
                    if ch == 0 {
                        break;
                    }
                }
            }
            0x07 | 0x0A => {
                if pos + 8 > bytes.len() {
                    break;
                }
                pos += 8;
            }
            _ => break,
        }
    }

    meta
}

// ============================================================================
// Online Complements (Steam Web API + Friendo Voice platform_stats)
// ============================================================================

/// Fetches owned Steam games from `IPlayerService/GetOwnedGames/v0001/` when both
/// `steam_api_key` and `steam_id64` are available. Returns an empty list on any error or
/// when credentials are not configured.
async fn fetch_web_api_owned_games(
    vault: &SecretVault,
    local_steam_id64: Option<u64>,
) -> Vec<ComplementSteamGame> {
    let Ok(Some(api_key)) = vault.get_secret("steam_api_key") else {
        return Vec::new();
    };
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Vec::new();
    }
    let steam_id64 = vault
        .get_secret("steam_id64")
        .ok()
        .flatten()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .or(local_steam_id64);
    let Some(sid) = steam_id64 else {
        return Vec::new();
    };

    let Ok(client) = reqwest::Client::builder()
        .user_agent(concat!("FriendoLauncher/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(12))
        .build()
    else {
        return Vec::new();
    };
    let url = format!(
        "https://api.steampowered.com/IPlayerService/GetOwnedGames/v0001/?key={}&steamid={sid}&include_appinfo=1&include_played_free_games=1&format=json",
        crate::providers::win_util::url_encode_component(api_key)
    );
    let Ok(resp) = client.get(&url).send().await else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(json) = resp.json::<serde_json::Value>().await else {
        return Vec::new();
    };
    parse_web_api_owned_games_json(&json)
}

pub fn parse_web_api_owned_games_json(json: &serde_json::Value) -> Vec<ComplementSteamGame> {
    let Some(arr) = json.pointer("/response/games").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(app_id) = item
            .get("appid")
            .and_then(|v| v.as_u64())
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&id| id > 0)
        else {
            continue;
        };
        let title = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() {
            continue;
        }
        let play_time_ms = item
            .get("playtime_forever")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            .saturating_mul(60_000);
        let last_played_at = item
            .get("rtime_last_played")
            .and_then(|v| v.as_i64())
            .filter(|&secs| secs > 0)
            .map(|secs| secs * 1000);
        out.push(ComplementSteamGame {
            app_id,
            title,
            play_time_ms,
            last_played_at,
        });
    }
    out
}

/// Fetches Steam games already synced to the user's Friendo Voice profile (`platform_stats.rs`).
async fn fetch_friendo_voice_steam_games(
    player_library: &LibraryCache,
    fv: &FriendoVoiceManager,
    vault: &SecretVault,
    settings: &ShellSettings,
) -> Vec<ComplementSteamGame> {
    let Some(token) = fv.load_token(vault) else {
        return Vec::new();
    };
    let Ok(me) = fv.get_me(&settings.friendo_voice_api_url, &token).await else {
        return Vec::new();
    };
    let Ok(http) = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
    else {
        return Vec::new();
    };
    let Ok(lib) = player_library
        .get(&http, &settings.friendo_voice_media_url, &token, &me.id, false)
        .await
    else {
        return Vec::new();
    };
    complement_from_platform_games(&lib.items)
}

pub fn complement_from_platform_games(
    items: &[platform_stats::PlatformGame],
) -> Vec<ComplementSteamGame> {
    let mut out = Vec::new();
    for item in items {
        if !item.provider.eq_ignore_ascii_case("steam") {
            continue;
        }
        let Some(app_id) = parse_numeric_app_id(&item.external_id) else {
            continue;
        };
        let title = item.name.trim().to_string();
        if title.is_empty() {
            continue;
        }
        let play_time_ms = item
            .total_ms
            .filter(|v| *v > 0.0)
            .map(|v| v as u64)
            .unwrap_or(0);
        let last_played_at = item
            .last_played_at
            .filter(|v| *v > 0.0)
            .map(|v| v as i64);
        out.push(ComplementSteamGame {
            app_id,
            title,
            play_time_ms,
            last_played_at,
        });
    }
    out
}

// ============================================================================
// Unified `steam_library()` Assembly
// ============================================================================

/// Pure local-directory assembly (testable with temporary Steam folders, never touching the host).
pub fn build_steam_library_from_sources(
    steam_path: Option<&Path>,
    account_id: Option<u32>,
    show_steam_tools: bool,
    complements: &[ComplementSteamGame],
) -> SteamLibraryResponse {
    let mut by_app: HashMap<u32, SteamLibraryGame> = HashMap::new();
    let mut appinfo_meta: HashMap<u32, AppInfoMeta> = HashMap::new();
    let mut localconfig_playtime: HashMap<u32, (u64, Option<i64>)> = HashMap::new();

    let mut available = false;

    if let Some(sp) = steam_path {
        if sp.is_dir() {
            available = true;
            appinfo_meta = load_appinfo_meta(sp);

            // 1. Load localconfig.vdf for playtime/lastPlayedAt ENRICHMENT ONLY (never ownership!)
            if let Some(uid) = account_id {
                let lc_path = sp
                    .join("userdata")
                    .join(uid.to_string())
                    .join("config")
                    .join("localconfig.vdf");
                if let Ok(raw) = read_string_shared(&lc_path) {
                    localconfig_playtime = steam::parse_localconfig_playtime(&raw);
                }
            }

            // 2. Installed / active download manifests (`appmanifest_*.acf`)
            for m in scan_manifests(sp) {
                let meta = appinfo_meta.get(&m.app_id);
                let title = if !m.name.is_empty() {
                    m.name.clone()
                } else if let Some(n) = meta.and_then(|x| x.name.clone()) {
                    n
                } else {
                    continue;
                };
                let app_type = meta.and_then(|x| x.app_type.as_deref());
                if is_filtered_steam_app(m.app_id, &title, app_type, show_steam_tools) {
                    continue;
                }
                let (pt_ms, lp_ms) = localconfig_playtime
                    .get(&m.app_id)
                    .copied()
                    .unwrap_or((0, None));
                let last_played_at = max_opt_i64(lp_ms, m.last_played_at);
                by_app.insert(
                    m.app_id,
                    SteamLibraryGame {
                        app_id: m.app_id,
                        title,
                        state: m.state,
                        done_bytes: m.done_bytes,
                        total_bytes: m.total_bytes,
                        size_on_disk: m.size_on_disk,
                        play_time_ms: pt_ms,
                        last_played_at,
                    },
                );
            }

            // 3. Confirmed per-account offline licenses (`userdata/<uid>/config/licensecache` + `packageinfo.vdf`)
            if let Some(uid) = account_id {
                let lc_cache_path = sp
                    .join("userdata")
                    .join(uid.to_string())
                    .join("config")
                    .join("licensecache");
                let pkg_path = sp.join("appcache").join("packageinfo.vdf");
                if let (Ok(lc_raw), Ok(pkg_raw)) =
                    (read_bytes_shared(&lc_cache_path), read_bytes_shared(&pkg_path))
                {
                    if let Some(active_pkgs) = parse_licensecache_active_packages(&lc_raw, uid) {
                        let pkg_map = parse_packageinfo_bytes(&pkg_raw);
                        for pkg_id in active_pkgs {
                            let Some(app_ids) = pkg_map.get(&pkg_id) else {
                                continue;
                            };
                            for &app_id in app_ids {
                                if by_app.contains_key(&app_id) {
                                    continue;
                                }
                                let Some(meta) = appinfo_meta.get(&app_id) else {
                                    // Cannot confirm title or type locally: do not fabricate.
                                    continue;
                                };
                                let Some(title) = meta.name.as_deref().filter(|s| !s.is_empty()) else {
                                    continue;
                                };
                                // For un-installed license entries, require explicit game/tool type
                                // so DLCs, configs, betas, demos, and soundtracks never leak in.
                                let app_type = meta.app_type.as_deref();
                                if !is_library_eligible_type(app_type, show_steam_tools)
                                    || is_filtered_steam_app(app_id, title, app_type, show_steam_tools)
                                {
                                    continue;
                                }
                                let (pt_ms, lp_ms) = localconfig_playtime
                                    .get(&app_id)
                                    .copied()
                                    .unwrap_or((0, None));
                                by_app.insert(
                                    app_id,
                                    SteamLibraryGame {
                                        app_id,
                                        title: title.to_string(),
                                        state: SteamGameState::NotInstalled,
                                        done_bytes: 0,
                                        total_bytes: 0,
                                        size_on_disk: 0,
                                        play_time_ms: pt_ms,
                                        last_played_at: lp_ms,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    // 4. Online complements (Steam Web API + Friendo Voice platform_stats)
    if !complements.is_empty() {
        available = true;
    }
    for comp in complements {
        let app_type = appinfo_meta
            .get(&comp.app_id)
            .and_then(|m| m.app_type.as_deref());
        if is_filtered_steam_app(comp.app_id, &comp.title, app_type, show_steam_tools) {
            continue;
        }
        let (lc_pt, lc_lp) = localconfig_playtime
            .get(&comp.app_id)
            .copied()
            .unwrap_or((0, None));
        let entry = by_app.entry(comp.app_id).or_insert_with(|| SteamLibraryGame {
            app_id: comp.app_id,
            title: comp.title.clone(),
            state: SteamGameState::NotInstalled,
            done_bytes: 0,
            total_bytes: 0,
            size_on_disk: 0,
            play_time_ms: 0,
            last_played_at: None,
        });
        if entry.title.is_empty() {
            entry.title = comp.title.clone();
        }
        entry.play_time_ms = entry.play_time_ms.max(comp.play_time_ms).max(lc_pt);
        entry.last_played_at = max_opt_i64(max_opt_i64(entry.last_played_at, comp.last_played_at), lc_lp);
    }

    let mut games: Vec<SteamLibraryGame> = by_app.into_values().collect();
    games.sort_by(|a, b| {
        state_sort_rank(a.state)
            .cmp(&state_sort_rank(b.state))
            .then_with(|| b.last_played_at.cmp(&a.last_played_at))
            .then_with(|| b.play_time_ms.cmp(&a.play_time_ms))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });

    SteamLibraryResponse { available, games }
}

fn state_sort_rank(state: SteamGameState) -> u8 {
    match state {
        SteamGameState::Downloading | SteamGameState::Updating => 0,
        SteamGameState::Queued | SteamGameState::Paused => 1,
        SteamGameState::Installed => 2,
        SteamGameState::NotInstalled => 3,
    }
}

fn max_opt_i64(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.max(y)),
        (Some(x), None) => Some(x),
        (None, Some(y)) => Some(y),
        (None, None) => None,
    }
}

fn is_library_eligible_type(app_type: Option<&str>, show_steam_tools: bool) -> bool {
    match app_type.map(|t| t.to_ascii_lowercase()).as_deref() {
        Some("game") => true,
        Some("tool" | "application" | "hardware") => show_steam_tools,
        _ => false,
    }
}

fn is_filtered_steam_app(
    app_id: u32,
    title: &str,
    app_type: Option<&str>,
    show_steam_tools: bool,
) -> bool {
    if matches!(
        app_type.map(|t| t.to_ascii_lowercase()).as_deref(),
        Some("dlc" | "music" | "config" | "video" | "series" | "beta" | "demo")
    ) {
        return true;
    }
    steam::is_steam_non_game(app_id, title, app_type, show_steam_tools)
}

/// Top-level async entry point used by the `steam_library` Tauri command.
pub async fn load_steam_library(
    db: &Database,
    vault: &SecretVault,
    fv: &FriendoVoiceManager,
    player_library: &LibraryCache,
) -> SteamLibraryResponse {
    let settings = db.get_settings();
    let show_tools = settings.show_steam_tools;

    let steam_path = tokio::task::spawn_blocking(steam::get_steam_path)
        .await
        .ok()
        .flatten();
    let account = match &steam_path {
        Some(sp) => {
            let sp_clone = sp.clone();
            tokio::task::spawn_blocking(move || steam::get_active_steam_account(&sp_clone))
                .await
                .ok()
                .flatten()
        }
        None => None,
    };
    let account_id = account.map(|(uid, _)| uid);
    let local_sid64 = account.map(|(_, sid)| sid);

    let (web_games, fv_games) = tokio::join!(
        fetch_web_api_owned_games(vault, local_sid64),
        fetch_friendo_voice_steam_games(player_library, fv, vault, &settings),
    );
    let mut complements = web_games;
    complements.extend(fv_games);

    tokio::task::spawn_blocking(move || {
        build_steam_library_from_sources(
            steam_path.as_deref(),
            account_id,
            show_tools,
            &complements,
        )
    })
    .await
    .unwrap_or(SteamLibraryResponse {
        available: false,
        games: Vec::new(),
    })
}

// ============================================================================
// Steam Download Watcher (`steam-downloads-changed` + library refresh on finish)
// ============================================================================

/// Pure state-machine tracking transitions of active Steam downloads so unit tests can
/// verify exact emit/finish semantics without spawning background threads or touching Steam.
#[derive(Default)]
pub struct SteamDownloadTracker {
    active_ids: HashSet<u32>,
    last_emitted: Option<Vec<SteamLibraryGame>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DownloadTickOutcome {
    /// `Some(list)` when `steam-downloads-changed` should be emitted; `None` when silent.
    pub emit: Option<Vec<SteamLibraryGame>>,
    /// AppIDs that were previously downloading/updating and have now transitioned to `Installed`.
    pub finished_app_ids: Vec<u32>,
    /// Whether any download is currently active (controls fast vs idle poll cadence).
    pub has_active: bool,
}

impl SteamDownloadTracker {
    pub fn update(&mut self, manifests: &[SteamManifestProgress], show_steam_tools: bool) -> DownloadTickOutcome {
        let mut current_active = Vec::new();
        let mut next_active_ids = HashSet::new();
        let mut installed_ids = HashSet::new();
        let mut seen_ids = HashSet::new();

        for m in manifests {
            if is_filtered_steam_app(m.app_id, &m.name, None, show_steam_tools) {
                continue;
            }
            seen_ids.insert(m.app_id);
            if m.state.is_active_download() {
                next_active_ids.insert(m.app_id);
                current_active.push(SteamLibraryGame {
                    app_id: m.app_id,
                    title: m.name.clone(),
                    state: m.state,
                    done_bytes: m.done_bytes,
                    total_bytes: m.total_bytes,
                    size_on_disk: m.size_on_disk,
                    play_time_ms: 0,
                    last_played_at: m.last_played_at,
                });
            } else if m.state == SteamGameState::Installed {
                installed_ids.insert(m.app_id);
            }
        }
        // Keep previously active IDs that transiently vanished from one scan (e.g. manifest
        // locked/rewritten mid-read) so their transition to Installed is not missed.
        for &id in &self.active_ids {
            if !seen_ids.contains(&id) {
                next_active_ids.insert(id);
            }
        }
        current_active.sort_by_key(|g| g.app_id);

        let mut finished_app_ids: Vec<u32> = self
            .active_ids
            .iter()
            .filter(|id| !next_active_ids.contains(id) && installed_ids.contains(id))
            .copied()
            .collect();
        finished_app_ids.sort_unstable();

        let has_active = !current_active.is_empty();
        let had_active = self.last_emitted.is_some();

        let emit = if has_active {
            if self.last_emitted.as_ref() != Some(&current_active) {
                self.last_emitted = Some(current_active.clone());
                Some(current_active)
            } else {
                None
            }
        } else if had_active {
            // Transitioned from active -> empty: emit once so listeners clear active progress,
            // then remain completely silent while idle.
            self.last_emitted = None;
            Some(Vec::new())
        } else {
            None
        };

        self.active_ids = next_active_ids;
        DownloadTickOutcome {
            emit,
            finished_app_ids,
            has_active,
        }
    }
}

/// Manages the background poller that watches Steam `appmanifest_*.acf` downloads and refreshes
/// the launcher library through the existing Steam provider scan when a download finishes.
#[derive(Default)]
pub struct SteamDownloadWatcher {
    wake: Arc<Notify>,
}

impl SteamDownloadWatcher {
    pub fn new() -> Self {
        Self {
            wake: Arc::new(Notify::new()),
        }
    }

    /// Wakes the watcher immediately (e.g. right after `install_steam_game` opens Steam).
    pub fn nudge(&self) {
        self.wake.notify_one();
    }

    /// Spawns the lightweight background poller on the Tauri async runtime.
    pub fn start(&self, app: AppHandle, db: Arc<Database>) {
        let wake = self.wake.clone();
        tauri::async_runtime::spawn(async move {
            let mut tracker = SteamDownloadTracker::default();
            let mut refresh_pending = false;
            loop {
                let settings = db.get_settings();
                let show_tools = settings.show_steam_tools;
                let manifests = tokio::task::spawn_blocking(|| {
                    steam::get_steam_path()
                        .map(|sp| scan_manifests(&sp))
                        .unwrap_or_default()
                })
                .await
                .unwrap_or_default();

                let outcome = tracker.update(&manifests, show_tools);
                if let Some(payload) = outcome.emit {
                    let _ = app.emit(STEAM_DOWNLOADS_EVENT, &payload);
                }
                if !outcome.finished_app_ids.is_empty() {
                    refresh_pending = true;
                }
                if refresh_pending {
                    let db_ref = db.clone();
                    let app_ref = app.clone();
                    let settings_clone = settings.clone();
                    let res = tokio::task::spawn_blocking(move || -> Result<usize, String> {
                        let (games, _) = steam::scan_steam_games(&settings_clone)
                            .map_err(|e| e.to_string())?;
                        let count = games.len();
                        db_ref.upsert_games(&games).map_err(|e| e.to_string())?;
                        Ok(count)
                    })
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()));
                    match res {
                        Ok(updated) => {
                            refresh_pending = false;
                            if updated > 0 {
                                // Reuse the existing library refresh notification listened to by Shell.tsx.
                                let _ = app_ref.emit("library-art-updated", updated);
                            }
                        }
                        Err(err) => {
                            eprintln!("[steam-watcher] library refresh failed, will retry: {err}");
                        }
                    }
                }

                let wait = if outcome.has_active {
                    Duration::from_secs(1)
                } else {
                    Duration::from_secs(5)
                };
                tokio::select! {
                    _ = tokio::time::sleep(wait) => {}
                    _ = wake.notified() => {}
                }
            }
        });
    }
}

// ============================================================================
// VDF helpers (local to avoid coupling to private helpers in steam.rs)
// ============================================================================

fn parse_vdf_tolerant(text: &str) -> Option<keyvalues_parser::Vdf<'_>> {
    Parser::new()
        .parse(text)
        .or_else(|_| Parser::new().literal_special_chars(true).parse(text))
        .ok()
        .map(|p| p.into_vdf())
}

fn obj_get_str_ci<'a, 't>(obj: &'a Obj<'t>, key: &str) -> Option<&'a str> {
    if let Some(vals) = obj.get(key) {
        if let Some(s) = vals.first().and_then(|v| v.get_str()) {
            return Some(s);
        }
    }
    for (k, vals) in obj.iter() {
        if k.eq_ignore_ascii_case(key) {
            if let Some(s) = vals.first().and_then(|v| v.get_str()) {
                return Some(s);
            }
        }
    }
    None
}

// ============================================================================
// Unit Tests (100% synthetic temp folders & sample payloads — never touches host Steam)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let mut b = (v & 0x7F) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out.push(b);
            if v == 0 {
                break;
            }
        }
    }

    fn build_licensecache(account_id: u32, entries: &[(u32, u32, u32)]) -> Vec<u8> {
        let mut payload = Vec::new();
        // field 1: eresult = 1
        payload.push(0x08);
        payload.push(0x01);
        for &(pkg_id, flags, license_type) in entries {
            let mut sub = Vec::new();
            // field 1: package_id
            sub.push(0x08);
            encode_varint(u64::from(pkg_id), &mut sub);
            // field 7: flags
            sub.push(0x38);
            encode_varint(u64::from(flags), &mut sub);
            // field 9: license_type
            sub.push(0x48);
            encode_varint(u64::from(license_type), &mut sub);
            payload.push(0x12);
            encode_varint(sub.len() as u64, &mut payload);
            payload.extend_from_slice(&sub);
        }
        let crc = crc32fast::hash(&payload);
        payload.extend_from_slice(&crc.to_le_bytes());
        xor_licensecache(&payload, account_id)
    }

    fn build_packageinfo(packages: &[(u32, &[u32])]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0x0656_5528u32.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes()); // universe
        for &(pkg_id, app_ids) in packages {
            out.extend_from_slice(&pkg_id.to_le_bytes());
            out.extend_from_slice(&[0u8; 32]); // sha1 + change_number + token
            // Root map: "<pkg_id>" { "appids" { "0": appid, ... } }
            out.push(0x00);
            out.extend_from_slice(pkg_id.to_string().as_bytes());
            out.push(0);
            out.push(0x00);
            out.extend_from_slice(b"appids\0");
            for (i, &aid) in app_ids.iter().enumerate() {
                out.push(0x02);
                out.extend_from_slice(i.to_string().as_bytes());
                out.push(0);
                out.extend_from_slice(&aid.to_le_bytes());
            }
            out.push(0x08); // end appids
            out.push(0x08); // end pkg
            out.push(0x08); // end root
        }
        out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        out
    }

    fn build_appinfo_v42_shard(apps: &[(u32, &str, &str)]) -> Vec<u8> {
        let strings = ["appinfo", "common", "name", "type"];
        let mut str_table = Vec::new();
        for s in strings {
            str_table.extend_from_slice(s.as_bytes());
            str_table.push(0);
        }

        let mut data = Vec::new();
        let mut index = Vec::new();
        for &(app_id, name, app_type) in apps {
            let off = data.len() as u32;
            let mut entry = Vec::new();
            entry.extend_from_slice(&[0xAAu8; 20]); // binary VDF sha1
            // 0x00 "appinfo"(0) { 0x00 "common"(1) { 0x01 "name"(2) val, 0x01 "type"(3) val } }
            entry.push(0x00);
            entry.extend_from_slice(&0u32.to_le_bytes());
            entry.push(0x00);
            entry.extend_from_slice(&1u32.to_le_bytes());
            entry.push(0x01);
            entry.extend_from_slice(&2u32.to_le_bytes());
            entry.extend_from_slice(name.as_bytes());
            entry.push(0);
            entry.push(0x01);
            entry.extend_from_slice(&3u32.to_le_bytes());
            entry.extend_from_slice(app_type.as_bytes());
            entry.push(0);
            entry.push(0x08); // end common
            entry.push(0x08); // end appinfo
            entry.push(0x08); // end root

            let sz = entry.len() as u32;
            data.extend_from_slice(&entry);

            // 80-byte index entry
            let mut idx_row = vec![0u8; 80];
            idx_row[0..4].copy_from_slice(&app_id.to_le_bytes());
            idx_row[4..8].copy_from_slice(&off.to_le_bytes());
            idx_row[8..12].copy_from_slice(&sz.to_le_bytes());
            index.extend_from_slice(&idx_row);
        }

        let mut out = Vec::new();
        out.extend_from_slice(&0x0756_442Au32.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes()); // universe
        out.extend_from_slice(&0u32.to_le_bytes()); // shard_index
        out.extend_from_slice(&256u32.to_le_bytes()); // shard_count
        out.extend_from_slice(&(apps.len() as u32).to_le_bytes());
        out.extend_from_slice(&(index.len() as u32).to_le_bytes());
        out.extend_from_slice(&(strings.len() as u32).to_le_bytes());
        out.extend_from_slice(&(str_table.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&[0u8; 8]); // checksum/reserved -> total header 44 bytes
        out.extend_from_slice(&index);
        out.extend_from_slice(&str_table);
        out.extend_from_slice(&data);
        out
    }

    #[test]
    fn validates_install_uri_and_rejects_non_numeric_ids() {
        assert_eq!(build_install_uri(730).unwrap(), "steam://install/730");
        assert!(build_install_uri(0).is_err());
        assert_eq!(parse_numeric_app_id("570"), Some(570));
        assert_eq!(parse_numeric_app_id("0"), None);
        assert_eq!(parse_numeric_app_id("570 -evil"), None);
        assert_eq!(parse_numeric_app_id("abc"), None);
    }

    #[test]
    fn classifies_all_manifest_states_and_progress_bytes() {
        let installed = parse_manifest_progress(
            r#""AppState" { "appid" "730" "name" "Counter-Strike 2" "StateFlags" "4" "SizeOnDisk" "45000" "BytesDownloaded" "12000" "BytesToDownload" "12000" "LastPlayed" "1730000000" }"#,
        )
        .unwrap();
        assert_eq!(installed.state, SteamGameState::Installed);
        assert_eq!(installed.done_bytes, 0, "installed manifest ignores leftover patch bytes");
        assert_eq!(installed.total_bytes, 0);
        assert_eq!(installed.size_on_disk, 45000);

        let downloading = parse_manifest_progress(
            r#""AppState" { "appid" "620" "name" "Portal 2" "StateFlags" "1026" "BytesDownloaded" "500" "BytesToDownload" "2000" }"#,
        )
        .unwrap();
        assert_eq!(downloading.state, SteamGameState::Downloading);
        assert_eq!(downloading.done_bytes, 500);
        assert_eq!(downloading.total_bytes, 2000);

        let paused = parse_manifest_progress(
            r#""AppState" { "appid" "620" "name" "Portal 2" "StateFlags" "514" "BytesDownloaded" "700" "BytesToDownload" "2000" }"#,
        )
        .unwrap();
        assert_eq!(paused.state, SteamGameState::Paused);
        assert_eq!(paused.done_bytes, 700);

        let queued = parse_manifest_progress(
            r#""AppState" { "appid" "620" "name" "Portal 2" "StateFlags" "2" "BytesDownloaded" "0" "BytesToDownload" "0" }"#,
        )
        .unwrap();
        assert_eq!(queued.state, SteamGameState::Queued);

        let updating = parse_manifest_progress(
            r#""AppState" { "appid" "730" "name" "Counter-Strike 2" "StateFlags" "260" "BytesDownloaded" "0" "BytesToDownload" "0" "BytesStaged" "300" "BytesToStage" "1000" }"#,
        )
        .unwrap();
        assert_eq!(updating.state, SteamGameState::Updating);
        assert_eq!(updating.done_bytes, 300, "falls back to staging progress when patching");
        assert_eq!(updating.total_bytes, 1000);

        // StateFlags = 6 (FullyInstalled | UpdateRequired, not running/started/paused) is a
        // pending scheduled update, NOT an active download.
        let pending_update = parse_manifest_progress(
            r#""AppState" { "appid" "730" "name" "Counter-Strike 2" "StateFlags" "6" "SizeOnDisk" "45000" }"#,
        )
        .unwrap();
        assert_eq!(pending_update.state, SteamGameState::Installed);
        assert!(!pending_update.state.is_active_download());
        assert_eq!(pending_update.done_bytes, 0);
        assert_eq!(pending_update.total_bytes, 0);
    }

    #[test]
    fn decodes_licensecache_verifies_crc_and_filters_inactive_packages() {
        let uid = 987_654u32;
        let encoded = build_licensecache(
            uid,
            &[
                (0, 512, 1),          // universal sub 0 -> excluded
                (100, 512, 1),        // owned -> kept
                (200, 16896, 1),      // Steam Families active -> kept
                (300, 512 | 8, 1),    // expired -> excluded
                (400, 16, 1),         // cancelled by user -> excluded
                (500, 0, 0),          // license_type = NoLicense -> excluded
                (600, 0x2000, 1),     // pending refund -> excluded
            ],
        );
        let pkgs = parse_licensecache_active_packages(&encoded, uid).unwrap();
        assert_eq!(pkgs, HashSet::from([100, 200]));

        // Wrong account_id or flipped bit must fail CRC check and return None
        assert!(parse_licensecache_active_packages(&encoded, uid + 1).is_none());
        let mut tampered = encoded.clone();
        tampered[0] ^= 0x01;
        assert!(parse_licensecache_active_packages(&tampered, uid).is_none());
    }

    #[test]
    fn builds_full_local_library_without_claiming_unowned_localconfig_games() {
        let tmp = std::env::temp_dir().join(format!("friendo-steam-lib-{}", uuid::Uuid::new_v4()));
        let uid = 123456u32;
        let steamapps = tmp.join("steamapps");
        let appinfo_dir = tmp.join("appcache").join("appinfo");
        let user_cfg = tmp.join("userdata").join(uid.to_string()).join("config");
        std::fs::create_dir_all(&steamapps).unwrap();
        std::fs::create_dir_all(&appinfo_dir).unwrap();
        std::fs::create_dir_all(&user_cfg).unwrap();

        // Manifest 1: installed game (400)
        std::fs::write(
            steamapps.join("appmanifest_400.acf"),
            r#""AppState" { "appid" "400" "name" "Portal" "StateFlags" "4" "SizeOnDisk" "3000000" }"#,
        )
        .unwrap();
        // Manifest 2: actively downloading game (620)
        std::fs::write(
            steamapps.join("appmanifest_620.acf"),
            r#""AppState" { "appid" "620" "name" "Portal 2" "StateFlags" "1026" "BytesDownloaded" "100" "BytesToDownload" "1000" }"#,
        )
        .unwrap();

        // licensecache: owns pkg 10 (appid 500 = owned not installed, appid 501 = DLC) and expired pkg 20 (appid 502)
        let lc = build_licensecache(uid, &[(10, 512, 1), (20, 8, 1)]);
        std::fs::write(user_cfg.join("licensecache"), lc).unwrap();

        // packageinfo: pkg 10 -> [500, 501], pkg 20 -> [502], pkg 30 (other user!) -> [503]
        let pkginfo = build_packageinfo(&[(10, &[500, 501]), (20, &[502]), (30, &[503])]);
        std::fs::write(tmp.join("appcache").join("packageinfo.vdf"), pkginfo).unwrap();

        // appinfo v42 shard
        let shard = build_appinfo_v42_shard(&[
            (500, "Half-Life 2", "Game"),
            (501, "Half-Life 2 Soundtrack DLC", "DLC"),
            (502, "Expired Weekend Game", "Game"),
            (503, "Other Account Game", "Game"),
            (504, "Refunded LocalConfig Only", "Game"),
        ]);
        std::fs::write(appinfo_dir.join("appinfo_00.vdf"), shard).unwrap();

        // localconfig: playtime for 500 (owned) AND 504 (NOT owned -> must NOT appear!)
        std::fs::write(
            user_cfg.join("localconfig.vdf"),
            r#""UserLocalConfigStore" { "Software" { "Valve" { "Steam" { "apps" {
                "500" { "Playtime" "120" "LastPlayed" "1735000000" }
                "504" { "Playtime" "60" "LastPlayed" "1735000000" }
            } } } } }"#,
        )
        .unwrap();

        // Complement from Steam Web API / Friendo Voice adds game 999 not yet in local appinfo
        let complements = vec![ComplementSteamGame {
            app_id: 999,
            title: "Cloud Only Owned Game".into(),
            play_time_ms: 90_000,
            last_played_at: Some(1_736_000_000_000),
        }];

        let res = build_steam_library_from_sources(Some(&tmp), Some(uid), false, &complements);
        assert!(res.available);
        let ids: Vec<u32> = res.games.iter().map(|g| g.app_id).collect();
        // Order: downloading (620), installed (400), notInstalled sorted by lastPlayedAt (999, 500)
        assert_eq!(ids, vec![620, 400, 999, 500]);
        assert_eq!(res.games[0].state, SteamGameState::Downloading);
        assert_eq!(res.games[1].state, SteamGameState::Installed);
        assert_eq!(res.games[2].state, SteamGameState::NotInstalled);
        assert_eq!(res.games[3].state, SteamGameState::NotInstalled);
        assert_eq!(res.games[3].play_time_ms, 120 * 60_000);
        assert!(!ids.contains(&501), "DLC filtered out");
        assert!(!ids.contains(&502), "expired license excluded");
        assert!(!ids.contains(&503), "other account package excluded");
        assert!(!ids.contains(&504), "unowned localconfig entry must not be claimed as owned");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn download_tracker_emits_only_while_downloading_and_reports_finished_apps() {
        let mut tracker = SteamDownloadTracker::default();
        let installed_only = vec![
            parse_manifest_progress(r#""AppState" { "appid" "400" "name" "Portal" "StateFlags" "4" }"#).unwrap(),
        ];

        // Idle -> silent
        let t0 = tracker.update(&installed_only, false);
        assert!(t0.emit.is_none());
        assert!(t0.finished_app_ids.is_empty());
        assert!(!t0.has_active);

        // Download starts -> emits once
        let downloading_1 = vec![
            installed_only[0].clone(),
            parse_manifest_progress(r#""AppState" { "appid" "620" "name" "Portal 2" "StateFlags" "1026" "BytesDownloaded" "100" "BytesToDownload" "1000" }"#).unwrap(),
        ];
        let t1 = tracker.update(&downloading_1, false);
        assert_eq!(t1.emit.as_ref().map(|v| v.len()), Some(1));
        assert_eq!(t1.emit.as_ref().unwrap()[0].done_bytes, 100);
        assert!(t1.has_active);

        // Unchanged progress -> does not spam duplicate event
        let t2 = tracker.update(&downloading_1, false);
        assert!(t2.emit.is_none());
        assert!(t2.has_active);

        // Progress advances -> emits updated bytes
        let downloading_2 = vec![
            installed_only[0].clone(),
            parse_manifest_progress(r#""AppState" { "appid" "620" "name" "Portal 2" "StateFlags" "1026" "BytesDownloaded" "600" "BytesToDownload" "1000" }"#).unwrap(),
        ];
        let t3 = tracker.update(&downloading_2, false);
        assert_eq!(t3.emit.as_ref().unwrap()[0].done_bytes, 600);

        // Finishes -> emits final empty list and reports app_id 620 finished
        let finished = vec![
            installed_only[0].clone(),
            parse_manifest_progress(r#""AppState" { "appid" "620" "name" "Portal 2" "StateFlags" "4" "SizeOnDisk" "1000" }"#).unwrap(),
        ];
        let t4 = tracker.update(&finished, false);
        assert_eq!(t4.emit, Some(Vec::new()));
        assert_eq!(t4.finished_app_ids, vec![620]);
        assert!(!t4.has_active);

        // Next idle tick -> silent again
        let t5 = tracker.update(&finished, false);
        assert!(t5.emit.is_none());
        assert!(t5.finished_app_ids.is_empty());

        // Transiently missing manifest during active download preserves completion detection
        let mut t_miss = SteamDownloadTracker::default();
        let active = vec![
            parse_manifest_progress(r#""AppState" { "appid" "620" "name" "Portal 2" "StateFlags" "1026" "BytesDownloaded" "200" "BytesToDownload" "1000" }"#).unwrap(),
        ];
        assert!(t_miss.update(&active, false).has_active);
        let gone = t_miss.update(&installed_only, false);
        assert_eq!(gone.emit, Some(Vec::new()));
        assert!(gone.finished_app_ids.is_empty());
        // Second missing tick must NOT spam empty lists
        assert!(t_miss.update(&installed_only, false).emit.is_none());
        // Reappears as Installed -> completion reported!
        let done = t_miss.update(&finished, false);
        assert_eq!(done.finished_app_ids, vec![620]);
    }

    #[test]
    fn parses_web_api_and_platform_stats_complements() {
        let json = serde_json::json!({
            "response": {
                "games": [
                    { "appid": 730, "name": "Counter-Strike 2", "playtime_forever": 100, "rtime_last_played": 1_735_000_000 },
                    { "appid": 0, "name": "Bad Zero" },
                    { "appid": 570, "name": "" }
                ]
            }
        });
        let web = parse_web_api_owned_games_json(&json);
        assert_eq!(web.len(), 1);
        assert_eq!(web[0].app_id, 730);
        assert_eq!(web[0].play_time_ms, 100 * 60_000);
        assert_eq!(web[0].last_played_at, Some(1_735_000_000_000));

        let ps = vec![
            platform_stats::PlatformGame {
                provider: "steam".into(),
                external_id: "620".into(),
                name: "Portal 2".into(),
                total_ms: Some(3_600_000.0),
                last_played_at: Some(1_736_000_000_000.0),
                ..Default::default()
            },
            platform_stats::PlatformGame {
                provider: "xbox".into(),
                external_id: "999".into(),
                name: "Xbox Game".into(),
                ..Default::default()
            },
        ];
        let fv = complement_from_platform_games(&ps);
        assert_eq!(fv.len(), 1);
        assert_eq!(fv[0].app_id, 620);
        assert_eq!(fv[0].play_time_ms, 3_600_000);
    }
}
