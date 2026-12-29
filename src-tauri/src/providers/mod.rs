pub mod emulators;
pub mod epic;
pub mod loose;
pub mod extra_stores;
pub mod steam;
pub mod steam_install;
pub mod xbox;

use crate::db::Database;
use crate::models::{
    EmulatorProfile, GameProviderId, GameRecord, LibraryRoot, LibraryScanResult, ShellSettings,
};
use anyhow::{anyhow, Result};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// Scans all enabled PC stores, Xbox / Game Pass, Emulators / ROMs, and companion apps,
/// performs smart deduplication, upserts everything to SQLite, and returns a `LibraryScanResult`.
pub async fn scan_all_providers(
    db: &Database,
    settings: &ShellSettings,
) -> Result<LibraryScanResult> {
    let started = Instant::now();
    let mut warnings = Vec::new();
    let mut discovered: Vec<GameRecord> = Vec::new();

    // 1. Detect installed emulators & cache profile list in SQLite KV store
    let detected_emulators = detect_emulators();
    let _ = db.set_kv("detected_emulators", &detected_emulators);

    // 2. Steam
    match steam::scan_steam_games(settings) {
        Ok((g, w)) => {
            discovered.extend(g);
            warnings.extend(w);
        }
        Err(e) => warnings.push(format!("Steam scan falhou: {e}")),
    }

    // 3. Epic Games
    match epic::scan_epic_games() {
        Ok((g, w)) => {
            discovered.extend(g);
            warnings.extend(w);
        }
        Err(e) => warnings.push(format!("Epic scan falhou: {e}")),
    }

    // 4. Xbox / PC Game Pass + keyless HD DisplayCatalog artwork hydration
    let active_locale = crate::i18n::resolve_locale(&settings.language);
    match xbox::scan_xbox_games() {
        Ok((mut g, w)) => {
            for game in &mut g {
                if game.box_art_path.is_none() || game.hero_path.is_none() {
                    if let Some(ref store_id) = game.store_id {
                        if let Ok(Some(meta)) = xbox::fetch_display_catalog_metadata(store_id, active_locale).await {
                            if game.box_art_path.is_none() {
                                game.box_art_path = meta.poster_url.clone().or(meta.hero_url.clone());
                            }
                            if game.screenshots.is_empty() && !meta.screenshots.is_empty() {
                                game.screenshots = meta.screenshots.clone();
                            }
                            if game.hero_path.is_none() {
                                game.hero_path = meta.hero_url.clone();
                            }
                            if game.logo_path.is_none() {
                                game.logo_path = meta.logo_url.clone();
                            }
                            if game.description.is_none() {
                                game.description = meta.description.clone();
                            }
                            if game.developer.is_none() {
                                game.developer = meta.developer.clone();
                            }
                            if game.release_year.is_none() {
                                game.release_year = meta.release_year.clone();
                            }
                            if game.genres.is_empty() && !meta.genres.is_empty() {
                                game.genres = meta.genres.clone();
                            }
                        }
                    }
                }
            }
            discovered.extend(g);
            warnings.extend(w);
        }
        Err(e) => warnings.push(format!("Xbox scan falhou: {e}")),
    }

    // 5. Emulators & ROMs
    let user_roots = db
        .get_kv::<Vec<LibraryRoot>>("library_roots")
        .ok()
        .flatten()
        .unwrap_or_default();
    let (emu_scan_ok, incomplete_rom_roots) =
        match emulators::scan_emulator_roms_detailed(&user_roots, &detected_emulators) {
            Ok((g, w, incomplete)) => {
                discovered.extend(g);
                warnings.extend(w);
                (true, incomplete)
            }
            Err(e) => {
                warnings.push(format!("Emulator ROM scan falhou: {e}"));
                (false, Vec::new())
            }
        };

    // 6. Extra Stores (Ubisoft, EA, GOG, Riot, Battle.net, itch.io, Windows Apps)
    match extra_stores::scan_extra_stores() {
        Ok((g, w)) => {
            discovered.extend(g);
            warnings.extend(w);
        }
        Err(e) => warnings.push(format!("Extra stores scan falhou: {e}")),
    }

    let loose_folders = game_folders(db);
    if !loose_folders.is_empty() {
        let prev = std::mem::take(&mut discovered);
        match tokio::task::spawn_blocking(move || {
            let mut all = prev;
            for folder in loose_folders {
                let found = loose::scan(&folder, &all);
                all.extend(found);
            }
            all
        })
        .await
        {
            Ok(all) => discovered = all,
            Err(e) => warnings.push(format!("Varredura de pastas de jogos falhou: {e}")),
        }
    }

    // Smart cross-provider deduplication: suppress Steam non-Steam shortcuts whose title matches
    // an already-discovered native Xbox or Emulator title.
    let native_titles: HashSet<String> = discovered
        .iter()
        .filter(|g| matches!(g.provider, GameProviderId::Xbox | GameProviderId::Emulator | GameProviderId::Epic | GameProviderId::Manual))
        .map(|g| GameRecord::normalize_sort_key(&g.title))
        .collect();

    discovered.retain(|g| {
        if g.provider == GameProviderId::Steam && g.provider_game_id.starts_with("shortcut_") {
            !native_titles.contains(&GameRecord::normalize_sort_key(&g.title))
        } else {
            true
        }
    });

    // Reconcile moved emulator ROMs in-place before upsert so history, favorites and art
    // follow a moved/converted ROM instead of creating duplicate entries, while keeping
    // offline/disconnected roots and partially scanned roots strictly untouched.
    let protected_rom_roots = if emu_scan_ok {
        collect_protected_rom_roots(&user_roots, &incomplete_rom_roots)
    } else {
        Vec::new()
    };
    let existing_emu = if emu_scan_ok {
        db.list_games()
            .unwrap_or_default()
            .into_iter()
            .filter(|g| g.provider == GameProviderId::Emulator)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let migrated_old_ids = if emu_scan_ok {
        rebind_moved_emulator_roms(&existing_emu, &protected_rom_roots, &mut discovered)
    } else {
        HashSet::new()
    };

    // Upsert all discovered records into SQLite
    let mut by_provider: HashMap<String, usize> = HashMap::new();
    let (upsert_tx_ok, failed): (bool, HashMap<usize, anyhow::Error>) = match db.upsert_games(&discovered) {
        Ok(list) => (true, list.into_iter().collect()),
        Err(e) => {
            // The transaction itself failed: nothing was saved.
            warnings.push(format!("Falha ao salvar a biblioteca: {e}"));
            (
                false,
                (0..discovered.len())
                    .map(|i| (i, anyhow::anyhow!("transação falhou")))
                    .collect(),
            )
        }
    };
    for (i, game) in discovered.iter().enumerate() {
        if let Some(e) = failed.get(&i) {
            warnings.push(format!("Falha ao salvar {}: {e}", game.title));
            continue;
        }
        *by_provider
            .entry(game.provider.as_str().to_string())
            .or_insert(0) += 1;
    }

    if emu_scan_ok && upsert_tx_ok {
        prune_orphan_emulator_roms(
            db,
            &protected_rom_roots,
            &existing_emu,
            &discovered,
            &failed,
            &migrated_old_ids,
            &mut warnings,
        );
    }

    let total_games = db.list_games().map(|v| v.len()).unwrap_or(discovered.len());

    Ok(LibraryScanResult {
        total_games,
        by_provider,
        elapsed_ms: started.elapsed().as_millis() as u64,
        warnings,
    })
}

fn emulator_match_key(game: &GameRecord) -> (String, String) {
    (
        game.platform_id.to_ascii_lowercase(),
        GameRecord::normalize_sort_key(&game.title),
    )
}

fn path_is_inside_dir(child: &std::path::Path, parent: &std::path::Path) -> bool {
    let norm = |p: &std::path::Path| -> Vec<String> {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .split('\\')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase())
            .collect()
    };
    let c = norm(child);
    let p = norm(parent);
    !p.is_empty() && c.len() >= p.len() && c[..p.len()] == p[..]
}

