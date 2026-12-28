use crate::models::{GameProviderId, GameRecord, ShellSettings};
use crate::providers::win_util;
use anyhow::Result;
use keyvalues_parser::{Obj, Parser};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const STEAM_ID64_OFFSET: u64 = 76_561_197_960_265_728;

/// Redistributables and runtimes that are never games, even when `show_steam_tools` is enabled.
const ALWAYS_EXCLUDED_APPIDS: &[u32] = &[
    228980,  // Steamworks Common Redistributables
    1070560, // Steam Linux Runtime - Soldier
    1391110, // Steam Linux Runtime 2.0
    1628350, // Steam Linux Runtime 3.0
    1493710, // Proton Experimental
    1887720, // Proton 7.0
    2180100, // Proton Hotfix
    2348590, // Proton 8.0
    2805730, // Proton 9.0
];

/// Known utilities/tools/overlays hidden unless `settings.show_steam_tools` is true.
const KNOWN_TOOL_APPIDS: &[u32] = &[
    250820,  // SteamVR
    223850,  // 3DMark
    993090,  // Lossless Scaling
    1173510, // XSOverlay
    431960,  // Wallpaper Engine
    4874400, // framepacer
    365670,  // Blender
    1325860, // VTube Studio
];

#[derive(Debug, Clone)]
pub struct AppManifestInfo {
    pub appid: u32,
    pub name: String,
    pub installdir: String,
    pub state_flags: u32,
    pub last_played: Option<i64>,
    pub size_on_disk: u64,
}

#[derive(Debug, Clone)]
pub struct SteamShortcut {
    pub appid: u32,
    pub app_name: String,
    pub exe: String,
    pub start_dir: String,
    pub launch_options: String,
    pub icon: String,
}

#[derive(Debug, Clone, Default)]
pub struct SteamArtwork {
    pub box_art: Option<String>,
    pub hero: Option<String>,
    pub logo: Option<String>,
    pub icon: Option<String>,
}

/// Locates the Steam installation path via Registry with standard Windows fallback.
pub fn get_steam_path() -> Option<PathBuf> {
    let candidates = [
        win_util::reg_read_string_hkcu(r"Software\Valve\Steam", "SteamPath"),
        win_util::reg_read_string_hklm(r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"),
        win_util::reg_read_string_hklm(r"SOFTWARE\Valve\Steam", "InstallPath"),
        Some(r"C:\Program Files (x86)\Steam".to_string()),
    ];

    for cand in candidates.into_iter().flatten() {
        let normalized = cand.replace('/', "\\");
        let p = PathBuf::from(normalized);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

/// Reads `HKCU\Software\Valve\Steam\RunningAppID` (0 if no Steam game is currently running).
pub fn read_steam_running_appid() -> u32 {
    win_util::reg_read_u32_hkcu(r"Software\Valve\Steam", "RunningAppID").unwrap_or(0)
}

/// Returns the active Steam AccountID (32-bit `userdata/<uid>` folder name) and optional SteamID64.
pub fn get_active_steam_account(steam_path: &Path) -> Option<(u32, u64)> {
    if let Some(uid) =
        win_util::reg_read_u32_hkcu(r"Software\Valve\Steam\ActiveProcess", "ActiveUser")
    {
        if uid > 0 {
            return Some((uid, STEAM_ID64_OFFSET + u64::from(uid)));
        }
    }

    let login_vdf = steam_path.join("config").join("loginusers.vdf");
    if let Ok(raw) = fs::read_to_string(&login_vdf) {
        if let Some(res) = parse_loginusers_active_account(&raw) {
            return Some(res);
        }
    }

    // Fallback: pick first numeric folder in userdata/
    let userdata = steam_path.join("userdata");
    if let Ok(entries) = fs::read_dir(userdata) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                if let Some(name) = entry.file_name().to_str() {
                    if let Ok(uid) = name.parse::<u32>() {
                        if uid > 0 {
                            return Some((uid, STEAM_ID64_OFFSET + u64::from(uid)));
                        }
                    }
                }
            }
        }
    }
    None
}

pub fn get_active_steam_account_id(steam_path: &Path) -> Option<u32> {
    get_active_steam_account(steam_path).map(|(uid, _)| uid)
}

/// Parses `config/loginusers.vdf` to pick the active/most-recent user's `(AccountID, SteamID64)`.
pub fn parse_loginusers_active_account(vdf_text: &str) -> Option<(u32, u64)> {
    let vdf = parse_vdf_tolerant(vdf_text)?;
    let root = vdf.value.get_obj()?;
    let mut best: Option<(u8, u64, u64)> = None; // (priority, timestamp, steamid64)

    for (k, vals) in root.iter() {
        let Ok(steam_id64) = k.trim().parse::<u64>() else {
            continue;
        };
        if steam_id64 <= STEAM_ID64_OFFSET {
            continue;
        }
        let Some(user_obj) = vals.first().and_then(|v| v.get_obj()) else {
            continue;
        };
        let most_recent = obj_get_str_ci(user_obj, "MostRecent") == Some("1");
        let auto_login = obj_get_str_ci(user_obj, "AutoLogin") == Some("1");
        let ts = obj_get_str_ci(user_obj, "Timestamp")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let prio = if most_recent {
            3
        } else if auto_login {
            2
        } else {
            1
        };
        let cand = (prio, ts, steam_id64);
        if best.map(|b| (cand.0, cand.1) > (b.0, b.1)).unwrap_or(true) {
            best = Some(cand);
        }
    }

    best.map(|(_, _, id64)| ((id64 - STEAM_ID64_OFFSET) as u32, id64))
}

