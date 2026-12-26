use crate::models::{ModoGamerCandidate, ModoGamerPreview, ModoGamerStatus};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

/// Critical OS, graphics, audio, WebView2, launcher, voice, and store processes that Modo Gamer MUST NEVER touch.
const CRITICAL_BLOCKLIST: &[&str] = &[
    // Windows core & shell
    "system",
    "registry",
    "idle",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "winlogon.exe",
    "dwm.exe",
    "explorer.exe",
    "svchost.exe",
    "conhost.exe",
    "fontdrvhost.exe",
    "sihost.exe",
    "taskhostw.exe",
    "runtimebroker.exe",
    "ctfmon.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "textinputhost.exe",
    "securityhealthservice.exe",
    "msmpeng.exe",
    "msedgewebview2.exe",
    // Audio & GPU drivers
    "audiodg.exe",
    "audiosrv.exe",
    "rtkauduservice64.exe",
    "ravbg64.exe",
    "nvcontainer.exe",
    "nvdisplay.container.exe",
    "nvvsvc.exe",
    "nvtelemetrycontainer.exe",
    "radeonsoftware.exe",
    "amdrsserv.exe",
    "amddvr.exe",
    "igfxem.exe",
    "igfxcuiservice.exe",
    // Friendo Launcher & Friendo Voice
    "friendo-launcher.exe",
    "friendo_launcher.exe",
    "friendo voice.exe",
    "friendo voice beta.exe",
    "friendo-voice.exe",
    "friendo-stream.exe",
    "friendo-audio.exe",
    // Game stores & services
    "steam.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "gamingservices.exe",
    "gamingservicesnet.exe",
];

const PROTECTED_EXAMPLES: &[&str] = &[
    "explorer.exe",
    "dwm.exe",
    "audiodg.exe",
    "nvdisplay.container.exe",
    "radeonsoftware.exe",
    "friendo-launcher.exe",
    "Friendo Voice.exe",
    "steam.exe",
];