fn windows_drive_root(path: &std::path::Path) -> Option<String> {
    let s = path.to_string_lossy();
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Some(format!("{}:\\", (bytes[0] as char).to_ascii_uppercase()))
    } else {
        None
    }
}

/// Collects ROM root folders whose existing DB records must not be rebound, merged, or pruned:
/// configured user ROM roots currently offline/missing AND roots that hit I/O errors during WalkDir.
fn collect_protected_rom_roots(
    user_roots: &[LibraryRoot],
    incomplete_rom_roots: &[std::path::PathBuf],
) -> Vec<std::path::PathBuf> {
    let mut out: Vec<std::path::PathBuf> = user_roots
        .iter()
        .filter(|r| r.kind.is_empty() || r.kind.eq_ignore_ascii_case("roms"))
        .map(|r| std::path::PathBuf::from(&r.path))
        .filter(|p| !p.is_dir())
        .collect();
    out.extend(incomplete_rom_roots.iter().cloned());
    out
}

fn is_emulator_rom_protected(game: &GameRecord, protected_rom_roots: &[std::path::PathBuf]) -> bool {
    let Some(exe) = game.executable_path.as_deref() else {
        return false;
    };
    let path = std::path::Path::new(exe);
    if protected_rom_roots
        .iter()
        .any(|root| path_is_inside_dir(path, root))
    {
        return true;
    }
    if let Some(root) = windows_drive_root(path) {
        if !std::path::Path::new(&root).is_dir() {
            return true;
        }
    }
    false
}

/// When an emulator ROM moved to another folder (or changed extension like `.nsz` -> `.nsp`),
/// rebinds the brand-new discovered record to the orphaned record's `id` so `upsert_games`
/// updates it in-place and preserves sessions, playtime, favorites, artwork and settings.
/// Records on offline/disconnected or incompletely scanned roots are never touched.
fn rebind_moved_emulator_roms(
    existing_emu: &[GameRecord],
    protected_rom_roots: &[std::path::PathBuf],
    discovered: &mut [GameRecord],
) -> HashSet<String> {
    let mut migrated = HashSet::new();
    let mut existing_ids: HashSet<&str> = HashSet::new();
    let mut existing_pids: HashSet<&str> = HashSet::new();
    for g in existing_emu {
        existing_ids.insert(g.id.as_str());
        existing_pids.insert(g.provider_game_id.as_str());
    }

    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut seen_pids: HashSet<String> = HashSet::new();
    let mut new_by_key: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (idx, g) in discovered.iter().enumerate() {
        if g.provider != GameProviderId::Emulator {
            continue;
        }
        seen_ids.insert(g.id.clone());
        seen_pids.insert(g.provider_game_id.clone());
        if !existing_ids.contains(g.id.as_str())
            && !existing_pids.contains(g.provider_game_id.as_str())
        {
            new_by_key.entry(emulator_match_key(g)).or_default().push(idx);
        }
    }

    let mut orphan_by_key: HashMap<(String, String), Vec<&GameRecord>> = HashMap::new();
    for old in existing_emu {
        if seen_ids.contains(&old.id) || seen_pids.contains(&old.provider_game_id) {
            continue;
        }
        if is_emulator_rom_protected(old, protected_rom_roots) {
            continue;
        }
        orphan_by_key
            .entry(emulator_match_key(old))
            .or_default()
            .push(old);
    }

    for (key, orphans) in orphan_by_key {
        if orphans.len() != 1 {
            continue;
        }
        if let Some(new_indices) = new_by_key.get(&key) {
            if new_indices.len() == 1 {
                let old = orphans[0];
                let idx = new_indices[0];
                discovered[idx].id = old.id.clone();
                migrated.insert(old.id.clone());
            }
        }
    }

    migrated
}

/// After upserting a successful emulator scan, folds any remaining duplicate orphans into
/// their surviving counterpart (healing already-duplicated libraries) and removes orphans
/// whose ROM or ROM root is gone, while keeping entries on temporarily disconnected drives,
/// offline/incomplete roots, or failed upserts strictly untouched.
fn prune_orphan_emulator_roms(
    db: &Database,
    protected_rom_roots: &[std::path::PathBuf],
    existing_emu: &[GameRecord],
    discovered: &[GameRecord],
    failed: &HashMap<usize, anyhow::Error>,
    migrated_old_ids: &HashSet<String>,
    warnings: &mut Vec<String>,
) {
    // Map each discovered emulator record to its real database id.
    let existing_id_by_pid: HashMap<&str, &str> = existing_emu
        .iter()
        .map(|g| (g.provider_game_id.as_str(), g.id.as_str()))
        .collect();
    // Every discovered record (even if its upsert failed) marks its existing DB row as seen
    // so a transient persistence failure never deletes an existing library record.
    let mut seen_db_ids: HashSet<String> = HashSet::new();
    let mut seen_pids: HashSet<&str> = HashSet::new();
    // Only records that actually persisted successfully may act as merge targets; keys
    // that experienced an upsert failure protect their orphans from being deleted without merge.
    let mut surviving_by_key: HashMap<(String, String), Vec<String>> = HashMap::new();
    let mut failed_keys: HashSet<(String, String)> = HashSet::new();
    let mut merged_target_seen: HashSet<String> = HashSet::new();

    for (i, g) in discovered.iter().enumerate() {
        if g.provider != GameProviderId::Emulator {
            continue;
        }
        let db_id = existing_id_by_pid
            .get(g.provider_game_id.as_str())
            .map(|id| (*id).to_string())
            .unwrap_or_else(|| g.id.clone());
        seen_pids.insert(g.provider_game_id.as_str());
        seen_db_ids.insert(db_id.clone());

        if failed.contains_key(&i) {
            failed_keys.insert(emulator_match_key(g));
        } else if merged_target_seen.insert(db_id.clone()) {
            surviving_by_key
                .entry(emulator_match_key(g))
                .or_default()
                .push(db_id);
        }
    }

    // Count unprotected orphans per key so ambiguous regional duplicates are never merged
    // arbitrarily into a single surviving record.
    let mut orphan_count_by_key: HashMap<(String, String), usize> = HashMap::new();
    let mut unprotected_orphans: Vec<&GameRecord> = Vec::new();
    for old in existing_emu {
        if migrated_old_ids.contains(&old.id)
            || seen_db_ids.contains(&old.id)
            || seen_pids.contains(old.provider_game_id.as_str())
        {
            continue;
        }
        if is_emulator_rom_protected(old, protected_rom_roots) {
            continue;
        }
        let key = emulator_match_key(old);
        *orphan_count_by_key.entry(key).or_insert(0) += 1;
        unprotected_orphans.push(old);
    }

    for old in unprotected_orphans {
        let key = emulator_match_key(old);
        if failed_keys.contains(&key) {
            continue;
        }
        let orphan_count = orphan_count_by_key.get(&key).copied().unwrap_or(0);
        if orphan_count == 1 {
            if let Some(targets) = surviving_by_key.get(&key) {
                if targets.len() == 1 && targets[0] != old.id {
                    if let Err(e) = db.merge_and_delete_duplicate_game(&old.id, &targets[0]) {
                        warnings.push(format!("Falha ao mesclar ROM duplicada {}: {e}", old.title));
                    }
                    continue;
                }
            }
        } else if surviving_by_key.contains_key(&key) {
            // Multiple orphans share the same normalized title with a surviving record:
            // keep them separate instead of risking a destructive wrong merge.
            continue;
        }

        if let Err(e) = db.delete_game(&old.id) {
            warnings.push(format!("Falha ao remover ROM ausente {}: {e}", old.title));
        }
    }
}

