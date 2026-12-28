use gilrs::{Axis, Button, Event, EventType, Gilrs};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

const STICK_DEADZONE: f32 = 0.55;
// Hold-to-repeat with acceleration: same curve as `src/nav/actions.ts`.
const REPEAT_INITIAL_DELAY_MS: u64 = 340;
const REPEAT_SLOW_MS: u64 = 130;
const REPEAT_FAST_MS: u64 = 45;
const REPEAT_RAMP_MS: u64 = 1200;
const GUIDE_DEBOUNCE_MS: u64 = 380;

/// Interval between repeats once a direction has been held for `held_ms`.
pub fn repeat_interval_ms(held_ms: u64) -> u64 {
    if held_ms < REPEAT_INITIAL_DELAY_MS {
        return u64::MAX;
    }
    let ramp = ((held_ms - REPEAT_INITIAL_DELAY_MS) as f64 / REPEAT_RAMP_MS as f64).min(1.0);
    (REPEAT_SLOW_MS as f64 - ramp * (REPEAT_SLOW_MS - REPEAT_FAST_MS) as f64).round() as u64
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamepadEventPayload {
    pub action: String,
    pub device_kind: String,
    pub gamepad_name: String,
}

/// Detects controller family (`playstation` | `switch` | `xbox` | `generic`) for dynamic glyphs.
pub fn detect_device_kind(vendor_id: Option<u16>, name: &str) -> &'static str {
    if let Some(vid) = vendor_id {
        match vid {
            0x054C => return "playstation", // Sony Interactive Entertainment (DS4 / DualSense / Edge)
            0x057E => return "switch",      // Nintendo (Switch Pro / Joy-Con)
            0x045E => return "xbox",        // Microsoft (Xbox 360 / One / Series)
            _ => {}
        }
    }
    let low = name.to_lowercase();
    if low.contains("dualsense")
        || low.contains("dualshock")
        || low.contains("playstation")
        || low.contains("sony")
        || low.contains("ps5")
        || low.contains("ps4")
        || low.contains("wireless controller")
    {
        return "playstation";
    }
    if low.contains("nintendo")
        || low.contains("switch")
        || low.contains("joy-con")
        || low.contains("pro controller")
    {
        return "switch";
    }
    if low.contains("xbox") || low.contains("xinput") || low.contains("x-box") {
        return "xbox";
    }
    "generic"
}

pub struct GamepadService {
    stop_flag: Arc<AtomicBool>,
    game_running: Arc<AtomicBool>,
    overlay_visible: Arc<AtomicBool>,
    last_device_kind: Arc<Mutex<String>>,
    chord_map: Arc<RwLock<super::guide_chord::ChordMap>>,
}

impl GamepadService {
    pub fn start(
        app: tauri::AppHandle,
        game_running: Arc<AtomicBool>,
        initial_chord_map: super::guide_chord::ChordMap,
    ) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let overlay_visible = Arc::new(AtomicBool::new(false));
        let last_device_kind = Arc::new(Mutex::new("xbox".to_string()));
        let chord_map = Arc::new(RwLock::new(initial_chord_map));

        let thread_stop = stop_flag.clone();
        let thread_game_running = game_running.clone();
        let thread_overlay_visible = overlay_visible.clone();
        let thread_device_kind = last_device_kind.clone();
        let thread_chord_map = chord_map.clone();

        std::thread::Builder::new()
            .name("friendo-gamepad-loop".into())
            .spawn(move || {
                run_gamepad_loop(
                    app,
                    thread_stop,
                    thread_game_running,
                    thread_overlay_visible,
                    thread_device_kind,
                    thread_chord_map,
                );
            })
            .ok();

