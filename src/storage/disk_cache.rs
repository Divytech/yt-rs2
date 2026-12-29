use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, RwLock};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sha1::{Digest, Sha1};

use crate::api::{FeedEntry, VideoCard, WatchDetails};
use crate::error::AppError;
use crate::platform;

use super::dirs::StoragePaths;
use super::schema::now_unix;
use super::worker::StorageCmd;

pub const THUMB_TTL_SECS: i64 = 14 * 86_400;
pub const META_FRESH_SECS: i64 = 6 * 3_600;
pub const META_MAX_AGE_SECS: i64 = 7 * 86_400;
pub const FEED_FRESH_SECS: i64 = 15 * 60;
pub const FEED_MAX_AGE_SECS: i64 = 3 * 86_400;
pub const MAX_DISK_THUMB_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_META_ENTRIES: i64 = 1_000;
pub const MAX_FEED_ENTRIES: i64 = 64;

#[derive(Debug, Clone)]
pub struct CachedWatchMeta {
    pub details: WatchDetails,
    pub is_stale: bool,
}

#[derive(Debug, Clone)]
pub struct CachedFeed {
    pub cards: Vec<VideoCard>,
    pub is_stale: bool,
}

/// FP4.5D.6B.1: cached ordered search results (typed mixed entries), sharing the
/// `feed_cache` table with the legacy video-only rows under `search:<hex>` keys.
#[derive(Debug, Clone)]
pub struct CachedSearch {
    pub entries: Vec<FeedEntry>,
    pub is_stale: bool,
}

#[derive(Clone)]
pub struct DiskThumbBacking {
    thumbs_dir: PathBuf,
    private_mode: Arc<AtomicBool>,
    max_bytes: Arc<AtomicU64>,
    index: Arc<RwLock<HashMap<String, i64>>>,
    hits: Arc<AtomicU64>,
    misses: Arc<AtomicU64>,
    cmd_tx: Option<SyncSender<StorageCmd>>,
}

impl DiskThumbBacking {
    pub fn new(
        thumbs_dir: PathBuf,
        max_bytes: u64,
        private_mode: Arc<AtomicBool>,
        index: Arc<RwLock<HashMap<String, i64>>>,
        cmd_tx: Option<SyncSender<StorageCmd>>,
    ) -> Self {
        Self {
            thumbs_dir,
            private_mode,
            max_bytes: Arc::new(AtomicU64::new(max_bytes)),
            index,
            hits: Arc::new(AtomicU64::new(0)),
            misses: Arc::new(AtomicU64::new(0)),
            cmd_tx,
        }
    }

    pub fn is_private(&self) -> bool {
        self.private_mode.load(Ordering::Relaxed)
    }

    pub fn set_max_bytes(&self, max_bytes: u64) {
        self.max_bytes.store(max_bytes, Ordering::Relaxed);
    }

    pub fn stats(&self) -> (u64, u64) {
        (
            self.hits.load(Ordering::Relaxed),
            self.misses.load(Ordering::Relaxed),
        )
    }

    pub fn try_read_bytes(&self, url: &str) -> Option<Vec<u8>> {
        if self.is_private() || self.max_bytes.load(Ordering::Relaxed) == 0 {
            return None;
        }
        let key = thumb_cache_key(url);
        let now = now_unix();
        let expires_at = self
            .index
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .copied();
        let Some(exp) = expires_at else {
            self.misses.fetch_add(1, Ordering::Relaxed);
            return None;
        };
        if exp <= now {
            self.invalidate_key(&key);
            self.misses.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        let path = safe_thumb_path_in_dir(&self.thumbs_dir, &key)?;
        match fs::read(&path) {
            Ok(bytes)
                if !bytes.is_empty()
                    && bytes.len() <= MAX_DISK_THUMB_BYTES
                    && image::guess_format(&bytes).is_ok() =>
            {
                if let Some(tx) = &self.cmd_tx {
                    let _ = tx.try_send(StorageCmd::TouchDiskThumb {
                        key_sha1: key,
                        at: now,
                    });
                }
                self.hits.fetch_add(1, Ordering::Relaxed);
                Some(bytes)
            }
            _ => {
                self.invalidate_key(&key);
                self.misses.fetch_add(1, Ordering::Relaxed);
                None
            }
        }
    }

    pub fn report_corrupt(&self, url: &str) {
        let key = thumb_cache_key(url);
        self.invalidate_key(&key);
    }

    pub fn store_bytes(&self, url: &str, mime: &str, ttl_secs: i64, bytes: &[u8]) {
        if self.is_private()
            || self.max_bytes.load(Ordering::Relaxed) == 0
            || ttl_secs <= 0
            || bytes.is_empty()
            || bytes.len() > MAX_DISK_THUMB_BYTES
            || image::guess_format(bytes).is_err()
        {
            return;
        }
        let key = thumb_cache_key(url);
        let Some(path) = safe_thumb_path_in_dir(&self.thumbs_dir, &key) else {
            return;
        };
        if platform::write_atomic(&path, bytes).is_err() {
            return;
        }
        let now = now_unix();
        let expires_at = now.saturating_add(ttl_secs);
        self.index
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone(), expires_at);
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.try_send(StorageCmd::RecordDiskThumb {
                key_sha1: key,
                url: String::new(),
                mime: mime.to_owned(),
                byte_len: bytes.len() as i64,
                created_at: now,
                expires_at,
                max_bytes: self.max_bytes.load(Ordering::Relaxed),
            });
        }
    }

    fn invalidate_key(&self, key: &str) {
        self.index
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(key);
        if let Some(path) = safe_thumb_path_in_dir(&self.thumbs_dir, key) {
            let _ = fs::remove_file(path);
        }
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.try_send(StorageCmd::InvalidateDiskThumb {
                key_sha1: key.to_owned(),
            });
        }
    }
}

