use crate::db::Database;
use crate::models::{GameProviderId, GameRecord};
use crate::providers::win_util;
use anyhow::{anyhow, Result};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Scans secondary PC stores (Ubisoft Connect, EA App, GOG Galaxy, Riot Games,
/// Battle.net, itch.io) and common companion Windows Apps.
pub fn scan_extra_stores() -> Result<(Vec<GameRecord>, Vec<String>)> {
    let mut games = Vec::new();
    let mut warnings = Vec::new();

    games.extend(scan_ubisoft_games());
    games.extend(scan_ea_games());
    games.extend(scan_gog_games(&mut warnings));
    games.extend(scan_riot_games());
    games.extend(scan_battlenet_games());
    games.extend(scan_itch_games(&mut warnings));
    games.extend(scan_windows_companion_apps());

    Ok((games, warnings))
}

/// Ubisoft Connect: `HKLM\SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs\*`
pub fn scan_ubisoft_games() -> Vec<GameRecord> {
    let mut out = Vec::new();
    let base = r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs";
    for id in win_util::reg_enum_subkeys_hklm(base) {
        let key = format!(r"{base}\{id}");
        let Some(install_dir) = win_util::reg_read_string_hklm(&key, "InstallDir") else {
            continue;
        };
        let cleaned_dir = install_dir.trim().trim_end_matches('/').trim_end_matches('\\');
        let dir_path = PathBuf::from(cleaned_dir.replace('/', "\\"));
        if !dir_path.is_dir() {
            continue;
        }
        let title = ubisoft_known_title(&id).map(String::from).unwrap_or_else(|| {
            dir_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&id)
                .to_string()
        });
        let exe = find_primary_exe_in_dir(&dir_path);

        let mut rec = win_util::base_game_record(
            format!("ubisoft:{id}"),
            GameProviderId::Ubisoft,
            id.clone(),
            "pc_ubisoft",
            "Ubisoft Connect",
            title,
        );
        rec.install_dir = Some(dir_path.to_string_lossy().into_owned());
        rec.executable_path = exe.map(|p| p.to_string_lossy().into_owned());
        rec.launch_uri = Some(format!("uplay://launch/{id}/0"));
        rec.developer = Some("Ubisoft".into());
        out.push(rec);
    }
    out
}

fn ubisoft_known_title(id: &str) -> Option<&'static str> {
    match id {
        "4932" => Some("Tom Clancy's The Division 2"),
        "16732" => Some("The Crew Motorfest"),
        "17903" => Some("Star Wars Outlaws"),
        "635" => Some("Tom Clancy's Rainbow Six Siege"),
        "5059" => Some("Assassin's Creed Odyssey"),
        "13504" => Some("Assassin's Creed Valhalla"),
        "5266" => Some("Far Cry 6"),
        "15382" => Some("Prince of Persia: The Lost Crown"),
        _ => None,
    }
}

/// EA App: `HKLM\SOFTWARE\WOW6432Node\EA Games\*` & `HKLM\SOFTWARE\EA Games\*`
pub fn scan_ea_games() -> Vec<GameRecord> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for base in [r"SOFTWARE\WOW6432Node\EA Games", r"SOFTWARE\EA Games"] {
        for sub in win_util::reg_enum_subkeys_hklm(base) {
            let key = format!(r"{base}\{sub}");
            let Some(install_dir) = win_util::reg_read_string_hklm(&key, "Install Dir")
                .or_else(|| win_util::reg_read_string_hklm(&key, "InstallDir"))
            else {
                continue;
            };
            let dir_path = PathBuf::from(install_dir.trim());
            if !dir_path.is_dir() {
                continue;
            }
            let title = win_util::reg_read_string_hklm(&key, "DisplayName")
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| sub.clone());
            if !seen.insert(title.to_lowercase()) {
                continue;
            }
            let exe = find_primary_exe_in_dir(&dir_path);

            let mut rec = win_util::base_game_record(
                format!("ea:{}", slug_id(&sub)),
                GameProviderId::Ea,
                sub.clone(),
                "pc_ea",
                "EA App",
                title,
            );
            rec.install_dir = Some(dir_path.to_string_lossy().into_owned());
            rec.executable_path = exe.map(|p| p.to_string_lossy().into_owned());
            rec.developer = Some("Electronic Arts".into());
            out.push(rec);
        }
    }
    out
}

