use crate::models::MediaGalleryItem;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

const PHOTO_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "avif"];
const CLIP_EXTS: &[&str] = &["mp4", "mkv", "webm", "mov", "m4v"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoEditParams {
    pub crop_x: Option<u32>,
    pub crop_y: Option<u32>,
    pub crop_width: Option<u32>,
    pub crop_height: Option<u32>,
    /// Range `-100..=100` (`0` = unchanged)
    pub brightness: i32,
    /// Range `-100.0..=100.0` (`0.0` = unchanged)
    pub contrast: f32,
}

/// The old private captures folder (still shown in the gallery).
pub fn captures_dir(app_data_dir: &Path) -> PathBuf {
    let dir = app_data_dir.join("captures");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// `Imagens\Friendo Screenshots` (or the folder chosen in Ajustes), one subfolder per game.
pub fn friendo_screenshots_root(custom: &str) -> PathBuf {
    let custom = custom.trim();
    let dir = if !custom.is_empty() {
        PathBuf::from(custom)
    } else if let Some(pics) = dirs::picture_dir() {
        pics.join("Friendo Screenshots")
    } else {
        crate::app_data_dir().join("Friendo Screenshots")
    };
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// A folder name Windows accepts for a game title ("Halo: MCC" → "Halo MCC").
pub fn game_folder_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() { ' ' } else { c })
        .collect();
    let name = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.trim_end_matches(['.', ' ']).to_string();
    if name.is_empty() {
        "Friendo Launcher".into()
    } else {
        name.chars().take(80).collect()
    }
}

/// `<root>\<game>`, created.
pub fn game_captures_dir(root: &Path, game_title: Option<&str>) -> PathBuf {
    let dir = root.join(game_folder_name(game_title.unwrap_or("")));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Copies captures made by other apps (Steam, Game Bar, NVIDIA) during a session into the
/// game's Friendo Screenshots folder. The originals stay where they were. Returns the copies.
pub fn copy_into_game_folder(root: &Path, game_title: &str, files: &[PathBuf]) -> Vec<PathBuf> {
    let dir = game_captures_dir(root, Some(game_title));
    let mut out = Vec::new();
    for src in files {
        if src.starts_with(root) {
            out.push(src.clone());
            continue;
        }
        let Some(name) = src.file_name() else { continue };
        let mut dest = dir.join(name);
        // Already copied (the clip watcher and the HUD can both see the same file).
        let same_size = |a: &Path, b: &Path| {
            matches!((std::fs::metadata(a), std::fs::metadata(b)), (Ok(x), Ok(y)) if x.len() == y.len())
        };
        if dest.exists() && same_size(src, &dest) {
            out.push(dest);
            continue;
        }
        if dest.exists() {
            let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("captura");
            let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("png");
            let ts = chrono::Local::now().format("%H%M%S%3f");
            dest = dir.join(format!("{stem}_{ts}.{ext}"));
        }
        if std::fs::copy(src, &dest).is_ok() {
            out.push(dest);
        }
    }
    out
}

/// Scans Friendo Launcher captures, Windows `Videos\Captures`, Steam `userdata\*\760\remote`,
/// NVIDIA Captures, `Pictures\Screenshots`, and user-specified directories into a unified gallery.
pub fn scan_media_gallery(app_data_dir: &Path, extra_dirs: &[PathBuf]) -> Vec<MediaGalleryItem> {
    scan_media_gallery_with_root(app_data_dir, None, extra_dirs)
}

/// Same, with Friendo Screenshots first: one album per game folder.
pub fn scan_media_gallery_with_root(
    app_data_dir: &Path,
    friendo_root: Option<&Path>,
    extra_dirs: &[PathBuf],
) -> Vec<MediaGalleryItem> {
    let mut sources: Vec<(PathBuf, String, bool)> = Vec::new();
    if let Some(root) = friendo_root {
        // Walk the tree once. The first directory below the root names the game.
        sources.push((root.to_path_buf(), "Friendo Screenshots".into(), false));
    }
    // With the captures folder (chosen in Ajustes, or Imagens\Friendo Screenshots), the
    // gallery shows only what is there: every capture and replay is copied into it.
    if friendo_root.is_none() {
        sources.push((captures_dir(app_data_dir), "Friendo Captures".into(), false));

        if let Some(video_dir) = dirs::video_dir() {
            sources.push((video_dir.join("Captures"), "Windows Captures".into(), false));
            sources.push((video_dir.join("NVIDIA"), "NVIDIA Captures".into(), false));
            sources.push((video_dir.join("Radeon ReLive"), "AMD Adrenalin".into(), false));
            // GeForce Experience / NVIDIA App also saves game folders directly under Videos
            if let Ok(rd) = std::fs::read_dir(&video_dir) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
                        if !name.eq_ignore_ascii_case("Captures")
                            && !name.eq_ignore_ascii_case("NVIDIA")
                            && !name.eq_ignore_ascii_case("Radeon ReLive")
                        {
                            sources.push((p, format!("Vídeos — {name}"), false));
                        }
                    }
                }
            }
        }

        if let Some(amd_custom) = super::replay::amd_custom_capture_dir() {
            sources.push((amd_custom, "AMD Adrenalin".into(), false));
        }

        if let Some(pic_dir) = dirs::picture_dir() {
            sources.push((pic_dir.join("Screenshots"), "Screenshots".into(), false));
            sources.push((pic_dir.join("Radeon ReLive"), "AMD Adrenalin".into(), false));
        }

        // Steam userdata\*\760\remote
        for steam_root in candidate_steam_roots() {
            let userdata = steam_root.join("userdata");
            if let Ok(users) = std::fs::read_dir(&userdata) {
                for u in users.flatten() {
                    let remote_dir = u.path().join("760").join("remote");
                    if remote_dir.exists() {
                        sources.push((remote_dir, "Steam Screenshots".into(), true));
                    }
                }
            }
        }

        for extra in extra_dirs {
            let label = extra
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Pasta Personalizada")
                .to_string();
            sources.push((extra.clone(), label, false));
        }
    }

    let mut items: Vec<MediaGalleryItem> = Vec::new();
    let mut seen_paths = std::collections::HashSet::<String>::new();

    for (dir, label, is_steam) in sources {
        if !dir.exists() {
            continue;
        }
        for entry in WalkDir::new(&dir).max_depth(5).into_iter().flatten() {
            let path = entry.path();
            if !entry.file_type().is_file() {
                continue;
            }
            if is_steam
                && path
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .map(|n| n.eq_ignore_ascii_case("thumbnails"))
                    .unwrap_or(false)
            {
                continue;
            }

            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_lowercase())
                .unwrap_or_default();
            let kind = if PHOTO_EXTS.contains(&ext.as_str()) {
                "photo"
            } else if CLIP_EXTS.contains(&ext.as_str()) {
                "clip"
            } else {
                continue;
            };

            let canonical_key = path.to_string_lossy().to_lowercase();
            if !seen_paths.insert(canonical_key) {
                continue;
            }

            let game_id = if is_steam {
                extract_steam_screenshot_appid(path).map(|id| format!("steam:{id}"))
            } else {
                None
            };

            let folder = friendo_root.and_then(|r|path.strip_prefix(r).ok())
                .and_then(|p|p.parent()?.components().next())
                .and_then(|part|part.as_os_str().to_str()).unwrap_or(&label);
            if let Ok(item) = build_gallery_item(path, kind, folder, game_id) {
                items.push(item);
            }
        }
    }

    items.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    items
}

