//! Universal video capture & Instant Replay provider layer.
//!
//! Priority order on Windows:
//! 1. **NVIDIA App** (`127.0.0.1:13508/mcp` or overlay process) — save, toggle, record.
//! 2. **AMD Software: Adrenalin Edition (ReLive)** (`RadeonSoftware.exe`, `AMDRSServ.exe`,
//!    `amddvr.exe`, `amdow.exe`) — save (`Ctrl+Shift+S` or custom `HKCU\Software\AMD\DVR`),
//!    record (`Ctrl+Shift+R` or custom registry hotkey).
//! 3. **Windows Xbox Game Bar / GameDVR** (universal fallback for AMD/Intel/integrated GPUs) —
//!    save (`Win+Alt+G`), record (`Win+Alt+R`).
//! 4. **None** — returns neutral guidance for opening AMD Adrenalin, NVIDIA App, or enabling
//!    Windows Game Bar captures.

use super::nvidia::{self, NvidiaStatus, ReplayAction};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

const NOTIF_CACHE_TTL: Duration = Duration::from_secs(10);

/// AMD Software: Adrenalin Edition processes that own Radeon ReLive hotkeys.
const AMD_OVERLAY_EXES: &[&str] = &[
    "radeonsoftware.exe",
    "amdrsserv.exe",
    "amddvr.exe",
    "amdow.exe",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReplayProvider {
    Nvidia,
    Amd,
    GameBar,
    #[default]
    None,
}

impl ReplayProvider {
    pub fn label(self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA App",
            Self::Amd => "AMD Adrenalin",
            Self::GameBar => "Xbox Game Bar",
            Self::None => "Nenhum gravador",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA",
            Self::Amd => "AMD",
            Self::GameBar => "Game Bar",
            Self::None => "",
        }
    }
}

/// Origin folder watched by `clip_watcher`, used to check that specific provider's
/// native notification preference without suppressing unrelated providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CaptureSource {
    Nvidia,
    Amd,
    GameBar,
}

/// A Windows global keyboard shortcut combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyCombo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u16,
}

impl KeyCombo {
    pub const AMD_DEFAULT_SAVE: Self = Self {
        ctrl: true,
        alt: false,
        shift: true,
        win: false,
        vk: 0x53, // 'S'
    };
    pub const AMD_DEFAULT_RECORD: Self = Self {
        ctrl: true,
        alt: false,
        shift: true,
        win: false,
        vk: 0x52, // 'R'
    };
    pub const GAMEBAR_SAVE: Self = Self {
        ctrl: false,
        alt: true,
        shift: false,
        win: true,
        vk: 0x47, // 'G'
    };
    pub const GAMEBAR_RECORD: Self = Self {
        ctrl: false,
        alt: true,
        shift: false,
        win: true,
        vk: 0x52, // 'R'
    };

    pub fn send(self) -> anyhow::Result<()> {
        nvidia::send_combo(self.ctrl, self.alt, self.shift, self.win, self.vk)
    }

    pub fn format_display(self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.win {
            parts.push("Win".into());
        }
        if self.ctrl {
            parts.push("Ctrl".into());
        }
        if self.alt {
            parts.push("Alt".into());
        }
        if self.shift {
            parts.push("Shift".into());
        }
        parts.push(vk_display_name(self.vk));
        parts.join("+")
    }
}