/// Folders with installed games that no store manages: `C:\Games` and the ones the user added.
fn game_folders(db: &Database) -> Vec<std::path::PathBuf> {
    let mut folders = vec![std::path::PathBuf::from(loose::ROOT)];
    for root in db.get_kv::<Vec<LibraryRoot>>("library_roots").ok().flatten().unwrap_or_default() {
        let path = std::path::PathBuf::from(&root.path);
        let known = |p: &std::path::PathBuf| p.to_string_lossy().eq_ignore_ascii_case(&root.path);
        if root.kind == "games" && loose::check_folder(&path).is_ok() && !folders.iter().any(known) {
            folders.push(path);
        }
    }
    folders
}

/// Incremental startup scan. No network or rewrites of unchanged games.
pub fn refresh_local_installs(db: &Database) -> Result<usize> {
    let existing = db.list_games()?;
    let (mut local, _) = epic::scan_epic_games()?;
    // Skip folders already owned by another store or a manual shortcut.
    // Borrow the library rather than cloning covers and screenshots at startup.
    for folder in game_folders(db) {
        let standalone = loose::scan(&folder, local.iter().chain(existing.iter()));
        local.extend(standalone);
    }
    let mut updated = 0;
    for mut record in local {
        if let Some(prev) = existing.iter().find(|g| g.id == record.id) {
            if prev.executable_path == record.executable_path && prev.launch_uri == record.launch_uri &&
               !(prev.box_art_path.is_none() && record.box_art_path.is_some()) { continue; }
            let mut merged = prev.clone();
            merged.install_dir = record.install_dir;
            merged.executable_path = record.executable_path;
            merged.launch_uri = record.launch_uri;
            merged.launch_args = record.launch_args;
            merged.box_art_path = merged.box_art_path.or(record.box_art_path);
            merged.hero_path = merged.hero_path.or(record.hero_path);
            record = merged;
        }
        db.upsert_game(&record)?;
        updated += 1;
    }
    Ok(updated)
}

/// Auto-detects all installed Windows emulators (EmuDeck, RetroArch + cores, Ryujinx, PCSX2, etc.).
pub fn detect_emulators() -> Vec<EmulatorProfile> {
    emulators::detect_emulators()
}

/// Adds a manual `.exe` / `.lnk` / `.url` game or Windows app into SQLite.
pub fn add_manual_game(
    db: &Database,
    title: String,
    executable_path: String,
    launch_args: Option<String>,
    platform_id: Option<String>,
) -> Result<GameRecord> {
    let rec =
        extra_stores::build_manual_game_record(title, executable_path, launch_args, platform_id)?;
    db.upsert_game(&rec)?;
    Ok(db.get_game(&rec.id)?.unwrap_or(rec))
}

/// Imports games, playtime, and custom artwork from a local Playnite library.
pub fn import_playnite(db: &Database, custom_dir: Option<String>) -> Result<usize> {
    extra_stores::import_playnite_library(db, custom_dir)
}

/// Links two game records (e.g., same game owned on Steam and Xbox/Emulator) under a shared
/// `dedup_group_id` so the UI offers a duplicate platform switcher.
pub fn link_duplicate_games(
    db: &Database,
    primary_id: &str,
    secondary_id: &str,
) -> Result<GameRecord> {
    if primary_id == secondary_id {
        return Err(anyhow!(crate::i18n::msg("err.provider.link_self")));
    }
    let mut primary = db
        .get_game(primary_id)?
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.game_not_found")))?;
    let mut secondary = db
        .get_game(secondary_id)?
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.game_not_found")))?;

    let group_id = primary
        .dedup_group_id
        .clone()
        .or_else(|| secondary.dedup_group_id.clone())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

    primary.dedup_group_id = Some(group_id.clone());
    secondary.dedup_group_id = Some(group_id);

    if !primary.linked_game_ids.iter().any(|id| id == secondary_id) {
        primary.linked_game_ids.push(secondary_id.to_string());
    }
    if !secondary.linked_game_ids.iter().any(|id| id == primary_id) {
        secondary.linked_game_ids.push(primary_id.to_string());
    }

    db.save_game_exact(&primary)?;
    db.save_game_exact(&secondary)?;
    Ok(primary)
}

/// Result of launching a game process, preserving the spawned `Child` handle whenever
/// the launcher starts the executable directly (emulators and direct executables).
#[derive(Debug, Default)]
pub struct LaunchedProcess {
    pub pid: Option<u32>,
    pub child: Option<std::process::Child>,
}

impl LaunchedProcess {
    pub fn from_child(child: std::process::Child) -> Self {
        let pid = Some(child.id());
        Self {
            pid,
            child: Some(child),
        }
    }

    pub fn from_pid(pid: Option<u32>) -> Self {
        Self { pid, child: None }
    }
}

