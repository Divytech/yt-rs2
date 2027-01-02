use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::api::{
    AccountActionKind, CaptionCue, Comment, DeArrowInfo, DynamicRange, LiveChatMessage,
    RemoteTarget, RydVotes, SkipSegment, VISIONOS_UA, VideoCard, VideoLink, WatchLoad,
    is_channel_id, is_video_id, parse_sb_categories, sanitize_chapters,
};
use crate::auth::Session;
use crate::backend::{Backend, BgMessage, BrowseTab};
use crate::diagnostics;
use crate::error::AppError;
use crate::mpv::state::PlaybackPhase;
use crate::mpv::{
    AudioDeviceEntry, MpvPlayer, MpvSignal, PendingRestore, PlaybackState, PlaybackStatus,
    ToneMapping, TransitionOutcome,
};
use crate::platform::cli::CliLaunch;
use crate::platform::events::NotificationCategory;
use crate::render::gl_video::ProcAddrBox;
use crate::storage::{AutoplayPolicy, GlobalConfig, RepeatMode, StoragePaths, StorageWorker};
use crate::streams::abr::{AbrController, AbrDecision, AbrInputs};
use crate::streams::net::{BufferProfile, NetTelemetry, PowerMode};
use crate::streams::quality::{
    AudioTrackChoice, HwProfile, QualityMode, available_audio_languages,
    available_quality_variants, manual_fallback_mode, pick_audio_for_policy, pick_video_for_mode,
};
use crate::thumbs::ThumbCache;
use crate::ui::LibrarySection;

use super::account_library::{AccountLikedState, AccountPlaylistsState};
use super::desktop::DesktopState;
use super::discovery::DiscoveryState;
use super::guest_feed::GuestFeedState;
use super::guest_home::GuestHomeState;
use super::library::LibraryState;
use super::shorts_feed::ShortsFeedState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Feed(BrowseTab),
    Search(String),
    Watch(String),
    WatchLink(VideoLink),
    Shorts(String),
    /// The dedicated Shorts discovery feed page (sidebar destination). The
    /// ordered, growing recommendation list lives on `YtApp.shorts_feed`;
    /// opening a Short from it routes through the existing `Route::Shorts(id)`
    /// player unchanged.
    ShortsFeed,
    /// The signed-in Google account's playlists page (sidebar destination,
    /// disabled until the frontend phase). The ordered, paginated playlist
    /// list lives on `YtApp.account_playlists`; opening a playlist routes
    /// through the existing playlist-detail functionality
    /// (`Route::Remote(RemoteTarget::Playlist(id), _)` unchanged).
    AccountPlaylists,
    /// The signed-in Google account's Liked-videos page (sidebar
    /// destination, disabled until the frontend phase). The ordered,
    /// paginated liked list lives on `YtApp.account_liked`; opening an entry
    /// routes through the existing `Route::Watch(id)` / `Route::Shorts(id)`
    /// players unchanged (Shorts classified structurally by upstream
    /// metadata).
    AccountLikedVideos,
    Remote(RemoteTarget, Option<String>),
    Queue,
    Library(LibrarySection),
}

impl Route {
    pub fn watch_id(&self) -> Option<&str> {
        match self {
            Self::Watch(id) | Self::Shorts(id) => Some(id),
            Self::WatchLink(link) => Some(&link.id),
            _ => None,
        }
    }

    pub fn start_time(&self) -> Option<u64> {
        match self {
            Self::WatchLink(link) => link.start,
            _ => None,
        }
    }
}

#[derive(Clone)]
pub(super) struct MpvInitContext {
    gl: std::sync::Arc<eframe::glow::Context>,
    proc_loader: ProcAddrBox,
    egui_ctx: egui::Context,
}

#[derive(Default)]
pub(super) struct Replies {
    pub parent: String,
    pub items: Vec<Comment>,
    pub continuation: Option<String>,
    pub loading: bool,
    consumed: std::collections::HashSet<String>,
}

/// Shared-element morph seed captured at click time (`card -> watch`,
/// `mini -> watch`). Consumed by the runner while the watch viewport renders
/// the first ~`MORPH_SECS` frames, then discarded.
#[derive(Clone)]
pub(super) struct MorphSeed {
    pub(super) video_id: String,
    pub(super) thumb_url: String,
    pub(super) from: egui::Rect,
    pub(super) start_radius: f32,
    pub(super) top_corners_only: bool,
    pub(super) is_audio_mini: bool,
    pub(super) started: Instant,
    pub(super) duration: f32,
}

#[derive(Clone)]
pub(super) enum ExitMorphTarget {
    VideoMini { stage: egui::Rect },
    AudioMini { cd: egui::Rect },
    Card { video_id: String },
}

/// Shared-element morph captured when leaving Watch (`watch -> video mini`,
/// `watch -> audio mini`, or `watch -> original video card`).
#[derive(Clone)]
pub(super) struct ExitMorph {
    pub(super) from: egui::Rect,
    pub(super) target: ExitMorphTarget,
    pub(super) thumb_url: String,
    pub(super) start_radius: f32,
    pub(super) end_radius: f32,
    pub(super) top_corners_only: bool,
    pub(super) started: Instant,
    pub(super) duration: f32,
}

/// FP4.6C: shared, verified Google-account subscription states per channel.
///
/// Three authentic states per channel: `Some(true)` (Subscribed), `Some(false)`
/// (Not subscribed) and `None` (Unknown / unavailable — never guessed). Entries are
/// confirmed by page responses (channel browse / watch next) and by confirmed
/// successful mutations; a failing mutation preserves the previously confirmed
/// state. The in-flight mutation is shown optimistically and reverts on failure.
/// Everything is cleared together on logout / login / account switch.
#[derive(Default)]
pub(crate) struct AccountSubState {
    entries: std::collections::HashMap<String, bool>,
    /// In-flight subscribe/unsubscribe mutation: `(channel, target state)`.
    pending: Option<(String, bool)>,
}

impl AccountSubState {
    /// Records a verified state for `channel_id` (page answer or confirmed mutation).
    pub(crate) fn confirm(&mut self, channel_id: &str, subscribed: bool) {
        self.entries.insert(channel_id.to_owned(), subscribed);
    }

    /// Marks an in-flight subscribe/unsubscribe; shown optimistically until it
    /// settles. One mutation at a time — starting a different one discards the
    /// previous (its task was aborted by the backend slot replacement anyway).
    pub(crate) fn mark_pending(&mut self, channel_id: &str, target: bool) {
        self.pending = Some((channel_id.to_owned(), target));
    }

    /// Settles the pending mutation for `channel_id` (on success or failure —
    /// failure simply falls back to the previously confirmed state).
    pub(crate) fn settle_pending(&mut self, channel_id: &str) {
        if self
            .pending
            .as_ref()
            .is_some_and(|(cid, _)| cid == channel_id)
        {
            self.pending = None;
        }
    }

    /// Whether a subscribe/unsubscribe mutation for `channel_id` is in flight.
    #[cfg(test)]
    pub(crate) fn has_pending(&self, channel_id: &str) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|(cid, _)| cid == channel_id)
    }

    /// The state to display for `channel_id` (pending mutation wins, then the
    /// latest confirmed entry; `None` = Unknown / unavailable).
    pub(crate) fn shown(&self, channel_id: &str) -> Option<bool> {
        if let Some((cid, target)) = &self.pending
            && cid == channel_id
        {
            return Some(*target);
        }
        self.entries.get(channel_id).copied()
    }

    /// Clears every state and any in-flight mutation (account switch / logout).
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.pending = None;
    }
}

/// FP4.6D: the in-flight rating mutation of the currently open video — the
/// target rating plus the *known* from-state captured at dispatch (the honest
/// post-success like-count delta is computed from it; an unknown from-state
/// never fabricates a delta).
#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingRatingMutation {
    video_id: String,
    from: Option<crate::api::AccountRating>,
    to: crate::api::AccountRating,
}

/// FP4.6D: the authenticated Google-account rating of the currently open
/// video, shared by the Watch and Shorts views. `confirmed` holds the latest
/// verified answer (the watch `next` response or a confirmed successful
/// mutation; `None` = Unknown / unavailable — never guessed). `pending` is the
/// in-flight mutation's target, shown optimistically and reverting to the
/// confirmed state on failure. Everything is cleared together on video
/// navigation and account switches.
#[derive(Default)]
pub(super) struct AccountRatingState {
    confirmed: Option<crate::api::AccountRating>,
    pending: Option<PendingRatingMutation>,
}

impl AccountRatingState {
    /// The state to display (the in-flight mutation's target wins, then the
    /// latest confirmed answer; `None` = Unknown / unavailable).
    pub(super) fn shown(&self) -> Option<crate::api::AccountRating> {
        self.pending.as_ref().map(|p| p.to).or(self.confirmed)
    }

    /// The existing selected-state frontend binding: `Some(true)` = Liked,
    /// `Some(false)` = Disliked, `None` = unrated or unknown (the buttons show
    /// unselected — the Like/Dislike binding contract is unchanged).
    pub(super) fn liked_flag(&self) -> Option<bool> {
        match self.shown() {
            Some(crate::api::AccountRating::Liked) => Some(true),
            Some(crate::api::AccountRating::Disliked) => Some(false),
            Some(crate::api::AccountRating::Unrated) | None => None,
        }
    }

    /// Marks an in-flight rating mutation for `video_id` with the known
    /// from-state and the target (shown optimistically until it settles).
    pub(super) fn mark_pending(
        &mut self,
        video_id: &str,
        from: Option<crate::api::AccountRating>,
        to: crate::api::AccountRating,
    ) {
        self.pending = Some(PendingRatingMutation {
            video_id: video_id.to_owned(),
            from,
            to,
        });
    }

    /// The recorded known from-state of the pending mutation for `video_id`
    /// (`None` when no pending mutation targets it or its from-state was
    /// unknown).
    fn pending_from(&self, video_id: &str) -> Option<crate::api::AccountRating> {
        self.pending
            .as_ref()
            .filter(|p| p.video_id == video_id)
            .and_then(|p| p.from)
    }

    /// Whether a rating mutation is currently in flight (single-flight guard).
    pub(super) fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Confirms a verified watch answer for `video_id`. A still-pending
    /// mutation for the same video adopts it as its known from-state so the
    /// eventual count delta settles against the verified answer.
    pub(super) fn confirm_for(&mut self, video_id: &str, rating: crate::api::AccountRating) {
        self.confirmed = Some(rating);
        if let Some(pending) = self.pending.as_mut()
            && pending.video_id == video_id
        {
            pending.from = Some(rating);
        }
    }

    /// Drops the optimistic pending target without touching the confirmed
    /// state (a failed mutation reverts to the previously confirmed answer).
    fn clear_pending(&mut self) {
        self.pending = None;
    }

    /// Clears every state (video navigation, account switch / logout).
    pub(super) fn clear(&mut self) {
        self.confirmed = None;
        self.pending = None;
    }
}

/// FP4.6D: the honest like-count delta of a rating transition. YouTube's
/// public like count includes the account's own like: gaining a like adds one
/// (unrated/disliked → liked), losing it removes one (liked → disliked/unrated)
/// and dislike-only transitions leave it untouched.
fn account_rating_like_count_delta(
    from: crate::api::AccountRating,
    to: crate::api::AccountRating,
) -> i64 {
    use crate::api::AccountRating::{Disliked, Liked, Unrated};
    match (from, to) {
        (Liked, Liked) | (Disliked, Disliked) | (Unrated, Unrated) => 0,
        (Liked, Disliked) | (Liked, Unrated) => -1,
        (Disliked, Liked) | (Unrated, Liked) => 1,
        (Disliked, Unrated) | (Unrated, Disliked) => 0,
    }
}

pub struct YtApp {
    pub(super) backend: Backend,
    pub(super) mpv: Option<MpvPlayer>,
    pub(super) mpv_init: Option<MpvInitContext>,
    pub(super) thumbs: ThumbCache,
    pub(super) storage: Option<StorageWorker>,
    pub(super) global_cfg: GlobalConfig,
    pub(super) private_mode_flag: Arc<AtomicBool>,
    pub(super) lib: LibraryState,
    pub(super) desktop: DesktopState,
    pub(super) safe_mode: bool,
    pub(super) portable_status: crate::platform::PortableStatus,
    pub(super) update_status: Option<String>,
    pub(super) checking_updates: bool,

    pub(super) signing_in: bool,
    pub(super) account_name: Option<String>,
    /// Google account profile picture (Part C): the signed-in account's
    /// genuine avatar URL from the `account/account_menu` metadata (None =
    /// not signed in or no genuine artwork known — the existing initials
    /// fallback renders then).
    pub(super) account_avatar: Option<String>,
    pub(super) account_epoch: u64,
    pub(super) list_gen: u64,
    pub(super) watch_gen: u64,
    pub(super) comments_gen: u64,
    pub(super) captions_gen: u64,
    /// FP4.6B: one-shot latch for reporting this video load's genuine playback start
    /// to the signed-in account's Google watch history. `true` = nothing pending
    /// (default); a fresh (non-recovery, non-quality-switch) load re-arms it, and the
    /// first `Playing` phase consumes it exactly once.
    pub(super) upstream_watch_reported: bool,

    pub(super) history: Vec<Route>,
    pub(super) hist_idx: usize,
    pub(super) search_input: String,
    pub(super) suggestions: Vec<String>,
    pub(super) suggestion_request: u64,
    pub(super) feed_cards: Vec<VideoCard>,
    pub(super) search_cards: Vec<VideoCard>,
    pub(super) feed_note: Option<String>,
    pub(super) loading_list: bool,
    pub(super) discovery: DiscoveryState,
    pub(super) offline_ui: crate::ui::OfflineUiState,
    /// Signed-out Home Feed Part B1: the personalized guest-feed controller
    /// (source selection, generation guards, applied-state memory). See
    /// `app::guest_feed`.
    pub(super) guest_feed: GuestFeedState,
    /// Browsing identities: the active non-private browsing identity (the
    /// connected Google account, or one local device profile). Private
    /// sessions override it temporarily and restore it on exit — never a
    /// third stored identity (see `app::identity`).
    pub(super) browsing_identity: super::identity::BrowsingIdentity,
    /// Dedicated Shorts discovery feed: the ordered, deduplicated,
    /// paginated recommendation session behind the sidebar's Shorts entry
    /// (see `app::shorts_feed`).
    pub(super) shorts_feed: ShortsFeedState,
    /// Google account library: the signed-in account's paginated playlists
    /// session behind the sidebar's `Playlists` entry (see
    /// `app::account_library`; separate from the local Playlists section).
    pub(super) account_playlists: AccountPlaylistsState,
    /// Google account library: the signed-in account's paginated
    /// Liked-videos session behind the sidebar's `Liked videos` entry (see
    /// `app::account_library`; separate from the local Favorites section).
    pub(super) account_liked: AccountLikedState,
    /// Account playlist management: the mutation key of the account playlist
    /// mutation currently in flight (duplicate-request prevention — the
    /// same write is never re-issued while its result is unsettled; see
    /// `app::account_library`). Cleared when the result settles and on every
    /// account / profile / private-session reset.
    pub(super) account_playlist_mutation_in_flight: Option<String>,
    /// Signed-out Home Feed Part B1 test seam: headless apps never fire the
    /// real guest network tasks (the related batch, the bounded channel
    /// refresh and the dedicated Shorts feed) — tests answer them through
    /// `BgMessage::GuestRelated` / `BgMessage::SubChannelRefreshed` +
    /// `SubscriptionRefreshFinished` / `BgMessage::ShortsFeedSeed` +
    /// `BgMessage::ShortsFeedPage` instead, exactly as the backend transport
    /// would.
    #[cfg(test)]
    pub(super) guest_stub_transports: bool,

    /// Download manager backend: the app-side session (manager handle,
    /// notices, deferred offline playback). See `app::downloads` and
    /// `docs/DOWNLOAD_MANAGER_BACKEND_HANDOFF.md`.
    pub(super) downloads: crate::downloads::DownloadsSession,

    pub(super) watch: Option<WatchLoad>,
    pub(super) loading_watch: bool,
    pub(super) loading_related: bool,
    related_consumed: std::collections::HashSet<String>,
    pub(super) comments: Vec<Comment>,
    pub(super) comment_heights: Vec<(f32, f32)>,
    pub(super) comments_token: Option<String>,
    pub(super) loading_comments: bool,
    comments_consumed: std::collections::HashSet<String>,
    pub(super) replies: Option<Replies>,
    reply_request: u64,
    pub(super) show_full_desc: bool,
    pub(super) caption_track: Option<usize>,
    pub(super) caption_tlang: Option<String>,
    pub(super) caption_cues: Vec<CaptionCue>,
    pub(super) sponsor_skip: bool,
    pub(super) sponsor_segments: Vec<SkipSegment>,
    pub(super) skipped_segments: Vec<usize>,
    pub(super) sponsor_note: Option<String>,
    pub(super) last_sponsor_skip: Option<f64>,
    pub(super) sb_undo_span: Option<(f64, f64)>,
    pub(super) ryd_votes: Option<RydVotes>,
    pub(super) dearrow_info: Option<DeArrowInfo>,
    pub(super) dearrow_show_original: bool,
    pub(super) live_chat_open: bool,
    pub(super) live_chat_messages: Vec<LiveChatMessage>,
    pub(super) live_chat_token: Option<String>,
    pub(super) live_chat_due: Option<Instant>,
    pub(super) expanded_comments: std::collections::HashSet<String>,
    pub(super) last_ended_stream_epoch: u64,
    /// FP4.6D: the authenticated Google-account rating of the currently open
    /// video (liked / disliked / explicitly unrated, or Unknown), shared by the
    /// Watch and Shorts views. The previous `account_liked_state: Option<bool>`
    /// is now this state's `liked_flag()` projection.
    pub(super) account_rating: AccountRatingState,
    /// FP4.6D: the video whose rating mutation confirmed after the current
    /// watch fetch started. A watch answer for exactly this video predates its
    /// confirmed mutation and must never overwrite it; answers for other
    /// videos stay valid. Cleared whenever a new watch fetch starts.
    pub(super) rating_mutated_video: Option<String>,
    /// FP4.6C: verified Google-account subscription states per channel (shared by the
    /// Channel, Watch and Shorts views). Local library subscriptions stay completely
    /// separate (they live in `self.lib.subscriptions`).
    pub(super) account_subs: AccountSubState,

