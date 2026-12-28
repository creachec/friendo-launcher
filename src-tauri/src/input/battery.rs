//! Controller battery: XInput (`XInputGetBatteryInformation`) + Windows
//! Bluetooth Battery Service (`DEVPKEY_Bluetooth_Battery` via `CfgMgr32`).
//!
//! A background thread reads connected controllers every [`POLL_SECS`] seconds,
//! emits `controller-battery` to every window when something changes, and shows
//! one quick toast (launcher, HUD or the toast window over a game) when a
//! wireless pad drops to low or empty.

use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// How often the slots are read. Battery levels change slowly, so a slow poll
/// is enough and costs nothing.
pub const POLL_SECS: u64 = 30;

/// What powers the pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PowerSource {
    /// USB cable or 2.4 GHz XInput dongle that emulates a wired Xbox 360 pad.
    Wired,
    /// AA/rechargeable battery (XInput wireless or Bluetooth Battery Service).
    Battery,
    /// Connected, but Windows can't tell (some third-party pads).
    Unknown,
}

/// Coarse battery steps used for icons and low-battery warnings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BatteryLevel {
    Empty,
    Low,
    Medium,
    Full,
}

impl BatteryLevel {
    /// Rough percentage for coarse XInput readings.
    pub fn percent(self) -> u8 {
        match self {
            BatteryLevel::Empty => 5,
            BatteryLevel::Low => 25,
            BatteryLevel::Medium => 60,
            BatteryLevel::Full => 100,
        }
    }

    pub fn from_exact_percent(pct: u8) -> Self {
        match pct {
            0..=10 => BatteryLevel::Empty,
            11..=25 => BatteryLevel::Low,
            26..=65 => BatteryLevel::Medium,
            _ => BatteryLevel::Full,
        }
    }

    pub fn is_low(self) -> bool {
        matches!(self, BatteryLevel::Empty | BatteryLevel::Low)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControllerBattery {
    /// Player slot, 0 to 3 (player 1 to 4).
    pub slot: u8,
    pub source: PowerSource,
    /// `None` when wired or unknown.
    pub level: Option<BatteryLevel>,
    pub percent: Option<u8>,
    /// Optional friendly device name (e.g. Bluetooth controller name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// True when `percent` is an exact 0–100% telemetry reading (e.g. Bluetooth BAS)
    /// rather than XInput's coarse 4-step estimate.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exact_percent: bool,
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
        name: None,
        exact_percent: false,
    })
}

/// Maps a Windows Bluetooth Battery Service percentage (`0..=100`).
pub fn from_bluetooth_percent(slot: u8, percent: u8, name: Option<String>) -> ControllerBattery {
    let pct = percent.min(100);
    ControllerBattery {
        slot,
        source: PowerSource::Battery,
        level: Some(BatteryLevel::from_exact_percent(pct)),
        percent: Some(pct),
        name: name.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        exact_percent: true,
    }
}

/// One physical Bluetooth controller reading discovered via Windows PnP (`CfgMgr32`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothBattery {
    pub name: Option<String>,
    pub percent: u8,
    /// True only when this physical Bluetooth device's PnP container (`DEVPKEY_Device_ContainerId`)
    /// also exposes an active XInput (`IG_`) interface, proving it corresponds to an XInput slot.
    pub is_xinput: bool,
}