/// Parses `steamapps/libraryfolders.vdf` supporting both modern (`"0" { "path" "..." }`)
/// and legacy (`"1" "E:\\SteamLibrary"`) Valve KeyValues formats.
pub fn parse_library_folders(vdf_text: &str, default_steam_path: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut push_path = |raw: &str| {
        let cleaned = raw.trim().replace("\\\\", "\\").replace('/', "\\");
        if cleaned.is_empty() {
            return;
        }
        let key = cleaned.trim_end_matches('\\').to_lowercase();
        if seen.insert(key) {
            out.push(PathBuf::from(cleaned));
        }
    };

    push_path(&default_steam_path.to_string_lossy());

    if let Some(vdf) = parse_vdf_tolerant(vdf_text) {
        if let Some(root) = vdf.value.get_obj() {
            for (k, vals) in root.iter() {
                if k.trim().chars().all(|c| c.is_ascii_digit()) {
                    for val in vals {
                        if let Some(s) = val.get_str() {
                            // Legacy format: "1" "E:\\SteamLibrary"
                            push_path(s);
                        } else if let Some(obj) = val.get_obj() {
                            // Modern format: "0" { "path" "C:\\Program Files (x86)\\Steam" ... }
                            if let Some(p) = obj_get_str_ci(obj, "path") {
                                push_path(p);
                            }
                        }
                    }
                }
            }
        }
    }

    out
}

/// Parses a single `appmanifest_<appid>.acf` file.
pub fn parse_app_manifest(acf_text: &str) -> Option<AppManifestInfo> {
    let vdf = parse_vdf_tolerant(acf_text)?;
    let root = vdf.value.get_obj()?;

    let appid = obj_get_str_ci(root, "appid")?.trim().parse::<u32>().ok()?;
    let name = obj_get_str_ci(root, "name")?.trim().to_string();
    let installdir = obj_get_str_ci(root, "installdir")
        .unwrap_or_default()
        .trim()
        .to_string();
    let state_flags = obj_get_str_ci(root, "StateFlags")
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let last_played = obj_get_str_ci(root, "LastPlayed")
        .and_then(|s| s.trim().parse::<i64>().ok())
        .filter(|&secs| secs > 0)
        .map(|secs| secs * 1000);
    let size_on_disk = obj_get_str_ci(root, "SizeOnDisk")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);

    Some(AppManifestInfo {
        appid,
        name,
        installdir,
        state_flags,
        last_played,
        size_on_disk,
    })
}

/// Parses `userdata/<uid>/config/localconfig.vdf` to extract `(playtime_ms, last_played_ms)` per AppID.
pub fn parse_localconfig_playtime(vdf_text: &str) -> HashMap<u32, (u64, Option<i64>)> {
    let mut map = HashMap::new();
    let Some(vdf) = parse_vdf_tolerant(vdf_text) else {
        return map;
    };
    let Some(root) = vdf.value.get_obj() else {
        return map;
    };
    let Some(software) = obj_get_obj_ci(root, "Software") else {
        return map;
    };
    let Some(valve) = obj_get_obj_ci(software, "Valve") else {
        return map;
    };
    let Some(steam) = obj_get_obj_ci(valve, "Steam") else {
        return map;
    };
    let Some(apps) = obj_get_obj_ci(steam, "apps") else {
        return map;
    };

    for (k, vals) in apps.iter() {
        let Ok(appid) = k.trim().parse::<u32>() else {
            continue;
        };
        let Some(app_obj) = vals.first().and_then(|v| v.get_obj()) else {
            continue;
        };
        let playtime_min = obj_get_str_ci(app_obj, "Playtime")
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let last_played_ms = obj_get_str_ci(app_obj, "LastPlayed")
            .and_then(|s| s.trim().parse::<i64>().ok())
            .filter(|&secs| secs > 0)
            .map(|secs| secs * 1000);
        if playtime_min > 0 || last_played_ms.is_some() {
            map.insert(appid, (playtime_min * 60_000, last_played_ms));
        }
    }

    map
}

