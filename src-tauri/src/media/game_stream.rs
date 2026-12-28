//! Streams the running game's window to a Friendo Voice room.
//!
//! The capture and the encoder are the Friendo Voice desktop app's own (Go, `desktop/stream`),
//! built into `friendo-stream.exe` (`src-tauri/sidecar/friendo-stream`). The launcher starts it
//! with the game's window, hands it a LiveKit token of kind `screen` on stdin, reads its JSON
//! events on stdout and stops it with `stop` on stdin.

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_STREAM_WARNINGS: usize = 5;
const STARTUP_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum GameStreamPhase {
    #[default]
    Idle,
    Connecting,
    Live,
    Reconnecting,
    Error,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct GameStreamState {
    pub live: bool,
    pub status: GameStreamPhase,
    pub starting: bool,
    pub channel_id: Option<String>,
    pub channel_name: Option<String>,
    pub audio: bool,
    /// The whole screen instead of only the game window.
    pub whole_screen: bool,
    /// Window being captured.
    pub source: Option<String>,
    pub encoder: Option<String>,
    pub started_at: Option<i64>,
    pub error: Option<String>,
    /// True once at least one encoded video frame/stats tick has been confirmed.
    pub first_frame_sent: bool,
    pub first_frame_at: Option<i64>,
    pub source_resolution: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<u32>,
    pub bitrate_kbps: Option<u32>,
    pub configured_bitrate_kbps: Option<u32>,
    pub configured_fps: Option<u32>,
    pub warnings: Vec<String>,
    pub last_warning: Option<String>,
    pub reconnect_count: u32,
    pub packet_loss_warnings: u32,
    pub connection_note: Option<String>,
}

pub struct StreamRequest {
    pub livekit_url: String,
    pub token: String,
    /// Game window (0 = none; the whole screen then uses the primary monitor).
    pub hwnd: isize,
    /// Whole screen (the game's monitor) instead of only the game window.
    pub whole_screen: bool,
    pub channel_id: String,
    pub channel_name: String,
    pub audio_exe: Option<PathBuf>,
    pub ffmpeg: PathBuf,
}

struct Running {
    session_id: u64,
    child: Child,
    stdin: Option<ChildStdin>,
}

#[derive(Default)]
struct StreamStateSync {
    session_id: u64,
    change_seq: u64,
    state: GameStreamState,
}

#[derive(Default)]
pub struct GameStreamManager {
    running: Arc<Mutex<Option<Running>>>,
    sync: Arc<Mutex<StreamStateSync>>,
    session_seq: Arc<AtomicU64>,
}

#[derive(Debug, Clone, Copy)]
struct ParsedLayerStats {
    width: u32,
    height: u32,
    fps: u32,
    kbps: u32,
}

fn parse_layer_stats(v: &serde_json::Value) -> Option<ParsedLayerStats> {
    let obj = v.as_object()?;
    let read_u32 = |key: &str| {
        obj.get(key)
            .and_then(serde_json::Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(0)
    };
    Some(ParsedLayerStats {
        width: read_u32("width"),
        height: read_u32("height"),
        fps: read_u32("fps"),
        kbps: read_u32("kbps"),
    })
}

fn push_warning(state: &mut GameStreamState, msg: &str, update_last: bool) {
    if update_last {
        state.last_warning = Some(msg.to_string());
    }
    if !state.warnings.iter().any(|w| w == msg) {
        if state.warnings.len() >= MAX_STREAM_WARNINGS {
            state.warnings.remove(0);
        }
        state.warnings.push(msg.to_string());
    }
}

fn parse_resolution(raw: &str) -> Option<(u32, u32)> {
    let (w, h) = raw.split_once(['x', 'X'])?;
    let w = w.parse::<u32>().ok().filter(|&v| v > 0)?;
    let h = h.parse::<u32>().ok().filter(|&v| v > 0)?;
    Some((w, h))
}

fn parse_config_line(state: &mut GameStreamState, line: &str) {
    if let Some(after_fonte) = line.split("fonte ").nth(1) {
        let raw_res = after_fonte.split([',', ' ']).next().unwrap_or("").trim();
        if let Some((w, h)) = parse_resolution(raw_res) {
            state.source_resolution = Some(format!("{w}x{h}"));
        }
    }
    if let Some(after_cod) = line.split("codificador ").nth(1) {
        let enc = after_cod
            .split(|c: char| c.is_whitespace() || c == '(' || c == ',')
            .next()
            .unwrap_or("")
            .trim();
        if !enc.is_empty() && state.encoder.is_none() {
            state.encoder = Some(enc.to_string());
        }
    }
    let Some(after_camadas) = line.split("camadas [").nth(1) else {
        return;
    };
    let Some(inside) = after_camadas.split(']').next() else {
        return;
    };
    let mut best: Option<(u32, u32, u32, u32)> = None;
    let mut rest = inside;
    while let Some(open) = rest.find('{') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            break;
        };
        let chunk = &after_open[..close];
        rest = &after_open[close + 1..];
        let parts: Vec<&str> = chunk.split_whitespace().collect();
        if parts.len() < 5 {
            continue;
        }
        let (Ok(w), Ok(h), Ok(fps), Ok(bps)) = (
            parts[1].parse::<u32>(),
            parts[2].parse::<u32>(),
            parts[3].parse::<u32>(),
            parts[4].parse::<u64>(),
        ) else {
            continue;
        };
        let kbps = u32::try_from(bps.saturating_add(500) / 1000).unwrap_or(u32::MAX);
        let is_better = best.is_none_or(|(bw, bh, _, bkbps)| (h, w, kbps) > (bh, bw, bkbps));
        if is_better {
            best = Some((w, h, fps, kbps));
        }
    }
    if let Some((w, h, fps, kbps)) = best {
        if w > 0 {
            state.width = Some(w);
        }
        if h > 0 {
            state.height = Some(h);
        }
        if fps > 0 {
            state.configured_fps = Some(fps);
        }
        if kbps > 0 {
            state.configured_bitrate_kbps = Some(kbps);
        }
    }
}