fn vk_display_name(vk: u16) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDn".into(),
        0x2C => "PrtSc".into(),
        0x13 => "Pause".into(),
        0x20 => "Space".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x08 => "Backspace".into(),
        other => format!("0x{other:02X}"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmdHotkeySetting {
    Bound(KeyCombo),
    Disabled,
    Unrecognized,
}

/// Parses hotkey strings stored by AMD Adrenalin under `HKCU\Software\AMD\DVR`
/// (e.g. `"Ctrl+Shift,S"`, `"Ctrl+Shift+R"`, `"VK_F9"`, `"Ctrl+Alt+VK_F10"`, `"none"`).
pub fn parse_amd_hotkey(raw: &str) -> AmdHotkeySetting {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed.eq_ignore_ascii_case("disabled")
        || trimmed.eq_ignore_ascii_case("unbound")
    {
        return AmdHotkeySetting::Disabled;
    }

    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut win = false;
    let mut vk: Option<u16> = None;

    for token in trimmed.split(['+', ',', ' ']).map(str::trim).filter(|t| !t.is_empty()) {
        let up = token.to_ascii_uppercase();
        let stripped = up.strip_prefix("VK_").unwrap_or(&up);
        match stripped {
            "CTRL" | "CONTROL" | "LCONTROL" | "RCONTROL" | "LCTRL" | "RCTRL" => ctrl = true,
            "ALT" | "MENU" | "LMENU" | "RMENU" | "LALT" | "RALT" => alt = true,
            "SHIFT" | "LSHIFT" | "RSHIFT" => shift = true,
            "WIN" | "LWIN" | "RWIN" | "META" | "SUPER" => win = true,
            key => {
                let Some(code) = parse_vk_token(key) else {
                    return AmdHotkeySetting::Unrecognized;
                };
                if vk.is_some() {
                    return AmdHotkeySetting::Unrecognized;
                }
                vk = Some(code);
            }
        }
    }

    match vk {
        Some(code) => AmdHotkeySetting::Bound(KeyCombo {
            ctrl,
            alt,
            shift,
            win,
            vk: code,
        }),
        None => AmdHotkeySetting::Unrecognized,
    }
}

fn parse_vk_token(key: &str) -> Option<u16> {
    if key.len() == 1 {
        let b = key.as_bytes()[0];
        if b.is_ascii_uppercase() || b.is_ascii_digit() {
            return Some(b as u16);
        }
    }
    if let Some(rest) = key.strip_prefix('F') {
        if let Ok(n) = rest.parse::<u16>() {
            if (1..=24).contains(&n) {
                return Some(0x6F + n);
            }
        }
    }
    if let Some(rest) = key.strip_prefix("NUMPAD") {
        if let Ok(n) = rest.parse::<u16>() {
            if n <= 9 {
                return Some(0x60 + n);
            }
        }
    }
    if let Some(hex) = key.strip_prefix("0X") {
        if let Ok(n) = u16::from_str_radix(hex, 16) {
            if (1..=0xFE).contains(&n) {
                return Some(n);
            }
        }
    }
    match key {
        "INSERT" | "INS" => Some(0x2D),
        "DELETE" | "DEL" => Some(0x2E),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PRIOR" | "PGUP" | "PAGEUP" => Some(0x21),
        "NEXT" | "PGDN" | "PAGEDOWN" => Some(0x22),
        "SNAPSHOT" | "PRINTSCREEN" | "PRTSC" => Some(0x2C),
        "PAUSE" => Some(0x13),
        "SPACE" => Some(0x20),
        "TAB" => Some(0x09),
        "RETURN" | "ENTER" => Some(0x0D),
        "BACK" | "BACKSPACE" => Some(0x08),
        _ => None,
    }
}

#[derive(Debug, Clone, Default)]
pub struct AmdDvrConfig {
    pub save_dir: Option<PathBuf>,
    pub save_hotkey: Option<AmdHotkeySetting>,
    pub record_hotkey: Option<AmdHotkeySetting>,
    pub instant_replay_on: Option<bool>,
    pub notifications_enabled: Option<bool>,
}

impl AmdDvrConfig {
    pub fn resolved_save_hotkey(&self) -> Result<KeyCombo, &'static str> {
        match self.save_hotkey {
            Some(AmdHotkeySetting::Bound(c)) => Ok(c),
            Some(AmdHotkeySetting::Disabled) => Err(
                "O atalho de repetição instantânea está desativado no AMD Adrenalin. Configure em Alt+R › Teclas de atalho.",
            ),
            Some(AmdHotkeySetting::Unrecognized) | None => Ok(KeyCombo::AMD_DEFAULT_SAVE),
        }
    }

    pub fn resolved_record_hotkey(&self) -> Result<KeyCombo, &'static str> {
        match self.record_hotkey {
            Some(AmdHotkeySetting::Bound(c)) => Ok(c),
            Some(AmdHotkeySetting::Disabled) => Err(
                "O atalho de gravação está desativado no AMD Adrenalin. Configure em Alt+R › Teclas de atalho.",
            ),
            Some(AmdHotkeySetting::Unrecognized) | None => Ok(KeyCombo::AMD_DEFAULT_RECORD),
        }
    }
}