    pub(super) quality: QualityMode,
    /// FP4.2: the quality actually selected for the current video (equals
    /// `quality` unless a manual preference fell back to the closest variant
    /// this video can satisfy). `quality` stays the stored preference.
    pub(super) effective_quality: QualityMode,
    pub(super) audio_lang: Option<String>,
    pub(super) hwdec_on: bool,
    pub(super) fullscreen: bool,
    pub(super) stream_summary: String,
    pub(super) video_bitrate: u64,
    pub(super) audio_bitrate: u64,
    pub(super) dynamic_range: DynamicRange,
    pub(super) bit_depth: u8,
    pub(super) volume: f64,
    pub(super) speed: f64,
    pub(super) loudnorm: bool,
    pub(super) loop_enabled: bool,
    pub(super) autoplay_next: bool,
    pub(super) tone_mapping: ToneMapping,
    pub(super) interpolation: bool,
    pub(super) audio_devices: Vec<AudioDeviceEntry>,
    pub(super) selected_audio_device: String,
    pub(super) show_stats: bool,
    pub(super) buffer_profile: BufferProfile,
    pub(super) power_mode: PowerMode,
    pub(super) quality_user_pinned: bool,
    pub(super) buffer_user_pinned: bool,
    pub(super) cached_variants: Vec<(u64, Vec<u64>)>,
    pub(super) cached_audio_tracks: Vec<AudioTrackChoice>,
    pub(super) net_telemetry: NetTelemetry,
    pub(super) abr: AbrController,
    pub(super) abr_max_height: Option<u64>,
    pub(super) abr_note: Option<String>,
    pub(super) current_quality_tier: u64,
    pub(super) rebuffer_count: u32,
    pub(super) rebuffer_ms: u64,
    pub(super) rebuffer_started_at: Option<Instant>,
    pub(super) url_refresh_count: u32,
    pub(super) quick_recoveries: u32,
    pub(super) last_recovery_at: Option<Instant>,
    pub(super) streams_clock_sane: bool,
    /// FP4.4: the `loadfile` `start=` position the current stream was asked to open at
    /// (`None` when the current stream opened without a start position, e.g. audio-only or
    /// a fresh load from 0). Lets the post-load restore logic recognize a stream already
    /// opened at the restore target and skip the redundant confirm seek
    /// (`mpv::state::restore_seek_skippable`).
    pub(super) stream_loaded_at: Option<f64>,
    /// Keeps Video mode loading on the neutral surface instead of flashing a thumbnail
    /// when returning from Audio-Only without a retained video frame.
    pub(super) neutral_video_load: bool,
    pub(super) last_abr_eval: Instant,
    pub(super) status_note: Option<String>,
    pub(super) pending_autoplay: Option<String>,
    pub(super) shorts: crate::ui::ShortsSession,
    pub(super) playback: PlaybackState,
    pub(super) status: PlaybackStatus,
    pub(super) last_poll: Instant,
    pub(super) last_scrub_seek: Instant,
    pub(super) fps_window_start: Instant,
    pub(super) fps_window_frames: u32,
    pub(super) ui_window_frames: u32,
    pub(super) render_fps: f32,
    pub(super) ui_fps: f32,
    pub(super) started_at: Instant,
    pub(super) minimized_since: Option<Instant>,
    pub(super) thumbs_trimmed: bool,
    pub(super) first_ui_logged: bool,
    pub(super) first_frame_logged: bool,
    pub(super) frame_stats: diagnostics::FrameStats,
    pub(super) shot_requested: bool,
    pub(super) morph_seed: Option<MorphSeed>,
    pub(super) exit_morph: Option<ExitMorph>,
    pub(super) last_origin_card: Option<(String, String, usize)>,
    pub(super) first_frame_fade: Option<(String, Instant)>,
    pub(super) pending_thumb_xfade: Option<String>,
    /// Increments on every fullscreen enter/exit; keys the fullscreen fade.
    pub(super) fullscreen_seq: u64,
    pub(super) bench_steps: Vec<diagnostics::BenchStep>,
    pub(super) bench_idx: usize,
    pub(super) bench_pending: Option<(String, Instant)>,
    pub(super) video_size_px: [i32; 2],
    pub(super) error: Option<AppError>,
}

