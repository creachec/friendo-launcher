//! A small always-on-top window for notifications over a running game.
//!
//! The in-game overlay is a full-screen window that takes focus, so notifications
//! only showed when the user opened the HUD. This window is shown without taking
//! focus (`SW_SHOWNOACTIVATE`) and lets clicks pass through to the game.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "toast";
const WIDTH: f64 = 460.0;
const HEIGHT: f64 = 170.0;
const MARGIN: f64 = 24.0;
const CAPTURE_DEDUP_WINDOW: Duration = Duration::from_millis(4500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureToastKind {
    Photo,
    Clip,
}

impl CaptureToastKind {
    pub fn toast_id(self) -> &'static str {
        match self {
            Self::Photo => "capture-toast:photo",
            Self::Clip => "capture-toast:clip",
        }
    }
}

struct LastCaptureEvent {
    at: Instant,
    key: Option<String>,
    is_error: bool,
}

/// Ensures at most ONE screenshot notification and ONE video/clip notification
/// are shown per capture event, preventing overlapping toasts between the
/// Guide chord handler, the HUD, and the background NVIDIA clip watcher.
///
/// Distinct saved captures (different `event_key`) and successes following an
/// error are allowed through so they replace the single category toast in place
/// rather than getting silently dropped.
#[derive(Default)]
pub struct CaptureToastGate {
    last_photo: Option<LastCaptureEvent>,
    last_clip: Option<LastCaptureEvent>,
    replay_in_flight: bool,
}

impl CaptureToastGate {
    pub fn set_replay_in_flight(&mut self, active: bool) {
        self.replay_in_flight = active;
    }

    pub fn replay_in_flight(&self) -> bool {
        self.replay_in_flight
    }

    /// Resolves which toast visual ID a late background save error for `event_key`
    /// should use: replaces `kind.toast_id()` in place only when `event_key` still
    /// owns the slot (or the slot is empty/expired); otherwise returns a distinct
    /// error ID so a stale failure for shot A never blames a newer shot B.
    pub fn resolve_save_error_toast_id(
        &mut self,
        kind: CaptureToastKind,
        event_key: &str,
        now: Instant,
    ) -> Option<String> {
        let slot = match kind {
            CaptureToastKind::Photo => &mut self.last_photo,
            CaptureToastKind::Clip => &mut self.last_clip,
        };
        if let Some(prev) = slot.as_ref() {
            let within_window = now.saturating_duration_since(prev.at) < CAPTURE_DEDUP_WINDOW;
            if within_window {
                let same_event = prev.key.as_deref() == Some(event_key);
                if same_event {
                    if prev.is_error {
                        return None;
                    }
                    *slot = Some(LastCaptureEvent {
                        at: now,
                        key: Some(event_key.to_string()),
                        is_error: true,
                    });
                    return Some(kind.toast_id().to_string());
                }
                // A newer capture already replaced this slot: show shot A's error
                // separately instead of overwriting shot B's success toast.
                return Some(format!("{}:err:{event_key}", kind.toast_id()));
            }
        }
        *slot = Some(LastCaptureEvent {
            at: now,
            key: Some(event_key.to_string()),
            is_error: true,
        });
        Some(kind.toast_id().to_string())
    }

    pub fn claim(
        &mut self,
        kind: CaptureToastKind,
        event_key: Option<&str>,
        is_error: bool,
        now: Instant,
    ) -> bool {
        let slot = match kind {
            CaptureToastKind::Photo => &mut self.last_photo,
            CaptureToastKind::Clip => &mut self.last_clip,
        };
        if let Some(prev) = slot.as_ref() {
            let within_window = now.saturating_duration_since(prev.at) < CAPTURE_DEDUP_WINDOW;
            if within_window {
                // A success always supersedes an earlier error, and a real background
                // save error always supersedes an earlier optimistic success toast.
                if prev.is_error != is_error {
                    *slot = Some(LastCaptureEvent {
                        at: now,
                        key: event_key.map(str::to_string),
                        is_error,
                    });
                    return true;
                }
                // Distinct saved capture items replace the single toast in place.
                let same_event = match (prev.key.as_deref(), event_key) {
                    (Some(a), Some(b)) => a == b,
                    (None, None) => true,
                    _ => false,
                };
                if same_event {
                    return false;
                }
            }
        }
        *slot = Some(LastCaptureEvent {
            at: now,
            key: event_key.map(str::to_string),
            is_error,
        });
        true
    }
}

