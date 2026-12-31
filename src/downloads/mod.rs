//! Native download manager backend.
//!
//! A dedicated, modular subsystem that transfers authorized downloadable
//! media over the existing reqwest networking into either managed
//! per-profile offline storage (played back through the existing libmpv
//! player) or a user-selected external destination (optionally merged with
//! FFmpeg stream copy). All state changes, actions and events for the
//! future Downloads UI are exposed through this module (see
//! `docs/DOWNLOAD_MANAGER_BACKEND_HANDOFF.md`).
//!
//! Design invariants:
//! - Only sources resolved as downloadable (non-live, with real media
//!   formats) are accepted; stream availability alone never authorizes a
//!   download, and DRM-protected content never yields URLs here.
//! - Progress, sizes and completion states are never invented: totals come
//!   from upstream metadata (`Content-Range`/`Content-Length`), and
//!   unknown stays unknown.
//! - Partial data is written to hidden `.part` siblings and appended only
//!   after the HTTP Range response was validated (`206` + matching
//!   `Content-Range`, or `200` from offset 0).
//! - Finalization renames atomically; downloads survive application
//!   restarts by re-resolving the source and validating the partial file.
//! - Persistent downloads are disabled during private sessions; records
//!   and files are isolated per local profile.
//! - Active transfers are bounded and paced down while local playback is
//!   active, so downloads never starve the player.

mod engine;
mod merge;
mod model;
mod paths;
mod persist;

#[cfg(test)]
pub(crate) mod fixtures;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

pub use merge::resolve_trusted_ffmpeg_path;
pub use model::{
    DestinationKind, DownloadDestination, DownloadEvent, DownloadFailureKind, DownloadId,
    DownloadItemView, DownloadKind, DownloadNetPhase, DownloadQualityChoice, DownloadQualityOption,
    DownloadRequest, DownloadStatus, LocalPlayOwner, LocalPlaybackPlan, download_options,
};

use crate::api::InnerTubeSession;
use crate::storage::models::DownloadRecord;
use crate::storage::worker::StorageCmd;

use engine::{
    ControlSignal, MAX_ACTIVE_TRANSFERS, Pacer, ProgressShared, ResolvedTracks, build_file_plan,
    run_item,
};
use persist::PersistBridge;

/// How long a delete-with-files waits (bounded) for a still-live item's
/// engine task to wind down and close its file handles before reporting
/// failure instead of deleting under open handles.
const ENGINE_STOP_WAIT: Duration = Duration::from_secs(15);
/// Poll interval of that wait.
const ENGINE_STOP_POLL: Duration = Duration::from_millis(25);

/// Everything one download item is, shared between the manager and its
/// engine task.
pub(crate) struct Entry {
    pub id: DownloadId,
    pub profile_id: i64,
    pub created_at: i64,
    pub request: DownloadRequest,
    pub control: Arc<ControlSignal>,
    pub progress: Arc<ProgressShared>,
    pub status: Arc<Mutex<DownloadStatus>>,
    pub resolved: Arc<Mutex<Option<ResolvedTracks>>>,
    pub quality_label: Arc<Mutex<String>>,
    pub merge_note: Arc<Mutex<Option<String>>>,
    pub local_paths: Arc<Mutex<Vec<PathBuf>>>,
    /// Deleted entries stop persisting (the engine task may still be
    /// winding down).
    pub removed: Arc<AtomicBool>,
    /// Set by the spawn wrapper when this entry's engine task has fully
    /// returned (its file handles are closed). D3 delete waits on it
    /// before removing the files of a still-live item.
    pub engine_done: Arc<AtomicBool>,
}

/// Constructor dependencies. `ui_ctx` drives repaint wakeups while
/// transfers are active.
pub struct DownloadDeps {
    pub rt: tokio::runtime::Handle,
    pub http: reqwest::Client,
    pub api: Arc<InnerTubeSession>,
    pub ui_ctx: Option<egui::Context>,
}