/// Parses Steam's binary `appcache/appinfo.vdf` (v27, v28, v29 with string table) to map `appid -> common.type` (lowercase).
pub fn parse_appinfo_types(appinfo_path: &Path) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    let Ok(bytes) = fs::read(appinfo_path) else {
        return out;
    };
    if bytes.len() < 16 {
        return out;
    }

    let magic = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let (version, mut pos, string_table): (u32, usize, Option<Vec<String>>) = match magic {
        0x07564427 => (27, 8, None),
        0x07564428 => (28, 8, None),
        0x07564429 => {
            let table_offset = u64::from_le_bytes([
                bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14],
                bytes[15],
            ]) as usize;
            let table = parse_v29_string_table(&bytes, table_offset);
            (29, 16, table)
        }
        _ => return out,
    };

    while pos + 8 <= bytes.len() {
        let appid = u32::from_le_bytes([
            bytes[pos],
            bytes[pos + 1],
            bytes[pos + 2],
            bytes[pos + 3],
        ]);
        pos += 4;
        if appid == 0 {
            break;
        }
        if pos + 4 > bytes.len() {
            break;
        }
        let entry_size = u32::from_le_bytes([
            bytes[pos],
            bytes[pos + 1],
            bytes[pos + 2],
            bytes[pos + 3],
        ]) as usize;
        pos += 4;
        let next_pos = match pos.checked_add(entry_size) {
            Some(np) if np <= bytes.len() => np,
            _ => break,
        };

        // Header inside entry before binary VDF payload:
        // info_state(4) + last_updated(4) + access_token(8) + sha1(20) + change_number(4) = 40 bytes
        // v28/v29 also have binary_vdf_sha1(20) => 60 bytes total
        let header_skip = if version >= 28 { 60 } else { 40 };
        if pos + header_skip < next_pos {
            let vdf_slice = &bytes[pos + header_skip..next_pos];
            if let Some(app_type) =
                extract_appinfo_common_type(vdf_slice, string_table.as_deref())
            {
                out.insert(appid, app_type.to_lowercase());
            }
        }
        pos = next_pos;
    }

    out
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

fn read_bvdf_key<'a>(
    bytes: &'a [u8],
    pos: &mut usize,
    string_table: Option<&'a [String]>,
) -> Option<&'a str> {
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
        table.get(idx).map(|s| s.as_str())
    } else {
        read_cstr(bytes, pos)
    }
}

fn read_cstr<'a>(bytes: &'a [u8], pos: &mut usize) -> Option<&'a str> {
    if *pos >= bytes.len() {
        return None;
    }
    let start = *pos;
    while *pos < bytes.len() && bytes[*pos] != 0 {
        *pos += 1;
    }
    let s = std::str::from_utf8(&bytes[start..*pos]).ok()?;
    if *pos < bytes.len() {
        *pos += 1;
    }
    Some(s)
}

fn extract_appinfo_common_type(bytes: &[u8], string_table: Option<&[String]>) -> Option<String> {
    let mut pos = 0usize;
    extract_type_walk(bytes, &mut pos, string_table, 0, false, false)
}