        Self {
            stop_flag,
            game_running,
            overlay_visible,
            last_device_kind,
            chord_map,
        }
    }

    pub fn set_chord_map(&self, map: super::guide_chord::ChordMap) {
        if let Ok(mut guard) = self.chord_map.write() {
            *guard = map;
        }
    }

    pub(crate) fn overlay_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.overlay_visible)
    }

    pub fn is_overlay_visible(&self) -> bool {
        self.overlay_visible.load(Ordering::Relaxed)
    }

    pub fn last_device_kind(&self) -> String {
        self.last_device_kind.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    pub fn toggle_overlay(&self, app: &tauri::AppHandle) -> bool {
        toggle_overlay_or_focus_main(app, &self.game_running, &self.overlay_visible)
    }

    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

impl Drop for GamepadService {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The HUD covers the whole screen the launcher (and so the game) is on: the panel is
/// drawn on the left and the game stays visible on the right. A fixed 1280x720 window
/// shrank everything on a TV and left the game uncovered around it.
pub fn fit_overlay_to_screen(app: &tauri::AppHandle) {
    let Some(overlay) = app.get_webview_window("overlay") else {
        return;
    };
    let monitor = app
        .get_webview_window("main")
        .and_then(|m| m.current_monitor().ok().flatten())
        .or_else(|| overlay.primary_monitor().ok().flatten());
    if let Some(m) = monitor {
        let _ = overlay.set_position(*m.position());
        let _ = overlay.set_size(*m.size());
    }
}

/// Toggles the `"overlay"` window when a game is running, or restores/focuses `"main"` when idle.
/// Returns the new overlay visibility state.
pub fn toggle_overlay_or_focus_main(
    app: &tauri::AppHandle,
    game_running: &AtomicBool,
    overlay_visible: &AtomicBool,
) -> bool {
    if game_running.load(Ordering::Relaxed) {
        if let Some(overlay) = app.get_webview_window("overlay") {
            let currently_visible = overlay.is_visible().unwrap_or_else(|_| {
                overlay_visible.load(Ordering::Relaxed)
            });
            if currently_visible {
                crate::system::diag::log("guide: close HUD");
                crate::system::hud_focus::before_hide();
                let _ = overlay.hide();
                crate::system::diag::log("guide: HUD hidden");
                overlay_visible.store(false, Ordering::Relaxed);
                let _ = app.emit("overlay-toggled", false);
                return false;
            } else {
                crate::system::diag::log("guide: open HUD");
                fit_overlay_to_screen(app);
                let _ = overlay.show();
                let _ = overlay.unminimize();
                let _ = overlay.set_focus();
                crate::system::diag::log("guide: HUD shown");
                overlay_visible.store(true, Ordering::Relaxed);
                let _ = app.emit("overlay-toggled", true);
                return true;
            }
        }
    }

    crate::restore_main_window(app);
    overlay_visible.store(false, Ordering::Relaxed);
    false
}

/// Pure predicate deciding whether the Rust XInput polling loop should emit
/// navigation actions (`up`/`down`/`confirm`/`cancel`/...) right now.
///
/// XInput emits while the in-game HUD overlay is open, OR while no game is
/// running and the main launcher window is visible and foreground — so
/// controller input works immediately on launch and tray restore without
/// requiring an initial mouse click inside WebView2.
pub fn should_emit_xinput(
    overlay_visible: bool,
    game_running: bool,
    main_active: bool,
    suppressed: bool,
) -> bool {
    !suppressed && (overlay_visible || (!game_running && main_active))
}

fn is_main_window_active(app: &tauri::AppHandle) -> bool {
    let Some(main) = app.get_webview_window("main") else {
        return false;
    };
    if !main.is_visible().unwrap_or(false) || main.is_minimized().unwrap_or(false) {
        return false;
    }
    if main.is_focused().unwrap_or(false) {
        return true;
    }
    #[cfg(windows)]
    if let Ok(raw) = main.hwnd() {
        return crate::system::hud_focus::is_window_or_descendant_foreground(raw.0 as isize);
    }
    false
}

#[cfg(windows)]
mod xinput_ex {
    use windows::core::{w, PCSTR};
    use windows::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    pub const XINPUT_GAMEPAD_GUIDE: u16 = 0x0400;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct XInputGamepad {
        pub w_buttons: u16,
        pub b_left_trigger: u8,
        pub b_right_trigger: u8,
        pub s_thumb_lx: i16,
        pub s_thumb_ly: i16,
        pub s_thumb_rx: i16,
        pub s_thumb_ry: i16,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct XInputStateEx {
        pub dw_packet_number: u32,
        pub gamepad: XInputGamepad,
    }

    type XInputGetStateExFn = unsafe extern "system" fn(u32, *mut XInputStateEx) -> u32;

    pub struct XInputExLoader {
        module: HMODULE,
        get_state_ex: XInputGetStateExFn,
    }

    impl XInputExLoader {
        /// Dynamically loads ordinal `100` (`XInputGetStateEx`) from `xinput1_4.dll`
        /// (with fallback to `xinput1_3.dll`) to detect the Xbox Guide button (`0x0400`)
        /// globally even while fullscreen games have focus.
        pub fn load() -> Option<Self> {
            unsafe {
                let module = LoadLibraryW(w!("xinput1_4.dll"))
                    .or_else(|_| LoadLibraryW(w!("xinput1_3.dll")))
                    .ok()?;
                // Ordinal 100 = MAKEINTRESOURCEA(100)
                let proc = GetProcAddress(module, PCSTR(100usize as *const u8))?;
                let get_state_ex: XInputGetStateExFn = std::mem::transmute(proc);
                Some(Self {
                    module,
                    get_state_ex,
                })
            }
        }

        /// The merged state of every connected XInput pad (buttons OR-ed,
        /// strongest trigger and stick), or `None` when no pad is connected.
        pub fn poll_merged(&self) -> Option<XInputGamepad> {
            let mut merged: Option<XInputGamepad> = None;
            for slot in 0..4u32 {
                let mut state = XInputStateEx::default();
                if unsafe { (self.get_state_ex)(slot, &mut state) } != 0 {
                    continue;
                }
                let g = state.gamepad;
                let m = merged.get_or_insert_with(XInputGamepad::default);
                m.w_buttons |= g.w_buttons;
                m.b_left_trigger = m.b_left_trigger.max(g.b_left_trigger);
                m.b_right_trigger = m.b_right_trigger.max(g.b_right_trigger);
                if (g.s_thumb_lx as i32).abs() + (g.s_thumb_ly as i32).abs()
                    > (m.s_thumb_lx as i32).abs() + (m.s_thumb_ly as i32).abs()
                {
                    m.s_thumb_lx = g.s_thumb_lx;
                    m.s_thumb_ly = g.s_thumb_ly;
                }
                if (g.s_thumb_rx as i32).abs() + (g.s_thumb_ry as i32).abs()
                    > (m.s_thumb_rx as i32).abs() + (m.s_thumb_ry as i32).abs()
                {
                    m.s_thumb_rx = g.s_thumb_rx;
                    m.s_thumb_ry = g.s_thumb_ry;
                }
            }
            merged
        }
    }

    impl Drop for XInputExLoader {
        fn drop(&mut self) {
            unsafe {
                let _ = FreeLibrary(self.module);
            }
        }
    }
}

// Closing via A/B happens on button down. Keep the game paused long enough
// to release the button, with a bound for drift or another connected pad.
#[cfg(windows)]
fn hud_input_held(p: &xinput_ex::XInputGamepad) -> bool {
    p.w_buttons != 0 || p.b_left_trigger > 30 || p.b_right_trigger > 30
        || [p.s_thumb_lx, p.s_thumb_ly, p.s_thumb_rx, p.s_thumb_ry]
            .iter().any(|value| value.unsigned_abs() > 10000)
}

#[cfg(windows)]
pub fn wait_for_hud_release() {
    let Some(loader) = xinput_ex::XInputExLoader::load() else { return };
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(600)
        && loader.poll_merged().as_ref().is_some_and(hud_input_held)
    {
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(all(test, windows))]
#[test]
fn hud_release_accounts_for_confirm_back_triggers_and_stick_drift() {
    let mut pad = xinput_ex::XInputGamepad::default();
    for button in [0x1000, 0x2000, 0x0002] {
        pad.w_buttons = button;
        assert!(hud_input_held(&pad));
    }
    pad.w_buttons = 0;
    pad.s_thumb_lx = 7000;
    assert!(!hud_input_held(&pad));
    pad.b_right_trigger = 42;
    assert!(hud_input_held(&pad));
    pad.b_right_trigger = 0;
    pad.s_thumb_ry = i16::MIN;
    assert!(hud_input_held(&pad));
}

// XInput button bits (XINPUT_GAMEPAD_*), mapped to the actions gilrs emits.
const XINPUT_BUTTON_ACTIONS: [(u16, &str); 8] = [
    (0x1000, "confirm"), // A
    (0x2000, "cancel"),  // B
    (0x4000, "x"),
    (0x8000, "y"),
    (0x0100, "l1"), // LB
    (0x0200, "r1"), // RB
    (0x0020, "select"), // Back / View
    (0x0010, "start"),
];
const XINPUT_TRIGGER_THRESHOLD: u8 = 128;

/// Non-direction actions held in an XInput state (Guide is read separately).
pub fn xinput_held_actions(buttons: u16, left_trigger: u8, right_trigger: u8) -> Vec<&'static str> {
    let mut held: Vec<&'static str> = XINPUT_BUTTON_ACTIONS
        .iter()
        .filter(|(bit, _)| buttons & bit != 0)
        .map(|(_, action)| *action)
        .collect();
    if left_trigger >= XINPUT_TRIGGER_THRESHOLD {
        held.push("l2");
    }
    if right_trigger >= XINPUT_TRIGGER_THRESHOLD {
        held.push("r2");
    }
    held
}

/// Direction held on the XInput d-pad (first one wins).
pub fn xinput_dpad_dir(buttons: u16) -> Option<&'static str> {
    [(0x0001, "up"), (0x0002, "down"), (0x0004, "left"), (0x0008, "right")]
        .iter()
        .find(|(bit, _)| buttons & bit != 0)
        .map(|(_, dir)| *dir)
}

/// Direction of the XInput left stick (Y up is positive, as in gilrs).
pub fn xinput_stick_dir(lx: i16, ly: i16) -> Option<&'static str> {
    dominant_stick_dir(lx as f32 / 32767.0, ly as f32 / 32767.0)
}

struct RepeatTracker {
    active_dir: Option<&'static str>,
    pressed_at: Instant,
    last_repeat: Instant,
}

impl RepeatTracker {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            active_dir: None,
            pressed_at: now,
            last_repeat: now,
        }
    }

    fn set_dir(&mut self, dir: Option<&'static str>) -> Option<&'static str> {
        if self.active_dir == dir {
            return None;
        }
        self.active_dir = dir;
        let now = Instant::now();
        self.pressed_at = now;
        self.last_repeat = now;
        dir
    }

    fn tick_repeat(&mut self) -> Option<&'static str> {
        let dir = self.active_dir?;
        let now = Instant::now();
        let held_ms = now.duration_since(self.pressed_at).as_millis() as u64;
        let since_last_ms = now.duration_since(self.last_repeat).as_millis() as u64;
        if since_last_ms >= repeat_interval_ms(held_ms) {
            self.last_repeat = now;
            return Some(dir);
        }
        None
    }
}

