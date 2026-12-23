//! Controller battery (XInput `XInputGetBatteryInformation`).
//!
//! A background thread reads the battery of the four XInput slots every
//! [`POLL_SECS`] seconds, emits `controller-battery` to every window when
//! something changes, and shows one quick toast (launcher, HUD or the toast
//! window over a game) when a wireless pad drops to low or empty.

use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// How often the slots are read. Battery levels change slowly and XInput only
/// reports four coarse steps, so a slow poll is enough and costs nothing.
pub const POLL_SECS: u64 = 30;

/// What powers the pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PowerSource {
    /// USB cable: no battery to report.
    Wired,
    /// AA/rechargeable battery (alkaline or NiMH).
    Battery,
    /// Connected, but Windows can't tell (some third-party pads).
    Unknown,
}

/// XInput battery steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BatteryLevel {
    Empty,
    Low,
    Medium,
    Full,
}

impl BatteryLevel {
    /// Rough percentage for the gauge (XInput has no finer reading).
    pub fn percent(self) -> u8 {
        match self {
            BatteryLevel::Empty => 5,
            BatteryLevel::Low => 25,
            BatteryLevel::Medium => 60,
            BatteryLevel::Full => 100,
        }
    }

    pub fn is_low(self) -> bool {
        matches!(self, BatteryLevel::Empty | BatteryLevel::Low)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControllerBattery {
    /// XInput slot, 0 to 3 (player 1 to 4).
    pub slot: u8,
    pub source: PowerSource,
    /// `None` when wired or unknown.
    pub level: Option<BatteryLevel>,
    pub percent: Option<u8>,
}

/// Maps the raw `XINPUT_BATTERY_INFORMATION` bytes. `None` = no pad in that slot.
pub fn from_xinput(slot: u8, battery_type: u8, battery_level: u8) -> Option<ControllerBattery> {
    let source = match battery_type {
        0 => return None,              // BATTERY_TYPE_DISCONNECTED
        1 => PowerSource::Wired,       // BATTERY_TYPE_WIRED
        2 | 3 => PowerSource::Battery, // ALKALINE | NIMH
        _ => PowerSource::Unknown,     // BATTERY_TYPE_UNKNOWN (0xFF) and anything new
    };
    let step = match battery_level {
        0 => BatteryLevel::Empty,
        1 => BatteryLevel::Low,
        2 => BatteryLevel::Medium,
        _ => BatteryLevel::Full,
    };
    let level = (source == PowerSource::Battery).then_some(step);
    Some(ControllerBattery {
        slot,
        source,
        level,
        percent: level.map(BatteryLevel::percent),
    })
}

/// Pads that just became low or empty (were above low, or newly connected
/// already low). Each drop warns once; a pad that stays low stays quiet.
pub fn newly_low<'a>(prev: &[ControllerBattery], next: &'a [ControllerBattery]) -> Vec<&'a ControllerBattery> {
    next.iter()
        .filter(|pad| {
            let now_low = pad.level.is_some_and(BatteryLevel::is_low);
            let was = prev.iter().find(|p| p.slot == pad.slot);
            let was_low = was.and_then(|p| p.level).is_some_and(BatteryLevel::is_low);
            // An empty pad after a low warning still deserves the "last call".
            let got_emptier = was.and_then(|p| p.level) == Some(BatteryLevel::Low)
                && pad.level == Some(BatteryLevel::Empty);
            now_low && (!was_low || got_emptier)
        })
        .collect()
}

/// Toast text for a pad that just went low.
pub fn low_toast(pad: &ControllerBattery) -> (String, String) {
    let player = pad.slot + 1;
    match pad.level {
        Some(BatteryLevel::Empty) => (
            "Bateria do controle acabando".into(),
            format!("Controle {player}: conecte o cabo ou troque as pilhas agora."),
        ),
        _ => (
            "Bateria do controle fraca".into(),
            format!("Controle {player}: hora de carregar ou trocar as pilhas."),
        ),
    }
}

