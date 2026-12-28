use crate::models::{EmulatorProfile, GameProviderId, GameRecord, LibraryRoot};
use crate::providers::win_util;
use anyhow::{anyhow, Result};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use walkdir::WalkDir;

struct EmuTemplate {
    id: &'static str,
    name: &'static str,
    exe_names: &'static [&'static str],
    lnk_keywords: &'static [&'static str],
    search_dirs: &'static [&'static str],
    platforms: &'static [&'static str],
    args_template: &'static str,
    save_dir: Option<&'static str>,
    state_dir: Option<&'static str>,
}

const EMU_TEMPLATES: &[EmuTemplate] = &[
    EmuTemplate {
        id: "retroarch",
        name: "RetroArch",
        exe_names: &["retroarch.exe"],
        lnk_keywords: &["retroarch"],
        search_dirs: &[
            r"C:\RetroArch-Win64",
            r"C:\Program Files\RetroArch",
            r"C:\Program Files (x86)\Steam\steamapps\common\RetroArch",
            r"%APPDATA%\RetroArch",
            r"%LOCALAPPDATA%\RetroArch",
            r"C:\Emulation\tools\emulators\RetroArch",
            r"C:\RetroBat\emulators\retroarch",
        ],
        platforms: &[
            "nes",
            "snes",
            "n64",
            "gb",
            "gbc",
            "gba",
            "nds",
            "ps1",
            "genesis",
            "mastersystem",
            "gamegear",
            "saturn",
            "dreamcast",
            "arcade",
            "neogeo",
            "atari2600",
            "pce",
        ],
        args_template: r#"-L "{core}" -f "{rom}""#,
        save_dir: Some(r"C:\Emulation\saves\retroarch\saves"),
        state_dir: Some(r"C:\Emulation\saves\retroarch\states"),
    },
    EmuTemplate {
        id: "rpcs3",
        name: "RPCS3",
        exe_names: &["rpcs3.exe"],
        lnk_keywords: &["rpcs3"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\rpcs3",
            r"C:\Emulators\rpcs3",
            r"%LOCALAPPDATA%\rpcs3",
            r"C:\Program Files\RPCS3",
            r"C:\RetroBat\emulators\rpcs3",
        ],
        platforms: &["ps3"],
        args_template: r#"--no-gui "{rom}""#,
        save_dir: Some(r"C:\Emulation\saves\rpcs3"),
        state_dir: None,
    },
    EmuTemplate {
        id: "pcsx2",
        name: "PCSX2",
        exe_names: &["pcsx2-qt.exe", "pcsx2.exe"],
        lnk_keywords: &["pcsx2"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\pcsx2",
            r"C:\Program Files\PCSX2",
            r"C:\Emulators\PCSX2",
            r"%LOCALAPPDATA%\PCSX2",
            r"C:\RetroBat\emulators\pcsx2",
        ],
        platforms: &["ps2"],
        args_template: r#"-batch -fullscreen -- "{rom}""#,
        save_dir: Some(r"%USERPROFILE%\Documents\PCSX2\memcards"),
        state_dir: Some(r"%USERPROFILE%\Documents\PCSX2\sstates"),
    },
    EmuTemplate {
        id: "dolphin",
        name: "Dolphin",
        exe_names: &["Dolphin.exe", "dolphin.exe"],
        lnk_keywords: &["dolphin"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\dolphin",
            r"C:\Program Files\Dolphin",
            r"C:\Emulators\Dolphin",
            r"%LOCALAPPDATA%\Dolphin",
            r"C:\RetroBat\emulators\dolphin-emu",
        ],
        platforms: &["gc", "wii"],
        args_template: r#"-b -e "{rom}""#,
        save_dir: Some(r"%APPDATA%\Dolphin Emulator\GC"),
        state_dir: Some(r"%APPDATA%\Dolphin Emulator\StateSaves"),
    },
    EmuTemplate {
        id: "duckstation",
        name: "DuckStation",
        exe_names: &["duckstation-qt-x64-ReleaseLTCG.exe", "duckstation-qt.exe", "duckstation.exe"],
        lnk_keywords: &["duckstation"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\duckstation",
            r"C:\Emulators\DuckStation",
            r"%LOCALAPPDATA%\DuckStation",
            r"C:\RetroBat\emulators\duckstation",
        ],
        platforms: &["ps1"],
        args_template: r#"-batch -fullscreen -- "{rom}""#,
        save_dir: Some(r"%USERPROFILE%\Documents\DuckStation\memcards"),
        state_dir: Some(r"%USERPROFILE%\Documents\DuckStation\savestates"),
    },
    EmuTemplate {
        id: "ppsspp",
        name: "PPSSPP",
        exe_names: &["PPSSPPWindows64.exe", "PPSSPPWindows.exe"],
        lnk_keywords: &["ppsspp"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\ppsspp",
            r"C:\Program Files\PPSSPP",
            r"C:\Emulators\PPSSPP",
            r"%LOCALAPPDATA%\PPSSPP",
            r"C:\RetroBat\emulators\ppsspp",
        ],
        platforms: &["psp"],
        args_template: r#"--fullscreen "{rom}""#,
        save_dir: Some(r"%USERPROFILE%\Documents\PPSSPP\PSP\SAVEDATA"),
        state_dir: Some(r"%USERPROFILE%\Documents\PPSSPP\PSP\PPSSPP_STATE"),
    },
    EmuTemplate {
        id: "cemu",
        name: "Cemu",
        exe_names: &["Cemu.exe", "cemu.exe"],
        lnk_keywords: &["cemu"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\cemu",
            r"C:\Emulators\Cemu",
            r"%LOCALAPPDATA%\Cemu",
            r"C:\RetroBat\emulators\cemu",
        ],
        platforms: &["wiiu"],
        args_template: r#"-f -g "{rom}""#,
        save_dir: Some(r"%APPDATA%\Cemu\mlc01\usr\save"),
        state_dir: None,
    },
    EmuTemplate {
        id: "azahar",
        name: "Azahar / Citra",
        exe_names: &["azahar.exe", "citra-qt.exe", "lime3ds-gui.exe"],
        lnk_keywords: &["azahar", "citra", "lime3ds"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\azahar",
            r"C:\Emulation\tools\emulators\citra",
            r"%LOCALAPPDATA%\Azahar",
            r"%LOCALAPPDATA%\Citra",
            r"C:\Emulators\Azahar",
            r"C:\Emulators\Citra",
            r"C:\RetroBat\emulators\citra",
        ],
        platforms: &["3ds"],
        args_template: r#"-f "{rom}""#,
        save_dir: Some(r"%APPDATA%\Azahar\sdmc"),
        state_dir: None,
    },
    EmuTemplate {
        id: "ryujinx",
        name: "Ryujinx",
        exe_names: &["Ryujinx.exe", "ryujinx.exe"],
        lnk_keywords: &["ryujinx"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\ryujinx",
            r"%APPDATA%\Ryujinx",
            r"%LOCALAPPDATA%\Ryujinx",
            r"%LOCALAPPDATA%\Programs\Ryujinx",
            r"C:\Emulators\Ryujinx",
            r"C:\Program Files\Ryujinx",
            r"C:\RetroBat\emulators\ryujinx",
        ],
        platforms: &["switch"],
        args_template: r#"--fullscreen "{rom}""#,
        save_dir: Some(r"%APPDATA%\Ryujinx\bis\user\save"),
        state_dir: None,
    },
    EmuTemplate {
        id: "eden",
        name: "Eden / Yuzu",
        exe_names: &["eden.exe", "yuzu.exe", "suyu.exe", "citron.exe"],
        lnk_keywords: &["eden", "yuzu", "suyu", "citron"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\eden",
            r"C:\Emulation\tools\emulators\yuzu",
            r"%LOCALAPPDATA%\eden",
            r"%LOCALAPPDATA%\yuzu\yuzu-windows-msvc",
            r"C:\Emulators\Eden",
            r"C:\Emulators\Yuzu",
        ],
        platforms: &["switch"],
        args_template: r#"-f -g "{rom}""#,
        save_dir: Some(r"%APPDATA%\eden\nand\user\save"),
        state_dir: None,
    },
    EmuTemplate {
        id: "xenia",
        name: "Xenia",
        exe_names: &["xenia_canary.exe", "xenia.exe"],
        lnk_keywords: &["xenia"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\xenia",
            r"C:\Emulators\Xenia",
            r"%LOCALAPPDATA%\Xenia",
            r"C:\RetroBat\emulators\xenia",
        ],
        platforms: &["xbox360"],
        args_template: r#"--fullscreen "{rom}""#,
        save_dir: Some(r"%USERPROFILE%\Documents\Xenia\content"),
        state_dir: None,
    },
    EmuTemplate {
        id: "flycast",
        name: "Flycast",
        exe_names: &["flycast.exe"],
        lnk_keywords: &["flycast"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\flycast",
            r"C:\Emulators\Flycast",
            r"%LOCALAPPDATA%\Flycast",
            r"C:\RetroBat\emulators\flycast",
        ],
        platforms: &["dreamcast"],
        args_template: r#"-config window:fullscreen=yes "{rom}""#,
        save_dir: Some(r"%APPDATA%\Flycast"),
        state_dir: None,
    },
    EmuTemplate {
        id: "melonds",
        name: "melonDS",
        exe_names: &["melonDS.exe", "melonds.exe"],
        lnk_keywords: &["melonds"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\melonds",
            r"C:\Emulators\melonDS",
            r"%LOCALAPPDATA%\melonDS",
            r"C:\RetroBat\emulators\melonds",
        ],
        platforms: &["nds"],
        args_template: r#"-f "{rom}""#,
        save_dir: None,
        state_dir: None,
    },
    EmuTemplate {
        id: "vita3k",
        name: "Vita3K",
        exe_names: &["Vita3K.exe", "vita3k.exe"],
        lnk_keywords: &["vita3k"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\vita3k",
            r"C:\Emulators\Vita3K",
            r"C:\Program Files\Vita3K",
            r"C:\RetroBat\emulators\vita3k",
        ],
        platforms: &["vita"],
        args_template: r#"-F -r "{rom}""#,
        save_dir: Some(r"%APPDATA%\Vita3K\ux0\user\00\savedata"),
        state_dir: None,
    },
    EmuTemplate {
        id: "shadps4",
        name: "ShadPS4",
        exe_names: &["shadPS4.exe", "shadps4.exe"],
        lnk_keywords: &["shadps4"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\shadps4",
            r"C:\Emulators\ShadPS4",
            r"%LOCALAPPDATA%\shadPS4",
        ],
        platforms: &["ps4"],
        args_template: r#"-g "{rom}""#,
        save_dir: Some(r"%APPDATA%\shadPS4\user\savedata"),
        state_dir: None,
    },
    EmuTemplate {
        id: "xemu",
        name: "Xemu",
        exe_names: &["xemu.exe"],
        lnk_keywords: &["xemu"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\xemu",
            r"C:\Emulators\Xemu",
            r"%LOCALAPPDATA%\xemu",
            r"C:\RetroBat\emulators\xemu",
        ],
        platforms: &["xbox_orig"],
        args_template: r#"-full-screen -dvd_path "{rom}""#,
        save_dir: Some(r"%APPDATA%\xemu"),
        state_dir: None,
    },
    EmuTemplate {
        id: "mame",
        name: "MAME",
        exe_names: &["mame.exe", "mame64.exe"],
        lnk_keywords: &["mame"],
        search_dirs: &[
            r"C:\Emulation\tools\emulators\mame",
            r"C:\Emulators\MAME",
            r"C:\MAME",
            r"C:\RetroBat\emulators\mame",
        ],
        platforms: &["arcade", "neogeo"],
        args_template: r#"-skip_gameinfo "{rom}""#,
        save_dir: None,
        state_dir: None,
    },
];

