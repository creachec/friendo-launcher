//! On-demand music for the selected game. Cache entries never overwrite a
//! user-selected track or become part of the library database.
use crate::models::{GameProviderId, GameRecord};
use crate::scrapers::public_art::normalize_title;
use anyhow::{anyhow, bail, ensure, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, SystemTime},
};
use tokio::{fs, process::Command, sync::Semaphore, time::timeout};

static DOWNLOADS: Semaphore = Semaphore::const_new(1);
const BUDGET: u64 = 160 * 1024 * 1024;
const JAMBOREE: &str = "https://mario.wiki.gallery/images/0/04/SMPJ_Main_Theme_Clean.mp3";

#[derive(Clone, Debug, Serialize)]
pub struct Theme {
    pub path: String,
    pub title: String,
}

#[derive(Deserialize, Debug)]
struct Hit {
    id: String,
    title: String,
    duration: Option<f64>,
    channel: Option<String>,
}

fn search_name(title: &str) -> String {
    let normalized = normalize_title(title);
    match normalized.as_str() {
        "minecraft java edition" | "minecraft for windows" => "minecraft".to_owned(),
        _ => normalized.trim_end_matches(" demo").trim().to_owned(),
    }
}

// A different episode, trailer, gameplay clip or a cover is worse than
// no music. Never silently accept the first result of a broad search.
fn score(game: &str, hit: &Hit) -> Option<i32> {
    if hit.id.len() != 11
        || !hit
            .id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        || !(20.0..=540.0).contains(&hit.duration?)
        || game.len() < 3
    {
        return None;
    }
    let track = format!(" {} ", normalize_title(&hit.title));
    let needle = format!(" {game} ");
    if !track.contains(&needle) {
        return None;
    }
    let extra = track.replace(&needle, " ");
    if extra.split_whitespace().any(|s| {
        s.chars().all(|c| c.is_ascii_digit())
            || matches!(
                s,
                "remix"
                    | "fan"
                    | "epic"
                    | "version"
                    | "remake"
                    | "orchestral"
                    | "v"
                    | "cover"
                    | "mix"
                    | "trailer"
                    | "review"
                    | "gameplay"
                    | "reaction"
                    | "extended"
                    | "karaoke"
                    | "walkthrough"
                    | "tutorial"
                    | "live"
                    | "piano"
                    | "medley"
                    | "fanmade"
                    | "slowed"
                    | "sped"
                    | "mod"
                    | "lyrics"
                    | "dlc"
                    | "versus"
                    | "vs"
                    | "hour"
                    | "hours"
                    | "ambience"
                    | "ambient"
                    | "ii"
                    | "iii"
                    | "iv"
                    | "vi"
                    | "vii"
                    | "viii"
            )
    }) {
        return None;
    }
    let topic = hit
        .channel
        .as_deref()
        .is_some_and(|x| x.ends_with(" - Topic"));
    let rank = if extra.contains(" main theme ") || extra.contains(" title theme ") {
        100
    } else if extra.contains(" main menu ") || extra.contains(" title screen ") {
        90
    } else if extra.contains(" opening theme ") || extra.contains(" menu theme ") {
        85
    } else if topic && extra.trim().is_empty() {
        80
    } else if extra.contains(" theme ")
        && (extra.contains(" ost ") || extra.contains(" soundtrack "))
    {
        60
    } else {
        return None;
    };
    Some(rank + if topic { 30 } else { 0 })
}

fn find_tool(name: &str) -> Option<PathBuf> {
    let exe = format!("{}{}", name, std::env::consts::EXE_SUFFIX);
    let mut dirs: Vec<_> = std::env::var_os("PATH")
        .map(|v| {
            std::env::split_paths(&v)
                .filter(|p| p.is_absolute())
                .collect()
        })
        .unwrap_or_default();
    if let Some(local) = dirs::data_local_dir() {
        dirs.push(local.join("Microsoft/WinGet/Links"));
        if name == "yt-dlp" {
            if let Ok(list) = std::fs::read_dir(local.join("Programs/Python")) {
                dirs.extend(
                    list.flatten()
                        .filter(|x| x.file_name().to_string_lossy().starts_with("Python"))
                        .map(|x| x.path().join("Scripts")),
                );
            }
        }
    }
    dirs.into_iter().map(|d| d.join(&exe)).find(|p| p.is_file())
}

fn command(path: &Path) -> Command {
    let mut cmd = Command::new(path);
    cmd.kill_on_drop(true)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd
}

