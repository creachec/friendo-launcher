//! A small always-on-top window for notifications over a running game.
//!
//! The in-game overlay is a full-screen window that takes focus, so notifications
//! only showed when the user opened the HUD. This window is shown without taking
//! focus (`SW_SHOWNOACTIVATE`) and lets clicks pass through to the game.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "toast";
const WIDTH: f64 = 460.0;
const HEIGHT: f64 = 170.0;
const MARGIN: f64 = 24.0;

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    if app.get_webview_window(LABEL).is_some() {
        return Ok(());
    }
    let win = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html?window=toast".into()))
        .title("Friendo Notificações")
        .inner_size(WIDTH, HEIGHT)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        .visible(false)
        .build()?;
    let _ = win.set_ignore_cursor_events(true);
    Ok(())
}

/// Whether a notification should go to the toast window: only when neither the
/// launcher nor the HUD is in front (they show their own notifications).
pub fn should_show(main_focused: bool, overlay_visible: bool) -> bool {
    !main_focused && !overlay_visible
}

pub fn show(app: &AppHandle) -> bool {
    let Some(win) = app.get_webview_window(LABEL) else {
        return false;
    };
    let main_focused = app
        .get_webview_window("main")
        .and_then(|m| m.is_focused().ok())
        .unwrap_or(false);
    let overlay_visible = app
        .get_webview_window("overlay")
        .and_then(|o| o.is_visible().ok())
        .unwrap_or(false);
    if !should_show(main_focused, overlay_visible) {
        return false;
    }
    // Top-right corner of the screen the launcher is on.
    let monitor = app
        .get_webview_window("main")
        .and_then(|m| m.current_monitor().ok().flatten())
        .or_else(|| win.primary_monitor().ok().flatten());
    if let Some(m) = monitor {
        let scale = m.scale_factor();
        let x = m.position().x + m.size().width as i32 - ((WIDTH + MARGIN) * scale) as i32;
        let y = m.position().y + (MARGIN * scale) as i32;
        let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
    }
    show_no_activate(&win);
    true
}

/// A short message from the launcher itself (Guide combos: capture saved, mouse mode...).
/// Shown by the toast window over a game, and by the launcher or the HUD when in front.
/// It is not a notification: it does not go to the Notifications list.
pub fn quick_toast(app: &AppHandle, title: &str, body: &str) {
    use tauri::Emitter;
    let id = format!("quick-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    let _ = app.emit(
        "quick-toast",
        serde_json::json!({
            "id": id,
            "kind": "system",
            "title": title,
            "body": body,
            "sourceApp": "Friendo Launcher",
            "read": false,
            "timestamp": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
        }),
    );
}

pub fn hide(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.hide();
    }
}

#[cfg(windows)]
fn show_no_activate(win: &tauri::WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
        SW_SHOWNOACTIVATE,
    };
    let Ok(raw) = win.hwnd() else {
        let _ = win.show();
        return;
    };
    let hwnd = HWND(raw.0 as _);
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

#[cfg(not(windows))]
fn show_no_activate(win: &tauri::WebviewWindow) {
    let _ = win.show();
}

#[cfg(test)]
mod tests {
    use super::should_show;

    #[test]
    fn toasts_show_only_over_the_game() {
        assert!(should_show(false, false), "game in front: show the toast");
        assert!(!should_show(true, false), "the launcher shows its own notifications");
        assert!(!should_show(false, true), "the HUD shows its own notifications");
    }
}