/// GOG Galaxy: Registry `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\*` + `galaxy-2.0.db`
pub fn scan_gog_games(warnings: &mut Vec<String>) -> Vec<GameRecord> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    let base = r"SOFTWARE\WOW6432Node\GOG.com\Games";
    for gid in win_util::reg_enum_subkeys_hklm(base) {
        let key = format!(r"{base}\{gid}");
        let title = win_util::reg_read_string_hklm(&key, "gameName")
            .or_else(|| win_util::reg_read_string_hklm(&key, "GAMENAME"))
            .unwrap_or_default();
        let exe = win_util::reg_read_string_hklm(&key, "exe")
            .or_else(|| win_util::reg_read_string_hklm(&key, "EXE"));
        let path = win_util::reg_read_string_hklm(&key, "path")
            .or_else(|| win_util::reg_read_string_hklm(&key, "workingDir"));

        if title.trim().is_empty() {
            continue;
        }
        if let Some(ref p) = path {
            if !Path::new(p).exists() {
                continue;
            }
        }
        if !seen.insert(gid.clone()) {
            continue;
        }

        let mut rec = win_util::base_game_record(
            format!("gog:{gid}"),
            GameProviderId::Gog,
            gid.clone(),
            "pc_gog",
            "GOG Galaxy",
            title,
        );
        rec.install_dir = path;
        rec.executable_path = exe;
        rec.launch_uri = Some(format!("goggalaxy://openGameView/{gid}"));
        out.push(rec);
    }

    // Optional GOG Galaxy 2.0 SQLite DB read-only fallback
    let db_path = Path::new(r"C:\ProgramData\GOG.com\Galaxy\storage\galaxy-2.0.db");
    if db_path.is_file() {
        match Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY) {
            Ok(conn) => {
                if let Ok(mut stmt) = conn.prepare(
                    "SELECT productId, installationPath FROM InstalledBaseProducts",
                ) {
                    if let Ok(rows) = stmt.query_map([], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                    }) {
                        for (pid, install_path) in rows.flatten() {
                            let gid = pid.to_string();
                            if seen.contains(&gid) || !Path::new(&install_path).is_dir() {
                                continue;
                            }
                            seen.insert(gid.clone());
                            let dir = PathBuf::from(&install_path);
                            let title = dir
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(&gid)
                                .to_string();
                            let exe = find_primary_exe_in_dir(&dir);
                            let mut rec = win_util::base_game_record(
                                format!("gog:{gid}"),
                                GameProviderId::Gog,
                                gid.clone(),
                                "pc_gog",
                                "GOG Galaxy",
                                title,
                            );
                            rec.install_dir = Some(install_path);
                            rec.executable_path = exe.map(|p| p.to_string_lossy().into_owned());
                            rec.launch_uri = Some(format!("goggalaxy://openGameView/{gid}"));
                            out.push(rec);
                        }
                    }
                }
            }
            Err(e) => warnings.push(format!("GOG galaxy-2.0.db indisponível: {e}")),
        }
    }

    out
}

