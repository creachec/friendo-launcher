use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use std::sync::Mutex;

/// Default Friendo Launcher Discord Application ID for local Rich Presence IPC.
pub const DEFAULT_DISCORD_APP_ID: &str = "1361001880222302288";

struct DiscordRpcInner {
    client_id: String,
    client: Option<DiscordIpcClient>,
    connected: bool,
    enabled: bool,
}

/// Thread-safe lazy Discord IPC Rich Presence manager.
/// Never panics or errors loudly if Discord is not running locally.
pub struct DiscordRpcManager {
    inner: Mutex<DiscordRpcInner>,
}

impl DiscordRpcManager {
    pub fn new(client_id: impl Into<String>) -> Self {
        Self {
            inner: Mutex::new(DiscordRpcInner {
                client_id: client_id.into(),
                client: None,
                connected: false,
                enabled: true,
            }),
        }
    }

    pub fn default_client() -> Self {
        Self::new(DEFAULT_DISCORD_APP_ID)
    }

    pub fn set_enabled(&self, enabled: bool) {
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.enabled = enabled;
        if !enabled {
            Self::disconnect_locked(&mut guard);
        }
    }

    pub fn set_client_id(&self, client_id: impl Into<String>) {
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let next = client_id.into();
        if !next.trim().is_empty() && next != guard.client_id {
            Self::disconnect_locked(&mut guard);
            guard.client_id = next;
        }
    }

    pub fn is_connected(&self) -> bool {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).connected
    }

    fn ensure_connected_locked(inner: &mut DiscordRpcInner) -> bool {
        if !inner.enabled {
            return false;
        }
        if inner.connected && inner.client.is_some() {
            return true;
        }

        let mut client = match DiscordIpcClient::new(&inner.client_id) {
            Ok(c) => c,
            Err(_) => {
                inner.connected = false;
                inner.client = None;
                return false;
            }
        };

        if client.connect().is_ok() {
            inner.client = Some(client);
            inner.connected = true;
            true
        } else {
            inner.client = None;
            inner.connected = false;
            false
        }
    }

    fn disconnect_locked(inner: &mut DiscordRpcInner) {
        if let Some(mut client) = inner.client.take() {
            let _ = client.clear_activity();
            let _ = client.close();
        }
        inner.connected = false;
    }

    pub fn set_playing(&self, title: &str, details: &str, start_ts: Option<i64>) -> bool {
        let title_owned = title.trim().to_string();
        let details_owned = details.trim().to_string();
        let start = start_ts.unwrap_or_else(|| chrono::Utc::now().timestamp());

        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !Self::ensure_connected_locked(&mut guard) {
            return false;
        }

        let build_payload = || {
            let mut act = activity::Activity::new()
                .activity_type(activity::ActivityType::Playing)
                .details(&title_owned)
                .timestamps(activity::Timestamps::new().start(start))
                .assets(
                    activity::Assets::new()
                        .large_image("friendo_launcher")
                        .large_text("Friendo Launcher"),
                );
            if !details_owned.is_empty() {
                act = act.state(&details_owned);
            }
            act
        };

        let ok = guard
            .client
            .as_mut()
            .map(|c| c.set_activity(build_payload()).is_ok())
            .unwrap_or(false);
        if ok {
            return true;
        }

        Self::disconnect_locked(&mut guard);
        if !Self::ensure_connected_locked(&mut guard) {
            return false;
        }
        let retry_ok = guard
            .client
            .as_mut()
            .map(|c| c.set_activity(build_payload()).is_ok())
            .unwrap_or(false);
        if !retry_ok {
            Self::disconnect_locked(&mut guard);
        }
        retry_ok
    }

    pub fn set_listening(&self, track: &str, artist: &str) -> bool {
        let track_owned = track.trim().to_string();
        let artist_owned = artist.trim().to_string();

        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !Self::ensure_connected_locked(&mut guard) {
            return false;
        }

        let build_payload = || {
            let mut act = activity::Activity::new()
                .activity_type(activity::ActivityType::Listening)
                .details(&track_owned);
            if !artist_owned.is_empty() {
                act = act.state(&artist_owned);
            }
            act
        };

        let ok = guard
            .client
            .as_mut()
            .map(|c| c.set_activity(build_payload()).is_ok())
            .unwrap_or(false);
        if !ok {
            Self::disconnect_locked(&mut guard);
        }
        ok
    }

    pub fn set_browsing(&self, status: &str) -> bool {
        let status_owned = if status.trim().is_empty() {
            "Explorando a biblioteca no XMB".to_string()
        } else {
            status.trim().to_string()
        };

        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !Self::ensure_connected_locked(&mut guard) {
            return false;
        }

        let build_payload = || {
            activity::Activity::new()
                .activity_type(activity::ActivityType::Playing)
                .details("Friendo Launcher")
                .state(&status_owned)
        };

        let ok = guard
            .client
            .as_mut()
            .map(|c| c.set_activity(build_payload()).is_ok())
            .unwrap_or(false);
        if !ok {
            Self::disconnect_locked(&mut guard);
        }
        ok
    }

    pub fn clear(&self) {
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(client) = guard.client.as_mut() {
            let _ = client.clear_activity();
        }
    }

    pub fn disconnect(&self) {
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Self::disconnect_locked(&mut guard);
    }
}

impl Default for DiscordRpcManager {
    fn default() -> Self {
        Self::default_client()
    }
}

impl Drop for DiscordRpcManager {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.inner.lock() {
            Self::disconnect_locked(&mut guard);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discord_rpc_manager_is_send_sync_and_safe_when_disabled() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<DiscordRpcManager>();

        let mgr = DiscordRpcManager::default_client();
        mgr.set_enabled(false);
        assert!(!mgr.set_playing("Hades II", "Steam", None));
        assert!(!mgr.set_browsing("No XMB"));
        mgr.clear();
        assert!(!mgr.is_connected());
    }
}
