use crate::db::Database;
use crate::models::DashNotification;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use tauri::Emitter;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowsNotifBridgeStatus {
    pub windows_toasts_enabled: bool,
    pub focus_assist_active: bool,
    pub bridge_available: bool,
}

#[derive(Debug)]
pub struct DashNotificationRateLimiter {
    max_per_window: usize,
    window_ms: i64,
    dedup_cooldown_ms: i64,
    recent_timestamps: VecDeque<i64>,
    last_by_key: HashMap<String, i64>,
}

impl DashNotificationRateLimiter {
    pub fn new(max_per_window: usize, window_ms: i64, dedup_cooldown_ms: i64) -> Self {
        Self {
            max_per_window: max_per_window.max(1),
            window_ms: window_ms.max(100),
            dedup_cooldown_ms: dedup_cooldown_ms.max(0),
            recent_timestamps: VecDeque::new(),
            last_by_key: HashMap::new(),
        }
    }

    pub fn check_and_record(&mut self, dedup_key: &str, now_ms: i64) -> bool {
        let cutoff = now_ms - self.window_ms;
        while let Some(&front) = self.recent_timestamps.front() {
            if front < cutoff {
                self.recent_timestamps.pop_front();
            } else {
                break;
            }
        }

        if let Some(&last) = self.last_by_key.get(dedup_key) {
            if now_ms - last < self.dedup_cooldown_ms {
                return false;
            }
        }

        if self.recent_timestamps.len() >= self.max_per_window {
            return false;
        }

        self.recent_timestamps.push_back(now_ms);
        self.last_by_key.insert(dedup_key.to_string(), now_ms);

        if self.last_by_key.len() > 256 {
            let stale_cutoff = now_ms - (self.dedup_cooldown_ms.max(self.window_ms) * 2);
            self.last_by_key.retain(|_, ts| *ts >= stale_cutoff);
        }

        true
    }

    pub fn reset(&mut self) {
        self.recent_timestamps.clear();
        self.last_by_key.clear();
    }
}

impl Default for DashNotificationRateLimiter {
    fn default() -> Self {
        Self::new(5, 10_000, 4_000)
    }
}

pub struct NotificationHub {
    limiter: Mutex<DashNotificationRateLimiter>,
}

impl NotificationHub {
    pub fn new() -> Self {
        Self {
            limiter: Mutex::new(DashNotificationRateLimiter::default()),
        }
    }

    pub fn with_limits(max_per_window: usize, window_ms: i64, dedup_cooldown_ms: i64) -> Self {
        Self {
            limiter: Mutex::new(DashNotificationRateLimiter::new(
                max_per_window,
                window_ms,
                dedup_cooldown_ms,
            )),
        }
    }

    /// Persists the notification to SQLite and, if allowed by DND/rate-limits,
    /// emits `"dash-notification"` to all Tauri windows (main + overlay).
    /// Returns `Ok(true)` if a live toast was emitted, `Ok(false)` if suppressed/rate-limited.
    pub fn publish(
        &self,
        db: &Database,
        app: Option<&tauri::AppHandle>,
        notif: DashNotification,
        do_not_disturb: bool,
        notifications_enabled: bool,
    ) -> Result<bool> {
        db.push_notification(&notif)?;

        let is_critical = notif.kind == "system_critical" || notif.kind == "netplay_invite";
        if !notifications_enabled && !is_critical {
            return Ok(false);
        }
        if do_not_disturb && !is_critical {
            return Ok(false);
        }

        let dedup_key = format!(
            "{}:{}:{}",
            notif.kind,
            notif.title.trim(),
            notif.body.trim()
        );
        let allowed = {
            let mut guard = self.limiter.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.check_and_record(&dedup_key, notif.timestamp)
        };

        if !allowed {
            return Ok(false);
        }

        if let Some(handle) = app {
            let _ = handle.emit("dash-notification", &notif);
        }
        Ok(true)
    }

    pub fn list(&self, db: &Database, limit: usize) -> Result<Vec<DashNotification>> {
        db.list_notifications(limit)
    }

    pub fn mark_all_read(&self, db: &Database) -> Result<()> {
        db.mark_all_notifications_read()
    }
}

