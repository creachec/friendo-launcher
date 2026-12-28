//! Extracting a finished download, in the way the user picks:
//!
//! - **7-Zip**, the one installed on this PC: the archive stays whole, so there must be room
//!   for the archive and for the game.
//! - **HatchZip** (`hatchzip-core`): the archive is cut back as its files come out, so there
//!   only has to be room for the game. The archive is gone at the end, and a run that stops
//!   midway has already used part of it: only HatchZip can continue it.
use super::files;
use anyhow::{anyhow, bail, Context, Result};
use hatchzip_core::engine::{self, Outcome, Progress, Run};
use hatchzip_core::session::{self, Output, State};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use walkdir::WalkDir;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Method {
    SevenZip,
    HatchZip,
    /// The launcher's own `.zip` reader, for a PC without 7-Zip.
    Simple,
}

/// Percent done, from 0 to 100.
pub type Percent = Arc<AtomicU64>;

/// A HatchZip run that started: its archive may already be partly used.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unfinished {
    /// Relative to the download's folder.
    pub archive: String,
    pub output: PathBuf,
}

/// Free space HatchZip never uses, so Windows keeps working while a big game extracts.
const KEEP_FREE: u64 = 1 << 30;

/// UnRAR keeps its state in globals: one archive at a time.
static HATCHING: Mutex<()> = Mutex::new(());
static NEVER_STOP: AtomicBool = AtomicBool::new(false);

/// Deletes links that came inside an archive: they could lead out of the folder.
fn remove_links(folder: &Path) {
    for entry in WalkDir::new(folder).follow_links(false).contents_first(true).into_iter().flatten() {
        if entry.path_is_symlink() && std::fs::remove_file(entry.path()).is_err() {
            let _ = std::fs::remove_dir(entry.path());
        }
    }
}

/// Removes symlinks and applies Mark-of-the-Web to extracted files.
pub(crate) fn protect_output(folder: &Path) {
    if !folder.exists() {
        return;
    }
    remove_links(folder);
    files::mark_from_internet(folder);
}

/// Minimum safe 7-Zip version (25.01 fixes CVE-2025-11001, CVE-2025-11002 and CVE-2025-55188).
const MIN_SEVEN_ZIP: (u32, u32) = (25, 1);

fn parse_seven_zip_version(output: &str) -> Option<(u32, u32)> {
    for line in output.lines().take(5) {
        let Some(rest) = line.trim().strip_prefix("7-Zip") else { continue };
        for token in rest.split_whitespace() {
            let Some((maj, min)) = token.split_once('.') else { continue };
            if !maj.is_empty() && !min.is_empty() && maj.bytes().all(|b| b.is_ascii_digit()) && min.bytes().all(|b| b.is_ascii_digit()) {
                return Some((maj.parse().ok()?, min.parse().ok()?));
            }
        }
    }
    None
}

