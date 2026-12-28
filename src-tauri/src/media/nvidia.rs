//! NVIDIA App instant replay from the HUD.
//!
//! The NVIDIA App runs a local MCP server (`nvidia-app`, Streamable HTTP on
//! 127.0.0.1:13508/mcp) with `nvapp_overlay_capture` (save / toggle instant replay,
//! screenshot, recording) and `nvapp_overlay_get_status`. The HUD uses it first. When the
//! server is not there (older NVIDIA App, feature off) the HUD presses the NVIDIA App's
//! hotkeys instead (Alt+F10 saves, Alt+Shift+F10 toggles). Either way the new clip is
//! then picked up from the video folder and copied into Friendo Screenshots.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

/// The NVIDIA App's local MCP endpoint.
pub const NVIDIA_MCP_URL: &str = "http://127.0.0.1:13508/mcp";
const NOTIF_CACHE_TTL: Duration = Duration::from_secs(10);

/// What the NVIDIA App reports (`nvapp_overlay_get_status`).
#[derive(Debug, Clone, Default, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NvidiaStatus {
    /// The NVIDIA overlay process is running.
    pub running: bool,
    /// Its MCP server answered.
    pub mcp: bool,
    pub instant_replay_on: Option<bool>,
    pub recording: Option<bool>,
    /// Whether the NVIDIA Overlay's own notifications are enabled (`notificationsEnabled`).
    pub notifications_enabled: Option<bool>,
}

fn cached_mcp_session() -> &'static tokio::sync::Mutex<Option<String>> {
    static SID: OnceLock<tokio::sync::Mutex<Option<String>>> = OnceLock::new();
    SID.get_or_init(|| tokio::sync::Mutex::new(None))
}

async fn delete_mcp_session(http: &reqwest::Client, sid: &str) -> bool {
    match http
        .delete(NVIDIA_MCP_URL)
        .header("Mcp-Session-Id", sid)
        .send()
        .await
    {
        Ok(resp) => {
            let status = resp.status();
            let _ = resp.bytes().await;
            status.is_success() || status.as_u16() == 404
        }
        Err(_) => false,
    }
}

/// Minimal Streamable-HTTP MCP client for the NVIDIA App.
/// Closes each session via `DELETE /mcp` immediately after the call so the
/// NVIDIA App's `HttpTransport` never hits `503 Too many active sessions`; if a
/// newer server rejects `DELETE` (405), caches and reuses the single session ID.
pub async fn mcp_call(tool: &str, args: serde_json::Value) -> anyhow::Result<serde_json::Value> {
    use serde_json::json;
    let http = reqwest::Client::builder().timeout(Duration::from_secs(8)).build()?;
    let post = |body: serde_json::Value, sid: Option<&str>| {
        let mut req = http
            .post(NVIDIA_MCP_URL)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .json(&body);
        if let Some(s) = sid {
            req = req.header("Mcp-Session-Id", s);
        }
        req.send()
    };

    let call_body = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":tool,"arguments":args}});

    // Reuse a cached session if an earlier server refused DELETE.
    let reused_sid = cached_mcp_session().lock().await.clone();
    if let Some(sid) = reused_sid {
        if let Ok(res) = post(call_body.clone(), Some(&sid)).await {
            let status = res.status();
            if status.is_success() {
                if let Ok(text) = res.text().await {
                    match parse_mcp_tool_result(&text) {
                        Ok(parsed) => return Ok(parsed),
                        Err(err) if is_session_expired_error(&err.to_string()) => {}
                        // Real tool error (e.g. Instant Replay disabled): never retry side effects.
                        Err(err) => return Err(err),
                    }
                }
            } else if !matches!(status.as_u16(), 400 | 404) {
                anyhow::bail!("NVIDIA App respondeu {status}");
            }
        }
        *cached_mcp_session().lock().await = None;
    }

    let init = post(
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"friendo-launcher","version":"1"}}}),
        None,
    )
    .await?;
    if !init.status().is_success() {
        anyhow::bail!("NVIDIA App respondeu {}", init.status());
    }
    let sid = init
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let _ = init.bytes().await;
    let _ = post(json!({"jsonrpc":"2.0","method":"notifications/initialized"}), sid.as_deref()).await;

    let call_res = post(call_body, sid.as_deref()).await;
    let outcome = match call_res {
        Ok(res) => match res.text().await {
            Ok(text) => parse_mcp_tool_result(&text),
            Err(e) => Err(e.into()),
        },
        Err(e) => Err(e.into()),
    };

    if let Some(s) = sid {
        if !delete_mcp_session(&http, &s).await {
            *cached_mcp_session().lock().await = Some(s);
        }
    }

    outcome
}

