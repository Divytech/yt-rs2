use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::api::{PlayerStreams, VideoCard, WatchDetails, WatchLoad, is_video_id};
use crate::mpv::state::PlaybackPhase;
use crate::storage::models::{
    AutoplayPolicy, CollectionItem, CollectionKind, CollectionSummary, HistoryEntry,
    LocalSubscription, ProfileSettings, ProfileSummary, QueueEntry, RepeatMode, SearchHistoryItem,
    StorageStats, SubFeedItem, VideoLibraryFlags, WatchRecordInput, valid_resume_position,
};
use crate::storage::{
    BackupSummary, COLLECTION_PAGE_SIZE, DiskThumbBacking, StorageCmd, StorageEvent, StoragePaths,
    StorageWorker,
};
use crate::ui::{LibraryFormState, LibrarySection, UiAction};

use super::state::{Route, YtApp, is_finite_media};

pub(super) struct LibraryState {
    pub active_profile_id: i64,
    pub profile_epoch: u64,
    pub snapshot_ready: bool,

    pub profiles: Vec<ProfileSummary>,
    pub collections: Vec<CollectionSummary>,
    pub active_collection_id: Option<i64>,
    pub collection_items: Vec<CollectionItem>,
    pub collection_has_next: bool,
    pub collection_loading: bool,
    pub collection_load_failed: bool,
    pub collection_next_offset: usize,
    pub collection_pending_offset: usize,
    pub collection_pending_append: bool,
    pub collection_reconciling: bool,
    pub collection_reconcile_target: usize,
    pub collection_reconcile_buf: Vec<CollectionItem>,

    pub history_items: Vec<HistoryEntry>,
    pub history_has_next: bool,
    pub history_loading: bool,
    pub history_load_failed: bool,
    pub history_next_offset: usize,
    pub history_pending_limit: usize,
    pub history_pending_offset: usize,
    pub history_pending_append: bool,
    pub history_request: u64,
    pub watched_ids: HashSet<String>,

    /// Signed-out Home Feed Part A: live emptiness of the active profile's
    /// watch history / local subscriptions, answered by
    /// `StorageCmd::ProbeGuestHome` on signed-out Home activation. `None`
    /// means "not probed (or probe failed)" and must never be read as empty.
    pub guest_history_empty: Option<bool>,
    pub guest_subs_empty: Option<bool>,

    pub subscriptions: Vec<LocalSubscription>,
    pub sub_feed: Vec<SubFeedItem>,
    pub subs_request: u64,
    pub collection_request: u64,
    pub sub_refreshing: bool,

    pub search_history: Vec<SearchHistoryItem>,
    pub current_flags: VideoLibraryFlags,
    pub stats: StorageStats,
    pub backups: Vec<BackupSummary>,
    pub disk_backing: Option<DiskThumbBacking>,

    pub offline_notice: Option<String>,
    pub storage_notice: Option<String>,

    pub queue: Vec<QueueEntry>,
    pub saved_queue: Vec<QueueEntry>,
    pub saved_queue_idx: Option<usize>,
    pub queue_request: u64,
    append_queue: bool,
    pub(super) discard_watch_progress: bool,
    pub(super) private_route: bool,
    pub queue_idx: Option<usize>,
    pub repeat_mode: RepeatMode,
    pub autoplay_queue: bool,
    pub autoplay_policy: AutoplayPolicy,
    pub persist_queue: bool,
    pub queue_dirty: bool,
    pub last_queue_save: Instant,
    pub unavailable_skipped: HashSet<String>,

    pub settings_dirty: bool,
    pub last_settings_edit: Instant,
    pub last_resume_flush: Instant,
    pub last_flushed_pos: f64,
    pub last_flushed_video: Option<String>,
    pub pending_resume_seek: Option<(String, f64, bool)>,

    // Profile-scoped settings mirrored on YtApp runtime:
    pub muted_pref: bool,
    pub captions_enabled_pref: bool,
    pub caption_lang_pref: Option<String>,
    pub sub_font_scale: f32,
    pub sub_bottom_margin: f32,
    pub sub_bg_alpha: u8,
    pub audio_lang_pref: Option<String>,
    pub background_playback: bool,
    pub max_auto_height_pref: Option<u64>,
    pub preferred_codec_pref: Option<String>,
    pub sb_categories: String,
    pub sb_excluded_channels: Vec<String>,
    pub ryd_enabled: bool,
    pub dearrow_enabled: bool,
    pub record_watch_history: bool,
    pub record_search_history: bool,
    pub auto_resume: bool,
    pub history_retention_days: Option<u32>,
    pub search_history_limit: usize,
    // Session overrides must survive an async snapshot without being saved back.
    pub(super) launch_private: Option<bool>,
    saved_decode: Option<(bool, bool)>,
    pub normal_quality_pref: crate::storage::models::QualityModeSetting,
    pub shorts_quality_pref: crate::storage::models::QualityModeSetting,
    pub private_mode: bool,
    pub bg_paused_by_minimize: bool,

    // Content filters & local temporary hides
    pub hide_shorts: bool,
    pub hide_watched: bool,
    pub hide_upcoming: bool,
    pub blocked_channels: Vec<String>,
    pub blocked_keywords: Vec<String>,
    pub blocked_keywords_lower: Vec<String>,
    pub hidden_videos: HashSet<String>,
    pub last_hidden_video: Option<String>,
    pub bypass_filters: bool,

    /// D2B: last successfully used external download destination folder of
    /// the active profile (mirrors the persisted profile setting; empty =
    /// none). Prefilled by the Download dialog.
    pub downloads_external_dir: String,

    pub form: LibraryFormState,
}

impl LibraryState {
    pub(super) fn new(initial_profile_id: i64) -> Self {
        let now = Instant::now();
        let def = ProfileSettings::default();
        Self {
            active_profile_id: initial_profile_id.max(1),
            profile_epoch: 1,
            snapshot_ready: false,
            profiles: Vec::new(),
            collections: Vec::new(),
            active_collection_id: None,
            collection_items: Vec::new(),
            collection_has_next: false,
            collection_loading: false,
            collection_load_failed: false,
            collection_next_offset: 0,
            collection_pending_offset: 0,
            collection_pending_append: false,
            collection_reconciling: false,
            collection_reconcile_target: 0,
            collection_reconcile_buf: Vec::new(),
            history_items: Vec::new(),
            history_has_next: false,
            history_loading: false,
            history_load_failed: false,
            history_next_offset: 0,
            history_pending_limit: LibraryFormState::default().history_limit,
            history_pending_offset: 0,
            history_pending_append: false,
            history_request: 0,
            watched_ids: HashSet::new(),
            guest_history_empty: None,
            guest_subs_empty: None,
            subscriptions: Vec::new(),
            sub_feed: Vec::new(),
            subs_request: 0,
            collection_request: 0,
            sub_refreshing: false,
            search_history: Vec::new(),
            current_flags: VideoLibraryFlags::default(),
            stats: StorageStats::default(),
            backups: Vec::new(),
            disk_backing: None,
            offline_notice: None,
            storage_notice: None,
            queue: Vec::new(),
            saved_queue: Vec::new(),
            saved_queue_idx: None,
            queue_request: 0,
            append_queue: false,
            discard_watch_progress: false,
            private_route: false,
            queue_idx: None,
            repeat_mode: RepeatMode::Off,
            autoplay_queue: true,
            autoplay_policy: def.autoplay_policy,
            persist_queue: def.persist_queue,
            queue_dirty: false,
            last_queue_save: now,
            unavailable_skipped: HashSet::new(),
            settings_dirty: false,
            last_settings_edit: now,
            last_resume_flush: now,
            last_flushed_pos: -1.0,
            last_flushed_video: None,
            pending_resume_seek: None,
            muted_pref: def.muted,
            captions_enabled_pref: def.captions_enabled,
            caption_lang_pref: def.caption_lang,
            sub_font_scale: def.sub_font_scale,
            sub_bottom_margin: def.sub_bottom_margin,
            sub_bg_alpha: def.sub_bg_alpha,
            audio_lang_pref: def.audio_lang,
            background_playback: def.background_playback,
            max_auto_height_pref: def.max_auto_height,
            preferred_codec_pref: def.preferred_codec,
            sb_categories: def.sb_categories,
            sb_excluded_channels: def.sb_excluded_channels,
            ryd_enabled: def.ryd_enabled,
            dearrow_enabled: def.dearrow_enabled,
            record_watch_history: def.record_watch_history,
            record_search_history: def.record_search_history,
            auto_resume: def.auto_resume,
            history_retention_days: def.history_retention_days,
            search_history_limit: def.search_history_limit,
            launch_private: None,
            saved_decode: None,
            normal_quality_pref: def.quality_mode,
            shorts_quality_pref: def.shorts_quality_mode,
            private_mode: def.private_mode,
            bg_paused_by_minimize: false,
            hide_shorts: def.hide_shorts,
            hide_watched: def.hide_watched,
            hide_upcoming: def.hide_upcoming,
            blocked_channels: def.blocked_channels,
            blocked_keywords: def.blocked_keywords,
            blocked_keywords_lower: Vec::new(),
            hidden_videos: HashSet::new(),
            last_hidden_video: None,
            bypass_filters: false,
            downloads_external_dir: String::new(),
            form: LibraryFormState::default(),
        }
    }

    pub fn sync_filter_cache(&mut self) {
        self.blocked_keywords_lower = self
            .blocked_keywords
            .iter()
            .map(|k| k.to_ascii_lowercase())
            .filter(|k| !k.is_empty())
            .collect();
    }

    pub fn card_visible(&self, card: &VideoCard) -> bool {
        CardFilter {
            bypass: self.bypass_filters,
            hide_shorts: self.hide_shorts,
            hide_upcoming: self.hide_upcoming,
            hide_watched: self.hide_watched,
            hidden_videos: &self.hidden_videos,
            watched_ids: &self.watched_ids,
            blocked_channels: &self.blocked_channels,
            blocked_keywords_lower: &self.blocked_keywords_lower,
        }
        .allows(card)
    }
}

pub(super) struct CardFilter<'a> {
    pub bypass: bool,
    pub hide_shorts: bool,
    pub hide_upcoming: bool,
    pub hide_watched: bool,
    pub hidden_videos: &'a HashSet<String>,
    pub watched_ids: &'a HashSet<String>,
    pub blocked_channels: &'a [String],
    pub blocked_keywords_lower: &'a [String],
}

impl CardFilter<'_> {
    pub fn allows(&self, card: &VideoCard) -> bool {
        if self.bypass || card.unavailable {
            return true;
        }
        if self.hidden_videos.contains(&card.id) {
            return false;
        }
        if self.hide_shorts && card.is_short {
            return false;
        }
        if self.hide_upcoming && card.is_upcoming {
            return false;
        }
        if self.hide_watched && self.watched_ids.contains(&card.id) {
            return false;
        }
        if !self.blocked_channels.is_empty()
            && self.blocked_channels.iter().any(|b| {
                (!card.channel_id.is_empty() && b == &card.channel_id)
                    || (!card.channel.is_empty() && b.eq_ignore_ascii_case(card.channel.trim()))
            })
        {
            return false;
        }
        if !self.blocked_keywords_lower.is_empty()
            && self
                .blocked_keywords_lower
                .iter()
                .any(|kw| contains_ascii_ci(&card.title, kw))
        {
            return false;
        }
        true
    }
}

fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let n = needle_lower.as_bytes();
    if n.is_empty() {
        return false;
    }
    let h = haystack.as_bytes();
    if h.len() < n.len() {
        return false;
    }
    h.windows(n.len())
        .any(|w| w.iter().zip(n).all(|(a, b)| a.to_ascii_lowercase() == *b))
}

impl YtApp {
    pub(super) fn attach_storage(&mut self, paths: StoragePaths, ctx: Option<egui::Context>) {
        let downloads_paths = paths.clone();
        match StorageWorker::spawn(paths, self.global_cfg.active_profile_id, ctx) {
            Ok(worker) => {
                let budget_bytes = self
                    .global_cfg
                    .disk_thumb_budget_mb
                    .saturating_mul(1024 * 1024);
                self.private_mode_flag.store(true, Ordering::Relaxed);
                let backing = worker.disk_thumb_backing(
                    budget_bytes,
                    std::sync::Arc::clone(&self.private_mode_flag),
                );
                self.lib.disk_backing = Some(backing.clone());
                self.thumbs.set_disk_backing(Some(backing));
                self.backend.set_storage_hook(
                    Some(worker.cmd_tx()),
                    std::sync::Arc::clone(&self.private_mode_flag),
                );
                worker.send(StorageCmd::ListBackups);
                // Download manager backend: give the engine its storage hook
                // + managed downloads root and adopt the profile's records
                // (interrupted items auto-resume — restart recovery).
                super::downloads::connect_storage(self, &worker, &downloads_paths);
                self.storage = Some(worker);
                self.backend.set_cache_preferences(
                    self.global_cfg.meta_cache_enabled,
                    self.global_cfg.auto_offline_fallback,
                );
            }
            Err(e) => {
                self.record_error(e);
            }
        }
    }

