//! Shortcuts on the Guide button (the middle button), as on the Xbox and Steam:
//!
//! - Guide alone: opens or closes the HUD, on release (so a combo never opens it).
//! - Guide + Alt+Tab button (default `start`): Alt+Tab. Alt stays down while Guide is held,
//!   so the window switcher stays open; pressing it again moves on, the d-pad moves in the switcher.
//! - Guide + Mouse button (default `select` / View): mouse mode on/off.
//! - Guide + Replay button (default `up`): saves the instant replay.
//! - Guide + Screenshot button (default `down`): screenshot.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChordAction {
    /// Guide pressed and released with nothing else.
    ToggleHud,
    /// Alt down, then Tab.
    AltTabStart,
    /// Tab again (Alt still down).
    AltTabNext,
    /// An arrow key inside the window switcher.
    AltTabArrow(&'static str),
    /// Alt up: the switcher picks the window.
    AltTabEnd,
    ToggleMouse,
    InstantReplay,
    Screenshot,
}

/// Configurable second-button mapping for the four Guide chords.
/// Invariants (matching `src/nav/remap.ts`):
/// - All four chords use distinct buttons from `up | down | left | right | start | select`.
/// - `alt_tab` is always `"start"` or `"select"` (so the d-pad stays free inside Alt+Tab).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChordMap {
    pub screenshot: &'static str,
    pub instant_replay: &'static str,
    pub toggle_mouse: &'static str,
    pub alt_tab: &'static str,
}

impl Default for ChordMap {
    fn default() -> Self {
        Self {
            screenshot: "down",
            instant_replay: "up",
            toggle_mouse: "select",
            alt_tab: "start",
        }
    }
}

impl ChordMap {
    fn parse_button(raw: &str) -> Option<&'static str> {
        match raw.trim() {
            "up" => Some("up"),
            "down" => Some("down"),
            "left" => Some("left"),
            "right" => Some("right"),
            "start" => Some("start"),
            "select" => Some("select"),
            _ => None,
        }
    }

    fn get(&self, idx: usize) -> &'static str {
        match idx {
            0 => self.screenshot,
            1 => self.instant_replay,
            2 => self.toggle_mouse,
            _ => self.alt_tab,
        }
    }

    fn set(&mut self, idx: usize, button: &'static str) {
        match idx {
            0 => self.screenshot = button,
            1 => self.instant_replay = button,
            2 => self.toggle_mouse = button,
            _ => self.alt_tab = button,
        }
    }

    fn assign(&mut self, idx: usize, button: &'static str) {
        if idx == 3 && !matches!(button, "start" | "select") {
            return;
        }
        let current = self.get(idx);
        if current == button {
            return;
        }
        let holder = (0..4).find(|&i| self.get(i) == button);
        self.set(idx, button);
        if let Some(h) = holder {
            self.set(h, current);
        }
        // If Alt+Tab was pushed onto the d-pad, move it to the other of start/select.
        if !matches!(self.alt_tab, "start" | "select") {
            let other = if button == "start" { "select" } else { "start" };
            let holder2 = (0..3).find(|&i| self.get(i) == other);
            let freed = self.alt_tab;
            self.alt_tab = other;
            if let Some(h2) = holder2 {
                self.set(h2, freed);
            }
        }
    }

    /// Resolves persisted `guideChordRemap` settings into a safe, conflict-free `ChordMap`.
    pub fn from_settings(remap: &BTreeMap<String, String>) -> Self {
        let mut map = Self::default();
        for (idx, key) in ["screenshot", "instantReplay", "toggleMouse", "altTab"]
            .iter()
            .enumerate()
        {
            if let Some(raw) = remap.get(*key) {
                if let Some(btn) = Self::parse_button(raw) {
                    map.assign(idx, btn);
                }
            }
        }
        map
    }

    /// Human-friendly button name for quick toasts.
    pub fn button_label(button: &str) -> &'static str {
        match button {
            "start" => "Start",
            "select" => "Select",
            "up" => "↑",
            "down" => "↓",
            "left" => "←",
            "right" => "→",
            _ => "Select",
        }
    }
}

#[derive(Debug, Default)]
pub struct GuideChord {
    held: bool,
    used: bool,
    alt_tab: bool,
    map: ChordMap,
}

impl GuideChord {
    pub fn with_map(map: ChordMap) -> Self {
        Self {
            map,
            ..Self::default()
        }
    }

    pub fn map(&self) -> ChordMap {
        self.map
    }

    pub fn set_map(&mut self, map: ChordMap) {
        self.map = map;
    }

    /// Guide is down: the other buttons are combos, not navigation.
    pub fn held(&self) -> bool {
        self.held
    }