fn finder(path: &Path) -> Command {
    let mut cmd = command(path);
    cmd.args([
        "--ignore-config",
        "--no-plugin-dirs",
        "--no-cache-dir",
        "--no-warnings",
        "--no-progress",
        "--socket-timeout",
        "8",
        "--retries",
        "1",
        "--extractor-retries",
        "1",
        "--fragment-retries",
        "1",
        "--encoding",
        "utf-8",
    ]);
    cmd
}

// Prefer an identified piece when the soundtrack does not carry the game
// title, or several editions share a name. These are public track IDs.
fn known_theme(game: &str, executable: Option<&str>) -> Option<Hit> {
    let (id, title) = match game {
        "boomerang fu" => ("0xT9AOoDVZg", "Boomerang Fu Theme · Paul Kopetko"),
        "towerfall" | "towerfall ascension" => ("RTIbBpxHHCM", "TowerFall Ascension · Title"),
        "species unknown" => ("ZCTcVdmHVNk", "Species: Unknown · Dean Kopri"),
        "minecraft" => ("vxmOcAde_0s", "Minecraft · C418"),
        "starfield" => ("zQL-t3sGDuw", "Into the Starfield · Inon Zur"),
        "tricky towers" => ("Q1q6DHmQCJ8", "Menu Theme · Jonathan van den Wijngaarden"),
        "battlefield 2042" => (
            "FytcxmBT9Ls",
            "Battlefield 2042 · Hildur Guðnadóttir e Sam Slater",
        ),
        "league of legends" => ("2aZnvnfKpm8", "League of Legends · Summoner’s Call"),
        "legends of runeterra" => ("r9NYcMBtM-Y", "Legends of Runeterra · Theme Music"),
        "2xko" => ("MMZz0qJ-LTc", "2XKO · Lock It In"),
        "valorant" => ("PHmnr9Vx2K8", "VALORANT · Episode 1"),
        "monopoly"
            if executable.is_some_and(|s| s.to_ascii_uppercase().contains("01002C201BC40000")) =>
        {
            ("YD0lRS8PO-M", "MONOPOLY (2024) · Tela de título")
        }
        "exodus demo" => ("K4-TnnQQmME", "EXODUS · Elegy for a Forgotten World"),
        _ => return None,
    };
    Some(Hit {
        id: id.into(),
        title: title.into(),
        duration: None,
        channel: None,
    })
}

async fn fetch_track(record: &GameRecord, work: &Path) -> Result<String> {
    let title = &record.title;
    let game = search_name(title);
    let out = work.join("theme.mp3");
    if game == "super mario party jamboree" {
        let client = reqwest::Client::builder()
            .https_only(true)
            .timeout(Duration::from_secs(16))
            .build()?;
        let mut r = client.get(JAMBOREE).send().await?.error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = r.chunk().await? {
            ensure!(
                bytes.len() + chunk.len() <= 3_000_000,
                "Amostra grande demais"
            );
            bytes.extend_from_slice(&chunk);
        }
        ensure!(
            bytes.starts_with(b"ID3") || bytes.starts_with(&[0xff, 0xfb]),
            "Áudio inválido"
        );
        fs::write(&out, bytes).await?;
        return Ok("Super Mario Party Jamboree · Tema principal".into());
    }
    ensure!(
        (3..=125).contains(&game.len())
            && !title.contains(['\\', '/', '@'])
            && game != "minecraft launcher"
            && !game.starts_with("chiaki"),
        "Título sem identificação musical"
    );
    let yt = find_tool("yt-dlp").ok_or_else(|| anyhow!("yt-dlp indisponível"))?;
    let ff = find_tool("ffmpeg").ok_or_else(|| anyhow!("FFmpeg indisponível"))?;
    let key = if normalize_title(title) == "exodus demo" {
        "exodus demo"
    } else {
        game.as_str()
    };
    let hit = if let Some(hit) = known_theme(key, record.executable_path.as_deref()) {
        hit
    } else {
        ensure!(
            game != "monopoly" && game != "exodus",
            "Edição não identificada"
        );
        let results = timeout(
            Duration::from_secs(22),
            finder(&yt)
                .args([
                    "--flat-playlist",
                    "--dump-json",
                    "--",
                    &format!("ytsearch7:{game} main theme OST"),
                ])
                .output(),
        )
        .await??;
        ensure!(results.status.success(), "Pesquisa indisponível");
        String::from_utf8_lossy(&results.stdout)
            .lines()
            .filter_map(|line| serde_json::from_str::<Hit>(line).ok())
            .filter_map(|h| score(&game, &h).map(|r| (r, h)))
            .max_by_key(|x| x.0)
            .ok_or_else(|| anyhow!("Sem correspondência segura"))?
            .1
    };
    let src = work.join("source");
    // Only a validated video ID goes to the downloader. Do not use credentials,
    // an arbitrary URL, playlists, or a provider-supplied filename.
    let result = timeout(
        Duration::from_secs(45),
        finder(&yt)
            .current_dir(work)
            .args([
                "--no-playlist",
                "--no-part",
                "--max-filesize",
                "14M",
                "--match-filter",
                "duration <= 540",
                "-f",
                "bestaudio[ext=m4a]/bestaudio",
                "-o",
                "source",
                "--",
                &format!("https://www.youtube.com/watch?v={}", hit.id),
            ])
            .stdout(Stdio::null())
            .status(),
    )
    .await??;
    ensure!(
        result.success() && fs::metadata(&src).await?.len() <= 14 * 1024 * 1024,
        "Falha no download"
    );
    // A short, uniformly quiet excerpt with a clean ending. Decode only local media.
    let end = (hit.duration.unwrap_or(60.0).min(60.0) - 2.0).max(1.0);
    let filter = format!(
        "loudnorm=I=-20:LRA=9:TP=-2,aresample=44100,afade=t=in:d=0.35,afade=t=out:st={end:.2}:d=2"
    );
    let status = timeout(
        Duration::from_secs(30),
        command(&ff)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-protocol_whitelist",
                "file",
                "-i",
            ])
            .arg(src)
            .args([
                "-map",
                "0:a:0",
                "-map_metadata",
                "-1",
                "-vn",
                "-t",
                "60",
                "-af",
                &filter,
                "-ac",
                "2",
                "-c:a",
                "libmp3lame",
                "-b:a",
                "128k",
            ])
            .arg(out)
            .status(),
    )
    .await??;
    ensure!(status.success(), "Conversão indisponível");
    Ok(hit.title.chars().take(170).collect())
}