impl YtApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        initial: Route,
        cli_launch: CliLaunch,
        paths: StoragePaths,
        global_cfg: GlobalConfig,
    ) -> Self {
        crate::ui::install_design(
            &cc.egui_ctx,
            global_cfg.appearance,
            global_cfg.desktop.reduced_motion,
        );
        let saved_session = if std::env::var_os("YT_SIGNED_OUT").is_none() {
            Session::load()
        } else {
            None
        };
        let account_name = saved_session.as_ref().and_then(|s| s.account_name.clone());
        let account_avatar = saved_session
            .as_ref()
            .and_then(|s| s.account_avatar.clone());
        // Browsing identities: resolve the startup identity before the
        // config is moved into the app — an explicitly persisted selection
        // wins, and a never-touched (legacy) configuration derives the
        // pre-identity behaviour (account when connected, local profile
        // otherwise).
        let saved_identity_pref = global_cfg.browsing_identity;
        let app_identity_connected = saved_session.is_some();
        let backend = Backend::new(saved_session);
        let account_epoch = backend.api.epoch();
        let rt_handle = backend.runtime_handle();
        let thumbs = ThumbCache::new(rt_handle, backend.api.http.clone());
        let downloads_session =
            super::downloads::new_downloads_session(&backend, Some(cc.egui_ctx.clone()));
        let safe_mode = cli_launch.safe_mode;
        let portable_status = paths.portable_status.clone();
        let initial_profile_id = global_cfg.active_profile_id;
        let private_mode_flag = Arc::new(AtomicBool::new(false));
        let effective_desktop_cfg = effective_desktop_config(&global_cfg.desktop, safe_mode);
        let desktop = DesktopState::new(&effective_desktop_cfg, &cc.egui_ctx);
        let selected_audio_device = global_cfg.desktop.preferred_audio_device.clone();
        let (mpv_init, error) = match (&cc.gl, &cc.get_proc_address) {
            (Some(gl), Some(proc_loader)) => (
                Some(MpvInitContext {
                    gl: std::sync::Arc::clone(gl),
                    proc_loader: std::sync::Arc::clone(proc_loader),
                    egui_ctx: cc.egui_ctx.clone(),
                }),
                None,
            ),
            _ => (
                None,
                Some(AppError::Playback(
                    "eframe GL context unavailable (Glow renderer required)".to_owned(),
                )),
            ),
        };
        let hw_override = diagnostics::hwdec_env();
        let hwdec_on = !safe_mode && hw_override.as_deref() != Some("no");
        let power_mode = diagnostics::power_mode_env();
        let quality_user_pinned = diagnostics::quality_env_set();
        let buffer_user_pinned = diagnostics::buffer_env_set();
        let quality = if quality_user_pinned {
            diagnostics::initial_quality_env()
        } else {
            match power_mode {
                PowerMode::Balanced => QualityMode::Auto,
                PowerMode::BatterySaver => QualityMode::BatterySaver,
                PowerMode::MaxPerformance => QualityMode::BestAvailable,
            }
        };
        let interpolation = !safe_mode
            && diagnostics::interp_env()
            && !matches!(power_mode, PowerMode::BatterySaver);
        let buffer_profile = if buffer_user_pinned {
            diagnostics::buffer_profile_env()
        } else {
            power_mode.default_buffer_profile()
        };
        let audio_devices = Vec::new();

        let search_input = match &initial {
            Route::Search(q) => q.clone(),
            _ => String::new(),
        };

        let mut app = Self {
            backend,
            mpv: None,
            mpv_init,
            thumbs,
            storage: None,
            global_cfg,
            private_mode_flag,
            lib: LibraryState::new(initial_profile_id),
            desktop,
            safe_mode,
            portable_status,
            update_status: None,
            checking_updates: false,
            signing_in: false,
            browsing_identity: super::identity::resolve_browsing_identity(
                saved_identity_pref,
                app_identity_connected,
                initial_profile_id,
            ),
            upstream_watch_reported: true,
            account_name,
            account_avatar,
            account_epoch,
            list_gen: 0,
            watch_gen: 0,
            comments_gen: 0,
            captions_gen: 0,
            history: vec![initial.clone()],
            hist_idx: 0,
            search_input,
            suggestions: Vec::new(),
            suggestion_request: 0,
            feed_cards: Vec::new(),
            search_cards: Vec::new(),
            feed_note: None,
            loading_list: false,
            discovery: DiscoveryState::default(),
            offline_ui: crate::ui::OfflineUiState::default(),
            guest_feed: GuestFeedState::default(),
            shorts_feed: ShortsFeedState::default(),
            account_playlists: AccountPlaylistsState::default(),
            account_liked: AccountLikedState::default(),
            account_playlist_mutation_in_flight: None,
            #[cfg(test)]
            guest_stub_transports: false,
            downloads: downloads_session,
            watch: None,
            loading_watch: false,
            loading_related: false,
            related_consumed: Default::default(),
            comments: Vec::new(),
            comment_heights: Vec::new(),
            comments_token: None,
            loading_comments: false,
            comments_consumed: Default::default(),
            replies: None,
            reply_request: 0,
            show_full_desc: false,
            caption_track: None,
            caption_tlang: None,
            caption_cues: Vec::new(),
            sponsor_skip: true,
            sponsor_segments: Vec::new(),
            skipped_segments: Vec::new(),
            sponsor_note: None,
            last_sponsor_skip: None,
            sb_undo_span: None,
            ryd_votes: None,
            dearrow_info: None,
            dearrow_show_original: false,
            live_chat_open: false,
            live_chat_messages: Vec::new(),
            live_chat_token: None,
            live_chat_due: None,
            expanded_comments: Default::default(),
            last_ended_stream_epoch: 0,
            account_rating: AccountRatingState::default(),
            rating_mutated_video: None,
            account_subs: AccountSubState::default(),
            quality,
            effective_quality: quality,
            audio_lang: None,
            hwdec_on,
            fullscreen: false,
            stream_summary: String::new(),
            video_bitrate: 0,
            audio_bitrate: 0,
            dynamic_range: DynamicRange::Sdr,
            bit_depth: 8,
            volume: 100.0,
            speed: 1.0,
            loudnorm: false,
            loop_enabled: false,
            autoplay_next: false,
            tone_mapping: ToneMapping::Hable,
            interpolation,
            audio_devices,
            selected_audio_device,
            show_stats: diagnostics::stats_env(),
            buffer_profile,
            power_mode,
            quality_user_pinned,
            buffer_user_pinned,
            cached_variants: Vec::new(),
            cached_audio_tracks: Vec::new(),
            net_telemetry: NetTelemetry {
                profile: buffer_profile,
                http_budget_bytes: buffer_profile.budgets().total_http_bytes,
                ..Default::default()
            },
            abr: AbrController::new(),
            abr_max_height: None,
            abr_note: None,
            current_quality_tier: 0,
            rebuffer_count: 0,
            rebuffer_ms: 0,
            rebuffer_started_at: None,
            url_refresh_count: 0,
            quick_recoveries: 0,
            last_recovery_at: None,
            streams_clock_sane: false,
            stream_loaded_at: None,
            neutral_video_load: false,
            last_abr_eval: Instant::now(),
            status_note: None,
            pending_autoplay: None,
            shorts: crate::ui::ShortsSession::default(),
            playback: PlaybackState::default(),
            status: PlaybackStatus::default(),
            last_poll: Instant::now() - Duration::from_secs(1),
            last_scrub_seek: Instant::now() - Duration::from_secs(1),
            fps_window_start: Instant::now(),
            fps_window_frames: 0,
            ui_window_frames: 0,
            render_fps: 0.0,
            ui_fps: 0.0,
            started_at: Instant::now(),
            minimized_since: None,
            thumbs_trimmed: false,
            first_ui_logged: false,
            first_frame_logged: false,
            frame_stats: diagnostics::FrameStats::default(),
            shot_requested: false,
            morph_seed: None,
            exit_morph: None,
            last_origin_card: None,
            first_frame_fade: None,
            pending_thumb_xfade: None,
            fullscreen_seq: 0,
            bench_steps: diagnostics::bench_steps_env(),
            bench_idx: 0,
            bench_pending: None,
            video_size_px: [1280, 720],
            error,
        };
        // Signed-out Home Feed Part A: resolve the content region once at
        // startup (validated manual override > detected system country > safe
        // `US` fallback) and apply it to the InnerTube client. Only signed-out
        // discovery requests consume it; signed-in requests, authentication and
        // the playback resolver keep their exact previous geolocation behaviour.
        let region = crate::api::resolve_region(
            app.global_cfg.content_region.as_deref(),
            crate::api::detect_system_region().as_deref(),
        );
        app.backend.api.set_content_region(&region);
        app.attach_storage(paths, Some(cc.egui_ctx.clone()));
        if let crate::platform::PortableStatus::ReadOnlyFallback { attempted } =
            &app.portable_status
        {
            app.lib.storage_notice = Some(format!(
                "Portable directory '{}' is read-only; fell back to standard per-user storage.",
                attempted.display()
            ));
        }
        if app.safe_mode {
            app.status_note = Some(
                "Safe Mode active: hardware decoding and optional integrations are disabled for this session."
                    .to_owned(),
            );
        } else if app.global_cfg.updates.auto_check && app.global_cfg.updates.is_configured() {
            app.checking_updates = true;
            app.backend.check_updates(
                app.global_cfg.updates.clone(),
                crate::platform::version::APP_VERSION.to_owned(),
                &cc.egui_ctx,
            );
        }
        // Browsing identities: apply the resolved startup identity to the
        // InnerTube session (a stored local selection keeps anonymous
        // browsing even with a connected account; a private launch state
        // overrides everything as usual).
        app.apply_browsing_scope();
        // Fetch account name/avatar after applying the startup browsing scope
        // so the initial scope bump does not invalidate the response epoch.
        if app.backend.api.account().is_some()
            && (app.account_name.is_none() || app.account_avatar.is_none())
        {
            app.backend.refresh_account_name(&cc.egui_ctx);
        }
        app.apply_cli_launch(cli_launch, &cc.egui_ctx);
        app.activate_route(initial, &cc.egui_ctx);
        app
    }

    #[cfg(test)]
    pub(super) fn new_headless() -> Self {
        Self::new_headless_with_cfg(GlobalConfig::default())
    }

    #[cfg(test)]
    pub(super) fn new_headless_with_cfg(global_cfg: GlobalConfig) -> Self {
        Self::new_headless_inner(global_cfg, false)
    }

    #[cfg(test)]
    pub(super) fn new_headless_safe_mode(global_cfg: GlobalConfig) -> Self {
        Self::new_headless_inner(global_cfg, true)
    }

    #[cfg(test)]
    fn new_headless_inner(global_cfg: GlobalConfig, safe_mode: bool) -> Self {
        let backend = Backend::new(None);
        let account_epoch = backend.api.epoch();
        let thumbs = ThumbCache::new(backend.runtime_handle(), backend.api.http.clone());
        let downloads_session = super::downloads::new_downloads_session(&backend, None);
        let initial_profile_id = global_cfg.active_profile_id;
        let private_mode_flag = Arc::new(AtomicBool::new(false));
        let effective_desktop_cfg = effective_desktop_config(&global_cfg.desktop, safe_mode);
        let desktop = DesktopState::new_headless(&effective_desktop_cfg);
        let selected_audio_device = global_cfg.desktop.preferred_audio_device.clone();
        // Browsing identities: resolve the headless identity before the
        // config moves into the app (no connected account in tests unless
        // explicitly installed).
        let headless_identity_pref = global_cfg.browsing_identity;
        let mut app = Self {
            backend,
            mpv: None,
            mpv_init: None,
            thumbs,
            storage: None,
            global_cfg,
            private_mode_flag,
            lib: LibraryState::new(initial_profile_id),
            desktop,
            safe_mode,
            portable_status: crate::platform::PortableStatus::Standard,
            update_status: None,
            checking_updates: false,
            signing_in: false,
            browsing_identity: super::identity::resolve_browsing_identity(
                headless_identity_pref,
                false,
                initial_profile_id,
            ),
            upstream_watch_reported: true,
            account_name: None,
            account_avatar: None,
            account_epoch,
            list_gen: 0,
            watch_gen: 0,
            comments_gen: 0,
            captions_gen: 0,
            history: vec![Route::Feed(BrowseTab::Home)],
            hist_idx: 0,
            search_input: String::new(),
            suggestions: Vec::new(),
            suggestion_request: 0,
            feed_cards: Vec::new(),
            search_cards: Vec::new(),
            feed_note: None,
            loading_list: false,
            discovery: DiscoveryState::default(),
            offline_ui: crate::ui::OfflineUiState::default(),
            guest_feed: GuestFeedState::default(),
            shorts_feed: ShortsFeedState::default(),
            account_playlists: AccountPlaylistsState::default(),
            account_liked: AccountLikedState::default(),
            account_playlist_mutation_in_flight: None,
            #[cfg(test)]
            guest_stub_transports: true,
            downloads: downloads_session,
            watch: None,
            loading_watch: false,
            loading_related: false,
            related_consumed: Default::default(),
            comments: Vec::new(),
            comment_heights: Vec::new(),
            comments_token: None,
            loading_comments: false,
            comments_consumed: Default::default(),
            replies: None,
            reply_request: 0,
            show_full_desc: false,
            caption_track: None,
            caption_tlang: None,
            caption_cues: Vec::new(),
            sponsor_skip: true,
            sponsor_segments: Vec::new(),
            skipped_segments: Vec::new(),
            sponsor_note: None,
            last_sponsor_skip: None,
            sb_undo_span: None,
            ryd_votes: None,
            dearrow_info: None,
            dearrow_show_original: false,
            live_chat_open: false,
            live_chat_messages: Vec::new(),
            live_chat_token: None,
            live_chat_due: None,
            expanded_comments: Default::default(),
            last_ended_stream_epoch: 0,
            account_rating: AccountRatingState::default(),
            rating_mutated_video: None,
            account_subs: AccountSubState::default(),
            quality: QualityMode::Auto,
            effective_quality: QualityMode::Auto,
            audio_lang: None,
            hwdec_on: !safe_mode,
            fullscreen: false,
            stream_summary: String::new(),
            video_bitrate: 0,
            audio_bitrate: 0,
            dynamic_range: DynamicRange::Sdr,
            bit_depth: 8,
            volume: 100.0,
            speed: 1.0,
            loudnorm: false,
            loop_enabled: false,
            autoplay_next: false,
            tone_mapping: ToneMapping::Hable,
            interpolation: false,
            audio_devices: Vec::new(),
            selected_audio_device,
            show_stats: false,
            buffer_profile: BufferProfile::Balanced,
            power_mode: PowerMode::Balanced,
            quality_user_pinned: false,
            buffer_user_pinned: false,
            cached_variants: Vec::new(),
            cached_audio_tracks: Vec::new(),
            net_telemetry: NetTelemetry {
                profile: BufferProfile::Balanced,
                http_budget_bytes: BufferProfile::Balanced.budgets().total_http_bytes,
                ..Default::default()
            },
            abr: AbrController::new(),
            abr_max_height: None,
            abr_note: None,
            current_quality_tier: 0,
            rebuffer_count: 0,
            rebuffer_ms: 0,
            rebuffer_started_at: None,
            url_refresh_count: 0,
            quick_recoveries: 0,
            last_recovery_at: None,
            streams_clock_sane: false,
            stream_loaded_at: None,
            neutral_video_load: false,
            last_abr_eval: Instant::now(),
            status_note: None,
            pending_autoplay: None,
            shorts: crate::ui::ShortsSession::default(),
            playback: PlaybackState::default(),
            status: PlaybackStatus::default(),
            last_poll: Instant::now(),
            last_scrub_seek: Instant::now() - Duration::from_secs(1),
            fps_window_start: Instant::now(),
            fps_window_frames: 0,
            ui_window_frames: 0,
            render_fps: 0.0,
            ui_fps: 0.0,
            started_at: Instant::now(),
            minimized_since: None,
            thumbs_trimmed: false,
            first_ui_logged: false,
            first_frame_logged: false,
            frame_stats: diagnostics::FrameStats::default(),
            shot_requested: false,
            morph_seed: None,
            exit_morph: None,
            last_origin_card: None,
            first_frame_fade: None,
            pending_thumb_xfade: None,
            fullscreen_seq: 0,
            bench_steps: Vec::new(),
            bench_idx: 0,
            bench_pending: None,
            video_size_px: [1280, 720],
            error: None,
        };
        // Browsing identities: apply the resolved headless identity to the
        // InnerTube session (guest apps browse through the Local(profile)
        // anonymous scope — the same contract `YtApp::new` applies at
        // startup; tests that install an account session select the
        // account identity explicitly).
        app.apply_browsing_scope();
        app
    }

    pub(super) fn current_route(&self) -> &Route {
        &self.history[self.hist_idx]
    }

    /// WIN-FP4.5D9-001: Shorts are immersive-only. Leaving `Route::Shorts`
    /// for any non-player route stops the Short instead of letting the
    /// generic loaded-watch presentation dock it in the mini-player.
    /// Player-to-player transitions are left to `activate_route`, which
    /// stops/loads the next video (or keeps the same one).
    fn stop_shorts_playback_when_leaving(&mut self, destination: &Route) {
        if !matches!(self.current_route(), Route::Shorts(_))
            || matches!(
                destination,
                Route::Shorts(_) | Route::Watch(_) | Route::WatchLink(_)
            )
        {
            return;
        }
        self.flush_playback_progress(true);
        if let Some(mpv) = &mut self.mpv {
            mpv.stop();
        }
        self.backend.abort_watch_group();
        self.watch_gen = self.watch_gen.wrapping_add(1);
        self.playback.mark_stop();
        self.status.phase = self.playback.phase;
        self.status.time_pos = 0.0;
        self.status.duration = 0.0;
        self.status.buffered_ranges.clear();
        self.loading_watch = false;
        self.watch = None;
        self.cached_variants.clear();
        self.cached_audio_tracks.clear();
        self.pending_autoplay = None;
        self.shorts.feed_sourced = false;
    }

    pub(super) fn navigate(&mut self, route: Route, ctx: &egui::Context) {
        if self.current_route() == &route {
            return;
        }
        self.stop_shorts_playback_when_leaving(&route);
        self.history.truncate(self.hist_idx + 1);
        if self.history.len() == 64 {
            self.history.remove(0);
        }
        self.history.push(route.clone());
        self.hist_idx = self.history.len() - 1;
        self.activate_route(route, ctx);
    }

    pub(super) fn go_back(&mut self, ctx: &egui::Context) {
        if self.hist_idx > 0 {
            let leaving_normal_watch =
                matches!(self.current_route(), Route::Watch(_) | Route::WatchLink(_));
            let leaving_watch_id = leaving_normal_watch
                .then(|| self.current_route().watch_id().map(str::to_owned))
                .flatten();
            let destination = self.history[self.hist_idx - 1].clone();
            self.stop_shorts_playback_when_leaving(&destination);
            self.hist_idx -= 1;
            let route = self.current_route().clone();
            // FP4.5C: Watch -> original video card (280 ms smoothstep), resolved
            // against the actual visible card rect on the destination browse frame.
            if let Some(vid) = leaving_watch_id
                && route.watch_id().is_none()
                && !self.global_cfg.desktop.reduced_motion
                && let Some((origin_vid, thumb_url, origin_idx)) = self.last_origin_card.clone()
                && origin_vid == vid
                && origin_idx == self.hist_idx
                && let Some((from, start_radius)) = crate::ui::motion::last_surface(ctx)
            {
                self.morph_seed = None;
                self.exit_morph = Some(ExitMorph {
                    from,
                    target: ExitMorphTarget::Card { video_id: vid },
                    thumb_url,
                    start_radius,
                    end_radius: 8.0,
                    top_corners_only: false,
                    started: Instant::now(),
                    duration: crate::ui::MORPH_BACK_CARD_SECS,
                });
            }
            self.activate_route(route, ctx);
        }
    }

    pub(super) fn go_forward(&mut self, ctx: &egui::Context) {
        if self.hist_idx + 1 < self.history.len() {
            let destination = self.history[self.hist_idx + 1].clone();
            self.stop_shorts_playback_when_leaving(&destination);
            self.hist_idx += 1;
            let route = self.current_route().clone();
            self.activate_route(route, ctx);
        }
    }

    /// Keep the top address bar synced to the canonical URL of the Watch video
    /// being presented without triggering search edits or online resolution.
    pub(super) fn set_watch_address_bar(&mut self, video_id: &str) {
        if is_video_id(video_id) {
            self.search_input = format!("https://www.youtube.com/watch?v={video_id}");
        }
    }

    pub(super) fn activate_route(&mut self, route: Route, ctx: &egui::Context) {
        self.error = None;
        self.discovery.deferred_until_snapshot = false;
        self.lib.queue_request = self.lib.queue_request.wrapping_add(1);
        self.lib.private_route = self.lib.private_mode;
        if self.lib.snapshot_ready {
            self.sync_route_privacy();
        }
        let start = route.start_time();
        self.clear_suggestions();
        self.backend.abort_list();
        self.list_gen = self.list_gen.wrapping_add(1);
        self.loading_list = false;
        let is_watch_route = matches!(route, Route::Watch(_) | Route::WatchLink(_));
        match route {
            Route::Feed(_) | Route::Search(_) | Route::Remote(_, _) => {
                self.open_discovery(route, ctx)
            }
            Route::ShortsFeed => self.open_shorts_feed(ctx),
            Route::AccountPlaylists => self.open_account_playlists(ctx),
            Route::AccountLikedVideos => self.open_account_liked(ctx),
            Route::Watch(video_id)
            | Route::WatchLink(VideoLink { id: video_id, .. })
            | Route::Shorts(video_id) => {
                if is_watch_route {
                    self.set_watch_address_bar(&video_id);
                }
                if matches!(self.current_route(), Route::Shorts(_)) {
                    self.shorts.ensure_single(&video_id);
                } else {
                    self.shorts.feed_sourced = false;
                }
                // D1 offline playback fix: a parked local download plan for
                // this video takes precedence — the Watch page presents the
                // downloaded copy entirely from local files (no online
                // stream resolution), even when the same video is already
                // loaded (online-to-offline transition).
                let offline_play = self
                    .downloads
                    .pending_local_play
                    .as_ref()
                    .is_some_and(|p| p.video_id == video_id);
                if !offline_play
                    && self.playback.phase != PlaybackPhase::Error
                    && self
                        .watch
                        .as_ref()
                        .is_some_and(|w| w.streams.video_id == video_id)
                {
                    if let Some(start) = start
                        && self.status.seekable
                        && self.status.duration > 0.0
                    {
                        self.issue_seek_absolute((start as f64).min(self.status.duration));
                    }
                    return;
                }
                self.on_video_switching();
                if let Some(mpv) = &mut self.mpv {
                    mpv.stop();
                }
                self.status.time_pos = 0.0;
                self.status.duration = 0.0;
                self.status.width = 0;
                self.status.height = 0;
                self.status.buffered_ranges.clear();
                self.watch_gen = self.watch_gen.wrapping_add(1);
                self.comments_gen = self.comments_gen.wrapping_add(1);
                self.captions_gen = self.captions_gen.wrapping_add(1);
                self.backend.abort_watch_group();
                // D1 offline playback fix: a fresh watch of a different
                // video supersedes any parked offline plan and the current
                // offline-playback ownership (the online load below takes
                // over; the uri claim in `expected_uri` changes with it).
                if self
                    .downloads
                    .pending_local_play
                    .as_ref()
                    .is_some_and(|p| p.video_id != video_id)
                {
                    self.downloads.pending_local_play = None;
                }
                if !offline_play {
                    self.downloads.active_local_play = None;
                }
                self.loading_watch = true;
                self.loading_related = false;
                self.related_consumed.clear();
                self.watch = None;
                self.cached_variants.clear();
                self.cached_audio_tracks.clear();
                self.comments.clear();
                self.comment_heights.clear();
                self.comments_token = None;
                self.loading_comments = false;
                self.comments_consumed.clear();
                self.hide_replies();
                self.show_full_desc = false;
                self.caption_track = None;
                self.caption_tlang = None;
                self.caption_cues.clear();
                self.audio_lang = self.lib.audio_lang_pref.clone();

                self.sponsor_segments.clear();
                self.skipped_segments.clear();
                self.sponsor_note = None;
                self.last_sponsor_skip = None;
                self.sb_undo_span = None;
                self.ryd_votes = None;
                self.dearrow_info = None;
                self.dearrow_show_original = false;
                self.live_chat_open = false;
                self.live_chat_messages.clear();
                self.live_chat_token = None;
                self.live_chat_due = None;
                self.expanded_comments.clear();
                // FP4.6D: every video switch starts from the honest Unknown
                // rating; the watch response's verified answer (re)initializes
                // it, and an in-flight mutation from the previous video is gone.
                self.account_rating.clear();
                self.status_note = None;
                self.pending_autoplay = None;
                self.first_frame_logged = false;
                self.video_bitrate = 0;
                self.audio_bitrate = 0;
                self.dynamic_range = DynamicRange::Sdr;
                self.bit_depth = 8;
                self.current_quality_tier = 0;
                self.abr.reset_for_video();
                self.abr_max_height = None;
                self.abr_note = None;
                self.rebuffer_count = 0;
                self.rebuffer_ms = 0;
                self.rebuffer_started_at = None;
                self.url_refresh_count = 0;
                self.quick_recoveries = 0;
                self.last_recovery_at = None;
                self.streams_clock_sane = false;
                self.neutral_video_load = false;
                self.playback.begin_resolving();
                self.status.phase = self.playback.phase;
                if offline_play {
                    // D1 offline playback fix: play entirely from local
                    // files — no online stream resolution. The runner
                    // hands the parked plan to the player right after the
                    // lazy `ensure_mpv` (local resume data still syncs
                    // from the local database).
                    self.request_watch_metadata_sync(&video_id, "");
                } else {
                    // FP4.6D: a confirmed rating mutation for this video would
                    // outrank the incoming answer — record that no such mutation
                    // exists yet for the fetch that is starting now.
                    self.rating_mutated_video = None;
                    self.backend.fetch_watch(
                        self.watch_gen,
                        video_id.clone(),
                        self.browsing_cache_meta(),
                        ctx,
                    );
                    self.request_watch_metadata_sync(&video_id, "");
                }
            }
            Route::Queue => {}
            Route::Library(sec) => {
                self.backend.abort_list();
                self.loading_list = false;
                self.lib.offline_notice = None;
                self.on_enter_library_section(sec);
                if sec == crate::ui::LibrarySection::Subscriptions {
                    self.trigger_local_subs_auto_refresh(ctx);
                }
            }
        }
    }

    pub(super) fn reset_account_session_ui(&mut self) {
        if let Some(mpv) = &mut self.mpv {
            mpv.stop();
        }
        self.playback.mark_stop();
        self.status.phase = self.playback.phase;
        self.status.time_pos = 0.0;
        self.status.duration = 0.0;
        self.status.buffered_ranges.clear();
        self.desktop.pip_open = false;
        self.streams_clock_sane = false;
        self.neutral_video_load = false;
        self.watch_gen = self.watch_gen.wrapping_add(1);
        self.comments_gen = self.comments_gen.wrapping_add(1);
        self.captions_gen = self.captions_gen.wrapping_add(1);
        self.loading_watch = false;
        self.loading_related = false;
        self.loading_comments = false;
        self.related_consumed.clear();
        self.watch = None;
        self.cached_variants.clear();
        self.cached_audio_tracks.clear();
        self.comments.clear();
        self.comment_heights.clear();
        self.comments_token = None;
        self.comments_consumed.clear();
        self.hide_replies();
        self.caption_track = None;
        self.caption_tlang = None;
        self.caption_cues.clear();
        // FP4.6D: one account's rating never leaks into another session.
        self.account_rating.clear();
        self.account_subs.clear();
        self.live_chat_open = false;
        self.live_chat_messages.clear();
        self.live_chat_token = None;
        self.live_chat_due = None;
        self.pending_autoplay = None;
        self.feed_note = None;
        self.reset_discovery();
        // Dedicated Shorts feed: account sessions never share content —
        // the session, its in-flight fetch and its pagination state go with
        // the account change.
        self.reset_shorts_feed();
        // Google account library: one account's playlists and liked
        // videos are never shared with another account — the sessions,
        // their in-flight fetches and their pagination state go with the
        // account change.
        self.reset_account_playlists();
        self.reset_account_liked();
        // Account playlist management: the account change settles any pending
        // playlist mutation gate — a stale answer from the previous account
        // never re-arms the new one (it is epoch-rejected below too).
        self.account_playlist_mutation_in_flight = None;
        self.thumbs.clear();
    }

    pub(super) fn sync_watch_caches(&mut self) {
        if let Some(w) = &self.watch {
            self.cached_variants = available_quality_variants(&w.streams);
            self.cached_audio_tracks = available_audio_languages(&w.streams);
        } else {
            self.cached_variants.clear();
            self.cached_audio_tracks.clear();
        }
    }

    pub(super) fn ensure_mpv(&mut self) {
        if self.mpv.is_some() {
            return;
        }
        let Some(init) = self.mpv_init.take() else {
            return;
        };
        let t0 = Instant::now();
        match MpvPlayer::new(
            &init.gl,
            init.proc_loader,
            init.egui_ctx,
            VISIONOS_UA,
            self.backend.runtime_handle(),
            self.backend.api.http.clone(),
        ) {
            Ok(p) => {
                p.set_buffer_profile(self.buffer_profile);
                p.set_volume(self.volume);
                p.set_muted(self.lib.muted_pref);
                p.set_speed(self.speed);
                if let Some(hw) = diagnostics::hwdec_env().filter(|_| !self.safe_mode) {
                    p.set_hwdec(&hw);
                    self.hwdec_on = hw != "no";
                } else if !self.hwdec_on {
                    p.set_hwdec("no");
                }
                if self.interpolation {
                    p.set_interpolation(true);
                }
                p.set_tone_mapping(self.tone_mapping);
                if self.selected_audio_device != "auto" {
                    p.set_audio_device(&self.selected_audio_device);
                }
                p.set_video_enabled(!self.desktop.audio_only);
                self.audio_devices = p.audio_devices();
                self.mpv = Some(p);
                self.ensure_valid_audio_device();
                if diagnostics::trace_enabled() {
                    println!("TRACE_MPV_INIT elapsed_ms={}", t0.elapsed().as_millis());
                }
            }
            Err(e) => self.record_error(AppError::Playback(e)),
        }
    }

    /// FP4.6D: settles a confirmed rating mutation of `video_id` whose target
    /// rating is `to`. The shared state only tracks the currently open video:
    /// the confirmed result is adopted when this video is still what the app
    /// is watching (route or loaded watch), so a navigation in between never
    /// leaks one video's rating onto another. The displayed like-count text
    /// adjusts by the honest delta of the recorded *known* from-state — an
    /// unknown from-state never fabricates a count (and abbreviated count
    /// texts stay unchanged, never invented into exact numbers).
    pub(super) fn settle_rating_mutation(
        &mut self,
        video_id: Option<&str>,
        to: crate::api::AccountRating,
    ) {
        let Some(vid) = video_id.filter(|id| crate::api::is_video_id(id)) else {
            self.account_rating.clear_pending();
            return;
        };
        let from = self.account_rating.pending_from(vid);
        // A confirmed rating mutation outranks any watch answer fetched before
        // it for this video (recorded so the arriving answer is dropped).
        self.rating_mutated_video = Some(vid.to_owned());
        let still_current = self.current_route().watch_id() == Some(vid)
            || self
                .watch
                .as_ref()
                .is_some_and(|w| w.streams.video_id == vid);
        if !still_current {
            // The mutation confirmed upstream, but another video is open now —
            // the shared state stays with the open video's own answers.
            self.account_rating.clear_pending();
            return;
        }
        // Success confirms the mutation's target immediately.
        self.account_rating.confirm_for(vid, to);
        self.account_rating.clear_pending();
        if let Some(from) = from {
            let delta = account_rating_like_count_delta(from, to);
            if delta != 0
                && let Some(watch) = self.watch.as_mut()
                && watch.streams.video_id == vid
            {
                watch.details.likes =
                    crate::api::adjust_like_count_text(&watch.details.likes, delta);
            }
        }
    }

    pub(super) fn fetch_sponsor_for_current(&self, ctx: &egui::Context) {
        // D4B.3: the eligibility gate is extracted (below) so the exact
        // condition the dispatch consumes is unit-testable; segment
        // fetching, skip preferences and the SponsorBlock UI are unchanged.
        if let Some(id) = self.current_route().watch_id()
            && let Some(watch) = self.watch.as_ref()
            && sponsor_block_fetch_eligible(
                self.sponsor_skip,
                self.lib.snapshot_ready,
                self.lib.private_mode,
                self.lib.private_route,
                &watch.streams,
            )
            && !self
                .lib
                .sb_excluded_channels
                .iter()
                .any(|c| c == &watch.details.channel_id)
        {
            let cats = parse_sb_categories(&self.lib.sb_categories);
            self.backend
                .fetch_sponsor_segments_cfg(self.watch_gen, id.to_owned(), cats, ctx);
        }
    }

    pub(super) fn fetch_enrichments_for_current(&self, ctx: &egui::Context) {
        if self.safe_mode || self.lib.private_mode || self.lib.private_route {
            return;
        }
        let Some(w) = &self.watch else {
            return;
        };
        let id = w.streams.video_id.clone();
        if self.lib.ryd_enabled {
            self.backend
                .fetch_ryd_votes(self.watch_gen, id.clone(), ctx);
        }
        if self.lib.dearrow_enabled {
            self.backend.fetch_dearrow(self.watch_gen, id, ctx);
        }
    }

    pub(super) fn step_chapter(&mut self, forward: bool) {
        let Some(w) = &self.watch else {
            return;
        };
        if w.details.chapters.is_empty() || !self.status.seekable || !seek_kind_allowed(&w.streams)
        {
            return;
        }
        let pos = self.status.time_pos;
        let cur_idx = w
            .details
            .chapters
            .iter()
            .rposition(|ch| ch.secs <= pos + 0.5)
            .unwrap_or(0);
        let target_idx = if forward {
            (cur_idx + 1).min(w.details.chapters.len() - 1)
        } else if pos - w.details.chapters[cur_idx].secs > 3.0 {
            cur_idx
        } else {
            cur_idx.saturating_sub(1)
        };
        if let Some(ch) = w.details.chapters.get(target_idx)
            && seek_target_allowed(
                &w.streams,
                self.status.seekable,
                &self.status.buffered_ranges,
                ch.secs,
            )
        {
            self.issue_seek_mode(ch.secs, true);
        }
    }

    pub(super) fn issue_seek_mode(&mut self, secs: f64, exact: bool) {
        if !secs.is_finite() {
            return;
        }
        let clamped = secs.max(0.0);
        let origin = self.status.time_pos;
        self.playback.note_seek_requested(clamped, origin, exact);
        if let Some(mpv) = self.mpv.as_mut() {
            mpv.seek_mode(clamped, exact);
        }
        self.status.phase = self.playback.phase;
    }

    pub(super) fn issue_seek_absolute(&mut self, secs: f64) {
        self.issue_seek_mode(secs, true);
    }

    pub(super) fn issue_seek_relative(&mut self, delta: f64) {
        if !delta.is_finite() {
            return;
        }
        let mut target = (self.status.time_pos + delta).max(0.0);
        if self.status.duration > 0.0 {
            target = target.min(self.status.duration);
        }
        let origin = self.status.time_pos;
        self.playback.note_seek_requested(target, origin, false);
        if let Some(mpv) = self.mpv.as_mut() {
            mpv.seek_relative(delta);
        }
        self.status.phase = self.playback.phase;
    }

    pub(super) fn fetch_more_related(&mut self, ctx: &egui::Context) {
        if !self.loading_related
            && let Some(token) = self
                .watch
                .as_ref()
                .and_then(|watch| watch.details.related_token.clone())
        {
            self.loading_related = true;
            self.backend.fetch_related(self.watch_gen, token, ctx);
        }
    }

    pub(super) fn fetch_more_comments(&mut self, ctx: &egui::Context) {
        if self.loading_comments {
            return;
        }
        let Some(token) = self.comments_token.clone() else {
            return;
        };
        let Some(vid) = self.watch.as_ref().map(|w| w.streams.video_id.clone()) else {
            return;
        };
        self.comments_gen = self.comments_gen.wrapping_add(1);
        self.loading_comments = true;
        self.backend
            .fetch_comments(self.comments_gen, vid, token, None, ctx);
    }

    pub(super) fn hide_replies(&mut self) {
        self.reply_request = self.reply_request.wrapping_add(1);
        self.replies = None;
        self.comment_heights.clear();
    }

    pub(super) fn fetch_replies(&mut self, parent: String, token: String, ctx: &egui::Context) {
        let Some(video_id) = self
            .watch
            .as_ref()
            .map(|watch| watch.streams.video_id.clone())
        else {
            return;
        };
        let thread = self.replies.get_or_insert_with(Replies::default);
        if thread.parent != parent {
            *thread = Replies {
                parent: parent.clone(),
                ..Replies::default()
            };
        }
        if thread.loading || thread.consumed.contains(&token) {
            return;
        }
        thread.continuation = Some(token.clone());
        thread.loading = true;
        self.reply_request = self.reply_request.wrapping_add(1);
        self.comment_heights.clear();
        self.backend
            .fetch_comments(self.reply_request, video_id, token, Some(parent), ctx);
    }

    pub(super) fn sort_comments(&mut self, token: String, ctx: &egui::Context) {
        let Some(vid) = self.watch.as_ref().map(|w| w.streams.video_id.clone()) else {
            return;
        };
        self.comments.clear();
        self.comment_heights.clear();
        self.comments_consumed.clear();
        self.hide_replies();
        if let Some(w) = &mut self.watch {
            for opt in &mut w.details.comment_sorts {
                opt.selected = opt.token == token;
            }
        }
        self.comments_token = Some(token.clone());
        self.comments_gen = self.comments_gen.wrapping_add(1);
        self.loading_comments = true;
        self.backend
            .fetch_comments(self.comments_gen, vid, token, None, ctx);
    }

    pub(super) fn preferred_caption_index(
        &self,
        captions: &[crate::api::CaptionTrack],
    ) -> Option<usize> {
        if captions.is_empty() {
            return None;
        }
        if let Some(pref) = self.lib.caption_lang_pref.as_deref() {
            if let Some(idx) = captions
                .iter()
                .position(|c| c.lang.eq_ignore_ascii_case(pref))
            {
                return Some(idx);
            }
            let base = pref.split(['-', '_']).next().unwrap_or(pref);
            if let Some(idx) = captions.iter().position(|c| {
                c.lang
                    .split(['-', '_'])
                    .next()
                    .is_some_and(|l| l.eq_ignore_ascii_case(base))
            }) {
                return Some(idx);
            }
        }
        Some(0)
    }

    pub(super) fn auto_select_caption(&mut self, ctx: &egui::Context) {
        let Some(idx) = self
            .watch
            .as_ref()
            .and_then(|w| self.preferred_caption_index(&w.streams.captions))
        else {
            return;
        };
        let saved_lang = self.lib.caption_lang_pref.clone();
        self.select_caption_translated(Some(idx), None, ctx);
        if saved_lang.is_some() {
            self.lib.caption_lang_pref = saved_lang;
        }
    }

    pub(super) fn select_caption(&mut self, choice: Option<usize>, ctx: &egui::Context) {
        self.select_caption_translated(choice, None, ctx);
    }

    pub(super) fn select_caption_translated(
        &mut self,
        choice: Option<usize>,
        tlang: Option<String>,
        ctx: &egui::Context,
    ) {
        self.captions_gen = self.captions_gen.wrapping_add(1);
        self.caption_track = choice;
        self.caption_tlang = choice.and(tlang);
        self.lib.captions_enabled_pref = choice.is_some();
        self.caption_cues.clear();
        let Some(idx) = choice else {
            self.backend.abort_captions();
            return;
        };
        let Some(w) = &self.watch else {
            return;
        };
        let Some(track) = w.streams.captions.get(idx) else {
            return;
        };
        self.lib.caption_lang_pref = Some(track.lang.clone());
        self.backend.fetch_captions_translated(
            self.captions_gen,
            w.streams.video_id.clone(),
            idx,
            track.base_url.clone(),
            self.caption_tlang.clone(),
            ctx,
        );
    }

    pub(super) fn is_current_route_short(&self) -> bool {
        matches!(
            self.current_route(),
            Route::Shorts(_)
                | Route::ShortsFeed
                | Route::WatchLink(VideoLink { is_short: true, .. })
        )
    }

    pub(super) fn default_quality_for_current_route(&self) -> QualityMode {
        if diagnostics::quality_env_set() {
            diagnostics::initial_quality_env()
        } else if self.is_current_route_short() {
            self.lib.shorts_quality_pref.into()
        } else {
            self.lib.normal_quality_pref.into()
        }
    }

    pub(super) fn load_stream_quality(
        &mut self,
        mode: QualityMode,
        seek_pos: Option<f64>,
        is_quality_switch: bool,
        is_recovery: bool,
    ) -> bool {
        let prev_quality = self.quality;
        self.status_note = None;
        if self.watch.is_none() {
            self.quality = mode;
            self.effective_quality = mode;
            return false;
        }
        // WIN-FP4-LIVE-001: strictly an active broadcast (`is_active_live`, not the legacy
        // `is_live` which also covers the archive VOD of a finished stream).
        let live_play = self
            .watch
            .as_ref()
            .is_some_and(|w| w.streams.is_active_live);
        // WIN-FP4-LIVE-001: live streams never restore an absolute position — the live
        // window moves ahead, so a recorded position can be stale (outside the available
        // window) by the time the reload lands. A live recovery always reopens at the live
        // edge; a live quality switch keeps its position only while it is still inside the
        // currently buffered window.
        let seek_pos = if live_play {
            live_window_seek(seek_pos, &self.status.buffered_ranges, is_recovery)
        } else if is_recovery {
            // WIN-FP1-001: a recovery reload must not clobber a newer pending user seek with
            // the stale position captured when the failure was scheduled (pending target wins).
            crate::mpv::state::recovery_restore_position(
                self.mpv
                    .as_ref()
                    .and_then(|m| m.pending_seek_target())
                    .or_else(|| self.playback.pending_seek.map(|p| p.target)),
                seek_pos,
                self.status.time_pos,
            )
        } else {
            seek_pos
        };
        if !is_recovery
            && self.streams_clock_sane
            && crate::streams::resolver::now_unix_secs().is_some_and(|now| {
                self.watch.as_ref().is_some_and(|w| {
                    crate::streams::resolver::streams_expiring_soon(&w.streams, now, 60)
                })
            })
            && !self.playback.recovery_in_flight
            && self.playback.recovery_attempts < crate::mpv::state::MAX_RECOVERIES
        {
            // WIN-FP4-LIVE-001: a live URL refresh keeps the live-edge policy (no stale
            // restore position); `begin_recovery(0.0)` records no recovery position.
            let resume_pos = if live_play {
                0.0
            } else {
                seek_pos
                    .or(self.playback.recovery_pos)
                    .unwrap_or(self.status.time_pos)
            };
            if self.playback.begin_recovery(resume_pos).is_some() {
                self.playback.recovery_due = Some(Instant::now());
                self.status.phase = self.playback.phase;
                return true;
            }
        }
        self.ensure_mpv();
        let Some(w) = &self.watch else {
            return false;
        };
        // FP4.6B: a genuinely fresh load (new video or replay) begins a new upstream
        // watch-history report session; recovery reloads and quality switches of the
        // same video keep the already-reported latch armed as consumed.
        if !is_quality_switch && !is_recovery {
            self.upstream_watch_reported = false;
        }
        let raw_s = &w.streams;
        let filtered_streams;
        let codec_env = diagnostics::codec_filter_env();
        let abr_cap = if mode == QualityMode::Auto {
            self.abr_max_height
        } else {
            None
        };
        let s = if codec_env.is_some() || abr_cap.is_some() {
            let mut copy = raw_s.clone();
            if let Some(wanted_codec) = codec_env {
                copy.videos
                    .retain(|v| v.codec.eq_ignore_ascii_case(wanted_codec));
            }
            if let Some(cap) = abr_cap
                && copy.videos.iter().any(|v| v.quality_tier <= cap)
            {
                copy.videos.retain(|v| v.quality_tier <= cap);
            }
            filtered_streams = copy;
            &filtered_streams
        } else {
            raw_s
        };
        // FP4.2: a manual quality preference carried over from a previous video
        // must not block a newly opened video or automatic recovery reload that
        // cannot satisfy it (e.g. a 1080p/720p-max Short hitting URL refresh,
        // CDN 403 recovery, or lower-resolution client failover). Fall back to
        // the closest variant within the preferred limit, keep the stored
        // preference for later videos that support it, and surface the actual
        // selection. Only explicit in-video requests (`is_quality_switch`) keep
        // the strict WIN-FP1-006 error handling.
        let requested_mode = mode;
        let mut fallback_note = None;
        let mode =
            if !is_quality_switch && let Some(fallback) = manual_fallback_mode(s, requested_mode) {
                fallback_note = Some(format!(
                    "{} unavailable on this video; playing {}",
                    requested_mode.label(),
                    fallback.label()
                ));
                fallback
            } else {
                requested_mode
            };
        let hw = if self.hwdec_on {
            HwProfile::HwSupported
        } else {
            HwProfile::SoftwareOnly
        };
        // D4B.1 (playbook/DVR pass): transport selection keys on the
        // broadcast classification, not legacy `is_live` — an archived
        // broadcast (isLiveContent history only) takes the finite
        // `ytchunk://` path like an ordinary video.
        let is_live = chunk_bypassed(s);
        let audio = pick_audio_for_policy(s, mode, self.audio_lang.as_deref());
        let audio_bps = audio.map_or(0, |a| a.bitrate);

        enum PlannedStream {
            AudioOnly {
                summary: String,
                audio_bitrate: u64,
                url: String,
                size: Option<u64>,
                bitrate: u64,
                is_live: bool,
            },
            Av {
                summary: String,
                video_bitrate: u64,
                audio_bitrate: u64,
                dynamic_range: DynamicRange,
                bit_depth: u8,
                /// FP4.7: advertised quality tier of the selected stream.
                tier: u64,
                video_url: String,
                video_size: Option<u64>,
                audio_url: Option<String>,
                audio_size: Option<u64>,
                is_live: bool,
            },
        }

        let plan: Result<PlannedStream, String> = if self.desktop.audio_only {
            // WIN-FP4-LIVE-001: an active broadcast's progressive audio URL is also a
            // resolve-time snapshot of the live window; prefer the live HLS manifest
            // (vid=no keeps it audio-only) whenever one exists.
            if crate::streams::quality::live_uses_hls(s)
                && let Some(hls) = s.hls_manifest_url.as_deref()
            {
                Ok(PlannedStream::AudioOnly {
                    summary: "Audio-Only Live HLS".to_owned(),
                    audio_bitrate: 0,
                    url: hls.to_owned(),
                    size: None,
                    bitrate: 0,
                    is_live: true,
                })
            } else {
                match audio {
                    Some(a) => Ok(PlannedStream::AudioOnly {
                        summary: format!("Audio-Only {} kbps", a.bitrate / 1000),
                        audio_bitrate: a.bitrate,
                        url: a.url.clone(),
                        size: a.content_length,
                        bitrate: a.bitrate,
                        is_live,
                    }),
                    None => match s.hls_manifest_url.as_deref() {
                        Some(hls) => Ok(PlannedStream::AudioOnly {
                            summary: "Audio-Only HLS".to_owned(),
                            audio_bitrate: 0,
                            url: hls.to_owned(),
                            size: None,
                            bitrate: 0,
                            is_live: true,
                        }),
                        None => Err("no playable audio stream found".to_owned()),
                    },
                }
            }
        } else {
            match mode {
                QualityMode::Hls => match s.hls_manifest_url.as_deref() {
                    Some(hls) => Ok(PlannedStream::Av {
                        summary: "HLS stream".to_owned(),
                        video_bitrate: 0,
                        audio_bitrate: 0,
                        dynamic_range: DynamicRange::Sdr,
                        bit_depth: 8,
                        tier: 0,
                        video_url: hls.to_owned(),
                        video_size: None,
                        audio_url: None,
                        audio_size: None,
                        is_live: true,
                    }),
                    None => Err("no HLS manifest on this video".to_owned()),
                },
                // WIN-FP4-LIVE-001: for an active broadcast, every progressive adaptive URL
                // is a finite snapshot of the DVR window at resolve time — mpv reaches that
                // snapshot's end seconds after load and fires EOF (the Windows symptom: live
                // playback "ended" every few seconds). The live HLS manifest is the only
                // format whose playlist keeps advancing with the broadcast, so prefer it for
                // every quality mode while the broadcast is active.
                _ if crate::streams::quality::live_uses_hls(s) => {
                    let hls = s.hls_manifest_url.as_deref().unwrap_or_default();
                    Ok(PlannedStream::Av {
                        summary: "Live HLS stream".to_owned(),
                        video_bitrate: 0,
                        audio_bitrate: 0,
                        dynamic_range: DynamicRange::Sdr,
                        bit_depth: 8,
                        tier: 0,
                        video_url: hls.to_owned(),
                        video_size: None,
                        audio_url: None,
                        audio_size: None,
                        is_live: true,
                    })
                }
                _ => match pick_video_for_mode(s, mode, hw) {
                    Ok(Some(v)) => Ok(PlannedStream::Av {
                        // FP4.7: advertise the tier (a 2:1 1080p stream reports
                        // 1080p, not its physical 960 height).
                        summary: format!("{} {}p{}", v.codec, v.quality_tier, v.fps),
                        video_bitrate: v.bitrate,
                        audio_bitrate: audio_bps,
                        dynamic_range: v.dynamic_range,
                        bit_depth: v.bit_depth,
                        tier: v.quality_tier,
                        video_url: v.url.clone(),
                        video_size: v.content_length,
                        audio_url: audio.map(|a| a.url.clone()),
                        audio_size: audio.and_then(|a| a.content_length),
                        is_live,
                    }),
                    Ok(None) => match s.hls_manifest_url.as_deref() {
                        Some(hls) => Ok(PlannedStream::Av {
                            summary: "HLS stream".to_owned(),
                            video_bitrate: 0,
                            audio_bitrate: 0,
                            dynamic_range: DynamicRange::Sdr,
                            bit_depth: 8,
                            tier: 0,
                            video_url: hls.to_owned(),
                            video_size: None,
                            audio_url: None,
                            audio_size: None,
                            is_live: true,
                        }),
                        None => Err("no playable video stream found".to_owned()),
                    },
                    Err(e) => Err(e),
                },
            }
        };

        let playback_ua = s.playback_ua.clone();
        let loop_file = self.effective_loop_file();
        let result: Result<(String, u64), String> = match plan {
            Ok(planned) => {
                let Some(mpv) = &mut self.mpv else {
                    self.quality = requested_mode;
                    self.effective_quality = mode;
                    self.status_note = fallback_note;
                    // WIN-FP4-LIVE-001: the headless/no-player path records the same live
                    // classification the real load records so supervisor decisions match.
                    self.playback.live_stream = live_play;
                    // FP4.7: mirror the planned stream's advertised tier and summary
                    // exactly as the real load records them, so headless supervisor
                    // decisions and tests see the same classification.
                    match &planned {
                        PlannedStream::Av { summary, tier, .. } => {
                            self.stream_summary = summary.clone();
                            self.current_quality_tier = *tier;
                        }
                        PlannedStream::AudioOnly { summary, .. } => {
                            self.stream_summary = summary.clone();
                            self.current_quality_tier = 0;
                        }
                    }
                    // FP4.4 (headless/no player): mirror the recorded open position for the
                    // restore bookkeeping exactly as the real load path does.
                    self.stream_loaded_at =
                        crate::mpv::player::MpvPlayer::effective_start_pos(seek_pos);
                    return true;
                };
                mpv.set_user_agent(&playback_ua);
                mpv.set_buffer_profile(self.buffer_profile);
                mpv.set_loop_file(loop_file);
                mpv.set_volume(self.volume);
                mpv.set_speed(self.speed);
                mpv.set_loudnorm(self.loudnorm);
                match planned {
                    PlannedStream::AudioOnly {
                        summary,
                        audio_bitrate,
                        url,
                        size,
                        bitrate,
                        is_live,
                    } => {
                        let res = mpv.load_audio_only(
                            &url,
                            size,
                            bitrate,
                            is_live,
                            seek_pos,
                            is_recovery || is_quality_switch,
                        );
                        if res.is_ok() {
                            self.stream_summary = summary;
                            self.video_bitrate = 0;
                            self.audio_bitrate = audio_bitrate;
                            self.dynamic_range = DynamicRange::Sdr;
                            self.bit_depth = 8;
                            self.current_quality_tier = 0;
                            // FP4.5A.1: record where audio-only opened so post-load restore
                            // matches the video path and avoids a redundant confirm seek.
                            self.stream_loaded_at =
                                crate::mpv::player::MpvPlayer::effective_start_pos(seek_pos);
                        }
                        res
                    }
                    PlannedStream::Av {
                        summary,
                        video_bitrate,
                        audio_bitrate,
                        dynamic_range,
                        bit_depth,
                        tier,
                        video_url,
                        video_size,
                        audio_url,
                        audio_size,
                        is_live,
                    } => {
                        // FP4.1: open at the intended position (restore target / quality
                        // switch keep-pos / URL start) and retain the last valid frame
                        // across a recovery reload of the same video.
                        // FP4.4 (quality-switch interruption): a same-video quality switch
                        // also retains the last valid frame and keeps the timeline
                        // presentation, so the viewport briefly freezes on the old quality
                        // at the current position instead of tearing down to the loading
                        // thumbnail with the clock reset to 0:00. Only a genuinely new
                        // video resets both.
                        let res = mpv.load(
                            &video_url,
                            video_size,
                            video_bitrate,
                            audio_url.as_deref(),
                            audio_size,
                            audio_bitrate,
                            is_live,
                            seek_pos,
                            is_recovery || is_quality_switch,
                            is_quality_switch,
                        );
                        if res.is_ok() {
                            self.stream_summary = summary;
                            self.video_bitrate = video_bitrate;
                            self.audio_bitrate = audio_bitrate;
                            self.dynamic_range = dynamic_range;
                            self.bit_depth = bit_depth;
                            self.current_quality_tier = tier;
                            // FP4.4: record where this stream was actually opened so the
                            // post-load restore can skip a redundant confirm seek
                            // (mpv::state::restore_seek_skippable).
                            self.stream_loaded_at =
                                crate::mpv::player::MpvPlayer::effective_start_pos(seek_pos);
                        }
                        res
                    }
                }
            }
            Err(e) => Err(e),
        };

        match result {
            Ok((uri, stream_epoch)) => {
                self.quality = requested_mode;
                self.effective_quality = mode;
                self.status_note = fallback_note;
                self.error = None;
                let restore = PendingRestore {
                    seek_pos,
                    paused: self.playback.user_paused,
                };
                // WIN-FP4-LIVE-001: classify the stream being loaded as an active live
                // broadcast so EOF is treated as a temporary interruption, not completion.
                self.playback.live_stream = live_play;
                self.playback.begin_load(
                    uri,
                    stream_epoch,
                    restore,
                    is_quality_switch,
                    is_recovery,
                );
                self.status.phase = self.playback.phase;
                true
            }
            Err(e) => {
                if is_quality_switch
                    && !matches!(
                        self.playback.phase,
                        PlaybackPhase::Idle | PlaybackPhase::Loading | PlaybackPhase::Error
                    )
                {
                    self.quality = prev_quality;
                    self.effective_quality = prev_quality;
                    self.status_note = Some(e);
                } else if self.mpv.is_some() {
                    self.quality = requested_mode;
                    self.effective_quality = requested_mode;
                    self.playback.mark_error();
                    self.status.phase = self.playback.phase;
                    self.record_error(AppError::Playback(e));
                } else {
                    self.quality = requested_mode;
                    self.effective_quality = requested_mode;
                }
                false
            }
        }
    }

    pub(super) fn record_error(&mut self, err: AppError) {
        if matches!(err, AppError::Cancelled) {
            return;
        }
        if diagnostics::trace_enabled() && !self.lib.private_mode {
            eprintln!("[yt-rs error] {err}");
        }
        if (self.minimized_since.is_some() || self.desktop.hidden_to_tray) && !self.lib.private_mode
        {
            let msg = err.user_message();
            if !msg.is_empty() {
                let _ = self.desktop.bridge.notify(
                    "yt-rs Playback Error",
                    &msg,
                    "",
                    NotificationCategory::BackgroundError,
                    &self.global_cfg.desktop,
                    self.lib.private_mode,
                );
            }
        }
        self.error = Some(err);
    }

    pub(super) fn try_schedule_recovery(&mut self, reason: String) {
        // D1 offline playback fix: a local-file playback failure is never
        // recovered by re-resolving online streams — the offline session
        // has no online source, so report it honestly instead of arming
        // the online recovery pipeline.
        if self.offline_playback_active() {
            self.playback.mark_error();
            self.status.phase = self.playback.phase;
            self.record_error(AppError::Playback(reason));
            return;
        }
        let now = Instant::now();
        if self
            .last_recovery_at
            .is_some_and(|t| now.duration_since(t) >= Duration::from_secs(20))
        {
            self.quick_recoveries = 0;
        }
        self.last_recovery_at = Some(now);
        self.quick_recoveries = self.quick_recoveries.saturating_add(1);
        // WIN-FP1-001: pending seek (active target) wins over stale recovery_pos or time_pos.
        let resume_pos = self.playback.effective_recovery_pos(self.status.time_pos);
        if self.quick_recoveries > crate::mpv::state::MAX_RECOVERIES
            || self.watch.is_none()
            || self.playback.begin_recovery(resume_pos).is_none()
        {
            self.playback.mark_error();
            self.status.phase = self.playback.phase;
            self.record_error(AppError::Playback(reason));
        } else {
            // For non-403 connection outages (e.g. fast TCP refusal windows), space retries
            // so MAX_RECOVERIES (3) spans the observed ~13s CDN blackout: 400ms + 3.5s +
            // 8.5s plus per-attempt refresh latency (~13.5s+) instead of exhausting inside
            // it and erroring at the stale failure position (WIN-FP1-001). Retry limits
            // stay bounded at 3; only the schedule changes.
            if !reason.contains("403") {
                let delay = match self.playback.recovery_attempts {
                    2 => Some(Duration::from_millis(3500)),
                    3 => Some(Duration::from_millis(8500)),
                    _ => None,
                };
                if let Some(d) = delay {
                    self.playback.recovery_due = Some(now + d);
                }
            }
            if diagnostics::trace_enabled() {
                let clean = crate::error::sanitize_log_text(&reason, 120);
                println!(
                    "TRACE_RECOVERY attempt={}/{} target={:.2} paused={} reason={clean}",
                    self.playback.recovery_attempts,
                    crate::mpv::state::MAX_RECOVERIES,
                    resume_pos,
                    self.playback.user_paused
                );
            }
            self.error = None;
            self.status.phase = self.playback.phase;
        }
    }

    /// WIN-FP4-LIVE-001: bounded recovery for an active live broadcast. Mirrors
    /// [`Self::try_schedule_recovery`] (same quick-retry budget and backoff cadence) with two
    /// live-specific differences: no restore position is recorded (`begin_recovery(0.0)` —
    /// the live window moved ahead, so the reload must reopen at the live edge), and the
    /// honest exhaustion error names the live-stream condition. The runner's existing
    /// recovery pipeline resolves fresh stream information and reloads the same stream.
    pub(super) fn try_schedule_live_recovery(&mut self, reason: String) {
        // D1 offline playback fix: offline downloads are never live and
        // never re-resolve online (guard shared with
        // `try_schedule_recovery`).
        if self.offline_playback_active() {
            self.playback.mark_error();
            self.status.phase = self.playback.phase;
            self.record_error(AppError::Playback(reason));
            return;
        }
        // Duplicate EOF signals for the same interruption (EofReached + EndFile for one
        // latch, or a second EOF while the reload is already pending) must not burn the
        // bounded budget: one live recovery cycle per interruption.
        if self.playback.recovery_in_flight
            || (self.playback.recovering && self.playback.recovery_due.is_some())
        {
            return;
        }
        let now = Instant::now();
        if self
            .last_recovery_at
            .is_some_and(|t| now.duration_since(t) >= Duration::from_secs(20))
        {
            self.quick_recoveries = 0;
        }
        self.last_recovery_at = Some(now);
        self.quick_recoveries = self.quick_recoveries.saturating_add(1);
        if self.quick_recoveries > crate::mpv::state::MAX_RECOVERIES
            || self.watch.is_none()
            || self.playback.begin_recovery(0.0).is_none()
        {
            // Recovery exhausted: honest error, no autoplay. The watch-page error surface
            // keeps the Retry action, so the user can re-attempt the same live stream.
            self.playback.mark_error();
            self.status.phase = self.playback.phase;
            let budget = crate::mpv::state::MAX_RECOVERIES;
            self.record_error(AppError::Playback(format!(
                "live stream recovery exhausted after {budget} attempts — {reason}"
            )));
        } else {
            self.error = None;
            self.status.phase = self.playback.phase;
        }
    }

    /// WIN-FP4-LIVE-001: extracted VOD completion flow (flush progress, repeat/loop, then
    /// queue/related autoplay per the stored policy). Byte-identical to the previous inline
    /// `EndedEof` body; reused for a live broadcast whose recovery resolution confirms the
    /// broadcast has ended (that EOF is a confirmed completion, not a temporary one).
    pub(super) fn effective_loop_file(&self) -> bool {
        if matches!(self.current_route(), Route::Shorts(_)) {
            self.shorts.local_loop
        } else {
            self.loop_enabled
        }
    }

    pub(super) fn complete_playback_eof(&mut self) {
        if self.last_ended_stream_epoch != self.playback.stream_epoch {
            self.last_ended_stream_epoch = self.playback.stream_epoch;
            self.flush_playback_progress(true);
            if matches!(self.current_route(), Route::Shorts(_)) {
                if self.shorts.local_loop {
                    self.issue_seek_absolute(0.0);
                    if let Some(mpv) = self.mpv.as_mut() {
                        mpv.set_paused(false);
                    }
                }
            } else if self.lib.repeat_mode == RepeatMode::One || self.loop_enabled {
                self.issue_seek_absolute(0.0);
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.set_paused(false);
                }
            } else {
                let use_queue = matches!(
                    self.lib.autoplay_policy,
                    AutoplayPolicy::QueueOrPlaylist | AutoplayPolicy::QueueThenRelated
                ) && self.lib.autoplay_queue;
                let use_related = matches!(
                    self.lib.autoplay_policy,
                    AutoplayPolicy::Related | AutoplayPolicy::QueueThenRelated
                ) || (self.autoplay_next
                    && self.lib.autoplay_policy != AutoplayPolicy::Off);
                if use_queue && let Some(next_q) = self.next_queue_video() {
                    self.pending_autoplay = Some(next_q);
                } else if use_related {
                    self.pending_autoplay = self.watch.as_ref().and_then(|w| {
                        w.details
                            .related
                            .iter()
                            .find(|c| {
                                !c.unavailable
                                    && self.lib.card_visible(c)
                                    && !self.lib.unavailable_skipped.contains(&c.id)
                            })
                            .map(|c| c.id.clone())
                    });
                }
            }
        }
    }

    pub(super) fn refresh_net_telemetry(&mut self) {
        if let Some(mpv) = &self.mpv {
            self.net_telemetry = mpv.net_telemetry();
        } else {
            self.net_telemetry.profile = self.buffer_profile;
            self.net_telemetry.http_budget_bytes = self.buffer_profile.budgets().total_http_bytes;
        }
        self.net_telemetry.url_refresh_count = self.url_refresh_count;
        self.net_telemetry.rebuffer_count = self.rebuffer_count;
        let live_rebuf = self
            .rebuffer_started_at
            .map_or(0, |t0| t0.elapsed().as_millis() as u64);
        self.net_telemetry.rebuffer_ms = self.rebuffer_ms.saturating_add(live_rebuf);
    }

    pub(super) fn evaluate_abr(&mut self, now: Instant) {
        if now.duration_since(self.last_abr_eval) < Duration::from_secs(1) {
            return;
        }
        self.last_abr_eval = now;
        let Some(w) = &self.watch else {
            return;
        };
        // FP4.4: `Recovering` is a transient same-video reload state, not a user halt.
        // Feed it to the controller as `recovery_hold` (hold decisions, retain the
        // starvation window) instead of folding it into `paused` (which resets it), so
        // sustained poor connectivity that fails reads and loops recoveries still
        // downgrades once the reload completes.
        let phase = self.playback.phase;
        let recovery_hold = phase == PlaybackPhase::Recovering;
        let inputs = AbrInputs {
            mode: self.quality,
            // D4B.3: ABR eligibility keys on confirmed finite media (an
            // archived broadcast participates like an ordinary finite video);
            // an active/upcoming/ambiguous broadcast stays ineligible. The
            // legacy `streams.is_live` (historical `isLiveContent`) must not
            // be passed here — it suppresses adaptation for the whole finite
            // lifetime of an archived VOD. The ABR algorithm, thresholds,
            // quality tiers, manual selection and recovery strategies in
            // `streams::abr` are unchanged.
            is_live: !is_finite_media(&w.streams),
            paused: self.playback.user_paused
                || self.status.paused
                || !matches!(
                    phase,
                    PlaybackPhase::Playing | PlaybackPhase::Buffering | PlaybackPhase::Recovering
                ),
            recovery_hold,
            hw: if self.hwdec_on {
                HwProfile::HwSupported
            } else {
                HwProfile::SoftwareOnly
            },
            current_height: self.current_quality_tier,
            current_media_bps: self.video_bitrate.saturating_add(self.audio_bitrate),
            audio_bps: self.audio_bitrate,
            est_bps: self.net_telemetry.est_bps,
            speed: self.speed,
            cache_secs: self.status.cache_secs,
            rebuffer_count: self.rebuffer_count,
            decoder_drops: self.status.decoder_drops,
            drop_frames: self.status.drop_frames,
            hwdec_fallbacks: self.playback.hwdec_fallbacks,
            downloaded_bytes: self.net_telemetry.downloaded_bytes,
        };
        let decision = self.abr.evaluate(&w.streams, &inputs, now);
        if let Some(AbrDecision::Switch {
            target_height,
            is_upgrade: _,
            reason,
        }) = decision
        {
            let prev_h = self.current_quality_tier;
            self.abr_max_height = Some(target_height);
            self.abr_note = Some(format!("{prev_h}p -> {target_height}p ({reason})"));
            let keep_pos = (self.status.time_pos > 1.0).then_some(self.status.time_pos);
            self.load_stream_quality(self.quality, keep_pos, true, false);
        }
    }

    /// FP4.6B: one-shot decision of whether the start of this video load's playback
    /// should be reported to the signed-in account's Google watch history. Returns the
    /// video id exactly once per genuine playback session (a fresh non-recovery,
    /// non-quality-switch load) while signed in, not private, and with watch-history
    /// recording enabled; later `Playing` transitions never re-report. Eligibility is
    /// decided once, at the moment playback genuinely starts.
    pub(super) fn upstream_watch_report_due(&mut self) -> Option<String> {
        if self.upstream_watch_reported {
            return None;
        }
        self.upstream_watch_reported = true;
        // Browsing identities: the upstream Google watch-history report is
        // an account-identity action — a connected account while browsing a
        // local profile never reports watches to it, and private sessions
        // never report either (`authenticated_browsing` covers both).
        if !self.authenticated_browsing() || !self.lib.record_watch_history {
            return None;
        }
        self.backend.api.account()?;
        let video_id = self.watch.as_ref()?.streams.video_id.clone();
        is_video_id(&video_id).then_some(video_id)
    }

    pub(super) fn handle_mpv_signals(&mut self, signals: &[MpvSignal]) {
        let prev_phase = self.playback.phase;
        for sig in signals {
            if let MpvSignal::HwdecError(msg) = sig
                && self.hwdec_on
                && self.playback.hwdec_fallbacks == 0
            {
                if let Some(mpv) = &self.mpv {
                    mpv.set_hwdec("no");
                }
                self.hwdec_on = false;
                self.playback.hwdec_fallbacks = self.playback.hwdec_fallbacks.saturating_add(1);
                diagnostics::log_mpv_message("hwdec", "warn", msg);
            }
            match self.playback.on_signal(sig, &self.status) {
                TransitionOutcome::None => {}
                TransitionOutcome::ApplyRestore => {
                    if let Some(restore) = self.playback.restore.take() {
                        if let Some(pos) = restore.seek_pos {
                            let target = if self.status.duration > 0.0 {
                                pos.min(self.status.duration)
                            } else {
                                pos
                            };
                            // FP4.4 (quality-switch interruption): `loadfile` already opened
                            // this stream at the restore target via its `start=` option
                            // (verified on the pinned DLL by WIN-FP4.1-002), so re-issuing
                            // the exact restore seek would only flush the freshly primed
                            // demuxer and re-run a keyframe/exact seek plus a full
                            // SEEK -> PLAYBACK_RESTART cycle, keeping the presentation hold
                            // and the switch/recovery phase armed for a second restart.
                            // Skipped loads arm the WIN-FP1-001 pending-seek tracker
                            // without a command: a mid-load failure still recovers to the
                            // recorded target, and the first restart at the target
                            // satisfies it.
                            if crate::mpv::state::restore_seek_skippable(
                                self.stream_loaded_at,
                                target,
                            ) {
                                self.playback.note_seek_requested(
                                    target,
                                    self.status.time_pos,
                                    true,
                                );
                            } else {
                                self.issue_seek_absolute(target);
                            }
                        }
                        if let Some(mpv) = self.mpv.as_mut() {
                            mpv.set_paused(restore.paused);
                        }
                    }
                    self.playback.sync_from_mpv(&self.status);
                    self.maybe_apply_pending_resume();
                }
                TransitionOutcome::EndedEof => {
                    let failure = self
                        .mpv
                        .as_ref()
                        .and_then(|m| m.take_stream_failure(self.playback.stream_epoch));
                    if let Some(kind) = failure {
                        let msg = match kind {
                            crate::streams::chunked::StreamFailure::Forbidden => {
                                "stream URL expired (HTTP 403)"
                            }
                            crate::streams::chunked::StreamFailure::Io => {
                                "stream connection interrupted"
                            }
                        };
                        self.try_schedule_recovery(msg.to_owned());
                    } else {
                        self.complete_playback_eof();
                    }
                }
                TransitionOutcome::LiveEof => {
                    // WIN-FP4-LIVE-001: EOF while an active live broadcast is loaded is a
                    // temporary interruption, never a completion: no progress flush, no
                    // queue/related autoplay, no `Ended` latch. Recover the same stream with
                    // fresh information (the fresh resolve decides whether the broadcast
                    // actually ended); a live window moved ahead, so any pending seek target
                    // is stale and dropped.
                    self.playback.pending_seek = None;
                    if let Some(restore) = &mut self.playback.restore {
                        restore.seek_pos = None;
                    }
                    self.try_schedule_live_recovery(
                        "live stream interrupted at the live edge".to_owned(),
                    );
                }
                TransitionOutcome::RecoverableError(msg) => {
                    let failure = self
                        .mpv
                        .as_ref()
                        .and_then(|m| m.take_stream_failure(self.playback.stream_epoch));
                    let reason = match failure {
                        Some(crate::streams::chunked::StreamFailure::Forbidden) => {
                            "stream URL expired (HTTP 403)".to_owned()
                        }
                        Some(crate::streams::chunked::StreamFailure::Io) => {
                            "stream connection interrupted".to_owned()
                        }
                        None => msg,
                    };
                    // WIN-FP4-LIVE-001: a live broadcast's recoverable failures use the
                    // live policy — the recorded position is stale, so recover at the live
                    // edge with fresh stream information instead of a positioned reload.
                    if self.playback.live_stream {
                        self.try_schedule_live_recovery(reason);
                    } else {
                        self.try_schedule_recovery(reason);
                    }
                }
                TransitionOutcome::FatalError(msg) => {
                    self.playback.mark_error();
                    self.record_error(AppError::Playback(msg));
                }
            }
        }
        if let Some(mpv) = self.mpv.as_mut() {
            if mpv.take_abandoned_seek() {
                self.playback.pending_seek = None;
                if let Some(restore) = &mut self.playback.restore {
                    restore.seek_pos = None;
                }
            } else if let Some(mp_seek) = mpv.sync_pending_seek() {
                if self.playback.pending_seek.is_none() {
                    self.playback.pending_seek = Some(mp_seek);
                }
            } else if self.playback.pending_seek.is_some()
                && self.playback.restore.is_none()
                && !self.status.seeking
                && !self.status.eof_reached
                && !mpv.has_stream_failure(self.playback.stream_epoch)
                && crate::mpv::state::seek_reached(
                    self.playback.pending_seek.as_ref().unwrap(),
                    self.status.time_pos,
                    self.status.duration,
                    self.status.eof_reached,
                )
            {
                self.playback.pending_seek = None;
                self.playback.switching_quality = false;
                self.playback.clear_recovery();
                self.quick_recoveries = 0;
            }
        }
        self.playback.sync_from_mpv(&self.status);
        self.maybe_apply_pending_resume();
        let mut new_phase = self.playback.phase;
        if !self.playback.recovering
            && !matches!(
                new_phase,
                PlaybackPhase::Idle | PlaybackPhase::Error | PlaybackPhase::Ended
            )
            && let Some(kind) = self
                .mpv
                .as_ref()
                .and_then(|m| m.take_stream_failure(self.playback.stream_epoch))
        {
            let reason = match kind {
                crate::streams::chunked::StreamFailure::Forbidden => {
                    "stream URL rejected (HTTP 403)"
                }
                crate::streams::chunked::StreamFailure::Io => "stream connection interrupted",
            };
            self.try_schedule_recovery(reason.to_owned());
            self.playback.sync_from_mpv(&self.status);
            new_phase = self.playback.phase;
        }
        if prev_phase == PlaybackPhase::Playing && new_phase == PlaybackPhase::Buffering {
            self.rebuffer_count = self.rebuffer_count.saturating_add(1);
            self.rebuffer_started_at = Some(Instant::now());
        } else if let Some(t0) = self.rebuffer_started_at
            && new_phase != PlaybackPhase::Buffering
        {
            self.rebuffer_ms = self
                .rebuffer_ms
                .saturating_add(t0.elapsed().as_millis() as u64);
            self.rebuffer_started_at = None;
        }
        self.status.phase = new_phase;
        self.status.hwdec_fallbacks = self.playback.hwdec_fallbacks;
        // FP4.6B: the first `Playing` phase of a fresh video load reports the watch to
        // the signed-in account's Google watch history exactly once; later `Playing`
        // transitions (buffering, seeks, recovery, quality switches) are suppressed
        // by the one-shot latch.
        if new_phase == PlaybackPhase::Playing
            && let Some(video_id) = self.upstream_watch_report_due()
        {
            self.backend.report_watch_history(video_id);
        }
        let mpv_has_failure = self
            .mpv
            .as_ref()
            .is_some_and(|m| m.has_stream_failure(self.playback.stream_epoch));
        if self.bench_pending.is_some()
            && self.playback.file_loaded
            && !self.playback.recovering
            && !self.playback.switching_quality
            && !self.playback.has_unsettled_seek()
            && !self.status.seeking
            && !self.status.eof_reached
            && !mpv_has_failure
            && matches!(new_phase, PlaybackPhase::Playing | PlaybackPhase::Paused)
            && let Some((label, t0)) = self.bench_pending.take()
        {
            println!(
                "BENCH_SETTLED op={} latency_ms={} time_pos={:.2} summary=\"{}\" hw={} aid={} acodec={}",
                label,
                t0.elapsed().as_millis(),
                self.status.time_pos,
                self.stream_summary,
                self.status.hwdec_current,
                self.status.aid,
                self.status.audio_codec,
            );
        }
    }

    pub(super) fn drain_messages(&mut self, ctx: &egui::Context) {
        self.drain_storage_events(ctx);
        // Download manager backend: drain engine events each frame and keep
        // the playback pacing flag current (before the UI draws).
        self.drain_download_events();
        while let Some(msg) = self.backend.try_recv() {
            match msg {
                BgMessage::Feed {
                    epoch,
                    gen_id,
                    tab,
                    cards,
                } => {
                    if epoch == self.account_epoch
                        && gen_id == self.list_gen
                        && *self.current_route() == Route::Feed(tab)
                    {
                        self.loading_list = false;
                        // Signed-out Home Feed Part B1: for a signed-out Home
                        // the guest states own the content decision once the
                        // local signals are known. Unknown (`NeedsSignals`)
                        // keeps the exact previous behaviour — including the
                        // Part A removal of the Music Discover redirect — so
                        // loading, storage trouble, private sessions and
                        // signed-in Home never change.
                        let guest_gate = if tab == BrowseTab::Home && !self.browsing_as_account() {
                            Some(self.guest_home_state())
                        } else {
                            None
                        };
                        match guest_gate {
                            // The guest feed owns the Home content: discard
                            // the generic public cards (the personalized build
                            // settles into `discovery.page.entries` +
                            // `feed_cards`); keep the loading surface while
                            // the build is in flight, and swallow the public
                            // fetch error — the guest sources surface their
                            // own honest failures.
                            Some(
                                GuestHomeState::HistoryOnly
                                | GuestHomeState::SubscriptionsOnly
                                | GuestHomeState::HistoryAndSubscriptions,
                            ) => {
                                if cards.is_ok() {
                                    self.loading_list = self.guest_feed.fetch.is_some();
                                    self.lib.offline_notice = None;
                                }
                            }
                            // No local signals: expose the explicit empty Home
                            // state — apply the public page mechanics (chips,
                            // settled/loaded state) without any cards, so
                            // `guest_home_empty()` can be true. A public fetch
                            // error is a network error, not an empty Home.
                            Some(GuestHomeState::NoLocalSignals) => match cards {
                                Ok(page) => {
                                    let emptied = crate::api::BrowsePage {
                                        topic_chips: page.topic_chips,
                                        ..Default::default()
                                    };
                                    self.apply_discovery_page(
                                        emptied,
                                        false,
                                        self.backend.account_sub_seq(),
                                    );
                                    self.lib.offline_notice = None;
                                }
                                Err(e) => self.record_error(e),
                            },
                            None | Some(GuestHomeState::NeedsSignals) => match cards {
                                // Signed-out Home Feed Part A: an empty signed-out Home
                                // response stays on Home — the explicit empty state for
                                // the future welcome screen is exposed by
                                // `YtApp::guest_home_empty` (see `app::guest_home`).
                                // The old automatic redirect to Music Discover is gone.
                                Ok(page) => {
                                    self.apply_discovery_page(
                                        page,
                                        false,
                                        self.backend.account_sub_seq(),
                                    );
                                    self.lib.offline_notice = None;
                                }
                                Err(e) => self.record_error(e),
                            },
                        }
                    }
                }
                BgMessage::FeedCached {
                    epoch,
                    gen_id,
                    tab,
                    cards,
                    is_stale,
                } => {
                    if epoch == self.account_epoch
                        && gen_id == self.list_gen
                        && !self.lib.private_mode
                        && !self.lib.private_route
                        && *self.current_route() == Route::Feed(tab)
                    {
                        self.feed_cards = cards;
                        if is_stale {
                            self.lib.offline_notice =
                                Some("Showing cached feed while checking for updates.".into());
                        }
                    }
                }
                BgMessage::Search {
                    epoch,
                    gen_id,
                    query,
                    cards,
                } => {
                    if epoch == self.account_epoch
                        && gen_id == self.list_gen
                        && *self.current_route() == Route::Search(query)
                    {
                        self.loading_list = false;
                        match cards {
                            Ok(page) => {
                                self.apply_discovery_page(
                                    page,
                                    false,
                                    self.backend.account_sub_seq(),
                                );
                                self.lib.offline_notice = None;
                            }
                            Err(e) => self.record_error(e),
                        }
                    }
                }
                BgMessage::SearchCached {
                    epoch,
                    gen_id,
                    query,
                    entries,
                    is_stale,
                } => {
                    if epoch == self.account_epoch
                        && gen_id == self.list_gen
                        && !self.lib.private_mode
                        && !self.lib.private_route
                        && *self.current_route() == Route::Search(query)
                    {
                        self.loading_list = false;
                        // FP4.5D.6B.1: offline restore rebuilds the ordered typed entries; the
                        // video grid and legacy links list are projections so the unchanged
                        // Search UI renders exactly as the video-only cache did.
                        self.discovery.page.entries = entries;
                        self.discovery.search_flat =
                            super::discovery::flatten_search_entries(&self.discovery.page.entries);
                        self.search_cards = self
                            .discovery
                            .search_flat
                            .iter()
                            .filter_map(crate::api::FeedEntry::video_card)
                            .cloned()
                            .collect();
                        self.discovery.page.links = self
                            .discovery
                            .page
                            .entries
                            .iter()
                            .filter_map(crate::api::FeedEntry::link)
                            .take(100)
                            .cloned()
                            .collect();
                        if crate::diagnostics::trace_enabled() {
                            println!(
                                "TRACE_DISCOVERY_CACHE kind=search entries={} stale={is_stale}",
                                self.discovery.page.entries.len()
                            );
                        }
                        self.lib.offline_notice = Some(if is_stale {
                            "Offline — showing stale cached public search results.".into()
                        } else {
                            "Offline — showing cached public search results.".into()
                        });
                    }
                }
                BgMessage::Suggestions {
                    epoch,
                    request,
                    query,
                    result,
                } => {
                    if epoch == self.account_epoch
                        && request == self.suggestion_request
                        && query == self.search_input.trim()
                        && !self.lib.private_mode
                        && !self.lib.private_route
                    {
                        if diagnostics::trace_enabled() {
                            println!("TRACE_SUGGESTIONS count={}", result.len());
                        }
                        self.suggestions = result;
                    }
                }
                BgMessage::RemotePlaylist {
                    epoch,
                    gen_id,
                    action,
                    result,
                } => {
                    if epoch == self.account_epoch
                        && gen_id == self.list_gen
                        && matches!(
                            self.current_route(),
                            Route::Remote(RemoteTarget::Playlist(_), _)
                        )
                    {
                        self.loading_list = false;
                        match result {
                            Ok(page) => self.apply_remote_playlist(page, action, ctx),
                            Err(e) => self.record_error(e),
                        }
                    }
                }
                BgMessage::Discovery {
                    epoch,
                    gen_id,
                    append,
                    sub_seq,
                    result,
                } => {
                    if epoch == self.account_epoch
                        && gen_id == self.list_gen
                        && matches!(
                            self.current_route(),
                            Route::Feed(_) | Route::Search(_) | Route::Remote(_, _)
                        )
                    {
                        self.loading_list = false;
                        match result {
                            Ok(page) => {
                                self.apply_discovery_page(page, append, sub_seq);
                                if !append
                                    && matches!(
                                        self.current_route(),
                                        Route::Remote(RemoteTarget::Channel(_), _)
                                    )
                                    && self.discovery.page.about.is_none()
                                    && let Some(tok) = self.discovery.page.about_token.take()
                                    && let Some(cid) = self.discovery.page.channel_id.clone()
                                    && is_channel_id(&cid)
                                {
                                    self.backend.fetch_channel_about(cid, tok, ctx);
                                }
                            }
                            Err(error) => {
                                let failed = self.discovery.in_flight.take();
                                if append
                                    && (self.is_mixed_feed_route()
                                        || matches!(
                                            self.current_route(),
                                            Route::Search(_)
                                                | Route::Feed(
                                                    BrowseTab::Subscriptions
                                                        | BrowseTab::WatchLater
                                                )
                                        ))
                                {
                                    self.discovery.failed_continuation = failed;
                                }
                                self.record_error(error);
                            }
                        }
                    }
                }
                BgMessage::Watch {
                    epoch,
                    gen_id,
                    video_id,
                    sub_seq,
                    res,
                } => {
                    if epoch == self.account_epoch
                        && gen_id == self.watch_gen
                        && self.current_route().watch_id() == Some(video_id.as_str())
                    {
                        self.loading_watch = false;
                        match res {
                            Ok(mut load) => {
                                if load.details.duration_secs > 0
                                    && !load.details.chapters.is_empty()
                                {
                                    let dur = load.details.duration_secs as f64;
                                    load.details.chapters = sanitize_chapters(
                                        std::mem::take(&mut load.details.chapters),
                                        Some(dur),
                                    );
                                }
                                let has_comments = load.details.comments_token.is_some();
                                let has_caps = !load.streams.captions.is_empty();
                                let vid_id = load.streams.video_id.clone();
                                let chan_id = load.details.channel_id.clone();
                                // FP4.6C: the watch response states the authenticated
                                // account's subscription to this video's channel; only
                                // verified answers (answered logged-in, matching channel)
                                // reach here, and an answer older than a confirmed
                                // mutation is dropped so it can never overwrite it.
                                if let Some(subscribed) = load.details.account_subscribed
                                    && is_channel_id(&chan_id)
                                    && sub_seq == self.backend.account_sub_seq()
                                {
                                    self.account_subs.confirm(&chan_id, subscribed);
                                }
                                // FP4.6C fix: when the watch response carried no
                                // verifiable state (Unknown), ask once for it through
                                // the dedicated credentialed channel browse — the same
                                // bounded, epoch-guarded refresh the channel revisit
                                // uses. Skipped in private sessions and when the state
                                // is already known; never a mutation, never per-frame.
                                if is_channel_id(&chan_id)
                                    && self.account_subs.shown(&chan_id).is_none()
                                    && self.authenticated_browsing()
                                {
                                    self.backend
                                        .fetch_account_subscription(chan_id.clone(), ctx);
                                }
                                // FP4.6D: the watch response states the authenticated
                                // account's rating for this video (liked / disliked /
                                // explicitly unrated — None means Unknown, never a
                                // guess). An answer for a video whose rating mutation
                                // confirmed after this fetch started is older than that
                                // mutation and is never applied (answers for other
                                // videos stay valid); a still-pending mutation's known
                                // from-state adopts the verified answer for its
                                // eventual count delta.
                                if self.rating_mutated_video.as_deref() != Some(vid_id.as_str())
                                    && let Some(rating) = load.details.account_rating
                                {
                                    self.account_rating.confirm_for(&vid_id, rating);
                                }
                                self.comments_token = load.details.comments_token.clone();
                                self.live_chat_token = load.details.live_chat_token.clone();
                                self.lib.offline_notice = None;
                                self.lib.unavailable_skipped.remove(&vid_id);
                                // Enrich queue metadata if this video was queued bare.
                                for q in &mut self.lib.queue {
                                    if q.video_id == vid_id && q.unavailable {
                                        q.unavailable = false;
                                        self.lib.queue_dirty = true;
                                    }
                                    if q.video_id == vid_id && q.title.is_empty() {
                                        q.title = load.details.title.clone();
                                        q.channel_name = load.details.channel.clone();
                                        if !load.details.duration_text.is_empty() {
                                            q.duration = load.details.duration_text.clone();
                                        }
                                        if q.thumb_url.is_empty() {
                                            q.thumb_url = format!(
                                                "https://i.ytimg.com/vi/{vid_id}/hqdefault.jpg"
                                            );
                                        }
                                        self.lib.queue_dirty = true;
                                    }
                                }
                                self.streams_clock_sane = crate::streams::resolver::now_unix_secs()
                                    .is_some_and(|now| {
                                        crate::streams::resolver::stream_clock_looks_sane(
                                            &load.streams,
                                            now,
                                        )
                                    });
                                self.watch = Some(*load);
                                self.sync_watch_caches();
                                self.fetch_sponsor_for_current(ctx);
                                self.fetch_enrichments_for_current(ctx);
                                // D4B.3: a `?t=` / `#t=` timestamp applies to
                                // confirmed finite media (an archived broadcast
                                // starts at the timestamp like an ordinary
                                // finite video); active/upcoming/ambiguous
                                // broadcasts keep it dropped (live media has no
                                // absolute position to start at). Timestamp
                                // parsing and bounds handling are unchanged.
                                let start = self
                                    .current_route()
                                    .start_time()
                                    .filter(|_| {
                                        self.watch
                                            .as_ref()
                                            .is_some_and(|w| is_finite_media(&w.streams))
                                    })
                                    .map(|seconds| seconds as f64);
                                let default_q = self.default_quality_for_current_route();
                                self.quality_user_pinned = default_q != QualityMode::Auto;
                                self.load_stream_quality(default_q, start, false, false);
                                self.request_watch_metadata_sync(&vid_id, &chan_id);
                                if has_caps
                                    && (self.lib.captions_enabled_pref
                                        || diagnostics::auto_captions_env())
                                {
                                    self.auto_select_caption(ctx);
                                }
                                let comments_collapsed = ctx.data(|d| {
                                    d.get_temp::<bool>(crate::ui::watch_comments_collapsed_id())
                                        .unwrap_or(false)
                                });
                                if has_comments && !comments_collapsed {
                                    self.fetch_more_comments(ctx);
                                }
                            }
                            Err(e) => {
                                self.playback.mark_error();
                                self.status.phase = self.playback.phase;
                                if matches!(e, AppError::Unavailable(_)) {
                                    self.handle_unavailable_video(&video_id);
                                }
                                self.record_error(e);
                            }
                        }
                    }
                }
                BgMessage::Related {
                    epoch,
                    gen_id,
                    token,
                    result,
                } => {
                    if epoch == self.account_epoch && gen_id == self.watch_gen {
                        self.loading_related = false;
                        match result {
                            Ok(page) => {
                                self.related_consumed.insert(token);
                                if let Some(watch) = &mut self.watch {
                                    let mut ids: std::collections::HashSet<_> = watch
                                        .details
                                        .related
                                        .iter()
                                        .map(|card| card.id.clone())
                                        .collect();
                                    let remaining =
                                        300usize.saturating_sub(watch.details.related.len());
                                    watch.details.related.extend(
                                        page.videos
                                            .into_iter()
                                            .filter(|card| {
                                                card.id != watch.streams.video_id
                                                    && ids.insert(card.id.clone())
                                            })
                                            .take(remaining),
                                    );
                                    // FP4.5D.11A.1: the same continuation appends its
                                    // typed ordered mixed-content entries (shelves
                                    // included) to the watch page's entry list, bounded
                                    // like the legacy related list.
                                    let mut entry_keys: std::collections::HashSet<String> = watch
                                        .details
                                        .related_entries
                                        .iter()
                                        .map(crate::api::FeedEntry::dedup_key)
                                        .collect();
                                    let entry_remaining = 300usize
                                        .saturating_sub(watch.details.related_entries.len());
                                    watch.details.related_entries.extend(
                                        page.entries
                                            .into_iter()
                                            .filter(|entry| {
                                                entry_keys.insert(entry.dedup_key())
                                                    && entry.video_card().is_none_or(|card| {
                                                        card.id != watch.streams.video_id
                                                    })
                                            })
                                            .take(entry_remaining),
                                    );
                                    watch.details.related_token =
                                        page.continuation.filter(|next| {
                                            !self.related_consumed.contains(next)
                                                && watch.details.related.len() < 300
                                        });
                                }
                            }
                            Err(error) => self.record_error(error),
                        }
                    }
                }
                // Signed-out Home Feed Part B1: the personalized related
                // answer for the guest Home. Stale answers — an account or
                // profile switch, an abandoned guest generation, a private
                // session, or the user leaving Home — are rejected outright.
                BgMessage::GuestRelated {
                    epoch,
                    guest_gen,
                    profile_epoch,
                    result,
                } => {
                    if epoch == self.account_epoch
                        && profile_epoch == self.lib.profile_epoch
                        && guest_gen == self.guest_feed.request_gen
                        && !self.browsing_as_account()
                        && !self.lib.private_mode
                        && !self.lib.private_route
                        && matches!(self.current_route(), Route::Feed(BrowseTab::Home))
                    {
                        self.on_guest_related(result);
                        self.settle_guest_feed_if_ready();
                    }
                }
                // Signed-out Home Feed Part B2: the next page of a guest
                // related list (genuine upstream continuation token). The
                // same staleness guards as `GuestRelated` — answers from an
                // abandoned guest generation, a profile the app left, a
                // previous privacy context or another route are rejected.
                BgMessage::GuestRelatedContinuation {
                    epoch,
                    guest_gen,
                    profile_epoch,
                    result,
                } => {
                    if epoch == self.account_epoch
                        && profile_epoch == self.lib.profile_epoch
                        && guest_gen == self.guest_feed.request_gen
                        && !self.browsing_as_account()
                        && !self.lib.private_mode
                        && !self.lib.private_route
                        && matches!(self.current_route(), Route::Feed(BrowseTab::Home))
                    {
                        self.on_guest_related_continuation(result);
                    }
                }
                BgMessage::RecoveredStreams {
                    epoch,
                    gen_id,
                    video_id,
                    res,
                } => {
                    if epoch == self.account_epoch
                        && gen_id == self.watch_gen
                        && self
                            .watch
                            .as_ref()
                            .is_some_and(|w| w.streams.video_id == video_id)
                    {
                        self.playback.recovery_in_flight = false;
                        match res {
                            Ok(streams) => {
                                self.streams_clock_sane = crate::streams::resolver::now_unix_secs()
                                    .is_some_and(|now| {
                                        crate::streams::resolver::stream_clock_looks_sane(
                                            &streams, now,
                                        )
                                    });
                                if let Some(w) = &mut self.watch {
                                    w.streams = *streams;
                                }
                                self.sync_watch_caches();
                                if self.playback.live_stream
                                    && !self
                                        .watch
                                        .as_ref()
                                        .is_some_and(|w| w.streams.is_active_live)
                                {
                                    // WIN-FP4-LIVE-001: the loaded stream was an active live
                                    // broadcast, but the fresh resolution says the broadcast
                                    // has ended. That EOF is a *confirmed* completion, not a
                                    // temporary interruption: settle as Ended and run the
                                    // normal completion flow (progress flush + repeat/queue/
                                    // related autoplay). No reload — there is nothing live
                                    // left to recover to.
                                    self.playback.recovery_pos = None;
                                    self.playback.switching_quality = false;
                                    self.playback.recovering = false;
                                    self.playback.phase = PlaybackPhase::Ended;
                                    self.status.phase = PlaybackPhase::Ended;
                                    self.complete_playback_eof();
                                } else {
                                    // WIN-FP4-LIVE-001: still live (or a regular VOD
                                    // recovery): reload the same stream. A live reload never
                                    // restores the stale recorded position — it reopens at
                                    // the live edge with the fresh URLs.
                                    let live_reload = self.playback.live_stream;
                                    let pos = if live_reload {
                                        None
                                    } else {
                                        self.playback.recovery_pos.take()
                                    };
                                    self.load_stream_quality(self.quality, pos, false, true);
                                }
                            }
                            Err(e @ AppError::Unavailable(_)) => {
                                self.playback.mark_error();
                                self.status.phase = self.playback.phase;
                                self.handle_unavailable_video(&video_id);
                                self.record_error(e);
                            }
                            Err(e @ AppError::Auth(_)) => {
                                self.playback.mark_error();
                                self.status.phase = self.playback.phase;
                                self.record_error(e);
                            }
                            Err(e) => {
                                if self.playback.live_stream {
                                    // WIN-FP4-LIVE-001: live failures keep the live policy
                                    // (live-edge reload, live exhaustion error).
                                    self.try_schedule_live_recovery(e.to_string());
                                    self.status.phase = self.playback.phase;
                                } else if self.playback.recovery_attempts
                                    < crate::mpv::state::MAX_RECOVERIES
                                {
                                    self.try_schedule_recovery(e.to_string());
                                    self.status.phase = self.playback.phase;
                                } else {
                                    self.playback.mark_error();
                                    self.status.phase = self.playback.phase;
                                    self.record_error(e);
                                }
                            }
                        }
                    }
                }
                BgMessage::Comments {
                    epoch,
                    gen_id,
                    video_id,
                    reply_to,
                    token,
                    res,
                } => {
                    if epoch != self.account_epoch
                        || !self
                            .watch
                            .as_ref()
                            .is_some_and(|w| w.streams.video_id == video_id)
                    {
                        continue;
                    }
                    if let Some(parent) = reply_to {
                        if gen_id != self.reply_request {
                            continue;
                        }
                        if let Some(thread) = &mut self.replies
                            && thread.parent == parent
                        {
                            thread.loading = false;
                            match res {
                                Ok((batch, next)) => {
                                    thread.consumed.insert(token);
                                    append_comments(&mut thread.items, batch, 200);
                                    thread.continuation = next.filter(|token| {
                                        !thread.consumed.contains(token) && thread.items.len() < 200
                                    });
                                    self.comment_heights.clear();
                                }
                                Err(error) => self.record_error(error),
                            }
                        }
                    } else if gen_id == self.comments_gen {
                        self.loading_comments = false;
                        match res {
                            Ok((batch, next)) => {
                                self.comments_consumed.insert(token);
                                append_comments(&mut self.comments, batch, 1000);
                                self.comments_token = next.filter(|token| {
                                    !self.comments_consumed.contains(token)
                                        && self.comments.len() < 1000
                                });
                            }
                            Err(error) => self.record_error(error),
                        }
                    }
                }
                BgMessage::Captions {
                    epoch,
                    gen_id,
                    video_id,
                    idx,
                    res,
                } => {
                    if epoch == self.account_epoch
                        && gen_id == self.captions_gen
                        && self
                            .watch
                            .as_ref()
                            .is_some_and(|w| w.streams.video_id == video_id)
                        && self.caption_track == Some(idx)
                    {
                        match res {
                            Ok(cues) => self.caption_cues = cues,
                            Err(e) => self.record_error(e),
                        }
                    }
                }
                BgMessage::SponsorSegments {
                    epoch,
                    gen_id,
                    video_id,
                    segs,
                } => {
                    if epoch == self.account_epoch
                        && gen_id == self.watch_gen
                        && self.current_route().watch_id() == Some(video_id.as_str())
                    {
                        self.sponsor_segments = segs;
                    }
                }
                BgMessage::RydVotes {
                    epoch,
                    gen_id,
                    video_id,
                    votes,
                } => {
                    if epoch == self.account_epoch
                        && gen_id == self.watch_gen
                        && !self.lib.private_mode
                        && !self.lib.private_route
                        && self.current_route().watch_id() == Some(video_id.as_str())
                    {
                        self.ryd_votes = votes;
                    }
                }
                BgMessage::DeArrow {
                    epoch,
                    gen_id,
                    video_id,
                    info,
                } => {
                    if epoch == self.account_epoch
                        && gen_id == self.watch_gen
                        && !self.lib.private_mode
                        && !self.lib.private_route
                        && self.current_route().watch_id() == Some(video_id.as_str())
                    {
                        self.dearrow_info = info;
                    }
                }
                BgMessage::LiveChat {
                    epoch,
                    gen_id,
                    video_id,
                    res,
                } => {
                    if epoch == self.account_epoch
                        && gen_id == self.watch_gen
                        && self.live_chat_open
                        && self.current_route().watch_id() == Some(video_id.as_str())
                    {
                        match res {
                            Ok((msgs, next_tok, wait_ms)) => {
                                for m in msgs {
                                    if !m.id.is_empty()
                                        && self.live_chat_messages.iter().any(|x| x.id == m.id)
                                    {
                                        continue;
                                    }
                                    if self.live_chat_messages.len() >= 200 {
                                        self.live_chat_messages.remove(0);
                                    }
                                    self.live_chat_messages.push(m);
                                }
                                self.live_chat_token = next_tok;
                                self.live_chat_due = self
                                    .live_chat_token
                                    .as_ref()
                                    .map(|_| Instant::now() + Duration::from_millis(wait_ms));
                            }
                            Err(e) => {
                                self.live_chat_token = None;
                                self.live_chat_due = None;
                                self.record_error(e);
                            }
                        }
                    }
                }
                BgMessage::AccountActionDone {
                    epoch,
                    video_id,
                    action,
                    res,
                } => {
                    if epoch == self.account_epoch {
                        // FP4.6C: settle the optimistic in-flight subscription state
                        // first (a failure falls back to the previously confirmed
                        // state; a success confirms the mutation immediately).
                        if let Some(cid) = match &action {
                            AccountActionKind::SubscribeChannel(cid) => Some(cid.clone()),
                            AccountActionKind::UnsubscribeChannel(cid) => Some(cid.clone()),
                            _ => None,
                        } {
                            self.account_subs.settle_pending(&cid);
                        }
                        // Account playlist management: the settled result
                        // re-arms the duplicate-request gate for this write
                        // (the Liked-videos removal shares the same gate —
                        // one account-library write is in flight at a time).
                        if matches!(
                            &action,
                            AccountActionKind::AddToPlaylist { .. }
                                | AccountActionKind::CreateAccountPlaylist { .. }
                                | AccountActionKind::RemoveFromAccountPlaylist { .. }
                                | AccountActionKind::RenameAccountPlaylist { .. }
                                | AccountActionKind::DeleteAccountPlaylist { .. }
                                | AccountActionKind::RemoveLike
                        ) {
                            self.settle_account_playlist_mutation();
                        }
                        match res {
                            Ok(outcome) => {
                                let note: String = match (&action, &outcome) {
                                    (AccountActionKind::Like, _) => {
                                        // FP4.6D: the confirmed mutation settles the
                                        // shared rating state (and the honest like-count
                                        // delta from the recorded known from-state).
                                        self.settle_rating_mutation(
                                            video_id.as_deref(),
                                            crate::api::AccountRating::Liked,
                                        );
                                        "Liked on your YouTube account.".to_owned()
                                    }
                                    (AccountActionKind::RemoveLike, _) => {
                                        // FP4.6D: removing a rating (liked or disliked)
                                        // settles to the explicit unrated state.
                                        self.settle_rating_mutation(
                                            video_id.as_deref(),
                                            crate::api::AccountRating::Unrated,
                                        );
                                        // Liked-videos removal (Part 2): a
                                        // confirmed unlike refreshes the
                                        // account's Liked-videos list (the
                                        // video no longer belongs there);
                                        // the local Favorites collection is
                                        // never touched by this flow.
                                        self.refresh_account_liked_after_unlike(ctx);
                                        "Removed rating on your YouTube account.".to_owned()
                                    }
                                    (AccountActionKind::Dislike, _) => {
                                        // FP4.6D: disliking replaces any previous
                                        // rating (a replaced like decrements the
                                        // displayed count).
                                        self.settle_rating_mutation(
                                            video_id.as_deref(),
                                            crate::api::AccountRating::Disliked,
                                        );
                                        "Disliked on your YouTube account.".to_owned()
                                    }
                                    (AccountActionKind::SubscribeChannel(cid), _) => {
                                        self.account_subs.confirm(cid, true);
                                        "Subscribed on your YouTube account.".to_owned()
                                    }
                                    (AccountActionKind::UnsubscribeChannel(cid), _) => {
                                        self.account_subs.confirm(cid, false);
                                        "Unsubscribed on your YouTube account.".to_owned()
                                    }
                                    (
                                        AccountActionKind::AddToPlaylist { playlist_id, .. },
                                        crate::api::AccountMutationOutcome::Applied,
                                    ) => {
                                        // Refresh the affected account data: the
                                        // playlists list is stale now (item count
                                        // changed) and a currently-open detail page
                                        // of this playlist rebuilds immediately.
                                        self.mark_account_playlists_dirty(playlist_id, ctx);
                                        // Playlist count synchronization (Part 2):
                                        // a settled list converges to the mutated
                                        // count (its advertised pre-mutation count
                                        // ± 1) instead of staying stale until a
                                        // manual refresh or reopen.
                                        self.refresh_account_playlists_after_item_mutation(
                                            playlist_id,
                                            true,
                                            ctx,
                                        );
                                        "Added to your Google account playlist.".to_owned()
                                    }
                                    (
                                        AccountActionKind::AddToPlaylist { playlist_id, .. },
                                        crate::api::AccountMutationOutcome::PlaylistCreated {
                                            ..
                                        },
                                    ) => {
                                        // Unreachable pairing (the add action
                                        // never answers a created playlist) —
                                        // handled honestly for exhaustiveness.
                                        self.mark_account_playlists_dirty(playlist_id, ctx);
                                        "Added to your Google account playlist.".to_owned()
                                    }
                                    (
                                        AccountActionKind::CreateAccountPlaylist { .. },
                                        crate::api::AccountMutationOutcome::PlaylistCreated {
                                            playlist_id,
                                        },
                                    ) => {
                                        // A confirmed creation refreshes the
                                        // account playlists list right away
                                        // and waits briefly for the genuine
                                        // playlist ID to appear upstream (the
                                        // ID came from the confirmed response).
                                        self.start_account_playlists_after_create(playlist_id, ctx);
                                        format!(
                                            "Created playlist {playlist_id} on your Google account."
                                        )
                                    }
                                    (
                                        AccountActionKind::CreateAccountPlaylist { .. },
                                        crate::api::AccountMutationOutcome::Applied,
                                    ) => {
                                        // Unreachable pairing (creation only
                                        // succeeds with a confirmed playlist
                                        // ID) — handled honestly for
                                        // exhaustiveness.
                                        "Created a playlist on your Google account.".to_owned()
                                    }
                                    (
                                        AccountActionKind::RemoveFromAccountPlaylist {
                                            playlist_id,
                                            ..
                                        },
                                        _,
                                    ) => {
                                        // Refresh the affected account data: the
                                        // removed entry leaves the list (and a
                                        // currently-open detail page of this
                                        // playlist rebuilds immediately).
                                        self.mark_account_playlists_dirty(playlist_id, ctx);
                                        // Playlist count synchronization (Part 2):
                                        // the settled list converges to the
                                        // post-removal count.
                                        self.refresh_account_playlists_after_item_mutation(
                                            playlist_id,
                                            false,
                                            ctx,
                                        );
                                        "Removed from your Google account playlist.".to_owned()
                                    }
                                    (
                                        AccountActionKind::RenameAccountPlaylist {
                                            playlist_id,
                                            title,
                                        },
                                        _,
                                    ) => {
                                        // The rename is confirmed upstream
                                        // (`STATUS_SUCCEEDED`): the affected
                                        // metadata refreshes — the playlists
                                        // list converges to the new title and the
                                        // playlist's cached detail pages fetch
                                        // fresh upstream data (the new title
                                        // shows on reopen or on the open page).
                                        self.mark_account_playlists_dirty(playlist_id, ctx);
                                        self.refresh_account_playlists_after_rename(
                                            playlist_id,
                                            title,
                                            ctx,
                                        );
                                        format!(
                                            "Renamed playlist to \"{title}\" on your Google account."
                                        )
                                    }
                                    (
                                        AccountActionKind::DeleteAccountPlaylist { playlist_id },
                                        crate::api::AccountMutationOutcome::PlaylistDeleted {
                                            playlist_id: confirmed,
                                        },
                                    ) => {
                                        // The deletion of exactly this playlist
                                        // is confirmed — only now does it leave
                                        // the account views: its cached detail
                                        // pages are dropped (an open page navigates
                                        // to the playlists list instead of
                                        // refreshing a dead playlist) and the
                                        // settled list converges to its
                                        // disappearance.
                                        self.invalidate_deleted_playlist_discovery(
                                            playlist_id,
                                            ctx,
                                        );
                                        self.refresh_account_playlists_after_delete(
                                            playlist_id,
                                            ctx,
                                        );
                                        format!(
                                            "Deleted playlist {confirmed} from your Google account."
                                        )
                                    }
                                    (
                                        AccountActionKind::DeleteAccountPlaylist { .. },
                                        crate::api::AccountMutationOutcome::PlaylistDeleteUnconfirmed {
                                            playlist_id: unconfirmed,
                                        },
                                    ) => {
                                        // The delete answer was ambiguous and
                                        // the bounded read-back could not
                                        // confirm the disappearance: never
                                        // claim (or locally remove) the
                                        // deletion — refresh the authoritative
                                        // list once and report the uncertainty.
                                        self.refresh_account_playlists_after_unconfirmed_delete(
                                            ctx,
                                        );
                                        format!(
                                            "YouTube did not confirm deletion of playlist {unconfirmed}; refreshed your playlists list."
                                        )
                                    }
                                    (
                                        AccountActionKind::DeleteAccountPlaylist { .. },
                                        crate::api::AccountMutationOutcome::Applied,
                                    )
                                    | (
                                        AccountActionKind::DeleteAccountPlaylist { .. },
                                        crate::api::AccountMutationOutcome::PlaylistCreated {
                                            ..
                                        },
                                    )
                                    | (
                                        AccountActionKind::AddToPlaylist { .. },
                                        crate::api::AccountMutationOutcome::PlaylistDeleted {
                                            ..
                                        },
                                    )
                                    | (
                                        AccountActionKind::CreateAccountPlaylist { .. },
                                        crate::api::AccountMutationOutcome::PlaylistDeleted {
                                            ..
                                        },
                                    )
                                    | (
                                        AccountActionKind::AddToPlaylist { .. },
                                        crate::api::AccountMutationOutcome::PlaylistDeleteUnconfirmed {
                                            ..
                                        },
                                    )
                                    | (
                                        AccountActionKind::CreateAccountPlaylist { .. },
                                        crate::api::AccountMutationOutcome::PlaylistDeleteUnconfirmed {
                                            ..
                                        },
                                    ) => {
                                        // Unreachable pairings (a deletion only
                                        // succeeds with the confirmed echo; an
                                        // add or a creation never answers one) —
                                        // handled honestly for exhaustiveness.
                                        "Deleted a playlist from your Google account.".to_owned()
                                    }
                                };
                                self.status_note = Some(note);
                            }
                            Err(e) => {
                                // FP4.6D: a failed rating mutation reverts to the
                                // previously confirmed rating — the optimistic
                                // pending target is dropped, nothing else changes.
                                if matches!(
                                    action,
                                    AccountActionKind::Like
                                        | AccountActionKind::RemoveLike
                                        | AccountActionKind::Dislike
                                ) {
                                    self.account_rating.clear_pending();
                                }
                                if let AccountActionKind::SubscribeChannel(cid)
                                | AccountActionKind::UnsubscribeChannel(cid) = &action
                                    && is_channel_id(cid)
                                {
                                    ctx.open_url(egui::OpenUrl::new_tab(format!(
                                        "https://www.youtube.com/channel/{cid}"
                                    )));
                                    self.status_note = Some(
                                        "Account subscription action failed; opened channel in browser."
                                            .to_owned(),
                                    );
                                }
                                self.record_error(e);
                            }
                        }
                    }
                }
                // FP4.6C: verified subscription state from a dedicated channel
                // refresh (revisit / sign-in / watch fallback). Stale-epoch answers
                // and answers older than a confirmed mutation are ignored.
                BgMessage::AccountSub {
                    epoch,
                    channel_id,
                    subscribed,
                    sub_seq,
                } => {
                    if epoch == self.account_epoch
                        && is_channel_id(&channel_id)
                        && sub_seq == self.backend.account_sub_seq()
                    {
                        self.account_subs.confirm(&channel_id, subscribed);
                    }
                }
                BgMessage::ChannelAbout {
                    epoch,
                    channel_id,
                    about,
                } => {
                    if epoch == self.account_epoch
                        && self.discovery.page.channel_id.as_deref() == Some(channel_id.as_str())
                    {
                        self.discovery.page.about = Some(about);
                    }
                }
                BgMessage::LoginResult(res) => {
                    self.signing_in = false;
                    match res {
                        Ok(sess) => {
                            let vault_ep = Session::bump_epoch();
                            self.account_epoch = self
                                .backend
                                .api
                                .set_account_with_vault_epoch(Some(sess.clone()), vault_ep);
                            self.backend.abort_all();
                            self.account_name = sess.account_name.clone();
                            // Part C: the saved session's known avatar URL
                            // (if any) shows immediately; the metadata refresh
                            // below replaces it with the live answer.
                            self.account_avatar = sess.account_avatar.clone();
                            self.reset_account_session_ui();
                            self.backend.save_session_for_epoch(sess, vault_ep, ctx);
                            self.backend.refresh_account_name(ctx);
                            // Browsing identities: a fresh sign-in selects the
                            // account identity when the persisted preference
                            // chose it (or was never explicitly set — the legacy
                            // auto-select); an explicit local selection keeps
                            // browsing locally, account connected but unused.
                            // (No-op when the identity already matches.)
                            self.account_signed_in(ctx);
                            let route = self.current_route().clone();
                            self.activate_route(route, ctx);
                            // FP4.6C: a sign-in while a Channel page is open must not
                            // leave the account status Unknown — the snapshot-replayed
                            // page carries no fresh answer. Ask once for the verified
                            // state of the channel being viewed (skipped in private
                            // sessions, consistent with enrichment gating).
                            if !self.lib.private_mode
                                && !self.lib.private_route
                                && let Route::Remote(RemoteTarget::Channel(_), _) =
                                    self.current_route()
                                && let Some(cid) = self.discovery.page.channel_id.clone()
                                && is_channel_id(&cid)
                            {
                                self.backend.fetch_account_subscription(cid, ctx);
                            }
                        }
                        Err(e) => self.record_error(e),
                    }
                }
                // Google account metadata (Part C): the display name and the
                // genuine profile-picture URL from the same
                // `account/account_menu` answer. A stale epoch or a
                // different login rejects the update (late answers from an
                // account the app already left never win).
                BgMessage::AccountMetadata {
                    epoch,
                    login_id,
                    name,
                    avatar,
                } => {
                    if epoch == self.account_epoch
                        && let Some(n) = name
                    {
                        self.account_name = Some(n.clone());
                        if let Some(a) = avatar.clone() {
                            self.account_avatar = Some(a);
                        }
                        if let Some((updated, vault_ep)) = self
                            .backend
                            .api
                            .update_account_metadata(epoch, login_id, n, avatar)
                        {
                            self.backend.save_session_for_epoch(updated, vault_ep, ctx);
                        }
                    }
                }
                BgMessage::WatchCachedMeta {
                    epoch,
                    gen_id,
                    video_id,
                    details,
                    reason,
                } => {
                    if epoch == self.account_epoch
                        && gen_id == self.watch_gen
                        && !self.lib.private_mode
                        && !self.lib.private_route
                        && self.current_route().watch_id() == Some(video_id.as_str())
                    {
                        self.handle_offline_watch_fallback(video_id, *details, reason);
                    }
                }
                BgMessage::SubChannelRefreshed {
                    epoch,
                    profile_epoch,
                    channel_id,
                    avatar_url,
                    items,
                } => {
                    if epoch == self.account_epoch && profile_epoch == self.lib.profile_epoch {
                        match items {
                            Ok(cards) => {
                                self.save_sub_channel_feed(
                                    &channel_id,
                                    avatar_url.as_deref(),
                                    &cards,
                                );
                                // Signed-out Home Feed Part B1: a successful
                                // channel check counts for the active guest
                                // build (distinguishes an honest "no uploads"
                                // from an all-channels-failed refresh).
                                self.note_guest_sub_refresh_channel(true);
                            }
                            Err(_) => {
                                self.mark_sub_channel_checked(&channel_id);
                                self.note_guest_sub_refresh_channel(false);
                            }
                        }
                    }
                }
                BgMessage::SubscriptionRefreshFinished(profile_epoch) => {
                    if profile_epoch == self.lib.profile_epoch {
                        self.lib.sub_refreshing = false;
                        self.refresh_subscriptions();
                        // Signed-out Home Feed Part B1: an active guest build
                        // re-reads the refreshed sub-feed rows and settles if
                        // that was its last source.
                        if matches!(self.current_route(), Route::Feed(BrowseTab::Home))
                            && !self.browsing_as_account()
                            && !self.lib.private_mode
                            && !self.lib.private_route
                        {
                            self.on_guest_sub_refresh_finished();
                            self.settle_guest_feed_if_ready();
                        }
                    }
                }
                BgMessage::UpdateCheckDone(res) => {
                    self.checking_updates = false;
                    self.update_status = Some(match res {
                        Ok(crate::platform::updater::UpdateCheckResult::NotConfigured(msg)) => msg,
                        Ok(crate::platform::updater::UpdateCheckResult::UpToDate {
                            current,
                            latest,
                        }) => format!("Up to date (installed v{current}, latest v{latest})."),
                        Ok(crate::platform::updater::UpdateCheckResult::Available {
                            version,
                            channel,
                            artifact_name,
                            artifact_size,
                            ..
                        }) => format!(
                            "Verified update available: v{version} ({channel}) — {artifact_name} ({:.1} MiB).",
                            artifact_size as f64 / (1024.0 * 1024.0)
                        ),
                        Err(e) => format!("Update check failed: {e}"),
                    });
                }
                BgMessage::ConnectivityProbe { online } => {
                    self.offline_ui.checking = false;
                    self.offline_ui.last_checked_label = crate::ui::format_offline_checked_label();
                    self.offline_ui.last_checked_at = Some(std::time::Instant::now());
                    if online
                        && self
                            .error
                            .as_ref()
                            .is_some_and(AppError::is_connection_error)
                        && self.route_is_empty(self.current_route())
                    {
                        self.offline_ui.back_online = true;
                        self.retry_current_route(ctx);
                    } else if !online {
                        self.offline_ui.back_online = false;
                    }
                }
                BgMessage::Error(e) => self.record_error(e),
                BgMessage::ShortsFeedSeed {
                    epoch,
                    gen_id,
                    result,
                } => {
                    // Dedicated Shorts feed: answers from an abandoned
                    // session are rejected by generation; the seed applies
                    // regardless of the current route (the session survives
                    // route changes by design — see `app::shorts_feed`).
                    if epoch == self.account_epoch && gen_id == self.shorts_feed.gen_id {
                        match result {
                            Ok(seed) => {
                                self.apply_shorts_feed_seed(seed);
                                if matches!(self.current_route(), Route::ShortsFeed) {
                                    self.enter_shorts_feed_player(ctx);
                                }
                            }
                            // A failed seed surfaces the same global error
                            // surface every initial feed load uses (offline
                            // recovery re-enters through retry_current_route).
                            Err(e) => {
                                self.record_error(e);
                                self.record_shorts_feed_failure();
                            }
                        }
                    }
                }
                BgMessage::ShortsFeedPage {
                    epoch,
                    gen_id,
                    result,
                } => {
                    if epoch == self.account_epoch && gen_id == self.shorts_feed.gen_id {
                        match result {
                            Ok(page) => self.apply_shorts_feed_page(page),
                            Err(_e) => self.record_shorts_feed_failure(),
                        }
                    }
                }
                BgMessage::AccountPlaylistsPage {
                    epoch,
                    gen_id,
                    result,
                } => {
                    // Google account library: answers from an abandoned
                    // session are rejected by epoch + generation; the page
                    // applies regardless of the current route (the session
                    // survives route changes by design — see
                    // `app::account_library`).
                    if epoch == self.account_epoch && gen_id == self.account_playlists.gen_id {
                        match result {
                            Ok(page) => self.apply_account_playlists_page(page),
                            // A failed initial page surfaces the same global
                            // error surface every initial feed load uses
                            // (offline recovery re-enters through
                            // `retry_current_route`).
                            Err(e) => {
                                self.record_error(e);
                                self.record_account_playlists_failure();
                            }
                        }
                    }
                }
                BgMessage::AccountPlaylistsMore {
                    epoch,
                    gen_id,
                    result,
                } => {
                    if epoch == self.account_epoch && gen_id == self.account_playlists.gen_id {
                        match result {
                            Ok(page) => self.apply_account_playlists_more(page),
                            Err(_e) => self.record_account_playlists_failure(),
                        }
                    }
                }
                BgMessage::AccountLikedPage {
                    epoch,
                    gen_id,
                    result,
                } => {
                    if epoch == self.account_epoch && gen_id == self.account_liked.gen_id {
                        match result {
                            Ok(page) => self.apply_account_liked_page(page),
                            Err(e) => {
                                self.record_error(e);
                                self.record_account_liked_failure();
                            }
                        }
                    }
                }
                BgMessage::AccountLikedMore {
                    epoch,
                    gen_id,
                    result,
                } => {
                    if epoch == self.account_epoch && gen_id == self.account_liked.gen_id {
                        match result {
                            Ok(page) => self.apply_account_liked_more(page),
                            Err(_e) => self.record_account_liked_failure(),
                        }
                    }
                }
            }
        }
    }

    pub(super) fn route_is_empty(&self, route: &Route) -> bool {
        match route {
            Route::Feed(_) => self.discovery.page.entries.is_empty() && self.feed_cards.is_empty(),
            Route::Search(_) => {
                self.discovery.page.entries.is_empty() && self.search_cards.is_empty()
            }
            Route::Remote(_, _) => {
                self.discovery.page.entries.is_empty()
                    && self.discovery.page.videos.is_empty()
                    && self.discovery.page.links.is_empty()
            }
            Route::Watch(_) | Route::WatchLink(_) | Route::Shorts(_) => self.watch.is_none(),
            Route::ShortsFeed => !self.shorts_feed_has_content(),
            Route::AccountPlaylists => !self.account_playlists_has_content(),
            Route::AccountLikedVideos => !self.account_liked_has_content(),
            Route::Queue | Route::Library(_) => false,
        }
    }

    pub(super) fn retry_current_route(&mut self, ctx: &egui::Context) {
        match self.current_route().clone() {
            Route::Feed(_) | Route::Search(_) | Route::Remote(_, _) => {
                self.refresh_discovery(ctx);
            }
            Route::ShortsFeed => self.retry_shorts_feed(ctx),
            Route::AccountPlaylists => self.retry_account_playlists(ctx),
            Route::AccountLikedVideos => self.retry_account_liked(ctx),
            r @ (Route::Watch(_) | Route::WatchLink(_) | Route::Shorts(_)) => {
                self.activate_route(r, ctx);
            }
            Route::Queue | Route::Library(_) => {}
        }
    }
}