fn is_active_stream(state: &GameStreamState) -> bool {
    state.live
        || state.starting
        || matches!(
            state.status,
            GameStreamPhase::Connecting | GameStreamPhase::Live | GameStreamPhase::Reconnecting
        )
}

/// What a line printed by `friendo-stream.exe` on stdout does to the state.
pub fn apply_event(state: &mut GameStreamState, line: &str, now_ms: i64) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
        return;
    };
    match v.get("event").and_then(|e| e.as_str()) {
        Some("started") => {
            state.live = true;
            state.starting = false;
            state.status = GameStreamPhase::Live;
            state.error = None;
            if let Some(enc) = v.get("encoder").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                state.encoder = Some(enc.to_string());
            }
            if let Some(src) = v.get("window").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                state.source = Some(src.to_string());
            }
            state.started_at = Some(now_ms);
            if !state.first_frame_sent {
                state.connection_note = Some(crate::i18n::msg("stream.note.waiting_first_frame"));
            }
        }
        Some("stats") => {
            let Some(arr) = v.get("stats").and_then(|x| x.as_array()) else {
                return;
            };
            let layers: Vec<ParsedLayerStats> = arr.iter().filter_map(parse_layer_stats).collect();
            if layers.is_empty() {
                return;
            }
            let total_kbps = layers.iter().fold(0u32, |acc, l| acc.saturating_add(l.kbps));
            let active_best = layers
                .iter()
                .filter(|l| l.fps > 0 || l.kbps > 0)
                .max_by_key(|l| (l.height, l.width, l.kbps, l.fps));
            let Some(best) = active_best.or_else(|| layers.iter().max_by_key(|l| (l.height, l.width, l.kbps, l.fps))) else {
                return;
            };
            if best.width > 0 {
                state.width = Some(best.width);
            }
            if best.height > 0 {
                state.height = Some(best.height);
            }
            state.fps = Some(best.fps);
            state.bitrate_kbps = Some(total_kbps);

            if best.fps > 0 || total_kbps > 0 {
                let was_first = !state.first_frame_sent;
                let was_recovering = matches!(state.status, GameStreamPhase::Reconnecting | GameStreamPhase::Connecting);
                if was_first {
                    state.first_frame_sent = true;
                    state.first_frame_at = Some(now_ms);
                }
                state.live = true;
                state.starting = false;
                state.status = GameStreamPhase::Live;
                state.error = None;
                state.connection_note = if was_first {
                    Some(crate::i18n::msg("stream.note.first_frame_live"))
                } else if was_recovering {
                    Some(crate::i18n::msg("stream.note.reconnected_live"))
                } else {
                    None
                };
            }
        }
        Some("error") => {
            state.live = false;
            state.starting = false;
            state.status = GameStreamPhase::Error;
            state.connection_note = None;
            state.error = Some(
                v.get("message")
                    .and_then(|x| x.as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| crate::i18n::msg("err.stream.failed")),
            );
        }
        Some("ended") => {
            state.live = false;
            state.starting = false;
            state.connection_note = None;
            let reason = v.get("reason").and_then(|x| x.as_str()).unwrap_or("");
            // Stopping on purpose is not an error; the window closing or the server dropping is.
            if reason.is_empty() || reason.contains("launcher") {
                state.status = GameStreamPhase::Idle;
                state.error = None;
            } else {
                state.status = GameStreamPhase::Error;
                state.error = Some(reason.to_string());
            }
        }
        _ => {}
    }
}