/// Merges XInput readings with Windows Bluetooth controller battery readings without duplicating.
///
/// - Only Bluetooth devices proven to belong to an XInput PnP container (`is_xinput == true`,
///   e.g. Xbox Wireless over Bluetooth) upgrade an unmatched coarse XInput `Battery`/`Unknown` slot.
/// - Non-XInput Bluetooth controllers (DualSense, DualShock 4, Switch Pro, etc.) never overwrite
///   an XInput slot and are appended to free slots up to slot 3.
pub fn merge_readings(
    mut xinput: Vec<ControllerBattery>,
    bluetooth: Vec<BluetoothBattery>,
) -> Vec<ControllerBattery> {
    let mut remaining = Vec::new();
    for bt in bluetooth {
        let pct = bt.percent.min(100);
        let clean_name = bt.name.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        if bt.is_xinput {
            if let Some(pad) = xinput
                .iter_mut()
                .find(|p| matches!(p.source, PowerSource::Battery | PowerSource::Unknown) && !p.exact_percent)
            {
                pad.source = PowerSource::Battery;
                pad.level = Some(BatteryLevel::from_exact_percent(pct));
                pad.percent = Some(pct);
                pad.exact_percent = true;
                if pad.name.is_none() {
                    pad.name = clean_name;
                }
                continue;
            }
        }
        remaining.push((clean_name, pct));
    }
    for (name, pct) in remaining {
        let next_slot = (0..4u8).find(|s| !xinput.iter().any(|p| p.slot == *s));
        let Some(slot) = next_slot else { break };
        xinput.push(from_bluetooth_percent(slot, pct, name));
    }
    xinput.sort_by_key(|p| p.slot);
    xinput
}

