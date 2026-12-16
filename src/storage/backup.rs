use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rusqlite::{Connection, OpenFlags, TransactionBehavior, backup::Backup};
use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::platform;

use super::dirs::StoragePaths;
use super::schema::{
    LIBRARY_MIGRATION_STEPS, LIBRARY_SCHEMA_VERSION, migrate_library_to, now_unix,
};

pub const BACKUP_FORMAT: &str = "yt-rs-backup";
pub const BACKUP_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupMeta {
    pub format: String,
    pub version: u32,
    pub schema_version: i32,
    pub created_at: i64,
    pub app_version: String,
    pub library_bytes: u64,
    pub profile_count: i64,
    pub auto_created: bool,
    pub includes_private_history_warning: bool,
}

#[derive(Debug, Clone)]
pub struct BackupSummary {
    pub file_name: String,
    pub path: PathBuf,
    pub created_at: i64,
    pub schema_version: i32,
    pub bytes: u64,
    pub auto_created: bool,
}

pub fn create_backup(
    lib: &Connection,
    paths: &StoragePaths,
    tag: &str,
    auto_created: bool,
    retention: usize,
) -> Result<BackupSummary, AppError> {
    platform::create_private_dir(&paths.backups_dir)
        .map_err(|e| AppError::Storage(format!("create backups dir: {e}")))?;

    let now = now_unix();
    let safe_tag: String = tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(24)
        .collect();
    let safe_tag = if safe_tag.is_empty() {
        "manual".to_owned()
    } else {
        safe_tag
    };

    let unique = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |time| time.subsec_nanos());
    let stem = format!("yt_rs_{safe_tag}_{now}_{}_{unique}", std::process::id());
    let file_name = format!("{stem}.ytdb");
    let final_path = paths.backups_dir.join(&file_name);
    let tmp_path = paths.backups_dir.join(format!("{stem}.ytdb.tmp"));
    let meta_path = paths.backups_dir.join(format!("{stem}.meta.json"));

    let _ = fs::remove_file(&tmp_path);
    {
        let mut dst = Connection::open(&tmp_path)
            .map_err(|e| AppError::Storage(format!("open backup target: {e}")))?;
        let backup = Backup::new(lib, &mut dst)
            .map_err(|e| AppError::Storage(format!("init sqlite backup: {e}")))?;
        backup
            .run_to_completion(256, Duration::from_millis(2), None)
            .map_err(|e| AppError::Storage(format!("run sqlite backup: {e}")))?;
    }

    let schema_version = match validate_backup_file(&tmp_path) {
        Ok(ver) => ver,
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(e);
        }
    };
    let _ = platform::restrict_file_permissions(&tmp_path);

    if let Err(e) = fs::rename(&tmp_path, &final_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(AppError::Storage(format!("finalize backup file: {e}")));
    }

    let library_bytes = fs::metadata(&final_path).map_or(0, |m| m.len());
    let profile_count: i64 = lib
        .query_row("SELECT COUNT(*) FROM profiles", [], |r| r.get(0))
        .unwrap_or(1);
    let meta = BackupMeta {
        format: BACKUP_FORMAT.to_owned(),
        version: BACKUP_VERSION,
        schema_version,
        created_at: now,
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        library_bytes,
        profile_count,
        auto_created,
        includes_private_history_warning: true,
    };
    if let Ok(json) = serde_json::to_vec_pretty(&meta) {
        let _ = platform::write_atomic(&meta_path, &json);
    }

    prune_backups(&paths.backups_dir, retention.max(1));

    Ok(BackupSummary {
        file_name,
        path: final_path,
        created_at: now,
        schema_version,
        bytes: library_bytes,
        auto_created,
    })
}

pub fn validate_backup_file(path: &Path) -> Result<i32, AppError> {
    let meta =
        fs::metadata(path).map_err(|e| AppError::Storage(format!("backup file missing: {e}")))?;
    if meta.len() == 0 {
        return Err(AppError::Storage("backup file is empty".into()));
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| AppError::Storage(format!("invalid backup database: {e}")))?;

    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .map_err(|e| AppError::Storage(format!("backup integrity check failed: {e}")))?;
    if !integrity.eq_ignore_ascii_case("ok") {
        return Err(AppError::Storage(format!(
            "backup integrity check returned: {integrity}"
        )));
    }

    let required = [
        "profiles",
        "watch_history",
        "playback_resume",
        "search_history",
        "subscription_feed",
        "subscriptions",
        "collections",
        "collection_items",
    ];
    for tbl in required {
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [tbl],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if exists == 0 {
            return Err(AppError::Storage(format!(
                "backup database missing required table '{tbl}'"
            )));
        }
    }

    let version: i32 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .map_err(|e| AppError::Storage(format!("read backup schema version: {e}")))?;
    if !(1..=LIBRARY_SCHEMA_VERSION).contains(&version) {
        return Err(AppError::Storage(format!(
            "unsupported backup schema version {version}"
        )));
    }
    let profile_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM profiles", [], |r| r.get(0))
        .map_err(|e| AppError::Storage(format!("read backup profiles: {e}")))?;
    let broken_references: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
            [],
            |r| r.get(0),
        )
        .map_err(|e| AppError::Storage(format!("validate backup references: {e}")))?;
    if profile_count == 0 || broken_references {
        return Err(AppError::Storage(
            "backup has missing profiles or invalid references".into(),
        ));
    }
    Ok(version)
}

