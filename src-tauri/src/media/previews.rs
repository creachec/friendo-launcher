//! Local JPEG preview thumbnails (up to 480x270) for captured photos and videos.
//!
//! Uses local `ffmpeg` / `ffprobe` (from `PATH`, falling back to a Friendo Voice
//! installation when available) with PQ/HLG HDR-to-SDR tone mapping, and falls
//! back to the `image` crate for photos when FFmpeg is unavailable.
//!
//! Previews and their metadata are cached under `<data_dir>/media-previews`,
//! keyed by normalized source path, size, and modification time, with bounded
//! disk usage, low concurrency, no-window subprocesses with timeouts, strictly
//! local file I/O (no network), and read-only access to the original media.

use anyhow::{anyhow, bail, Context, Result};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, RgbImage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex as StdMutex, OnceLock, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::process::Command;
use tokio::sync::{Mutex as AsyncMutex, Semaphore};

const CACHE_SUBDIR: &str = "media-previews";
const CACHE_VERSION: u32 = 1;
const MAX_WIDTH: u32 = 480;
const MAX_HEIGHT: u32 = 270;
const JPEG_QUALITY_IMAGE: u8 = 85;
const DEFAULT_MAX_CACHE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_CONCURRENT_JOBS: usize = 2;
const DEFAULT_PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_RENDER_TIMEOUT: Duration = Duration::from_secs(20);
const STALE_TMP_MAX_AGE: Duration = Duration::from_secs(300);
const ORPHAN_ENTRY_GRACE: Duration = Duration::from_secs(30);

const PHOTO_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "bmp", "jxr", "avif", "heic", "heif", "tif", "tiff", "exr",
    "gif", "ico",
];
const VIDEO_EXTS: &[&str] = &[
    "mp4", "mkv", "webm", "mov", "m4v", "avi", "ts", "m2ts", "wmv", "flv",
];

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Metadata and cached JPEG path returned for a media preview.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub path: String,
    pub hdr: bool,
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MediaKind {
    Photo,
    Video,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HdrTransfer {
    Pq,
    Hlg,
}

impl HdrTransfer {
    fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::Pq => "smpte2084",
            Self::Hlg => "arib-std-b67",
        }
    }
}

#[derive(Debug, Clone, Default)]
struct ProbeInfo {
    hdr_transfer: Option<HdrTransfer>,
    duration: Option<f64>,
    video_stream_index: Option<u32>,
    color_primaries: Option<String>,
    color_space: Option<String>,
    pix_fmt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheMeta {
    version: u32,
    hdr: bool,
    duration: Option<f64>,
}

#[derive(Debug, Clone, Default)]
struct ToolPaths {
    ffmpeg: Option<PathBuf>,
    ffprobe: Option<PathBuf>,
}

#[derive(Clone)]
struct PreviewConfig {
    tools: Option<ToolPaths>,
    max_cache_bytes: u64,
    probe_timeout: Duration,
    render_timeout: Duration,
    semaphore: Arc<Semaphore>,
}

impl PreviewConfig {
    fn production() -> Self {
        Self {
            tools: None,
            max_cache_bytes: DEFAULT_MAX_CACHE_BYTES,
            probe_timeout: DEFAULT_PROBE_TIMEOUT,
            render_timeout: DEFAULT_RENDER_TIMEOUT,
            semaphore: global_semaphore(),
        }
    }
}

/// Generates (or returns from cache) a local SDR JPEG thumbnail (up to 480x270)
/// for a photo or video capture, along with HDR flag and video duration in seconds.
pub async fn preview(data_dir: PathBuf, source: PathBuf) -> Result<Preview> {
    preview_with_config(data_dir, source, PreviewConfig::production()).await
}

async fn preview_with_config(
    data_dir: PathBuf,
    source: PathBuf,
    config: PreviewConfig,
) -> Result<Preview> {
    validate_local_source_path(&source)?;
    let kind = classify_media(&source)?;

    let canonical = fs::canonicalize(&source)
        .with_context(|| format!("não foi possível localizar a mídia {}", source.display()))?;
    let clean_source = strip_verbatim_prefix(&canonical);
    let meta = fs::metadata(&clean_source)
        .with_context(|| format!("não foi possível ler metadados de {}", source.display()))?;
    if !meta.is_file() {
        bail!(
            "o caminho de mídia não é um arquivo regular: {}",
            source.display()
        );
    }

    let size = meta.len();
    let mtime_key = mtime_nanos(&meta);
    let key = build_cache_key(&clean_source, size, mtime_key);

    let cache_dir = strip_verbatim_prefix(&data_dir).join(CACHE_SUBDIR);
    fs::create_dir_all(&cache_dir).with_context(|| {
        format!(
            "não foi possível criar pasta de cache de prévias {}",
            cache_dir.display()
        )
    })?;

    // Fast path: valid cache hit without acquiring worker permits.
    if let Some(cached) = try_read_cached(&cache_dir, &key) {
        return Ok(cached);
    }

    // Deduplicate concurrent generation for the same cache entry.
    let key_lock = acquire_key_lock(&cache_dir, &key);
    let _key_guard = key_lock.lock().await;

    // Re-check cache after acquiring the per-key lock.
    if let Some(cached) = try_read_cached(&cache_dir, &key) {
        return Ok(cached);
    }

    // Bound parallel FFmpeg/image decode jobs.
    let _permit = config
        .semaphore
        .acquire()
        .await
        .map_err(|_| anyhow!(crate::i18n::msg("err.previews.queue_unavailable")))?;

    let tools = config.tools.clone().unwrap_or_else(discover_tools);

    let jpg_path = cache_dir.join(format!("{key}.jpg"));
    let meta_path = cache_dir.join(format!("{key}.json"));
    let tmp_jpg = TempFileGuard::new(
        cache_dir.join(format!(".{key}.{}.jpg.tmp", uuid::Uuid::new_v4().simple())),
    );

    let probe = probe_media(&clean_source, kind, &tools, config.probe_timeout).await;

    let mut rendered = false;
    let mut ffmpeg_err: Option<anyhow::Error> = None;

    if let Some(ffmpeg) = tools.ffmpeg.as_deref() {
        match render_with_ffmpeg(
            ffmpeg,
            &clean_source,
            tmp_jpg.path(),
            kind,
            &probe,
            config.render_timeout,
        )
        .await
        {
            Ok(()) => rendered = true,
            Err(err) => {
                tracing::warn!(
                    path = %clean_source.display(),
                    error = %err,
                    "falha ao gerar prévia via ffmpeg"
                );
                ffmpeg_err = Some(err);
            }
        }
    }

    if !rendered {
        match kind {
            MediaKind::Photo => {
                let src_clone = clean_source.clone();
                let dst_clone = tmp_jpg.path().to_path_buf();
                let hdr_transfer = probe.hdr_transfer;
                let primary_bt2020 = probe
                    .color_primaries
                    .as_deref()
                    .map(|p| p.eq_ignore_ascii_case("bt2020"))
                    .unwrap_or(hdr_transfer.is_some());

                tokio::task::spawn_blocking(move || {
                    render_photo_with_image(&src_clone, &dst_clone, hdr_transfer, primary_bt2020)
                })
                .await
                .context("tarefa de fallback de imagem falhou")?
                .with_context(|| match &ffmpeg_err {
                    Some(e) => format!("ffmpeg ({e}) e fallback image falharam para a foto"),
                    None => "falha ao gerar prévia da foto via fallback image".to_string(),
                })?;
            }
            MediaKind::Video => {
                if let Some(err) = ffmpeg_err {
                    return Err(err.context(crate::i18n::msg("err.previews.ffmpeg_failed")));
                }
                bail!("{}", crate::i18n::msg("err.previews.ffmpeg_missing"));
            }
        }
    }

    if !is_valid_jpeg_file(tmp_jpg.path()) {
        bail!("{}", crate::i18n::msg("err.previews.invalid_jpeg"));
    }

    // Commit JPEG first, then metadata sidecar so partial crashes never look like cache hits.
    tmp_jpg
        .persist(&jpg_path)
        .with_context(|| format!("não foi possível salvar prévia em {}", jpg_path.display()))?;

    let duration = match kind {
        MediaKind::Video => probe.duration.filter(|d| d.is_finite() && *d > 0.0),
        MediaKind::Photo => None,
    };
    let hdr = probe.hdr_transfer.is_some();

    let cache_meta = CacheMeta {
        version: CACHE_VERSION,
        hdr,
        duration,
    };
    write_meta_atomic(&cache_dir, &key, &meta_path, &cache_meta)?;

    // Enforce disk budget in a blocking thread so directory traversal does not stall async tasks.
    let cache_dir_prune = cache_dir.clone();
    let keep_key = key.clone();
    let max_bytes = config.max_cache_bytes;
    let _ = tokio::task::spawn_blocking(move || {
        enforce_cache_limit(&cache_dir_prune, max_bytes, &keep_key);
    })
    .await;

    Ok(Preview {
        path: jpg_path.to_string_lossy().into_owned(),
        hdr,
        duration,
    })
}

fn global_semaphore() -> Arc<Semaphore> {
    static SEM: OnceLock<Arc<Semaphore>> = OnceLock::new();
    SEM.get_or_init(|| Arc::new(Semaphore::new(MAX_CONCURRENT_JOBS)))
        .clone()
}

fn acquire_key_lock(cache_dir: &Path, key: &str) -> Arc<AsyncMutex<()>> {
    static LOCKS: OnceLock<StdMutex<HashMap<String, Weak<AsyncMutex<()>>>>> = OnceLock::new();
    let map = LOCKS.get_or_init(|| StdMutex::new(HashMap::new()));
    let composite = format!("{}|{key}", normalize_path_for_key(cache_dir));

    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    if guard.len() > 256 {
        guard.retain(|_, v| v.strong_count() > 0);
    }
    if let Some(existing) = guard.get(&composite).and_then(Weak::upgrade) {
        return existing;
    }
    let fresh = Arc::new(AsyncMutex::new(()));
    guard.insert(composite, Arc::downgrade(&fresh));
    fresh
}

fn validate_local_source_path(source: &Path) -> Result<()> {
    let raw = source.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("{}", crate::i18n::msg("err.previews.empty_path"));
    }
    let lower = trimmed.to_ascii_lowercase();
    for scheme in [
        "http://", "https://", "rtsp://", "rtmp://", "ftp://", "ftps://", "file://", "pipe:",
        "concat:", "data:", "tcp://", "udp://",
    ] {
        if lower.starts_with(scheme) {
            bail!("{}", crate::i18n::msg("err.previews.disallowed_origin"));
        }
    }
    Ok(())
}