const DEFAULT_ALLOWLIST: &[&str] = &[
    "OneDrive.exe",
    "Teams.exe",
    "ms-teams.exe",
    "AdobeIPCBroker.exe",
    "CCXProcess.exe",
    "Creative Cloud.exe",
    "PhoneExperienceHost.exe",
    "Wallpaper32.exe",
    "Wallpaper64.exe",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedSuspension {
    pub pid: u32,
    pub name: String,
    pub ram_mb: u64,
}

fn normalize_exclusions(excluded: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in excluded {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        if seen.insert(lower) {
            out.push(trimmed.to_string());
        }
    }
    out
}

/// Builds a transparent Modo Gamer preview from a process snapshot `(process_name, ram_mb)` without
/// touching or querying any live OS process.
pub fn build_preview_from_snapshot(
    targets: &[String],
    excluded: &[String],
    wsl_shutdown_enabled: bool,
    snapshot: &[(String, u64)],
) -> ModoGamerPreview {
    let excluded_set: HashSet<String> = excluded
        .iter()
        .map(|p| p.trim().to_lowercase())
        .filter(|p| !p.is_empty())
        .collect();

    let mut running_stats: HashMap<String, (u32, u64)> = HashMap::new();
    for (name, ram_mb) in snapshot {
        let lower = name.trim().to_lowercase();
        if lower.is_empty() {
            continue;
        }
        let entry = running_stats.entry(lower).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(1);
        entry.1 = entry.1.saturating_add(*ram_mb);
    }

    let mut seen_targets = HashSet::new();
    let mut candidates = Vec::new();

    for target in targets {
        let trimmed = target.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        if !seen_targets.insert(lower.clone()) {
            continue;
        }
        let protected = !ModoGamerManager::is_safe_target(trimmed);
        let (instance_count, ram_mb) = running_stats.get(&lower).copied().unwrap_or((0, 0));
        let running = instance_count > 0;
        let selected = !protected && !excluded_set.contains(&lower);
        candidates.push(ModoGamerCandidate {
            name: trimmed.to_string(),
            running,
            instance_count,
            ram_mb,
            selected,
            protected,
        });
    }

    candidates.sort_by(|a, b| {
        b.running
            .cmp(&a.running)
            .then_with(|| b.ram_mb.cmp(&a.ram_mb))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    let running_selected_count = candidates
        .iter()
        .filter(|c| c.running && c.selected && !c.protected)
        .count();
    let estimated_ram_mb = candidates
        .iter()
        .filter(|c| c.running && c.selected && !c.protected)
        .fold(0u64, |acc, c| acc.saturating_add(c.ram_mb));

    ModoGamerPreview {
        candidates,
        running_selected_count,
        estimated_ram_mb,
        protected_examples: PROTECTED_EXAMPLES.iter().map(|s| (*s).to_string()).collect(),
        wsl_shutdown_enabled,
    }
}

/// Pure, side-effect-free activation planner: computes which running entries from
/// `running_snapshot` (`(pid, name, ram_mb)`) are eligible for reversible thread suspension,
/// strictly enforcing `CRITICAL_BLOCKLIST`, the allowlist, user exclusions, and any explicit
/// selection override.
pub fn plan_activation(
    targets: &[String],
    excluded: &[String],
    selected_override: Option<&[String]>,
    running_snapshot: &[(u32, String, u64)],
) -> Vec<PlannedSuspension> {
    let allowlist: HashSet<String> = targets
        .iter()
        .filter(|p| ModoGamerManager::is_safe_target(p))
        .map(|p| p.trim().to_lowercase())
        .collect();

    let effective_allowed: HashSet<String> = match selected_override {
        Some(selected) => selected
            .iter()
            .filter(|p| ModoGamerManager::is_safe_target(p))
            .map(|p| p.trim().to_lowercase())
            .filter(|lower| allowlist.contains(lower))
            .collect(),
        None => {
            let excluded_set: HashSet<String> = excluded
                .iter()
                .map(|p| p.trim().to_lowercase())
                .filter(|p| !p.is_empty())
                .collect();
            allowlist
                .into_iter()
                .filter(|lower| !excluded_set.contains(lower))
                .collect()
        }
    };

    if effective_allowed.is_empty() {
        return Vec::new();
    }

    let mut planned = Vec::new();
    for (pid, name, ram_mb) in running_snapshot {
        let lower = name.trim().to_lowercase();
        if effective_allowed.contains(&lower) && ModoGamerManager::is_safe_target(name) {
            planned.push(PlannedSuspension {
                pid: *pid,
                name: name.clone(),
                ram_mb: *ram_mb,
            });
        }
    }
    planned
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
struct SuspendedRecord {
    #[allow(dead_code)]
    pid: u32,
    name: String,
    tids: Vec<u32>,
    ram_mb: u64,
}

#[derive(Debug)]
struct ModoGamerInner {
    enabled: bool,
    active: bool,
    wsl_shutdown_enabled: bool,
    target_processes: Vec<String>,
    excluded_processes: Vec<String>,
    suspended: Vec<SuspendedRecord>,
    freed_ram_mb: u64,
}

/// Safe, reversible Modo Gamer booster: suspends only explicitly allowlisted non-critical background
/// processes (never force-killing anything) and optionally runs `wsl --shutdown`, restoring every
/// suspended thread cleanly when gameplay ends.
pub struct ModoGamerManager {
    inner: Mutex<ModoGamerInner>,
}

impl Default for ModoGamerManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ModoGamerManager {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(ModoGamerInner {
                enabled: false,
                active: false,
                wsl_shutdown_enabled: false,
                target_processes: DEFAULT_ALLOWLIST.iter().map(|s| s.to_string()).collect(),
                excluded_processes: Vec::new(),
                suspended: Vec::new(),
                freed_ram_mb: 0,
            }),
        }
    }

    pub fn is_safe_target(process_name: &str) -> bool {
        let lower = process_name.trim().to_lowercase();
        !lower.is_empty() && !CRITICAL_BLOCKLIST.contains(&lower.as_str())
    }

    pub fn status(&self) -> ModoGamerStatus {
        let st = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Self::build_status(&st)
    }

    pub fn configure(
        &self,
        enabled: bool,
        wsl_shutdown_enabled: bool,
        target_processes: Option<Vec<String>>,
    ) -> ModoGamerStatus {
        let mut st = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        st.enabled = enabled;
        st.wsl_shutdown_enabled = wsl_shutdown_enabled;
        if let Some(list) = target_processes {
            st.target_processes = list
                .into_iter()
                .filter(|p| Self::is_safe_target(p))
                .collect();
        }
        Self::build_status(&st)
    }

    pub fn set_excluded(&self, excluded: Vec<String>) -> ModoGamerStatus {
        let mut st = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        st.excluded_processes = normalize_exclusions(excluded);
        Self::build_status(&st)
    }

    pub fn configure_with_exclusions(
        &self,
        enabled: bool,
        wsl_shutdown_enabled: bool,
        excluded: Vec<String>,
    ) -> ModoGamerStatus {
        let mut st = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        st.enabled = enabled;
        st.wsl_shutdown_enabled = wsl_shutdown_enabled;
        st.excluded_processes = normalize_exclusions(excluded);
        Self::build_status(&st)
    }

    /// Reads currently running processes without touching any of them and returns a transparent
    /// preview of manageable background apps, RAM estimate, and current selection.
    pub fn preview(&self) -> ModoGamerPreview {
        let (targets, excluded, wsl_shutdown_enabled) = {
            let st = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (
                st.target_processes.clone(),
                st.excluded_processes.clone(),
                st.wsl_shutdown_enabled,
            )
        };

        let self_pid = std::process::id();
        let mut sys = System::new();
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_memory(),
        );

        let snapshot: Vec<(String, u64)> = sys
            .processes()
            .iter()
            .filter(|(pid, _)| pid.as_u32() != self_pid)
            .map(|(_, proc_info)| {
                (
                    proc_info.name().to_string_lossy().into_owned(),
                    proc_info.memory() / (1024 * 1024),
                )
            })
            .collect();

        build_preview_from_snapshot(&targets, &excluded, wsl_shutdown_enabled, &snapshot)
    }

    /// Activates Modo Gamer: suspends allowlisted background processes (respecting user exclusions)
    /// and optionally shuts down idle WSL2 VMs to reclaim RAM.
    pub fn activate(&self) -> ModoGamerStatus {
        self.activate_internal(None)
    }

    /// Activates Modo Gamer for an explicit user-confirmed process selection, always enforcing
    /// `CRITICAL_BLOCKLIST` and `target_processes` so essential processes can never be touched.
    pub fn activate_selected(&self, selected_processes: &[String]) -> ModoGamerStatus {
        self.activate_internal(Some(selected_processes))
    }

    fn activate_internal(&self, selected_override: Option<&[String]>) -> ModoGamerStatus {
        let mut st = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if st.active {
            return Self::build_status(&st);
        }

        let has_eligible_targets = match selected_override {
            Some(selected) => selected.iter().any(|p| {
                let lower = p.trim().to_lowercase();
                Self::is_safe_target(p)
                    && st
                        .target_processes
                        .iter()
                        .any(|t| Self::is_safe_target(t) && t.trim().to_lowercase() == lower)
            }),
            None => {
                let excluded_set: HashSet<String> = st
                    .excluded_processes
                    .iter()
                    .map(|p| p.trim().to_lowercase())
                    .collect();
                st.target_processes.iter().any(|t| {
                    let lower = t.trim().to_lowercase();
                    Self::is_safe_target(t) && !excluded_set.contains(&lower)
                })
            }
        };

        let mut suspended = Vec::new();
        let mut freed_mb = 0u64;

        if has_eligible_targets {
            let self_pid = std::process::id();
            let mut sys = System::new();
            sys.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing().with_memory(),
            );

            let running_snapshot: Vec<(u32, String, u64)> = sys
                .processes()
                .iter()
                .filter_map(|(pid, proc_info)| {
                    let pid_u32 = pid.as_u32();
                    if pid_u32 == self_pid {
                        return None;
                    }
                    Some((
                        pid_u32,
                        proc_info.name().to_string_lossy().into_owned(),
                        proc_info.memory() / (1024 * 1024),
                    ))
                })
                .collect();

            let plan = plan_activation(
                &st.target_processes,
                &st.excluded_processes,
                selected_override,
                &running_snapshot,
            );

            for item in plan {
                let tids = suspend_process_threads(item.pid);
                if !tids.is_empty() {
                    freed_mb = freed_mb.saturating_add(item.ram_mb);
                    suspended.push(SuspendedRecord {
                        pid: item.pid,
                        name: item.name,
                        tids,
                        ram_mb: item.ram_mb,
                    });
                }
            }
        }

        if st.wsl_shutdown_enabled {
            run_wsl_shutdown_nonblocking();
        }

        st.enabled = true;
        st.active = true;
        st.suspended = suspended;
        st.freed_ram_mb = freed_mb;
        Self::build_status(&st)
    }

    /// Restores every thread suspended during `activate()`.
    pub fn restore(&self) -> ModoGamerStatus {
        let mut st = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let entries = std::mem::take(&mut st.suspended);
        for rec in entries {
            resume_threads(&rec.tids);
        }
        st.active = false;
        st.freed_ram_mb = 0;
        Self::build_status(&st)
    }

    fn build_status(st: &ModoGamerInner) -> ModoGamerStatus {
        let mut names: Vec<String> = Vec::new();
        for s in &st.suspended {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&s.name)) {
                names.push(s.name.clone());
            }
        }
        ModoGamerStatus {
            enabled: st.enabled,
            active: st.active,
            suspended_processes: names,
            freed_ram_mb: st.freed_ram_mb,
            wsl_shutdown_enabled: st.wsl_shutdown_enabled,
            target_processes: st.target_processes.clone(),
            excluded_processes: st.excluded_processes.clone(),
        }
    }
}

