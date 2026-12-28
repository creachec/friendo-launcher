use crate::models::*;
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The file opens as SQLite and passes `PRAGMA quick_check`.
pub fn is_valid_sqlite(path: &Path) -> bool {
    let Ok(conn) = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX) else {
        return false;
    };
    conn.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))
        .map(|v| v == "ok")
        .unwrap_or(false)
}

pub struct Database {
    conn: Mutex<Connection>,
    pub db_path: PathBuf,
    play_modes_manual_rev: Mutex<std::collections::HashMap<String, u64>>,
}

impl Database {
    /// A restored backup waits beside the database until the next start, when
    /// nothing has the file open: swap it in. The old database (and its WAL/SHM)
    /// is kept as `.before-restore` and put back if the new one does not open.
    fn apply_pending_restore(app_data_dir: &Path, db_path: &Path) {
        let pending = app_data_dir.join(crate::system::backup::PENDING_RESTORE);
        if !pending.is_file() {
            return;
        }
        if !is_valid_sqlite(&pending) {
            let _ = std::fs::rename(&pending, pending.with_extension("restore.invalid"));
            return;
        }
        let keep = |ext: &str| db_path.with_extension(format!("{ext}.before-restore"));
        let side = ["db", "db-wal", "db-shm"];
        for ext in side {
            let _ = std::fs::remove_file(keep(ext));
            if db_path.with_extension(ext).exists() {
                let _ = std::fs::rename(db_path.with_extension(ext), keep(ext));
            }
        }
        let swapped = std::fs::rename(&pending, db_path).is_ok() && is_valid_sqlite(db_path);
        if !swapped {
            // Put the previous database back, with its WAL, rather than start empty.
            let _ = std::fs::remove_file(db_path);
            for ext in side {
                if keep(ext).exists() {
                    let _ = std::fs::rename(keep(ext), db_path.with_extension(ext));
                }
            }
        }
    }

    /// Consistent copy of the whole database (includes what is still in the WAL).
    pub fn snapshot_to(&self, target: &Path) -> Result<()> {
        let _ = std::fs::remove_file(target);
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute("VACUUM INTO ?1", params![target.to_string_lossy()])?;
        Ok(())
    }