/// Parses a single `stderr` log line emitted by `friendo-stream.exe` / LiveKit / pion / ffmpeg.
/// Returns `true` when `state` changed.
pub fn apply_log_line(state: &mut GameStreamState, line: &str, _now_ms: i64) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    let before = state.clone();
    let lower = trimmed.to_lowercase();

    if lower.contains("fonte ") && lower.contains("codificador ") {
        parse_config_line(state, trimmed);
    } else if lower.contains("pion.ice") && lower.contains("failed to ping without candidate pairs") {
        let msg = crate::i18n::msg("stream.warn.ice_slow");
        push_warning(state, &msg, true);
        state.packet_loss_warnings = state.packet_loss_warnings.saturating_add(1);
        state.connection_note = Some(msg);
    } else if lower.contains("i/o timeout")
        || lower.contains("failed to read from candidate")
        || (lower.contains("ice") && (lower.contains("disconnected") || lower.contains("reconnecting")))
        || lower.contains("reconnecting to room")
    {
        push_warning(state, &crate::i18n::msg("stream.warn.ice_udp_timeout"), true);
        state.packet_loss_warnings = state.packet_loss_warnings.saturating_add(1);
        if is_active_stream(state) {
            state.status = GameStreamPhase::Reconnecting;
            state.reconnect_count = state.reconnect_count.saturating_add(1);
            state.connection_note = Some(crate::i18n::msg("stream.note.ice_unstable"));
        }
    } else if lower.contains("pion.mux") {
        push_warning(state, &crate::i18n::msg("stream.warn.dtls_mux"), false);
    } else if lower.contains("ffmpeg (vídeo) saiu") || lower.contains("ffmpeg (video) saiu") {
        push_warning(state, &crate::i18n::msg("stream.warn.ffmpeg_restarting"), true);
        if is_active_stream(state) {
            state.status = GameStreamPhase::Reconnecting;
            state.reconnect_count = state.reconnect_count.saturating_add(1);
            state.connection_note = Some(crate::i18n::msg("stream.note.restarting_capture"));
        }
    } else if let Some((_, detail)) = trimmed
        .split_once("som da transmissão:")
        .or_else(|| trimmed.split_once("som da transmissao:"))
        .or_else(|| lower.split_once("som da transmissão:"))
        .or_else(|| lower.split_once("som da transmissao:"))
    {
        let clean = detail.trim();
        let msg = if clean.is_empty() {
            crate::i18n::msg("stream.warn.audio_unavailable")
        } else {
            let short: String = clean.chars().take(120).collect();
            crate::i18n::msg_params("stream.warn.audio_detail", serde_json::json!({ "detail": short }))
        };
        push_warning(state, &msg, true);
    } else if let Some(after_swap) = trimmed.split("trocando para ").nth(1) {
        let enc = after_swap
            .split(|c: char| c.is_whitespace() || c == '(' || c == ',')
            .next()
            .unwrap_or("")
            .trim();
        if !enc.is_empty() {
            state.encoder = Some(enc.to_string());
            push_warning(
                state,
                &crate::i18n::msg_params("stream.warn.encoder_switch", serde_json::json!({ "encoder": enc })),
                true,
            );
        }
    }

    before != *state
}

/// Pure watchdog check for startup hangs, missing first frames, and prolonged reconnection stalls.
/// Returns `true` when `state` changed.
pub fn check_startup_timeout(state: &mut GameStreamState, elapsed_since_start: Duration, timeout: Duration) -> bool {
    if elapsed_since_start < timeout {
        return false;
    }
    let awaiting_first_frame = state.starting
        || matches!(
            state.status,
            GameStreamPhase::Connecting | GameStreamPhase::Live | GameStreamPhase::Reconnecting
        );
    if awaiting_first_frame && !state.first_frame_sent {
        let has_ice_warning = state.packet_loss_warnings > 0
            || state.warnings.iter().any(|w| {
                let l = w.to_lowercase();
                l.contains("ice") || l.contains("udp") || l.contains("timeout")
            });
        state.status = GameStreamPhase::Error;
        state.starting = false;
        state.live = false;
        state.connection_note = None;
        state.error = Some(if has_ice_warning {
            crate::i18n::msg("err.stream.timeout_ice")
        } else {
            crate::i18n::msg("err.stream.timeout_start")
        });
        return true;
    }
    if state.status == GameStreamPhase::Reconnecting {
        let note = crate::i18n::msg("stream.note.reconnecting_slow");
        if state.connection_note.as_deref() != Some(note.as_str()) {
            state.connection_note = Some(note);
            return true;
        }
    }
    false
}

/// `friendo-stream.exe` next to the launcher (installed), or the one built in the repo (dev).
pub fn find_stream_exe() -> Option<PathBuf> {
    let mut c = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            c.push(dir.join("friendo-stream.exe"));
            c.push(dir.join("friendo-stream-x86_64-pc-windows-msvc.exe"));
            c.push(dir.join("binaries").join("friendo-stream-x86_64-pc-windows-msvc.exe"));
        }
    }
    c.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries").join("friendo-stream-x86_64-pc-windows-msvc.exe"));
    c.into_iter().find(|p| p.is_file())
}

