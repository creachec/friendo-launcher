//! While the HUD is over a game, the controller belongs to the HUD only.
//!
//! - Every game: the HUD takes the foreground for real (Windows' foreground
//!   lock refused the plain `set_focus`, so the game kept focus and kept
//!   reading the controller). Most engines (SDL, Unity, Unreal, Windows.Gaming.Input)
//!   ignore the controller when they lose focus. Closing the HUD hands the
//!   foreground back to the game.
//! - Emulators and explicitly selected offline games can poll input even
//!   in the background. Pause only the process owning the game window.

use crate::models::GameProviderId;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static LAST_HIDDEN_AT: Mutex<Option<Instant>> = Mutex::new(None);
static STATE_GENERATION: AtomicU64 = AtomicU64::new(0);

fn mark_hidden_now() {
    STATE_GENERATION.fetch_add(1, Ordering::AcqRel);
    if let Ok(mut g) = LAST_HIDDEN_AT.lock() {
        *g = Some(Instant::now());
    }
}

/// Monotonic generation bumped on every HUD open or hide transition, so a
/// HUD-triggered screenshot can detect if the HUD reopened mid-capture.
pub fn state_generation() -> u64 {
    STATE_GENERATION.load(Ordering::Acquire)
}

/// Time elapsed since the HUD was last hidden (used to wait a few DWM frames
/// in Rust before grabbing a screenshot without relying on a throttled JS timer).
pub fn elapsed_since_hidden() -> Option<Duration> {
    LAST_HIDDEN_AT
        .lock()
        .ok()
        .and_then(|g| g.map(|t| t.elapsed()))
}

#[derive(Debug, Default)]
struct Held {
    /// Window that had the foreground when the HUD opened (the game).
    previous_foreground: isize,
    ticket: u64,
    /// Game process paused by this opening of the HUD.
    suspended: Vec<u32>,
    /// Their audio was muted by the HUD (restored on resume).
    muted: bool,
    /// The HUD is closing: the game must not be paused any more.
    closing: bool,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);

static NEXT: AtomicU64 = AtomicU64::new(1);

pub fn pause_enabled(provider: &GameProviderId, game_id: &str, selected: &[String]) -> bool {
    match provider {
        GameProviderId::Emulator => true,
        GameProviderId::WindowsApp => false,
        _ => selected.iter().any(|id| id == game_id),
    }
}

fn pause_target(enabled: bool, pids: &[u32], owner: u32) -> Option<u32> {
    (enabled && owner != 0 && owner != std::process::id() && pids.contains(&owner)).then_some(owner)
}

// Register synchronously before doing potentially slow process discovery.
// Rapid close/reopen invalidates both the worker and its queued UI callback.
pub fn begin_open() -> u64 {
    STATE_GENERATION.fetch_add(1, Ordering::AcqRel);
    let mut guard = HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(old) = guard.as_mut() {
        resume(old);
    }
    let ticket = NEXT.fetch_add(1, Ordering::Relaxed);
    *guard = Some(Held {
        ticket,
        ..Held::default()
    });
    ticket
}

pub fn is_open() -> bool {
    HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_some()
}

pub fn current_ticket() -> Option<u64> {
    HELD.lock()
        .unwrap()
        .as_ref()
        .filter(|h| !h.closing)
        .map(|h| h.ticket)
}

pub fn hud_shown(app: &tauri::AppHandle, ticket: u64, game_pids: Vec<u32>, enabled: bool) {
    if current_ticket() != Some(ticket) {
        return;
    }
    let Some(hwnd) = overlay_hwnd(app) else {
        return;
    };
    let game = crate::session::main_window_of(&game_pids).unwrap_or(0);
    let previous = window_to_give_back(
        win::foreground(),
        win::window_pid,
        std::process::id(),
        || game,
    );
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        {
            let mut guard = HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(held) = guard.as_mut().filter(|h| h.ticket == ticket && !h.closing) else {
                return;
            };
            held.previous_foreground = previous;
        }
        // Windows synchronously deactivates the game. Never suspend before focus moves.
        win::set_foreground(hwnd);
        let focused = win::foreground() == hwnd;
        let target = pause_target(enabled && focused, &game_pids, win::window_pid(game));
        let paused = target.is_some_and(|pid| pause_game(ticket, &[pid]));
        crate::system::diag::log(format!(
            "hud_shown: focused={focused} enabled={enabled} paused={paused}"
        ));
        if current_ticket() == Some(ticket) {
            use tauri::Emitter;
            let _ = handle.emit_to("overlay", "hud-pause-status", (enabled, paused));
        }
    });
}

