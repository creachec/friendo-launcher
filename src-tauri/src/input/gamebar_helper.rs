use crate::models::GameBarConflictStatus;
use anyhow::{bail, Result};
use regex::Regex;
use std::path::PathBuf;

const GAMEBAR_SUBKEY: &str = r"Software\Microsoft\GameBar";
const GAMEBAR_NEXUS_VALUE: &str = "UseNexusForGameBarEnabled";

/// Inspects Windows Xbox Game Bar Guide-button hijack registry state AND
/// Steam's `config\config.vdf` (and `userdata\*\config\localconfig.vdf`) for Guide focus conflicts.
pub fn check_gamebar_conflicts() -> GameBarConflictStatus {
    let game_bar_hijack = read_gamebar_nexus_enabled().unwrap_or(true);
    let steam_conflict = detect_steam_guide_focus_conflict();

    GameBarConflictStatus {
        game_bar_guide_hijack_enabled: game_bar_hijack,
        steam_guide_focus_detected: steam_conflict,
    }
}

/// 1-click disable (`enabled = false`) or restore (`enabled = true`) Xbox Game Bar
/// Guide button interception via `HKCU\Software\Microsoft\GameBar\UseNexusForGameBarEnabled`.
pub fn set_gamebar_guide_hijack(enabled: bool) -> Result<GameBarConflictStatus> {
    write_gamebar_nexus_enabled(enabled)?;
    Ok(check_gamebar_conflicts())
}

#[cfg(windows)]
fn read_gamebar_nexus_enabled() -> Option<bool> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
        REG_VALUE_TYPE,
    };

    let subkey: Vec<u16> = GAMEBAR_SUBKEY
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let val_name: Vec<u16> = GAMEBAR_NEXUS_VALUE
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let mut hkey = HKEY::default();
    let err = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if err != ERROR_SUCCESS {
        return None;
    }

    let mut dword: u32 = 1;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let mut ty = REG_VALUE_TYPE::default();
    let qerr = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut ty),
            Some(&mut dword as *mut u32 as *mut u8),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }

    if qerr == ERROR_SUCCESS {
        Some(dword != 0)
    } else {
        None
    }
}

#[cfg(not(windows))]
fn read_gamebar_nexus_enabled() -> Option<bool> {
    Some(false)
}

#[cfg(windows)]
fn write_gamebar_nexus_enabled(enabled: bool) -> Result<()> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
        REG_DWORD, REG_OPTION_NON_VOLATILE,
    };

    let subkey: Vec<u16> = GAMEBAR_SUBKEY
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let val_name: Vec<u16> = GAMEBAR_NEXUS_VALUE
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let mut hkey = HKEY::default();
    let err = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
    };
    if err != ERROR_SUCCESS {
        bail!("falha ao abrir HKCU\\{GAMEBAR_SUBKEY}: erro {:?}", err);
    }

    let val: u32 = if enabled { 1 } else { 0 };
    let bytes = val.to_le_bytes();
    let serr = unsafe {
        RegSetValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            0,
            REG_DWORD,
            Some(&bytes),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }

    if serr != ERROR_SUCCESS {
        bail!("falha ao gravar {GAMEBAR_NEXUS_VALUE}: erro {:?}", serr);
    }
    Ok(())
}

#[cfg(not(windows))]
fn write_gamebar_nexus_enabled(_enabled: bool) -> Result<()> {
    Ok(())
}

#[cfg(windows)]
fn read_steam_install_path() -> Option<PathBuf> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
        REG_VALUE_TYPE,
    };

    let subkey: Vec<u16> = r"Software\Valve\Steam"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let val_name: Vec<u16> = "SteamPath"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let mut hkey = HKEY::default();
    let err = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if err != ERROR_SUCCESS {
        return None;
    }

    let mut size: u32 = 0;
    let mut ty = REG_VALUE_TYPE::default();
    let q1 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut ty),
            None,
            Some(&mut size),
        )
    };
    if q1 != ERROR_SUCCESS || size == 0 {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }

    let mut buf = vec![0u16; (size as usize / 2) + 1];
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }

    if q2 != ERROR_SUCCESS {
        return None;
    }

    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let path_str = String::from_utf16_lossy(&buf[..len]);
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

#[cfg(not(windows))]
fn read_steam_install_path() -> Option<PathBuf> {
    None
}

fn detect_steam_guide_focus_conflict() -> bool {
    let steam_root = read_steam_install_path()
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)\Steam"));

    let config_vdf = steam_root.join("config").join("config.vdf");
    if let Ok(content) = std::fs::read_to_string(&config_vdf) {
        if detect_steam_guide_focus_in_vdf(&content) {
            return true;
        }
    }

    let userdata_dir = steam_root.join("userdata");
    if let Ok(entries) = std::fs::read_dir(&userdata_dir) {
        for entry in entries.flatten() {
            let local_vdf = entry.path().join("config").join("localconfig.vdf");
            if let Ok(content) = std::fs::read_to_string(&local_vdf) {
                if detect_steam_guide_focus_in_vdf(&content) {
                    return true;
                }
            }
        }
    }
    false
}

/// Parses Steam `config.vdf` or `localconfig.vdf` text to check whether
/// `"GuideButtonFocusesSteam"` or `"ControllerGuideButtonFocusesSteam"` is enabled (`"1"`).
pub fn detect_steam_guide_focus_in_vdf(vdf_text: &str) -> bool {
    let re_enabled = Regex::new(
        r#"(?i)"(?:Controller)?GuideButtonFocusesSteam"\s+"1""#,
    )
    .expect("valid steam vdf regex");
    let re_disabled = Regex::new(
        r#"(?i)"(?:Controller)?GuideButtonFocusesSteam"\s+"0""#,
    )
    .expect("valid steam vdf regex");

    if re_enabled.is_match(vdf_text) {
        return true;
    }
    if re_disabled.is_match(vdf_text) {
        return false;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_vdf_guide_focus_detection_works() {
        let with_conflict = r#"
        "InstallConfigStore"
        {
            "Software"
            {
                "Valve"
                {
                    "Steam"
                    {
                        "GuideButtonFocusesSteam" "1"
                    }
                }
            }
        }"#;
        assert!(detect_steam_guide_focus_in_vdf(with_conflict));

        let disabled = r#"
        "Steam"
        {
            "ControllerGuideButtonFocusesSteam" "0"
        }"#;
        assert!(!detect_steam_guide_focus_in_vdf(disabled));
    }
}
