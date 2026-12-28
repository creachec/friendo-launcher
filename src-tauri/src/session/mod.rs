pub mod modo_gamer;

use crate::achievements;
use crate::db::Database;
use crate::models::{
    AchievementRecord, ActiveGameSession, EmulatorProfile, GameProviderId, GameRecord,
    SessionLaunchFailure, SessionRecap, ShellSettings,
};
use crate::providers::{self, steam};
use crate::session::modo_gamer::ModoGamerManager;
use crate::vault::SecretVault;
use anyhow::{anyhow, Result};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use tauri::Emitter;

const STARTUP_WAIT_SECS: u64 = 45;
const EXIT_GRACE_SECS: u64 = 3;
/// How often the live session monitor walks the capture folders.
const SCREENSHOT_SCAN_INTERVAL_SECS: u64 = 5;
const ACHIEVEMENT_POLL_INTERVAL_SECS: u64 = 20;

const IGNORED_HELPER_EXES: &[&str] = &[
    "easyanticheat.exe",
    "easyanticheat_eos.exe",
    "start_protected_game.exe",
    "battleye.exe",
    "beservice.exe",
    "unrealcefsubprocess.exe",
    "crashreportclient.exe",
    "epicwebhelper.exe",
    "steamwebhelper.exe",
    "gamelaunchhelper.exe",
    "ue4prereqsetup_x64.exe",
];

struct ActiveSessionState {
    pause_in_hud: bool,
    session: ActiveGameSession,
    game: GameRecord,
    started_instant: Instant,
    music_ts: Option<f64>,
    cancel: Arc<AtomicBool>,
    baseline_unlocked_ids: HashSet<String>,
    baseline_screenshots: HashSet<PathBuf>,
    earned_trophies: Vec<AchievementRecord>,
    new_screenshots: Vec<String>,
    /// What the monitor watches; kept here so "Encerrar jogo" can close the same processes.
    spawned_pid: Option<u32>,
    xbox_pfn: Option<String>,
    /// Owned process handle (emulators and direct executables) so we capture exact exit codes.
    child: Arc<Mutex<Option<std::process::Child>>>,
}

#[derive(Default)]
struct OpReservation {
    /// Games currently undergoing save backup or restore.
    saving: HashSet<String>,
    /// Games currently in the middle of launching (before `active` is populated).
    launching: HashSet<String>,
}

/// Releases a save-operation reservation when dropped.
pub(crate) struct SaveOpGuard<'a> {
    ops: &'a Mutex<OpReservation>,
    game_id: String,
}

impl Drop for SaveOpGuard<'_> {
    fn drop(&mut self) {
        self.ops.lock().unwrap_or_else(std::sync::PoisonError::into_inner).saving.remove(&self.game_id);
    }
}

struct LaunchOpGuard<'a> {
    ops: &'a Mutex<OpReservation>,
    game_id: String,
}

impl Drop for LaunchOpGuard<'_> {
    fn drop(&mut self) {
        self.ops.lock().unwrap_or_else(std::sync::PoisonError::into_inner).launching.remove(&self.game_id);
    }
}

/// Manages the active launched game lifecycle, Standby Mode RAM trimming, live playtime &
/// trophy/screenshot tracking, Modo Gamer activation/restoration, and Session Recap generation.
pub struct SessionManager {
    active: Arc<Mutex<Option<ActiveSessionState>>>,
    ops: Mutex<OpReservation>,
    pub modo_gamer: Arc<ModoGamerManager>,
}

impl Default for SessionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionManager {
    pub fn new() -> Self {
        Self {
            active: Arc::new(Mutex::new(None)),
            ops: Mutex::new(OpReservation::default()),
            modo_gamer: Arc::new(ModoGamerManager::new()),
        }
    }

    /// Returns a live snapshot of the currently running game session (with real elapsed time and RSS MB).
    pub fn get_active_session(&self) -> Option<ActiveGameSession> {
        let mut guard = self.active.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let st = guard.as_mut()?;
        st.session.elapsed_ms = st.started_instant.elapsed().as_millis() as u64;
        st.session.standby_rss_mb = Self::current_process_rss_mb();
        st.session.modo_gamer_active = self.modo_gamer.status().active;
        Some(st.session.clone())
    }

    /// Increments the missed-alerts counter on the active Standby session (shown in Session Recap).
    pub fn record_missed_alert(&self) {
        let mut guard = self.active.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(st) = guard.as_mut() {
            st.session.missed_alerts_count = st.session.missed_alerts_count.saturating_add(1);
        }
    }