pub fn thumb_cache_key(url: &str) -> String {
    let mut h = Sha1::new();
    h.update(b"thumb:");
    h.update(url.as_bytes());
    let digest = h.finalize();
    let mut hex = String::with_capacity(40);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

pub fn is_valid_sha1_hex(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn safe_thumb_path(paths: &StoragePaths, key_sha1: &str) -> Option<PathBuf> {
    safe_thumb_path_in_dir(&paths.thumbs_dir, key_sha1)
}

fn safe_thumb_path_in_dir(thumbs_dir: &Path, key_sha1: &str) -> Option<PathBuf> {
    if !is_valid_sha1_hex(key_sha1) {
        return None;
    }
    Some(thumbs_dir.join(format!("{key_sha1}.img")))
}

/// Parses HTTP `Cache-Control` directives; `None` forbids persistent disk caching.
pub fn parse_thumb_cache_directives(cache_control: Option<&str>) -> Option<i64> {
    let Some(raw) = cache_control else {
        return Some(THUMB_TTL_SECS);
    };
    let mut max_age: Option<i64> = None;
    for part in raw.split(',') {
        let token = part.trim().to_ascii_lowercase();
        if token == "no-store" || token == "private" {
            return None;
        }
        if let Some(val) = token.strip_prefix("max-age=")
            && let Ok(secs) = val.trim_matches('"').parse::<i64>()
        {
            if secs <= 0 {
                return None;
            }
            max_age = Some(secs.clamp(1, THUMB_TTL_SECS));
        }
    }
    Some(max_age.unwrap_or(THUMB_TTL_SECS))
}

pub fn load_thumb_index(
    conn: &mut Connection,
    paths: &StoragePaths,
    now: i64,
) -> Result<HashMap<String, i64>, AppError> {
    let _ = fs::create_dir_all(&paths.thumbs_dir);
    cleanup_orphan_temp_files(paths);

    let mut stmt = conn
        .prepare("SELECT key_sha1, expires_at FROM thumb_cache_index")
        .map_err(|e| AppError::Storage(format!("prepare thumb index: {e}")))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .map_err(|e| AppError::Storage(format!("query thumb index: {e}")))?;
    let mut entries = HashMap::new();
    let mut dead_keys = Vec::new();
    for row in rows {
        let (key, exp) = row.map_err(|e| AppError::Storage(format!("read thumb index: {e}")))?;
        let exists = safe_thumb_path(paths, &key).is_some_and(|p| p.is_file());
        if exp <= now || !exists {
            dead_keys.push(key);
        } else {
            entries.insert(key, exp);
        }
    }
    drop(stmt);

    if !dead_keys.is_empty() {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| AppError::Storage(format!("begin dead thumb cleanup: {e}")))?;
        for key in &dead_keys {
            tx.execute(
                "DELETE FROM thumb_cache_index WHERE key_sha1 = ?1",
                params![key],
            )
            .map_err(|e| AppError::Storage(format!("delete dead thumb row: {e}")))?;
            if let Some(path) = safe_thumb_path(paths, key) {
                let _ = fs::remove_file(path);
            }
        }
        tx.commit()
            .map_err(|e| AppError::Storage(format!("commit dead thumb cleanup: {e}")))?;
    }

    cleanup_orphan_img_files(paths, &entries);
    Ok(entries)
}

fn cleanup_orphan_temp_files(paths: &StoragePaths) {
    let Ok(rd) = fs::read_dir(&paths.thumbs_dir) else {
        return;
    };
    for ent in rd.flatten() {
        let name = ent.file_name();
        let s = name.to_string_lossy();
        if s.contains(".tmp.") || s.ends_with(".tmp") {
            let _ = fs::remove_file(ent.path());
        }
    }
}

fn cleanup_orphan_img_files(paths: &StoragePaths, live: &HashMap<String, i64>) {
    let Ok(rd) = fs::read_dir(&paths.thumbs_dir) else {
        return;
    };
    for ent in rd.flatten() {
        let path = ent.path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if path.extension().and_then(|e| e.to_str()) == Some("img") && !live.contains_key(stem) {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn upsert_thumb_entry(
    conn: &Connection,
    key_sha1: &str,
    url: &str,
    mime: &str,
    byte_len: i64,
    created_at: i64,
    expires_at: i64,
) -> Result<(), AppError> {
    if !is_valid_sha1_hex(key_sha1) || byte_len <= 0 {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO thumb_cache_index(
            key_sha1, url, mime, byte_len, created_at, last_accessed, expires_at
         ) VALUES(?1, ?2, ?3, ?4, ?5, ?5, ?6)
         ON CONFLICT(key_sha1) DO UPDATE SET
            url = excluded.url,
            mime = excluded.mime,
            byte_len = excluded.byte_len,
            created_at = excluded.created_at,
            last_accessed = excluded.last_accessed,
            expires_at = excluded.expires_at",
        params![key_sha1, url, mime, byte_len, created_at, expires_at],
    )
    .map_err(|e| AppError::Storage(format!("upsert thumb index: {e}")))?;
    Ok(())
}

pub fn touch_thumb_batch(
    conn: &mut Connection,
    touches: &HashMap<String, i64>,
) -> Result<(), AppError> {
    if touches.is_empty() {
        return Ok(());
    }
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| AppError::Storage(format!("begin thumb touch batch: {e}")))?;
    {
        let mut stmt = tx
            .prepare("UPDATE thumb_cache_index SET last_accessed = MAX(last_accessed, ?2) WHERE key_sha1 = ?1")
            .map_err(|e| AppError::Storage(format!("prepare thumb touch: {e}")))?;
        for (key, at) in touches {
            stmt.execute(params![key, at])
                .map_err(|e| AppError::Storage(format!("execute thumb touch: {e}")))?;
        }
    }
    tx.commit()
        .map_err(|e| AppError::Storage(format!("commit thumb touch batch: {e}")))
}

pub fn invalidate_thumb_entry(
    conn: &Connection,
    paths: &StoragePaths,
    key_sha1: &str,
) -> Result<(), AppError> {
    conn.execute(
        "DELETE FROM thumb_cache_index WHERE key_sha1 = ?1",
        params![key_sha1],
    )
    .map_err(|e| AppError::Storage(format!("delete thumb index: {e}")))?;
    if let Some(path) = safe_thumb_path(paths, key_sha1) {
        let _ = fs::remove_file(path);
    }
    Ok(())
}

pub fn prune_thumbs_to_budget(
    conn: &mut Connection,
    paths: &StoragePaths,
    index: Option<&RwLock<HashMap<String, i64>>>,
    max_bytes: u64,
    now: i64,
) -> Result<u64, AppError> {
    let mut removed_keys = Vec::new();
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| AppError::Storage(format!("begin thumb prune: {e}")))?;

    {
        let mut exp_stmt = tx
            .prepare("SELECT key_sha1 FROM thumb_cache_index WHERE expires_at <= ?1")
            .map_err(|e| AppError::Storage(format!("select expired thumbs: {e}")))?;
        let rows = exp_stmt
            .query_map(params![now], |r| r.get::<_, String>(0))
            .map_err(|e| AppError::Storage(format!("iter expired thumbs: {e}")))?;
        for row in rows {
            removed_keys
                .push(row.map_err(|e| AppError::Storage(format!("read expired thumb: {e}")))?);
        }
    }
    tx.execute(
        "DELETE FROM thumb_cache_index WHERE expires_at <= ?1",
        params![now],
    )
    .map_err(|e| AppError::Storage(format!("delete expired thumbs: {e}")))?;

    let mut total: i64 = tx
        .query_row(
            "SELECT COALESCE(SUM(byte_len), 0) FROM thumb_cache_index",
            [],
            |r| r.get(0),
        )
        .map_err(|e| AppError::Storage(format!("sum thumb bytes: {e}")))?;

    let budget = i64::try_from(max_bytes).unwrap_or(i64::MAX);
    if total > budget {
        let mut lru_stmt = tx
            .prepare(
                "SELECT key_sha1, byte_len FROM thumb_cache_index
                 ORDER BY last_accessed ASC, created_at ASC, key_sha1 ASC",
            )
            .map_err(|e| AppError::Storage(format!("select lru thumbs: {e}")))?;
        let mut to_evict = Vec::new();
        let rows = lru_stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .map_err(|e| AppError::Storage(format!("iter lru thumbs: {e}")))?;
        for row in rows {
            let (key, len) = row.map_err(|e| AppError::Storage(format!("read lru thumb: {e}")))?;
            if total <= budget {
                break;
            }
            total = (total - len).max(0);
            to_evict.push(key);
        }
        drop(lru_stmt);
        for key in to_evict {
            tx.execute(
                "DELETE FROM thumb_cache_index WHERE key_sha1 = ?1",
                params![key],
            )
            .map_err(|e| AppError::Storage(format!("evict lru thumb: {e}")))?;
            removed_keys.push(key);
        }
    }

    tx.commit()
        .map_err(|e| AppError::Storage(format!("commit thumb prune: {e}")))?;

    if !removed_keys.is_empty() {
        if let Some(lock) = index {
            let mut map = lock.write().unwrap_or_else(|e| e.into_inner());
            for key in &removed_keys {
                map.remove(key);
            }
        }
        for key in &removed_keys {
            if let Some(path) = safe_thumb_path(paths, key) {
                let _ = fs::remove_file(path);
            }
        }
    }
    Ok(removed_keys.len() as u64)
}

pub fn store_video_meta(
    conn: &Connection,
    video_id: &str,
    details: &WatchDetails,
    now: i64,
) -> Result<(), AppError> {
    if !is_safe_meta_video_id(video_id) {
        return Ok(());
    }
    // Strip transient continuation tokens; never persist playback streams, cookies, or signed URLs.
    let mut sanitized = details.clone();
    sanitized.comments_token = None;
    let payload_json = serde_json::to_string(&sanitized)
        .map_err(|e| AppError::Storage(format!("serialize video meta: {e}")))?;
    let expires_at = now.saturating_add(META_MAX_AGE_SECS);
    conn.execute(
        "INSERT INTO video_meta_cache(
            video_id, channel_id, channel_avatar, payload_json, created_at, last_accessed, expires_at
         ) VALUES(?1, ?2, ?3, ?4, ?5, ?5, ?6)
         ON CONFLICT(video_id) DO UPDATE SET
            channel_id = excluded.channel_id,
            channel_avatar = excluded.channel_avatar,
            payload_json = excluded.payload_json,
            created_at = excluded.created_at,
            last_accessed = excluded.last_accessed,
            expires_at = excluded.expires_at",
        params![
            video_id,
            sanitized.channel_id,
            sanitized.channel_avatar,
            payload_json,
            now,
            expires_at
        ],
    )
    .map_err(|e| AppError::Storage(format!("upsert video meta cache: {e}")))?;
    conn.execute(
        "DELETE FROM video_meta_cache WHERE video_id IN (
            SELECT video_id FROM video_meta_cache
            ORDER BY last_accessed DESC, created_at DESC
            LIMIT -1 OFFSET ?1
         )",
        params![MAX_META_ENTRIES],
    )
    .map_err(|e| AppError::Storage(format!("trim video meta cache: {e}")))?;
    Ok(())
}