fn classify_media(path: &Path) -> Result<MediaKind> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if PHOTO_EXTS.contains(&ext.as_str()) {
        Ok(MediaKind::Photo)
    } else if VIDEO_EXTS.contains(&ext.as_str()) {
        Ok(MediaKind::Video)
    } else {
        bail!(
            "{}",
            crate::i18n::msg_params("err.previews.unsupported_format", serde_json::json!({ "ext": ext }))
        );
    }
}

fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

fn normalize_path_for_key(path: &Path) -> String {
    let cleaned = strip_verbatim_prefix(path);
    let s = cleaned.to_string_lossy();
    #[cfg(windows)]
    {
        s.replace('/', "\\").to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        s.into_owned()
    }
}

fn mtime_nanos(meta: &fs::Metadata) -> u128 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn build_cache_key(clean_source: &Path, size: u64, mtime_ns: u128) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"friendo-preview:");
    hasher.update(CACHE_VERSION.to_le_bytes());
    hasher.update(b":");
    hasher.update(normalize_path_for_key(clean_source).as_bytes());
    hasher.update(b":");
    hasher.update(size.to_le_bytes());
    hasher.update(b":");
    hasher.update(mtime_ns.to_le_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for b in &digest[..16] {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn is_valid_jpeg_file(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let Ok(meta) = f.metadata() else {
        return false;
    };
    if meta.len() < 4 {
        return false;
    }
    let mut magic = [0u8; 2];
    f.read_exact(&mut magic).is_ok() && magic == [0xFF, 0xD8]
}

fn try_read_cached(cache_dir: &Path, key: &str) -> Option<Preview> {
    let jpg_path = cache_dir.join(format!("{key}.jpg"));
    let meta_path = cache_dir.join(format!("{key}.json"));
    let raw = fs::read(&meta_path).ok()?;
    let meta: CacheMeta = serde_json::from_slice(&raw).ok()?;
    if meta.version != CACHE_VERSION {
        return None;
    }
    if !is_valid_jpeg_file(&jpg_path) {
        return None;
    }
    // Best-effort LRU touch.
    if let Ok(file) = OpenOptions::new().write(true).open(&meta_path) {
        let _ = file.set_modified(SystemTime::now());
    }
    Some(Preview {
        path: jpg_path.to_string_lossy().into_owned(),
        hdr: meta.hdr,
        duration: meta.duration,
    })
}

fn write_meta_atomic(
    cache_dir: &Path,
    key: &str,
    final_path: &Path,
    meta: &CacheMeta,
) -> Result<()> {
    let tmp = TempFileGuard::new(
        cache_dir.join(format!(".{key}.{}.json.tmp", uuid::Uuid::new_v4().simple())),
    );
    let bytes = serde_json::to_vec(meta).context("falha ao serializar metadados do cache")?;
    fs::write(tmp.path(), &bytes).context("falha ao gravar metadados temporários do cache")?;
    tmp.persist(final_path)
        .context("falha ao mover metadados do cache")?;
    Ok(())
}

struct TempFileGuard {
    path: PathBuf,
    armed: bool,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn persist(mut self, dest: &Path) -> Result<()> {
        match fs::rename(&self.path, dest) {
            Ok(()) => {
                self.armed = false;
                Ok(())
            }
            Err(rename_err) => {
                // On Windows, if dest is temporarily locked by a reader, fallback to copy + remove.
                if dest.exists() {
                    let _ = fs::remove_file(dest);
                    if fs::rename(&self.path, dest).is_ok() {
                        self.armed = false;
                        return Ok(());
                    }
                }
                Err(rename_err).with_context(|| {
                    format!(
                        "falha ao renomear {} para {}",
                        self.path.display(),
                        dest.display()
                    )
                })
            }
        }
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn enforce_cache_limit(cache_dir: &Path, max_bytes: u64, keep_key: &str) {
    let Ok(rd) = fs::read_dir(cache_dir) else {
        return;
    };
    let now = SystemTime::now();

    struct EntryInfo {
        key: String,
        jpg: Option<PathBuf>,
        json: Option<PathBuf>,
        bytes: u64,
        last_used: SystemTime,
    }

    let mut entries: HashMap<String, EntryInfo> = HashMap::new();

    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let modified = meta.modified().unwrap_or(UNIX_EPOCH);
        let name = entry.file_name();
        let name_str = name.to_string_lossy();

        if name_str.ends_with(".tmp") {
            if now
                .duration_since(modified)
                .map(|age| age > STALE_TMP_MAX_AGE)
                .unwrap_or(false)
            {
                let _ = fs::remove_file(&path);
            }
            continue;
        }

        let (stem, is_jpg) = if let Some(s) = name_str.strip_suffix(".jpg") {
            (s.to_string(), true)
        } else if let Some(s) = name_str.strip_suffix(".json") {
            (s.to_string(), false)
        } else {
            continue;
        };

        let slot = entries.entry(stem.clone()).or_insert_with(|| EntryInfo {
            key: stem,
            jpg: None,
            json: None,
            bytes: 0,
            last_used: UNIX_EPOCH,
        });
        slot.bytes = slot.bytes.saturating_add(meta.len());
        if modified > slot.last_used {
            slot.last_used = modified;
        }
        if is_jpg {
            slot.jpg = Some(path);
        } else {
            slot.json = Some(path);
        }
    }

    // Remove stale orphan files (half-written entries from crashed runs).
    let mut complete: Vec<EntryInfo> = Vec::with_capacity(entries.len());
    for (_, item) in entries {
        if item.key != keep_key && (item.jpg.is_none() || item.json.is_none()) {
            let old_enough = now
                .duration_since(item.last_used)
                .map(|age| age > ORPHAN_ENTRY_GRACE)
                .unwrap_or(false);
            if old_enough {
                if let Some(p) = &item.jpg {
                    let _ = fs::remove_file(p);
                }
                if let Some(p) = &item.json {
                    let _ = fs::remove_file(p);
                }
                continue;
            }
        }
        complete.push(item);
    }

    let mut total_bytes: u64 = complete.iter().map(|e| e.bytes).sum();
    if total_bytes <= max_bytes {
        return;
    }

    complete.sort_by_key(|e| e.last_used);
    for item in complete {
        if total_bytes <= max_bytes {
            break;
        }
        if item.key == keep_key {
            continue;
        }
        if let Some(p) = &item.jpg {
            let _ = fs::remove_file(p);
        }
        if let Some(p) = &item.json {
            let _ = fs::remove_file(p);
        }
        total_bytes = total_bytes.saturating_sub(item.bytes);
    }
}

/// Discovers local `ffmpeg` and `ffprobe`: checks `PATH` (plus WinGet Links on Windows)
/// first, then falls back to installed Friendo Voice helper locations.
fn discover_tools() -> ToolPaths {
    let mut path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();

    #[cfg(windows)]
    if let Some(local) = dirs::data_local_dir() {
        path_dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
    }

    let friendo_voice_dirs = friendo_voice_app_dirs();
    find_tools_in(&path_dirs, &friendo_voice_dirs)
}

fn friendo_voice_app_dirs() -> Vec<PathBuf> {
    let Some(local) = dirs::data_local_dir() else {
        return Vec::new();
    };
    vec![
        local.join("Programs").join("Friendo Voice"),
        local.join("Programs").join("Friendo Voice Beta"),
        local.join("Friendo Voice"),
        local.join("Friendo Voice Beta"),
    ]
}

fn find_tools_in(path_dirs: &[PathBuf], friendo_voice_dirs: &[PathBuf]) -> ToolPaths {
    let ffmpeg_name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let ffprobe_name = if cfg!(windows) {
        "ffprobe.exe"
    } else {
        "ffprobe"
    };

    let ffmpeg = path_dirs
        .iter()
        .map(|d| d.join(ffmpeg_name))
        .find(|p| p.is_file())
        .or_else(|| {
            friendo_voice_dirs
                .iter()
                .flat_map(|app| super::game_stream::helper_candidates(app, "captura", ffmpeg_name))
                .find(|p| p.is_file())
        });

    let ffprobe = path_dirs
        .iter()
        .map(|d| d.join(ffprobe_name))
        .find(|p| p.is_file())
        .or_else(|| {
            ffmpeg
                .as_deref()
                .and_then(Path::parent)
                .map(|dir| dir.join(ffprobe_name))
                .filter(|p| p.is_file())
        })
        .or_else(|| {
            friendo_voice_dirs
                .iter()
                .flat_map(|app| {
                    [
                        app.join(ffprobe_name),
                        app.join("bin").join(ffprobe_name),
                        app.join("captura").join(ffprobe_name),
                    ]
                })
                .find(|p| p.is_file())
        });

    ToolPaths { ffmpeg, ffprobe }
}

async fn run_local_command(
    program: &Path,
    args: &[OsString],
    timeout: Duration,
) -> Result<std::process::Output> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let child = cmd
        .spawn()
        .with_context(|| format!("não foi possível iniciar {}", program.display()))?;

    match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(res) => res.with_context(|| format!("erro ao aguardar {}", program.display())),
        Err(_) => bail!(
            "tempo esgotado ({}ms) ao executar {}",
            timeout.as_millis(),
            program
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("subprocesso")
        ),
    }
}

#[derive(Debug, Deserialize)]
struct FfprobeOutput {
    #[serde(default)]
    streams: Vec<FfprobeStream>,
    #[serde(default)]
    format: Option<FfprobeFormat>,
}

#[derive(Debug, Deserialize)]
struct FfprobeStream {
    #[serde(default)]
    index: Option<u32>,
    #[serde(default)]
    codec_type: Option<String>,
    #[serde(default)]
    pix_fmt: Option<String>,
    #[serde(default)]
    color_transfer: Option<String>,
    #[serde(default)]
    color_primaries: Option<String>,
    #[serde(default)]
    color_space: Option<String>,
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    disposition: Option<FfprobeDisposition>,
    #[serde(default)]
    tags: Option<HashMap<String, String>>,
    #[serde(default)]
    side_data_list: Vec<FfprobeSideData>,
}

#[derive(Debug, Deserialize)]
struct FfprobeDisposition {
    #[serde(default)]
    attached_pic: i32,
}

#[derive(Debug, Deserialize)]
struct FfprobeSideData {
    #[serde(default)]
    side_data_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FfprobeFormat {
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    tags: Option<HashMap<String, String>>,
}

async fn probe_media(
    source: &Path,
    kind: MediaKind,
    tools: &ToolPaths,
    timeout: Duration,
) -> ProbeInfo {
    let mut info = if let Some(ffprobe) = tools.ffprobe.as_deref() {
        probe_with_ffprobe(ffprobe, source, kind, timeout)
            .await
            .unwrap_or_default()
    } else if kind == MediaKind::Video {
        if let Some(ffmpeg) = tools.ffmpeg.as_deref() {
            probe_with_ffmpeg_stderr(ffmpeg, source, timeout)
                .await
                .unwrap_or_default()
        } else {
            ProbeInfo::default()
        }
    } else {
        ProbeInfo::default()
    };

    // Supplement PNG HDR detection via the PNG cICP chunk (works even without ffprobe).
    if kind == MediaKind::Photo
        && info.hdr_transfer.is_none()
        && source
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("png"))
            .unwrap_or(false)
    {
        if let Some((transfer, primaries)) = read_png_cicp(source) {
            info.hdr_transfer = Some(transfer);
            if info.color_primaries.is_none() {
                info.color_primaries = primaries.map(str::to_string);
            }
            if info.color_space.is_none() {
                info.color_space = Some("gbr".to_string());
            }
        }
    }

    if kind == MediaKind::Photo {
        info.duration = None;
    }

    info
}

async fn probe_with_ffprobe(
    ffprobe: &Path,
    source: &Path,
    kind: MediaKind,
    timeout: Duration,
) -> Result<ProbeInfo> {
    let args: Vec<OsString> = vec![
        "-v".into(),
        "error".into(),
        "-protocol_whitelist".into(),
        "file".into(),
        "-print_format".into(),
        "json".into(),
        "-show_format".into(),
        "-show_streams".into(),
        source.as_os_str().to_os_string(),
    ];

    let out = run_local_command(ffprobe, &args, timeout).await?;
    if !out.status.success() {
        bail!("ffprobe retornou erro");
    }

    let parsed: FfprobeOutput =
        serde_json::from_slice(&out.stdout).context("JSON inválido retornado pelo ffprobe")?;

    let video_stream = parsed
        .streams
        .iter()
        .find(|s| {
            s.codec_type.as_deref() == Some("video")
                && s.disposition.as_ref().map(|d| d.attached_pic).unwrap_or(0) == 0
        })
        .or_else(|| {
            parsed
                .streams
                .iter()
                .find(|s| s.codec_type.as_deref() == Some("video"))
        });

    let mut info = ProbeInfo::default();
    if let Some(v) = video_stream {
        info.video_stream_index = v.index;
        info.pix_fmt = v.pix_fmt.clone();
        info.color_primaries = v.color_primaries.clone();
        info.color_space = v.color_space.clone();
        info.hdr_transfer = detect_hdr_transfer(v.color_transfer.as_deref(), &v.side_data_list);
    }

    if kind == MediaKind::Video {
        info.duration = extract_video_duration(parsed.format.as_ref(), video_stream);
    }

    Ok(info)
}

async fn probe_with_ffmpeg_stderr(
    ffmpeg: &Path,
    source: &Path,
    timeout: Duration,
) -> Result<ProbeInfo> {
    // `ffmpeg -i <file>` without outputs prints stream metadata to stderr and exits non-zero.
    let args: Vec<OsString> = vec![
        "-hide_banner".into(),
        "-nostdin".into(),
        "-protocol_whitelist".into(),
        "file".into(),
        "-i".into(),
        source.as_os_str().to_os_string(),
    ];
    let out = run_local_command(ffmpeg, &args, timeout).await?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    Ok(parse_ffmpeg_stderr_probe(&stderr))
}

fn parse_ffmpeg_stderr_probe(stderr: &str) -> ProbeInfo {
    let mut info = ProbeInfo::default();
    for line in stderr.lines() {
        let trimmed = line.trim();
        if info.duration.is_none() {
            if let Some(rest) = trimmed.strip_prefix("Duration:") {
                let token = rest.split(',').next().unwrap_or("").trim();
                info.duration = parse_hms_duration(token);
            }
        }
        if trimmed.contains("Video:") {
            let lower = trimmed.to_ascii_lowercase();
            if lower.contains("smpte2084") {
                info.hdr_transfer = Some(HdrTransfer::Pq);
            } else if lower.contains("arib-std-b67") {
                info.hdr_transfer = Some(HdrTransfer::Hlg);
            }
            if lower.contains("bt2020nc") {
                info.color_space = Some("bt2020nc".to_string());
                info.color_primaries = Some("bt2020".to_string());
            } else if lower.contains("bt2020") {
                info.color_primaries = Some("bt2020".to_string());
            }
        }
    }
    info
}

fn detect_hdr_transfer(
    color_transfer: Option<&str>,
    side_data_list: &[FfprobeSideData],
) -> Option<HdrTransfer> {
    if let Some(trc) = color_transfer.map(|s| s.trim().to_ascii_lowercase()) {
        match trc.as_str() {
            "smpte2084" => return Some(HdrTransfer::Pq),
            "arib-std-b67" => return Some(HdrTransfer::Hlg),
            "" | "unknown" | "unspecified" | "reserved" => {}
            // Explicit SDR transfer (bt709, iec61966-2-1, smpte170m, etc.)
            _ => return None,
        }
    }

    let has_hdr_side_data = side_data_list.iter().any(|sd| {
        sd.side_data_type
            .as_deref()
            .map(|t| {
                let l = t.to_ascii_lowercase();
                l.contains("mastering display")
                    || l.contains("content light level")
                    || l.contains("dovi")
                    || l.contains("dolby vision")
                    || l.contains("hdr dynamic")
            })
            .unwrap_or(false)
    });

    if has_hdr_side_data {
        Some(HdrTransfer::Pq)
    } else {
        None
    }
}

fn extract_video_duration(
    format: Option<&FfprobeFormat>,
    video: Option<&FfprobeStream>,
) -> Option<f64> {
    let parse_secs = |raw: Option<&str>| -> Option<f64> {
        let v = raw?.trim().parse::<f64>().ok()?;
        (v.is_finite() && v > 0.0).then_some(v)
    };

    if let Some(d) = parse_secs(format.and_then(|f| f.duration.as_deref())) {
        return Some(d);
    }
    if let Some(d) = parse_secs(video.and_then(|v| v.duration.as_deref())) {
        return Some(d);
    }

    let from_tags = |tags: Option<&HashMap<String, String>>| -> Option<f64> {
        let tags = tags?;
        for (k, v) in tags {
            if k.eq_ignore_ascii_case("duration") {
                if let Some(secs) = parse_hms_duration(v) {
                    return Some(secs);
                }
            }
        }
        None
    };

    from_tags(video.and_then(|v| v.tags.as_ref()))
        .or_else(|| from_tags(format.and_then(|f| f.tags.as_ref())))
}

fn parse_hms_duration(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("n/a") {
        return None;
    }
    let mut parts = s.split(':');
    let h: f64 = parts.next()?.trim().parse().ok()?;
    let m: f64 = parts.next()?.trim().parse().ok()?;
    let sec: f64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let total = h * 3600.0 + m * 60.0 + sec;
    (total.is_finite() && total > 0.0).then_some(total)
}

/// Reads the optional PNG `cICP` chunk before `IDAT` to identify PQ (16) or HLG (18) HDR PNGs.
fn read_png_cicp(path: &Path) -> Option<(HdrTransfer, Option<&'static str>)> {
    let mut file = File::open(path).ok()?;
    let mut sig = [0u8; 8];
    file.read_exact(&mut sig).ok()?;
    if sig != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return None;
    }

    for _ in 0..128 {
        let mut hdr = [0u8; 8];
        if file.read_exact(&mut hdr).is_err() {
            break;
        }
        let len = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as usize;
        let kind = &hdr[4..8];

        if kind == b"cICP" && len == 4 {
            let mut data = [0u8; 4];
            file.read_exact(&mut data).ok()?;
            let primaries = match data[0] {
                9 => Some("bt2020"),
                1 => Some("bt709"),
                12 => Some("smpte432"),
                _ => None,
            };
            let transfer = match data[1] {
                16 => HdrTransfer::Pq,
                18 => HdrTransfer::Hlg,
                _ => return None,
            };
            return Some((transfer, primaries));
        }

        if kind == b"IDAT" || kind == b"IEND" {
            break;
        }

        // Skip chunk payload + 4-byte CRC safely using seek.
        use std::io::{Seek, SeekFrom};
        let skip = (len as i64).checked_add(4)?;
        if file.seek(SeekFrom::Current(skip)).is_err() {
            break;
        }
    }
    None
}