/// Riot Games: `C:\ProgramData\Riot Games\RiotClientInstalls.json` + `Metadata\`
pub fn scan_riot_games() -> Vec<GameRecord> {
    let mut out = Vec::new();
    let installs_path = Path::new(r"C:\ProgramData\Riot Games\RiotClientInstalls.json");
    let Ok(raw) = fs::read_to_string(installs_path) else {
        return out;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return out;
    };
    let client_exe = json
        .get("rc_default")
        .or_else(|| json.get("rc_live"))
        .or_else(|| json.get("rc_beta"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let Some(client_exe) = client_exe else {
        return out;
    };
    if !Path::new(&client_exe).is_file() {
        return out;
    }

    let mut seen_products = HashSet::new();

    // 1. Check `associated_client` map keys (install paths of League/VALORANT/etc.)
    if let Some(assoc) = json.get("associated_client").and_then(|v| v.as_object()) {
        for (install_path, _) in assoc {
            let dir = PathBuf::from(install_path.replace('/', "\\"));
            if !dir.is_dir() {
                continue;
            }
            let lower = install_path.to_lowercase();
            let (slug, title) = if lower.contains("valorant") {
                ("valorant", "VALORANT")
            } else if lower.contains("league of legends") {
                ("league_of_legends", "League of Legends")
            } else if lower.contains("bacon") || lower.contains("runeterra") {
                ("bacon", "Legends of Runeterra")
            } else if lower.contains("2xko") || lower.contains("lion") {
                ("lion", "2XKO")
            } else {
                continue;
            };
            if !seen_products.insert(slug.to_string()) {
                continue;
            }
            let mut rec = win_util::base_game_record(
                format!("riot:{slug}"),
                GameProviderId::Riot,
                slug.to_string(),
                "pc_riot",
                "Riot Games",
                title.to_string(),
            );
            rec.install_dir = Some(dir.to_string_lossy().into_owned());
            rec.executable_path = Some(client_exe.clone());
            rec.launch_args = Some(format!("--launch-product={slug} --launch-patchline=live"));
            rec.developer = Some("Riot Games".into());
            out.push(rec);
        }
    }

    // 2. Check `C:\ProgramData\Riot Games\Metadata\*`
    let meta_dir = Path::new(r"C:\ProgramData\Riot Games\Metadata");
    if let Ok(entries) = fs::read_dir(meta_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let (slug, title) = if name.starts_with("valorant") {
                ("valorant", "VALORANT")
            } else if name.starts_with("league_of_legends") {
                ("league_of_legends", "League of Legends")
            } else if name.starts_with("bacon") {
                ("bacon", "Legends of Runeterra")
            } else if name.starts_with("lion") {
                ("lion", "2XKO")
            } else {
                continue;
            };
            if !seen_products.insert(slug.to_string()) {
                continue;
            }
            let mut rec = win_util::base_game_record(
                format!("riot:{slug}"),
                GameProviderId::Riot,
                slug.to_string(),
                "pc_riot",
                "Riot Games",
                title.to_string(),
            );
            rec.executable_path = Some(client_exe.clone());
            rec.launch_args = Some(format!("--launch-product={slug} --launch-patchline=live"));
            rec.developer = Some("Riot Games".into());
            out.push(rec);
        }
    }

    out
}

/// Battle.net: scans Uninstall registry for Blizzard titles + `product.db` hints.
pub fn scan_battlenet_games() -> Vec<GameRecord> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    let bnet_exe = [
        r"C:\Program Files (x86)\Battle.net\Battle.net.exe",
        r"C:\Program Files\Battle.net\Battle.net.exe",
    ]
    .iter()
    .find(|p| Path::new(p).is_file())
    .map(|s| s.to_string());

    let uninstall_roots = [
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ];
    for base in uninstall_roots {
        for sub in win_util::reg_enum_subkeys_hklm(base) {
            let key = format!(r"{base}\{sub}");
            let pub_name = win_util::reg_read_string_hklm(&key, "Publisher").unwrap_or_default();
            if !pub_name.to_lowercase().contains("blizzard") {
                continue;
            }
            let title = win_util::reg_read_string_hklm(&key, "DisplayName").unwrap_or_default();
            let tl = title.to_lowercase();
            if tl.is_empty() || tl.contains("battle.net") {
                continue;
            }
            let install_loc = win_util::reg_read_string_hklm(&key, "InstallLocation");
            if let Some(ref loc) = install_loc {
                if !Path::new(loc).is_dir() {
                    continue;
                }
            }
            if !seen.insert(tl.clone()) {
                continue;
            }

            let product_code = battlenet_product_code(&title);
            let mut rec = win_util::base_game_record(
                format!("battlenet:{}", slug_id(&sub)),
                GameProviderId::Battlenet,
                product_code
                    .map(String::from)
                    .unwrap_or_else(|| slug_id(&sub)),
                "pc_battlenet",
                "Battle.net",
                title,
            );
            rec.install_dir = install_loc.clone();
            if let (Some(bnet), Some(code)) = (&bnet_exe, product_code) {
                rec.executable_path = Some(bnet.clone());
                rec.launch_args = Some(format!(r#"--exec="launch {code}""#));
            } else if let Some(ref loc) = install_loc {
                rec.executable_path =
                    find_primary_exe_in_dir(Path::new(loc)).map(|p| p.to_string_lossy().into_owned());
            }
            rec.developer = Some("Blizzard Entertainment".into());
            out.push(rec);
        }
    }

    out
}

fn battlenet_product_code(title: &str) -> Option<&'static str> {
    let l = title.to_lowercase();
    if l.contains("overwatch") {
        Some("Pro")
    } else if l.contains("diablo iv") {
        Some("Fen")
    } else if l.contains("diablo ii") {
        Some("OSI")
    } else if l.contains("diablo iii") {
        Some("D3")
    } else if l.contains("world of warcraft") {
        Some("WoW")
    } else if l.contains("hearthstone") {
        Some("WTCG")
    } else if l.contains("starcraft ii") {
        Some("S2")
    } else if l.contains("heroes of the storm") {
        Some("Hero")
    } else if l.contains("warcraft iii") {
        Some("W3")
    } else {
        None
    }
}

/// itch.io: reads `%APPDATA%\itch\db\butler.db` (`caves` joined with `games`).
pub fn scan_itch_games(warnings: &mut Vec<String>) -> Vec<GameRecord> {
    let mut out = Vec::new();
    let db_path = PathBuf::from(win_util::expand_env_vars(r"%APPDATA%\itch\db\butler.db"));
    if !db_path.is_file() {
        return out;
    }
    match Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY) {
        Ok(conn) => {
            if let Ok(mut stmt) = conn.prepare(
                "SELECT c.id, c.install_folder_name, g.id, g.title, g.cover_url
                 FROM caves c
                 JOIN games g ON c.game_id = g.id",
            ) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1).unwrap_or_default(),
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<String>>(4)?,
                    ))
                }) {
                    for (cave_id, folder, gid, title, cover_url) in rows.flatten() {
                        let mut rec = win_util::base_game_record(
                            format!("itch:{gid}"),
                            GameProviderId::Itch,
                            gid.to_string(),
                            "pc_itch",
                            "itch.io",
                            title,
                        );
                        rec.box_art_path = cover_url;
                        rec.launch_uri = Some(format!("itch://caves/{cave_id}"));
                        if !folder.is_empty() && Path::new(&folder).is_dir() {
                            rec.install_dir = Some(folder.clone());
                            rec.executable_path = find_primary_exe_in_dir(Path::new(&folder))
                                .map(|p| p.to_string_lossy().into_owned());
                        }
                        out.push(rec);
                    }
                }
            }
        }
        Err(e) => warnings.push(format!("itch.io butler.db indisponível: {e}")),
    }
    out
}