pub(super) fn effective_desktop_config(
    cfg: &crate::storage::DesktopConfig,
    safe_mode: bool,
) -> crate::storage::DesktopConfig {
    let mut out = cfg.clone();
    if safe_mode {
        out.smtc_enabled = false;
        out.tray_enabled = false;
        out.global_hotkeys_enabled = false;
        out.notifications_enabled = false;
        out.discord_rpc_enabled = false;
        out.always_on_top = false;
        out.taskbar_progress = false;
        out.custom_shortcuts.clear();
    }
    out
}

/// FP4.1 (stale/premature frame presentation): whether the shared GL video texture may be
/// presented this frame. A fresh video load keeps the existing loading presentation (no
/// texture) until the file is loaded and a valid frame at the intended start position
/// exists; a same-video recovery reload retains the last valid frame — the player kept
/// `has_video_frame` across the reload and holds rendering until the restore target's frame
/// is ready — instead of flashing the loading thumbnail or a premature first frame.
/// FP4.4: a same-video quality switch (`switching_quality`) also retains the last valid
/// frame so the viewport briefly freezes on the old quality instead of tearing down to the
/// loading thumbnail for the whole reload.
pub(crate) fn video_texture_visible(
    loading_watch: bool,
    watch_present: bool,
    file_loaded: bool,
    recovering: bool,
    switching_quality: bool,
    has_video_frame: bool,
) -> bool {
    !loading_watch
        && watch_present
        && has_video_frame
        && (file_loaded || recovering || switching_quality)
}

