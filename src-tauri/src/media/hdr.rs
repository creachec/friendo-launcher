//! Windows advanced color (HDR10 scRGB) screenshot capture and AVIF encoding.
//!
//! Probes the primary display at capture time because toggling HDR in Windows
//! changes the output color space without restarting the launcher.
//! Captures directly via DXGI Desktop Duplication (`IDXGIOutput5::DuplicateOutput1`)
//! in ~20-40 ms warm (no `ffmpeg` subprocess needed to grab the frame), then encodes
//! to HDR10 PQ AVIF using `libsvtav1` (falling back to tiled `libaom-av1` or
//! pure-Rust tone-mapped PNG if `ffmpeg` is unavailable).

use anyhow::{ensure, Result};
use std::path::Path;

/// Raw 16-bit floating-point linear scRGB desktop frame (`DXGI_FORMAT_R16G16B16A16_FLOAT`).
#[derive(Debug)]
pub struct HdrFrame {
    pub width: usize,
    pub height: usize,
    /// Packed `RGBA16F` pixels (`width * height * 8` bytes, little-endian IEEE 754 binary16).
    pub rgba16: Vec<u8>,
}

/// Frame returned by native DXGI Desktop Duplication on an HDR output.
#[derive(Debug)]
pub enum DxgiFrame {
    Hdr16(HdrFrame),
    SdrBgra {
        width: u32,
        height: u32,
        bgra: Vec<u8>,
    },
}