pub fn restore_from_backup(
    active_lib: &mut Connection,
    paths: &StoragePaths,
    backup_path: &Path,
    retention: usize,
) -> Result<(), AppError> {
    // Validate first before touching either backups or live DB.
    let backup_ver = validate_backup_file(backup_path)?;

    // Safety pre-restore snapshot so restore mistakes or mid-restore failures are reversible.
    // Retain the selected source until copying is complete, even at retention = 1.
    let prerestore = create_backup(
        active_lib,
        paths,
        "prerestore",
        true,
        retention
            .saturating_add(1)
            .max(list_backups(&paths.backups_dir).len() + 1),
    )?;

    let apply_restore = (|| -> Result<(), AppError> {
        {
            let src = Connection::open_with_flags(
                backup_path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )
            .map_err(|e| AppError::Storage(format!("open validated backup: {e}")))?;
            let backup = Backup::new(&src, active_lib)
                .map_err(|e| AppError::Storage(format!("init restore backup: {e}")))?;
            backup
                .run_to_completion(256, Duration::from_millis(2), None)
                .map_err(|e| AppError::Storage(format!("restore backup data: {e}")))?;
        }

        if backup_ver < LIBRARY_SCHEMA_VERSION {
            migrate_library_to(
                active_lib,
                LIBRARY_SCHEMA_VERSION,
                None,
                LIBRARY_MIGRATION_STEPS,
            )?;
        }

        // Ensure foreign keys & integrity remain valid on restored DB.
        let tx = active_lib
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| AppError::Storage(format!("verify restored tx: {e}")))?;
        let profiles: i64 = tx
            .query_row("SELECT COUNT(*) FROM profiles", [], |r| r.get(0))
            .unwrap_or(0);
        if profiles == 0 {
            return Err(AppError::Storage(
                "restored database contains no profiles".into(),
            ));
        }
        tx.commit()
            .map_err(|e| AppError::Storage(format!("commit restore verify: {e}")))?;
        Ok(())
    })();

    if let Err(err) = apply_restore {
        // Best-effort rollback from the pre-restore snapshot if copying/migrating left partial state.
        if let Ok(src) = Connection::open_with_flags(
            &prerestore.path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) && let Ok(rb) = Backup::new(&src, active_lib)
        {
            let _ = rb.run_to_completion(256, Duration::from_millis(2), None);
        }
        return Err(err);
    }

    prune_backups(&paths.backups_dir, retention.max(1));
    Ok(())
}

pub fn list_backups(backups_dir: &Path) -> Vec<BackupSummary> {
    let Ok(rd) = fs::read_dir(backups_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let path = ent.path();
        if path.extension().and_then(|s| s.to_str()) != Some("ytdb") {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|s| s.to_str()).map(str::to_owned) else {
            continue;
        };
        let bytes = ent.metadata().map_or(0, |m| m.len());
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("backup");
        let meta_path = backups_dir.join(format!("{stem}.meta.json"));
        let meta = fs::read(&meta_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<BackupMeta>(&b).ok());
        let created_at = meta.as_ref().map_or(0, |m| m.created_at);
        let schema_version = meta
            .as_ref()
            .map_or(LIBRARY_SCHEMA_VERSION, |m| m.schema_version);
        let auto_created = meta.as_ref().is_some_and(|m| m.auto_created);
        out.push(BackupSummary {
            file_name,
            path,
            created_at,
            schema_version,
            bytes,
            auto_created,
        });
    }
    out.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.file_name.cmp(&a.file_name))
    });
    out
}

