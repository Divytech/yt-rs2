//! App-layer wiring for the download manager backend.
//!
//! This is the integration contract the Downloads UI calls into: typed
//! `UiAction` variants, per-frame event draining, profile-scoped record
//! adoption, playback pacing and the offline playback lifecycle (see
//! `docs/DOWNLOAD_MANAGER_BACKEND_HANDOFF.md`).
//!
//! D1 offline playback fix: `DownloadPlay` now routes through the existing
//! Watch page — the route activation consumes the parked local plan (no
//! online stream resolution), the player loads the local files, and the
//! Watch page / mini-player / PiP / fullscreen / seeking / volume all work
//! through the existing implementations. The active offline playback is
//! owned by its (profile, download) and stopped (releasing file handles)
//! before that download's files are deleted.

use eframe::egui;

use crate::backend::Backend;
use crate::downloads::{
    DownloadEvent, DownloadId, DownloadManager, DownloadRequest, DownloadsSession, LocalPlayOwner,
    LocalPlaybackPlan,
};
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
        // Ownership hygiene: the offline-playback claim only lives while the
        // player still holds that exact local file (`expected_uri`). Any
        // other load (online watch, another download) or stop drops it, so a
        // later delete of that download cannot stop something unrelated.
        if let Some(owner) = self.downloads.active_local_play.as_ref()
            && self.playback.expected_uri.as_deref() != Some(owner.uri.as_str())
        {
            self.downloads.active_local_play = None;
        }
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
            DownloadEvent::DeleteFailed { detail, .. } => {
                // D3: file removal failed (locked file / permission). The
                // record and the row were kept — tell the user instead of
                // silently leaving files behind.
                self.downloads.notice(format!(
                    "Could not delete the saved files: {detail}. The download entry was kept — \
                     fix the cause and delete it again"
                ));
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
    pub(super) fn handle_download_action(&mut self, act: &UiAction, ctx: &egui::Context) -> bool {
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
                    Ok(_id) => {
                        // D2B: persist the last successfully selected
                        // external download folder through the existing
                        // profile settings pipeline, so the next dialog
                        // prefills it (the enqueue above already validated
                        // that the folder is absolute, exists and is
                        // writable — only a *successful* selection is
                        // remembered). Per profile, never during private
                        // sessions (those never reach this arm).
                        if let crate::downloads::DownloadDestination::External {
                            directory, ..
                        } = &request.destination
                        {
                            let dir = directory.to_string_lossy().to_string();
                            if !dir.is_empty() {
                                self.lib.downloads_external_dir = dir;
                                self.mark_settings_dirty();
                            }
                        }
                    }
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
                // D3 cross-profile guard: a stale action must never touch
                // another profile's downloads (the page lists only the
                // active profile's items; a same-id item of another profile
                // is a different, unrelated download).
                if let Some(m) = self.downloads.manager.as_ref()
                    && let Some(owner) = m.entry_profile(*download_id)
                    && owner != self.lib.active_profile_id
                {
                    self.downloads
                        .notice("That download belongs to another profile".to_owned());
                    return true;
                }
                // D1 fix: stop the offline playback this download owns before
                // its record and files are removed — the player must release
                // the local file handles first (otherwise audio keeps running
                // until application termination, and the file deletion fails
                // on platforms that lock open files). Unrelated downloads
                // never stop the playing one.
                if self.download_owns_active_playback(*download_id) {
                    self.stop_active_local_playback(ctx);
                } else if let Some(plan) = self.downloads.pending_local_play.as_ref()
                    && plan.profile_id == self.lib.active_profile_id
                    && plan.download_id == *download_id
                {
                    // A parked (not yet loaded) play of this download is
                    // void as well — it must not surface from deleted files.
                    self.downloads.pending_local_play = None;
                }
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
                    Some(plan) => {
                        // Route to the Watch page first: the route
                        // activation consumes the parked plan and the runner
                        // hands the local files to the existing player —
                        // entirely from local files, no online stream
                        // resolution.
                        let video_id = plan.video_id.clone();
                        self.downloads.pending_local_play = Some(plan);
                        self.navigate(super::state::Route::Watch(video_id.clone()), ctx);
                    }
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

    /// Whether the given download owns the playback that is currently
    /// loaded in the player (profile + download id + exact local uri match
    /// — any other load, or a stop, invalidates the claim; a same-id
    /// download of another profile is a different, unrelated item).
    pub(super) fn download_owns_active_playback(&self, download_id: DownloadId) -> bool {
        let Some(owner) = self.downloads.active_local_play.as_ref() else {
            return false;
        };
        owner.profile_id == self.lib.active_profile_id
            && owner.download_id == download_id
            && self.playback.expected_uri.as_deref() == Some(owner.uri.as_str())
    }

    /// Whether the current playback is an offline download session (used to
    /// keep local-file failures from ever re-resolving online).
    pub(super) fn offline_playback_active(&self) -> bool {
        self.downloads
            .active_local_play
            .as_ref()
            .is_some_and(|owner| self.playback.expected_uri.as_deref() == Some(owner.uri.as_str()))
    }

    /// Stop the offline playback a download owns (its files are about to be
    /// deleted): flush its watch progress, stop the player (releasing the
    /// local file handles), tear down the watch state it presented, and
    /// return from its Watch page.
    pub(super) fn stop_active_local_playback(&mut self, ctx: &egui::Context) {
        let Some(owner) = self.downloads.active_local_play.take() else {
            return;
        };
        self.flush_playback_progress(true);
        if let Some(mpv) = &mut self.mpv {
            mpv.stop();
        }
        self.playback.mark_stop();
        self.status.phase = self.playback.phase;
        self.status.time_pos = 0.0;
        self.status.duration = 0.0;
        self.status.width = 0;
        self.status.height = 0;
        self.status.buffered_ranges.clear();
        self.loading_watch = false;
        self.pending_autoplay = None;
        self.status_note = None;
        self.downloads.pending_local_play = None;
        if self
            .watch
            .as_ref()
            .is_some_and(|w| w.streams.video_id == owner.video_id)
        {
            self.watch = None;
            self.cached_variants.clear();
            self.cached_audio_tracks.clear();
        }
        if self.current_route().watch_id() == Some(owner.video_id.as_str()) {
            self.go_back(ctx);
        }
    }

    /// Hand a finished download to the existing libmpv player (local paths
    /// pass through the chunker unchanged; separate audio tracks load
    /// through the same `audio-files` mechanism streaming playback uses).
    ///
    /// D1 fix: this also presents the offline Watch state (title, channel,
    /// caches) so the existing Watch page, mini-player, PiP, fullscreen,
    /// seeking and volume operate on it exactly like any other video. When
    /// the player does not exist yet the plan parks until the runner's lazy
    /// `ensure_mpv` creates it (the presentation is deferred with it so no
    /// half-presented state survives a fast navigation away).
    pub(super) fn start_offline_playback(&mut self, plan: LocalPlaybackPlan) {
        let primary_path = if plan.audio_only {
            plan.audio_path.as_ref().or(plan.video_path.as_ref())
        } else {
            plan.video_path.as_ref()
        };
        let Some(primary_path) = primary_path else {
            self.downloads
                .notice("That download has no playable files".to_owned());
            self.downloads.pending_local_play = None;
            return;
        };
        // Separate audio track (managed video downloads); merged external
        // files carry their audio inside the container, so no external
        // track is attached. Audio-only plans play the single file with
        // video decoding disabled.
        let separate_audio = if plan.audio_only {
            None
        } else {
            plan.audio_path.as_deref()
        };
        let primary_uri = primary_path.to_string_lossy().to_string();
        // Present the offline Watch state first so every surface that
        // reads `self.watch` (Watch page, mini-player, PiP, fullscreen,
        // desktop outputs) sees this video like any other.
        self.present_offline_watch(&plan, &primary_uri);
        // Pre-computed before the player borrow (see the property sync
        // below — a method call on `self` cannot run under it).
        let loop_file = self.effective_loop_file();
        let Some(mpv) = self.mpv.as_mut() else {
            // Defer until the runner's lazy `ensure_mpv` creates it; the
            // deferred load re-presents when the player actually loads.
            self.downloads.pending_local_play = Some(plan);
            return;
        };
        // Mirror the pre-load property sync `load_stream_quality` applies
        // for online loads so volume/speed/loop/loudness behave the same.
        mpv.set_buffer_profile(self.buffer_profile);
        mpv.set_loop_file(loop_file);
        mpv.set_volume(self.volume);
        mpv.set_speed(self.speed);
        mpv.set_loudnorm(self.loudnorm);
        let result = if plan.audio_only {
            mpv.load_audio_only(&primary_uri, None, 0, false, None, false)
        } else {
            match separate_audio {
                Some(audio_path) => mpv.load(
                    &primary_uri,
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
                    &primary_uri,
                    None,
                    0,
                    None,
                    None,
                    0,
                    false,
                    None,
                    false,
                    false,
                ),
            }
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
                self.status.phase = self.playback.phase;
                self.status_note = Some(format!("Playing offline: {}", plan.title));
            }
            Err(e) => {
                self.downloads
                    .notice(format!("Offline playback failed: {e}"));
                self.playback.mark_error();
                self.status.phase = self.playback.phase;
                self.downloads.active_local_play = None;
            }
        }
    }

    /// Build the offline Watch state from the plan (no online resolution):
    /// empty stream lists keep quality/ABR/audio-track machinery idle, and
    /// the player reports duration/position as usual. Claims the playback
    /// ownership for the plan's (profile, download).
    fn present_offline_watch(&mut self, plan: &LocalPlaybackPlan, primary_uri: &str) {
        self.loading_watch = false;
        self.set_watch_address_bar(&plan.video_id);
        self.watch = Some(crate::api::WatchLoad {
            streams: crate::api::PlayerStreams {
                video_id: plan.video_id.clone(),
                title: plan.title.clone(),
                author: plan.channel_name.clone(),
                is_live: false,
                is_active_live: false,
                is_upcoming: false,
                is_live_dvr_enabled: false,
                videos: Vec::new(),
                audios: Vec::new(),
                hls_manifest_url: None,
                captions: Vec::new(),
                translation_languages: Vec::new(),
                playback_ua: crate::api::VISIONOS_UA.to_owned(),
            },
            details: crate::api::WatchDetails {
                title: plan.title.clone(),
                channel: plan.channel_name.clone(),
                ..Default::default()
            },
        });
        self.sync_watch_caches();
        self.stream_summary = if plan.audio_only {
            "Downloaded (audio only)".to_owned()
        } else {
            "Downloaded (local)".to_owned()
        };
        self.current_quality_tier = 0;
        self.video_bitrate = 0;
        self.audio_bitrate = 0;
        self.dynamic_range = crate::api::DynamicRange::Sdr;
        self.bit_depth = 8;
        // Local files have no live window and no upstream watch-time
        // session: EOF is a completion, and nothing is reported to Google
        // watch history for a purely local playback.
        self.playback.live_stream = false;
        self.upstream_watch_reported = true;
        self.downloads.active_local_play = Some(LocalPlayOwner {
            profile_id: plan.profile_id,
            download_id: plan.download_id,
            video_id: plan.video_id.clone(),
            uri: primary_uri.to_owned(),
        });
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
        // D3: seed the id allocator above every persisted download id
        // (across ALL profiles) so this session can never re-allocate an
        // id another profile already owns.
        worker.send(StorageCmd::QueryDownloadsIdFloor);
    }
}

#[allow(unused)]
fn assert_types(_: Option<DownloadRequest>) {}