    /// Reads this process's live resident memory (RSS) in MiB via `sysinfo`.
    pub fn current_process_rss_mb() -> f32 {
        let mut sys = System::new();
        if let Ok(pid) = sysinfo::get_current_pid() {
            sys.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[pid]),
                false,
                ProcessRefreshKind::nothing().with_memory(),
            );
            if let Some(p) = sys.process(pid) {
                return p.memory() as f32 / (1024.0 * 1024.0);
            }
        }
        0.0
    }

    /// Trims our process working set via Win32 `EmptyWorkingSet` when entering Standby Mode.
    pub fn trim_working_set() {
        #[cfg(windows)]
        unsafe {
            use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
            use windows::Win32::System::Threading::GetCurrentProcess;
            let _ = EmptyWorkingSet(GetCurrentProcess());
        }
    }

    /// Launches a real game, enters Standby Mode (hides main window, trims working set, optional Modo Gamer),
    /// and spawns an asynchronous process/trophy/screenshot monitor until game exit.
    pub async fn launch_game(
        &self,
        app_handle: Option<tauri::AppHandle>,
        db: Arc<Database>,
        vault: Arc<SecretVault>,
        game: GameRecord,
        settings: ShellSettings,
        music_ts: Option<f64>,
    ) -> Result<ActiveGameSession> {
        self.launch_game_with_args(app_handle, db, vault, game, settings, music_ts, None, false).await
    }

    /// Same as `launch_game`, with launch arguments for this run only (netplay).
    /// The game record the session keeps, and saves back, is the original one.
    #[allow(clippy::too_many_arguments)]
    pub async fn launch_game_with_args(
        &self,
        app_handle: Option<tauri::AppHandle>,
        db: Arc<Database>,
        vault: Arc<SecretVault>,
        game: GameRecord,
        settings: ShellSettings,
        music_ts: Option<f64>,
        args_for_this_run: Option<String>,
        netplay: bool,
    ) -> Result<ActiveGameSession> {
        let _launch_guard = {
            let guard = self.active.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(existing) = guard.as_ref() {
                return Err(anyhow!(crate::i18n::msg_params(
                    "err.session.already_active",
                    serde_json::json!({ "title": existing.game.title })
                )));
            }
            let mut ops = self.ops.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if ops.saving.contains(&game.id) {
                return Err(anyhow!(crate::i18n::msg_params(
                    "err.session.saves_busy",
                    serde_json::json!({ "title": game.title })
                )));
            }
            if !ops.launching.insert(game.id.clone()) {
                return Err(anyhow!(crate::i18n::msg_params(
                    "session.err.already_opening",
                    serde_json::json!({ "title": game.title })
                )));
            }
            LaunchOpGuard { ops: &self.ops, game_id: game.id.clone() }
        };

        // The cache can hold emulators that were uninstalled since the last scan (or broken
        // EmuDeck shortcuts to powershell.exe): detect again when any entry is not usable.
        let (emulators, refreshed) = providers::emulators::usable_emulators(
            db.get_kv::<Vec<EmulatorProfile>>("detected_emulators").ok().flatten(),
        );
        if refreshed {
            let _ = db.set_kv("detected_emulators", &emulators);
        }

        // Snapshot baseline achievements & screenshots before launch
        let baseline_achs = db.list_achievements(Some(&game.id)).unwrap_or_default();
        let baseline_unlocked_ids: HashSet<String> = baseline_achs
            .iter()
            .filter(|a| a.unlocked)
            .map(|a| a.id.clone())
            .collect();
        let achievements_at_start = if baseline_unlocked_ids.is_empty() {
            game.achievements_unlocked
        } else {
            baseline_unlocked_ids.len() as u32
        };
        let baseline_screenshots = scan_screenshot_files();

        // Launch the actual game process / store URI / Xbox COM AUMID
        let launched = match args_for_this_run {
            Some(args) => {
                let mut run = game.clone();
                run.launch_args = Some(args);
                providers::launch_game_process_handle(&run, &emulators, false)?
            }
            None if !netplay => providers::launch_configured_handle(
                &game,
                &emulators,
                settings.launch_options.get(&game.id).map(String::as_str).unwrap_or(""),
            )?,
            None => providers::launch_game_process_handle(&game, &emulators, false)?,
        };

        let (emulator_id, emulator_name) = resolve_emulator_identity(&game, &emulators);

        Ok(self.attach_launched_session(
            app_handle,
            db,
            vault,
            game,
            settings,
            music_ts,
            netplay,
            launched,
            baseline_unlocked_ids,
            achievements_at_start,
            baseline_screenshots,
            emulator_id,
            emulator_name,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn attach_launched_session(
        &self,
        app_handle: Option<tauri::AppHandle>,
        db: Arc<Database>,
        vault: Arc<SecretVault>,
        game: GameRecord,
        settings: ShellSettings,
        music_ts: Option<f64>,
        netplay: bool,
        launched: providers::LaunchedProcess,
        baseline_unlocked_ids: HashSet<String>,
        achievements_at_start: u32,
        baseline_screenshots: HashSet<PathBuf>,
        emulator_id: Option<String>,
        emulator_name: Option<String>,
    ) -> ActiveGameSession {
        let spawned_pid = launched.pid;
        let child_handle = Arc::new(Mutex::new(launched.child));

        // Enter Standby Mode. The launcher stays open BEHIND the game (as Steam Big Picture
        // does): hiding it dropped the user on the desktop while the game loaded and when it
        // closed. The Standby screen pauses the shader and the audio; RAM is trimmed.
        Self::trim_working_set();

        let modo_gamer_active = if settings.modo_gamer_auto_boost {
            self.modo_gamer.activate().active
        } else {
            self.modo_gamer.status().active
        };

        let started_at = chrono::Utc::now().timestamp_millis();
        let session_id = uuid::Uuid::new_v4().to_string();
        let active_session = ActiveGameSession {
            session_id,
            game_id: game.id.clone(),
            game_title: game.title.clone(),
            provider: game.provider.clone(),
            platform_id: game.platform_id.clone(),
            started_at,
            elapsed_ms: 0,
            standby_active: true,
            standby_rss_mb: Self::current_process_rss_mb(),
            achievements_at_start,
            achievements_now: achievements_at_start,
            screenshots_count: 0,
            missed_alerts_count: 0,
            modo_gamer_active,
            loading_stage: "launching".into(),
            loading_note: Some(initial_loading_note(&game.provider).into()),
        };

        let cancel = Arc::new(AtomicBool::new(false));
        let xbox_pfn = game
            .aumid
            .as_deref()
            .and_then(|a| a.split_once('!').map(|(pfn, _)| pfn.to_string()));
        {
            let mut guard = self.active.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            *guard = Some(ActiveSessionState {
                pause_in_hud: !netplay && crate::system::hud_focus::pause_enabled(
                    &game.provider, &game.id, &settings.hud_pause_game_ids,
                ),
                session: active_session.clone(),
                game: game.clone(),
                started_instant: Instant::now(),
                music_ts,
                cancel: Arc::clone(&cancel),
                baseline_unlocked_ids,
                baseline_screenshots,
                earned_trophies: Vec::new(),
                new_screenshots: Vec::new(),
                spawned_pid,
                xbox_pfn: xbox_pfn.clone(),
                child: Arc::clone(&child_handle),
            });
        }

        if let Some(ref app) = app_handle {
            let _ = app.emit("standby-changed", Some(&active_session));
        }

        if let Some(ref app) = app_handle {
            bring_game_to_front(app.clone(), game.clone(), spawned_pid, xbox_pfn.clone(), Arc::clone(&cancel));
        }

        // Spawn async lifecycle monitor task
        let active_arc = Arc::clone(&self.active);
        let modo_gamer_arc = Arc::clone(&self.modo_gamer);
        let monitor_session_id = active_session.session_id.clone();

        // Works from any thread (a sync caller has no Tokio context).
        tauri::async_runtime::spawn(async move {
            monitor_session_loop(
                monitor_session_id,
                active_arc,
                modo_gamer_arc,
                app_handle,
                db,
                vault,
                game,
                settings,
                spawned_pid,
                xbox_pfn,
                child_handle,
                emulator_id,
                emulator_name,
                cancel,
            )
            .await;
        });

        active_session
    }

    /// Force-ends an active session immediately, persisting playtime and returning the `SessionRecap`.
    pub fn force_end_session(&self, db: &Database) -> Option<SessionRecap> {
        self.force_end_session_with_app(None, db)
    }

    /// Force-ends an active session and also restores the Tauri main window & emits events if provided.
    pub fn force_end_session_with_app(
        &self,
        app_handle: Option<&tauri::AppHandle>,
        db: &Database,
    ) -> Option<SessionRecap> {
        let state = {
            let mut guard = self.active.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let st = guard.take()?;
            st.cancel.store(true, Ordering::SeqCst);
            st
        };
        let recap = finalize_taken_session(state, db, &self.modo_gamer, app_handle);
        Some(recap)
    }

    /// "Encerrar jogo": closes the game's processes (politely, then by force) and then
    /// ends the session. Blocks up to `CLOSE_GRACE` + a little: call it off the UI thread.
    pub fn end_game_with_app(
        &self,
        app_handle: Option<&tauri::AppHandle>,
        db: &Database,
    ) -> Option<SessionRecap> {
        let target = {
            let guard = self.active.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let st = guard.as_ref()?;
            // Stop the background monitor before killing processes so manual close never reports a crash.
            st.cancel.store(true, Ordering::SeqCst);
            (st.game.clone(), st.spawned_pid, st.xbox_pfn.clone())
        };
        let (game, pid, pfn) = target;
        close_game_processes(&game, pid, pfn.as_deref(), close_grace_for(&game.provider));
        self.force_end_session_with_app(app_handle, db)
    }
}

fn initial_loading_note(provider: &GameProviderId) -> &'static str {
    if *provider == GameProviderId::Steam {
        "@@i18n:session.loading.steam"
    } else {
        "@@i18n:session.loading.default"
    }
}

fn resolve_emulator_identity(
    game: &GameRecord,
    emulators: &[EmulatorProfile],
) -> (Option<String>, Option<String>) {
    if game.provider != GameProviderId::Emulator {
        return (None, None);
    }
    let found = game
        .emulator_id
        .as_deref()
        .and_then(|id| {
            emulators
                .iter()
                .find(|e| e.id == id && providers::emulators::is_usable_emulator(e))
        })
        .or_else(|| providers::emulators::pick_best_emulator(&game.platform_id, emulators));
    match found {
        Some(emu) => (Some(emu.id.clone()), Some(emu.name.clone())),
        None => (game.emulator_id.clone(), None),
    }
}

fn format_exit_code(code: u32) -> String {
    if code >= 0x8000_0000 {
        let key = match code {
            0xC000_0005 => "session.exit.access_violation",
            0xC000_0135 => "session.exit.missing_dll",
            0xC000_001D => "session.exit.illegal_instruction",
            0xC000_00FD => "session.exit.stack_overflow",
            0xC000_0409 => "session.exit.fatal_runtime",
            _ => "session.exit.windows_exception",
        };
        crate::i18n::msg_params(key, serde_json::json!({ "hex": format!("{code:08X}") }))
    } else {
        crate::i18n::msg_params("session.exit.code", serde_json::json!({ "code": code }))
    }
}

/// Classifies whether an exited game/emulator session represents a launch failure or crash
/// that must NOT be counted as playtime or saved to session history.
#[allow(clippy::too_many_arguments)]
pub fn classify_session_exit(
    provider: &GameProviderId,
    duration_ms: u64,
    exit_code: Option<u32>,
    seen_running: bool,
    rom_path: Option<&str>,
    emulator_name: Option<&str>,
    game_id: &str,
    game_title: &str,
    emulator_id: Option<&str>,
) -> Option<SessionLaunchFailure> {
    let is_emulator = *provider == GameProviderId::Emulator;
    let is_win_exception = exit_code.is_some_and(|c| c >= 0x8000_0000);
    let is_crash_exception =
        is_win_exception && ((is_emulator && duration_ms < 120_000) || duration_ms < 60_000);
    let is_early_nonzero = exit_code.is_some_and(|c| c != 0) && duration_ms < 20_000;
    let never_started = !seen_running
        && matches!(provider, GameProviderId::Emulator | GameProviderId::Manual)
        && exit_code != Some(0);

    if !is_crash_exception && !is_early_nonzero && !never_started {
        return None;
    }

    let cleaned_rom = rom_path.map(str::trim).filter(|s| !s.is_empty());
    let is_nsz = cleaned_rom.is_some_and(|p| {
        let low = p.to_ascii_lowercase();
        low.ends_with(".nsz") || low.ends_with(".xcz")
    });
    let missing_rom = cleaned_rom.is_some_and(|p| !Path::new(p).is_file());

    let actor = if is_emulator {
        emulator_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| crate::i18n::msg("session.actor.emulator"))
    } else if !game_title.trim().is_empty() {
        game_title.trim().to_string()
    } else {
        crate::i18n::msg("session.actor.game")
    };

    let secs = format!("{:.1}", (duration_ms as f64 / 1000.0).max(0.1));
    let reason = if never_started && exit_code.is_none() {
        crate::i18n::msg_params("session.reason.never_started", serde_json::json!({ "actor": actor }))
    } else if let Some(code) = exit_code {
        let detail = format_exit_code(code);
        if code >= 0x8000_0000 {
            crate::i18n::msg_params(
                "session.reason.crashed",
                serde_json::json!({ "actor": actor, "secs": secs, "detail": detail }),
            )
        } else {
            crate::i18n::msg_params(
                "session.reason.closed_early",
                serde_json::json!({ "actor": actor, "secs": secs, "detail": detail }),
            )
        }
    } else {
        crate::i18n::msg_params("session.reason.closed_after_start", serde_json::json!({ "actor": actor }))
    };

    let mut hints: Vec<String> = Vec::new();
    if missing_rom {
        if let Some(p) = cleaned_rom {
            hints.push(crate::i18n::msg_params(
                "session.hint.missing_rom",
                serde_json::json!({ "path": p }),
            ));
        }
    }
    if is_nsz {
        let emu_label = emulator_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| crate::i18n::msg("session.actor.emulator"));
        hints.push(crate::i18n::msg_params(
            "session.hint.nsz_compressed",
            serde_json::json!({ "emulator": emu_label }),
        ));
    }
    if is_emulator {
        hints.push(crate::i18n::msg("session.hint.check_emulator"));
    } else if hints.is_empty() {
        hints.push(crate::i18n::msg("session.hint.check_game_files"));
    }

    Some(SessionLaunchFailure {
        game_id: game_id.to_string(),
        game_title: game_title.to_string(),
        provider: provider.clone(),
        emulator_id: emulator_id.map(str::to_string),
        emulator_name: emulator_name.map(str::to_string),
        exit_code,
        duration_ms,
        reason,
        hint: Some(hints.join("\n")),
        is_nsz,
        missing_rom,
    })
}

