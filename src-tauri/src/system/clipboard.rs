//! Native Windows clipboard text reader (`CF_UNICODETEXT`), avoiding WebView2
//! browser clipboard permission popups inside the virtual keyboard screen.

const MAX_PASTE_CHARS: usize = 4096;

/// Sanitizes pasted text for single-line launcher inputs (removes CR/LF & control chars).
pub fn sanitize_clipboard_text(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .take(MAX_PASTE_CHARS)
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(windows)]
pub fn read_text() -> Option<String> {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};

    const CF_UNICODETEXT: u32 = 13;

    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return None;
        }
        let result = (|| -> Option<String> {
            let handle: HANDLE = GetClipboardData(CF_UNICODETEXT).ok()?;
            if handle.is_invalid() || handle.0.is_null() {
                return None;
            }
            let hglobal = HGLOBAL(handle.0);
            let ptr = GlobalLock(hglobal) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while len < MAX_PASTE_CHARS * 2 && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(hglobal);
            let cleaned = sanitize_clipboard_text(&text);
            if cleaned.is_empty() {
                None
            } else {
                Some(cleaned)
            }
        })();
        let _ = CloseClipboard();
        result
    }
}

#[cfg(not(windows))]
pub fn read_text() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_newlines_and_control_chars_from_pasted_keys() {
        assert_eq!(sanitize_clipboard_text("  abc123\r\n\tdef  "), "abc123def");
        assert_eq!(sanitize_clipboard_text("hello world\n"), "hello world");
    }
}