/// Discovers useful companion desktop apps (Discord, Spotify, Browsers, OBS, Friendo Voice)
/// for the Apps column (`provider: WindowsApp`).
pub fn scan_windows_companion_apps() -> Vec<GameRecord> {
    let candidates: &[(&str, &str, &[&str], &str)] = &[
        (
            "discord",
            "Discord",
            &[r"%LOCALAPPDATA%\Discord\Update.exe"],
            "--processStart Discord.exe",
        ),
        (
            "spotify",
            "Spotify",
            &[r"%APPDATA%\Spotify\Spotify.exe"],
            "",
        ),
        (
            "chrome",
            "Google Chrome",
            &[
                r"C:\Program Files\Google\Chrome\Application\chrome.exe",
                r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
            ],
            "",
        ),
        (
            "firefox",
            "Mozilla Firefox",
            &[r"C:\Program Files\Mozilla Firefox\firefox.exe"],
            "",
        ),
        (
            "edge",
            "Microsoft Edge",
            &[r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"],
            "",
        ),
        (
            "obs",
            "OBS Studio",
            &[r"C:\Program Files\obs-studio\bin\64bit\obs64.exe"],
            "",
        ),
    ];

    let mut out = Vec::new();
    for (slug, name, paths, args) in candidates {
        for raw in *paths {
            let expanded = win_util::expand_env_vars(raw);
            let p = Path::new(&expanded);
            if p.is_file() {
                let mut rec = win_util::base_game_record(
                    format!("app:{slug}"),
                    GameProviderId::WindowsApp,
                    (*slug).to_string(),
                    "windows_app",
                    "Windows Apps",
                    (*name).to_string(),
                );
                rec.executable_path = Some(expanded.clone());
                rec.install_dir = p.parent().map(|d| d.to_string_lossy().into_owned());
                if !args.is_empty() {
                    rec.launch_args = Some((*args).to_string());
                }
                out.push(rec);
                break;
            }
        }
    }
    out
}

/// Builds a manual `.exe` / `.lnk` / `.url` `GameRecord`.
pub fn build_manual_game_record(
    title: String,
    raw_path: String,
    launch_args: Option<String>,
    platform_id: Option<String>,
) -> Result<GameRecord> {
    let trimmed = raw_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err(anyhow!(crate::i18n::msg("err.provider.empty_exe")));
    }

    let path = Path::new(trimmed);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    let mut resolved_exe = Some(trimmed.to_string());
    let mut resolved_args = launch_args;
    let mut resolved_uri = None;

    if ext == "lnk" {
        if let Some((target, lnk_args)) = win_util::parse_lnk_file(path) {
            let expanded = win_util::expand_env_vars(target.trim());
            let target_path = Path::new(&expanded);
            let resolved_target = if target_path.is_absolute() {
                target_path.to_path_buf()
            } else if let Some(parent) = path.parent() {
                parent.join(target_path)
            } else {
                target_path.to_path_buf()
            };
            resolved_exe = Some(resolved_target.to_string_lossy().into_owned());
            if resolved_args.is_none() {
                resolved_args = lnk_args.and_then(|a| {
                    let t = a.trim();
                    (!t.is_empty()).then(|| t.to_string())
                });
            }
        }
    } else if ext == "url" {
        if let Ok(content) = fs::read_to_string(path) {
            for line in content.lines() {
                if let Some(url) = line.strip_prefix("URL=").or_else(|| line.strip_prefix("url=")) {
                    resolved_uri = Some(url.trim().to_string());
                    resolved_exe = None;
                    break;
                }
            }
        }
    }

    let mut hasher = Sha256::new();
    hasher.update(trimmed.to_lowercase().as_bytes());
    let hash = format!("{:x}", hasher.finalize());
    let gid = hash[..16].to_string();

    let plat_id = platform_id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "pc_manual".into());
    let plat_label = if plat_id == "windows_app" {
        "Windows Apps"
    } else {
        "PC / Manual"
    };

    let clean_title = if title.trim().is_empty() {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Jogo Manual")
            .to_string()
    } else {
        title.trim().to_string()
    };

    let mut rec = win_util::base_game_record(
        format!("manual:{gid}"),
        GameProviderId::Manual,
        gid,
        &plat_id,
        plat_label,
        clean_title,
    );
    rec.install_dir = resolved_exe
        .as_deref()
        .and_then(|p| Path::new(p).parent())
        .map(|d| d.to_string_lossy().into_owned());
    rec.executable_path = resolved_exe;
    rec.launch_args = resolved_args;
    rec.launch_uri = resolved_uri;
    Ok(rec)
}