pub fn load_video_meta(
    conn: &Connection,
    video_id: &str,
    now: i64,
) -> Result<Option<CachedWatchMeta>, AppError> {
    let row = conn
        .query_row(
            "SELECT payload_json, created_at, expires_at FROM video_meta_cache WHERE video_id = ?1",
            params![video_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()
        .map_err(|e| AppError::Storage(format!("query video meta cache: {e}")))?;
    let Some((json, created_at, expires_at)) = row else {
        return Ok(None);
    };
    if expires_at <= now {
        let _ = conn.execute(
            "DELETE FROM video_meta_cache WHERE video_id = ?1",
            params![video_id],
        );
        return Ok(None);
    }
    let Ok(details) = serde_json::from_str::<WatchDetails>(&json) else {
        let _ = conn.execute(
            "DELETE FROM video_meta_cache WHERE video_id = ?1",
            params![video_id],
        );
        return Ok(None);
    };
    let _ = conn.execute(
        "UPDATE video_meta_cache SET last_accessed = MAX(last_accessed, ?2) WHERE video_id = ?1",
        params![video_id, now],
    );
    Ok(Some(CachedWatchMeta {
        details,
        is_stale: now.saturating_sub(created_at) > META_FRESH_SECS,
    }))
}

/// True when `profile_id` is a valid local-storage profile key component
/// (positive, bounded, digits only — never an arbitrary string).
fn valid_profile_tag(profile_id: i64) -> bool {
    (1..=999_999).contains(&profile_id)
}

/// Browsing identities: the profile-scoped public-feed cache key for local
/// browsing (`"feed:home_public:3"`). Local profiles never share feed cache
/// rows with each other or with the legacy unscoped keys; the legacy
/// unscoped keys stay valid so pre-identity rows keep loading (they simply
/// stop being written and age out through the existing LRU/expiry).
pub fn profiled_feed_cache_key(base_key: &str, profile_id: i64) -> Option<String> {
    let base = is_unscoped_public_feed_key(base_key).then_some(base_key)?;
    valid_profile_tag(profile_id).then(|| format!("{base}:{profile_id}"))
}

/// The legacy (pre-identity) unscoped public feed keys.
fn is_unscoped_public_feed_key(key: &str) -> bool {
    matches!(
        key,
        "feed:home_public" | "feed:music" | "feed:gaming" | "feed:live" | "feed:podcasts"
    )
}

pub fn is_public_cacheable_feed_key(key: &str) -> bool {
    if is_unscoped_public_feed_key(key) {
        return true;
    }
    // Browsing identities: profile-scoped feed keys ("feed:<tab>:<pid>").
    if let Some((base, profile)) = key.rsplit_once(':')
        && is_unscoped_public_feed_key(base)
        && !profile.is_empty()
        && profile.len() <= 6
        && profile.bytes().all(|b| b.is_ascii_digit())
        && profile.parse::<i64>().is_ok_and(valid_profile_tag)
    {
        return true;
    }
    // Browsing identities: profile-scoped search keys ("search:p<pid>:<hex>").
    if let Some(rest) = key.strip_prefix("search:p")
        && let Some((profile, hex)) = rest.split_once(':')
        && !profile.is_empty()
        && profile.len() <= 6
        && profile.bytes().all(|b| b.is_ascii_digit())
        && profile.parse::<i64>().is_ok_and(valid_profile_tag)
        && !hex.is_empty()
        && hex.len() <= 64
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return true;
    }
    key.starts_with("search:")
        && key.len() <= 64
        && key["search:".len()..]
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
}

/// Browsing identities: the profile-scoped search cache key for local
/// browsing (`"search:p3:<hex>"` — same SHA-1 digest as the legacy key, with
/// the profile tag in front so local profiles never share search rows).
pub fn profiled_search_cache_key(
    profile_id: i64,
    query: &str,
    filter_tag: &str,
    params: Option<&str>,
) -> Option<String> {
    if !valid_profile_tag(profile_id) {
        return None;
    }
    let legacy = search_cache_key(query, filter_tag, params);
    let hex = legacy.strip_prefix("search:")?;
    Some(format!("search:p{profile_id}:{hex}"))
}

pub fn search_cache_key(query: &str, filter_tag: &str, params: Option<&str>) -> String {
    use sha1::{Digest, Sha1};
    let mut hasher = Sha1::new();
    hasher.update(query.trim().to_ascii_lowercase().as_bytes());
    hasher.update(b"\0");
    hasher.update(filter_tag.as_bytes());
    hasher.update(b"\0");
    hasher.update(params.unwrap_or_default().as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("search:{hex}")
}

/// Signed-out Home Feed Part B2 corrective (T7): the persisted guest
/// recommendations' cache key — isolated per local profile and content region
/// (`guest:home:<profile_id>:<region>`). The region is normalized defensively
/// (ASCII alphanumerics, lowercase, bounded) so it can never break out of the
/// key namespace.
pub fn guest_feed_cache_key(profile_id: i64, region: &str) -> String {
    let clean_region: String = region
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase();
    let clean_region = if clean_region.is_empty() {
        "default".to_owned()
    } else {
        clean_region
    };
    format!("guest:home:{profile_id}:{clean_region}")
}

/// True for the guest recommendation keys ([`guest_feed_cache_key`] shape) —
/// used to drop exactly one profile's persisted guest rows.
pub fn is_guest_feed_cache_key(key: &str) -> bool {
    let Some(rest) = key.strip_prefix("guest:home:") else {
        return false;
    };
    let Some((profile, region)) = rest.split_once(':') else {
        return false;
    };
    !profile.is_empty()
        && profile.bytes().all(|b| b.is_ascii_digit())
        && !region.is_empty()
        && region.len() <= 8
        && region.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Signed-out Home Feed Part B2 corrective (T7): persists the guest
/// recommendations (typed mixed entries) in the shared `feed_cache` table
/// under the profile- and region-scoped key, with the same upsert, expiry and
/// LRU trim as the public feed and search caches.
pub fn store_guest_feed_cache(
    conn: &Connection,
    cache_key: &str,
    entries: &[FeedEntry],
    now: i64,
) -> Result<(), AppError> {
    if !is_guest_feed_cache_key(cache_key) || entries.is_empty() {
        return Ok(());
    }
    let entries_json = serde_json::to_string(entries)
        .map_err(|e| AppError::Storage(format!("serialize guest feed cache: {e}")))?;
    let expires_at = now.saturating_add(FEED_MAX_AGE_SECS);
    conn.execute(
        "INSERT INTO feed_cache(cache_key, cards_json, created_at, last_accessed, expires_at)
         VALUES(?1, ?2, ?3, ?3, ?4)
         ON CONFLICT(cache_key) DO UPDATE SET
            cards_json = excluded.cards_json,
            created_at = excluded.created_at,
            last_accessed = excluded.last_accessed,
            expires_at = excluded.expires_at",
        params![cache_key, entries_json, now, expires_at],
    )
    .map_err(|e| AppError::Storage(format!("upsert guest feed cache: {e}")))?;
    conn.execute(
        "DELETE FROM feed_cache WHERE cache_key IN (
            SELECT cache_key FROM feed_cache
            ORDER BY last_accessed DESC, created_at DESC
            LIMIT -1 OFFSET ?1
         )",
        params![MAX_FEED_ENTRIES],
    )
    .map_err(|e| AppError::Storage(format!("trim guest feed cache: {e}")))?;
    Ok(())
}

/// Signed-out Home Feed Part B2 corrective (T7): loads the persisted guest
/// recommendations for a profile/region key. Expired or unparseable rows are
/// dropped as cache misses (the empty `Vec`).
pub fn load_guest_feed_cache(
    conn: &Connection,
    cache_key: &str,
    now: i64,
) -> Result<Vec<FeedEntry>, AppError> {
    if !is_guest_feed_cache_key(cache_key) {
        return Ok(Vec::new());
    }
    let row = conn
        .query_row(
            "SELECT cards_json, expires_at FROM feed_cache WHERE cache_key = ?1",
            params![cache_key],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(|e| AppError::Storage(format!("query guest feed cache: {e}")))?;
    let Some((json, expires_at)) = row else {
        return Ok(Vec::new());
    };
    if expires_at <= now {
        let _ = conn.execute(
            "DELETE FROM feed_cache WHERE cache_key = ?1",
            params![cache_key],
        );
        return Ok(Vec::new());
    }
    match serde_json::from_str::<Vec<FeedEntry>>(&json) {
        Ok(entries) => {
            let _ = conn.execute(
                "UPDATE feed_cache SET last_accessed = MAX(last_accessed, ?2) WHERE cache_key = ?1",
                params![cache_key, now],
            );
            Ok(entries)
        }
        Err(_) => {
            let _ = conn.execute(
                "DELETE FROM feed_cache WHERE cache_key = ?1",
                params![cache_key],
            );
            Ok(Vec::new())
        }
    }
}

/// Signed-out Home Feed Part B2 corrective (T7): drops one profile's persisted
/// guest recommendations (history clearing, real subscription changes) — the
/// cached feed was built from the now-changed local data.
pub fn drop_guest_feed_cache(conn: &Connection, profile_id: i64) -> Result<(), AppError> {
    conn.execute(
        "DELETE FROM feed_cache WHERE cache_key LIKE ?1",
        params![format!("guest:home:{profile_id}:%")],
    )
    .map_err(|e| AppError::Storage(format!("drop guest feed cache: {e}")))?;
    Ok(())
}

pub fn store_feed_cache(
    conn: &Connection,
    cache_key: &str,
    cards: &[VideoCard],
    now: i64,
) -> Result<(), AppError> {
    if !is_public_cacheable_feed_key(cache_key) {
        return Ok(());
    }
    let cards_json = serde_json::to_string(cards)
        .map_err(|e| AppError::Storage(format!("serialize feed cache: {e}")))?;
    let expires_at = now.saturating_add(FEED_MAX_AGE_SECS);
    conn.execute(
        "INSERT INTO feed_cache(cache_key, cards_json, created_at, last_accessed, expires_at)
         VALUES(?1, ?2, ?3, ?3, ?4)
         ON CONFLICT(cache_key) DO UPDATE SET
            cards_json = excluded.cards_json,
            created_at = excluded.created_at,
            last_accessed = excluded.last_accessed,
            expires_at = excluded.expires_at",
        params![cache_key, cards_json, now, expires_at],
    )
    .map_err(|e| AppError::Storage(format!("upsert feed cache: {e}")))?;
    conn.execute(
        "DELETE FROM feed_cache WHERE cache_key IN (
            SELECT cache_key FROM feed_cache
            ORDER BY last_accessed DESC, created_at DESC
            LIMIT -1 OFFSET ?1
         )",
        params![MAX_FEED_ENTRIES],
    )
    .map_err(|e| AppError::Storage(format!("trim feed cache: {e}")))?;
    Ok(())
}

pub fn load_feed_cache(
    conn: &Connection,
    cache_key: &str,
    now: i64,
) -> Result<Option<CachedFeed>, AppError> {
    if !is_public_cacheable_feed_key(cache_key) {
        return Ok(None);
    }
    let row = conn
        .query_row(
            "SELECT cards_json, created_at, expires_at FROM feed_cache WHERE cache_key = ?1",
            params![cache_key],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()
        .map_err(|e| AppError::Storage(format!("query feed cache: {e}")))?;
    let Some((json, created_at, expires_at)) = row else {
        return Ok(None);
    };
    if expires_at <= now {
        let _ = conn.execute(
            "DELETE FROM feed_cache WHERE cache_key = ?1",
            params![cache_key],
        );
        return Ok(None);
    }
    let Ok(cards) = serde_json::from_str::<Vec<VideoCard>>(&json) else {
        let _ = conn.execute(
            "DELETE FROM feed_cache WHERE cache_key = ?1",
            params![cache_key],
        );
        return Ok(None);
    };
    let _ = conn.execute(
        "UPDATE feed_cache SET last_accessed = MAX(last_accessed, ?2) WHERE cache_key = ?1",
        params![cache_key, now],
    );
    Ok(Some(CachedFeed {
        cards,
        is_stale: now.saturating_sub(created_at) > FEED_FRESH_SECS,
    }))
}

/// FP4.5D.6B.1: persists the ordered typed search entries under a `search:<hex>` key in the
/// shared `feed_cache` table (same upsert/LRU trim as `store_feed_cache`).
pub fn store_search_entries_cache(
    conn: &Connection,
    cache_key: &str,
    entries: &[FeedEntry],
    now: i64,
) -> Result<(), AppError> {
    if !is_public_cacheable_feed_key(cache_key) {
        return Ok(());
    }
    let entries_json = serde_json::to_string(entries)
        .map_err(|e| AppError::Storage(format!("serialize search cache: {e}")))?;
    let expires_at = now.saturating_add(FEED_MAX_AGE_SECS);
    conn.execute(
        "INSERT INTO feed_cache(cache_key, cards_json, created_at, last_accessed, expires_at)
         VALUES(?1, ?2, ?3, ?3, ?4)
         ON CONFLICT(cache_key) DO UPDATE SET
            cards_json = excluded.cards_json,
            created_at = excluded.created_at,
            last_accessed = excluded.last_accessed,
            expires_at = excluded.expires_at",
        params![cache_key, entries_json, now, expires_at],
    )
    .map_err(|e| AppError::Storage(format!("upsert search cache: {e}")))?;
    conn.execute(
        "DELETE FROM feed_cache WHERE cache_key IN (
            SELECT cache_key FROM feed_cache
            ORDER BY last_accessed DESC, created_at DESC
            LIMIT -1 OFFSET ?1
         )",
        params![MAX_FEED_ENTRIES],
    )
    .map_err(|e| AppError::Storage(format!("trim search cache: {e}")))?;
    Ok(())
}

/// FP4.5D.6B.1: loads ordered search entries. Rows written by the legacy video-only format
/// are decoded gracefully and wrapped as `Video` entries (order preserved), so old caches
/// stay usable; unparseable rows are dropped as cache misses.
pub fn load_search_entries_cache(
    conn: &Connection,
    cache_key: &str,
    now: i64,
) -> Result<Option<CachedSearch>, AppError> {
    if !is_public_cacheable_feed_key(cache_key) {
        return Ok(None);
    }
    let row = conn
        .query_row(
            "SELECT cards_json, created_at, expires_at FROM feed_cache WHERE cache_key = ?1",
            params![cache_key],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()
        .map_err(|e| AppError::Storage(format!("query search cache: {e}")))?;
    let Some((json, created_at, expires_at)) = row else {
        return Ok(None);
    };
    if expires_at <= now {
        let _ = conn.execute(
            "DELETE FROM feed_cache WHERE cache_key = ?1",
            params![cache_key],
        );
        return Ok(None);
    }
    let entries = serde_json::from_str::<Vec<FeedEntry>>(&json)
        .or_else(|_| {
            serde_json::from_str::<Vec<VideoCard>>(&json).map(|cards| {
                cards
                    .into_iter()
                    .map(FeedEntry::from_card)
                    .collect::<Vec<_>>()
            })
        })
        .ok();
    let Some(entries) = entries else {
        let _ = conn.execute(
            "DELETE FROM feed_cache WHERE cache_key = ?1",
            params![cache_key],
        );
        return Ok(None);
    };
    let _ = conn.execute(
        "UPDATE feed_cache SET last_accessed = MAX(last_accessed, ?2) WHERE cache_key = ?1",
        params![cache_key, now],
    );
    Ok(Some(CachedSearch {
        entries,
        is_stale: now.saturating_sub(created_at) > FEED_FRESH_SECS,
    }))
}

pub fn clear_all_caches(
    conn: &mut Connection,
    paths: &StoragePaths,
    index: Option<&RwLock<HashMap<String, i64>>>,
) -> Result<(), AppError> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| AppError::Storage(format!("begin clear caches: {e}")))?;
    tx.execute("DELETE FROM thumb_cache_index", [])
        .map_err(|e| AppError::Storage(format!("clear thumb index: {e}")))?;
    tx.execute("DELETE FROM video_meta_cache", [])
        .map_err(|e| AppError::Storage(format!("clear meta cache: {e}")))?;
    tx.execute("DELETE FROM feed_cache", [])
        .map_err(|e| AppError::Storage(format!("clear feed cache: {e}")))?;
    tx.commit()
        .map_err(|e| AppError::Storage(format!("commit clear caches: {e}")))?;

    if let Some(lock) = index {
        lock.write().unwrap_or_else(|e| e.into_inner()).clear();
    }
    if let Ok(rd) = fs::read_dir(&paths.thumbs_dir) {
        for ent in rd.flatten() {
            let _ = fs::remove_file(ent.path());
        }
    }
    Ok(())
}

pub fn collect_cache_stats(conn: &Connection, paths: &StoragePaths) -> (u64, u64, u64, u64) {
    let cache_db_bytes = fs::metadata(paths.cache_db_path())
        .map(|m| m.len())
        .unwrap_or(0);
    let (thumb_disk_bytes, thumb_disk_count): (i64, i64) = conn
        .query_row(
            "SELECT COALESCE(SUM(byte_len), 0), COUNT(*) FROM thumb_cache_index",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0));
    let meta_entry_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM video_meta_cache", [], |r| r.get(0))
        .unwrap_or(0);
    (
        cache_db_bytes,
        thumb_disk_bytes.max(0) as u64,
        thumb_disk_count.max(0) as u64,
        meta_entry_count.max(0) as u64,
    )
}

