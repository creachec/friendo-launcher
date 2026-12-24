//! Bounded discovery. Never run a file to identify it.
use super::extra_stores::build_manual_game_record;
use crate::models::GameRecord;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;
pub const ROOT: &str = r"C:\Games";

fn words(name: &str) -> String {
    let mut out = String::new();
    let mut lower = false;
    for ch in name.chars() {
        if lower && ch.is_uppercase() {
            out.push(' ');
        }
        lower = ch.is_lowercase();
        out.push(if matches!(ch, '.' | '_') { ' ' } else { ch });
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn folder_title(dir: &Path) -> String {
    let raw = dir.file_name().unwrap_or_default().to_string_lossy();
    let mut name = raw.strip_suffix("LauncherEpic").unwrap_or(&raw);
    if name.to_ascii_lowercase().ends_with(".com") {
        if let Some((title, _site)) = name[..name.len() - 4].rsplit_once('.') {
            name = title;
        }
    }
    words(name)
}

fn viable(path: &Path) -> bool {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return false;
    }
    let name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    ![
        "unins",
        "setup",
        "install",
        "crash",
        "redist",
        "update",
        "patcher",
        "anticheat",
        "anti-cheat",
        "config",
        "dxset",
        "diagnostic",
        "benchmark",
        "reporter",
        "helper",
        "server",
        "unityhub",
        "editor",
        "feedback",
        "prereq",
        "eossdk",
        "bootstrapper",
        "browser",
        "dotnet",
        "steamcmd",
        "vc_run",
        "easyanti",
        "bugreport",
    ]
    .iter()
    .any(|s| name.contains(s))
}

pub fn pick_executable(folder: &Path) -> Option<PathBuf> {
    let key = folder_title(folder).to_lowercase().replace(' ', "");
    let mut best = None;
    let mut score = 0;
    let walk = WalkDir::new(folder)
        .max_depth(5)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            if !entry.file_type().is_dir() || entry.depth() == 0 {
                return true;
            }
            let part = entry.file_name().to_string_lossy().to_ascii_lowercase();
            !part.starts_with('.')
                && !part.ends_with("_data")
                && !matches!(
                    part.as_str(),
                    "engine"
                        | "content"
                        | "plugins"
                        | "redist"
                        | "support"
                        | "extras"
                        | "data"
                        | "assets"
                        | "tools"
                        | "movies"
                        | "__installer"
                        | "commonredist"
                        | "saved"
                        | "localization"
                )
        });
    for entry in walk.flatten().take(4096) {
        if !entry.file_type().is_file() || !viable(entry.path()) {
            continue;
        }
        let stem = entry.path().file_stem()?.to_string_lossy().to_lowercase();
        let name = stem.replace([' ', '_', '-'], "");
        let rank = (6 - entry.depth()) * 10
            + if key == name {
                12
            } else if key.contains(&name) {
                7
            } else {
                0
            }
            + if stem.ends_with("-shipping") { 5 } else { 0 };
        if rank > score
            || (rank == score && best.as_deref().is_some_and(|b: &Path| entry.path() < b))
        {
            best = Some(entry.into_path());
            score = rank;
        }
    }
    best
}

fn normalize_path(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Whether a folder may be searched for games. Each folder inside it counts as one game, so
/// a whole drive or a Windows folder would fill the library with programs.
pub fn check_folder(path: &Path) -> Result<(), &'static str> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Err("Escolha uma pasta, não o disco inteiro.");
    }
    let norm = normalize_path(path);
    if !norm.is_absolute() || norm.parent().is_none() {
        return Err("Escolha uma pasta, não o disco inteiro.");
    }
    let key = path_key(&norm);
    let has = |name: &str| std::env::var_os(name).is_some_and(|v| path_key(&normalize_path(Path::new(&v))) == key);
    let system = std::env::var_os("SystemRoot").is_some_and(|v| {
        let root = path_key(&normalize_path(Path::new(&v)));
        key == root || key.starts_with(&format!("{root}\\"))
    });
    if system || ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData", "USERPROFILE", "APPDATA", "LOCALAPPDATA"].iter().any(|n| has(n)) {
        return Err("Esta pasta é do Windows ou tem outros programas. Escolha uma só de jogos.");
    }
    Ok(())
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