/// Imports games, playtime, favorites, descriptions and artwork from a Playnite JSON library (`%APPDATA%\Playnite\library`).
pub fn import_playnite_library(db: &Database, custom_dir: Option<String>) -> Result<usize> {
    // Installed Playnite keeps its library in %APPDATA%; older/portable setups
    // used %LOCALAPPDATA%.
    let base_dir = match custom_dir.filter(|s| !s.trim().is_empty()) {
        Some(d) => PathBuf::from(d),
        None => [r"%APPDATA%\Playnite\library", r"%LOCALAPPDATA%\Playnite\library"]
            .iter()
            .map(|p| PathBuf::from(win_util::expand_env_vars(p)))
            .find(|p| p.is_dir())
            .ok_or_else(|| anyhow::anyhow!(crate::i18n::msg("err.provider.playnite_missing")))?,
    };
    if !base_dir.is_dir() {
        anyhow::bail!(
            "{}",
            crate::i18n::msg_params(
                "err.provider.playnite_folder_missing",
                serde_json::json!({ "path": base_dir.display().to_string() })
            )
        );
    }
    // Playnite 9/10 store games in a LiteDB file, which this importer cannot
    // read: say so instead of reporting "0 games".
    if !base_dir.join("games").is_dir() && !base_dir.join("library.json").is_file() && base_dir.join("games.db").is_file() {
        anyhow::bail!("{}", crate::i18n::msg("err.provider.playnite_unsupported_format"));
    }

    let files_dir = base_dir.join("files");
    let games_dir = base_dir.join("games");
    let mut imported = 0usize;

    // 1. JSON game entries (Playnite 8 / exported JSON library)
    if games_dir.is_dir() {
        if let Ok(entries) = fs::read_dir(&games_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                let Ok(raw) = fs::read_to_string(&p) else {
                    continue;
                };
                let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                    continue;
                };
                if let Some(rec) = parse_playnite_game_json(&val, &files_dir) {
                    if db.upsert_game(&rec).is_ok() {
                        imported += 1;
                    }
                }
            }
        }
    }

    // 2. Also match Playnite `files/<guid>/` custom artwork against already-known games if any `metadata.json` exists
    if files_dir.is_dir() && imported == 0 {
        // Check if Playnite exported a `library.json` in base_dir
        let lib_json = base_dir.join("library.json");
        if let Ok(raw) = fs::read_to_string(&lib_json) {
            if let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) {
                for val in arr {
                    if let Some(rec) = parse_playnite_game_json(&val, &files_dir) {
                        if db.upsert_game(&rec).is_ok() {
                            imported += 1;
                        }
                    }
                }
            }
        }
    }

    Ok(imported)
}