#[derive(Debug, Clone)]
pub struct GameBarConfig {
    pub enabled: bool,
    pub instant_replay_on: bool,
    pub notifications_enabled: bool,
}

impl Default for GameBarConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            instant_replay_on: false,
            notifications_enabled: true,
        }
    }
}

/// Unified replay/recording status returned to the HUD (`nvidia_replay_available`).
/// Preserves every legacy field of `NvidiaStatus` for backwards compatibility.
#[derive(Debug, Clone, Default, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReplayStatus {
    pub provider: ReplayProvider,
    pub provider_label: String,
    /// True when the selected provider is ready to accept save/record actions.
    pub running: bool,
    /// True when NVIDIA App's local MCP server answered.
    pub mcp: bool,
    pub instant_replay_on: Option<bool>,
    pub recording: Option<bool>,
    pub notifications_enabled: Option<bool>,
    pub supports_toggle: bool,
    pub supports_record: bool,
    pub save_shortcut: Option<String>,
    pub record_shortcut: Option<String>,
}

/// Pure provider selection (deterministic priority: NVIDIA → AMD Adrenalin → Xbox Game Bar → None).
pub fn select_provider(
    nv: &NvidiaStatus,
    amd_running: bool,
    amd: &AmdDvrConfig,
    gb: &GameBarConfig,
) -> ReplayStatus {
    if nv.running || nv.mcp {
        return ReplayStatus {
            provider: ReplayProvider::Nvidia,
            provider_label: ReplayProvider::Nvidia.label().into(),
            running: true,
            mcp: nv.mcp,
            instant_replay_on: nv.instant_replay_on,
            recording: nv.recording,
            notifications_enabled: nv.notifications_enabled,
            supports_toggle: true,
            supports_record: true,
            save_shortcut: Some("Alt+F10".into()),
            record_shortcut: Some("Alt+F9".into()),
        };
    }

    if amd_running {
        return ReplayStatus {
            provider: ReplayProvider::Amd,
            provider_label: ReplayProvider::Amd.label().into(),
            running: true,
            mcp: false,
            instant_replay_on: amd.instant_replay_on,
            recording: None,
            notifications_enabled: amd.notifications_enabled,
            supports_toggle: false,
            supports_record: true,
            save_shortcut: amd.resolved_save_hotkey().ok().map(KeyCombo::format_display),
            record_shortcut: amd.resolved_record_hotkey().ok().map(KeyCombo::format_display),
        };
    }

    if gb.enabled {
        return ReplayStatus {
            provider: ReplayProvider::GameBar,
            provider_label: ReplayProvider::GameBar.label().into(),
            running: true,
            mcp: false,
            instant_replay_on: Some(gb.instant_replay_on),
            recording: None,
            notifications_enabled: Some(gb.notifications_enabled),
            supports_toggle: false,
            supports_record: true,
            save_shortcut: Some(KeyCombo::GAMEBAR_SAVE.format_display()),
            record_shortcut: Some(KeyCombo::GAMEBAR_RECORD.format_display()),
        };
    }

    ReplayStatus {
        provider: ReplayProvider::None,
        provider_label: ReplayProvider::None.label().into(),
        running: false,
        mcp: false,
        instant_replay_on: None,
        recording: None,
        notifications_enabled: None,
        supports_toggle: false,
        supports_record: false,
        save_shortcut: None,
        record_shortcut: None,
    }
}