fn extract_type_walk(
    bytes: &[u8],
    pos: &mut usize,
    string_table: Option<&[String]>,
    depth: u8,
    in_appinfo: bool,
    in_common: bool,
) -> Option<String> {
    if depth > 12 {
        return None;
    }
    while *pos < bytes.len() {
        let tag = bytes[*pos];
        *pos += 1;
        if tag == 0x08 {
            return None;
        }
        let key = read_bvdf_key(bytes, pos, string_table)?;
        match tag {
            0x00 => {
                let next_appinfo = in_appinfo || (depth == 0 && key.eq_ignore_ascii_case("appinfo"));
                let next_common =
                    in_common || (next_appinfo && key.eq_ignore_ascii_case("common"));
                if let Some(found) = extract_type_walk(
                    bytes,
                    pos,
                    string_table,
                    depth + 1,
                    next_appinfo,
                    next_common,
                ) {
                    return Some(found);
                }
            }
            0x01 => {
                let val = read_cstr(bytes, pos)?;
                if in_common && key.eq_ignore_ascii_case("type") {
                    return Some(val.to_string());
                }
            }
            0x02 | 0x03 | 0x04 | 0x06 => {
                if *pos + 4 > bytes.len() {
                    return None;
                }
                *pos += 4;
            }
            0x05 => {
                // UTF-16LE NUL-terminated wide string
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

/// Determines whether a Steam AppID should be filtered out as a non-game (redist/soundtrack/tool).
pub fn is_steam_non_game(
    appid: u32,
    title: &str,
    app_type: Option<&str>,
    show_steam_tools: bool,
) -> bool {
    // Always exclude runtimes & redistributables
    if ALWAYS_EXCLUDED_APPIDS.contains(&appid) {
        return true;
    }

    let lower_title = title.to_lowercase();
    if lower_title.contains("redistributable")
        || lower_title.contains("soundtrack")
        || lower_title.ends_with(" ost")
        || lower_title.contains("(ost)")
        || lower_title.contains("steam linux runtime")
        || lower_title.starts_with("proton ")
    {
        return true;
    }

    if let Some(t) = app_type {
        let tl = t.to_lowercase();
        if tl == "music" || tl == "dlc" || tl == "config" || tl == "video" || tl == "series" {
            return true;
        }
        if tl == "tool" || tl == "application" || tl == "hardware" {
            return !show_steam_tools;
        }
        if tl == "game" || tl == "demo" {
            // Double-check against known utilities mislabeled or without appinfo
            if KNOWN_TOOL_APPIDS.contains(&appid) {
                return !show_steam_tools;
            }
            return false;
        }
    }

    if KNOWN_TOOL_APPIDS.contains(&appid) {
        return !show_steam_tools;
    }
    if lower_title.contains("dedicated server")
        || lower_title.ends_with(" sdk")
        || lower_title.contains("steamvr")
    {
        return !show_steam_tools;
    }

    false
}

/// Parses binary `userdata/<uid>/config/shortcuts.vdf`.
pub fn parse_shortcuts_vdf(bytes: &[u8]) -> Vec<SteamShortcut> {
    let mut out = Vec::new();
    let mut pos = 0usize;

    // Root map: 0x00 "shortcuts\0" ... 0x08 0x08
    if bytes.is_empty() || bytes[pos] != 0x00 {
        return out;
    }
    pos += 1;
    let Some(root_name) = read_cstr(bytes, &mut pos) else {
        return out;
    };
    if !root_name.eq_ignore_ascii_case("shortcuts") {
        return out;
    }

    while pos < bytes.len() {
        let tag = bytes[pos];
        pos += 1;
        if tag == 0x08 {
            break;
        }
        if tag != 0x00 {
            break;
        }
        // Index key ("0", "1", ...)
        if read_cstr(bytes, &mut pos).is_none() {
            break;
        }

        let mut sc = SteamShortcut {
            appid: 0,
            app_name: String::new(),
            exe: String::new(),
            start_dir: String::new(),
            launch_options: String::new(),
            icon: String::new(),
        };

        while pos < bytes.len() {
            let ftag = bytes[pos];
            pos += 1;
            if ftag == 0x08 {
                break;
            }
            let Some(fkey) = read_cstr(bytes, &mut pos) else {
                return out;
            };
            let fkey_l = fkey.to_lowercase();
            match ftag {
                0x00 => {
                    // Nested map (e.g., "tags") — skip until matching 0x08
                    skip_bvdf_map(bytes, &mut pos);
                }
                0x01 => {
                    let Some(val) = read_cstr(bytes, &mut pos) else {
                        return out;
                    };
                    match fkey_l.as_str() {
                        "appname" => sc.app_name = val.to_string(),
                        "exe" => sc.exe = val.trim_matches('"').to_string(),
                        "startdir" => sc.start_dir = val.trim_matches('"').to_string(),
                        "launchoptions" => sc.launch_options = val.to_string(),
                        "icon" => sc.icon = val.trim_matches('"').to_string(),
                        _ => {}
                    }
                }
                0x02 => {
                    if pos + 4 > bytes.len() {
                        return out;
                    }
                    let v = u32::from_le_bytes([
                        bytes[pos],
                        bytes[pos + 1],
                        bytes[pos + 2],
                        bytes[pos + 3],
                    ]);
                    pos += 4;
                    if fkey_l == "appid" {
                        sc.appid = v;
                    }
                }
                0x03 | 0x04 | 0x06 => {
                    if pos + 4 > bytes.len() {
                        return out;
                    }
                    pos += 4;
                }
                0x07 => {
                    if pos + 8 > bytes.len() {
                        return out;
                    }
                    pos += 8;
                }
                _ => return out,
            }
        }

        if !sc.app_name.trim().is_empty() && !sc.exe.trim().is_empty() {
            if sc.appid == 0 {
                // Standard Steam non-Steam shortcut AppID calculation: CRC32(exe + appname) | 0x80000000
                let mut h = crc32fast::Hasher::new();
                h.update(sc.exe.as_bytes());
                h.update(sc.app_name.as_bytes());
                sc.appid = h.finalize() | 0x8000_0000;
            }
            out.push(sc);
        }
    }

    out
}

fn skip_bvdf_map(bytes: &[u8], pos: &mut usize) {
    let mut depth = 1u32;
    while *pos < bytes.len() && depth > 0 {
        let tag = bytes[*pos];
        *pos += 1;
        if tag == 0x08 {
            depth -= 1;
            continue;
        }
        if read_cstr(bytes, pos).is_none() {
            break;
        }
        match tag {
            0x00 => depth += 1,
            0x01 => {
                if read_cstr(bytes, pos).is_none() {
                    break;
                }
            }
            0x02 | 0x03 | 0x04 | 0x06 => {
                if *pos + 4 > bytes.len() {
                    break;
                }
                *pos += 4;
            }
            0x07 => {
                if *pos + 8 > bytes.len() {
                    break;
                }
                *pos += 8;
            }
            _ => break,
        }
    }
}

/// Suppresses UWPHook (Xbox duplicate) and EmuDeck / Steam ROM Manager emulator shortcuts.
pub fn is_suppressed_shortcut(sc: &SteamShortcut) -> bool {
    let combined = format!(
        "{} {} {}",
        sc.exe.to_lowercase(),
        sc.start_dir.to_lowercase(),
        sc.launch_options.to_lowercase()
    );
    let patterns = [
        "uwphook",
        "emudeck",
        "emulation\\tools\\launchers",
        "emulation/tools/launchers",
        "steam rom manager",
        "retroarch",
        "ryujinx",
        "yuzu",
        "eden.exe",
        "dolphin.exe",
        "pcsx2",
        "rpcs3",
        "duckstation",
        "ppsspp",
        "cemu.exe",
        "citra",
        "azahar",
        "xenia",
        "flycast",
        "melonds",
        "vita3k",
        "shadps4",
        "xemu.exe",
        "es-de",
        "pegasus-fe",
    ];
    patterns.iter().any(|p| combined.contains(p))
}

/// Resolves local artwork checking custom grid -> modern per-AppID `librarycache/<appid>/` -> legacy flat -> Fastly CDN fallback.
pub fn resolve_steam_artwork(
    steam_path: &Path,
    account_id: Option<u32>,
    appid: u32,
    cdn_fallback: bool,
    locale: &str,
) -> SteamArtwork {
    let mut art = SteamArtwork::default();
    let id_str = appid.to_string();
    let prefer_br = !crate::i18n::is_english(locale);

    // 1. Custom user grid overrides (`userdata/<uid>/config/grid/`)
    if let Some(uid) = account_id {
        let grid_dir = steam_path
            .join("userdata")
            .join(uid.to_string())
            .join("config")
            .join("grid");
        if grid_dir.exists() {
            art.box_art = first_existing_file(
                &grid_dir,
                &[
                    format!("{id_str}p.png"),
                    format!("{id_str}p.jpg"),
                    format!("{id_str}p.webp"),
                ],
            );
            art.hero = first_existing_file(
                &grid_dir,
                &[
                    format!("{id_str}_hero.png"),
                    format!("{id_str}_hero.jpg"),
                    format!("{id_str}_hero.webp"),
                ],
            );
            art.logo = first_existing_file(
                &grid_dir,
                &[
                    format!("{id_str}_logo.png"),
                    format!("{id_str}_logo.jpg"),
                    format!("{id_str}_logo.webp"),
                ],
            );
            art.icon = first_existing_file(
                &grid_dir,
                &[
                    format!("{id_str}.png"),
                    format!("{id_str}.jpg"),
                    format!("{id_str}.webp"),
                ],
            );
        }
    }

    let cache_dir = steam_path.join("appcache").join("librarycache");
    let modern_dir = cache_dir.join(&id_str);

    // 2. Modern per-AppID directory layout (Steam 2024+ verified on host: appcache/librarycache/<appid>/)
    if modern_dir.is_dir() {
        if art.box_art.is_none() {
            let candidates: &[&str] = if prefer_br {
                &[
                    "library_600x900_brazilian.jpg",
                    "library_600x900_2x.jpg",
                    "library_600x900.jpg",
                    "library_capsule.jpg",
                    "library_capsule_2x.jpg",
                    "library_600x900.png",
                ]
            } else {
                &[
                    "library_600x900_2x.jpg",
                    "library_600x900.jpg",
                    "library_600x900_brazilian.jpg",
                    "library_capsule.jpg",
                    "library_capsule_2x.jpg",
                    "library_600x900.png",
                ]
            };
            art.box_art = find_in_dir_or_hash_subdir(&modern_dir, candidates);
        }
        if art.hero.is_none() {
            let candidates: &[&str] = if prefer_br {
                &["library_hero_brazilian.jpg", "library_hero.jpg", "library_hero.png"]
            } else {
                &["library_hero.jpg", "library_hero_brazilian.jpg", "library_hero.png"]
            };
            art.hero = find_in_dir_or_hash_subdir(&modern_dir, candidates);
        }
        if art.logo.is_none() {
            let candidates: &[&str] = if prefer_br {
                &["logo_brazilian.png", "logo.png", "logo.jpg"]
            } else {
                &["logo.png", "logo_brazilian.png", "logo.jpg"]
            };
            art.logo = find_in_dir_or_hash_subdir(&modern_dir, candidates);
        }
        if art.icon.is_none() {
            let candidates: &[&str] = if prefer_br {
                &["header_brazilian.jpg", "header.jpg", "icon.jpg", "icon.png"]
            } else {
                &["header.jpg", "header_brazilian.jpg", "icon.jpg", "icon.png"]
            };
            art.icon = find_in_dir_or_hash_subdir(&modern_dir, candidates);
        }
    }

    // 3. Legacy flat layout (`appcache/librarycache/<appid>_library_600x900.jpg`)
    if cache_dir.is_dir() {
        if art.box_art.is_none() {
            let candidates = if prefer_br {
                [
                    format!("{id_str}_library_600x900_brazilian.jpg"),
                    format!("{id_str}_library_600x900.jpg"),
                ]
            } else {
                [
                    format!("{id_str}_library_600x900.jpg"),
                    format!("{id_str}_library_600x900_brazilian.jpg"),
                ]
            };
            art.box_art = first_existing_file(&cache_dir, &candidates);
        }
        if art.hero.is_none() {
            let candidates = if prefer_br {
                [
                    format!("{id_str}_library_hero_brazilian.jpg"),
                    format!("{id_str}_library_hero.jpg"),
                ]
            } else {
                [
                    format!("{id_str}_library_hero.jpg"),
                    format!("{id_str}_library_hero_brazilian.jpg"),
                ]
            };
            art.hero = first_existing_file(&cache_dir, &candidates);
        }
        if art.logo.is_none() {
            let candidates = if prefer_br {
                [
                    format!("{id_str}_logo_brazilian.png"),
                    format!("{id_str}_logo.png"),
                ]
            } else {
                [
                    format!("{id_str}_logo.png"),
                    format!("{id_str}_logo_brazilian.png"),
                ]
            };
            art.logo = first_existing_file(&cache_dir, &candidates);
        }
        if art.icon.is_none() {
            art.icon = first_existing_file(
                &cache_dir,
                &[
                    format!("{id_str}_header.jpg"),
                    format!("{id_str}_icon.jpg"),
                ],
            );
        }
    }

    // 4. Keyless Fastly Steam CDN fallback
    if cdn_fallback {
        let cdn = format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id_str}"
        );
        if art.box_art.is_none() {
            art.box_art = Some(format!("{cdn}/library_600x900_2x.jpg"));
        }
        if art.hero.is_none() {
            art.hero = Some(format!("{cdn}/library_hero.jpg"));
        }
        if art.logo.is_none() {
            art.logo = Some(format!("{cdn}/logo.png"));
        }
        if art.icon.is_none() {
            art.icon = Some(format!("{cdn}/header.jpg"));
        }
    }

    art
}

fn first_existing_file(dir: &Path, names: &[String]) -> Option<String> {
    for name in names {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p.to_string_lossy().into_owned());
        }
    }
    None
}