fn capture_gate() -> &'static Mutex<CaptureToastGate> {
    static GATE: OnceLock<Mutex<CaptureToastGate>> = OnceLock::new();
    GATE.get_or_init(|| Mutex::new(CaptureToastGate::default()))
}

/// Marks whether a Guide/HUD replay save is currently being orchestrated so the
/// background `clip_watcher` stays silent for that clip.
pub fn set_replay_in_flight(active: bool) {
    if let Ok(mut g) = capture_gate().lock() {
        g.set_replay_in_flight(active);
    }
}

pub fn is_replay_in_flight() -> bool {
    capture_gate()
        .lock()
        .map(|g| g.replay_in_flight())
        .unwrap_or(false)
}

/// Claims the single notification slot for a screenshot or clip event.
pub fn claim_capture_toast(kind: CaptureToastKind, event_key: Option<&str>, is_error: bool) -> bool {
    capture_gate()
        .lock()
        .map(|mut g| g.claim(kind, event_key, is_error, Instant::now()))
        .unwrap_or(true)
}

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
    let id = format!(
        "quick-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    quick_toast_with_id(app, &id, title, body);
}

/// Like `quick_toast`, but uses a stable `id` so repeated events of the same category
/// (e.g. `capture-toast:photo`, `capture-toast:clip`) update in place instead of stacking.
pub fn quick_toast_with_id(app: &AppHandle, id: &str, title: &str, body: &str) {
    quick_toast_with_id_and_error(app, id, false, title, body);
}

/// Emits a quick toast and immediately wakes/shows the transparent toast window
/// from Rust (when neither the launcher nor the HUD is in front) so a hidden
/// WebView2 never stalls the notification waiting for an extra JS->Rust roundtrip.
pub fn quick_toast_with_id_and_error(
    app: &AppHandle,
    id: &str,
    is_error: bool,
    title: &str,
    body: &str,
) {
    use tauri::Emitter;
    let _ = app.emit(
        "quick-toast",
        serde_json::json!({
            "id": id,
            "kind": "system",
            "isError": is_error,
            "title": title,
            "body": body,
            "sourceApp": "Friendo Launcher",
            "read": false,
            "timestamp": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
        }),
    );
    let _ = show(app);
}

/// Emits at most ONE capture notification per capture event (identified by `event_key`),
/// always using the stable per-kind toast ID so at most one photo toast and one clip toast
/// can exist on screen at any moment.
pub fn emit_capture_toast(
    app: &AppHandle,
    kind: CaptureToastKind,
    event_key: Option<&str>,
    is_error: bool,
    title: &str,
    body: &str,
) -> bool {
    if !claim_capture_toast(kind, event_key, is_error) {
        return false;
    }
    quick_toast_with_id_and_error(app, kind.toast_id(), is_error, title, body);
    true
}