/// The download manager facade owned by the app.
pub struct DownloadManager {
    rt: tokio::runtime::Handle,
    deps: Arc<EngineDeps>,
    persist: Arc<PersistBridge>,
    state: Arc<Mutex<ManagerState>>,
    private_session: AtomicBool,
    next_id: AtomicU64,
}

#[derive(Default)]
struct ManagerState {
    entries: HashMap<DownloadId, Arc<Entry>>,
}

impl DownloadManager {
    pub fn new(deps: DownloadDeps) -> Self {
        let playback_active = Arc::new(AtomicBool::new(false));
        let persist = PersistBridge::new();
        let engine_deps = Arc::new(EngineDeps {
            http: deps.http,
            api: deps.api,
            persist: Arc::clone(&persist),
            pacer: Arc::new(Pacer::new(Arc::clone(&playback_active))),
            semaphore: Arc::new(tokio::sync::Semaphore::new(MAX_ACTIVE_TRANSFERS)),
            playback_active,
            ui_ctx: Mutex::new(deps.ui_ctx),
            events: Mutex::new(Vec::new()),
            downloads_dir: Mutex::new(PathBuf::new()),
        });
        Self {
            rt: deps.rt,
            deps: engine_deps,
            persist,
            state: Arc::new(Mutex::new(ManagerState::default())),
            private_session: AtomicBool::new(false),
            next_id: AtomicU64::new(1),
        }
    }

    /// Attach the storage worker and the managed downloads root.
    pub fn set_storage(
        &self,
        tx: Option<std::sync::mpsc::SyncSender<StorageCmd>>,
        paths: &crate::storage::StoragePaths,
    ) {
        self.persist.set_sender(tx);
        *self
            .deps
            .downloads_dir
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = paths.downloads_dir.clone();
    }

    /// Private sessions never create persistent downloads (already-running
    /// items keep finishing — their records belong to their profiles).
    pub fn set_private_session(&self, on: bool) {
        self.private_session.store(on, Ordering::Release);
    }

    /// Mirrors whether local playback is currently consuming bandwidth
    /// (the engine paces downloads down while it is active).
    pub fn set_playback_active(&self, on: bool) {
        self.deps.playback_active.store(on, Ordering::Release);
    }

    /// Enqueue a new download. Fails honestly (no silent queueing) for
    /// private sessions, duplicate requests and invalid destinations.
    pub fn enqueue(&self, profile_id: i64, request: DownloadRequest) -> Result<DownloadId, String> {
        if self.private_session.load(Ordering::Acquire) {
            return Err("downloads are disabled during private sessions".to_owned());
        }
        let video_id = request.video_id.trim();
        if video_id.is_empty() || video_id.len() > 64 || video_id.contains(char::is_whitespace) {
            return Err("invalid video id".to_owned());
        }
        if let DownloadDestination::External {
            directory,
            file_name,
        } = &request.destination
        {
            paths::validate_external_destination(directory, file_name)?;
        }
        let dedup = request.quality.dedup_key();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for entry in state.entries.values() {
            if entry.profile_id == profile_id
                && entry.request.video_id == request.video_id
                && entry.request.quality.dedup_key() == dedup
            {
                let status = entry.status.lock().unwrap_or_else(|e| e.into_inner());
                return match *status {
                    DownloadStatus::Completed => Err(
                        "this video is already downloaded in this quality (delete it first)"
                            .to_owned(),
                    ),
                    _ => Err(
                        "this video is already queued or downloading in this quality".to_owned(),
                    ),
                };
            }
        }
        let id = self.next_id.fetch_add(1, Ordering::AcqRel);
        let entry = Arc::new(Entry {
            id,
            profile_id,
            created_at: crate::storage::schema::now_unix(),
            request,
            control: ControlSignal::new(),
            progress: ProgressShared::new(),
            status: Arc::new(Mutex::new(DownloadStatus::Queued)),
            resolved: Arc::new(Mutex::new(None)),
            quality_label: Arc::new(Mutex::new(String::new())),
            merge_note: Arc::new(Mutex::new(None)),
            local_paths: Arc::new(Mutex::new(Vec::new())),
            removed: Arc::new(AtomicBool::new(false)),
            engine_done: Arc::new(AtomicBool::new(false)),
        });
        self.persist.save_entry(&entry, Vec::new());
        self.deps.wake_ui();
        state.entries.insert(id, Arc::clone(&entry));
        drop(state);
        self.spawn_engine_task(entry);
        Ok(id)
    }