fn find_in_dir_or_hash_subdir(dir: &Path, candidates: &[&str]) -> Option<String> {
    // Collect hashed subdirectories once (sorted for deterministic lookup across runs).
    let mut subdirs: Vec<PathBuf> = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    subdirs.sort();

    // Respect candidate priority (including locale-preferred filenames) across both
    // the parent directory and modern `<appid>/<sha1>/<filename>` hash subdirectories.
    for name in candidates {
        let direct = dir.join(name);
        if direct.is_file() {
            return Some(direct.to_string_lossy().into_owned());
        }
        for sub in &subdirs {
            let p = sub.join(name);
            if p.is_file() {
                return Some(p.to_string_lossy().into_owned());
            }
        }
    }
    None
}

/// Scans all installed Steam games and filtered non-Steam shortcuts.
pub fn scan_steam_games(settings: &ShellSettings) -> Result<(Vec<GameRecord>, Vec<String>)> {
    let mut warnings = Vec::new();
    let Some(steam_path) = get_steam_path() else {
        return Ok((Vec::new(), warnings));
    };

    let account_id = get_active_steam_account_id(&steam_path);
    let appinfo_types = parse_appinfo_types(&steam_path.join("appcache").join("appinfo.vdf"));

    let playtime_map = account_id
        .and_then(|uid| {
            let lc = steam_path
                .join("userdata")
                .join(uid.to_string())
                .join("config")
                .join("localconfig.vdf");
            fs::read_to_string(lc).ok()
        })
        .map(|raw| parse_localconfig_playtime(&raw))
        .unwrap_or_default();

    let lib_vdf_path = steam_path.join("steamapps").join("libraryfolders.vdf");
    let lib_vdf_raw = fs::read_to_string(&lib_vdf_path).unwrap_or_default();
    let libraries = parse_library_folders(&lib_vdf_raw, &steam_path);

    let mut games = Vec::new();
    let mut seen_appids = HashSet::new();

    for lib in libraries {
        let steamapps = lib.join("steamapps");
        let Ok(entries) = fs::read_dir(&steamapps) else {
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
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let Some(manifest) = parse_app_manifest(&raw) else {
                continue;
            };
            // StateFlags & 4 => StateFullyInstalled
            if (manifest.state_flags & 4) == 0 {
                continue;
            }
            if !seen_appids.insert(manifest.appid) {
                continue;
            }
            let app_type = appinfo_types.get(&manifest.appid).map(|s| s.as_str());
            if is_steam_non_game(
                manifest.appid,
                &manifest.name,
                app_type,
                settings.show_steam_tools,
            ) {
                continue;
            }

            let install_path = if !manifest.installdir.is_empty() {
                let p = steamapps.join("common").join(&manifest.installdir);
                Some(p.to_string_lossy().into_owned())
            } else {
                None
            };

            let mut rec = win_util::base_game_record(
                format!("steam:{}", manifest.appid),
                GameProviderId::Steam,
                manifest.appid.to_string(),
                "pc_steam",
                "Steam",
                manifest.name,
            );
            rec.install_dir = install_path;
            rec.launch_uri = Some(format!("steam://rungameid/{}", manifest.appid));

            if let Some(&(pt_ms, lp_ms)) = playtime_map.get(&manifest.appid) {
                rec.play_time_ms = pt_ms;
                rec.last_played_at = lp_ms.or(manifest.last_played);
            } else {
                rec.last_played_at = manifest.last_played;
            }

            let active_locale = crate::i18n::resolve_locale(&settings.language);
            let art = resolve_steam_artwork(&steam_path, account_id, manifest.appid, true, active_locale);
            rec.box_art_path = art.box_art;
            rec.hero_path = art.hero;
            rec.logo_path = art.logo;
            rec.icon_path = art.icon;

            games.push(rec);
        }
    }

    // Parse non-Steam shortcuts (`shortcuts.vdf`), suppressing UWPHook & EmuDeck duplicates!
    if let Some(uid) = account_id {
        let sc_path = steam_path
            .join("userdata")
            .join(uid.to_string())
            .join("config")
            .join("shortcuts.vdf");
        if let Ok(bytes) = fs::read(&sc_path) {
            for sc in parse_shortcuts_vdf(&bytes) {
                if is_suppressed_shortcut(&sc) {
                    continue;
                }
                let exe_path = Path::new(&sc.exe);
                if !exe_path.exists() {
                    continue;
                }
                let game_id64 = (u64::from(sc.appid) << 32) | 0x0200_0000;
                let mut rec = win_util::base_game_record(
                    format!("steam:shortcut:{}", sc.appid),
                    GameProviderId::Steam,
                    format!("shortcut_{}", sc.appid),
                    "pc_steam",
                    "Steam",
                    sc.app_name,
                );
                rec.executable_path = Some(sc.exe.clone());
                rec.install_dir = if !sc.start_dir.is_empty() {
                    Some(sc.start_dir.clone())
                } else {
                    exe_path
                        .parent()
                        .map(|p| p.to_string_lossy().into_owned())
                };
                if !sc.launch_options.is_empty() {
                    rec.launch_args = Some(sc.launch_options.clone());
                }
                rec.launch_uri = Some(format!("steam://rungameid/{game_id64}"));

                let active_locale = crate::i18n::resolve_locale(&settings.language);
                let art = resolve_steam_artwork(&steam_path, Some(uid), sc.appid, false, active_locale);
                rec.box_art_path = art.box_art;
                rec.hero_path = art.hero;
                rec.logo_path = art.logo;
                rec.icon_path = art.icon.or_else(|| {
                    if !sc.icon.is_empty() && Path::new(&sc.icon).is_file() {
                        Some(sc.icon)
                    } else {
                        None
                    }
                });
                games.push(rec);
            }
        }
    } else {
        warnings.push("Steam: nenhum AccountID ativo encontrado em loginusers.vdf".into());
    }

    Ok((games, warnings))
}

