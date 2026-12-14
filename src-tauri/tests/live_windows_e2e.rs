use friendo_launcher_lib::achievements;
use friendo_launcher_lib::db::Database;
use friendo_launcher_lib::models::*;
use friendo_launcher_lib::providers;
use friendo_launcher_lib::session::SessionManager;
use friendo_launcher_lib::vault::SecretVault;
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
#[ignore]
async fn live_scan_real_windows_stores_and_achievements() {
    let tmp = std::env::temp_dir().join(format!("friendo_live_scan_{}", uuid::Uuid::new_v4()));
    let db = Arc::new(Database::open(&tmp).unwrap());
    let vault = Arc::new(SecretVault::new(tmp.clone()));
    let settings = ShellSettings::default();

    let res = providers::scan_all_providers(&db, &settings)
        .await
        .expect("scan_all_providers failed");
    println!("\n=== LIVE SCAN RESULT ===");
    println!("Total games: {} ({} ms)", res.total_games, res.elapsed_ms);
    println!("By provider: {:?}", res.by_provider);
    if !res.warnings.is_empty() {
        println!("Warnings: {:?}", res.warnings);
    }

    let games = db.list_games().unwrap();
    for g in &games {
        println!(
            "  [{:10}] {:14} | {} | playtime={}m | exe={:?} | aumid={:?} | art={}",
            g.provider.as_str(),
            g.platform_id,
            g.title,
            g.play_time_ms / 60_000,
            g.executable_path,
            g.aumid,
            g.box_art_path.is_some() || g.hero_path.is_some()
        );
    }

    // Verify critical real-host anti-pollution invariants
    for g in &games {
        if g.provider == GameProviderId::Steam {
            assert!(
                !matches!(g.provider_game_id.as_str(), "228980" | "250820" | "223850" | "993090" | "1173510" | "1806260"),
                "Steam non-game leaked: {} ({})",
                g.title,
                g.provider_game_id
            );
        }
        if g.provider == GameProviderId::Epic {
            assert!(
                !g.title.contains("Unreal Engine") && !g.title.contains("Quixel") && !g.title.contains("Fab"),
                "Epic UE/plugin leaked: {}",
                g.title
            );
        }
        if g.provider == GameProviderId::Xbox {
            assert!(
                !g.title.to_lowercase().contains("old mars"),
                "Xbox DLC leaked: {}",
                g.title
            );
        }
    }

    println!("\n=== LIVE REAL ACHIEVEMENTS FETCH (STEAM LOCAL STATS) ===");
    let mut found_real_achievements = false;
    for g in games.iter().filter(|g| g.provider == GameProviderId::Steam) {
        match achievements::fetch_game_achievements(&db, &vault, &settings, g).await {
            Ok(summary) => {
                println!(
                    "  {} (AppID {}): {}/{} unlocked ({:.1}%), mastered={}",
                    summary.game_title,
                    g.provider_game_id,
                    summary.unlocked,
                    summary.total,
                    summary.completion_pct,
                    summary.mastered_hardcore
                );
                if summary.total > 0 {
                    found_real_achievements = true;
                    for a in summary.achievements.iter().take(5) {
                        println!(
                            "      [{}] {} — {}",
                            if a.unlocked { "UNLOCKED" } else { "LOCKED  " },
                            a.title,
                            a.description
                        );
                    }
                }
            }
            Err(e) => println!("  {} error: {}", g.title, e),
        }
    }
    println!("Found real local achievements: {}", found_real_achievements);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
#[ignore]
async fn live_launch_real_game_standby_achievements_and_playtime() {
    let tmp = std::env::temp_dir().join(format!("friendo_live_launch_{}", uuid::Uuid::new_v4()));
    let db = Arc::new(Database::open(&tmp).unwrap());
    let vault = Arc::new(SecretVault::new(tmp.clone()));
    let settings = ShellSettings::default();
    let sessions = Arc::new(SessionManager::new());

    let _ = providers::scan_all_providers(&db, &settings)
        .await
        .expect("scan failed");
    let games = db.list_games().unwrap();

    // Pick a real installed Steam game with local achievements & direct exe or URI
    // Prefer Species: Unknown (2747330 — 6/72 real unlocked PT-BR achievements!) or Enigma of Fear (1507580 — 19 achievements)
    let preferred_ids = ["2747330", "1507580", "678950", "730"];
    let mut target = preferred_ids
        .iter()
        .find_map(|appid| {
            games
                .iter()
                .find(|g| g.provider == GameProviderId::Steam && g.provider_game_id == *appid)
                .cloned()
        })
        .or_else(|| {
            games
                .iter()
                .find(|g| g.provider == GameProviderId::Steam || g.provider == GameProviderId::Xbox)
                .cloned()
        })
        .expect("No real Steam or Xbox game found on host!");

    // Fetch real achievements before launch
    let ach_before = achievements::fetch_game_achievements(&db, &vault, &settings, &target)
        .await
        .expect("fetch_game_achievements failed");
    target = db.get_game(&target.id).unwrap().unwrap();
    let playtime_before = target.play_time_ms;
    let playcount_before = target.play_count;

    println!("\n=== LIVE REAL GAME LAUNCH TEST ===");
    println!(
        "Target game: {} ({} / id={})",
        target.title, target.platform_label, target.provider_game_id
    );
    println!(
        "Achievements before launch: {}/{} ({:.1}%)",
        ach_before.unlocked, ach_before.total, ach_before.completion_pct
    );
    println!("Playtime before launch: {} ms", playtime_before);

    // Launch game via SessionManager (enters Standby Mode, trims RSS, starts background monitor)
    let active = sessions
        .launch_game(None, db.clone(), vault.clone(), target.clone(), settings.clone(), Some(42.5))
        .await
        .expect("launch_game failed");
    println!(
        "Launched! session_id={}, standby_active={}, standby_rss_mb={:.2} MB, achievements_at_start={}",
        active.session_id, active.standby_active, active.standby_rss_mb, active.achievements_at_start
    );
    assert!(active.standby_active, "Launcher must enter Standby Mode");

    // Wait 12 seconds while game launches and runs in foreground while launcher stays in Standby
    for i in 1..=12 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if let Some(s) = sessions.get_active_session() {
            println!(
                "  [t+{:02}s] Standby active={} | elapsed={}ms | RSS={:.2} MB | ach={}/{}",
                i, s.standby_active, s.elapsed_ms, s.standby_rss_mb, s.achievements_now, ach_before.total
            );
        } else {
            println!("  [t+{:02}s] Session already ended automatically!", i);
            break;
        }
    }

    // Cleanly close the launched game process so SessionManager detects exit & builds SessionRecap
    if let Some(dir) = &target.install_dir {
        println!("Closing game process under {} cleanly...", dir);
        let dir_lower = dir.to_lowercase();
        let mut sys = sysinfo::System::new_all();
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        for (pid, proc_) in sys.processes() {
            if let Some(exe) = proc_.exe().and_then(|p| p.to_str()) {
                if exe.to_lowercase().starts_with(&dir_lower) {
                    println!("  Terminating game PID {} ({})", pid, exe);
                    let _ = proc_.kill();
                }
            }
        }
    }

    // Wait up to 10s for automatic exit detection (includes 3s grace period)
    let mut auto_ended = false;
    for _ in 0..15 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if sessions.get_active_session().is_none() {
            auto_ended = true;
            break;
        }
    }

    let recap = if auto_ended {
        db.recent_sessions(1).unwrap().into_iter().next()
    } else {
        println!("Game process did not exit on its own (e.g., Steam still starting/updating); finalizing session cleanly.");
        sessions.force_end_session(&db)
    };

    let recap = recap.expect("SessionRecap must be persisted!");
    let updated_game = db.get_game(&target.id).unwrap().unwrap();
    println!("\n=== LIVE SESSION RECAP (RETURNING FROM GAME) ===");
    println!("Auto-detected exit: {}", auto_ended);
    println!("Game: {}", recap.game_title);
    println!("Session duration: {} ms", recap.duration_ms);
    println!(
        "Total playtime: {} ms -> {} ms (delta +{} ms)",
        playtime_before,
        updated_game.play_time_ms,
        updated_game.play_time_ms.saturating_sub(playtime_before)
    );
    println!("Play count: {} -> {}", playcount_before, updated_game.play_count);
    println!("Resume music timestamp: {:?}", recap.resume_music_timestamp_sec);

    assert!(recap.duration_ms >= 5_000, "Session must count real elapsed time");
    assert!(updated_game.play_time_ms > playtime_before, "Playtime must increase in SQLite");
    assert!(updated_game.play_count > playcount_before, "Play count must increment");

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
#[ignore]
async fn live_launch_real_xbox_game_com_activation_and_tracking() {
    let tmp = std::env::temp_dir().join(format!("friendo_live_xbox_{}", uuid::Uuid::new_v4()));
    let db = Arc::new(Database::open(&tmp).unwrap());
    let vault = Arc::new(SecretVault::new(tmp.clone()));
    let settings = ShellSettings::default();
    let sessions = Arc::new(SessionManager::new());

    let _ = providers::scan_all_providers(&db, &settings)
        .await
        .expect("scan failed");
    let games = db.list_games().unwrap();

    // Launch real Xbox/Game Pass title (Minecraft Launcher — lightweight, fast startup, zero UAC COM activation!)
    let target = games
        .iter()
        .find(|g| g.provider == GameProviderId::Xbox && g.title.contains("Minecraft Launcher"))
        .or_else(|| games.iter().find(|g| g.provider == GameProviderId::Xbox))
        .expect("No Xbox game found")
        .clone();

    let playtime_before = target.play_time_ms;
    println!("\n=== LIVE REAL XBOX COM ACTIVATION & STANDBY TEST ===");
    println!("Target: {} | AUMID={:?} | Exe={:?}", target.title, target.aumid, target.executable_path);

    let active = sessions
        .launch_game(None, db.clone(), vault.clone(), target.clone(), settings.clone(), Some(99.0))
        .await
        .expect("launch_game xbox failed");
    assert!(active.standby_active);
    println!("Standby entered! RSS={:.2} MB", active.standby_rss_mb);

    // Verify the REAL Xbox package process (Minecraft.exe / gamelaunchhelper.exe) actually spawned in Windows!
    let mut real_pid_seen: Option<u32> = None;
    for i in 1..=10 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let mut sys = sysinfo::System::new_all();
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        for (pid, p) in sys.processes() {
            let n = p.name().to_string_lossy().to_lowercase();
            let exe_s = p.exe().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if n == "minecraft.exe"
                || n == "minecraftlauncher.exe"
                || n == "gamelaunchhelper.exe"
                || exe_s.contains("microsoft.4297127d64ec6")
            {
                real_pid_seen = Some(pid.as_u32());
            }
        }
        if let Some(s) = sessions.get_active_session() {
            println!(
                "  [t+{:02}s] RealPID={:?} | Standby={} | elapsed={}ms | RSS={:.2} MB",
                i, real_pid_seen, s.standby_active, s.elapsed_ms, s.standby_rss_mb
            );
        }
        if real_pid_seen.is_some() && i >= 6 {
            break;
        }
    }
    assert!(real_pid_seen.is_some(), "Real Xbox game process MUST actually spawn and run!");

    // Close the real Xbox game cleanly and confirm automatic exit detection!
    let mut sys = sysinfo::System::new_all();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    for (pid, p) in sys.processes() {
        let n = p.name().to_string_lossy().to_lowercase();
        let exe_s = p.exe().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if n == "minecraft.exe"
            || n == "minecraftlauncher.exe"
            || n == "gamelaunchhelper.exe"
            || exe_s.contains("microsoft.4297127d64ec6")
        {
            println!("Closing real Xbox process PID {} ({})...", pid, n);
            let _ = p.kill();
        }
    }

    let mut auto_ended = false;
    for i in 1..=12 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if sessions.get_active_session().is_none() {
            println!("  [exit+{:02}s] Automatic game exit detected!", i);
            auto_ended = true;
            break;
        }
    }
    assert!(auto_ended, "SessionManager MUST automatically detect when the real Xbox game closes!");

    let recap = db.recent_sessions(1).unwrap().into_iter().next().expect("SessionRecap missing");
    let updated = db.get_game(&target.id).unwrap().unwrap();
    println!(
        "=== XBOX SESSION RECAP ===\nGame: {}\nDuration: {} ms\nPlaytime: {} ms -> {} ms (+{} ms)\nPlayCount: {}\nMusicResume: {:?}",
        recap.game_title,
        recap.duration_ms,
        playtime_before,
        updated.play_time_ms,
        updated.play_time_ms.saturating_sub(playtime_before),
        updated.play_count,
        recap.resume_music_timestamp_sec
    );
    assert!(updated.play_time_ms > playtime_before);
    assert_eq!(updated.play_count, 1);

    let _ = std::fs::remove_dir_all(&tmp);
}
