use crate::models::{LyricsLine, MusicTrack, SmtcMediaState};
use anyhow::{bail, Context, Result};
use lofty::prelude::*;
use regex::Regex;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use walkdir::WalkDir;

const AUDIO_EXTS: &[&str] = &[
    "mp3", "flac", "ogg", "opus", "wav", "m4a", "aac", "wma", "aiff",
];
const COVER_FILENAMES: &[&str] = &[
    "cover.jpg",
    "cover.jpeg",
    "cover.png",
    "cover.webp",
    "folder.jpg",
    "folder.jpeg",
    "folder.png",
    "album.jpg",
    "front.jpg",
];

/// Scans one or more music directories, grouping tracks by folder (= album fallback),
/// reading audio tags & duration with `lofty`, and resolving folder or embedded cover art.
pub fn scan_music_folders(folders: &[PathBuf], cover_cache_dir: &Path) -> Vec<MusicTrack> {
    let _ = std::fs::create_dir_all(cover_cache_dir);
    let mut folder_cover_cache: HashMap<PathBuf, Option<String>> = HashMap::new();
    let mut tracks: Vec<MusicTrack> = Vec::new();

    for root in folders {
        if !root.exists() {
            continue;
        }
        for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_lowercase())
                .unwrap_or_default();
            if !AUDIO_EXTS.contains(&ext.as_str()) {
                continue;
            }

            let parent_dir = path.parent().unwrap_or(root).to_path_buf();
            let folder_name = parent_dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Músicas")
                .to_string();

            let file_stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Faixa")
                .to_string();

            let mut title = file_stem.clone();
            let mut artist = "Artista Desconhecido".to_string();
            let mut album = folder_name.clone();
            let mut duration_sec = 0.0f64;

            let folder_cover = folder_cover_cache
                .entry(parent_dir.clone())
                .or_insert_with(|| find_folder_cover(&parent_dir))
                .clone();
            let mut cover_path = folder_cover;

            if let Ok(tagged) = lofty::read_from_path(path) {
                duration_sec = tagged.properties().duration().as_secs_f64();
                if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
                    if let Some(t) = tag.title() {
                        let s = t.trim();
                        if !s.is_empty() {
                            title = s.to_string();
                        }
                    }
                    if let Some(a) = tag.artist() {
                        let s = a.trim();
                        if !s.is_empty() {
                            artist = s.to_string();
                        }
                    }
                    if let Some(al) = tag.album() {
                        let s = al.trim();
                        if !s.is_empty() {
                            album = s.to_string();
                        }
                    }
                    if cover_path.is_none() {
                        if let Some(pic) = tag.pictures().first() {
                            let pic_ext = pic
                                .mime_type()
                                .and_then(|m| m.ext())
                                .unwrap_or("jpg");
                            let cache_key = stable_hash(&format!(
                                "{}:{}",
                                parent_dir.to_string_lossy().to_lowercase(),
                                album.to_lowercase()
                            ));
                            let dest = cover_cache_dir.join(format!("cover_{cache_key}.{pic_ext}"));
                            if dest.exists() || std::fs::write(&dest, pic.data()).is_ok() {
                                cover_path = Some(dest.to_string_lossy().to_string());
                            }
                        }
                    }
                }
            }

            let file_path = path.to_string_lossy().to_string();
            let id = format!("track_{}", stable_hash(&file_path.to_lowercase()));
            tracks.push(MusicTrack {
                id,
                title,
                artist,
                album,
                folder_name,
                file_path,
                duration_sec,
                cover_path,
            });
        }
    }

    tracks.sort_by(|a, b| {
        a.folder_name
            .to_lowercase()
            .cmp(&b.folder_name.to_lowercase())
            .then_with(|| a.album.to_lowercase().cmp(&b.album.to_lowercase()))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    tracks
}

fn find_folder_cover(dir: &Path) -> Option<String> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            let low = name.to_lowercase();
            if COVER_FILENAMES.contains(&low.as_str()) {
                return Some(p.to_string_lossy().to_string());
            }
        }
    }
    None
}