#[cfg(windows)]
struct ProcessExitHandle(isize);

#[cfg(windows)]
impl ProcessExitHandle {
    fn open(pid: u32) -> Option<Self> {
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        if handle.0.is_null() {
            None
        } else {
            Some(Self(handle.0 as isize))
        }
    }

    fn try_exit_code(&self) -> Option<u32> {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Threading::GetExitCodeProcess;
        const STILL_ACTIVE_CODE: u32 = 259;
        let mut code = STILL_ACTIVE_CODE;
        let ok = unsafe {
            GetExitCodeProcess(HANDLE(self.0 as *mut core::ffi::c_void), &mut code)
        }
        .is_ok();
        if ok && code != STILL_ACTIVE_CODE {
            Some(code)
        } else {
            None
        }
    }
}

#[cfg(windows)]
impl Drop for ProcessExitHandle {
    fn drop(&mut self) {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        unsafe {
            let _ = CloseHandle(HANDLE(self.0 as *mut core::ffi::c_void));
        }
    }
}

/// Resolves the emulator executable filename for an emulated ROM record.
fn emulator_exe_name(game: &GameRecord, emulators: &[EmulatorProfile]) -> Option<String> {
    if game.provider != GameProviderId::Emulator {
        return None;
    }
    let emu = game
        .emulator_id
        .as_deref()
        .and_then(|id| emulators.iter().find(|e| e.id == id && providers::emulators::is_usable_emulator(e)))
        .or_else(|| providers::emulators::pick_best_emulator(&game.platform_id, emulators).filter(|e| providers::emulators::is_usable_emulator(e)))?;
    Path::new(&emu.executable_path)
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_lowercase())
}

fn is_emulator_process_running(sys: &System, emu_exe_lower: &str) -> bool {
    sys.processes().values().any(|p| {
        let name = p.name().to_string_lossy().to_lowercase();
        name == emu_exe_lower
            || p.exe()
                .and_then(|e| e.file_name())
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case(emu_exe_lower))
    })
}

impl SessionManager {
    /// Reserves `game` for a save backup or restore, preventing concurrent game launch and
    /// verifying that neither an active session nor an external game/emulator process is running.
    pub(crate) fn begin_save_op<'a>(&'a self, game: &GameRecord, db: &Database, verb: &str) -> Result<SaveOpGuard<'a>> {
        let close_err = || {
            let key = if verb == "restaurar" || verb == "restore" {
                "err.saves.close_game_restore"
            } else {
                "err.saves.close_game_backup"
            };
            anyhow!(crate::i18n::msg(key))
        };
        let active_info = {
            let active = self.active.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut ops = self.ops.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if ops.launching.contains(&game.id) {
                return Err(close_err());
            }
            let same_active = active.as_ref().filter(|st| st.game.id == game.id);
            if same_active.is_some() {
                return Err(close_err());
            }
            ops.saving.insert(game.id.clone());
            active.as_ref().map(|st| (st.spawned_pid, st.xbox_pfn.clone()))
        };
        let guard = SaveOpGuard { ops: &self.ops, game_id: game.id.clone() };
        let mut sys = System::new();
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
        );
        let (pid, pfn) = active_info.unwrap_or((None, None));
        let running = if game.provider == GameProviderId::Emulator {
            let emulators = db.get_kv::<Vec<EmulatorProfile>>("detected_emulators").ok().flatten().unwrap_or_default();
            emulator_exe_name(game, &emulators).is_some_and(|exe| is_emulator_process_running(&sys, &exe))
        } else {
            is_game_running_now(&sys, game, pid, pfn.as_deref())
        };
        if running {
            return Err(close_err());
        }
        Ok(guard)
    }
}

impl SessionManager {
    /// Take one session snapshot. Never apply another game's pause preference
    /// if the session changes during process enumeration.
    pub(crate) fn hud_target(&self) -> Option<(Vec<u32>, bool)> {
        let (id, game, pid, pfn) = {
            let guard = self.active.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let st = guard.as_ref()?;
            (st.session.session_id.clone(), st.game.clone(), st.spawned_pid, st.xbox_pfn.clone())
        };
        let mut sys = System::new();
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All, true,
            ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
        );
        let matches = matching_game_pids(&sys, &game, pid, pfn.as_deref());
        let pids = closable_pids(&sys, &matches).into_iter()
            .filter(|pid| sys.process(*pid).is_some_and(|p| {
                let name = p.name().to_string_lossy().to_lowercase();
                !IGNORED_HELPER_EXES.contains(&name.as_str()) && !is_generic_launcher_exe(&name)
            }))
            .map(|pid| pid.as_u32()).collect();
        let guard = self.active.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let current = guard.as_ref()?;
        (current.session.session_id == id).then_some((pids, current.pause_in_hud))
    }

    /// PIDs of the running game (for its own volume in the Windows mixer).
    pub fn active_game_pids(&self) -> Vec<u32> {
        let target = {
            let guard = self.active.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match guard.as_ref() {
                Some(st) => (st.game.clone(), st.spawned_pid, st.xbox_pfn.clone()),
                None => return Vec::new(),
            }
        };
        let (game, pid, pfn) = target;
        let mut sys = System::new();
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
        );
        matching_game_pids(&sys, &game, pid, pfn.as_deref())
            .into_iter()
            .map(|p| p.as_u32())
            .collect()
    }
}