fn is_session_expired_error(msg: &str) -> bool {
    let low = msg.to_ascii_lowercase();
    low.contains("session not found")
        || low.contains("expired")
        || low.contains("invalid session")
        || low.contains("missing mcp-session-id")
}

fn parse_mcp_tool_result(text: &str) -> anyhow::Result<serde_json::Value> {
    let value = parse_mcp_body(text)?;
    if let Some(err) = value.get("error") {
        anyhow::bail!("{}", err.get("message").and_then(|m| m.as_str()).unwrap_or("erro do NVIDIA App"));
    }
    let result = value.get("result").cloned().unwrap_or_default();
    if result.get("isError").and_then(|b| b.as_bool()).unwrap_or(false) {
        let msg = result["content"][0]["text"].as_str().unwrap_or("o NVIDIA App recusou").to_string();
        anyhow::bail!(msg);
    }
    Ok(result)
}

/// The JSON-RPC answer, sent as plain JSON or as one SSE `data:` line.
fn parse_mcp_body(text: &str) -> anyhow::Result<serde_json::Value> {
    let t = text.trim();
    if t.starts_with('{') {
        return Ok(serde_json::from_str(t)?);
    }
    for line in t.lines() {
        if let Some(data) = line.strip_prefix("data:") {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(data.trim()) {
                return Ok(v);
            }
        }
    }
    anyhow::bail!("resposta inesperada do NVIDIA App")
}

/// Status through the MCP server (None when it does not answer).
/// Returns `(instant_replay_enabled, recording_active, notifications_enabled)`.
pub async fn mcp_status() -> Option<(bool, bool, Option<bool>)> {
    let r = mcp_call("nvapp_overlay_get_status", serde_json::json!({})).await.ok()?;
    let s = r.get("structuredContent")?;
    Some((
        s.get("instantReplayEnabled")?.as_bool()?,
        s.get("recordingActive").and_then(|b| b.as_bool()).unwrap_or(false),
        s.get("notificationsEnabled").and_then(|b| b.as_bool()),
    ))
}

fn notif_cache() -> &'static Mutex<Option<(Instant, bool)>> {
    static CACHE: OnceLock<Mutex<Option<(Instant, bool)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn update_notif_cache(active: bool) {
    if let Ok(mut guard) = notif_cache().lock() {
        *guard = Some((Instant::now(), active));
    }
}

/// Whether Friendo Launcher should emit its own success toast for an NVIDIA-originated
/// capture (Instant Replay, recording, NVIDIA screenshot).
///
/// The NVIDIA App does not expose a runtime API to toggle its overlay notifications off
/// safely (they live inside NVIDIA Overlay's CEF IndexedDB). When NVIDIA Overlay is running
/// with notifications enabled (or unknown/default-on without MCP), we let ONLY NVIDIA show
/// its toast so the user never sees two notifications at once.
pub fn should_friendo_notify_nvidia_capture(running: bool, notifications_enabled: Option<bool>) -> bool {
    !running || notifications_enabled == Some(false)
}

pub async fn status() -> NvidiaStatus {
    let running = tokio::task::spawn_blocking(nvidia_overlay_running).await.unwrap_or(false);
    let st = match mcp_status().await {
        Some((replay, rec, notifs)) => NvidiaStatus {
            running: true,
            mcp: true,
            instant_replay_on: Some(replay),
            recording: Some(rec),
            notifications_enabled: notifs,
        },
        None => NvidiaStatus {
            running,
            mcp: false,
            instant_replay_on: None,
            recording: None,
            notifications_enabled: None,
        },
    };
    update_notif_cache(!should_friendo_notify_nvidia_capture(st.running, st.notifications_enabled));
    st
}

/// True when NVIDIA Overlay is running and its own capture notifications are active.
/// Uses a short 10s cache so the background clip watcher never blocks on HTTP.
pub fn notifications_active_blocking() -> bool {
    if let Ok(guard) = notif_cache().lock() {
        if let Some((at, active)) = *guard {
            if at.elapsed() < NOTIF_CACHE_TTL {
                return active;
            }
        }
    }
    let running = nvidia_overlay_running();
    if !running {
        update_notif_cache(false);
        return false;
    }
    let probe = || {
        tauri::async_runtime::block_on(async {
            tokio::time::timeout(Duration::from_millis(900), mcp_status())
                .await
                .ok()
                .flatten()
                .and_then(|(_, _, n)| n)
        })
    };
    let notifs = if tokio::runtime::Handle::try_current().is_ok() {
        std::thread::spawn(probe).join().ok().flatten()
    } else {
        probe()
    };
    let active = !should_friendo_notify_nvidia_capture(true, notifs);
    update_notif_cache(active);
    active
}