fn choose_seek_seconds(kind: MediaKind, duration: Option<f64>) -> Option<f64> {
    if kind != MediaKind::Video {
        return None;
    }
    let d = duration?;
    if !d.is_finite() || d <= 0.5 {
        None
    } else if d <= 3.0 {
        Some((d * 0.25).min(d - 0.1).max(0.1))
    } else {
        Some((d * 0.15).min(3.0))
    }
}

fn is_rgb_probe(probe: &ProbeInfo) -> bool {
    if let Some(cs) = probe.color_space.as_deref() {
        if cs.eq_ignore_ascii_case("gbr") || cs.eq_ignore_ascii_case("rgb") {
            return true;
        }
    }
    if let Some(pf) = probe.pix_fmt.as_deref() {
        let l = pf.to_ascii_lowercase();
        if l.starts_with("rgb")
            || l.starts_with("bgr")
            || l.starts_with("gbr")
            || l.starts_with("rgba")
            || l.starts_with("bgra")
            || l.starts_with("argb")
            || l.starts_with("abgr")
        {
            return true;
        }
    }
    false
}

fn valid_zscale_primaries(raw: Option<&str>) -> &'static str {
    match raw.map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("bt2020") => "bt2020",
        Some("bt709") => "bt709",
        Some("smpte432") => "smpte432",
        Some("smpte431") => "smpte431",
        _ => "bt2020",
    }
}