/// How long a game gets to close its own windows before it is terminated.
const CLOSE_GRACE: Duration = Duration::from_secs(5);

/// Emulators are closed at once: asked to close, Eden (like yuzu) opens its own
/// "stop emulation?" dialog, which only the mouse could answer. The HUD already
/// asked, and the emulated game's saves are on disk the moment the game saves.
pub(crate) fn close_grace_for(provider: &GameProviderId) -> Duration {
    if *provider == GameProviderId::Emulator {
        Duration::ZERO
    } else {
        CLOSE_GRACE
    }
}

/// Processes "Encerrar jogo" must never touch, even if they match a game's folder or PID.
const NEVER_CLOSE_EXES: &[&str] = &[
    "explorer.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "steamservice.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "xboxpcapp.exe",
    "gamingservices.exe",
    "msedgewebview2.exe",
    "friendo-launcher.exe",
    "cmd.exe",
    "powershell.exe",
    "conhost.exe",
];

/// Every PID that belongs to the running game, by the same rules the monitor uses.
fn matching_game_pids(
    sys: &System,
    game: &GameRecord,
    spawned_pid: Option<u32>,
    xbox_pfn: Option<&str>,
) -> Vec<Pid> {
    let mut out: Vec<Pid> = Vec::new();
    if let Some(pid) = spawned_pid {
        let pid = Pid::from_u32(pid);
        if sys.process(pid).is_some() {
            out.push(pid);
        }
    }

    let target_exe_lower = game
        .executable_path
        .as_deref()
        .and_then(|p| Path::new(p).file_name())
        .and_then(|s| s.to_str())
        .map(|s| s.to_lowercase());

    let install_dir_lower = game
        .install_dir
        .as_deref()
        .map(|d| d.replace('/', "\\").trim_end_matches('\\').to_lowercase())
        .filter(|d| {
            d.len() >= 4
                && !d.eq_ignore_ascii_case(r"c:\windows")
                && !d.eq_ignore_ascii_case(r"c:\windows\system32")
        });

    let pfn_lower = xbox_pfn.map(|s| s.to_lowercase());

    for (pid, proc_info) in sys.processes() {
        if out.contains(pid) {
            continue;
        }
        // Xbox / GamingServices PackageFamilyName (checked BEFORE helper-exe filtering so
        // active GDK GameLaunchHelper bootstrappers are tracked).
        if let Some(ref want_pfn) = pfn_lower {
            if let Some(proc_pfn) = get_process_package_family_name(pid.as_u32()) {
                if proc_pfn.eq_ignore_ascii_case(want_pfn) {
                    out.push(*pid);
                    continue;
                }
            }
        }

        let pname = proc_info.name().to_string_lossy().to_lowercase();
        if IGNORED_HELPER_EXES.contains(&pname.as_str()) {
            continue;
        }

        if let Some(ref want_exe) = target_exe_lower {
            if !is_generic_launcher_exe(want_exe) && pname == *want_exe {
                out.push(*pid);
                continue;
            }
        }

        if let Some(ref want_dir) = install_dir_lower {
            if let Some(exe_path) = proc_info.exe() {
                let exe_str = exe_path.to_string_lossy().replace('/', "\\").to_lowercase();
                if exe_str.starts_with(want_dir.as_str())
                    && exe_str[want_dir.len()..].starts_with('\\')
                {
                    out.push(*pid);
                }
            }
        }
    }
    out
}

/// Which of `pids` "Encerrar jogo" may close: never the launcher itself, a store client,
/// the shell or a console host.
fn closable_pids(sys: &System, pids: &[Pid]) -> Vec<Pid> {
    let own = sysinfo::get_current_pid().ok();
    pids.iter()
        .copied()
        .filter(|pid| Some(*pid) != own)
        .filter(|pid| {
            sys.process(*pid)
                .map(|p| {
                    let name = p.name().to_string_lossy().to_lowercase();
                    !NEVER_CLOSE_EXES.contains(&name.as_str())
                })
                .unwrap_or(false)
        })
        .collect()
}

/// Asks the game's windows to close (`WM_CLOSE`), waits up to `grace`, then terminates
/// whatever is left. Returns how many processes were found.
pub(crate) fn close_game_processes(
    game: &GameRecord,
    spawned_pid: Option<u32>,
    xbox_pfn: Option<&str>,
    grace: Duration,
) -> usize {
    let refresh_kind = ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet);
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind);
    let pids = closable_pids(&sys, &matching_game_pids(&sys, game, spawned_pid, xbox_pfn));
    if pids.is_empty() {
        return 0;
    }
    if grace.is_zero() {
        for pid in &pids {
            if let Some(p) = sys.process(*pid) {
                let _ = p.kill();
            }
        }
        return pids.len();
    }
    post_close_to_windows(&pids);

    let deadline = Instant::now() + grace;
    loop {
        std::thread::sleep(Duration::from_millis(250));
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind);
        let alive: Vec<Pid> = pids.iter().copied().filter(|p| sys.process(*p).is_some()).collect();
        if alive.is_empty() {
            break;
        }
        if Instant::now() >= deadline {
            for pid in alive {
                if let Some(p) = sys.process(pid) {
                    let _ = p.kill();
                }
            }
            break;
        }
    }
    pids.len()
}

#[cfg(windows)]
fn post_close_to_windows(pids: &[Pid]) {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
    };
    let wanted: Vec<u32> = pids.iter().map(|p| p.as_u32()).collect();
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let wanted = &*(lparam.0 as *const Vec<u32>);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if wanted.contains(&pid) && IsWindowVisible(hwnd).as_bool() {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&wanted as *const Vec<u32> as isize));
    }
}

#[cfg(not(windows))]
fn post_close_to_windows(_pids: &[Pid]) {}

/// How long after launch the game's window is pulled to the front.
const FRONT_WINDOW: Duration = Duration::from_secs(45);

/// Whether the game's window should be pulled to the front now: only from the
/// launcher itself (or nothing), never from an app the user switched to.
pub fn should_pull_game_front(foreground: isize, foreground_pid: u32, game_window: isize, own_pid: u32) -> bool {
    game_window != 0 && foreground != game_window && (foreground == 0 || foreground_pid == own_pid)
}

/// The launcher stays open behind the game, and Windows' foreground lock let it keep
/// the front: Eden opened behind it. Watches for the game's window for a while after
/// launch and brings it forward, until it has held the front for ~2 s.
fn bring_game_to_front(
    app: tauri::AppHandle,
    game: GameRecord,
    spawned_pid: Option<u32>,
    xbox_pfn: Option<String>,
    cancel: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        let own = std::process::id();
        let deadline = Instant::now() + FRONT_WINDOW;
        let mut sys = System::new();
        let mut pids: Vec<u32> = Vec::new();
        let mut in_front = 0;
        let mut tick = 0u32;
        while Instant::now() < deadline && !cancel.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(500));
            // The process list is costly (Xbox games check every package): every 2 s.
            if pids.is_empty() || tick.is_multiple_of(4) {
                sys.refresh_processes_specifics(
                    ProcessesToUpdate::All,
                    true,
                    ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
                );
                pids = closable_pids(&sys, &matching_game_pids(&sys, &game, spawned_pid, xbox_pfn.as_deref()))
                    .into_iter()
                    .map(|p| p.as_u32())
                    .collect();
            }
            tick += 1;
            let Some(win) = main_window_of(&pids) else { continue };
            let fg = crate::system::hud_focus::foreground_window();
            if fg == win {
                in_front += 1;
                if in_front >= 4 {
                    break;
                }
                continue;
            }
            in_front = 0;
            if should_pull_game_front(fg, crate::system::hud_focus::window_pid(fg), win, own) {
                let _ = app.run_on_main_thread(move || {
                    if !crate::system::hud_focus::is_open() {
                        crate::system::hud_focus::bring_to_front(win);
                    }
                });
            }
        }
    });
}