/// `nvapp_overlay_capture` with the right arguments for an action.
pub fn capture_args(action: ReplayAction, enable: Option<bool>) -> serde_json::Value {
    match action {
        ReplayAction::Save => serde_json::json!({"action": "save_instant_replay"}),
        ReplayAction::Toggle => serde_json::json!({"action": "toggle_instant_replay", "enable": enable.unwrap_or(true)}),
        ReplayAction::Record => serde_json::json!({"action": "toggle_recording", "enable": enable.unwrap_or(true)}),
    }
}

/// NVIDIA App / GeForce Experience processes that own the replay hotkeys.
const NVIDIA_OVERLAY_EXES: &[&str] = &["nvidia overlay.exe", "nvidia app.exe", "nvidia share.exe"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayAction {
    /// Save the last minutes (NVIDIA Alt+F10, AMD Ctrl+Shift+S, Game Bar Win+Alt+G).
    Save,
    /// Turn Instant Replay on or off (NVIDIA Alt+Shift+F10 / MCP).
    Toggle,
    /// Start or stop manual video recording (NVIDIA Alt+F9 / MCP, AMD Ctrl+Shift+R, Game Bar Win+Alt+R).
    Record,
}

impl ReplayAction {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "save" => Some(Self::Save),
            "toggle" => Some(Self::Toggle),
            "record" => Some(Self::Record),
            _ => None,
        }
    }
    /// (alt, shift, virtual-key) of the NVIDIA App's default hotkey.
    pub fn hotkey(self) -> (bool, bool, u16) {
        const VK_F9: u16 = 0x78;
        const VK_F10: u16 = 0x79;
        match self {
            Self::Save => (true, false, VK_F10),
            Self::Toggle => (true, true, VK_F10),
            Self::Record => (true, false, VK_F9),
        }
    }
}

/// Is the NVIDIA App overlay running (without it the hotkeys do nothing)?
pub fn nvidia_overlay_running() -> bool {
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    sys.processes().values().any(|p| {
        let name = p.name().to_string_lossy().to_lowercase();
        NVIDIA_OVERLAY_EXES.contains(&name.as_str())
    })
}

/// Presses the NVIDIA App action's default hotkey.
pub fn send_hotkey(action: ReplayAction) -> anyhow::Result<()> {
    let (alt, shift, vk) = action.hotkey();
    send_combo(false, alt, shift, false, vk)
}

/// Presses an arbitrary global keyboard shortcut via Win32 `SendInput`.
pub fn send_combo(ctrl: bool, alt: bool, shift: bool, win: bool, vk: u16) -> anyhow::Result<()> {
    platform::press(ctrl, alt, shift, win, vk)
}

/// The newest video file written after `since` under `dirs` (depth 3), once its size
/// stops changing. NVIDIA writes the clip a few seconds after the hotkey.
pub fn wait_for_new_clip(dirs: &[PathBuf], since: SystemTime, timeout: Duration) -> Option<PathBuf> {
    let deadline = Instant::now() + timeout;
    let mut candidate: Option<(PathBuf, u64)> = None;
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(700));
        let newest = newest_video_since(dirs, since);
        match (newest, &candidate) {
            (Some((path, size)), Some((prev, prev_size))) if &path == prev && size == *prev_size && size > 0 => {
                return Some(path);
            }
            (Some(found), _) => candidate = Some(found),
            (None, _) => {}
        }
    }
    candidate.map(|(p, _)| p)
}

fn newest_video_since(dirs: &[PathBuf], since: SystemTime) -> Option<(PathBuf, u64)> {
    let mut best: Option<(PathBuf, SystemTime, u64)> = None;
    for dir in dirs {
        for entry in walkdir::WalkDir::new(dir).max_depth(3).into_iter().flatten() {
            let path = entry.path();
            let is_video = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| matches!(e.to_ascii_lowercase().as_str(), "mp4" | "mkv" | "mov"))
                .unwrap_or(false);
            if !is_video {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let Ok(modified) = meta.modified() else { continue };
            if modified <= since {
                continue;
            }
            if best.as_ref().map(|(_, t, _)| modified > *t).unwrap_or(true) {
                best = Some((path.to_path_buf(), modified, meta.len()));
            }
        }
    }
    best.map(|(p, _, len)| (p, len))
}

/// Where the NVIDIA App saves clips: `Vídeos` (it makes one folder per game) and
/// `Vídeos\NVIDIA`.
pub fn nvidia_video_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(v) = dirs::video_dir() {
        out.push(v);
    }
    out
}

/// True when `path` is inside `root` (used to skip our own folder while watching).
pub fn is_inside(path: &Path, root: &Path) -> bool {
    path.starts_with(root)
}