/// Auto-detects installed Windows emulators via EmuDeck Start Menu `.lnk` shortcuts,
/// `C:\Emulation`, `%APPDATA%\Ryujinx`, standard install locations, and RetroArch `*_libretro.dll` cores.
pub fn detect_emulators() -> Vec<EmulatorProfile> {
    let emudeck_targets = collect_emudeck_lnk_targets();
    let mut profiles = Vec::with_capacity(EMU_TEMPLATES.len());

    for tpl in EMU_TEMPLATES {
        let mut found_exe: Option<PathBuf> = None;

        // 1. Check EmuDeck Start Menu `.lnk` resolved targets first
        for (lnk_name, target_path) in &emudeck_targets {
            let lnk_lower = lnk_name.to_lowercase();
            let tgt_lower = target_path.to_string_lossy().to_lowercase();
            if tpl
                .lnk_keywords
                .iter()
                .any(|kw| lnk_lower.contains(kw) || tgt_lower.contains(kw))
            {
                // Only accept a shortcut that leads to a real emulator `.exe`. EmuDeck shortcuts
                // point to `powershell.exe -File <launcher>.ps1`; when the emulator was
                // uninstalled the shortcut stays behind, and taking `powershell.exe` as the
                // emulator made every launch fail.
                if let Some(real_exe) = resolve_exe_near_launcher(target_path, tpl.exe_names) {
                    found_exe = Some(real_exe);
                    break;
                }
            }
        }

        // 2. Check known search directories
        if found_exe.is_none() {
            for raw_dir in tpl.search_dirs {
                let dir = PathBuf::from(win_util::expand_env_vars(raw_dir));
                if !dir.is_dir() {
                    continue;
                }
                for exe in tpl.exe_names {
                    let cand = dir.join(exe);
                    if cand.is_file() {
                        found_exe = Some(cand);
                        break;
                    }
                }
                if found_exe.is_some() {
                    break;
                }
                // Check 1 subdirectory deep (common for extracted portable archives like Ryujinx/publish/)
                if let Ok(entries) = fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        let sub = entry.path();
                        if sub.is_dir() {
                            for exe in tpl.exe_names {
                                let cand = sub.join(exe);
                                if cand.is_file() {
                                    found_exe = Some(cand);
                                    break;
                                }
                            }
                        }
                        if found_exe.is_some() {
                            break;
                        }
                    }
                }
                if found_exe.is_some() {
                    break;
                }
            }
        }

        // 3. Check user-specific `C:\Emulation\tools\launchers\` batch launchers (EmuDeck for Windows)
        if found_exe.is_none() {
            let launchers = Path::new(r"C:\Emulation\tools\launchers");
            if launchers.is_dir() {
                if let Ok(entries) = fs::read_dir(launchers) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        let fname = p
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_lowercase();
                        if tpl.lnk_keywords.iter().any(|kw| fname.contains(kw)) {
                            if let Some(real_exe) = resolve_exe_near_launcher(&p, tpl.exe_names) {
                                found_exe = Some(real_exe);
                                break;
                            }
                        }
                    }
                }
            }
        }

        // 4. Special Ryujinx check: if `%APPDATA%\Ryujinx` config dir exists, also check `publish\Ryujinx.exe` or `C:\Emulation\tools\emulators`
        let installed = found_exe.is_some();
        let exe_str = found_exe
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        let cores = if tpl.id == "retroarch" {
            found_exe
                .as_deref()
                .map(scan_retroarch_cores)
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        profiles.push(EmulatorProfile {
            id: tpl.id.to_string(),
            name: tpl.name.to_string(),
            executable_path: exe_str,
            installed,
            platforms: tpl.platforms.iter().map(|s| s.to_string()).collect(),
            args_template: tpl.args_template.to_string(),
            save_dir: tpl.save_dir.map(win_util::expand_env_vars),
            state_dir: tpl.state_dir.map(win_util::expand_env_vars),
            cores,
        });
    }

    profiles
}

