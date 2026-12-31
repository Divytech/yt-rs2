//! Download manager: persistence bridge to the SQLite storage worker.
//!
//! The engine never touches rusqlite directly; record updates flow through
//! the existing bounded `StorageCmd` channel (best-effort for progress
//! checkpoints, reliable for state transitions). Progress checkpoints are
//! debounced so a fast transfer cannot flood the worker queue, and nothing
//! is persisted while the manager has no storage hook (headless tests).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::storage::models::DownloadRecord;
use crate::storage::worker::StorageCmd;

use super::Entry;
use super::model::{DownloadDestination, DownloadKind, DownloadQualityChoice, DownloadStatus};

/// Minimum interval between progress checkpoints of one item.
const PROGRESS_DEBOUNCE: Duration = Duration::from_secs(5);

pub(crate) struct PersistBridge {
    tx: Mutex<Option<SyncSender<StorageCmd>>>,
    shutdown: AtomicBool,
    last_progress: Mutex<HashMap<u64, Instant>>,
}

impl PersistBridge {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            tx: Mutex::new(None),
            shutdown: AtomicBool::new(false),
            last_progress: Mutex::new(HashMap::new()),
        })
    }

    pub(crate) fn set_sender(&self, tx: Option<SyncSender<StorageCmd>>) {
        let mut guard = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        *guard = tx;
    }

    fn send(&self, record: DownloadRecord) {
        if self.shutdown.load(Ordering::Acquire) {
            return;
        }
        let guard = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = guard.as_ref() {
            // Best-effort: a full queue drops this update (the next
            // transition re-persists; terminal states are also flushed at
            // shutdown).
            let _ = tx.try_send(StorageCmd::SaveDownloadRecord(record));
        }
    }

    /// Persist a state transition (always fresh, never debounced).
    pub(crate) fn save_entry(&self, entry: &Entry, local_paths: Vec<String>) {
        self.send(entry_to_record(entry, local_paths));
        self.last_progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&entry.id);
    }

    /// Debounced Running-progress checkpoint (restart recovery needs only
    /// recent bytes; the partial file on disk is the authoritative truth
    /// anyway, so a dropped checkpoint loses nothing).
    pub(crate) fn save_progress_checkpoint(&self, entry: &Entry) {
        if entry
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_db_str()
            != "running"
        {
            return;
        }
        let due = {
            let mut last = self.last_progress.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            let due = last
                .get(&entry.id)
                .is_none_or(|t| now.duration_since(*t) >= PROGRESS_DEBOUNCE);
            if due {
                last.insert(entry.id, now);
            }
            due
        };
        if due {
            self.send(entry_to_record(entry, Vec::new()));
        }
    }

    /// Flush final records at application shutdown. Persisted Running
    /// items are auto-resumed on the next start.
    pub(crate) fn flush_shutdown(&self, entries: &[Arc<Entry>]) {
        self.shutdown.store(true, Ordering::Release);
        let guard = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        let Some(tx) = guard.as_ref() else {
            return;
        };
        for entry in entries {
            if entry.removed.load(Ordering::Acquire) {
                continue;
            }
            let stored = entry
                .local_paths
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let mut record = entry_to_record(entry, Vec::new());
            if record.status == "completed" && !stored.is_empty() {
                record.local_paths_json = Some(paths_to_json(&stored));
            }
            // Blocking send: shutdown must not lose the final state.
            let _ = tx.send(StorageCmd::SaveDownloadRecord(record));
        }
    }

    /// Delete a record (download removed from history).
    pub(crate) fn delete_record(&self, profile_id: i64, id: u64) {
        let guard = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = guard.as_ref() {
            let _ = tx.try_send(StorageCmd::DeleteDownloadRecord {
                epoch: 0,
                profile_id,
                download_id: id,
            });
        }
    }

    /// Persist a terminal *cancelled* snapshot of an entry being deleted
    /// while still live (D3). The engine stops persisting the moment it is
    /// marked removed, so without this row a crash before the file cleanup
    /// finished would auto-resume a download the user already deleted on
    /// the next start.
    pub(crate) fn save_terminal_cancelled(&self, entry: &Entry) {
        let mut record = entry_to_record(entry, Vec::new());
        record.status = DownloadStatus::Cancelled.as_db_str().to_owned();
        self.send(record);
    }
}