/// The game's main window: the largest visible top-level window (not a tool window, no owner)
/// of one of `pids`. Used to stream the game.
#[cfg(windows)]
pub fn main_window_of(pids: &[u32]) -> Option<isize> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId,
        IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
    };
    struct Ctx<'a> {
        wanted: &'a [u32],
        best: Option<(i64, isize)>,
    }
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if !ctx.wanted.contains(&pid) || !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        if GetWindow(hwnd, GW_OWNER).map(|o| !o.0.is_null()).unwrap_or(false) {
            return BOOL(1);
        }
        if (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32) & WS_EX_TOOLWINDOW.0 != 0 {
            return BOOL(1);
        }
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_ok() {
            let area = i64::from(r.right - r.left) * i64::from(r.bottom - r.top);
            if area > 0 && ctx.best.map(|(a, _)| area > a).unwrap_or(true) {
                ctx.best = Some((area, hwnd.0 as isize));
            }
        }
        BOOL(1)
    }
    let mut ctx = Ctx { wanted: pids, best: None };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.best.map(|(_, h)| h)
}

#[cfg(not(windows))]
pub fn main_window_of(_pids: &[u32]) -> Option<isize> {
    None
}

#[allow(clippy::too_many_arguments)]
async fn monitor_session_loop(
    session_id: String,
    active_arc: Arc<Mutex<Option<ActiveSessionState>>>,
    modo_gamer: Arc<ModoGamerManager>,
    app_handle: Option<tauri::AppHandle>,
    db: Arc<Database>,
    vault: Arc<SecretVault>,
    game: GameRecord,
    settings: ShellSettings,
    spawned_pid: Option<u32>,
    xbox_pfn: Option<String>,
    child_handle: Arc<Mutex<Option<std::process::Child>>>,
    emulator_id: Option<String>,
    emulator_name: Option<String>,
    cancel: Arc<AtomicBool>,
) {
    let mut sys = System::new();
    let refresh_kind = ProcessRefreshKind::nothing()
        .with_memory()
        .with_exe(UpdateKind::OnlyIfNotSet);

    #[cfg(windows)]
    let pid_exit_handle = if child_handle
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_none()
    {
        spawned_pid.and_then(ProcessExitHandle::open)
    } else {
        None
    };

    let mut seen_running = false;
    let mut seen_running_at: Option<Instant> = None;
    let mut current_stage: &'static str = "launching";
    let mut captured_exit_code: Option<u32> = None;
    let mut child_exited = false;
    let mut wait_elapsed_secs = 0u64;
    let mut missing_streak_secs = 0u64;
    let mut last_ach_poll = Instant::now();
    // First pass scans right away so the counter is correct from the start.
    let mut last_shot_scan = Instant::now()
        .checked_sub(Duration::from_secs(SCREENSHOT_SCAN_INTERVAL_SECS))
        .unwrap_or_else(Instant::now);

    loop {
        if cancel.load(Ordering::SeqCst) {
            return;
        }

        let mut child_alive = false;
        if !child_exited {
            let mut guard = child_handle
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(ch) = guard.as_mut() {
                match ch.try_wait() {
                    Ok(Some(status)) => {
                        captured_exit_code = status.code().map(|c| c as u32);
                        child_exited = true;
                        *guard = None;
                    }
                    Ok(None) => {
                        child_alive = true;
                    }
                    Err(_) => {
                        child_exited = true;
                        *guard = None;
                    }
                }
            }
        }

        #[cfg(windows)]
        if captured_exit_code.is_none() {
            if let Some(ref handle) = pid_exit_handle {
                if let Some(code) = handle.try_exit_code() {
                    captured_exit_code = Some(code);
                    child_exited = true;
                }
            }
        }

        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind);
        let pids = matching_game_pids(&sys, &game, spawned_pid, xbox_pfn.as_deref());
        let running = child_alive || is_game_running_with_pids(&game, &pids);

        if running {
            if !seen_running {
                seen_running = true;
                seen_running_at = Some(Instant::now());
            }
            missing_streak_secs = 0;
        } else if child_exited
            && (captured_exit_code.is_some_and(|c| c != 0)
                || game.provider == GameProviderId::Emulator)
        {
            // Owned emulator/direct process exited with error (or emulator finished): stop immediately.
            break;
        } else if !seen_running {
            wait_elapsed_secs += 1;
            // If a direct manual game executable is a bootstrapper that exits cleanly (code 0)
            // before spawning the real game process, keep waiting up to STARTUP_WAIT_SECS.
            let startup_limit = if child_exited && captured_exit_code.is_some_and(|c| c != 0) {
                EXIT_GRACE_SECS + 2
            } else {
                STARTUP_WAIT_SECS
            };
            if wait_elapsed_secs >= startup_limit {
                break;
            }
        } else {
            missing_streak_secs += 1;
            if missing_streak_secs >= EXIT_GRACE_SECS {
                break;
            }
        }

        // Update loading stage/note for Standby feedback
        let (target_stage, target_note): (&'static str, Option<String>) = if !seen_running {
            ("launching", Some(initial_loading_note(&game.provider).into()))
        } else if current_stage == "running" {
            ("running", None)
        } else {
            let pid_u32s: Vec<u32> = pids.iter().map(|p| p.as_u32()).collect();
            let has_visible_window = main_window_of(&pid_u32s).is_some();
            let running_for = seen_running_at
                .map(|t| t.elapsed())
                .unwrap_or(Duration::ZERO);
            if has_visible_window || running_for >= Duration::from_secs(3) {
                ("running", None)
            } else {
                (
                    "loading",
                    Some("Carregando o jogo… Jogos em HD podem levar alguns instantes.".into()),
                )
            }
        };
        current_stage = target_stage;

        // Update live elapsed time, RSS, loading stage, and newly captured screenshots
        let current_rss = SessionManager::current_process_rss_mb();
        // Walking every capture folder each second is heavy during gameplay; every few seconds
        // is plenty for the live counter (the session end does its own final scan).
        let current_shots = if last_shot_scan.elapsed() >= Duration::from_secs(SCREENSHOT_SCAN_INTERVAL_SECS) {
            last_shot_scan = Instant::now();
            Some(scan_screenshot_files())
        } else {
            None
        };
        let mut stage_changed_snapshot: Option<ActiveGameSession> = None;
        {
            let mut guard = active_arc.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(st) = guard.as_mut().filter(|st| st.session.session_id == session_id) {
                st.session.elapsed_ms = st.started_instant.elapsed().as_millis() as u64;
                st.session.standby_rss_mb = current_rss;
                if st.session.loading_stage != target_stage || st.session.loading_note != target_note
                {
                    st.session.loading_stage = target_stage.to_string();
                    st.session.loading_note = target_note;
                    stage_changed_snapshot = Some(st.session.clone());
                }
                if let Some(current_shots) = current_shots {
                    let mut added: Vec<String> = current_shots
                        .difference(&st.baseline_screenshots)
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect();
                    added.sort();
                    st.session.screenshots_count = added.len() as u32;
                    st.new_screenshots = added;
                }
            } else {
                return;
            }
        }
        if let (Some(ref app), Some(ref snapshot)) = (&app_handle, &stage_changed_snapshot) {
            let _ = app.emit("standby-changed", Some(snapshot));
        }

        // Live achievement polling every ~20 seconds while in-game
        if seen_running && last_ach_poll.elapsed() >= Duration::from_secs(ACHIEVEMENT_POLL_INTERVAL_SECS) {
            last_ach_poll = Instant::now();
            if let Ok(summary) =
                achievements::fetch_game_achievements(&db, &vault, &settings, &game).await
            {
                let mut newly_unlocked = Vec::new();
                {
                    let mut guard = active_arc.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    // The network await above may outlive this session: never touch the next one.
                    if let Some(st) = guard.as_mut().filter(|st| st.session.session_id == session_id) {
                        st.session.achievements_now = summary.unlocked;
                        for ach in &summary.achievements {
                            if ach.unlocked
                                && !st.baseline_unlocked_ids.contains(&ach.id)
                                && !st.earned_trophies.iter().any(|e| e.id == ach.id)
                            {
                                st.earned_trophies.push(ach.clone());
                                newly_unlocked.push(ach.clone());
                            }
                        }
                    }
                }
                if let Some(ref app) = app_handle {
                    for ach in newly_unlocked {
                        let _ = app.emit("achievement-unlocked", &ach);
                    }
                }
            }
        }

        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    if cancel.load(Ordering::SeqCst) {
        return;
    }

    let duration_ms = {
        let guard = active_arc.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .as_ref()
            .filter(|st| st.session.session_id == session_id)
            .map(|st| st.started_instant.elapsed().as_millis() as u64)
    };
    let Some(duration_ms) = duration_ms else {
        return;
    };

    let rom_path = if game.provider == GameProviderId::Emulator {
        game.executable_path.as_deref()
    } else {
        None
    };

    // A manual `.url` game launched via URI (e.g. `steam://rungameid/...`) has no trackable
    // executable or PID; do not misclassify its lack of a spawned PID as a launch failure.
    let untracked_manual_uri = game.provider == GameProviderId::Manual
        && game.launch_uri.is_some()
        && game.executable_path.is_none()
        && captured_exit_code.is_none();

    if let Some(failure) = (!untracked_manual_uri)
        .then(|| {
            classify_session_exit(
                &game.provider,
                duration_ms,
                captured_exit_code,
                seen_running,
                rom_path,
                emulator_name.as_deref(),
                &game.id,
                &game.title,
                emulator_id.as_deref(),
            )
        })
        .flatten()
    {
        let maybe_state = {
            let mut guard = active_arc.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.as_ref().is_some_and(|st| st.session.session_id == session_id) {
                guard.take()
            } else {
                None
            }
        };
        if let Some(state) = maybe_state {
            abort_failed_session(state, failure, &modo_gamer, app_handle.as_ref());
        }
        return;
    }

    // Final achievement poll right after exit so trophies popped in the final seconds appear in SessionRecap
    if let Ok(summary) = achievements::fetch_game_achievements(&db, &vault, &settings, &game).await {
        let mut guard = active_arc.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(st) = guard.as_mut().filter(|st| st.session.session_id == session_id) {
            st.session.achievements_now = summary.unlocked;
            for ach in &summary.achievements {
                if ach.unlocked
                    && !st.baseline_unlocked_ids.contains(&ach.id)
                    && !st.earned_trophies.iter().any(|e| e.id == ach.id)
                {
                    st.earned_trophies.push(ach.clone());
                }
            }
        }
    }

    // Take session atomically (avoids double-finalization if force_end_session raced us).
    // Only take *our* session: if the user force-ended and launched another game during the
    // final achievements fetch, that new session belongs to its own monitor.
    let maybe_state = {
        let mut guard = active_arc.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.as_ref().is_some_and(|st| st.session.session_id == session_id) {
            guard.take()
        } else {
            None
        }
    };

    if let Some(state) = maybe_state {
        let _ = finalize_taken_session(state, &db, &modo_gamer, app_handle.as_ref());
    }
}