/// Whether Friendo Launcher should emit its own success toast for a capture originated
/// by `provider`. Whenever the provider's own overlay/system notification is enabled (or
/// unknown/default-on), Friendo stays silent on success so two toasts never overlap.
pub fn should_friendo_notify(
    provider: ReplayProvider,
    running: bool,
    notifications_enabled: Option<bool>,
) -> bool {
    match provider {
        ReplayProvider::Nvidia => {
            nvidia::should_friendo_notify_nvidia_capture(running, notifications_enabled)
        }
        ReplayProvider::Amd | ReplayProvider::GameBar => {
            !running || notifications_enabled == Some(false)
        }
        ReplayProvider::None => true,
    }
}

/// Is AMD Software: Adrenalin Edition (ReLive) running?
pub fn amd_adrenalin_running() -> bool {
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    sys.processes().values().any(|p| {
        let name = p.name().to_string_lossy().to_lowercase();
        AMD_OVERLAY_EXES.contains(&name.as_str())
    })
}

/// Custom AMD ReLive save directory from `HKCU\Software\AMD\DVR`, if configured.
pub fn amd_custom_capture_dir() -> Option<PathBuf> {
    read_amd_dvr_config().save_dir
}

/// Inspects the active video capture / Instant Replay provider on this PC.
pub async fn status() -> ReplayStatus {
    let nv = nvidia::status().await;
    if nv.running || nv.mcp {
        return select_provider(&nv, false, &AmdDvrConfig::default(), &GameBarConfig::default());
    }
    let (amd_running, amd_cfg, gb_cfg) = tokio::task::spawn_blocking(|| {
        let amd_running = amd_adrenalin_running();
        let amd_cfg = if amd_running {
            read_amd_dvr_config()
        } else {
            AmdDvrConfig::default()
        };
        let gb_cfg = read_gamebar_config();
        (amd_running, amd_cfg, gb_cfg)
    })
    .await
    .unwrap_or_default();

    select_provider(&nv, amd_running, &amd_cfg, &gb_cfg)
}

fn amd_notif_cache() -> &'static Mutex<Option<(Instant, bool)>> {
    static CACHE: OnceLock<Mutex<Option<(Instant, bool)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// True when the capture provider that owns `source` already shows its own native
/// notification/toast, so `clip_watcher` should import silently without a second toast.
pub fn provider_notifications_active_blocking(source: CaptureSource) -> bool {
    match source {
        CaptureSource::Nvidia => nvidia::notifications_active_blocking(),
        CaptureSource::Amd => {
            if let Ok(guard) = amd_notif_cache().lock() {
                if let Some((at, active)) = *guard {
                    if at.elapsed() < NOTIF_CACHE_TTL {
                        return active;
                    }
                }
            }
            let running = amd_adrenalin_running();
            let notifs = if running {
                read_amd_dvr_config().notifications_enabled
            } else {
                None
            };
            let active = !should_friendo_notify(ReplayProvider::Amd, running, notifs);
            if let Ok(mut guard) = amd_notif_cache().lock() {
                *guard = Some((Instant::now(), active));
            }
            active
        }
        CaptureSource::GameBar => {
            let gb = read_gamebar_config();
            !should_friendo_notify(
                ReplayProvider::GameBar,
                gb.enabled,
                Some(gb.notifications_enabled),
            )
        }
    }
}

/// Outcome of triggering `save`, `toggle`, or `record` on the active provider
/// (before `clip_watcher` waits for the resulting file on `Save`).
pub struct DispatchOutcome {
    pub status: ReplayStatus,
    pub friendo_should_notify: bool,
    pub instant_replay_on: Option<bool>,
    pub recording: Option<bool>,
    /// User-facing explanation when the provider refused or cannot perform the action.
    pub message: Option<String>,
    /// True when the action was actually dispatched to the provider (so `Save` should wait for a clip).
    pub dispatched: bool,
}