/// The window that gets the foreground back when the HUD closes: the one in front
/// when it opened, unless that is one of the launcher's own windows (the HUD).
pub fn window_to_give_back(
    foreground: isize,
    pid_of: impl Fn(isize) -> u32,
    own_pid: u32,
    game_window: impl FnOnce() -> isize,
) -> isize {
    if foreground != 0 && pid_of(foreground) != own_pid {
        foreground
    } else {
        game_window()
    }
}

fn pause_game(ticket: u64, pids: &[u32]) -> bool {
    let mut guard = HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(held) = guard.as_mut() else {
        return false;
    };
    if held.closing || held.ticket != ticket || !held.suspended.is_empty() {
        return false;
    }
    for pid in pids {
        if win::suspend(*pid) {
            held.suspended.push(*pid);
        }
    }
    if held.suspended.is_empty() {
        return false;
    }
    remember_paused(&held.suspended);
    use crate::system::volume;
    held.muted = volume::get_app_volume(&held.suspended)
        .ok()
        .flatten()
        .is_some_and(|v| !v.muted)
        && volume::set_app_muted(&held.suspended, true)
            .ok()
            .flatten()
            .is_some();
    true
}

/// Call BEFORE hiding the HUD window. Hiding it activates the window under it, the
/// game's: Windows sends that window messages and waits, and a paused game never
/// answers, so hiding first froze the launcher (Guide pressed to close the HUD).
pub fn before_hide() {
    mark_hidden_now();
    let mut guard = HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(held) = guard.as_mut() else { return };
    crate::system::diag::log(format!("before_hide: resume {:?}", held.suspended));
    held.closing = true;
    resume(held);
}

fn resume(held: &mut Held) {
    for pid in &held.suspended {
        win::resume(*pid);
    }
    if held.muted {
        let _ = crate::system::volume::set_app_muted(&held.suspended, false);
    }
    if !held.suspended.is_empty() {
        remember_paused(&[]);
    }
    held.suspended.clear();
    held.muted = false;
}

/// The HUD closed: resume the game and give it the foreground back.
pub fn hud_hidden(app: &tauri::AppHandle) {
    mark_hidden_now();
    let prev = release();
    crate::system::diag::log(format!("hud_hidden: give the front back to {prev:#x}"));
    if prev != 0 {
        let _ = app.run_on_main_thread(move || {
            if !is_open() {
                win::set_foreground(prev);
            }
        });
    }
}

/// Resumes and unmutes whatever the HUD paused (HUD closed, game ended, launcher exiting).
/// Returns the window to give the foreground back to.
pub fn release() -> isize {
    let Some(mut held) = HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() else {
        return 0;
    };
    resume(&mut held);
    held.previous_foreground
}

/// The paused game's PIDs are written down so a launcher that crashed or was
/// killed with the HUD open resumes them on its next start (`recover`).
fn paused_file() -> std::path::PathBuf {
    std::env::temp_dir().join("friendo-launcher-hud-paused.txt")
}

fn remember_paused(pids: &[u32]) {
    let path = paused_file();
    if pids.is_empty() {
        let _ = std::fs::remove_file(path);
    } else {
        let text: Vec<String> = pids.iter().map(|p| p.to_string()).collect();
        let _ = std::fs::write(path, text.join("\n"));
    }
}

/// PIDs listed in the paused-games file.
pub fn parse_paused(text: &str) -> Vec<u32> {
    text.lines().filter_map(|l| l.trim().parse().ok()).collect()
}

/// Launcher start: resumes games a previous run left paused.
pub fn recover() {
    let path = paused_file();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    for pid in parse_paused(&text) {
        // Resuming a process that is not paused does nothing.
        win::resume(pid);
    }
    let _ = crate::system::volume::set_app_muted(&parse_paused(&text), false);
    let _ = std::fs::remove_file(path);
}