    /// Pause a queued/running download (keeps the partial file).
    pub fn pause(&self, id: DownloadId) -> bool {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match state.entries.get(&id) {
            Some(entry) => {
                let pausable = {
                    let status = entry.status.lock().unwrap_or_else(|e| e.into_inner());
                    !status.is_terminal() && *status != DownloadStatus::Paused
                };
                if pausable {
                    entry.control.request_pause();
                }
                pausable
            }
            None => false,
        }
    }

    /// Resume a paused download.
    pub fn resume(&self, id: DownloadId) -> bool {
        let entry = {
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.entries.get(&id).cloned()
        };
        let Some(entry) = entry else {
            return false;
        };
        let resumable = {
            let status = entry.status.lock().unwrap_or_else(|e| e.into_inner());
            *status == DownloadStatus::Paused
        };
        if !resumable {
            return false;
        }
        entry.control.reset();
        *entry.status.lock().unwrap_or_else(|e| e.into_inner()) = DownloadStatus::Queued;
        self.persist_entry_now(&entry);
        self.spawn_engine_task(entry);
        true
    }

    /// Cancel a queued/running download (discards the partial file).
    pub fn cancel(&self, id: DownloadId) -> bool {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match state.entries.get(&id) {
            Some(entry) => {
                let cancellable = {
                    let status = entry.status.lock().unwrap_or_else(|e| e.into_inner());
                    !status.is_terminal()
                };
                if cancellable {
                    entry.control.request_cancel();
                }
                cancellable
            }
            None => false,
        }
    }

    /// Re-arm a failed or cancelled download (resumes any kept partial).
    pub fn retry(&self, id: DownloadId) -> bool {
        let entry = {
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.entries.get(&id).cloned()
        };
        let Some(entry) = entry else {
            return false;
        };
        let retryable = {
            let status = entry.status.lock().unwrap_or_else(|e| e.into_inner());
            matches!(
                *status,
                DownloadStatus::Failed { .. } | DownloadStatus::Cancelled
            )
        };
        if !retryable {
            return false;
        }
        entry.removed.store(false, Ordering::Release);
        // The previous run has settled (terminal state checked above);
        // clear its pause/cancel flags for the fresh run.
        entry.control.reset();
        *entry.status.lock().unwrap_or_else(|e| e.into_inner()) = DownloadStatus::Queued;
        *entry.merge_note.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.persist_entry_now(&entry);
        self.spawn_engine_task(entry);
        true
    }