/// Restrict preview requests to the configured capture tree, even through junctions.
pub fn checked_capture(root: &Path, source: &Path) -> Result<PathBuf> {
    use std::path::{Component, Prefix};
    if !matches!(source.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))) {
        bail!("{}", crate::i18n::msg("err.capture.local_only"));
    }
    let file = source.canonicalize()?;
    let ext = file.extension().and_then(|e|e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if !file.starts_with(root.canonicalize()?) || !file.is_file()
        || !(PHOTO_EXTS.contains(&ext.as_str()) || CLIP_EXTS.contains(&ext.as_str())) {
        bail!("{}", crate::i18n::msg("err.capture.outside_gallery"));
    }
    Ok(file)
}

/// Steam install folders (for the `userdata` screenshot folders).
pub fn steam_roots() -> Vec<PathBuf> {
    candidate_steam_roots()
}

fn candidate_steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(p) = read_steam_path_reg() {
        roots.push(p);
    }
    let default_root = PathBuf::from(r"C:\Program Files (x86)\Steam");
    if !roots.contains(&default_root) && default_root.exists() {
        roots.push(default_root);
    }
    roots
}

#[cfg(windows)]
fn read_steam_path_reg() -> Option<PathBuf> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
        REG_VALUE_TYPE,
    };

    let subkey: Vec<u16> = r"Software\Valve\Steam"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let val_name: Vec<u16> = "SteamPath"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut hkey = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
    } != ERROR_SUCCESS
    {
        return None;
    }
    let mut size: u32 = 0;
    let mut ty = REG_VALUE_TYPE::default();
    if unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut ty),
            None,
            Some(&mut size),
        )
    } != ERROR_SUCCESS
        || size == 0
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
            PCWSTR(val_name.as_ptr()),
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
    let s = String::from_utf16_lossy(&buf[..len]);
    Some(PathBuf::from(s.trim()))
}