fn overlay_hwnd(app: &tauri::AppHandle) -> Option<isize> {
    use tauri::Manager;
    let ov = app.get_webview_window("overlay")?;
    ov.hwnd().ok().map(|raw| raw.0 as isize)
}

/// The window in the foreground now.
pub fn foreground_window() -> isize {
    win::foreground()
}

/// PID of the process that owns `hwnd` (0 if none).
pub fn window_pid(hwnd: isize) -> u32 {
    win::window_pid(hwnd)
}

/// Brings `hwnd` to the front past Windows' foreground lock. Call on the UI thread.
pub fn bring_to_front(hwnd: isize) {
    win::set_foreground(hwnd);
}

/// True when `hwnd` itself or any descendant HWND (such as WebView2's child host)
/// currently owns Windows foreground focus.
pub fn is_window_or_descendant_foreground(hwnd: isize) -> bool {
    win::is_window_or_descendant_foreground(hwnd)
}

#[cfg(windows)]
mod win {
    use windows::core::{s, w};
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::System::Threading::{
        AttachThreadInput, GetCurrentThreadId, OpenProcess, PROCESS_SUSPEND_RESUME,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetAncestor, GetForegroundWindow, GetWindowThreadProcessId, IsWindow,
        IsWindowVisible, SetForegroundWindow, GA_ROOT,
    };

    pub fn foreground() -> isize {
        unsafe { GetForegroundWindow().0 as isize }
    }

    pub fn window_pid(hwnd: isize) -> u32 {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(HWND(hwnd as _), Some(&mut pid)) };
        pid
    }

    pub fn is_window_or_descendant_foreground(hwnd: isize) -> bool {
        if hwnd == 0 {
            return false;
        }
        let target = HWND(hwnd as _);
        unsafe {
            let fg = GetForegroundWindow();
            if fg.0.is_null() {
                return false;
            }
            fg == target || GetAncestor(fg, GA_ROOT) == target
        }
    }

    /// Brings `hwnd` to the foreground even when another process has it, by
    /// attaching to the input of the thread that owns the foreground.
    pub fn set_foreground(hwnd: isize) {
        let target = HWND(hwnd as _);
        unsafe {
            // Never shows a window: a hidden one (the HUD after closing) stays hidden.
            if !IsWindow(target).as_bool() || !IsWindowVisible(target).as_bool() {
                return;
            }
            let fg = GetForegroundWindow();
            if fg == target {
                return;
            }
            let fg_tid = GetWindowThreadProcessId(fg, None);
            let me = GetCurrentThreadId();
            let attached =
                fg_tid != 0 && fg_tid != me && AttachThreadInput(me, fg_tid, true).as_bool();
            crate::system::diag::log(format!(
                "set_foreground {hwnd:#x}: fg={:#x} attached={attached}",
                fg.0 as isize
            ));
            let _ = BringWindowToTop(target);
            let ok = SetForegroundWindow(target).as_bool();
            crate::system::diag::log(format!("set_foreground: SetForegroundWindow={ok}"));
            let _ = SetFocus(target);
            if attached {
                let _ = AttachThreadInput(me, fg_tid, false);
            }
            crate::system::diag::log("set_foreground: done");
        }
    }

    type NtProc = unsafe extern "system" fn(HANDLE) -> i32;

    fn nt(name: windows::core::PCSTR) -> Option<NtProc> {
        unsafe {
            let ntdll = GetModuleHandleW(w!("ntdll.dll")).ok()?;
            GetProcAddress(ntdll, name).map(|f| std::mem::transmute::<_, NtProc>(f))
        }
    }

    fn with_process(pid: u32, f: Option<NtProc>) -> bool {
        let Some(f) = f else { return false };
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_SUSPEND_RESUME, false, pid) else {
                return false;
            };
            let ok = f(h) >= 0;
            let _ = CloseHandle(h);
            ok
        }
    }

    pub fn suspend(pid: u32) -> bool {
        with_process(pid, nt(s!("NtSuspendProcess")))
    }

    pub fn resume(pid: u32) -> bool {
        with_process(pid, nt(s!("NtResumeProcess")))
    }
}

