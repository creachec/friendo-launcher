//! Names and folders of downloaded files. Everything that comes from a source, a server or
//! an archive is untrusted: names are checked before they become paths, and nothing here
//! runs a file.
use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const MAX_NAME: usize = 120;
const MAX_LISTED: usize = 200;
const EXTRACT_TMP_PREFIX: &str = ".friendo-extract-";
const PROGRAMS: &[&str] = &["exe", "msi"];
/// Types Windows can run and containers/images whose extracted programs should inherit MotW.
#[cfg(windows)]
const RUNNABLE: &[&str] = &[
    "exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "js", "lnk", "reg", "hta",
    "zip", "rar", "7z", "001", "iso", "img",
];

fn reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit())
}

fn forbidden(c: char) -> bool {
    c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

/// A name that Windows takes as it is: one component, no device name, no stream (`a:b`).
pub fn is_safe_component(name: &str) -> bool {
    !name.is_empty() && name.len() <= 255 && !name.chars().any(forbidden) && !name.ends_with(['.', ' ']) && !reserved(name)
}

/// A relative path made only of safe components.
pub fn safe_relative<'a>(parts: impl IntoIterator<Item = &'a str>) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for part in parts {
        if !is_safe_component(part) {
            return None;
        }
        path.push(part);
    }
    (!path.as_os_str().is_empty()).then_some(path)
}

/// Turns any text into a safe file or folder name.
pub fn clean_name(raw: &str, fallback: &str) -> String {
    let mut text: String = raw.chars().map(|c| if forbidden(c) { ' ' } else { c }).collect();
    text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > MAX_NAME {
        // Keep the extension of a long file name.
        let ext: String = match text.rsplit_once('.') {
            Some((_, e)) if (1..=8).contains(&e.len()) && e.is_ascii() => format!(".{e}"),
            _ => String::new(),
        };
        text = text.chars().take(MAX_NAME - ext.len()).collect::<String>() + &ext;
    }
    let text = text.trim_matches(['.', ' ']).to_string();
    if is_safe_component(&text) { text } else { fallback.to_string() }
}

/// The folder a finished download gets: the title, or "title (2)" when it is taken.
pub fn free_folder(parent: &Path, title: &str) -> PathBuf {
    let name = clean_name(title, "Download");
    (1..)
        .map(|n| if n == 1 { parent.join(&name) } else { parent.join(format!("{name} ({n})")) })
        .find(|p| !p.exists())
        .unwrap_or_else(|| parent.join(name))
}

