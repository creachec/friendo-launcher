use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

const BACKUP_DIRS: &[&str] = &["themes", "captures", "custom_art"];
const DB_FILENAME: &str = "friendo_launcher.db";
const MANIFEST_FILENAME: &str = "backup_manifest.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSummary {
    pub zip_path: String,
    pub files_count: usize,
    pub total_bytes: u64,
    pub created_at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct BackupManifest {
    app: String,
    version: String,
    created_at: i64,
    files_count: usize,
}

/// Exports `friendo_launcher.db`, `themes/`, `captures/`, and `custom_art/`
/// into a single timestamped ZIP backup archive.
/// Name the restored database waits under until the next start (the live file
/// cannot be swapped while SQLite has it open).
pub const PENDING_RESTORE: &str = "friendo_launcher.db.restore";

/// `db_snapshot`: a consistent copy of the database (`VACUUM INTO`), used in
/// place of the live file, whose recent writes may still sit in the WAL.
pub fn export_backup_zip(
    app_data_dir: &Path,
    destination_zip: Option<&Path>,
    db_snapshot: Option<&Path>,
) -> Result<BackupSummary> {
    let ts_label = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let out_path: PathBuf = match destination_zip {
        Some(p) => p.to_path_buf(),
        None => {
            let dir = app_data_dir.join("backups");
            std::fs::create_dir_all(&dir)?;
            dir.join(format!("friendo_backup_{ts_label}.zip"))
        }
    };

    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let file = std::fs::File::create(&out_path)
        .with_context(|| format!("falha ao criar arquivo de backup {}", out_path.display()))?;
    let mut writer = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let mut files_count = 0usize;
    let mut total_bytes = 0u64;

    // 1. SQLite database: the consistent snapshot when given, else the file
    //    with its WAL/SHM.
    let db_files: Vec<(String, PathBuf)> = match db_snapshot {
        Some(snap) => vec![(DB_FILENAME.to_string(), snap.to_path_buf())],
        None => [DB_FILENAME, "friendo_launcher.db-wal", "friendo_launcher.db-shm"]
            .iter()
            .map(|n| (n.to_string(), app_data_dir.join(n)))
            .collect(),
    };
    for (name, p) in db_files {
        if p.is_file() {
            let bytes = std::fs::read(&p)?;
            writer.start_file(name.as_str(), opts)?;
            writer.write_all(&bytes)?;
            files_count += 1;
            total_bytes += bytes.len() as u64;
        }
    }

    // 2. themes/, captures/, custom_art/
    for dir_name in BACKUP_DIRS {
        let sub_dir = app_data_dir.join(dir_name);
        if !sub_dir.exists() {
            continue;
        }
        for entry in WalkDir::new(&sub_dir).follow_links(false).into_iter().flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let rel = path.strip_prefix(app_data_dir)?;
            let archive_name = rel.to_string_lossy().replace('\\', "/");
            let bytes = std::fs::read(path)?;
            writer.start_file(&archive_name, opts)?;
            writer.write_all(&bytes)?;
            files_count += 1;
            total_bytes += bytes.len() as u64;
        }
    }

    // 3. Manifest
    let created_at = chrono::Utc::now().timestamp_millis();
    let manifest = BackupManifest {
        app: "Friendo Launcher".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        created_at,
        files_count,
    };
    let manifest_json = serde_json::to_vec_pretty(&manifest)?;
    writer.start_file(MANIFEST_FILENAME, opts)?;
    writer.write_all(&manifest_json)?;
    writer.finish()?;

    Ok(BackupSummary {
        zip_path: out_path.to_string_lossy().to_string(),
        files_count,
        total_bytes,
        created_at,
    })
}