/// Converts a single scRGB linear channel (`1.0` = 80 nits) into 8-bit sRGB with
/// gentle highlight roll-off so HDR screenshots never clip to washed-out white
/// when saved as SDR PNG fallback.
pub fn scrgb_channel_to_srgb8(linear: f32) -> u8 {
    if !linear.is_finite() || linear <= 0.0 {
        return 0;
    }
    // Map typical Windows SDR white (~200-240 nits -> scRGB ~2.5-3.0) smoothly
    // while compressing HDR highlights above 1.0 using an ACES-inspired filmic curve.
    let x = (linear / 2.5).max(0.0);
    let mapped = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
    let clamped = mapped.clamp(0.0, 1.0);
    let srgb = if clamped <= 0.0031308 {
        clamped * 12.92
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

/// Clockwise screen rotation reported by DXGI (`DXGI_MODE_ROTATION`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenRotation {
    Identity,
    Rotate90,
    Rotate180,
    Rotate270,
}

/// Rotates packed pixel rows (`bpp` bytes per pixel) from DXGI native surface
/// orientation (`src_w x src_h`) into desktop orientation.
/// Note: when Windows rotates a display clockwise by 90°, DXGI captures the
/// unrotated panel buffer so we rotate 270° (counter-clockwise 90°) to restore
/// upright desktop coordinates; for 270° clockwise display rotation we rotate
/// 90° clockwise; for 180° we rotate 180°.
pub fn orient_surface_pixels(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    bpp: usize,
    rotation: ScreenRotation,
) -> Result<(usize, usize, Vec<u8>)> {
    let expected = src_w
        .checked_mul(src_h)
        .and_then(|n| n.checked_mul(bpp))
        .unwrap_or(0);
    ensure!(expected > 0 && src.len() == expected, "buffer DXGI inválido");
    match rotation {
        ScreenRotation::Identity => Ok((src_w, src_h, src.to_vec())),
        ScreenRotation::Rotate180 => {
            let mut dst = vec![0u8; src.len()];
            for y in 0..src_h {
                for x in 0..src_w {
                    let s = (y * src_w + x) * bpp;
                    let dx = src_w - 1 - x;
                    let dy = src_h - 1 - y;
                    let d = (dy * src_w + dx) * bpp;
                    dst[d..d + bpp].copy_from_slice(&src[s..s + bpp]);
                }
            }
            Ok((src_w, src_h, dst))
        }
        ScreenRotation::Rotate90 => {
            // Desktop is rotated 90° CW -> surface is upright before CW turn,
            // map (x, y) -> (y, src_w - 1 - x) into (src_h x src_w).
            let dst_w = src_h;
            let dst_h = src_w;
            let mut dst = vec![0u8; src.len()];
            for y in 0..src_h {
                for x in 0..src_w {
                    let s = (y * src_w + x) * bpp;
                    let dx = y;
                    let dy = src_w - 1 - x;
                    let d = (dy * dst_w + dx) * bpp;
                    dst[d..d + bpp].copy_from_slice(&src[s..s + bpp]);
                }
            }
            Ok((dst_w, dst_h, dst))
        }
        ScreenRotation::Rotate270 => {
            // Desktop is rotated 270° CW -> map (x, y) -> (src_h - 1 - y, x) into (src_h x src_w).
            let dst_w = src_h;
            let dst_h = src_w;
            let mut dst = vec![0u8; src.len()];
            for y in 0..src_h {
                for x in 0..src_w {
                    let s = (y * src_w + x) * bpp;
                    let dx = src_h - 1 - y;
                    let dy = x;
                    let d = (dy * dst_w + dx) * bpp;
                    dst[d..d + bpp].copy_from_slice(&src[s..s + bpp]);
                }
            }
            Ok((dst_w, dst_h, dst))
        }
    }
}

/// Pure-Rust HDR16 scRGB -> opaque RGBA8 tone-mapping fallback (used only when
/// `ffmpeg` AVIF encoding is unavailable or fails).
pub fn tonemap_hdr_to_rgba8(frame: &HdrFrame) -> Result<Vec<u8>> {
    let expected = frame
        .width
        .checked_mul(frame.height)
        .and_then(|n| n.checked_mul(8))
        .unwrap_or(0);
    ensure!(
        expected > 0 && frame.rgba16.len() == expected,
        "quadro HDR incompleto"
    );
    let mut out = Vec::with_capacity(frame.width * frame.height * 4);
    for px in frame.rgba16.chunks_exact(8) {
        let r = half::f16::from_le_bytes([px[0], px[1]]).to_f32();
        let g = half::f16::from_le_bytes([px[2], px[3]]).to_f32();
        let b = half::f16::from_le_bytes([px[4], px[5]]).to_f32();
        out.push(scrgb_channel_to_srgb8(r));
        out.push(scrgb_channel_to_srgb8(g));
        out.push(scrgb_channel_to_srgb8(b));
        out.push(255);
    }
    Ok(out)
}

#[cfg(windows)]
mod windows_capture {
    use super::{orient_surface_pixels, DxgiFrame, HdrFrame, ScreenRotation};
    use anyhow::{anyhow, bail, ensure, Context, Result};
    use std::io::{BufWriter, Write};
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    use windows::core::Interface;
    use windows::Win32::Foundation::{HMODULE, LUID};
    use windows::Win32::Graphics::Direct3D::{
        D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
    };
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
        D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
        D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    };
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT_B8G8R8A8_UNORM,
        DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_MODE_ROTATION_ROTATE180,
        DXGI_MODE_ROTATION_ROTATE270, DXGI_MODE_ROTATION_ROTATE90, DXGI_SAMPLE_DESC,
    };
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput5, IDXGIOutput6,
        IDXGIOutputDuplication, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DXGI_GRAB_BUDGET: Duration = Duration::from_millis(180);
    const ENCODE_TIMEOUT: Duration = Duration::from_secs(10);

    /// Remembers whether this system's ffmpeg ships `libsvtav1` (4x faster than `libaom-av1`).
    static SVT_AV1_AVAILABLE: AtomicBool = AtomicBool::new(true);

    struct PrimaryHdrOutput {
        adapter: IDXGIAdapter1,
        adapter_luid: (u32, i32),
        output: IDXGIOutput6,
        width: usize,
        height: usize,
        rotation: ScreenRotation,
    }

    struct CachedD3d11 {
        luid: (u32, i32),
        device: ID3D11Device,
        ctx: ID3D11DeviceContext,
    }
    // SAFETY: ID3D11Device and its immediate ID3D11DeviceContext are only ever
    // accessed while holding the Mutex guard in `with_d3d11`.
    unsafe impl Send for CachedD3d11 {}

    fn d3d11_cache() -> &'static Mutex<Option<CachedD3d11>> {
        static CACHE: OnceLock<Mutex<Option<CachedD3d11>>> = OnceLock::new();
        CACHE.get_or_init(|| Mutex::new(None))
    }

    fn with_d3d11<T>(
        adapter: &IDXGIAdapter1,
        luid: (u32, i32),
        f: impl FnOnce(&ID3D11Device, &ID3D11DeviceContext) -> Result<T>,
    ) -> Result<T> {
        let mut guard = d3d11_cache()
            .lock()
            .map_err(|_| anyhow!("lock D3D11 corrompido"))?;
        let need_create = match guard.as_ref() {
            Some(cached) => {
                cached.luid != luid || unsafe { cached.device.GetDeviceRemovedReason() }.is_err()
            }
            None => true,
        };
        if need_create {
            *guard = None;
            let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            let mut device: Option<ID3D11Device> = None;
            let mut ctx: Option<ID3D11DeviceContext> = None;
            unsafe {
                D3D11CreateDevice(
                    adapter,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&feature_levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut ctx),
                )
                .context("D3D11CreateDevice falhou")?;
            }
            let device = device.ok_or_else(|| anyhow!("ID3D11Device nulo"))?;
            let ctx = ctx.ok_or_else(|| anyhow!("ID3D11DeviceContext nulo"))?;
            *guard = Some(CachedD3d11 { luid, device, ctx });
        }
        let cached = guard.as_ref().ok_or_else(|| anyhow!("cache D3D11 vazio"))?;
        f(&cached.device, &cached.ctx)
    }

    /// Temporarily switches the calling thread to `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`
    /// (`-4`), which Windows requires for `IDXGIOutput5::DuplicateOutput1` to succeed.
    struct ThreadDpiGuard {
        prev: isize,
        set_fn: Option<unsafe extern "system" fn(isize) -> isize>,
    }

    impl ThreadDpiGuard {
        fn enter_per_monitor_v2() -> Self {
            use windows::core::s;
            use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
            const PER_MONITOR_AWARE_V2: isize = -4;
            unsafe {
                let Ok(user32) = GetModuleHandleA(s!("user32.dll")) else {
                    return Self {
                        prev: 0,
                        set_fn: None,
                    };
                };
                let Some(proc) = GetProcAddress(user32, s!("SetThreadDpiAwarenessContext")) else {
                    return Self {
                        prev: 0,
                        set_fn: None,
                    };
                };
                let set_fn: unsafe extern "system" fn(isize) -> isize = std::mem::transmute(proc);
                let prev = set_fn(PER_MONITOR_AWARE_V2);
                Self {
                    prev,
                    set_fn: Some(set_fn),
                }
            }
        }
    }

    impl Drop for ThreadDpiGuard {
        fn drop(&mut self) {
            if let (Some(set_fn), prev) = (self.set_fn, self.prev) {
                if prev != 0 {
                    unsafe {
                        let _ = set_fn(prev);
                    }
                }
            }
        }
    }

    /// Finds the primary desktop output (`left == 0 && top == 0`) if it is currently
    /// running in HDR10 / scRGB advanced color mode.
    fn find_primary_hdr_output() -> Option<PrimaryHdrOutput> {
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            let mut adapter_idx = 0u32;
            while let Ok(adapter) = factory.EnumAdapters1(adapter_idx) {
                adapter_idx += 1;
                let mut out_idx = 0u32;
                while let Ok(raw_out) = adapter.EnumOutputs(out_idx) {
                    out_idx += 1;
                    let Ok(output) = raw_out.cast::<IDXGIOutput6>() else {
                        continue;
                    };
                    let Ok(desc) = output.GetDesc1() else {
                        continue;
                    };
                    let r = desc.DesktopCoordinates;
                    if !desc.AttachedToDesktop.as_bool() || r.left != 0 || r.top != 0 {
                        continue;
                    }
                    if desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
                        && r.right > 0
                        && r.bottom > 0
                    {
                        let luid: LUID = adapter
                            .GetDesc1()
                            .map(|d| d.AdapterLuid)
                            .unwrap_or_default();
                        let rotation = match desc.Rotation {
                            DXGI_MODE_ROTATION_ROTATE90 => ScreenRotation::Rotate90,
                            DXGI_MODE_ROTATION_ROTATE180 => ScreenRotation::Rotate180,
                            DXGI_MODE_ROTATION_ROTATE270 => ScreenRotation::Rotate270,
                            _ => ScreenRotation::Identity,
                        };
                        return Some(PrimaryHdrOutput {
                            adapter,
                            adapter_luid: (luid.LowPart, luid.HighPart),
                            output,
                            width: r.right as usize,
                            height: r.bottom as usize,
                            rotation,
                        });
                    }
                    return None;
                }
            }
            None
        }
    }

    pub(super) fn primary_hdr_active() -> bool {
        find_primary_hdr_output().is_some()
    }

    /// Pre-warms the cached D3D11 device on HDR systems so even the very first
    /// screenshot of a session completes in ~20-40 ms instead of paying the cold
    /// GPU driver load (~700-900 ms). Never holds a Desktop Duplication session.
    pub(super) fn warm_up() {
        let _dpi = ThreadDpiGuard::enter_per_monitor_v2();
        let Some(primary) = find_primary_hdr_output() else {
            return;
        };
        let _ = with_d3d11(&primary.adapter, primary.adapter_luid, |_, _| Ok(()));
    }

    struct ReleaseFrameGuard<'a>(&'a IDXGIOutputDuplication);
    impl Drop for ReleaseFrameGuard<'_> {
        fn drop(&mut self) {
            unsafe {
                let _ = self.0.ReleaseFrame();
            }
        }
    }

    struct UnmapGuard<'a>(&'a ID3D11DeviceContext, &'a ID3D11Texture2D);
    impl Drop for UnmapGuard<'_> {
        fn drop(&mut self) {
            unsafe {
                self.0.Unmap(self.1, 0);
            }
        }
    }

    fn copy_texture(
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        src: &ID3D11Texture2D,
        desktop_w: usize,
        desktop_h: usize,
        rotation: ScreenRotation,
    ) -> Result<DxgiFrame> {
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            src.GetDesc(&mut desc);
            let bpp: usize = match desc.Format {
                DXGI_FORMAT_R16G16B16A16_FLOAT => 8,
                DXGI_FORMAT_B8G8R8A8_UNORM => 4,
                other => bail!("formato DXGI inesperado: {:?}", other),
            };
            let w = desc.Width as usize;
            let h = desc.Height as usize;
            let (expected_surf_w, expected_surf_h) = match rotation {
                ScreenRotation::Rotate90 | ScreenRotation::Rotate270 => (desktop_h, desktop_w),
                ScreenRotation::Identity | ScreenRotation::Rotate180 => (desktop_w, desktop_h),
            };
            // Some Windows drivers already deliver rotated desktop dimensions on the surface;
            // only apply pixel rotation when the surface matches native (unrotated) dimensions.
            let apply_rotation = if w == expected_surf_w && h == expected_surf_h {
                rotation
            } else if w == desktop_w && h == desktop_h {
                ScreenRotation::Identity
            } else {
                bail!(
                    "dimensões DXGI divergentes ({w}x{h} != {expected_surf_w}x{expected_surf_h} / {desktop_w}x{desktop_h})"
                );
            };
            ensure!(w > 0 && h > 0, "dimensões DXGI vazias");

            let staging_desc = D3D11_TEXTURE2D_DESC {
                Width: desc.Width,
                Height: desc.Height,
                MipLevels: 1,
                ArraySize: 1,
                Format: desc.Format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut staging: Option<ID3D11Texture2D> = None;
            device
                .CreateTexture2D(&staging_desc, None, Some(&mut staging))
                .context("CreateTexture2D staging falhou")?;
            let staging = staging.ok_or_else(|| anyhow!("staging texture nula"))?;

            ctx.CopyResource(&staging, src);

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .context("Map da textura staging falhou")?;
            let _unmap = UnmapGuard(ctx, &staging);

            let row_bytes = w
                .checked_mul(bpp)
                .ok_or_else(|| anyhow!("overflow de largura"))?;
            let row_pitch = mapped.RowPitch as usize;
            ensure!(row_pitch >= row_bytes, "RowPitch menor que row_bytes");
            ensure!(!mapped.pData.is_null(), "pData nulo");

            let mut raw = vec![0u8; row_bytes * h];
            let src_base = mapped.pData as *const u8;
            for y in 0..h {
                std::ptr::copy_nonoverlapping(
                    src_base.add(y * row_pitch),
                    raw.as_mut_ptr().add(y * row_bytes),
                    row_bytes,
                );
            }
            drop(_unmap);

            let (out_w, out_h, out) = if apply_rotation == ScreenRotation::Identity {
                (w, h, raw)
            } else {
                orient_surface_pixels(&raw, w, h, bpp, apply_rotation)?
            };

            if bpp == 8 {
                Ok(DxgiFrame::Hdr16(HdrFrame {
                    width: out_w,
                    height: out_h,
                    rgba16: out,
                }))
            } else {
                Ok(DxgiFrame::SdrBgra {
                    width: out_w as u32,
                    height: out_h as u32,
                    bgra: out,
                })
            }
        }
    }

    fn frame_has_non_zero_pixels(frame: &DxgiFrame) -> bool {
        let (buf, stride, check_len) = match frame {
            DxgiFrame::Hdr16(h) => (&h.rgba16[..], 8usize, 6usize),
            DxgiFrame::SdrBgra { bgra, .. } => (&bgra[..], 4usize, 3usize),
        };
        let total_px = buf.len() / stride;
        if total_px == 0 {
            return false;
        }
        let step = (total_px / 512).max(1);
        for i in (0..total_px).step_by(step) {
            let off = i * stride;
            if buf[off..off + check_len].iter().any(|&b| b != 0) {
                return true;
            }
        }
        false
    }

    /// Captures a single frame directly from the primary HDR display via DXGI
    /// Desktop Duplication (`~20-40 ms` warm), bounded by `DXGI_GRAB_BUDGET` (180 ms)
    /// so fullscreen exclusive games never stall for seconds.
    pub(super) fn grab_dxgi_frame() -> Option<DxgiFrame> {
        let t0 = Instant::now();
        let _dpi = ThreadDpiGuard::enter_per_monitor_v2();
        let primary = find_primary_hdr_output()?;

        let res = with_d3d11(&primary.adapter, primary.adapter_luid, |device, ctx| {
            let output5: IDXGIOutput5 = primary
                .output
                .cast()
                .context("IDXGIOutput5 indisponível")?;
            let formats = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_B8G8R8A8_UNORM];
            let dup = unsafe { output5.DuplicateOutput1(device, 0, &formats) }
                .context("DuplicateOutput1 falhou")?;

            let deadline = Instant::now() + DXGI_GRAB_BUDGET;
            let mut fallback_initial: Option<DxgiFrame> = None;

            for attempt in 0..4 {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break;
                }
                let wait_ms = remaining.as_millis().min(60) as u32;
                let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
                let mut res = None;
                let acquire = unsafe { dup.AcquireNextFrame(wait_ms, &mut info, &mut res) };
                match acquire {
                    Ok(()) => {
                        let _release = ReleaseFrameGuard(&dup);
                        let Some(dxgi_res) = res else {
                            continue;
                        };
                        let has_present = info.LastPresentTime != 0 || info.AccumulatedFrames > 0;
                        // On attempt 0, a LastPresentTime == 0 event is usually pointer-only
                        // metadata; skip the 29 MB GPU->CPU copy and grab the live frame on
                        // the very next call (~4-16 ms).
                        if !has_present && attempt == 0 {
                            continue;
                        }
                        let Ok(tex) = dxgi_res.cast::<ID3D11Texture2D>() else {
                            continue;
                        };
                        if let Ok(frame) =
                            copy_texture(device, ctx, &tex, primary.width, primary.height, primary.rotation)
                        {
                            if has_present {
                                let kind = match &frame {
                                    DxgiFrame::Hdr16(_) => "HDR16",
                                    DxgiFrame::SdrBgra { .. } => "BGRA8",
                                };
                                crate::system::diag::log(format!(
                                    "hdr dxgi: {kind} ok em {}ms (tent={})",
                                    t0.elapsed().as_millis(),
                                    attempt + 1
                                ));
                                return Ok(Some(frame));
                            }
                            if fallback_initial.is_none() && frame_has_non_zero_pixels(&frame) {
                                fallback_initial = Some(frame);
                            }
                        }
                    }
                    Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                        if fallback_initial.is_some() {
                            break;
                        }
                        continue;
                    }
                    Err(e) => {
                        crate::system::diag::log(format!(
                            "hdr dxgi: AcquireNextFrame falhou em {}ms: {e}",
                            t0.elapsed().as_millis()
                        ));
                        break;
                    }
                }
            }

            if let Some(frame) = fallback_initial {
                crate::system::diag::log(format!(
                    "hdr dxgi: frame estático inicial em {}ms",
                    t0.elapsed().as_millis()
                ));
                return Ok(Some(frame));
            }
            crate::system::diag::log(format!(
                "hdr dxgi: sem quadro em {}ms (fallback GDI)",
                t0.elapsed().as_millis()
            ));
            Ok(None)
        });

        match res {
            Ok(frame) => frame,
            Err(e) => {
                crate::system::diag::log(format!(
                    "hdr dxgi: erro em {}ms: {e}",
                    t0.elapsed().as_millis()
                ));
                None
            }
        }
    }

    fn ffmpeg(exe: &Path) -> Command {
        let mut cmd = Command::new(exe);
        cmd.args(["-v", "error", "-nostdin", "-hide_banner"])
            .creation_flags(CREATE_NO_WINDOW)
            .stderr(Stdio::null());
        cmd
    }

    fn wait_child_with_timeout(
        child: &mut std::process::Child,
        timeout: Duration,
    ) -> Result<std::process::ExitStatus> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                bail!("timeout ao codificar AVIF HDR");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    struct TempFileGuard(PathBuf);
    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    // swscale's packed float16 -> planar float32 route clamps scRGB highlights
    // above 1.0 (80 nits). Expand one channel at a time without normalizing.
    fn encode_with_codec_to_file(
        exe: &Path,
        frame: &[u8],
        w: usize,
        h: usize,
        use_svt: bool,
        out_file: &Path,
    ) -> Result<()> {
        ensure!(frame.len() == w * h * 8, "quadro HDR incompleto");
        let video_size = format!("{w}x{h}");
        let mut cmd = ffmpeg(exe);
        cmd.args([
            "-f",
            "rawvideo",
            "-pixel_format",
            "gbrpf32le",
            "-video_size",
            &video_size,
            "-i",
            "pipe:0",
            "-frames:v",
            "1",
            "-vf",
            "zscale=pin=709:tin=linear:min=gbr:rin=full:t=smpte2084:p=bt2020:m=bt2020nc:r=limited:npl=80,format=yuv420p10le",
        ]);
        if use_svt {
            cmd.args(["-c:v", "libsvtav1", "-preset", "12", "-crf", "18"]);
        } else {
            cmd.args([
                "-c:v",
                "libaom-av1",
                "-threads",
                "0",
                "-row-mt",
                "1",
                "-tiles",
                "4x4",
                "-still-picture",
                "1",
                "-cpu-used",
                "8",
                "-crf",
                "16",
            ]);
        }
        let mut child = cmd
            .args([
                "-color_primaries",
                "bt2020",
                "-color_trc",
                "smpte2084",
                "-colorspace",
                "bt2020nc",
                "-f",
                "avif",
                "-y",
            ])
            .arg(out_file)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .context("falha ao iniciar ffmpeg para AVIF HDR")?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("stdin do ffmpeg indisponível"))?;

        // Run stdin feeding inside a scoped thread while the calling thread enforces
        // `ENCODE_TIMEOUT` over the entire write + encode lifecycle. Killing `child`
        // closes the pipe on the child side, unblocking any stalled `write_all`.
        let (write_res, wait_res) = std::thread::scope(|scope| {
            let writer = scope.spawn(move || -> Result<()> {
                let mut input = BufWriter::with_capacity(512 * 1024, stdin);
                let mut plane = Vec::with_capacity(4 * w.min(8192) * 64);
                for offset in [2usize, 4, 0] {
                    for rows in frame.chunks(8 * w * 64) {
                        plane.clear();
                        for px in rows.chunks_exact(8) {
                            let val =
                                half::f16::from_le_bytes([px[offset], px[offset + 1]]).to_f32();
                            plane.extend_from_slice(&val.to_le_bytes());
                        }
                        input.write_all(&plane)?;
                    }
                }
                input.flush()?;
                Ok(())
            });
            let wait_res = wait_child_with_timeout(&mut child, ENCODE_TIMEOUT);
            let write_res = writer
                .join()
                .unwrap_or_else(|_| Err(anyhow!("thread de escrita no ffmpeg falhou")));
            (write_res, wait_res)
        });

        let status = wait_res?;
        write_res?;
        ensure!(status.success(), "falha ao gravar AVIF");
        let meta = std::fs::metadata(out_file)?;
        ensure!(meta.len() > 32, "AVIF incompleto");
        Ok(())
    }

    fn ffmpeg_has_libsvtav1(exe: &Path) -> bool {
        let Ok(mut child) = ffmpeg(exe).args(["-encoders"]).stdout(Stdio::piped()).spawn() else {
            return true;
        };
        let reader = child.stdout.take().map(|mut stdout| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = std::io::Read::read_to_end(&mut stdout, &mut buf);
                buf
            })
        });
        match wait_child_with_timeout(&mut child, Duration::from_secs(2)) {
            Ok(status) if status.success() => {
                let bytes = reader
                    .and_then(|h| h.join().ok())
                    .unwrap_or_default();
                String::from_utf8_lossy(&bytes).contains("libsvtav1")
            }
            // If probing itself fails or times out transiently, keep SVT-AV1 enabled.
            _ => true,
        }
    }

    fn encode_to_file(exe: &Path, frame: &[u8], w: usize, h: usize, out_file: &Path) -> Result<()> {
        if SVT_AV1_AVAILABLE.load(Ordering::Relaxed) {
            match encode_with_codec_to_file(exe, frame, w, h, true, out_file) {
                Ok(()) => return Ok(()),
                Err(_) => {
                    // Only disable SVT-AV1 for the rest of the process when confirmed missing;
                    // transient I/O or pipe failures fall back for this capture only.
                    if !ffmpeg_has_libsvtav1(exe) {
                        SVT_AV1_AVAILABLE.store(false, Ordering::Relaxed);
                    }
                }
            }
        }
        encode_with_codec_to_file(exe, frame, w, h, false, out_file)
    }

    /// Encodes an `HdrFrame` directly into `dest_path` using a sibling temporary file
    /// and atomic rename so the gallery never observes a half-written AVIF.
    pub(super) fn save_hdr_avif(frame: &HdrFrame, dest_path: &Path) -> Result<()> {
        let exe = crate::media::game_stream::find_voice_tools()
            .0
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.hdr.ffmpeg_missing")))?;
        let parent = dest_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let tmp_path = parent.join(format!(".friendo-{}.tmp.avif", uuid::Uuid::new_v4()));
        let guard = TempFileGuard(tmp_path.clone());

        encode_to_file(&exe, &frame.rgba16, frame.width, frame.height, &guard.0)?;

        std::fs::rename(&guard.0, dest_path).context("falha ao finalizar AVIF HDR")?;
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::time::Instant;

        #[test]
        #[ignore = "requires local ffmpeg with AV1, tests synthetic pixels only"]
        fn pq_highlights() {
            let exe = crate::media::game_stream::find_voice_tools().0.unwrap();
            let mut data = vec![];
            for _ in 0..64 {
                for value in [1.0f32, 2.0, 10.0] {
                    let half = half::f16::from_f32(value).to_le_bytes();
                    for _ in 0..64 {
                        for _ in 0..4 {
                            data.extend_from_slice(&half);
                        }
                    }
                }
            }
            let path = std::env::temp_dir().join(format!("{}.avif", uuid::Uuid::new_v4()));
            encode_to_file(&exe, &data, 192, 64, &path).unwrap();
            let out = ffmpeg(&exe)
                .arg("-i")
                .arg(&path)
                .args([
                    "-frames:v",
                    "1",
                    "-pix_fmt",
                    "yuv444p10le",
                    "-f",
                    "rawvideo",
                    "pipe:1",
                ])
                .output()
                .unwrap();
            let _ = std::fs::remove_file(&path);
            assert!(out.status.success());
            let luma = |x: usize| u16::from_le_bytes([out.stdout[2 * x], out.stdout[2 * x + 1]]);
            println!(
                "HDR ativo na saída principal: {}. Luma PQ (80/160/800 nits): {:?}",
                super::primary_hdr_active(),
                [luma(32), luma(96), luma(160)]
            );
            assert!(luma(32) + 40 < luma(96) && luma(96) + 100 < luma(160));
        }

        #[test]
        #[ignore = "benchmarks live DXGI Desktop Duplication + AVIF encode on a real HDR display"]
        fn live_dxgi_hdr_benchmark() {
            let active = super::primary_hdr_active();
            if !active {
                return;
            }
            warm_up();

            for run in 1..=3 {
                let t0 = Instant::now();
                let frame = grab_dxgi_frame().expect("expected DXGI frame on active HDR display");
                let elapsed = t0.elapsed();
                assert!(frame_has_non_zero_pixels(&frame));
                let DxgiFrame::Hdr16(hdr) = frame else {
                    panic!("expected DxgiFrame::Hdr16 on active HDR display, got SdrBgra");
                };
                println!(
                    "warm run {run}: {}x{} HDR16 in {}ms",
                    hdr.width,
                    hdr.height,
                    elapsed.as_millis()
                );
                if run == 3 {
                    let out = std::env::temp_dir()
                        .join(format!("friendo-bench-{}.avif", uuid::Uuid::new_v4()));
                    let t_enc = Instant::now();
                    save_hdr_avif(&hdr, &out).expect("save_hdr_avif failed");
                    let size = std::fs::metadata(&out).unwrap().len();
                    let _ = std::fs::remove_file(&out);
                    println!("save_hdr_avif: {size} bytes in {}ms", t_enc.elapsed().as_millis());
                    assert!(size > 1024);
                }
            }
        }
    }
}