fn abort_failed_session(
    state: ActiveSessionState,
    failure: SessionLaunchFailure,
    modo_gamer: &ModoGamerManager,
    app_handle: Option<&tauri::AppHandle>,
) {
    if let Ok(mut ch) = state.child.lock() {
        *ch = None;
    }

    crate::system::diag::log(format!(
        "session: launch failed for {} ({}): {} (exit={:?}, duration_ms={})",
        failure.game_title,
        failure.game_id,
        failure.reason,
        failure.exit_code,
        failure.duration_ms
    ));

    if modo_gamer.status().active {
        modo_gamer.restore();
    }

    if let Some(app) = app_handle {
        crate::restore_main_window(app);
        let _ = app.emit("standby-changed", Option::<ActiveGameSession>::None);
        let _ = app.emit("session-launch-failed", &failure);
    }
}

fn finalize_taken_session(
    mut state: ActiveSessionState,
    db: &Database,
    modo_gamer: &ModoGamerManager,
    app_handle: Option<&tauri::AppHandle>,
) -> SessionRecap {
    if let Ok(mut ch) = state.child.lock() {
        *ch = None;
    }
    let ended_at = chrono::Utc::now().timestamp_millis();
    let duration_ms = state.started_instant.elapsed().as_millis().max(1) as u64;

    // Final screenshot check
    let current_shots = scan_screenshot_files();
    let mut new_shots: Vec<String> = current_shots
        .difference(&state.baseline_screenshots)
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    new_shots.sort();
    if new_shots.len() > state.new_screenshots.len() {
        state.new_screenshots = new_shots;
    }
    // Everything captured during the session (Steam F12, Game Bar, NVIDIA clips, the HUD)
    // also lands in `Friendo Screenshots\<Jogo>`; the originals stay where they were.
    if !state.new_screenshots.is_empty() {
        let root = crate::media::capture::friendo_screenshots_root(&db.get_settings().screenshots_folder);
        let files: Vec<PathBuf> = state.new_screenshots.iter().map(PathBuf::from).collect();
        let copies = crate::media::capture::copy_into_game_folder(&root, &state.game.title, &files);
        if !copies.is_empty() {
            state.new_screenshots = copies.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        }
    }

    // Update game stats in SQLite (`play_time_ms`, `play_count`, `last_played_at`, screenshots)
    let mut updated_game = db
        .get_game(&state.game.id)
        .ok()
        .flatten()
        .unwrap_or_else(|| state.game.clone());
    updated_game.play_time_ms = updated_game.play_time_ms.saturating_add(duration_ms);
    updated_game.play_count = updated_game.play_count.saturating_add(1);
    updated_game.last_played_at = Some(ended_at);
    if state.session.achievements_now > updated_game.achievements_unlocked {
        updated_game.achievements_unlocked = state.session.achievements_now;
    }
    for shot in &state.new_screenshots {
        if !updated_game.screenshots.iter().any(|s| s == shot) {
            updated_game.screenshots.push(shot.clone());
        }
    }
    let _ = db.save_game_exact(&updated_game);

    let recap = SessionRecap {
        session_id: state.session.session_id.clone(),
        game_id: updated_game.id.clone(),
        game_title: updated_game.title.clone(),
        platform_label: updated_game.platform_label.clone(),
        hero_path: updated_game.hero_path.clone(),
        box_art_path: updated_game.box_art_path.clone(),
        started_at: state.session.started_at,
        ended_at,
        duration_ms,
        total_play_time_ms: updated_game.play_time_ms,
        trophies_earned: state.earned_trophies,
        new_screenshots: state.new_screenshots,
        missed_alerts_count: state.session.missed_alerts_count,
        resume_music_timestamp_sec: state.music_ts,
    };

    let _ = db.record_session(&recap);

    // Restore Modo Gamer cleanly
    if modo_gamer.status().active {
        modo_gamer.restore();
    }

    // Restore main window & emit Tauri events
    if let Some(app) = app_handle {
        crate::restore_main_window(app);
        let _ = app.emit("standby-changed", Option::<ActiveGameSession>::None);
        let _ = app.emit("session-recap", &recap);
        crate::save_commands::after_session(app, &updated_game);
    }

    recap
}

fn is_game_running_with_pids(game: &GameRecord, pids: &[Pid]) -> bool {
    // Steam's own RunningAppID is the most reliable signal for Steam games.
    if game.provider == GameProviderId::Steam {
        if let Ok(appid) = game.provider_game_id.parse::<u32>() {
            if appid > 0 && steam::read_steam_running_appid() == appid {
                return true;
            }
        }
    }
    !pids.is_empty()
}