/// Restores a Friendo Launcher backup ZIP into `app_data_dir` with strict Zip-Slip
/// and root-entry allowlist validation (`friendo_launcher.db`, `themes/`, `captures/`, `custom_art/`).
pub fn restore_backup_zip(zip_path: &Path, app_data_dir: &Path) -> Result<BackupSummary> {
    if !zip_path.is_file() {
        bail!("arquivo de backup não encontrado: {}", zip_path.display());
    }
    std::fs::create_dir_all(app_data_dir)?;

    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file).context("ZIP de backup inválido")?;

    // The database is checked before anything is written: a zip with a broken
    // or fake database is refused whole.
    let pending = app_data_dir.join(PENDING_RESTORE);
    let staging = app_data_dir.join(format!("{PENDING_RESTORE}.tmp"));
    let db_bytes = match archive.by_name(DB_FILENAME) {
        Ok(mut entry) if entry.is_file() => {
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            Some(buf)
        }
        _ => None,
    };
    if let Some(bytes) = &db_bytes {
        std::fs::write(&staging, bytes)?;
        if !crate::db::is_valid_sqlite(&staging) {
            let _ = std::fs::remove_file(&staging);
            bail!("O banco de dados deste backup está danificado ou não é do Friendo Launcher. Nada foi restaurado.");
        }
    }

    let mut files_count = 0usize;
    let mut total_bytes = 0u64;
    if let Some(bytes) = &db_bytes {
        let _ = std::fs::remove_file(&pending);
        std::fs::rename(&staging, &pending)?;
        files_count += 1;
        total_bytes += bytes.len() as u64;
    }

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue; // Reject path traversal
        };

        let first_component = rel_path
            .components()
            .next()
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .unwrap_or_default();

        let allowed = first_component == DB_FILENAME
            || first_component == "friendo_launcher.db-wal"
            || first_component == "friendo_launcher.db-shm"
            || BACKUP_DIRS.contains(&first_component.as_str());

        if !allowed {
            continue;
        }

        // WAL/SHM of an old-style backup belong to a different database file.
        if first_component.ends_with("-wal") || first_component.ends_with("-shm") {
            continue;
        }
        // The database was handled above (applied on the next start, see `Database::open`).
        if first_component == DB_FILENAME {
            continue;
        }
        let target = app_data_dir.join(&rel_path);
        if entry.is_dir() {
            let _ = std::fs::create_dir_all(&target);
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
        std::fs::write(&target, &buf)?;
        files_count += 1;
        total_bytes += buf.len() as u64;
    }

    Ok(BackupSummary {
        zip_path: zip_path.to_string_lossy().to_string(),
        files_count,
        total_bytes,
        created_at: chrono::Utc::now().timestamp_millis(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_zip_export_and_restore_round_trip() {
        let src = std::env::temp_dir().join(format!("friendo_bkp_src_{}", uuid::Uuid::new_v4()));
        let dst = std::env::temp_dir().join(format!("friendo_bkp_dst_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(src.join("themes").join("my_theme")).unwrap();
        std::fs::create_dir_all(src.join("captures")).unwrap();
        std::fs::create_dir_all(src.join("custom_art")).unwrap();

        // A fake database: the whole zip is refused and nothing is written.
        std::fs::write(src.join("friendo_launcher.db"), b"SQLITE_BYTES_123").unwrap();
        std::fs::write(src.join("themes").join("my_theme").join("theme.json"), b"{\"id\":\"t1\"}").unwrap();
        std::fs::write(src.join("captures").join("shot1.png"), b"PNG123").unwrap();
        std::fs::write(src.join("custom_art").join("box.jpg"), b"JPG456").unwrap();

        let bad_zip = src.join("bad.zip");
        export_backup_zip(&src, Some(&bad_zip), None).unwrap();
        let err = restore_backup_zip(&bad_zip, &dst).unwrap_err();
        assert!(err.to_string().contains("danificado"), "{err}");
        assert!(!dst.join(PENDING_RESTORE).exists());
        assert!(!dst.join("themes").exists(), "nothing restored from a refused zip");

        // A real SQLite database.
        std::fs::remove_file(src.join("friendo_launcher.db")).unwrap();
        {
            let c = rusqlite::Connection::open(src.join("friendo_launcher.db")).unwrap();
            c.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (42);").unwrap();
        }
        let db_bytes = std::fs::read(src.join("friendo_launcher.db")).unwrap();
        let zip_out = src.join("export.zip");
        let exp = export_backup_zip(&src, Some(&zip_out), None).unwrap();
        assert_eq!(exp.files_count, 4);
        assert!(zip_out.is_file());

        let rest = restore_backup_zip(&zip_out, &dst).unwrap();
        assert_eq!(rest.files_count, 4);
        // The database waits beside the live one until the next start.
        assert_eq!(std::fs::read(dst.join(PENDING_RESTORE)).unwrap(), db_bytes);
        assert!(!dst.join("friendo_launcher.db").exists());
        assert_eq!(
            std::fs::read(dst.join("themes").join("my_theme").join("theme.json")).unwrap(),
            b"{\"id\":\"t1\"}"
        );
        assert_eq!(std::fs::read(dst.join("captures").join("shot1.png")).unwrap(), b"PNG123");
        assert_eq!(std::fs::read(dst.join("custom_art").join("box.jpg")).unwrap(), b"JPG456");

        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    /// Real database in WAL mode: the backup carries the latest writes and the
    /// restore replaces the database on the next open.
    #[test]
    fn wal_database_backup_is_consistent_and_restores_on_next_open() {
        use crate::db::Database;
        let src = std::env::temp_dir().join(format!("friendo_bkp_wal_{}", uuid::Uuid::new_v4()));
        let dst = std::env::temp_dir().join(format!("friendo_bkp_wal_dst_{}", uuid::Uuid::new_v4()));
        let db = Database::open(&src).unwrap();
        db.set_kv("marker", &"antes-do-backup".to_string()).unwrap();

        let snap = src.join("snap.db");
        db.snapshot_to(&snap).unwrap();
        let zip_out = src.join("export.zip");
        export_backup_zip(&src, Some(&zip_out), Some(&snap)).unwrap();

        // Restore into another folder that already has its own database.
        let other = Database::open(&dst).unwrap();
        other.set_kv("marker", &"outro".to_string()).unwrap();
        drop(other);
        restore_backup_zip(&zip_out, &dst).unwrap();
        let reopened = Database::open(&dst).unwrap();
        assert_eq!(reopened.get_kv::<String>("marker").unwrap().as_deref(), Some("antes-do-backup"));
        assert!(!dst.join(PENDING_RESTORE).exists());

        drop(reopened);
        drop(db);
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    /// A pending file that is not a database never replaces the real one.
    #[test]
    fn startup_keeps_the_database_when_the_pending_restore_is_broken() {
        use crate::db::Database;
        let dir = std::env::temp_dir().join(format!("friendo_bkp_bad_{}", uuid::Uuid::new_v4()));
        let db = Database::open(&dir).unwrap();
        db.set_kv("marker", &"original".to_string()).unwrap();
        drop(db);
        std::fs::write(dir.join(PENDING_RESTORE), b"not a database").unwrap();
        let reopened = Database::open(&dir).expect("starts with the original database");
        assert_eq!(reopened.get_kv::<String>("marker").unwrap().as_deref(), Some("original"));
        assert!(!dir.join(PENDING_RESTORE).exists());
        drop(reopened);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