/// Launches a Steam game via `steam://rungameid/<appid>` using `ShellExecuteW` (with `cmd /C start` fallback).
pub fn launch_steam_game(game: &GameRecord) -> Result<()> {
    let uri = game
        .launch_uri
        .clone()
        .unwrap_or_else(|| format!("steam://rungameid/{}", game.provider_game_id));
    win_util::shell_open_uri(&uri)
}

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

fn obj_get_obj_ci<'a, 't>(obj: &'a Obj<'t>, key: &str) -> Option<&'a Obj<'a>>
where
    't: 'a,
{
    if let Some(vals) = obj.get(key) {
        if let Some(o) = vals.first().and_then(|v| v.get_obj()) {
            return Some(o);
        }
    }
    for (k, vals) in obj.iter() {
        if k.eq_ignore_ascii_case(key) {
            if let Some(o) = vals.first().and_then(|v| v.get_obj()) {
                return Some(o);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modern_and_legacy_libraryfolders_vdf() {
        let modern = r#"
        "libraryfolders"
        {
            "0"
            {
                "path" "C:\\Program Files (x86)\\Steam"
                "label" ""
            }
            "1"
            {
                "path" "E:\\SteamLibrary"
            }
        }"#;
        let libs = parse_library_folders(modern, Path::new(r"C:\Program Files (x86)\Steam"));
        assert_eq!(libs.len(), 2);
        assert!(libs.iter().any(|p| p.to_string_lossy().contains("E:\\SteamLibrary")));

        let legacy = r#"
        "LibraryFolders"
        {
            "TimeNextStatsReport" "123456"
            "1" "D:\\Games\\Steam"
        }"#;
        let libs2 = parse_library_folders(legacy, Path::new(r"C:\Program Files (x86)\Steam"));
        assert_eq!(libs2.len(), 2);
        assert!(libs2.iter().any(|p| p.to_string_lossy().contains("D:\\Games\\Steam")));
    }

    #[test]
    fn parses_appmanifest_and_filters_non_games() {
        let acf = r#"
        "AppState"
        {
            "appid" "730"
            "name" "Counter-Strike 2"
            "StateFlags" "4"
            "installdir" "Counter-Strike Global Offensive"
            "LastPlayed" "1730000000"
            "SizeOnDisk" "45000000000"
        }"#;
        let m = parse_app_manifest(acf).unwrap();
        assert_eq!(m.appid, 730);
        assert_eq!(m.name, "Counter-Strike 2");
        assert_eq!(m.state_flags & 4, 4);
        assert_eq!(m.last_played, Some(1_730_000_000_000));

        // Real game passes
        assert!(!is_steam_non_game(730, "Counter-Strike 2", Some("game"), false));
        // Redists always excluded even if show_steam_tools is true
        assert!(is_steam_non_game(228980, "Steamworks Common Redistributables", Some("tool"), true));
        assert!(is_steam_non_game(1070560, "Steam Linux Runtime", Some("tool"), true));
        // Soundtrack always excluded
        assert!(is_steam_non_game(1806260, "Demeo (Official Soundtrack)", Some("music"), true));
        // Tools hidden when show_steam_tools == false, visible when true
        assert!(is_steam_non_game(993090, "Lossless Scaling", Some("application"), false));
        assert!(!is_steam_non_game(993090, "Lossless Scaling", Some("application"), true));
        assert!(is_steam_non_game(250820, "SteamVR", Some("tool"), false));
        assert!(!is_steam_non_game(250820, "SteamVR", Some("tool"), true));
    }

    #[test]
    fn parses_loginusers_and_localconfig_playtime() {
        let login = r#"
        "users"
        {
            "76561197988672960"
            {
                "AccountName" "player_one"
                "MostRecent" "1"
                "Timestamp" "1735000000"
            }
        }"#;
        let (uid, id64) = parse_loginusers_active_account(login).unwrap();
        assert_eq!(uid, 28407232);
        assert_eq!(id64, 76561197988672960);

        let lc = r#"
        "UserLocalConfigStore"
        {
            "Software"
            {
                "Valve"
                {
                    "Steam"
                    {
                        "apps"
                        {
                            "730"
                            {
                                "LastPlayed" "1735001000"
                                "Playtime" "25520"
                            }
                        }
                    }
                }
            }
        }"#;
        let map = parse_localconfig_playtime(lc);
        assert_eq!(map.get(&730), Some(&(25520 * 60_000, Some(1_735_001_000_000))));
    }

    #[test]
    fn parses_binary_shortcuts_and_suppresses_uwphook_and_emudeck() {
        let mut buf = Vec::new();
        buf.push(0x00);
        buf.extend_from_slice(b"shortcuts\0");
        // Shortcut 0: UWPHook duplicate (should be suppressed)
        buf.push(0x00);
        buf.extend_from_slice(b"0\0");
        buf.push(0x02);
        buf.extend_from_slice(b"appid\0");
        buf.extend_from_slice(&12345u32.to_le_bytes());
        buf.push(0x01);
        buf.extend_from_slice(b"AppName\0Sea of Stars\0");
        buf.push(0x01);
        buf.extend_from_slice(b"Exe\0\"C:\\Tools\\UWPHook\\UWPHook.exe\"\0");
        buf.push(0x08);
        // Shortcut 1: EmuDeck Ryujinx (should be suppressed)
        buf.push(0x00);
        buf.extend_from_slice(b"1\0");
        buf.push(0x01);
        buf.extend_from_slice(b"AppName\0Mario Kart 8\0");
        buf.push(0x01);
        buf.extend_from_slice(b"Exe\0C:\\Emulation\\tools\\launchers\\ryujinx.bat\0");
        buf.push(0x08);
        // Shortcut 2: Normal indie game (kept)
        buf.push(0x00);
        buf.extend_from_slice(b"2\0");
        buf.push(0x01);
        buf.extend_from_slice(b"AppName\0Celeste Standalone\0");
        buf.push(0x01);
        buf.extend_from_slice(b"Exe\0C:\\Games\\Celeste\\Celeste.exe\0");
        buf.push(0x08);
        buf.push(0x08);
        buf.push(0x08);

        let shortcuts = parse_shortcuts_vdf(&buf);
        assert_eq!(shortcuts.len(), 3);
        assert!(is_suppressed_shortcut(&shortcuts[0]));
        assert!(is_suppressed_shortcut(&shortcuts[1]));
        assert!(!is_suppressed_shortcut(&shortcuts[2]));
    }

    #[test]
    fn prefers_higher_priority_locale_candidate_in_hash_subdir_over_generic_in_parent() {
        let dir = std::env::temp_dir().join(format!("fl_steam_art_{}", std::process::id()));
        let sub = dir.join("deadbeef");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&sub).unwrap();
        fs::write(dir.join("library_600x900.jpg"), b"generic").unwrap();
        fs::write(sub.join("library_600x900_brazilian.jpg"), b"ptbr").unwrap();

        let br_candidates = ["library_600x900_brazilian.jpg", "library_600x900.jpg"];
        let picked_br = find_in_dir_or_hash_subdir(&dir, &br_candidates).unwrap();
        assert!(picked_br.ends_with("library_600x900_brazilian.jpg"), "got {picked_br}");

        let en_candidates = ["library_600x900.jpg", "library_600x900_brazilian.jpg"];
        let picked_en = find_in_dir_or_hash_subdir(&dir, &en_candidates).unwrap();
        assert!(picked_en.ends_with("library_600x900.jpg"), "got {picked_en}");

        let _ = fs::remove_dir_all(&dir);
    }
}