pub fn delete_backup(backups_dir: &Path, file_name: &str) -> Result<(), AppError> {
    if file_name.is_empty()
        || file_name.contains(['/', '\\', '\0'])
        || file_name.contains("..")
        || !file_name.ends_with(".ytdb")
    {
        return Err(AppError::Storage("invalid backup filename".into()));
    }
    let path = backups_dir.join(file_name);
    let _ = fs::remove_file(&path);
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        let _ = fs::remove_file(backups_dir.join(format!("{stem}.meta.json")));
    }
    Ok(())
}

fn prune_backups(backups_dir: &Path, retention: usize) {
    let entries = list_backups(backups_dir);
    if entries.len() <= retention {
        return;
    }
    for extra in entries.into_iter().skip(retention) {
        let _ = delete_backup(backups_dir, &extra.file_name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::repo_library;
    use crate::storage::schema::open_library_db;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let p =
                std::env::temp_dir().join(format!("yt_rs_bkp_{tag}_{}_{n}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn creates_validates_restores_and_rejects_corrupt_backups() {
        let dir = TempDir::new("cycle");
        let paths = StoragePaths::for_root(&dir.0);
        paths.ensure_dirs().unwrap();
        let mut lib = open_library_db(&paths.library_db_path(), Some(&paths.backups_dir)).unwrap();

        let pl_id = repo_library::create_playlist(&lib, 1, "Before Backup").unwrap();
        repo_library::add_item_to_collection(
            &mut lib,
            pl_id,
            "dQw4w9WgXcQ",
            "Test",
            "Chan",
            "3:33",
            "",
        )
        .unwrap();

        let summary = create_backup(&lib, &paths, "manual", false, 5).unwrap();
        assert!(summary.path.exists());
        assert!(!list_backups(&paths.backups_dir).is_empty());

        // Mutate live DB after backup.
        repo_library::create_playlist(&lib, 1, "Temporary Playlist").unwrap();
        assert_eq!(repo_library::list_collections(&lib, 1).unwrap().len(), 4);

        // Corrupt backup must be rejected WITHOUT altering healthy live DB.
        let bad_path = paths.backups_dir.join("bad.ytdb");
        fs::write(&bad_path, b"corrupted garbage").unwrap();
        assert!(restore_from_backup(&mut lib, &paths, &bad_path, 5).is_err());
        assert_eq!(repo_library::list_collections(&lib, 1).unwrap().len(), 4);

        // Restoring valid backup restores exact state before "Temporary Playlist".
        restore_from_backup(&mut lib, &paths, &summary.path, 1).unwrap();
        assert_eq!(list_backups(&paths.backups_dir).len(), 1);
        let restored = repo_library::list_collections(&lib, 1).unwrap();
        assert_eq!(restored.len(), 3);
        assert!(restored.iter().any(|c| c.name == "Before Backup"));
    }

    #[test]
    fn enforces_backup_retention_and_rejects_path_traversal() {
        let dir = TempDir::new("ret");
        let paths = StoragePaths::for_root(&dir.0);
        paths.ensure_dirs().unwrap();
        let lib = open_library_db(&paths.library_db_path(), Some(&paths.backups_dir)).unwrap();

        for i in 0..5 {
            let _ = create_backup(&lib, &paths, &format!("snap{i}"), true, 3).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(list_backups(&paths.backups_dir).len() <= 3);
        assert!(delete_backup(&paths.backups_dir, "../escape.ytdb").is_err());
    }

    #[test]
    fn restores_v1_backup_and_runs_v2_migration_cleanly() {
        let dir = TempDir::new("v1-restore");
        let paths = StoragePaths::for_root(&dir.0);
        paths.ensure_dirs().unwrap();
        let mut live = open_library_db(&paths.library_db_path(), None).unwrap();

        let v1_path = paths.backups_dir.join("legacy_v1.ytdb");
        {
            let mut v1 = Connection::open(&v1_path).unwrap();
            migrate_library_to(&mut v1, 1, None, LIBRARY_MIGRATION_STEPS).unwrap();
            let now = now_unix();
            v1.execute(
                "INSERT INTO profiles (name, created_at, updated_at) VALUES ('Default', ?1, ?1)",
                [now],
            )
            .unwrap();
            v1.execute(
                "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at) VALUES (1, '5C_HPTJg5ek', 'Legacy Entry', ?1)",
                [now],
            )
            .unwrap();
        }

        restore_from_backup(&mut live, &paths, &v1_path, 5).unwrap();
        let ver: i32 = live
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, LIBRARY_SCHEMA_VERSION);
        let settings = repo_library::load_profile_settings(&live, 1).unwrap();
        assert!(settings.persist_queue);
        let hist = repo_library::query_history(&live, 1, "", 10, 0).unwrap();
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].title, "Legacy Entry");
    }
}