/// Dispatches `save`, `toggle`, or `record` to whichever provider is active.
pub async fn dispatch_action(action: ReplayAction) -> anyhow::Result<DispatchOutcome> {
    let st = status().await;
    let friendo_should_notify =
        should_friendo_notify(st.provider, st.running, st.notifications_enabled);

    match st.provider {
        ReplayProvider::None => Ok(DispatchOutcome {
            status: st,
            friendo_should_notify: true,
            instant_replay_on: None,
            recording: None,
            message: Some(
                "Abra o AMD Adrenalin, o NVIDIA App ou ative a Xbox Game Bar em Configurações › Jogos › Capturas."
                    .into(),
            ),
            dispatched: false,
        }),
        ReplayProvider::Nvidia => {
            let mut replay_on = st.instant_replay_on;
            let mut recording = st.recording;
            if st.mcp {
                if action == ReplayAction::Save && st.instant_replay_on == Some(false) {
                    return Ok(DispatchOutcome {
                        status: st,
                        friendo_should_notify,
                        instant_replay_on: Some(false),
                        recording,
                        message: Some(
                            "A repetição instantânea está desligada. Ligue na aba Capturar.".into(),
                        ),
                        dispatched: false,
                    });
                }
                let enable = match action {
                    ReplayAction::Save => None,
                    ReplayAction::Toggle => Some(!st.instant_replay_on.unwrap_or(false)),
                    ReplayAction::Record => Some(!st.recording.unwrap_or(false)),
                };
                nvidia::mcp_call("nvapp_overlay_capture", nvidia::capture_args(action, enable))
                    .await?;
                match action {
                    ReplayAction::Toggle => replay_on = enable,
                    ReplayAction::Record => recording = enable,
                    ReplayAction::Save => {}
                }
            } else {
                tokio::task::spawn_blocking(move || nvidia::send_hotkey(action)).await??;
            }
            Ok(DispatchOutcome {
                status: st,
                friendo_should_notify,
                instant_replay_on: replay_on,
                recording,
                message: None,
                dispatched: true,
            })
        }
        ReplayProvider::Amd => {
            let instant_replay_on = st.instant_replay_on;
            if action == ReplayAction::Toggle {
                return Ok(DispatchOutcome {
                    status: st,
                    friendo_should_notify: true,
                    instant_replay_on,
                    recording: None,
                    message: Some(
                        "No AMD Adrenalin, ligue ou desligue a Repetição Instantânea em Alt+R › Gravar e Transmitir."
                            .into(),
                    ),
                    dispatched: false,
                });
            }
            if action == ReplayAction::Save && instant_replay_on == Some(false) {
                return Ok(DispatchOutcome {
                    status: st,
                    friendo_should_notify: true,
                    instant_replay_on: Some(false),
                    recording: None,
                    message: Some(
                        "A repetição instantânea do AMD Adrenalin está desligada. Ative em Alt+R › Gravar e Transmitir."
                            .into(),
                    ),
                    dispatched: false,
                });
            }
            let cfg = tokio::task::spawn_blocking(read_amd_dvr_config)
                .await
                .unwrap_or_default();
            let combo = match action {
                ReplayAction::Save => cfg.resolved_save_hotkey(),
                ReplayAction::Record => cfg.resolved_record_hotkey(),
                ReplayAction::Toggle => unreachable!(),
            };
            match combo {
                Ok(keys) => {
                    tokio::task::spawn_blocking(move || keys.send()).await??;
                    Ok(DispatchOutcome {
                        status: st,
                        friendo_should_notify,
                        instant_replay_on: cfg.instant_replay_on,
                        recording: None,
                        message: None,
                        dispatched: true,
                    })
                }
                Err(msg) => Ok(DispatchOutcome {
                    status: st,
                    friendo_should_notify: true,
                    instant_replay_on: cfg.instant_replay_on,
                    recording: None,
                    message: Some(msg.into()),
                    dispatched: false,
                }),
            }
        }
        ReplayProvider::GameBar => {
            let instant_replay_on = st.instant_replay_on;
            if action == ReplayAction::Toggle {
                return Ok(DispatchOutcome {
                    status: st,
                    friendo_should_notify: true,
                    instant_replay_on,
                    recording: None,
                    message: Some(
                        "Na Xbox Game Bar, ative \"Gravar o que aconteceu\" em Configurações › Jogos › Capturas do Windows."
                            .into(),
                    ),
                    dispatched: false,
                });
            }
            if action == ReplayAction::Save && instant_replay_on == Some(false) {
                return Ok(DispatchOutcome {
                    status: st,
                    friendo_should_notify: true,
                    instant_replay_on: Some(false),
                    recording: None,
                    message: Some(
                        "Ative \"Gravar o que aconteceu\" em Configurações › Jogos › Capturas do Windows para salvar os últimos minutos."
                            .into(),
                    ),
                    dispatched: false,
                });
            }
            let combo = match action {
                ReplayAction::Save => KeyCombo::GAMEBAR_SAVE,
                ReplayAction::Record => KeyCombo::GAMEBAR_RECORD,
                ReplayAction::Toggle => unreachable!(),
            };
            tokio::task::spawn_blocking(move || combo.send()).await??;
            Ok(DispatchOutcome {
                status: st,
                friendo_should_notify,
                instant_replay_on,
                recording: None,
                message: None,
                dispatched: true,
            })
        }
    }
}