    /// Delete a download: drop its record (and optionally its files).
    ///
    /// D3 invariants:
    /// - A live item is cancelled first, and its files are only removed
    ///   after its engine task has wound down and closed the file handles
    ///   (bounded wait; the old behaviour deleted under open handles, which
    ///   silently failed on platforms that lock open files).
    /// - A terminal item's files are removed synchronously (its handles are
    ///   closed; the app layer stops any offline playback of it before
    ///   calling here, per the D1 stop-before-delete contract).
    /// - A failed removal never silently discards the record: the row and
    ///   the persisted record stay, and a `DeleteFailed` event reports the
    ///   reason so the user can fix the cause and delete it again.
    pub fn delete(&self, id: DownloadId, remove_files: bool) -> bool {
        let entry = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.entries.remove(&id)
        };
        let Some(entry) = entry else {
            return false;
        };
        let profile_id = entry.profile_id;
        let live = {
            let status = entry.status.lock().unwrap_or_else(|e| e.into_inner());
            !status.is_terminal()
        };
        if live {
            entry.removed.store(true, Ordering::Release);
            entry.control.request_cancel();
            // Persist a terminal cancelled row right away: a crash before
            // the cleanup finishes must not auto-resume a deleted download
            // on the next start (the engine stops persisting from now on).
            self.persist.save_terminal_cancelled(&entry);
        }
        if !remove_files {
            self.persist.delete_record(profile_id, id);
            self.deps.wake_ui();
            return true;
        }
        let files = self.derived_files(&entry);
        if live {
            // Wait (off the UI thread) for the engine task to fully return —
            // only then are its file handles closed and removal safe.
            let deps = Arc::clone(&self.deps);
            let persist = Arc::clone(&self.persist);
            let state = Arc::clone(&self.state);
            let entry_for_wait = Arc::clone(&entry);
            self.rt.spawn(async move {
                let done = 'wait: {
                    let deadline = Instant::now() + ENGINE_STOP_WAIT;
                    loop {
                        if entry_for_wait.engine_done.load(Ordering::Acquire) {
                            break 'wait true;
                        }
                        if Instant::now() >= deadline {
                            break 'wait false;
                        }
                        tokio::time::sleep(ENGINE_STOP_POLL).await;
                    }
                };
                if !done {
                    Self::report_delete_failure(
                        &state,
                        &deps,
                        &entry_for_wait,
                        id,
                        "the download did not stop in time; try deleting it again".to_owned(),
                    );
                    return;
                }
                match paths::remove_track_files(&files) {
                    Ok(()) => persist.delete_record(profile_id, id),
                    Err(detail) => {
                        Self::report_delete_failure(&state, &deps, &entry_for_wait, id, detail);
                    }
                }
            });
        } else {
            let state = Arc::clone(&self.state);
            match paths::remove_track_files(&files) {
                Ok(()) => {
                    self.persist.delete_record(profile_id, id);
                }
                Err(detail) => {
                    Self::report_delete_failure(&state, &self.deps, &entry, id, detail);
                }
            }
        }
        self.deps.wake_ui();
        true
    }

    /// Keep the row (and its record) after a failed file removal and
    /// report why, so the user can fix the cause and retry the delete.
    fn report_delete_failure(
        state: &Arc<Mutex<ManagerState>>,
        deps: &Arc<EngineDeps>,
        entry: &Arc<Entry>,
        id: DownloadId,
        detail: String,
    ) {
        // The entry was taken out of the page when the delete started; put
        // it back so the item stays visible and retryable. The engine task
        // (if any) has already wound down, and its record was last written as
        // terminal cancelled / its own terminal state — never resurrected.
        state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entries
            .insert(id, Arc::clone(entry));
        deps.push_event(DownloadEvent::DeleteFailed { id, detail });
        deps.wake_ui();
    }

    /// Profile that owns a download id (guards stale, cross-profile
    /// actions from touching another profile's items).
    pub fn entry_profile(&self, id: DownloadId) -> Option<i64> {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.entries.get(&id).map(|e| e.profile_id)
    }

    /// Seed the id allocator above every persisted download id (global,
    /// across all profiles). D3 cross-profile collision fix: a session
    /// starting on an otherwise empty profile can no longer re-allocate an
    /// id another profile already owns (the old allocator only advanced
    /// past the active profile's records).
    pub fn note_id_floor(&self, floor: u64) {
        let target = floor.saturating_add(1);
        let mut next = self.next_id.load(Ordering::Acquire);
        while next < target {
            match self
                .next_id
                .compare_exchange(next, target, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => break,
                Err(cur) => next = cur,
            }
        }
    }

    /// Resume all interrupted (paused) downloads of a profile — used after
    /// application restart. Returns the number of re-armed items.
    pub fn resume_interrupted(&self, profile_id: i64) -> usize {
        let paused: Vec<DownloadId> = {
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state
                .entries
                .values()
                .filter(|e| e.profile_id == profile_id)
                .filter(|e| {
                    *e.status.lock().unwrap_or_else(|x| x.into_inner()) == DownloadStatus::Paused
                })
                .map(|e| e.id)
                .collect()
        };
        paused.iter().filter(|id| self.resume(**id)).count()
    }

    /// Async quality listing for any video (delivered through
    /// `take_events` as `DownloadEvent::OptionsReady`).
    pub fn query_options(&self, tag: u64, video_id: String) {
        let deps = Arc::clone(&self.deps);
        self.rt.spawn(async move {
            let result = engine::resolve_for_download(&deps.api, &video_id)
                .await
                .map(|streams| download_options(&streams))
                .map_err(|(kind, detail)| format!("{}: {detail}", kind.label()));
            deps.push_event(DownloadEvent::OptionsReady {
                tag,
                video_id,
                result,
            });
            deps.wake_ui();
        });
    }

    /// Adopt persisted records for a profile (startup / profile switch /
    /// restart recovery). Previously-active items are re-enqueued
    /// automatically; paused items stay paused; live in-memory entries stay
    /// authoritative.
    pub fn load_records(&self, profile_id: i64, records: Vec<DownloadRecord>) {
        let mut spawn: Vec<Arc<Entry>> = Vec::new();
        let mut max_id = 0;
        let mut seen: HashSet<DownloadId> = HashSet::new();
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            for record in records {
                max_id = max_id.max(record.download_id);
                let Some(entry) = record_to_entry(record) else {
                    continue;
                };
                seen.insert(entry.id);
                // A live in-memory entry is authoritative for this id.
                let existing_slot = state.entries.entry(entry.id).or_insert_with(|| {
                    let auto_resume = *entry.status.lock().unwrap_or_else(|e| e.into_inner())
                        == DownloadStatus::Queued;
                    if auto_resume {
                        spawn.push(Arc::clone(&entry));
                    }
                    Arc::clone(&entry)
                });
                let _ = existing_slot;
            }
            // Drop in-memory terminal entries of this profile whose records
            // were deleted elsewhere.
            state.entries.retain(|id, e| {
                let terminal = {
                    let status = e.status.lock().unwrap_or_else(|x| x.into_inner());
                    status.is_terminal()
                };
                !(e.profile_id == profile_id && terminal && !seen.contains(id))
            });
        }
        for entry in spawn {
            // Interrupted (persisted running/queued) items auto-resume —
            // restart recovery.
            self.spawn_engine_task(entry);
        }
        let floor = max_id;
        self.note_id_floor(floor);
        self.deps.wake_ui();
    }

    /// Snapshot of one profile's downloads for the UI (no URLs, no
    /// credentials).
    // ponytail: Downloads-page contract; used by tests until the UI ships.
    #[allow(dead_code)]
    pub fn items(&self, profile_id: i64) -> Vec<DownloadItemView> {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut views: Vec<DownloadItemView> = state
            .entries
            .values()
            .filter(|e| e.profile_id == profile_id)
            .map(|e| self.entry_view(e))
            .collect();
        views.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        views
    }

    /// Discrete engine events for the app layer (drained every frame).
    pub fn take_events(&self) -> Vec<DownloadEvent> {
        let mut out = Vec::new();
        {
            let mut ev = self.deps.events.lock().unwrap_or_else(|e| e.into_inner());
            out.append(&mut *ev);
        }
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for entry in state.entries.values() {
            for note in entry.progress.take_notes() {
                out.push(DownloadEvent::Notice(note));
            }
        }
        out
    }

    /// A ready-to-play local media plan for offline playback.
    pub fn local_playback_plan(&self, id: DownloadId) -> Option<LocalPlaybackPlan> {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let entry = state.entries.get(&id)?;
        let completed = {
            let status = entry.status.lock().unwrap_or_else(|e| e.into_inner());
            matches!(*status, DownloadStatus::Completed)
        };
        if !completed {
            return None;
        }
        let paths = entry
            .local_paths
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if paths.is_empty() {
            return None;
        }
        let video_only = matches!(
            &entry.request.quality,
            DownloadQualityChoice::AudioOnly { .. }
        );
        let video_path = paths
            .iter()
            .find(|p| file_tag_of(p) == Some("video"))
            .or_else(|| if video_only { None } else { paths.first() })
            .cloned();
        let audio_path = paths
            .iter()
            .find(|p| file_tag_of(p) == Some("audio"))
            .cloned();
        // An audio-only download surfaces its single file as the video slot
        // (libmpv plays it audio-only).
        let video_path = video_path.or_else(|| {
            if video_only {
                paths.first().cloned()
            } else {
                None
            }
        });
        Some(LocalPlaybackPlan {
            profile_id: entry.profile_id,
            download_id: entry.id,
            video_id: entry.request.video_id.clone(),
            title: entry.request.title.clone(),
            channel_name: entry.request.channel_name.clone(),
            thumb_url: entry.request.thumb_url.clone(),
            audio_only: video_only,
            video_path,
            audio_path,
        })
    }

    /// Flush final records at application shutdown. Persisted Running
    /// items are auto-resumed on the next start.
    pub fn flush_for_shutdown(&self) {
        let entries: Vec<Arc<Entry>> = {
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.entries.values().cloned().collect()
        };
        self.persist.flush_shutdown(&entries);
    }

    // ---- internals -------------------------------------------------------

    fn spawn_engine_task(&self, entry: Arc<Entry>) {
        let deps = Arc::clone(&self.deps);
        // A resumed/retried entry re-arms the flag: a delete during this new
        // run must wait for *this* task, not the previous one.
        entry.engine_done.store(false, Ordering::Release);
        self.rt.spawn(async move {
            run_item(deps, entry.clone()).await;
            // The task has fully returned: its file handles are closed. A
            // delete waiting to remove this item's files may proceed.
            entry.engine_done.store(true, Ordering::Release);
        });
    }

    fn persist_entry_now(&self, entry: &Arc<Entry>) {
        self.deps.persist_entry(entry);
    }

    // ponytail: Downloads-page contract; see `items`.
    #[allow(dead_code)]
    fn entry_view(&self, entry: &Arc<Entry>) -> DownloadItemView {
        let status = entry
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let error_detail = match &status {
            DownloadStatus::Failed { detail, .. } => Some(detail.clone()),
            _ => None,
        };
        let local_paths = entry
            .local_paths
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        DownloadItemView {
            id: entry.id,
            profile_id: entry.profile_id,
            video_id: entry.request.video_id.clone(),
            title: entry.request.title.clone(),
            channel_name: entry.request.channel_name.clone(),
            thumb_url: entry.request.thumb_url.clone(),
            kind: entry
                .resolved
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .map(|t| t.kind)
                .unwrap_or_else(|| match &entry.request.quality {
                    DownloadQualityChoice::AudioOnly { .. } => DownloadKind::AudioOnly,
                    _ => DownloadKind::Video,
                }),
            status,
            net_phase: entry.progress.net_phase(),
            quality_label: entry
                .quality_label
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            destination_kind: entry.request.destination.kind(),
            downloaded_bytes: entry.progress.downloaded(),
            total_bytes: entry.progress.total(),
            speed_bps: entry.progress.speed_bps(),
            eta_secs: entry.progress.eta_secs(),
            created_at: entry.created_at,
            updated_at: entry.created_at,
            error_detail,
            merge_note: entry
                .merge_note
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            local_paths,
        }
    }

    /// All files (finals + partials) an entry could own on disk.
    ///
    /// D3: exact-ownership list — finalized paths from the completed plan
    /// (or the persisted `local_paths`), the per-track `.part` siblings by
    /// their exact `<stem>.<id>.<track>.part` formula (also for adopted
    /// records whose engine has not re-resolved yet, e.g. paused-after-
    /// restart items), and the FFmpeg merge temp. Nothing is globbed and no
    /// unrelated file shape is ever matched.
    fn derived_files(&self, entry: &Arc<Entry>) -> Vec<PathBuf> {
        let mut out = entry
            .local_paths
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let resolved = entry
            .resolved
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        match resolved {
            Some(tracks) => {
                let plan = build_file_plan(entry, &tracks, &self.deps.downloads_dir());
                for tag in ["video", "audio"] {
                    if let Some(files) = plan.files(tag) {
                        out.push(files.final_path.clone());
                        out.push(files.partial.clone());
                    }
                }
                if let Some(merged) = plan.merged_out {
                    if let Some(name) = merged.file_name().map(|n| n.to_string_lossy().to_string())
                        && let Some(parent) = merged.parent()
                    {
                        out.push(parent.join(format!(".{name}.merge.part")));
                    }
                    out.push(merged);
                }
            }
            None => {
                // Not (yet) resolved this session: the exact per-track
                // partials are still derivable from the request alone.
                let stem = engine::entry_stem(entry);
                let dir = match &entry.request.destination {
                    DownloadDestination::Managed => {
                        paths::profile_downloads_dir(&self.deps.downloads_dir(), entry.profile_id)
                    }
                    DownloadDestination::External { directory, .. } => directory.clone(),
                };
                for tag in ["video", "audio"] {
                    out.push(dir.join(format!(".{stem}.{}.{}.part", entry.id, tag)));
                }
            }
        }
        out
    }
}

