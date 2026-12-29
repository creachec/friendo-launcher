//! Opens a link or a media file with the Windows default app, without a shell.
//! The old code ran `cmd /C start "" <url>`: a URL with `&` ran a second command.

use anyhow::{bail, Result};
use std::path::Path;

const SCHEMES: &[&str] = &["http://", "https://", "friendo://", "discord://", "spotify:", "mailto:", "ms-settings:", "xbox:"];
/// Files the launcher opens are media it shows (captures, videos, music, manuals).
/// An allowlist: anything else (scripts, installers, shortcuts...) is refused.
const MEDIA_EXT: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "bmp", "avif", "mp4", "mkv", "webm", "mov", "avi", "m4v", "mp3", "flac", "ogg", "wav",
    "m4a", "opus", "pdf", "txt",
];

/// Steam links only with a numeric app id: `steam://rungameid/570`, `steam://store/570`, `steam://install/570`.
fn steam_link_ok(lower: &str) -> bool {
    for prefix in [
        "steam://rungameid/",
        "steam://store/",
        "steam://nav/games/details/",
        "steam://install/",
    ] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let id = rest.trim_end_matches('/');
            return !id.is_empty()
                && id.len() <= 12
                && id.bytes().all(|b| b.is_ascii_digit())
                && id.bytes().any(|b| b != b'0');
        }
    }
    false
}

/// What may be opened: known URL schemes, or a folder / media file on a local drive.
pub fn check_target(target: &str) -> Result<()> {
    let t = target.trim();
    if t.is_empty() || t.contains('\0') || t.chars().any(|c| c.is_control()) {
        bail!("{}", crate::i18n::msg("err.open.empty_url"));
    }
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("steam:") {
        return if steam_link_ok(&lower) {
            Ok(())
        } else {
            bail!("{}", crate::i18n::msg("err.open.steam_disallowed"))
        };
    }
    if SCHEMES.iter().any(|s| lower.starts_with(s)) {
        return Ok(());
    }
    if lower.contains(':') && !is_drive_path(t) {
        bail!("{}", crate::i18n::msg("err.open.link_disallowed"));
    }
    // Only "X:\..." on this PC: no network shares (\host\share, //host), whose
    // mere lookup would send the Windows login to that host.
    if !is_drive_path(t) {
        bail!("{}", crate::i18n::msg("err.open.local_only"));
    }
    // "x.exe." and "x.exe " are opened by Windows as "x.exe".
    if t.ends_with('.') || t.ends_with(' ') {
        bail!("{}", crate::i18n::msg("err.open.invalid_filename"));
    }
    let p = Path::new(t);
    if !p.exists() {
        bail!("{}", crate::i18n::msg("err.open.not_found"));
    }
    if p.is_file() {
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if !MEDIA_EXT.contains(&ext.as_str()) {
            bail!("{}", crate::i18n::msg("err.open.unsupported_file"));
        }
    }
    Ok(())
}

fn is_drive_path(t: &str) -> bool {
    let b = t.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

pub fn open_target(target: &str) -> Result<()> {
    check_target(target)?;
    #[cfg(windows)]
    unsafe {
        use windows::core::{w, HSTRING};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let r = ShellExecuteW(None, w!("open"), &HSTRING::from(target.trim()), None, None, SW_SHOWNORMAL);
        // ShellExecute returns a value > 32 on success.
        if r.0 as isize <= 32 {
            bail!(
                "{}",
                crate::i18n::msg_params("err.open.windows_failed", serde_json::json!({ "code": r.0 as isize }))
            );
        }
    }
    Ok(())
}

/// Starts a program the user picked and confirmed, from its own folder. The caller checks
/// that it is one of the files it offered.
pub fn run_program(path: &Path) -> Result<()> {
    if !is_drive_path(&path.to_string_lossy()) || !path.is_file() {
        bail!("{}", crate::i18n::msg("err.open.program_not_found"));
    }
    #[cfg(windows)]
    unsafe {
        use windows::core::{w, HSTRING};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let folder = HSTRING::from(path.parent().unwrap_or(path).as_os_str());
        let r = ShellExecuteW(None, w!("open"), &HSTRING::from(path.as_os_str()), None, &folder, SW_SHOWNORMAL);
        match r.0 as isize {
            // The user said no to the administrator question.
            5 => bail!("{}", crate::i18n::msg("err.open.permission_denied")),
            code if code <= 32 => bail!(
                "{}",
                crate::i18n::msg_params("err.open.windows_failed", serde_json::json!({ "code": code }))
            ),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_known_links_and_refuses_programs_and_odd_schemes() {
        assert!(check_target("https://tailscale.com/download?a=1&b=2").is_ok());
        assert!(check_target("steam://rungameid/570").is_ok());
        assert!(check_target("steam://install/570").is_ok());
        assert!(check_target("steam://install/0").is_err(), "zero app id is invalid");
        assert!(check_target("steam://install/abc").is_err());
        assert!(check_target("steam://install/570 -evil").is_err());
        assert!(check_target("steam://install/").is_err());
        assert!(check_target("steam://run/570//-console +exec evil").is_err(), "no launch options through steam://");
        assert!(check_target("steam://rungameid/570 -x").is_err());
        assert!(check_target("javascript:alert(1)").is_err());
        assert!(check_target("file:///C:/Windows/System32/calc.exe").is_err());
        assert!(check_target("search-ms:query=x").is_err());
        assert!(check_target(r"\203.0.113.5\s\x.mp4").is_err(), "network shares are refused before any lookup");
        assert!(check_target("//203.0.113.5/s/x.mp4").is_err());
        assert!(check_target("relative/path.mp4").is_err());
        assert!(check_target("").is_err());
        assert!(check_target(r"C:\Windows\System32\calc.exe.").is_err(), "trailing dot");
        let exe = std::env::current_exe().unwrap();
        assert!(check_target(exe.to_str().unwrap()).is_err(), "programs are refused");
        let dir = std::env::temp_dir();
        assert!(check_target(dir.to_str().unwrap()).is_ok(), "folders open in Explorer");
        let py = dir.join(format!("friendo_open_{}.py", std::process::id()));
        std::fs::write(&py, b"print(1)").unwrap();
        assert!(check_target(py.to_str().unwrap()).is_err(), "scripts are not on the media allowlist");
        let mp4 = py.with_extension("mp4");
        std::fs::write(&mp4, b"x").unwrap();
        assert!(check_target(mp4.to_str().unwrap()).is_ok());
        let _ = std::fs::remove_file(py);
        let _ = std::fs::remove_file(mp4);
    }
}