/// A full ffmpeg on the PATH (winget, Chocolatey...). The one inside Friendo Voice Beta is a
/// stripped-down build without the `dump_extra` filter the stream code needs, so it is the
/// last resort.
fn ffmpeg_on_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let mut dirs_: Vec<PathBuf> = std::env::split_paths(&path).collect();
    if let Some(local) = dirs::data_local_dir() {
        dirs_.push(local.join("Microsoft").join("WinGet").join("Links"));
    }
    dirs_.into_iter().map(|d| d.join("ffmpeg.exe")).find(|p| p.is_file())
}

/// Where a Friendo Voice install keeps a helper. The installer puts each one in a subfolder
/// named like the app (`som\Friendo Voice Beta.exe` is friendo-audio, `captura\...` is
/// ffmpeg), so Task Manager groups them with the app; older installs and local builds
/// have the plain name next to the app or in `bin`.
pub fn helper_candidates(app_dir: &Path, sub: &str, plain: &str) -> Vec<PathBuf> {
    let app_name = app_dir.file_name().and_then(|n| n.to_str()).unwrap_or("Friendo Voice");
    vec![
        app_dir.join(sub).join(format!("{app_name}.exe")),
        app_dir.join(plain),
        app_dir.join("bin").join(plain),
    ]
}

/// ffmpeg (a full one first) and friendo-audio shipped with the Friendo Voice app.
pub fn find_voice_tools() -> (Option<PathBuf>, Option<PathBuf>) {
    let local = dirs::data_local_dir().unwrap_or_default();
    let apps = [
        local.join("Programs").join("Friendo Voice Beta"),
        local.join("Programs").join("Friendo Voice"),
        local.join("Friendo Voice Beta"),
        local.join("Friendo Voice"),
    ];
    let first = |sub: &str, plain: &str| apps.iter().flat_map(|a| helper_candidates(a, sub, plain)).find(|p| p.is_file());
    let ffmpeg = ffmpeg_on_path().or_else(|| first("captura", "ffmpeg.exe"));
    let audio = first("som", "friendo-audio.exe");
    (ffmpeg, audio)
}

/// Command line of `friendo-stream.exe` (the token goes on stdin, never here).
pub fn stream_args(req: &StreamRequest, launcher_pid: u32) -> Vec<String> {
    let mut a = vec!["-url".into(), req.livekit_url.clone(), "-ffmpeg".into(), req.ffmpeg.to_string_lossy().into_owned()];
    if req.hwnd != 0 {
        a.extend(["-hwnd".into(), req.hwnd.to_string()]);
    }
    if req.whole_screen {
        // The room's voices play in the launcher: they stay out of the stream's sound.
        a.extend(["-screen".into(), "-exclude".into(), launcher_pid.to_string()]);
    }
    if let Some(audio) = &req.audio_exe {
        a.extend(["-audio".into(), audio.to_string_lossy().into_owned()]);
    }
    a
}

/// Opens the stream program's own log (`logs\friendo-stream.log`), for when the sound or the
/// picture does not come through.
fn open_stream_log_file() -> Option<std::fs::File> {
    let dir = crate::app_data_dir().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    std::fs::File::create(dir.join("friendo-stream.log")).ok()
}

struct OrderedEmitter<F: Fn(GameStreamState)> {
    last_seq: u64,
    callback: F,
}

fn emit_change_ordered<F: Fn(GameStreamState)>(
    cb: &Mutex<OrderedEmitter<F>>,
    seq: u64,
    snapshot: GameStreamState,
) {
    let mut guard = cb.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if seq > guard.last_seq {
        guard.last_seq = seq;
        (guard.callback)(snapshot);
    }
}

