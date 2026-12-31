use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, TransactionBehavior};

use crate::error::AppError;

pub const LIBRARY_SCHEMA_VERSION: i32 = 5;
pub const CACHE_SCHEMA_VERSION: i32 = 1;

const LIBRARY_V1_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS profiles (
    id                      INTEGER PRIMARY KEY AUTOINCREMENT,
    name                    TEXT    NOT NULL COLLATE NOCASE UNIQUE,
    created_at              INTEGER NOT NULL,
    updated_at              INTEGER NOT NULL,
    volume                  REAL    NOT NULL DEFAULT 100.0,
    muted                   INTEGER NOT NULL DEFAULT 0,
    speed                   REAL    NOT NULL DEFAULT 1.0,
    quality_mode            TEXT    NOT NULL DEFAULT 'auto',
    max_auto_height         INTEGER NULL,
    preferred_codec         TEXT    NULL,
    hwdec_enabled           INTEGER NOT NULL DEFAULT 1,
    audio_lang              TEXT    NULL,
    captions_enabled        INTEGER NOT NULL DEFAULT 0,
    caption_lang            TEXT    NULL,
    sponsor_skip            INTEGER NOT NULL DEFAULT 1,
    buffer_profile          TEXT    NOT NULL DEFAULT 'balanced',
    power_mode              TEXT    NOT NULL DEFAULT 'balanced',
    background_playback     INTEGER NOT NULL DEFAULT 1,
    tone_mapping            TEXT    NOT NULL DEFAULT 'hable',
    interpolation           INTEGER NOT NULL DEFAULT 0,
    loudnorm                INTEGER NOT NULL DEFAULT 0,
    autoplay_next           INTEGER NOT NULL DEFAULT 0,
    loop_enabled            INTEGER NOT NULL DEFAULT 0,
    record_watch_history    INTEGER NOT NULL DEFAULT 1,
    record_search_history   INTEGER NOT NULL DEFAULT 1,
    auto_resume             INTEGER NOT NULL DEFAULT 1,
    history_retention_days  INTEGER NULL,
    search_history_limit    INTEGER NOT NULL DEFAULT 100,
    private_mode            INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS watch_history (
    profile_id       INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    video_id         TEXT    NOT NULL,
    channel_id       TEXT    NOT NULL DEFAULT '',
    title            TEXT    NOT NULL,
    channel_name     TEXT    NOT NULL DEFAULT '',
    thumb_url        TEXT    NOT NULL DEFAULT '',
    duration_secs    REAL    NOT NULL DEFAULT 0.0,
    position_secs    REAL    NOT NULL DEFAULT 0.0,
    progress         REAL    NOT NULL DEFAULT 0.0,
    completed        INTEGER NOT NULL DEFAULT 0,
    last_watched_at  INTEGER NOT NULL,
    watch_count      INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (profile_id, video_id)
);
CREATE INDEX IF NOT EXISTS idx_history_profile_recent
    ON watch_history(profile_id, last_watched_at DESC);
CREATE INDEX IF NOT EXISTS idx_history_profile_title
    ON watch_history(profile_id, title COLLATE NOCASE);

CREATE TABLE IF NOT EXISTS playback_resume (
    profile_id     INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    video_id       TEXT    NOT NULL,
    position_secs  REAL    NOT NULL,
    duration_secs  REAL    NOT NULL,
    completed      INTEGER NOT NULL DEFAULT 0,
    updated_at     INTEGER NOT NULL,
    PRIMARY KEY (profile_id, video_id)
);
CREATE INDEX IF NOT EXISTS idx_resume_updated
    ON playback_resume(profile_id, updated_at DESC);

CREATE TABLE IF NOT EXISTS subscriptions (
    profile_id       INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    channel_id       TEXT    NOT NULL,
    channel_name     TEXT    NOT NULL,
    avatar_url       TEXT    NOT NULL DEFAULT '',
    handle           TEXT    NOT NULL DEFAULT '',
    group_name       TEXT    NOT NULL DEFAULT '',
    subscribed_at    INTEGER NOT NULL,
    last_checked_at  INTEGER NOT NULL DEFAULT 0,
    latest_video_id  TEXT    NULL,
    latest_title     TEXT    NULL,
    PRIMARY KEY (profile_id, channel_id)
);
CREATE INDEX IF NOT EXISTS idx_subs_profile_name
    ON subscriptions(profile_id, channel_name COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS idx_subs_profile_recent
    ON subscriptions(profile_id, subscribed_at DESC);

CREATE TABLE IF NOT EXISTS subscription_feed (
    profile_id     INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    video_id       TEXT    NOT NULL,
    channel_id     TEXT    NOT NULL,
    title          TEXT    NOT NULL,
    channel_name   TEXT    NOT NULL,
    meta           TEXT    NOT NULL DEFAULT '',
    duration       TEXT    NOT NULL DEFAULT '',
    thumb_url      TEXT    NOT NULL DEFAULT '',
    discovered_at  INTEGER NOT NULL,
    PRIMARY KEY (profile_id, video_id),
    FOREIGN KEY (profile_id, channel_id)
        REFERENCES subscriptions(profile_id, channel_id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_subfeed_recent
    ON subscription_feed(profile_id, discovered_at DESC);

CREATE TABLE IF NOT EXISTS collections (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id  INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    kind        TEXT    NOT NULL CHECK(kind IN ('playlist', 'watch_later', 'favorites')),
    name        TEXT    NOT NULL COLLATE NOCASE,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    UNIQUE (profile_id, kind, name)
);

CREATE TABLE IF NOT EXISTS collection_items (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    collection_id  INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    video_id       TEXT    NOT NULL,
    position       INTEGER NOT NULL,
    title          TEXT    NOT NULL DEFAULT '',
    channel_name   TEXT    NOT NULL DEFAULT '',
    duration       TEXT    NOT NULL DEFAULT '',
    thumb_url      TEXT    NOT NULL DEFAULT '',
    added_at       INTEGER NOT NULL,
    UNIQUE (collection_id, video_id)
);
CREATE INDEX IF NOT EXISTS idx_coll_items_order
    ON collection_items(collection_id, position ASC);

CREATE TABLE IF NOT EXISTS search_history (
    profile_id   INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    query        TEXT    NOT NULL,
    searched_at  INTEGER NOT NULL,
    PRIMARY KEY (profile_id, query)
);
CREATE INDEX IF NOT EXISTS idx_search_recent
    ON search_history(profile_id, searched_at DESC);
"#;

const LIBRARY_V2_SQL: &str = r#"
ALTER TABLE profiles ADD COLUMN persist_queue INTEGER NOT NULL DEFAULT 1;
ALTER TABLE profiles ADD COLUMN autoplay_policy TEXT NOT NULL DEFAULT 'queue';
ALTER TABLE profiles ADD COLUMN sub_font_scale REAL NOT NULL DEFAULT 1.0;
ALTER TABLE profiles ADD COLUMN sub_bottom_margin REAL NOT NULL DEFAULT 20.0;
ALTER TABLE profiles ADD COLUMN sub_bg_alpha INTEGER NOT NULL DEFAULT 205;
ALTER TABLE profiles ADD COLUMN ryd_enabled INTEGER NOT NULL DEFAULT 0;
ALTER TABLE profiles ADD COLUMN dearrow_enabled INTEGER NOT NULL DEFAULT 0;
ALTER TABLE profiles ADD COLUMN sb_categories TEXT NOT NULL DEFAULT 'sponsor,selfpromo,intro,outro';
ALTER TABLE profiles ADD COLUMN sb_excluded_channels TEXT NOT NULL DEFAULT '[]';
ALTER TABLE profiles ADD COLUMN hide_shorts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE profiles ADD COLUMN hide_watched INTEGER NOT NULL DEFAULT 0;
ALTER TABLE profiles ADD COLUMN hide_upcoming INTEGER NOT NULL DEFAULT 0;
ALTER TABLE profiles ADD COLUMN blocked_channels TEXT NOT NULL DEFAULT '[]';
ALTER TABLE profiles ADD COLUMN blocked_keywords TEXT NOT NULL DEFAULT '[]';
ALTER TABLE profiles ADD COLUMN queue_active_idx INTEGER NULL;
ALTER TABLE profiles ADD COLUMN queue_repeat_mode TEXT NOT NULL DEFAULT 'off';

CREATE TABLE IF NOT EXISTS playback_queue (
    profile_id   INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    position     INTEGER NOT NULL,
    video_id     TEXT    NOT NULL,
    title        TEXT    NOT NULL DEFAULT '',
    channel_name TEXT    NOT NULL DEFAULT '',
    duration     TEXT    NOT NULL DEFAULT '',
    thumb_url    TEXT    NOT NULL DEFAULT '',
    manual       INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (profile_id, position)
);
"#;

const LIBRARY_V3_SQL: &str = r#"
ALTER TABLE profiles ADD COLUMN shorts_quality_mode TEXT NOT NULL DEFAULT 'auto';
UPDATE profiles SET shorts_quality_mode = quality_mode;
"#;

/// Download manager backend: persistent download records (queue +
/// history). Files live in per-profile directories under the managed
/// downloads root; the engine rebuilds its plan from these rows after an
/// application restart.
const LIBRARY_V4_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS downloads (
    download_id        INTEGER PRIMARY KEY,
    profile_id         INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    video_id           TEXT    NOT NULL,
    title              TEXT    NOT NULL DEFAULT '',
    channel_name       TEXT    NOT NULL DEFAULT '',
    thumb_url          TEXT    NOT NULL DEFAULT '',
    kind               TEXT    NOT NULL,
    status             TEXT    NOT NULL,
    destination_kind   TEXT    NOT NULL,
    tier               INTEGER NOT NULL DEFAULT 0,
    fps                INTEGER NULL,
    audio_lang         TEXT    NULL,
    quality_label      TEXT    NOT NULL DEFAULT '',
    video_itag         INTEGER NULL,
    audio_itag         INTEGER NULL,
    total_bytes        INTEGER NULL,
    downloaded_bytes   INTEGER NOT NULL DEFAULT 0,
    external_dir       TEXT    NULL,
    external_file_name TEXT    NULL,
    error_kind         TEXT    NULL,
    error_detail       TEXT    NULL,
    retryable          INTEGER NOT NULL DEFAULT 0,
    merge_note         TEXT    NULL,
    local_paths_json   TEXT    NULL,
    created_at         INTEGER NOT NULL,
    updated_at         INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_downloads_recent
    ON downloads(profile_id, updated_at DESC);
"#;

/// D2B download fixes: remember the last successfully used external
/// download destination folder per profile (empty = none remembered),
/// so subsequent external downloads prefill it instead of forcing the
/// user to re-pick the folder every time.
const LIBRARY_V5_SQL: &str = r#"
ALTER TABLE profiles ADD COLUMN downloads_external_dir TEXT NOT NULL DEFAULT '';
"#;

pub const LIBRARY_MIGRATION_STEPS: &[(i32, &str)] = &[
    (1, LIBRARY_V1_SQL),
    (2, LIBRARY_V2_SQL),
    (3, LIBRARY_V3_SQL),
    (4, LIBRARY_V4_SQL),
    (5, LIBRARY_V5_SQL),
];

const CACHE_V1_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS thumb_cache_index (
    key_sha1       TEXT    PRIMARY KEY,
    url            TEXT    NOT NULL,
    mime           TEXT    NOT NULL DEFAULT '',
    byte_len       INTEGER NOT NULL,
    created_at     INTEGER NOT NULL,
    last_accessed  INTEGER NOT NULL,
    expires_at     INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_thumb_lru ON thumb_cache_index(last_accessed ASC);

CREATE TABLE IF NOT EXISTS video_meta_cache (
    video_id       TEXT    PRIMARY KEY,
    channel_id     TEXT    NOT NULL DEFAULT '',
    channel_avatar TEXT    NOT NULL DEFAULT '',
    payload_json   TEXT    NOT NULL,
    created_at     INTEGER NOT NULL,
    last_accessed  INTEGER NOT NULL,
    expires_at     INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_vmeta_lru ON video_meta_cache(last_accessed ASC);

CREATE TABLE IF NOT EXISTS feed_cache (
    cache_key      TEXT    PRIMARY KEY,
    cards_json     TEXT    NOT NULL,
    created_at     INTEGER NOT NULL,
    last_accessed  INTEGER NOT NULL,
    expires_at     INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_feed_lru ON feed_cache(last_accessed ASC);
"#;

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn configure_connection(conn: &Connection, cache_kib: i64, durable: bool) -> rusqlite::Result<()> {
    conn.busy_timeout(std::time::Duration::from_millis(5000))?;
    let sync = if durable { "FULL" } else { "OFF" };
    conn.execute_batch(&format!(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = {sync};
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -{cache_kib};"
    ))
}

fn quick_integrity_ok(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("PRAGMA quick_check(1)", [], |row| row.get::<_, String>(0))
        .map(|result| result.eq_ignore_ascii_case("ok"))
}

fn open_checked(path: &Path, cache_kib: i64, durable: bool) -> Result<Connection, AppError> {
    let open = || {
        let conn = Connection::open(path)?;
        if !quick_integrity_ok(&conn)? {
            return Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
                Some("SQLite quick check reported damaged data".into()),
            ));
        }
        configure_connection(&conn, cache_kib, durable)?;
        Ok(conn)
    };
    match open() {
        Ok(conn) => Ok(conn),
        Err(e)
            if matches!(
                e.sqlite_error_code(),
                Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
            ) =>
        {
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |time| time.as_millis());
            let mut q_os = path.as_os_str().to_os_string();
            q_os.push(format!(".corrupt-{ts}"));
            let quarantine = std::path::PathBuf::from(&q_os);
            if path.exists() {
                std::fs::rename(path, &quarantine)
                    .map_err(|e| AppError::Storage(format!("quarantine damaged database: {e}")))?;
            }
            for suffix in ["wal", "shm", "journal"] {
                let mut sidecar_os = path.as_os_str().to_os_string();
                sidecar_os.push(format!("-{suffix}"));
                let sidecar = std::path::PathBuf::from(sidecar_os);
                if sidecar.exists() {
                    let mut q_sidecar_os = q_os.clone();
                    q_sidecar_os.push(format!("-{suffix}"));
                    std::fs::rename(&sidecar, std::path::PathBuf::from(q_sidecar_os)).map_err(
                        |e| AppError::Storage(format!("quarantine database sidecar: {e}")),
                    )?;
                }
            }
            open().map_err(|e| AppError::Storage(format!("rebuild damaged database: {e}")))
        }
        Err(e) => Err(AppError::Storage(format!("open database: {e}"))),
    }
}

fn ensure_default_profile(conn: &Connection) -> Result<(), AppError> {
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM profiles", [], |r| r.get(0))
        .map_err(|e| AppError::Storage(format!("count profiles: {e}")))?;
    let ts = now_unix();
    let profile_id: i64 = if count == 0 {
        conn.execute(
            "INSERT INTO profiles (name, created_at, updated_at) VALUES (?1, ?2, ?3)",
            rusqlite::params!["Default", ts, ts],
        )
        .map_err(|e| AppError::Storage(format!("seed default profile: {e}")))?;
        conn.last_insert_rowid()
    } else {
        conn.query_row("SELECT id FROM profiles ORDER BY id ASC LIMIT 1", [], |r| {
            r.get(0)
        })
        .map_err(|e| AppError::Storage(format!("read first profile: {e}")))?
    };

    for (kind, name) in [("watch_later", "Watch Later"), ("favorites", "Favorites")] {
        conn.execute(
            "INSERT OR IGNORE INTO collections (profile_id, kind, name, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![profile_id, kind, name, ts, ts],
        )
        .map_err(|e| AppError::Storage(format!("seed {kind}: {e}")))?;
    }
    Ok(())
}

pub fn migrate_library_to(
    conn: &mut Connection,
    target_version: i32,
    pre_migration_backup_dir: Option<&Path>,
    steps: &[(i32, &str)],
) -> Result<(), AppError> {
    let cur: i32 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .map_err(|e| AppError::Storage(format!("read user_version: {e}")))?;
    if cur > target_version {
        return Err(AppError::Storage(format!(
            "database schema v{cur} is newer than supported v{target_version}"
        )));
    }
    if cur > 0
        && cur < target_version
        && let Some(bdir) = pre_migration_backup_dir
    {
        crate::platform::create_private_dir(bdir)
            .map_err(|e| AppError::Storage(format!("create pre-migration backup dir: {e}")))?;
        let pid = std::process::id();
        let ts = now_unix();
        let bak_path = bdir.join(format!("pre-migrate-v{cur}-{ts}.ytdb"));
        let tmp_path = bdir.join(format!("pre-migrate-v{cur}-{ts}-{pid}.ytdb.tmp"));
        let _ = std::fs::remove_file(&tmp_path);
        let backup_res = (|| -> Result<(), AppError> {
            let mut dst = Connection::open(&tmp_path)
                .map_err(|e| AppError::Storage(format!("open pre-migration backup: {e}")))?;
            let bk = rusqlite::backup::Backup::new(conn, &mut dst)
                .map_err(|e| AppError::Storage(format!("init pre-migration backup: {e}")))?;
            bk.run_to_completion(32, std::time::Duration::from_millis(5), None)
                .map_err(|e| AppError::Storage(format!("run pre-migration backup: {e}")))?;
            drop(bk);
            drop(dst);
            let _ = crate::platform::restrict_file_permissions(&tmp_path);
            std::fs::rename(&tmp_path, &bak_path)
                .map_err(|e| AppError::Storage(format!("finalize pre-migration backup: {e}")))
        })();
        if let Err(e) = backup_res {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e);
        }
    }
    if cur < target_version {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| AppError::Storage(format!("begin migration tx: {e}")))?;
        for &(ver, sql) in steps {
            if ver > cur && ver <= target_version {
                tx.execute_batch(sql)
                    .map_err(|e| AppError::Storage(format!("migration v{ver} failed: {e}")))?;
                tx.pragma_update(None, "user_version", ver)
                    .map_err(|e| AppError::Storage(format!("bump user_version v{ver}: {e}")))?;
            }
        }
        tx.commit()
            .map_err(|e| AppError::Storage(format!("commit migration tx: {e}")))?;
    }
    Ok(())
}

pub fn open_library_db(path: &Path, backup_dir: Option<&Path>) -> Result<Connection, AppError> {
    if let Some(parent) = path.parent() {
        crate::platform::create_private_dir(parent)
            .map_err(|e| AppError::Storage(format!("create db dir: {e}")))?;
    }
    let mut conn = open_checked(path, 8000, true)?;
    migrate_library_to(
        &mut conn,
        LIBRARY_SCHEMA_VERSION,
        backup_dir,
        LIBRARY_MIGRATION_STEPS,
    )?;
    ensure_default_profile(&conn)?;
    Ok(conn)
}

pub fn open_cache_db(path: &Path) -> Result<Connection, AppError> {
    if let Some(parent) = path.parent() {
        crate::platform::create_private_dir(parent)
            .map_err(|e| AppError::Storage(format!("create cache db dir: {e}")))?;
    }
    let mut conn = open_checked(path, 4000, false)?;
    migrate_library_to(&mut conn, CACHE_SCHEMA_VERSION, None, &[(1, CACHE_V1_SQL)])?;
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("yt-rs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn creates_versioned_library_and_cache_dbs_and_enforces_fks() {
        let dir = temp_dir("schema");
        let lib = open_library_db(&dir.join("library.db"), Some(&dir.join("backups"))).unwrap();
        let ver: i32 = lib
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        let fk: i32 = lib
            .query_row("PRAGMA foreign_keys;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, LIBRARY_SCHEMA_VERSION);
        assert_eq!(fk, 1);

        // Foreign keys reject orphaned history insert for nonexistent profile_id=999.
        let orphan = lib.execute(
            "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at) VALUES (999, '5C_HPTJg5ek', 'x', 1)",
            [],
        );
        assert!(orphan.is_err());

        let cache = open_cache_db(&dir.join("cache.db")).unwrap();
        assert!(quick_integrity_ok(&cache).unwrap());
        drop(lib);
        drop(cache);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rolls_back_failed_migration_and_recovers_corrupt_db() {
        let dir = temp_dir("migrate-fail");
        let db_path = dir.join("library.db");
        let mut conn = open_library_db(&db_path, Some(&dir.join("backups"))).unwrap();

        let err = migrate_library_to(
            &mut conn,
            LIBRARY_SCHEMA_VERSION + 1,
            Some(&dir.join("backups")),
            &[(
                LIBRARY_SCHEMA_VERSION + 1,
                "CREATE TABLE test_m2 (id INT); INVALID SYNTAX STATEMENT;",
            )],
        )
        .unwrap_err();
        assert!(matches!(err, AppError::Storage(_)));
        let ver_after: i32 = conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver_after, LIBRARY_SCHEMA_VERSION);
        let table_exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name='test_m2'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(table_exists, 0);
        assert!(
            std::fs::read_dir(dir.join("backups"))
                .unwrap()
                .next()
                .is_some()
        );
        drop(conn);

        // Corrupt database file is quarantined and cleanly replaced on reopen.
        std::fs::write(&db_path, b"not a valid sqlite header at all").unwrap();
        let recovered = open_library_db(&db_path, None).unwrap();
        assert!(quick_integrity_ok(&recovered).unwrap());
        assert!(
            std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().contains("corrupt-"))
        );
        drop(recovered);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_v1_library_to_v2_preserving_data_and_creating_playback_queue() {
        let dir = temp_dir("migrate-v1-v2");
        let db_path = dir.join("library.db");
        let mut conn = open_checked(&db_path, 4000, true).unwrap();
        migrate_library_to(&mut conn, 1, None, &[(1, LIBRARY_V1_SQL)]).unwrap();
        ensure_default_profile(&conn).unwrap();
        conn.execute(
            "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at) VALUES (1, 'aqz-KE-bpKQ', 'V1 Video', 42)",
            [],
        )
        .unwrap();
        drop(conn);

        let migrated = open_library_db(&db_path, Some(&dir.join("backups"))).unwrap();
        let ver: i32 = migrated
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, LIBRARY_SCHEMA_VERSION);
        let title: String = migrated
            .query_row(
                "SELECT title FROM watch_history WHERE video_id='aqz-KE-bpKQ'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(title, "V1 Video");
        migrated
            .execute(
                "INSERT INTO playback_queue (profile_id, position, video_id, title, channel_name, duration, thumb_url, manual) VALUES (1, 0, 'aqz-KE-bpKQ', 'Saved', 'Ch', '1:00', '', 1)",
                [],
            )
            .unwrap();
        let queue_count: i64 = migrated
            .query_row("SELECT COUNT(*) FROM playback_queue", [], |r| r.get(0))
            .unwrap();
        assert_eq!(queue_count, 1);
        drop(migrated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_v4_to_v5_adding_and_roundtripping_downloads_external_dir() {
        // D2B: v5 adds the per-profile remembered external download
        // destination folder. A v4 database migrates in place (pre-migration
        // backup included) with existing data preserved, and the new
        // setting round-trips through load/save with per-profile isolation.
        let dir = temp_dir("migrate-v4-v5");
        let db_path = dir.join("library.db");
        let mut conn = open_checked(&db_path, 4000, true).unwrap();
        migrate_library_to(
            &mut conn,
            4,
            None,
            &[
                (1, LIBRARY_V1_SQL),
                (2, LIBRARY_V2_SQL),
                (3, LIBRARY_V3_SQL),
                (4, LIBRARY_V4_SQL),
            ],
        )
        .unwrap();
        ensure_default_profile(&conn).unwrap();
        conn.execute("UPDATE profiles SET volume = 42 WHERE id = 1", [])
            .unwrap();
        let now = now_unix();
        conn.execute(
            "INSERT INTO profiles (name, created_at, updated_at) VALUES ('Second', ?1, ?1)",
            rusqlite::params![now],
        )
        .unwrap();
        drop(conn);

        let migrated = open_library_db(&db_path, Some(&dir.join("backups"))).unwrap();
        let ver: i32 = migrated
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, LIBRARY_SCHEMA_VERSION);
        let loaded = crate::storage::repo_library::load_profile_settings(&migrated, 1).unwrap();
        // Existing data preserved, new column defaults to "nothing remembered".
        assert_eq!(loaded.downloads_external_dir, "");
        assert!((loaded.volume - 42.0).abs() < 0.01);

        // Round-trip the remembered folder for profile 1 only.
        let mut updated = loaded.clone();
        updated.downloads_external_dir = dir.canonicalize().unwrap().to_string_lossy().to_string();
        crate::storage::repo_library::save_profile_settings(&migrated, 1, &updated).unwrap();
        let reloaded = crate::storage::repo_library::load_profile_settings(&migrated, 1).unwrap();
        assert_eq!(
            reloaded.downloads_external_dir,
            updated.downloads_external_dir
        );
        assert!((reloaded.volume - 42.0).abs() < 0.01);

        // Profile isolation: profile 2 still has nothing remembered.
        let other = crate::storage::repo_library::load_profile_settings(&migrated, 2).unwrap();
        assert_eq!(other.downloads_external_dir, "");

        // Sanitization: relative or oversized values never persist.
        let mut bad = reloaded.clone();
        bad.downloads_external_dir = "relative/path".to_owned();
        crate::storage::repo_library::save_profile_settings(&migrated, 1, &bad).unwrap();
        let resanitized =
            crate::storage::repo_library::load_profile_settings(&migrated, 1).unwrap();
        assert_eq!(resanitized.downloads_external_dir, "");
        drop(migrated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_v4_download_rows_preserving_records_across_profiles() {
        // D3: a v4 database with download records for two profiles
        // migrates to the current version with every row preserved, and
        // the global id floor covers all profiles (the cross-profile id
        // collision fix reads it at startup).
        let dir = temp_dir("migrate-v4-downloads");
        let db_path = dir.join("library.db");
        let mut conn = open_checked(&db_path, 4000, true).unwrap();
        migrate_library_to(
            &mut conn,
            4,
            None,
            &[
                (1, LIBRARY_V1_SQL),
                (2, LIBRARY_V2_SQL),
                (3, LIBRARY_V3_SQL),
                (4, LIBRARY_V4_SQL),
            ],
        )
        .unwrap();
        ensure_default_profile(&conn).unwrap();
        let now = now_unix();
        conn.execute(
            "INSERT INTO profiles (name, created_at, updated_at) VALUES ('Second', ?1, ?1)",
            rusqlite::params![now],
        )
        .unwrap();
        // One completed record per profile, profile 2 holding the higher id.
        for (id, profile, video) in [
            (1_i64, 1_i64, "d3old0000001"),
            (5_i64, 2_i64, "d3old0000002"),
        ] {
            conn.execute(
                "INSERT INTO downloads (download_id, profile_id, video_id, title, kind, status, \
                 destination_kind, tier, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, 'Old Row', 'video', 'completed', 'managed', 1080, ?4, ?4)",
                rusqlite::params![id, profile, video, now],
            )
            .unwrap();
        }
        drop(conn);

        let mut migrated = open_library_db(&db_path, Some(&dir.join("backups"))).unwrap();
        let ver: i32 = migrated
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, LIBRARY_SCHEMA_VERSION);
        // Both profiles' records survived the migration verbatim.
        let p1 = crate::storage::repo_library::list_downloads(&migrated, 1, 100)
            .unwrap()
            .into_iter()
            .map(|r| (r.download_id, r.video_id, r.status))
            .collect::<Vec<_>>();
        let p2 = crate::storage::repo_library::list_downloads(&migrated, 2, 100)
            .unwrap()
            .into_iter()
            .map(|r| (r.download_id, r.video_id, r.status))
            .collect::<Vec<_>>();
        assert_eq!(
            p1,
            vec![(1, "d3old0000001".to_owned(), "completed".to_owned())]
        );
        assert_eq!(
            p2,
            vec![(5, "d3old0000002".to_owned(), "completed".to_owned())]
        );
        // The id floor is global: profile 2's higher id is what matters,
        // even though profile 1 is the active one.
        assert_eq!(
            crate::storage::repo_library::downloads_id_floor(&migrated).unwrap(),
            5
        );
        // The collision guard: another profile can never steal id 5.
        let mut thief = crate::storage::repo_library::list_downloads(&migrated, 2, 100)
            .unwrap()
            .pop()
            .unwrap();
        thief.profile_id = 1;
        assert!(crate::storage::repo_library::save_download_record(&mut migrated, &thief).is_err());
        // Neither profile's row changed.
        assert_eq!(
            crate::storage::repo_library::list_downloads(&migrated, 1, 100)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            crate::storage::repo_library::list_downloads(&migrated, 2, 100)
                .unwrap()
                .len(),
            1
        );
        // A same-profile update still replaces (normal engine flow).
        let mut own = thief.clone();
        own.profile_id = 2;
        own.status = "paused".to_owned();
        crate::storage::repo_library::save_download_record(&mut migrated, &own).unwrap();
        let updated = crate::storage::repo_library::list_downloads(&migrated, 2, 100).unwrap();
        assert_eq!(updated.len(), 1);
        assert_eq!(updated[0].status, "paused");
        drop(migrated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_v2_quality_mode_into_independent_shorts_quality_mode() {
        let dir = temp_dir("migrate-v2-v3");
        let db_path = dir.join("library.db");
        let mut conn = open_checked(&db_path, 4000, true).unwrap();
        migrate_library_to(
            &mut conn,
            2,
            None,
            &[(1, LIBRARY_V1_SQL), (2, LIBRARY_V2_SQL)],
        )
        .unwrap();
        ensure_default_profile(&conn).unwrap();
        conn.execute(
            "UPDATE profiles SET quality_mode = 'manual:1080p60' WHERE id = 1",
            [],
        )
        .unwrap();
        drop(conn);

        let migrated = open_library_db(&db_path, Some(&dir.join("backups"))).unwrap();
        let ver: i32 = migrated
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, LIBRARY_SCHEMA_VERSION);
        let loaded = crate::storage::repo_library::load_profile_settings(&migrated, 1).unwrap();
        assert_eq!(
            loaded.quality_mode,
            crate::storage::models::QualityModeSetting::Manual {
                height: 1080,
                fps: Some(60),
            }
        );
        assert_eq!(loaded.shorts_quality_mode, loaded.quality_mode);

        let mut updated = loaded.clone();
        updated.shorts_quality_mode = crate::storage::models::QualityModeSetting::Manual {
            height: 720,
            fps: None,
        };
        crate::storage::repo_library::save_profile_settings(&migrated, 1, &updated).unwrap();
        let reloaded = crate::storage::repo_library::load_profile_settings(&migrated, 1).unwrap();
        assert_eq!(reloaded.quality_mode, loaded.quality_mode);
        assert_eq!(
            reloaded.shorts_quality_mode,
            crate::storage::models::QualityModeSetting::Manual {
                height: 720,
                fps: None,
            }
        );
        drop(migrated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn handles_db_lock_contention_interrupted_tx_unwritable_path_and_wal_corruption() {
        let dir = temp_dir("faults");
        let db_path = dir.join("library.db");
        let mut conn = open_library_db(&db_path, Some(&dir.join("backups"))).unwrap();

        // 1. Dropped/interrupted immediate transaction rolls back without partial writes.
        {
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            tx.execute(
                "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at) VALUES (1, 'uncommitted1', 'Partial', 100)",
                [],
            )
            .unwrap();
            // Dropped without commit simulates crash/interruption before commit.
        }
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM watch_history WHERE video_id='uncommitted1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);

        // 2. Concurrent writer holding EXCLUSIVE lock triggers deterministic SQLITE_BUSY error
        // without corrupting existing committed rows.
        let mut blocker = Connection::open(&db_path).unwrap();
        blocker
            .busy_timeout(std::time::Duration::from_millis(50))
            .unwrap();
        conn.busy_timeout(std::time::Duration::from_millis(50))
            .unwrap();
        let lock_tx = blocker
            .transaction_with_behavior(TransactionBehavior::Exclusive)
            .unwrap();
        let busy_err = conn.execute(
            "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at) VALUES (1, 'busyvid00001', 'Busy', 101)",
            [],
        );
        assert!(busy_err.is_err());
        drop(lock_tx);
        drop(blocker);

        // Once lock clears, writes succeed again.
        conn.execute(
            "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at) VALUES (1, 'healthyvid01', 'OK', 102)",
            [],
        )
        .unwrap();
        drop(conn);

        // 3. Corrupt DB + WAL/SHM/journal sidecars recover cleanly without leaving stale damage.
        let wal_path = db_path.with_extension("db-wal");
        let shm_path = db_path.with_extension("db-shm");
        let journal_path = db_path.with_extension("db-journal");
        std::fs::write(&db_path, b"corrupt main db").unwrap();
        std::fs::write(&wal_path, b"corrupt wal sidecar").unwrap();
        std::fs::write(&shm_path, b"corrupt shm sidecar").unwrap();
        std::fs::write(&journal_path, b"corrupt journal sidecar").unwrap();
        let rebuilt = open_library_db(&db_path, None).unwrap();
        assert!(quick_integrity_ok(&rebuilt).unwrap());
        let quarantined_files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains("corrupt-"))
            .collect();
        assert!(
            quarantined_files
                .iter()
                .any(|name| name.contains("library.db.corrupt-")),
            "expected quarantined main db, got: {quarantined_files:?}"
        );
        assert!(!journal_path.exists());
        let old_row_count: i64 = rebuilt
            .query_row("SELECT COUNT(*) FROM watch_history", [], |r| r.get(0))
            .unwrap();
        assert_eq!(old_row_count, 0);
        rebuilt
            .execute(
                "INSERT INTO watch_history (profile_id, video_id, title, last_watched_at) VALUES (1, 'recovered001', 'Recovered', 103)",
                [],
            )
            .unwrap();
        drop(rebuilt);

        // 4. Unwritable file blocking database parent directory returns AppError::Storage cleanly.
        let blocker_file = dir.join("not_a_directory");
        std::fs::write(&blocker_file, b"file").unwrap();
        let bad_open = open_library_db(&blocker_file.join("library.db"), None);
        assert!(matches!(bad_open, Err(AppError::Storage(_))));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