#[cfg(windows)]
fn expand_env_vars(raw: &str) -> String {
    let mut out = raw.to_string();
    for var in ["USERPROFILE", "LOCALAPPDATA", "APPDATA", "PUBLIC"] {
        let needle = format!("%{var}%");
        if out.to_ascii_uppercase().contains(&needle) {
            if let Ok(val) = std::env::var(var) {
                // Case-insensitive replacement for common Windows env placeholders.
                let lower = out.to_ascii_uppercase();
                if let Some(pos) = lower.find(&needle) {
                    out.replace_range(pos..pos + needle.len(), &val);
                }
            }
        }
    }
    out
}

#[cfg(windows)]
fn read_reg_dword(
    root: windows::Win32::System::Registry::HKEY,
    subkey: &str,
    value: &str,
) -> Option<u32> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_READ, REG_DWORD, REG_VALUE_TYPE,
    };

    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let sk = wide(subkey);
    let vn = wide(value);
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(root, PCWSTR(sk.as_ptr()), 0, KEY_READ, &mut hkey) } != ERROR_SUCCESS
    {
        return None;
    }
    let mut dword: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let mut ty = REG_VALUE_TYPE::default();
    let err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(vn.as_ptr()),
            None,
            Some(&mut ty),
            Some(&mut dword as *mut u32 as *mut u8),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if err == ERROR_SUCCESS && ty == REG_DWORD && size == 4 {
        Some(dword)
    } else {
        None
    }
}

#[cfg(windows)]
fn read_reg_string(
    root: windows::Win32::System::Registry::HKEY,
    subkey: &str,
    value: &str,
) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_READ, REG_EXPAND_SZ, REG_SZ,
        REG_VALUE_TYPE,
    };

    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let sk = wide(subkey);
    let vn = wide(value);
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(root, PCWSTR(sk.as_ptr()), 0, KEY_READ, &mut hkey) } != ERROR_SUCCESS
    {
        return None;
    }
    let mut size: u32 = 0;
    let mut ty = REG_VALUE_TYPE::default();
    if unsafe { RegQueryValueExW(hkey, PCWSTR(vn.as_ptr()), None, Some(&mut ty), None, Some(&mut size)) }
        != ERROR_SUCCESS
        || size == 0
        || (ty != REG_SZ && ty != REG_EXPAND_SZ)
    {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }
    let mut buf = vec![0u16; (size as usize / 2) + 1];
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(vn.as_ptr()),
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
    } == ERROR_SUCCESS;
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if !ok {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..len]).trim().to_string();
    if s.is_empty() {
        None
    } else if ty == REG_EXPAND_SZ {
        Some(expand_env_vars(&s))
    } else {
        Some(s)
    }
}