pub fn free_space(folder: &Path) -> Option<u64> {
    let folder = folder.ancestors().find(|p| p.exists())?;
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let key = |p: &Path| p.to_string_lossy().to_lowercase();
    disks
        .list()
        .iter()
        .filter(|d| key(folder).starts_with(&key(d.mount_point())))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

pub fn folder_size(folder: &Path) -> u64 {
    WalkDir::new(folder).into_iter().flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundFile {
    /// Relative to the download's folder.
    pub path: String,
    pub size: u64,
    pub installer: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundFiles {
    /// The program that looks like the game, for "Adicionar à biblioteca".
    pub suggested: Option<String>,
    pub programs: Vec<FoundFile>,
    /// `.zip` files the launcher can extract.
    pub zips: Vec<FoundFile>,
    /// `.rar` and `.7z` files, extracted by the user's own program.
    pub other_archives: usize,
}

fn extension(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase()
}

/// The first volume of a split `.rar`, or an archive in one file.
fn counts_as_archive(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    match extension(path).as_str() {
        "7z" => true,
        "001" => name.contains(".7z.") || name.contains(".rar."),
        "rar" => match name.rsplit(".part").next().and_then(|t| t.strip_suffix(".rar")) {
            Some(n) if name.contains(".part") && n.bytes().all(|b| b.is_ascii_digit()) => n.parse() == Ok(1),
            _ => true,
        },
        _ => false,
    }
}

pub fn list_files(folder: &Path, suggested: Option<&Path>) -> FoundFiles {
    let mut found = FoundFiles::default();
    let relative = |p: &Path| p.strip_prefix(folder).ok().map(|r| r.to_string_lossy().into_owned());
    found.suggested = suggested.and_then(relative);
    let walk = WalkDir::new(folder).max_depth(8).follow_links(false).sort_by_file_name();
    let entries = walk
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with(EXTRACT_TMP_PREFIX))
        .flatten()
        .filter(|e| e.file_type().is_file());
    for entry in entries {
        let ext = extension(entry.path());
        if counts_as_archive(entry.path()) {
            found.other_archives += 1;
            continue;
        }
        let list = if PROGRAMS.contains(&ext.as_str()) {
            &mut found.programs
        } else if ext == "zip" {
            &mut found.zips
        } else {
            continue;
        };
        if list.len() >= MAX_LISTED {
            continue;
        }
        let Some(path) = relative(entry.path()) else { continue };
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let installer = ext == "msi" || ["setup", "install"].iter().any(|w| name.contains(w));
        list.push(FoundFile { path, size: entry.metadata().map(|m| m.len()).unwrap_or(0), installer });
    }
    // The shallow ones first: the game is rarely the deepest program.
    found.programs.sort_by_key(|f| f.path.matches(['/', '\\']).count());
    found
}

/// A file the user picked from [`list_files`], checked again: it must really be inside
/// the download's folder (no `..`, no link out of it).
pub fn resolve_inside(folder: &Path, relative: &str) -> Result<PathBuf> {
    let parts: Vec<&str> = relative.split(['/', '\\']).collect();
    let path = folder.join(safe_relative(parts).ok_or_else(|| anyhow!("arquivo inválido"))?);
    let real = path.canonicalize().context("arquivo não encontrado")?;
    if !real.starts_with(folder.canonicalize()?) || !real.is_file() {
        bail!("arquivo fora da pasta do download");
    }
    Ok(path)
}

/// Extracts a `.zip` into a new folder beside it. Refuses names that leave the folder,
/// links, and archives that write more than they declare or than the disk has.
pub fn extract_zip(zip_path: &Path, password: Option<&str>, progress: &dyn Fn(u64, u64)) -> Result<PathBuf> {
    let parent = zip_path.parent().ok_or_else(|| anyhow!("pasta inválida"))?;
    let stem = zip_path.file_stem().unwrap_or_default().to_string_lossy();
    let mut archive = zip::ZipArchive::new(fs::File::open(zip_path)?).context("o arquivo .zip está danificado")?;

    let mut total = 0u64;
    let mut names = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i)?;
        let raw = entry.name().replace('\\', "/");
        let raw = raw.trim_end_matches('/');
        let path = safe_relative(raw.split('/').filter(|p| *p != ".")).ok_or_else(|| anyhow!("o .zip tem um nome de arquivo não permitido"))?;
        if entry.is_symlink() {
            bail!("o .zip tem um atalho para fora da pasta");
        }
        total = total.checked_add(entry.size()).ok_or_else(|| anyhow!("tamanho inválido"))?;
        names.push((path, entry.is_dir()));
    }
    if free_space(parent).is_some_and(|free| free < total) {
        bail!("não há espaço no disco para extrair");
    }

    // Remove abandoned staging folders left by a crash during a previous extraction.
    if let Ok(read) = fs::read_dir(parent) {
        for entry in read.flatten() {
            if entry.file_name().to_string_lossy().starts_with(EXTRACT_TMP_PREFIX) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    let staging = parent.join(format!("{EXTRACT_TMP_PREFIX}{}", uuid::Uuid::new_v4().simple()));
    let mut run = || -> Result<()> {
        fs::create_dir_all(&staging)?;
        let mut done = 0u64;
        let mut buf = vec![0u8; 256 * 1024];
        for (i, (path, is_dir)) in names.iter().enumerate() {
            let out = staging.join(path);
            if *is_dir {
                fs::create_dir_all(&out)?;
                continue;
            }
            if let Some(dir) = out.parent() {
                fs::create_dir_all(dir)?;
            }
            let mut entry = match password {
                Some(p) => archive.by_index_decrypt(i, p.as_bytes()),
                None => archive.by_index(i),
            }
            .map_err(|e| anyhow!("não deu para ler o .zip: {e}"))?;
            let declared = entry.size();
            let mut file = fs::File::create(&out)?;
            let mut written = 0u64;
            loop {
                let n = entry.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                written += n as u64;
                if written > declared {
                    bail!("o .zip tem mais dados do que declara");
                }
                file.write_all(&buf[..n])?;
                done += n as u64;
                progress(done, total);
            }
        }
        Ok(())
    };
    if let Err(e) = run() {
        // Created by this call, so nothing of the user's is in it.
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }
    mark_from_internet(&staging);
    let target = free_folder(parent, &stem);
    if let Err(e) = fs::rename(&staging, &target) {
        let _ = fs::remove_dir_all(&staging);
        return Err(anyhow!("não deu para concluir a extração: {e}"));
    }
    Ok(target)
}

/// Marks programs as downloaded, as browsers do, so Windows (SmartScreen, Explorer) warns
/// about them the usual way.
pub fn mark_from_internet(folder: &Path) {
    #[cfg(windows)]
    for entry in WalkDir::new(folder).follow_links(false).into_iter().flatten().filter(|e| e.file_type().is_file()) {
        if RUNNABLE.contains(&extension(entry.path()).as_str()) {
            let mut stream = entry.path().as_os_str().to_owned();
            stream.push(":Zone.Identifier");
            let _ = fs::write(stream, b"[ZoneTransfer]\r\nZoneId=3\r\n");
        }
    }
    #[cfg(not(windows))]
    let _ = folder;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("friendo-dl-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn zip_with(path: &Path, entries: &[(&str, &[u8])]) {
        let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, data) in entries {
            w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn names_from_outside_become_safe_names() {
        assert_eq!(clean_name("Jogo: Edição <Final>?", "x"), "Jogo Edição Final");
        assert_eq!(clean_name("../../evil.exe", "x"), "evil.exe");
        assert_eq!(clean_name("CON", "arquivo"), "arquivo");
        assert_eq!(clean_name("nul.txt", "arquivo"), "arquivo");
        assert_eq!(clean_name("...", "arquivo"), "arquivo");
        assert!(clean_name(&("a".repeat(400) + ".zip"), "x").ends_with(".zip"));
        for bad in ["..", "a:b", "a/b", r"a\b", "COM1", "fim.", "fim ", "", "a\u{0}b"] {
            assert!(!is_safe_component(bad), "{bad:?}");
        }
        assert!(safe_relative(["Data", "..", "x"]).is_none());
        assert_eq!(safe_relative(["Data", "x.bin"]).unwrap(), Path::new("Data").join("x.bin"));
    }

    #[test]
    fn lists_the_game_and_never_resolves_outside_the_folder() {
        let dir = temp();
        for f in ["Jogo.exe", "setup.exe", "Data/deep/tool.exe", "a.part1.rar", "a.part2.rar", "b.7z", "c.zip", "leia.txt"] {
            let p = dir.join("dl").join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"x").unwrap();
        }
        fs::write(dir.join("fora.exe"), b"x").unwrap();
        let root = dir.join("dl");
        let found = list_files(&root, Some(&root.join("Jogo.exe")));
        assert_eq!(found.suggested.as_deref(), Some("Jogo.exe"));
        assert_eq!(found.programs.len(), 3);
        assert!(found.programs.iter().any(|f| f.path == "setup.exe" && f.installer));
        assert!(found.programs[2].path.contains("tool.exe"), "deep programs last");
        assert_eq!((found.zips.len(), found.other_archives), (1, 2));
        assert!(resolve_inside(&root, "Jogo.exe").is_ok());
        assert!(resolve_inside(&root, "Data/deep/tool.exe").is_ok());
        for bad in ["../fora.exe", r"..\fora.exe", "nada.exe", "Data", "C:/Windows/notepad.exe", ""] {
            assert!(resolve_inside(&root, bad).is_err(), "{bad}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn extracts_a_zip_and_refuses_one_that_escapes() {
        let dir = temp();
        let good = dir.join("jogo.zip");
        zip_with(&good, &[("Jogo/Jogo.exe", b"MZ"), ("Jogo/data.bin", &[7; 5000])]);
        let out = extract_zip(&good, None, &|_, _| {}).unwrap();
        assert_eq!(out, dir.join("jogo"));
        assert_eq!(fs::read(out.join("Jogo/data.bin")).unwrap().len(), 5000);
        assert_eq!(extract_zip(&good, None, &|_, _| {}).unwrap(), dir.join("jogo (2)"), "never overwrites");

        for name in ["../fora.txt", "a/../../fora.txt", "/fora.txt", "C:/fora.txt", "a/x:y"] {
            let bad = dir.join("mau.zip");
            zip_with(&bad, &[(name, b"x")]);
            assert!(extract_zip(&bad, None, &|_, _| {}).is_err(), "{name}");
            assert!(!dir.join("fora.txt").exists() && !dir.join("mau").exists());
        }
        // Abandoned staging dirs are ignored by list_files and cleaned up on next extraction.
        let orphan = dir.join(format!("{EXTRACT_TMP_PREFIX}leftover"));
        fs::create_dir_all(&orphan).unwrap();
        fs::write(orphan.join("Parcial.exe"), b"MZ").unwrap();
        assert!(list_files(&dir, None).programs.iter().all(|f| !f.path.contains("Parcial.exe")));
        let _ = extract_zip(&good, None, &|_, _| {}).unwrap();
        assert!(!orphan.exists(), "next extraction cleans abandoned staging folders");
        fs::remove_dir_all(dir).unwrap();
    }
}