/// Use the original installation and store arguments, and only change this launch.
/// Never append user text to a URI, a shell command or a saved game record.
pub fn launch_configured_handle(
    game: &GameRecord,
    emulators: &[EmulatorProfile],
    options: &str,
) -> Result<LaunchedProcess> {
    let options = options.trim();
    if options.is_empty() {
        return launch_game_process_handle(game, emulators, false);
    }
    if options.len() > 512
        || options.chars().any(char::is_control)
        || !options.matches('"').count().is_multiple_of(2)
    {
        return Err(anyhow!(crate::i18n::msg("err.provider.invalid_launch_options")));
    }
    if game.provider == GameProviderId::Steam && game.provider_game_id.parse::<u32>().is_ok() {
        let exe = steam::get_steam_path()
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.provider.steam_missing")))?
            .join("steam.exe");
        std::process::Command::new(exe)
            .arg("-applaunch")
            .arg(&game.provider_game_id)
            .args(win_util::split_command_args(options))
            .spawn()?;
        return Ok(LaunchedProcess::from_pid(None));
    }
    let Some(exe) = game
        .executable_path
        .as_ref()
        .filter(|s| s.to_ascii_lowercase().ends_with(".exe"))
    else {
        return launch_game_process_handle(game, emulators, false);
    };
    if matches!(
        game.provider,
        GameProviderId::Manual | GameProviderId::Gog | GameProviderId::Itch | GameProviderId::Epic
    ) {
        let child = direct_command(game, exe, options).spawn()?;
        return Ok(LaunchedProcess::from_child(child));
    }
    launch_game_process_handle(game, emulators, false)
}

/// Use the original installation and store arguments, and only change this launch.
/// Never append user text to a URI, a shell command or a saved game record.
pub fn launch_configured(
    game: &GameRecord,
    emulators: &[EmulatorProfile],
    options: &str,
) -> Result<Option<u32>> {
    Ok(launch_configured_handle(game, emulators, options)?.pid)
}

fn direct_command(game: &GameRecord, exe: &str, options: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new(exe);
    if let Some(dir) = &game.install_dir { cmd.current_dir(dir); }
    if let Some(base) = &game.launch_args { cmd.args(win_util::split_command_args(base)); }
    cmd.args(win_util::split_command_args(options));
    cmd
}

#[cfg(test)]
mod configured_tests {
    use super::*;

