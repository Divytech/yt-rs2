//! App-layer wiring for the download manager backend.
//!
//! This is the integration contract the future Downloads UI (AI Studio
//! phase) calls into: typed `UiAction` variants, per-frame event draining,
//! profile-scoped record adoption, playback pacing and offline playback
//! handoff. No UI page lives here (see
//! `docs/DOWNLOAD_MANAGER_BACKEND_HANDOFF.md`).

use eframe::egui;

use crate::backend::Backend;
use crate::downloads::{DownloadEvent, DownloadManager, DownloadRequest, DownloadsSession};
use crate::storage::models::DownloadRecord;
use crate::storage::worker::StorageCmd;
use crate::ui::UiAction;

/// Build the app-side session from a ready backend (called from both
/// constructors).
pub(super) fn new_downloads_session(
    backend: &Backend,
    ui_ctx: Option<egui::Context>,
) -> DownloadsSession {
    DownloadsSession {
        manager: Some(DownloadManager::new(crate::downloads::DownloadDeps {
            rt: backend.runtime_handle(),
            http: backend.api.http.clone(),
            api: std::sync::Arc::clone(&backend.api),
            ui_ctx,
        })),
        ..Default::default()
    }
}

impl super::state::YtApp {
    /// Drain engine events and keep the playback pacing flag current. Runs
    /// every frame before the UI draws.
    pub(super) fn drain_download_events(&mut self) {
        let Some(manager) = self.downloads.manager.as_ref() else {
            return;
        };
        // Playback pacing: only phases that consume remote bandwidth count
        // as active.
        let playing = matches!(
            self.status.phase,
            crate::mpv::state::PlaybackPhase::Loading
                | crate::mpv::state::PlaybackPhase::Playing
                | crate::mpv::state::PlaybackPhase::Buffering
                | crate::mpv::state::PlaybackPhase::Seeking
                | crate::mpv::state::PlaybackPhase::SwitchingQuality
                | crate::mpv::state::PlaybackPhase::Recovering
        );
        manager.set_playback_active(playing);
        for event in manager.take_events() {
            self.apply_download_event(event);
        }
    }