fn terminate_running(r: &mut Running, grace: Duration) {
    if let Some(mut w) = r.stdin.take() {
        let _ = writeln!(w, "stop");
        let _ = w.flush();
    }
    let t0 = Instant::now();
    while t0.elapsed() < grace {
        if let Ok(Some(_)) = r.child.try_wait() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if let Ok(None) = r.child.try_wait() {
        let _ = r.child.kill();
        let _ = r.child.wait();
    }
}

impl GameStreamManager {
    pub fn state(&self) -> GameStreamState {
        self.refresh_exit();
        self.sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner).state.clone()
    }

    /// Notices a stream program that died without saying so.
    fn refresh_exit(&self) {
        let exited_session = {
            let mut guard = self.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let done_sid = if let Some(r) = guard.as_mut() {
                matches!(r.child.try_wait(), Ok(Some(_))).then_some(r.session_id)
            } else {
                None
            };
            if done_sid.is_some() {
                *guard = None;
            }
            done_sid
        };
        if let Some(sid) = exited_session {
            let mut sync = self.sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if sync.session_id == sid && is_active_stream(&sync.state) {
                sync.state.live = false;
                sync.state.starting = false;
                sync.state.status = GameStreamPhase::Error;
                sync.state.connection_note = None;
                sync.state.error.get_or_insert_with(|| crate::i18n::msg("err.stream.stopped"));
                sync.change_seq = sync.change_seq.saturating_add(1);
            }
        }
    }

    pub fn start(
        &self,
        exe: &Path,
        req: StreamRequest,
        on_change: impl Fn(GameStreamState) + Send + 'static,
    ) -> Result<GameStreamState, String> {
        self.stop();
        let session_id = self.session_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let mut cmd = Command::new(exe);
        cmd.args(stream_args(&req, std::process::id()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("{}: {e}", crate::i18n::msg("err.stream.launch_failed")))?;
        let mut stdin = child.stdin.take();
        if let Some(w) = stdin.as_mut() {
            writeln!(w, "{}", req.token).map_err(|e| e.to_string())?;
            let _ = w.flush();
        }
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let mut log_file = open_stream_log_file();
        let initial = {
            let mut sync = self.sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            sync.session_id = session_id;
            sync.change_seq = 0;
            sync.state = GameStreamState {
                live: false,
                status: GameStreamPhase::Connecting,
                starting: true,
                channel_id: Some(req.channel_id.clone()),
                channel_name: Some(req.channel_name.clone()),
                audio: req.audio_exe.is_some(),
                whole_screen: req.whole_screen,
                first_frame_sent: false,
                connection_note: Some(crate::i18n::msg("stream.note.connecting_voice")),
                ..Default::default()
            };
            sync.state.clone()
        };
        *self.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some(Running { session_id, child, stdin });

        let on_change = Arc::new(Mutex::new(OrderedEmitter { last_seq: 0, callback: on_change }));

        if let Some(out) = stdout {
            let sync_arc = Arc::clone(&self.sync);
            let cb = Arc::clone(&on_change);
            std::thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    let update = {
                        let mut sync = sync_arc.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        if sync.session_id != session_id {
                            return;
                        }
                        let before = sync.state.clone();
                        apply_event(&mut sync.state, &line, chrono::Utc::now().timestamp_millis());
                        if before != sync.state {
                            sync.change_seq = sync.change_seq.saturating_add(1);
                            Some((sync.change_seq, sync.state.clone()))
                        } else {
                            None
                        }
                    };
                    if let Some((seq, s)) = update {
                        emit_change_ordered(&cb, seq, s);
                    }
                }
                // The program ended: validate generation inside the same lock before updating.
                // Also emit the current terminal state if `refresh_exit()` already marked `Error`
                // without publishing; `emit_change_ordered` deduplicates via `change_seq`.
                let update = {
                    let mut sync = sync_arc.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if sync.session_id != session_id {
                        return;
                    }
                    let before = sync.state.clone();
                    if is_active_stream(&sync.state) {
                        sync.state.live = false;
                        sync.state.starting = false;
                        sync.state.status = GameStreamPhase::Error;
                        sync.state.connection_note = None;
                        sync.state.error.get_or_insert_with(|| crate::i18n::msg("err.stream.stopped"));
                    }
                    if before != sync.state {
                        sync.change_seq = sync.change_seq.saturating_add(1);
                        Some((sync.change_seq, sync.state.clone()))
                    } else if !is_active_stream(&sync.state) && sync.change_seq > 0 {
                        Some((sync.change_seq, sync.state.clone()))
                    } else {
                        None
                    }
                };
                if let Some((seq, s)) = update {
                    emit_change_ordered(&cb, seq, s);
                }
            });
        }

        if let Some(err_pipe) = stderr {
            let sync_arc = Arc::clone(&self.sync);
            let cb = Arc::clone(&on_change);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(err_pipe);
                let mut buf = Vec::new();
                loop {
                    buf.clear();
                    match reader.read_until(b'\n', &mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let raw = String::from_utf8_lossy(&buf);
                            let line = raw.trim_end_matches(['\r', '\n']);
                            if let Some(file) = log_file.as_mut() {
                                let _ = writeln!(file, "{line}");
                                let _ = file.flush();
                            }
                            let update = {
                                let mut sync = sync_arc.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                                if sync.session_id != session_id {
                                    continue;
                                }
                                if apply_log_line(&mut sync.state, line, chrono::Utc::now().timestamp_millis()) {
                                    sync.change_seq = sync.change_seq.saturating_add(1);
                                    Some((sync.change_seq, sync.state.clone()))
                                } else {
                                    None
                                }
                            };
                            if let Some((seq, s)) = update {
                                emit_change_ordered(&cb, seq, s);
                            }
                        }
                    }
                }
            });
        }

        {
            let sync_arc = Arc::clone(&self.sync);
            let running = Arc::clone(&self.running);
            let cb = Arc::clone(&on_change);
            let started_at = Instant::now();
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    let (done_watching, timed_out_update) = {
                        let mut sync = sync_arc.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        if sync.session_id != session_id {
                            return;
                        }
                        if sync.state.first_frame_sent
                            || matches!(sync.state.status, GameStreamPhase::Idle | GameStreamPhase::Error)
                        {
                            (true, None)
                        } else if check_startup_timeout(&mut sync.state, started_at.elapsed(), STARTUP_TIMEOUT) {
                            sync.change_seq = sync.change_seq.saturating_add(1);
                            (true, Some((sync.change_seq, sync.state.clone())))
                        } else {
                            (false, None)
                        }
                    };
                    if let Some((seq, snapshot)) = timed_out_update {
                        let should_kill = snapshot.status == GameStreamPhase::Error;
                        emit_change_ordered(&cb, seq, snapshot);
                        if should_kill {
                            let taken = {
                                let mut guard = running.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                                if guard.as_ref().is_some_and(|r| r.session_id == session_id) {
                                    guard.take()
                                } else {
                                    None
                                }
                            };
                            if let Some(mut r) = taken {
                                terminate_running(&mut r, Duration::from_secs(1));
                            }
                        }
                    }
                    if done_watching {
                        return;
                    }
                }
            });
        }

        let current = self
            .sync
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .state
            .clone();
        let _ = initial;
        Ok(current)
    }

    /// Asks the program to leave the room cleanly, then kills it after 4 s.
    pub fn stop(&self) -> GameStreamState {
        let next_sid = self.session_seq.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut sync = self.sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            sync.session_id = next_sid;
            sync.change_seq = sync.change_seq.saturating_add(1);
            sync.state.live = false;
            sync.state.starting = false;
            sync.state.status = GameStreamPhase::Idle;
            sync.state.first_frame_sent = false;
            sync.state.fps = None;
            sync.state.bitrate_kbps = None;
            sync.state.connection_note = None;
            sync.state.error = None;
        }
        let taken = self.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        if let Some(mut r) = taken {
            terminate_running(&mut r, Duration::from_secs(4));
        }
        self.sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner).state.clone()
    }
}