/// WIN-FP4.4-005: keep syncing the playback phase when libmpv reports unpaused
/// without emitting a discrete signal (for example after an async resume race
/// dropped `phase` back to `Paused` before `OBS_PAUSE=false` arrived).
pub(super) fn should_sync_playback(
    has_signals: bool,
    phase: PlaybackPhase,
    paused: bool,
    user_paused: bool,
) -> bool {
    has_signals || phase.is_active() || (phase == PlaybackPhase::Paused && !paused && !user_paused)
}

/// WIN-FP4-LIVE-001: restore-position policy for an active live broadcast. The live window
/// keeps moving ahead, so an absolute position recorded earlier can be stale (outside the
/// available window) by the time a reload lands; `mpv loadfile start=` beyond the window
/// would fail or land at a wrong offset. A recovery reload always reopens at the live edge
/// (`None`); a quality switch keeps its position only while it is still inside the currently
/// buffered window.
/// D4B.1 (playbook/DVR pass): whether a resolved stream may use the
/// `ytchunk://` transport for its progressive formats. Only an *active* or
/// *upcoming* broadcast bypasses chunking (its progressive URLs are
/// resolve-time snapshots, and active live plans use the HLS manifest
/// anyway). A completed/archived broadcast is finite media and takes the
/// ordinary chunked path — the legacy `is_live` must not be used here.
pub(super) fn chunk_bypassed(streams: &crate::api::PlayerStreams) -> bool {
    matches!(
        streams.broadcast_kind(),
        crate::api::BroadcastKind::ActiveLive | crate::api::BroadcastKind::Upcoming
    )
}