fn check_seven_zip_version(program: &Path) -> Result<()> {
    let out = quiet(program)
        .arg("i")
        .stdin(Stdio::null())
        .output()
        .context(crate::i18n::msg("err.downloads.seven_zip_check_failed"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let Some(ver) = parse_seven_zip_version(&text) else {
        bail!("{}", crate::i18n::msg("err.downloads.seven_zip_old"));
    };
    if ver < MIN_SEVEN_ZIP {
        bail!(
            "{}",
            crate::i18n::msg_params(
                "err.downloads.seven_zip_outdated",
                serde_json::json!({ "version": format!("{}.{:02}", ver.0, ver.1) })
            )
        );
    }
    Ok(())
}

fn quiet(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console over the launcher.
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// Runs the installed 7-Zip into a new folder beside the archive.
pub fn seven_zip(program: &Path, archive: &Path, password: Option<&str>, percent: &Percent) -> Result<PathBuf> {
    check_seven_zip_version(program)?;
    let parent = archive
        .parent()
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.invalid_folder")))?;
    let output = files::staging_folder(parent);
    let mut switch = std::ffi::OsString::from("-o");
    switch.push(&output);
    let mut child = quiet(program)
        .args(["x", "-y", "-sccUTF-8", "-bso0", "-bse2", "-bsp1"])
        // Without a password 7-Zip would wait for someone to type it.
        .arg(format!("-p{}", password.unwrap_or_default()))
        .arg(switch)
        .arg("--")
        .arg(archive)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context(crate::i18n::msg("err.downloads.seven_zip_open_failed"))?;
    let errors = child.stderr.take().map(|mut e| {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = e.by_ref().take(64 * 1024).read_to_end(&mut text);
            // Keep reading, or a long list of errors would block 7-Zip.
            let _ = std::io::copy(&mut e, &mut std::io::sink());
            String::from_utf8_lossy(&text).to_lowercase()
        })
    });
    if let Some(mut out) = child.stdout.take() {
        let (mut buf, mut number) = ([0u8; 512], String::new());
        while let Ok(n @ 1..) = out.read(&mut buf) {
            for b in &buf[..n] {
                match b {
                    b'0'..=b'9' => number.push(*b as char),
                    b'%' => {
                        if let Ok(p @ 0..=100) = number.parse::<u64>() {
                            percent.store(p, Relaxed);
                        }
                        number.clear();
                    }
                    _ => number.clear(),
                }
            }
        }
    }
    let status = child.wait()?;
    let errors = errors.and_then(|e| e.join().ok()).unwrap_or_default();
    if !status.success() {
        // Created by this run, so nothing of the user's is in it. The archive is untouched.
        let _ = std::fs::remove_dir_all(&output);
        bail!(match status.code() {
            _ if errors.contains("password") || errors.contains("senha") => crate::i18n::msg("err.downloads.wrong_password"),
            _ if errors.contains("not enough space") || errors.contains("no space") || errors.contains("espaço") => crate::i18n::msg("err.downloads.seven_zip_no_space"),
            Some(8) => crate::i18n::msg("err.downloads.seven_zip_oom"),
            _ => crate::i18n::msg("err.downloads.seven_zip_extract_failed"),
        });
    }
    remove_links(&output);
    files::finish_extraction(&output, parent, &files::archive_stem(archive))
}

fn friendly(e: &anyhow::Error) -> String {
    let text = format!("{e:#}");
    let lower = text.to_lowercase();
    if lower.contains("password") {
        crate::i18n::msg("err.downloads.wrong_password")
    } else {
        text
    }
}

/// Extracts with HatchZip. `resume` is a run this launcher started before; `started` is
/// called right before the archive begins to be used, and must save what it receives.
/// An error before that leaves the archive untouched.
pub fn hatch(archive: &Path, password: Option<&str>, resume: Option<&Path>, percent: &Percent, started: &dyn Fn(&Path)) -> Result<PathBuf> {
    let _turn = HATCHING.lock().unwrap_or_else(|e| e.into_inner());
    let (primary, paths) = session::locate(archive)?;
    // HatchZip follows a file it leaves beside the archive. One that came inside the download
    // was not made here, and is not followed.
    if paths.exists() && resume.is_none() {
        bail!("{}", crate::i18n::msg("err.downloads.other_extraction_in_folder"));
    }
    let output = match resume {
        Some(folder) if !paths.exists() && !primary.exists() => {
            protect_output(folder);
            return Ok(folder.to_path_buf());
        }
        Some(folder) => folder.to_path_buf(),
        None => files::free_folder(
            archive.parent().ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.invalid_folder")))?,
            &files::archive_stem(archive),
        ),
    };
    let (state, _) = session::open_encrypted(&primary, &paths, Output::Computed(output.clone()), None, true, password.map(str::to_string), &Arc::default(), |_| None)
        .map_err(|e| anyhow!(friendly(&e)))?;
    let fits = |plan: session::SpacePlan| {
        if plan.fits {
            return Ok(());
        }
        let human = |b: u64| format!("{:.1} GB", b as f64 / (1u64 << 30) as f64);
        Err(anyhow!(crate::i18n::msg_params(
            "err.downloads.hatchzip_no_space",
            serde_json::json!({
                "needed": human(plan.needed + plan.keep_free),
                "free": human(plan.free)
            })
        )))
    };
    let (job, journal) = match state {
        State::Orphan(mut journal) => {
            engine::finish_orphaned(&mut journal, &paths).map_err(|e| anyhow!(friendly(&e)))?;
            protect_output(&output);
            return Ok(output);
        }
        State::Resume(job, journal) => {
            fits(session::plan(&job, &journal.output, true, KEEP_FREE, journal.keep)?)?;
            session::clear_uncommitted(&job, &journal.output)?;
            (job, journal)
        }
        State::Fresh(job, folder) => {
            if job.in_place_refusal().is_some() {
                // Solid RAR, mostly: it can only be read from the start.
                bail!("{}", crate::i18n::msg("err.downloads.hatchzip_unsupported"));
            }
            fits(session::plan(&job, &folder, false, KEEP_FREE, false)?)?;
            started(&output);
            let journal = session::begin(&job, &paths, folder, false, None)?;
            (job, journal)
        }
    };
    let total = journal.total_size.max(1);
    let done = AtomicU64::new(journal.total_size.saturating_sub(job.remaining_size()));
    let shown = percent.clone();
    let run = Run {
        job,
        journal,
        paths,
        stop: &NEVER_STOP,
        progress: Progress {
            on_bytes: Box::new(move |n| {
                let now = done.fetch_add(n, Relaxed) + n;
                shown.store((now.saturating_mul(100) / total).min(100), Relaxed);
            }),
            on_commit: Box::new(|_| {}),
        },
        keep_free: KEEP_FREE,
    };
    let outcome = run.execute();
    // Always strip links and apply MotW, even when partial files remain after an error or pause.
    protect_output(&output);
    match outcome {
        Ok(Outcome::Finished(_)) => {}
        Ok(Outcome::Paused) => bail!("{}", crate::i18n::msg("err.downloads.extraction_stopped")),
        Err(e) => bail!(
            "{}",
            crate::i18n::msg_params(
                "err.downloads.hatchzip_partial_error",
                serde_json::json!({ "reason": friendly(&e).trim_end_matches('.') })
            )
        ),
    }
    Ok(output)
}

/// Whether a run left something to continue.
pub fn can_continue(archive: &Path) -> bool {
    session::locate(archive).is_ok_and(|(_, paths)| paths.exists())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn installed() -> Option<PathBuf> {
        [r"C:\Program Files\7-Zip\7z.exe", "/usr/bin/7z"].iter().map(PathBuf::from).find(|p| p.is_file())
    }

    fn bench(entries: &[(&str, Vec<u8>)]) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("friendo-ex-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Nave Livre.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (name, data) in entries {
            w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();
        (dir, path)
    }

    fn game() -> Vec<(&'static str, Vec<u8>)> {
        vec![("Nave/nave.exe", b"MZ".to_vec()), ("Nave/mapa.bin", (0..900_000u32).map(|n| (n % 253) as u8).collect())]
    }

    #[test]
    fn seven_zip_keeps_the_archive() {
        // GitHub's Windows machines have it; a PC without it skips this.
        let Some(program) = installed() else { return };
        let (dir, archive) = bench(&game());
        let percent = Percent::default();
        let out = seven_zip(&program, &archive, None, &percent).unwrap();
        assert_eq!(out, dir.join("Nave Livre"));
        assert_eq!(std::fs::read(out.join("Nave/mapa.bin")).unwrap(), game()[1].1);
        assert!(archive.is_file());

        std::fs::write(&archive, b"PK\x03\x04 nada").unwrap();
        assert!(seven_zip(&program, &archive, None, &percent).is_err());
        assert!(archive.is_file() && !dir.join("Nave Livre (2)").exists(), "a failure leaves only the archive");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hatch_uses_up_the_archive_and_says_when_it_starts() {
        let (dir, archive) = bench(&game());
        let begun = Mutex::new(None);
        let percent = Percent::default();
        let out = hatch(&archive, None, None, &percent, &|p| *begun.lock().unwrap() = Some(p.to_path_buf())).unwrap();
        assert_eq!(begun.lock().unwrap().as_deref(), Some(out.as_path()));
        assert_eq!(std::fs::read(out.join("Nave/mapa.bin")).unwrap(), game()[1].1);
        assert!(!archive.exists(), "that is how it saves space");
        assert_eq!(percent.load(Relaxed), 100);
        assert!(!can_continue(&archive));
        // A crash right after the end: nothing is left to do.
        assert_eq!(hatch(&archive, None, Some(&out), &percent, &|_| panic!("not again")).unwrap(), out);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hatch_does_not_touch_an_archive_it_refuses() {
        for name in ["../fora.txt", "/fora.txt", "a/../../fora.txt"] {
            let (dir, archive) = bench(&[(name, b"x".to_vec()), ("ok.txt", b"y".to_vec())]);
            let before = std::fs::read(&archive).unwrap();
            let e = hatch(&archive, None, None, &Percent::default(), &|_| {});
            if e.is_err() {
                assert_eq!(std::fs::read(&archive).unwrap(), before, "{name}");
            }
            assert!(!dir.parent().unwrap().join("fora.txt").exists() && !dir.join("fora.txt").exists(), "{name}");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn parses_and_enforces_seven_zip_version() {
        assert_eq!(parse_seven_zip_version("\n7-Zip 26.00 (x64) : Copyright (c) 1999-2026\n"), Some((26, 0)));
        assert_eq!(parse_seven_zip_version("7-Zip [64] 25.01 : Copyright"), Some((25, 1)));
        assert_eq!(parse_seven_zip_version("7-Zip (z) 24.09 (x64)"), Some((24, 9)));
        assert!(parse_seven_zip_version("7-Zip 25.00 (x64)").unwrap() < MIN_SEVEN_ZIP);
        assert!(parse_seven_zip_version("7-Zip 25.01 (x64)").unwrap() >= MIN_SEVEN_ZIP);
        assert_eq!(parse_seven_zip_version("unrelated output"), None);
    }

    #[test]
    fn extracts_a_real_rar_with_seven_zip_and_hatch() {
        let rar = PathBuf::from(r"C:\Program Files\WinRAR\Rar.exe");
        if !rar.is_file() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("friendo-rar-{}", uuid::Uuid::new_v4()));
        let src = dir.join("src");
        std::fs::create_dir_all(src.join("Nave")).unwrap();
        let payload: Vec<u8> = (0..300_000u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(src.join("Nave/nave.exe"), b"MZ").unwrap();
        std::fs::write(src.join("Nave/mapa.bin"), &payload).unwrap();

        // 1. Non-solid RAR archive: works with both 7-Zip and HatchZip.
        let non_solid = dir.join("Jogo.rar");
        let ok = quiet(&rar)
            .args(["a", "-ep1", "-r", "-s-", "-m3"])
            .arg(&non_solid)
            .arg(src.join("Nave"))
            .status()
            .unwrap()
            .success();
        assert!(ok && non_solid.is_file());

        if let Some(program) = installed() {
            let out7z = seven_zip(&program, &non_solid, None, &Percent::default()).unwrap();
            assert_eq!(std::fs::read(out7z.join("Nave/mapa.bin")).unwrap(), payload);
            assert!(non_solid.is_file(), "7-Zip keeps the .rar");
        }

        let hatch_rar = dir.join("JogoHatch.rar");
        std::fs::copy(&non_solid, &hatch_rar).unwrap();
        let out_h = hatch(&hatch_rar, None, None, &Percent::default(), &|_| {}).unwrap();
        assert_eq!(std::fs::read(out_h.join("Nave/mapa.bin")).unwrap(), payload);
        assert!(!hatch_rar.exists(), "HatchZip consumes the non-solid .rar");

        // 2. Solid RAR archive: HatchZip refuses without touching the archive.
        let solid = dir.join("Solido.rar");
        let ok_solid = quiet(&rar)
            .args(["a", "-ep1", "-r", "-s", "-m3"])
            .arg(&solid)
            .arg(src.join("Nave"))
            .status()
            .unwrap()
            .success();
        assert!(ok_solid && solid.is_file());
        let before = std::fs::read(&solid).unwrap();
        let err = hatch(&solid, None, None, &Percent::default(), &|_| panic!("solid rar must fail before starting")).unwrap_err();
        assert!(err.to_string().contains("err.downloads.hatchzip_unsupported"), "{err}");
        assert_eq!(std::fs::read(&solid).unwrap(), before, "refused solid .rar stays intact");

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn simple_and_hatch_avoid_folder_collisions_and_preserve_existing_files() {
        let entries = [
            ("Game/bin/game.exe", b"MZ-GAME".to_vec()),
            ("Game/data/level1.bin", (0..120_000u32).map(|n| (n % 239) as u8).collect()),
        ];
        let (dir, archive) = bench(&entries);
        // Existing folder with user files must never be overwritten.
        let existing = dir.join("Nave Livre");
        std::fs::create_dir_all(&existing).unwrap();
        std::fs::write(existing.join("keep.txt"), b"intacto").unwrap();

        let simple_pct = Percent::default();
        let out_simple = files::extract_zip(&archive, None, &|done, all| {
            simple_pct.store(done.saturating_mul(100) / all.max(1), Relaxed);
        })
        .unwrap();
        assert_eq!(out_simple, dir.join("Nave Livre (2)"));
        assert_eq!(std::fs::read(out_simple.join("Game/data/level1.bin")).unwrap(), entries[1].1);
        assert_eq!(std::fs::read(existing.join("keep.txt")).unwrap(), b"intacto");
        assert!(archive.is_file(), "simple extraction keeps the archive");

        let hatch_pct = Percent::default();
        let out_hatch = hatch(&archive, None, None, &hatch_pct, &|_| {}).unwrap();
        assert_eq!(out_hatch, dir.join("Nave Livre (3)"));
        assert_eq!(std::fs::read(out_hatch.join("Game/bin/game.exe")).unwrap(), b"MZ-GAME");
        assert_eq!(std::fs::read(out_hatch.join("Game/data/level1.bin")).unwrap(), entries[1].1);
        assert_eq!(std::fs::read(existing.join("keep.txt")).unwrap(), b"intacto");
        assert!(!archive.exists(), "HatchZip consumes the archive after completion");
        assert_eq!(hatch_pct.load(Relaxed), 100);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hatch_corrupt_archive_and_missing_seven_zip_leave_disk_clean() {
        let dir = std::env::temp_dir().join(format!("friendo-ex-err-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let corrupt = dir.join("Quebrado.zip");
        let raw = b"PK\x03\x04corrupt-zip-payload";
        std::fs::write(&corrupt, raw).unwrap();

        let percent = Percent::default();
        assert!(hatch(&corrupt, None, None, &percent, &|_| panic!("started must not fire on corrupt archive")).is_err());
        assert_eq!(percent.load(Relaxed), 0);
        assert!(!can_continue(&corrupt));
        assert_eq!(std::fs::read(&corrupt).unwrap(), raw);

        let missing_7z = dir.join("no-such-7z.exe");
        assert!(seven_zip(&missing_7z, &corrupt, None, &percent).is_err());
        assert_eq!(std::fs::read(&corrupt).unwrap(), raw);
        assert_eq!(friendly(&anyhow!("Wrong password for entry")), "@@i18n:err.downloads.wrong_password");
        assert_eq!(friendly(&anyhow!("disk read error")), "disk read error");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