static LATEST: Mutex<Vec<ControllerBattery>> = Mutex::new(Vec::new());

/// The last reading (empty when no pad or before the first poll).
pub fn latest() -> Vec<ControllerBattery> {
    LATEST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

#[cfg(windows)]
fn read_all() -> Vec<ControllerBattery> {
    use windows::Win32::UI::Input::XboxController::{
        XInputGetBatteryInformation, BATTERY_DEVTYPE_GAMEPAD, XINPUT_BATTERY_INFORMATION,
    };
    let mut out = Vec::new();
    for slot in 0..4u8 {
        let mut info = XINPUT_BATTERY_INFORMATION::default();
        // ERROR_SUCCESS (0) only when a pad is connected in this slot.
        let rc = unsafe { XInputGetBatteryInformation(slot as u32, BATTERY_DEVTYPE_GAMEPAD, &mut info) };
        if rc != 0 {
            continue;
        }
        if let Some(pad) = from_xinput(slot, info.BatteryType.0, info.BatteryLevel.0) {
            out.push(pad);
        }
    }
    out
}

#[cfg(not(windows))]
fn read_all() -> Vec<ControllerBattery> {
    Vec::new()
}

/// Starts the polling thread. Safe to call once at startup.
pub fn start(app: tauri::AppHandle) {
    use tauri::Emitter;
    let _ = std::thread::Builder::new()
        .name("friendo-pad-battery".into())
        .spawn(move || loop {
            let next = read_all();
            let prev = {
                let mut guard = LATEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                std::mem::replace(&mut *guard, next.clone())
            };
            if prev != next {
                let _ = app.emit("controller-battery", &next);
                for pad in newly_low(&prev, &next) {
                    let (title, body) = low_toast(pad);
                    crate::system::toast_window::quick_toast_with_id(
                        &app,
                        &format!("controller-battery-low:{}", pad.slot),
                        &title,
                        &body,
                    );
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(POLL_SECS));
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(slot: u8, level: Option<BatteryLevel>) -> ControllerBattery {
        ControllerBattery {
            slot,
            source: if level.is_some() { PowerSource::Battery } else { PowerSource::Wired },
            level,
            percent: level.map(BatteryLevel::percent),
        }
    }

    #[test]
    fn maps_xinput_battery_bytes() {
        assert_eq!(from_xinput(0, 0, 3), None, "disconnected slot");
        assert_eq!(from_xinput(1, 1, 0).map(|p| (p.source, p.level)), Some((PowerSource::Wired, None)));
        let nimh = from_xinput(2, 3, 1).unwrap();
        assert_eq!((nimh.source, nimh.level, nimh.percent), (PowerSource::Battery, Some(BatteryLevel::Low), Some(25)));
        assert_eq!(from_xinput(3, 2, 3).unwrap().level, Some(BatteryLevel::Full));
        assert_eq!(from_xinput(0, 0xFF, 0).unwrap().source, PowerSource::Unknown);
    }

    #[test]
    fn warns_once_per_drop() {
        let medium = [pad(0, Some(BatteryLevel::Medium))];
        let low = [pad(0, Some(BatteryLevel::Low))];
        let empty = [pad(0, Some(BatteryLevel::Empty))];
        assert_eq!(newly_low(&medium, &low).len(), 1);
        assert!(newly_low(&low, &low).is_empty(), "staying low stays quiet");
        assert_eq!(newly_low(&low, &empty).len(), 1, "last call when it empties");
        assert!(newly_low(&empty, &empty).is_empty());
        assert_eq!(newly_low(&[], &low).len(), 1, "connected already low");
        assert!(newly_low(&[], &[pad(1, None)]).is_empty(), "wired never warns");
    }

    #[test]
    fn serialises_for_the_frontend() {
        let json = serde_json::to_string(&pad(0, Some(BatteryLevel::Low))).unwrap();
        assert_eq!(json, r#"{"slot":0,"source":"battery","level":"low","percent":25}"#);
    }
}
