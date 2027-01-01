use std::path::PathBuf;

use eframe::egui::{Rect, Vec2, vec2};

use crate::api::{
    AccountActionKind, CaptionTrack, CaptionTranslationLang, ChipOption, PlaylistAction,
    RemoteTarget, SearchFilter,
};
use crate::backend::BrowseTab;
use crate::mpv::{AudioDeviceEntry, PlaybackStatus, ToneMapping};
use crate::storage::{AutoplayPolicy, CloseBehavior, CollectionKind, RepeatMode, SubscriptionSort};
use crate::streams::net::{BufferProfile, PowerMode};
use crate::streams::quality::{AudioTrackChoice, QualityMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibrarySection {
    History,
    Subscriptions,
    Playlists,
    WatchLater,
    Favorites,
    Downloads,
    Storage,
    Desktop,
}

impl LibrarySection {
    pub fn collection_kind(self) -> Option<CollectionKind> {
        match self {
            Self::Playlists => Some(CollectionKind::Playlist),
            Self::WatchLater => Some(CollectionKind::WatchLater),
            Self::Favorites => Some(CollectionKind::Favorites),
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub const ALL: [Self; 8] = [
        Self::History,
        Self::Subscriptions,
        Self::Playlists,
        Self::WatchLater,
        Self::Favorites,
        Self::Downloads,
        Self::Storage,
        Self::Desktop,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::History => "Local History",
            Self::Subscriptions => "Local Subscriptions",
            Self::Playlists => "Local Playlists",
            Self::WatchLater => "Local Watch Later",
            Self::Favorites => "Local Favorites",
            Self::Downloads => "Downloads",
            Self::Storage => tr!(library_storage_data),
            Self::Desktop => "Settings",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LibraryFormState {
    pub history_query: String,
    pub history_offset: usize,
    pub history_limit: usize,
    pub sub_filter: String,
    pub sub_group_filter: String,
    pub sub_sort: SubscriptionSort,
    pub manual_sub_id: String,
    pub manual_sub_name: String,
    pub sub_group_input: String,
    pub settings_search: String,
    pub collection_search: String,
    pub collection_offset: usize,
    pub channel_search_query: String,
    pub blocked_kw_input: String,
    pub blocked_ch_input: String,
    pub sub_channel_filter: Option<String>,
    pub sub_unwatched_only: bool,
    pub sub_hide_shorts: bool,
    pub new_profile_name: String,
    pub rename_profile_name: String,
    pub confirm_delete_profile: Option<i64>,
    pub confirm_restore_backup: Option<PathBuf>,
    pub import_path_input: String,
    pub clear_days_input: u32,
    pub confirm_clear_activity: bool,
}

impl Default for LibraryFormState {
    fn default() -> Self {
        Self {
            history_query: String::new(),
            history_offset: 0,
            history_limit: 50,
            sub_filter: String::new(),
            sub_group_filter: String::new(),
            sub_sort: SubscriptionSort::Recent,
            manual_sub_id: String::new(),
            manual_sub_name: String::new(),
            sub_group_input: String::new(),
            settings_search: String::new(),
            collection_search: String::new(),
            collection_offset: 0,
            channel_search_query: String::new(),
            blocked_kw_input: String::new(),
            blocked_ch_input: String::new(),
            sub_channel_filter: None,
            sub_unwatched_only: false,
            sub_hide_shorts: false,
            new_profile_name: String::new(),
            rename_profile_name: String::new(),
            confirm_delete_profile: None,
            confirm_restore_backup: None,
            import_path_input: String::new(),
            clear_days_input: 7,
            confirm_clear_activity: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum UiAction {
    Appearance(crate::storage::global::Scheme),
    ToggleSidebar,
    /// FP4.5A: toggle between Watch and the floating mini-player (I key and
    /// the mini-player button).
    ToggleMiniPlayer,
    CloseMini,
    Back,
    Forward,
    SelectTab(BrowseTab),
    /// Dedicated Shorts feed: open the immersive Shorts player backed by the
    /// dedicated recommendation feed (`YtApp.shorts_feed`).
    OpenShortsFeed,
    /// Google account library: open the signed-in account's playlists page
    /// (`YtApp.account_playlists` — separate from the local Playlists section).
    OpenAccountPlaylists,
    /// Google account library: open the signed-in account's Liked-videos page
    /// (`YtApp.account_liked` — separate from the local Favorites section).
    OpenAccountLikedVideos,
    OpenLibrary(LibrarySection),
    TogglePrivateSession,
    SwitchProfile(i64),
    /// Browsing identities: select the connected Google account as the
    /// active browsing identity (`YtApp::select_browsing_identity(Account)` —
    /// authenticated recommendations, account library routes and authorized
    /// account actions). Requires a connected account (never issues a
    /// sign-in); a no-op when already browsing as the account.
    SelectAccountBrowsing,
    SubmitSearch(String),
    EditSearch,
    RefreshBrowse,
    LoadMoreBrowse,
    /// FP4.5D.11A.2E: explicit Retry (footer button) re-arms the failed
    /// continuation token; automatic proximity loading keeps using `LoadMoreBrowse`.
    RetryBrowse,
    /// Dedicated Shorts feed: re-arm the failed shorts seed/page (the same
    /// genuine upstream token is re-issued).
    RetryShortsFeed,
    /// Google account library: request the next playlists page on scroll.
    LoadMoreAccountPlaylists,
    /// Google account library: request the next liked-videos page on scroll.
    LoadMoreAccountLikedVideos,
    /// Google account library: re-arm the failed account playlists seed/page
    /// (the same genuine upstream token is re-issued).
    RetryAccountPlaylists,
    /// Google account library: re-arm the failed liked-videos seed/page
    /// (the same genuine upstream token is re-issued).
    RetryAccountLikedVideos,
    /// Account playlist management: force a fresh build of the signed-in
    /// account's playlists list (also happens automatically after a confirmed
    /// playlist creation). No-op for guest / private sessions.
    ///
    RefreshAccountPlaylists,
    /// Account playlist management: create a Google-account playlist with an
    /// explicit title and privacy selection (`playlist/create` — the confirmed
    /// upstream response supplies the genuine playlist ID; the account
    /// playlists list refreshes after confirmation).
    AccountCreatePlaylist {
        title: String,
        privacy: crate::api::PlaylistPrivacy,
    },
    /// Account playlist management: add a normal video or Short to the chosen
    /// editable account playlist (`browse/edit_playlist`
    /// `ACTION_ADD_VIDEO`; the destination comes from the eligible account
    /// playlists list, never a local collection id).
    AccountAddVideoToPlaylist {
        playlist_id: String,
        video_id: String,
    },
    /// Account playlist management: remove one specific playlist entry from
    /// the signed-in account's playlist (`browse/edit_playlist`
    /// `ACTION_REMOVE_VIDEO` keyed by the genuine per-occurrence `setVideoId`
    /// — other occurrences of the same video stay untouched).
    AccountRemovePlaylistItem {
        playlist_id: String,
        set_video_id: String,
    },
    /// Account playlist management (Part 2): rename a Google-account
    /// playlist to a new title (`browse/edit_playlist`
    /// `ACTION_SET_PLAYLIST_NAME`). The title is validated before any
    /// request; the affected metadata refreshes after the confirmed
    /// success.
    AccountRenamePlaylist {
        playlist_id: String,
        title: String,
    },
    /// Account playlist management (Part 2): delete a Google-account
    /// playlist (`playlist/delete`). This is the **explicit deletion
    /// action** the frontend confirmation dialog emits — destructive,
    /// never blindly retried; the playlist leaves the account views only
    /// after upstream confirms the deletion.
    AccountDeletePlaylist {
        playlist_id: String,
    },
    /// Account playlist management (Part 2): remove a video from the
    /// signed-in account's Liked videos (the existing verified unlike
    /// operation `like/removelike`; the local Favorites collection is a
    /// separate local library and is never touched by this flow).
    AccountRemoveFromLikedVideos {
        video_id: String,
    },
    ApplyChip(ChipOption),
    SearchChannel {
        channel_id: String,
        params: Option<String>,
        query: String,
    },
    FilterSearch(SearchFilter),
    FilterSearchParams(Option<String>),
    OpenRemote(RemoteTarget),
    OpenChannelTab(RemoteTarget, Option<String>),
    OpenExternalUrl(String),
    OpenYouTubeInput(String),
    CopyText(String),
    OpenQueue,
    Enqueue {
        video_id: String,
        next: bool,
    },
    EnqueueCard {
        card: crate::api::VideoCard,
        next: bool,
    },
    PlayRemotePlaylistFrom {
        playlist_id: String,
        start_video_id: String,
    },
    RemotePlaylist(PlaylistAction),
    PlayQueued(usize),
    PrevQueue,
    NextQueue,
    MoveQueued {
        index: usize,
        up: bool,
    },
    ReorderQueue {
        from: usize,
        to: usize,
    },
    RemoveQueued(usize),
    ClearQueue,
    ShuffleQueue,
    CycleRepeatMode,
    AutoplayQueue,
    SetAutoplayPolicy(AutoplayPolicy),
    SetPersistQueue(bool),
    CopyVideoLink {
        video_id: String,
        start: Option<u64>,
    },
    OpenVideoInBrowser(String),
    SaveVideo {
        card: crate::api::VideoCard,
        kind: CollectionKind,
    },
    AddCardToPlaylist {
        collection_id: i64,
        card: crate::api::VideoCard,
    },
    MarkWatched {
        card: crate::api::VideoCard,
        watched: bool,
    },
    HideVideoLocally(String),
    UndoHideFilter,
    BlockChannel(String),
    UnblockChannel(String),
    AddBlockedKeyword(String),
    RemoveBlockedKeyword(String),
    SetHideShorts(bool),
    SetHideWatched(bool),
    SetHideUpcoming(bool),
    ToggleBypassFilters,
    FilterSubChannel(Option<String>),
    ToggleSubUnwatchedOnly,
    ToggleSubHideShorts,

    ToggleHwdec,
    OpenWatch(String),
    /// Card-click watch navigation carrying the clicked thumbnail rect for the
    /// shared-element morph plus the already-cached thumbnail URL (fixes the
    /// documented video-switch thumbnail delay).
    OpenWatchMorph {
        id: String,
        thumb_url: String,
        from: Rect,
    },
    RetryWatch,
    ShortsPrev,
    ShortsNext,
    ShortsToggleComments,
    ShortsToggleLoop,
    TogglePause,
    #[allow(dead_code)]
    Stop,
    ToggleMute,
    SetVolume(f64),
    SetSpeed(f64),
    ToggleLoudnorm,
    #[cfg_attr(not(test), allow(dead_code))]
    ToggleLoop,
    #[allow(dead_code)]
    ToggleAutoplay,
    SelectToneMapping(ToneMapping),
    ToggleInterpolation,
    SelectAudioDevice(String),
    RefreshAudioDevices,
    FrameStep(bool),
    TakeScreenshot,
    ToggleStats,
    SelectBufferProfile(BufferProfile),
    SelectPowerMode(PowerMode),
    Seek(f64),
    ScrubSeek(f64),
    SeekRelative(f64),
    ToggleFullscreen,
    SelectQuality(QualityMode),
    SetDefaultVideoQuality(QualityMode),
    SetDefaultShortsQuality(QualityMode),
    SelectAudioLang(Option<String>),
    SaveAudioPreference,
    UndoSponsorSkip,
    GoLive,
    LoadMoreRelated,
    SelectCaption(Option<usize>),
    SelectCaptionTranslated {
        track: usize,
        tlang: Option<String>,
    },
    SetSubFontScale(f32),
    SetSubBottomMargin(f32),
    SetSubBgAlpha(u8),
    CopyTranscript {
        with_timestamps: bool,
    },
    ChapterStep(bool),
    ToggleSponsorBlock,
    ToggleSbCategory(String),
    ToggleSbExcludeCurrentChannel,
    SetRydEnabled(bool),
    SetDeArrowEnabled(bool),
    ToggleDeArrowOriginal,
    ToggleLiveChat,
    SortComments(String),
    ToggleExpandComment(String),
    LoadMoreComments,
    LoadReplies {
        parent: String,
        token: String,
    },
    HideReplies,
    AccountPerform(AccountActionKind),
    SignIn,
    SignOut,

    // Watch local actions
    ToggleSubscribeCurrent,
    ToggleWatchLaterCurrent,
    ToggleFavoriteCurrent,
    AddCurrentToPlaylist(i64),
    RestartVideo,

    // Local history & search history
    QueryHistory {
        query: String,
        offset: usize,
    },
    DeleteHistoryEntry(String),
    DeleteHistoryRangeDays(u32),
    ClearAllHistory,
    DeleteSearchEntry(String),
    ClearSearchHistory,

    // Local subscriptions
    AddManualSubscription {
        channel_id: String,
        channel_name: String,
        group_name: String,
    },
    UnsubscribeChannel(String),
    QuerySubscriptions {
        query: String,
        sort: SubscriptionSort,
    },
    #[cfg_attr(not(test), allow(dead_code))]
    RefreshSubscriptions,

    // Collections (Playlists / Watch Later / Favorites)
    SelectCollection(i64),
    CreatePlaylist(String),
    RenamePlaylist {
        id: i64,
        name: String,
    },
    DeletePlaylist(i64),
    PlayCollection {
        collection_id: i64,
        start_video_id: Option<String>,
    },
    QueueCollection(i64),
    RemoveCollectionItem {
        collection_id: i64,
        video_id: String,
    },
    MoveCollectionItem {
        collection_id: i64,
        video_id: String,
        destination: crate::storage::models::CollectionMove,
    },
    TransferCollectionItem {
        from_collection_id: i64,
        to_collection_id: i64,
        video_id: String,
        move_item: bool,
    },
    QueryCollectionItems {
        collection_id: i64,
        query: String,
        offset: usize,
    },

    // Profiles, privacy, cache, backup, import/export
    CreateProfile(String),
    RenameProfile {
        id: i64,
        name: String,
    },
    DeleteProfile(i64),
    SetRecordWatchHistory(bool),
    SetRecordSearchHistory(bool),
    SetAutoResume(bool),
    SetHistoryRetention(Option<u32>),
    SetSearchHistoryLimit(usize),
    SetBackgroundPlayback(bool),
    SetDiskThumbBudgetMb(u64),
    SetMetaCacheEnabled(bool),
    SetAutoOfflineFallback(bool),
    SetContentRegion(Option<String>),
    SetBackupRetention(usize),
    ClearCachesOnly,
    ClearProfileActivityData,
    RefreshStorageStats,
    ExportLibraryJson,
    ExportSubscriptionsCsv,
    ExportPlaylistCsv(i64),
    ImportLibraryFile(String),
    CreateBackupNow,
    RestoreBackupFile(PathBuf),
    DeleteBackupFile(String),

    // Phase 7: Native desktop integrations
    TogglePip,
    ReturnToWatch,
    /// Return from the mini-player video stage, carrying its rect for the
    /// existing mini -> watch shared-element morph (reused from the FP4.5A
    /// floating mini-player's expand button).
    ReturnToWatchMorph {
        from: Rect,
    },
    ToggleAudioOnly,
    ToggleAlwaysOnTop,
    SetPipAlwaysOnTop(bool),
    WindowMinimize,
    WindowToggleMaximize,
    WindowClose,
    WindowStartDrag,
    FocusSearchBar,
    PasteAndOpenLink,
    ConfirmExitApp,
    SetSmtcEnabled(bool),
    SetTrayEnabled(bool),
    SetCloseBehavior(CloseBehavior),
    SetTaskbarProgress(bool),
    SetKeepDisplayAwake(bool),
    SetPauseOnScreenLock(bool),
    SetScrollWheelVolume(bool),
    SetSingleInstance(bool),
    SetGlobalHotkeysEnabled(bool),
    BeginShortcutRebind(String),
    CancelShortcutRebind,
    ResetShortcuts,
    SetNotificationsEnabled(bool),
    SetNotifyNewUploads(bool),
    SetNotifyLivePremieres(bool),
    SetNotifyBackgroundErrors(bool),
    SetLaunchAtStartup(bool),
    SetStartMinimized(bool),
    SetProtocolRegistered(bool),
    SetDiscordRpcEnabled(bool),
    SetReducedMotion(bool),

    // Phase 8: Diagnostics & verified updates
    ExportDiagnostics,
    CheckForUpdates,
    SetUpdateChannel(crate::platform::updater::UpdateChannel),
    SetUpdateAutoCheck(bool),

    // Download manager backend (the Downloads page contract — see
    // docs/DOWNLOAD_MANAGER_BACKEND_HANDOFF.md). The UI page ships later;
    // these actions drive the backend today and in tests.
    /// Ask the download manager for the selectable qualities of a video
    /// (async — the answer arrives through the manager's events).
    // ponytail: Downloads-page contract — the future page emits this.
    #[allow(dead_code)]
    DownloadQueryOptions {
        video_id: String,
    },
    /// Enqueue a download (active local profile; refused during private
    /// sessions).
    // ponytail: Downloads-page contract — the future page emits this.
    #[allow(dead_code)]
    DownloadEnqueue {
        request: crate::downloads::DownloadRequest,
    },
    /// Pause a queued/running download (keeps the partial file).
    // ponytail: Downloads-page contract — the future page emits this.
    #[allow(dead_code)]
    DownloadPause(u64),
    /// Resume a paused download.
    // ponytail: Downloads-page contract — the future page emits this.
    #[allow(dead_code)]
    DownloadResume(u64),
    /// Cancel a queued/running download (discards the partial file).
    // ponytail: Downloads-page contract — the future page emits this.
    #[allow(dead_code)]
    DownloadCancel(u64),
    /// Re-arm a failed or cancelled download.
    // ponytail: Downloads-page contract — the future page emits this.
    #[allow(dead_code)]
    DownloadRetry(u64),
    /// Delete a download (record always; files when `remove_files`).
    // ponytail: Downloads-page contract — the future page emits this.
    #[allow(dead_code)]
    DownloadDelete {
        download_id: u64,
        remove_files: bool,
    },
    /// Resume all interrupted downloads of the active profile (after an
    /// application restart).
    // ponytail: Downloads-page contract — the future page emits this.
    #[allow(dead_code)]
    DownloadResumeInterrupted,
    /// Play a finished download offline through libmpv.
    // ponytail: Downloads-page contract — the future page emits this.
    #[allow(dead_code)]
    DownloadPlay(u64),
}

impl UiAction {
    pub fn changes_persisted_setting(&self) -> bool {
        matches!(
            self,
            Self::ToggleHwdec
                | Self::ToggleMute
                | Self::SetVolume(_)
                | Self::SetSpeed(_)
                | Self::ToggleLoudnorm
                | Self::ToggleLoop
                | Self::ToggleAutoplay
                | Self::SelectToneMapping(_)
                | Self::ToggleInterpolation
                | Self::SelectBufferProfile(_)
                | Self::SelectPowerMode(_)
                | Self::SetDefaultVideoQuality(_)
                | Self::SetDefaultShortsQuality(_)
                | Self::SaveAudioPreference
                | Self::SelectCaption(_)
                | Self::SelectCaptionTranslated { .. }
                | Self::SetSubFontScale(_)
                | Self::SetSubBottomMargin(_)
                | Self::SetSubBgAlpha(_)
                | Self::ToggleSponsorBlock
                | Self::ToggleSbCategory(_)
                | Self::ToggleSbExcludeCurrentChannel
                | Self::SetRydEnabled(_)
                | Self::SetDeArrowEnabled(_)
                | Self::SetAutoplayPolicy(_)
                | Self::SetPersistQueue(_)
                | Self::CycleRepeatMode
                | Self::SetHideShorts(_)
                | Self::SetHideWatched(_)
                | Self::SetHideUpcoming(_)
                | Self::BlockChannel(_)
                | Self::UnblockChannel(_)
                | Self::AddBlockedKeyword(_)
                | Self::RemoveBlockedKeyword(_)
                | Self::TogglePrivateSession
                | Self::SetRecordWatchHistory(_)
                | Self::SetRecordSearchHistory(_)
                | Self::SetAutoResume(_)
                | Self::SetHistoryRetention(_)
                | Self::SetSearchHistoryLimit(_)
                | Self::SetBackgroundPlayback(_)
        )
    }
}

pub struct WatchControls<'a> {
    pub status: &'a PlaybackStatus,
    /// True only for an *active* broadcast (LIVE badge / live readout).
    /// Archived broadcasts and ordinary videos are false.
    pub is_live: bool,
    /// D4B.1 (DVR pass): the active broadcast supports DVR-window seeking.
    /// Seeking itself is still range-validated in the app layer.
    pub dvr_enabled: bool,
    pub quality: QualityMode,
    pub variants: &'a [(u64, Vec<u64>)],
    /// FP4.7: advertised quality tier of the currently playing stream
    /// (`current_quality_tier`); `0` = unknown (live HLS / audio-only).
    pub playing_tier: u64,
    pub has_hls: bool,
    pub audio_tracks: &'a [AudioTrackChoice],
    pub selected_audio_lang: Option<&'a str>,
    pub captions: &'a [CaptionTrack],
    pub translation_languages: &'a [CaptionTranslationLang],
    pub selected_caption: Option<usize>,
    pub selected_tlang: Option<&'a str>,
    pub sub_font_scale: f32,
    pub sub_bottom_margin: f32,
    pub sub_bg_alpha: u8,
    pub chapters: &'a [crate::api::Chapter],
    pub sponsor_segments: &'a [crate::api::SkipSegment],
    pub sponsor_skip: bool,
    pub sb_categories: &'a str,
    pub sb_channel_excluded: bool,
    pub ryd_enabled: bool,
    pub dearrow_enabled: bool,
    pub repeat_mode: RepeatMode,
    pub autoplay_policy: AutoplayPolicy,
    pub fullscreen: bool,
    pub pip_open: bool,
    pub audio_only: bool,
    pub volume: f64,
    pub speed: f64,
    pub loudnorm: bool,
    pub tone_mapping: ToneMapping,
    pub safe_mode: bool,
    pub interpolation: bool,
    pub audio_devices: &'a [AudioDeviceEntry],
    pub selected_audio_device: &'a str,
    pub show_stats: bool,
    pub buffer_profile: BufferProfile,
    pub power_mode: PowerMode,
}

pub fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    let h = s / 3600;
    if h > 0 {
        format!("{h}:{:02}:{:02}", (s % 3600) / 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

pub fn fit_aspect(avail: Vec2, vw: i64, vh: i64) -> Vec2 {
    if avail.x <= 0.0 || avail.y <= 0.0 {
        return Vec2::ZERO;
    }
    let ratio = if vw > 0 && vh > 0 {
        vw as f32 / vh as f32
    } else {
        16.0 / 9.0
    };
    if avail.x / avail.y > ratio {
        vec2(avail.y * ratio, avail.y)
    } else {
        vec2(avail.x, avail.x / ratio)
    }
}
