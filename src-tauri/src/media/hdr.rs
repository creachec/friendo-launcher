//! Windows advanced color. Probe at capture time because switching HDR in Windows
//! changes the output color space without restarting the launcher.
#[cfg(windows)]
fn primary_hdr_size() -> Option<(usize, usize)> {
    use windows::core::Interface;
    use windows::Win32::Graphics::Dxgi::{
        Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, CreateDXGIFactory1, IDXGIFactory1,
        IDXGIOutput6,
    };
    // Desktop Duplication output 0 must match the primary display. Otherwise
    // use the primary GDI fallback instead of grabbing another monitor.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let output: IDXGIOutput6 = factory
            .EnumAdapters1(0)
            .ok()?
            .EnumOutputs(0)
            .ok()?
            .cast()
            .ok()?;
        let desc = output.GetDesc1().ok()?;
        let r = desc.DesktopCoordinates;
        if !desc.AttachedToDesktop.as_bool()
            || r.left != 0
            || r.top != 0
            || desc.ColorSpace != DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
            || r.right <= 0
            || r.bottom <= 0
        {
            return None;
        }
        Some((r.right as usize, r.bottom as usize))
    }
}

#[tauri::command]
pub fn primary_hdr_active() -> bool {
    #[cfg(windows)]
    {
        primary_hdr_size().is_some()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
mod windows_capture {
    use anyhow::{ensure, Result};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::{path::Path, process::Stdio, time::Duration};
    use tokio::{io::AsyncWriteExt, process::Command};

    /// Remembers whether this system's ffmpeg ships `libsvtav1` (4x faster than `libaom-av1`).
    static SVT_AV1_AVAILABLE: AtomicBool = AtomicBool::new(true);

    fn ffmpeg(exe: &Path) -> Command {
        let mut cmd = Command::new(exe);
        cmd.args(["-v", "error", "-nostdin", "-hide_banner"])
            .creation_flags(0x08000000)
            .kill_on_drop(true)
            .stderr(Stdio::null());
        cmd
    }

    // swscale's packed float16 -> planar float32 route clamps scRGB highlights
    // above 1.0 (80 nits). Expand one channel at a time without normalizing.
    async fn encode_with_codec(
        exe: &Path,
        frame: &[u8],
        w: usize,
        h: usize,
        use_svt: bool,
    ) -> Result<Vec<u8>> {
        ensure!(frame.len() == w * h * 8, "quadro HDR incompleto");
        // AVIF needs a seekable muxer for the item offsets.
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let scratch =
            Scratch(std::env::temp_dir().join(format!("friendo-{}.avif", uuid::Uuid::new_v4())));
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
            cmd.args(["-c:v", "libsvtav1", "-preset", "10", "-crf", "18"]);
        } else {
            cmd.args([
                "-c:v",
                "libaom-av1",
                "-threads",
                "0",
                "-row-mt",
                "1",
                "-tiles",
                "2x2",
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
                "-n",
            ])
            .arg(&scratch.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let mut input = child.stdin.take().unwrap();
        let mut plane = Vec::with_capacity(4 * w.min(8192) * 64);
        for offset in [2, 4, 0] {
            for rows in frame.chunks(8 * w * 64) {
                plane.clear();
                for px in rows.chunks_exact(8) {
                    let val = half::f16::from_le_bytes([px[offset], px[offset + 1]]).to_f32();
                    plane.extend_from_slice(&val.to_le_bytes());
                }
                input.write_all(&plane).await?;
            }
        }
        drop(input);
        ensure!(child.wait().await?.success(), "falha ao gravar AVIF");
        let bytes = std::fs::read(&scratch.0)?;
        ensure!(bytes.len() > 32, "AVIF incompleto");
        Ok(bytes)
    }

    async fn ffmpeg_has_libsvtav1(exe: &Path) -> bool {
        let out = ffmpeg(exe)
            .args(["-encoders"])
            .stdout(Stdio::piped())
            .output();
        match tokio::time::timeout(Duration::from_secs(2), out).await {
            Ok(Ok(res)) if res.status.success() => {
                String::from_utf8_lossy(&res.stdout).contains("libsvtav1")
            }
            // If probing itself fails transiently, keep SVT-AV1 enabled for future calls.
            _ => true,
        }
    }

    async fn encode(exe: &Path, frame: &[u8], w: usize, h: usize) -> Result<Vec<u8>> {
        if SVT_AV1_AVAILABLE.load(Ordering::Relaxed) {
            match encode_with_codec(exe, frame, w, h, true).await {
                Ok(bytes) => return Ok(bytes),
                Err(_) => {
                    // Only disable SVT-AV1 for the rest of the process when confirmed missing;
                    // transient I/O or pipe failures fall back for this capture only.
                    if !ffmpeg_has_libsvtav1(exe).await {
                        SVT_AV1_AVAILABLE.store(false, Ordering::Relaxed);
                    }
                }
            }
        }
        encode_with_codec(exe, frame, w, h, false).await
    }

    pub(super) async fn capture(exe: &Path, w: usize, h: usize) -> Result<Vec<u8>> {
        let grab = ffmpeg(exe)
            .args([
                "-f",
                "lavfi",
                "-i",
                "ddagrab=output_idx=0:draw_mouse=0:output_fmt=16bit:allow_fallback=0",
                "-frames:v",
                "1",
                "-vf",
                "hwdownload,format=rgbaf16le",
                "-c:v",
                "rawvideo",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .output();
        let result = tokio::time::timeout(Duration::from_secs(3), grab).await??;
        ensure!(result.status.success(), "sem captura de 16 bits");
        tokio::time::timeout(Duration::from_secs(12), encode(exe, &result.stdout, w, h)).await?
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[tokio::test]
        #[ignore = "requires local ffmpeg with AV1, tests synthetic pixels only"]
        async fn pq_highlights() {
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
            let avif = encode(&exe, &data, 192, 64).await.unwrap();
            let path = std::env::temp_dir().join(format!("{}.avif", uuid::Uuid::new_v4()));
            std::fs::write(&path, avif).unwrap();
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
                .await
                .unwrap();
            std::fs::remove_file(path).unwrap();
            assert!(out.status.success());
            let luma = |x: usize| u16::from_le_bytes([out.stdout[2 * x], out.stdout[2 * x + 1]]);
            println!(
                "HDR ativo na saída principal: {}. Luma PQ (80/160/800 nits): {:?}",
                super::super::primary_hdr_active(),
                [luma(32), luma(96), luma(160)]
            );
            assert!(luma(32) + 40 < luma(96) && luma(96) + 100 < luma(160));
        }
    }
}

pub fn try_capture_avif(path: &std::path::Path) -> bool {
    #[cfg(windows)]
    {
        use std::io::Write;
        let Some((w, h)) = primary_hdr_size() else {
            return false;
        };
        let Some(exe) = super::game_stream::find_voice_tools().0 else {
            return false;
        };
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return false;
        };
        let Ok(data) = rt.block_on(windows_capture::capture(&exe, w, h)) else {
            return false;
        };
        let Ok(mut file) = std::fs::File::create_new(path) else {
            return false;
        };
        if file.write_all(&data).is_ok() {
            return true;
        }
        drop(file);
        let _ = std::fs::remove_file(path);
    }
    false
}