fn file_tag_of(path: &std::path::Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?;
    if name.contains(".video.") {
        Some("video")
    } else if name.contains(".audio.") {
        Some("audio")
    } else {
        None
    }
}

/// Rebuild a live entry from a persisted record.
fn record_to_entry(record: DownloadRecord) -> Option<Arc<Entry>> {
    let quality = match (record.kind.as_str(), record.tier) {
        ("audio", _) => DownloadQualityChoice::AudioOnly {
            lang: record.audio_lang.clone(),
        },
        ("video", 0) => DownloadQualityChoice::BestAvailable,
        ("video", tier) => DownloadQualityChoice::Video {
            tier,
            fps: record.fps,
        },
        _ => return None,
    };
    let destination = match record.destination_kind.as_str() {
        "external" => {
            let dir = PathBuf::from(record.external_dir.clone()?);
            if !dir.is_absolute() {
                return None;
            }
            DownloadDestination::External {
                directory: dir,
                file_name: record.external_file_name.clone().unwrap_or_else(|| {
                    if record.title.is_empty() {
                        "video".to_owned()
                    } else {
                        record.title.clone()
                    }
                }),
            }
        }
        _ => DownloadDestination::Managed,
    };
    let status = match record.status.as_str() {
        // Interrupted items (persisted running/queued) re-enter as Queued
        // and auto-resume — restart recovery.
        "queued" | "running" => DownloadStatus::Queued,
        "paused" => DownloadStatus::Paused,
        "completed" => DownloadStatus::Completed,
        "cancelled" => DownloadStatus::Cancelled,
        "failed" => DownloadStatus::Failed {
            kind: DownloadFailureKind::from_db_str(
                record.error_kind.as_deref().unwrap_or("internal"),
            )
            .unwrap_or(DownloadFailureKind::Internal),
            detail: record
                .error_detail
                .clone()
                .unwrap_or_else(|| "the download failed".to_owned()),
            retryable: record.retryable,
        },
        _ => return None,
    };
    let local_paths = record
        .local_paths_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<Vec<String>>(json).ok())
        .map(|v| v.into_iter().map(PathBuf::from).collect())
        .unwrap_or_default();
    let entry = Entry {
        id: record.download_id,
        profile_id: record.profile_id,
        created_at: record.created_at,
        request: DownloadRequest {
            video_id: record.video_id,
            title: record.title,
            channel_name: record.channel_name,
            thumb_url: record.thumb_url,
            quality,
            destination,
        },
        control: ControlSignal::new(),
        progress: ProgressShared::new(),
        status: Arc::new(Mutex::new(status)),
        resolved: Arc::new(Mutex::new(None)),
        quality_label: Arc::new(Mutex::new(record.quality_label)),
        merge_note: Arc::new(Mutex::new(record.merge_note)),
        local_paths: Arc::new(Mutex::new(local_paths)),
        removed: Arc::new(AtomicBool::new(false)),
        engine_done: Arc::new(AtomicBool::new(false)),
    };
    Some(Arc::new(entry))
}