fn valid_zscale_matrix(raw: Option<&str>) -> &'static str {
    match raw.map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("bt2020nc") => "bt2020nc",
        Some("bt2020c") => "bt2020c",
        Some("bt709") => "bt709",
        Some("smpte170m") => "smpte170m",
        Some("bt470bg") => "bt470bg",
        _ => "bt2020nc",
    }
}

fn build_filter_candidates(probe: &ProbeInfo) -> Vec<String> {
    let scale = format!(
        "scale='min({MAX_WIDTH},iw)':'min({MAX_HEIGHT},ih)':force_original_aspect_ratio=decrease"
    );
    let sdr_filter = format!("{scale},format=yuv420p");

    let Some(transfer) = probe.hdr_transfer else {
        return vec![sdr_filter];
    };

    let tin = transfer.ffmpeg_name();
    let pin = valid_zscale_primaries(probe.color_primaries.as_deref());

    let primary_hdr = if is_rgb_probe(probe) {
        format!(
            "format=gbrpf32le,zscale=pin={pin}:tin={tin}:min=gbr:rin=pc:t=linear:npl=203:m=gbr:r=pc,zscale=p=bt709:m=gbr:r=pc,tonemap=tonemap=mobius:desat=0,zscale=t=bt709:m=bt709:r=pc,{scale},format=yuv420p"
        )
    } else {
        let min = valid_zscale_matrix(probe.color_space.as_deref());
        format!(
            "zscale=pin={pin}:tin={tin}:min={min}:t=linear:npl=203,format=gbrpf32le,zscale=p=bt709,tonemap=tonemap=mobius:desat=0,zscale=t=bt709:m=bt709:r=pc,{scale},format=yuv420p"
        )
    };

    let auto_hdr = format!(
        "zscale=t=linear:npl=203,format=gbrpf32le,zscale=p=bt709,tonemap=tonemap=mobius:desat=0,zscale=t=bt709:m=bt709:r=pc,{scale},format=yuv420p"
    );

    vec![primary_hdr, auto_hdr, sdr_filter]
}

async fn render_with_ffmpeg(
    ffmpeg: &Path,
    source: &Path,
    output: &Path,
    kind: MediaKind,
    probe: &ProbeInfo,
    timeout: Duration,
) -> Result<()> {
    let filters = build_filter_candidates(probe);
    let initial_seek = choose_seek_seconds(kind, probe.duration);
    let seek_attempts: Vec<Option<f64>> = match initial_seek {
        Some(s) => vec![Some(s), None],
        None => vec![None],
    };

    let mut last_err: Option<anyhow::Error> = None;

    for (idx, vf) in filters.iter().enumerate() {
        for &seek in &seek_attempts {
            let _ = fs::remove_file(output);
            match run_ffmpeg_once(
                ffmpeg,
                source,
                output,
                probe.video_stream_index,
                seek,
                vf,
                timeout,
            )
            .await
            {
                Ok(()) if is_valid_jpeg_file(output) => {
                    if probe.hdr_transfer.is_some() && idx == filters.len() - 1 {
                        tracing::warn!(
                            path = %source.display(),
                            "prévia HDR gerada sem tone mapping (zscale/tonemap indisponível neste ffmpeg)"
                        );
                    }
                    return Ok(());
                }
                Ok(()) => {
                    last_err = Some(anyhow!("ffmpeg terminou sem gravar um frame JPEG válido"));
                }
                Err(e) => {
                    last_err = Some(e);
                }
            }
        }
    }

    Err(last_err.unwrap_or_else(|| anyhow!("ffmpeg não conseguiu gerar a prévia")))
}