    pub fn open(app_data_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(app_data_dir)?;
        let db_path = app_data_dir.join("friendo_launcher.db");
        Self::apply_pending_restore(app_data_dir, &db_path);
        let conn = Connection::open(&db_path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS games (
                id TEXT PRIMARY KEY,
                provider TEXT NOT NULL,
                provider_game_id TEXT NOT NULL,
                platform_id TEXT NOT NULL,
                title TEXT NOT NULL,
                sort_key TEXT NOT NULL,
                play_time_ms INTEGER NOT NULL DEFAULT 0,
                last_played_at INTEGER,
                favorite INTEGER NOT NULL DEFAULT 0,
                hidden INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL,
                UNIQUE(provider, provider_game_id)
            );
            CREATE INDEX IF NOT EXISTS idx_games_platform ON games(platform_id);
            CREATE INDEX IF NOT EXISTS idx_games_last_played ON games(last_played_at DESC);

            CREATE TABLE IF NOT EXISTS play_sessions (
                id TEXT PRIMARY KEY,
                game_id TEXT NOT NULL,
                started_at INTEGER NOT NULL,
                ended_at INTEGER NOT NULL,
                duration_ms INTEGER NOT NULL,
                recap_json TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_sessions_ended ON play_sessions(ended_at DESC, id DESC);
            CREATE INDEX IF NOT EXISTS idx_sessions_game_ended ON play_sessions(game_id, ended_at DESC, id DESC);

            CREATE TABLE IF NOT EXISTS achievements (
                id TEXT PRIMARY KEY,
                game_id TEXT NOT NULL,
                provider TEXT NOT NULL,
                unlocked INTEGER NOT NULL DEFAULT 0,
                hardcore INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_ach_game ON achievements(game_id);

            CREATE TABLE IF NOT EXISTS kv_store (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS notifications (
                id TEXT PRIMARY KEY,
                timestamp INTEGER NOT NULL,
                read INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS chat_messages (
                id TEXT PRIMARY KEY,
                channel_id TEXT NOT NULL,
                timestamp INTEGER NOT NULL,
                payload_json TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_chat_channel ON chat_messages(channel_id, timestamp);
            ",
        )?;
        Ok(Self {
            conn: Mutex::new(conn),
            db_path,
            play_modes_manual_rev: Mutex::new(std::collections::HashMap::new()),
        })
    }

    pub fn upsert_game(&self, game: &GameRecord) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Self::upsert_game_on(&conn, game)
    }

    /// Upserts a whole scan in one transaction (one disk sync instead of one per game).
    /// Returns the index and error of every record that failed; the others are kept.
    pub fn upsert_games(&self, games: &[GameRecord]) -> Result<Vec<(usize, anyhow::Error)>> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let tx = conn.unchecked_transaction()?;
        let mut failed = Vec::new();
        for (i, game) in games.iter().enumerate() {
            if let Err(e) = Self::upsert_game_on(&tx, game) {
                failed.push((i, e));
            }
        }
        tx.commit()?;
        Ok(failed)
    }

    fn upsert_game_on(conn: &Connection, game: &GameRecord) -> Result<()> {
        // Preserve user customizations (play_time_ms, favorite, hidden, art overrides) when rescanning
        let existing_json: Option<String> = conn
            .prepare_cached(
                "SELECT payload_json FROM games WHERE id = ?1 OR (provider = ?2 AND provider_game_id = ?3)",
            )?
            .query_row(
                params![game.id, game.provider.as_str(), game.provider_game_id],
                |r| r.get(0),
            )
            .optional()?;

        let mut merged = game.clone();
        if let Some(raw) = existing_json {
            if let Ok(old) = serde_json::from_str::<GameRecord>(&raw) {
                merged.id = old.id;
                merged.play_count = merged.play_count.max(old.play_count);
                merged.play_time_ms = merged.play_time_ms.max(old.play_time_ms);
                merged.last_played_at = match (merged.last_played_at, old.last_played_at) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };
                merged.favorite = old.favorite;
                merged.hidden = old.hidden;
                if old.linked_game_ids.len() > merged.linked_game_ids.len() {
                    merged.linked_game_ids = old.linked_game_ids;
                }
                if merged.platform_synced_at.is_none() {
                    // A rescan knows nothing about Friendo Voice: keep the last platform sync.
                    merged.platform_provider = old.platform_provider;
                    merged.platform_play_time_ms = old.platform_play_time_ms;
                    merged.platform_last_played_at = old.platform_last_played_at;
                    merged.platform_achievements_earned = old.platform_achievements_earned;
                    merged.platform_achievements_total = old.platform_achievements_total;
                    merged.platform_synced_at = old.platform_synced_at;
                }
                if merged.box_art_path.is_none() {
                    merged.box_art_path = old.box_art_path;
                }
                if merged.hero_path.is_none() {
                    merged.hero_path = old.hero_path;
                }
                if merged.logo_path.is_none() {
                    merged.logo_path = old.logo_path;
                }
                if merged.icon_path.is_none() {
                    merged.icon_path = old.icon_path;
                }
                if old.bubble_path.is_some() {
                    merged.bubble_path = old.bubble_path;
                }
                if old.banner_path.is_some() {
                    merged.banner_path = old.banner_path;
                }
                if old.soundbite_path.is_some() {
                    merged.soundbite_path = old.soundbite_path;
                }
                if old.trailer_url.is_some() {
                    merged.trailer_url = old.trailer_url;
                }
                if old.manual_pdf_path.is_some() {
                    merged.manual_pdf_path = old.manual_pdf_path;
                }
                if old.description.is_some() && merged.description.is_none() {
                    merged.description = old.description;
                }
                if old.developer.is_some() && merged.developer.is_none() {
                    merged.developer = old.developer;
                }
                if old.release_year.is_some() && merged.release_year.is_none() {
                    merged.release_year = old.release_year;
                }
                if old.igdb_rating.is_some() && merged.igdb_rating.is_none() {
                    merged.igdb_rating = old.igdb_rating;
                }
                if merged.genres.is_empty() && !old.genres.is_empty() {
                    merged.genres = old.genres;
                }
                if merged.screenshots.is_empty() && !old.screenshots.is_empty() {
                    merged.screenshots = old.screenshots;
                }
                if old.scrape_state == "scraped" && merged.scrape_state != "scraped" {
                    merged.scrape_state = old.scrape_state;
                }
                if old.ra_game_id.is_some() && merged.ra_game_id.is_none() {
                    merged.ra_game_id = old.ra_game_id;
                }
                if old.rom_hash_ra.is_some() && merged.rom_hash_ra.is_none() {
                    merged.rom_hash_ra = old.rom_hash_ra;
                }
                merged.art_align_x = old.art_align_x;
                merged.art_align_y = old.art_align_y;
                merged.art_zoom = old.art_zoom;
                merged.achievements_unlocked = merged.achievements_unlocked.max(old.achievements_unlocked);
                merged.achievements_total = merged.achievements_total.max(old.achievements_total);
                merged.mastered_hardcore = merged.mastered_hardcore || old.mastered_hardcore;
                if merged.play_modes.is_empty() {
                    merged.play_modes = old.play_modes;
                }
                if merged.max_local_players.is_none() {
                    merged.max_local_players = old.max_local_players;
                }
                if merged.play_modes_checked_at.is_none() {
                    merged.play_modes_checked_at = old.play_modes_checked_at;
                }
                merged.added_at = old.added_at;
            }
        }

        let payload = serde_json::to_string(&merged)?;
        conn.prepare_cached(
            "INSERT INTO games (id, provider, provider_game_id, platform_id, title, sort_key, play_time_ms, last_played_at, favorite, hidden, payload_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
               provider_game_id = excluded.provider_game_id,
               platform_id = excluded.platform_id,
               title = excluded.title,
               sort_key = excluded.sort_key,
               play_time_ms = excluded.play_time_ms,
               last_played_at = excluded.last_played_at,
               favorite = excluded.favorite,
               hidden = excluded.hidden,
               payload_json = excluded.payload_json",
        )?
        .execute(params![
                merged.id,
                merged.provider.as_str(),
                merged.provider_game_id,
                merged.platform_id,
                merged.title,
                merged.sort_key,
                merged.play_time_ms as i64,
                merged.last_played_at,
                merged.favorite as i32,
                merged.hidden as i32,
                payload,
            ])?;
        Ok(())
    }

    /// Current manual play-mode edit revision for `game_id` (bumped on every user edit).
    pub fn play_modes_revision(&self, game_id: &str) -> u64 {
        self.play_modes_manual_rev
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(game_id)
            .copied()
            .unwrap_or(0)
    }

    /// Writes looked-up play modes onto the latest stored record, under one lock, so a
    /// favourite, art or rating saved meanwhile is never overwritten. Known modes are kept
    /// when the lookup found none. Returns false when the game no longer exists or when
    /// `expected_rev` was invalidated by a concurrent manual edit.
    pub fn set_play_modes(
        &self,
        game_id: &str,
        modes: &[String],
        max_local_players: Option<u8>,
        checked_at: i64,
    ) -> Result<bool> {
        self.set_play_modes_checked(game_id, modes, max_local_players, checked_at, None)
    }

    pub fn set_play_modes_checked(
        &self,
        game_id: &str,
        modes: &[String],
        max_local_players: Option<u8>,
        checked_at: i64,
        expected_rev: Option<u64>,
    ) -> Result<bool> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(exp) = expected_rev {
            if self.play_modes_revision(game_id) != exp {
                return Ok(false);
            }
        }
        let raw: Option<String> = conn
            .query_row("SELECT payload_json FROM games WHERE id = ?1", params![game_id], |r| r.get(0))
            .optional()?;
        let Some(raw) = raw else { return Ok(false) };
        let mut game: GameRecord = serde_json::from_str(&raw)?;
        if !modes.is_empty() {
            game.play_modes = modes.to_vec();
        }
        if max_local_players.is_some() {
            game.max_local_players = max_local_players;
        }
        game.play_modes_checked_at = Some(checked_at);
        conn.execute(
            "UPDATE games SET payload_json = ?1 WHERE id = ?2",
            params![serde_json::to_string(&game)?, game_id],
        )?;
        Ok(true)
    }

    /// Sets or clears manual couch-multiplayer info for a game and returns the updated record.
    pub fn set_manual_couch_players(&self, game_id: &str, max_players: Option<u8>) -> Result<GameRecord> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let raw: Option<String> = conn
            .query_row("SELECT payload_json FROM games WHERE id = ?1", params![game_id], |r| r.get(0))
            .optional()?;
        let Some(raw) = raw else {
            anyhow::bail!("{}", crate::i18n::msg("err.saves.game_not_found"));
        };
        let mut game: GameRecord = serde_json::from_str(&raw)?;
        let (tags, max_local) = crate::scrapers::play_modes::apply_manual_couch(&game.play_modes, max_players);
        game.play_modes = tags;
        game.max_local_players = max_local;
        game.play_modes_checked_at = if max_players.is_some() {
            Some(chrono::Utc::now().timestamp_millis())
        } else {
            None
        };
        conn.execute(
            "UPDATE games SET payload_json = ?1 WHERE id = ?2",
            params![serde_json::to_string(&game)?, game_id],
        )?;
        let mut revs = self
            .play_modes_manual_rev
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *revs.entry(game_id.to_string()).or_insert(0) += 1;
        Ok(game)
    }