    #[test]
    fn separate_options_preserve_store_arguments_and_do_not_mutate_the_record() {
        let game = GameRecord { launch_args: Some("-store 123".into()), ..Default::default() };
        let cmd = direct_command(&game, "Game.exe", r#"-windowed -name "Player One""#);
        let args: Vec<_> = cmd.get_args().map(|v| v.to_str().unwrap()).collect();
        assert_eq!(args, ["-store", "123", "-windowed", "-name", "Player One"]);
        assert_eq!(game.launch_args.as_deref(), Some("-store 123"));
        assert!(launch_configured(&game, &[], "bad\\\"").unwrap_err().to_string().contains("err.provider.invalid_launch_options"));
    }

    #[test]
    fn library_preferences_survive_roundtrip_and_old_settings_default_to_empty() {
        let mut s: ShellSettings = serde_json::from_str(r#"{"profileChirperId":"sora"}"#).unwrap();
        assert!(s.play_later.is_empty() && s.smart_lists.is_empty());
        s.play_later.push("g".into());
        s.completed_games.push("g2".into());
        s.launch_options.insert("g".into(), "-windowed".into());
        s.game_ratings.insert("g".into(), 5);
        s.smart_lists.push(crate::models::SmartList { name:"RPG".into(), min_rating:4, ..Default::default() });
        let data = serde_json::to_value(s).unwrap();
        assert_eq!(data["smartLists"][0]["minRating"], 4);
        let saved: ShellSettings = serde_json::from_value(data).unwrap();
        assert_eq!(saved.profile_chirper_id, "sora");
        assert_eq!(saved.game_ratings["g"], 5);
        assert_eq!(saved.play_later, ["g"]);
        assert_eq!(saved.completed_games, ["g2"]);
        assert_eq!(saved.launch_options["g"], "-windowed");
    }

    fn make_emu_game(id: &str, pid: &str, title: &str, exe: &str) -> GameRecord {
        let mut g = win_util::base_game_record(
            id.into(),
            GameProviderId::Emulator,
            pid.into(),
            "switch",
            "Nintendo Switch",
            title.into(),
        );
        g.executable_path = Some(exe.into());
        g.install_dir = std::path::Path::new(exe)
            .parent()
            .map(|p| p.to_string_lossy().into_owned());
        g
    }

    #[test]
    fn moved_emulator_rom_rebinds_in_place_without_duplicating() {
        let tmp = std::env::temp_dir().join(format!("friendo_emu_rebind_{}", uuid::Uuid::new_v4()));
        let db = Database::open(&tmp).unwrap();
        let new_dir = tmp.join("ROMs_Switch");
        std::fs::create_dir_all(&new_dir).unwrap();
        let new_rom = new_dir.join("Tricky Towers.nsp");
        std::fs::write(&new_rom, b"NSP").unwrap();

        let mut old = make_emu_game(
            "emu:switch:old111",
            "switch:old111",
            "Tricky Towers",
            &tmp.join("ROMS Switch").join("Tricky Towers.nsz").to_string_lossy(),
        );
        old.play_count = 3;
        old.play_time_ms = 42_000;
        old.favorite = true;
        old.box_art_path = Some("https://cdn.example/cover.png".into());
        db.save_game_exact(&old).unwrap();

        let existing_emu = db.list_games().unwrap();
        let mut discovered = vec![make_emu_game(
            "emu:switch:new222",
            "switch:new222",
            "Tricky Towers",
            &new_rom.to_string_lossy(),
        )];

        let migrated = rebind_moved_emulator_roms(&existing_emu, &[], &mut discovered);
        assert!(migrated.contains("emu:switch:old111"));
        assert_eq!(discovered[0].id, "emu:switch:old111");

        let failed: HashMap<usize, anyhow::Error> = db.upsert_games(&discovered).unwrap().into_iter().collect();
        assert!(failed.is_empty());

        let mut warnings = Vec::new();
        prune_orphan_emulator_roms(&db, &[], &existing_emu, &discovered, &failed, &migrated, &mut warnings);
        assert!(warnings.is_empty());

        let all = db.list_games().unwrap();
        assert_eq!(all.len(), 1, "moved ROM must not duplicate");
        assert_eq!(all[0].id, "emu:switch:old111");
        assert_eq!(all[0].provider_game_id, "switch:new222");
        assert_eq!(all[0].executable_path.as_deref(), Some(new_rom.to_string_lossy().as_ref()));
        assert_eq!(all[0].play_count, 3);
        assert_eq!(all[0].play_time_ms, 42_000);
        assert!(all[0].favorite);
        assert_eq!(all[0].box_art_path.as_deref(), Some("https://cdn.example/cover.png"));

        // A subsequent rescan with the new path matches by (provider, provider_game_id) cleanly.
        let rescan = vec![make_emu_game(
            "emu:switch:new222",
            "switch:new222",
            "Tricky Towers",
            &new_rom.to_string_lossy(),
        )];
        assert!(db.upsert_games(&rescan).unwrap().is_empty());
        assert_eq!(db.list_games().unwrap().len(), 1);

        drop(db);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn orphan_emulator_roms_merge_existing_duplicates_prune_removed_and_preserve_offline_roots() {
        let tmp = std::env::temp_dir().join(format!("friendo_emu_prune_{}", uuid::Uuid::new_v4()));
        let db = Database::open(&tmp).unwrap();
        let active_dir = tmp.join("ROMs_Switch");
        std::fs::create_dir_all(&active_dir).unwrap();
        let survivor_rom = active_dir.join("Mario Party.nsp");
        std::fs::write(&survivor_rom, b"NSP").unwrap();

        // 1. Pre-existing duplicate pair (old broken + new valid).
        let mut old_dup = make_emu_game(
            "emu:switch:olddup",
            "switch:olddup",
            "Mario Party",
            &tmp.join("Old_Switch").join("Mario Party.nsp").to_string_lossy(),
        );
        old_dup.play_count = 2;
        old_dup.play_time_ms = 12_000;
        old_dup.favorite = true;
        db.save_game_exact(&old_dup).unwrap();
        db.record_session(&crate::models::SessionRecap {
            session_id: "sess-old".into(),
            game_id: old_dup.id.clone(),
            game_title: "Mario Party".into(),
            platform_label: "Nintendo Switch".into(),
            box_art_path: None,
            hero_path: None,
            started_at: 100,
            ended_at: 200,
            duration_ms: 12_000,
            total_play_time_ms: 12_000,
            trophies_earned: vec![],
            new_screenshots: vec![],
            missed_alerts_count: 0,
            resume_music_timestamp_sec: None,
        }).unwrap();

        let mut survivor = make_emu_game(
            "emu:switch:newdup",
            "switch:newdup",
            "Mario Party",
            &survivor_rom.to_string_lossy(),
        );
        survivor.play_count = 1;
        survivor.play_time_ms = 5_000;
        db.save_game_exact(&survivor).unwrap();

        // 2. Removed ROM from a removed folder (mounted drive, not in offline user roots) -> must be pruned.
        let removed_only = make_emu_game(
            "emu:switch:gone",
            "switch:gone",
            "Removed Game",
            &tmp.join("Old_Switch").join("Removed Game.nsp").to_string_lossy(),
        );
        db.save_game_exact(&removed_only).unwrap();

        // 3. ROM inside a configured user root that is currently offline/missing -> must be kept.
        let offline_root_dir = tmp.join("Offline_USB_ROMs");
        let offline_rom = make_emu_game(
            "emu:switch:offline",
            "switch:offline",
            "USB Game",
            &offline_root_dir.join("USB Game.nsp").to_string_lossy(),
        );
        db.save_game_exact(&offline_rom).unwrap();

        let user_roots = vec![
            LibraryRoot {
                id: "user:active".into(),
                path: active_dir.to_string_lossy().into_owned(),
                kind: "roms".into(),
                label: "Active".into(),
                forced_platform_id: Some("switch".into()),
                recursive: true,
            },
            LibraryRoot {
                id: "user:offline".into(),
                path: offline_root_dir.to_string_lossy().into_owned(),
                kind: "roms".into(),
                label: "USB".into(),
                forced_platform_id: Some("switch".into()),
                recursive: true,
            },
        ];

        let existing_emu = db.list_games().unwrap();
        let protected = collect_protected_rom_roots(&user_roots, &[]);
        let mut discovered = vec![make_emu_game(
            "emu:switch:newdup",
            "switch:newdup",
            "Mario Party",
            &survivor_rom.to_string_lossy(),
        )];
        let migrated = rebind_moved_emulator_roms(&existing_emu, &protected, &mut discovered);
        assert!(migrated.is_empty());
        let failed: HashMap<usize, anyhow::Error> = db.upsert_games(&discovered).unwrap().into_iter().collect();
        let mut warnings = Vec::new();
        prune_orphan_emulator_roms(&db, &protected, &existing_emu, &discovered, &failed, &migrated, &mut warnings);
        assert!(warnings.is_empty());

        let after = db.list_games().unwrap();
        let ids: HashSet<&str> = after.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(after.len(), 2, "expected survivor + offline USB game only, got: {:?}", ids);
        assert!(ids.contains("emu:switch:newdup"));
        assert!(ids.contains("emu:switch:offline"));
        assert!(!ids.contains("emu:switch:olddup"));
        assert!(!ids.contains("emu:switch:gone"));

        let merged = db.get_game("emu:switch:newdup").unwrap().unwrap();
        assert_eq!(merged.play_count, 3);
        assert_eq!(merged.play_time_ms, 17_000);
        assert!(merged.favorite);
        let sessions = db.recent_sessions(10).unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].game_id, "emu:switch:newdup");

        // 4. Offline ROM with the same title as a newly discovered ROM must NEVER be rebound or merged.
        let new_same_title = active_dir.join("USB Game.nsp");
        std::fs::write(&new_same_title, b"NSP").unwrap();
        let existing_after = db.list_games().unwrap();
        let mut discovered2 = vec![
            make_emu_game("emu:switch:newdup", "switch:newdup", "Mario Party", &survivor_rom.to_string_lossy()),
            make_emu_game("emu:switch:localusb", "switch:localusb", "USB Game", &new_same_title.to_string_lossy()),
        ];
        let migrated2 = rebind_moved_emulator_roms(&existing_after, &protected, &mut discovered2);
        assert!(migrated2.is_empty(), "offline USB game must not be rebound");
        let failed2: HashMap<usize, anyhow::Error> = db.upsert_games(&discovered2).unwrap().into_iter().collect();
        prune_orphan_emulator_roms(&db, &protected, &existing_after, &discovered2, &failed2, &migrated2, &mut warnings);
        assert!(db.get_game("emu:switch:offline").unwrap().is_some(), "offline USB game must not be merged/deleted");

        // 5. Failed upsert must NEVER cause the existing DB row to be treated as an orphan and deleted.
        let existing_before_fail = db.list_games().unwrap();
        let mut simulated_fail: HashMap<usize, anyhow::Error> = HashMap::new();
        simulated_fail.insert(0, anyhow!("disk busy"));
        prune_orphan_emulator_roms(
            &db,
            &protected,
            &existing_before_fail,
            &discovered2,
            &simulated_fail,
            &HashSet::new(),
            &mut warnings,
        );
        assert!(db.get_game("emu:switch:newdup").unwrap().is_some(), "failed upsert must keep existing record");

        drop(db);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

/// Dispatches game launch to the appropriate native provider, preserving the spawned `Child`
/// handle whenever the launcher spawns the executable directly.
pub fn launch_game_process_handle(
    game: &GameRecord,
    emulators: &[EmulatorProfile],
    prefer_direct_epic_exe: bool,
) -> Result<LaunchedProcess> {
    match game.provider {
        GameProviderId::Steam => {
            steam::launch_steam_game(game)?;
            Ok(LaunchedProcess::from_pid(None))
        }
        GameProviderId::Epic => {
            if prefer_direct_epic_exe {
                if let Some(child) = try_spawn_direct_game_exe(game)? {
                    return Ok(LaunchedProcess::from_child(child));
                }
            }
            if let Some(uri) = &game.launch_uri {
                if win_util::shell_open_uri(uri).is_ok() {
                    return Ok(LaunchedProcess::from_pid(None));
                }
            }
            if let Some(child) = try_spawn_direct_game_exe(game)? {
                return Ok(LaunchedProcess::from_child(child));
            }
            epic::launch_epic_game(game, prefer_direct_epic_exe).map(LaunchedProcess::from_pid)
        }
        GameProviderId::Xbox => xbox::launch_xbox_game(game).map(LaunchedProcess::from_pid),
        GameProviderId::Emulator => {
            emulators::launch_emulator_game_child(game, emulators).map(LaunchedProcess::from_child)
        }
        _ => {
            if matches!(
                game.provider,
                GameProviderId::Riot
                    | GameProviderId::Battlenet
                    | GameProviderId::WindowsApp
                    | GameProviderId::Manual
                    | GameProviderId::Ea
            ) {
                if let Some(child) = try_spawn_direct_game_exe(game)? {
                    return Ok(LaunchedProcess::from_child(child));
                }
            }
            if game.launch_uri.is_none() {
                if let Some(child) = try_spawn_direct_game_exe(game)? {
                    return Ok(LaunchedProcess::from_child(child));
                }
            }
            extra_stores::launch_extra_game(game).map(LaunchedProcess::from_pid)
        }
    }
}

fn try_spawn_direct_game_exe(game: &GameRecord) -> Result<Option<std::process::Child>> {
    let Some(exe) = &game.executable_path else {
        return Ok(None);
    };
    let exe_path = std::path::Path::new(exe);
    if !exe_path.is_file() {
        return Ok(None);
    }
    // Windows CreateProcess cannot execute `.lnk` directly; delegate shortcuts to extra_stores.
    if exe_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
    {
        return Ok(None);
    }
    let mut cmd = std::process::Command::new(exe_path);
    if let Some(dir) = &game.install_dir {
        if std::path::Path::new(dir).is_dir() {
            cmd.current_dir(dir);
        }
    }
    if let Some(args) = &game.launch_args {
        for a in win_util::split_command_args(args) {
            cmd.arg(a);
        }
    }
    Ok(Some(cmd.spawn()?))
}

/// Dispatches game launch to the appropriate native provider, returning an optional spawned PID.
pub fn launch_game_process(
    game: &GameRecord,
    emulators: &[EmulatorProfile],
    prefer_direct_epic_exe: bool,
) -> Result<Option<u32>> {
    Ok(launch_game_process_handle(game, emulators, prefer_direct_epic_exe)?.pid)
}

pub(crate) mod win_util {
    use crate::models::{GameProviderId, GameRecord};
    use anyhow::Result;
    use std::path::Path;

    pub fn base_game_record(
        id: String,
        provider: GameProviderId,
        provider_game_id: String,
        platform_id: &str,
        platform_label: &str,
        title: String,
    ) -> GameRecord {
        let now = chrono::Utc::now().timestamp_millis();
        GameRecord {
            id,
            provider,
            provider_game_id,
            platform_id: platform_id.to_string(),
            platform_label: platform_label.to_string(),
            sort_key: GameRecord::normalize_sort_key(&title),
            title,
            install_dir: None,
            executable_path: None,
            launch_uri: None,
            launch_args: None,
            store_id: None,
            title_id: None,
            aumid: None,
            emulator_id: None,
            rom_hash_ra: None,
            ra_game_id: None,
            play_count: 0,
            play_time_ms: 0,
            last_played_at: None,
            favorite: false,
            hidden: false,
            dedup_group_id: None,
            linked_game_ids: Vec::new(),
            disc_paths: Vec::new(),
            box_art_path: None,
            hero_path: None,
            logo_path: None,
            icon_path: None,
            bubble_path: None,
            banner_path: None,
            soundbite_path: None,
            trailer_url: None,
            trailer_start_sec: None,
            trailer_duration_sec: None,
            manual_pdf_path: None,
            screenshots: Vec::new(),
            description: None,
            genres: Vec::new(),
            developer: None,
            release_year: None,
            art_align_x: 0.5,
            art_align_y: 0.5,
            art_zoom: 1.0,
            achievements_unlocked: 0,
            achievements_total: 0,
            mastered_hardcore: false,
            scrape_state: "local".into(),
            added_at: now,
            last_seen_at: now,
            ..Default::default()
        }
    }

    /// Converts a Windows `FILETIME` (100-ns ticks since 1601-01-01) to Unix epoch milliseconds.
    pub fn filetime_to_unix_ms(ft: u64) -> Option<i64> {
        const EPOCH_DIFF_MS: u64 = 11_644_473_600_000;
        let ms = ft / 10_000;
        if ms <= EPOCH_DIFF_MS {
            None
        } else {
            Some((ms - EPOCH_DIFF_MS) as i64)
        }
    }

    pub fn expand_env_vars(raw: &str) -> String {
        let mut out = raw.to_string();
        for var in ["APPDATA", "LOCALAPPDATA", "USERPROFILE", "PROGRAMDATA"] {
            let token = format!("%{var}%");
            if out.contains(&token) {
                if let Ok(val) = std::env::var(var) {
                    out = out.replace(&token, &val);
                }
            }
        }
        out
    }

    /// Splits a Windows-style CLI string respecting quoted arguments.
    pub fn split_command_args(input: &str) -> Vec<String> {
        let mut args = Vec::new();
        let mut cur = String::new();
        let mut in_quotes = false;

        for c in input.chars() {
            match c {
                '"' => {
                    in_quotes = !in_quotes;
                }
                c if c.is_whitespace() && !in_quotes => {
                    if !cur.is_empty() {
                        args.push(std::mem::take(&mut cur));
                    }
                }
                _ => cur.push(c),
            }
        }
        if !cur.is_empty() {
            args.push(cur);
        }
        args
    }

    /// Percent-encodes a URI component safely without external crates.
    pub fn url_encode_component(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for b in s.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    out.push(b as char);
                }
                _ => out.push_str(&format!("%{:02X}", b)),
            }
        }
        out
    }