#[cfg(not(windows))]
fn read_steam_path_reg() -> Option<PathBuf> {
    None
}

fn extract_steam_screenshot_appid(path: &Path) -> Option<String> {
    let components: Vec<String> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    for i in 0..components.len() {
        if components[i].eq_ignore_ascii_case("remote") {
            if let Some(appid) = components.get(i + 1) {
                if appid.chars().all(|c| c.is_ascii_digit()) {
                    return Some(appid.clone());
                }
            }
        }
    }
    None
}

pub fn build_gallery_item(
    path: &Path,
    kind: &str,
    folder_label: &str,
    game_id: Option<String>,
) -> Result<MediaGalleryItem> {
    let meta = std::fs::metadata(path)?;
    let size_bytes = meta.len();
    let created_at = meta
        .modified()
        .or_else(|_| meta.created())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());

    let title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Captura")
        .to_string();
    let file_path = path.to_string_lossy().to_string();
    let id = format!(
        "media_{}",
        crc32fast::hash(file_path.to_lowercase().as_bytes())
    );

    Ok(MediaGalleryItem {
        id,
        kind: kind.to_string(),
        title,
        file_path,
        folder_label: folder_label.to_string(),
        game_id,
        favorite: false,
        created_at,
        size_bytes,
    })
}

/// Raw pixels held in RAM between the instant screen grab (~15-40 ms) and the
/// background disk encode (AVIF HDR10 or fast PNG).
#[derive(Debug)]
pub enum CapturedFrame {
    Hdr16(super::hdr::HdrFrame),
    SdrBgra {
        width: u32,
        height: u32,
        bgra: Vec<u8>,
    },
}

fn in_flight_stems() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static IN_FLIGHT: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()))
}

/// RAII reservation keeping a screenshot filename stem claimed until the background
/// save finishes (or is dropped on cancellation/error), preventing collisions even
/// when captures for different games interleave within the same second.
#[derive(Debug)]
pub struct ShotStemReservation {
    key: String,
}

impl Drop for ShotStemReservation {
    fn drop(&mut self) {
        let mut guard = in_flight_stems().lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(&self.key);
    }
}

/// A captured screenshot frame ready to be encoded and saved to disk asynchronously.
#[derive(Debug)]
pub struct PreparedScreenshot {
    pub dir: PathBuf,
    pub base_stem: String,
    pub label: String,
    pub game_id: Option<String>,
    pub frame: CapturedFrame,
    #[allow(dead_code)]
    reservation: Option<ShotStemReservation>,
}

impl PreparedScreenshot {
    pub fn is_hdr(&self) -> bool {
        matches!(self.frame, CapturedFrame::Hdr16(_))
    }
}

/// Reserves a unique filename stem inside `dir` and keeps it reserved until the
/// returned `ShotStemReservation` is dropped after the file is written to disk.
fn reserve_unique_shot_stem(dir: &Path, label: &str) -> (String, ShotStemReservation) {
    let ts = chrono::Local::now().format("%Y-%m-%d %H-%M-%S").to_string();
    let ms = chrono::Local::now().format("%3f").to_string();
    let base = format!("{label} {ts}");
    let dir_key = dir.to_string_lossy().to_lowercase();

    let mut guard = in_flight_stems().lock().unwrap_or_else(|e| e.into_inner());
    let mut seq = 0u32;
    loop {
        let candidate = if seq == 0 {
            base.clone()
        } else {
            format!("{base}-{ms}-{seq}")
        };
        let key = format!("{dir_key}|{}", candidate.to_lowercase());
        let exists = guard.contains(&key)
            || dir.join(format!("{candidate}.png")).exists()
            || dir.join(format!("{candidate}.avif")).exists();
        if !exists {
            guard.insert(key.clone());
            return (candidate, ShotStemReservation { key });
        }
        seq = seq.saturating_add(1);
    }
}