#[cfg(not(windows))]
mod win {
    pub fn foreground() -> isize {
        0
    }
    pub fn window_pid(_: isize) -> u32 {
        0
    }
    pub fn set_foreground(_: isize) {}
    pub fn is_window_or_descendant_foreground(_: isize) -> bool {
        false
    }
    pub fn suspend(_: u32) -> bool {
        false
    }
    pub fn resume(_: u32) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_emulators_and_selected_offline_games_are_paused() {
        let ids = vec!["offline".to_string()];
        assert!(pause_enabled(&GameProviderId::Emulator, "emu", &[]));
        assert!(pause_enabled(&GameProviderId::Manual, "offline", &ids));
        assert!(!pause_enabled(&GameProviderId::Manual, "other", &ids));
        assert!(!pause_enabled(&GameProviderId::Steam, "online", &ids));
        assert!(!pause_enabled(&GameProviderId::WindowsApp, "offline", &ids));
    }

    #[test]
    fn only_the_game_window_owner_can_be_paused() {
        assert_eq!(pause_target(true, &[10, 11], 11), Some(11));
        assert_eq!(pause_target(false, &[10, 11], 11), None);
        assert_eq!(pause_target(true, &[10, 11], 12), None);
        assert_eq!(pause_target(true, &[0], 0), None);
        assert_eq!(pause_target(true, &[], 12), None);
        let own = std::process::id();
        assert_eq!(pause_target(true, &[own], own), None);
    }

    #[test]
    fn the_foreground_goes_back_to_the_game_never_to_the_hud() {
        let own = 10;
        let pid_of = |h: isize| if h == 0x100 { own } else { 77 };
        // The HUD (ours) was already in front: back to the game's window.
        assert_eq!(window_to_give_back(0x100, pid_of, own, || 0x200), 0x200);
        // The game was in front: back to it.
        assert_eq!(window_to_give_back(0x300, pid_of, own, || 0x200), 0x300);
        assert_eq!(window_to_give_back(0, pid_of, own, || 0x200), 0x200);
    }

    #[test]
    fn paused_games_file_lists_pids() {
        assert_eq!(parse_paused("1234\n 88 \nlixo\n"), vec![1234, 88]);
        assert!(parse_paused("").is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn a_closing_hud_resumes_first_and_never_pauses_again() {
        use std::os::windows::process::CommandExt;
        use std::time::{Duration, Instant};
        // A test child consuming input, not the user's game. A pending line
        // must stay unread during the HUD and be processed on resume.
        use std::io::Write;
        use std::process::Stdio;
        let mut child = std::process::Command::new("cmd")
            .args(["/D", "/Q", "/C", "set /p choice= & exit /b 17"])
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .spawn()
            .expect("start test process");
        let pid = child.id();
        let stale = begin_open();
        before_hide();
        let ticket = begin_open();
        assert!(!pause_game(stale, &[pid]));
        assert!(pause_game(ticket, &[pid]));
        assert!(!pause_game(ticket, &[pid]));
        assert_eq!(HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().unwrap().suspended, vec![pid]);
        child.stdin.take().unwrap().write_all(b"test\r\n").unwrap();
        std::thread::sleep(Duration::from_millis(150));
        assert!(child.try_wait().unwrap().is_none());
        // Guide pressed to close: the game runs again before the HUD hides.
        before_hide();
        assert!(HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().unwrap().suspended.is_empty());
        // The UI thread's pause arriving late does nothing.
        assert!(!pause_game(ticket, &[pid]));
        assert!(HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().unwrap().suspended.is_empty());
        release();
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() && start.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(15));
        }
        let _ = child.kill();
        assert_eq!(child.wait().unwrap().code(), Some(17));
    }

    #[cfg(windows)]
    #[test]
    fn a_paused_process_resumes() {
        // A child process the test owns: paused and resumed through the HUD path.
        let mut child = std::process::Command::new("cmd")
            .args(["/C", "ping -n 30 127.0.0.1 >NUL"])
            .spawn()
            .expect("start test process");
        let pid = child.id();
        assert!(win::suspend(pid), "suspend");
        assert!(win::resume(pid), "resume");
        let _ = child.kill();
        let _ = child.wait();
    }
}
