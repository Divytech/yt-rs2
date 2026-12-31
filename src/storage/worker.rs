use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, RwLock};
use std::thread::JoinHandle;

use eframe::egui;
use rusqlite::Connection;

use crate::api::{FeedEntry, VideoCard, WatchDetails};
use crate::error::AppError;

use super::backup::{self, BackupSummary};
use super::dirs::StoragePaths;
use super::disk_cache::{self, CachedFeed, CachedSearch, CachedWatchMeta, DiskThumbBacking};
use super::global::GlobalConfig;
use super::models::{
    CollectionItem, CollectionKind, DownloadRecord, GuestHistorySeeds, GuestSubFeed, HistoryEntry,
    LocalSubscription, ProfileSettings, ProfileSnapshot, QueueEntry, RepeatMode, ResumeEntry,
    SearchHistoryItem, StorageStats, SubFeedItem, SubscriptionSort, VideoLibraryFlags,
    WatchRecordInput,
};
use super::portability;
use super::repo_library;
use super::schema::{now_unix, open_cache_db, open_library_db};

const QUEUE_CAP: usize = 256;
pub const COLLECTION_PAGE_SIZE: usize = 100;

/// Signed-out Home Feed Part B1/B2 storage budgets (small, bounded request
/// budget by design): the watch-history seed *pool* read for the related flow
/// (B2 raises it so pagination can advance to other eligible seeds; the
/// initial build still requests only the first few), the watched-id filter
/// set size, cached sub-feed rows read for the guest Home (B2 raises the
/// on-device row window so cached uploads can page without network), and how
/// many subscribed channels one guest refresh re-checks.
const GUEST_SEED_LIMIT: usize = 12;
const GUEST_WATCHED_LIMIT: usize = 250;
const GUEST_SUB_FEED_ROWS: usize = 96;
const GUEST_SUB_REFRESH_CHANNELS: usize = 12;

/// Download manager backend: row cap for one profile's download history
/// read (the engine only needs recent history + the queue for recovery).
const DOWNLOADS_LIST_LIMIT: usize = 500;

pub enum StorageCmd {
    LoadSnapshot {
        epoch: u64,
        profile_id: i64,
    },
    CreateProfile {
        name: String,
    },
    RenameProfile {
        profile_id: i64,
        name: String,
    },
    DeleteProfile {
        epoch: u64,
        profile_id: i64,
        active_profile_id: i64,
    },
    SaveSettings {
        profile_id: i64,
        settings: ProfileSettings,
    },
    SaveQueue {
        profile_id: i64,
        queue: Vec<QueueEntry>,
        active_idx: Option<usize>,
        repeat: RepeatMode,
    },
    MarkWatched {
        epoch: u64,
        profile_id: i64,
        input: WatchRecordInput,
        watched: bool,
    },
    RecordWatch {
        profile_id: i64,
        save_history: bool,
        save_resume: bool,
        input: WatchRecordInput,
    },
    QueryHistory {
        epoch: u64,
        request: u64,
        profile_id: i64,
        query: String,
        limit: usize,
        offset: usize,
    },
    DeleteHistoryEntry {
        epoch: u64,
        profile_id: i64,
        video_id: String,
    },
    DeleteHistoryRange {
        epoch: u64,
        profile_id: i64,
        from_unix: i64,
        to_unix: i64,
    },
    ClearHistory {
        epoch: u64,
        profile_id: i64,
    },
    LookupResume {
        epoch: u64,
        profile_id: i64,
        video_id: String,
        channel_id: String,
        req_gen: u64,
    },
    ClearResume {
        profile_id: i64,
        video_id: String,
    },
    Subscribe {
        epoch: u64,
        profile_id: i64,
        sub: LocalSubscription,
    },
    Unsubscribe {
        epoch: u64,
        profile_id: i64,
        channel_id: String,
    },
    QuerySubscriptions {
        epoch: u64,
        request: u64,
        profile_id: i64,
        query: String,
        sort: SubscriptionSort,
    },
    /// Signed-out Home Feed Part A: live emptiness check of the active
    /// profile's watch history and local subscriptions for the guest Home
    /// states (never trust loading, storage failures or disabled history for
    /// emptiness — the reply carries explicit boolean answers).
    ProbeGuestHome {
        epoch: u64,
        profile_id: i64,
    },
    /// Signed-out Home Feed Part B1: bounded recent watch-history seeds (plus
    /// the bounded watched-id filter set) for the guest related flow. Replies
    /// with `StorageEvent::GuestHistorySeedsLoaded`; a storage failure replies
    /// `Err` (never an empty success — failures are not emptiness).
    GuestHistorySeeds {
        epoch: u64,
        profile_id: i64,
    },
    /// Signed-out Home Feed Part B1: cached recent subscription-feed rows plus
    /// the bounded channel list a guest refresh should re-check. Replies with
    /// `StorageEvent::GuestSubFeedLoaded`.
    GuestSubFeed {
        epoch: u64,
        profile_id: i64,
    },
    SaveSubscriptionFeed {
        epoch: u64,
        profile_id: i64,
        channel_id: String,
        avatar_url: Option<String>,
        items: Vec<SubFeedItem>,
        quiet: bool,
    },
    MarkSubscriptionChecked {
        epoch: u64,
        profile_id: i64,
        channel_id: String,
        quiet: bool,
    },
    CreatePlaylist {
        epoch: u64,
        profile_id: i64,
        name: String,
    },
    RenamePlaylist {
        epoch: u64,
        profile_id: i64,
        collection_id: i64,
        name: String,
    },
    DeletePlaylist {
        epoch: u64,
        profile_id: i64,
        collection_id: i64,
    },
    AddToCollection {
        epoch: u64,
        collection_id: i64,
        video_id: String,
        title: String,
        channel_name: String,
        duration: String,
        thumb_url: String,
    },
    ToggleBuiltinCollection {
        epoch: u64,
        profile_id: i64,
        kind: CollectionKind,
        video_id: String,
        channel_id: String,
        title: String,
        channel_name: String,
        duration: String,
        thumb_url: String,
    },
    RemoveFromCollection {
        epoch: u64,
        collection_id: i64,
        video_id: String,
    },
    MoveCollectionItem {
        epoch: u64,
        collection_id: i64,
        video_id: String,
        destination: crate::storage::models::CollectionMove,
    },
    TransferCollectionItem {
        epoch: u64,
        src_collection_id: i64,
        dst_collection_id: i64,
        video_id: String,
        remove_from_src: bool,
    },
    QueryCollectionItems {
        epoch: u64,
        request: u64,
        collection_id: i64,
        query: String,
        offset: usize,
    },
    LoadCollectionQueue {
        epoch: u64,
        request: u64,
        collection_id: i64,
        start_video_id: Option<String>,
    },
    RecordSearch {
        epoch: u64,
        profile_id: i64,
        query: String,
        limit: usize,
    },
    DeleteSearch {
        epoch: u64,
        profile_id: i64,
        query: String,
    },
    ClearSearchHistory {
        epoch: u64,
        profile_id: i64,
    },
    ClearProfileActivity {
        epoch: u64,
        profile_id: i64,
    },
    SaveGlobalConfig(GlobalConfig),
    RecordDiskThumb {
        key_sha1: String,
        url: String,
        mime: String,
        byte_len: i64,
        created_at: i64,
        expires_at: i64,
        max_bytes: u64,
    },
    TouchDiskThumb {
        key_sha1: String,
        at: i64,
    },
    InvalidateDiskThumb {
        key_sha1: String,
    },
    PruneDiskThumbs {
        max_bytes: u64,
    },
    StoreVideoMeta {
        video_id: String,
        details: Box<WatchDetails>,
    },
    LookupVideoMeta {
        video_id: String,
        reply: SyncSender<Option<CachedWatchMeta>>,
    },
    StoreFeedCache {
        cache_key: String,
        cards: Vec<VideoCard>,
    },
    LookupFeedCache {
        cache_key: String,
        reply: SyncSender<Option<CachedFeed>>,
    },
    StoreSearchCache {
        cache_key: String,
        entries: Vec<FeedEntry>,
    },
    LookupSearchCache {
        cache_key: String,
        reply: SyncSender<Option<CachedSearch>>,
    },
    /// Signed-out Home Feed Part B2 corrective (T7): persists the guest
    /// recommendations (typed mixed entries) in the shared `feed_cache`
    /// table under the profile- and region-scoped key. Quiet — a storage
    /// failure is a cache miss, never a user-visible error.
    StoreGuestFeedCache {
        cache_key: String,
        entries: Vec<FeedEntry>,
    },
    /// Signed-out Home Feed Part B2 corrective (T7): answers with
    /// [`StorageEvent::GuestFeedCacheLoaded`] (empty entries = no usable
    /// cache) for the profile- and region-scoped key.
    LookupGuestFeedCache {
        epoch: u64,
        cache_key: String,
    },
    ClearAllCaches {
        epoch: u64,
        profile_id: i64,
    },
    RefreshStorageStats {
        epoch: u64,
        profile_id: i64,
    },
    ExportLibraryJson {
        epoch: u64,
        profile_id: i64,
        dest: PathBuf,
    },
    ExportSubscriptionsCsv {
        epoch: u64,
        profile_id: i64,
        dest: PathBuf,
    },
    ExportPlaylistCsv {
        epoch: u64,
        collection_id: i64,
        dest: PathBuf,
    },
    ImportRemotePlaylist {
        epoch: u64,
        profile_id: i64,
        title: String,
        videos: Vec<VideoCard>,
    },
    ImportFile {
        epoch: u64,
        profile_id: i64,
        path: PathBuf,
    },
    CreateBackup {
        epoch: u64,
        profile_id: i64,
        tag: String,
        retention: usize,
    },
    RestoreBackup {
        epoch: u64,
        profile_id: i64,
        path: PathBuf,
        retention: usize,
    },
    DeleteBackup {
        epoch: u64,
        profile_id: i64,
        file_name: String,
    },
    ListBackups,
    /// Download manager backend: persist one download record (state
    /// transitions and debounced progress checkpoints from the engine).
    /// Errors are surfaced through [`StorageEvent::Error`] only.
    SaveDownloadRecord(DownloadRecord),
    /// Download manager backend: answer with
    /// [`StorageEvent::DownloadsLoaded`] (the profile's records, most
    /// recent first, bounded to 500 rows).
    QueryDownloads {
        epoch: u64,
        profile_id: i64,
    },
    /// Download manager backend: delete one download record.
    DeleteDownloadRecord {
        epoch: u64,
        profile_id: i64,
        download_id: u64,
    },
    /// Download manager backend (D3): answer with
    /// [`StorageEvent::DownloadsIdFloor`] — the highest allocated
    /// download id across **all** profiles, so the manager's id allocator
    /// can never re-allocate an id another profile already owns. The
    /// answer is global truth, so no epoch correlation is needed.
    QueryDownloadsIdFloor,
    FlushAndShutdown(mpsc::Sender<()>),
}