    fn apply_download_event(&mut self, event: DownloadEvent) {
        match event {
            DownloadEvent::OptionsReady {
                tag,
                video_id,
                result,
            } => {
                self.downloads.last_options = Some((tag, video_id, result));
            }
            DownloadEvent::Completed { paths, .. } => {
                let files = paths
                    .iter()
                    .map(|p| {
                        p.file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default()
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                self.downloads.notice(format!("Download finished: {files}"));
            }
            DownloadEvent::Failed {
                kind,
                detail,
                retryable,
                ..
            } => {
                let hint = if retryable { " (retry available)" } else { "" };
                self.downloads.notice(format!(
                    "Download failed: {} — {detail}{hint}",
                    kind.label()
                ));
            }
            DownloadEvent::Cancelled { .. } => {
                self.downloads.notice("Download cancelled".to_owned());
            }
            DownloadEvent::Notice(detail) => {
                self.downloads.notice(format!("Download note: {detail}"));
            }
        }
    }

    /// Adopt persisted records delivered by the storage worker.
    pub(super) fn adopt_download_records(&mut self, profile_id: i64, records: Vec<DownloadRecord>) {
        if let Some(manager) = self.downloads.manager.as_ref() {
            manager.load_records(profile_id, records);
        }
    }

    /// Forward download `UiAction`s to the manager (the frontend
    /// contract). Returns whether the action was consumed here.
    pub(super) fn handle_download_action(&mut self, act: &UiAction) -> bool {
        match act {
            UiAction::DownloadQueryOptions { video_id } => {
                if let Some(manager) = self.downloads.manager.as_ref() {
                    self.downloads.options_request = self.downloads.options_request.wrapping_add(1);
                    manager.query_options(self.downloads.options_request, video_id.clone());
                }
                true
            }
            UiAction::DownloadEnqueue { request } => {
                if self.lib.private_mode || self.lib.private_route {
                    self.downloads
                        .notice("Downloads are disabled during private sessions".to_owned());
                    return true;
                }
                let profile_id = self.lib.active_profile_id;
                let Some(manager) = self.downloads.manager.as_ref() else {
                    return true;
                };
                match manager.enqueue(profile_id, request.clone()) {
                    Ok(_id) => {}
                    Err(detail) => {
                        self.downloads
                            .notice(format!("Download rejected: {detail}"));
                    }
                }
                true
            }
            UiAction::DownloadPause(id) => {
                if let Some(m) = self.downloads.manager.as_ref() {
                    m.pause(*id);
                }
                true
            }
            UiAction::DownloadResume(id) => {
                if let Some(m) = self.downloads.manager.as_ref() {
                    m.resume(*id);
                }
                true
            }
            UiAction::DownloadCancel(id) => {
                if let Some(m) = self.downloads.manager.as_ref() {
                    m.cancel(*id);
                }
                true
            }
            UiAction::DownloadRetry(id) => {
                if let Some(m) = self.downloads.manager.as_ref() {
                    m.retry(*id);
                }
                true
            }
            UiAction::DownloadDelete {
                download_id,
                remove_files,
            } => {
                if let Some(m) = self.downloads.manager.as_ref() {
                    m.delete(*download_id, *remove_files);
                }
                true
            }
            UiAction::DownloadResumeInterrupted => {
                let profile_id = self.lib.active_profile_id;
                if let Some(manager) = self.downloads.manager.as_ref() {
                    let n = manager.resume_interrupted(profile_id);
                    if n > 0 {
                        self.downloads
                            .notice(format!("Resumed {n} interrupted download(s)"));
                    }
                }
                true
            }
            UiAction::DownloadPlay(id) => {
                let plan = self
                    .downloads
                    .manager
                    .as_ref()
                    .and_then(|m| m.local_playback_plan(*id));
                match plan {
                    Some(plan) => self.queue_offline_playback(plan),
                    None => {
                        self.downloads
                            .notice("That download is not finished yet".to_owned());
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// Hand a finished download to the existing libmpv player (local paths
    /// pass through the chunker unchanged; separate audio tracks load
    /// through the same `audio-files` mechanism streaming playback uses).
    pub(super) fn queue_offline_playback(&mut self, plan: crate::downloads::LocalPlaybackPlan) {
        if self.mpv.is_none() {
            // Defer until the runner's lazy `ensure_mpv` creates it.
            self.downloads.pending_local_play = Some(plan);
        } else {
            self.start_offline_playback(plan);
        }
    }

    pub(super) fn start_offline_playback(&mut self, plan: crate::downloads::LocalPlaybackPlan) {
        let Some(mpv) = self.mpv.as_mut() else {
            self.downloads.pending_local_play = Some(plan);
            return;
        };
        let Some(video_path) = &plan.video_path else {
            self.downloads
                .notice("That download has no playable files".to_owned());
            return;
        };
        let video_uri = video_path.to_string_lossy().to_string();
        let result = match &plan.audio_path {
            Some(audio_path) => mpv.load(
                &video_uri,
                None,
                0,
                Some(&audio_path.to_string_lossy()),
                None,
                0,
                false,
                None,
                false,
                false,
            ),
            None => mpv.load(
                &video_uri, None, 0, None, None, 0, false, None, false, false,
            ),
        };
        match result {
            Ok((uri, stream_epoch)) => {
                self.playback.begin_load(
                    uri,
                    stream_epoch,
                    crate::mpv::state::PendingRestore {
                        seek_pos: None,
                        paused: false,
                    },
                    false,
                    false,
                );
                self.status_note = Some(format!("Playing offline: {}", plan.title));
            }
            Err(e) => {
                self.downloads
                    .notice(format!("Offline playback failed: {e}"));
            }
        }
    }
}

impl DownloadsSession {
    pub(super) fn notice(&mut self, detail: String) {
        if self.notices.len() > 64 {
            self.notices.clear();
        }
        self.notices.push(detail.clone());
        self.last_notice = Some((detail, std::time::Instant::now()));
    }
}

/// Give the manager its storage hook and query the active profile's
/// records (restart recovery) — forwarded from `attach_storage`.
pub(super) fn connect_storage(
    app: &mut super::state::YtApp,
    worker: &crate::storage::StorageWorker,
    paths: &crate::storage::StoragePaths,
) {
    if let Some(manager) = app.downloads.manager.as_ref() {
        manager.set_storage(Some(worker.cmd_tx()), paths);
        worker.send(StorageCmd::QueryDownloads {
            epoch: app.lib.profile_epoch,
            profile_id: app.lib.active_profile_id,
        });
    }
}

#[allow(unused)]
fn assert_types(_: Option<DownloadRequest>) {}
