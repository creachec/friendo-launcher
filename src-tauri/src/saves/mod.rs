//! Save backups: which folders of this PC hold a game's saves.
//! The launcher only suggests; a folder is read or written after the user picks it.
pub mod backup;
pub mod drive;

use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// The Windows folders where games keep saves.
#[derive(Debug, Clone, Default)]
pub struct Places {
    pub home: PathBuf,
    pub roaming: PathBuf,
    pub local: PathBuf,
    pub local_low: PathBuf,
    pub documents: PathBuf,
    pub saved_games: PathBuf,
    /// `Steam\userdata`.
    pub steam_userdata: Option<PathBuf>,
}

impl Places {
    pub fn of_this_pc(steam: Option<PathBuf>) -> Option<Self> {
        let home = dirs::home_dir()?;
        let local = dirs::data_local_dir()?;
        Some(Self {
            roaming: dirs::config_dir()?,
            local_low: local.parent()?.join("LocalLow"),
            documents: dirs::document_dir().unwrap_or_else(|| home.join("Documents")),
            saved_games: home.join("Saved Games"),
            steam_userdata: steam.map(|s| s.join("userdata")),
            local,
            home,
        })
    }

    fn tokens<'a>(&'a self, install: Option<&'a Path>) -> Vec<(&'static str, &'a Path)> {
        let mut all = vec![
            ("%LOCALLOW%", self.local_low.as_path()),
            ("%LOCALAPPDATA%", &self.local),
            ("%APPDATA%", &self.roaming),
            ("%DOCUMENTS%", &self.documents),
            ("%SAVEDGAMES%", &self.saved_games),
            ("%USERPROFILE%", &self.home),
        ];
        if let Some(dir) = install {
            all.push(("%GAME%", dir));
        }
        // The deepest one that contains the folder says the most.
        all.sort_by_key(|(_, p)| std::cmp::Reverse(p.as_os_str().len()));
        all
    }

    /// The folder without this PC's user name, so another PC recognises it.
    pub fn portable(&self, folder: &Path, install: Option<&Path>) -> String {
        for (token, base) in self.tokens(install) {
            if let Some(rest) = inside(folder, base).filter(|r| !r.is_empty()) {
                return format!("{token}\\{rest}");
            }
        }
        key(folder)
    }

    /// Where a folder saved by another PC would be on this one.
    pub fn on_this_pc(&self, portable: &str, install: Option<&Path>) -> Option<PathBuf> {
        let (token, rest) = portable.split_once('\\')?;
        let base = self.tokens(install).into_iter().find(|(t, _)| *t == token)?.1;
        Some(base.join(crate::downloads::files::safe_relative(rest.split('\\'))?))
    }

    /// Whether a folder may hold a game's saves: never one shared with other programs,
    /// because restoring replaces everything in it.
    pub fn check(&self, folder: &Path, install: Option<&Path>, app_data: &Path) -> Result<(), &'static str> {
        if !folder.is_absolute() || folder.parent().is_none() || folder.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            return Err("Escolha a pasta dos saves, não o disco inteiro.");
        }
        let my_games = self.documents.join("My Games");
        let shared = self.tokens(install).into_iter().map(|(_, p)| p).chain([my_games.as_path(), app_data]);
        let system: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramData", "SystemRoot"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
        // The folder itself or anything above it.
        if shared.chain(system.iter().map(PathBuf::as_path)).any(|p| !p.as_os_str().is_empty() && inside(p, folder).is_some()) {
            return Err("Esta pasta tem mais do que os saves deste jogo. Escolha só a pasta dos saves.");
        }
        if inside(folder, app_data).is_some() || std::env::var_os("SystemRoot").is_some_and(|w| inside(folder, Path::new(&w)).is_some()) {
            return Err("Esta pasta é do Windows ou do próprio launcher.");
        }
        if let Some(ud) = &self.steam_userdata {
            // Refuse Steam\userdata, its ancestors (e.g. Steam root), and per-account folders
            // (<userdata>\<account>) because they contain saves of many games; keep game-specific
            // paths like <userdata>\<account>\<appid>\remote.
            if inside(ud, folder).is_some() {
                return Err("Esta pasta tem mais do que os saves deste jogo. Escolha só a pasta dos saves.");
            }
            if let Some(rel) = inside(folder, ud) {
                let depth = rel.split('\\').filter(|c| !c.is_empty()).count();
                if depth < 2 {
                    return Err("Esta pasta tem os saves de vários jogos da Steam. Escolha só a pasta deste jogo.");
                }
            }
        }
        Ok(())
    }
}

