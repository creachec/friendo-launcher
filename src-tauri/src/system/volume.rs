//! Windows master volume (default playback device), for the in-game overlay.
//! The old overlay slider only moved a number on screen.

use anyhow::Result;
use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SystemVolume {
    /// 0.0 â€“ 1.0
    pub level: f32,
    pub muted: bool,
}

/// Rounds to the 5% steps the overlay uses and keeps it in range.
pub fn step_level(current: f32, delta_steps: i32) -> f32 {
    let steps = (current * 20.0).round() as i32 + delta_steps;
    (steps.clamp(0, 20) as f32) / 20.0
}

#[cfg(windows)]
mod imp {
    use super::SystemVolume;
    use anyhow::Result;
    use windows::core::GUID;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    fn endpoint() -> Result<IAudioEndpointVolume> {
        unsafe {
            // Already initialised on this thread is fine (S_FALSE / RPC_E_CHANGED_MODE).
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
            Ok(device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)?)
        }
    }

    pub fn get() -> Result<SystemVolume> {
        let ep = endpoint()?;
        unsafe {
            Ok(SystemVolume {
                level: ep.GetMasterVolumeLevelScalar()?,
                muted: ep.GetMute()?.as_bool(),
            })
        }
    }

    pub fn set_level(level: f32) -> Result<SystemVolume> {
        let ep = endpoint()?;
        unsafe {
            ep.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), &GUID::zeroed())?;
            if level > 0.0 && ep.GetMute()?.as_bool() {
                ep.SetMute(false, &GUID::zeroed())?;
            }
        }
        get()
    }

    pub fn set_muted(muted: bool) -> Result<SystemVolume> {
        let ep = endpoint()?;
        unsafe { ep.SetMute(muted, &GUID::zeroed())? };
        get()
    }
}

#[cfg(not(windows))]
mod imp {
    use super::SystemVolume;
    use anyhow::{bail, Result};
    pub fn get() -> Result<SystemVolume> {
        bail!("{}", crate::i18n::msg("err.system.volume_windows_only"))
    }
    pub fn set_level(_: f32) -> Result<SystemVolume> {
        get()
    }
    pub fn set_muted(_: bool) -> Result<SystemVolume> {
        get()
    }
}

pub fn get_volume() -> Result<SystemVolume> {
    imp::get()
}
pub fn set_volume(level: f32) -> Result<SystemVolume> {
    imp::set_level(level)
}
pub fn set_muted(muted: bool) -> Result<SystemVolume> {
    imp::set_muted(muted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_steps_are_five_percent_and_clamped() {
        assert_eq!(step_level(0.5, 1), 0.55);
        assert_eq!(step_level(0.52, -1), 0.45);
        assert_eq!(step_level(0.98, 2), 1.0);
        assert_eq!(step_level(0.02, -3), 0.0);
    }

    /// Reads this PC's real volume (read only). `cargo test reads_real_volume -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn reads_real_volume() {
        let v = get_volume().expect("COM volume");
        println!("volume do sistema: {:.0}% mudo={}", v.level * 100.0, v.muted);
        assert!((0.0..=1.0).contains(&v.level));
    }
}

// ----------------------------------------------------------------------------
// Game volume: the running game's own sessions in the Windows volume mixer, so
// the HUD can lower the game without touching voice chat or music.
// ----------------------------------------------------------------------------

/// Volume of the game's audio sessions (None when the game has no session yet).
pub fn get_app_volume(pids: &[u32]) -> Result<Option<SystemVolume>> {
    app::get(pids)
}

/// Sets every audio session of the game to `level` (0â€“1) and unmutes it.
pub fn set_app_volume(pids: &[u32], level: f32) -> Result<Option<SystemVolume>> {
    app::set(pids, Some(level.clamp(0.0, 1.0)), None)
}

pub fn set_app_muted(pids: &[u32], muted: bool) -> Result<Option<SystemVolume>> {
    app::set(pids, None, Some(muted))
}

#[cfg(windows)]
mod app {
    use super::SystemVolume;
    use anyhow::Result;
    use windows::core::{Interface, GUID};
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
        MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    fn game_sessions(pids: &[u32]) -> Result<Vec<ISimpleAudioVolume>> {
        let mut out = Vec::new();
        if pids.is_empty() {
            return Ok(out);
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let mgr = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?;
            let list = mgr.GetSessionEnumerator()?;
            for i in 0..list.GetCount()? {
                let Ok(ctl) = list.GetSession(i) else { continue };
                let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else { continue };
                let Ok(pid) = ctl2.GetProcessId() else { continue };
                if pids.contains(&pid) {
                    if let Ok(vol) = ctl.cast::<ISimpleAudioVolume>() {
                        out.push(vol);
                    }
                }
            }
        }
        Ok(out)
    }

    pub fn get(pids: &[u32]) -> Result<Option<SystemVolume>> {
        let sessions = game_sessions(pids)?;
        let Some(first) = sessions.first() else { return Ok(None) };
        unsafe {
            Ok(Some(SystemVolume {
                level: first.GetMasterVolume()?,
                muted: first.GetMute()?.as_bool(),
            }))
        }
    }

    pub fn set(pids: &[u32], level: Option<f32>, muted: Option<bool>) -> Result<Option<SystemVolume>> {
        let sessions = game_sessions(pids)?;
        for s in &sessions {
            unsafe {
                if let Some(l) = level {
                    s.SetMasterVolume(l, &GUID::zeroed())?;
                    if l > 0.0 {
                        s.SetMute(false, &GUID::zeroed())?;
                    }
                }
                if let Some(m) = muted {
                    s.SetMute(m, &GUID::zeroed())?;
                }
            }
        }
        get(pids)
    }
}

#[cfg(not(windows))]
mod app {
    use super::SystemVolume;
    use anyhow::Result;
    pub fn get(_: &[u32]) -> Result<Option<SystemVolume>> {
        Ok(None)
    }
    pub fn set(_: &[u32], _: Option<f32>, _: Option<bool>) -> Result<Option<SystemVolume>> {
        Ok(None)
    }
}
