use crate::models::{GameProviderId, GameRecord};
use crate::providers::win_util;
use anyhow::{anyhow, Result};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct EpicManifest {
    #[serde(default)]
    pub app_name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub catalog_namespace: String,
    #[serde(default)]
    pub catalog_item_id: String,
    #[serde(default)]
    pub install_location: String,
    #[serde(default)]
    pub launch_executable: String,
    #[serde(default)]
    pub launch_command: String,
    #[serde(default)]
    pub app_categories: Vec<String>,
    #[serde(default)]
    pub main_game_app_name: String,
    #[serde(rename = "bIsIncompleteInstall", default)]
    pub is_incomplete_install: bool,
    #[serde(default)]
    pub install_size: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LauncherInstalledFile {
    #[serde(default)]
    installation_list: Vec<LauncherInstalledEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LauncherInstalledEntry {
    #[serde(default)]
    install_location: String,
    #[serde(default)]
    namespace_id: String,
    #[serde(default)]
    item_id: String,
    #[serde(default)]
    app_name: String,
}

/// Resolves the Epic Games manifests directory from Registry with ProgramData fallback.
pub fn get_epic_manifests_dir() -> Option<PathBuf> {
    let candidates = [
        win_util::reg_read_string_hkcu(r"Software\Epic Games\EOS", "ModSdkMetadataDir"),
        win_util::reg_read_string_hklm(
            r"SOFTWARE\WOW6432Node\Epic Games\EpicGamesLauncher",
            "AppDataPath",
        )
        .map(|p| format!(r"{}\Manifests", p.trim_end_matches('\\'))),
        Some(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests".to_string()),
    ];

    for cand in candidates.into_iter().flatten() {
        let p = PathBuf::from(cand.trim());
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

/// Strictly filters out Unreal Engine installations (`CatalogNamespace == "ue"`), Fab/Quixel plugins,
/// incomplete installs, missing executables, DLCs (`MainGameAppName != AppName`), and non-game categories.
pub fn is_valid_epic_game_manifest(m: &EpicManifest, verify_exe_exists: bool) -> bool {
    if m.app_name.trim().is_empty() || m.display_name.trim().is_empty() {
        return false;
    }
    // Exclude Unreal Engine & Fab/Quixel plugins
    if m.catalog_namespace.trim().eq_ignore_ascii_case("ue") {
        return false;
    }
    // Exclude incomplete installs
    if m.is_incomplete_install {
        return false;
    }
    // Require a non-empty LaunchExecutable
    if m.launch_executable.trim().is_empty() {
        return false;
    }
    // Exclude DLCs / add-ons where MainGameAppName differs from AppName
    if !m.main_game_app_name.trim().is_empty()
        && !m
            .main_game_app_name
            .trim()
            .eq_ignore_ascii_case(m.app_name.trim())
    {
        return false;
    }

    // Strict category filtering (engines/plugins/editors/assets/samples)
    let banned_cat = m.app_categories.iter().any(|c| {
        let cl = c.trim().to_lowercase();
        cl.starts_with("engines")
            || cl.starts_with("plugins")
            || cl.starts_with("editors")
            || cl.starts_with("assets")
            || cl.starts_with("samples")
            || cl.contains("ue4")
            || cl.contains("ue5")
            || cl == "vault"
    });
    if banned_cat {
        return false;
    }
    if !m.app_categories.is_empty() {
        let has_game_cat = m.app_categories.iter().any(|c| {
            let cl = c.trim().to_lowercase();
            cl == "games" || cl.starts_with("games/")
        });
        if !has_game_cat {
            return false;
        }
    }

    let lower_name = m.display_name.to_lowercase();
    if lower_name.starts_with("unreal engine")
        || lower_name.contains("quixel bridge")
        || lower_name.contains("fab ue plugin")
    {
        return false;
    }

    if verify_exe_exists {
        let exe_path = Path::new(&m.install_location).join(&m.launch_executable);
        if !exe_path.is_file() {
            return false;
        }
    }

    true
}

/// Builds the official Epic Games Launcher URI:
/// `com.epicgames.launcher://apps/{ns}%3A{catId}%3A{appName}?action=launch&silent=true`
pub fn build_epic_launch_uri(ns: &str, catalog_item_id: &str, app_name: &str) -> String {
    format!(
        "com.epicgames.launcher://apps/{}%3A{}%3A{}?action=launch&silent=true",
        win_util::url_encode_component(ns),
        win_util::url_encode_component(catalog_item_id),
        win_util::url_encode_component(app_name),
    )
}

/// EGL v2 keeps an append-only journal. A pending install and a completed
/// one can share the same ID. Never index the entire catalog as installed.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Installation {
    installation_id: String,
    complete: bool,
    dir: String,
    platform: String,
    namespace: String,
    item_id: String,
    artifact_id: String,
    launch_executable: String,
    launch_command: String,
}

fn resolve_location(dir: &str, exe: &str, root: &Path) -> Option<PathBuf> {
    let original = Path::new(dir);
    let rel = Path::new(exe);
    if !original.is_absolute()
        || !exe.to_ascii_lowercase().ends_with(".exe")
        || !rel.components().all(|part| {
            matches!(
                part,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        })
    {
        return None;
    }
    // The store may still point at the old drive after a move. Only match
    // the same folder, Epic marker and exact launch path.
    if let Some(name) = original.file_name() {
        let moved = root.join(name);
        if moved.join(".egstore").is_dir() && moved.join(rel).is_file() {
            return Some(moved);
        }
    }
    original.join(rel).is_file().then(|| original.to_owned())
}

fn from_epic(m: EpicManifest, root: &Path) -> Option<GameRecord> {
    if !is_valid_epic_game_manifest(&m, false) {
        return None;
    }
    let dir = resolve_location(&m.install_location, &m.launch_executable, root)?;
    let mut game = win_util::base_game_record(
        format!("epic:{}", m.app_name),
        GameProviderId::Epic,
        m.app_name.clone(),
        "pc_epic",
        "Epic Games",
        m.display_name,
    );
    game.install_dir = Some(dir.to_string_lossy().into_owned());
    game.executable_path = Some(
        dir.join(m.launch_executable.replace('/', "\\"))
            .to_string_lossy()
            .into_owned(),
    );
    game.launch_args =
        (!m.launch_command.trim().is_empty()).then(|| m.launch_command.trim().to_owned());
    // If the registered executable no longer exists the URI can open an install
    // prompt instead of the game. Use the relocated executable in that case.
    if Path::new(&m.install_location)
        .join(&m.launch_executable)
        .is_file()
    {
        game.launch_uri = Some(build_epic_launch_uri(
            &m.catalog_namespace,
            &m.catalog_item_id,
            &m.app_name,
        ));
    }
    game.store_id = Some(m.catalog_item_id);
    Some(game)
}

fn scan_journal(dir: &Path, root: &Path) -> Vec<GameRecord> {
    let Ok(file) = fs::File::open(dir.join("installations.jsonl")) else {
        return vec![];
    };
    let mut latest = HashMap::new();
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        let Ok(row) = serde_json::from_str::<Installation>(line.trim_start_matches('\u{feff}'))
        else {
            continue;
        };
        if row.installation_id.is_empty() && row.artifact_id.is_empty() {
            continue;
        }
        let key = if row.installation_id.is_empty() {
            &row.artifact_id
        } else {
            &row.installation_id
        };
        latest.insert(key.to_owned(), row);
    }
    let catalog = fs::File::open(dir.join("cache/prod/catalog-cache.json"))
        .ok()
        .and_then(|f| serde_json::from_reader::<_, serde_json::Value>(BufReader::new(f)).ok())
        .unwrap_or_default();
    latest
        .into_values()
        .filter_map(|row| {
            if !row.complete
                || row.artifact_id.is_empty()
                || row.item_id.is_empty()
                || row.namespace.is_empty()
                || (!row.platform.is_empty() && !row.platform.eq_ignore_ascii_case("windows"))
            {
                return None;
            }
            let item = &catalog["items"][&row.item_id]["item"];
            if item["mainGameItem"]["id"]
                .as_str()
                .is_some_and(|id| id != row.item_id)
            {
                return None;
            }
            let title = item["title"]
                .as_str()
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| super::loose::folder_title(Path::new(&row.dir)));
            let categories = item["categories"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c["path"].as_str().map(str::to_owned))
                .collect();
            let mut game = from_epic(
                EpicManifest {
                    app_name: row.artifact_id,
                    display_name: title,
                    catalog_namespace: row.namespace,
                    catalog_item_id: row.item_id,
                    install_location: row.dir,
                    launch_executable: row.launch_executable,
                    launch_command: row.launch_command,
                    app_categories: categories,
                    main_game_app_name: String::new(),
                    is_incomplete_install: false,
                    install_size: 0,
                },
                root,
            )?;
            let image = |kind: &str| {
                item["keyImages"]
                    .as_array()?
                    .iter()
                    .find(|i| i["type"] == kind)?["url"]
                    .as_str()
                    .filter(|url| url.starts_with("https://"))
                    .map(str::to_owned)
            };
            game.box_art_path = image("DieselGameBoxTall");
            game.hero_path = image("DieselGameBox").or_else(|| image("OfferImageWide"));
            game.developer = item["developer"].as_str().map(str::to_owned);
            Some(game)
        })
        .collect()
}

pub fn scan_epic_games() -> Result<(Vec<GameRecord>, Vec<String>)> {
    let root = Path::new(super::loose::ROOT);
    let mut games = dirs::data_local_dir()
        .map(|d| scan_journal(&d.join("com.epicgames.eglv2"), root))
        .unwrap_or_default();
    let mut seen = HashSet::new();
    games.retain(|g| seen.insert(g.provider_game_id.to_ascii_lowercase()));
    if let Some(dir) = get_epic_manifests_dir() {
        for entry in fs::read_dir(dir)?.flatten() {
            let path = entry.path();
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("item"))
            {
                continue;
            }
            let Ok(raw) = fs::read_to_string(path) else {
                continue;
            };
            let Ok(m) = serde_json::from_str::<EpicManifest>(raw.trim_start_matches('\u{feff}'))
            else {
                continue;
            };
            if let Some(g) = from_epic(m, root) {
                if seen.insert(g.provider_game_id.to_ascii_lowercase()) {
                    games.push(g);
                }
            }
        }
    }
    // Legacy LauncherInstalled.dat can outlive its *.item. Only recover
    // existing directories with an executable, never an engine or a DLC.
    if let Ok(raw) =
        fs::read_to_string(r"C:\ProgramData\Epic\UnrealEngineLauncher\LauncherInstalled.dat")
    {
        if let Ok(dat) =
            serde_json::from_str::<LauncherInstalledFile>(raw.trim_start_matches('\u{feff}'))
        {
            for row in dat.installation_list {
                let dir = Path::new(&row.install_location);
                if row.namespace_id.eq_ignore_ascii_case("ue")
                    || row.app_name.is_empty()
                    || row.item_id.is_empty()
                    || row.app_name.to_lowercase().contains("dlc")
                    || !dir.is_absolute()
                    || seen.contains(&row.app_name.to_ascii_lowercase())
                    || games.iter().any(|g| {
                        g.install_dir
                            .as_ref()
                            .is_some_and(|d| d.eq_ignore_ascii_case(&row.install_location))
                    })
                {
                    continue;
                }
                let Some(exe) = super::loose::pick_executable(dir) else {
                    continue;
                };
                let mut g = win_util::base_game_record(
                    format!("epic:{}", row.app_name),
                    GameProviderId::Epic,
                    row.app_name.clone(),
                    "pc_epic",
                    "Epic Games",
                    super::loose::folder_title(dir),
                );
                g.launch_uri = Some(build_epic_launch_uri(
                    &row.namespace_id,
                    &row.item_id,
                    &row.app_name,
                ));
                g.store_id = Some(row.item_id);
                g.install_dir = Some(row.install_location);
                g.executable_path = Some(exe.to_string_lossy().into_owned());
                seen.insert(row.app_name.to_ascii_lowercase());
                games.push(g);
            }
        }
    }
    Ok((games, vec![]))
}

/// Launches an Epic game via `com.epicgames.launcher://...` URI, with direct `.exe` fallback.
pub fn launch_epic_game(game: &GameRecord, prefer_direct_exe: bool) -> Result<Option<u32>> {
    if prefer_direct_exe {
        if let Some(pid) = try_spawn_direct_exe(game)? {
            return Ok(Some(pid));
        }
    }

    if let Some(uri) = &game.launch_uri {
        if win_util::shell_open_uri(uri).is_ok() {
            return Ok(None);
        }
    }

    if let Some(pid) = try_spawn_direct_exe(game)? {
        return Ok(Some(pid));
    }

    Err(anyhow!(crate::i18n::msg_params(
        "err.provider.epic_launch_failed",
        serde_json::json!({ "title": game.title })
    )))
}

fn try_spawn_direct_exe(game: &GameRecord) -> Result<Option<u32>> {
    let Some(exe) = &game.executable_path else {
        return Ok(None);
    };
    let exe_path = Path::new(exe);
    if !exe_path.is_file() {
        return Ok(None);
    }
    let mut cmd = Command::new(exe_path);
    if let Some(dir) = &game.install_dir {
        if Path::new(dir).is_dir() {
            cmd.current_dir(dir);
        }
    }
    if let Some(args) = &game.launch_args {
        for arg in win_util::split_command_args(args) {
            cmd.arg(arg);
        }
    }
    let child = cmd.spawn()?;
    Ok(Some(child.id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_prefers_latest_complete_install_and_relocated_folder() {
        let temp = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let root = temp.join("Games");
        let moved = root.join("Foo");
        fs::create_dir_all(moved.join(".egstore")).unwrap();
        fs::create_dir_all(temp.join("cache/prod")).unwrap();
        fs::write(moved.join("Foo.exe"), []).unwrap();
        fs::write(
            temp.join("cache/prod/catalog-cache.json"),
            r#"{"items":{"i":{"item":{"title":"My Game","categories":[{"path":"games"}]}}}}"#,
        )
        .unwrap();
        let mut row = serde_json::json!({"installationId":"a","complete":true,"dir":temp.join("Old/Foo"),"platform":"Windows","namespace":"ns","itemId":"i","artifactId":"foo","launchExecutable":"Foo.exe"});
        let journal = temp.join("installations.jsonl");
        fs::write(&journal, format!("{{}}\n{row}\nnot-json\n{row}")).unwrap();
        let games = scan_journal(&temp, &root);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].title, "My Game");
        assert_eq!(games[0].launch_uri, None);
        assert!(Path::new(games[0].executable_path.as_ref().unwrap()).exists());
        let first = row.to_string();
        row["complete"] = false.into();
        fs::write(&journal, format!("{first}\n{row}")).unwrap();
        assert!(scan_journal(&temp, &root).is_empty());
        assert!(resolve_location(moved.to_str().unwrap(), "../Other.exe", &root).is_none());
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn excludes_unreal_engine_and_plugins_and_dlcs() {
        let ue5 = EpicManifest {
            app_name: "UE_5.9".into(),
            display_name: "Unreal Engine 5.9".into(),
            catalog_namespace: "ue".into(),
            catalog_item_id: "item1".into(),
            install_location: r"C:\Program Files\Epic Games\UE_5.9".into(),
            launch_executable: r"Engine\Binaries\Win64\UnrealEditor.exe".into(),
            launch_command: String::new(),
            app_categories: vec!["engines".into(), "engines/ue5".into()],
            main_game_app_name: "UE_5.9".into(),
            is_incomplete_install: false,
            install_size: 40_000_000_000,
        };
        assert!(!is_valid_epic_game_manifest(&ue5, false));

        let fab_plugin = EpicManifest {
            app_name: "FabPlugin_5.9".into(),
            display_name: "Fab UE Plugin".into(),
            catalog_namespace: "ue".into(),
            catalog_item_id: "item2".into(),
            install_location: r"C:\Plugins".into(),
            launch_executable: String::new(),
            launch_command: String::new(),
            app_categories: vec!["plugins".into()],
            main_game_app_name: String::new(),
            is_incomplete_install: false,
            install_size: 100,
        };
        assert!(!is_valid_epic_game_manifest(&fab_plugin, false));

        let dlc = EpicManifest {
            app_name: "AlanWake2_DLC1".into(),
            display_name: "Alan Wake 2 Night Springs".into(),
            catalog_namespace: "dc9d2e".into(),
            catalog_item_id: "dlc1".into(),
            install_location: r"C:\Games\AW2".into(),
            launch_executable: "AlanWake2.exe".into(),
            launch_command: String::new(),
            app_categories: vec!["games".into()],
            main_game_app_name: "AlanWake2".into(),
            is_incomplete_install: false,
            install_size: 1000,
        };
        assert!(!is_valid_epic_game_manifest(&dlc, false));

        let incomplete = EpicManifest {
            app_name: "RocketLeague".into(),
            display_name: "Rocket League".into(),
            catalog_namespace: "9773aa1aa54f4f7b80e44bef04986cea".into(),
            catalog_item_id: "cat1".into(),
            install_location: r"C:\Games\RL".into(),
            launch_executable: "RocketLeague.exe".into(),
            launch_command: String::new(),
            app_categories: vec!["games".into()],
            main_game_app_name: "RocketLeague".into(),
            is_incomplete_install: true,
            install_size: 1000,
        };
        assert!(!is_valid_epic_game_manifest(&incomplete, false));

        let real_game = EpicManifest {
            app_name: "Sugar".into(),
            display_name: "Rocket League".into(),
            catalog_namespace: "9773aa1aa54f4f7b80e44bef04986cea".into(),
            catalog_item_id: "cat1".into(),
            install_location: r"C:\Games\RL".into(),
            launch_executable: "Binaries/Win64/RocketLeague.exe".into(),
            launch_command: String::new(),
            app_categories: vec!["public".into(), "games".into()],
            main_game_app_name: "Sugar".into(),
            is_incomplete_install: false,
            install_size: 25_000_000_000,
        };
        assert!(is_valid_epic_game_manifest(&real_game, false));
        assert_eq!(
            build_epic_launch_uri(&real_game.catalog_namespace, &real_game.catalog_item_id, &real_game.app_name),
            "com.epicgames.launcher://apps/9773aa1aa54f4f7b80e44bef04986cea%3Acat1%3ASugar?action=launch&silent=true"
        );
    }
}