fn cache_key(game: &GameRecord) -> String {
    format!(
        "{:x}",
        Sha256::digest(format!("v1:{}:{}", game.id, game.title))
    )[..32]
        .to_owned()
}

async fn read_cache(path: &Path) -> Option<Theme> {
    if fs::metadata(path).await.ok()?.len() < 12_000 {
        return None;
    }
    let title = fs::read_to_string(path.with_extension("txt")).await.ok()?;
    Some(Theme {
        path: path.to_string_lossy().into_owned(),
        title,
    })
}

async fn trim(dir: &Path, keep: &Path, budget: u64) -> Result<()> {
    let mut entries = fs::read_dir(dir).await?;
    let mut size = 0;
    let mut files = vec![];
    while let Some(item) = entries.next_entry().await? {
        let p = item.path();
        if p.extension().and_then(|x| x.to_str()) != Some("mp3")
            || !p
                .file_stem()
                .and_then(|x| x.to_str())
                .is_some_and(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        {
            continue;
        }
        let Ok(m) = item.metadata().await else {
            continue;
        };
        size += m.len();
        if p != keep {
            files.push((m.modified().unwrap_or(SystemTime::UNIX_EPOCH), p, m.len()));
        }
    }
    files.sort_by_key(|f| f.0);
    for (_, p, len) in files {
        if size <= budget {
            break;
        }
        if fs::remove_file(&p).await.is_ok() {
            let _ = fs::remove_file(p.with_extension("txt")).await;
            size -= len;
        }
    }
    Ok(())
}

pub async fn lookup(
    data: &Path,
    game: &GameRecord,
    download: bool,
    retry: bool,
) -> Result<Option<Theme>> {
    if game.hidden || game.provider == GameProviderId::WindowsApp {
        return Ok(None);
    }
    let dir = data.join("game-themes");
    let path = dir.join(format!("{}.mp3", cache_key(game)));
    if let Some(theme) = read_cache(&path).await {
        return Ok(Some(theme));
    }
    if !download {
        return Ok(None);
    }
    let miss = path.with_extension("miss");
    let _slot = DOWNLOADS.acquire().await?;
    if let Some(theme) = read_cache(&path).await {
        return Ok(Some(theme));
    }
    if !retry
        && fs::metadata(&miss)
            .await
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|x| x.elapsed().ok())
            .is_some_and(|t| t < Duration::from_secs(6 * 3600))
    {
        return Ok(None);
    }
    let work = dir.join(format!("pending-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&work).await?;
    let result = async {
        let title = fetch_track(game, &work).await?;
        let audio = work.join("theme.mp3");
        let len = fs::metadata(&audio).await?.len();
        if !(12_000..=3_000_000).contains(&len) {
            bail!("Amostra inválida")
        }
        fs::write(path.with_extension("txt"), &title).await?;
        fs::rename(audio, &path).await?;
        Ok::<_, anyhow::Error>(Theme {
            path: path.to_string_lossy().into_owned(),
            title,
        })
    }
    .await;
    let _ = fs::remove_dir_all(&work).await;
    match result {
        Ok(track) => {
            let _ = fs::remove_file(miss).await;
            let _ = trim(&dir, &path, BUDGET).await;
            Ok(Some(track))
        }
        Err(err) => {
            tracing::debug!("Tema musical indisponível: {err}");
            let _ = fs::write(miss, []).await;
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hit(title: &str) -> Hit {
        Hit {
            id: "ABCDEFGHIJK".into(),
            title: title.into(),
            duration: Some(103.),
            channel: None,
        }
    }
    #[test]
    fn distinguish_editions_and_arrangements() {
        assert!(known_theme("monopoly", None).is_none());
        assert!(known_theme("monopoly", Some("[01002c201bc40000]")).is_some());
        assert!(known_theme(&search_name("Minecraft: Java Edition"), None).is_some());
        for bad in [
            "Starfield Main Theme | EPIC VERSION",
            "Starfield Main Theme Full Fan OST",
            "Starfield V Main Theme",
        ] {
            assert!(score("starfield", &hit(bad)).is_none());
        }
    }
    #[test]
    fn precise_matches() {
        assert!(score("main game", &hit("Main Game · Main Theme OST")).is_some());
        assert!(score("main game", &hit("Main Game II · Main Theme")).is_none());
        assert!(score("main game", &hit("Main Game 2: Main Theme")).is_none());
        assert!(score("main game", &hit("Main Game OST - Theme Remix")).is_none());
        assert!(score("main game", &hit("Main Game Trailer Main Menu")).is_none());
        assert!(score("main game", &hit("Another Game OST")).is_none());
        assert!(score(
            "main game",
            &Hit {
                id: "../bad.file".into(),
                ..hit("Main game theme OST")
            }
        )
        .is_none());
        assert_eq!(search_name("EXODUS Demo"), "exodus");
    }
    #[tokio::test]
    async fn offline_and_eviction() {
        let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let dir = base.join("game-themes");
        fs::create_dir_all(&dir).await.unwrap();
        let mut game = GameRecord {
            title: "Test".into(),
            ..Default::default()
        };
        let key = cache_key(&game);
        let p = dir.join(format!("{key}.mp3"));
        assert!(lookup(&base, &game, false, false).await.unwrap().is_none());
        fs::write(&p, vec![0; 15000]).await.unwrap();
        fs::write(p.with_extension("txt"), "Test").await.unwrap();
        assert_eq!(
            lookup(&base, &game, false, false)
                .await
                .unwrap()
                .unwrap()
                .title,
            "Test"
        );
        game.title = "Test 2".into();
        assert_ne!(cache_key(&game), key);
        let keep = dir.join(format!("{}.mp3", cache_key(&game)));
        fs::write(&keep, vec![0; 15000]).await.unwrap();
        let custom = dir.join("manual.mp3");
        fs::write(&custom, [0; 15]).await.unwrap();
        trim(&dir, &keep, 16000).await.unwrap();
        assert!(keep.is_file() && !p.exists() && custom.is_file());
        fs::remove_dir_all(base).await.unwrap();
    }
    #[tokio::test]
    #[ignore = "Network test in an isolated temporary directory"]
    async fn live_themes() {
        let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        for name in [
            "Super Mario Party Jamboree",
            "The Adventures of Elliot The Millennium Tales",
            "Counter-Strike 2",
        ] {
            let game = GameRecord {
                title: name.into(),
                ..Default::default()
            };
            let theme = lookup(&base, &game, true, true).await.unwrap().expect(name);
            eprintln!(
                "{} : {} bytes",
                theme.title,
                fs::metadata(&theme.path).await.unwrap().len()
            );
            assert_eq!(
                lookup(&base, &game, false, false)
                    .await
                    .unwrap()
                    .unwrap()
                    .path,
                theme.path
            );
        }
        fs::remove_dir_all(base).await.unwrap();
    }
}