#[cfg(windows)]
pub fn read_amd_dvr_config() -> AmdDvrConfig {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    const SUBKEY: &str = r"Software\AMD\DVR";

    let save_dir = [
        "VideoPath",
        "SaveFolder",
        "DvrSaveFolder",
        "SavePath",
        "FileSavePath",
    ]
    .iter()
    .find_map(|name| read_reg_string(HKEY_CURRENT_USER, SUBKEY, name))
    .map(|raw| PathBuf::from(expand_env_vars(&raw)));

    let save_hotkey =
        read_reg_string(HKEY_CURRENT_USER, SUBKEY, "SaveInstantReplayHotkey")
            .map(|s| parse_amd_hotkey(&s));
    let record_hotkey =
        read_reg_string(HKEY_CURRENT_USER, SUBKEY, "ToggleDvrRecordingHotkey")
            .map(|s| parse_amd_hotkey(&s));

    let instant_replay_on = ["InstantReplay", "InstantReplayEnabled"]
        .iter()
        .find_map(|name| read_reg_dword(HKEY_CURRENT_USER, SUBKEY, name))
        .map(|v| v != 0);

    let notifications_enabled = ["ShowIndicator", "NotificationsEnabled", "ToastNotifications"]
        .iter()
        .find_map(|name| read_reg_dword(HKEY_CURRENT_USER, SUBKEY, name))
        .map(|v| v != 0);

    AmdDvrConfig {
        save_dir,
        save_hotkey,
        record_hotkey,
        instant_replay_on,
        notifications_enabled,
    }
}

#[cfg(not(windows))]
pub fn read_amd_dvr_config() -> AmdDvrConfig {
    AmdDvrConfig::default()
}

#[cfg(windows)]
pub fn read_gamebar_config() -> GameBarConfig {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    let allow_policy = read_reg_dword(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Policies\Microsoft\Windows\GameDVR",
        "AllowGameDVR",
    )
    .map(|v| v != 0);
    let gamedvr_enabled = read_reg_dword(
        HKEY_CURRENT_USER,
        r"System\GameConfigStore",
        "GameDVR_Enabled",
    )
    .map(|v| v != 0);
    let app_capture_enabled = read_reg_dword(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\GameDVR",
        "AppCaptureEnabled",
    )
    .map(|v| v != 0);
    let historical_enabled = read_reg_dword(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\GameDVR",
        "HistoricalCaptureEnabled",
    )
    .map(|v| v != 0);
    let notif_enabled = read_reg_dword(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\Microsoft.XboxGamingOverlay_8wekyb3d8bbwe",
        "Enabled",
    )
    .map(|v| v != 0);

    let enabled = allow_policy != Some(false)
        && gamedvr_enabled != Some(false)
        && app_capture_enabled != Some(false);

    GameBarConfig {
        enabled,
        instant_replay_on: historical_enabled.unwrap_or(false),
        notifications_enabled: notif_enabled.unwrap_or(true),
    }
}