#[cfg(windows)]
fn suspend_process_threads(target_pid: u32) -> Vec<u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    use windows::Win32::System::Threading::{OpenThread, SuspendThread, THREAD_SUSPEND_RESUME};

    let mut suspended_tids = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else {
            return suspended_tids;
        };
        let mut te = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        if Thread32First(snap, &mut te).is_ok() {
            loop {
                if te.th32OwnerProcessID == target_pid {
                    if let Ok(hthr) = OpenThread(THREAD_SUSPEND_RESUME, false, te.th32ThreadID) {
                        let prev = SuspendThread(hthr);
                        let _ = CloseHandle(hthr);
                        if prev != u32::MAX {
                            suspended_tids.push(te.th32ThreadID);
                        }
                    }
                }
                if Thread32Next(snap, &mut te).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    suspended_tids
}

#[cfg(not(windows))]
fn suspend_process_threads(_target_pid: u32) -> Vec<u32> {
    Vec::new()
}

#[cfg(windows)]
fn resume_threads(tids: &[u32]) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};

    unsafe {
        for &tid in tids {
            if let Ok(hthr) = OpenThread(THREAD_SUSPEND_RESUME, false, tid) {
                let _ = ResumeThread(hthr);
                let _ = CloseHandle(hthr);
            }
        }
    }
}