async fn run_ffmpeg_once(
    ffmpeg: &Path,
    source: &Path,
    output: &Path,
    stream_index: Option<u32>,
    seek_secs: Option<f64>,
    vf: &str,
    timeout: Duration,
) -> Result<()> {
    let mut args: Vec<OsString> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-y".into(),
        "-protocol_whitelist".into(),
        "file".into(),
    ];

    if let Some(sec) = seek_secs {
        args.push("-ss".into());
        args.push(format!("{sec:.3}").into());
    }

    args.push("-i".into());
    args.push(source.as_os_str().to_os_string());

    args.push("-map".into());
    match stream_index {
        Some(i) => args.push(format!("0:{i}").into()),
        None => args.push("0:v:0".into()),
    }

    args.extend([
        OsString::from("-frames:v"),
        OsString::from("1"),
        OsString::from("-vf"),
        OsString::from(vf),
        OsString::from("-color_range"),
        OsString::from("pc"),
        OsString::from("-f"),
        OsString::from("mjpeg"),
        OsString::from("-q:v"),
        OsString::from("4"),
        output.as_os_str().to_os_string(),
    ]);

    let out = run_local_command(ffmpeg, &args, timeout).await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let msg = stderr.trim();
        if msg.is_empty() {
            bail!("ffmpeg saiu com código {:?}", out.status.code());
        } else {
            bail!("ffmpeg falhou: {msg}");
        }
    }
    Ok(())
}

fn render_photo_with_image(
    source: &Path,
    output: &Path,
    hdr_transfer: Option<HdrTransfer>,
    primaries_bt2020: bool,
) -> Result<()> {
    let img = image::open(source)
        .with_context(|| format!("não foi possível abrir a imagem {}", source.display()))?;
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        bail!("imagem com dimensões inválidas ({w}x{h})");
    }

    let resized = if w > MAX_WIDTH || h > MAX_HEIGHT {
        img.resize(MAX_WIDTH, MAX_HEIGHT, FilterType::Triangle)
    } else {
        img
    };

    let rgb: RgbImage = if let Some(transfer) = hdr_transfer {
        tonemap_hdr_image_to_srgb(&resized, transfer, primaries_bt2020)
    } else if resized.color().has_alpha() {
        composite_alpha_over_black(&resized)
    } else {
        resized.to_rgb8()
    };

    let file = File::create(output)
        .with_context(|| format!("não foi possível criar arquivo {}", output.display()))?;
    let mut writer = BufWriter::new(file);
    let mut encoder = JpegEncoder::new_with_quality(&mut writer, JPEG_QUALITY_IMAGE);
    encoder
        .encode_image(&rgb)
        .context("falha ao codificar miniatura JPEG")?;
    Ok(())
}

fn composite_alpha_over_black(img: &DynamicImage) -> RgbImage {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut out = RgbImage::new(w, h);
    for (dst, src) in out.pixels_mut().zip(rgba.pixels()) {
        let a = src[3] as u16;
        dst[0] = ((src[0] as u16 * a + 127) / 255) as u8;
        dst[1] = ((src[1] as u16 * a + 127) / 255) as u8;
        dst[2] = ((src[2] as u16 * a + 127) / 255) as u8;
    }
    out
}