/// D4B.3: whether a resolved stream is *confirmed finite media* — an
/// ordinary finite video or a completed/archived broadcast — and therefore
/// participates in the ordinary finite-video consumer lifecycle:
/// SponsorBlock retrieval, ABR eligibility, the SMTC/taskbar finite
/// timeline, resume-position persistence and `?t=` timestamp links.
/// An active, upcoming or ambiguous broadcast is not finite media and must
/// keep its restricted behavior. This replaces the legacy `is_live`
/// (historical `isLiveContent`, which stays `true` forever on the archive
/// VOD of a finished broadcast) at exactly those consumer sites; it is not
/// a new classification — it is a thin predicate over the existing
/// [`crate::api::PlayerStreams::broadcast_kind`].
pub(super) fn is_finite_media(streams: &crate::api::PlayerStreams) -> bool {
    matches!(
        streams.broadcast_kind(),
        crate::api::BroadcastKind::Finite | crate::api::BroadcastKind::ArchivedLive
    )
}

/// D4B.3: the watch-independent conditions of the SponsorBlock retrieval
/// gate, with the stream classification keyed on confirmed finite media —
/// an archived broadcast is eligible exactly like an ordinary finite
/// video, while active, upcoming and ambiguous broadcasts keep the
/// restriction (the legacy `is_live` stays `true` forever on the archive
/// VOD of a finished broadcast and must not be consumed here). Extracted
/// so the exact predicate the dispatch consumes is regression-testable;
/// every condition except the classification is the historical one.
pub(super) fn sponsor_block_fetch_eligible(
    sponsor_skip: bool,
    snapshot_ready: bool,
    private_mode: bool,
    private_route: bool,
    streams: &crate::api::PlayerStreams,
) -> bool {
    sponsor_skip && snapshot_ready && !private_mode && !private_route && is_finite_media(streams)
}