#[cfg(not(windows))]
fn resume_threads(_tids: &[u32]) {}

#[cfg(windows)]
fn run_wsl_shutdown_nonblocking() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("wsl.exe")
        .arg("--shutdown")
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

#[cfg(not(windows))]
fn run_wsl_shutdown_nonblocking() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocklist_protects_critical_os_drivers_friendo_and_stores() {
        for protected in [
            "explorer.exe",
            "dwm.exe",
            "audiodg.exe",
            "audiosrv.exe",
            "Steam.exe",
            "EpicGamesLauncher.exe",
            "friendo-launcher.exe",
            "Friendo Voice.exe",
            "Friendo Voice Beta.exe",
            "friendo-voice.exe",
            "friendo-stream.exe",
            "friendo-audio.exe",
            "NVDisplay.Container.exe",
            "nvvsvc.exe",
            "RadeonSoftware.exe",
            "AMDRSServ.exe",
            "igfxEM.exe",
            "RtkAudUService64.exe",
            "msedgewebview2.exe",
            "SecurityHealthService.exe",
            "MsMpEng.exe",
            "StartMenuExperienceHost.exe",
        ] {
            assert!(!ModoGamerManager::is_safe_target(protected), "{protected} must be protected");
        }
        assert!(ModoGamerManager::is_safe_target("OneDrive.exe"));
        assert!(ModoGamerManager::is_safe_target("Teams.exe"));

        let mgr = ModoGamerManager::new();
        let st = mgr.configure(
            true,
            false,
            Some(vec![
                "explorer.exe".into(),
                "Friendo Voice.exe".into(),
                "NVDisplay.Container.exe".into(),
                "OneDrive.exe".into(),
            ]),
        );
        assert_eq!(st.target_processes, vec!["OneDrive.exe".to_string()]);
    }

    #[test]
    fn preview_lists_running_processes_estimates_ram_and_respects_exclusions() {
        let targets = [
            "OneDrive.exe".to_string(),
            "Teams.exe".to_string(),
            "Wallpaper64.exe".to_string(),
        ];
        let excluded = ["teams.exe".to_string()];
        let snapshot = [
            ("OneDrive.exe".to_string(), 180),
            ("Teams.exe".to_string(), 220),
            ("Teams.exe".to_string(), 140),
            ("explorer.exe".to_string(), 120),
            ("Friendo Voice.exe".to_string(), 260),
        ];

        let preview = build_preview_from_snapshot(&targets, &excluded, true, &snapshot);
        assert!(preview.wsl_shutdown_enabled);
        assert_eq!(preview.running_selected_count, 1);
        assert_eq!(preview.estimated_ram_mb, 180);
        assert!(preview
            .protected_examples
            .iter()
            .any(|p| p.eq_ignore_ascii_case("Friendo Voice.exe")));

        let teams = preview.candidates.iter().find(|c| c.name == "Teams.exe").unwrap();
        assert!(teams.running);
        assert_eq!(teams.instance_count, 2);
        assert_eq!(teams.ram_mb, 360);
        assert!(!teams.selected, "excluded process must be unchecked");
        assert!(!teams.protected);

        let onedrive = preview.candidates.iter().find(|c| c.name == "OneDrive.exe").unwrap();
        assert!(onedrive.running);
        assert_eq!(onedrive.instance_count, 1);
        assert_eq!(onedrive.ram_mb, 180);
        assert!(onedrive.selected);

        let wallpaper = preview.candidates.iter().find(|c| c.name == "Wallpaper64.exe").unwrap();
        assert!(!wallpaper.running);
        assert_eq!(wallpaper.instance_count, 0);
        assert_eq!(wallpaper.ram_mb, 0);
        assert!(wallpaper.selected);
    }

    #[test]
    fn plan_activation_enforces_exclusions_selection_and_blocklist() {
        let targets = [
            "OneDrive.exe".to_string(),
            "Teams.exe".to_string(),
            "Wallpaper64.exe".to_string(),
        ];
        let excluded = ["OneDrive.exe".to_string()];
        let snapshot = [
            (100, "explorer.exe".to_string(), 110),
            (101, "Friendo Voice.exe".to_string(), 240),
            (102, "NVDisplay.Container.exe".to_string(), 90),
            (201, "OneDrive.exe".to_string(), 175),
            (202, "Teams.exe".to_string(), 310),
            (203, "chrome.exe".to_string(), 600),
        ];

        // Default activation honors user exclusions and ignores non-allowlisted / critical processes.
        let default_plan = plan_activation(&targets, &excluded, None, &snapshot);
        assert_eq!(
            default_plan,
            vec![PlannedSuspension {
                pid: 202,
                name: "Teams.exe".into(),
                ram_mb: 310,
            }]
        );

        // Explicit selection silently drops blocklisted and non-allowlisted entries.
        let selected = [
            "explorer.exe".to_string(),
            "Friendo Voice.exe".to_string(),
            "NVDisplay.Container.exe".to_string(),
            "chrome.exe".to_string(),
            "OneDrive.exe".to_string(),
        ];
        let custom_plan = plan_activation(&targets, &excluded, Some(&selected), &snapshot);
        assert_eq!(
            custom_plan,
            vec![PlannedSuspension {
                pid: 201,
                name: "OneDrive.exe".into(),
                ram_mb: 175,
            }]
        );
    }

    #[test]
    fn activate_selected_rejects_blocklist_without_touching_real_processes_and_restore_resets_state() {
        let mgr = ModoGamerManager::new();
        let configured = mgr.configure_with_exclusions(true, false, vec!["OneDrive.exe".into()]);
        assert_eq!(configured.excluded_processes, vec!["OneDrive.exe".to_string()]);

        // Passing only blocklisted or unknown processes never suspends anything.
        let st = mgr.activate_selected(&[
            "explorer.exe".into(),
            "dwm.exe".into(),
            "Friendo Voice.exe".into(),
            "NVDisplay.Container.exe".into(),
            "unlisted-app.exe".into(),
        ]);
        assert!(st.active);
        assert!(st.suspended_processes.is_empty());
        assert_eq!(st.freed_ram_mb, 0);

        // Simulate recorded state with empty tids (zero real OS thread operations) and verify restore clears all fields.
        {
            let mut inner = mgr.inner.lock().unwrap();
            inner.active = true;
            inner.freed_ram_mb = 420;
            inner.suspended.push(SuspendedRecord {
                pid: 999_999,
                name: "OneDrive.exe".into(),
                tids: Vec::new(),
                ram_mb: 420,
            });
        }
        assert_eq!(mgr.status().suspended_processes, vec!["OneDrive.exe".to_string()]);
        assert_eq!(mgr.status().freed_ram_mb, 420);

        let restored = mgr.restore();
        assert!(!restored.active);
        assert_eq!(restored.freed_ram_mb, 0);
        assert!(restored.suspended_processes.is_empty());
        assert_eq!(restored.excluded_processes, vec!["OneDrive.exe".to_string()]);
    }
}
