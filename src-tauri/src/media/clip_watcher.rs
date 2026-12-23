//! Picks up captures (instant replay, recordings, screenshots) from NVIDIA App,
//! AMD Software: Adrenalin Edition (Radeon ReLive), and Windows Xbox Game Bar as soon
//! as they are saved, however they were saved: from the HUD, the GPU overlay, or its
//! hotkeys. Each new file is copied into the captures folder, in the running game's
//! subfolder, so the gallery (which reads only that folder) shows it.

use super::replay::CaptureSource;
use crate::models::MediaGalleryItem;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

const POLL: Duration = Duration::from_secs(1);
const DIR_REFRESH_POLLS: u32 = 30;
const EXTS: &[&str] = &[
    "mp4", "mkv", "mov", "webm", "m4v", "png", "jpg", "jpeg", "avif", "webp",
];

/// The NVIDIA App's capture folder (`Videos location` in its settings), else `Vídeos\NVIDIA`.
pub fn nvidia_capture_dir() -> Option<PathBuf> {
    read_nvidia_default_path().or_else(|| dirs::video_dir().map(|v| v.join("NVIDIA")))
}

/// AMD Software: Adrenalin Edition (Radeon ReLive) capture folders:
/// custom path in `HKCU\Software\AMD\DVR` (when configured) plus `Vídeos\Radeon ReLive`
/// and `Imagens\Radeon ReLive`.
pub fn amd_capture_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(custom) = super::replay::amd_custom_capture_dir() {
        out.push(custom);
    }
    if let Some(v) = dirs::video_dir() {
        out.push(v.join("Radeon ReLive"));
    }
    if let Some(p) = dirs::picture_dir() {
        out.push(p.join("Radeon ReLive"));
    }
    out
}

/// Windows Xbox Game Bar / GameDVR capture folder (`Vídeos\Captures`).
pub fn gamebar_capture_dir() -> Option<PathBuf> {
    dirs::video_dir().map(|v| v.join("Captures"))
}

/// All candidate capture folders monitored by `clip_watcher`, deduplicated by path.
pub fn watched_capture_dirs() -> Vec<(CaptureSource, PathBuf)> {
    let mut candidates = Vec::new();
    if let Some(dir) = nvidia_capture_dir() {
        candidates.push((CaptureSource::Nvidia, dir));
    }
    for dir in amd_capture_dirs() {
        candidates.push((CaptureSource::Amd, dir));
    }
    if let Some(dir) = gamebar_capture_dir() {
        candidates.push((CaptureSource::GameBar, dir));
    }
    dedup_watch_dirs(candidates)
}

fn norm_path_key(path: &Path) -> String {
    let s = path.to_string_lossy().replace('/', "\\");
    let trimmed = s.trim_end_matches('\\');
    if cfg!(windows) {
        trimmed.to_ascii_lowercase()
    } else {
        trimmed.to_string()
    }
}

fn path_starts_with_ci(path: &Path, root: &Path) -> bool {
    let p = norm_path_key(path);
    let r = norm_path_key(root);
    if r.is_empty() {
        return false;
    }
    p == r
        || p.strip_prefix(&r)
            .map(|rest| rest.starts_with('\\'))
            .unwrap_or(false)
}

/// Deduplicates candidate watch directories by normalized path (preserving first entry).
pub fn dedup_watch_dirs(candidates: Vec<(CaptureSource, PathBuf)>) -> Vec<(CaptureSource, PathBuf)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (source, dir) in candidates {
        let key = norm_path_key(&dir);
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        out.push((source, dir));
    }
    out
}

/// Resolves which provider owns `file` by picking the most specific (longest-prefix)
/// watched directory containing it. This ensures `Videos\Captures\x.mp4` is classified
/// as GameBar and `Videos\Radeon ReLive\Game\x.mp4` as AMD even when NVIDIA is set to
/// save directly under `Videos`.
pub fn classify_capture_source(
    file: &Path,
    watch_dirs: &[(CaptureSource, PathBuf)],
) -> Option<CaptureSource> {
    watch_dirs
        .iter()
        .filter(|(_, dir)| path_starts_with_ci(file, dir))
        .max_by_key(|(_, dir)| norm_path_key(dir).len())
        .map(|(source, _)| *source)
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
    pub on_import: Box<dyn Fn(&MediaGalleryItem, CaptureSource) + Send>,
}

/// Files seen in the folder: size at the last pass and whether they were handled.
#[derive(Default)]
pub struct Tracker {
    files: HashMap<PathBuf, (u64, bool)>,
    primed: bool,
}