    pub(super) fn sync_route_privacy(&mut self) {
        // Browsing identities: apply the identity-derived browsing scope to
        // the InnerTube session (a no-op while current; a change cancels
        // everything still in flight for the previous scope) and mirror the
        // post-switch epoch into the identity guards.
        self.apply_browsing_scope();
        let private = self.lib.private_mode || self.lib.private_route;
        // The local disk persistence gate: private sessions and *account*
        // browsing never write local-profile disk state (thumbnails, disk
        // caches) — the legacy `account.is_some()` rule, now keyed on the
        // active browsing identity so local browsing with a connected
        // account persists normally into its own profile.
        self.private_mode_flag
            .store(private || self.browsing_as_account(), Ordering::Relaxed);
        self.backend.set_private_mode(private);
        // Download manager backend: persistent download creation is
        // disabled during private sessions (running items keep finishing
        // — their records belong to their own profiles).
        if let Some(manager) = self.downloads.manager.as_ref() {
            manager.set_private_session(private);
        }
    }

    pub(super) fn sync_privacy_and_global(&mut self) {
        self.global_cfg = self.global_cfg.clone().sanitized();
        self.backend.set_cache_preferences(
            self.global_cfg.meta_cache_enabled,
            self.global_cfg.auto_offline_fallback,
        );
        self.sync_route_privacy();
        let budget_bytes = self
            .global_cfg
            .disk_thumb_budget_mb
            .saturating_mul(1024 * 1024);
        if let Some(d) = &self.lib.disk_backing {
            d.set_max_bytes(budget_bytes);
        }
        if let Some(st) = &self.storage {
            st.send(StorageCmd::SaveGlobalConfig(self.global_cfg.clone()));
            st.send(StorageCmd::PruneDiskThumbs {
                max_bytes: budget_bytes,
            });
        }
    }

    pub(super) fn current_profile_settings(&self) -> ProfileSettings {
        let (hwdec_enabled, interpolation) = self
            .lib
            .saved_decode
            .unwrap_or((self.hwdec_on, self.interpolation));
        ProfileSettings {
            volume: self.volume,
            muted: self.lib.muted_pref,
            speed: self.speed,
            quality_mode: self.lib.normal_quality_pref,
            shorts_quality_mode: self.lib.shorts_quality_pref,
            max_auto_height: self.lib.max_auto_height_pref.or(self.abr_max_height),
            preferred_codec: self.lib.preferred_codec_pref.clone(),
            hwdec_enabled,
            audio_lang: self.lib.audio_lang_pref.clone(),
            captions_enabled: self.lib.captions_enabled_pref,
            caption_lang: self.lib.caption_lang_pref.clone(),
            sub_font_scale: self.lib.sub_font_scale,
            sub_bottom_margin: self.lib.sub_bottom_margin,
            sub_bg_alpha: self.lib.sub_bg_alpha,
            sponsor_skip: self.sponsor_skip,
            sb_categories: self.lib.sb_categories.clone(),
            sb_excluded_channels: self.lib.sb_excluded_channels.clone(),
            ryd_enabled: self.lib.ryd_enabled,
            dearrow_enabled: self.lib.dearrow_enabled,
            buffer_profile: self.buffer_profile.into(),
            power_mode: self.power_mode.into(),
            background_playback: self.lib.background_playback,
            tone_mapping: self.tone_mapping.into(),
            interpolation,
            loudnorm: self.loudnorm,
            autoplay_next: self.autoplay_next,
            autoplay_policy: self.lib.autoplay_policy,
            persist_queue: self.lib.persist_queue,
            loop_enabled: self.loop_enabled,
            record_watch_history: self.lib.record_watch_history,
            record_search_history: self.lib.record_search_history,
            auto_resume: self.lib.auto_resume,
            history_retention_days: self.lib.history_retention_days,
            search_history_limit: self.lib.search_history_limit,
            private_mode: self.lib.launch_private.unwrap_or(self.lib.private_mode),
            hide_shorts: self.lib.hide_shorts,
            hide_watched: self.lib.hide_watched,
            hide_upcoming: self.lib.hide_upcoming,
            blocked_channels: self.lib.blocked_channels.clone(),
            blocked_keywords: self.lib.blocked_keywords.clone(),
            downloads_external_dir: self.lib.downloads_external_dir.clone(),
        }
        .sanitized()
    }

    pub(super) fn apply_loaded_profile_settings(&mut self, raw: &ProfileSettings) {
        let s = raw.clone().sanitized();
        self.volume = s.volume;
        self.speed = s.speed;
        self.lib.normal_quality_pref = s.quality_mode;
        self.lib.shorts_quality_pref = s.shorts_quality_mode;
        if self.watch.is_none() {
            self.quality = self.default_quality_for_current_route();
            // FP4.2: keep the displayed selection in sync with the loaded preference.
            self.effective_quality = self.quality;
            self.quality_user_pinned = self.quality != crate::streams::quality::QualityMode::Auto;
        }
        self.lib.saved_decode = self.safe_mode.then_some((s.hwdec_enabled, s.interpolation));
        self.hwdec_on = !self.safe_mode && s.hwdec_enabled;
        self.audio_lang = s.audio_lang.clone();
        self.lib.audio_lang_pref = s.audio_lang.clone();
        self.sponsor_skip = s.sponsor_skip;
        self.lib.sb_categories = s.sb_categories.clone();
        self.lib.sb_excluded_channels = s.sb_excluded_channels.clone();
        self.lib.ryd_enabled = s.ryd_enabled;
        self.lib.dearrow_enabled = s.dearrow_enabled;
        self.buffer_profile = s.buffer_profile.into();
        self.power_mode = s.power_mode.into();
        self.tone_mapping = s.tone_mapping.into();
        self.interpolation = !self.safe_mode && s.interpolation;
        self.loudnorm = s.loudnorm;
        self.autoplay_next = s.autoplay_next;
        self.lib.autoplay_policy = s.autoplay_policy;
        self.lib.persist_queue = s.persist_queue;
        self.loop_enabled = s.loop_enabled || self.lib.repeat_mode == RepeatMode::One;
        if self.loop_enabled && self.lib.repeat_mode != RepeatMode::One {
            self.lib.repeat_mode = RepeatMode::One;
        }

        self.lib.muted_pref = s.muted;
        self.lib.captions_enabled_pref = s.captions_enabled;
        self.lib.caption_lang_pref = s.caption_lang.clone();
        self.lib.sub_font_scale = s.sub_font_scale;
        self.lib.sub_bottom_margin = s.sub_bottom_margin;
        self.lib.sub_bg_alpha = s.sub_bg_alpha;
        self.lib.background_playback = s.background_playback;
        self.lib.max_auto_height_pref = s.max_auto_height;
        self.lib.preferred_codec_pref = s.preferred_codec.clone();
        self.lib.record_watch_history = s.record_watch_history;
        self.lib.record_search_history = s.record_search_history;
        self.lib.auto_resume = s.auto_resume;
        self.lib.history_retention_days = s.history_retention_days;
        self.lib.search_history_limit = s.search_history_limit;
        if let Some(pref) = &mut self.lib.launch_private {
            *pref = s.private_mode;
        }
        self.lib.private_mode = self.lib.launch_private.is_some() || s.private_mode;
        self.lib.hide_shorts = s.hide_shorts;
        self.lib.hide_watched = s.hide_watched;
        self.lib.hide_upcoming = s.hide_upcoming;
        self.lib.blocked_channels = s.blocked_channels.clone();
        self.lib.blocked_keywords = s.blocked_keywords.clone();
        self.lib.downloads_external_dir = s.downloads_external_dir.clone();
        self.lib.sync_filter_cache();
        self.lib.discard_watch_progress |= self.lib.private_mode;
        self.lib.private_route |= self.lib.private_mode;

        if s.max_auto_height.is_some() {
            self.abr_max_height = s.max_auto_height;
        }
        self.sync_route_privacy();

        if let Some(mpv) = &self.mpv {
            mpv.set_volume(self.volume);
            mpv.set_muted(self.lib.muted_pref);
            mpv.set_speed(self.speed);
            mpv.set_loudnorm(self.loudnorm);
            mpv.set_loop_file(self.loop_enabled);
            mpv.set_buffer_profile(self.buffer_profile);
            mpv.set_tone_mapping(self.tone_mapping);
            mpv.set_interpolation(self.interpolation);
            mpv.set_hwdec(if self.hwdec_on { "auto-safe" } else { "no" });
        }
        self.lib.settings_dirty = false;
    }

    pub(super) fn mark_settings_dirty(&mut self) {
        self.lib.settings_dirty = true;
        self.lib.last_settings_edit = Instant::now();
    }

    pub(super) fn flush_dirty_settings(&mut self, force: bool) {
        if !self.lib.settings_dirty || !self.lib.snapshot_ready {
            return;
        }
        if !force && self.lib.last_settings_edit.elapsed() < Duration::from_millis(500) {
            return;
        }
        let settings = self.current_profile_settings();
        self.lib.settings_dirty = self.storage.as_ref().is_some_and(|st| {
            let cmd = StorageCmd::SaveSettings {
                profile_id: self.lib.active_profile_id,
                settings,
            };
            if force {
                !st.send_blocking(cmd)
            } else {
                !st.try_send(cmd)
            }
        });
    }

    pub(super) fn flush_playback_progress(&mut self, force: bool) {
        if self.lib.private_mode
            || self.lib.discard_watch_progress
            || self.browsing_as_account()
            || (self.storage.is_some() && !self.lib.snapshot_ready)
        {
            return;
        }
        let save_history = self.lib.record_watch_history;
        let save_resume = self.lib.auto_resume;
        if !save_history && !save_resume {
            return;
        }
        let Some(w) = &self.watch else {
            return;
        };
        let vid = w.streams.video_id.clone();
        if !is_video_id(&vid) || w.details.title.trim().is_empty() {
            return;
        }
        if matches!(
            self.playback.phase,
            PlaybackPhase::Resolving
                | PlaybackPhase::Loading
                | PlaybackPhase::Seeking
                | PlaybackPhase::SwitchingQuality
                | PlaybackPhase::Recovering
        ) {
            return;
        }
        if self
            .lib
            .pending_resume_seek
            .as_ref()
            .is_some_and(|(id, _, _)| id == &vid)
        {
            return;
        }

        let pos = if self.status.time_pos.is_finite() && self.status.time_pos >= 0.0 {
            self.status.time_pos
        } else {
            return;
        };
        let dur = if self.status.duration.is_finite() && self.status.duration > 0.0 {
            self.status.duration
        } else {
            0.0
        };

        let watched_enough_for_history =
            pos >= 3.0 || (dur > 0.0 && dur < 5.0 && pos >= (dur - 0.5).max(0.5));
        let write_history = save_history && watched_enough_for_history;
        // D4B.3: resume persistence applies to confirmed finite media (an
        // archived broadcast saves/restores its position like an ordinary
        // finite video); active/upcoming/ambiguous broadcasts keep the
        // exclusion. The legacy `streams.is_live` (historical `isLiveContent`,
        // permanently `true` on the archive VOD) must not gate this. Profile,
        // private-session and completed-video rules are unchanged.
        let write_resume = save_resume
            && self.status.seekable
            && is_finite_media(&w.streams)
            && dur > 15.0
            && pos >= 5.0;
        if !write_history && !write_resume {
            return;
        }

        if !force
            && self.lib.last_flushed_video.as_deref() == Some(vid.as_str())
            && ((pos - self.lib.last_flushed_pos).abs() < 2.0
                || self.lib.last_resume_flush.elapsed() < Duration::from_secs(5))
        {
            return;
        }

        let thumb_url = format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg");
        let input = WatchRecordInput {
            video_id: vid.clone(),
            channel_id: w.details.channel_id.clone(),
            title: w.details.title.clone(),
            channel_name: w.details.channel.clone(),
            thumb_url,
            duration_secs: dur,
            position_secs: pos,
            last_watched_at: None,
            retention_days: self.lib.history_retention_days,
        };
        self.lib.last_resume_flush = Instant::now();
        self.lib.last_flushed_pos = pos;
        self.lib.last_flushed_video = Some(vid);

        if let Some(st) = &self.storage {
            let cmd = StorageCmd::RecordWatch {
                profile_id: self.lib.active_profile_id,
                save_history: write_history,
                save_resume: write_resume,
                input,
            };
            if force {
                st.send_blocking(cmd);
            } else {
                st.send(cmd);
            }
        }
    }

