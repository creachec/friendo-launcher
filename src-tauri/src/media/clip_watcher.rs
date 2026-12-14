//! Picks up NVIDIA App captures (instant replay, recordings, screenshots) as soon as
//! they are saved, however they were saved: from the HUD, the NVIDIA overlay or its
//! hotkeys. Each new file is copied into the captures folder, in the running game's
//! subfolder, so the gallery (which reads only that folder) shows it.

use crate::models::MediaGalleryItem;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

const POLL: Duration = Duration::from_secs(1);
const EXTS: &[&str] = &["mp4", "mkv", "mov", "webm", "m4v", "png", "jpg", "jpeg", "avif", "webp"];

/// The NVIDIA App's capture folder (`Videos location` in its settings), else `Vídeos\NVIDIA`.
pub fn nvidia_capture_dir() -> Option<PathBuf> {
    read_nvidia_default_path().or_else(|| dirs::video_dir().map(|v| v.join("NVIDIA")))
}

/// Last capture the watcher imported, so the HUD's "Salvar replay" can show it.
static LAST_IMPORT: OnceLock<Mutex<Option<(SystemTime, MediaGalleryItem)>>> = OnceLock::new();

fn last_import() -> &'static Mutex<Option<(SystemTime, MediaGalleryItem)>> {
    LAST_IMPORT.get_or_init(|| Mutex::new(None))
}

/// A clip imported after `since`, if any (the HUD waits on this after asking for a save).
pub fn imported_since(since: SystemTime) -> Option<MediaGalleryItem> {
    last_import()
        .lock()
        .unwrap()
        .as_ref()
        .filter(|(t, item)| *t >= since && item.kind == "clip")
        .map(|(_, item)| item.clone())
}

/// What the watcher needs from the app.
pub struct WatchContext {
    /// The captures folder (Ajustes, or `Imagens\Friendo Screenshots`).
    pub root: Box<dyn Fn() -> PathBuf + Send>,
    /// The running game's title, if any.
    pub game_title: Box<dyn Fn() -> Option<String> + Send>,
    /// Called once per imported capture (notification, gallery refresh).
    pub on_import: Box<dyn Fn(&MediaGalleryItem) + Send>,
}

/// Files seen in the folder: size at the last pass and whether they were handled.
#[derive(Default)]
pub struct Tracker {
    files: HashMap<PathBuf, (u64, bool)>,
    primed: bool,
}

impl Tracker {
    /// Feeds one listing; returns the files that are new and finished writing (same size
    /// on two passes). Files present at the first listing are old and never imported.
    pub fn update(&mut self, listing: &[(PathBuf, u64)]) -> Vec<PathBuf> {
        let mut ready = Vec::new();
        if !self.primed {
            for (p, len) in listing {
                self.files.insert(p.clone(), (*len, true));
            }
            self.primed = true;
            return ready;
        }
        for (p, len) in listing {
            match self.files.get_mut(p) {
                None => {
                    self.files.insert(p.clone(), (*len, false));
                }
                Some((prev, done)) => {
                    if !*done && *len > 0 && *len == *prev {
                        *done = true;
                        ready.push(p.clone());
                    }
                    *prev = *len;
                }
            }
        }
        ready
    }
}

fn list_captures(dir: &Path) -> Vec<(PathBuf, u64)> {
    walkdir::WalkDir::new(dir)
        .max_depth(3)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|x| x.to_str())
                .map(|x| EXTS.contains(&x.to_ascii_lowercase().as_str()))
                .unwrap_or(false)
        })
        .filter_map(|e| e.metadata().ok().map(|m| (e.path().to_path_buf(), m.len())))
        .collect()
}

/// The game folder for a capture: the running game, else the folder the NVIDIA App
/// made (it names it after the game, or "Desktop").
pub fn folder_title(game: Option<&str>, clip: &Path) -> String {
    game.map(str::to_string)
        .or_else(|| clip.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()).map(str::to_string))
        .unwrap_or_default()
}