fn tonemap_hdr_image_to_srgb(
    img: &DynamicImage,
    transfer: HdrTransfer,
    primaries_bt2020: bool,
) -> RgbImage {
    let f32_img = img.to_rgb32f();
    let (w, h) = f32_img.dimensions();
    let mut out = RgbImage::new(w, h);

    let white_scale = 1.0 / hable_curve(11.2);

    for (dst, src) in out.pixels_mut().zip(f32_img.pixels()) {
        let (mut r, mut g, mut b) = match transfer {
            HdrTransfer::Pq => (
                pq_eotf_sdr_relative(src[0]),
                pq_eotf_sdr_relative(src[1]),
                pq_eotf_sdr_relative(src[2]),
            ),
            HdrTransfer::Hlg => hlg_to_linear_sdr_relative(src[0], src[1], src[2]),
        };

        if primaries_bt2020 {
            let r709 = (1.6604910 * r - 0.5876411 * g - 0.0728499 * b).max(0.0);
            let g709 = (-0.1245505 * r + 1.1328999 * g - 0.0083494 * b).max(0.0);
            let b709 = (-0.0181508 * r - 0.1005789 * g + 1.1187297 * b).max(0.0);
            r = r709;
            g = g709;
            b = b709;
        }

        let tr = (hable_curve(r * 2.0) * white_scale).clamp(0.0, 1.0);
        let tg = (hable_curve(g * 2.0) * white_scale).clamp(0.0, 1.0);
        let tb = (hable_curve(b * 2.0) * white_scale).clamp(0.0, 1.0);

        dst[0] = (linear_to_srgb(tr) * 255.0).round().clamp(0.0, 255.0) as u8;
        dst[1] = (linear_to_srgb(tg) * 255.0).round().clamp(0.0, 255.0) as u8;
        dst[2] = (linear_to_srgb(tb) * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    out
}

fn pq_eotf_sdr_relative(v: f32) -> f32 {
    const M1: f32 = 2610.0 / 16384.0;
    const M2: f32 = 2523.0 / 32.0;
    const C1: f32 = 3424.0 / 4096.0;
    const C2: f32 = 2413.0 / 128.0;
    const C3: f32 = 2392.0 / 128.0;

    let p = v.clamp(0.0, 1.0).powf(1.0 / M2);
    let num = (p - C1).max(0.0);
    let den = (C2 - C3 * p).max(1e-7);
    (num / den).powf(1.0 / M1) * 100.0
}

fn hlg_inv_oetf(v: f32) -> f32 {
    const A: f32 = 0.17883277;
    const B: f32 = 0.28466892;
    const C: f32 = 0.55991073;
    let e = v.clamp(0.0, 1.0);
    if e <= 0.5 {
        (e * e) / 3.0
    } else {
        (((e - C) / A).exp() + B) / 12.0
    }
}

fn hlg_to_linear_sdr_relative(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let lr = hlg_inv_oetf(r);
    let lg = hlg_inv_oetf(g);
    let lb = hlg_inv_oetf(b);
    let ys = (0.2627 * lr + 0.6780 * lg + 0.0593 * lb).max(0.0);
    let gain = if ys > 0.0 { ys.powf(0.2) * 10.0 } else { 0.0 };
    (lr * gain, lg * gain, lb * gain)
}

fn hable_curve(x: f32) -> f32 {
    const A: f32 = 0.15;
    const B: f32 = 0.50;
    const C: f32 = 0.10;
    const D: f32 = 0.20;
    const E: f32 = 0.02;
    const F: f32 = 0.30;
    ((x * (A * x + C * B) + D * E) / (x * (A * x + B) + D * F)) - (E / F)
}

fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let p =
                std::env::temp_dir().join(format!("{prefix}_{}", uuid::Uuid::new_v4().simple()));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sha256_file(path: &Path) -> Vec<u8> {
        let data = fs::read(path).unwrap();
        Sha256::digest(&data).to_vec()
    }

    fn write_sample_png(path: &Path, w: u32, h: u32) {
        let mut img = RgbImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let r = ((x * 255) / w.max(1)) as u8;
                let g = ((y * 255) / h.max(1)) as u8;
                let b = (((x + y) * 127) / (w + h).max(1)) as u8;
                img.put_pixel(x, y, image::Rgb([r, g, b]));
            }
        }
        img.save(path).unwrap();
    }

    /// Inserts a PNG `cICP` chunk right after `IHDR` with valid CRC32.
    fn inject_png_cicp(png_path: &Path, primaries: u8, transfer: u8, matrix: u8, full_range: u8) {
        let bytes = fs::read(png_path).unwrap();
        assert!(bytes.len() > 33 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n");
        let ihdr_len = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        let insert_at = 8 + 4 + 4 + ihdr_len + 4;

        let payload = [primaries, transfer, matrix, full_range];
        let mut crc_input = Vec::with_capacity(8);
        crc_input.extend_from_slice(b"cICP");
        crc_input.extend_from_slice(&payload);
        let crc = crc32fast::hash(&crc_input);

        let mut out = Vec::with_capacity(bytes.len() + 16);
        out.extend_from_slice(&bytes[..insert_at]);
        out.extend_from_slice(&(4u32.to_be_bytes()));
        out.extend_from_slice(b"cICP");
        out.extend_from_slice(&payload);
        out.extend_from_slice(&crc.to_be_bytes());
        out.extend_from_slice(&bytes[insert_at..]);
        fs::write(png_path, out).unwrap();
    }

    fn test_config_no_ffmpeg(max_cache_bytes: u64) -> PreviewConfig {
        PreviewConfig {
            tools: Some(ToolPaths {
                ffmpeg: None,
                ffprobe: None,
            }),
            max_cache_bytes,
            probe_timeout: DEFAULT_PROBE_TIMEOUT,
            render_timeout: DEFAULT_RENDER_TIMEOUT,
            semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_JOBS)),
        }
    }

    #[test]
    fn preview_struct_serializes_expected_json_contract() {
        let p = Preview {
            path: r"C:\cache\abc.jpg".into(),
            hdr: true,
            duration: Some(12.5),
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["path"], r"C:\cache\abc.jpg");
        assert_eq!(v["hdr"], true);
        assert_eq!(v["duration"], 12.5);
        let roundtrip: Preview = serde_json::from_value(v).unwrap();
        assert_eq!(roundtrip, p);
    }

    #[test]
    fn cache_key_depends_on_path_size_and_mtime() {
        let p1 = Path::new(r"C:\Captures\Game\Shot.png");
        let p2 = Path::new(r"C:\Captures\Game\Other.png");
        let k1 = build_cache_key(p1, 1000, 555);
        assert_eq!(k1.len(), 32);
        assert_eq!(k1, build_cache_key(p1, 1000, 555));
        #[cfg(windows)]
        assert_eq!(
            k1,
            build_cache_key(Path::new(r"c:\captures\game\shot.png"), 1000, 555)
        );
        assert_ne!(k1, build_cache_key(p2, 1000, 555));
        assert_ne!(k1, build_cache_key(p1, 1001, 555));
        assert_ne!(k1, build_cache_key(p1, 1000, 556));
    }

    #[test]
    fn tool_discovery_prefers_path_and_falls_back_to_friendo_voice() {
        let tmp = TempDir::new("friendo_tools");
        let path_dir = tmp.path().join("path_bin");
        let fv_app = tmp.path().join("Friendo Voice Beta");
        let fv_captura = fv_app.join("captura");
        let fv_bin = fv_app.join("bin");
        fs::create_dir_all(&path_dir).unwrap();
        fs::create_dir_all(&fv_captura).unwrap();
        fs::create_dir_all(&fv_bin).unwrap();

        let fv_ffmpeg = fv_captura.join("Friendo Voice Beta.exe");
        let fv_ffprobe = fv_bin.join(if cfg!(windows) {
            "ffprobe.exe"
        } else {
            "ffprobe"
        });
        fs::write(&fv_ffmpeg, b"stub").unwrap();
        fs::write(&fv_ffprobe, b"stub").unwrap();

        // When PATH is empty, falls back to Friendo Voice layout.
        let found_fallback = find_tools_in(&[path_dir.clone()], &[fv_app.clone()]);
        assert_eq!(found_fallback.ffmpeg.as_deref(), Some(fv_ffmpeg.as_path()));
        assert_eq!(
            found_fallback.ffprobe.as_deref(),
            Some(fv_ffprobe.as_path())
        );

        // When PATH has ffmpeg, PATH wins (and sibling ffprobe is picked if present).
        let path_ffmpeg = path_dir.join(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        });
        let path_ffprobe = path_dir.join(if cfg!(windows) {
            "ffprobe.exe"
        } else {
            "ffprobe"
        });
        fs::write(&path_ffmpeg, b"stub").unwrap();
        fs::write(&path_ffprobe, b"stub").unwrap();

        let found_path = find_tools_in(&[path_dir], &[fv_app]);
        assert_eq!(found_path.ffmpeg.as_deref(), Some(path_ffmpeg.as_path()));
        assert_eq!(found_path.ffprobe.as_deref(), Some(path_ffprobe.as_path()));
    }

    #[test]
    fn parses_hms_duration_and_ffmpeg_stderr_probe() {
        assert_eq!(parse_hms_duration("00:01:30.500"), Some(90.5));
        assert_eq!(parse_hms_duration("01:00:00.0"), Some(3600.0));
        assert_eq!(parse_hms_duration("N/A"), None);

        let stderr = "  Duration: 00:00:12.34, start: 0.000000\n  Stream #0:0: Video: hevc, yuv420p10le(tv, bt2020nc/bt2020/smpte2084), 1920x1080\n";
        let probed = parse_ffmpeg_stderr_probe(stderr);
        assert_eq!(probed.hdr_transfer, Some(HdrTransfer::Pq));
        assert!((probed.duration.unwrap() - 12.34).abs() < 1e-6);
    }

    #[tokio::test]
    async fn rejects_missing_unsupported_and_network_inputs() {
        let tmp = TempDir::new("friendo_invalid");
        let data_dir = tmp.path().join("data");

        assert!(
            preview(data_dir.clone(), PathBuf::from("https://example.com/a.mp4"))
                .await
                .is_err()
        );
        assert!(preview(data_dir.clone(), tmp.path().join("missing.mp4"))
            .await
            .is_err());

        let txt = tmp.path().join("notes.txt");
        fs::write(&txt, b"hello").unwrap();
        assert!(preview(data_dir, txt).await.is_err());
    }

    #[tokio::test]
    async fn photo_fallback_without_ffmpeg_resizes_preserves_small_and_keeps_original_intact() {
        let tmp = TempDir::new("friendo_img_fallback");
        let data_dir = tmp.path().join("data");

        // Oversized 960x540 PNG -> resized to 480x270 JPEG
        let big = tmp.path().join("big.png");
        write_sample_png(&big, 960, 540);
        let orig_hash = sha256_file(&big);
        let orig_mtime = fs::metadata(&big).unwrap().modified().unwrap();

        let res = preview_with_config(
            data_dir.clone(),
            big.clone(),
            test_config_no_ffmpeg(DEFAULT_MAX_CACHE_BYTES),
        )
        .await
        .unwrap();

        assert!(!res.hdr);
        assert_eq!(res.duration, None);
        let thumb = image::open(&res.path).unwrap();
        assert_eq!(thumb.dimensions(), (480, 270));
        assert!(is_valid_jpeg_file(Path::new(&res.path)));
        assert_eq!(sha256_file(&big), orig_hash);
        assert_eq!(fs::metadata(&big).unwrap().modified().unwrap(), orig_mtime);

        // Small 200x120 PNG -> must NOT be upscaled
        let small = tmp.path().join("small.png");
        write_sample_png(&small, 200, 120);
        let res_small = preview_with_config(
            data_dir,
            small,
            test_config_no_ffmpeg(DEFAULT_MAX_CACHE_BYTES),
        )
        .await
        .unwrap();
        let small_thumb = image::open(&res_small.path).unwrap();
        assert_eq!(small_thumb.dimensions(), (200, 120));
    }

    #[tokio::test]
    async fn photo_fallback_detects_and_tonemaps_hdr_cicp_png_without_ffmpeg() {
        let tmp = TempDir::new("friendo_hdr_png_fallback");
        let data_dir = tmp.path().join("data");
        let hdr_png = tmp.path().join("pq_shot.png");

        // PQ ~0.508 encodes 100 nits SDR white (~130 in 8-bit). After tone mapping to SDR,
        // the output JPEG should be noticeably brighter than raw un-tonemapped 130/255 gray.
        let img = RgbImage::from_pixel(640, 360, image::Rgb([130, 130, 130]));
        img.save(&hdr_png).unwrap();
        inject_png_cicp(&hdr_png, 9, 16, 0, 1); // BT.2020 + PQ (ST 2084)

        let res = preview_with_config(
            data_dir,
            hdr_png,
            test_config_no_ffmpeg(DEFAULT_MAX_CACHE_BYTES),
        )
        .await
        .unwrap();

        assert!(res.hdr, "PNG com chunk cICP PQ deve marcar hdr=true");
        assert_eq!(res.duration, None);
        let decoded = image::open(&res.path).unwrap().to_rgb8();
        assert_eq!(decoded.dimensions(), (480, 270));
        let center = decoded.get_pixel(240, 135);
        assert!(
            center[0] > 165,
            "tone mapping PQ->SDR deve elevar 100 nits acima do cinza cru (130), obteve {}",
            center[0]
        );
    }

    #[tokio::test]
    async fn photo_falls_back_to_image_when_ffmpeg_fails() {
        let tmp = TempDir::new("friendo_bad_ffmpeg_photo");
        let data_dir = tmp.path().join("data");
        let photo = tmp.path().join("shot.png");
        write_sample_png(&photo, 800, 450);

        let cfg = PreviewConfig {
            tools: Some(ToolPaths {
                ffmpeg: Some(tmp.path().join("nonexistent_ffmpeg.exe")),
                ffprobe: None,
            }),
            max_cache_bytes: DEFAULT_MAX_CACHE_BYTES,
            probe_timeout: DEFAULT_PROBE_TIMEOUT,
            render_timeout: DEFAULT_RENDER_TIMEOUT,
            semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_JOBS)),
        };

        let res = preview_with_config(data_dir, photo, cfg).await.unwrap();
        assert!(!res.hdr);
        assert_eq!(res.duration, None);
        assert_eq!(image::open(&res.path).unwrap().dimensions(), (480, 270));
    }

    #[tokio::test]
    async fn video_without_ffmpeg_returns_error() {
        let tmp = TempDir::new("friendo_no_ffmpeg_video");
        let data_dir = tmp.path().join("data");
        let fake_mp4 = tmp.path().join("clip.mp4");
        fs::write(&fake_mp4, b"not-a-real-mp4").unwrap();

        let err = preview_with_config(
            data_dir,
            fake_mp4,
            test_config_no_ffmpeg(DEFAULT_MAX_CACHE_BYTES),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("ffmpeg"));
    }

    #[tokio::test]
    async fn cache_hits_reuse_entry_and_source_change_invalidates() {
        let tmp = TempDir::new("friendo_cache_hit");
        let data_dir = tmp.path().join("data");
        let photo = tmp.path().join("shot.png");
        write_sample_png(&photo, 640, 360);

        let first = preview_with_config(
            data_dir.clone(),
            photo.clone(),
            test_config_no_ffmpeg(DEFAULT_MAX_CACHE_BYTES),
        )
        .await
        .unwrap();
        let first_mtime = fs::metadata(&first.path).unwrap().modified().unwrap();

        // Second call with identical file hits cache without rewriting JPEG.
        let second = preview_with_config(
            data_dir.clone(),
            photo.clone(),
            test_config_no_ffmpeg(DEFAULT_MAX_CACHE_BYTES),
        )
        .await
        .unwrap();
        assert_eq!(first, second);
        assert_eq!(
            fs::metadata(&second.path).unwrap().modified().unwrap(),
            first_mtime
        );

        // Changing source size invalidates cache key and creates a new entry.
        write_sample_png(&photo, 800, 450);
        let third = preview_with_config(
            data_dir,
            photo,
            test_config_no_ffmpeg(DEFAULT_MAX_CACHE_BYTES),
        )
        .await
        .unwrap();
        assert_ne!(first.path, third.path);
        assert!(Path::new(&third.path).is_file());
    }

    #[tokio::test]
    async fn cache_disk_limit_evicts_oldest_entries_keeping_newest() {
        let tmp = TempDir::new("friendo_cache_limit");
        let data_dir = tmp.path().join("data");

        let mut previews = Vec::new();
        for i in 0..4u32 {
            let p = tmp.path().join(format!("img_{i}.png"));
            write_sample_png(&p, 640 + i * 20, 360 + i * 10);
            let res = preview_with_config(
                data_dir.clone(),
                p,
                test_config_no_ffmpeg(DEFAULT_MAX_CACHE_BYTES),
            )
            .await
            .unwrap();
            // Stagger file timestamps deterministically so eviction order is unambiguous.
            let ts = UNIX_EPOCH + Duration::from_secs(1_700_000_000 + (i as u64) * 60);
            let jpg = PathBuf::from(&res.path);
            let json = jpg.with_extension("json");
            let _ = OpenOptions::new()
                .write(true)
                .open(&jpg)
                .unwrap()
                .set_modified(ts);
            let _ = OpenOptions::new()
                .write(true)
                .open(&json)
                .unwrap()
                .set_modified(ts);
            previews.push(res);
        }

        // Now trigger a 5th preview with a tight limit that fits only ~1-2 entries.
        let p_last = tmp.path().join("img_last.png");
        write_sample_png(&p_last, 720, 405);
        let one_size = fs::metadata(&previews[0].path).unwrap().len() + 200;
        let tight_limit = one_size + one_size / 2;

        let newest =
            preview_with_config(data_dir.clone(), p_last, test_config_no_ffmpeg(tight_limit))
                .await
                .unwrap();

        assert!(
            Path::new(&newest.path).is_file(),
            "newest preview must survive"
        );
        assert!(
            !Path::new(&previews[0].path).exists(),
            "oldest preview must be evicted when over disk limit"
        );

        let cache_dir = data_dir.join(CACHE_SUBDIR);
        let remaining_bytes: u64 = fs::read_dir(&cache_dir)
            .unwrap()
            .flatten()
            .filter_map(|e| e.metadata().ok().map(|m| m.len()))
            .sum();
        assert!(
            remaining_bytes <= tight_limit.max(fs::metadata(&newest.path).unwrap().len() + 256),
            "cache bytes ({remaining_bytes}) exceeded tight limit ({tight_limit})"
        );
    }

    #[tokio::test]
    async fn concurrent_requests_deduplicate_and_succeed_cleanly() {
        let tmp = TempDir::new("friendo_concurrent");
        let data_dir = tmp.path().join("data");
        let shared_photo = tmp.path().join("shared.png");
        write_sample_png(&shared_photo, 800, 600);

        let sem = Arc::new(Semaphore::new(2));
        let mut handles = Vec::new();

        // 4 concurrent calls on the exact same source + 3 distinct sources.
        for _ in 0..4 {
            let cfg = PreviewConfig {
                tools: Some(ToolPaths {
                    ffmpeg: None,
                    ffprobe: None,
                }),
                max_cache_bytes: DEFAULT_MAX_CACHE_BYTES,
                probe_timeout: DEFAULT_PROBE_TIMEOUT,
                render_timeout: DEFAULT_RENDER_TIMEOUT,
                semaphore: sem.clone(),
            };
            let d = data_dir.clone();
            let s = shared_photo.clone();
            handles.push(tokio::spawn(
                async move { preview_with_config(d, s, cfg).await },
            ));
        }

        for i in 0..3 {
            let p = tmp.path().join(format!("distinct_{i}.png"));
            write_sample_png(&p, 640, 360);
            let cfg = PreviewConfig {
                tools: Some(ToolPaths {
                    ffmpeg: None,
                    ffprobe: None,
                }),
                max_cache_bytes: DEFAULT_MAX_CACHE_BYTES,
                probe_timeout: DEFAULT_PROBE_TIMEOUT,
                render_timeout: DEFAULT_RENDER_TIMEOUT,
                semaphore: sem.clone(),
            };
            let d = data_dir.clone();
            handles.push(tokio::spawn(
                async move { preview_with_config(d, p, cfg).await },
            ));
        }

        let mut results = Vec::new();
        for h in handles {
            results.push(h.await.unwrap().unwrap());
        }

        // All 4 calls for the same photo must resolve to the exact same cached JPEG.
        for r in &results[1..4] {
            assert_eq!(r, &results[0]);
        }
        // No stray .tmp files left behind.
        let leftover_tmp = fs::read_dir(data_dir.join(CACHE_SUBDIR))
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(leftover_tmp, 0);
    }

    #[tokio::test]
    async fn semaphore_bounds_active_workers() {
        let sem = Arc::new(Semaphore::new(MAX_CONCURRENT_JOBS));
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));

        let mut handles = Vec::new();
        for _ in 0..8 {
            let s = sem.clone();
            let a = active.clone();
            let p = peak.clone();
            handles.push(tokio::spawn(async move {
                let _permit = s.acquire().await.unwrap();
                let cur = a.fetch_add(1, Ordering::SeqCst) + 1;
                p.fetch_max(cur, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(30)).await;
                a.fetch_sub(1, Ordering::SeqCst);
            }));
        }
        for h in handles {
            h.await.unwrap();
        }
        assert!(peak.load(Ordering::SeqCst) <= MAX_CONCURRENT_JOBS);
    }

    #[tokio::test]
    async fn subprocess_timeout_aborts_hanging_command() {
        let started = std::time::Instant::now();
        #[cfg(windows)]
        let (prog, args): (PathBuf, Vec<OsString>) = (
            PathBuf::from("ping.exe"),
            vec!["127.0.0.1".into(), "-n".into(), "10".into()],
        );
        #[cfg(not(windows))]
        let (prog, args): (PathBuf, Vec<OsString>) = (PathBuf::from("sleep"), vec!["10".into()]);

        let res = run_local_command(&prog, &args, Duration::from_millis(200)).await;
        assert!(res.is_err(), "hanging command must time out");
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "timeout took too long: {:?}",
            started.elapsed()
        );
    }

    async fn run_ffmpeg_fixture(ffmpeg: &Path, args: &[&str]) -> bool {
        let os_args: Vec<OsString> = args.iter().map(OsString::from).collect();
        match run_local_command(ffmpeg, &os_args, Duration::from_secs(30)).await {
            Ok(out) => out.status.success(),
            Err(_) => false,
        }
    }

    #[tokio::test]
    async fn real_ffmpeg_sdr_video_mkv_and_unicode_photo() {
        let tools = discover_tools();
        let Some(ffmpeg) = tools.ffmpeg.as_deref() else {
            eprintln!("skipping real_ffmpeg_sdr_video_mkv_and_unicode_photo: ffmpeg not found");
            return;
        };

        let tmp = TempDir::new("friendo_real_sdr");
        let data_dir = tmp.path().join("data");

        // 1) SDR MP4 (2.5s, 640x360)
        let mp4 = tmp.path().join("sdr_clip.mp4");
        assert!(
            run_ffmpeg_fixture(
                ffmpeg,
                &[
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=640x360:duration=2.5:rate=30",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                    &mp4.to_string_lossy(),
                ],
            )
            .await,
            "failed to synthesize SDR MP4 fixture"
        );
        let mp4_hash = sha256_file(&mp4);

        let mp4_prev = preview(data_dir.clone(), mp4.clone()).await.unwrap();
        assert!(!mp4_prev.hdr);
        let dur = mp4_prev.duration.expect("MP4 deve informar duração");
        assert!((dur - 2.5).abs() < 0.3, "duração inesperada: {dur}");
        let mp4_img = image::open(&mp4_prev.path).unwrap();
        assert_eq!(mp4_img.dimensions(), (480, 270));
        assert_eq!(
            sha256_file(&mp4),
            mp4_hash,
            "original MP4 must stay untouched"
        );

        // 2) SDR MKV (1.5s, portrait 360x640 -> should fit inside 480x270 as ~152x270)
        let mkv = tmp.path().join("portrait.mkv");
        assert!(
            run_ffmpeg_fixture(
                ffmpeg,
                &[
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=360x640:duration=1.5:rate=30",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                    &mkv.to_string_lossy(),
                ],
            )
            .await
        );
        let mkv_prev = preview(data_dir.clone(), mkv).await.unwrap();
        assert!(!mkv_prev.hdr);
        let mkv_dur = mkv_prev.duration.expect("MKV deve informar duração");
        assert!(
            (mkv_dur - 1.5).abs() < 0.3,
            "duração MKV inesperada: {mkv_dur}"
        );
        let (mw, mh) = image::open(&mkv_prev.path).unwrap().dimensions();
        assert!(mw <= MAX_WIDTH && mh <= MAX_HEIGHT && mh == MAX_HEIGHT && mw < 200);

        // 3) Photo with Unicode + `%` + odd dimensions (641x361)
        let weird_png = tmp.path().join("Captura 100% Épica (1).png");
        write_sample_png(&weird_png, 641, 361);
        let photo_prev = preview(data_dir, weird_png).await.unwrap();
        assert!(!photo_prev.hdr);
        assert_eq!(photo_prev.duration, None);
        let (pw, ph) = image::open(&photo_prev.path).unwrap().dimensions();
        assert!(pw <= MAX_WIDTH && ph <= MAX_HEIGHT);
    }

    #[tokio::test]
    async fn real_ffmpeg_hdr_pq_hlg_videos_and_hdr_png_are_detected_and_tonemapped() {
        let tools = discover_tools();
        let (Some(ffmpeg), Some(_ffprobe)) = (tools.ffmpeg.as_deref(), tools.ffprobe.as_deref())
        else {
            eprintln!("skipping HDR test: ffmpeg/ffprobe not available");
            return;
        };

        let tmp = TempDir::new("friendo_real_hdr");
        let data_dir = tmp.path().join("data");

        // 1) 10-bit HEVC PQ (SMPTE ST 2084) clip — bright 200-nit gray/colored patch encoded in PQ
        let pq_mp4 = tmp.path().join("hdr_pq.mp4");
        let pq_ok = run_ffmpeg_fixture(
            ffmpeg,
            &[
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360:duration=1.5:rate=30",
                "-c:v",
                "libx265",
                "-pix_fmt",
                "yuv420p10le",
                "-color_primaries",
                "bt2020",
                "-color_trc",
                "smpte2084",
                "-colorspace",
                "bt2020nc",
                "-x265-params",
                "log-level=error:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc",
                &pq_mp4.to_string_lossy(),
            ],
        )
        .await;
        assert!(pq_ok, "failed to synthesize 10-bit PQ HEVC fixture");
        let pq_hash = sha256_file(&pq_mp4);

        let pq_prev = preview(data_dir.clone(), pq_mp4.clone()).await.unwrap();
        assert!(pq_prev.hdr, "PQ MP4 deve retornar hdr=true");
        let pq_dur = pq_prev.duration.expect("PQ MP4 deve retornar duração");
        assert!((pq_dur - 1.5).abs() < 0.3);
        let pq_img = image::open(&pq_prev.path).unwrap();
        assert_eq!(pq_img.dimensions(), (480, 270));
        assert_eq!(sha256_file(&pq_mp4), pq_hash);

        // 2) 10-bit HEVC HLG (ARIB STD-B67) clip
        let hlg_mp4 = tmp.path().join("hdr_hlg.mp4");
        let hlg_ok = run_ffmpeg_fixture(
            ffmpeg,
            &[
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360:duration=1.5:rate=30",
                "-c:v",
                "libx265",
                "-pix_fmt",
                "yuv420p10le",
                "-color_primaries",
                "bt2020",
                "-color_trc",
                "arib-std-b67",
                "-colorspace",
                "bt2020nc",
                "-x265-params",
                "log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc",
                &hlg_mp4.to_string_lossy(),
            ],
        )
        .await;
        assert!(hlg_ok, "failed to synthesize 10-bit HLG HEVC fixture");

        let hlg_prev = preview(data_dir.clone(), hlg_mp4).await.unwrap();
        assert!(hlg_prev.hdr, "HLG MP4 deve retornar hdr=true");
        let hlg_dur = hlg_prev.duration.expect("HLG MP4 deve retornar duração");
        assert!((hlg_dur - 1.5).abs() < 0.3);
        assert_eq!(
            image::open(&hlg_prev.path).unwrap().dimensions(),
            (480, 270)
        );

        // 3) 16-bit RGB HDR PQ PNG (cICP)
        let hdr_png = tmp.path().join("hdr_pq.png");
        let png_ok = run_ffmpeg_fixture(
            ffmpeg,
            &[
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=0x828282:s=800x600:d=0.1:r=1",
                "-frames:v",
                "1",
                "-vf",
                "format=rgb48be,setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=gbr",
                &hdr_png.to_string_lossy(),
            ],
        )
        .await;
        assert!(png_ok, "failed to synthesize 16-bit HDR PNG fixture");

        let png_prev = preview(data_dir, hdr_png).await.unwrap();
        assert!(png_prev.hdr, "HDR PNG (smpte2084) deve retornar hdr=true");
        assert_eq!(png_prev.duration, None);
        let decoded = image::open(&png_prev.path).unwrap().to_rgb8();
        let (pw, ph) = decoded.dimensions();
        assert!(pw <= MAX_WIDTH && ph <= MAX_HEIGHT && ph == MAX_HEIGHT);
        // Tone-mapped 0x82 (~0.51 PQ ≈ 100 nits) with npl=203 + mobius should render clearly
        // above washed-out raw PQ gray (~130) without clipping to white.
        let px = decoded.get_pixel(pw / 2, ph / 2);
        assert!(
            px[0] > 165 && px[0] < 245,
            "tone mapping via FFmpeg zscale+tonemap deveria mapear 100 nits PQ para SDR equilibrado, obteve {:?}",
            px
        );
    }
}