fn parse_playnite_game_json(val: &serde_json::Value, files_dir: &Path) -> Option<GameRecord> {
    let name = val.get("Name")?.as_str()?.trim().to_string();
    if name.is_empty() {
        return None;
    }
    let id = val
        .get("Id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| slug_id(&name));

    let install_dir = val
        .get("InstallDirectory")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut rec = win_util::base_game_record(
        format!("playnite:{id}"),
        GameProviderId::Manual,
        format!("playnite_{id}"),
        "pc_manual",
        "Playnite Import",
        name,
    );
    rec.install_dir = install_dir.clone();
    if let Some(ref dir) = install_dir {
        if Path::new(dir).is_dir() {
            rec.executable_path =
                find_primary_exe_in_dir(Path::new(dir)).map(|p| p.to_string_lossy().into_owned());
        }
    }
    rec.play_time_ms = val
        .get("Playtime")
        .and_then(|v| v.as_u64())
        .unwrap_or(0)
        * 1000;
    rec.play_count = val
        .get("PlayCount")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    rec.favorite = val
        .get("Favorite")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    rec.hidden = val.get("Hidden").and_then(|v| v.as_bool()).unwrap_or(false);
    rec.description = val
        .get("Description")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    if let Some(cover) = val.get("CoverImage").and_then(|v| v.as_str()) {
        let p = files_dir.join(cover);
        if p.is_file() {
            rec.box_art_path = Some(p.to_string_lossy().into_owned());
        }
    }
    if let Some(bg) = val.get("BackgroundImage").and_then(|v| v.as_str()) {
        let p = files_dir.join(bg);
        if p.is_file() {
            rec.hero_path = Some(p.to_string_lossy().into_owned());
        }
    }
    if let Some(icon) = val.get("Icon").and_then(|v| v.as_str()) {
        let p = files_dir.join(icon);
        if p.is_file() {
            rec.icon_path = Some(p.to_string_lossy().into_owned());
        }
    }

    Some(rec)
}

/// Launches a secondary-store, manual, or Windows App game cleanly.
pub fn launch_extra_game(game: &GameRecord) -> Result<Option<u32>> {
    // Riot & Battle.net & Windows Apps launch via executable + args when available
    if matches!(
        game.provider,
        GameProviderId::Riot
            | GameProviderId::Battlenet
            | GameProviderId::WindowsApp
            | GameProviderId::Manual
            | GameProviderId::Ea
    ) {
        if let Some(exe) = &game.executable_path {
            let exe_path = Path::new(exe);
            if exe_path.is_file() {
                let mut cmd = Command::new(exe_path);
                if let Some(dir) = &game.install_dir {
                    if Path::new(dir).is_dir() {
                        cmd.current_dir(dir);
                    }
                }
                if let Some(args) = &game.launch_args {
                    for a in win_util::split_command_args(args) {
                        cmd.arg(a);
                    }
                }
                let child = cmd.spawn()?;
                return Ok(Some(child.id()));
            }
        }
    }

    if let Some(uri) = &game.launch_uri {
        if win_util::shell_open_uri(uri).is_ok() {
            return Ok(None);
        }
    }

    if let Some(exe) = &game.executable_path {
        let exe_path = Path::new(exe);
        if exe_path.is_file() {
            let mut cmd = Command::new(exe_path);
            if let Some(dir) = &game.install_dir {
                if Path::new(dir).is_dir() {
                    cmd.current_dir(dir);
                }
            }
            if let Some(args) = &game.launch_args {
                for a in win_util::split_command_args(args) {
                    cmd.arg(a);
                }
            }
            let child = cmd.spawn()?;
            return Ok(Some(child.id()));
        }
    }

    Err(anyhow!(crate::i18n::msg_params(
        "err.provider.launch_failed",
        serde_json::json!({ "title": game.title })
    )))
}

fn find_primary_exe_in_dir(dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(u64, PathBuf)> = None;
    let Ok(entries) = fs::read_dir(dir) else {
        return None;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let is_exe = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("exe"))
            .unwrap_or(false);
        if !is_exe {
            continue;
        }
        let fname = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        if fname.contains("unins")
            || fname.contains("crash")
            || fname.contains("redist")
            || fname.contains("setup")
            || fname.contains("helper")
            || fname.contains("updater")
            || fname.contains("eac_")
            || fname.contains("easyanticheat")
        {
            continue;
        }
        let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if best.as_ref().map(|(b, _)| sz > *b).unwrap_or(true) {
            best = Some((sz, p));
        }
    }
    best.map(|(_, p)| p)
}

fn slug_id(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod playnite_tests {
    use super::import_playnite_library;
    use crate::db::Database;

    #[test]
    fn playnite_import_explains_what_it_cannot_read() {
        let root = std::env::temp_dir().join(format!("friendo_playnite_{}", uuid::Uuid::new_v4()));
        let db = Database::open(&root.join("data")).unwrap();

        // A folder that does not exist is an error, not "0 games".
        let missing = root.join("nao-existe");
        assert!(import_playnite_library(&db, Some(missing.to_string_lossy().into_owned())).is_err());

        // Playnite 9/10: only a LiteDB file.
        let lib = root.join("library");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("games.db"), b"LiteDB").unwrap();
        let err = import_playnite_library(&db, Some(lib.to_string_lossy().into_owned())).unwrap_err();
        assert!(err.to_string().contains("err.provider.playnite_unsupported_format"), "{err}");

        // A JSON library with nothing new imports zero, without an error.
        std::fs::create_dir_all(lib.join("games")).unwrap();
        assert_eq!(import_playnite_library(&db, Some(lib.to_string_lossy().into_owned())).unwrap(), 0);

        drop(db);
        let _ = std::fs::remove_dir_all(&root);
    }
}