pub enum StorageEvent {
    Snapshot {
        epoch: u64,
        res: Result<Box<ProfileSnapshot>, AppError>,
    },
    HistoryLoaded {
        epoch: u64,
        request: u64,
        query: String,
        offset: usize,
        items: Vec<HistoryEntry>,
    },
    HistoryChanged(u64),
    ProfilesListed(Vec<super::models::ProfileSummary>),
    ResumeLoaded {
        epoch: u64,
        req_gen: u64,
        video_id: String,
        resume: Option<ResumeEntry>,
        flags: VideoLibraryFlags,
    },
    SubscriptionsLoaded {
        epoch: u64,
        request: u64,
        query: String,
        sort: SubscriptionSort,
        subs: Vec<LocalSubscription>,
        feed: Vec<SubFeedItem>,
    },
    /// Reply to [`StorageCmd::ProbeGuestHome`]: `history_empty` /
    /// `subscriptions_empty` are the live row-count answers for the guest
    /// Home states. A failed probe sends no event (the caller keeps the
    /// unknown state) so a storage failure is never mistaken for emptiness.
    GuestHomeProbed {
        epoch: u64,
        history_empty: bool,
        subscriptions_empty: bool,
    },
    /// Reply to [`StorageCmd::GuestHistorySeeds`]: the bounded recent seeds and
    /// watched filter set, or the storage error (an error is a failure, never
    /// an empty success).
    GuestHistorySeedsLoaded {
        epoch: u64,
        result: Result<GuestHistorySeeds, AppError>,
    },
    /// Reply to [`StorageCmd::GuestSubFeed`]: the cached recent sub-feed rows
    /// and the bounded guest refresh channel list, or the storage error.
    GuestSubFeedLoaded {
        epoch: u64,
        result: Result<GuestSubFeed, AppError>,
    },
    /// Signed-out Home Feed Part B2 corrective (T7): reply to
    /// [`StorageCmd::LookupGuestFeedCache`] — the persisted guest
    /// recommendations for the requested profile/region key (empty = no
    /// usable cache; a storage failure is a cache miss, never an error).
    GuestFeedCacheLoaded {
        epoch: u64,
        entries: Vec<FeedEntry>,
    },
    SubscriptionsChanged(u64),
    CollectionItemsLoaded {
        epoch: u64,
        request: u64,
        collection_id: i64,
        query: String,
        offset: usize,
        items: Vec<CollectionItem>,
    },
    CollectionsChanged {
        epoch: u64,
        collections: Vec<super::models::CollectionSummary>,
    },
    CollectionQueueLoaded {
        epoch: u64,
        request: u64,
        result: Result<Vec<QueueEntry>, AppError>,
    },
    WatchedIdsUpdated {
        epoch: u64,
        watched_ids: HashSet<String>,
    },
    SearchHistoryLoaded {
        epoch: u64,
        items: Vec<SearchHistoryItem>,
    },
    VideoFlagsUpdated {
        epoch: u64,
        video_id: String,
        flags: VideoLibraryFlags,
    },
    StatsUpdated {
        epoch: u64,
        stats: StorageStats,
    },
    BackupsListed(Vec<BackupSummary>),
    /// Download manager backend: reply to [`StorageCmd::QueryDownloads`].
    /// A storage error is an `Err` (never an empty success).
    DownloadsLoaded {
        epoch: u64,
        profile_id: i64,
        records: Result<Vec<DownloadRecord>, AppError>,
    },
    /// Download manager backend (D3): reply to
    /// [`StorageCmd::QueryDownloadsIdFloor`].
    DownloadsIdFloor {
        floor: Result<u64, AppError>,
    },
    Notice(u64, String),
    Error(AppError),
}

pub struct StorageWorker {
    tx: SyncSender<StorageCmd>,
    send_failed: Cell<bool>,
    rx: Receiver<StorageEvent>,
    join: Option<JoinHandle<()>>,
    paths: StoragePaths,
    thumb_index: Arc<RwLock<HashMap<String, i64>>>,
}

