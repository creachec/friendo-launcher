//! Single-instance guard using a Windows named mutex.
//!
//! Running two copies of Friendo Launcher at once doubles both the XInput Guide
//! chord handler and the NVIDIA clip watcher, creating duplicate captures and
//! duplicate notifications. If another copy is already running, we focus its
//! main window and exit early.

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const MUTEX_NAME: &str = "Local\\FriendoLauncherSingleInstance_v1";
const RESTART_RETRY_ATTEMPTS: usize = 5;
const RESTART_RETRY_DELAY: Duration = Duration::from_millis(100);

pub struct SingleInstanceGuard {
    #[cfg(windows)]
    handle: windows::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
unsafe impl Send for SingleInstanceGuard {}

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.handle);
            }
        }
    }
}

fn guard_slot() -> &'static Mutex<Option<SingleInstanceGuard>> {
    static SLOT: OnceLock<Mutex<Option<SingleInstanceGuard>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// Acquires and stores the application's single-instance lock for the lifetime of the process.
/// Briefly retries on contention so `app.restart()` / auto-updater `relaunch()` can hand off
/// cleanly while the previous process exits; if another live instance still holds the lock,
/// brings its main window to the foreground and returns `false`.
pub fn install() -> bool {
    install_with_suffix(None)
}

/// Same single-instance lock under a separate mutex suffix (used for debug-only isolated QA runs
/// so they keep single-instance protection without focusing or colliding with the owner's instance).
pub fn install_with_suffix(suffix: Option<&str>) -> bool {
    let mutex_name = match suffix {
        Some(s) if !s.is_empty() => format!("{MUTEX_NAME}_{s}"),
        _ => MUTEX_NAME.to_string(),
    };
    if let Some(guard) = acquire_with_retry(&mutex_name, RESTART_RETRY_ATTEMPTS, RESTART_RETRY_DELAY) {
        if let Ok(mut slot) = guard_slot().lock() {
            *slot = Some(guard);
        }
        true
    } else {
        if suffix.is_none() {
            focus_existing_window();
        }
        false
    }
}

/// Releases the held single-instance lock early (called before `app.restart()` and on exit).
pub fn release() {
    if let Ok(mut slot) = guard_slot().lock() {
        *slot = None;
    }
}

fn acquire_with_retry(name: &str, retries: usize, delay: Duration) -> Option<SingleInstanceGuard> {
    if let Some(g) = acquire_named(name) {
        return Some(g);
    }
    for _ in 0..retries {
        std::thread::sleep(delay);
        if let Some(g) = acquire_named(name) {
            return Some(g);
        }
    }
    None
}

#[cfg(windows)]
fn acquire_named(name: &str) -> Option<SingleInstanceGuard> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let handle = CreateMutexW(None, false, PCWSTR(wide.as_ptr())).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return None;
        }
        Some(SingleInstanceGuard { handle })
    }
}

#[cfg(not(windows))]
fn acquire_named(_name: &str) -> Option<SingleInstanceGuard> {
    Some(SingleInstanceGuard {})
}

#[cfg(windows)]
fn focus_existing_window() {
    use windows::core::PCWSTR;
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, FindWindowW, GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
        SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };

    let title: Vec<u16> = "Friendo Launcher".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
            if !hwnd.0.is_null() {
                // Only use SW_RESTORE when minimized; SW_SHOW preserves borderless fullscreen
                // when restoring a window that was hidden in the system tray.
                let cmd = if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW };
                let _ = ShowWindow(hwnd, cmd);
                let fg = GetForegroundWindow();
                let fg_tid = GetWindowThreadProcessId(fg, None);
                let me = GetCurrentThreadId();
                let attached =
                    fg_tid != 0 && fg_tid != me && AttachThreadInput(me, fg_tid, true).as_bool();
                let _ = BringWindowToTop(hwnd);
                let _ = SetForegroundWindow(hwnd);
                if attached {
                    let _ = AttachThreadInput(me, fg_tid, false);
                }
            }
        }
    }
}

#[cfg(not(windows))]
fn focus_existing_window() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_mutex_prevents_second_instance_until_dropped() {
        let name = format!("Local\\FriendoLauncherTest_{}", uuid::Uuid::new_v4());
        let first = acquire_named(&name);
        assert!(first.is_some(), "first instance acquires lock");
        #[cfg(windows)]
        assert!(acquire_named(&name).is_none(), "second instance is blocked while first holds lock");
        drop(first);
        assert!(acquire_named(&name).is_some(), "lock is released after drop");
    }
}