/// D4B.1 (playbook/DVR pass): whether seeking is permitted at all for this
/// broadcast kind (target-independent). Finite and archived broadcasts seek
/// normally; an active broadcast seeks only with confirmed DVR support;
/// upcoming/ambiguous metadata never seeks.
pub(super) fn seek_kind_allowed(streams: &crate::api::PlayerStreams) -> bool {
    use crate::api::BroadcastKind;
    matches!(
        streams.broadcast_kind(),
        BroadcastKind::Finite | BroadcastKind::ArchivedLive
    ) || (streams.broadcast_kind() == BroadcastKind::ActiveLive && streams.is_live_dvr_enabled)
}

/// D4B.1 (playbook/DVR pass): whether one concrete seek target may be
/// issued. Finite/archived targets need only mpv's `seekable` flag. An
/// active DVR broadcast additionally requires the target to fall inside
/// mpv's reported `demuxer-cache-state` seekable ranges (the ranges mpv
/// documents as regions that can be seeked to) — `[0, duration]` is NOT
/// treated as the DVR window, and no manifest parsing is attempted.
pub(super) fn seek_target_allowed(
    streams: &crate::api::PlayerStreams,
    seekable: bool,
    ranges: &[crate::mpv::state::BufferedRange],
    target: f64,
) -> bool {
    if !target.is_finite() || target < 0.0 {
        return false;
    }
    use crate::api::BroadcastKind;
    match streams.broadcast_kind() {
        BroadcastKind::Finite | BroadcastKind::ArchivedLive => seekable,
        BroadcastKind::ActiveLive => {
            streams.is_live_dvr_enabled
                && seekable
                && ranges.iter().any(|r| target >= r.start && target <= r.end)
        }
        BroadcastKind::Upcoming | BroadcastKind::Ambiguous => false,
    }
}

pub(super) fn live_window_seek(
    requested: Option<f64>,
    ranges: &[crate::mpv::state::BufferedRange],
    is_recovery: bool,
) -> Option<f64> {
    if is_recovery {
        return None;
    }
    requested.filter(|p| {
        p.is_finite() && *p >= 0.0 && ranges.iter().any(|r| *p >= r.start && *p <= r.end)
    })
}

fn append_comments(comments: &mut Vec<Comment>, batch: Vec<Comment>, limit: usize) {
    for comment in batch {
        if comments.len() >= limit {
            break;
        }
        if !comments.iter().any(|existing| {
            if comment.id.is_empty() {
                existing.text == comment.text && existing.author == comment.author
            } else {
                existing.id == comment.id
            }
        }) {
            comments.push(comment);
        }
    }
}