fn paths_to_json(paths: &[PathBuf]) -> String {
    serde_json::to_string(
        &paths
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect::<Vec<_>>(),
    )
    .unwrap_or_else(|_| "[]".to_owned())
}

/// Build the persistent record from live entry state.
pub(crate) fn entry_to_record(entry: &Entry, local_paths: Vec<String>) -> DownloadRecord {
    let status = entry
        .status
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let resolved = entry
        .resolved
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let (error_kind, error_detail, retryable) = match &status {
        DownloadStatus::Failed {
            kind,
            detail,
            retryable,
        } => (
            Some(kind.as_db_str().to_owned()),
            Some(detail.clone()),
            *retryable,
        ),
        _ => (None, None, false),
    };
    let (kind, video_itag, audio_itag) = match &resolved {
        Some(t) => (
            t.kind,
            t.video.as_ref().map(|v| v.itag),
            t.audio.as_ref().map(|a| a.itag),
        ),
        None => (default_kind(&entry.request.quality), None, None),
    };
    let (external_dir, external_file_name) = match &entry.request.destination {
        DownloadDestination::External {
            directory,
            file_name,
        } => (
            Some(directory.to_string_lossy().to_string()),
            Some(file_name.clone()),
        ),
        _ => (None, None),
    };
    let mut local_paths_json = None;
    if matches!(status, DownloadStatus::Completed) {
        let stored = entry
            .local_paths
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if !stored.is_empty() {
            local_paths_json = Some(paths_to_json(&stored));
        } else if !local_paths.is_empty() {
            local_paths_json = Some(paths_to_json(
                &local_paths
                    .into_iter()
                    .map(PathBuf::from)
                    .collect::<Vec<_>>(),
            ));
        }
    }
    DownloadRecord {
        download_id: entry.id,
        profile_id: entry.profile_id,
        video_id: entry.request.video_id.clone(),
        title: entry.request.title.clone(),
        channel_name: entry.request.channel_name.clone(),
        thumb_url: entry.request.thumb_url.clone(),
        kind: kind.as_db_str().to_owned(),
        status: status.as_db_str().to_owned(),
        destination_kind: entry.request.destination.kind().as_db_str().to_owned(),
        tier: quality_tier(&entry.request.quality),
        fps: quality_fps(&entry.request.quality),
        audio_lang: quality_lang(&entry.request.quality),
        quality_label: entry
            .quality_label
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone(),
        video_itag,
        audio_itag,
        total_bytes: entry.progress.total(),
        downloaded_bytes: entry.progress.downloaded(),
        external_dir,
        external_file_name,
        error_kind,
        error_detail,
        retryable,
        merge_note: entry
            .merge_note
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone(),
        local_paths_json,
        created_at: entry.created_at,
        updated_at: crate::storage::schema::now_unix(),
    }
}

fn default_kind(choice: &DownloadQualityChoice) -> DownloadKind {
    match choice {
        DownloadQualityChoice::AudioOnly { .. } => DownloadKind::AudioOnly,
        _ => DownloadKind::Video,
    }
}

fn quality_tier(choice: &DownloadQualityChoice) -> u64 {
    match choice {
        DownloadQualityChoice::Video { tier, .. } => *tier,
        _ => 0,
    }
}

fn quality_fps(choice: &DownloadQualityChoice) -> Option<u64> {
    match choice {
        DownloadQualityChoice::Video { fps, .. } => *fps,
        _ => None,
    }
}

fn quality_lang(choice: &DownloadQualityChoice) -> Option<String> {
    match choice {
        DownloadQualityChoice::AudioOnly { lang } => lang.clone(),
        _ => None,
    }
}