    /// Pure-Rust `[MS-SHLLINK]` `.lnk` parser extracting `(target_path, optional_arguments)`.
    /// Works without COM or `Win32_Storage_FileSystem`!
    pub fn parse_lnk_file(path: &Path) -> Option<(String, Option<String>)> {
        let data = std::fs::read(path).ok()?;
        parse_lnk_bytes(&data)
    }

    pub fn parse_lnk_bytes(data: &[u8]) -> Option<(String, Option<String>)> {
        if data.len() < 0x4C {
            return None;
        }
        let header_size = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        if header_size != 0x4C {
            return None;
        }
        let link_flags = u32::from_le_bytes([data[0x14], data[0x15], data[0x16], data[0x17]]);
        let has_id_list = (link_flags & 0x0001) != 0;
        let has_link_info = (link_flags & 0x0002) != 0;
        let has_name = (link_flags & 0x0004) != 0;
        let has_rel_path = (link_flags & 0x0008) != 0;
        let has_working_dir = (link_flags & 0x0010) != 0;
        let has_args = (link_flags & 0x0020) != 0;
        let is_unicode = (link_flags & 0x0080) != 0;

        let mut pos = 0x4Cusize;

        if has_id_list {
            if pos + 2 > data.len() {
                return None;
            }
            let id_list_size = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
            pos = pos.checked_add(2 + id_list_size)?;
        }

        let mut target_path: Option<String> = None;

        if has_link_info && pos + 4 <= data.len() {
            let info_start = pos;
            let info_size = u32::from_le_bytes([
                data[pos],
                data[pos + 1],
                data[pos + 2],
                data[pos + 3],
            ]) as usize;
            if info_size >= 0x1C && info_start + info_size <= data.len() {
                let info_hdr_size = u32::from_le_bytes([
                    data[info_start + 4],
                    data[info_start + 5],
                    data[info_start + 6],
                    data[info_start + 7],
                ]) as usize;
                let info_flags = u32::from_le_bytes([
                    data[info_start + 8],
                    data[info_start + 9],
                    data[info_start + 10],
                    data[info_start + 11],
                ]);
                if (info_flags & 0x01) != 0 {
                    // Prefer Unicode offsets if header >= 0x24
                    let mut parsed_unicode = false;
                    if info_hdr_size >= 0x24 && info_start + 0x24 <= data.len() {
                        let uni_base_off = u32::from_le_bytes([
                            data[info_start + 0x1C],
                            data[info_start + 0x1D],
                            data[info_start + 0x1E],
                            data[info_start + 0x1F],
                        ]) as usize;
                        let uni_suffix_off = u32::from_le_bytes([
                            data[info_start + 0x20],
                            data[info_start + 0x21],
                            data[info_start + 0x22],
                            data[info_start + 0x23],
                        ]) as usize;
                        if uni_base_off > 0 && info_start + uni_base_off < info_start + info_size {
                            let base = read_utf16_nul(&data[info_start + uni_base_off..info_start + info_size]);
                            let suffix = if uni_suffix_off > 0
                                && info_start + uni_suffix_off < info_start + info_size
                            {
                                read_utf16_nul(&data[info_start + uni_suffix_off..info_start + info_size])
                            } else {
                                String::new()
                            };
                            if !base.is_empty() {
                                target_path = Some(format!("{base}{suffix}"));
                                parsed_unicode = true;
                            }
                        }
                    }

                    if !parsed_unicode {
                        let base_off = u32::from_le_bytes([
                            data[info_start + 0x10],
                            data[info_start + 0x11],
                            data[info_start + 0x12],
                            data[info_start + 0x13],
                        ]) as usize;
                        let suffix_off = u32::from_le_bytes([
                            data[info_start + 0x18],
                            data[info_start + 0x19],
                            data[info_start + 0x1A],
                            data[info_start + 0x1B],
                        ]) as usize;
                        if base_off > 0 && info_start + base_off < info_start + info_size {
                            let base = read_ansi_nul(&data[info_start + base_off..info_start + info_size]);
                            let suffix = if suffix_off > 0
                                && info_start + suffix_off < info_start + info_size
                            {
                                read_ansi_nul(&data[info_start + suffix_off..info_start + info_size])
                            } else {
                                String::new()
                            };
                            if !base.is_empty() {
                                target_path = Some(format!("{base}{suffix}"));
                            }
                        }
                    }
                }
            }
            pos = info_start.checked_add(info_size)?;
        }

        // StringData section
        let read_sd = |p: &mut usize| -> Option<String> {
            if *p + 2 > data.len() {
                return None;
            }
            let count = u16::from_le_bytes([data[*p], data[*p + 1]]) as usize;
            *p += 2;
            if is_unicode {
                let byte_len = count * 2;
                if *p + byte_len > data.len() {
                    return None;
                }
                let u16s: Vec<u16> = data[*p..*p + byte_len]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .collect();
                *p += byte_len;
                Some(String::from_utf16_lossy(&u16s))
            } else {
                if *p + count > data.len() {
                    return None;
                }
                let s = String::from_utf8_lossy(&data[*p..*p + count]).into_owned();
                *p += count;
                Some(s)
            }
        };

        if has_name {
            let _ = read_sd(&mut pos);
        }
        let rel_path = if has_rel_path {
            read_sd(&mut pos)
        } else {
            None
        };
        let working_dir = if has_working_dir {
            read_sd(&mut pos)
        } else {
            None
        };
        let args = if has_args {
            read_sd(&mut pos).filter(|s| !s.trim().is_empty())
        } else {
            None
        };

        if target_path.is_none() {
            if let (Some(wd), Some(rp)) = (&working_dir, &rel_path) {
                let joined = Path::new(wd).join(rp);
                target_path = Some(joined.to_string_lossy().into_owned());
            } else if let Some(rp) = rel_path {
                target_path = Some(rp);
            }
        }

        target_path.map(|t| (t, args))
    }