pub fn scan<'a>(root: &Path, known: impl IntoIterator<Item = &'a GameRecord>) -> Vec<GameRecord> {
    let mut occupied = HashSet::new();
    for g in known {
        for path in [&g.executable_path, &g.install_dir].into_iter().flatten() {
            let mut p = Path::new(path);
            while let Some(parent) = p.parent() {
                if path_key(parent) == path_key(root) {
                    if g.executable_path.as_deref().is_none_or(|exe| Path::new(exe).is_file()) {
                        occupied.insert(path_key(p));
                    }
                    break;
                }
                p = parent;
            }
        }
    }
    let mut out = vec![];
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        let path = entry.path();
        if occupied.contains(&path_key(&path))
            || ft.is_symlink()
            || entry.file_name().to_string_lossy().starts_with('.')
        {
            continue;
        }
        let (title, exe) = if ft.is_file() && viable(&path) {
            (
                words(&path.file_stem().unwrap_or_default().to_string_lossy()),
                path,
            )
        } else if ft.is_dir() {
            let Some(exe) = pick_executable(&path) else {
                continue;
            };
            let stem = exe.file_stem().unwrap_or_default().to_string_lossy();
            let title = if path.join(format!("{stem}_Data")).is_dir() {
                words(&stem)
            } else {
                folder_title(&path)
            };
            (title, exe)
        } else {
            continue;
        };
        if let Ok(mut game) =
            build_manual_game_record(title, exe.to_string_lossy().into_owned(), None, None)
        {
            game.platform_label = "PC / Local".into();
            out.push(game);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unity_unreal_and_store_copies() {
        let tmp = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        for file in [
            "Petit Planet Game/PetitPlanet.exe",
            "Petit Planet Game/UnityCrashHandler64.exe",
            "Petit Planet Game/PetitPlanet_Data/Plugins/Helper.exe",
            "Example.Tales.Site.com/Elliot.exe",
            "Example.Tales.Site.com/Elliot/Binaries/Win64/Elliot-Win64-Shipping.exe",
            "Other/setup.exe",
            "Other/Engine/vc_redist.exe",
            "MyGame.exe",
        ] {
            let path = tmp.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, []).unwrap();
        }
        let all = scan(&tmp, &[]);
        assert_eq!(all.len(), 3);
        assert!(all.iter().any(|g| g.title == "Petit Planet"));
        assert!(all.iter().any(|g| g.title == "Example Tales"
            && g.executable_path.as_ref().unwrap().ends_with("Elliot.exe")));
        assert!(scan(&tmp, &all).is_empty());
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn only_folders_of_games_are_searched() {
        assert!(check_folder(&std::env::temp_dir().join("Jogos")).is_ok());
        assert!(check_folder(Path::new("Jogos")).is_err());
        #[cfg(windows)]
        for bad in [r"D:\", r"C:\Games\..", r"C:\Windows\System32", r"c:\program files\", r"C:\Program Files (x86)"] {
            assert!(check_folder(Path::new(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    #[ignore = "requires a local Windows library"]
    fn local_scan_is_idempotent() {
        let temp = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let db = crate::db::Database::open(&temp).unwrap();
        let start = std::time::Instant::now();
        let count = crate::providers::refresh_local_installs(&db).unwrap();
        println!("{count} jogos em {:?}", start.elapsed());
        for g in db.list_games().unwrap() {
            println!(
                "{} {} {:?} arte={}",
                g.provider.as_str(),
                g.title,
                g.executable_path,
                g.hero_path.is_some()
            );
            assert!(Path::new(g.executable_path.as_ref().unwrap()).is_file());
        }
        assert_eq!(crate::providers::refresh_local_installs(&db).unwrap(), 0);
        drop(db);
        fs::remove_dir_all(temp).unwrap();
    }
}