fn run_gamepad_loop(
    app: tauri::AppHandle,
    stop_flag: Arc<AtomicBool>,
    game_running: Arc<AtomicBool>,
    overlay_visible: Arc<AtomicBool>,
    last_device_kind: Arc<Mutex<String>>,
    chord_map: Arc<RwLock<super::guide_chord::ChordMap>>,
) {
    let mut gilrs_opt = Gilrs::new().ok();

    #[cfg(windows)]
    let xinput_loader = xinput_ex::XInputExLoader::load();

    let mut dpad_repeat = RepeatTracker::new();
    let mut stick_repeat = RepeatTracker::new();
    let mut stick_x: f32 = 0.0;
    let mut stick_y: f32 = 0.0;

    let mut last_guide_fired = Instant::now() - Duration::from_secs(5);
    // Guide combos and mouse mode (XInput pads: see guide_chord / pad_mouse).
    #[cfg(windows)]
    let mut chord = super::guide_chord::GuideChord::with_map(
        chord_map.read().map(|g| *g).unwrap_or_default(),
    );
    #[cfg(not(windows))]
    let _ = &chord_map;
    #[cfg(windows)]
    let mut prev_xinput_buttons: u16 = 0;
    #[cfg(windows)]
    let mut pad_mouse: Option<super::pad_mouse::PadMouse> = None;
    #[cfg(windows)]
    let mut pad_suppressed = false;

    let mut current_device_kind = "xbox".to_string();
    let mut current_gamepad_name = "Controller".to_string();

    // Every XInput button, for the overlay over a running game: the game owns
    // the focus then, and Windows.Gaming.Input (gilrs) only reads pads for the
    // process with the focused window. (In the launcher window the WebView's
    // Gamepad API reads the pad; see `src/nav/input.ts`.)
    #[cfg(windows)]
    let mut xinput_held: Vec<&'static str> = Vec::new();
    #[cfg(windows)]
    let mut xinput_dpad = RepeatTracker::new();
    #[cfg(windows)]
    let mut xinput_stick = RepeatTracker::new();
    #[cfg(windows)]
    let mut xinput_connected = false;

    let emit_action = |action: &str, device_kind: &str, gamepad_name: &str| {
        let in_game = game_running.load(Ordering::Relaxed);
        let overlay_open = overlay_visible.load(Ordering::Relaxed);

        // While a game runs with the overlay closed, only the Guide button reaches
        // the launcher (it opens the overlay); everything else belongs to the game.
        if in_game && !overlay_open && action != "guide" {
            return;
        }
        // When idle, never steal controller presses while another app owns foreground
        // or the launcher is hidden in the system tray (Guide still brings it back).
        if !in_game && !overlay_open && action != "guide" && !is_main_window_active(&app) {
            return;
        }

        if action == "guide" {
            let _ = toggle_overlay_or_focus_main(&app, &game_running, &overlay_visible);
        }

        let payload = GamepadEventPayload {
            action: action.to_string(),
            device_kind: device_kind.to_string(),
            gamepad_name: gamepad_name.to_string(),
        };
        let _ = app.emit("gamepad-event", &payload);
    };

    while !stop_flag.load(Ordering::Relaxed) {
        // 1. Poll Windows XInputGetStateEx (ordinal 100) for global Xbox Guide button
        #[cfg(windows)]
        if let Some(ref loader) = xinput_loader {
            // One read of the 4 slots per tick (empty slots are slow to query).
            let pad = loader.poll_merged();
            let guide_down = pad.map_or(false, |p| p.w_buttons & xinput_ex::XINPUT_GAMEPAD_GUIDE != 0);
            xinput_connected = pad.is_some();
            let pad = pad.unwrap_or_default();

            // Refresh Guide-chord bindings only when Guide is not currently held.
            if !chord.held() {
                if let Ok(latest) = chord_map.read() {
                    chord.set_map(*latest);
                }
            }

            // Guide alone toggles the HUD when released; with another button it is a combo.
            let went_down = pad.w_buttons & !prev_xinput_buttons;
            prev_xinput_buttons = pad.w_buttons;
            for act in chord.update(guide_down, &super::guide_chord::xinput_chord_buttons(went_down)) {
                use super::guide_chord::ChordAction as C;
                use super::inject;
                match act {
                    C::ToggleHud => {
                        if last_guide_fired.elapsed() >= Duration::from_millis(GUIDE_DEBOUNCE_MS) {
                            last_guide_fired = Instant::now();
                            emit_action("guide", &current_device_kind, &current_gamepad_name);
                        }
                    }
                    C::AltTabStart => {
                        // A game paused behind the HUD must run before Windows switches to it.
                        if overlay_visible.load(Ordering::Relaxed) {
                            if let Some(overlay) = app.get_webview_window("overlay") {
                                crate::system::hud_focus::before_hide();
                                let _ = overlay.hide();
                                let _ = app.emit("overlay-toggled", false);
                            }
                        }
                        inject::key(inject::VK_LMENU, false);
                        inject::tap(inject::VK_TAB);
                    }
                    C::AltTabNext => inject::tap(inject::VK_TAB),
                    C::AltTabArrow(dir) => {
                        if let Some(vk) = inject::arrow_vk(dir) {
                            inject::tap(vk);
                        }
                    }
                    C::AltTabEnd => inject::key(inject::VK_LMENU, true),
                    C::ToggleMouse => {
                        if let Some(mut m) = pad_mouse.take() {
                            for out in m.release() {
                                inject::mouse(out);
                            }
                            crate::system::toast_window::quick_toast(
                                &app,
                                &crate::i18n::msg("toast.mouse.offTitle"),
                                &crate::i18n::msg("toast.mouse.offBody"),
                            );
                        } else {
                            pad_mouse = Some(super::pad_mouse::PadMouse::new(pad.w_buttons));
                            let mouse_btn = super::guide_chord::ChordMap::button_label(chord.map().toggle_mouse);
                            let body = crate::i18n::msg_params(
                                "toast.mouse.onBody",
                                serde_json::json!({ "button": mouse_btn }),
                            );
                            crate::system::toast_window::quick_toast(
                                &app,
                                &crate::i18n::msg("toast.mouse.onTitle"),
                                &body,
                            );
                        }
                    }
                    C::InstantReplay => {
                        let _ = app.emit("guide-chord", "replay");
                    }
                    C::Screenshot => {
                        let _ = app.emit("guide-chord", "screenshot");
                    }
                }
            }
            if let Some(ref mut m) = pad_mouse {
                let state = super::pad_mouse::PadState {
                    buttons: pad.w_buttons,
                    left_trigger: pad.b_left_trigger,
                    lx: pad.s_thumb_lx,
                    ly: pad.s_thumb_ly,
                    rx: pad.s_thumb_rx,
                    ry: pad.s_thumb_ry,
                };
                for out in m.tick(state) {
                    super::inject::mouse(out);
                }
            }
            // While Guide is held (combos) or the controller is the mouse, the launcher
            // and the HUD ignore it: the WebView reads the pad by itself, so it is told.
            let suppressed = chord.held() || pad_mouse.is_some();
            if suppressed != pad_suppressed {
                pad_suppressed = suppressed;
                let _ = app.emit("pad-suppressed", suppressed);
            }

            // State is always tracked, so a button held when focus returns or
            // the overlay opens does not fire spuriously; actions go out while
            // the HUD is open or while the main launcher window is foreground.
            let overlay_open = overlay_visible.load(Ordering::Relaxed);
            let in_game = game_running.load(Ordering::Relaxed);
            let main_active = !overlay_open && !in_game && is_main_window_active(&app);
            let live = should_emit_xinput(overlay_open, in_game, main_active, suppressed);
            let held = xinput_held_actions(pad.w_buttons, pad.b_left_trigger, pad.b_right_trigger);
            for action in &held {
                if live && !xinput_held.contains(action) {
                    emit_action(action, "xbox", "XInput");
                }
            }
            xinput_held = held;
            for (tracker, dir) in [
                (&mut xinput_dpad, xinput_dpad_dir(pad.w_buttons)),
                (&mut xinput_stick, xinput_stick_dir(pad.s_thumb_lx, pad.s_thumb_ly)),
            ] {
                let first = tracker.set_dir(dir);
                let repeat = tracker.tick_repeat();
                if live {
                    if let Some(d) = first.or(repeat) {
                        emit_action(d, "xbox", "XInput");
                    }
                }
            }
        }

        // 2. Poll gilrs events (Xbox, DualSense, DS4, Switch, Generic)
        if let Some(ref mut gilrs) = gilrs_opt {
            while let Some(Event { id, event, .. }) = gilrs.next_event() {
                let gp = gilrs.gamepad(id);
                let kind = detect_device_kind(gp.vendor_id(), gp.name());
                // An Xbox pad is already read through XInput above.
                #[cfg(windows)]
                if xinput_connected && kind == "xbox" {
                    continue;
                }
                if current_device_kind != kind {
                    current_device_kind = kind.to_string();
                    *last_device_kind.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = current_device_kind.clone();
                }
                current_gamepad_name = gp.name().to_string();

                match event {
                    EventType::ButtonPressed(btn, _) => match btn {
                        Button::DPadUp => {
                            if let Some(d) = dpad_repeat.set_dir(Some("up")) {
                                emit_action(d, &current_device_kind, &current_gamepad_name);
                            }
                        }
                        Button::DPadDown => {
                            if let Some(d) = dpad_repeat.set_dir(Some("down")) {
                                emit_action(d, &current_device_kind, &current_gamepad_name);
                            }
                        }
                        Button::DPadLeft => {
                            if let Some(d) = dpad_repeat.set_dir(Some("left")) {
                                emit_action(d, &current_device_kind, &current_gamepad_name);
                            }
                        }
                        Button::DPadRight => {
                            if let Some(d) = dpad_repeat.set_dir(Some("right")) {
                                emit_action(d, &current_device_kind, &current_gamepad_name);
                            }
                        }
                        Button::South => emit_action("confirm", &current_device_kind, &current_gamepad_name),
                        Button::East => emit_action("cancel", &current_device_kind, &current_gamepad_name),
                        Button::West => emit_action("x", &current_device_kind, &current_gamepad_name),
                        Button::North => emit_action("y", &current_device_kind, &current_gamepad_name),
                        Button::LeftTrigger => emit_action("l1", &current_device_kind, &current_gamepad_name),
                        Button::RightTrigger => emit_action("r1", &current_device_kind, &current_gamepad_name),
                        Button::LeftTrigger2 => emit_action("l2", &current_device_kind, &current_gamepad_name),
                        Button::RightTrigger2 => emit_action("r2", &current_device_kind, &current_gamepad_name),
                        Button::Select => emit_action("select", &current_device_kind, &current_gamepad_name),
                        Button::Start => emit_action("start", &current_device_kind, &current_gamepad_name),
                        Button::Mode => {
                            if last_guide_fired.elapsed() >= Duration::from_millis(GUIDE_DEBOUNCE_MS) {
                                last_guide_fired = Instant::now();
                                emit_action("guide", &current_device_kind, &current_gamepad_name);
                            }
                        }
                        _ => {}
                    },
                    EventType::ButtonReleased(btn, _) => match btn {
                        Button::DPadUp | Button::DPadDown | Button::DPadLeft | Button::DPadRight => {
                            dpad_repeat.set_dir(None);
                        }
                        _ => {}
                    },
                    EventType::AxisChanged(axis, val, _) => match axis {
                        Axis::LeftStickX => {
                            stick_x = val;
                            let dir = dominant_stick_dir(stick_x, stick_y);
                            if let Some(d) = stick_repeat.set_dir(dir) {
                                emit_action(d, &current_device_kind, &current_gamepad_name);
                            }
                        }
                        Axis::LeftStickY => {
                            stick_y = val;
                            let dir = dominant_stick_dir(stick_x, stick_y);
                            if let Some(d) = stick_repeat.set_dir(dir) {
                                emit_action(d, &current_device_kind, &current_gamepad_name);
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
        }

        // 3. D-pad and left-stick hold-to-repeat (accelerating)
        if let Some(d) = dpad_repeat.tick_repeat() {
            emit_action(d, &current_device_kind, &current_gamepad_name);
        }
        if let Some(d) = stick_repeat.tick_repeat() {
            emit_action(d, &current_device_kind, &current_gamepad_name);
        }

        std::thread::sleep(Duration::from_millis(12));
    }
}

fn dominant_stick_dir(x: f32, y: f32) -> Option<&'static str> {
    if x.abs() < STICK_DEADZONE && y.abs() < STICK_DEADZONE {
        return None;
    }
    if x.abs() >= y.abs() {
        if x > STICK_DEADZONE {
            Some("right")
        } else {
            Some("left")
        }
    } else if y > STICK_DEADZONE {
        Some("up")
    } else {
        Some("down")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_id_and_name_device_detection() {
        assert_eq!(detect_device_kind(Some(0x054C), "Unknown"), "playstation");
        assert_eq!(detect_device_kind(Some(0x057E), "Unknown"), "switch");
        assert_eq!(detect_device_kind(Some(0x045E), "Unknown"), "xbox");
        assert_eq!(detect_device_kind(None, "DualSense Wireless Controller"), "playstation");
        assert_eq!(detect_device_kind(None, "Xbox Series X Controller"), "xbox");
        assert_eq!(detect_device_kind(None, "Nintendo Switch Pro Controller"), "switch");
        assert_eq!(detect_device_kind(None, "8BitDo Arcade Stick"), "generic");
    }

    #[test]
    fn repeat_waits_then_accelerates() {
        assert_eq!(repeat_interval_ms(0), u64::MAX);
        assert_eq!(repeat_interval_ms(339), u64::MAX);
        assert_eq!(repeat_interval_ms(340), 130);
        assert!(repeat_interval_ms(940) < 130 && repeat_interval_ms(940) > 45);
        assert_eq!(repeat_interval_ms(1540), 45);
        assert_eq!(repeat_interval_ms(60_000), 45);
    }

    #[test]
    fn xinput_buttons_map_to_the_same_actions_as_gilrs() {
        assert_eq!(xinput_held_actions(0, 0, 0), Vec::<&str>::new());
        assert_eq!(xinput_held_actions(0x1000 | 0x0200, 0, 0), vec!["confirm", "r1"]);
        assert_eq!(xinput_held_actions(0x2000 | 0x0020 | 0x0010, 0, 0), vec!["cancel", "select", "start"]);
        assert_eq!(xinput_held_actions(0, 127, 255), vec!["r2"]);
        // Guide (0x0400) and the d-pad are not plain buttons here.
        assert_eq!(xinput_held_actions(0x0400 | 0x0001, 0, 0), Vec::<&str>::new());
        assert_eq!(xinput_dpad_dir(0x0002), Some("down"));
        assert_eq!(xinput_dpad_dir(0x0008 | 0x1000), Some("right"));
        assert_eq!(xinput_dpad_dir(0x1000), None);
        assert_eq!(xinput_stick_dir(0, 32767), Some("up"));
        assert_eq!(xinput_stick_dir(-32768, 0), Some("left"));
        assert_eq!(xinput_stick_dir(8000, -6000), None);
    }

    #[test]
    fn xinput_emits_for_hud_and_active_main_window_only() {
        // HUD open (in-game or desktop): active unless suppressed by Guide chord / mouse mode.
        assert!(should_emit_xinput(true, true, false, false));
        assert!(should_emit_xinput(true, false, false, false));
        assert!(!should_emit_xinput(true, true, false, true));
        // Main launcher foreground with no game running: active immediately without mouse click.
        assert!(should_emit_xinput(false, false, true, false));
        assert!(!should_emit_xinput(false, false, true, true));
        // Main launcher hidden in tray or behind another app: never steals input.
        assert!(!should_emit_xinput(false, false, false, false));
        // Game running with HUD closed: controller belongs strictly to the game.
        assert!(!should_emit_xinput(false, true, true, false));
        assert!(!should_emit_xinput(false, true, false, false));
    }

    #[test]
    fn stick_deadzone_and_direction() {
        assert_eq!(dominant_stick_dir(0.2, -0.3), None);
        assert_eq!(dominant_stick_dir(0.8, 0.1), Some("right"));
        assert_eq!(dominant_stick_dir(-0.9, 0.1), Some("left"));
        assert_eq!(dominant_stick_dir(0.1, 0.75), Some("up"));
        assert_eq!(dominant_stick_dir(0.1, -0.75), Some("down"));
    }
}