fn stable_hash(input: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(16);
    for b in &digest[..8] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

/// Parses standard LRC synced lyrics (`[mm:ss.xx]`, `[mm:ss.xxx]`, `[mm:ss]`,
/// multiple timestamps per line, and `[offset:±ms]` header) into sorted `Vec<LyricsLine>`.
pub fn parse_lrc(lrc: &str) -> Vec<LyricsLine> {
    static TS_RE: std::sync::LazyLock<Option<Regex>> = std::sync::LazyLock::new(|| {
        Regex::new(r"\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\]").ok()
    });
    static OFFSET_RE: std::sync::LazyLock<Option<Regex>> =
        std::sync::LazyLock::new(|| Regex::new(r"(?i)\[offset:\s*([+-]?\d+)\s*\]").ok());
    let (Some(ts_re), Some(offset_re)) = (TS_RE.as_ref(), OFFSET_RE.as_ref()) else {
        return Vec::new();
    };

    let mut offset_sec = 0.0f64;
    if let Some(caps) = offset_re.captures(lrc) {
        if let Ok(ms) = caps[1].parse::<i64>() {
            offset_sec = (ms as f64) / 1000.0;
        }
    }

    let mut lines: Vec<LyricsLine> = Vec::new();
    for raw_line in lrc.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let mut timestamps: Vec<f64> = Vec::new();
        for cap in ts_re.captures_iter(trimmed) {
            let mins: f64 = cap[1].parse().unwrap_or(0.0);
            let secs: f64 = cap[2].parse().unwrap_or(0.0);
            let frac_sec: f64 = match cap.get(3) {
                Some(m) => {
                    let s = m.as_str();
                    let v: f64 = s.parse().unwrap_or(0.0);
                    match s.len() {
                        1 => v / 10.0,
                        2 => v / 100.0,
                        _ => v / 1000.0,
                    }
                }
                None => 0.0,
            };
            let t = (mins * 60.0 + secs + frac_sec + offset_sec).max(0.0);
            timestamps.push(t);
        }

        if timestamps.is_empty() {
            continue;
        }

        let lyric_text = ts_re.replace_all(trimmed, "").trim().to_string();
        for t in timestamps {
            lines.push(LyricsLine {
                time_sec: (t * 1000.0).round() / 1000.0,
                text: lyric_text.clone(),
            });
        }
    }

    lines.sort_by(|a, b| {
        a.time_sec
            .partial_cmp(&b.time_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    lines
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrcLibResponse {
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}

/// Fetches time-synced LRC lyrics from `https://lrclib.net/api/get` with automatic
/// fallback to `https://lrclib.net/api/search`.
pub async fn fetch_synced_lyrics(
    title: &str,
    artist: &str,
    album: Option<&str>,
    duration_sec: Option<f64>,
) -> Result<Vec<LyricsLine>> {
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("FriendoLauncher/1.0 (https://friendo.app)")
        .build()?;

    let mut params: Vec<(&str, String)> = vec![
        ("track_name", title.trim().to_string()),
        ("artist_name", artist.trim().to_string()),
    ];
    if let Some(al) = album.filter(|s| !s.trim().is_empty()) {
        params.push(("album_name", al.trim().to_string()));
    }
    if let Some(dur) = duration_sec.filter(|&d| d > 1.0) {
        params.push(("duration", format!("{}", dur.round() as u64)));
    }

    if let Ok(resp) = client
        .get("https://lrclib.net/api/get")
        .query(&params)
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(parsed) = resp.json::<LrcLibResponse>().await {
                if let Some(synced) = parsed.synced_lyrics.as_deref() {
                    let lines = parse_lrc(synced);
                    if !lines.is_empty() {
                        return Ok(lines);
                    }
                }
                if let Some(plain) = parsed.plain_lyrics.as_deref() {
                    let lines = plain_to_lyrics_lines(plain, duration_sec);
                    if !lines.is_empty() {
                        return Ok(lines);
                    }
                }
            }
        }
    }

    // Fallback: /api/search
    let query = format!("{} {}", artist.trim(), title.trim()).trim().to_string();
    let search_resp = client
        .get("https://lrclib.net/api/search")
        .query(&[("q", query.as_str())])
        .send()
        .await
        .context("falha ao consultar lrclib.net")?;

    if !search_resp.status().is_success() {
        return Ok(Vec::new());
    }

    let items: Vec<LrcLibResponse> = search_resp.json().await.unwrap_or_default();
    for item in &items {
        if let Some(synced) = item.synced_lyrics.as_deref() {
            let lines = parse_lrc(synced);
            if !lines.is_empty() {
                return Ok(lines);
            }
        }
    }
    for item in &items {
        if let Some(plain) = item.plain_lyrics.as_deref() {
            let lines = plain_to_lyrics_lines(plain, duration_sec);
            if !lines.is_empty() {
                return Ok(lines);
            }
        }
    }

    Ok(Vec::new())
}

fn plain_to_lyrics_lines(plain: &str, duration_sec: Option<f64>) -> Vec<LyricsLine> {
    let raw: Vec<&str> = plain
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if raw.is_empty() {
        return Vec::new();
    }
    let step = duration_sec
        .filter(|&d| d > 5.0)
        .map(|d| d / (raw.len() as f64))
        .unwrap_or(0.0);
    raw.into_iter()
        .enumerate()
        .map(|(i, text)| LyricsLine {
            time_sec: if step > 0.0 {
                ((i as f64) * step * 100.0).round() / 100.0
            } else {
                0.0
            },
            text: text.to_string(),
        })
        .collect()
}

/// Reads the current Windows SMTC (`GlobalSystemMediaTransportControls`) session
/// (Spotify, YouTube Music, Apple Music, browser media, etc.) cleanly without blocking.
pub async fn read_smtc_state() -> SmtcMediaState {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let ps_script = r#"
$ErrorActionPreference = 'SilentlyContinue'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
})[0]
function AwaitWinRT($op, $resultType) {
    $t = $asTaskGeneric.MakeGenericMethod($resultType).Invoke($null, @($op))
    $t.Wait(2000) | Out-Null
    return $t.Result
}
$mgrType = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType=WindowsRuntime]
$propsType = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties, Windows.Media.Control, ContentType=WindowsRuntime]
$mgr = AwaitWinRT ($mgrType::RequestAsync()) $mgrType
if ($null -eq $mgr) { Write-Output '{"available":false}'; exit 0 }
$sess = $mgr.GetCurrentSession()
if ($null -eq $sess) { Write-Output '{"available":false}'; exit 0 }
$props = AwaitWinRT ($sess.TryGetMediaPropertiesAsync()) $propsType
$pb = $sess.GetPlaybackInfo()
$tl = $sess.GetTimelineProperties()
$out = [ordered]@{
    available = $true
    sourceApp = $sess.SourceAppUserModelId
    title = if ($props) { $props.Title } else { $null }
    artist = if ($props) { $props.Artist } else { $null }
    album = if ($props) { $props.AlbumTitle } else { $null }
    playing = ($pb -and $pb.PlaybackStatus.ToString() -eq 'Playing')
    positionSec = if ($tl) { [math]::Round($tl.Position.TotalSeconds, 2) } else { 0.0 }
    durationSec = if ($tl) { [math]::Round($tl.EndTime.TotalSeconds, 2) } else { 0.0 }
}
$out | ConvertTo-Json -Compress
"#;

        let mut cmd = tokio::process::Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            ps_script,
        ]);
        cmd.creation_flags(CREATE_NO_WINDOW);

        let Ok(Ok(output)) = tokio::time::timeout(Duration::from_secs(4), cmd.output()).await else {
            return SmtcMediaState::default();
        };
        if !output.status.success() {
            return SmtcMediaState::default();
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        serde_json::from_str::<SmtcMediaState>(stdout.trim()).unwrap_or_default()
    }
    #[cfg(not(windows))]
    {
        SmtcMediaState::default()
    }
}

