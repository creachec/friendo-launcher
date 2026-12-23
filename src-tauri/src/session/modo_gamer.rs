use crate::models::ModoGamerStatus;
use std::collections::HashSet;
use std::sync::Mutex;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

/// Critical OS, graphics, audio, launcher, and store processes that Modo Gamer MUST NEVER touch.
const CRITICAL_BLOCKLIST: &[&str] = &[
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
    "audiodg.exe",
    "conhost.exe",
    "fontdrvhost.exe",
    "sihost.exe",
    "taskhostw.exe",
    "runtimebroker.exe",
    "friendo-launcher.exe",
    "friendo_launcher.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "gamingservices.exe",
    "gamingservicesnet.exe",
    "nvcontainer.exe",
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

    /// Activates Modo Gamer: suspends allowlisted background processes (reversible!) and optionally
    /// shuts down idle WSL2 VMs to reclaim RAM.
    pub fn activate(&self) -> ModoGamerStatus {
        let mut st = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if st.active {
            return Self::build_status(&st);
        }

        let allowed: HashSet<String> = st
            .target_processes
            .iter()
            .filter(|p| Self::is_safe_target(p))
            .map(|p| p.trim().to_lowercase())
            .collect();

        let self_pid = std::process::id();
        let mut sys = System::new();
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_memory(),
        );

        let mut suspended = Vec::new();
        let mut freed_mb = 0u64;

        for (pid, proc_info) in sys.processes() {
            let pid_u32 = pid.as_u32();
            if pid_u32 == self_pid {
                continue;
            }
            let pname = proc_info.name().to_string_lossy().into_owned();
            let lower = pname.to_lowercase();
            if !allowed.contains(&lower) || !Self::is_safe_target(&pname) {
                continue;
            }

            let tids = suspend_process_threads(pid_u32);
            if !tids.is_empty() {
                let ram_mb = proc_info.memory() / (1024 * 1024);
                freed_mb = freed_mb.saturating_add(ram_mb);
                suspended.push(SuspendedRecord {
                    pid: pid_u32,
                    name: pname,
                    tids,
                    ram_mb,
                });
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
    fn blocklist_protects_critical_windows_processes() {
        assert!(!ModoGamerManager::is_safe_target("explorer.exe"));
        assert!(!ModoGamerManager::is_safe_target("dwm.exe"));
        assert!(!ModoGamerManager::is_safe_target("audiodg.exe"));
        assert!(!ModoGamerManager::is_safe_target("Steam.exe"));
        assert!(!ModoGamerManager::is_safe_target("friendo-launcher.exe"));
        assert!(ModoGamerManager::is_safe_target("OneDrive.exe"));

        let mgr = ModoGamerManager::new();
        let st = mgr.configure(
            true,
            false,
            Some(vec!["explorer.exe".into(), "OneDrive.exe".into()]),
        );
        assert_eq!(st.target_processes, vec!["OneDrive.exe".to_string()]);
    }
}