/// Starts the watcher thread (runs for the app's lifetime).
pub fn spawn(ctx: WatchContext) {
    std::thread::Builder::new()
        .name("clip-watcher".into())
        .spawn(move || {
            let mut tracker = Tracker::default();
            loop {
                if let Some(dir) = nvidia_capture_dir().filter(|d| d.is_dir()) {
                    let root = (ctx.root)();
                    let listing: Vec<(PathBuf, u64)> =
                        list_captures(&dir).into_iter().filter(|(p, _)| !p.starts_with(&root)).collect();
                    for clip in tracker.update(&listing) {
                        let title = folder_title((ctx.game_title)().as_deref(), &clip);
                        let copies = super::capture::copy_into_game_folder(&root, &title, std::slice::from_ref(&clip));
                        let Some(copy) = copies.first() else { continue };
                        let is_video = copy
                            .extension()
                            .and_then(|x| x.to_str())
                            .map(|x| matches!(x.to_ascii_lowercase().as_str(), "mp4" | "mkv" | "mov" | "webm" | "m4v"))
                            .unwrap_or(false);
                        let label = super::capture::game_folder_name(&title);
                        if let Ok(item) =
                            super::capture::build_gallery_item(copy, if is_video { "clip" } else { "screenshot" }, &label, None)
                        {
                            *last_import().lock().unwrap() = Some((SystemTime::now(), item.clone()));
                            (ctx.on_import)(&item);
                        }
                    }
                }
                std::thread::sleep(POLL);
            }
        })
        .ok();
}

#[cfg(windows)]
fn read_nvidia_default_path() -> Option<PathBuf> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE,
    };
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let subkey = wide(r"Software\NVIDIA Corporation\Global\ShadowPlay\NVSPCAPS");
    let name = wide("DefaultPathW");
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut hkey) } != ERROR_SUCCESS {
        return None;
    }
    let mut buf = vec![0u8; 2048];
    let mut size = buf.len() as u32;
    let mut ty = REG_VALUE_TYPE::default();
    let err = unsafe {
        RegQueryValueExW(hkey, PCWSTR(name.as_ptr()), None, Some(&mut ty), Some(buf.as_mut_ptr()), Some(&mut size))
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if err != ERROR_SUCCESS {
        return None;
    }
    // REG_BINARY holding a UTF-16 path, NUL-terminated.
    let units: Vec<u16> = buf[..size as usize]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    let path = String::from_utf16_lossy(&units);
    (!path.trim().is_empty()).then(|| PathBuf::from(path.trim()))
}

#[cfg(not(windows))]
fn read_nvidia_default_path() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_files_that_finished_writing_are_imported() {
        let mut t = Tracker::default();
        let old = PathBuf::from(r"C:\v\NVIDIA\Jogo\old.mp4");
        assert!(t.update(&[(old.clone(), 10)]).is_empty(), "files already there are not imported");
        let new = PathBuf::from(r"C:\v\NVIDIA\Jogo\new.mp4");
        assert!(t.update(&[(old.clone(), 10), (new.clone(), 100)]).is_empty(), "still being written");
        assert!(t.update(&[(old.clone(), 10), (new.clone(), 500)]).is_empty(), "grew since the last pass");
        assert_eq!(t.update(&[(old.clone(), 10), (new.clone(), 500)]), vec![new.clone()]);
        assert!(t.update(&[(old, 10), (new, 500)]).is_empty(), "imported once");
    }

    #[test]
    fn clips_go_to_the_running_game_folder() {
        let clip = Path::new(r"C:\v\NVIDIA\Desktop\Desktop 2026.mp4");
        assert_eq!(folder_title(Some("Species Unknown"), clip), "Species Unknown");
        assert_eq!(folder_title(None, Path::new(r"C:\v\NVIDIA\Hades\x.mp4")), "Hades");
    }

    #[test]
    #[ignore = "reads this PC's NVIDIA App settings"]
    fn live_nvidia_capture_dir() {
        eprintln!("{:?}", nvidia_capture_dir());
    }
}
