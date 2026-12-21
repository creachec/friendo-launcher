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
        })
    }

    pub fn upsert_game(&self, game: &GameRecord) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        // Preserve user customizations (play_time_ms, favorite, hidden, art overrides) when rescanning
        let existing_json: Option<String> = conn
            .query_row(
                "SELECT payload_json FROM games WHERE id = ?1 OR (provider = ?2 AND provider_game_id = ?3)",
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
                merged.added_at = old.added_at;
            }
        }

        let payload = serde_json::to_string(&merged)?;
        conn.execute(
            "INSERT INTO games (id, provider, provider_game_id, platform_id, title, sort_key, play_time_ms, last_played_at, favorite, hidden, payload_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
               platform_id = excluded.platform_id,
               title = excluded.title,
               sort_key = excluded.sort_key,
               play_time_ms = excluded.play_time_ms,
               last_played_at = excluded.last_played_at,
               favorite = excluded.favorite,
               hidden = excluded.hidden,
               payload_json = excluded.payload_json",
            params![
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
            ],
        )?;
        Ok(())
    }

    pub fn save_game_exact(&self, game: &GameRecord) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let payload = serde_json::to_string(game)?;
        conn.execute(
            "INSERT INTO games (id, provider, provider_game_id, platform_id, title, sort_key, play_time_ms, last_played_at, favorite, hidden, payload_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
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
        let conn = self.conn.lock().unwrap();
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
        let conn = self.conn.lock().unwrap();
        let raw: Option<String> = conn
            .query_row("SELECT payload_json FROM games WHERE id = ?1", params![id], |r| r.get(0))
            .optional()?;
        match raw {
            Some(s) => Ok(Some(serde_json::from_str(&s)?)),
            None => Ok(None),
        }
    }

    pub fn record_session(&self, recap: &SessionRecap) -> Result<()> {
        let conn = self.conn.lock().unwrap();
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
        let conn = self.conn.lock().unwrap();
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

    pub fn upsert_achievements(&self, game_id: &str, items: &[AchievementRecord]) -> Result<()> {
        let conn = self.conn.lock().unwrap();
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
        let conn = self.conn.lock().unwrap();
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
        let conn = self.conn.lock().unwrap();
        let raw: Option<String> = conn
            .query_row("SELECT value_json FROM kv_store WHERE key = ?1", params![key], |r| r.get(0))
            .optional()?;
        match raw {
            Some(s) => Ok(Some(serde_json::from_str(&s)?)),
            None => Ok(None),
        }
    }

    pub fn set_kv<T: serde::Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let conn = self.conn.lock().unwrap();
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
        let conn = self.conn.lock().unwrap();
        let json = serde_json::to_string(notif)?;
        conn.execute(
            "INSERT OR REPLACE INTO notifications (id, timestamp, read, payload_json) VALUES (?1, ?2, ?3, ?4)",
            params![notif.id, notif.timestamp, notif.read as i32, json],
        )?;
        Ok(())
    }

    pub fn list_notifications(&self, limit: usize) -> Result<Vec<DashNotification>> {
        let conn = self.conn.lock().unwrap();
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
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, payload_json FROM notifications WHERE read = 0")?;
        let rows: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .flatten()
            .collect();
        drop(stmt);
        for (id, raw) in rows {
            if let Ok(mut n) = serde_json::from_str::<DashNotification>(&raw) {
                n.read = true;
                let updated = serde_json::to_string(&n)?;
                conn.execute(
                    "UPDATE notifications SET read = 1, payload_json = ?1 WHERE id = ?2",
                    params![updated, id],
                )?;
            }
        }
        Ok(())
    }

    /// Deletes notifications: the given ids, or every read one when `ids` is None.
    /// A notification is shown until it is read, then it goes away.
    pub fn delete_notifications(&self, ids: Option<&[String]>) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        let n = match ids {
            None => conn.execute("DELETE FROM notifications WHERE read = 1", [])?,
            Some(list) => {
                let mut total = 0;
                for id in list {
                    total += conn.execute("DELETE FROM notifications WHERE id = ?1", params![id])?;
                }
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
        let conn = self.conn.lock().unwrap();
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
}