/// The engine-side dependency bundle, shared with the manager facade.
pub(crate) struct EngineDeps {
    pub http: reqwest::Client,
    pub api: Arc<InnerTubeSession>,
    pub persist: Arc<PersistBridge>,
    pub pacer: Arc<Pacer>,
    pub semaphore: Arc<tokio::sync::Semaphore>,
    pub playback_active: Arc<AtomicBool>,
    pub ui_ctx: Mutex<Option<egui::Context>>,
    pub events: Mutex<Vec<DownloadEvent>>,
    downloads_dir: Mutex<PathBuf>,
}

impl EngineDeps {
    /// The managed downloads root (empty until `set_storage`).
    pub(crate) fn downloads_dir(&self) -> PathBuf {
        self.downloads_dir
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    pub(crate) fn persist_entry(&self, entry: &Entry) {
        if entry.removed.load(Ordering::Acquire) {
            return;
        }
        self.persist.save_entry(entry, Vec::new());
    }

    pub(crate) fn persist_entry_with_paths(&self, entry: &Entry, paths: &[PathBuf]) {
        if entry.removed.load(Ordering::Acquire) {
            return;
        }
        *entry.local_paths.lock().unwrap_or_else(|e| e.into_inner()) = paths.to_vec();
        self.persist.save_entry(
            entry,
            paths
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect(),
        );
    }

    pub(crate) fn persist_progress_checkpoint(&self, entry: &Entry) {
        if entry.removed.load(Ordering::Acquire) {
            return;
        }
        self.persist.save_progress_checkpoint(entry);
    }

    pub(crate) fn push_event(&self, event: DownloadEvent) {
        let mut ev = self.events.lock().unwrap_or_else(|e| e.into_inner());
        if ev.len() < 256 {
            ev.push(event);
        }
    }

    pub(crate) fn wake_ui(&self) {
        if let Some(ctx) = self
            .ui_ctx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            ctx.request_repaint();
        }
    }
}

/// Last-activity tracking for the app layer (kept tiny on purpose — the
/// frontend owns the real Downloads page later).
#[derive(Default)]
pub struct DownloadsSession {
    /// The manager handle (`None` only in exotic test setups).
    pub manager: Option<DownloadManager>,
    /// Correlation counter for `DownloadQueryOptions` requests.
    pub options_request: u64,
    pub notices: Vec<String>,
    pub last_notice: Option<(String, Instant)>,
    /// Offline playback requested before `MpvPlayer` existed; the runner
    /// loads it as soon as the player is ready.
    pub pending_local_play: Option<LocalPlaybackPlan>,
    /// The download that owns the active offline playback (see
    /// `LocalPlayOwner`). `None` while nothing plays from local files.
    pub active_local_play: Option<LocalPlayOwner>,
    /// Most recent `DownloadEvent::OptionsReady` result delivered by the
    /// manager (`(tag, video_id, result)`).
    pub last_options: Option<(u64, String, Result<Vec<DownloadQualityOption>, String>)>,
}