impl StorageWorker {
    pub fn spawn(
        paths: StoragePaths,
        initial_profile_id: i64,
        egui_ctx: Option<egui::Context>,
    ) -> Result<Self, AppError> {
        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<StorageCmd>(QUEUE_CAP);
        let (ev_tx, ev_rx) = mpsc::channel::<StorageEvent>();
        let worker_paths = paths.clone();
        let thumb_index = Arc::new(RwLock::new(HashMap::new()));
        let worker_index = Arc::clone(&thumb_index);
        let join = std::thread::Builder::new()
            .name("yt-db-worker".to_owned())
            .spawn(move || {
                let t0 = std::time::Instant::now();
                let opened = (|| {
                    worker_paths.ensure_dirs()?;
                    let lib = open_library_db(
                        &worker_paths.library_db_path(),
                        Some(&worker_paths.backups_dir),
                    )?;
                    let mut cache = open_cache_db(&worker_paths.cache_db_path())?;
                    let entries =
                        disk_cache::load_thumb_index(&mut cache, &worker_paths, now_unix())?;
                    *worker_index.write().unwrap_or_else(|e| e.into_inner()) = entries;
                    Ok::<_, AppError>((lib, cache))
                })();
                let (mut lib, mut cache) = match opened {
                    Ok(connections) => connections,
                    Err(e) => {
                        let _ = ev_tx.send(StorageEvent::Snapshot {
                            epoch: 1,
                            res: Err(e),
                        });
                        if let Some(ctx) = egui_ctx {
                            ctx.request_repaint();
                        }
                        return;
                    }
                };
                if crate::diagnostics::trace_enabled() {
                    println!(
                        "TRACE_STORAGE_INIT elapsed_ms={:.3}",
                        t0.elapsed().as_secs_f64() * 1000.0
                    );
                }
                let res =
                    build_snapshot(&worker_paths, &lib, &cache, initial_profile_id).map(Box::new);
                let _ = ev_tx.send(StorageEvent::Snapshot { epoch: 1, res });
                if let Some(ctx) = &egui_ctx {
                    ctx.request_repaint();
                }
                run_loop(
                    &worker_paths,
                    &mut lib,
                    &mut cache,
                    &worker_index,
                    cmd_rx,
                    ev_tx,
                    egui_ctx,
                );
                let _ = lib.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
                let _ = cache.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            })
            .map_err(|e| AppError::Storage(format!("spawn db worker: {e}")))?;
        Ok(Self {
            tx: cmd_tx,
            send_failed: Cell::new(false),
            rx: ev_rx,
            join: Some(join),
            paths,
            thumb_index,
        })
    }

    pub fn paths(&self) -> &StoragePaths {
        &self.paths
    }

    pub fn cmd_tx(&self) -> SyncSender<StorageCmd> {
        self.tx.clone()
    }

    pub fn disk_thumb_backing(
        &self,
        max_bytes: u64,
        private_mode: Arc<AtomicBool>,
    ) -> DiskThumbBacking {
        DiskThumbBacking::new(
            self.paths.thumbs_dir.clone(),
            max_bytes,
            private_mode,
            Arc::clone(&self.thumb_index),
            Some(self.tx.clone()),
        )
    }

    pub fn send(&self, cmd: StorageCmd) {
        self.try_send(cmd);
    }

    pub fn try_send(&self, cmd: StorageCmd) -> bool {
        let ok = self.tx.try_send(cmd).is_ok();
        if !ok {
            self.send_failed.set(true);
        }
        ok
    }

    /// Blocks until enqueued (unless worker exited) so shutdown/switch flushes never drop writes.
    pub fn send_blocking(&self, cmd: StorageCmd) -> bool {
        let ok = self.tx.send(cmd).is_ok();
        if !ok {
            self.send_failed.set(true);
        }
        ok
    }

    pub fn take_send_failure(&self) -> bool {
        self.send_failed.replace(false)
    }

    pub fn try_recv(&self) -> Option<StorageEvent> {
        self.rx.try_recv().ok()
    }

    pub fn shutdown_and_flush(&mut self) {
        if let Some(join) = self.join.take() {
            let (ack_tx, ack_rx) = mpsc::channel();
            if self.tx.send(StorageCmd::FlushAndShutdown(ack_tx)).is_ok() {
                let _ = ack_rx.recv_timeout(std::time::Duration::from_secs(3));
            }
            let _ = join.join();
        }
    }
}

impl Drop for StorageWorker {
    fn drop(&mut self) {
        self.shutdown_and_flush();
    }
}

fn build_stats(
    paths: &StoragePaths,
    lib: &Connection,
    cache: &Connection,
    profile_id: i64,
) -> Result<StorageStats, AppError> {
    let (history_count, subscription_count, playlist_count) =
        repo_library::library_counts(lib, profile_id)?;
    let library_db_bytes = std::fs::metadata(paths.library_db_path()).map_or(0, |m| m.len());
    let (cache_db_bytes, thumb_disk_bytes, thumb_disk_count, meta_entry_count) =
        disk_cache::collect_cache_stats(cache, paths);
    let backup_count = count_backup_files(&paths.backups_dir);
    Ok(StorageStats {
        library_db_bytes,
        cache_db_bytes,
        thumb_disk_bytes,
        thumb_disk_count,
        meta_entry_count,
        history_count,
        subscription_count,
        playlist_count,
        backup_count,
    })
}

fn count_backup_files(dir: &std::path::Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    rd.flatten()
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("ytdb"))
        .count() as u64
}