    fn read_ansi_nul(slice: &[u8]) -> String {
        let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        String::from_utf8_lossy(&slice[..end]).into_owned()
    }

    fn read_utf16_nul(slice: &[u8]) -> String {
        let mut u16s = Vec::new();
        for c in slice.as_chunks::<2>().0 {
            let v = u16::from_le_bytes(*c);
            if v == 0 {
                break;
            }
            u16s.push(v);
        }
        String::from_utf16_lossy(&u16s)
    }

    #[cfg(windows)]
    pub fn shell_open_uri(uri: &str) -> Result<()> {
        use std::process::Command;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let file: Vec<u16> = uri.encode_utf16().chain(std::iter::once(0)).collect();
        let hinst = unsafe {
            ShellExecuteW(
                HWND::default(),
                PCWSTR(op.as_ptr()),
                PCWSTR(file.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (hinst.0 as isize) > 32 {
            Ok(())
        } else {
            // Fallback via cmd /C start
            Command::new("cmd.exe").args(["/C", "start", "", uri]).spawn()?;
            Ok(())
        }
    }

    #[cfg(not(windows))]
    pub fn shell_open_uri(_uri: &str) -> Result<()> {
        Err(anyhow::anyhow!("shell_open_uri só disponível no Windows"))
    }

    #[cfg(windows)]
    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    #[cfg(windows)]
    fn reg_read_string(
        root: windows::Win32::System::Registry::HKEY,
        subkey: &str,
        value_name: &str,
    ) -> Option<String> {
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_READ, REG_EXPAND_SZ, REG_SZ,
            REG_VALUE_TYPE,
        };

        let sub_w = to_wide(subkey);
        let val_w = to_wide(value_name);
        let mut hkey = HKEY::default();
        unsafe {
            if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS
            {
                return None;
            }
            let mut val_type = REG_VALUE_TYPE::default();
            let mut size = 0u32;
            let st = RegQueryValueExW(
                hkey,
                PCWSTR(val_w.as_ptr()),
                None,
                Some(&mut val_type),
                None,
                Some(&mut size),
            );
            if st != ERROR_SUCCESS || size == 0 {
                let _ = RegCloseKey(hkey);
                return None;
            }
            let mut buf = vec![0u8; size as usize];
            let st2 = RegQueryValueExW(
                hkey,
                PCWSTR(val_w.as_ptr()),
                None,
                Some(&mut val_type),
                Some(buf.as_mut_ptr()),
                Some(&mut size),
            );
            let _ = RegCloseKey(hkey);
            if st2 != ERROR_SUCCESS {
                return None;
            }
            if val_type == REG_SZ || val_type == REG_EXPAND_SZ {
                let u16s: Vec<u16> = buf[..size as usize]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .take_while(|&v| v != 0)
                    .collect();
                let s = String::from_utf16_lossy(&u16s);
                if val_type == REG_EXPAND_SZ {
                    Some(expand_env_vars(&s))
                } else {
                    Some(s)
                }
            } else {
                None
            }
        }
    }

    #[cfg(windows)]
    fn reg_read_u32(
        root: windows::Win32::System::Registry::HKEY,
        subkey: &str,
        value_name: &str,
    ) -> Option<u32> {
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_READ, REG_DWORD,
            REG_VALUE_TYPE,
        };

        let sub_w = to_wide(subkey);
        let val_w = to_wide(value_name);
        let mut hkey = HKEY::default();
        unsafe {
            if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS
            {
                return None;
            }
            let mut val_type = REG_VALUE_TYPE::default();
            let mut data = [0u8; 4];
            let mut size = 4u32;
            let st = RegQueryValueExW(
                hkey,
                PCWSTR(val_w.as_ptr()),
                None,
                Some(&mut val_type),
                Some(data.as_mut_ptr()),
                Some(&mut size),
            );
            let _ = RegCloseKey(hkey);
            if st == ERROR_SUCCESS && val_type == REG_DWORD && size == 4 {
                return Some(u32::from_le_bytes(data));
            }
        }
        reg_read_string(root, subkey, value_name).and_then(|s| s.trim().parse::<u32>().ok())
    }

    #[cfg(windows)]
    fn reg_read_u64(
        root: windows::Win32::System::Registry::HKEY,
        subkey: &str,
        value_name: &str,
    ) -> Option<u64> {
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_READ, REG_DWORD, REG_QWORD,
            REG_VALUE_TYPE,
        };

        let sub_w = to_wide(subkey);
        let val_w = to_wide(value_name);
        let mut hkey = HKEY::default();
        unsafe {
            if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS
            {
                return None;
            }
            let mut val_type = REG_VALUE_TYPE::default();
            let mut data = [0u8; 8];
            let mut size = 8u32;
            let st = RegQueryValueExW(
                hkey,
                PCWSTR(val_w.as_ptr()),
                None,
                Some(&mut val_type),
                Some(data.as_mut_ptr()),
                Some(&mut size),
            );
            let _ = RegCloseKey(hkey);
            if st == ERROR_SUCCESS {
                if val_type == REG_QWORD && size == 8 {
                    return Some(u64::from_le_bytes(data));
                }
                if val_type == REG_DWORD && size == 4 {
                    return Some(u64::from(u32::from_le_bytes([
                        data[0], data[1], data[2], data[3],
                    ])));
                }
            }
        }
        reg_read_string(root, subkey, value_name).and_then(|s| s.trim().parse::<u64>().ok())
    }

