use serde_json::Value;
use tauri::menu::{Menu, MenuItem};
use tauri::AppHandle;

pub const LOCALE_PT_BR: &str = "pt-BR";
pub const LOCALE_EN: &str = "en";
pub const MAIN_TRAY_ID: &str = "main-tray";

/// Reads the current Windows user locale name (e.g. `"pt-BR"`, `"en-US"`, `"es-ES"`).
#[cfg(windows)]
pub fn detect_os_locale() -> String {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultLocaleName(lp_locale_name: *mut u16, cch_locale_name: i32) -> i32;
    }

    let mut buf = [0u16; 85];
    // SAFETY: `buf` is a valid writable UTF-16 buffer of length `buf.len() as i32`.
    let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if len > 1 {
        let slice = &buf[..(len as usize - 1)];
        let name = String::from_utf16_lossy(slice).trim().to_string();
        if !name.is_empty() {
            return name;
        }
    }
    LOCALE_PT_BR.to_string()
}

#[cfg(not(windows))]
pub fn detect_os_locale() -> String {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("C") || trimmed.eq_ignore_ascii_case("POSIX") {
                continue;
            }
            let base = trimmed
                .split('.')
                .next()
                .unwrap_or(trimmed)
                .split('@')
                .next()
                .unwrap_or(trimmed)
                .replace('_', "-");
            if !base.is_empty() {
                return base;
            }
        }
    }
    LOCALE_EN.to_string()
}

/// Resolves `"auto" | "pt-BR" | "en"` against an OS locale string.
/// In `"auto"` mode, any Portuguese locale (`pt`, `pt-BR`, `pt-PT`, ...) resolves
/// to `"pt-BR"`, and everything else resolves to `"en"`.
pub fn resolve_locale_with_os(setting: &str, os_locale: &str) -> &'static str {
    match setting.trim() {
        "pt-BR" => LOCALE_PT_BR,
        "en" => LOCALE_EN,
        _ => {
            let norm = os_locale.trim().to_ascii_lowercase().replace('_', "-");
            if norm == "pt" || norm.starts_with("pt-") {
                LOCALE_PT_BR
            } else {
                LOCALE_EN
            }
        }
    }
}

/// Resolves `"auto" | "pt-BR" | "en"` using the current OS locale.
pub fn resolve_locale(setting: &str) -> &'static str {
    resolve_locale_with_os(setting, &detect_os_locale())
}

pub fn is_english(locale: &str) -> bool {
    locale == LOCALE_EN
}

/// Encodes a stable backend translation key for the frontend decoder (`src/i18n/errors.ts`).
pub fn msg(key: &str) -> String {
    format!("@@i18n:{key}")
}

/// Encodes a stable backend translation key with JSON interpolation parameters.
pub fn msg_params(key: &str, params: Value) -> String {
    format!("@@i18n:{key}|{params}")
}

/// Localized system tray labels `(show, overlay, quit)`.
pub fn tray_labels(locale: &str) -> (&'static str, &'static str, &'static str) {
    if is_english(locale) {
        ("Open Friendo Launcher", "In-game overlay", "Quit")
    } else {
        ("Abrir Friendo Launcher", "Menu sobre o jogo", "Sair")
    }
}

pub fn build_tray_menu(app: &AppHandle, locale: &str) -> tauri::Result<Menu<tauri::Wry>> {
    let (show_label, overlay_label, quit_label) = tray_labels(locale);
    let show_i = MenuItem::with_id(app, "show", show_label, true, None::<&str>)?;
    let overlay_i = MenuItem::with_id(app, "overlay", overlay_label, true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "quit", quit_label, true, None::<&str>)?;
    Menu::with_items(app, &[&show_i, &overlay_i, &quit_i])
}

pub fn update_tray_menu(app: &AppHandle, locale: &str) {
    if let Some(tray) = app.tray_by_id(MAIN_TRAY_ID) {
        if let Ok(menu) = build_tray_menu(app, locale) {
            let _ = tray.set_menu(Some(menu));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resolve_locale_auto_handles_portuguese_and_other_locales() {
        assert_eq!(resolve_locale_with_os("auto", "pt-BR"), "pt-BR");
        assert_eq!(resolve_locale_with_os("auto", "pt-PT"), "pt-BR");
        assert_eq!(resolve_locale_with_os("auto", "pt_BR"), "pt-BR");
        assert_eq!(resolve_locale_with_os("auto", "pt"), "pt-BR");
        assert_eq!(resolve_locale_with_os("auto", "en-US"), "en");
        assert_eq!(resolve_locale_with_os("auto", "en-GB"), "en");
        assert_eq!(resolve_locale_with_os("auto", "es-ES"), "en");
        assert_eq!(resolve_locale_with_os("auto", "ja-JP"), "en");
    }

    #[test]
    fn resolve_locale_explicit_overrides_os() {
        assert_eq!(resolve_locale_with_os("en", "pt-BR"), "en");
        assert_eq!(resolve_locale_with_os("pt-BR", "en-US"), "pt-BR");
    }

    #[test]
    fn tray_labels_switch_between_pt_and_en() {
        assert_eq!(
            tray_labels("pt-BR"),
            ("Abrir Friendo Launcher", "Menu sobre o jogo", "Sair")
        );
        assert_eq!(
            tray_labels("en"),
            ("Open Friendo Launcher", "In-game overlay", "Quit")
        );
    }

    #[test]
    fn encoded_messages_carry_key_and_params() {
        assert_eq!(msg("err.saves.invalid_backup"), "@@i18n:err.saves.invalid_backup");
        assert_eq!(
            msg_params("err.downloads.source_limit", json!({ "max": 25 })),
            r#"@@i18n:err.downloads.source_limit|{"max":25}"#
        );
    }
}
