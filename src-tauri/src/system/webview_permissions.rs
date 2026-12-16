//! The microphone for Friendo Voice rooms, without WebView2's permission bubble.
//!
//! WebView2 asks "tauri.localhost quer usar seus microfones" in a small bubble
//! that only a mouse can answer: on a TV with a controller, joining a voice room
//! got stuck there. The launcher's own pages get the microphone directly; any
//! other page (an embedded trailer, for instance) is refused.

/// Is `uri` one of the launcher's own pages (release or `pnpm tauri dev`)?
pub fn is_launcher_page(uri: &str) -> bool {
    const OWN: [&str; 4] = [
        "http://tauri.localhost",
        "https://tauri.localhost",
        "tauri://localhost",
        "http://localhost:1420",
    ];
    OWN.iter().any(|origin| {
        uri == *origin || uri.strip_prefix(origin).is_some_and(|rest| rest.starts_with('/') || rest.starts_with('?'))
    })
}

/// Answers microphone requests on this window's WebView (Windows only).
#[cfg(windows)]
pub fn install(window: &tauri::WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PERMISSION_KIND, COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
        COREWEBVIEW2_PERMISSION_STATE_ALLOW, COREWEBVIEW2_PERMISSION_STATE_DENY,
    };
    use webview2_com::{take_pwstr, PermissionRequestedEventHandler};
    use windows_core::PWSTR;

    let _ = window.with_webview(|webview| unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        let handler = PermissionRequestedEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
            args.PermissionKind(&mut kind)?;
            if kind != COREWEBVIEW2_PERMISSION_KIND_MICROPHONE {
                return Ok(()); // everything else keeps WebView2's default
            }
            let mut uri = PWSTR::null();
            args.Uri(&mut uri)?;
            let state = if is_launcher_page(&take_pwstr(uri)) {
                COREWEBVIEW2_PERMISSION_STATE_ALLOW
            } else {
                COREWEBVIEW2_PERMISSION_STATE_DENY
            };
            args.SetState(state)?;
            Ok(())
        }));
        let mut token = 0i64;
        let _ = core.add_PermissionRequested(&handler, &mut token);
    });
}

#[cfg(not(windows))]
pub fn install(_window: &tauri::WebviewWindow) {}

/// Moves Win32 keyboard and DOM focus directly into the WebView2 document so
/// controller/keyboard input works immediately on startup and tray restore
/// without requiring an initial mouse click inside the app.
#[cfg(windows)]
pub fn focus_webview(window: &tauri::WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC;

    let _ = window.with_webview(|webview| unsafe {
        let _ = webview
            .controller()
            .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
    });
}

#[cfg(not(windows))]
pub fn focus_webview(_window: &tauri::WebviewWindow) {}

#[cfg(test)]
mod tests {
    use super::is_launcher_page;

    #[test]
    fn only_the_launcher_pages_get_the_microphone() {
        assert!(is_launcher_page("http://tauri.localhost/"));
        assert!(is_launcher_page("http://tauri.localhost/?window=overlay"));
        assert!(is_launcher_page("http://localhost:1420/"));
        assert!(!is_launcher_page("https://www.youtube-nocookie.com/embed/abc"));
        assert!(!is_launcher_page("http://tauri.localhost.evil.com/"));
        assert!(!is_launcher_page("http://localhost:14200/"));
    }
}