    pub(super) fn on_video_switching(&mut self) {
        self.flush_playback_progress(true);
        self.lib.discard_watch_progress = self.lib.private_mode || self.browsing_as_account();
        self.lib.pending_resume_seek = None;
        self.lib.current_flags = VideoLibraryFlags::default();
        self.lib.offline_notice = None;
    }

    pub(super) fn request_watch_metadata_sync(&self, video_id: &str, channel_id: &str) {
        if let Some(st) = &self.storage {
            st.send(StorageCmd::LookupResume {
                epoch: self.lib.profile_epoch,
                profile_id: self.lib.active_profile_id,
                video_id: video_id.to_owned(),
                channel_id: channel_id.to_owned(),
                req_gen: self.watch_gen,
            });
        }
    }

    pub(super) fn maybe_apply_pending_resume(&mut self) {
        let Some((vid, target_pos, completed)) = self.lib.pending_resume_seek.clone() else {
            return;
        };
        let Some(w) = &self.watch else {
            return;
        };
        // D4B.3: a persisted resume position may be applied to confirmed
        // finite media only — an archived broadcast resumes like an ordinary
        // finite video; an active/upcoming/ambiguous broadcast discards the
        // pending seek (live media has no stable absolute position). The
        // completed-video and duration validation in `valid_resume_position`
        // are unchanged.
        if w.streams.video_id != vid || !is_finite_media(&w.streams) {
            self.lib.pending_resume_seek = None;
            return;
        }
        if self.status.duration.is_finite() && self.status.duration > 15.0 {
            self.lib.pending_resume_seek = None;
            if let Some(seek_to) =
                valid_resume_position(target_pos, completed, self.status.duration)
                && self.status.time_pos < 4.0
            {
                self.issue_seek_absolute(seek_to);
                self.lib.storage_notice =
                    Some(format!("Resumed from {}", crate::ui::fmt_time(seek_to)));
            }
        }
    }

    pub(super) fn restart_current_video(&mut self) {
        self.issue_seek_absolute(0.0);
        self.lib.pending_resume_seek = None;
        if let Some(w) = &self.watch
            && let Some(st) = &self.storage
        {
            st.send(StorageCmd::ClearResume {
                profile_id: self.lib.active_profile_id,
                video_id: w.streams.video_id.clone(),
            });
        }
    }

    pub(super) fn record_search_term(&self, query: &str) {
        if !self.lib.snapshot_ready || self.lib.private_mode || !self.lib.record_search_history {
            return;
        }
        if let Some(st) = &self.storage {
            st.send(StorageCmd::RecordSearch {
                epoch: self.lib.profile_epoch,
                profile_id: self.lib.active_profile_id,
                query: query.to_owned(),
                limit: self.lib.search_history_limit,
            });
        }
    }

    pub(super) fn switch_profile(&mut self, target_profile_id: i64) {
        let target_profile_id = target_profile_id.max(1);
        if target_profile_id == self.lib.active_profile_id
            && matches!(
                self.browsing_identity,
                super::identity::BrowsingIdentity::Local(p) if p == target_profile_id
            )
        {
            return;
        }
        self.flush_playback_progress(true);
        self.flush_dirty_settings(true);
        self.flush_dirty_queue(true);

        self.lib.profile_epoch = self.lib.profile_epoch.wrapping_add(1);
        self.lib.snapshot_ready = false;
        self.private_mode_flag.store(true, Ordering::Relaxed);
        self.backend.set_private_mode(true);
        self.thumbs.clear();
        // Browsing identities: selecting a local device profile is also
        // selecting it as the browsing identity — anonymous browsing keyed
        // to this profile. The account stays connected (no sign-out); the
        // browsing scope switches immediately so every request still in
        // flight for the previous identity is cancelled (the epoch bump)
        // and can never apply under the new one.
        self.browsing_identity = super::identity::BrowsingIdentity::Local(target_profile_id);
        self.apply_browsing_scope();
        self.lib.active_profile_id = target_profile_id;
        self.global_cfg.active_profile_id = target_profile_id;

        self.clear_profile_search();
        self.reset_discovery();
        self.clear_profile_view();
        self.persist_browsing_identity_pref();

        if let Some(st) = &self.storage {
            st.send(StorageCmd::SaveGlobalConfig(self.global_cfg.clone()));
            st.send(StorageCmd::LoadSnapshot {
                epoch: self.lib.profile_epoch,
                profile_id: target_profile_id,
            });
            // Download manager backend: adopt the new profile's download
            // records (its interrupted items auto-resume; the previous
            // profile's items keep running, attributed to it).
            st.send(StorageCmd::QueryDownloads {
                epoch: self.lib.profile_epoch,
                profile_id: target_profile_id,
            });
        }
    }

    fn clear_profile_view(&mut self) {
        // Clear previous profile's private UI slices synchronously on switch.
        // Dedicated Shorts feed: profiles never share a feed — the previous
        // profile's session (content, pagination, in-flight fetch) goes now.
        self.reset_shorts_feed();
        self.reset_active_shorts_player();
        // Google account library: profiles never share account library
        // sessions either — the previous profile's playlists / liked
        // sessions (content, pagination, in-flight fetches) go now, and late
        // answers are rejected by their recorded identity keys.
        self.reset_account_playlists();
        self.reset_account_liked();
        self.lib.form = LibraryFormState::default();
        self.lib.history_has_next = false;
        self.lib.history_loading = false;
        self.lib.history_load_failed = false;
        self.lib.history_next_offset = 0;
        self.lib.history_pending_limit = self.lib.form.history_limit;
        self.lib.history_pending_offset = 0;
        self.lib.history_pending_append = false;
        self.lib.collection_has_next = false;
        self.lib.collection_loading = false;
        self.lib.collection_load_failed = false;
        self.lib.collection_next_offset = 0;
        self.lib.collection_pending_offset = 0;
        self.lib.collection_pending_append = false;
        self.lib.collection_reconciling = false;
        self.lib.collection_reconcile_target = 0;
        self.lib.collection_reconcile_buf.clear();
        self.lib.history_request = self.lib.history_request.wrapping_add(1);
        self.lib.subs_request = self.lib.subs_request.wrapping_add(1);
        self.lib.collection_request = self.lib.collection_request.wrapping_add(1);
        self.lib.sub_refreshing = false;
        // Signed-out Home Feed Part B1: the previous profile's guest-Home
        // answers are dropped; the new profile must re-probe.
        self.lib.guest_history_empty = None;
        self.lib.guest_subs_empty = None;
        // Signed-out Home Feed Part B1: the previous profile's in-flight guest
        // build and its applied-state memory are dropped with it (the new
        // profile re-probes on its next Home activation). Part B2: the
        // previous profile's recommendation cache is dropped too — cached
        // recommendations are profile-isolated and never survive a switch.
        self.reset_guest_feed();
        self.invalidate_guest_feed_data();
        self.lib.pending_resume_seek = None;
        self.lib.discard_watch_progress = true;
        self.lib.last_flushed_video = None;
        self.lib.last_flushed_pos = -1.0;
        self.lib.storage_notice = None;
        self.lib.offline_notice = None;
        self.lib.history_items.clear();
        self.lib.watched_ids.clear();
        self.lib.hidden_videos.clear();
        self.lib.last_hidden_video = None;
        self.lib.bypass_filters = false;
        self.lib.unavailable_skipped.clear();
        self.lib.subscriptions.clear();
        self.lib.sub_feed.clear();
        self.lib.collections.clear();
        self.lib.collection_items.clear();
        self.lib.active_collection_id = None;
        self.lib.search_history.clear();
        self.lib.queue.clear();
        self.lib.saved_queue.clear();
        self.lib.saved_queue_idx = None;
        self.lib.queue_idx = None;
        self.lib.repeat_mode = RepeatMode::Off;
        self.lib.queue_dirty = false;
        self.lib.autoplay_queue = true;
        self.lib.current_flags = VideoLibraryFlags::default();
        self.desktop.seen_sub_videos.clear();
        self.backend.api.clear_enrichment_cache();
        self.sponsor_segments.clear();
        self.skipped_segments.clear();
        self.last_sponsor_skip = None;
        self.sb_undo_span = None;
        self.ryd_votes = None;
        self.dearrow_info = None;
        self.dearrow_show_original = false;
    }