#[tauri::command]
pub fn primary_hdr_active() -> bool {
    #[cfg(windows)]
    {
        windows_capture::primary_hdr_active()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Pre-warms the D3D11 device in the background on HDR displays so the first
/// screenshot has no cold GPU driver init penalty.
pub fn warm_up() {
    #[cfg(windows)]
    {
        windows_capture::warm_up();
    }
}

/// Grabs a raw frame from the primary HDR display in ~20-40 ms warm (Windows HDR only).
pub fn grab_dxgi_frame() -> Option<DxgiFrame> {
    #[cfg(windows)]
    {
        windows_capture::grab_dxgi_frame()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Encodes an already-captured `HdrFrame` into an HDR10 PQ AVIF file at `dest_path`.
pub fn save_hdr_avif(frame: &HdrFrame, dest_path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        windows_capture::save_hdr_avif(frame, dest_path)
    }
    #[cfg(not(windows))]
    {
        let _ = (frame, dest_path);
        anyhow::bail!("{}", crate::i18n::msg("err.hdr.windows_only"))
    }
}

pub fn try_capture_avif(path: &Path) -> bool {
    let Some(DxgiFrame::Hdr16(frame)) = grab_dxgi_frame() else {
        return false;
    };
    save_hdr_avif(&frame, path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tonemap_preserves_order_and_avoids_white_clip_on_hdr_values() {
        let dark = scrgb_channel_to_srgb8(0.2);
        let mid = scrgb_channel_to_srgb8(1.0);
        let bright = scrgb_channel_to_srgb8(3.0);
        let peak = scrgb_channel_to_srgb8(10.0);
        assert_eq!(scrgb_channel_to_srgb8(-1.0), 0);
        assert_eq!(scrgb_channel_to_srgb8(f32::NAN), 0);
        assert!(dark < mid && mid < bright && bright <= peak);
        assert!(mid < 245, "80-nit SDR white should not clip to pure 255: got {mid}");
    }

    #[test]
    fn tonemap_hdr_to_rgba8_converts_frame() {
        let mut rgba16 = Vec::new();
        for ch in [1.0f32, 0.5, 0.25, 1.0] {
            rgba16.extend_from_slice(&half::f16::from_f32(ch).to_le_bytes());
        }
        let frame = HdrFrame {
            width: 1,
            height: 1,
            rgba16,
        };
        let rgba8 = tonemap_hdr_to_rgba8(&frame).unwrap();
        assert_eq!(rgba8.len(), 4);
        assert!(rgba8[0] > rgba8[1] && rgba8[1] > rgba8[2]);
        assert_eq!(rgba8[3], 255);
    }

    #[test]
    fn orient_surface_pixels_handles_90_180_and_270_rotations() {
        // 2x3 image with 1-byte pixels:
        // [1, 2]
        // [3, 4]
        // [5, 6]
        let src = vec![1u8, 2, 3, 4, 5, 6];
        let (w180, h180, p180) =
            orient_surface_pixels(&src, 2, 3, 1, ScreenRotation::Rotate180).unwrap();
        assert_eq!((w180, h180, p180), (2, 3, vec![6, 5, 4, 3, 2, 1]));

        let (w90, h90, p90) =
            orient_surface_pixels(&src, 2, 3, 1, ScreenRotation::Rotate90).unwrap();
        assert_eq!((w90, h90, p90), (3, 2, vec![2, 4, 6, 1, 3, 5]));

        let (w270, h270, p270) =
            orient_surface_pixels(&src, 2, 3, 1, ScreenRotation::Rotate270).unwrap();
        assert_eq!((w270, h270, p270), (3, 2, vec![5, 3, 1, 6, 4, 2]));
    }
}