/// Emits a late background save failure for `event_key`. Replaces the capture
/// toast in place when `event_key` is still the active capture, or uses a
/// dedicated error ID so it never falsely overwrites a newer capture's toast.
pub fn emit_capture_save_error(
    app: &AppHandle,
    kind: CaptureToastKind,
    event_key: &str,
    title: &str,
    body: &str,
) -> bool {
    let toast_id = capture_gate()
        .lock()
        .ok()
        .and_then(|mut g| g.resolve_save_error_toast_id(kind, event_key, Instant::now()));
    let Some(id) = toast_id else {
        return false;
    };
    quick_toast_with_id_and_error(app, &id, true, title, body);
    true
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
    use super::{should_show, CaptureToastGate, CaptureToastKind, CAPTURE_DEDUP_WINDOW};
    use std::time::{Duration, Instant};

    #[test]
    fn toasts_show_only_over_the_game() {
        assert!(should_show(false, false), "game in front: show the toast");
        assert!(!should_show(true, false), "the launcher shows its own notifications");
        assert!(!should_show(false, true), "the HUD shows its own notifications");
    }

    #[test]
    fn capture_gate_allows_one_photo_and_one_clip_and_suppresses_duplicates() {
        let mut gate = CaptureToastGate::default();
        let t0 = Instant::now();
        // Same saved capture from two sources is deduplicated.
        assert!(gate.claim(CaptureToastKind::Photo, Some("media_1"), false, t0));
        assert!(!gate.claim(CaptureToastKind::Photo, Some("media_1"), false, t0 + Duration::from_secs(1)));
        // Distinct saved photo replaces the single photo toast instead of being silently dropped.
        assert!(gate.claim(CaptureToastKind::Photo, Some("media_2"), false, t0 + Duration::from_secs(2)));
        // Same saved clip from two sources is deduplicated independently of photo.
        assert!(gate.claim(CaptureToastKind::Clip, Some("clip_1"), false, t0 + Duration::from_secs(1)));
        assert!(!gate.claim(CaptureToastKind::Clip, Some("clip_1"), false, t0 + Duration::from_secs(2)));
        // A success immediately supersedes an earlier error within the dedup window.
        assert!(gate.claim(CaptureToastKind::Photo, None, true, t0 + Duration::from_secs(3)));
        assert!(!gate.claim(CaptureToastKind::Photo, None, true, t0 + Duration::from_millis(3500)));
        assert!(gate.claim(CaptureToastKind::Photo, Some("media_3"), false, t0 + Duration::from_secs(4)));
        // After the dedup window expires, even the same key can notify again.
        assert!(gate.claim(
            CaptureToastKind::Clip,
            Some("clip_1"),
            false,
            t0 + Duration::from_secs(1) + CAPTURE_DEDUP_WINDOW + Duration::from_millis(10)
        ));
    }

    #[test]
    fn background_save_error_supersedes_optimistic_success_toast() {
        let mut gate = CaptureToastGate::default();
        let t0 = Instant::now();
        assert!(gate.claim(CaptureToastKind::Photo, Some("shot-1"), false, t0));
        assert!(!gate.claim(
            CaptureToastKind::Photo,
            Some("shot-1"),
            false,
            t0 + Duration::from_millis(100)
        ));
        assert!(gate.claim(
            CaptureToastKind::Photo,
            Some("shot-1"),
            true,
            t0 + Duration::from_millis(350)
        ));
        assert!(!gate.claim(
            CaptureToastKind::Photo,
            Some("shot-1"),
            true,
            t0 + Duration::from_millis(450)
        ));
    }

    #[test]
    fn stale_save_error_does_not_overwrite_newer_capture_toast() {
        let mut gate = CaptureToastGate::default();
        let t0 = Instant::now();
        assert!(gate.claim(CaptureToastKind::Photo, Some("shot-a"), false, t0));
        assert!(gate.claim(
            CaptureToastKind::Photo,
            Some("shot-b"),
            false,
            t0 + Duration::from_millis(300)
        ));
        // Late failure for shot-a must NOT overwrite shot-b's toast ID.
        let id = gate
            .resolve_save_error_toast_id(
                CaptureToastKind::Photo,
                "shot-a",
                t0 + Duration::from_millis(500),
            )
            .expect("stale error should still be surfaced");
        assert_ne!(id, CaptureToastKind::Photo.toast_id());
        assert!(id.contains("shot-a"));

        // Failure for the active shot-b replaces the photo toast in place.
        let id_b = gate
            .resolve_save_error_toast_id(
                CaptureToastKind::Photo,
                "shot-b",
                t0 + Duration::from_millis(600),
            )
            .expect("active shot error should replace in place");
        assert_eq!(id_b, CaptureToastKind::Photo.toast_id());
    }
}