fn is_game_running_now(
    sys: &System,
    game: &GameRecord,
    spawned_pid: Option<u32>,
    xbox_pfn: Option<&str>,
) -> bool {
    let pids = matching_game_pids(sys, game, spawned_pid, xbox_pfn);
    is_game_running_with_pids(game, &pids)
}

fn is_generic_launcher_exe(lower_exe: &str) -> bool {
    matches!(
        lower_exe,
        "cmd.exe"
            | "powershell.exe"
            | "explorer.exe"
            | "riotclientservices.exe"
            | "battle.net.exe"
            | "update.exe"
            | "ping.exe"
    )
}

#[cfg(windows)]
fn get_process_package_family_name(pid: u32) -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS};
    use windows::Win32::Storage::Packaging::Appx::GetPackageFamilyName;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    unsafe {
        let Ok(hproc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return None;
        };
        let mut len = 0u32;
        let _ = GetPackageFamilyName(hproc, &mut len, PWSTR::null());
        if len == 0 || len > 512 {
            let _ = CloseHandle(hproc);
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        let err = GetPackageFamilyName(hproc, &mut len, PWSTR(buf.as_mut_ptr()));
        let _ = CloseHandle(hproc);
        if err != ERROR_SUCCESS {
            return None;
        }
        let s = String::from_utf16_lossy(&buf)
            .trim_end_matches('\0')
            .to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

#[cfg(not(windows))]
fn get_process_package_family_name(_pid: u32) -> Option<String> {
    None
}

/// Captures other apps save while a game runs: Windows (`Imagens\Screenshots`,
/// `Vídeos\Captures`), NVIDIA App (`NVSPCAPS` / `Vídeos\<Jogo>`), AMD Adrenalin
/// (`Radeon ReLive` / registro AMD DVR), Steam (`userdata\*\760\remote`)
/// and the launcher's own `Friendo Screenshots`.
fn screenshot_watch_dirs() -> Vec<(PathBuf, usize)> {
    let mut dirs_to_check: Vec<(PathBuf, usize)> = Vec::new();
    if let Some(pics) = dirs::picture_dir() {
        dirs_to_check.push((pics.join("Screenshots"), 1));
        dirs_to_check.push((pics.join("Friendo Screenshots"), 2));
        dirs_to_check.push((pics.join("Radeon ReLive"), 2));
    }
    if let Some(vids) = dirs::video_dir() {
        // Depth 2: Vídeos\Captures\x.mp4 and Vídeos\<Jogo>\clip.mp4 (NVIDIA App).
        dirs_to_check.push((vids.clone(), 2));
        // Depth 3: Vídeos\Radeon ReLive\<Jogo>\clip.mp4 (AMD Adrenalin).
        dirs_to_check.push((vids.join("Radeon ReLive"), 3));
    }
    if let Some(nv_dir) = crate::media::clip_watcher::nvidia_capture_dir() {
        dirs_to_check.push((nv_dir, 3));
    }
    if let Some(amd_dir) = crate::media::replay::amd_custom_capture_dir() {
        dirs_to_check.push((amd_dir, 3));
    }
    dirs_to_check.push((crate::app_data_dir().join("captures"), 1));
    for steam in crate::media::capture::steam_roots() {
        let userdata = steam.join("userdata");
        if let Ok(users) = std::fs::read_dir(&userdata) {
            for u in users.flatten() {
                let remote = u.path().join("760").join("remote");
                if remote.is_dir() {
                    // remote\<appid>\screenshots\x.jpg (the thumbnails folder is skipped below).
                    dirs_to_check.push((remote, 3));
                }
            }
        }
    }
    dirs_to_check
}

fn scan_screenshot_files() -> HashSet<PathBuf> {
    let mut set = HashSet::new();
    for (dir, depth) in screenshot_watch_dirs() {
        if !dir.is_dir() {
            continue;
        }
        for entry in walkdir::WalkDir::new(&dir).max_depth(depth).into_iter().flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            if p.parent().and_then(|d| d.file_name()).map(|n| n.eq_ignore_ascii_case("thumbnails")).unwrap_or(false) {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            if matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "avif" | "mp4" | "mkv" | "mov"
            ) {
                set.insert(p.to_path_buf());
            }
        }
    }
    set
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::win_util;

    fn ping_game() -> GameRecord {
        win_util::base_game_record(
            "manual:test_close".into(),
            GameProviderId::Manual,
            "test_close".into(),
            "pc_manual",
            "PC / Manual",
            "Test Close Game".into(),
        )
    }

    #[cfg(windows)]
    #[test]
    fn encerrar_jogo_closes_the_game_process() {
        let mut child = std::process::Command::new(r"C:\Windows\System32\ping.exe")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let found = close_game_processes(&ping_game(), Some(child.id()), None, Duration::from_millis(300));
        assert_eq!(found, 1);
        // Terminated well before ping's 60 s.
        let status = child.wait().unwrap();
        assert!(!status.success());
    }

    #[test]
    fn encerrar_jogo_never_closes_the_launcher_itself() {
        let own = std::process::id();
        let found = close_game_processes(&ping_game(), Some(own), None, Duration::from_millis(100));
        assert_eq!(found, 0);
    }

    #[tokio::test]
    async fn real_background_process_launch_tracks_playtime_and_creates_session_recap() {
        let tmp = std::env::temp_dir().join(format!("friendo_sess_test_{}", uuid::Uuid::new_v4()));
        let db = Arc::new(Database::open(&tmp).unwrap());
        let vault = Arc::new(SecretVault::new(tmp.clone()));
        let mgr = SessionManager::new();

        let mut game = win_util::base_game_record(
            "manual:test_ping".into(),
            GameProviderId::Manual,
            "test_ping".into(),
            "pc_manual",
            "PC / Manual",
            "Test Background Session".into(),
        );

        #[cfg(windows)]
        {
            game.executable_path = Some(r"C:\Windows\System32\ping.exe".into());
            game.launch_args = Some("-n 2 127.0.0.1".into());
        }
        #[cfg(not(windows))]
        {
            game.executable_path = Some("/bin/sleep".into());
            game.launch_args = Some("1".into());
        }

        db.save_game_exact(&game).unwrap();

        let active = mgr
            .launch_game(
                None,
                Arc::clone(&db),
                Arc::clone(&vault),
                game.clone(),
                ShellSettings::default(),
                Some(42.5),
            )
            .await
            .expect("launch_game should spawn real process");

        assert!(active.standby_active);
        assert_eq!(active.game_id, "manual:test_ping");
        mgr.record_missed_alert();

        let live = mgr.get_active_session().expect("session should be active");
        assert_eq!(live.missed_alerts_count, 1);

        // Wait up to 10s for real process exit + 3s grace period -> SessionRecap persisted.
        // The monitor takes the session first and writes the stats right after, so
        // wait for the saved recap too (under a loaded test run the gap is visible).
        let mut finished = false;
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if mgr.get_active_session().is_none() && !db.recent_sessions(1).unwrap().is_empty() {
                finished = true;
                break;
            }
        }
        assert!(finished, "monitor loop should finalize after process exits");

        let updated = db.get_game("manual:test_ping").unwrap().unwrap();
        assert_eq!(updated.play_count, 1);
        assert!(updated.play_time_ms > 500, "play_time_ms must be > 500ms");
        assert!(updated.last_played_at.is_some());

        let recaps = db.recent_sessions(5).unwrap();
        assert_eq!(recaps.len(), 1);
        assert_eq!(recaps[0].game_id, "manual:test_ping");
        assert_eq!(recaps[0].missed_alerts_count, 1);
        assert_eq!(recaps[0].resume_music_timestamp_sec, Some(42.5));
        assert!(recaps[0].duration_ms > 500);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn force_end_session_persists_recap_and_clears_active() {
        let tmp = std::env::temp_dir().join(format!("friendo_force_test_{}", uuid::Uuid::new_v4()));
        let db = Arc::new(Database::open(&tmp).unwrap());
        let vault = Arc::new(SecretVault::new(tmp.clone()));
        let mgr = SessionManager::new();

        let mut game = win_util::base_game_record(
            "manual:test_force".into(),
            GameProviderId::Manual,
            "test_force".into(),
            "pc_manual",
            "PC / Manual",
            "Force End Test".into(),
        );
        #[cfg(windows)]
        {
            game.executable_path = Some(r"C:\Windows\System32\ping.exe".into());
            game.launch_args = Some("-n 4 127.0.0.1".into());
        }
        #[cfg(not(windows))]
        {
            game.executable_path = Some("/bin/sleep".into());
            game.launch_args = Some("3".into());
        }
        db.save_game_exact(&game).unwrap();

        mgr.launch_game(
            None,
            Arc::clone(&db),
            Arc::clone(&vault),
            game,
            ShellSettings::default(),
            None,
        )
        .await
        .unwrap();

        tokio::time::sleep(Duration::from_millis(120)).await;
        let recap = mgr
            .force_end_session(&db)
            .expect("force_end_session should return recap");
        assert_eq!(recap.game_id, "manual:test_force");
        assert!(recap.duration_ms >= 100);
        assert!(mgr.get_active_session().is_none());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn emulators_close_at_once_and_pc_games_get_time() {
        assert_eq!(close_grace_for(&GameProviderId::Emulator), Duration::ZERO);
        assert_eq!(close_grace_for(&GameProviderId::Steam), CLOSE_GRACE);
    }

    #[test]
    fn the_game_is_pulled_front_only_from_the_launcher() {
        let own = 100;
        assert!(should_pull_game_front(11, own, 22, own), "launcher in front");
        assert!(should_pull_game_front(0, 0, 22, own), "nothing in front");
        assert!(!should_pull_game_front(33, 555, 22, own), "the user went to another app");
        assert!(!should_pull_game_front(22, 777, 22, own), "already in front");
        assert!(!should_pull_game_front(11, own, 0, own), "no game window yet");
    }

    #[tokio::test]
    async fn save_op_blocks_concurrent_game_launch_and_detects_emulator_exe() {
        let tmp = std::env::temp_dir().join(format!("friendo-save-lock-{}", uuid::Uuid::new_v4()));
        let db = Arc::new(Database::open(&tmp).unwrap());
        let vault = Arc::new(SecretVault::new(tmp.clone()));
        let mgr = SessionManager::new();
        let game = GameRecord {
            id: "manual:save-lock-test".into(),
            provider: GameProviderId::Manual,
            platform_id: "pc".into(),
            title: "Save Lock Test".into(),
            executable_path: Some(tmp.join("nonexistent-save-lock-game.exe").to_string_lossy().into_owned()),
            ..Default::default()
        };
        let guard = mgr.begin_save_op(&game, &db, "restaurar").unwrap();
        let err = mgr
            .launch_game(None, db.clone(), vault.clone(), game.clone(), ShellSettings::default(), None)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("err.session.saves_busy"), "{err}");
        drop(guard);

        // Emulator resolution picks the emulator executable name rather than the ROM filename.
        let emu_exe = tmp.join("pcsx2-qt.exe");
        std::fs::write(&emu_exe, b"MZ").unwrap();
        let emus = vec![EmulatorProfile {
            id: "pcsx2".into(),
            name: "PCSX2".into(),
            executable_path: emu_exe.to_string_lossy().into_owned(),
            installed: true,
            platforms: vec!["ps2".into()],
            args_template: String::new(),
            save_dir: None,
            state_dir: None,
            cores: vec![],
        }];
        let rom = GameRecord {
            id: "emu:ps2:nave".into(),
            provider: GameProviderId::Emulator,
            platform_id: "ps2".into(),
            emulator_id: Some("pcsx2".into()),
            executable_path: Some(r"D:\ROMs\Nave.iso".into()),
            ..Default::default()
        };
        assert_eq!(emulator_exe_name(&rom, &emus).as_deref(), Some("pcsx2-qt.exe"));

        drop(db);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn classify_session_exit_detects_eden_crashes_nsz_and_allows_normal_exits() {
        let missing_nsz = std::env::temp_dir().join(format!(
            "friendo_missing_{}/Tricky Towers.nsz",
            uuid::Uuid::new_v4()
        ));
        let missing_nsz_str = missing_nsz.to_string_lossy().into_owned();
        let eden_crash = classify_session_exit(
            &GameProviderId::Emulator,
            5_200,
            Some(0xC000_0005),
            true,
            Some(missing_nsz_str.as_str()),
            Some("Eden / Yuzu"),
            "emu:switch:tricky",
            "Tricky Towers",
            Some("eden"),
        )
        .expect("0xC0000005 in Eden after 5s must be classified as launch failure");
        assert_eq!(eden_crash.exit_code, Some(0xC000_0005));
        assert!(eden_crash.reason.contains("session.reason.crashed"), "{}", eden_crash.reason);
        assert!(eden_crash.reason.contains("C0000005"), "{}", eden_crash.reason);
        assert!(eden_crash.is_nsz);
        assert!(eden_crash.missing_rom);
        let hint = eden_crash.hint.as_deref().unwrap_or("");
        assert!(hint.contains("session.hint.nsz_compressed"), "{hint}");
        assert!(hint.contains("session.hint.check_emulator"), "{hint}");

        let normal_exit = classify_session_exit(
            &GameProviderId::Emulator,
            60_000,
            Some(0),
            true,
            None,
            Some("Eden / Yuzu"),
            "emu:switch:tricky",
            "Tricky Towers",
            Some("eden"),
        );
        assert!(normal_exit.is_none(), "clean exit code 0 must not fail");

        let early_err = classify_session_exit(
            &GameProviderId::Manual,
            2_000,
            Some(1),
            true,
            None,
            None,
            "manual:game",
            "Broken Game",
            None,
        )
        .expect("exit code 1 in 2s must be classified as launch failure");
        assert_eq!(early_err.exit_code, Some(1));
        assert!(early_err.reason.contains("session.reason.closed_early"), "{}", early_err.reason);
        assert!(early_err.reason.contains("session.exit.code"), "{}", early_err.reason);

        let late_nonzero = classify_session_exit(
            &GameProviderId::Manual,
            300_000,
            Some(1),
            true,
            None,
            None,
            "manual:long",
            "Long Game",
            None,
        );
        assert!(
            late_nonzero.is_none(),
            "long play session ending with code 1 should still be recorded"
        );
    }

    #[tokio::test]
    async fn failed_fast_process_does_not_record_session_or_playtime() {
        let tmp = std::env::temp_dir().join(format!("friendo_fail_sess_{}", uuid::Uuid::new_v4()));
        let db = Arc::new(Database::open(&tmp).unwrap());
        let vault = Arc::new(SecretVault::new(tmp.clone()));
        let mgr = SessionManager::new();

        let game = win_util::base_game_record(
            "manual:test_fail_fast".into(),
            GameProviderId::Manual,
            "test_fail_fast".into(),
            "pc_manual",
            "PC / Manual",
            "Broken Launch Test".into(),
        );
        db.save_game_exact(&game).unwrap();

        #[cfg(windows)]
        let child = {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            std::process::Command::new(r"C:\Windows\System32\cmd.exe")
                .args(["/C", "exit", "1"])
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap()
        };
        #[cfg(not(windows))]
        let child = std::process::Command::new("/bin/sh")
            .args(["-c", "exit 1"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();

        mgr.attach_launched_session(
            None,
            Arc::clone(&db),
            Arc::clone(&vault),
            game.clone(),
            ShellSettings::default(),
            None,
            false,
            providers::LaunchedProcess::from_child(child),
            HashSet::new(),
            0,
            HashSet::new(),
            None,
            None,
        );

        let mut cleared = false;
        for _ in 0..30 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if mgr.get_active_session().is_none() {
                cleared = true;
                break;
            }
        }
        assert!(cleared, "failed launch session must clear quickly without waiting 45s");

        let persisted = db.get_game(&game.id).unwrap().unwrap();
        assert_eq!(persisted.play_count, 0, "failed launch must not increment play_count");
        assert_eq!(persisted.play_time_ms, 0, "failed launch must not add play_time_ms");
        assert!(persisted.last_played_at.is_none());
        assert!(
            db.recent_sessions(5).unwrap().is_empty(),
            "failed launch must not create a session history entry"
        );

        drop(db);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