fn key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_string()
}

/// The path of `folder` below `base` ("" when they are the same), ignoring case like Windows.
fn inside(folder: &Path, base: &Path) -> Option<String> {
    let (folder, base) = (key(folder), key(base));
    let (f, b): (Vec<&str>, Vec<&str>) = (folder.split('\\').collect(), base.split('\\').collect());
    (f.len() >= b.len() && f.iter().zip(&b).all(|(x, y)| x.to_lowercase() == y.to_lowercase())).then(|| f[b.len()..].join("\\"))
}

/// Whether one of two folders contains the other.
pub fn overlap(a: &Path, b: &Path) -> bool {
    inside(a, b).is_some() || inside(b, a).is_some()
}

/// What is known of the game, to look for its saves.
#[derive(Debug, Clone, Default)]
pub struct GameHints {
    pub title: String,
    pub developer: Option<String>,
    pub install: Option<PathBuf>,
    pub exe_stem: Option<String>,
    pub steam_app: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub path: String,
    pub stats: backup::Stats,
}

fn plain(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn folders_in(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .take(600)
        .map(|e| e.path())
        .collect()
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn find_child_dir_ci(parent: &Path, wanted: &str) -> Option<PathBuf> {
    let direct = parent.join(wanted);
    if direct.is_dir() {
        return Some(direct);
    }
    folders_in(parent)
        .into_iter()
        .find(|p| name(p).eq_ignore_ascii_case(wanted))
}

fn has_non_cache_files_outside(root: &Path, excluded_subdirs: &[PathBuf]) -> bool {
    let mut it = WalkDir::new(root).follow_links(false).into_iter();
    while let Some(next) = it.next() {
        let Ok(entry) = next else { continue };
        if entry.depth() == 0 {
            continue;
        }
        let is_dir = entry.file_type().is_dir();
        if is_dir {
            // Skip only the excluded subfolder itself and its descendants, never its ancestors
            // (so sibling saves like `Saved/profile.sav` beside `Saved/SaveGames` are still found).
            if excluded_subdirs.iter().any(|sub| inside(entry.path(), sub).is_some())
                || backup::is_default_cache_dir(&entry.file_name().to_string_lossy())
            {
                it.skip_current_dir();
            }
            continue;
        }
        if entry.file_type().is_file() && !backup::is_default_cache_file(&entry.file_name().to_string_lossy()) {
            return true;
        }
    }
    false
}

/// Prioritizes known real-progress subfolders inside a candidate folder unless the parent folder
/// itself contains real non-cache files outside those subfolders (so saves at the parent level
/// are never hidden by `overlap`).
fn expand_candidate(dir: PathBuf) -> Vec<PathBuf> {
    let mut sub_dirs = Vec::new();
    if let Some(save_games) = find_child_dir_ci(&dir, "Saved").and_then(|s| find_child_dir_ci(&s, "SaveGames")) {
        sub_dirs.push(save_games);
    }
    for sub in ["SaveGames", "Saves", "Save", "SaveData", "UserData", "Profiles", "remote"] {
        if let Some(child) = find_child_dir_ci(&dir, sub).filter(|c| !sub_dirs.iter().any(|existing| overlap(existing, c))) {
            sub_dirs.push(child);
        }
    }
    if !sub_dirs.is_empty() && has_non_cache_files_outside(&dir, &sub_dirs) {
        return vec![dir];
    }
    sub_dirs.push(dir);
    sub_dirs
}

/// Folders that look like the saves of the game, the surest first.
pub fn suggest(places: &Places, game: &GameHints, app_data: &Path) -> Vec<Suggestion> {
    let mut found: Vec<PathBuf> = vec![];
    let mut names: HashSet<String> = HashSet::from([plain(&game.title)]);
    if let Some(exe) = &game.exe_stem {
        let exe = exe.to_lowercase();
        names.insert(plain(exe.split("-win64").next().unwrap_or(&exe).split("-win32").next().unwrap_or(&exe)));
    }
    if let Some(install) = &game.install {
        names.insert(plain(&name(install)));
        for entry in WalkDir::new(install).max_depth(3).into_iter().flatten().take(20_000) {
            let file = entry.file_name().to_string_lossy().to_lowercase();
            if entry.file_type().is_file() && file == "app.info" {
                // Unity: company and product, one per line.
                let text = fs::read_to_string(entry.path()).unwrap_or_default();
                let mut lines = text.lines().map(str::trim);
                if let (Some(company), Some(product)) = (lines.next(), lines.next()) {
                    if let Some(rest) = crate::downloads::files::safe_relative([company, product]) {
                        found.extend(expand_candidate(places.local_low.join(rest)));
                    }
                }
            } else if entry.file_type().is_dir() && file == "binaries" {
                // Unreal: "<project>\Binaries", with the saves in "%LOCALAPPDATA%\<project>\Saved".
                if let Some(project) = entry.path().parent() {
                    names.insert(plain(&name(project)));
                }
            } else if entry.file_type().is_dir() && matches!(plain(&file).as_str(), "save" | "saves" | "saved" | "savegame" | "savegames" | "savedata" | "savedgames") {
                found.extend(expand_candidate(entry.into_path()));
            }
        }
    }
    names.retain(|n| n.chars().count() >= 3 && !matches!(n.as_str(), "game" | "launcher" | "start" | "engine" | "bin" | "win64" | "microsoft" | "temp" | "packages" | "programs"));
    let studio = game.developer.as_deref().map(plain).filter(|d| d.chars().count() >= 3);
    for base in [&places.saved_games, &places.documents.join("My Games"), &places.documents, &places.local_low, &places.roaming, &places.local] {
        for dir in folders_in(base) {
            let this = plain(&name(&dir));
            if names.contains(&this) {
                found.extend(expand_candidate(dir));
            } else if this != "microsoft" && this != "packages" && this != "temp" {
                // "<studio>\<game>".
                let children = folders_in(&dir);
                let known_studio = studio.as_ref() == Some(&this);
                for child in children.into_iter().filter(|c| names.contains(&plain(&name(c))) && (known_studio || base != &places.documents)) {
                    found.extend(expand_candidate(child));
                }
            }
        }
    }
    if let (Some(userdata), Some(app)) = (&places.steam_userdata, &game.steam_app) {
        found.extend(folders_in(userdata).into_iter().map(|u| u.join(app).join("remote")));
    }
    let mut out: Vec<Suggestion> = vec![];
    for dir in found {
        if out.iter().any(|s| overlap(Path::new(&s.path), &dir)) || places.check(&dir, game.install.as_deref(), app_data).is_err() {
            continue;
        }
        if let Some(stats) = backup::stats_with_exclusions(std::slice::from_ref(&dir), &[]).ok().filter(|s| s.files > 0) {
            out.push(Suggestion { path: dir.to_string_lossy().into_owned(), stats });
        }
        if out.len() == 24 {
            break;
        }
    }
    out.sort_by_key(|s| s.stats.likely_progress_files == 0);
    out.truncate(6);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn places(root: &Path) -> Places {
        let home = root.join("home");
        Places {
            roaming: home.join("Roaming"),
            local: home.join("Local"),
            local_low: home.join("LocalLow"),
            documents: home.join("Documents"),
            saved_games: home.join("Saved Games"),
            steam_userdata: Some(root.join("steam").join("userdata")),
            home,
        }
    }

    #[test]
    fn finds_the_saves_of_common_engines_and_ignores_the_rest() {
        let root = std::env::temp_dir().join(format!("friendo-saves-{}", uuid::Uuid::new_v4()));
        let p = places(&root);
        let install = root.join("Jogos").join("Nave Livre");
        write(install.join("Nave_Data/app.info"), "Estudio Bom\nNave\n");
        write(p.local_low.join("Estudio Bom/Nave/save1.dat"), "x");
        write(p.documents.join("My Games/Nave Livre/slot.sav"), "x");
        write(p.documents.join("Nave Livre fotos/x.png"), "x");
        write(p.steam_userdata.clone().unwrap().join("99/7/remote/s.bin"), "x");
        write(p.steam_userdata.clone().unwrap().join("99/8/remote/s.bin"), "x");
        let hints = GameHints { title: "Nave Livre".into(), install: Some(install.clone()), steam_app: Some("7".into()), ..Default::default() };
        let found: Vec<String> = suggest(&p, &hints, &root.join("app")).into_iter().map(|s| s.path.replace('\\', "/")).collect();
        let ends = ["LocalLow/Estudio Bom/Nave", "My Games/Nave Livre", "99/7/remote"];
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found.iter().zip(ends).all(|(f, e)| f.ends_with(e)), "{found:?}");

        let hints = GameHints { title: "Outro".into(), exe_stem: Some("Barco-Win64-Shipping".into()), ..Default::default() };
        write(p.local.join("Barco/Saved/SaveGames/a.sav"), "x");
        write(p.local.join("Barco/Saved/Logs/a.log"), "x");
        let found = suggest(&p, &hints, &root.join("app"));
        assert_eq!(found.len(), 1);
        assert!(found[0].path.ends_with("SaveGames"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_folders_shared_with_other_programs() {
        let root = std::env::temp_dir().join("friendo-check");
        let p = places(&root);
        let install = root.join("Jogos").join("Nave");
        let app = p.roaming.join("friendo");
        let ok = |f: &Path| p.check(f, Some(&install), &app).is_ok();
        assert!(ok(&p.roaming.join("Nave")));
        assert!(ok(&install.join("saves")));
        let ud = p.steam_userdata.as_ref().unwrap();
        assert!(ok(&ud.join("99").join("7").join("remote")));
        assert!(ok(&ud.join("99").join("7")));
        for bad in [
            &p.home,
            &p.roaming,
            &p.documents,
            &p.documents.join("My Games"),
            &install,
            &app,
            &app.join("x"),
            &root,
            ud,
            &ud.parent().unwrap().to_path_buf(),
            &ud.join("99"),
            &PathBuf::from("Nave"),
            &p.roaming.join("..").join("x"),
        ] {
            assert!(!ok(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_folder_is_recognised_on_another_pc() {
        let a = places(&std::env::temp_dir().join("pc-a"));
        let b = places(&std::env::temp_dir().join("pc-b"));
        let portable = a.portable(&a.local_low.join("Estudio").join("Nave"), None);
        assert_eq!(portable, r"%LOCALLOW%\Estudio\Nave");
        assert_eq!(b.on_this_pc(&portable, None), Some(b.local_low.join("Estudio").join("Nave")));
        for bad in [r"%LOCALLOW%\..\x", r"%GAME%\saves", r"C:\Windows", "nada"] {
            assert_eq!(b.on_this_pc(bad, None), None, "{bad}");
        }
        assert!(overlap(Path::new("/a/B"), Path::new("/a/b/c")));
        assert!(!overlap(Path::new("/a/b"), Path::new("/a/bc")));
    }

    #[test]
    fn skips_pushfps_cache_only_folder_and_prefers_real_savegames() {
        let root = std::env::temp_dir().join(format!("friendo-saves-cache-{}", uuid::Uuid::new_v4()));
        let p = places(&root);

        // PushFPS-style folder containing only QML cache must never be suggested.
        write(p.local.join("PushFPS/PushFPS/cache/qmlcache-abc/foo.qmlc"), "bytecode");
        let push_hints = GameHints { title: "PushFPS".into(), ..Default::default() };
        assert!(suggest(&p, &push_hints, &root.join("app")).is_empty());

        // Folder with real SaveGames + Logs must suggest only SaveGames with the real save,
        // and rank it ahead of a generic folder containing only an image.
        write(p.documents.join("Arena/capa.png"), "png");
        write(p.local.join("Arena/SaveGames/slot1.sav"), "progresso");
        write(p.local.join("Arena/Logs/game.log"), "log");
        let arena_hints = GameHints { title: "Arena".into(), ..Default::default() };
        let found = suggest(&p, &arena_hints, &root.join("app"));
        assert!(!found.is_empty());
        assert!(found[0].path.replace('\\', "/").ends_with("Local/Arena/SaveGames"), "{found:?}");
        assert_eq!(found[0].stats.files, 1);
        assert_eq!(found[0].stats.likely_progress_files, 1);
        assert_eq!(found[0].stats.ignored_cache_files, 0);

        // Folder without a dedicated SaveGames subdir still excludes Logs when suggesting.
        write(p.local.join("Simples/slot1.sav"), "progresso");
        write(p.local.join("Simples/Logs/game.log"), "log");
        let simples_hints = GameHints { title: "Simples".into(), ..Default::default() };
        let simples = suggest(&p, &simples_hints, &root.join("app"));
        assert_eq!(simples.len(), 1);
        assert_eq!(simples[0].stats.files, 1);
        assert_eq!(simples[0].stats.ignored_cache_files, 1);
        assert_eq!(simples[0].stats.likely_progress_files, 1);

        fs::remove_dir_all(root).unwrap();
    }
}