    pub(super) fn handle_offline_watch_fallback(
        &mut self,
        video_id: String,
        details: WatchDetails,
        reason: String,
    ) {
        self.loading_watch = false;
        self.playback.mark_error();
        self.status.phase = self.playback.phase;
        let ch_id = details.channel_id.clone();
        self.watch = Some(WatchLoad {
            streams: PlayerStreams {
                video_id: video_id.clone(),
                title: details.title.clone(),
                author: details.channel.clone(),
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
            details,
        });
        self.sync_watch_caches();
        self.lib.offline_notice = Some(format!(
            "Offline — showing cached metadata ({reason}). Cached metadata does not make video playback available offline."
        ));
        self.request_watch_metadata_sync(&video_id, &ch_id);
    }

    fn request_collection_queue(
        &mut self,
        collection_id: i64,
        start_video_id: Option<String>,
        append: bool,
    ) {
        if let Some(st) = &self.storage {
            self.lib.queue_request = self.lib.queue_request.wrapping_add(1);
            self.lib.append_queue = append;
            st.send(StorageCmd::LoadCollectionQueue {
                epoch: self.lib.profile_epoch,
                request: self.lib.queue_request,
                collection_id,
                start_video_id,
            });
        }
    }

    pub(super) fn mark_queue_dirty(&mut self) {
        self.lib.queue_dirty = true;
        self.lib.last_queue_save = Instant::now();
    }

    pub(super) fn flush_dirty_queue(&mut self, force: bool) {
        if !self.lib.queue_dirty || !self.lib.snapshot_ready || self.lib.private_mode {
            return;
        }
        if !force && self.lib.last_queue_save.elapsed() < Duration::from_millis(400) {
            return;
        }
        if !self.lib.persist_queue {
            self.lib.queue_dirty = false;
            return;
        }
        if let Some(st) = &self.storage {
            let cmd = StorageCmd::SaveQueue {
                profile_id: self.lib.active_profile_id,
                queue: self.lib.queue.clone(),
                active_idx: self.lib.queue_idx,
                repeat: self.lib.repeat_mode,
            };
            let sent = if force {
                st.send_blocking(cmd)
            } else {
                st.try_send(cmd)
            };
            if sent {
                self.lib.queue_dirty = false;
            }
        } else {
            self.lib.queue_dirty = false;
        }
    }

    pub(super) fn start_collection_queue(&mut self, items: Vec<QueueEntry>, ctx: &egui::Context) {
        if let Some(first_idx) = items
            .iter()
            .position(|e| !e.unavailable && !self.lib.unavailable_skipped.contains(&e.video_id))
        {
            let first_id = items[first_idx].video_id.clone();
            self.lib.queue = items;
            self.lib.queue_idx = Some(first_idx);
            self.mark_queue_dirty();
            self.navigate(Route::Watch(first_id), ctx);
        }
    }

    pub(super) fn lookup_card_meta(&self, video_id: &str) -> QueueEntry {
        if let Some(w) = &self.watch
            && w.streams.video_id == video_id
        {
            return QueueEntry {
                video_id: video_id.to_owned(),
                title: w.details.title.clone(),
                channel_name: w.details.channel.clone(),
                duration: w.details.duration_text.clone(),
                thumb_url: format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"),
                manual: true,
                unavailable: false,
            };
        }
        for c in self
            .feed_cards
            .iter()
            .chain(self.search_cards.iter())
            .chain(self.discovery.page.videos.iter())
            .chain(self.watch.iter().flat_map(|w| w.details.related.iter()))
        {
            if c.id == video_id {
                return QueueEntry {
                    video_id: video_id.to_owned(),
                    title: c.title.clone(),
                    channel_name: c.channel.clone(),
                    duration: c.duration.clone(),
                    thumb_url: c.thumbnail_url.clone(),
                    manual: true,
                    unavailable: false,
                };
            }
        }
        if let Some(h) = self
            .lib
            .history_items
            .iter()
            .find(|h| h.video_id == video_id)
        {
            return QueueEntry {
                video_id: video_id.to_owned(),
                title: h.title.clone(),
                channel_name: h.channel_name.clone(),
                duration: String::new(),
                thumb_url: h.thumb_url.clone(),
                manual: true,
                unavailable: false,
            };
        }
        QueueEntry {
            video_id: video_id.to_owned(),
            manual: true,
            ..Default::default()
        }
    }

    pub(super) fn enqueue(&mut self, id: String, next: bool) {
        if !is_video_id(&id) || self.lib.queue.len() >= 50_000 {
            return;
        }
        let entry = self.lookup_card_meta(&id);
        self.enqueue_entry(entry, next);
    }

    pub(super) fn enqueue_entry(&mut self, mut entry: QueueEntry, next: bool) {
        if !is_video_id(&entry.video_id) || entry.unavailable || self.lib.queue.len() >= 50_000 {
            return;
        }
        entry.unavailable = false;
        if next {
            let at = self.lib.queue_idx.map_or(0, |index| index + 1);
            self.lib.queue.insert(at.min(self.lib.queue.len()), entry);
        } else {
            self.lib.queue.push(entry);
        }
        self.mark_queue_dirty();
    }

    pub(super) fn play_queued(&mut self, index: usize, ctx: &egui::Context) {
        if let Some(entry) = self.lib.queue.get(index).cloned() {
            if entry.unavailable {
                if let Some(next_id) = self.advance_from_idx(index + 1) {
                    self.play_queue_video(next_id, ctx);
                }
                return;
            }
            self.lib.queue_idx = Some(index);
            self.mark_queue_dirty();
            self.play_queue_video(entry.video_id, ctx);
        }
    }

    fn prev_watch_hist_idx(&self) -> Option<usize> {
        let cur_vid = self.current_route().watch_id();
        (0..self.hist_idx).rev().find(|&i| {
            self.history
                .get(i)
                .and_then(|r| r.watch_id())
                .is_some_and(|id| Some(id) != cur_vid)
        })
    }

    fn next_watch_hist_idx(&self) -> Option<usize> {
        let cur_vid = self.current_route().watch_id();
        ((self.hist_idx + 1)..self.history.len()).find(|&i| {
            self.history
                .get(i)
                .and_then(|r| r.watch_id())
                .is_some_and(|id| Some(id) != cur_vid)
        })
    }

    fn next_related_video_id(&self) -> Option<String> {
        let w = self.watch.as_ref()?;
        let cur_vid = w.streams.video_id.as_str();
        w.details
            .related
            .iter()
            .find(|c| {
                !c.unavailable
                    && is_video_id(&c.id)
                    && c.id != cur_vid
                    && !self.lib.unavailable_skipped.contains(&c.id)
            })
            .map(|c| c.id.clone())
    }

    fn is_queue_entry_playable(&self, entry: &QueueEntry) -> bool {
        !entry.unavailable && !self.lib.unavailable_skipped.contains(&entry.video_id)
    }

    fn prev_playable_queue_idx(&self) -> Option<usize> {
        let cur = self.lib.queue_idx?;
        if let Some(prev) = (0..cur).rev().find(|&i| {
            self.lib
                .queue
                .get(i)
                .is_some_and(|e| self.is_queue_entry_playable(e))
        }) {
            return Some(prev);
        }
        if self.lib.repeat_mode == RepeatMode::All {
            return (cur + 1..self.lib.queue.len()).rev().find(|&i| {
                self.lib
                    .queue
                    .get(i)
                    .is_some_and(|e| self.is_queue_entry_playable(e))
            });
        }
        None
    }

    pub(super) fn can_go_prev_video(&self) -> bool {
        self.prev_playable_queue_idx().is_some()
            || self.prev_watch_hist_idx().is_some()
            || self.status.time_pos > 3.0
    }

    pub(super) fn can_go_next_video(&self) -> bool {
        let qlen = self.lib.queue.len();
        let has_next_q = if qlen == 0 {
            false
        } else if self.lib.repeat_mode == RepeatMode::All {
            self.lib
                .queue
                .iter()
                .enumerate()
                .any(|(i, e)| Some(i) != self.lib.queue_idx && self.is_queue_entry_playable(e))
        } else {
            let start = self.lib.queue_idx.map_or(0, |idx| idx + 1);
            (start..qlen).any(|i| {
                self.lib
                    .queue
                    .get(i)
                    .is_some_and(|e| self.is_queue_entry_playable(e))
            })
        };
        let has_fallback =
            self.next_watch_hist_idx().is_some() || self.next_related_video_id().is_some();
        has_next_q || has_fallback
    }

    pub(super) fn prev_queue_video(&mut self, ctx: &egui::Context) {
        if let Some(prev) = self.prev_playable_queue_idx() {
            self.play_queued(prev, ctx);
            return;
        }
        if let Some(prev_idx) = self.prev_watch_hist_idx() {
            self.hist_idx = prev_idx;
            let route = self.current_route().clone();
            self.activate_route(route, ctx);
        } else if self.watch.is_some() && self.status.time_pos > 3.0 {
            self.restart_current_video();
        }
    }

    pub(super) fn play_next_video(&mut self, ctx: &egui::Context) {
        if let Some(next_id) = self.next_queue_video() {
            self.play_queue_video(next_id, ctx);
        } else if let Some(next_idx) = self.next_watch_hist_idx() {
            self.hist_idx = next_idx;
            let route = self.current_route().clone();
            self.activate_route(route, ctx);
        } else if let Some(rel_id) = self.next_related_video_id() {
            self.navigate(Route::Watch(rel_id), ctx);
        }
    }

    pub(super) fn play_queue_video(&mut self, id: String, ctx: &egui::Context) {
        if self.current_route().watch_id() == Some(id.as_str()) {
            if self.playback.phase == PlaybackPhase::Ended {
                self.load_stream_quality(self.quality, Some(0.0), false, false);
            } else {
                self.restart_current_video();
            }
        } else {
            self.navigate(Route::Watch(id), ctx);
        }
    }

    pub(super) fn move_queued(&mut self, index: usize, up: bool) {
        let target = if up {
            index.saturating_sub(1)
        } else {
            index.saturating_add(1)
        };
        self.reorder_queue(index, target);
    }

    pub(super) fn reorder_queue(&mut self, from: usize, to: usize) {
        if from == to || from >= self.lib.queue.len() || to >= self.lib.queue.len() {
            return;
        }
        let entry = self.lib.queue.remove(from);
        self.lib.queue.insert(to, entry);
        self.lib.queue_idx = self.lib.queue_idx.map(|current| {
            if current == from {
                to
            } else if from < current && current <= to {
                current - 1
            } else if to <= current && current < from {
                current + 1
            } else {
                current
            }
        });
        self.mark_queue_dirty();
    }

    pub(super) fn remove_queued(&mut self, index: usize) {
        if index < self.lib.queue.len() {
            self.lib.queue.remove(index);
            self.lib.queue_idx = self.lib.queue_idx.and_then(|current| {
                if current >= index {
                    current.checked_sub(1)
                } else {
                    Some(current)
                }
            });
            self.mark_queue_dirty();
        }
    }

    pub(super) fn shuffle_queue(&mut self) {
        let first = self.lib.queue_idx.map_or(0, |index| index + 1);
        if first >= self.lib.queue.len() {
            return;
        }
        let upcoming = &mut self.lib.queue[first..];
        // ponytail: local playback shuffle has no cryptographic requirements.
        let mut random = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |elapsed| elapsed.as_nanos() as u64 | 1);
        for i in (1..upcoming.len()).rev() {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            upcoming.swap(i, (random % (i + 1) as u64) as usize);
        }
        self.mark_queue_dirty();
    }

    fn advance_from_idx(&mut self, start: usize) -> Option<String> {
        let len = self.lib.queue.len();
        if len == 0 {
            self.lib.queue_idx = None;
            return None;
        }
        for offset in 0..len {
            let candidate = start + offset;
            let idx = if candidate < len {
                candidate
            } else if self.lib.repeat_mode == RepeatMode::All {
                candidate % len
            } else {
                self.lib.queue_idx = None;
                return None;
            };
            if let Some(id) = self.lib.queue.get(idx).and_then(|entry| {
                (!entry.unavailable && !self.lib.unavailable_skipped.contains(&entry.video_id))
                    .then(|| entry.video_id.clone())
            }) {
                self.lib.queue_idx = Some(idx);
                self.mark_queue_dirty();
                return Some(id);
            }
        }
        self.lib.queue_idx = None;
        None
    }

    pub(super) fn next_queue_video(&mut self) -> Option<String> {
        let start = self.lib.queue_idx.map_or(0, |idx| idx + 1);
        let next = self.advance_from_idx(start);
        if next.is_none() && self.lib.repeat_mode != RepeatMode::All {
            self.lib.queue_idx = None;
        }
        next
    }

    pub(super) fn handle_unavailable_video(&mut self, video_id: &str) {
        self.lib.unavailable_skipped.insert(video_id.to_owned());
        let mut was_current_queue = false;
        for (idx, item) in self.lib.queue.iter_mut().enumerate() {
            if item.video_id == video_id {
                item.unavailable = true;
                if self.lib.queue_idx == Some(idx) {
                    was_current_queue = true;
                }
            }
        }
        if was_current_queue
            && self.lib.autoplay_queue
            && self.lib.autoplay_policy != AutoplayPolicy::Off
            && let Some(next_id) = self.next_queue_video()
        {
            self.status_note = Some(format!(
                "Skipped unavailable video {video_id}; advancing to next playable queued video."
            ));
            self.pending_autoplay = Some(next_id);
        }
    }

    pub(super) fn toggle_builtin_for_video(
        &mut self,
        kind: CollectionKind,
        video_id: &str,
        title: &str,
        channel: &str,
        duration: &str,
        thumb: &str,
    ) {
        let channel_id = self
            .watch
            .as_ref()
            .filter(|w| w.streams.video_id == video_id)
            .map(|w| w.details.channel_id.clone())
            .unwrap_or_default();
        if let Some(st) = &self.storage {
            st.send(StorageCmd::ToggleBuiltinCollection {
                epoch: self.lib.profile_epoch,
                profile_id: self.lib.active_profile_id,
                kind,
                video_id: video_id.to_owned(),
                channel_id,
                title: title.to_owned(),
                channel_name: channel.to_owned(),
                duration: duration.to_owned(),
                thumb_url: thumb.to_owned(),
            });
        }
    }

    pub(super) fn toggle_subscribe_current(&mut self, ctx: &egui::Context) {
        let Some(w) = &self.watch else {
            return;
        };
        let cid = w.details.channel_id.clone();
        if cid.is_empty() {
            return;
        }
        let epoch = self.lib.profile_epoch;
        let profile_id = self.lib.active_profile_id;
        if let Some(st) = &self.storage {
            if self.lib.current_flags.subscribed_channel {
                st.send(StorageCmd::Unsubscribe {
                    epoch,
                    profile_id,
                    channel_id: cid,
                });
                self.lib.current_flags.subscribed_channel = false;
            } else {
                st.send(StorageCmd::Subscribe {
                    epoch,
                    profile_id,
                    sub: LocalSubscription {
                        channel_id: cid.clone(),
                        channel_name: w.details.channel.clone(),
                        avatar_url: w.details.channel_avatar.clone(),
                        handle: String::new(),
                        group_name: self.lib.form.sub_group_input.trim().to_owned(),
                        subscribed_at: crate::storage::schema::now_unix(),
                        last_checked_at: 0,
                        latest_video_id: Some(w.streams.video_id.clone()),
                        latest_title: Some(w.details.title.clone()),
                    },
                });
                self.lib.current_flags.subscribed_channel = true;
                if !self.lib.private_mode {
                    self.backend
                        .fetch_local_subscription_channel(epoch, cid, ctx);
                }
            }
        }
    }