impl Tracker {
    /// Marks already-present files (e.g. inside a folder that just became watched after
    /// startup or a drive that mounted later) as already handled so old history is never
    /// mass-imported. Files already tracked keep their current state.
    pub fn adopt(&mut self, listing: &[(PathBuf, u64)]) {
        for (p, len) in listing {
            self.files.entry(p.clone()).or_insert((*len, true));
        }
    }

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

fn list_captures_with_mtime(dir: &Path) -> Vec<(PathBuf, u64, Option<SystemTime>)> {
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
        .filter_map(|e| {
            e.metadata()
                .ok()
                .map(|m| (e.path().to_path_buf(), m.len(), m.modified().ok()))
        })
        .collect()
}

/// The game folder for a capture: the running game, else the folder the recorder made
/// (e.g. `Hades`, `Desktop`), falling back to `Capturas` for generic container directories.
pub fn folder_title(game: Option<&str>, clip: &Path) -> String {
    if let Some(title) = game.map(str::trim).filter(|t| !t.is_empty()) {
        return title.to_string();
    }
    let parent = clip
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .trim();
    if parent.is_empty()
        || parent.eq_ignore_ascii_case("captures")
        || parent.eq_ignore_ascii_case("radeon relive")
        || parent.eq_ignore_ascii_case("nvidia")
        || parent.eq_ignore_ascii_case("unknown")
    {
        "Capturas".into()
    } else {
        parent.to_string()
    }
}

/// Starts the watcher thread (runs for the app's lifetime).
pub fn spawn(ctx: WatchContext) {
    std::thread::Builder::new()
        .name("clip-watcher".into())
        .spawn(move || {
            let mut tracker = Tracker::default();
            let mut watch_dirs = watched_capture_dirs();
            let mut known_dirs: HashSet<String> = HashSet::new();
            let mut polls_since_refresh: u32 = 0;

            loop {
                if polls_since_refresh >= DIR_REFRESH_POLLS {
                    watch_dirs = watched_capture_dirs();
                    polls_since_refresh = 0;
                }
                polls_since_refresh = polls_since_refresh.saturating_add(1);

                let root = (ctx.root)();
                let recent_cutoff = SystemTime::now()
                    .checked_sub(Duration::from_secs(10))
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                let mut seen_files: HashSet<String> = HashSet::new();
                let mut listing: Vec<(PathBuf, u64)> = Vec::new();
                for (_, dir) in &watch_dirs {
                    if !dir.is_dir() {
                        continue;
                    }
                    let dir_key = norm_path_key(dir);
                    let is_newly_observed = known_dirs.insert(dir_key);
                    let mut to_adopt: Vec<(PathBuf, u64)> = Vec::new();

                    for (path, len, mtime) in list_captures_with_mtime(dir) {
                        if path_starts_with_ci(&path, &root) {
                            continue;
                        }
                        let key = norm_path_key(&path);
                        if seen_files.insert(key) {
                            // Adopt historical files when a folder enters observation after boot,
                            // while still importing clips just created in a brand-new folder.
                            if is_newly_observed
                                && tracker.primed
                                && mtime.map(|t| t < recent_cutoff).unwrap_or(true)
                            {
                                to_adopt.push((path.clone(), len));
                            }
                            listing.push((path, len));
                        }
                    }
                    if !to_adopt.is_empty() {
                        tracker.adopt(&to_adopt);
                    }
                }

                for clip in tracker.update(&listing) {
                    let source = classify_capture_source(&clip, &watch_dirs)
                        .unwrap_or(CaptureSource::Nvidia);
                    let title = folder_title((ctx.game_title)().as_deref(), &clip);
                    let copies = super::capture::copy_into_game_folder(
                        &root,
                        &title,
                        std::slice::from_ref(&clip),
                    );
                    let Some(copy) = copies.first() else { continue };
                    let is_video = copy
                        .extension()
                        .and_then(|x| x.to_str())
                        .map(|x| {
                            matches!(
                                x.to_ascii_lowercase().as_str(),
                                "mp4" | "mkv" | "mov" | "webm" | "m4v"
                            )
                        })
                        .unwrap_or(false);
                    let label = super::capture::game_folder_name(&title);
                    if let Ok(item) = super::capture::build_gallery_item(
                        copy,
                        if is_video { "clip" } else { "screenshot" },
                        &label,
                        None,
                    ) {
                        *last_import().lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((SystemTime::now(), item.clone()));
                        (ctx.on_import)(&item, source);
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
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
        REG_VALUE_TYPE,
    };
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let subkey = wide(r"Software\NVIDIA Corporation\Global\ShadowPlay\NVSPCAPS");
    let name = wide("DefaultPathW");
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut hkey) }
        != ERROR_SUCCESS
    {
        return None;
    }
    let mut buf = vec![0u8; 2048];
    let mut size = buf.len() as u32;
    let mut ty = REG_VALUE_TYPE::default();
    let err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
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
        assert!(
            t.update(&[(old.clone(), 10)]).is_empty(),
            "files already there are not imported"
        );
        let new = PathBuf::from(r"C:\v\NVIDIA\Jogo\new.mp4");
        assert!(
            t.update(&[(old.clone(), 10), (new.clone(), 100)]).is_empty(),
            "still being written"
        );
        assert!(
            t.update(&[(old.clone(), 10), (new.clone(), 500)]).is_empty(),
            "grew since the last pass"
        );
        assert_eq!(
            t.update(&[(old.clone(), 10), (new.clone(), 500)]),
            vec![new.clone()]
        );
        assert!(
            t.update(&[(old, 10), (new, 500)]).is_empty(),
            "imported once"
        );
    }

    #[test]
    fn adopted_files_in_newly_watched_dir_are_not_mass_imported() {
        let mut t = Tracker::default();
        let initial = PathBuf::from(r"C:\v\NVIDIA\old.mp4");
        assert!(t.update(&[(initial.clone(), 100)]).is_empty());

        // A new directory appears later with historical clips: adopt marks them done.
        let hist = PathBuf::from(r"D:\ReLive\Game\hist.mp4");
        t.adopt(&[(hist.clone(), 900)]);
        assert!(t.update(&[(initial.clone(), 100), (hist.clone(), 900)]).is_empty());
        assert!(t.update(&[(initial.clone(), 100), (hist.clone(), 900)]).is_empty());

        // A brand-new clip created afterwards in that same folder IS imported normally.
        let fresh = PathBuf::from(r"D:\ReLive\Game\fresh.mp4");
        assert!(t
            .update(&[(initial.clone(), 100), (hist.clone(), 900), (fresh.clone(), 500)])
            .is_empty());
        assert_eq!(
            t.update(&[(initial, 100), (hist, 900), (fresh.clone(), 500)]),
            vec![fresh]
        );
    }

    #[test]
    fn clips_go_to_the_running_game_folder() {
        let clip = Path::new(r"C:\v\NVIDIA\Desktop\Desktop 2026.mp4");
        assert_eq!(
            folder_title(Some("Species Unknown"), clip),
            "Species Unknown"
        );
        assert_eq!(
            folder_title(None, Path::new(r"C:\v\NVIDIA\Hades\x.mp4")),
            "Hades"
        );
        assert_eq!(
            folder_title(None, Path::new(r"C:\v\Radeon ReLive\Hollow Knight\clip.mp4")),
            "Hollow Knight"
        );
        assert_eq!(
            folder_title(None, Path::new(r"C:\v\Radeon ReLive\Unknown\clip.mp4")),
            "Capturas"
        );
        assert_eq!(
            folder_title(None, Path::new(r"C:\v\Captures\game_2026.mp4")),
            "Capturas"
        );
    }

    #[test]
    fn nested_provider_dirs_classify_by_most_specific_prefix() {
        let dirs = dedup_watch_dirs(vec![
            (CaptureSource::Nvidia, PathBuf::from(r"C:\Users\u\Videos")),
            (
                CaptureSource::Amd,
                PathBuf::from(r"C:\Users\u\Videos\Radeon ReLive"),
            ),
            (
                CaptureSource::Amd,
                PathBuf::from(r"C:\Users\u\Videos\Radeon ReLive\"),
            ),
            (
                CaptureSource::GameBar,
                PathBuf::from(r"C:\Users\u\Videos\Captures"),
            ),
        ]);
        assert_eq!(dirs.len(), 3, "duplicate AMD path removed");
        assert_eq!(
            classify_capture_source(
                Path::new(r"C:\Users\u\Videos\Radeon ReLive\Hades\clip.mp4"),
                &dirs
            ),
            Some(CaptureSource::Amd)
        );
        assert_eq!(
            classify_capture_source(
                Path::new(r"C:\Users\u\Videos\Captures\Halo.mp4"),
                &dirs
            ),
            Some(CaptureSource::GameBar)
        );
        assert_eq!(
            classify_capture_source(
                Path::new(r"C:\Users\u\Videos\Hades\Hades.mp4"),
                &dirs
            ),
            Some(CaptureSource::Nvidia)
        );
    }

    #[test]
    #[ignore = "reads this PC's NVIDIA App settings"]
    fn live_nvidia_capture_dir() {
        eprintln!("{:?}", nvidia_capture_dir());
    }
}