impl Default for NotificationHub {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
fn read_hkcu_dword(subkey: &str, value_name: &str) -> Option<u32> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
        REG_VALUE_TYPE,
    };

    let wide_subkey: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let wide_value: Vec<u16> = value_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let mut hkey = HKEY::default();
    let err = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wide_subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if err != ERROR_SUCCESS {
        return None;
    }

    let mut val: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let mut reg_type = REG_VALUE_TYPE::default();
    let qerr = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wide_value.as_ptr()),
            None,
            Some(&mut reg_type),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }

    if qerr == ERROR_SUCCESS {
        Some(val)
    } else {
        None
    }
}

/// Reads Windows toast notification state cleanly without elevated permissions.
pub fn read_windows_toast_status() -> WindowsNotifBridgeStatus {
    #[cfg(windows)]
    {
        let toasts_enabled = read_hkcu_dword(
            r"Software\Microsoft\Windows\CurrentVersion\PushNotifications",
            "ToastEnabled",
        )
        .map(|v| v != 0)
        .unwrap_or(true);

        let global_toasts = read_hkcu_dword(
            r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings",
            "NOC_GLOBAL_SETTING_TOASTS_ENABLED",
        )
        .map(|v| v != 0)
        .unwrap_or(true);

        let quiet_hours = read_hkcu_dword(
            r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings",
            "NOC_GLOBAL_SETTING_SUPRESS_TOASTS_WHILE_DUPLICATING",
        )
        .unwrap_or(0);

        let wpndb_exists = dirs::data_local_dir()
            .map(|d| {
                d.join("Microsoft")
                    .join("Windows")
                    .join("Notifications")
                    .join("wpndatabase.db")
                    .exists()
            })
            .unwrap_or(false);

        WindowsNotifBridgeStatus {
            windows_toasts_enabled: toasts_enabled && global_toasts,
            focus_assist_active: !global_toasts || quiet_hours == 2,
            bridge_available: wpndb_exists,
        }
    }
    #[cfg(not(windows))]
    {
        WindowsNotifBridgeStatus {
            windows_toasts_enabled: false,
            focus_assist_active: false,
            bridge_available: false,
        }
    }
}

/// Reads recent Windows toast notifications from the local user's notification store
/// without requiring admin elevation. Fails gracefully to an empty list if locked.
pub fn read_recent_windows_toasts(limit: usize) -> Vec<DashNotification> {
    let Some(local_app_data) = dirs::data_local_dir() else {
        return Vec::new();
    };
    let db_path = local_app_data
        .join("Microsoft")
        .join("Windows")
        .join("Notifications")
        .join("wpndatabase.db");
    if !db_path.exists() {
        return Vec::new();
    }

    // Copy to a temporary file so we never contend with Windows Push Notification Service locks.
    let tmp_copy = std::env::temp_dir().join(format!(
        "friendo_wpn_snapshot_{}.db",
        std::process::id()
    ));
    if std::fs::copy(&db_path, &tmp_copy).is_err() {
        return Vec::new();
    }

    let result = parse_wpn_database(&tmp_copy, limit);
    let _ = std::fs::remove_file(&tmp_copy);
    result.unwrap_or_default()
}

fn parse_wpn_database(path: &std::path::Path, limit: usize) -> Result<Vec<DashNotification>> {
    use rusqlite::{Connection, OpenFlags};

    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut stmt = conn.prepare(
        "SELECT n.Id, h.PrimaryId, n.ArrivalTime, n.Payload
         FROM Notification n
         LEFT JOIN NotificationHandler h ON n.HandlerId = h.RecordId
         WHERE n.Type = 'toast'
         ORDER BY n.ArrivalTime DESC
         LIMIT ?1",
    )?;

    let mut out = Vec::new();
    let rows = stmt.query_map([limit as i64], |r| {
        let id: i64 = r.get(0)?;
        let app_id: Option<String> = r.get(1)?;
        let arrival: i64 = r.get(2)?;
        let payload: Option<Vec<u8>> = r.get(3)?;
        Ok((id, app_id, arrival, payload))
    })?;

    for row in rows.flatten() {
        let (id, app_id, arrival_filetime, payload_bytes) = row;
        let Some(bytes) = payload_bytes else {
            continue;
        };
        let Ok(xml) = String::from_utf8(bytes) else {
            continue;
        };
        let (title, body) = extract_toast_xml_texts(&xml);
        if title.is_empty() && body.is_empty() {
            continue;
        }
        // Windows FILETIME (100ns ticks since 1601-01-01) -> Unix ms
        let unix_ms = if arrival_filetime > 116_444_736_000_000_000 {
            (arrival_filetime - 116_444_736_000_000_000) / 10_000
        } else {
            chrono::Utc::now().timestamp_millis()
        };
        let source_app = app_id.map(|s| simplify_app_id(&s));
        out.push(DashNotification {
            id: format!("win_toast:{id}"),
            kind: "windows".into(),
            title: if title.is_empty() {
                source_app
                    .clone()
                    .unwrap_or_else(|| "Windows".to_string())
            } else {
                title
            },
            body,
            source_app,
            chirper_id: None,
            icon_url: None,
            timestamp: unix_ms,
            read: false,
        });
    }
    Ok(out)
}