/// True when a Windows PnP friendly name / description looks like a game controller
/// (and NOT headphones, headsets, mice or keyboards that also expose Bluetooth battery).
pub fn looks_like_gamepad_name(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    if low.is_empty() {
        return false;
    }
    if [
        "headset", "headphone", "earbud", "airpods", "buds", "fone", "mouse", "keyboard",
        "teclado", "speaker", "audio", "hands-free", "watch", "pen", "stylus",
    ]
    .iter()
    .any(|bad| low.contains(bad))
    {
        return false;
    }
    [
        "controller", "gamepad", "xbox", "dualshock", "dualsense", "wireless controller",
        "pro controller", "joy-con", "joycon", "8bitdo", "gamesir", "flydigi", "gulikit",
        "stadia", "luna", "switch", "controle", "joystick", "xinput", "hori", "powera",
        "nacon", "scuf", "razer wolverine", "logitech f", "mach", "vader", "apex",
        "cyclone", "nova lite", "tarantula",
    ]
    .iter()
    .any(|good| low.contains(good))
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
    let who = pad
        .name
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            crate::i18n::msg_params("battery.controller", serde_json::json!({ "slot": pad.slot + 1 }))
        });
    let exact_pct = if pad.exact_percent { pad.percent } else { None };
    match (pad.level, exact_pct) {
        (Some(BatteryLevel::Empty), Some(percent)) => (
            crate::i18n::msg("toast.battery.emptyTitle"),
            crate::i18n::msg_params(
                "toast.battery.emptyBodyPct",
                serde_json::json!({ "name": who, "percent": percent }),
            ),
        ),
        (Some(BatteryLevel::Empty), None) => (
            crate::i18n::msg("toast.battery.emptyTitle"),
            crate::i18n::msg_params("toast.battery.emptyBody", serde_json::json!({ "name": who })),
        ),
        (_, Some(percent)) => (
            crate::i18n::msg("toast.battery.lowTitle"),
            crate::i18n::msg_params(
                "toast.battery.lowBodyActionPct",
                serde_json::json!({ "name": who, "percent": percent }),
            ),
        ),
        (_, None) => (
            crate::i18n::msg("toast.battery.lowTitle"),
            crate::i18n::msg_params("toast.battery.lowBodyAction", serde_json::json!({ "name": who })),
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

/// Extracts a stable physical Bluetooth address token (12 hex digits after `DEV_` or `&`)
/// from a Windows PnP InstanceId as fallback when `DEVPKEY_Device_ContainerId` is absent.
fn extract_bt_address_key(instance_id_upper: &str) -> Option<String> {
    if let Some(pos) = instance_id_upper.find("DEV_") {
        let rest = &instance_id_upper[pos + 4..];
        let hex: String = rest.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
        if hex.len() == 12 {
            return Some(format!("bt:{hex}"));
        }
    }
    for seg in instance_id_upper.split(['\\', '&', '_']) {
        if seg.len() == 12 && seg.chars().all(|c| c.is_ascii_hexdigit()) && seg != "000000000000" {
            return Some(format!("bt:{seg}"));
        }
    }
    None
}

#[cfg(windows)]
fn read_bluetooth_gamepads() -> Vec<BluetoothBattery> {
    use windows::core::{GUID, PCWSTR};
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_DevNode_PropertyW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW,
        CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_PRESENT, CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
    };
    use windows::Win32::Devices::Properties::{
        DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_Device_ContainerId,
        DEVPKEY_Device_FriendlyName, DEVPROPKEY, DEVPROPTYPE, DEVPROP_TYPE_BYTE,
        DEVPROP_TYPE_GUID, DEVPROP_TYPE_STRING,
    };

    // Windows DEVPKEY_Bluetooth_Battery = {104EA319-6EE2-4701-BD47-8DDBF425BBE5}, pid 2
    const DEVPKEY_BLUETOOTH_BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_values(
            0x104EA319,
            0x6EE2,
            0x4701,
            [0xBD, 0x47, 0x8D, 0xDB, 0xF4, 0x25, 0xBB, 0xE5],
        ),
        pid: 2,
    };

    fn read_prop_guid(devinst: u32, key: &DEVPROPKEY) -> Option<[u8; 16]> {
        let mut prop_type = DEVPROPTYPE::default();
        let mut val = [0u8; 16];
        let mut size = 16u32;
        let rc = unsafe {
            CM_Get_DevNode_PropertyW(
                devinst,
                key,
                &mut prop_type,
                Some(val.as_mut_ptr()),
                &mut size,
                0,
            )
        };
        if rc == CR_SUCCESS && prop_type == DEVPROP_TYPE_GUID && size == 16 && val != [0u8; 16] {
            Some(val)
        } else {
            None
        }
    }

    fn read_prop_string(devinst: u32, key: &DEVPROPKEY) -> Option<String> {
        let mut prop_type = DEVPROPTYPE::default();
        let mut size = 0u32;
        let _ = unsafe {
            CM_Get_DevNode_PropertyW(devinst, key, &mut prop_type, None, &mut size, 0)
        };
        if !(2..=4096).contains(&size) || prop_type != DEVPROP_TYPE_STRING {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let rc = unsafe {
            CM_Get_DevNode_PropertyW(
                devinst,
                key,
                &mut prop_type,
                Some(buf.as_mut_ptr()),
                &mut size,
                0,
            )
        };
        if rc != CR_SUCCESS || prop_type != DEVPROP_TYPE_STRING {
            return None;
        }
        let wide: Vec<u16> = buf
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&w| w != 0)
            .collect();
        let text = String::from_utf16_lossy(&wide).trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    fn read_prop_byte(devinst: u32, key: &DEVPROPKEY) -> Option<u8> {
        let mut prop_type = DEVPROPTYPE::default();
        let mut val = 0u8;
        let mut size = 1u32;
        let rc = unsafe {
            CM_Get_DevNode_PropertyW(
                devinst,
                key,
                &mut prop_type,
                Some(&mut val as *mut u8),
                &mut size,
                0,
            )
        };
        if rc == CR_SUCCESS && prop_type == DEVPROP_TYPE_BYTE && val <= 100 {
            Some(val)
        } else {
            None
        }
    }

    let mut len = 0u32;
    let rc = unsafe {
        CM_Get_Device_ID_List_SizeW(&mut len, PCWSTR::null(), CM_GETIDLIST_FILTER_PRESENT)
    };
    if rc != CR_SUCCESS || len == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u16; len as usize];
    let rc = unsafe {
        CM_Get_Device_ID_ListW(PCWSTR::null(), &mut buf, CM_GETIDLIST_FILTER_PRESENT)
    };
    if rc != CR_SUCCESS {
        return Vec::new();
    }

    // First pass: collect PnP ContainerIds of present XInput interfaces (`&IG_` / `XINPUT`)
    // so Bluetooth devices are only merged with XInput when physically proven to share a container.
    let mut xinput_containers = std::collections::HashSet::<[u8; 16]>::new();
    for slice in buf.split(|&c| c == 0) {
        if slice.is_empty() {
            break;
        }
        let id_up = String::from_utf16_lossy(slice).to_ascii_uppercase();
        if !(id_up.contains("&IG_") || id_up.starts_with("XINPUT")) {
            continue;
        }
        let mut wide_id: Vec<u16> = slice.to_vec();
        wide_id.push(0);
        let mut devinst = 0u32;
        if unsafe { CM_Locate_DevNodeW(&mut devinst, PCWSTR(wide_id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) } == CR_SUCCESS {
            if let Some(cid) = read_prop_guid(devinst, &DEVPKEY_Device_ContainerId) {
                xinput_containers.insert(cid);
            }
        }
    }

    let mut found = Vec::new();
    let mut seen_devices = std::collections::HashSet::<String>::new();
    for slice in buf.split(|&c| c == 0) {
        if slice.is_empty() {
            break;
        }
        let id = String::from_utf16_lossy(slice);
        let id_up = id.to_ascii_uppercase();
        if !(id_up.starts_with("BTHENUM\\")
            || id_up.starts_with("BTHLE\\")
            || id_up.starts_with("BTHLEDEVICE\\")
            || id_up.starts_with("HID\\{00001812"))
        {
            continue;
        }
        let mut wide_id: Vec<u16> = slice.to_vec();
        wide_id.push(0);
        let mut devinst = 0u32;
        let rc = unsafe {
            CM_Locate_DevNodeW(&mut devinst, PCWSTR(wide_id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL)
        };
        if rc != CR_SUCCESS {
            continue;
        }
        let Some(pct) = read_prop_byte(devinst, &DEVPKEY_BLUETOOTH_BATTERY) else {
            continue;
        };
        let name = read_prop_string(devinst, &DEVPKEY_Device_FriendlyName)
            .or_else(|| read_prop_string(devinst, &DEVPKEY_Device_BusReportedDeviceDesc));
        let Some(ref dev_name) = name else {
            continue;
        };
        if !looks_like_gamepad_name(dev_name) {
            continue;
        }
        // Deduplicate multiple PnP interfaces of the SAME physical controller by ContainerId
        // (or Bluetooth MAC address), never by FriendlyName (two identical controllers both survive).
        let container_id = read_prop_guid(devinst, &DEVPKEY_Device_ContainerId);
        let dedup_key = if let Some(cid) = container_id {
            format!("cid:{cid:02x?}")
        } else if let Some(bt_addr) = extract_bt_address_key(&id_up) {
            bt_addr
        } else {
            format!("id:{id_up}")
        };
        if seen_devices.insert(dedup_key) {
            let is_xinput = container_id.is_some_and(|cid| xinput_containers.contains(&cid));
            found.push(BluetoothBattery { name, percent: pct, is_xinput });
        }
    }
    found
}

#[cfg(windows)]
fn read_all() -> Vec<ControllerBattery> {
    use windows::Win32::UI::Input::XboxController::{
        XInputGetBatteryInformation, BATTERY_DEVTYPE_GAMEPAD, XINPUT_BATTERY_INFORMATION,
    };
    let mut xinput = Vec::new();
    for slot in 0..4u8 {
        let mut info = XINPUT_BATTERY_INFORMATION::default();
        // ERROR_SUCCESS (0) only when a pad is connected in this slot.
        let rc = unsafe { XInputGetBatteryInformation(slot as u32, BATTERY_DEVTYPE_GAMEPAD, &mut info) };
        if rc != 0 {
            continue;
        }
        if let Some(pad) = from_xinput(slot, info.BatteryType.0, info.BatteryLevel.0) {
            xinput.push(pad);
        }
    }
    let bluetooth = read_bluetooth_gamepads();
    merge_readings(xinput, bluetooth)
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
            name: None,
            exact_percent: false,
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
    fn maps_bluetooth_percentage_and_merges_without_duplicates() {
        let bt = from_bluetooth_percent(0, 18, Some("DualSense Wireless Controller".into()));
        assert_eq!(bt.level, Some(BatteryLevel::Low));
        assert_eq!(bt.percent, Some(18));
        assert!(bt.exact_percent);

        // Upgrades coarse XInput battery ONLY when the Bluetooth device is proven XInput.
        let merged = merge_readings(
            vec![pad(0, Some(BatteryLevel::Medium))],
            vec![BluetoothBattery {
                name: Some("Xbox Wireless Controller".into()),
                percent: 73,
                is_xinput: true,
            }],
        );
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].percent, Some(73));
        assert_eq!(merged[0].level, Some(BatteryLevel::Full));
        assert!(merged[0].exact_percent);
        assert_eq!(merged[0].name.as_deref(), Some("Xbox Wireless Controller"));

        // Non-XInput Bluetooth pad (e.g. DualSense) NEVER overwrites an Xbox XInput wireless pad.
        let merged_mixed = merge_readings(
            vec![pad(0, Some(BatteryLevel::Medium))],
            vec![BluetoothBattery {
                name: Some("DualSense Wireless Controller".into()),
                percent: 42,
                is_xinput: false,
            }],
        );
        assert_eq!(merged_mixed.len(), 2);
        assert_eq!(merged_mixed[0].slot, 0);
        assert_eq!(merged_mixed[0].percent, Some(60));
        assert!(!merged_mixed[0].exact_percent);
        assert_eq!(merged_mixed[1].slot, 1);
        assert_eq!(merged_mixed[1].percent, Some(42));
        assert_eq!(merged_mixed[1].name.as_deref(), Some("DualSense Wireless Controller"));

        // Two Bluetooth controllers with the same friendly name both get their own slots.
        let merged_two = merge_readings(
            vec![],
            vec![
                BluetoothBattery { name: Some("DualSense Wireless Controller".into()), percent: 80, is_xinput: false },
                BluetoothBattery { name: Some("DualSense Wireless Controller".into()), percent: 20, is_xinput: false },
            ],
        );
        assert_eq!(merged_two.len(), 2);
        assert_eq!((merged_two[0].slot, merged_two[0].percent), (0, Some(80)));
        assert_eq!((merged_two[1].slot, merged_two[1].percent), (1, Some(20)));
    }

    #[test]
    fn extracts_bt_address_from_pnp_instance_id() {
        assert_eq!(
            extract_bt_address_key(r"BTHENUM\DEV_AABBCCDDEEFF\8&123456&0&BLUETOOTHDEVICE_AABBCCDDEEFF"),
            Some("bt:AABBCCDDEEFF".into())
        );
        assert_eq!(
            extract_bt_address_key(r"BTHLE\DEV_112233445566\7&1ABC&0&001122334455"),
            Some("bt:112233445566".into())
        );
    }

    #[test]
    fn filters_gamepad_names_and_excludes_audio_peripherals() {
        assert!(looks_like_gamepad_name("Xbox Wireless Controller"));
        assert!(looks_like_gamepad_name("DualSense Wireless Controller"));
        assert!(looks_like_gamepad_name("8BitDo Ultimate 2C"));
        assert!(looks_like_gamepad_name("GameSir-Nova Lite"));
        assert!(!looks_like_gamepad_name("Wireless Stereo Headset"));
        assert!(!looks_like_gamepad_name("Logitech MX Master Mouse"));
        assert!(!looks_like_gamepad_name("Keychron K2 Keyboard"));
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