fn is_safe_meta_video_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Chapter;
    use crate::storage::schema::open_cache_db;

    #[test]
    fn profiled_cache_keys_isolate_local_profiles_and_keep_legacy_valid() {
        // Legacy unscoped keys stay cacheable (pre-identity rows keep
        // loading); profile-scoped feed keys are validated structurally and
        // reject non-profile garbage.
        assert!(is_public_cacheable_feed_key("feed:home_public"));
        assert!(
            profiled_feed_cache_key("feed:home_public", 3).as_deref() == Some("feed:home_public:3")
        );
        assert!(profiled_feed_cache_key("feed:music", 7).as_deref() == Some("feed:music:7"));
        assert!(is_public_cacheable_feed_key("feed:home_public:3"));
        assert!(is_public_cacheable_feed_key("feed:home_public:999999"));
        // Invalid profile tags / bases never produce a key.
        assert_eq!(profiled_feed_cache_key("feed:home_public", 0), None);
        assert_eq!(profiled_feed_cache_key("feed:home_public", -2), None);
        assert_eq!(profiled_feed_cache_key("feed:home_public", 1_000_000), None);
        assert_eq!(profiled_feed_cache_key("feed:subscriptions", 3), None);
        assert!(!is_public_cacheable_feed_key("feed:home_public:0"));
        assert!(!is_public_cacheable_feed_key("feed:home_public:x"));
        assert!(!is_public_cacheable_feed_key("feed:home_public:3:4"));
        assert!(!is_public_cacheable_feed_key("feed:subscriptions:3"));

        // Search keys: profile-scoped digests are the same digest as the
        // legacy key with a profile tag; legacy keys stay valid; junk with a
        // `search:p` prefix that is not a valid profile tag is rejected.
        let legacy = search_cache_key("rust lang", "All", None);
        let scoped = profiled_search_cache_key(3, "rust lang", "All", None).unwrap();
        assert_eq!(
            scoped,
            format!("search:p3:{}", legacy.strip_prefix("search:").unwrap())
        );
        assert!(is_public_cacheable_feed_key(&scoped));
        assert!(is_public_cacheable_feed_key(&legacy));
        assert_eq!(profiled_search_cache_key(0, "q", "All", None), None);
        assert_eq!(profiled_search_cache_key(-1, "q", "All", None), None);
        assert!(!is_public_cacheable_feed_key("search:p0:abcdef"));
        assert!(!is_public_cacheable_feed_key("search:p:abcdef"));
        assert!(!is_public_cacheable_feed_key("search:p3:"));
        assert!(!is_public_cacheable_feed_key("search:p3:xyznot"));

        // Two local profiles never share rows: each stores and loads only
        // its own scoped key.
        let dir = TestTempDir::new("identity_keys");
        let paths = StoragePaths::for_root(dir.path());
        paths.ensure_dirs().unwrap();
        let cache = open_cache_db(&paths.cache_db_path()).unwrap();
        let card = VideoCard {
            id: "ccccccccccc".into(),
            title: "Scoped card".into(),
            ..Default::default()
        };
        let key_a = profiled_feed_cache_key("feed:home_public", 1).unwrap();
        let key_b = profiled_feed_cache_key("feed:home_public", 2).unwrap();
        store_feed_cache(&cache, &key_a, &[card], 1000).unwrap();
        assert!(
            load_feed_cache(&cache, &key_a, 1100)
                .unwrap()
                .is_some_and(|c| c.cards.len() == 1)
        );
        assert!(load_feed_cache(&cache, &key_b, 1100).unwrap().is_none());
        // The legacy unscoped row is a different row too (no bleed).
        assert!(
            load_feed_cache(&cache, "feed:home_public", 1100)
                .unwrap()
                .is_none()
        );
    }

    struct TestTempDir(PathBuf);

    impl TestTempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(1);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("yt_rs_disk_cache_{tag}_{}_{n}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TestTempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample_png_bytes() -> Vec<u8> {
        // Minimal 1x1 RGBA PNG encoded via image crate so decode checks pass.
        let img = image::RgbaImage::from_pixel(1, 1, image::Rgba([20, 40, 60, 255]));
        let mut buf = Vec::new();
        let dyn_img = image::DynamicImage::ImageRgba8(img);
        dyn_img
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("encode png");
        buf
    }

    #[test]
    fn thumb_key_prevents_path_traversal_and_enforces_cache_control() {
        let dir = TestTempDir::new("keys");
        let paths = StoragePaths::for_root(dir.path());
        paths.ensure_dirs().unwrap();
        let k = thumb_cache_key("https://i.ytimg.com/vi/../../../etc/passwd.jpg");
        assert!(is_valid_sha1_hex(&k));
        assert!(
            safe_thumb_path(&paths, &k)
                .unwrap()
                .starts_with(&paths.thumbs_dir)
        );
        assert!(safe_thumb_path(&paths, "../evil").is_none());
        assert!(safe_thumb_path(&paths, "a/b").is_none());

        assert_eq!(parse_thumb_cache_directives(Some("public, no-store")), None);
        assert_eq!(
            parse_thumb_cache_directives(Some("private, max-age=3600")),
            None
        );
        assert_eq!(parse_thumb_cache_directives(Some("max-age=0")), None);
        assert_eq!(
            parse_thumb_cache_directives(Some("public, max-age=600")),
            Some(600)
        );
        assert_eq!(parse_thumb_cache_directives(None), Some(THUMB_TTL_SECS));
    }

    #[test]
    fn thumb_lru_eviction_expiration_corrupt_recovery_and_clear_cache() {
        let dir = TestTempDir::new("lru");
        let paths = StoragePaths::for_root(dir.path());
        paths.ensure_dirs().unwrap();
        let mut cache = open_cache_db(&paths.cache_db_path()).unwrap();

        let k1 = thumb_cache_key("https://example.com/1.png");
        let k2 = thumb_cache_key("https://example.com/2.png");
        let k3 = thumb_cache_key("https://example.com/3.png");
        let png = sample_png_bytes();
        let p1 = safe_thumb_path(&paths, &k1).unwrap();
        let p2 = safe_thumb_path(&paths, &k2).unwrap();
        let p3 = safe_thumb_path(&paths, &k3).unwrap();
        platform::write_atomic(&p1, &png).unwrap();
        platform::write_atomic(&p2, &png).unwrap();
        platform::write_atomic(&p3, &png).unwrap();

        // k1 expires at t=100; k2 and k3 each weigh 100 bytes logically.
        upsert_thumb_entry(&cache, &k1, "u1", "image/png", 100, 10, 100).unwrap();
        upsert_thumb_entry(&cache, &k2, "u2", "image/png", 100, 20, 5_000).unwrap();
        upsert_thumb_entry(&cache, &k3, "u3", "image/png", 100, 30, 5_000).unwrap();

        let mut touches = HashMap::new();
        touches.insert(k2.clone(), 400);
        touch_thumb_batch(&mut cache, &touches).unwrap();

        // At now=200, k1 is expired (deleted), leaving k2 (last_accessed=400) & k3 (created=30).
        // Budget 120 forces LRU eviction of k3!
        let evicted = prune_thumbs_to_budget(&mut cache, &paths, None, 120, 200).unwrap();
        assert_eq!(evicted, 2);
        assert!(!p1.exists());
        assert!(p2.exists());
        assert!(!p3.exists());

        // Corrupt image file triggers fallback miss and removes bad file via DiskThumbBacking.
        let idx = Arc::new(RwLock::new(
            load_thumb_index(&mut cache, &paths, 200).unwrap(),
        ));
        assert!(idx.read().unwrap().contains_key(&k2));
        fs::write(&p2, b"not-an-image").unwrap();
        let backing = DiskThumbBacking::new(
            paths.thumbs_dir.clone(),
            1024 * 1024,
            Arc::new(AtomicBool::new(false)),
            Arc::clone(&idx),
            None,
        );
        assert!(
            backing
                .try_read_bytes("https://example.com/2.png")
                .is_none()
        );
        assert!(!p2.exists());
        let (_hits, misses) = backing.stats();
        assert_eq!(misses, 1);

        // Private mode suppresses reads & writes cleanly.
        let priv_flag = Arc::new(AtomicBool::new(true));
        let priv_backing = DiskThumbBacking::new(
            paths.thumbs_dir.clone(),
            1024 * 1024,
            priv_flag,
            Arc::clone(&idx),
            None,
        );
        priv_backing.store_bytes("https://example.com/priv.png", "image/png", 3600, &png);
        assert!(
            !safe_thumb_path(&paths, &thumb_cache_key("https://example.com/priv.png"))
                .unwrap()
                .exists()
        );

        // Clear caches leaves nothing in cache.db or thumbs/.
        clear_all_caches(&mut cache, &paths, Some(&idx)).unwrap();
        let (_, _, count, _) = collect_cache_stats(&cache, &paths);
        assert_eq!(count, 0);
    }

    #[test]
    fn metadata_and_public_feed_cache_exclude_tokens_and_private_feeds() {
        let dir = TestTempDir::new("meta");
        let paths = StoragePaths::for_root(dir.path());
        paths.ensure_dirs().unwrap();
        let cache = open_cache_db(&paths.cache_db_path()).unwrap();

        let details = WatchDetails {
            title: "Demo".into(),
            channel: "Chan".into(),
            channel_id: "UC1234567890123456789012".into(),
            channel_avatar: "https://yt3.ggpht.com/a.jpg".into(),
            subscribers: "100".into(),
            views: "500 views".into(),
            published: "Today".into(),
            description: "Desc".into(),
            chapters: vec![Chapter {
                label: "0:00".into(),
                title: "Start".into(),
                secs: 0.0,
            }],
            related: vec![],
            related_token: None,
            comments_token: Some("SECRET_CONT_TOKEN".into()),
            ..Default::default()
        };
        store_video_meta(&cache, "dQw4w9WgXcQ", &details, 1000).unwrap();
        let fresh = load_video_meta(&cache, "dQw4w9WgXcQ", 1100)
            .unwrap()
            .unwrap();
        assert!(!fresh.is_stale);
        assert!(fresh.details.comments_token.is_none());
        assert_eq!(fresh.details.channel_id, "UC1234567890123456789012");

        let stale = load_video_meta(&cache, "dQw4w9WgXcQ", 1000 + META_FRESH_SECS + 10)
            .unwrap()
            .unwrap();
        assert!(stale.is_stale);

        let expired = load_video_meta(&cache, "dQw4w9WgXcQ", 1000 + META_MAX_AGE_SECS + 1).unwrap();
        assert!(expired.is_none());

        // Auth-dependent feeds are never persisted in feed_cache.
        store_feed_cache(&cache, "feed:subscriptions", &[], 1000).unwrap();
        assert!(
            load_feed_cache(&cache, "feed:subscriptions", 1000)
                .unwrap()
                .is_none()
        );
        store_feed_cache(&cache, "feed:music", &[], 1000).unwrap();
        assert!(
            load_feed_cache(&cache, "feed:music", 1100)
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn search_entries_cache_round_trip_and_legacy_video_rows_stay_readable() {
        use crate::api::{DiscoveryLink, RemoteTarget};

        let dir = TestTempDir::new("search");
        let paths = StoragePaths::for_root(dir.path());
        paths.ensure_dirs().unwrap();
        let cache = open_cache_db(&paths.cache_db_path()).unwrap();
        let key = search_cache_key("rust lang", "All", None);

        let video = VideoCard {
            id: "aaaaaaaaaaa".into(),
            title: "Video A".into(),
            channel: "Chan A".into(),
            ..Default::default()
        };
        let live = VideoCard {
            id: "bbbbbbbbbbb".into(),
            title: "Live B".into(),
            is_live: true,
            ..Default::default()
        };
        let playlist = DiscoveryLink {
            title: "Playlist C".into(),
            target: RemoteTarget::Playlist("PLtest0001".into()),
            owner: "Owner C".into(),
            video_count: "12 videos".into(),
            thumb_url: "https://i.ytimg.com/vi/a/hqdefault.jpg".into(),
        };
        let channel = DiscoveryLink {
            title: "Channel D".into(),
            target: RemoteTarget::Channel("UC0123456789012345678901".into()),
            owner: String::new(),
            video_count: String::new(),
            thumb_url: String::new(),
        };
        let entries = vec![
            FeedEntry::Video(video.clone()),
            FeedEntry::Live(live),
            FeedEntry::Playlist(playlist),
            FeedEntry::Channel(channel),
        ];
        store_search_entries_cache(&cache, &key, &entries, 1000).unwrap();
        let hit = load_search_entries_cache(&cache, &key, 1000)
            .unwrap()
            .unwrap();
        assert!(!hit.is_stale);
        assert_eq!(hit.entries, entries);

        let stale = load_search_entries_cache(&cache, &key, 1000 + FEED_FRESH_SECS + 1)
            .unwrap()
            .unwrap();
        assert!(stale.is_stale);
        assert!(
            load_search_entries_cache(&cache, &key, 1000 + FEED_MAX_AGE_SECS + 1)
                .unwrap()
                .is_none()
        );

        // Legacy video-only rows (written before FP4.5D.6B.1) decode as ordered Video entries.
        store_feed_cache(&cache, &key, std::slice::from_ref(&video), 1000).unwrap();
        let legacy = load_search_entries_cache(&cache, &key, 1000)
            .unwrap()
            .unwrap();
        assert_eq!(legacy.entries, vec![FeedEntry::Video(video)]);

        // Non-public feed keys are never written or read by the ordered entries cache.
        store_search_entries_cache(&cache, "feed:subscriptions", &entries, 1000).unwrap();
        assert!(
            load_search_entries_cache(&cache, "feed:subscriptions", 1000)
                .unwrap()
                .is_none()
        );
    }
}