#[cfg(not(windows))]
pub fn read_gamebar_config() -> GameBarConfig {
    GameBarConfig::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_priority_prefers_nvidia_then_amd_then_gamebar_then_none() {
        let nv_on = NvidiaStatus {
            running: true,
            mcp: true,
            instant_replay_on: Some(true),
            recording: Some(false),
            notifications_enabled: Some(true),
        };
        let nv_off = NvidiaStatus::default();
        let amd_cfg = AmdDvrConfig::default();
        let gb_on = GameBarConfig {
            enabled: true,
            instant_replay_on: false,
            notifications_enabled: true,
        };
        let gb_off = GameBarConfig::default();

        // 1. NVIDIA wins even if AMD and Game Bar are also present.
        let s1 = select_provider(&nv_on, true, &amd_cfg, &gb_on);
        assert_eq!(s1.provider, ReplayProvider::Nvidia);
        assert!(s1.supports_toggle);
        assert!(s1.supports_record);
        assert_eq!(s1.save_shortcut.as_deref(), Some("Alt+F10"));
        assert_eq!(s1.record_shortcut.as_deref(), Some("Alt+F9"));

        // 2. AMD Adrenalin wins when NVIDIA is absent.
        let s2 = select_provider(&nv_off, true, &amd_cfg, &gb_on);
        assert_eq!(s2.provider, ReplayProvider::Amd);
        assert!(s2.running);
        assert!(!s2.supports_toggle);
        assert!(s2.supports_record);
        assert_eq!(s2.provider_label, "AMD Adrenalin");
        assert_eq!(s2.save_shortcut.as_deref(), Some("Ctrl+Shift+S"));
        assert_eq!(s2.record_shortcut.as_deref(), Some("Ctrl+Shift+R"));

        // 3. Xbox Game Bar acts as universal fallback when neither NVIDIA nor AMD runs.
        let s3 = select_provider(&nv_off, false, &amd_cfg, &gb_on);
        assert_eq!(s3.provider, ReplayProvider::GameBar);
        assert!(s3.running);
        assert_eq!(s3.instant_replay_on, Some(false));
        assert!(!s3.supports_toggle);
        assert!(s3.supports_record);
        assert_eq!(s3.save_shortcut.as_deref(), Some("Win+Alt+G"));
        assert_eq!(s3.record_shortcut.as_deref(), Some("Win+Alt+R"));

        // 4. None when everything is unavailable/disabled.
        let s4 = select_provider(&nv_off, false, &amd_cfg, &gb_off);
        assert_eq!(s4.provider, ReplayProvider::None);
        assert!(!s4.running);
        assert!(!s4.supports_record);
    }

    #[test]
    fn parses_amd_registry_hotkeys_and_defaults() {
        assert_eq!(
            parse_amd_hotkey("Ctrl+Shift,S"),
            AmdHotkeySetting::Bound(KeyCombo::AMD_DEFAULT_SAVE)
        );
        assert_eq!(
            parse_amd_hotkey("Ctrl+Shift+R"),
            AmdHotkeySetting::Bound(KeyCombo::AMD_DEFAULT_RECORD)
        );
        assert_eq!(
            parse_amd_hotkey("VK_F9"),
            AmdHotkeySetting::Bound(KeyCombo {
                ctrl: false,
                alt: false,
                shift: false,
                win: false,
                vk: 0x78
            })
        );
        assert_eq!(
            parse_amd_hotkey("Ctrl+Alt+VK_F10"),
            AmdHotkeySetting::Bound(KeyCombo {
                ctrl: true,
                alt: true,
                shift: false,
                win: false,
                vk: 0x79
            })
        );
        assert_eq!(parse_amd_hotkey("none"), AmdHotkeySetting::Disabled);
        assert_eq!(parse_amd_hotkey("  "), AmdHotkeySetting::Disabled);
        assert_eq!(parse_amd_hotkey("Ctrl+Banana"), AmdHotkeySetting::Unrecognized);

        // Unrecognized falls back to official AMD defaults; Disabled returns an explicit error.
        let cfg_disabled = AmdDvrConfig {
            save_hotkey: Some(AmdHotkeySetting::Disabled),
            record_hotkey: Some(AmdHotkeySetting::Unrecognized),
            ..Default::default()
        };
        assert!(cfg_disabled.resolved_save_hotkey().is_err());
        assert_eq!(cfg_disabled.resolved_record_hotkey(), Ok(KeyCombo::AMD_DEFAULT_RECORD));
    }

    #[test]
    fn notification_policy_defers_to_active_provider_toast() {
        // NVIDIA, AMD and GameBar all stay silent in Friendo when native notifications are on/unknown.
        for p in [ReplayProvider::Nvidia, ReplayProvider::Amd, ReplayProvider::GameBar] {
            assert!(!should_friendo_notify(p, true, Some(true)));
            assert!(!should_friendo_notify(p, true, None));
            assert!(should_friendo_notify(p, true, Some(false)));
            assert!(should_friendo_notify(p, false, Some(true)));
        }
        assert!(should_friendo_notify(ReplayProvider::None, false, None));
    }
}