/// Step 1 (fast, ~15-40 ms): grabs the current primary display into RAM so the
/// launcher can show the capture notification immediately without waiting on
/// AVIF or PNG encoding.
pub fn grab_screenshot_frame(
    friendo_root: &Path,
    game_id: Option<&str>,
    game_title: Option<&str>,
) -> Result<PreparedScreenshot> {
    let label = game_folder_name(game_title.unwrap_or(""));
    let dir = game_captures_dir(friendo_root, game_title);
    let (base_stem, reservation) = reserve_unique_shot_stem(&dir, &label);

    let frame = match super::hdr::grab_dxgi_frame() {
        Some(super::hdr::DxgiFrame::Hdr16(hdr)) => CapturedFrame::Hdr16(hdr),
        Some(super::hdr::DxgiFrame::SdrBgra {
            width,
            height,
            bgra,
        }) => CapturedFrame::SdrBgra {
            width,
            height,
            bgra,
        },
        None => {
            let (width, height, bgra) = capture_primary_screen_bgra()?;
            CapturedFrame::SdrBgra {
                width,
                height,
                bgra,
            }
        }
    };

    Ok(PreparedScreenshot {
        dir,
        base_stem,
        label,
        game_id: game_id.map(|s| s.to_string()),
        frame,
        reservation: Some(reservation),
    })
}

fn write_rgba_png_atomic(out_path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    let parent = out_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let tmp_path = parent.join(format!(".friendo-{}.tmp.png", uuid::Uuid::new_v4()));
    let write_res: Result<()> = (|| {
        let file = std::fs::File::create(&tmp_path).context("falha ao criar screenshot PNG")?;
        let encoder = image::codecs::png::PngEncoder::new_with_quality(
            std::io::BufWriter::new(file),
            image::codecs::png::CompressionType::Fast,
            image::codecs::png::FilterType::Sub,
        );
        image::ImageEncoder::write_image(
            encoder,
            rgba,
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )
        .context("falha ao salvar screenshot PNG")?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp_path, out_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(anyhow::Error::new(e).context("falha ao finalizar screenshot PNG"));
    }
    Ok(())
}

/// Step 2 (background): encodes the grabbed frame to HDR10 AVIF (falling back to
/// tone-mapped PNG if `ffmpeg` is unavailable) or fast lossless PNG via atomic rename.
pub fn save_prepared_screenshot(prepared: PreparedScreenshot) -> Result<MediaGalleryItem> {
    let PreparedScreenshot {
        dir,
        base_stem,
        label,
        game_id,
        frame,
        reservation: _reservation,
    } = prepared;
    let png_path = dir.join(format!("{base_stem}.png"));
    let avif_path = dir.join(format!("{base_stem}.avif"));

    let final_path = match frame {
        CapturedFrame::Hdr16(hdr_frame) => {
            if super::hdr::save_hdr_avif(&hdr_frame, &avif_path).is_ok() {
                avif_path
            } else {
                let rgba = super::hdr::tonemap_hdr_to_rgba8(&hdr_frame)?;
                write_rgba_png_atomic(
                    &png_path,
                    hdr_frame.width as u32,
                    hdr_frame.height as u32,
                    &rgba,
                )?;
                png_path
            }
        }
        CapturedFrame::SdrBgra {
            width,
            height,
            mut bgra,
        } => {
            for px in bgra.chunks_exact_mut(4) {
                px.swap(0, 2);
                px[3] = 255;
            }
            write_rgba_png_atomic(&png_path, width, height, &bgra)?;
            png_path
        }
    };

    build_gallery_item(&final_path, "photo", &label, game_id)
}

/// HDR10 AVIF on compatible outputs, lossless PNG otherwise.
pub fn capture_screenshot(
    friendo_root: &Path,
    game_id: Option<&str>,
    game_title: Option<&str>,
) -> Result<MediaGalleryItem> {
    let prepared = grab_screenshot_frame(friendo_root, game_id, game_title)?;
    save_prepared_screenshot(prepared)
}

#[cfg(windows)]
fn capture_primary_screen_bgra() -> Result<(u32, u32, Vec<u8>)> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        HGDIOBJ, RGBQUAD, SRCCOPY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

    unsafe {
        let width = GetSystemMetrics(SM_CXSCREEN);
        let height = GetSystemMetrics(SM_CYSCREEN);
        if width <= 0 || height <= 0 {
            bail!("dimensões de tela inválidas ({width}x{height})");
        }

        let screen_dc = GetDC(HWND::default());
        if screen_dc.is_invalid() {
            bail!("GetDC retornou HDC inválido");
        }

        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(HWND::default(), screen_dc);
            bail!("CreateCompatibleDC falhou");
        }

        let bitmap = CreateCompatibleBitmap(screen_dc, width, height);
        if bitmap.is_invalid() {
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(HWND::default(), screen_dc);
            bail!("CreateCompatibleBitmap falhou");
        }

        let old_obj = SelectObject(mem_dc, HGDIOBJ(bitmap.0));
        let blit_res = BitBlt(mem_dc, 0, 0, width, height, screen_dc, 0, 0, SRCCOPY);

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD::default()],
        };

        let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
        let lines = if blit_res.is_ok() {
            GetDIBits(
                mem_dc,
                bitmap,
                0,
                height as u32,
                Some(bgra.as_mut_ptr() as *mut core::ffi::c_void),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        let _ = SelectObject(mem_dc, old_obj);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(HWND::default(), screen_dc);

        blit_res.map_err(|e| anyhow::anyhow!("BitBlt falhou: {e}"))?;
        if lines == 0 {
            bail!("GetDIBits não retornou linhas da captura");
        }

        Ok((width as u32, height as u32, bgra))
    }
}

