//! Read-only installation sizes. Never follow junctions or charge a whole ROM directory to one title.
use crate::models::{GameProviderId, GameRecord};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use walkdir::WalkDir;

pub fn drives() -> Value {
    let drives = sysinfo::Disks::new_with_refreshed_list();
    Value::Array(drives.list().iter().filter(|d| d.total_space() > 0).map(|d| {
        json!({"root":d.mount_point(), "free":d.available_space(), "total":d.total_space()})
    }).collect())
}

fn local(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
            && path.is_absolute()
            && !path.components().any(|c| c == Component::ParentDir)
    }
    #[cfg(not(windows))]
    path.is_absolute()
}

fn install(game: &GameRecord) -> Option<&Path> {
    game.install_dir
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(Path::new)
        .or_else(|| Path::new(game.executable_path.as_deref()?).parent())
}

pub fn folder(game: &GameRecord) -> Option<PathBuf> {
    let p = install(game)?;
    (local(p) && p.parent().is_some() && p.is_dir()).then(|| p.to_owned())
}

fn link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

fn directory_bytes(root: &Path) -> Option<u64> {
    let start = Instant::now();
    let mut bytes = 0u64;
    let mut walk = WalkDir::new(root).follow_root_links(false).into_iter();
    while let Some(result) = walk.next() {
        if start.elapsed() > Duration::from_secs(12) {
            return None;
        }
        let item = result.ok()?;
        let meta = item.metadata().ok()?;
        if link(&meta) {
            if item.depth() == 0 {
                return None;
            }
            if meta.is_dir() {
                walk.skip_current_dir();
            }
        } else if meta.is_file() {
            bytes = bytes.checked_add(meta.len())?;
        }
    }
    Some(bytes)
}

fn rom_bytes(g: &GameRecord) -> Option<u64> {
    let files = if g.disc_paths.is_empty() {
        std::slice::from_ref(g.executable_path.as_ref()?)
    } else {
        &g.disc_paths[..]
    };
    let mut seen = std::collections::HashSet::new();
    files
        .iter()
        .filter(|s| seen.insert(s.to_lowercase()))
        .try_fold(0u64, |n, s| {
            if !local(Path::new(s)) {
                return None;
            }
            let m = fs::symlink_metadata(s).ok()?;
            if !m.is_file() || link(&m) {
                return None;
            }
            n.checked_add(m.len())
        })
}

pub fn measure(games: &[GameRecord], id: &str) -> Option<Value> {
    let game = games
        .iter()
        .find(|g| g.id == id && g.provider != GameProviderId::WindowsApp)?;
    let root = folder(game)?;
    let rom = game.provider == GameProviderId::Emulator;
    let key = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    };
    let path = key(&root);
    let shared = !rom
        && games.iter().any(|other| {
            other.id != id
                && install(other).is_some_and(|p| {
                    let other = key(p);
                    other == path || other.starts_with(&format!("{path}\\"))
                })
        });
    let bytes = if rom {
        rom_bytes(game)
    } else if shared {
        None
    } else {
        directory_bytes(&root)
    };
    Some(json!({"folder":root, "bytes":bytes, "shared":shared}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disk_report_includes_current_drive_with_sensible_capacity() {
        let here = std::env::current_dir().unwrap();
        let report = drives();
        let row = report.as_array().unwrap().iter().find(|d| {
            here.to_string_lossy().to_lowercase().starts_with(&d["root"].as_str().unwrap().to_lowercase())
        }).unwrap();
        assert!(row["free"].as_u64().unwrap() <= row["total"].as_u64().unwrap());
    }

    #[test]
    fn measures_nested_files_and_individual_roms_without_counting_shared_directories() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(root.join("data")).unwrap();
        let rom = root.join("first.bin");
        fs::write(&rom, [0u8; 10]).unwrap();
        fs::write(root.join("data/second.bin"), [0u8; 25]).unwrap();
        let mut g = GameRecord {
            id: "a".into(),
            install_dir: Some(root.to_string_lossy().into()),
            ..Default::default()
        };
        assert_eq!(measure(&[g.clone()], "a").unwrap()["bytes"], 35);
        let mut other = g.clone();
        other.id = "b".into();
        assert_eq!(
            measure(&[g.clone(), other.clone()], "a").unwrap()["shared"],
            true
        );
        g.provider = GameProviderId::Emulator;
        g.disc_paths = vec![rom.to_string_lossy().into(); 2];
        assert_eq!(measure(&[g, other], "a").unwrap()["bytes"], 10);
        fs::remove_file(rom).unwrap();
        fs::remove_file(root.join("data/second.bin")).unwrap();
        fs::remove_dir(root.join("data")).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