    #[cfg(windows)]
    fn reg_enum_subkeys(
        root: windows::Win32::System::Registry::HKEY,
        subkey: &str,
    ) -> Vec<String> {
        use windows::core::{PCWSTR, PWSTR};
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, HKEY, KEY_READ,
        };

        let mut out = Vec::new();
        let sub_w = to_wide(subkey);
        let mut hkey = HKEY::default();
        unsafe {
            if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS
            {
                return out;
            }
            let mut idx = 0u32;
            let mut name_buf = vec![0u16; 512];
            loop {
                let mut len = name_buf.len() as u32;
                let st = RegEnumKeyExW(
                    hkey,
                    idx,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut len,
                    None,
                    PWSTR::null(),
                    None,
                    None,
                );
                if st != ERROR_SUCCESS {
                    break;
                }
                out.push(String::from_utf16_lossy(&name_buf[..len as usize]));
                idx += 1;
            }
            let _ = RegCloseKey(hkey);
        }
        out
    }

    #[cfg(windows)]
    pub fn reg_read_string_hkcu(subkey: &str, value_name: &str) -> Option<String> {
        reg_read_string(
            windows::Win32::System::Registry::HKEY_CURRENT_USER,
            subkey,
            value_name,
        )
    }

    #[cfg(windows)]
    pub fn reg_read_string_hklm(subkey: &str, value_name: &str) -> Option<String> {
        reg_read_string(
            windows::Win32::System::Registry::HKEY_LOCAL_MACHINE,
            subkey,
            value_name,
        )
    }

    #[cfg(windows)]
    pub fn reg_read_u32_hkcu(subkey: &str, value_name: &str) -> Option<u32> {
        reg_read_u32(
            windows::Win32::System::Registry::HKEY_CURRENT_USER,
            subkey,
            value_name,
        )
    }

    #[cfg(windows)]
    pub fn reg_read_u32_hklm(subkey: &str, value_name: &str) -> Option<u32> {
        reg_read_u32(
            windows::Win32::System::Registry::HKEY_LOCAL_MACHINE,
            subkey,
            value_name,
        )
    }

    #[cfg(windows)]
    pub fn reg_read_u64_hklm(subkey: &str, value_name: &str) -> Option<u64> {
        reg_read_u64(
            windows::Win32::System::Registry::HKEY_LOCAL_MACHINE,
            subkey,
            value_name,
        )
    }

    #[cfg(windows)]
    pub fn reg_enum_subkeys_hklm(subkey: &str) -> Vec<String> {
        reg_enum_subkeys(windows::Win32::System::Registry::HKEY_LOCAL_MACHINE, subkey)
    }

    #[cfg(windows)]
    pub fn reg_key_exists_hklm(subkey: &str) -> bool {
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
        };
        let sub_w = to_wide(subkey);
        let mut hkey = HKEY::default();
        unsafe {
            if RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(sub_w.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            ) == ERROR_SUCCESS
            {
                let _ = RegCloseKey(hkey);
                true
            } else {
                false
            }
        }
    }

    #[cfg(not(windows))]
    pub fn reg_read_string_hkcu(_subkey: &str, _value_name: &str) -> Option<String> {
        None
    }
    #[cfg(not(windows))]
    pub fn reg_read_string_hklm(_subkey: &str, _value_name: &str) -> Option<String> {
        None
    }
    #[cfg(not(windows))]
    pub fn reg_read_u32_hkcu(_subkey: &str, _value_name: &str) -> Option<u32> {
        None
    }
    #[cfg(not(windows))]
    pub fn reg_read_u32_hklm(_subkey: &str, _value_name: &str) -> Option<u32> {
        None
    }
    #[cfg(not(windows))]
    pub fn reg_read_u64_hklm(_subkey: &str, _value_name: &str) -> Option<u64> {
        None
    }
    #[cfg(not(windows))]
    pub fn reg_enum_subkeys_hklm(_subkey: &str) -> Vec<String> {
        Vec::new()
    }
    #[cfg(not(windows))]
    pub fn reg_key_exists_hklm(_subkey: &str) -> bool {
        false
    }
}