/// Sends native Windows media transport keys (`VK_MEDIA_PLAY_PAUSE`, `NEXT_TRACK`, `PREV_TRACK`,
/// `STOP`, volume controls) via `user32.dll` `keybd_event` so Friendo Launcher controls
/// Spotify, YouTube Music, Apple Music, or local media immediately.
pub fn send_media_control(command: &str) -> Result<()> {
    let vk: u8 = match command.trim().to_lowercase().as_str() {
        "play_pause" | "play" | "pause" | "toggle" => 0xB3, // VK_MEDIA_PLAY_PAUSE
        "next" | "next_track" => 0xB0,                      // VK_MEDIA_NEXT_TRACK
        "prev" | "previous" | "prev_track" => 0xB1,         // VK_MEDIA_PREV_TRACK
        "stop" => 0xB2,                                     // VK_MEDIA_STOP
        "volume_up" => 0xAF,                                // VK_VOLUME_UP
        "volume_down" => 0xAE,                              // VK_VOLUME_DOWN
        "volume_mute" | "mute" => 0xAD,                     // VK_VOLUME_MUTE
        other => bail!("comando SMTC desconhecido: {other}"),
    };

    #[cfg(windows)]
    {
        const KEYEVENTF_KEYUP: u32 = 0x0002;
        #[link(name = "user32")]
        extern "system" {
            fn keybd_event(b_vk: u8, b_scan: u8, dw_flags: u32, dw_extra_info: usize);
        }
        unsafe {
            keybd_event(vk, 0, 0, 0);
            keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = vk;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_parser_handles_timestamps_multi_tags_and_offset() {
        let sample = r#"
[ar:Nobuo Uematsu]
[ti:To Zanarkand]
[offset:500]
[00:12.50]First line
[00:05.00][01:02.250]Chorus line
[00:30]Exact second line
"#;
        let lines = parse_lrc(sample);
        assert_eq!(lines.len(), 4);
        assert!((lines[0].time_sec - 5.5).abs() < 0.001);
        assert_eq!(lines[0].text, "Chorus line");
        assert!((lines[1].time_sec - 13.0).abs() < 0.001);
        assert_eq!(lines[1].text, "First line");
        assert!((lines[2].time_sec - 30.5).abs() < 0.001);
        assert_eq!(lines[2].text, "Exact second line");
        assert!((lines[3].time_sec - 62.75).abs() < 0.001);
        assert_eq!(lines[3].text, "Chorus line");
    }

    #[test]
    fn music_scanner_groups_by_folder_and_finds_folder_cover() {
        let tmp = std::env::temp_dir().join(format!("friendo_music_test_{}", uuid::Uuid::new_v4()));
        let album_dir = tmp.join("Chrono Trigger OST");
        let cache_dir = tmp.join("cover_cache");
        std::fs::create_dir_all(&album_dir).unwrap();
        std::fs::write(album_dir.join("cover.jpg"), b"fakejpg").unwrap();
        std::fs::write(album_dir.join("01 - Peaceful Days.mp3"), b"not-valid-mp3").unwrap();

        let tracks = scan_music_folders(&[tmp.clone()], &cache_dir);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].folder_name, "Chrono Trigger OST");
        assert_eq!(tracks[0].album, "Chrono Trigger OST");
        assert_eq!(tracks[0].title, "01 - Peaceful Days");
        assert!(tracks[0]
            .cover_path
            .as_deref()
            .unwrap_or("")
            .ends_with("cover.jpg"));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