fn collect_emudeck_lnk_targets() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let start_menu_dirs = [
        win_util::expand_env_vars(r"%APPDATA%\Microsoft\Windows\Start Menu\Programs\EmuDeck"),
        win_util::expand_env_vars(r"%APPDATA%\Microsoft\Windows\Start Menu\Programs"),
    ];

    for dir_str in start_menu_dirs {
        let dir = PathBuf::from(&dir_str);
        if !dir.is_dir() {
            continue;
        }
        let max_depth = if dir_str.ends_with("EmuDeck") { 2 } else { 1 };
        for entry in WalkDir::new(&dir).max_depth(max_depth).into_iter().flatten() {
            let path = entry.path();
            let is_lnk = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("lnk"))
                .unwrap_or(false);
            if !is_lnk {
                continue;
            }
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            if let Some((target, args)) = win_util::parse_lnk_file(path) {
                let target = PathBuf::from(target);
                if is_script_host(&target) {
                    // `powershell.exe -File E:\Emulation\tools\launchers\x.ps1`: the script is the launcher.
                    if let Some(script) = args.as_deref().and_then(script_from_args) {
                        out.push((stem, script));
                    }
                } else {
                    out.push((stem, target));
                }
            }
        }
    }
    out
}

/// `powershell.exe`, `pwsh.exe`, `cmd.exe`: hosts that run a launcher script, never an emulator.
fn is_script_host(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    matches!(name.as_str(), "powershell.exe" | "pwsh.exe" | "cmd.exe" | "wscript.exe" | "cscript.exe")
}