    /// `guide`: whether Guide is down now. `pressed`: buttons that went down since
    /// the last call (`start`, `select`, `up`, `down`, `left`, `right`).
    pub fn update(&mut self, guide: bool, pressed: &[&'static str]) -> Vec<ChordAction> {
        let mut out = Vec::new();
        if guide && !self.held {
            self.held = true;
            self.used = false;
        }
        if self.held {
            for &button in pressed {
                let action = if self.alt_tab && button == self.map.alt_tab {
                    Some(ChordAction::AltTabNext)
                } else if self.alt_tab && matches!(button, "up" | "down" | "left" | "right") {
                    Some(ChordAction::AltTabArrow(button))
                } else if button == self.map.alt_tab {
                    self.alt_tab = true;
                    Some(ChordAction::AltTabStart)
                } else if button == self.map.toggle_mouse {
                    Some(ChordAction::ToggleMouse)
                } else if button == self.map.instant_replay {
                    Some(ChordAction::InstantReplay)
                } else if button == self.map.screenshot {
                    Some(ChordAction::Screenshot)
                } else {
                    None
                };
                if let Some(a) = action {
                    self.used = true;
                    out.push(a);
                }
            }
        }
        if !guide && self.held {
            self.held = false;
            if self.alt_tab {
                self.alt_tab = false;
                out.push(ChordAction::AltTabEnd);
            } else if !self.used {
                out.push(ChordAction::ToggleHud);
            }
        }
        out
    }
}

/// Buttons that matter for combos, from XInput bits that went down.
pub fn xinput_chord_buttons(pressed_bits: u16) -> Vec<&'static str> {
    [
        (0x0010, "start"),
        (0x0020, "select"),
        (0x0001, "up"),
        (0x0002, "down"),
        (0x0004, "left"),
        (0x0008, "right"),
    ]
    .iter()
    .filter(|(bit, _)| pressed_bits & bit != 0)
    .map(|(_, name)| *name)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::ChordAction::*;
    use super::*;

    #[test]
    fn guide_alone_toggles_the_hud_on_release() {
        let mut c = GuideChord::default();
        assert!(c.update(true, &[]).is_empty(), "nothing on press");
        assert!(c.held());
        assert_eq!(c.update(false, &[]), vec![ToggleHud]);
        assert!(!c.held());
    }

    #[test]
    fn a_combo_never_opens_the_hud() {
        let mut c = GuideChord::default();
        c.update(true, &[]);
        assert_eq!(c.update(true, &["up"]), vec![InstantReplay]);
        assert_eq!(c.update(true, &["down"]), vec![Screenshot]);
        assert_eq!(c.update(true, &["select"]), vec![ToggleMouse]);
        assert!(c.update(false, &[]).is_empty());
    }

    #[test]
    fn alt_stays_down_while_guide_is_held() {
        let mut c = GuideChord::default();
        c.update(true, &[]);
        assert_eq!(c.update(true, &["start"]), vec![AltTabStart]);
        assert_eq!(c.update(true, &["start"]), vec![AltTabNext]);
        // In the switcher the d-pad moves instead of replay/screenshot.
        assert_eq!(
            c.update(true, &["right", "down"]),
            vec![AltTabArrow("right"), AltTabArrow("down")]
        );
        assert_eq!(c.update(false, &[]), vec![AltTabEnd]);
        // The next Guide press starts over.
        c.update(true, &[]);
        assert_eq!(c.update(true, &["up"]), vec![InstantReplay]);
    }

    #[test]
    fn buttons_without_guide_are_not_combos() {
        let mut c = GuideChord::default();
        assert!(c.update(false, &["start", "up"]).is_empty());
    }

    #[test]
    fn xinput_bits_name_the_combo_buttons() {
        assert_eq!(xinput_chord_buttons(0x0010 | 0x0002), vec!["start", "down"]);
        assert_eq!(xinput_chord_buttons(0x1000), Vec::<&str>::new());
    }

    #[test]
    fn custom_chord_map_remaps_and_protects_alt_tab() {
        let mut raw = BTreeMap::new();
        raw.insert("screenshot".into(), "start".into());
        let map = ChordMap::from_settings(&raw);
        assert_eq!(map.screenshot, "start");
        assert_eq!(map.alt_tab, "select", "Alt+Tab moves to select, never d-pad");
        assert_eq!(map.toggle_mouse, "down");
        assert_eq!(map.instant_replay, "up");

        let mut c = GuideChord::with_map(map);
        c.update(true, &[]);
        assert_eq!(c.update(true, &["start"]), vec![Screenshot]);
        assert_eq!(c.update(true, &["down"]), vec![ToggleMouse]);
        assert_eq!(c.update(true, &["select"]), vec![AltTabStart]);
        assert_eq!(c.update(true, &["select"]), vec![AltTabNext]);
        assert_eq!(c.update(true, &["left"]), vec![AltTabArrow("left")]);
        assert_eq!(c.update(false, &[]), vec![AltTabEnd]);
    }

    #[test]
    fn invalid_chord_settings_are_ignored_safely() {
        let mut raw = BTreeMap::new();
        raw.insert("altTab".into(), "left".into());
        raw.insert("screenshot".into(), "banana".into());
        let map = ChordMap::from_settings(&raw);
        assert_eq!(map, ChordMap::default());
    }
}