    /// Forgets every play-mode lookup so the next fill asks again (modes already known stay).
    pub fn reset_play_modes_checked(&self) -> Result<usize> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let rows: Vec<(String, String)> = {
            let mut stmt = conn.prepare("SELECT id, payload_json FROM games")?;
            let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            mapped.flatten().collect()
        };
        let tx = conn.unchecked_transaction()?;
        let mut n = 0;
        {
            let mut update = tx.prepare("UPDATE games SET payload_json = ?1 WHERE id = ?2")?;
            for (id, raw) in rows {
                let Ok(mut game) = serde_json::from_str::<GameRecord>(&raw) else { continue };
                if game.play_modes_checked_at.take().is_some() {
                    update.execute(params![serde_json::to_string(&game)?, id])?;
                    n += 1;
                }
            }
        }
        tx.commit()?;
        Ok(n)
    }

    pub fn save_game_exact(&self, game: &GameRecord) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let payload = serde_json::to_string(game)?;
        conn.execute(
            "INSERT INTO games (id, provider, provider_game_id, platform_id, title, sort_key, play_time_ms, last_played_at, favorite, hidden, payload_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
               provider_game_id = excluded.provider_game_id,
               platform_id = excluded.platform_id,
               title = excluded.title,
               sort_key = excluded.sort_key,
               play_time_ms = excluded.play_time_ms,
               last_played_at = excluded.last_played_at,
               favorite = excluded.favorite,
               hidden = excluded.hidden,
               payload_json = excluded.payload_json",
            params![
                game.id,
                game.provider.as_str(),
                game.provider_game_id,
                game.platform_id,
                game.title,
                game.sort_key,
                game.play_time_ms as i64,
                game.last_played_at,
                game.favorite as i32,
                game.hidden as i32,
                payload,
            ],
        )?;
        Ok(())
    }

    /// Atomically merges newly scraped metadata/artwork into the latest persisted record,
    /// preserving any concurrent user or play-session edits (favorite, hidden, playtime,
    /// custom title, launch options, manual artwork picks, etc.).
    pub fn merge_scraped_metadata(
        &self,
        game_id: &str,
        scraped: &GameRecord,
        mark_scraped: bool,
    ) -> Result<GameRecord> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let raw: Option<String> = conn
            .query_row("SELECT payload_json FROM games WHERE id = ?1", params![game_id], |r| r.get(0))
            .optional()?;
        let mut current: GameRecord = match raw {
            Some(s) => serde_json::from_str(&s)?,
            None => scraped.clone(),
        };
        if current.box_art_path.is_none() {
            current.box_art_path = scraped.box_art_path.clone();
        }
        if current.hero_path.is_none() {
            current.hero_path = scraped.hero_path.clone();
        }
        if current.logo_path.is_none() {
            current.logo_path = scraped.logo_path.clone();
        }
        if current.icon_path.is_none() {
            current.icon_path = scraped.icon_path.clone();
        }
        if current.bubble_path.is_none() {
            current.bubble_path = scraped.bubble_path.clone();
        }
        if current.banner_path.is_none() {
            current.banner_path = scraped.banner_path.clone();
        }
        if current.trailer_url.is_none() {
            current.trailer_url = scraped.trailer_url.clone();
        }
        if current.screenshots.is_empty() && !scraped.screenshots.is_empty() {
            current.screenshots = scraped.screenshots.clone();
        }
        if current.description.is_none() {
            current.description = scraped.description.clone();
        }
        if current.genres.is_empty() && !scraped.genres.is_empty() {
            current.genres = scraped.genres.clone();
        }
        if current.developer.is_none() {
            current.developer = scraped.developer.clone();
        }
        if current.release_year.is_none() {
            current.release_year = scraped.release_year.clone();
        }
        if current.igdb_rating.is_none() {
            current.igdb_rating = scraped.igdb_rating;
        }
        if current.play_modes.is_empty() && !scraped.play_modes.is_empty() {
            current.play_modes = scraped.play_modes.clone();
        }
        if current.max_local_players.is_none() {
            current.max_local_players = scraped.max_local_players;
        }
        if scraped.play_modes_checked_at.is_some() {
            current.play_modes_checked_at = scraped.play_modes_checked_at;
        }
        if mark_scraped {
            current.scrape_state = "scraped".into();
        }
        let payload = serde_json::to_string(&current)?;
        conn.execute(
            "INSERT INTO games (id, provider, provider_game_id, platform_id, title, sort_key, play_time_ms, last_played_at, favorite, hidden, payload_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
               payload_json = excluded.payload_json",
            params![
                current.id,
                current.provider.as_str(),
                current.provider_game_id,
                current.platform_id,
                current.title,
                current.sort_key,
                current.play_time_ms as i64,
                current.last_played_at,
                current.favorite as i32,
                current.hidden as i32,
                payload,
            ],
        )?;
        Ok(current)
    }

    pub fn list_games(&self) -> Result<Vec<GameRecord>> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut stmt = conn.prepare("SELECT payload_json FROM games ORDER BY last_played_at DESC, sort_key ASC")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(json) = row {
                if let Ok(game) = serde_json::from_str::<GameRecord>(&json) {
                    out.push(game);
                }
            }
        }
        Ok(out)
    }

    pub fn get_game(&self, id: &str) -> Result<Option<GameRecord>> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let raw: Option<String> = conn
            .query_row("SELECT payload_json FROM games WHERE id = ?1", params![id], |r| r.get(0))
            .optional()?;
        match raw {
            Some(s) => Ok(Some(serde_json::from_str(&s)?)),
            None => Ok(None),
        }
    }

    /// Removes a game entry from the library table (leaving historical play sessions intact).
    pub fn delete_game(&self, id: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let removed = conn.execute("DELETE FROM games WHERE id = ?1", params![id])?;
        Ok(removed > 0)
    }

    /// Atomically folds an orphaned duplicate game (`orphan_id`) into `survivor_id`,
    /// preserving playtime, favorites, artwork, metadata, sessions, achievements and settings,
    /// then deletes the orphaned duplicate row.
    pub fn merge_and_delete_duplicate_game(&self, orphan_id: &str, survivor_id: &str) -> Result<bool> {
        if orphan_id == survivor_id {
            return Ok(false);
        }
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let tx = conn.unchecked_transaction()?;

        let orphan_raw: Option<String> = tx
            .query_row("SELECT payload_json FROM games WHERE id = ?1", params![orphan_id], |r| r.get(0))
            .optional()?;
        let survivor_raw: Option<String> = tx
            .query_row("SELECT payload_json FROM games WHERE id = ?1", params![survivor_id], |r| r.get(0))
            .optional()?;
        let (Some(orphan_raw), Some(survivor_raw)) = (orphan_raw, survivor_raw) else {
            return Ok(false);
        };

        let orphan: GameRecord = serde_json::from_str(&orphan_raw)?;
        let mut merged: GameRecord = serde_json::from_str(&survivor_raw)?;

        merged.play_count = merged.play_count.saturating_add(orphan.play_count);
        merged.play_time_ms = merged.play_time_ms.saturating_add(orphan.play_time_ms);
        merged.last_played_at = match (merged.last_played_at, orphan.last_played_at) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        merged.favorite = merged.favorite || orphan.favorite;
        merged.hidden = merged.hidden && orphan.hidden;
        merged.added_at = merged.added_at.min(orphan.added_at);
        if merged.dedup_group_id.is_none() {
            merged.dedup_group_id = orphan.dedup_group_id;
        }
        for linked in orphan.linked_game_ids {
            if linked != orphan_id && linked != survivor_id && !merged.linked_game_ids.contains(&linked) {
                merged.linked_game_ids.push(linked);
            }
        }
        merged.linked_game_ids.retain(|id| id != orphan_id && id != survivor_id);

        if merged.platform_synced_at.is_none() && orphan.platform_synced_at.is_some() {
            merged.platform_provider = orphan.platform_provider;
            merged.platform_play_time_ms = orphan.platform_play_time_ms;
            merged.platform_last_played_at = orphan.platform_last_played_at;
            merged.platform_achievements_earned = orphan.platform_achievements_earned;
            merged.platform_achievements_total = orphan.platform_achievements_total;
            merged.platform_synced_at = orphan.platform_synced_at;
        }
        if merged.box_art_path.is_none() {
            merged.box_art_path = orphan.box_art_path;
        }
        if merged.hero_path.is_none() {
            merged.hero_path = orphan.hero_path;
        }
        if merged.logo_path.is_none() {
            merged.logo_path = orphan.logo_path;
        }
        if merged.icon_path.is_none() {
            merged.icon_path = orphan.icon_path;
        }
        if merged.bubble_path.is_none() {
            merged.bubble_path = orphan.bubble_path;
        }
        if merged.banner_path.is_none() {
            merged.banner_path = orphan.banner_path;
        }
        if merged.soundbite_path.is_none() {
            merged.soundbite_path = orphan.soundbite_path;
        }
        if merged.trailer_url.is_none() {
            merged.trailer_url = orphan.trailer_url;
        }
        if merged.manual_pdf_path.is_none() {
            merged.manual_pdf_path = orphan.manual_pdf_path;
        }
        if merged.description.is_none() {
            merged.description = orphan.description;
        }
        if merged.developer.is_none() {
            merged.developer = orphan.developer;
        }
        if merged.release_year.is_none() {
            merged.release_year = orphan.release_year;
        }
        if merged.igdb_rating.is_none() {
            merged.igdb_rating = orphan.igdb_rating;
        }
        if merged.genres.is_empty() && !orphan.genres.is_empty() {
            merged.genres = orphan.genres;
        }
        if merged.screenshots.is_empty() && !orphan.screenshots.is_empty() {
            merged.screenshots = orphan.screenshots;
        }
        if orphan.scrape_state == "scraped" && merged.scrape_state != "scraped" {
            merged.scrape_state = orphan.scrape_state;
        }
        if merged.ra_game_id.is_none() {
            merged.ra_game_id = orphan.ra_game_id;
        }
        if merged.rom_hash_ra.is_none() {
            merged.rom_hash_ra = orphan.rom_hash_ra;
        }
        if (merged.art_align_x - 0.5).abs() < f32::EPSILON
            && (merged.art_align_y - 0.5).abs() < f32::EPSILON
            && (merged.art_zoom - 1.0).abs() < f32::EPSILON
        {
            merged.art_align_x = orphan.art_align_x;
            merged.art_align_y = orphan.art_align_y;
            merged.art_zoom = orphan.art_zoom;
        }
        merged.achievements_unlocked = merged.achievements_unlocked.max(orphan.achievements_unlocked);
        merged.achievements_total = merged.achievements_total.max(orphan.achievements_total);
        merged.mastered_hardcore = merged.mastered_hardcore || orphan.mastered_hardcore;
        if merged.play_modes.is_empty() && !orphan.play_modes.is_empty() {
            merged.play_modes = orphan.play_modes;
        }
        if merged.max_local_players.is_none() {
            merged.max_local_players = orphan.max_local_players;
        }
        if merged.play_modes_checked_at.is_none() {
            merged.play_modes_checked_at = orphan.play_modes_checked_at;
        }

        let payload = serde_json::to_string(&merged)?;
        tx.execute(
            "UPDATE games
             SET platform_id = ?2, title = ?3, sort_key = ?4, play_time_ms = ?5,
                 last_played_at = ?6, favorite = ?7, hidden = ?8, payload_json = ?9
             WHERE id = ?1",
            params![
                merged.id,
                merged.platform_id,
                merged.title,
                merged.sort_key,
                merged.play_time_ms as i64,
                merged.last_played_at,
                merged.favorite as i32,
                merged.hidden as i32,
                payload,
            ],
        )?;
        // Repoint play_sessions (column + serialized recap_json) from orphan to survivor.
        let orphan_sessions: Vec<(String, String)> = {
            let mut stmt = tx.prepare("SELECT id, recap_json FROM play_sessions WHERE game_id = ?1")?;
            let mapped = stmt.query_map(params![orphan_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            mapped.flatten().collect()
        };
        for (sid, raw_recap) in orphan_sessions {
            let next_recap = serde_json::from_str::<SessionRecap>(&raw_recap)
                .ok()
                .map(|mut r| {
                    r.game_id = survivor_id.to_string();
                    serde_json::to_string(&r).unwrap_or(raw_recap.clone())
                })
                .unwrap_or(raw_recap);
            tx.execute(
                "UPDATE play_sessions SET game_id = ?1, recap_json = ?2 WHERE id = ?3",
                params![survivor_id, next_recap, sid],
            )?;
        }

        // Repoint achievements (column + serialized payload_json) without PK collision.
        let orphan_achs: Vec<(String, String)> = {
            let mut stmt = tx.prepare("SELECT id, payload_json FROM achievements WHERE game_id = ?1")?;
            let mapped = stmt.query_map(params![orphan_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            mapped.flatten().collect()
        };
        for (aid, raw_ach) in orphan_achs {
            let next_ach = serde_json::from_str::<AchievementRecord>(&raw_ach)
                .ok()
                .map(|mut a| {
                    a.game_id = survivor_id.to_string();
                    serde_json::to_string(&a).unwrap_or(raw_ach.clone())
                })
                .unwrap_or(raw_ach);
            tx.execute(
                "UPDATE OR IGNORE achievements SET game_id = ?1, payload_json = ?2 WHERE id = ?3",
                params![survivor_id, next_ach, aid],
            )?;
        }
        tx.execute(
            "DELETE FROM achievements WHERE game_id = ?1",
            params![orphan_id],
        )?;
        tx.execute("DELETE FROM games WHERE id = ?1", params![orphan_id])?;

        // Repoint user lists/ratings/launch options in shell_settings if they referenced the orphan id.
        if let Some(settings_raw) = tx
            .query_row("SELECT value_json FROM kv_store WHERE key = 'shell_settings'", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
        {
            if let Ok(mut settings) = serde_json::from_str::<ShellSettings>(&settings_raw) {
                let mut changed = false;
                let replace_in_vec = |vec: &mut Vec<String>, changed: &mut bool| {
                    if let Some(pos) = vec.iter().position(|id| id == orphan_id) {
                        *changed = true;
                        if vec.iter().any(|id| id == survivor_id) {
                            vec.remove(pos);
                        } else {
                            vec[pos] = survivor_id.to_string();
                        }
                    }
                };
                replace_in_vec(&mut settings.play_later, &mut changed);
                replace_in_vec(&mut settings.completed_games, &mut changed);
                if let Some(rating) = settings.game_ratings.remove(orphan_id) {
                    changed = true;
                    settings.game_ratings.entry(survivor_id.to_string()).or_insert(rating);
                }
                if let Some(opts) = settings.launch_options.remove(orphan_id) {
                    changed = true;
                    settings.launch_options.entry(survivor_id.to_string()).or_insert(opts);
                }
                if changed {
                    if let Ok(updated_json) = serde_json::to_string(&settings) {
                        tx.execute(
                            "INSERT OR REPLACE INTO kv_store (key, value_json) VALUES ('shell_settings', ?1)",
                            params![updated_json],
                        )?;
                    }
                }
            }
        }

        tx.commit()?;
        Ok(true)
    }

    pub fn record_session(&self, recap: &SessionRecap) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let json = serde_json::to_string(recap)?;
        conn.execute(
            "INSERT OR REPLACE INTO play_sessions (id, game_id, started_at, ended_at, duration_ms, recap_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                recap.session_id,
                recap.game_id,
                recap.started_at,
                recap.ended_at,
                recap.duration_ms as i64,
                json,
            ],
        )?;
        Ok(())
    }

    pub fn recent_sessions(&self, limit: usize) -> Result<Vec<SessionRecap>> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut stmt = conn.prepare("SELECT recap_json FROM play_sessions ORDER BY ended_at DESC LIMIT ?1")?;
        let rows = stmt.query_map(params![limit as i64], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows.flatten() {
            if let Ok(r) = serde_json::from_str::<SessionRecap>(&row) {
                out.push(r);
            }
        }
        Ok(out)
    }

    /// Completed sessions recorded by this launcher; no remote profile data.
    pub fn local_session_page(
        &self,
        game_id: Option<&str>,
        ended_since: Option<i64>,
        before: Option<&LocalSessionCursor>,
        show_hidden: bool,
    ) -> Result<LocalSessionPage> {
        const PAGE_SIZE: usize = 30;
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let template = "FROM play_sessions AS s LEFT JOIN games AS g ON g.id = s.game_id
            WHERE s.ended_at >= ?1 AND (?3 OR g.hidden IS NOT 1)
              AND g.provider IS NOT 'windows_app'";
        let game_filter = if game_id.is_some() { "s.game_id = ?2" } else { "?2 IS NULL" };
        let scope = format!("{template} AND {game_filter}");
        let since = ended_since.unwrap_or(i64::MIN);

        let (session_count, duration_ms, game_count) = conn.query_row(
            &format!("SELECT COUNT(*), COALESCE(SUM(MAX(s.duration_ms, 0)), 0), COUNT(DISTINCT s.game_id) {scope}"),
            params![since, game_id, show_hidden],
            |r| Ok((r.get::<_, u64>(0)?, r.get::<_, u64>(1)?, r.get::<_, u64>(2)?)),
        )?;
        let (before_at, before_id) = before
            .map(|c| (c.ended_at, c.session_id.as_str())).unwrap_or((i64::MAX, ""));
        let mut stmt = conn.prepare(&format!(
            "SELECT s.id, s.game_id, s.started_at, s.ended_at, s.duration_ms, s.recap_json, g.title
             {scope} AND (s.ended_at, s.id) < (?4, ?5)
             ORDER BY s.ended_at DESC, s.id DESC LIMIT ?6"
        ))?;
        let rows = stmt.query_map(
            params![since, game_id, show_hidden, before_at, before_id, (PAGE_SIZE + 1) as i64],
            |r| {
                let raw: String = r.get(5)?;
                let recap = serde_json::from_str::<SessionRecap>(&raw).ok();
                let current_title: Option<String> = r.get(6)?;
                Ok(LocalSessionSummary {
                    session_id: r.get(0)?,
                    game_id: r.get(1)?,
                    started_at: r.get(2)?,
                    ended_at: r.get(3)?,
                    duration_ms: r.get::<_, i64>(4)?.max(0) as u64,
                    game_title: recap.as_ref().map(|v| v.game_title.clone()).or(current_title)
                        .unwrap_or_else(|| "Jogo".into()),
                    platform_label: recap.as_ref().map(|v| v.platform_label.clone()).unwrap_or_default(),
                    trophy_count: recap.as_ref().map_or(0, |v| v.trophies_earned.len()),
                    capture_count: recap.as_ref().map_or(0, |v| v.new_screenshots.len()),
                })
            },
        )?;
        let mut sessions = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let next_cursor = if sessions.len() > PAGE_SIZE {
            sessions.truncate(PAGE_SIZE);
            sessions.last().map(|s| LocalSessionCursor {
                ended_at: s.ended_at,
                session_id: s.session_id.clone(),
            })
        } else {
            None
        };
        Ok(LocalSessionPage { sessions, next_cursor, session_count, duration_ms, game_count })
    }

    pub fn session_capture_paths(&self, session_id: &str, show_hidden: bool) -> Result<Vec<String>> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let json: Option<String> = conn.query_row(
            "SELECT s.recap_json FROM play_sessions AS s LEFT JOIN games AS g ON g.id = s.game_id
             WHERE s.id = ?1 AND (?2 OR g.hidden IS NOT 1) AND g.provider IS NOT 'windows_app'",
            params![session_id, show_hidden],
            |r| r.get(0),
        ).optional()?;
        let Some(json) = json else { return Ok(Vec::new()); };
        Ok(serde_json::from_str::<SessionRecap>(&json)?.new_screenshots)
    }

    pub fn upsert_achievements(&self, game_id: &str, items: &[AchievementRecord]) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let tx = conn.unchecked_transaction()?;
        for a in items {
            let json = serde_json::to_string(a)?;
            tx.execute(
                "INSERT OR REPLACE INTO achievements (id, game_id, provider, unlocked, hardcore, payload_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![a.id, game_id, a.provider, a.unlocked as i32, a.hardcore as i32, json],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_achievements(&self, game_id: Option<&str>) -> Result<Vec<AchievementRecord>> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut out = Vec::new();
        if let Some(gid) = game_id {
            let mut stmt = conn.prepare("SELECT payload_json FROM achievements WHERE game_id = ?1")?;
            for row in stmt.query_map(params![gid], |r| r.get::<_, String>(0))?.flatten() {
                if let Ok(a) = serde_json::from_str(&row) {
                    out.push(a);
                }
            }
        } else {
            let mut stmt = conn.prepare("SELECT payload_json FROM achievements")?;
            for row in stmt.query_map([], |r| r.get::<_, String>(0))?.flatten() {
                if let Ok(a) = serde_json::from_str(&row) {
                    out.push(a);
                }
            }
        }
        Ok(out)
    }

    pub fn get_kv<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let raw: Option<String> = conn
            .query_row("SELECT value_json FROM kv_store WHERE key = ?1", params![key], |r| r.get(0))
            .optional()?;
        match raw {
            Some(s) => Ok(Some(serde_json::from_str(&s)?)),
            None => Ok(None),
        }
    }

    pub fn set_kv<T: serde::Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let json = serde_json::to_string(value)?;
        conn.execute(
            "INSERT OR REPLACE INTO kv_store (key, value_json) VALUES (?1, ?2)",
            params![key, json],
        )?;
        Ok(())
    }

    pub fn get_settings(&self) -> ShellSettings {
        self.get_kv::<ShellSettings>("shell_settings")
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &ShellSettings) -> Result<()> {
        self.set_kv("shell_settings", settings)
    }

    pub fn push_notification(&self, notif: &DashNotification) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let json = serde_json::to_string(notif)?;
        conn.execute(
            "INSERT OR REPLACE INTO notifications (id, timestamp, read, payload_json) VALUES (?1, ?2, ?3, ?4)",
            params![notif.id, notif.timestamp, notif.read as i32, json],
        )?;
        Ok(())
    }

    pub fn list_notifications(&self, limit: usize) -> Result<Vec<DashNotification>> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut stmt = conn.prepare("SELECT payload_json FROM notifications ORDER BY timestamp DESC LIMIT ?1")?;
        let mut out = Vec::new();
        for row in stmt.query_map(params![limit as i64], |r| r.get::<_, String>(0))?.flatten() {
            if let Ok(n) = serde_json::from_str(&row) {
                out.push(n);
            }
        }
        Ok(out)
    }

    pub fn mark_all_notifications_read(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut stmt = conn.prepare("SELECT id, payload_json FROM notifications WHERE read = 0")?;
        let rows: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .flatten()
            .collect();
        drop(stmt);
        // One transaction: a single disk sync instead of one per notification.
        let tx = conn.unchecked_transaction()?;
        {
            let mut update =
                tx.prepare("UPDATE notifications SET read = 1, payload_json = ?1 WHERE id = ?2")?;
            for (id, raw) in rows {
                if let Ok(mut n) = serde_json::from_str::<DashNotification>(&raw) {
                    n.read = true;
                    let updated = serde_json::to_string(&n)?;
                    update.execute(params![updated, id])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Deletes notifications: the given ids, or every read one when `ids` is None.
    /// A notification is shown until it is read, then it goes away.
    pub fn delete_notifications(&self, ids: Option<&[String]>) -> Result<usize> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let n = match ids {
            None => conn.execute("DELETE FROM notifications WHERE read = 1", [])?,
            Some(list) => {
                let tx = conn.unchecked_transaction()?;
                let mut total = 0;
                {
                    let mut delete = tx.prepare("DELETE FROM notifications WHERE id = ?1")?;
                    for id in list {
                        total += delete.execute(params![id])?;
                    }
                }
                tx.commit()?;
                total
            }
        };
        Ok(n)
    }

    pub fn save_chat_message(&self, msg: &DirectMessage) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let json = serde_json::to_string(msg)?;
        // Preserve original rowid on updates so re-saving a message never reorders same-timestamp ties.
        conn.execute(
            "INSERT INTO chat_messages (id, channel_id, timestamp, payload_json)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
               channel_id = excluded.channel_id,
               timestamp = excluded.timestamp,
               payload_json = excluded.payload_json",
            params![msg.id, msg.channel_id, msg.timestamp, json],
        )?;
        Ok(())
    }

    pub fn list_chat_messages(&self, channel_id: &str, limit: usize) -> Result<Vec<DirectMessage>> {
        let conn = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut stmt = conn.prepare(
            "SELECT payload_json FROM chat_messages WHERE channel_id = ?1 ORDER BY timestamp DESC, rowid DESC LIMIT ?2",
        )?;
        let mut out = Vec::new();
        for row in stmt.query_map(params![channel_id, limit as i64], |r| r.get::<_, String>(0))?.flatten() {
            if let Ok(m) = serde_json::from_str(&row) {
                out.push(m);
            }
        }
        // Limit the newest rows first, then display them in the same order as the Voice API.
        out.reverse();
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved_session(id: &str, game_id: &str, ended_at: i64) -> SessionRecap {
        SessionRecap {
            session_id: id.into(),
            game_id: game_id.into(),
            game_title: format!("Título {game_id}"),
            platform_label: "Emulador".into(),
            hero_path: None,
            box_art_path: None,
            started_at: ended_at - 1000,
            ended_at,
            duration_ms: 1_000,
            total_play_time_ms: 5_000,
            trophies_earned: Vec::new(),
            new_screenshots: vec![format!("capture-{id}.png")],
            missed_alerts_count: 0,
            resume_music_timestamp_sec: None,
        }
    }

    #[test]
    fn local_history_uses_tie_breaking_cursor_and_exact_totals() {
        let tmp = std::env::temp_dir().join(format!("friendo_history_{}", uuid::Uuid::new_v4()));
        let db = Database::open(&tmp).unwrap();
        for i in 0..35 {
            db.record_session(&saved_session(&format!("s-{i:02}"), "game-a", 10_000)).unwrap();
        }
        db.record_session(&saved_session("older", "game-b", 9_000)).unwrap();
        let page = db.local_session_page(None, Some(10_000), None, false).unwrap();
        assert_eq!(page.session_count, 35);
        assert_eq!(page.duration_ms, 35_000);
        assert_eq!(page.game_count, 1);
        assert_eq!(page.sessions.len(), 30);
        assert_eq!(page.sessions[0].session_id, "s-34");
        assert_eq!(page.sessions[0].capture_count, 1);
        assert_eq!(page.next_cursor.as_ref().unwrap().session_id, "s-05");

        // A new session before the already-read first page cannot duplicate a
        // row or hide a row when using the original continuation.
        db.record_session(&saved_session("new", "game-b", 11_000)).unwrap();
        let next = db.local_session_page(None, Some(10_000), page.next_cursor.as_ref(), false).unwrap();
        assert_eq!(next.sessions.iter().map(|s| s.session_id.as_str()).collect::<Vec<_>>(),
            vec!["s-04", "s-03", "s-02", "s-01", "s-00"]);
        assert!(next.next_cursor.is_none());
        assert_eq!(next.session_count, 36);
        assert_eq!(next.game_count, 2);

        let filtered = db.local_session_page(Some("game-b"), None, None, false).unwrap();
        assert_eq!(filtered.sessions.len(), 2);
        assert_eq!(filtered.sessions[1].session_id, "older");
        assert_eq!(filtered.duration_ms, 2_000);
        assert_eq!(db.session_capture_paths("s-34", false).unwrap(), vec!["capture-s-34.png".to_string()]);
        assert!(db.session_capture_paths("missing", false).unwrap().is_empty());
        drop(db);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn local_history_respects_hidden_games_excludes_apps_and_keeps_removed_titles() {
        let tmp = std::env::temp_dir().join(format!("friendo_history_{}", uuid::Uuid::new_v4()));
        let db = Database::open(&tmp).unwrap();
        db.save_game_exact(&GameRecord {
            id: "hidden".into(), provider_game_id: "hidden".into(), hidden: true,
            ..Default::default()
        }).unwrap();
        db.save_game_exact(&GameRecord {
            id: "app".into(), provider_game_id: "app".into(), provider: GameProviderId::WindowsApp,
            ..Default::default()
        }).unwrap();
        for (id, at) in [("hidden", 1_001), ("app", 1_002), ("old-game", 1_003)] {
            db.record_session(&saved_session(id, id, at)).unwrap();
        }
        let visible = db.local_session_page(None, None, None, false).unwrap();
        assert_eq!(visible.sessions.len(), 1);
        assert_eq!(visible.sessions[0].game_title, "Título old-game");
        assert_eq!(visible.session_count, 1);
        let including_hidden = db.local_session_page(None, None, None, true).unwrap();
        assert_eq!(including_hidden.sessions.len(), 2);
        assert_eq!(including_hidden.sessions[1].game_id, "hidden");
        assert!(db.session_capture_paths("hidden", false).unwrap().is_empty());
        assert!(!db.session_capture_paths("hidden", true).unwrap().is_empty());
        assert!(db.session_capture_paths("app", true).unwrap().is_empty());
        assert!(db.local_session_page(Some("hidden"), None, None, false).unwrap().sessions.is_empty());
        drop(db);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn offline_chat_keeps_recent_invites_in_chronological_order() {
        let tmp = std::env::temp_dir().join(format!("friendo_chat_{}", uuid::Uuid::new_v4()));
        let db = Database::open(&tmp).unwrap();
        for (id, channel, timestamp) in [("old", "a", 1), ("next", "a", 2), ("invite", "a", 2), ("other", "b", 3)] {
            db.save_chat_message(&DirectMessage {
                id: id.into(),
                channel_id: channel.into(),
                author_id: "42".into(),
                author_name: "Ana".into(),
                author_avatar: None,
                content: "Teste".into(),
                sketch_data_url: None,
                netplay_room_code: (id == "invite").then(|| "ABCD-1234@100.64.0.7:55435".into()),
                netplay_game_title: None,
                timestamp,
                reactions: vec![],
            })
            .unwrap();
        }
        let rows = db.list_chat_messages("a", 2).unwrap();
        assert_eq!(rows.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["next", "invite"]);
        assert!(rows[1].netplay_room_code.is_some());
        // Re-saving an earlier same-timestamp message must keep the later message newest.
        db.save_chat_message(&rows[0]).unwrap();
        let latest = db.list_chat_messages("a", 1).unwrap();
        assert_eq!(latest.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["invite"]);
        assert!(db.list_chat_messages("a", 0).unwrap().is_empty());
        drop(db);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sqlite_wal_game_upsert_preserves_playtime() {
        let tmp = std::env::temp_dir().join(format!("friendo_db_test_{}", uuid::Uuid::new_v4()));
        let db = Database::open(&tmp).unwrap();
        let now = chrono::Utc::now().timestamp_millis();
        let mut g = GameRecord {
            id: "steam:730".into(),
            provider: GameProviderId::Steam,
            provider_game_id: "730".into(),
            platform_id: "pc_steam".into(),
            platform_label: "Steam".into(),
            title: "Counter-Strike 2".into(),
            sort_key: GameRecord::normalize_sort_key("Counter-Strike 2"),
            install_dir: None,
            executable_path: None,
            launch_uri: Some("steam://rungameid/730".into()),
            launch_args: None,
            store_id: None,
            title_id: None,
            aumid: None,
            emulator_id: None,
            rom_hash_ra: None,
            ra_game_id: None,
            play_count: 1,
            play_time_ms: 60_000,
            last_played_at: Some(now),
            favorite: true,
            hidden: false,
            dedup_group_id: None,
            linked_game_ids: vec![],
            disc_paths: vec![],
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
            screenshots: vec![],
            description: None,
            genres: vec![],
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
        };
        db.save_game_exact(&g).unwrap();
        g.play_time_ms = 1000;
        g.favorite = false;
        db.upsert_game(&g).unwrap();
        let loaded = db.get_game("steam:730").unwrap().unwrap();
        assert_eq!(loaded.play_time_ms, 60_000);
        assert!(loaded.favorite);

        // Rescan must also preserve scraped IGDB/SteamGridDB metadata.
        let mut enriched = loaded.clone();
        enriched.developer = Some("Valve".into());
        enriched.release_year = Some("2023".into());
        enriched.igdb_rating = Some(84);
        enriched.genres = vec!["Shooter".into()];
        enriched.screenshots = vec!["https://images.igdb.com/igdb/image/upload/t_1080p/sc1.jpg".into()];
        enriched.scrape_state = "scraped".into();
        db.save_game_exact(&enriched).unwrap();
        let mut rescanned = g.clone();
        rescanned.developer = None;
        rescanned.release_year = None;
        rescanned.igdb_rating = None;
        rescanned.genres = vec![];
        rescanned.screenshots = vec![];
        rescanned.scrape_state = "local".into();
        db.upsert_game(&rescanned).unwrap();
        let after = db.get_game("steam:730").unwrap().unwrap();
        assert_eq!(after.developer.as_deref(), Some("Valve"));
        assert_eq!(after.release_year.as_deref(), Some("2023"));
        assert_eq!(after.igdb_rating, Some(84));
        assert_eq!(after.genres, vec!["Shooter"]);
        assert_eq!(after.screenshots.len(), 1);
        assert_eq!(after.scrape_state, "scraped");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn merge_scraped_metadata_preserves_concurrent_user_and_session_edits() {
        let tmp = std::env::temp_dir().join(format!("friendo_db_merge_test_{}", uuid::Uuid::new_v4()));
        let db = Database::open(&tmp).unwrap();
        let now = chrono::Utc::now().timestamp_millis();
        let initial = GameRecord {
            id: "emu:ct".into(),
            provider: GameProviderId::Emulator,
            provider_game_id: "snes:ct".into(),
            platform_id: "snes".into(),
            platform_label: "SNES".into(),
            title: "Chrono Trigger".into(),
            sort_key: "chrono trigger".into(),
            favorite: false,
            play_count: 1,
            play_time_ms: 10_000,
            scrape_state: "local".into(),
            added_at: now,
            last_seen_at: now,
            ..Default::default()
        };
        db.save_game_exact(&initial).unwrap();

        // Simulate user favoriting, playing a session, and choosing a local cover while scrape was in flight.
        let mut edited = initial.clone();
        edited.favorite = true;
        edited.play_count = 2;
        edited.play_time_ms = 90_000;
        edited.box_art_path = Some("C:\\custom\\cover.png".into());
        db.save_game_exact(&edited).unwrap();

        // Scraper finishes using stale snapshot taken before user edits.
        let mut scraped = initial.clone();
        scraped.box_art_path = Some("https://cdn2.steamgriddb.com/grid/remote.png".into());
        scraped.hero_path = Some("https://cdn2.steamgriddb.com/hero/remote.jpg".into());
        scraped.description = Some("Classic time-travel RPG.".into());
        scraped.igdb_rating = Some(95);
        scraped.trailer_url = Some("https://www.youtube.com/watch?v=UAO2urG23S4".into());

        // Transient proxy failure (mark_scraped = false) keeps scrape_state retryable while saving useful fields.
        let merged = db.merge_scraped_metadata("emu:ct", &scraped, false).unwrap();
        assert!(merged.favorite);
        assert_eq!(merged.play_count, 2);
        assert_eq!(merged.play_time_ms, 90_000);
        assert_eq!(merged.box_art_path.as_deref(), Some("C:\\custom\\cover.png"));
        assert_eq!(merged.hero_path.as_deref(), Some("https://cdn2.steamgriddb.com/hero/remote.jpg"));
        assert_eq!(merged.description.as_deref(), Some("Classic time-travel RPG."));
        assert_eq!(merged.igdb_rating, Some(95));
        assert_eq!(merged.scrape_state, "local");

        // Clean completion marks scraped without reverting user edits.
        let final_rec = db.merge_scraped_metadata("emu:ct", &scraped, true).unwrap();
        assert!(final_rec.favorite);
        assert_eq!(final_rec.scrape_state, "scraped");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn manual_couch_edit_survives_in_flight_play_mode_fill() {
        let tmp = std::env::temp_dir().join(format!("friendo_db_couch_rev_{}", uuid::Uuid::new_v4()));
        let db = Database::open(&tmp).unwrap();
        let now = chrono::Utc::now().timestamp_millis();
        let initial = GameRecord {
            id: "emu:mk".into(),
            provider: GameProviderId::Emulator,
            provider_game_id: "switch:mk".into(),
            platform_id: "switch".into(),
            platform_label: "Nintendo Switch".into(),
            title: "Mario Kart 8".into(),
            sort_key: "mario kart 8".into(),
            added_at: now,
            last_seen_at: now,
            ..Default::default()
        };
        db.save_game_exact(&initial).unwrap();

        // In-flight fill_play_modes captures revision 0 before awaiting network.
        let start_rev = db.play_modes_revision("emu:mk");
        // Meanwhile the user sets manual 4-player couch mode.
        let manual = db.set_manual_couch_players("emu:mk", Some(4)).unwrap();
        assert_eq!(manual.max_local_players, Some(4));

        // Stale remote result with start_rev must be ignored so manual choice is preserved.
        let applied = db
            .set_play_modes_checked("emu:mk", &["single".into()], None, now + 1000, Some(start_rev))
            .unwrap();
        assert!(!applied);
        let after = db.get_game("emu:mk").unwrap().unwrap();
        assert_eq!(after.max_local_players, Some(4));
        assert!(after.play_modes.contains(&"shared_screen".to_string()));

        // Fresh lookup with current revision still applies normally.
        let fresh_rev = db.play_modes_revision("emu:mk");
        let applied2 = db
            .set_play_modes_checked("emu:mk", &["single".into(), "shared_screen".into()], Some(4), now + 2000, Some(fresh_rev))
            .unwrap();
        assert!(applied2);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