/// Pulls the script path out of `-ExecutionPolicy Bypass -File "x.ps1"` or `/c "x.bat"`.
fn script_from_args(args: &str) -> Option<PathBuf> {
    static SCRIPT_RE: std::sync::LazyLock<Option<Regex>> = std::sync::LazyLock::new(|| {
        Regex::new(r#"(?i)"([^"]+\.(?:ps1|bat|cmd))"|(\S+\.(?:ps1|bat|cmd))\b"#).ok()
    });
    let caps = SCRIPT_RE.as_ref()?.captures(args)?;
    let raw = caps.get(1).or_else(|| caps.get(2))?.as_str();
    Some(PathBuf::from(win_util::expand_env_vars(raw)))
}

fn resolve_exe_near_launcher(path: &Path, exe_names: &[&str]) -> Option<PathBuf> {
    if !path.is_file() || is_script_host(path) {
        return None;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if ext == "exe" {
        return Some(path.to_path_buf());
    }
    if ext == "bat" || ext == "cmd" || ext == "ps1" {
        // Check if the launcher script references the real `.exe` path directly
        if let Ok(content) = fs::read_to_string(path) {
            for exe in exe_names {
                let lower_exe = exe.to_lowercase();
                for line in content.lines() {
                    if line.to_lowercase().contains(&lower_exe) {
                        for token in line.split('"') {
                            if token.to_lowercase().ends_with(&lower_exe) {
                                let expanded = win_util::expand_env_vars(token.trim());
                                let p = PathBuf::from(&expanded);
                                if p.is_file() {
                                    return Some(p);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// Scans `<RetroArchDir>\cores\*_libretro.dll` for installed libretro cores.
pub fn scan_retroarch_cores(retroarch_exe: &Path) -> Vec<String> {
    let mut cores = Vec::new();
    let Some(parent) = retroarch_exe.parent() else {
        return cores;
    };
    let cores_dir = parent.join("cores");
    let Ok(entries) = fs::read_dir(&cores_dir) else {
        return cores;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if let Some(fname) = p.file_name().and_then(|s| s.to_str()) {
            if fname.to_lowercase().ends_with("_libretro.dll") {
                cores.push(fname.to_string());
            }
        }
    }
    cores.sort();
    cores
}

/// Auto-detects standard ROM folders across all existing drives (`C:`..`Z:`) and user profile.
pub fn default_rom_roots() -> Vec<LibraryRoot> {
    let mut candidates: Vec<(String, String, Option<&str>)> = vec![
        (win_util::expand_env_vars(r"%USERPROFILE%\Emulation\roms"), "User Emulation ROMs".into(), None),
    ];

    // Check standard ROM directories across every mounted drive letter (C: through Z:)
    for letter in b'C'..=b'Z' {
        let drive = format!("{}:", letter as char);
        let root_check = format!("{drive}\\");
        if !Path::new(&root_check).is_dir() {
            continue;
        }
        candidates.push((format!("{drive}\\Emulation\\roms"), format!("EmuDeck ROMs ({drive})"), None));
        candidates.push((format!("{drive}\\RetroBat\\roms"), format!("RetroBat ROMs ({drive})"), None));
        candidates.push((format!("{drive}\\ROMS Switch"), format!("ROMS Switch ({drive})"), Some("switch")));
        candidates.push((format!("{drive}\\ROMs"), format!("ROMs ({drive})"), None));
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (expanded, label, forced) in candidates {
        let p = Path::new(&expanded);
        if p.is_dir() && seen.insert(expanded.to_lowercase()) {
            out.push(LibraryRoot {
                id: format!("auto:{}", expanded.to_lowercase()),
                path: expanded,
                kind: "roms".into(),
                label,
                forced_platform_id: forced.map(|s| s.to_string()),
                recursive: true,
            });
        }
    }
    out
}

/// Strips region/revision/dump tags like `(USA)`, `(Rev 1)`, `[!]`, `[NSZ]`, `[0100...]`, `(Disc 1)` cleanly.
pub fn clean_rom_title(raw_stem: &str) -> String {
    static RE_PARENS: OnceLock<Regex> = OnceLock::new();
    static RE_BRACKETS: OnceLock<Regex> = OnceLock::new();
    static RE_SPACES: OnceLock<Regex> = OnceLock::new();

    let re_brackets = RE_BRACKETS.get_or_init(|| Regex::new(r"\[[^\]]*\]").unwrap());
    let re_parens = RE_PARENS.get_or_init(|| {
        Regex::new(
            r"(?i)\((?:USA|Europe|Japan|World|Brazil|EUR|JPN|EN|FR|DE|ES|IT|PT|Rev\s*[0-9A-Z]+|v[0-9.]+|Beta|Proto|Demo|Sample|Unl|Switch|NSP|NSZ|XCI|eShop|Disc\s*\d+|Disk\s*\d+|CD\s*\d+|\d+(?:\.\d+)?\s*(?:GB|MB|KB)|En(?:,[A-Za-z-]+)+)\)",
        )
        .unwrap()
    });
    let re_spaces = RE_SPACES.get_or_init(|| Regex::new(r"\s{2,}").unwrap());

    let s = re_brackets.replace_all(raw_stem, " ");
    let s = re_parens.replace_all(&s, " ");
    let s = s.replace('_', " ");
    let s = re_spaces.replace_all(&s, " ");
    let trimmed = s.trim().trim_matches('-').trim();
    if trimmed.is_empty() {
        raw_stem.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

/// Detects multi-disc suffixes such as `(Disc 1)`, `(Disk 2)`, `CD1`, returning `(base_key, disc_number)`.
pub fn detect_multi_disc_base(raw_stem: &str) -> Option<(String, u32)> {
    static RE_DISC: OnceLock<Regex> = OnceLock::new();
    let re = RE_DISC
        .get_or_init(|| Regex::new(r"(?i)(?:\(\s*(?:disc|disk|cd)\s*(\d+)\s*\)|\b(?:disc|disk|cd)\s*(\d+)\b)").unwrap());

    let caps = re.captures(raw_stem)?;
    let num_str = caps.get(1).or_else(|| caps.get(2))?.as_str();
    let disc_num = num_str.parse::<u32>().ok()?;
    let base = re.replace_all(raw_stem, "").trim().to_string();
    Some((clean_rom_title(&base), disc_num))
}

/// Infers `(platform_id, platform_label)` from forced platform, ancestor folder name, or file extension.
pub fn infer_platform_from_path(
    path: &Path,
    forced: Option<&str>,
) -> Option<(&'static str, &'static str)> {
    infer_platform_from_path_checked(path, forced).ok().flatten()
}

/// Like [`infer_platform_from_path`], returning `Err` when sniffing a generic `.iso` fails due
/// to a filesystem read/open error (e.g. file temporarily locked by another app) so scanners
/// know the root was scanned incompletely and must not prune missing entries.
fn infer_platform_from_path_checked(
    path: &Path,
    forced: Option<&str>,
) -> std::io::Result<Option<(&'static str, &'static str)>> {
    if let Some(f) = forced {
        if let Some(mapped) = map_platform_token(f) {
            return Ok(Some(mapped));
        }
    }

    // Check parent directories up to 4 levels for system folder names (e.g. `roms/snes`, `D:\ROMS PS2`, `E:\ROMS Switch`)
    let mut cur = path.parent();
    for _ in 0..4 {
        let Some(dir) = cur else {
            break;
        };
        if let Some(name) = dir.file_name().and_then(|s| s.to_str()) {
            if let Some(mapped) = map_platform_token(name) {
                return Ok(Some(mapped));
            }
        }
        cur = dir.parent();
    }

    // Infer unambiguously from extension
    let Some(ext) = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
    else {
        return Ok(None);
    };
    match ext.as_str() {
        "nsp" | "nsz" | "xci" => Ok(Some(("switch", "Nintendo Switch"))),
        "nes" | "unf" => Ok(Some(("nes", "NES"))),
        "sfc" | "smc" => Ok(Some(("snes", "Super Nintendo"))),
        "z64" | "n64" | "v64" => Ok(Some(("n64", "Nintendo 64"))),
        "gb" => Ok(Some(("gb", "Game Boy"))),
        "gbc" => Ok(Some(("gbc", "Game Boy Color"))),
        "gba" => Ok(Some(("gba", "Game Boy Advance"))),
        "nds" | "dsi" => Ok(Some(("nds", "Nintendo DS"))),
        "3ds" | "cci" | "cia" => Ok(Some(("3ds", "Nintendo 3DS"))),
        "rvz" | "gcz" | "gcm" => Ok(Some(("gc", "GameCube"))),
        "wbfs" | "wad" => Ok(Some(("wii", "Nintendo Wii"))),
        "wua" | "wux" | "wud" | "rpx" => Ok(Some(("wiiu", "Wii U"))),
        "cso" | "pbp" => Ok(Some(("psp", "PlayStation Portable"))),
        "md" | "gen" | "smd" => Ok(Some(("genesis", "Mega Drive / Genesis"))),
        "sms" => Ok(Some(("mastersystem", "Master System"))),
        "gg" => Ok(Some(("gamegear", "Game Gear"))),
        "gdi" | "cdi" => Ok(Some(("dreamcast", "Dreamcast"))),
        "pce" => Ok(Some(("pce", "PC Engine"))),
        "a26" => Ok(Some(("atari2600", "Atari 2600"))),
        "vpk" => Ok(Some(("vita", "PS Vita"))),
        "xiso" => Ok(Some(("xbox_orig", "Xbox"))),
        "xex" => Ok(Some(("xbox360", "Xbox 360"))),
        "iso" => sniff_iso_platform_checked(path),
        _ => Ok(None),
    }
}

/// Probes small disc magic bytes of an `.iso` file when placed in a generic folder without a system name.
fn sniff_iso_platform_checked(path: &Path) -> std::io::Result<Option<(&'static str, &'static str)>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = fs::File::open(path)?;
    let mut hdr = [0u8; 32];
    match f.read_exact(&mut hdr) {
        Ok(()) => {
            // Wii magic at 0x18..0x1C
            if hdr[0x18..0x1C] == [0x5D, 0x1C, 0x9E, 0xA3] {
                return Ok(Some(("wii", "Nintendo Wii")));
            }
            // GameCube magic at 0x1C..0x20
            if hdr[0x1C..0x20] == [0xC2, 0x33, 0x9F, 0x3D] {
                return Ok(Some(("gc", "GameCube")));
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    // ISO9660 Primary Volume Descriptor at sector 16 (offset 0x8000)
    f.seek(SeekFrom::Start(0x8000))?;
    let mut pvd = [0u8; 1024];
    let n = f.read(&mut pvd)?;
    if n >= 64 {
        let text = String::from_utf8_lossy(&pvd[..n]);
        if text.contains("PSP GAME") {
            return Ok(Some(("psp", "PlayStation Portable")));
        }
        if text.contains("PLAYSTATION") {
            // PS2 ISOs are DVD-sized (> 700 MB) or contain CD001 DVD markers; default to PS2 when > 720 MB
            let size = f.metadata()?.len();
            if size > 720 * 1024 * 1024 {
                return Ok(Some(("ps2", "PlayStation 2")));
            }
            return Ok(Some(("ps1", "PlayStation")));
        }
    }
    Ok(None)
}

fn map_platform_token(raw: &str) -> Option<(&'static str, &'static str)> {
    let t = raw.trim().to_lowercase();
    if t.is_empty() {
        return None;
    }
    // Multi-word / phrase matches first (supports folders like `ROMS Switch`, `Jogos PlayStation 2`, `Game Boy Advance`)
    if t.contains("switch") {
        return Some(("switch", "Nintendo Switch"));
    }
    if t.contains("wii u") || t.contains("wiiu") {
        return Some(("wiiu", "Wii U"));
    }
    if t.contains("game boy advance") || t.contains("gameboy advance") {
        return Some(("gba", "Game Boy Advance"));
    }
    if t.contains("game boy color") || t.contains("gameboy color") {
        return Some(("gbc", "Game Boy Color"));
    }
    if t.contains("game boy") || t.contains("gameboy") {
        return Some(("gb", "Game Boy"));
    }
    if t.contains("super nintendo") || t.contains("super famicom") || t.contains("superfamicom") {
        return Some(("snes", "Super Nintendo"));
    }
    if t.contains("nintendo 64") || t.contains("nintendo64") {
        return Some(("n64", "Nintendo 64"));
    }
    if t.contains("nintendo 3ds") {
        return Some(("3ds", "Nintendo 3DS"));
    }
    if t.contains("nintendo ds") {
        return Some(("nds", "Nintendo DS"));
    }
    if t.contains("playstation 4") || t.contains("playstation4") {
        return Some(("ps4", "PlayStation 4"));
    }
    if t.contains("playstation 3") || t.contains("playstation3") {
        return Some(("ps3", "PlayStation 3"));
    }
    if t.contains("playstation 2") || t.contains("playstation2") {
        return Some(("ps2", "PlayStation 2"));
    }
    if t.contains("playstation portable") {
        return Some(("psp", "PlayStation Portable"));
    }
    if t.contains("ps vita") || t.contains("psvita") {
        return Some(("vita", "PS Vita"));
    }
    if t.contains("playstation") {
        return Some(("ps1", "PlayStation"));
    }
    if t.contains("gamecube") || t.contains("game cube") {
        return Some(("gc", "GameCube"));
    }
    if t.contains("mega drive") || t.contains("megadrive") || t.contains("genesis") {
        return Some(("genesis", "Mega Drive / Genesis"));
    }
    if t.contains("master system") || t.contains("mastersystem") {
        return Some(("mastersystem", "Master System"));
    }
    if t.contains("game gear") || t.contains("gamegear") {
        return Some(("gamegear", "Game Gear"));
    }
    if t.contains("dreamcast") {
        return Some(("dreamcast", "Dreamcast"));
    }
    if t.contains("xbox 360") || t.contains("xbox360") {
        return Some(("xbox360", "Xbox 360"));
    }
    if t.contains("neo geo") || t.contains("neogeo") {
        return Some(("neogeo", "Neo Geo"));
    }
    if t.contains("pc engine") || t.contains("pcengine") {
        return Some(("pce", "PC Engine"));
    }

    // Tokenized word match (handles `ROMS PS2`, `Jogos_GBA`, `emuladores-snes`, etc.)
    for token in t.split(|c: char| !c.is_ascii_alphanumeric()) {
        let hit = match token {
            "nes" | "famicom" | "fc" => Some(("nes", "NES")),
            "snes" | "sfc" => Some(("snes", "Super Nintendo")),
            "n64" => Some(("n64", "Nintendo 64")),
            "gc" | "ngc" => Some(("gc", "GameCube")),
            "wii" => Some(("wii", "Nintendo Wii")),
            "gb" => Some(("gb", "Game Boy")),
            "gbc" => Some(("gbc", "Game Boy Color")),
            "gba" => Some(("gba", "Game Boy Advance")),
            "nds" | "ds" | "nintendods" => Some(("nds", "Nintendo DS")),
            "3ds" | "n3ds" | "nintendo3ds" => Some(("3ds", "Nintendo 3DS")),
            "ps1" | "psx" => Some(("ps1", "PlayStation")),
            "ps2" => Some(("ps2", "PlayStation 2")),
            "ps3" => Some(("ps3", "PlayStation 3")),
            "psp" => Some(("psp", "PlayStation Portable")),
            "vita" => Some(("vita", "PS Vita")),
            "ps4" => Some(("ps4", "PlayStation 4")),
            "md" => Some(("genesis", "Mega Drive / Genesis")),
            "sms" => Some(("mastersystem", "Master System")),
            "gg" => Some(("gamegear", "Game Gear")),
            "saturn" => Some(("saturn", "Sega Saturn")),
            "dc" => Some(("dreamcast", "Dreamcast")),
            "xbox" => Some(("xbox_orig", "Xbox")),
            "x360" => Some(("xbox360", "Xbox 360")),
            "arcade" | "mame" | "fbneo" | "fba" => Some(("arcade", "Arcade")),
            "atari2600" => Some(("atari2600", "Atari 2600")),
            "pce" | "tg16" => Some(("pce", "PC Engine")),
            _ => None,
        };
        if hit.is_some() {
            return hit;
        }
    }
    None
}

fn is_rom_extension(ext: &str) -> bool {
    matches!(
        ext,
        "nsp"
            | "nsz"
            | "xci"
            | "nes"
            | "sfc"
            | "smc"
            | "z64"
            | "n64"
            | "v64"
            | "gb"
            | "gbc"
            | "gba"
            | "nds"
            | "dsi"
            | "3ds"
            | "cci"
            | "cia"
            | "rvz"
            | "gcz"
            | "gcm"
            | "wbfs"
            | "wua"
            | "wux"
            | "wud"
            | "iso"
            | "chd"
            | "cso"
            | "pbp"
            | "cue"
            | "m3u"
            | "gdi"
            | "cdi"
            | "md"
            | "gen"
            | "smd"
            | "sms"
            | "gg"
            | "pce"
            | "a26"
            | "vpk"
            | "xiso"
            | "xex"
            | "zip"
            | "7z"
    )
}

/// Scans all user + auto-detected ROM roots, collapsing `.m3u` and multi-disc games cleanly.
pub fn scan_emulator_roms(
    user_roots: &[LibraryRoot],
    emulators: &[EmulatorProfile],
) -> Result<(Vec<GameRecord>, Vec<String>)> {
    let (games, warnings, _) = scan_emulator_roms_detailed(user_roots, emulators)?;
    Ok((games, warnings))
}

/// Like [`scan_emulator_roms`], also returning any root folders that encountered directory
/// traversal / I/O errors so callers never prune records from an incompletely scanned root.
pub fn scan_emulator_roms_detailed(
    user_roots: &[LibraryRoot],
    emulators: &[EmulatorProfile],
) -> Result<(Vec<GameRecord>, Vec<String>, Vec<PathBuf>)> {
    let mut all_roots: Vec<LibraryRoot> = user_roots
        .iter()
        .filter(|r| r.kind.is_empty() || r.kind.eq_ignore_ascii_case("roms"))
        .cloned()
        .collect();
    let mut seen_root_paths: HashSet<String> = all_roots
        .iter()
        .map(|r| r.path.to_lowercase())
        .collect();
    for auto in default_rom_roots() {
        if seen_root_paths.insert(auto.path.to_lowercase()) {
            all_roots.push(auto);
        }
    }

    let mut warnings = Vec::new();
    let mut games = Vec::new();
    let mut incomplete_roots = Vec::new();

    for root in all_roots {
        let root_path = PathBuf::from(&root.path);
        if !root_path.is_dir() {
            continue;
        }
        let max_depth = if root.recursive { 5 } else { 1 };

        let mut m3u_referenced: HashSet<PathBuf> = HashSet::new();
        let mut raw_files: Vec<PathBuf> = Vec::new();
        let mut root_had_io_error = false;

        for entry_res in WalkDir::new(&root_path).max_depth(max_depth) {
            let entry = match entry_res {
                Ok(e) => e,
                Err(err) => {
                    if !root_had_io_error {
                        root_had_io_error = true;
                        warnings.push(format!(
                            "Varredura parcial na pasta de ROMs \"{}\": {err}",
                            root_path.display()
                        ));
                    }
                    continue;
                }
            };
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            // Skip media/bios/save metadata subfolders
            let p_lower = p.to_string_lossy().to_lowercase();
            if p_lower.contains("\\media\\")
                || p_lower.contains("\\images\\")
                || p_lower.contains("\\downloaded_images\\")
                || p_lower.contains("\\bios\\")
                || p_lower.contains("\\saves\\")
            {
                continue;
            }
            let Some(ext) = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_lowercase())
            else {
                continue;
            };
            if !is_rom_extension(&ext) {
                continue;
            }
            // Track files referenced by `.m3u` playlists so individual discs aren't duplicated
            if ext == "m3u" {
                if let Ok(content) = fs::read_to_string(p) {
                    let parent = p.parent().unwrap_or(&root_path);
                    for line in content.lines() {
                        let l = line.trim();
                        if !l.is_empty() && !l.starts_with('#') {
                            let target = parent.join(l);
                            m3u_referenced.insert(normalize_path_key(&target));
                        }
                    }
                }
            }
            raw_files.push(p.to_path_buf());
        }

        let (root_games, root_warnings, read_failed) = group_and_build_rom_records_checked(
            &raw_files,
            &m3u_referenced,
            root.forced_platform_id.as_deref(),
            emulators,
        );
        if root_had_io_error || read_failed {
            incomplete_roots.push(root_path.clone());
        }
        games.extend(root_games);
        warnings.extend(root_warnings);
    }

    Ok((games, warnings, incomplete_roots))
}

/// Pure multi-disc collapsing & GameRecord builder (also directly unit-testable!).
pub fn group_and_build_rom_records(
    files: &[PathBuf],
    m3u_referenced: &HashSet<PathBuf>,
    forced_platform: Option<&str>,
    emulators: &[EmulatorProfile],
) -> (Vec<GameRecord>, Vec<String>) {
    let (games, warnings, _) =
        group_and_build_rom_records_checked(files, m3u_referenced, forced_platform, emulators);
    (games, warnings)
}

fn group_and_build_rom_records_checked(
    files: &[PathBuf],
    m3u_referenced: &HashSet<PathBuf>,
    forced_platform: Option<&str>,
    emulators: &[EmulatorProfile],
) -> (Vec<GameRecord>, Vec<String>, bool) {
    let mut warnings = Vec::new();
    let mut games = Vec::new();
    let mut had_read_error = false;
    type MultiDiscKey = (String, String, String);
    type MultiDiscGroup = (String, String, Vec<(u32, PathBuf)>);
    // Group key: (parent_dir_lower, platform_id, clean_base_lower) -> Vec<(disc_num, PathBuf)>
    let mut multi_disc_groups: BTreeMap<MultiDiscKey, MultiDiscGroup> = BTreeMap::new();
    let mut singles: Vec<(PathBuf, &'static str, &'static str)> = Vec::new();
    static RE_SWITCH_TID: OnceLock<Option<Regex>> = OnceLock::new();
    let re_switch_tid = RE_SWITCH_TID
        .get_or_init(|| Regex::new(r"(?i)\[0100[0-9a-f]{9}([0-9a-f]{3})\]").ok())
        .as_ref();

    // Skip `.bin` if `.cue` exists; skip anything referenced by an `.m3u`
    for path in files {
        if m3u_referenced.contains(&normalize_path_key(path)) {
            continue;
        }
        let (platform_id, platform_label) = match infer_platform_from_path_checked(path, forced_platform) {
            Ok(Some(pair)) => pair,
            Ok(None) => continue,
            Err(err) => {
                if !had_read_error {
                    had_read_error = true;
                    warnings.push(format!(
                        "Não foi possível ler a ROM \"{}\": {err}",
                        path.display()
                    ));
                }
                continue;
            }
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        // Filter out Switch update/DLC files (folder names, `[UPD`, `[DLC`, or Title ID not ending in `000`)
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("ROM");
        let stem_lower = stem.to_lowercase();
        let path_lower = path.to_string_lossy().to_lowercase();
        if platform_id == "switch" {
            let tid_is_non_base = re_switch_tid
                .and_then(|re| re.captures(stem))
                .and_then(|c| c.get(1))
                .map(|m| m.as_str() != "000")
                .unwrap_or(false);
            if tid_is_non_base
                || stem_lower.contains("[upd")
                || stem_lower.contains("[dlc")
                || stem_lower.contains("update v")
                || path_lower.contains("\\dlc")
                || path_lower.contains(" dlc\\")
                || path_lower.contains("dlcs\\")
            {
                continue;
            }
        }

        if ext != "m3u" {
            if let Some((base_title, disc_num)) = detect_multi_disc_base(stem) {
                let parent_key = path
                    .parent()
                    .map(|p| p.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                let key = (
                    parent_key,
                    platform_id.to_string(),
                    base_title.to_lowercase(),
                );
                multi_disc_groups
                    .entry(key)
                    .or_insert_with(|| (base_title, platform_label.to_string(), Vec::new()))
                    .2
                    .push((disc_num, path.clone()));
                continue;
            }
        }

        singles.push((path.clone(), platform_id, platform_label));
    }

    // Build single-file & `.m3u` games
    for (path, platform_id, platform_label) in singles {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("ROM");
        let title = clean_rom_title(stem);
        let mut disc_paths = Vec::new();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("m3u"))
            .unwrap_or(false)
        {
            if let Ok(content) = fs::read_to_string(&path) {
                let parent = path.parent().unwrap_or_else(|| Path::new("."));
                for line in content.lines() {
                    let l = line.trim();
                    if !l.is_empty() && !l.starts_with('#') {
                        disc_paths.push(parent.join(l).to_string_lossy().into_owned());
                    }
                }
            }
        }
        if disc_paths.is_empty() {
            disc_paths.push(path.to_string_lossy().into_owned());
        }
        let rec = build_rom_game_record(
            &path,
            platform_id,
            platform_label,
            title,
            disc_paths,
            emulators,
        );
        games.push(rec);
    }

    // Build collapsed multi-disc games
    for ((_, platform_id, _), (base_title, platform_label, mut discs)) in multi_disc_groups {
        discs.sort_by_key(|(n, _)| *n);
        let primary_path = discs[0].1.clone();
        let disc_paths: Vec<String> = discs
            .into_iter()
            .map(|(_, p)| p.to_string_lossy().into_owned())
            .collect();
        let rec = build_rom_game_record(
            &primary_path,
            &platform_id,
            &platform_label,
            base_title,
            disc_paths,
            emulators,
        );
        games.push(rec);
    }

    // Emit friendly note if Switch `.nsz` / `.xcz` files are found
    let has_nsz = games.iter().any(|g| {
        g.executable_path.as_deref().is_some_and(|p| {
            let low = p.to_ascii_lowercase();
            low.ends_with(".nsz") || low.ends_with(".xcz")
        })
    });
    if has_nsz {
        warnings.push(
            "ROMs Switch (.nsz) detectadas: Eden e Ryujinx exigem .nsp ou .xci; descomprima os arquivos .nsz antes de jogar."
                .into(),
        );
    }

    (games, warnings, had_read_error)
}

fn build_rom_game_record(
    primary_path: &Path,
    platform_id: &str,
    platform_label: &str,
    title: String,
    disc_paths: Vec<String>,
    emulators: &[EmulatorProfile],
) -> GameRecord {
    let mut hasher = Sha256::new();
    hasher.update(primary_path.to_string_lossy().to_lowercase().as_bytes());
    let path_hash = format!("{:x}", hasher.finalize());
    let short_hash = &path_hash[..16];

    let mut rec = win_util::base_game_record(
        format!("emu:{platform_id}:{short_hash}"),
        GameProviderId::Emulator,
        format!("{platform_id}:{short_hash}"),
        platform_id,
        platform_label,
        title,
    );
    rec.executable_path = Some(primary_path.to_string_lossy().into_owned());
    rec.install_dir = primary_path
        .parent()
        .map(|p| p.to_string_lossy().into_owned());
    rec.disc_paths = disc_paths;

    if let Some(emu) = pick_best_emulator(platform_id, emulators) {
        rec.emulator_id = Some(emu.id.clone());
    }

    // Check for local Skraper / EmulationStation images beside the ROM
    if let Some(parent) = primary_path.parent() {
        let stem = primary_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        for sub in ["downloaded_images", "media/covers", "media/box2dfront", "images"] {
            let dir = parent.join(sub);
            if !dir.is_dir() {
                continue;
            }
            for suffix in ["-image.png", "-image.jpg", ".png", ".jpg", "-thumb.png"] {
                let cand = dir.join(format!("{stem}{suffix}"));
                if cand.is_file() {
                    rec.box_art_path = Some(cand.to_string_lossy().into_owned());
                    break;
                }
            }
            if rec.box_art_path.is_some() {
                break;
            }
        }
    }

    rec
}

pub(crate) fn pick_best_emulator<'a>(
    platform_id: &str,
    emulators: &'a [EmulatorProfile],
) -> Option<&'a EmulatorProfile> {
    // Prefer dedicated standalone installed emulators first, then RetroArch, then any matching template
    let dedicated_order: HashMap<&str, &[&str]> = HashMap::from([
        ("switch", &["eden", "ryujinx"][..]),
        ("ps1", &["duckstation", "retroarch"][..]),
        ("ps2", &["pcsx2"][..]),
        ("ps3", &["rpcs3"][..]),
        ("psp", &["ppsspp", "retroarch"][..]),
        ("gc", &["dolphin"][..]),
        ("wii", &["dolphin"][..]),
        ("wiiu", &["cemu"][..]),
        ("3ds", &["azahar"][..]),
        ("nds", &["melonds", "retroarch"][..]),
        ("dreamcast", &["flycast", "retroarch"][..]),
        ("xbox360", &["xenia"][..]),
        ("vita", &["vita3k"][..]),
        ("ps4", &["shadps4"][..]),
        ("xbox_orig", &["xemu"][..]),
    ]);

    if let Some(pref) = dedicated_order.get(platform_id) {
        for &id in *pref {
            if let Some(e) = emulators.iter().find(|e| e.id == id && e.installed) {
                return Some(e);
            }
        }
    }

    if let Some(e) = emulators
        .iter()
        .find(|e| e.installed && e.platforms.iter().any(|p| p == platform_id))
    {
        return Some(e);
    }

    emulators
        .iter()
        .find(|e| e.platforms.iter().any(|p| p == platform_id))
}

fn preferred_retroarch_core(platform_id: &str, installed_cores: &[String]) -> Option<String> {
    let prefs: &[&str] = match platform_id {
        "nes" => &["mesen_libretro.dll", "fceumm_libretro.dll", "nestopia_libretro.dll"],
        "snes" => &["snes9x_libretro.dll", "bsnes_libretro.dll", "mesen-s_libretro.dll"],
        "n64" => &["mupen64plus_next_libretro.dll", "parallel_n64_libretro.dll"],
        "gb" | "gbc" => &["gambatte_libretro.dll", "sameboy_libretro.dll", "mgba_libretro.dll"],
        "gba" => &["mgba_libretro.dll", "vba_next_libretro.dll"],
        "nds" => &["melondsds_libretro.dll", "melonds_libretro.dll", "desmume_libretro.dll"],
        "ps1" => &["swanstation_libretro.dll", "mednafen_psx_hw_libretro.dll", "pcsx_rearmed_libretro.dll"],
        "genesis" | "mastersystem" | "gamegear" => &["genesis_plus_gx_libretro.dll", "picodrive_libretro.dll"],
        "saturn" => &["mednafen_saturn_libretro.dll", "kronos_libretro.dll"],
        "dreamcast" => &["flycast_libretro.dll"],
        "arcade" | "neogeo" => &["fbneo_libretro.dll", "mame_libretro.dll"],
        "pce" => &["mednafen_pce_fast_libretro.dll", "mednafen_pce_libretro.dll"],
        "atari2600" => &["stella_libretro.dll"],
        _ => &[],
    };

    for &want in prefs {
        if let Some(found) = installed_cores
            .iter()
            .find(|c| c.eq_ignore_ascii_case(want))
        {
            return Some(found.clone());
        }
    }
    prefs.first().map(|s| s.to_string())
}

/// An emulator profile that can really be started: an existing `.exe` that is not a
/// script host. Old caches kept `powershell.exe` from broken EmuDeck shortcuts.
pub fn is_usable_emulator(e: &EmulatorProfile) -> bool {
    let exe = Path::new(&e.executable_path);
    e.installed && exe.is_absolute() && exe.is_file() && !is_script_host(exe)
}

/// The cached emulator list when every installed entry is usable; otherwise a fresh
/// detection. Returns the list and whether it was detected again (so it gets saved).
pub fn usable_emulators(cached: Option<Vec<EmulatorProfile>>) -> (Vec<EmulatorProfile>, bool) {
    match cached {
        Some(list)
            if list.iter().any(|e| e.installed)
                && list.iter().filter(|e| e.installed).all(is_usable_emulator) =>
        {
            (list, false)
        }
        _ => (detect_emulators(), true),
    }
}

/// Pre-flight validation for an emulator ROM before spawning the emulator process:
/// rejects missing/moved ROM files and compressed Switch `.nsz`/`.xcz` archives on emulators
/// that only accept `.nsp` or `.xci` (Eden/Yuzu family and Ryujinx).
pub fn validate_emulator_rom(emu_id: &str, emu_name: &str, rom_path: &Path) -> Result<()> {
    if !rom_path.is_file() {
        return Err(anyhow!(crate::i18n::msg_params(
            "err.emulator.rom_missing",
            serde_json::json!({ "path": rom_path.display().to_string() })
        )));
    }

    let ext = rom_path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let emu_key = emu_id.trim().to_ascii_lowercase();
    let requires_uncompressed_switch = matches!(
        emu_key.as_str(),
        "eden" | "yuzu" | "suyu" | "citron" | "ryujinx"
    );
    if requires_uncompressed_switch && matches!(ext.as_str(), "nsz" | "xcz") {
        let display_name = if emu_name.trim().is_empty() {
            emu_id.trim()
        } else {
            emu_name.trim()
        };
        return Err(anyhow!(crate::i18n::msg_params(
            "err.emulator.nsz_unsupported",
            serde_json::json!({ "ext": ext, "emulator": display_name })
        )));
    }

    Ok(())
}

/// Launches an emulated ROM using the best matching installed emulator profile and returns
/// the owned `Child` process handle so the session monitor can observe its real exit code.
pub fn launch_emulator_game_child(
    game: &GameRecord,
    emulators: &[EmulatorProfile],
) -> Result<std::process::Child> {
    let rom_path = game.executable_path.as_deref().ok_or_else(|| {
        anyhow!(crate::i18n::msg_params(
            "err.emulator.rom_path_missing",
            serde_json::json!({ "title": game.title })
        ))
    })?;

    let emu = game
        .emulator_id
        .as_deref()
        .and_then(|id| emulators.iter().find(|e| e.id == id && is_usable_emulator(e)))
        .or_else(|| pick_best_emulator(&game.platform_id, emulators).filter(|e| is_usable_emulator(e)))
        .ok_or_else(|| {
            anyhow!(crate::i18n::msg_params(
                "err.emulator.not_installed",
                serde_json::json!({ "platform": format!("{} ({})", game.platform_label, game.platform_id) })
            ))
        })?;

    let emu_exe = Path::new(&emu.executable_path);
    if !emu_exe.is_file() {
        return Err(anyhow!(crate::i18n::msg_params(
            "err.emulator.exe_missing",
            serde_json::json!({ "path": emu.executable_path })
        )));
    }

    validate_emulator_rom(&emu.id, &emu.name, Path::new(rom_path))?;

    // A game can carry its own arguments (netplay sessions use this to pass
    // the room's host/port); otherwise the emulator's template is used.
    let template = game
        .launch_args
        .as_deref()
        .filter(|a| !a.trim().is_empty())
        .unwrap_or(&emu.args_template);
    let mut args_rendered = template.replace("{rom}", rom_path);
    if emu.id == "retroarch" {
        let core_name = preferred_retroarch_core(&game.platform_id, &emu.cores)
            .unwrap_or_else(|| "snes9x_libretro.dll".into());
        let core_path = emu_exe
            .parent()
            .map(|p| p.join("cores").join(&core_name))
            .unwrap_or_else(|| PathBuf::from(&core_name));
        args_rendered = args_rendered.replace("{core}", &core_path.to_string_lossy());
    }

    let ext = emu_exe
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    let mut cmd = if ext == "bat" || ext == "cmd" {
        // Let std run the script: since Rust 1.77 it escapes batch arguments for cmd.exe and
        // refuses unsafe ones. Building `cmd.exe /C` by hand let ROM names with `&`, `|` or `^`
        // break the launch or run as commands.
        let mut c = Command::new(emu_exe);
        c.arg(rom_path);
        c
    } else {
        let mut c = Command::new(emu_exe);
        for arg in win_util::split_command_args(&args_rendered) {
            c.arg(arg);
        }
        if let Some(parent) = emu_exe.parent() {
            c.current_dir(parent);
        }
        c
    };

    Ok(cmd.spawn()?)
}

/// Launches an emulated ROM using the best matching installed emulator profile.
pub fn launch_emulator_game(
    game: &GameRecord,
    emulators: &[EmulatorProfile],
) -> Result<Option<u32>> {
    let child = launch_emulator_game_child(game, emulators)?;
    Ok(Some(child.id()))
}

fn normalize_path_key(p: &Path) -> PathBuf {
    PathBuf::from(p.to_string_lossy().replace('/', "\\").to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cache_pointing_to_powershell_is_detected_again() {
        let stale = EmulatorProfile {
            id: "ryujinx".into(),
            name: "Ryujinx".into(),
            executable_path: r"..\..\Windows\System32\WindowsPowerShell\v1.0\powershell.exe".into(),
            installed: true,
            platforms: vec!["switch".into()],
            args_template: String::new(),
            save_dir: None,
            state_dir: None,
            cores: vec![],
        };
        assert!(!is_usable_emulator(&stale));
        let ps = EmulatorProfile {
            executable_path: r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe".into(),
            ..stale.clone()
        };
        assert!(!is_usable_emulator(&ps), "a script host is never an emulator");
        let (_, refreshed) = usable_emulators(Some(vec![stale]));
        assert!(refreshed);
        let (_, refreshed) = usable_emulators(None);
        assert!(refreshed);
    }

    #[test]
    fn emudeck_shortcut_to_powershell_is_not_an_emulator() {
        // EmuDeck leaves `powershell.exe -File E:\Emulation\tools\launchers\ryujinx.ps1`
        // behind after the emulator is uninstalled.
        let ps = PathBuf::from(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
        assert!(is_script_host(&ps));
        assert_eq!(resolve_exe_near_launcher(&ps, &["Ryujinx.exe"]), None);
        assert_eq!(
            script_from_args(r"-ExecutionPolicy Bypass -File E:\Emulation\tools\launchers\ryujinx.ps1"),
            Some(PathBuf::from(r"E:\Emulation\tools\launchers\ryujinx.ps1"))
        );
        assert_eq!(
            script_from_args(r#"/c "C:\Emu Tools\launch yuzu.bat""#),
            Some(PathBuf::from(r"C:\Emu Tools\launch yuzu.bat"))
        );
        // A launcher script that no longer exists resolves to nothing.
        let missing = PathBuf::from(r"Z:\nao\existe\ryujinx.ps1");
        assert_eq!(resolve_exe_near_launcher(&missing, &["Ryujinx.exe"]), None);
    }

    #[test]
    fn switch_prefers_eden_then_ryujinx() {
        let mk = |id: &str, installed: bool| EmulatorProfile {
            id: id.into(),
            name: id.into(),
            executable_path: String::new(),
            installed,
            platforms: vec!["switch".into()],
            args_template: String::new(),
            save_dir: None,
            state_dir: None,
            cores: vec![],
        };
        let both = vec![mk("ryujinx", true), mk("eden", true)];
        assert_eq!(pick_best_emulator("switch", &both).map(|e| e.id.as_str()), Some("eden"));
        let only_ryu = vec![mk("ryujinx", true), mk("eden", false)];
        assert_eq!(pick_best_emulator("switch", &only_ryu).map(|e| e.id.as_str()), Some("ryujinx"));
    }

    #[test]
    fn cleans_rom_titles_and_infers_platforms() {
        assert_eq!(
            clean_rom_title("Chrono Trigger (USA) [!]"),
            "Chrono Trigger"
        );
        assert_eq!(
            clean_rom_title("The Legend of Zelda - Tears of the Kingdom [0100F2C0115B6000][v0][NSZ]"),
            "The Legend of Zelda - Tears of the Kingdom"
        );
        assert_eq!(
            clean_rom_title("Final Fantasy VII (USA) (Disc 1)"),
            "Final Fantasy VII"
        );

        assert_eq!(
            infer_platform_from_path(Path::new(r"E:\ROMS Switch\Mario Kart 8 Deluxe.nsz"), None),
            Some(("switch", "Nintendo Switch"))
        );
        assert_eq!(
            infer_platform_from_path(Path::new(r"C:\Emulation\roms\snes\Super Metroid.sfc"), None),
            Some(("snes", "Super Nintendo"))
        );
        assert_eq!(
            infer_platform_from_path(Path::new(r"D:\Meus Jogos\ROMs PS2\God of War.iso"), None),
            Some(("ps2", "PlayStation 2"))
        );
        assert_eq!(
            infer_platform_from_path(Path::new(r"F:\Biblioteca\Jogos PlayStation 1\Metal Gear Solid.chd"), None),
            Some(("ps1", "PlayStation"))
        );
    }

    #[test]
    fn collapses_multi_disc_games_into_single_record() {
        let files = vec![
            PathBuf::from(r"C:\Emulation\roms\ps1\Final Fantasy VII (USA) (Disc 2).chd"),
            PathBuf::from(r"C:\Emulation\roms\ps1\Final Fantasy VII (USA) (Disc 1).chd"),
            PathBuf::from(r"C:\Emulation\roms\ps1\Final Fantasy VII (USA) (Disc 3).chd"),
            PathBuf::from(r"C:\Emulation\roms\ps1\Castlevania - Symphony of the Night (USA).chd"),
        ];
        let (games, _warnings) =
            group_and_build_rom_records(&files, &HashSet::new(), Some("ps1"), &[]);
        assert_eq!(games.len(), 2);

        let ff7 = games
            .iter()
            .find(|g| g.title == "Final Fantasy VII")
            .expect("FF7 should be collapsed into 1 record");
        assert_eq!(ff7.disc_paths.len(), 3);
        assert!(ff7.disc_paths[0].contains("Disc 1"));
        assert!(ff7.disc_paths[1].contains("Disc 2"));
        assert!(ff7.disc_paths[2].contains("Disc 3"));
    }

    #[test]
    fn validate_emulator_rom_handles_missing_nsz_and_valid_nsp() {
        let tmp = std::env::temp_dir().join(format!("friendo_rom_val_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();

        let missing = tmp.join("Tricky Towers.nsp");
        let missing_err = validate_emulator_rom("eden", "Eden / Yuzu", &missing).unwrap_err();
        let missing_msg = missing_err.to_string();
        assert!(missing_msg.contains("err.emulator.rom_missing"), "{missing_msg}");
        assert!(missing_msg.contains("Tricky Towers.nsp"), "{missing_msg}");

        let nsz = tmp.join("Tricky Towers.nsz");
        fs::write(&nsz, b"NSZ").unwrap();
        let nsz_err = validate_emulator_rom("eden", "Eden / Yuzu", &nsz).unwrap_err();
        let nsz_msg = nsz_err.to_string();
        assert!(nsz_msg.contains("err.emulator.nsz_unsupported"), "{nsz_msg}");
        assert!(nsz_msg.contains("\"ext\":\"nsz\""), "{nsz_msg}");
        assert!(nsz_msg.contains("Eden / Yuzu"), "{nsz_msg}");
        assert!(validate_emulator_rom("ryujinx", "Ryujinx", &nsz).is_err());

        let xcz = tmp.join("Tricky Towers.xcz");
        fs::write(&xcz, b"XCZ").unwrap();
        let xcz_err = validate_emulator_rom("yuzu", "Yuzu", &xcz).unwrap_err();
        assert!(xcz_err.to_string().contains("\"ext\":\"xcz\""), "{xcz_err}");

        let nsp = tmp.join("Tricky Towers.nsp");
        fs::write(&nsp, b"NSP").unwrap();
        assert!(validate_emulator_rom("eden", "Eden / Yuzu", &nsp).is_ok());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn switch_nsz_scan_warning_mentions_eden_and_ryujinx() {
        let files = vec![PathBuf::from(r"E:\ROMS Switch\Tricky Towers.nsz")];
        let (_games, warnings) =
            group_and_build_rom_records(&files, &HashSet::new(), Some("switch"), &[]);
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("Eden e Ryujinx") && w.contains(".nsz")),
            "expected Eden/Ryujinx .nsz warning, got: {warnings:?}"
        );
    }
}

#[cfg(test)]
mod live_tests {
    /// Roda só sob pedido: mostra o que a detecção acha nesta máquina.
    #[test]
    #[ignore]
    fn live_detect_emulators_and_switch_roms() {
        for e in super::detect_emulators().iter().filter(|e| e.installed) {
            println!("EMU {} -> {}", e.id, e.executable_path);
        }
        for r in super::default_rom_roots() {
            println!("ROOT {} {:?}", r.path, r.forced_platform_id);
        }
    }
}