    pub(super) fn drain_storage_events(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        if let Some(st) = &self.storage {
            if st.take_send_failure() {
                events.push(StorageEvent::Error(crate::error::AppError::Storage(
                    "local storage is busy or unavailable; try the operation again".into(),
                )));
            }
            while let Some(ev) = st.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                StorageEvent::Snapshot { epoch, res } => {
                    if epoch != self.lib.profile_epoch {
                        continue;
                    }
                    match res {
                        Ok(snap) => {
                            if self.lib.active_profile_id != snap.profile_id {
                                self.lib.profile_epoch = self.lib.profile_epoch.wrapping_add(1);
                                self.clear_profile_view();
                            }
                            self.lib.active_profile_id = snap.profile_id;
                            self.lib.profiles = snap.profiles;
                            self.lib.collections = snap.collections;
                            self.lib.history_items = snap.history;
                            self.lib.history_loading = false;
                            self.lib.history_load_failed = false;
                            self.lib.history_has_next = false;
                            self.lib.history_next_offset = self.lib.history_items.len();
                            self.lib.watched_ids = snap.watched_ids;
                            self.lib.subscriptions = snap.subscriptions;
                            self.lib.sub_feed = snap.sub_feed;
                            self.lib.search_history = snap.search_history;
                            self.lib.saved_queue = snap.queue;
                            self.lib.saved_queue_idx = snap.queue_idx;
                            if self.lib.queue.is_empty() {
                                self.lib.repeat_mode = snap.queue_repeat;
                                if !self.lib.saved_queue.is_empty() {
                                    self.lib.queue = self.lib.saved_queue.clone();
                                    self.lib.queue_idx = self.lib.saved_queue_idx;
                                }
                                self.loop_enabled = self.lib.repeat_mode == RepeatMode::One;
                            }
                            self.lib.stats = snap.stats;
                            self.lib.snapshot_ready = true;
                            self.apply_loaded_profile_settings(&snap.settings);
                            self.maybe_notify_new_sub_uploads();
                            self.fetch_sponsor_for_current(ctx);
                            self.fetch_enrichments_for_current(ctx);

                            if self.global_cfg.active_profile_id != snap.profile_id {
                                self.global_cfg.active_profile_id = snap.profile_id;
                                self.sync_privacy_and_global();
                            }
                            if let Route::Library(section) = *self.current_route() {
                                self.on_enter_library_section(section);
                                if section == LibrarySection::Subscriptions {
                                    self.trigger_local_subs_auto_refresh(ctx);
                                }
                            } else if matches!(
                                self.current_route(),
                                Route::Feed(_) | Route::Search(_) | Route::Remote(_, _)
                            ) && (self.discovery.deferred_until_snapshot
                                || (self.feed_cards.is_empty()
                                    && self.search_cards.is_empty()
                                    && self.discovery.page.videos.is_empty()))
                            {
                                if let Route::Search(query) = self.current_route().clone() {
                                    self.record_search_term(&query);
                                }
                                self.refresh_discovery(ctx);
                            }
                            if self.lib.captions_enabled_pref
                                && self.caption_track.is_none()
                                && let Some(w) = &self.watch
                                && !w.streams.captions.is_empty()
                            {
                                self.auto_select_caption(ctx);
                            }
                        }
                        Err(e) => {
                            // Never leave startup discovery routes wedged waiting on Snapshot(Ok):
                            // fall back to private non-persisting discovery and surface the storage notice.
                            self.lib.snapshot_ready = true;
                            self.lib.discard_watch_progress = true;
                            self.private_mode_flag.store(true, Ordering::Relaxed);
                            self.backend.set_private_mode(true);
                            self.lib.storage_notice = Some(e.user_message());
                            if self.discovery.deferred_until_snapshot {
                                self.refresh_discovery(ctx);
                            } else {
                                self.record_error(e);
                            }
                        }
                    }
                }
                StorageEvent::HistoryLoaded {
                    epoch,
                    request,
                    query,
                    offset,
                    mut items,
                } => {
                    if epoch == self.lib.profile_epoch
                        && request == self.lib.history_request
                        && self.lib.form.history_query == query
                        && self.lib.history_pending_offset == offset
                    {
                        self.lib.history_loading = false;
                        self.lib.history_load_failed = false;
                        let pending_limit = self.lib.history_pending_limit.max(1);
                        let raw_len = items.len().min(pending_limit);
                        let has_more = items.len() > pending_limit;
                        items.truncate(pending_limit);
                        if self.lib.history_pending_append {
                            let mut seen: HashSet<String> = self
                                .lib
                                .history_items
                                .iter()
                                .map(|e| e.video_id.clone())
                                .collect();
                            for entry in items {
                                if seen.insert(entry.video_id.clone()) {
                                    self.lib.history_items.push(entry);
                                }
                            }
                            self.lib.history_next_offset = offset + raw_len;
                            self.lib.history_has_next = has_more && raw_len > 0;
                        } else {
                            let mut seen = HashSet::new();
                            let mut deduped = Vec::with_capacity(items.len());
                            for entry in items {
                                if seen.insert(entry.video_id.clone()) {
                                    deduped.push(entry);
                                }
                            }
                            self.lib.history_items = deduped;
                            self.lib.history_next_offset = raw_len;
                            self.lib.history_has_next = has_more;
                            self.lib.form.history_offset = 0;
                        }
                    }
                }
                StorageEvent::HistoryChanged(epoch) if epoch == self.lib.profile_epoch => {
                    self.reconcile_history()
                }
                StorageEvent::HistoryChanged(_) => {}
                StorageEvent::ProfilesListed(profiles) => self.lib.profiles = profiles,
                StorageEvent::ResumeLoaded {
                    epoch,
                    req_gen,
                    video_id,
                    resume,
                    flags,
                } => {
                    if epoch == self.lib.profile_epoch
                        && req_gen == self.watch_gen
                        && self.current_route().watch_id() == Some(video_id.as_str())
                    {
                        self.lib.current_flags = flags;
                        if self.lib.auto_resume
                            && self.current_route().start_time().is_none()
                            && !self.lib.private_mode
                            && let Some(r) = resume
                        {
                            self.lib.pending_resume_seek =
                                Some((video_id, r.position_secs, r.completed));
                            self.maybe_apply_pending_resume();
                        }
                    }
                }
                StorageEvent::SubscriptionsLoaded {
                    epoch,
                    request,
                    query,
                    sort,
                    subs,
                    feed,
                } => {
                    if epoch == self.lib.profile_epoch
                        && request == self.lib.subs_request
                        && self.lib.form.sub_filter == query
                        && self.lib.form.sub_sort == sort
                    {
                        self.lib.subscriptions = subs;
                        self.lib.sub_feed = feed;
                        self.maybe_notify_new_sub_uploads();
                    }
                }
                StorageEvent::SubscriptionsChanged(epoch) if epoch == self.lib.profile_epoch => {
                    // Signed-out Home Feed Part B2: a real subscription change
                    // invalidates the cached guest recommendations and the
                    // pagination session (they were built from the old local
                    // signals; the next Home activation/refresh rebuilds).
                    self.invalidate_guest_feed_data();
                    self.refresh_subscriptions()
                }
                StorageEvent::SubscriptionsChanged(_) => {}
                // Signed-out Home Feed Part A: live guest-Home answers. The
                // epoch guard drops answers from a profile the app has already
                // left; a silent failure keeps the previous (unknown) state.
                StorageEvent::GuestHomeProbed {
                    epoch,
                    history_empty,
                    subscriptions_empty,
                } => {
                    if epoch == self.lib.profile_epoch {
                        self.lib.guest_history_empty = Some(history_empty);
                        self.lib.guest_subs_empty = Some(subscriptions_empty);
                        // Signed-out Home Feed Part B1: fresh guest-signal
                        // answers just arrived — evaluate the personalized
                        // build (self-guarded; it only starts when the local
                        // signals own the Home content and the rendered
                        // content does not already match them).
                        self.maybe_start_guest_feed(ctx);
                    }
                }
                // Signed-out Home Feed Part B1: the bounded recent seeds (+
                // watched filter set) for the guest related flow. The guards
                // reject answers from a profile the app left, a private
                // session, or a Home the user already navigated away from.
                StorageEvent::GuestHistorySeedsLoaded { epoch, result } => {
                    if epoch == self.lib.profile_epoch
                        && matches!(
                            self.current_route(),
                            Route::Feed(crate::backend::BrowseTab::Home)
                        )
                        && !self.browsing_as_account()
                        && !self.lib.private_mode
                        && !self.lib.private_route
                    {
                        self.on_guest_history_seeds(result, ctx);
                        self.settle_guest_feed_if_ready();
                    }
                }
                StorageEvent::GuestSubFeedLoaded { epoch, result } => {
                    if epoch == self.lib.profile_epoch
                        && matches!(
                            self.current_route(),
                            Route::Feed(crate::backend::BrowseTab::Home)
                        )
                        && !self.browsing_as_account()
                        && !self.lib.private_mode
                        && !self.lib.private_route
                    {
                        match result {
                            Ok(feed) => self.on_guest_sub_feed(feed, ctx),
                            Err(_) => self.on_guest_sub_feed_failed(),
                        }
                        self.settle_guest_feed_if_ready();
                    }
                }
                // Signed-out Home Feed Part B2 corrective (T7): the persisted
                // guest recommendations for this profile and content region.
                // The guards reject answers from a profile the app left, a
                // private session, another route or a signed-in Home; the
                // handler itself decides between holding (fresh build in
                // flight), dropping (fresh content settled) and restoring
                // (a failed offline build).
                StorageEvent::GuestFeedCacheLoaded { epoch, entries } => {
                    if epoch == self.lib.profile_epoch
                        && matches!(
                            self.current_route(),
                            Route::Feed(crate::backend::BrowseTab::Home)
                        )
                        && !self.browsing_as_account()
                        && !self.lib.private_mode
                        && !self.lib.private_route
                    {
                        self.on_guest_feed_disk_cache(entries);
                    }
                }
                StorageEvent::CollectionItemsLoaded {
                    epoch,
                    request,
                    collection_id,
                    query,
                    offset,
                    mut items,
                } => {
                    let infinite = self.is_infinite_collection_section();
                    let expected_offset = if infinite {
                        self.lib.collection_pending_offset
                    } else {
                        self.lib.form.collection_offset
                    };
                    if epoch == self.lib.profile_epoch
                        && request == self.lib.collection_request
                        && self.lib.active_collection_id == Some(collection_id)
                        && self.lib.form.collection_search == query
                        && expected_offset == offset
                    {
                        if infinite {
                            let has_more = items.len() > COLLECTION_PAGE_SIZE;
                            items.truncate(COLLECTION_PAGE_SIZE);
                            let raw_len = items.len();
                            if self.lib.collection_reconciling {
                                let mut seen: HashSet<String> = self
                                    .lib
                                    .collection_reconcile_buf
                                    .iter()
                                    .map(|i| i.video_id.clone())
                                    .collect();
                                for item in items {
                                    if seen.insert(item.video_id.clone()) {
                                        self.lib.collection_reconcile_buf.push(item);
                                    }
                                }
                                let next_offset = offset + raw_len;
                                if has_more
                                    && raw_len > 0
                                    && next_offset < self.lib.collection_reconcile_target
                                {
                                    self.send_collection_query(
                                        collection_id,
                                        query,
                                        next_offset,
                                        false,
                                        true,
                                    );
                                } else {
                                    self.lib.collection_items =
                                        std::mem::take(&mut self.lib.collection_reconcile_buf);
                                    self.lib.collection_next_offset = next_offset;
                                    self.lib.collection_has_next = has_more && raw_len > 0;
                                    self.lib.collection_reconciling = false;
                                    self.lib.collection_reconcile_target = 0;
                                    self.lib.collection_loading = false;
                                    self.lib.collection_load_failed = false;
                                    self.lib.collection_pending_append = false;
                                    self.lib.form.collection_offset = 0;
                                }
                            } else if self.lib.collection_pending_append {
                                let mut seen: HashSet<String> = self
                                    .lib
                                    .collection_items
                                    .iter()
                                    .map(|i| i.video_id.clone())
                                    .collect();
                                for item in items {
                                    if seen.insert(item.video_id.clone()) {
                                        self.lib.collection_items.push(item);
                                    }
                                }
                                self.lib.collection_next_offset = offset + raw_len;
                                self.lib.collection_has_next = has_more && raw_len > 0;
                                self.lib.collection_loading = false;
                                self.lib.collection_load_failed = false;
                                self.lib.collection_pending_append = false;
                            } else {
                                let mut seen = HashSet::with_capacity(items.len());
                                items.retain(|item| seen.insert(item.video_id.clone()));
                                self.lib.collection_items = items;
                                self.lib.collection_next_offset = raw_len;
                                self.lib.collection_has_next = has_more && raw_len > 0;
                                self.lib.form.collection_offset = 0;
                                self.lib.collection_loading = false;
                                self.lib.collection_load_failed = false;
                            }
                        } else if items.is_empty() && offset > 0 {
                            self.lib.form.collection_offset =
                                offset.saturating_sub(COLLECTION_PAGE_SIZE);
                            self.refresh_collection_items();
                        } else {
                            self.lib.collection_has_next = items.len() > COLLECTION_PAGE_SIZE;
                            items.truncate(COLLECTION_PAGE_SIZE);
                            self.lib.collection_items = items;
                            self.lib.collection_loading = false;
                            self.lib.collection_load_failed = false;
                            self.lib.collection_pending_append = false;
                            self.lib.collection_reconciling = false;
                        }
                    }
                }
                StorageEvent::CollectionsChanged { epoch, collections } => {
                    if epoch == self.lib.profile_epoch {
                        self.lib.collections = collections;
                        if let Route::Library(section) = *self.current_route()
                            && let Some(target_kind) = section.collection_kind()
                        {
                            let still_matches = self.is_infinite_collection_section()
                                && self.lib.active_collection_id.is_some_and(|cid| {
                                    self.lib
                                        .collections
                                        .iter()
                                        .any(|c| c.id == cid && c.kind == target_kind)
                                });
                            if still_matches {
                                self.reconcile_collection_items();
                            } else {
                                self.on_enter_library_section(section);
                            }
                        }
                    }
                }
                StorageEvent::CollectionQueueLoaded {
                    epoch,
                    request,
                    result,
                } => {
                    if epoch == self.lib.profile_epoch && request == self.lib.queue_request {
                        match result {
                            Ok(items) if self.lib.append_queue => {
                                if self.lib.queue.len() + items.len() > 50_000 {
                                    self.record_error(crate::error::AppError::Storage(
                                        "playlist queue exceeds 50,000 videos".into(),
                                    ));
                                } else {
                                    self.lib.storage_notice =
                                        Some(format!(tr!(library_queued_videos), items.len()));
                                    self.lib.queue.extend(items);
                                    self.mark_queue_dirty();
                                }
                            }
                            Ok(items) => self.start_collection_queue(items, ctx),
                            Err(e) => self.record_error(e),
                        }
                    }
                }
                StorageEvent::SearchHistoryLoaded { epoch, items } => {
                    if epoch == self.lib.profile_epoch {
                        self.lib.search_history = items;
                    }
                }
                StorageEvent::VideoFlagsUpdated {
                    epoch,
                    video_id,
                    flags,
                } => {
                    if epoch == self.lib.profile_epoch
                        && self
                            .watch
                            .as_ref()
                            .is_some_and(|w| w.streams.video_id == video_id)
                    {
                        self.lib.current_flags = flags;
                    }
                }
                StorageEvent::StatsUpdated { epoch, stats } => {
                    if epoch == 0 || epoch == self.lib.profile_epoch {
                        self.lib.stats = stats;
                    }
                }
                StorageEvent::WatchedIdsUpdated { epoch, watched_ids } => {
                    if epoch == self.lib.profile_epoch {
                        self.lib.watched_ids = watched_ids;
                    }
                }
                StorageEvent::BackupsListed(list) => {
                    self.lib.backups = list;
                }
                StorageEvent::Notice(epoch, msg) => {
                    if epoch == self.lib.profile_epoch {
                        self.lib.storage_notice = Some(msg);
                    }
                }
                StorageEvent::DownloadsLoaded {
                    epoch,
                    profile_id,
                    records,
                } => {
                    // Download manager backend: adopt the profile's persisted
                    // records (interrupted items auto-resume — restart
                    // recovery).
                    if epoch == self.lib.profile_epoch {
                        match records {
                            Ok(records) => {
                                self.adopt_download_records(profile_id, records);
                            }
                            Err(e) => {
                                self.record_error(e);
                            }
                        }
                    }
                }
                StorageEvent::DownloadsIdFloor { floor } => {
                    // D3: seed the download id allocator above every
                    // persisted id (across ALL profiles). Applied regardless
                    // of the epoch it was requested in — the floor is global
                    // truth, and a lower value is a harmless no-op.
                    if let Ok(floor) = floor
                        && let Some(manager) = self.downloads.manager.as_ref()
                    {
                        manager.note_id_floor(floor);
                    }
                }
                StorageEvent::Error(e) => {
                    if self.lib.history_loading {
                        self.lib.history_loading = false;
                        self.lib.history_load_failed = true;
                    }
                    if self.lib.collection_loading {
                        self.lib.collection_loading = false;
                        self.lib.collection_reconciling = false;
                        self.lib.collection_reconcile_buf.clear();
                        self.lib.collection_reconcile_target = 0;
                        self.lib.collection_load_failed = true;
                    }
                    self.record_error(e);
                }
            }
        }
    }

    pub(super) fn trigger_local_subs_auto_refresh(&mut self, ctx: &egui::Context) {
        if self.lib.private_mode
            || !self.lib.snapshot_ready
            || self.lib.subscriptions.is_empty()
            || self.lib.sub_refreshing
        {
            return;
        }
        let mut channels: Vec<_> = self.lib.subscriptions.iter().collect();
        channels.sort_unstable_by_key(|s| (s.last_checked_at, &s.channel_id));
        let ids = channels
            .into_iter()
            .take(50)
            .map(|s| s.channel_id.clone())
            .collect();
        self.lib.sub_refreshing = true;
        self.backend
            .refresh_local_subscriptions(self.lib.profile_epoch, ids, ctx);
    }

    pub(super) fn save_sub_channel_feed(
        &mut self,
        channel_id: &str,
        avatar_url: Option<&str>,
        cards: &[crate::api::VideoCard],
    ) {
        if self.lib.private_mode {
            return;
        }
        let now = crate::storage::schema::now_unix().max(1);
        let clean_av = avatar_url.map(str::trim).filter(|u| !u.is_empty());
        let mut known_name = String::new();
        if let Some(sub) = self
            .lib
            .subscriptions
            .iter_mut()
            .find(|s| s.channel_id == channel_id)
        {
            sub.last_checked_at = now;
            if let Some(av) = clean_av {
                sub.avatar_url = av.to_owned();
            }
            known_name = sub.channel_name.clone();
        }
        let items: Vec<SubFeedItem> = cards
            .iter()
            .take(15)
            .map(|c| {
                // On a channel Videos tab, lockupViewModel omits ownerText so row_text(0)
                // (views · age) lands in `c.channel` with `c.meta` empty.
                let (channel_name, meta) = if !known_name.is_empty() {
                    let meta =
                        if c.meta.is_empty() && !c.channel.is_empty() && c.channel != known_name {
                            c.channel.clone()
                        } else {
                            c.meta.clone()
                        };
                    (known_name.clone(), meta)
                } else {
                    (c.channel.clone(), c.meta.clone())
                };
                SubFeedItem {
                    video_id: c.id.clone(),
                    channel_id: channel_id.to_owned(),
                    title: c.title.clone(),
                    channel_name,
                    meta,
                    duration: c.duration.clone(),
                    thumb_url: c.thumbnail_url.clone(),
                    discovered_at: now,
                }
            })
            .collect();
        if let Some(st) = &self.storage {
            st.send(StorageCmd::SaveSubscriptionFeed {
                epoch: self.lib.profile_epoch,
                profile_id: self.lib.active_profile_id,
                channel_id: channel_id.to_owned(),
                avatar_url: clean_av.map(str::to_owned),
                items,
                quiet: self.lib.sub_refreshing,
            });
        }
    }

    pub(super) fn mark_sub_channel_checked(&mut self, channel_id: &str) {
        if self.lib.private_mode {
            return;
        }
        let now = crate::storage::schema::now_unix().max(1);
        if let Some(sub) = self
            .lib
            .subscriptions
            .iter_mut()
            .find(|s| s.channel_id == channel_id)
        {
            sub.last_checked_at = now;
        }
        if let Some(st) = &self.storage {
            st.send(StorageCmd::MarkSubscriptionChecked {
                epoch: self.lib.profile_epoch,
                profile_id: self.lib.active_profile_id,
                channel_id: channel_id.to_owned(),
                quiet: self.lib.sub_refreshing,
            });
        }
    }

    fn send_history_query(&mut self, query: String, limit: usize, offset: usize, append: bool) {
        self.lib.history_request = self.lib.history_request.wrapping_add(1);
        self.lib.history_pending_limit = limit;
        self.lib.history_pending_offset = offset;
        self.lib.history_pending_append = append;
        self.lib.history_load_failed = false;
        if let Some(st) = &self.storage {
            self.lib.history_loading = true;
            st.send(StorageCmd::QueryHistory {
                epoch: self.lib.profile_epoch,
                request: self.lib.history_request,
                profile_id: self.lib.active_profile_id,
                query,
                limit,
                offset,
            });
        }
    }

    fn refresh_history(&mut self) {
        let query = self.lib.form.history_query.clone();
        let limit = self.lib.form.history_limit;
        self.lib.form.history_offset = 0;
        self.send_history_query(query, limit, 0, false);
    }

    fn reconcile_history(&mut self) {
        // ponytail: single-query prefix reconcile caps at 499 rows (repo limit 500); upgrade to chained batch reconcile if users delete past row 499.
        let query = self.lib.form.history_query.clone();
        let limit = self
            .lib
            .history_items
            .len()
            .clamp(self.lib.form.history_limit, 499);
        self.lib.form.history_offset = 0;
        self.send_history_query(query, limit, 0, false);
    }

    pub(super) fn refresh_subscriptions(&mut self) {
        if let Some(st) = &self.storage {
            self.lib.subs_request = self.lib.subs_request.wrapping_add(1);
            st.send(StorageCmd::QuerySubscriptions {
                epoch: self.lib.profile_epoch,
                request: self.lib.subs_request,
                profile_id: self.lib.active_profile_id,
                query: self.lib.form.sub_filter.clone(),
                sort: self.lib.form.sub_sort,
            });
        }
    }

    fn is_infinite_collection_section(&self) -> bool {
        matches!(
            self.current_route(),
            Route::Library(LibrarySection::WatchLater | LibrarySection::Favorites)
        )
    }

    fn send_collection_query(
        &mut self,
        collection_id: i64,
        query: String,
        offset: usize,
        append: bool,
        reconcile: bool,
    ) {
        if let Some(st) = &self.storage {
            self.lib.collection_request = self.lib.collection_request.wrapping_add(1);
            self.lib.collection_loading = true;
            self.lib.collection_load_failed = false;
            self.lib.collection_pending_offset = offset;
            self.lib.collection_pending_append = append;
            self.lib.collection_reconciling = reconcile;
            st.send(StorageCmd::QueryCollectionItems {
                epoch: self.lib.profile_epoch,
                request: self.lib.collection_request,
                collection_id,
                query,
                offset,
            });
        }
    }

    fn reconcile_collection_items(&mut self) {
        if let Some(collection_id) = self.lib.active_collection_id {
            // ponytail: cap reconciliation refetch at 1000 loaded rows; upgrade when virtual paging spans larger collections.
            self.lib.collection_reconcile_target = self
                .lib
                .collection_items
                .len()
                .clamp(COLLECTION_PAGE_SIZE, 1000);
            self.lib.collection_reconcile_buf.clear();
            let query = self.lib.form.collection_search.clone();
            self.send_collection_query(collection_id, query, 0, false, true);
        }
    }

    fn refresh_collection_items(&mut self) {
        if let Some(collection_id) = self.lib.active_collection_id {
            let query = self.lib.form.collection_search.clone();
            let offset = self.lib.form.collection_offset;
            self.send_collection_query(collection_id, query, offset, false, false);
        }
    }

    fn select_collection(&mut self, collection_id: Option<i64>) {
        let changed = self.lib.active_collection_id != collection_id;
        if changed {
            self.lib.active_collection_id = collection_id;
            self.lib.collection_items.clear();
            self.lib.collection_has_next = false;
            self.lib.collection_loading = false;
            self.lib.collection_load_failed = false;
            self.lib.collection_next_offset = 0;
            self.lib.collection_pending_offset = 0;
            self.lib.collection_pending_append = false;
            self.lib.collection_reconciling = false;
            self.lib.collection_reconcile_target = 0;
            self.lib.collection_reconcile_buf.clear();
            self.lib.form.collection_search.clear();
            self.lib.form.collection_offset = 0;
        }
        if self.is_infinite_collection_section() {
            if !changed && !self.lib.collection_items.is_empty() {
                self.reconcile_collection_items();
            } else if let Some(cid) = collection_id {
                let query = self.lib.form.collection_search.clone();
                self.send_collection_query(cid, query, 0, false, false);
            }
        } else {
            self.refresh_collection_items();
        }
    }

    pub(super) fn on_enter_library_section(&mut self, sec: LibrarySection) {
        match sec {
            LibrarySection::History => self.refresh_history(),
            LibrarySection::Subscriptions => self.refresh_subscriptions(),
            LibrarySection::Playlists | LibrarySection::WatchLater | LibrarySection::Favorites => {
                let target_kind = sec.collection_kind().expect("collection section");
                let mut candidates = self
                    .lib
                    .collections
                    .iter()
                    .filter(|c| c.kind == target_kind);
                let first = candidates.next();
                let target = first
                    .into_iter()
                    .chain(candidates)
                    .find(|c| Some(c.id) == self.lib.active_collection_id)
                    .or(first)
                    .map(|c| c.id);
                self.select_collection(target);
            }
            LibrarySection::Storage => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::ListBackups);
                    st.send(StorageCmd::RefreshStorageStats {
                        epoch: self.lib.profile_epoch,
                        profile_id: self.lib.active_profile_id,
                    });
                }
            }
            LibrarySection::Downloads | LibrarySection::Desktop => {}
        }
    }

    pub(super) fn handle_library_action(&mut self, act: UiAction, ctx: &egui::Context) {
        let ep = self.lib.profile_epoch;
        let pid = self.lib.active_profile_id;
        match act {
            UiAction::OpenLibrary(sec) => self.navigate(Route::Library(sec), ctx),
            UiAction::TogglePrivateSession => {
                self.lib.launch_private = None;
                self.lib.private_mode = !self.lib.private_mode;
                self.lib.discard_watch_progress |= self.lib.private_mode;
                self.lib.pending_resume_seek = None;
                self.thumbs.clear();
                self.backend.api.clear_enrichment_cache();
                self.clear_suggestions();
                let mut exited_search = false;
                if self.lib.private_mode {
                    self.lib.private_route = true;
                    crate::ui::clear_download_dialogs(ctx);
                    self.backend.cancel_sponsor_segments();
                    // Signed-out Home Feed Part B2: private sessions must not
                    // keep personalized guest recommendations visible — remove
                    // them immediately (in-flight builds, the pagination
                    // session, the recommendation cache, Home snapshots and
                    // the rendered guest content all go now; a fresh public
                    // Home loads without any manual refresh).
                    self.guest_feed_private_session_started(ctx);
                    // FP4.6D: the authenticated account rating leaves with the
                    // visible account controls — a private session never shows
                    // or keeps it (the watch state rebuilds over the isolated
                    // anonymous request path on the next navigation).
                    self.account_rating.clear();
                    // Dedicated Shorts feed: private sessions remove the feed
                    // immediately (content, in-flight fetch, pagination
                    // session); a private re-entry rebuilds it over the
                    // isolated anonymous request path.
                    self.reset_shorts_feed();
                    self.reset_active_shorts_player();
                    // Google account library: private sessions never fetch
                    // or keep account content — the playlists and liked
                    // sessions (content, in-flight fetches, pagination state)
                    // go now, and the routes render their honest unavailable
                    // state without any credentialed request.
                    self.reset_account_playlists();
                    self.reset_account_liked();
                } else {
                    exited_search = matches!(self.current_route(), Route::Search(_));
                    self.clear_profile_search();
                    // Keep private_route latched only if still on a watch route opened while private.
                    self.lib.private_route =
                        self.lib.private_route && self.current_route().watch_id().is_some();
                    // Signed-out Home Feed Part B2: leaving private mode
                    // reevaluates the guest recommendations without a manual
                    // refresh.
                    self.guest_feed_private_session_ended(ctx);
                    // Dedicated Shorts feed: leaving private mode drops the
                    // anonymous private feed; the next activation rebuilds
                    // over the normal (signed-in or guest) client context.
                    self.reset_shorts_feed();
                    self.reset_active_shorts_player();
                    // Google account library: leaving private mode drops the
                    // private (unavailable) sessions; the next activation
                    // rebuilds over the signed-in client context.
                    self.reset_account_playlists();
                    self.reset_account_liked();
                }
                // Google account library: an active account route rebuilds
                // over the now-current privacy shape immediately — signed-in
                // and non-private it refetches; inside a private session the
                // rebuild settles its honest unavailable state.
                if matches!(self.current_route(), Route::AccountPlaylists) {
                    self.start_account_playlists(ctx);
                }
                if matches!(self.current_route(), Route::AccountLikedVideos) {
                    self.start_account_liked(ctx);
                }
                // The browsing scope flips *after* the resets above (they
                // only drop state) and *before* any refetch: entering a
                // private session must never issue one more credentialed
                // request, and leaving one rebuilds over the restored
                // identity's scope (see `apply_browsing_scope`).
                self.sync_privacy_and_global();
                // Dedicated Shorts feed: an active feed route rebuilds after
                // the browsing scope and epoch flip so its seed response is
                // not dropped as stale or sent over the previous scope.
                if matches!(self.current_route(), Route::ShortsFeed) {
                    self.start_shorts_feed(ctx);
                }
                // Browsing identities: private sessions override the active
                // identity temporarily — entering one from the *account*
                // identity also removes its previously rendered personalized
                // feed (content, snapshots and continuation state) so the
                // anonymous public route refetches without a manual refresh,
                // and leaving private mode restores the selected identity's
                // feed the same way. (The guest/local feed's equivalent is
                // handled by the B2 calls above.)
                let on_discovery_route = matches!(
                    self.current_route(),
                    Route::Feed(_) | Route::Search(_) | Route::Remote(_, _)
                );
                if self.browsing_as_account() && on_discovery_route {
                    // Entry: the account's personalized content (and its route
                    // snapshots / continuation state) goes now, and the route
                    // refetches anonymously through the Private scope. Exit:
                    // the private session's content goes and the route
                    // refetches over the restored account identity's scope —
                    // both without a manual refresh.
                    self.discovery.snapshots.clear();
                    self.discovery.page = Default::default();
                    self.feed_cards.clear();
                    self.search_cards.clear();
                    self.discovery.search_flat.clear();
                    self.discovery.loaded = false;
                    self.discovery.failed_continuation = None;
                    self.refresh_discovery(ctx);
                }
                if exited_search {
                    let route = self.current_route().clone();
                    self.activate_route(route, ctx);
                }
                self.lib.storage_notice = Some(if self.lib.private_mode {
                    tr!(library_private_session_enabled_history_resume_search_disk_cache).into()
                } else {
                    tr!(library_private_session_disabled).into()
                });
            }
            UiAction::SwitchProfile(target) => {
                // Browsing identities: selecting a local device profile is
                // selecting it as the browsing identity (anonymous, keyed to
                // that profile; the connected account stays connected).
                self.select_browsing_identity(
                    super::identity::BrowsingIdentity::Local(target),
                    ctx,
                );
            }
            UiAction::ToggleSubscribeCurrent => self.toggle_subscribe_current(ctx),
            UiAction::ToggleWatchLaterCurrent => {
                if let Some(w) = self.watch.clone() {
                    let thumb = format!(
                        "https://i.ytimg.com/vi/{}/hqdefault.jpg",
                        w.streams.video_id
                    );
                    self.toggle_builtin_for_video(
                        CollectionKind::WatchLater,
                        &w.streams.video_id,
                        &w.details.title,
                        &w.details.channel,
                        "",
                        &thumb,
                    );
                }
            }
            UiAction::ToggleFavoriteCurrent => {
                if let Some(w) = self.watch.clone() {
                    let thumb = format!(
                        "https://i.ytimg.com/vi/{}/hqdefault.jpg",
                        w.streams.video_id
                    );
                    self.toggle_builtin_for_video(
                        CollectionKind::Favorites,
                        &w.streams.video_id,
                        &w.details.title,
                        &w.details.channel,
                        "",
                        &thumb,
                    );
                }
            }
            UiAction::AddCurrentToPlaylist(cid) => {
                if let Some(w) = &self.watch
                    && let Some(st) = &self.storage
                {
                    let thumb = format!(
                        "https://i.ytimg.com/vi/{}/hqdefault.jpg",
                        w.streams.video_id
                    );
                    st.send(StorageCmd::AddToCollection {
                        epoch: ep,
                        collection_id: cid,
                        video_id: w.streams.video_id.clone(),
                        title: w.details.title.clone(),
                        channel_name: w.details.channel.clone(),
                        duration: String::new(),
                        thumb_url: thumb,
                    });
                }
            }
            UiAction::RestartVideo => self.restart_current_video(),
            UiAction::QueryHistory { query, offset } => {
                if offset == 0 || query != self.lib.form.history_query {
                    self.lib.form.history_query = query.clone();
                    self.lib.form.history_offset = 0;
                    self.lib.history_items.clear();
                    self.lib.history_has_next = false;
                    self.lib.history_next_offset = 0;
                    let limit = self.lib.form.history_limit;
                    self.send_history_query(query, limit, 0, false);
                } else if !self.lib.history_loading
                    && self.lib.history_has_next
                    && !self.lib.history_load_failed
                {
                    self.lib.form.history_offset = offset;
                    let limit = self.lib.form.history_limit;
                    self.send_history_query(query, limit, offset, true);
                }
            }
            UiAction::DeleteHistoryEntry(video_id) => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::DeleteHistoryEntry {
                        epoch: ep,
                        profile_id: pid,
                        video_id,
                    });
                }
            }
            UiAction::DeleteHistoryRangeDays(days) => {
                let now = crate::storage::schema::now_unix();
                let from_unix = now.saturating_sub(i64::from(days.max(1)) * 86_400);
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::DeleteHistoryRange {
                        epoch: ep,
                        profile_id: pid,
                        from_unix,
                        to_unix: now,
                    });
                }
            }
            UiAction::ClearAllHistory => {
                self.lib.form.history_offset = 0;
                self.lib.history_items.clear();
                self.lib.history_has_next = false;
                self.lib.history_next_offset = 0;
                self.lib.history_load_failed = false;
                // Signed-out Home Feed Part B2: clearing the watch history
                // invalidates the cached guest recommendations (they were
                // seeded from the now-cleared history).
                self.invalidate_guest_feed_data();
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::ClearHistory {
                        epoch: ep,
                        profile_id: pid,
                    });
                }
            }
            UiAction::DeleteSearchEntry(query) => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::DeleteSearch {
                        epoch: ep,
                        profile_id: pid,
                        query,
                    });
                }
            }
            UiAction::ClearSearchHistory => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::ClearSearchHistory {
                        epoch: ep,
                        profile_id: pid,
                    });
                }
            }
            UiAction::AddManualSubscription {
                channel_id,
                channel_name,
                group_name,
            } => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::Subscribe {
                        epoch: ep,
                        profile_id: pid,
                        sub: LocalSubscription {
                            channel_id: channel_id.clone(),
                            channel_name,
                            avatar_url: String::new(),
                            handle: String::new(),
                            group_name,
                            subscribed_at: crate::storage::schema::now_unix(),
                            last_checked_at: 0,
                            latest_video_id: None,
                            latest_title: None,
                        },
                    });
                    if !self.lib.private_mode {
                        self.backend
                            .fetch_local_subscription_channel(ep, channel_id, ctx);
                    }
                }
            }
            UiAction::UnsubscribeChannel(channel_id) => {
                if self.lib.form.sub_channel_filter.as_deref() == Some(channel_id.as_str()) {
                    self.lib.form.sub_channel_filter = None;
                }
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::Unsubscribe {
                        epoch: ep,
                        profile_id: pid,
                        channel_id,
                    });
                }
            }
            UiAction::QuerySubscriptions { query, sort } => {
                self.lib.form.sub_filter = query;
                self.lib.form.sub_sort = sort;
                self.refresh_subscriptions();
            }
            UiAction::RefreshSubscriptions => self.trigger_local_subs_auto_refresh(ctx),
            UiAction::SelectCollection(cid) => self.select_collection(Some(cid)),
            UiAction::CreatePlaylist(name) => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::CreatePlaylist {
                        epoch: ep,
                        profile_id: pid,
                        name,
                    });
                }
            }
            UiAction::RenamePlaylist { id, name } => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::RenamePlaylist {
                        epoch: ep,
                        profile_id: pid,
                        collection_id: id,
                        name,
                    });
                }
            }
            UiAction::DeletePlaylist(id) => {
                if self.lib.active_collection_id == Some(id) {
                    self.lib.active_collection_id = None;
                }
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::DeletePlaylist {
                        epoch: ep,
                        profile_id: pid,
                        collection_id: id,
                    });
                }
            }
            UiAction::PlayCollection {
                collection_id,
                start_video_id,
            } => {
                self.request_collection_queue(collection_id, start_video_id, false);
            }
            UiAction::QueueCollection(collection_id) => {
                self.request_collection_queue(collection_id, None, true)
            }
            UiAction::RemoveCollectionItem {
                collection_id,
                video_id,
            } => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::RemoveFromCollection {
                        epoch: ep,
                        collection_id,
                        video_id,
                    });
                }
            }
            UiAction::MoveCollectionItem {
                collection_id,
                video_id,
                destination,
            } => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::MoveCollectionItem {
                        epoch: ep,
                        collection_id,
                        video_id,
                        destination,
                    });
                }
            }
            UiAction::TransferCollectionItem {
                from_collection_id,
                to_collection_id,
                video_id,
                move_item,
            } => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::TransferCollectionItem {
                        epoch: ep,
                        src_collection_id: from_collection_id,
                        dst_collection_id: to_collection_id,
                        video_id,
                        remove_from_src: move_item,
                    });
                }
            }
            UiAction::QueryCollectionItems {
                collection_id,
                query,
                offset,
            } => {
                if self.lib.active_collection_id == Some(collection_id) {
                    if self.is_infinite_collection_section() {
                        if offset == 0 || query != self.lib.form.collection_search {
                            self.lib.form.collection_search = query.clone();
                            self.lib.form.collection_offset = 0;
                            self.lib.collection_items.clear();
                            self.lib.collection_has_next = false;
                            self.lib.collection_next_offset = 0;
                            self.lib.collection_reconcile_buf.clear();
                            self.lib.collection_reconcile_target = 0;
                            self.send_collection_query(collection_id, query, 0, false, false);
                        } else if !self.lib.collection_loading
                            && !self.lib.collection_reconciling
                            && self.lib.collection_has_next
                            && !self.lib.collection_load_failed
                        {
                            self.send_collection_query(collection_id, query, offset, true, false);
                        }
                    } else {
                        self.lib.form.collection_search = query;
                        self.lib.form.collection_offset = offset;
                        self.lib.collection_items.clear();
                        self.lib.collection_has_next = false;
                        self.refresh_collection_items();
                    }
                }
            }
            UiAction::CreateProfile(name) => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::CreateProfile { name });
                }
            }
            UiAction::RenameProfile { id, name } => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::RenameProfile {
                        profile_id: id,
                        name,
                    });
                }
            }
            UiAction::DeleteProfile(id) => {
                if id == pid && self.lib.profiles.len() > 1 {
                    self.lib.settings_dirty = false;
                    self.lib.queue_dirty = false;
                    self.lib.profile_epoch = self.lib.profile_epoch.wrapping_add(1);
                    let next_ep = self.lib.profile_epoch;
                    self.lib.snapshot_ready = false;
                    self.private_mode_flag.store(true, Ordering::Relaxed);
                    self.backend.set_private_mode(true);
                    self.thumbs.clear();
                    self.clear_profile_search();
                    self.reset_discovery();
                    self.clear_profile_view();
                    if let Some(st) = &self.storage {
                        st.send(StorageCmd::DeleteProfile {
                            epoch: next_ep,
                            profile_id: id,
                            active_profile_id: pid,
                        });
                    }
                } else if let Some(st) = &self.storage {
                    st.send(StorageCmd::DeleteProfile {
                        epoch: ep,
                        profile_id: id,
                        active_profile_id: pid,
                    });
                }
            }
            UiAction::SetRecordWatchHistory(on) => self.lib.record_watch_history = on,
            UiAction::SetRecordSearchHistory(on) => self.lib.record_search_history = on,
            UiAction::SetAutoResume(on) => {
                self.lib.auto_resume = on;
                if !on {
                    self.lib.pending_resume_seek = None;
                }
            }
            UiAction::SetHistoryRetention(days) => self.lib.history_retention_days = days,
            UiAction::SetSearchHistoryLimit(lim) => self.lib.search_history_limit = lim,
            UiAction::SetBackgroundPlayback(on) => self.lib.background_playback = on,
            UiAction::SetDiskThumbBudgetMb(mb) => {
                self.global_cfg.disk_thumb_budget_mb = mb;
                self.sync_privacy_and_global();
            }
            UiAction::SetMetaCacheEnabled(on) => {
                self.global_cfg.meta_cache_enabled = on;
                self.sync_privacy_and_global();
            }
            UiAction::SetAutoOfflineFallback(on) => {
                self.global_cfg.auto_offline_fallback = on;
                self.sync_privacy_and_global();
            }
            UiAction::SetContentRegion(region) => {
                // Signed-out Home Feed Part C: save only; apply on next launch
                // until live switching and region-aware cache invalidation land.
                self.global_cfg.content_region =
                    region.as_deref().and_then(crate::api::normalize_region);
                self.sync_privacy_and_global();
                self.lib.storage_notice = Some(
                    "Content region saved. Restart yt-rs to apply it to signed-out feeds."
                        .to_owned(),
                );
            }
            UiAction::SetBackupRetention(r) => {
                self.global_cfg.backup_retention = r;
                self.sync_privacy_and_global();
            }
            UiAction::ClearCachesOnly => {
                self.thumbs.clear();
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::ClearAllCaches {
                        epoch: ep,
                        profile_id: pid,
                    });
                }
            }
            UiAction::ClearProfileActivityData => {
                self.lib.queue.clear();
                self.lib.queue_idx = None;
                self.lib.queue_dirty = false;
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::ClearProfileActivity {
                        epoch: ep,
                        profile_id: pid,
                    });
                }
            }
            UiAction::RefreshStorageStats => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::RefreshStorageStats {
                        epoch: ep,
                        profile_id: pid,
                    });
                }
            }
            UiAction::ExportLibraryJson => {
                if let Some(st) = &self.storage {
                    let ts = crate::storage::schema::now_unix();
                    let dest = st
                        .paths()
                        .exports_dir
                        .join(format!("yt_rs_library_p{pid}_{ts}.json"));
                    st.send(StorageCmd::ExportLibraryJson {
                        epoch: ep,
                        profile_id: pid,
                        dest,
                    });
                }
            }
            UiAction::ExportSubscriptionsCsv => {
                if let Some(st) = &self.storage {
                    let ts = crate::storage::schema::now_unix();
                    let dest = st
                        .paths()
                        .exports_dir
                        .join(format!("yt_rs_subscriptions_p{pid}_{ts}.csv"));
                    st.send(StorageCmd::ExportSubscriptionsCsv {
                        epoch: ep,
                        profile_id: pid,
                        dest,
                    });
                }
            }
            UiAction::ExportPlaylistCsv(cid) => {
                if let Some(st) = &self.storage {
                    let ts = crate::storage::schema::now_unix();
                    let dest = st
                        .paths()
                        .exports_dir
                        .join(format!("yt_rs_playlist_{cid}_{ts}.csv"));
                    st.send(StorageCmd::ExportPlaylistCsv {
                        epoch: ep,
                        collection_id: cid,
                        dest,
                    });
                }
            }
            UiAction::ImportLibraryFile(path_str) => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::ImportFile {
                        epoch: ep,
                        profile_id: pid,
                        path: std::path::PathBuf::from(path_str),
                    });
                }
            }
            UiAction::CreateBackupNow => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::CreateBackup {
                        epoch: ep,
                        profile_id: pid,
                        tag: "manual".into(),
                        retention: self.global_cfg.backup_retention,
                    });
                }
            }
            UiAction::RestoreBackupFile(path) => {
                self.flush_dirty_settings(true);
                let epoch = ep.wrapping_add(1);
                if let Some(st) = &self.storage
                    && st.try_send(StorageCmd::RestoreBackup {
                        epoch,
                        profile_id: pid,
                        path,
                        retention: self.global_cfg.backup_retention,
                    })
                {
                    self.lib.profile_epoch = epoch;
                    self.lib.snapshot_ready = false;
                    self.clear_profile_view();
                }
            }
            UiAction::AddCardToPlaylist {
                collection_id,
                card,
            } => {
                if is_video_id(&card.id)
                    && let Some(st) = &self.storage
                {
                    st.send(StorageCmd::AddToCollection {
                        epoch: ep,
                        collection_id,
                        video_id: card.id,
                        title: card.title,
                        channel_name: card.channel,
                        duration: card.duration,
                        thumb_url: card.thumbnail_url,
                    });
                }
            }
            UiAction::MarkWatched { card, watched } => {
                if is_video_id(&card.id)
                    && let Some(st) = &self.storage
                {
                    if watched {
                        self.lib.watched_ids.insert(card.id.clone());
                    } else {
                        self.lib.watched_ids.remove(&card.id);
                    }
                    st.send(StorageCmd::MarkWatched {
                        epoch: ep,
                        profile_id: pid,
                        input: WatchRecordInput {
                            video_id: card.id,
                            channel_id: card.channel_id,
                            title: card.title,
                            channel_name: card.channel,
                            thumb_url: card.thumbnail_url,
                            duration_secs: 60.0,
                            position_secs: if watched { 60.0 } else { 0.0 },
                            last_watched_at: None,
                            retention_days: self.lib.history_retention_days,
                        },
                        watched,
                    });
                }
            }
            UiAction::HideVideoLocally(id) => {
                if is_video_id(&id) {
                    self.lib.hidden_videos.insert(id.clone());
                    self.lib.last_hidden_video = Some(id);
                }
            }
            UiAction::UndoHideFilter => {
                if let Some(id) = self.lib.last_hidden_video.take() {
                    self.lib.hidden_videos.remove(&id);
                }
            }
            UiAction::BlockChannel(ch) => {
                let clean = ch.trim().to_owned();
                if !clean.is_empty()
                    && !self.lib.blocked_channels.contains(&clean)
                    && self.lib.blocked_channels.len() < 256
                {
                    self.lib.blocked_channels.push(clean);
                }
            }
            UiAction::UnblockChannel(ch) => {
                self.lib.blocked_channels.retain(|c| c != &ch);
            }
            UiAction::AddBlockedKeyword(kw) => {
                let clean = kw.trim().to_owned();
                if !clean.is_empty()
                    && !self
                        .lib
                        .blocked_keywords
                        .iter()
                        .any(|k| k.eq_ignore_ascii_case(&clean))
                    && self.lib.blocked_keywords.len() < 128
                {
                    self.lib.blocked_keywords.push(clean);
                    self.lib.sync_filter_cache();
                }
            }
            UiAction::RemoveBlockedKeyword(kw) => {
                self.lib
                    .blocked_keywords
                    .retain(|k| !k.eq_ignore_ascii_case(&kw));
                self.lib.sync_filter_cache();
            }
            UiAction::SetHideShorts(on) => self.lib.hide_shorts = on,
            UiAction::SetHideWatched(on) => self.lib.hide_watched = on,
            UiAction::SetHideUpcoming(on) => self.lib.hide_upcoming = on,
            UiAction::ToggleBypassFilters => {
                self.lib.bypass_filters = !self.lib.bypass_filters;
            }
            UiAction::FilterSubChannel(ch) => {
                self.lib.form.sub_channel_filter = ch;
            }
            UiAction::ToggleSubUnwatchedOnly => {
                self.lib.form.sub_unwatched_only = !self.lib.form.sub_unwatched_only;
            }
            UiAction::ToggleSubHideShorts => {
                self.lib.form.sub_hide_shorts = !self.lib.form.sub_hide_shorts;
            }
            UiAction::DeleteBackupFile(file_name) => {
                if let Some(st) = &self.storage {
                    st.send(StorageCmd::DeleteBackup {
                        epoch: ep,
                        profile_id: pid,
                        file_name,
                    });
                }
            }
            _ => {}
        }
    }

    pub(super) fn flush_and_shutdown_storage(&mut self) {
        self.flush_playback_progress(true);
        self.flush_dirty_settings(true);
        self.flush_dirty_queue(true);
        // Download manager backend: persist a final record snapshot before
        // the worker flushes (persisted Running items auto-resume next start).
        if let Some(manager) = self.downloads.manager.as_ref() {
            manager.flush_for_shutdown();
        }
        if let Some(mut st) = self.storage.take() {
            st.shutdown_and_flush();
        }
    }

    #[cfg(test)]
    pub(super) fn new_headless_with_storage(root: &std::path::Path) -> Self {
        let paths = StoragePaths::for_root(root);
        let cfg = crate::storage::GlobalConfig::load(&paths.global_config_path());
        let mut app = Self::new_headless_with_cfg(cfg);
        app.attach_storage(paths, None);
        app
    }

    #[cfg(test)]
    pub(super) fn drain_storage_for_test(&mut self) {
        let ctx = egui::Context::default();
        self.drain_storage_events(&ctx);
    }
}