impl Drop for GameStreamManager {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_from_the_stream_program_drive_the_state() {
        let mut s = GameStreamState {
            starting: true,
            status: GameStreamPhase::Connecting,
            ..Default::default()
        };
        apply_event(
            &mut s,
            r#"{"event":"started","encoder":"h264_nvenc","window":"TowerFall","ms":800}"#,
            7,
        );
        assert!(s.live && !s.starting);
        assert_eq!(s.status, GameStreamPhase::Live);
        assert!(!s.first_frame_sent);
        assert_eq!(s.encoder.as_deref(), Some("h264_nvenc"));
        assert_eq!(s.source.as_deref(), Some("TowerFall"));
        assert_eq!(s.started_at, Some(7));
        assert_eq!(s.connection_note.as_deref(), Some("@@i18n:stream.note.waiting_first_frame"));

        apply_event(&mut s, r#"{"event":"stats","stats":{}}"#, 8);
        assert!(s.live);
        assert!(!s.first_frame_sent);

        apply_event(&mut s, r#"{"event":"ended","reason":"parado pelo launcher"}"#, 9);
        assert!(!s.live);
        assert_eq!(s.status, GameStreamPhase::Idle);
        assert_eq!(s.error, None, "parar de propósito não é erro");

        apply_event(&mut s, r#"{"event":"ended","reason":"janela fechou"}"#, 10);
        assert_eq!(s.status, GameStreamPhase::Error);
        assert_eq!(s.error.as_deref(), Some("janela fechou"));

        apply_event(&mut s, "lixo que não é json", 11);
        assert_eq!(s.status, GameStreamPhase::Error);
    }

    #[test]
    fn parses_real_qa_friendo_stream_log_lines() {
        let mut s = GameStreamState {
            starting: true,
            status: GameStreamPhase::Connecting,
            ..Default::default()
        };

        let cfg = "transmissão: fonte 2560x1440, codificador h264_nvenc (sw=false, cpu=false), camadas [{HIGH 1920 1080 60 8000000}]";
        assert!(apply_log_line(&mut s, cfg, 100));
        assert_eq!(s.source_resolution.as_deref(), Some("2560x1440"));
        assert_eq!(s.encoder.as_deref(), Some("h264_nvenc"));
        assert_eq!(s.width, Some(1920));
        assert_eq!(s.height, Some(1080));
        assert_eq!(s.configured_fps, Some(60));
        assert_eq!(s.configured_bitrate_kbps, Some(8000));

        let ice_ping = "2026-12-26T13:40:46.852-0300\tWARN\tpion.ice\tv4@v4.4.0/agent.go:796\tFailed to ping without candidate pairs. Connection is not possible yet.";
        assert!(apply_log_line(&mut s, ice_ping, 200));
        assert_eq!(s.packet_loss_warnings, 1);
        assert_eq!(s.last_warning.as_deref(), Some("@@i18n:stream.warn.ice_slow"));
        assert_eq!(s.status, GameStreamPhase::Connecting);

        let mux = "2026-12-26T13:40:47.085-0300\tWARN\tpion.mux\tmux/mux.go:176\tWarning: mux: no endpoint for packet starting with 22, adding to queue size(0)";
        assert!(apply_log_line(&mut s, mux, 300));
        assert_eq!(s.status, GameStreamPhase::Connecting);
        assert_eq!(s.warnings.len(), 2);
        // Repeated mux warning is deduplicated and does not overwrite last_warning.
        assert!(!apply_log_line(&mut s, mux, 301));
        assert_eq!(s.warnings.len(), 2);
        assert_eq!(s.last_warning.as_deref(), Some("@@i18n:stream.warn.ice_slow"));

        let udp_timeout = "2026-12-26T13:40:50.921-0300\tWARN\tpion.ice\tv4@v4.4.0/candidate_base.go:303\tFailed to read from candidate udp4 srflx 177.18.187.211:55905 related 0.0.0.0:55905 (resolved: 177.18.187.211:55905): read udp4 0.0.0.0:55905: i/o timeout";
        assert!(apply_log_line(&mut s, udp_timeout, 400));
        assert_eq!(s.status, GameStreamPhase::Reconnecting);
        assert_eq!(s.reconnect_count, 1);
        assert_eq!(s.packet_loss_warnings, 2);
        assert_eq!(s.last_warning.as_deref(), Some("@@i18n:stream.warn.ice_udp_timeout"));
        assert_eq!(s.connection_note.as_deref(), Some("@@i18n:stream.note.ice_unstable"));
    }

    #[test]
    fn lifecycle_confirms_first_frame_handles_ice_reconnect_and_recovers_on_stats() {
        let mut s = GameStreamState {
            starting: true,
            status: GameStreamPhase::Connecting,
            channel_id: Some("room-1".into()),
            channel_name: Some("Sala".into()),
            ..Default::default()
        };

        apply_event(
            &mut s,
            r#"{"event":"started","encoder":"h264_nvenc","window":"Elden Ring","ms":640}"#,
            1000,
        );
        assert!(s.live && !s.starting);
        assert_eq!(s.status, GameStreamPhase::Live);
        assert!(!s.first_frame_sent);
        assert_eq!(s.first_frame_at, None);

        // Stats with zero frames do not falsely confirm first_frame_sent.
        apply_event(
            &mut s,
            r#"{"event":"stats","stats":[{"quality":"HIGH","width":1920,"height":1080,"fps":0,"kbps":0}]}"#,
            2000,
        );
        assert!(!s.first_frame_sent);
        assert_eq!(s.fps, Some(0));
        assert_eq!(s.bitrate_kbps, Some(0));

        // First real frame tick confirms first_frame_sent and updates telemetry.
        apply_event(
            &mut s,
            r#"{"event":"stats","stats":[{"quality":"HIGH","width":1920,"height":1080,"fps":60,"kbps":7850}]}"#,
            4000,
        );
        assert!(s.first_frame_sent);
        assert_eq!(s.first_frame_at, Some(4000));
        assert_eq!(s.width, Some(1920));
        assert_eq!(s.height, Some(1080));
        assert_eq!(s.fps, Some(60));
        assert_eq!(s.bitrate_kbps, Some(7850));
        assert_eq!(s.status, GameStreamPhase::Live);

        // ICE/UDP timeout transitions live stream to Reconnecting.
        assert!(apply_log_line(&mut s, "WARN pion.ice read udp4 0.0.0.0:55905: i/o timeout", 6000));
        assert_eq!(s.status, GameStreamPhase::Reconnecting);
        assert_eq!(s.reconnect_count, 1);

        // Next stats tick with active frames restores Live.
        apply_event(
            &mut s,
            r#"{"event":"stats","stats":[{"quality":"HIGH","width":1920,"height":1080,"fps":60,"kbps":7600}]}"#,
            8000,
        );
        assert_eq!(s.status, GameStreamPhase::Live);
        assert!(s.live);
        assert_eq!(s.bitrate_kbps, Some(7600));
        assert_eq!(s.first_frame_at, Some(4000), "original first frame timestamp is preserved");

        // Subsequent steady stats clears transient connection_note.
        apply_event(
            &mut s,
            r#"{"event":"stats","stats":[{"quality":"HIGH","width":1920,"height":1080,"fps":60,"kbps":7900}]}"#,
            10000,
        );
        assert_eq!(s.connection_note, None);
    }

    #[test]
    fn startup_timeout_recovers_stuck_connecting_with_clear_error() {
        let mut s = GameStreamState {
            starting: true,
            status: GameStreamPhase::Connecting,
            ..Default::default()
        };
        assert!(!check_startup_timeout(&mut s, Duration::from_secs(10), Duration::from_secs(25)));
        assert_eq!(s.status, GameStreamPhase::Connecting);

        // With ICE/UDP warning, error message points directly to firewall/network ICE timeout.
        apply_log_line(&mut s, "WARN pion.ice read udp4 0.0.0.0:55905: i/o timeout", 5000);
        assert!(check_startup_timeout(&mut s, Duration::from_secs(25), Duration::from_secs(25)));
        assert_eq!(s.status, GameStreamPhase::Error);
        assert!(!s.starting && !s.live);
        assert_eq!(s.error.as_deref(), Some("@@i18n:err.stream.timeout_ice"));

        // Without ICE warnings, error message uses generic startup timeout text.
        let mut plain = GameStreamState {
            starting: true,
            status: GameStreamPhase::Connecting,
            ..Default::default()
        };
        assert!(check_startup_timeout(&mut plain, Duration::from_secs(25), Duration::from_secs(25)));
        assert_eq!(plain.status, GameStreamPhase::Error);
        assert_eq!(plain.error.as_deref(), Some("@@i18n:err.stream.timeout_start"));

        // Live stream WITHOUT confirmed first frame MUST still trigger startup timeout.
        let mut live_no_frame = GameStreamState {
            live: true,
            starting: false,
            status: GameStreamPhase::Live,
            first_frame_sent: false,
            ..Default::default()
        };
        assert!(check_startup_timeout(&mut live_no_frame, Duration::from_secs(25), Duration::from_secs(25)));
        assert_eq!(live_no_frame.status, GameStreamPhase::Error);
        assert!(!live_no_frame.live);

        // Confirmed live stream is unaffected by startup timeout check.
        let mut live = GameStreamState {
            live: true,
            starting: false,
            status: GameStreamPhase::Live,
            first_frame_sent: true,
            ..Default::default()
        };
        assert!(!check_startup_timeout(&mut live, Duration::from_secs(60), Duration::from_secs(25)));
        assert_eq!(live.status, GameStreamPhase::Live);

        // Prolonged reconnection updates connection_note clearly.
        let mut recon = GameStreamState {
            live: true,
            starting: false,
            status: GameStreamPhase::Reconnecting,
            first_frame_sent: true,
            ..Default::default()
        };
        assert!(check_startup_timeout(&mut recon, Duration::from_secs(30), Duration::from_secs(25)));
        assert_eq!(recon.status, GameStreamPhase::Reconnecting);
        assert_eq!(recon.connection_note.as_deref(), Some("@@i18n:stream.note.reconnecting_slow"));
    }

    #[test]
    fn ffmpeg_restart_audio_warning_and_warning_cap_behave_safely() {
        let mut s = GameStreamState {
            live: true,
            status: GameStreamPhase::Live,
            first_frame_sent: true,
            ..Default::default()
        };
        assert!(apply_log_line(&mut s, "ffmpeg (vídeo) saiu: exit status 1", 100));
        assert_eq!(s.status, GameStreamPhase::Reconnecting);
        assert_eq!(s.reconnect_count, 1);
        assert_eq!(s.connection_note.as_deref(), Some("@@i18n:stream.note.restarting_capture"));

        s.status = GameStreamPhase::Live;
        assert!(apply_log_line(&mut s, "som da transmissão: friendo-audio falhou ao abrir", 200));
        assert_eq!(s.status, GameStreamPhase::Live, "audio warning does not drop video stream");
        assert!(s.last_warning.as_deref().unwrap_or("").contains("stream.warn.audio_detail"));

        // Cap warnings at MAX_STREAM_WARNINGS (5).
        for i in 0..8 {
            push_warning(&mut s, &format!("aviso-{i}"), false);
        }
        assert_eq!(s.warnings.len(), MAX_STREAM_WARNINGS);
        assert_eq!(s.warnings.last().map(String::as_str), Some("aviso-7"));
    }

    #[test]
    fn error_event_clears_active_flags_and_sets_error_phase() {
        let mut s = GameStreamState {
            live: true,
            starting: false,
            status: GameStreamPhase::Live,
            connection_note: Some("Conectado".into()),
            ..Default::default()
        };
        apply_event(&mut s, r#"{"event":"error","message":"conectar no servidor de voz: i/o timeout"}"#, 900);
        assert!(!s.live && !s.starting);
        assert_eq!(s.status, GameStreamPhase::Error);
        assert_eq!(s.connection_note, None);
        assert_eq!(s.error.as_deref(), Some("conectar no servidor de voz: i/o timeout"));
    }

    #[test]
    fn whole_screen_leaves_the_room_voices_out_and_game_mode_uses_the_window() {
        let req = |whole: bool| StreamRequest {
            livekit_url: "wss://x".into(),
            token: "segredo".into(),
            hwnd: 42,
            whole_screen: whole,
            channel_id: "c".into(),
            channel_name: "Sala".into(),
            audio_exe: Some(PathBuf::from(r"C:\FV\som\Friendo Voice Beta.exe")),
            ffmpeg: PathBuf::from("ffmpeg.exe"),
        };
        let game = stream_args(&req(false), 7).join(" ");
        assert!(game.contains("-hwnd 42") && !game.contains("-screen"));
        let screen = stream_args(&req(true), 7).join(" ");
        assert!(screen.contains("-screen -exclude 7"));
        assert!(!screen.contains("segredo"), "the token never goes on the command line");
    }

    #[test]
    fn friendo_audio_is_found_in_the_installer_layout() {
        let app = Path::new(r"C:\Users\x\AppData\Local\Programs\Friendo Voice Beta");
        let c = helper_candidates(app, "som", "friendo-audio.exe");
        assert_eq!(c[0], app.join("som").join("Friendo Voice Beta.exe"));
        assert!(c.contains(&app.join("bin").join("friendo-audio.exe")));
    }
}
