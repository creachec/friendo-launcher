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
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GameStreamState {
    pub live: bool,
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
    child: Child,
    stdin: Option<ChildStdin>,
}

#[derive(Default)]
pub struct GameStreamManager {
    running: Mutex<Option<Running>>,
    state: Arc<Mutex<GameStreamState>>,
}

/// What a line printed by `friendo-stream.exe` does to the state.
pub fn apply_event(state: &mut GameStreamState, line: &str, now_ms: i64) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
        return;
    };
    match v.get("event").and_then(|e| e.as_str()) {
        Some("started") => {
            state.live = true;
            state.starting = false;
            state.error = None;
            state.encoder = v.get("encoder").and_then(|x| x.as_str()).map(str::to_string);
            state.source = v.get("window").and_then(|x| x.as_str()).map(str::to_string);
            state.started_at = Some(now_ms);
        }
        Some("error") => {
            state.live = false;
            state.starting = false;
            state.error = Some(
                v.get("message")
                    .and_then(|x| x.as_str())
                    .unwrap_or("a transmissão falhou")
                    .to_string(),
            );
        }
        Some("ended") => {
            state.live = false;
            state.starting = false;
            let reason = v.get("reason").and_then(|x| x.as_str()).unwrap_or("");
            // Stopping on purpose is not an error; the window closing or the server dropping is.
            if !reason.is_empty() && !reason.contains("launcher") {
                state.error = Some(reason.to_string());
            }
        }
        _ => {}
    }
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

/// The stream program's own log (`logs\friendo-stream.log`), for when the sound or the
/// picture does not come through.
fn stream_log() -> Stdio {
    let dir = crate::app_data_dir().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    std::fs::File::create(dir.join("friendo-stream.log")).map(Stdio::from).unwrap_or_else(|_| Stdio::null())
}

impl GameStreamManager {
    pub fn state(&self) -> GameStreamState {
        self.refresh_exit();
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// Notices a stream program that died without saying so.
    fn refresh_exit(&self) {
        let mut guard = self.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(r) = guard.as_mut() {
            if let Ok(Some(_)) = r.child.try_wait() {
                *guard = None;
                let mut s = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if s.live || s.starting {
                    s.live = false;
                    s.starting = false;
                    s.error.get_or_insert_with(|| "a transmissão parou".into());
                }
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
        let mut cmd = Command::new(exe);
        cmd.args(stream_args(&req, std::process::id()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stream_log());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(|e| format!("não abriu o friendo-stream: {e}"))?;
        let mut stdin = child.stdin.take();
        if let Some(w) = stdin.as_mut() {
            writeln!(w, "{}", req.token).map_err(|e| e.to_string())?;
            let _ = w.flush();
        }
        let stdout = child.stdout.take();
        {
            let mut s = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            *s = GameStreamState {
                live: false,
                starting: true,
                channel_id: Some(req.channel_id.clone()),
                channel_name: Some(req.channel_name.clone()),
                audio: req.audio_exe.is_some(),
                whole_screen: req.whole_screen,
                ..Default::default()
            };
        }
        let state = self.state.clone();
        if let Some(out) = stdout {
            std::thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    let snapshot = {
                        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        let before = s.clone();
                        apply_event(&mut s, &line, chrono::Utc::now().timestamp_millis());
                        (before != *s).then(|| s.clone())
                    };
                    if let Some(s) = snapshot {
                        on_change(s);
                    }
                }
                // The program ended: make sure the state says so.
                let s = {
                    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if s.live || s.starting {
                        s.live = false;
                        s.starting = false;
                        s.error.get_or_insert_with(|| "a transmissão parou".into());
                    }
                    s.clone()
                };
                on_change(s);
            });
        }
        *self.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Running { child, stdin });
        Ok(self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone())
    }

    /// Asks the program to leave the room cleanly, then kills it after 4 s.
    pub fn stop(&self) -> GameStreamState {
        let taken = self.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        if let Some(mut r) = taken {
            if let Some(mut w) = r.stdin.take() {
                let _ = writeln!(w, "stop");
                let _ = w.flush();
            }
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_secs(4) {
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
        let mut s = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.live = false;
        s.starting = false;
        s.clone()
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
        let mut s = GameStreamState { starting: true, ..Default::default() };
        apply_event(&mut s, r#"{"event":"started","encoder":"h264_nvenc","window":"TowerFall","ms":800}"#, 7);
        assert!(s.live && !s.starting);
        assert_eq!(s.encoder.as_deref(), Some("h264_nvenc"));
        assert_eq!(s.source.as_deref(), Some("TowerFall"));
        assert_eq!(s.started_at, Some(7));
        apply_event(&mut s, r#"{"event":"stats","stats":{}}"#, 8);
        assert!(s.live);
        apply_event(&mut s, r#"{"event":"ended","reason":"parado pelo launcher"}"#, 9);
        assert!(!s.live);
        assert_eq!(s.error, None, "parar de propósito não é erro");
        apply_event(&mut s, r#"{"event":"ended","reason":"janela fechou"}"#, 10);
        assert_eq!(s.error.as_deref(), Some("janela fechou"));
        apply_event(&mut s, "lixo que não é json", 11);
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
