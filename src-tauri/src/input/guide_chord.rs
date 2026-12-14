//! Shortcuts on the Guide button (the middle button), as on the Xbox and Steam:
//!
//! - Guide alone: opens or closes the HUD, on release (so a combo never opens it).
//! - Guide + Start: Alt+Tab. Alt stays down while Guide is held, so the window
//!   switcher stays open; Start again moves on, the d-pad moves in the switcher.
//! - Guide + Select (View): mouse mode on/off.
//! - Guide + Up: saves the instant replay.
//! - Guide + Down: screenshot.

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

#[derive(Debug, Default)]
pub struct GuideChord {
    held: bool,
    used: bool,
    alt_tab: bool,
}

impl GuideChord {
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
                let action = match button {
                    "start" if self.alt_tab => Some(ChordAction::AltTabNext),
                    "start" => {
                        self.alt_tab = true;
                        Some(ChordAction::AltTabStart)
                    }
                    "up" | "down" | "left" | "right" if self.alt_tab => Some(ChordAction::AltTabArrow(button)),
                    "select" => Some(ChordAction::ToggleMouse),
                    "up" => Some(ChordAction::InstantReplay),
                    "down" => Some(ChordAction::Screenshot),
                    _ => None,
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
        assert_eq!(c.update(true, &["right", "down"]), vec![AltTabArrow("right"), AltTabArrow("down")]);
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
}