#[cfg(windows)]
mod platform {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LCONTROL, VK_LMENU, VK_LSHIFT,
        VK_LWIN,
    };

    fn key(vk: VIRTUAL_KEY, up: bool, extended: bool) -> INPUT {
        let mut flags = KEYBD_EVENT_FLAGS(0);
        if extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    pub fn press(ctrl: bool, alt: bool, shift: bool, win: bool, vk: u16) -> anyhow::Result<()> {
        let mut seq: Vec<INPUT> = Vec::new();
        if win {
            seq.push(key(VK_LWIN, false, true));
        }
        if ctrl {
            seq.push(key(VK_LCONTROL, false, false));
        }
        if alt {
            seq.push(key(VK_LMENU, false, false));
        }
        if shift {
            seq.push(key(VK_LSHIFT, false, false));
        }
        seq.push(key(VIRTUAL_KEY(vk), false, false));
        seq.push(key(VIRTUAL_KEY(vk), true, false));
        if shift {
            seq.push(key(VK_LSHIFT, true, false));
        }
        if alt {
            seq.push(key(VK_LMENU, true, false));
        }
        if ctrl {
            seq.push(key(VK_LCONTROL, true, false));
        }
        if win {
            seq.push(key(VK_LWIN, true, true));
        }
        let sent = unsafe { SendInput(&seq, std::mem::size_of::<INPUT>() as i32) };
        if sent as usize != seq.len() {
            anyhow::bail!("o Windows recusou o atalho ({sent}/{} teclas)", seq.len());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn press(_ctrl: bool, _alt: bool, _shift: bool, _win: bool, _vk: u16) -> anyhow::Result<()> {
        anyhow::bail!("{}", crate::i18n::msg("err.replay.windows_only"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_hotkeys_are_the_nvidia_app_defaults() {
        assert_eq!(ReplayAction::parse("save"), Some(ReplayAction::Save));
        assert_eq!(ReplayAction::parse("toggle"), Some(ReplayAction::Toggle));
        assert_eq!(ReplayAction::parse("record"), Some(ReplayAction::Record));
        assert_eq!(ReplayAction::parse("x"), None);
        assert_eq!(ReplayAction::Save.hotkey(), (true, false, 0x79));
        assert_eq!(ReplayAction::Toggle.hotkey(), (true, true, 0x79));
        assert_eq!(ReplayAction::Record.hotkey(), (true, false, 0x78));
    }

    #[test]
    fn mcp_answers_are_read_as_json_or_sse() {
        let j = parse_mcp_body(r#"{"jsonrpc":"2.0","id":2,"result":{"content":[]}}"#).unwrap();
        assert_eq!(j["id"], 2);
        let sse = parse_mcp_body("event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{}}\n\n").unwrap();
        assert_eq!(sse["id"], 2);
        assert!(parse_mcp_body("<html>").is_err());
    }

    /// Talks to the real NVIDIA App on this PC: `cargo test -- --ignored nvidia_live`.
    #[tokio::test]
    #[ignore]
    async fn nvidia_live_status_through_mcp() {
        let st = status().await;
        println!("{st:?}");
        assert!(st.mcp, "NVIDIA App MCP server did not answer");
        assert!(st.instant_replay_on.is_some());
    }

    #[test]
    fn capture_arguments_follow_the_nvidia_schema() {
        assert_eq!(capture_args(ReplayAction::Save, None), serde_json::json!({"action": "save_instant_replay"}));
        assert_eq!(
            capture_args(ReplayAction::Toggle, Some(false)),
            serde_json::json!({"action": "toggle_instant_replay", "enable": false})
        );
        assert_eq!(
            capture_args(ReplayAction::Record, Some(true)),
            serde_json::json!({"action": "toggle_recording", "enable": true})
        );
    }

    #[test]
    fn friendo_defers_to_nvidia_notifications_when_active() {
        assert!(!should_friendo_notify_nvidia_capture(true, Some(true)));
        assert!(!should_friendo_notify_nvidia_capture(true, None));
        assert!(should_friendo_notify_nvidia_capture(true, Some(false)));
        assert!(should_friendo_notify_nvidia_capture(false, None));
        assert!(should_friendo_notify_nvidia_capture(false, Some(true)));
        assert!(is_session_expired_error("Session not found or expired"));
        assert!(!is_session_expired_error("Instant Replay is disabled"));
    }

    #[test]
    fn finds_the_clip_written_after_the_hotkey() {
        let dir = std::env::temp_dir().join(format!("friendo_nv_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("Some Game")).unwrap();
        std::fs::write(dir.join("old.mp4"), b"old").unwrap();
        let since = SystemTime::now();
        std::thread::sleep(Duration::from_millis(30));
        let clip = dir.join("Some Game").join("Some Game 2026.12.07 - 18.00.00.01.mp4");
        std::fs::write(&clip, vec![0u8; 2048]).unwrap();
        let found = wait_for_new_clip(&[dir.clone()], since, Duration::from_secs(4));
        assert_eq!(found.as_deref(), Some(clip.as_path()));
        let _ = std::fs::remove_dir_all(dir);
    }
}