#[cfg(not(windows))]
fn capture_primary_screen_bgra() -> Result<(u32, u32, Vec<u8>)> {
    bail!("{}", crate::i18n::msg("err.capture.windows_only"));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayEncoder {
    Nvenc,
    Amf,
    Qsv,
    X264,
}

impl ReplayEncoder {
    pub const CASCADE: [Self; 4] = [Self::Nvenc, Self::Amf, Self::Qsv, Self::X264];

    fn extra_timeout_secs(self) -> u32 {
        match self {
            Self::X264 => 30,
            _ => 20,
        }
    }
}

/// Builds the ffmpeg argument list for `save_instant_replay` using hardware-safe
/// encoder options verified on FFmpeg (`h264_nvenc`, `h264_amf`, `h264_qsv`, `libx264`).
pub fn build_replay_ffmpeg_args(encoder: ReplayEncoder, secs: &str, out_path: &str) -> Vec<String> {
    let mut args: Vec<String> = [
        "-y",
        "-f",
        "gdigrab",
        "-framerate",
        "30",
        "-t",
        secs,
        "-i",
        "desktop",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();

    let codec_args: &[&str] = match encoder {
        ReplayEncoder::Nvenc => &[
            "-c:v",
            "h264_nvenc",
            "-preset",
            "p4",
            "-pix_fmt",
            "yuv420p",
        ],
        ReplayEncoder::Amf => &[
            "-c:v",
            "h264_amf",
            "-quality",
            "speed",
            "-rc",
            "cqp",
            "-qp_i",
            "23",
            "-qp_p",
            "23",
            "-qp_b",
            "23",
            "-pix_fmt",
            "nv12",
        ],
        ReplayEncoder::Qsv => &[
            "-c:v",
            "h264_qsv",
            "-preset",
            "veryfast",
            "-global_quality",
            "23",
            "-pix_fmt",
            "nv12",
        ],
        ReplayEncoder::X264 => &[
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "23",
            "-pix_fmt",
            "yuv420p",
        ],
    };
    args.extend(codec_args.iter().map(|s| (*s).to_string()));
    args.push(out_path.to_string());
    args
}

/// Captures a real MP4 clip using `ffmpeg` (`gdigrab`), cascading through hardware
/// encoders (`h264_nvenc` → `h264_amf` → `h264_qsv`) with automatic `libx264` fallback.
pub async fn save_instant_replay(
    app_data_dir: &Path,
    duration_sec: u32,
    game_id: Option<&str>,
) -> Result<MediaGalleryItem> {
    let secs = duration_sec.clamp(3, 120);
    let dir = captures_dir(app_data_dir);
    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let out_path = dir.join(format!("clip_{ts}_{secs}s.mp4"));
    let out_str = out_path.to_string_lossy().to_string();
    let secs_str = secs.to_string();
    let ffmpeg_exe = super::game_stream::find_voice_tools()
        .0
        .unwrap_or_else(|| PathBuf::from("ffmpeg"));

    let mut encoded = false;
    for encoder in ReplayEncoder::CASCADE {
        let args = build_replay_ffmpeg_args(encoder, &secs_str, &out_str);
        if run_ffmpeg_capture(&ffmpeg_exe, &args, secs + encoder.extra_timeout_secs()).await
            && std::fs::metadata(&out_path).map(|m| m.len() > 0).unwrap_or(false)
        {
            encoded = true;
            break;
        }
    }

    if !encoded {
        let _ = std::fs::remove_file(&out_path);
        bail!("{}", crate::i18n::msg("err.capture.ffmpeg_clip_failed"));
    }

    build_gallery_item(
        &out_path,
        "clip",
        "Friendo Captures",
        game_id.map(|s| s.to_string()),
    )
}

async fn run_ffmpeg_capture(ffmpeg_exe: &Path, args: &[String], timeout_secs: u32) -> bool {
    let mut cmd = tokio::process::Command::new(ffmpeg_exe);
    cmd.args(args).kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match tokio::time::timeout(
        std::time::Duration::from_secs(timeout_secs as u64),
        cmd.output(),
    )
    .await
    {
        Ok(Ok(out)) => out.status.success(),
        _ => false,
    }
}

/// Non-destructive photo editor: crops and adjusts brightness/contrast via `image` crate
/// and writes a NEW edited PNG copy without ever mutating the original image.
pub fn edit_photo_copy(
    source_path: &Path,
    output_dir: &Path,
    params: &PhotoEditParams,
) -> Result<MediaGalleryItem> {
    std::fs::create_dir_all(output_dir)?;
    let mut img = image::open(source_path)
        .with_context(|| format!("não foi possível abrir imagem {}", source_path.display()))?;

    let (orig_w, orig_h) = (img.width(), img.height());
    if let (Some(cw), Some(ch)) = (params.crop_width, params.crop_height) {
        if cw > 0 && ch > 0 && orig_w > 0 && orig_h > 0 {
            let cx = params.crop_x.unwrap_or(0).min(orig_w.saturating_sub(1));
            let cy = params.crop_y.unwrap_or(0).min(orig_h.saturating_sub(1));
            let clamped_w = cw.min(orig_w - cx).max(1);
            let clamped_h = ch.min(orig_h - cy).max(1);
            img = img.crop_imm(cx, cy, clamped_w, clamped_h);
        }
    }

    if params.brightness != 0 {
        img = img.brighten(params.brightness.clamp(-100, 100));
    }
    if params.contrast.abs() > f32::EPSILON {
        img = img.adjust_contrast(params.contrast.clamp(-100.0, 100.0));
    }

    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("foto");
    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S_%3f");
    let out_path = output_dir.join(format!("{stem}_edit_{ts}.png"));
    img.save(&out_path)
        .context("falha ao salvar cópia editada da foto")?;

    build_gallery_item(&out_path, "photo", "Friendo Captures", None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_destructive_photo_editor_crops_and_preserves_original() {
        let tmp = std::env::temp_dir().join(format!("friendo_photo_edit_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let src = tmp.join("sample.png");
        let img = image::RgbaImage::from_pixel(64, 48, image::Rgba([80, 120, 160, 255]));
        img.save(&src).unwrap();

        let edited = edit_photo_copy(
            &src,
            &tmp,
            &PhotoEditParams {
                crop_x: Some(10),
                crop_y: Some(8),
                crop_width: Some(32),
                crop_height: Some(24),
                brightness: 15,
                contrast: 10.0,
            },
        )
        .unwrap();

        let out_path = PathBuf::from(&edited.file_path);
        assert_ne!(out_path, src);
        assert!(src.exists());
        assert!(out_path.exists());

        let reloaded = image::open(&out_path).unwrap();
        assert_eq!(reloaded.width(), 32);
        assert_eq!(reloaded.height(), 24);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn steam_screenshot_appid_extraction() {
        let p = Path::new(r"C:\Program Files (x86)\Steam\userdata\28407232\760\remote\730\screenshots\20261202_1.jpg");
        assert_eq!(extract_steam_screenshot_appid(p).as_deref(), Some("730"));
    }

    #[test]
    fn replay_ffmpeg_encoder_cascade_uses_valid_flags_per_vendor() {
        assert_eq!(
            ReplayEncoder::CASCADE,
            [
                ReplayEncoder::Nvenc,
                ReplayEncoder::Amf,
                ReplayEncoder::Qsv,
                ReplayEncoder::X264
            ]
        );
        let amf = build_replay_ffmpeg_args(ReplayEncoder::Amf, "15", "out.mp4");
        assert!(amf.contains(&"h264_amf".to_string()));
        assert!(amf.contains(&"nv12".to_string()));
        assert!(amf.contains(&"-rc".to_string()));
        assert!(!amf.contains(&"-crf".to_string()));
        assert!(!amf.contains(&"-global_quality".to_string()));

        let qsv = build_replay_ffmpeg_args(ReplayEncoder::Qsv, "15", "out.mp4");
        assert!(qsv.contains(&"h264_qsv".to_string()));
        assert!(qsv.contains(&"-global_quality".to_string()));
        assert!(qsv.contains(&"nv12".to_string()));
        assert!(!qsv.contains(&"-crf".to_string()));
        assert!(!qsv.contains(&"-rc".to_string()));
    }
}

#[cfg(test)]
mod friendo_screenshots_tests {
    use super::*;

    #[test]
    fn game_titles_become_valid_folder_names() {
        assert_eq!(game_folder_name("Halo: The Master Chief Collection"), "Halo The Master Chief Collection");
        assert_eq!(game_folder_name("Who? / What*"), "Who What");
        assert_eq!(game_folder_name("   "), "Friendo Launcher");
        assert_eq!(game_folder_name("Game..."), "Game");
    }

    #[test]
    fn rapid_consecutive_and_interleaved_shots_reserve_distinct_stems() {
        let dir_a = std::env::temp_dir().join(format!("friendo-stems-a-{}", uuid::Uuid::new_v4()));
        let dir_b = std::env::temp_dir().join(format!("friendo-stems-b-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::create_dir_all(&dir_b).unwrap();
        let (a1, _res_a1) = reserve_unique_shot_stem(&dir_a, "Jogo A");
        let (_b1, _res_b1) = reserve_unique_shot_stem(&dir_b, "Jogo B");
        let (a2, _res_a2) = reserve_unique_shot_stem(&dir_a, "Jogo A");
        let _ = std::fs::remove_dir_all(&dir_a);
        let _ = std::fs::remove_dir_all(&dir_b);
        assert_ne!(a1, a2, "interleaved shots for the same game must never collide");
    }

    #[test]
    fn save_prepared_sdr_bgra_writes_opaque_png_atomically() {
        let dir = std::env::temp_dir().join(format!("friendo-save-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let bgra = vec![10, 20, 200, 0].repeat(4);
        let prepared = PreparedScreenshot {
            dir: dir.clone(),
            base_stem: "Jogo 2026-12-14 18-00-00".into(),
            label: "Jogo".into(),
            game_id: Some("steam:1".into()),
            frame: CapturedFrame::SdrBgra {
                width: 2,
                height: 2,
                bgra,
            },
            reservation: None,
        };
        let item = save_prepared_screenshot(prepared).unwrap();
        let saved = PathBuf::from(&item.file_path);
        assert!(saved.is_file());
        let img = image::open(&saved).unwrap().to_rgba8();
        assert_eq!(img.get_pixel(0, 0).0, [200, 20, 10, 255]);
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_captures_are_copied_into_the_game_folder() {
        let base = std::env::temp_dir().join(format!("friendo_shots_{}", uuid::Uuid::new_v4()));
        let root = base.join("Friendo Screenshots");
        let elsewhere = base.join("Steam");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let shot = elsewhere.join("20261207_1.jpg");
        std::fs::write(&shot, b"jpg").unwrap();
        let copies = copy_into_game_folder(&root, "Species: Unknown", &[shot.clone()]);
        assert_eq!(copies, vec![root.join("Species Unknown").join("20261207_1.jpg")]);
        assert!(shot.exists(), "the original stays where Steam put it");
        // The same file again (the clip watcher and the HUD both see it) is not copied twice.
        let again = copy_into_game_folder(&root, "Species: Unknown", &[shot.clone()]);
        assert_eq!(again, copies);
        // Another file with the same name does not overwrite the first.
        let other_dir = base.join("Outro");
        std::fs::create_dir_all(&other_dir).unwrap();
        let other = other_dir.join("20261207_1.jpg");
        std::fs::write(&other, b"outra imagem").unwrap();
        let third = copy_into_game_folder(&root, "Species: Unknown", &[other]);
        assert_ne!(third[0], copies[0]);
        assert!(third[0].exists());
        let _ = std::fs::remove_dir_all(base);
    }
}