fn build_snapshot(
    paths: &StoragePaths,
    lib: &Connection,
    cache: &Connection,
    wanted_profile_id: i64,
) -> Result<ProfileSnapshot, AppError> {
    let profile_id = repo_library::resolve_active_profile(lib, wanted_profile_id)?;
    let profiles = repo_library::list_profiles(lib)?;
    let started = std::time::Instant::now();
    let settings = repo_library::load_profile_settings(lib, profile_id)?;
    if crate::diagnostics::trace_enabled() {
        println!(
            "TRACE_PROFILE_SETTINGS elapsed_ms={:.3}",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
    let collections = repo_library::list_collections(lib, profile_id)?;
    let history = repo_library::query_history(lib, profile_id, "", 100, 0)?;
    // ponytail: Track up to 50,000 watched video IDs in memory; upgrade when DB-side filtering replaces HashSet.
    let watched_ids = repo_library::list_watched_ids(lib, profile_id, 50_000)?;
    let subscriptions =
        repo_library::list_subscriptions(lib, profile_id, "", SubscriptionSort::Recent)?;
    let sub_feed = repo_library::list_subscription_feed(lib, profile_id, 100)?;
    let search_history = repo_library::list_search_history(lib, profile_id, "", 50)?;
    let (queue, queue_idx, queue_repeat) = if settings.persist_queue && !settings.private_mode {
        repo_library::load_queue_state(lib, profile_id)?
    } else {
        (Vec::new(), None, RepeatMode::Off)
    };
    let stats = build_stats(paths, lib, cache, profile_id)?;
    Ok(ProfileSnapshot {
        profile_id,
        profiles,
        settings,
        collections,
        history,
        watched_ids,
        subscriptions,
        sub_feed,
        search_history,
        queue,
        queue_idx,
        queue_repeat,
        stats,
    })
}

fn send_invalidation<T>(
    tx: &mpsc::Sender<StorageEvent>,
    result: Result<T, AppError>,
    event: StorageEvent,
) {
    let _ = tx.send(match result {
        Ok(_) => event,
        Err(e) => StorageEvent::Error(e),
    });
}

fn send_collection_list(
    lib: &Connection,
    tx: &mpsc::Sender<StorageEvent>,
    epoch: u64,
    profile_id: i64,
) {
    let _ = tx.send(match repo_library::list_collections(lib, profile_id) {
        Ok(collections) => StorageEvent::CollectionsChanged { epoch, collections },
        Err(e) => StorageEvent::Error(e),
    });
}

fn send_collections_changed(
    lib: &Connection,
    tx: &mpsc::Sender<StorageEvent>,
    epoch: u64,
    collection_id: i64,
) {
    let result = lib
        .query_row(
            "SELECT profile_id FROM collections WHERE id = ?1",
            [collection_id],
            |row| row.get(0),
        )
        .map_err(|e| AppError::Storage(format!("find collection owner: {e}")))
        .and_then(|id| repo_library::list_collections(lib, id));
    let _ = tx.send(match result {
        Ok(collections) => StorageEvent::CollectionsChanged { epoch, collections },
        Err(e) => StorageEvent::Error(e),
    });
}

fn run_loop(
    paths: &StoragePaths,
    lib: &mut Connection,
    cache: &mut Connection,
    thumb_index: &RwLock<HashMap<String, i64>>,
    rx: Receiver<StorageCmd>,
    tx: mpsc::Sender<StorageEvent>,
    egui_ctx: Option<egui::Context>,
) {
    let mut pending_touches: HashMap<String, i64> = HashMap::new();
    let mut inserts_since_prune: u32 = 0;
    let wake = || {
        if let Some(c) = &egui_ctx {
            c.request_repaint();
        }
    };
    while let Ok(cmd) = rx.recv() {
        match cmd {
            StorageCmd::LoadSnapshot { epoch, profile_id } => {
                let res = build_snapshot(paths, lib, cache, profile_id).map(Box::new);
                let _ = tx.send(StorageEvent::Snapshot { epoch, res });
                wake();
            }
            StorageCmd::CreateProfile { name } => {
                let result = repo_library::create_profile(lib, &name)
                    .and_then(|_| repo_library::list_profiles(lib));
                let _ = tx.send(match result {
                    Ok(profiles) => StorageEvent::ProfilesListed(profiles),
                    Err(e) => StorageEvent::Error(e),
                });
                wake();
            }
            StorageCmd::RenameProfile { profile_id, name } => {
                let result = repo_library::rename_profile(lib, profile_id, &name)
                    .and_then(|_| repo_library::list_profiles(lib));
                let _ = tx.send(match result {
                    Ok(profiles) => StorageEvent::ProfilesListed(profiles),
                    Err(e) => StorageEvent::Error(e),
                });
                wake();
            }
            StorageCmd::DeleteProfile {
                epoch,
                profile_id,
                active_profile_id,
            } => {
                match repo_library::delete_profile(lib, profile_id) {
                    Ok(fallback_id) => {
                        // Download manager backend: the profile's managed
                        // download files cascade with its rows.
                        let _ = std::fs::remove_dir_all(
                            paths.downloads_dir.join(profile_id.to_string()),
                        );
                        if profile_id == active_profile_id {
                            let res = build_snapshot(paths, lib, cache, fallback_id).map(Box::new);
                            let _ = tx.send(StorageEvent::Snapshot { epoch, res });
                        } else if let Ok(profiles) = repo_library::list_profiles(lib) {
                            let _ = tx.send(StorageEvent::ProfilesListed(profiles));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::SaveSettings {
                profile_id,
                settings,
            } => {
                if let Err(e) = repo_library::save_profile_settings(lib, profile_id, &settings) {
                    let _ = tx.send(StorageEvent::Error(e));
                    wake();
                }
            }
            StorageCmd::SaveQueue {
                profile_id,
                queue,
                active_idx,
                repeat,
            } => {
                if let Err(e) =
                    repo_library::save_queue_state(lib, profile_id, &queue, active_idx, repeat)
                {
                    let _ = tx.send(StorageEvent::Error(e));
                    wake();
                }
            }
            StorageCmd::MarkWatched {
                epoch,
                profile_id,
                input,
                watched,
            } => {
                match repo_library::set_video_watched(lib, profile_id, &input, watched) {
                    Ok(()) => {
                        if let Ok(watched_ids) =
                            repo_library::list_watched_ids(lib, profile_id, 50_000)
                        {
                            let _ = tx.send(StorageEvent::WatchedIdsUpdated { epoch, watched_ids });
                        }
                        let _ = tx.send(StorageEvent::HistoryChanged(epoch));
                    }
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::RecordWatch {
                profile_id,
                save_history,
                save_resume,
                input,
            } => {
                if let Err(e) =
                    repo_library::record_watch(lib, profile_id, save_history, save_resume, &input)
                {
                    let _ = tx.send(StorageEvent::Error(e));
                    wake();
                }
            }
            StorageCmd::QueryHistory {
                epoch,
                request,
                profile_id,
                query,
                limit,
                offset,
            } => {
                let event =
                    match repo_library::query_history(lib, profile_id, &query, limit + 1, offset) {
                        Ok(items) => StorageEvent::HistoryLoaded {
                            epoch,
                            request,
                            query,
                            offset,
                            items,
                        },
                        Err(e) => StorageEvent::Error(e),
                    };
                let _ = tx.send(event);
                wake();
            }
            StorageCmd::DeleteHistoryEntry {
                epoch,
                profile_id,
                video_id,
            } => {
                send_invalidation(
                    &tx,
                    repo_library::delete_history_entry(lib, profile_id, &video_id),
                    StorageEvent::HistoryChanged(epoch),
                );
                wake();
            }
            StorageCmd::DeleteHistoryRange {
                epoch,
                profile_id,
                from_unix,
                to_unix,
            } => {
                send_invalidation(
                    &tx,
                    repo_library::delete_history_range(lib, profile_id, from_unix, to_unix),
                    StorageEvent::HistoryChanged(epoch),
                );
                wake();
            }
            StorageCmd::ClearHistory { epoch, profile_id } => {
                send_invalidation(
                    &tx,
                    repo_library::clear_history(lib, profile_id),
                    StorageEvent::HistoryChanged(epoch),
                );
                // Signed-out Home Feed Part B2 corrective (T7): the persisted
                // guest recommendations were seeded from the cleared history —
                // drop them with it.
                let _ = disk_cache::drop_guest_feed_cache(cache, profile_id);
                wake();
            }
            StorageCmd::LookupResume {
                epoch,
                profile_id,
                video_id,
                channel_id,
                req_gen,
            } => {
                let resume = repo_library::get_resume(lib, profile_id, &video_id)
                    .ok()
                    .flatten();
                let flags =
                    repo_library::video_library_flags(lib, profile_id, &video_id, &channel_id)
                        .unwrap_or_default();
                let _ = tx.send(StorageEvent::ResumeLoaded {
                    epoch,
                    req_gen,
                    video_id,
                    resume,
                    flags,
                });
                wake();
            }
            StorageCmd::ClearResume {
                profile_id,
                video_id,
            } => {
                let _ = repo_library::clear_resume_entry(lib, profile_id, &video_id);
            }
            StorageCmd::Subscribe {
                epoch,
                profile_id,
                sub,
            } => {
                send_invalidation(
                    &tx,
                    repo_library::upsert_subscription(lib, profile_id, &sub),
                    StorageEvent::SubscriptionsChanged(epoch),
                );
                // Signed-out Home Feed Part B2 corrective (T7): the persisted
                // guest recommendations were built from the old subscription
                // set — drop them with the change.
                let _ = disk_cache::drop_guest_feed_cache(cache, profile_id);
                wake();
            }
            StorageCmd::Unsubscribe {
                epoch,
                profile_id,
                channel_id,
            } => {
                send_invalidation(
                    &tx,
                    repo_library::remove_subscription(lib, profile_id, &channel_id),
                    StorageEvent::SubscriptionsChanged(epoch),
                );
                let _ = disk_cache::drop_guest_feed_cache(cache, profile_id);
                wake();
            }
            StorageCmd::QuerySubscriptions {
                epoch,
                request,
                profile_id,
                query,
                sort,
            } => {
                let result = repo_library::list_subscriptions(lib, profile_id, &query, sort)
                    .and_then(|subs| {
                        repo_library::list_subscription_feed(lib, profile_id, 100)
                            .map(|feed| (subs, feed))
                    });
                let _ = tx.send(match result {
                    Ok((subs, feed)) => StorageEvent::SubscriptionsLoaded {
                        epoch,
                        request,
                        query,
                        sort,
                        subs,
                        feed,
                    },
                    Err(e) => StorageEvent::Error(e),
                });
                wake();
            }
            StorageCmd::ProbeGuestHome { epoch, profile_id } => {
                // Signed-out Home Feed Part A: live row-count answers for the
                // guest Home states. A failed probe stays silent (no event) so
                // an unavailable storage layer can never read as "empty".
                if let Ok((history_count, subscription_count, _)) =
                    repo_library::library_counts(lib, profile_id)
                {
                    let _ = tx.send(StorageEvent::GuestHomeProbed {
                        epoch,
                        history_empty: history_count == 0,
                        subscriptions_empty: subscription_count == 0,
                    });
                }
                wake();
            }
            StorageCmd::GuestHistorySeeds { epoch, profile_id } => {
                // Signed-out Home Feed Part B1: bounded recent seeds + the
                // watched filter set. Failures reply Err (never empty Ok) so
                // a storage failure can't read as an empty profile.
                let result = repo_library::guest_history_seeds(lib, profile_id, GUEST_SEED_LIMIT)
                    .and_then(|seeds| {
                        repo_library::guest_watched_ids(lib, profile_id, GUEST_WATCHED_LIMIT)
                            .map(|watched| GuestHistorySeeds { seeds, watched })
                    });
                let _ = tx.send(StorageEvent::GuestHistorySeedsLoaded { epoch, result });
                wake();
            }
            StorageCmd::GuestSubFeed { epoch, profile_id } => {
                // Signed-out Home Feed Part B1: cached recent sub-feed rows and
                // the bounded refresh channel list (the same repo query the
                // Subscriptions view uses, at a guest budget). Part B2 also
                // returns the profile's genuine cached channel avatars so
                // guest cards carry real artwork without per-video requests.
                let result =
                    repo_library::list_subscription_feed(lib, profile_id, GUEST_SUB_FEED_ROWS)
                        .and_then(|items| {
                            repo_library::guest_sub_refresh_channels(
                                lib,
                                profile_id,
                                GUEST_SUB_REFRESH_CHANNELS,
                            )
                            .map(|refresh_channels| GuestSubFeed {
                                items,
                                refresh_channels,
                                channel_avatars: repo_library::guest_channel_avatars(
                                    lib, profile_id,
                                )
                                .unwrap_or_default(),
                            })
                        });
                let _ = tx.send(StorageEvent::GuestSubFeedLoaded { epoch, result });
                wake();
            }
            StorageCmd::SaveSubscriptionFeed {
                epoch,
                profile_id,
                channel_id,
                avatar_url,
                items,
                quiet,
            } => {
                let res = repo_library::upsert_subscription_feed(
                    lib,
                    profile_id,
                    &channel_id,
                    avatar_url.as_deref(),
                    &items,
                );
                if let Err(e) = res {
                    let _ = tx.send(StorageEvent::Error(e));
                    wake();
                } else if !quiet {
                    let _ = tx.send(StorageEvent::SubscriptionsChanged(epoch));
                    wake();
                }
            }
            StorageCmd::MarkSubscriptionChecked {
                epoch,
                profile_id,
                channel_id,
                quiet,
            } => {
                let res = repo_library::mark_subscription_checked(lib, profile_id, &channel_id);
                if let Err(e) = res {
                    let _ = tx.send(StorageEvent::Error(e));
                    wake();
                } else if !quiet {
                    let _ = tx.send(StorageEvent::SubscriptionsChanged(epoch));
                    wake();
                }
            }
            StorageCmd::CreatePlaylist {
                epoch,
                profile_id,
                name,
            } => {
                match repo_library::create_playlist(lib, profile_id, &name) {
                    Ok(id) => send_collections_changed(lib, &tx, epoch, id),
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::RenamePlaylist {
                epoch,
                profile_id,
                collection_id,
                name,
            } => {
                if let Err(e) = repo_library::rename_playlist(lib, profile_id, collection_id, &name)
                {
                    let _ = tx.send(StorageEvent::Error(e));
                } else {
                    send_collection_list(lib, &tx, epoch, profile_id);
                }
                wake();
            }
            StorageCmd::DeletePlaylist {
                epoch,
                profile_id,
                collection_id,
            } => {
                if let Err(e) = repo_library::delete_playlist(lib, profile_id, collection_id) {
                    let _ = tx.send(StorageEvent::Error(e));
                } else {
                    send_collection_list(lib, &tx, epoch, profile_id);
                }
                wake();
            }
            StorageCmd::AddToCollection {
                epoch,
                collection_id,
                video_id,
                title,
                channel_name,
                duration,
                thumb_url,
            } => {
                if let Err(e) = repo_library::add_item_to_collection(
                    lib,
                    collection_id,
                    &video_id,
                    &title,
                    &channel_name,
                    &duration,
                    &thumb_url,
                ) {
                    let _ = tx.send(StorageEvent::Error(e));
                } else {
                    send_collections_changed(lib, &tx, epoch, collection_id);
                }
                wake();
            }
            StorageCmd::ToggleBuiltinCollection {
                epoch,
                profile_id,
                kind,
                video_id,
                channel_id,
                title,
                channel_name,
                duration,
                thumb_url,
            } => {
                if let Ok(cid) = repo_library::resolve_builtin_collection_id(lib, profile_id, kind)
                {
                    let flags =
                        repo_library::video_library_flags(lib, profile_id, &video_id, &channel_id)
                            .unwrap_or_default();
                    let present = match kind {
                        CollectionKind::WatchLater => flags.in_watch_later,
                        CollectionKind::Favorites => flags.in_favorites,
                        CollectionKind::Playlist => false,
                    };
                    let res = if present {
                        repo_library::remove_item_from_collection(lib, cid, &video_id)
                    } else {
                        repo_library::add_item_to_collection(
                            lib,
                            cid,
                            &video_id,
                            &title,
                            &channel_name,
                            &duration,
                            &thumb_url,
                        )
                        .map(|_| ())
                    };
                    if let Err(e) = res {
                        let _ = tx.send(StorageEvent::Error(e));
                    } else {
                        let next_flags = repo_library::video_library_flags(
                            lib,
                            profile_id,
                            &video_id,
                            &channel_id,
                        )
                        .unwrap_or_default();
                        send_collections_changed(lib, &tx, epoch, cid);
                        let _ = tx.send(StorageEvent::VideoFlagsUpdated {
                            epoch,
                            video_id,
                            flags: next_flags,
                        });
                    }
                    wake();
                }
            }
            StorageCmd::RemoveFromCollection {
                epoch,
                collection_id,
                video_id,
            } => {
                match repo_library::remove_item_from_collection(lib, collection_id, &video_id) {
                    Ok(()) => send_collections_changed(lib, &tx, epoch, collection_id),
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::MoveCollectionItem {
                epoch,
                collection_id,
                video_id,
                destination,
            } => {
                match repo_library::move_collection_item(lib, collection_id, &video_id, destination)
                {
                    Ok(()) => send_collections_changed(lib, &tx, epoch, collection_id),
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::TransferCollectionItem {
                epoch,
                src_collection_id,
                dst_collection_id,
                video_id,
                remove_from_src,
            } => {
                match repo_library::transfer_collection_item(
                    lib,
                    src_collection_id,
                    dst_collection_id,
                    &video_id,
                    remove_from_src,
                ) {
                    Ok(()) => send_collections_changed(lib, &tx, epoch, src_collection_id),
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::QueryCollectionItems {
                epoch,
                request,
                collection_id,
                query,
                offset,
            } => {
                let event = match repo_library::query_collection_items(
                    lib,
                    collection_id,
                    &query,
                    COLLECTION_PAGE_SIZE + 1,
                    offset,
                ) {
                    Ok(items) => StorageEvent::CollectionItemsLoaded {
                        epoch,
                        request,
                        collection_id,
                        query,
                        offset,
                        items,
                    },
                    Err(e) => StorageEvent::Error(e),
                };
                let _ = tx.send(event);
                wake();
            }
            StorageCmd::LoadCollectionQueue {
                epoch,
                request,
                collection_id,
                start_video_id,
            } => {
                let result = repo_library::collection_queue_entries(
                    lib,
                    collection_id,
                    start_video_id.as_deref(),
                );
                let _ = tx.send(StorageEvent::CollectionQueueLoaded {
                    epoch,
                    request,
                    result,
                });
                wake();
            }
            StorageCmd::RecordSearch {
                epoch,
                profile_id,
                query,
                limit,
            } => {
                let _ = repo_library::record_search(lib, profile_id, &query, limit);
                if let Ok(items) = repo_library::list_search_history(lib, profile_id, "", 50) {
                    let _ = tx.send(StorageEvent::SearchHistoryLoaded { epoch, items });
                    wake();
                }
            }
            StorageCmd::DeleteSearch {
                epoch,
                profile_id,
                query,
            } => {
                let _ = repo_library::delete_search_entry(lib, profile_id, &query);
                if let Ok(items) = repo_library::list_search_history(lib, profile_id, "", 50) {
                    let _ = tx.send(StorageEvent::SearchHistoryLoaded { epoch, items });
                    wake();
                }
            }
            StorageCmd::ClearSearchHistory { epoch, profile_id } => {
                let _ = repo_library::clear_search_history(lib, profile_id);
                let _ = tx.send(StorageEvent::SearchHistoryLoaded {
                    epoch,
                    items: Vec::new(),
                });
                wake();
            }
            StorageCmd::ClearProfileActivity { epoch, profile_id } => {
                let _ = repo_library::clear_profile_activity_data(lib, profile_id);
                let res = build_snapshot(paths, lib, cache, profile_id).map(Box::new);
                let _ = tx.send(StorageEvent::Snapshot { epoch, res });
                let _ = tx.send(StorageEvent::Notice(
                    epoch,
                    "Cleared local history, resume positions, and search history.".into(),
                ));
                wake();
            }
            StorageCmd::SaveGlobalConfig(cfg) => {
                if let Err(e) = cfg.save(&paths.global_config_path()) {
                    let _ = tx.send(StorageEvent::Error(e));
                    wake();
                }
            }
            StorageCmd::RecordDiskThumb {
                key_sha1,
                url,
                mime,
                byte_len,
                created_at,
                expires_at,
                max_bytes,
            } => {
                let _ = disk_cache::upsert_thumb_entry(
                    cache, &key_sha1, &url, &mime, byte_len, created_at, expires_at,
                );
                inserts_since_prune = inserts_since_prune.saturating_add(1);
                if inserts_since_prune >= 8 {
                    inserts_since_prune = 0;
                    if !pending_touches.is_empty() {
                        let _ = disk_cache::touch_thumb_batch(cache, &pending_touches);
                        pending_touches.clear();
                    }
                    let _ = disk_cache::prune_thumbs_to_budget(
                        cache,
                        paths,
                        Some(thumb_index),
                        max_bytes,
                        now_unix(),
                    );
                }
            }
            StorageCmd::TouchDiskThumb { key_sha1, at } => {
                pending_touches
                    .entry(key_sha1)
                    .and_modify(|prev| *prev = (*prev).max(at))
                    .or_insert(at);
                if pending_touches.len() >= 16 {
                    let _ = disk_cache::touch_thumb_batch(cache, &pending_touches);
                    pending_touches.clear();
                }
            }
            StorageCmd::InvalidateDiskThumb { key_sha1 } => {
                pending_touches.remove(&key_sha1);
                let _ = disk_cache::invalidate_thumb_entry(cache, paths, &key_sha1);
            }
            StorageCmd::PruneDiskThumbs { max_bytes } => {
                if !pending_touches.is_empty() {
                    let _ = disk_cache::touch_thumb_batch(cache, &pending_touches);
                    pending_touches.clear();
                }
                let _ = disk_cache::prune_thumbs_to_budget(
                    cache,
                    paths,
                    Some(thumb_index),
                    max_bytes,
                    now_unix(),
                );
            }
            StorageCmd::StoreVideoMeta { video_id, details } => {
                let _ = disk_cache::store_video_meta(cache, &video_id, &details, now_unix());
            }
            StorageCmd::LookupVideoMeta { video_id, reply } => {
                let res = disk_cache::load_video_meta(cache, &video_id, now_unix())
                    .ok()
                    .flatten();
                let _ = reply.send(res);
            }
            StorageCmd::StoreFeedCache { cache_key, cards } => {
                let _ = disk_cache::store_feed_cache(cache, &cache_key, &cards, now_unix());
            }
            StorageCmd::LookupFeedCache { cache_key, reply } => {
                let res = disk_cache::load_feed_cache(cache, &cache_key, now_unix())
                    .ok()
                    .flatten();
                let _ = reply.send(res);
            }
            StorageCmd::StoreSearchCache { cache_key, entries } => {
                let _ =
                    disk_cache::store_search_entries_cache(cache, &cache_key, &entries, now_unix());
            }
            StorageCmd::LookupSearchCache { cache_key, reply } => {
                let res = disk_cache::load_search_entries_cache(cache, &cache_key, now_unix())
                    .ok()
                    .flatten();
                let _ = reply.send(res);
            }
            // Signed-out Home Feed Part B2 corrective (T7): the persisted guest
            // recommendations — quiet upsert; a storage failure is a cache miss.
            StorageCmd::StoreGuestFeedCache { cache_key, entries } => {
                let _ = disk_cache::store_guest_feed_cache(cache, &cache_key, &entries, now_unix());
            }
            StorageCmd::LookupGuestFeedCache { epoch, cache_key } => {
                let entries = disk_cache::load_guest_feed_cache(cache, &cache_key, now_unix())
                    .unwrap_or_default();
                let _ = tx.send(StorageEvent::GuestFeedCacheLoaded { epoch, entries });
                wake();
            }
            StorageCmd::ClearAllCaches { epoch, profile_id } => {
                pending_touches.clear();
                match disk_cache::clear_all_caches(cache, paths, Some(thumb_index)) {
                    Ok(()) => {
                        if let Ok(stats) = build_stats(paths, lib, cache, profile_id) {
                            let _ = tx.send(StorageEvent::StatsUpdated { epoch, stats });
                        }
                        let _ = tx.send(StorageEvent::Notice(epoch,
                            "Cleared disposable thumbnail and metadata caches (user library kept intact)."
                                .into(),
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::RefreshStorageStats { epoch, profile_id } => {
                if !pending_touches.is_empty() {
                    let _ = disk_cache::touch_thumb_batch(cache, &pending_touches);
                    pending_touches.clear();
                }
                match build_stats(paths, lib, cache, profile_id) {
                    Ok(stats) => {
                        let _ = tx.send(StorageEvent::StatsUpdated { epoch, stats });
                    }
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::ExportLibraryJson {
                epoch,
                profile_id,
                dest,
            } => {
                match portability::export_profile_json(lib, profile_id, &dest) {
                    Ok(()) => {
                        let _ = tx.send(StorageEvent::Notice(
                            epoch,
                            format!(
                                "Exported library to {}",
                                dest.file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("export.json")
                            ),
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::ExportSubscriptionsCsv {
                epoch,
                profile_id,
                dest,
            } => {
                match portability::export_subscriptions_csv(lib, profile_id, &dest) {
                    Ok(()) => {
                        let _ = tx.send(StorageEvent::Notice(
                            epoch,
                            format!(
                                "Exported subscriptions to {}",
                                dest.file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("subscriptions.csv")
                            ),
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::ExportPlaylistCsv {
                epoch,
                collection_id,
                dest,
            } => {
                match portability::export_playlist_csv(lib, collection_id, &dest) {
                    Ok(()) => {
                        let _ = tx.send(StorageEvent::Notice(
                            epoch,
                            format!(
                                "Exported playlist to {}",
                                dest.file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("playlist.csv")
                            ),
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::ImportRemotePlaylist {
                epoch,
                profile_id,
                title,
                videos,
            } => {
                match portability::import_remote_playlist(lib, profile_id, &title, videos) {
                    Ok(()) => {
                        match repo_library::list_collections(lib, profile_id) {
                            Ok(collections) => {
                                let _ = tx
                                    .send(StorageEvent::CollectionsChanged { epoch, collections });
                            }
                            Err(e) => {
                                let _ = tx.send(StorageEvent::Error(e));
                            }
                        }
                        let _ = tx.send(StorageEvent::Notice(
                            epoch,
                            tr!(phase6_playlist_imported).into(),
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::ImportFile {
                epoch,
                profile_id,
                path,
            } => {
                match portability::import_from_path(lib, profile_id, &path) {
                    Ok(summary) => {
                        let res = build_snapshot(paths, lib, cache, profile_id).map(Box::new);
                        let _ = tx.send(StorageEvent::Snapshot { epoch, res });
                        let _ = tx.send(StorageEvent::Notice(
                            epoch,
                            format!(
                                "Imported {} ({} subs, {} playlists, {} items, {} history, {} resume, {} searches)",
                                summary.format_label,
                                summary.subscriptions_added,
                                summary.playlists_created,
                                summary.playlist_items_added,
                                summary.history_added,
                                summary.resume_added,
                                summary.searches_added,
                            ),
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::CreateBackup {
                epoch,
                profile_id,
                tag,
                retention,
            } => {
                match backup::create_backup(lib, paths, &tag, false, retention) {
                    Ok(summary) => {
                        let _ = tx.send(StorageEvent::BackupsListed(backup::list_backups(
                            &paths.backups_dir,
                        )));
                        if let Ok(stats) = build_stats(paths, lib, cache, profile_id) {
                            let _ = tx.send(StorageEvent::StatsUpdated { epoch, stats });
                        }
                        let _ = tx.send(StorageEvent::Notice(epoch, format!(
                            "Created backup {} ({:.1} KiB) — contains watch and search history.",
                            summary.file_name,
                            summary.bytes as f64 / 1024.0
                        )));
                    }
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::RestoreBackup {
                epoch,
                profile_id,
                path,
                retention,
            } => {
                let outcome = backup::restore_from_backup(lib, paths, &path, retention);
                let res = build_snapshot(paths, lib, cache, profile_id).map(Box::new);
                let _ = tx.send(StorageEvent::Snapshot { epoch, res });
                match outcome {
                    Ok(()) => {
                        let _ = tx.send(StorageEvent::BackupsListed(backup::list_backups(
                            &paths.backups_dir,
                        )));
                        let _ = tx.send(StorageEvent::Notice(
                            epoch,
                            "Restored library from validated backup.".into(),
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::DeleteBackup {
                epoch,
                profile_id,
                file_name,
            } => {
                match backup::delete_backup(&paths.backups_dir, &file_name) {
                    Ok(()) => {
                        let _ = tx.send(StorageEvent::BackupsListed(backup::list_backups(
                            &paths.backups_dir,
                        )));
                        if let Ok(stats) = build_stats(paths, lib, cache, profile_id) {
                            let _ = tx.send(StorageEvent::StatsUpdated { epoch, stats });
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(StorageEvent::Error(e));
                    }
                }
                wake();
            }
            StorageCmd::ListBackups => {
                let _ = tx.send(StorageEvent::BackupsListed(backup::list_backups(
                    &paths.backups_dir,
                )));
                wake();
            }
            StorageCmd::SaveDownloadRecord(record) => {
                // Quiet persistence: the engine's next transition re-sends
                // the record, so a failure is only surfaced as an error
                // event (never blocking the transfer).
                if let Err(e) = repo_library::save_download_record(lib, &record) {
                    let _ = tx.send(StorageEvent::Error(e));
                    wake();
                }
            }
            StorageCmd::QueryDownloads { epoch, profile_id } => {
                let records = repo_library::list_downloads(lib, profile_id, DOWNLOADS_LIST_LIMIT);
                let _ = tx.send(StorageEvent::DownloadsLoaded {
                    epoch,
                    profile_id,
                    records,
                });
                wake();
            }
            StorageCmd::DeleteDownloadRecord {
                epoch,
                profile_id,
                download_id,
            } => {
                if let Err(e) = repo_library::delete_download_record(lib, profile_id, download_id) {
                    let _ = tx.send(StorageEvent::Error(e));
                } else {
                    let _ = tx.send(StorageEvent::Notice(
                        epoch,
                        "download removed from history".to_owned(),
                    ));
                }
                wake();
            }
            StorageCmd::QueryDownloadsIdFloor => {
                let floor = repo_library::downloads_id_floor(lib);
                let _ = tx.send(StorageEvent::DownloadsIdFloor { floor });
                wake();
            }
            StorageCmd::FlushAndShutdown(ack) => {
                if !pending_touches.is_empty() {
                    let _ = disk_cache::touch_thumb_batch(cache, &pending_touches);
                    pending_touches.clear();
                }
                let _ = ack.send(());
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("yt-rs-w-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn isolates_profiles_enforces_playlist_order_and_persists_across_restarts() {
        let root = temp_root("profile-ops");
        let paths = StoragePaths::for_root(&root);
        let mut conn =
            super::super::schema::open_library_db(&paths.library_db_path(), None).unwrap();

        let p2 = repo_library::create_profile(&mut conn, "Work").unwrap();
        let mut s2 = repo_library::load_profile_settings(&conn, p2.id).unwrap();
        s2.volume = 42.0;
        s2.record_watch_history = false;
        repo_library::save_profile_settings(&conn, p2.id, &s2).unwrap();

        repo_library::upsert_history(
            &conn,
            1,
            &WatchRecordInput {
                video_id: "5C_HPTJg5ek".into(),
                channel_id: "UC_RUST".into(),
                title: "Rust in 100s".into(),
                channel_name: "Fireship".into(),
                thumb_url: String::new(),
                duration_secs: 200.0,
                position_secs: 60.0,
                last_watched_at: Some(1_700_000_000),
                retention_days: None,
            },
        )
        .unwrap();
        assert_eq!(
            repo_library::query_history(&conn, 1, "", 50, 0)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            repo_library::query_history(&conn, p2.id, "", 50, 0)
                .unwrap()
                .len(),
            0
        );

        // Subscription deduplication by channel_id.
        let sub = LocalSubscription {
            channel_id: "UC_RUST".into(),
            channel_name: "Fireship".into(),
            avatar_url: String::new(),
            handle: "@Fireship".into(),
            group_name: "Dev".into(),
            subscribed_at: 100,
            last_checked_at: 0,
            latest_video_id: None,
            latest_title: None,
        };
        repo_library::upsert_subscription(&conn, 1, &sub).unwrap();
        repo_library::upsert_subscription(&conn, 1, &sub).unwrap();
        assert_eq!(
            repo_library::list_subscriptions(&conn, 1, "", SubscriptionSort::Name)
                .unwrap()
                .len(),
            1
        );

        // Playlist transactional ordering & duplicate suppression.
        let pid = repo_library::create_playlist(&conn, 1, "Watchlist").unwrap();
        assert!(
            repo_library::add_item_to_collection(
                &mut conn,
                pid,
                "VID00000001",
                "First",
                "Ch",
                "1:00",
                ""
            )
            .unwrap()
        );
        assert!(
            !repo_library::add_item_to_collection(
                &mut conn,
                pid,
                "VID00000001",
                "First",
                "Ch",
                "1:00",
                ""
            )
            .unwrap()
        );
        assert!(
            repo_library::add_item_to_collection(
                &mut conn,
                pid,
                "VID00000002",
                "Second",
                "Ch",
                "2:00",
                ""
            )
            .unwrap()
        );
        use crate::storage::models::CollectionMove;
        repo_library::move_collection_item(&mut conn, pid, "VID00000002", CollectionMove::Up)
            .unwrap();
        let items = repo_library::query_collection_items(&conn, pid, "", 50, 0).unwrap();
        assert_eq!(items[0].video_id, "VID00000002");
        assert_eq!(items[1].video_id, "VID00000001");
        assert!(
            repo_library::add_item_to_collection(
                &mut conn,
                pid,
                "VID00000003",
                "Third",
                "Ch",
                "3:00",
                ""
            )
            .unwrap()
        );
        let order = |conn: &rusqlite::Connection| {
            repo_library::query_collection_items(conn, pid, "", 50, 0)
                .unwrap()
                .into_iter()
                .enumerate()
                .map(|(i, item)| {
                    assert_eq!(item.position, i as i64);
                    item.video_id
                })
                .collect::<Vec<_>>()
        };
        let original = order(&conn);
        for (from, to, expected) in [
            (
                "VID00000002",
                "VID00000003",
                vec!["VID00000001", "VID00000003", "VID00000002"],
            ),
            (
                "VID00000002",
                "VID00000001",
                vec!["VID00000002", "VID00000001", "VID00000003"],
            ),
        ] {
            repo_library::move_collection_item(
                &mut conn,
                pid,
                from,
                CollectionMove::Onto(to.into()),
            )
            .unwrap();
            assert_eq!(order(&conn), expected);
        }
        for target in ["missing", "VID00000002"] {
            repo_library::move_collection_item(
                &mut conn,
                pid,
                "VID00000002",
                CollectionMove::Onto(target.into()),
            )
            .unwrap();
            assert_eq!(order(&conn), original);
        }
        drop(conn);

        // Reopen worker cleanly and verify persisted profile isolation across restart.
        let mut worker = StorageWorker::spawn(paths.clone(), p2.id, None).unwrap();
        let event = worker
            .rx
            .recv_timeout(std::time::Duration::from_secs(3))
            .unwrap();
        let StorageEvent::Snapshot { res, .. } = event else {
            panic!("expected the initial profile snapshot");
        };
        let snap = res.unwrap();
        assert_eq!(snap.profile_id, p2.id);
        assert_eq!(snap.settings.volume, 42.0);
        assert!(!snap.settings.record_watch_history);
        assert!(snap.history.is_empty());
        worker.shutdown_and_flush();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn shutdown_flushes_concurrent_playback_and_library_updates_cleanly() {
        let root = temp_root("shutdown-flush");
        let paths = StoragePaths::for_root(&root);
        let mut worker = StorageWorker::spawn(paths.clone(), 1, None).unwrap();
        let StorageEvent::Snapshot { epoch: 1, res } = worker
            .rx
            .recv_timeout(std::time::Duration::from_secs(3))
            .unwrap()
        else {
            panic!("expected initial snapshot");
        };
        assert!(res.is_ok());

        let pid = repo_library::create_playlist(
            &super::super::schema::open_library_db(&paths.library_db_path(), None).unwrap(),
            1,
            "Concurrent Batch",
        )
        .unwrap();

        // Interleave heavy playlist mutations, queue saves, settings updates, and atomic RecordWatch.
        for i in 0..40 {
            assert!(worker.send_blocking(StorageCmd::AddToCollection {
                epoch: 1,
                collection_id: pid,
                video_id: format!("vid{i:08}"),
                title: format!("Item {i}"),
                channel_name: "Chan".into(),
                duration: "1:00".into(),
                thumb_url: String::new(),
            }));
        }
        assert!(worker.send_blocking(StorageCmd::RecordWatch {
            profile_id: 1,
            save_history: true,
            save_resume: true,
            input: WatchRecordInput {
                video_id: "5C_HPTJg5ek".into(),
                channel_id: "UC_TEST".into(),
                title: "Atomic Watch".into(),
                channel_name: "Test".into(),
                thumb_url: String::new(),
                duration_secs: 300.0,
                position_secs: 125.0,
                last_watched_at: None,
                retention_days: None,
            },
        }));
        assert!(worker.send_blocking(StorageCmd::SaveQueue {
            profile_id: 1,
            queue: vec![QueueEntry {
                video_id: "5C_HPTJg5ek".into(),
                title: "Atomic Watch".into(),
                ..Default::default()
            }],
            active_idx: Some(0),
            repeat: RepeatMode::All,
        }));
        worker.shutdown_and_flush();

        let conn = super::super::schema::open_library_db(&paths.library_db_path(), None).unwrap();
        let snap = build_snapshot(
            &paths,
            &conn,
            &open_cache_db(&paths.cache_db_path()).unwrap(),
            1,
        )
        .unwrap();
        assert_eq!(snap.history.len(), 1);
        assert!((snap.history[0].position_secs - 125.0).abs() < 0.01);
        let resume = repo_library::get_resume(&conn, 1, "5C_HPTJg5ek")
            .unwrap()
            .expect("atomic resume persisted");
        assert!((resume.position_secs - 125.0).abs() < 0.01);
        assert_eq!(snap.queue.len(), 1);
        assert_eq!(snap.queue_repeat, RepeatMode::All);
        assert_eq!(
            repo_library::query_collection_items(&conn, pid, "", 100, 0)
                .unwrap()
                .len(),
            40
        );
        drop(conn);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn worker_reports_unwritable_dir_error_without_panicking() {
        let root = temp_root("unwritable-worker");
        std::fs::create_dir_all(&root).unwrap();
        // Blocking data dir with a regular file forces ensure_dirs to fail inside worker thread.
        std::fs::write(root.join("data"), b"blocker").unwrap();
        let paths = StoragePaths::for_root(&root);
        let worker = StorageWorker::spawn(paths, 1, None).unwrap();
        let ev = worker
            .rx
            .recv_timeout(std::time::Duration::from_secs(3))
            .unwrap();
        let StorageEvent::Snapshot { res: Err(err), .. } = ev else {
            panic!("expected Snapshot error on blocked dir");
        };
        assert!(matches!(err, AppError::Storage(_)));
        drop(worker);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn persists_6000_item_queue_and_reorders_across_page_boundary_on_12k_playlist() {
        use crate::storage::models::CollectionMove;

        let root = temp_root("large-ops");
        let paths = StoragePaths::for_root(&root);
        paths.ensure_dirs().unwrap();
        let mut conn =
            super::super::schema::open_library_db(&paths.library_db_path(), None).unwrap();

        // 1. Queue > 5,000 items (6,000 items) persists & restores active_idx > 5,000.
        let large_queue: Vec<QueueEntry> = (0..6_000)
            .map(|i| QueueEntry {
                video_id: format!("qvid{i:07}"),
                title: format!("Queue {i}"),
                ..Default::default()
            })
            .collect();
        repo_library::save_queue_state(&mut conn, 1, &large_queue, Some(5_555), RepeatMode::All)
            .unwrap();
        let (loaded_q, loaded_idx, loaded_repeat) =
            repo_library::load_queue_state(&conn, 1).unwrap();
        assert_eq!(loaded_q.len(), 6_000);
        assert_eq!(loaded_idx, Some(5_555));
        assert_eq!(loaded_repeat, RepeatMode::All);
        assert_eq!(loaded_q[5_555].video_id, "qvid0005555");

        // 2. 12,000-item playlist cross-page move (pos 100 Up -> 99) and fast removal.
        let pid = repo_library::create_playlist(&conn, 1, "Twelve K").unwrap();
        {
            let tx = conn.transaction().unwrap();
            tx.execute(
                "WITH RECURSIVE seq(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM seq WHERE n < 11999)
                 INSERT INTO collection_items(collection_id, video_id, position, title, added_at)
                 SELECT ?1, printf('pv%09d', n), n, printf('Title %d', n), 1 FROM seq",
                [pid],
            )
            .unwrap();
            tx.commit().unwrap();
        }
        repo_library::move_collection_item(&mut conn, pid, "pv000000100", CollectionMove::Up)
            .unwrap();
        let page1_tail = repo_library::query_collection_items(&conn, pid, "", 2, 98).unwrap();
        assert_eq!(page1_tail[0].video_id, "pv000000098");
        assert_eq!(page1_tail[1].video_id, "pv000000100");
        assert_eq!(page1_tail[1].position, 99);
        let page2_head = repo_library::query_collection_items(&conn, pid, "", 2, 100).unwrap();
        assert_eq!(page2_head[0].video_id, "pv000000099");
        assert_eq!(page2_head[0].position, 100);

        let remove_start = std::time::Instant::now();
        repo_library::remove_item_from_collection(&mut conn, pid, "pv000000050").unwrap();
        let remove_ms = remove_start.elapsed().as_secs_f64() * 1000.0;
        let tail = repo_library::query_collection_items(&conn, pid, "", 10, 11_990).unwrap();
        assert_eq!(tail.len(), 9);
        assert_eq!(tail.last().unwrap().position, 11_998);
        assert!(remove_ms < 500.0, "slow 12k remove: {remove_ms:.2}ms");

        drop(conn);
        let _ = std::fs::remove_dir_all(&root);
    }
}