pub fn extract_toast_xml_texts(xml: &str) -> (String, String) {
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return (String::new(), String::new());
    };
    let mut texts: Vec<String> = Vec::new();
    for node in doc.descendants() {
        if node.has_tag_name("text") {
            if let Some(t) = node.text() {
                let cleaned = t.trim();
                if !cleaned.is_empty() {
                    texts.push(cleaned.to_string());
                }
            }
        }
    }
    let title = texts.first().cloned().unwrap_or_default();
    let body = if texts.len() > 1 {
        texts[1..].join(" — ")
    } else {
        String::new()
    };
    (title, body)
}

fn simplify_app_id(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if lower.contains("discord") {
        return "Discord".into();
    }
    if lower.contains("steam") {
        return "Steam".into();
    }
    if lower.contains("whatsapp") {
        return "WhatsApp".into();
    }
    if lower.contains("xbox") || lower.contains("gamingapp") {
        return "Xbox".into();
    }
    if lower.contains("spotify") {
        return "Spotify".into();
    }
    raw.rsplit(['\\', '!', '.'])
        .find(|seg| !seg.is_empty())
        .unwrap_or(raw)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limiter_blocks_bursts_and_duplicates() {
        let mut limiter = DashNotificationRateLimiter::new(3, 10_000, 4_000);
        assert!(limiter.check_and_record("trophy:1", 1_000));
        // Duplicate within cooldown blocked
        assert!(!limiter.check_and_record("trophy:1", 2_500));
        // Distinct keys allowed up to burst limit (3)
        assert!(limiter.check_and_record("trophy:2", 2_600));
        assert!(limiter.check_and_record("trophy:3", 2_700));
        // 4th event within 10s window blocked
        assert!(!limiter.check_and_record("trophy:4", 2_800));
        // After window expires, allowed again
        assert!(limiter.check_and_record("trophy:1", 12_000));
    }

    #[test]
    fn notification_hub_respects_dnd_while_persisting_history() {
        let tmp = std::env::temp_dir().join(format!("friendo_notif_test_{}", uuid::Uuid::new_v4()));
        let db = Database::open(&tmp).unwrap();
        let hub = NotificationHub::new();

        let notif = DashNotification {
            id: "n1".into(),
            kind: "friend_online".into(),
            title: "Sora ficou online".into(),
            body: "Jogando Chrono Trigger".into(),
            source_app: Some("Friendo Voice".into()),
            chirper_id: Some("sora".into()),
            icon_url: None,
            timestamp: 100_000,
            read: false,
        };

        // Suppressed under Do Not Disturb, but still saved to SQLite history
        let emitted = hub.publish(&db, None, notif.clone(), true, true).unwrap();
        assert!(!emitted);
        let history = hub.list(&db, 10).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, "n1");

        // Normal publish allowed
        let notif2 = DashNotification {
            id: "n2".into(),
            title: "Conquista desbloqueada".into(),
            ..notif
        };
        let emitted2 = hub.publish(&db, None, notif2, false, true).unwrap();
        assert!(emitted2);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn extract_toast_xml_parses_windows_toast() {
        let xml = r#"<toast><visual><binding template="ToastGeneric"><text>Steam</text><text>Amigo entrou em Counter-Strike 2</text></binding></visual></toast>"#;
        let (title, body) = extract_toast_xml_texts(xml);
        assert_eq!(title, "Steam");
        assert_eq!(body, "Amigo entrou em Counter-Strike 2");
    }
}
