use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use tokio::sync::Semaphore;
use tokio::task::{AbortHandle, JoinHandle};

use crate::api::{
    AccountActionKind, AccountLikedPage, AccountMutationOutcome, AccountPlaylistsPage, BrowsePage,
    CaptionCue, Comment, DeArrowInfo, FeedEntry, GuestRelatedPage, InnerTubeSession,
    LiveChatMessage, PlayerStreams, PlaylistAction, RemoteTarget, RydVotes, SearchFilter,
    ShortsFeedPage, ShortsFeedSeed, SkipSegment, VideoCard, WatchDetails, WatchLoad,
};
use crate::auth::{self, Session};
use crate::error::AppError;
use crate::storage::{CachedFeed, CachedSearch, CachedWatchMeta, StorageCmd};
use crate::streams::resolver;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowseTab {
    Home,
    Subscriptions,
    Music,
    Gaming,
    Live,
    Podcasts,
    History,
    WatchLater,
}

impl BrowseTab {
    #[allow(dead_code)]
    pub const ALL: [Self; 8] = [
        Self::Home,
        Self::Subscriptions,
        Self::Music,
        Self::Gaming,
        Self::Live,
        Self::Podcasts,
        Self::History,
        Self::WatchLater,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Subscriptions => "Subs",
            Self::Music => "Music",
            Self::Gaming => "Gaming",
            Self::Live => "Live",
            Self::Podcasts => "Podcasts",
            Self::History => "History",
            Self::WatchLater => "Watch Later",
        }
    }

    pub fn requires_auth(self) -> bool {
        matches!(self, Self::Subscriptions | Self::History | Self::WatchLater)
    }

    pub fn browse_target(self) -> (&'static str, Option<&'static str>) {
        match self {
            Self::Home => ("FEwhat_to_watch", None),
            Self::Subscriptions => ("FEsubscriptions", None),
            Self::Music => ("UC-9-kyTW8ZkZNDHQJ6FgpwQ", None),
            Self::Gaming => ("UCOpNcN46UbXVtpKMrmU4Abg", None),
            Self::Live => ("UC4R8DWoMoI7CAwX8_LjQHig", None),
            Self::Podcasts => ("FEpodcasts_destination", Some("qgcCCAE%3D")),
            Self::History => ("FEhistory", None),
            Self::WatchLater => ("VLWL", None),
        }
    }
}

pub enum BgMessage {
    Feed {
        epoch: u64,
        gen_id: u64,
        tab: BrowseTab,
        cards: Result<BrowsePage, AppError>,
    },
    FeedCached {
        epoch: u64,
        gen_id: u64,
        tab: BrowseTab,
        cards: Vec<VideoCard>,
        is_stale: bool,
    },
    Search {
        epoch: u64,
        gen_id: u64,
        query: String,
        cards: Result<BrowsePage, AppError>,
    },
    SearchCached {
        epoch: u64,
        gen_id: u64,
        query: String,
        entries: Vec<FeedEntry>,
        is_stale: bool,
    },
    Suggestions {
        epoch: u64,
        request: u64,
        query: String,
        result: Vec<String>,
    },
    RemotePlaylist {
        epoch: u64,
        gen_id: u64,
        action: PlaylistAction,
        result: Result<BrowsePage, AppError>,
    },
    Discovery {
        epoch: u64,
        gen_id: u64,
        append: bool,
        /// FP4.6C fix: confirmed-subscription-mutation count at request time; a
        /// channel-page answer may only confirm while no newer mutation settled.
        sub_seq: u64,
        result: Result<BrowsePage, AppError>,
    },
    Watch {
        epoch: u64,
        gen_id: u64,
        video_id: String,
        sub_seq: u64,
        res: Result<Box<WatchLoad>, AppError>,
    },
    WatchCachedMeta {
        epoch: u64,
        gen_id: u64,
        video_id: String,
        details: Box<WatchDetails>,
        reason: String,
    },
    SubChannelRefreshed {
        epoch: u64,
        profile_epoch: u64,
        channel_id: String,
        avatar_url: Option<String>,
        items: Result<Vec<VideoCard>, AppError>,
    },
    SubscriptionRefreshFinished(u64),
    Related {
        epoch: u64,
        gen_id: u64,
        token: String,
        result: Result<BrowsePage, AppError>,
    },
    /// Signed-out Home Feed Part B1: the personalized guest Home's related
    /// recommendations. `guest_gen` is the guest-feed generation the answer
    /// belongs to; `profile_epoch` the profile it was read for. Dropped unless
    /// both still match (stale-response rejection).
    GuestRelated {
        epoch: u64,
        guest_gen: u64,
        profile_epoch: u64,
        result: Result<Vec<GuestRelatedPage>, AppError>,
    },
    /// Signed-out Home Feed Part B2: the next page of a guest related list,
    /// fetched with a genuine upstream continuation token (never a fabricated
    /// one). Same staleness guards as `GuestRelated`.
    GuestRelatedContinuation {
        epoch: u64,
        guest_gen: u64,
        profile_epoch: u64,
        result: Result<GuestRelatedPage, AppError>,
    },
    /// Dedicated Shorts feed: the seedless initial discovery answer (the
    /// first Short plus the genuine sequence continuation). `gen` is the
    /// shorts-feed generation the answer belongs to; answers from an
    /// abandoned session are rejected app-side by generation.
    ShortsFeedSeed {
        epoch: u64,
        gen_id: u64,
        result: Result<ShortsFeedSeed, AppError>,
    },
    /// Dedicated Shorts feed: one continuation page of the reel sequence,
    /// fetched with a genuine upstream token. Same generation guards as
    /// `ShortsFeedSeed`.
    ShortsFeedPage {
        epoch: u64,
        gen_id: u64,
        result: Result<ShortsFeedPage, AppError>,
    },
    /// Google account library: the signed-in account's playlists page
    /// (`FEplaylist_aggregation`). `gen_id` is the account-playlists session
    /// generation the answer belongs to; answers from an abandoned session
    /// are rejected app-side by generation.
    AccountPlaylistsPage {
        epoch: u64,
        gen_id: u64,
        result: Result<AccountPlaylistsPage, AppError>,
    },
    /// Google account library: the next playlists page, fetched with a
    /// genuine upstream continuation token. Same generation guards as
    /// `AccountPlaylistsPage`.
    AccountPlaylistsMore {
        epoch: u64,
        gen_id: u64,
        result: Result<AccountPlaylistsPage, AppError>,
    },
    /// Google account library: the signed-in account's Liked-videos page
    /// (`VLLL`). Same generation guards as `AccountPlaylistsPage`.
    AccountLikedPage {
        epoch: u64,
        gen_id: u64,
        result: Result<AccountLikedPage, AppError>,
    },
    /// Google account library: the next Liked-videos page, fetched with a
    /// genuine upstream continuation token. Same generation guards as
    /// `AccountPlaylistsPage`.
    AccountLikedMore {
        epoch: u64,
        gen_id: u64,
        result: Result<AccountLikedPage, AppError>,
    },
    RecoveredStreams {
        epoch: u64,
        gen_id: u64,
        video_id: String,
        res: Result<Box<PlayerStreams>, AppError>,
    },
    /// D4D Task B: the one-shot quality-inventory revalidation after a recovery answered
    /// with a narrower format set than the video was playing with (the fallback-client
    /// cap). Same resolve as `RecoveredStreams`, but the handler only ever adopts a
    /// strictly fuller inventory — it never reloads playback and never schedules itself
    /// again, so the recheck is bounded per degradation event.
    QualityRecheck {
        epoch: u64,
        gen_id: u64,
        video_id: String,
        res: Result<Box<PlayerStreams>, AppError>,
    },
    Comments {
        epoch: u64,
        reply_to: Option<String>,
        token: String,
        gen_id: u64,
        video_id: String,
        res: Result<(Vec<Comment>, Option<String>), AppError>,
    },
    Captions {
        epoch: u64,
        gen_id: u64,
        video_id: String,
        idx: usize,
        res: Result<Vec<CaptionCue>, AppError>,
    },
    SponsorSegments {
        epoch: u64,
        gen_id: u64,
        video_id: String,
        segs: Vec<SkipSegment>,
    },
    RydVotes {
        epoch: u64,
        gen_id: u64,
        video_id: String,
        votes: Option<RydVotes>,
    },
    DeArrow {
        epoch: u64,
        gen_id: u64,
        video_id: String,
        info: Option<DeArrowInfo>,
    },
    LiveChat {
        epoch: u64,
        gen_id: u64,
        video_id: String,
        res: Result<(Vec<LiveChatMessage>, Option<String>, u64), AppError>,
    },
    AccountActionDone {
        epoch: u64,
        video_id: Option<String>,
        action: AccountActionKind,
        res: Result<AccountMutationOutcome, AppError>,
    },
    /// FP4.6C: verified authenticated subscription state for a channel, from a
    /// dedicated channel `browse` refresh (channel revisit / sign-in while a channel
    /// page is open, or a watch page whose own response carried no state). Only sent
    /// when YouTube answered the credentialed request logged-in and stated the state;
    /// `sub_seq` is the confirmed-mutation count at request time so an older initial
    /// fetch can never overwrite a newer confirmed mutation.
    AccountSub {
        epoch: u64,
        channel_id: String,
        subscribed: bool,
        sub_seq: u64,
    },
    ChannelAbout {
        epoch: u64,
        channel_id: String,
        about: crate::api::ChannelAbout,
    },
    LoginResult(Result<Session, AppError>),
    /// Google account metadata answer (Part C): the display name and the
    /// genuine profile-picture URL from the same `account/account_menu`
    /// response (the avatar is `None` when the response carried no usable
    /// artwork). Stale epoch/login answers are rejected app-side.
    AccountMetadata {
        epoch: u64,
        login_id: u64,
        name: Option<String>,
        avatar: Option<String>,
    },
    UpdateCheckDone(Result<crate::platform::updater::UpdateCheckResult, AppError>),
    ConnectivityProbe {
        online: bool,
    },
    Error(AppError),
}

/// The bounded-convergence condition of an account playlists list refresh:
/// YouTube's `FEplaylist_aggregation` read lags behind a confirmed write
/// (the documented read-after-write lag the post-create refresh already
/// handles), so the refresh re-reads the list until this condition holds
/// (max 5 attempts, 250 ms linear backoff, immediate error stop; the final
/// upstream page is always returned as authoritative — nothing is spliced
/// locally). Every condition reads only genuine parsed upstream metadata
/// (the entry's presence, its parsed advertised count, or its title).
#[derive(Clone, Debug)]
enum PlaylistListConvergence {
    /// A plain single read (no convergence condition).
    Once,
    /// The created playlist ID appears in the list (post-create refresh).
    UntilPresent(String),
    /// The deleted playlist ID is gone from the list (post-delete refresh).
    UntilAbsent(String),
    /// The renamed playlist's title matches the confirmed new name.
    UntilTitle { playlist_id: String, title: String },
    /// The mutated playlist's advertised item count reflects the confirmed
    /// add (+1) / remove (-1) of one entry occurrence.
    UntilCount { playlist_id: String, count: usize },
}

impl PlaylistListConvergence {
    fn reached(&self, page: &crate::api::AccountPlaylistsPage) -> bool {
        let entry_of = |id: &str| {
            page.playlists.iter().find(|entry| {
                matches!(
                    &entry.link.target,
                    crate::api::RemoteTarget::Playlist(target) if target == id
                )
            })
        };
        match self {
            PlaylistListConvergence::Once => true,
            PlaylistListConvergence::UntilPresent(id) => page.contains_playlist(id),
            PlaylistListConvergence::UntilAbsent(id) => !page.contains_playlist(id),
            PlaylistListConvergence::UntilTitle { playlist_id, title } => {
                entry_of(playlist_id).is_some_and(|entry| entry.link.title == *title)
            }
            PlaylistListConvergence::UntilCount { playlist_id, count } => {
                // A count convergence can only be verified when the playlist
                // is still listed with a parseable plain count; anything
                // else (gone or unparseable) settles immediately with the
                // authoritative page rather than fabricating a match.
                entry_of(playlist_id)
                    .is_some_and(|entry| entry.advertised_count().is_some_and(|n| n == *count))
            }
        }
    }
}

#[derive(Default)]
struct TaskSlots {
    list: Option<AbortHandle>,
    suggestions: Option<AbortHandle>,
    watch: Option<AbortHandle>,
    related: Option<AbortHandle>,
    sponsor: Option<AbortHandle>,
    comments: Option<AbortHandle>,
    replies: Option<AbortHandle>,
    captions: Option<AbortHandle>,
    ryd: Option<AbortHandle>,
    dearrow: Option<AbortHandle>,
    live_chat: Option<AbortHandle>,
    account_action: Option<AbortHandle>,
    account: Option<AbortHandle>,
    subs: Option<AbortHandle>,
    watch_stats: Option<AbortHandle>,
    account_sub: Option<AbortHandle>,
    channel_about: Option<AbortHandle>,
    guest_related: Option<AbortHandle>,
    connectivity: Option<AbortHandle>,
    shorts_feed: Option<AbortHandle>,
    account_playlists: Option<AbortHandle>,
    account_liked: Option<AbortHandle>,
    /// D4D Task B: the single in-flight quality-inventory revalidation (separate slot so a
    /// recheck can never cancel or be cancelled by a real recovery resolve).
    quality_recheck: Option<AbortHandle>,
}

fn replace_slot(slot: &mut Option<AbortHandle>, handle: JoinHandle<()>) {
    if let Some(prev) = slot.replace(handle.abort_handle()) {
        prev.abort();
    }
}

fn abort_slot(slot: &mut Option<AbortHandle>) {
    if let Some(prev) = slot.take() {
        prev.abort();
    }
}

pub struct Backend {
    rt: tokio::runtime::Runtime,
    pub api: Arc<InnerTubeSession>,
    tx: Sender<BgMessage>,
    rx: Receiver<BgMessage>,
    tasks: Mutex<TaskSlots>,
    cache_tx: Mutex<Option<SyncSender<StorageCmd>>>,
    private_mode: Arc<AtomicBool>,
    meta_cache_enabled: Arc<AtomicBool>,
    offline_fallback: Arc<AtomicBool>,
    /// FP4.6C fix: monotonically increasing count of confirmed Google-account
    /// subscription mutations. Status fetches snapshot it at request time; answers
    /// whose snapshot no longer matches are older than a newer confirmed mutation
    /// and must never overwrite it.
    sub_seq: Arc<AtomicU64>,
}

impl Backend {
    pub fn new(saved_session: Option<Session>) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(4)
            .thread_name("yt-net")
            .enable_all()
            .build()
            .expect("tokio runtime");
        let api = Arc::new(InnerTubeSession::new(saved_session));
        let (tx, rx) = mpsc::channel();
        Self {
            rt,
            api,
            tx,
            rx,
            tasks: Mutex::new(TaskSlots::default()),
            cache_tx: Mutex::new(None),
            private_mode: Arc::new(AtomicBool::new(false)),
            meta_cache_enabled: Arc::new(AtomicBool::new(true)),
            offline_fallback: Arc::new(AtomicBool::new(true)),
            sub_seq: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn set_storage_hook(
        &self,
        cmd_tx: Option<SyncSender<StorageCmd>>,
        private_mode: Arc<AtomicBool>,
    ) {
        *self.cache_tx.lock().unwrap_or_else(|e| e.into_inner()) = cmd_tx;
        self.private_mode
            .store(private_mode.load(Ordering::Relaxed), Ordering::Relaxed);
    }

    /// Test-only constructor wrapping a pre-built `InnerTubeSession` (with a loopback
    /// mock origin) so backend tasks can be exercised without real network traffic.
    #[cfg(test)]
    pub fn with_api(api: Arc<InnerTubeSession>) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(4)
            .thread_name("yt-net-test")
            .enable_all()
            .build()
            .expect("tokio runtime");
        let (tx, rx) = mpsc::channel();
        Self {
            rt,
            api,
            tx,
            rx,
            tasks: Mutex::new(TaskSlots::default()),
            cache_tx: Mutex::new(None),
            private_mode: Arc::new(AtomicBool::new(false)),
            meta_cache_enabled: Arc::new(AtomicBool::new(true)),
            offline_fallback: Arc::new(AtomicBool::new(true)),
            sub_seq: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn set_private_mode(&self, enabled: bool) {
        self.private_mode.store(enabled, Ordering::Relaxed);
    }

    pub fn set_cache_preferences(&self, enabled: bool, offline_fallback: bool) {
        self.meta_cache_enabled.store(enabled, Ordering::Relaxed);
        self.offline_fallback
            .store(offline_fallback, Ordering::Relaxed);
    }

    fn cache_sender(&self) -> Option<SyncSender<StorageCmd>> {
        self.cache_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn runtime_handle(&self) -> tokio::runtime::Handle {
        self.rt.handle().clone()
    }

    /// FP4.6C fix: the current confirmed-subscription-mutation count. Status
    /// answers carrying an older snapshot describe a pre-mutation upstream state.
    pub fn account_sub_seq(&self) -> u64 {
        self.sub_seq.load(Ordering::Acquire)
    }

    pub fn try_recv(&self) -> Option<BgMessage> {
        self.rx.try_recv().ok()
    }

    #[cfg(test)]
    pub fn send_test(&self, msg: BgMessage) {
        let _ = self.tx.send(msg);
    }

    pub fn abort_list(&self) {
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        abort_slot(&mut slots.list);
        // Signed-out Home Feed Part B1: a list reset abandons any in-flight
        // guest related build as well (its answers are generation-guarded
        // anyway; this also stops the network work).
        abort_slot(&mut slots.guest_related);
    }

    pub fn abort_suggestions(&self) {
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        abort_slot(&mut slots.suggestions);
    }

    pub fn fetch_suggestions(&self, request: u64, query: String, ctx: &egui::Context) {
        let api = Arc::clone(&self.api);
        let privacy = Arc::clone(&self.private_mode);
        let epoch = api.epoch();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let handle = self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            if privacy.load(Ordering::Relaxed) || api.epoch() != epoch {
                return;
            }
            if let Ok(result) = api.fetch_suggestions(&query).await
                && !privacy.load(Ordering::Relaxed)
                && api.epoch() == epoch
            {
                let _ = tx.send(BgMessage::Suggestions {
                    epoch,
                    request,
                    query,
                    result,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.suggestions, handle);
    }

    pub fn abort_captions(&self) {
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        abort_slot(&mut slots.captions);
    }

    pub fn abort_live_chat(&self) {
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        abort_slot(&mut slots.live_chat);
    }

    pub fn abort_watch_group(&self) {
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        abort_slot(&mut slots.watch);
        abort_slot(&mut slots.related);
        abort_slot(&mut slots.sponsor);
        abort_slot(&mut slots.comments);
        abort_slot(&mut slots.replies);
        abort_slot(&mut slots.captions);
        abort_slot(&mut slots.ryd);
        abort_slot(&mut slots.dearrow);
        abort_slot(&mut slots.live_chat);
    }

    pub fn abort_all(&self) {
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        abort_slot(&mut slots.list);
        abort_slot(&mut slots.suggestions);
        abort_slot(&mut slots.watch);
        abort_slot(&mut slots.related);
        abort_slot(&mut slots.sponsor);
        abort_slot(&mut slots.comments);
        abort_slot(&mut slots.replies);
        abort_slot(&mut slots.captions);
        abort_slot(&mut slots.ryd);
        abort_slot(&mut slots.dearrow);
        abort_slot(&mut slots.live_chat);
        abort_slot(&mut slots.account_action);
        abort_slot(&mut slots.account);
        abort_slot(&mut slots.subs);
        abort_slot(&mut slots.watch_stats);
        abort_slot(&mut slots.account_sub);
        abort_slot(&mut slots.channel_about);
        abort_slot(&mut slots.connectivity);
    }

    /// Lightweight HEAD reachability probe (zero body, no cookies/auth) used
    /// by the inline offline screen's 1-second retry loop.
    pub fn probe_connectivity(&self, ctx: &egui::Context) {
        let http = self.api.http.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let online = http
                .head("https://www.youtube.com/generate_204")
                .timeout(std::time::Duration::from_millis(900))
                .send()
                .await
                .is_ok();
            let _ = tx.send(BgMessage::ConnectivityProbe { online });
            ctx.request_repaint();
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.connectivity, h);
    }

    pub fn refresh_account_name(&self, ctx: &egui::Context) {
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            if let Ok(Some((login_id, name, avatar))) = api.fetch_account_name().await
                && api.epoch() == epoch
            {
                let _ = tx.send(BgMessage::AccountMetadata {
                    epoch,
                    login_id,
                    name: Some(name),
                    avatar,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.account, h);
    }

    /// Browsing identities: `fetch_feed` with an explicit cache scope.
    /// `cache_profile = Some(profile_id)` — local browsing: the public-feed
    /// disk cache applies, keyed to that profile (`feed:<tab>:<profile>`);
    /// `None` — account or private browsing: no feed caching at all (the
    /// legacy `account().is_some()` rule generalized to the active identity).
    pub fn fetch_feed(
        &self,
        gen_id: u64,
        tab: BrowseTab,
        cache_profile: Option<i64>,
        ctx: &egui::Context,
    ) {
        let epoch = self.api.epoch();
        let (browse_id, params) = tab.browse_target();
        let cache_key = feed_cache_key(tab, cache_profile);
        let cache_tx = self.cache_sender();
        let private = Arc::clone(&self.private_mode);
        let cache_enabled = Arc::clone(&self.meta_cache_enabled);
        let fallback = Arc::clone(&self.offline_fallback);
        let cache_allowed =
            !private.load(Ordering::Relaxed) && cache_enabled.load(Ordering::Relaxed);
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let cached = if cache_allowed
                && fallback.load(Ordering::Relaxed)
                && let (Some(key), Some(ct)) = (cache_key.as_deref(), &cache_tx)
            {
                lookup_feed_async(ct, key).await
            } else {
                None
            };
            if let Some(CachedFeed {
                cards, is_stale, ..
            }) = cached
                && api.epoch() == epoch
                && !private.load(Ordering::Relaxed)
            {
                let _ = tx.send(BgMessage::FeedCached {
                    epoch,
                    gen_id,
                    tab,
                    cards,
                    is_stale,
                });
                ctx.request_repaint();
            }

            let cards = api.discover_feed(browse_id, params).await;
            match &cards {
                Ok(list)
                    if !list.videos.is_empty()
                        && cache_allowed
                        && cache_enabled.load(Ordering::Relaxed)
                        && api.epoch() == epoch
                        && !private.load(Ordering::Relaxed)
                        && let (Some(key), Some(ct)) = (cache_key.as_deref(), &cache_tx) =>
                {
                    let _ = ct.try_send(StorageCmd::StoreFeedCache {
                        cache_key: key.to_owned(),
                        cards: list.videos.clone(),
                    });
                }
                _ => {}
            }
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::Feed {
                    epoch,
                    gen_id,
                    tab,
                    cards,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.list, h);
    }

    /// Browsing identities: `fetch_search` with an explicit cache scope.
    /// `cache_profile = Some(profile_id)` — local browsing: the anonymized
    /// search disk cache applies, keyed to that profile
    /// (`search:p<profile>:<hex>`); `None` — account or private browsing: no
    /// search caching (the legacy `account().is_none()` rule generalized to
    /// the active identity).
    pub fn fetch_search(
        &self,
        gen_id: u64,
        query: String,
        filter: SearchFilter,
        params: Option<String>,
        cache_profile: Option<i64>,
        ctx: &egui::Context,
    ) {
        let epoch = self.api.epoch();
        let cache_key = cache_profile.and_then(|profile_id| {
            crate::storage::profiled_search_cache_key(
                profile_id,
                &query,
                &format!("{filter:?}"),
                params.as_deref(),
            )
        });
        let cache_tx = self.cache_sender();
        let private = Arc::clone(&self.private_mode);
        let cache_enabled = Arc::clone(&self.meta_cache_enabled);
        let fallback = Arc::clone(&self.offline_fallback);
        let cache_allowed =
            !private.load(Ordering::Relaxed) && cache_enabled.load(Ordering::Relaxed);
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        // Search terms belong only to the current profile's opt-in search history; cache keys use hashed digests.
        let h = self.rt.spawn(async move {
            let cards = api.discover_search(&query, filter, params.as_deref()).await;
            match &cards {
                // FP4.5D.6B.1: cache the ordered typed entries (covers playlists/channels-only
                // results too); the shared feed_cache table is keyed by `search:<hex>`.
                Ok(page)
                    if !page.entries.is_empty()
                        && cache_allowed
                        && cache_enabled.load(Ordering::Relaxed)
                        && api.epoch() == epoch
                        && !private.load(Ordering::Relaxed)
                        && let (Some(key), Some(ct)) = (&cache_key, &cache_tx) =>
                {
                    let _ = ct.try_send(StorageCmd::StoreSearchCache {
                        cache_key: key.clone(),
                        entries: page.entries.clone(),
                    });
                }
                Err(e)
                    if cache_allowed
                        && fallback.load(Ordering::Relaxed)
                        && !matches!(e, AppError::Auth(_) | AppError::Unavailable(_))
                        && api.epoch() == epoch
                        && let (Some(key), Some(ct)) = (&cache_key, &cache_tx) =>
                {
                    if let Some(CachedSearch {
                        entries: cached,
                        is_stale,
                    }) = lookup_search_cache_async(ct, key).await
                        && api.epoch() == epoch
                        && !private.load(Ordering::Relaxed)
                    {
                        let _ = tx.send(BgMessage::SearchCached {
                            epoch,
                            gen_id,
                            query,
                            entries: cached,
                            is_stale,
                        });
                        ctx.request_repaint();
                        return;
                    }
                }
                _ => {}
            }
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::Search {
                    epoch,
                    gen_id,
                    query,
                    cards,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.list, h);
    }

    pub fn fetch_channel_search(
        &self,
        gen_id: u64,
        channel_id: String,
        params: Option<String>,
        query: String,
        ctx: &egui::Context,
    ) {
        self.fetch_discovery(gen_id, false, ctx, move |api| async move {
            api.discover_channel_search(&channel_id, params.as_deref(), &query)
                .await
        });
    }

    pub fn fetch_browse_replace(
        &self,
        gen_id: u64,
        search: bool,
        token: String,
        ctx: &egui::Context,
    ) {
        self.fetch_discovery(gen_id, false, ctx, move |api| async move {
            api.discover_next(search, &token).await
        });
    }

    pub fn fetch_remote(
        &self,
        gen_id: u64,
        target: RemoteTarget,
        params: Option<String>,
        ctx: &egui::Context,
    ) {
        self.fetch_discovery(gen_id, false, ctx, move |api| async move {
            api.discover_remote(&target, params.as_deref()).await
        });
    }

    pub fn collect_playlist(
        &self,
        gen_id: u64,
        id: String,
        action: PlaylistAction,
        ctx: &egui::Context,
    ) {
        let api = Arc::clone(&self.api);
        let epoch = api.epoch();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let handle = self.rt.spawn(async move {
            let result = api.collect_remote_playlist(id).await;
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::RemotePlaylist {
                    epoch,
                    gen_id,
                    action,
                    result,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.list, handle);
    }

    pub fn fetch_next(&self, gen_id: u64, search: bool, token: String, ctx: &egui::Context) {
        self.fetch_discovery(gen_id, true, ctx, move |api| async move {
            api.discover_next(search, &token).await
        });
    }

    fn fetch_discovery<Fut>(
        &self,
        gen_id: u64,
        append: bool,
        ctx: &egui::Context,
        request: impl FnOnce(Arc<InnerTubeSession>) -> Fut + Send + 'static,
    ) where
        Fut: std::future::Future<Output = Result<BrowsePage, AppError>> + Send,
    {
        let api = Arc::clone(&self.api);
        let epoch = api.epoch();
        let sub_seq = self.account_sub_seq();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let handle = self.rt.spawn(async move {
            let result = request(Arc::clone(&api)).await;
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::Discovery {
                    epoch,
                    gen_id,
                    append,
                    sub_seq,
                    result,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.list, handle);
    }

    /// Browsing identities: `fetch_watch` with an explicit cache scope.
    /// `cache_meta = true` — anonymous (local/legacy signed-out) browsing: the
    /// watch-metadata disk cache applies; `false` — account or private
    /// browsing: never cached (the legacy `account().is_none()` rule
    /// generalized to the active identity).
    pub fn fetch_watch(
        &self,
        gen_id: u64,
        video_id: String,
        cache_meta: bool,
        ctx: &egui::Context,
    ) {
        let epoch = self.api.epoch();
        let sub_seq = self.account_sub_seq();
        let cache_tx = self.cache_sender();
        let private = Arc::clone(&self.private_mode);
        let cache_enabled = Arc::clone(&self.meta_cache_enabled);
        let fallback = Arc::clone(&self.offline_fallback);
        let cache_allowed =
            cache_meta && !private.load(Ordering::Relaxed) && cache_enabled.load(Ordering::Relaxed);
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx_w = ctx.clone();
        let h_watch = self.rt.spawn(async move {
            let res = resolver::fetch_watch(&api, &video_id).await.map(Box::new);
            let use_cache = cache_allowed
                && api.epoch() == epoch
                && !private.load(Ordering::Relaxed)
                && cache_enabled.load(Ordering::Relaxed);
            match &res {
                Ok(load) if use_cache => {
                    if let Some(ct) = &cache_tx {
                        let _ = ct.try_send(StorageCmd::StoreVideoMeta {
                            video_id: video_id.clone(),
                            details: Box::new(load.details.clone()),
                        });
                    }
                }
                Err(e)
                    if use_cache
                        && fallback.load(Ordering::Relaxed)
                        && !matches!(e, AppError::Auth(_) | AppError::Unavailable(_))
                        && let Some(ct) = &cache_tx =>
                {
                    if let Some(meta) = lookup_video_meta_async(ct, &video_id).await
                        && api.epoch() == epoch
                    {
                        let reason = if meta.is_stale {
                            format!("{} (stale cached data)", e.user_message())
                        } else {
                            e.user_message()
                        };
                        let _ = tx.send(BgMessage::WatchCachedMeta {
                            epoch,
                            gen_id,
                            video_id,
                            details: Box::new(meta.details),
                            reason,
                        });
                        ctx_w.request_repaint();
                        return;
                    }
                }
                _ => {}
            }
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::Watch {
                    epoch,
                    gen_id,
                    video_id,
                    sub_seq,
                    res,
                });
                ctx_w.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.watch, h_watch);
    }

    pub fn cancel_sponsor_segments(&self) {
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        abort_slot(&mut slots.sponsor);
    }

    pub fn fetch_sponsor_segments_cfg(
        &self,
        gen_id: u64,
        video_id: String,
        categories: Vec<String>,
        ctx: &egui::Context,
    ) {
        let api = Arc::clone(&self.api);
        let private = Arc::clone(&self.private_mode);
        let epoch = api.epoch();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let handle = self.rt.spawn(async move {
            if private.load(Ordering::Relaxed) || api.epoch() != epoch {
                return;
            }
            let segs = api
                .fetch_sponsor_segments_with(&video_id, &categories)
                .await;
            if api.epoch() == epoch && !private.load(Ordering::Relaxed) {
                let _ = tx.send(BgMessage::SponsorSegments {
                    epoch,
                    gen_id,
                    video_id,
                    segs,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.sponsor, handle);
    }

    pub fn fetch_ryd_votes(&self, gen_id: u64, video_id: String, ctx: &egui::Context) {
        let api = Arc::clone(&self.api);
        let private = Arc::clone(&self.private_mode);
        let epoch = api.epoch();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let handle = self.rt.spawn(async move {
            if private.load(Ordering::Relaxed) || api.epoch() != epoch {
                return;
            }
            let votes = api.fetch_ryd_votes(&video_id).await.ok().flatten();
            if api.epoch() == epoch && !private.load(Ordering::Relaxed) {
                let _ = tx.send(BgMessage::RydVotes {
                    epoch,
                    gen_id,
                    video_id,
                    votes,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.ryd, handle);
    }

    pub fn fetch_dearrow(&self, gen_id: u64, video_id: String, ctx: &egui::Context) {
        let api = Arc::clone(&self.api);
        let private = Arc::clone(&self.private_mode);
        let epoch = api.epoch();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let handle = self.rt.spawn(async move {
            if private.load(Ordering::Relaxed) || api.epoch() != epoch {
                return;
            }
            let info = api.fetch_dearrow(&video_id).await.ok().flatten();
            if api.epoch() == epoch && !private.load(Ordering::Relaxed) {
                let _ = tx.send(BgMessage::DeArrow {
                    epoch,
                    gen_id,
                    video_id,
                    info,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.dearrow, handle);
    }

    pub fn fetch_live_chat(
        &self,
        gen_id: u64,
        video_id: String,
        continuation: String,
        ctx: &egui::Context,
    ) {
        let api = Arc::clone(&self.api);
        let epoch = api.epoch();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let handle = self.rt.spawn(async move {
            let res = api.fetch_live_chat(&continuation).await;
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::LiveChat {
                    epoch,
                    gen_id,
                    video_id,
                    res,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.live_chat, handle);
    }

    pub fn perform_account_action(
        &self,
        video_id: Option<String>,
        action: AccountActionKind,
        ctx: &egui::Context,
    ) {
        let api = Arc::clone(&self.api);
        let epoch = api.epoch();
        let sub_seq = Arc::clone(&self.sub_seq);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let handle = self.rt.spawn(async move {
            let res = api
                .perform_account_action(video_id.as_deref(), &action)
                .await;
            // FP4.6C fix: a confirmed subscribe/unsubscribe is newer than every
            // still-in-flight status fetch — bump the counter BEFORE delivering the
            // result so their pre-mutation answers are dropped on arrival.
            if res.is_ok()
                && matches!(
                    action,
                    AccountActionKind::SubscribeChannel(_)
                        | AccountActionKind::UnsubscribeChannel(_)
                )
            {
                sub_seq.fetch_add(1, Ordering::Release);
            }
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::AccountActionDone {
                    epoch,
                    video_id,
                    action,
                    res,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.account_action, handle);
    }

    /// FP4.6C: refreshes the verified Google-account subscription state for one
    /// channel (used when a Channel page is revisited from the route snapshot, a
    /// sign-in lands the user on an already-loaded channel page, or a watch page
    /// whose own response carried no verifiable state). One bounded task,
    /// deduplicated through the `account_sub` slot: a newer request replaces a
    /// still-pending older one, and `abort_all` (sign-out / login) cancels it.
    /// Failures are logged and swallowed — the app keeps the previously confirmed
    /// state rather than fabricating one.
    pub fn fetch_account_subscription(&self, channel_id: String, ctx: &egui::Context) {
        let api = Arc::clone(&self.api);
        let epoch = api.epoch();
        let sub_seq = self.account_sub_seq();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let handle = self.rt.spawn(async move {
            match api.fetch_channel_subscription(&channel_id).await {
                Ok(Some(subscribed)) => {
                    if api.epoch() == epoch {
                        let _ = tx.send(BgMessage::AccountSub {
                            epoch,
                            channel_id,
                            subscribed,
                            sub_seq,
                        });
                        ctx.request_repaint();
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    crate::platform::logging::log_warn(&format!(
                        "account subscription refresh for {channel_id} skipped: {e}"
                    ));
                }
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.account_sub, handle);
    }

    /// Fetch deferred channel About details off the channel-load critical path.
    pub fn fetch_channel_about(&self, channel_id: String, token: String, ctx: &egui::Context) {
        let api = Arc::clone(&self.api);
        let epoch = api.epoch();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let handle = self.rt.spawn(async move {
            if let Ok(Some(about)) = api.fetch_channel_about(&token).await
                && api.epoch() == epoch
            {
                let _ = tx.send(BgMessage::ChannelAbout {
                    epoch,
                    channel_id,
                    about,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.channel_about, handle);
    }

    /// FP4.6B: reports that genuine playback of `video_id` started to the signed-in
    /// account's Google watch history (upstream videostats ping). Fire-and-forget:
    /// privacy and account epoch are re-checked on the task, failures are logged and
    /// swallowed so they never interrupt playback, and a later report (next video)
    /// or sign-out aborts any still-pending one. No UI message is produced.
    pub fn report_watch_history(&self, video_id: String) {
        let api = Arc::clone(&self.api);
        let private = Arc::clone(&self.private_mode);
        let epoch = api.epoch();
        let handle = self.rt.spawn(async move {
            if private.load(Ordering::Relaxed) || api.epoch() != epoch {
                return;
            }
            let stats_url = match api.fetch_watch_playback_stats_url(&video_id).await {
                Ok(url) => url,
                Err(e) => {
                    crate::platform::logging::log_warn(&format!("watch history sync skipped: {e}"));
                    return;
                }
            };
            if private.load(Ordering::Relaxed) || api.epoch() != epoch {
                return;
            }
            if let Err(e) = api
                .report_watch_playback_started(&stats_url, &crate::api::playback_nonce(&video_id))
                .await
            {
                crate::platform::logging::log_warn(&format!("watch history sync failed: {e}"));
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.watch_stats, handle);
    }

    pub fn refresh_local_subscriptions(
        &self,
        profile_epoch: u64,
        channels: Vec<String>,
        ctx: &egui::Context,
    ) {
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let sem = Arc::new(Semaphore::new(3));
            let mut set = tokio::task::JoinSet::new();
            for cid in channels.into_iter().take(50) {
                let sem_c = Arc::clone(&sem);
                let api_c = Arc::clone(&api);
                set.spawn(async move {
                    let _permit = sem_c.acquire_owned().await.ok()?;
                    let res = api_c.fetch_channel_feed(&cid).await;
                    Some((cid, res))
                });
            }
            while let Some(joined) = set.join_next().await {
                if let Ok(Some((channel_id, res))) = joined
                    && api.epoch() == epoch
                {
                    let (avatar_url, items) = match res {
                        Ok((cards, av)) => (av, Ok(cards)),
                        Err(e) => (None, Err(e)),
                    };
                    let _ = tx.send(BgMessage::SubChannelRefreshed {
                        epoch,
                        profile_epoch,
                        channel_id,
                        avatar_url,
                        items,
                    });
                    ctx.request_repaint();
                }
            }
            let _ = tx.send(BgMessage::SubscriptionRefreshFinished(profile_epoch));
            ctx.request_repaint();
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.subs, h);
    }

    /// Immediately fetches a single newly subscribed channel's feed and avatar
    /// without interrupting an active bulk refresh.
    pub fn fetch_local_subscription_channel(
        &self,
        profile_epoch: u64,
        channel_id: String,
        ctx: &egui::Context,
    ) {
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        drop(self.rt.spawn(async move {
            let res = api.fetch_channel_feed(&channel_id).await;
            if api.epoch() == epoch {
                let (avatar_url, items) = match res {
                    Ok((cards, av)) => (av, Ok(cards)),
                    Err(e) => (None, Err(e)),
                };
                let _ = tx.send(BgMessage::SubChannelRefreshed {
                    epoch,
                    profile_epoch,
                    channel_id,
                    avatar_url,
                    items,
                });
                ctx.request_repaint();
            }
        }));
    }

    pub fn recover_streams(&self, gen_id: u64, video_id: String, ctx: &egui::Context) {
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let res = resolver::refresh_player_streams(&api, &video_id)
                .await
                .map(Box::new);
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::RecoveredStreams {
                    epoch,
                    gen_id,
                    video_id,
                    res,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.watch, h);
    }

    /// D4D Task B: one-shot quality-inventory revalidation for a video whose recovery
    /// answered with a capped fallback format set. Reuses the recovery refresh resolve
    /// (same bounded client chain and CDN probing) but reports through
    /// [`BgMessage::QualityRecheck`] so the app only ever adopts a strictly fuller
    /// inventory — never a reload — and never repeats itself (the caller fires this at most
    /// once per degradation event; no retry loop).
    pub fn recheck_streams(&self, gen_id: u64, video_id: String, ctx: &egui::Context) {
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let res = resolver::refresh_player_streams(&api, &video_id)
                .await
                .map(Box::new);
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::QualityRecheck {
                    epoch,
                    gen_id,
                    video_id,
                    res,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.quality_recheck, h);
    }

    /// Signed-out Home Feed Part B1: fetches the personalized guest Home's
    /// related recommendations for the bounded seed list (metadata `next`
    /// requests only — never the playback stream resolver). `guest_gen` lets the
    /// app drop answers from an abandoned guest build; `profile_epoch` drops
    /// answers from a profile the app has already left.
    pub fn fetch_guest_related(
        &self,
        guest_gen: u64,
        profile_epoch: u64,
        seeds: Vec<String>,
        ctx: &egui::Context,
    ) {
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let result = api.fetch_related_entries_batch(&seeds).await;
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::GuestRelated {
                    epoch,
                    guest_gen,
                    profile_epoch,
                    result,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.guest_related, h);
    }

    /// Signed-out Home Feed Part B2: fetches the next page of a guest related
    /// list with a genuine upstream continuation token (the same `next`
    /// continuation path the Watch page uses). Replaces the guest task slot,
    /// so at most one guest related request is ever in flight; abandoned
    /// generations are rejected app-side.
    pub fn fetch_guest_related_continuation(
        &self,
        guest_gen: u64,
        profile_epoch: u64,
        token: String,
        ctx: &egui::Context,
    ) {
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let result = api.fetch_related_continuation(&token).await;
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::GuestRelatedContinuation {
                    epoch,
                    guest_gen,
                    profile_epoch,
                    result,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.guest_related, h);
    }

    /// Dedicated Shorts feed: the seedless initial discovery (guide ->
    /// `reel/reel_item_watch`, upstream's own sidebar contract). `gen` is the
    /// shorts-feed generation; `anonymous` routes the requests through the
    /// isolated anonymous path (private sessions: no signed-in credentials,
    /// no cached visitor data). The single task slot means at most one
    /// shorts-feed request is ever in flight; abandoned generations are
    /// rejected app-side.
    pub fn fetch_shorts_feed(&self, gen_id: u64, anonymous: bool, ctx: &egui::Context) {
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let result = api.fetch_shorts_feed_seed(anonymous).await;
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::ShortsFeedSeed {
                    epoch,
                    gen_id,
                    result,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.shorts_feed, h);
    }

    /// Dedicated Shorts feed: the next page of the reel sequence, fetched
    /// with a genuine upstream token (never a fabricated one). Replaces the
    /// shorts-feed task slot; abandoned generations are rejected app-side.
    pub fn fetch_shorts_feed_continuation(
        &self,
        gen_id: u64,
        token: String,
        anonymous: bool,
        ctx: &egui::Context,
    ) {
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let result = api.fetch_shorts_feed_page(&token, anonymous).await;
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::ShortsFeedPage {
                    epoch,
                    gen_id,
                    result,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.shorts_feed, h);
    }

    /// Dedicated Shorts feed: prompt cancellation for a session reset
    /// (profile/account switch, privacy change). Answers from the aborted
    /// task are also rejected app-side by generation.
    pub fn abort_shorts_feed(&self) {
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        abort_slot(&mut slots.shorts_feed);
    }

    /// Google account library: the signed-in account's playlists page
    /// (`FEplaylist_aggregation` — the verified target youtube.com's own
    /// `/feed/playlists` URL resolves to). `gen_id` is the account-playlists
    /// session generation; the single task slot means at most one playlists
    /// request is ever in flight and abandoned generations are rejected
    /// app-side. The answer never touches the public/guest feed caches.
    pub fn fetch_account_playlists(&self, gen_id: u64, ctx: &egui::Context) {
        self.spawn_account_playlists_fetch(gen_id, PlaylistListConvergence::Once, ctx);
    }

    /// Post-create refresh of the account playlists list. `playlist/create`
    /// returns the genuine new playlist ID before `FEplaylist_aggregation`
    /// always includes it (YouTube read-after-write lag), so this bounded
    /// refresh re-reads the list until that ID appears upstream, then stops.
    /// An error returns immediately (the regular failed-list / Retry
    /// contract); after the last attempt the latest upstream page is returned
    /// as authoritative — entries are never spliced locally.
    pub fn fetch_account_playlists_after_create(
        &self,
        gen_id: u64,
        created_playlist_id: String,
        ctx: &egui::Context,
    ) {
        self.spawn_account_playlists_fetch(
            gen_id,
            PlaylistListConvergence::UntilPresent(created_playlist_id),
            ctx,
        );
    }

    /// Post-delete refresh of the account playlists list: the confirmed
    /// `playlist/delete` (upstream echoed the deletion) lands before
    /// `FEplaylist_aggregation` always drops the entry, so this bounded
    /// refresh re-reads the list until the deleted ID is gone upstream.
    /// The same honest contract as the post-create refresh (bounded
    /// attempts, immediate error stop, final upstream page authoritative).
    pub fn fetch_account_playlists_after_delete(
        &self,
        gen_id: u64,
        deleted_playlist_id: String,
        ctx: &egui::Context,
    ) {
        self.spawn_account_playlists_fetch(
            gen_id,
            PlaylistListConvergence::UntilAbsent(deleted_playlist_id),
            ctx,
        );
    }

    /// Post-rename refresh of the account playlists list: re-reads the list
    /// until the renamed playlist's title reflects the confirmed new name
    /// (YouTube read-after-write lag, the same honest bounded contract as
    /// the post-create refresh).
    pub fn fetch_account_playlists_after_rename(
        &self,
        gen_id: u64,
        playlist_id: String,
        expected_title: String,
        ctx: &egui::Context,
    ) {
        self.spawn_account_playlists_fetch(
            gen_id,
            PlaylistListConvergence::UntilTitle {
                playlist_id,
                title: expected_title,
            },
            ctx,
        );
    }

    /// Post-mutation refresh of the account playlists list after a confirmed
    /// playlist-item add/remove: re-reads the list until the affected
    /// playlist's advertised item count reflects the mutation (the count the
    /// aggregation publishes — never a locally calculated total). The same
    /// honest bounded contract as the post-create refresh.
    pub fn fetch_account_playlists_for_count(
        &self,
        gen_id: u64,
        playlist_id: String,
        expected_count: usize,
        ctx: &egui::Context,
    ) {
        self.spawn_account_playlists_fetch(
            gen_id,
            PlaylistListConvergence::UntilCount {
                playlist_id,
                count: expected_count,
            },
            ctx,
        );
    }

    fn spawn_account_playlists_fetch(
        &self,
        gen_id: u64,
        convergence: PlaylistListConvergence,
        ctx: &egui::Context,
    ) {
        const MAX_ATTEMPTS: u32 = 5;
        const RETRY_BASE: Duration = Duration::from_millis(250);
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let mut attempt = 1;
            let result = loop {
                let page = match api.fetch_account_playlists().await {
                    Ok(page) => page,
                    Err(e) => break Err(e),
                };
                if convergence.reached(&page) || attempt >= MAX_ATTEMPTS {
                    break Ok(page);
                }
                tokio::time::sleep(RETRY_BASE * attempt).await;
                attempt += 1;
            };
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::AccountPlaylistsPage {
                    epoch,
                    gen_id,
                    result,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.account_playlists, h);
    }

    /// Google account library: the next playlists page, fetched with a
    /// genuine upstream continuation token (never a fabricated one).
    /// Replaces the playlists task slot; abandoned generations are rejected
    /// app-side.
    pub fn fetch_account_playlists_continuation(
        &self,
        gen_id: u64,
        token: String,
        ctx: &egui::Context,
    ) {
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let result = api.fetch_account_playlists_continuation(&token).await;
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::AccountPlaylistsMore {
                    epoch,
                    gen_id,
                    result,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.account_playlists, h);
    }

    /// Google account library: prompt cancellation for a playlists session
    /// reset (account/profile switch, private-session entry). Answers from
    /// the aborted task are also rejected app-side by generation.
    pub fn abort_account_playlists(&self) {
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        abort_slot(&mut slots.account_playlists);
    }

    /// Google account library: the signed-in account's Liked-videos page
    /// (`VLLL` — the verified target youtube.com's own `/playlist?list=LL`
    /// URL resolves to). Same slot/generation contract as
    /// `fetch_account_playlists`; the answer never touches the public/guest
    /// feed caches.
    pub fn fetch_account_liked(&self, gen_id: u64, ctx: &egui::Context) {
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let result = api.fetch_account_liked().await;
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::AccountLikedPage {
                    epoch,
                    gen_id,
                    result,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.account_liked, h);
    }

    /// Google account library: the next Liked-videos page, fetched with a
    /// genuine upstream continuation token (never a fabricated one).
    /// Replaces the liked task slot; abandoned generations are rejected
    /// app-side.
    pub fn fetch_account_liked_continuation(
        &self,
        gen_id: u64,
        token: String,
        ctx: &egui::Context,
    ) {
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let result = api.fetch_account_liked_continuation(&token).await;
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::AccountLikedMore {
                    epoch,
                    gen_id,
                    result,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.account_liked, h);
    }

    /// Google account library: prompt cancellation for a liked-videos
    /// session reset (account/profile switch, private-session entry).
    /// Answers from the aborted task are also rejected app-side by
    /// generation.
    pub fn abort_account_liked(&self) {
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        abort_slot(&mut slots.account_liked);
    }

    pub fn fetch_related(&self, gen_id: u64, token: String, ctx: &egui::Context) {
        let api = Arc::clone(&self.api);
        let epoch = api.epoch();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let result = api.discover_related(&token).await;
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::Related {
                    epoch,
                    gen_id,
                    token,
                    result,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.related, h);
    }

    pub fn fetch_comments(
        &self,
        gen_id: u64,
        video_id: String,
        token: String,
        reply_to: Option<String>,
        ctx: &egui::Context,
    ) {
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let is_reply = reply_to.is_some();
        let h = self.rt.spawn(async move {
            let res = api.fetch_comments(&token).await;
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::Comments {
                    epoch,
                    reply_to,
                    token,
                    gen_id,
                    video_id,
                    res,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        let slot = if is_reply {
            &mut slots.replies
        } else {
            &mut slots.comments
        };
        replace_slot(slot, h);
    }

    pub fn fetch_captions_translated(
        &self,
        gen_id: u64,
        video_id: String,
        idx: usize,
        url: String,
        tlang: Option<String>,
        ctx: &egui::Context,
    ) {
        let epoch = self.api.epoch();
        let api = Arc::clone(&self.api);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let h = self.rt.spawn(async move {
            let res = api.fetch_captions_translated(&url, tlang.as_deref()).await;
            if api.epoch() == epoch {
                let _ = tx.send(BgMessage::Captions {
                    epoch,
                    gen_id,
                    video_id,
                    idx,
                    res,
                });
                ctx.request_repaint();
            }
        });
        let mut slots = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        replace_slot(&mut slots.captions, h);
    }

    pub fn save_session_for_epoch(&self, sess: Session, vault_epoch: u64, ctx: &egui::Context) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.rt.spawn(async move {
            if let Ok(Err(e)) =
                tokio::task::spawn_blocking(move || sess.save_for_epoch(vault_epoch)).await
            {
                let _ = tx.send(BgMessage::Error(AppError::Auth(e)));
                ctx.request_repaint();
            }
        });
    }

    pub fn sign_out(&self) -> u64 {
        let vault_ep = Session::bump_epoch();
        let next_epoch = self.api.set_account_with_vault_epoch(None, vault_ep);
        self.abort_all();
        self.rt.spawn_blocking(move || {
            let _ = Session::remove_for_epoch(vault_ep);
        });
        next_epoch
    }

    pub fn spawn_login(&self, ctx: &egui::Context) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        auth::spawn_login(move |res| {
            let _ = tx.send(BgMessage::LoginResult(res.map_err(AppError::Auth)));
            ctx.request_repaint();
        });
    }

    pub fn check_updates(
        &self,
        cfg: crate::platform::updater::UpdateConfig,
        current_version: String,
        ctx: &egui::Context,
    ) {
        let http = self.api.http.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.rt.spawn(async move {
            let res =
                crate::platform::updater::check_for_updates(&http, &cfg, &current_version).await;
            let _ = tx.send(BgMessage::UpdateCheckDone(res));
            ctx.request_repaint();
        });
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.abort_all();
    }
}

/// Browsing identities: the feed cache key for the active identity.
/// `Some(profile_id)` — local browsing: the tab's public cache key scoped to
/// that profile (`"feed:home_public:3"`), so local profiles never share rows;
/// `None` — account or private browsing: authenticated/personalized feeds are
/// never persisted (the legacy `has_auth` rule generalized to the identity —
/// account browsing never caches, and private sessions are blocked by the
/// private-mode gates on every cache read/write).
fn feed_cache_key(tab: BrowseTab, cache_profile: Option<i64>) -> Option<String> {
    let base = match tab {
        BrowseTab::Home => "feed:home_public",
        BrowseTab::Music => "feed:music",
        BrowseTab::Gaming => "feed:gaming",
        BrowseTab::Live => "feed:live",
        BrowseTab::Podcasts => "feed:podcasts",
        _ => return None,
    };
    cache_profile.and_then(|pid| crate::storage::profiled_feed_cache_key(base, pid))
}

async fn lookup_feed_async(ct: &SyncSender<StorageCmd>, cache_key: &str) -> Option<CachedFeed> {
    let ct = ct.clone();
    let key = cache_key.to_owned();
    tokio::task::spawn_blocking(move || {
        let (rtx, rrx) = std::sync::mpsc::sync_channel(1);
        if ct
            .try_send(StorageCmd::LookupFeedCache {
                cache_key: key,
                reply: rtx,
            })
            .is_err()
        {
            return None;
        }
        rrx.recv_timeout(Duration::from_millis(120)).ok().flatten()
    })
    .await
    .ok()
    .flatten()
}

/// FP4.5D.6B.1: async lookup of the cached ordered search entries (offline fallback path).
async fn lookup_search_cache_async(
    ct: &SyncSender<StorageCmd>,
    cache_key: &str,
) -> Option<CachedSearch> {
    let ct = ct.clone();
    let key = cache_key.to_owned();
    tokio::task::spawn_blocking(move || {
        let (rtx, rrx) = std::sync::mpsc::sync_channel(1);
        if ct
            .try_send(StorageCmd::LookupSearchCache {
                cache_key: key,
                reply: rtx,
            })
            .is_err()
        {
            return None;
        }
        rrx.recv_timeout(Duration::from_millis(120)).ok().flatten()
    })
    .await
    .ok()
    .flatten()
}

async fn lookup_video_meta_async(
    ct: &SyncSender<StorageCmd>,
    video_id: &str,
) -> Option<CachedWatchMeta> {
    let ct = ct.clone();
    let vid = video_id.to_owned();
    tokio::task::spawn_blocking(move || {
        let (rtx, rrx) = std::sync::mpsc::sync_channel(1);
        if ct
            .try_send(StorageCmd::LookupVideoMeta {
                video_id: vid,
                reply: rtx,
            })
            .is_err()
        {
            return None;
        }
        rrx.recv_timeout(Duration::from_millis(120)).ok().flatten()
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::auth::Session;

    /// Minimal loopback YouTube origin serving the FP4.6B watch-history report flow:
    /// `iframe_api`, the player script, the signed-in `player` POST (optionally
    /// delayed), and the videostats playback ping. `stats_hits` counts pings.
    struct MockStatsOrigin {
        addr: std::net::SocketAddr,
        total_hits: Arc<AtomicUsize>,
        stats_hits: Arc<AtomicUsize>,
    }

    impl MockStatsOrigin {
        fn spawn(delay_player_ms: u64) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let total_hits = Arc::new(AtomicUsize::new(0));
            let stats_hits = Arc::new(AtomicUsize::new(0));
            let total_srv = Arc::clone(&total_hits);
            let stats_srv = Arc::clone(&stats_hits);
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { break };
                    let total_c = Arc::clone(&total_srv);
                    let stats_c = Arc::clone(&stats_srv);
                    std::thread::spawn(move || {
                        loop {
                            let mut buf = [0u8; 16384];
                            let Ok(n) = stream.read(&mut buf) else { return };
                            if n == 0 {
                                return;
                            }
                            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                            total_c.fetch_add(1, Ordering::SeqCst);
                            let path = req
                                .lines()
                                .next()
                                .unwrap_or_default()
                                .split_whitespace()
                                .nth(1)
                                .unwrap_or("/")
                                .to_owned();
                            if path.starts_with("/iframe_api") {
                                let body = "var s='https:\\/\\/www.youtube.com\\/s\\/player\\/e03ac44d\\/x.js';";
                                let _ = write!(
                                    stream,
                                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{}",
                                    body.len(),
                                    body
                                );
                            } else if path.starts_with("/s/player/") {
                                let body = "signatureTimestamp:20802;";
                                let _ = write!(
                                    stream,
                                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{}",
                                    body.len(),
                                    body
                                );
                            } else if path.starts_with("/youtubei/v1/player") {
                                if delay_player_ms > 0 {
                                    std::thread::sleep(Duration::from_millis(delay_player_ms));
                                }
                                let body = format!(
                                    "{{\"playabilityStatus\":{{\"status\":\"OK\"}},\"playbackTracking\":{{\"videostatsPlaybackUrl\":{{\"baseUrl\":\"http://{addr}/api/stats/playback?cl=T&docid=aqz-KE-bpKQ\"}}}}}}"
                                );
                                let _ = write!(
                                    stream,
                                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{}",
                                    body.len(),
                                    body
                                );
                            } else if path.starts_with("/api/stats/playback") {
                                stats_c.fetch_add(1, Ordering::SeqCst);
                                let _ = write!(
                                    stream,
                                    "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: keep-alive\r\n\r\n"
                                );
                            } else {
                                let _ = write!(
                                    stream,
                                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: keep-alive\r\n\r\n"
                                );
                            }
                        }
                    });
                }
            });
            Self {
                addr,
                total_hits,
                stats_hits,
            }
        }

        fn session(&self) -> Arc<InnerTubeSession> {
            let session = Session::new("SAPISID=s1; SIDCC=orig".into(), Some("@fp46b".into()));
            let api = Arc::new(InnerTubeSession::with_base_url(
                format!("http://{}", self.addr),
                Some(session),
            ));
            // Stale vault epoch 0 so nothing touches the host credential store.
            let account = api.account();
            let _ = api.set_account_with_vault_epoch(account, 0);
            api
        }
    }

    fn wait_until(check: impl Fn() -> bool) -> bool {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            if check() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn report_watch_history_pings_videostats_end_to_end() {
        let mock = MockStatsOrigin::spawn(0);
        let backend = Backend::with_api(mock.session());
        backend.report_watch_history("aqz-KE-bpKQ".into());
        assert!(
            wait_until(|| mock.stats_hits.load(Ordering::SeqCst) >= 1),
            "videostats playback ping never arrived (hits={})",
            mock.total_hits.load(Ordering::SeqCst)
        );
        // iframe_api + player script + signed-in player POST + the ping itself.
        assert!(mock.total_hits.load(Ordering::SeqCst) >= 4);
    }

    #[test]
    fn report_watch_history_skips_entirely_in_private_mode() {
        let mock = MockStatsOrigin::spawn(0);
        let backend = Backend::with_api(mock.session());
        backend.set_private_mode(true);
        backend.report_watch_history("aqz-KE-bpKQ".into());
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(mock.total_hits.load(Ordering::SeqCst), 0);
        assert_eq!(mock.stats_hits.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn report_watch_history_never_pings_after_account_switch_or_sign_out() {
        let mock = MockStatsOrigin::spawn(400);
        let api = mock.session();
        let backend = Backend::with_api(Arc::clone(&api));
        backend.report_watch_history("aqz-KE-bpKQ".into());
        // The account switches while the signed-in player request is still in
        // flight: whatever the answer, the ping must never be sent under the new
        // account context.
        let _ = api.set_account(None);
        std::thread::sleep(Duration::from_millis(700));
        assert_eq!(mock.stats_hits.load(Ordering::SeqCst), 0);
    }

    /// FP4.6C: loopback YouTube origin answering every request with a verified
    /// (logged-in) channel browse response stating `subscribed`.
    struct MockSubOrigin {
        addr: std::net::SocketAddr,
    }

    impl MockSubOrigin {
        fn spawn(body: &'static str) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { break };
                    std::thread::spawn(move || {
                        loop {
                            let mut buf = [0u8; 16384];
                            let Ok(n) = stream.read(&mut buf) else { return };
                            if n == 0 {
                                return;
                            }
                            let _ = write!(
                                stream,
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",
                                body.len()
                            );
                        }
                    });
                }
            });
            Self { addr }
        }

        fn session(&self) -> Arc<InnerTubeSession> {
            let session = Session::new("SAPISID=s1; SIDCC=orig".into(), Some("@fp46c".into()));
            let api = Arc::new(InnerTubeSession::with_base_url(
                format!("http://{}", self.addr),
                Some(session),
            ));
            // Stale vault epoch 0 so nothing touches the host credential store.
            let account = api.account();
            let _ = api.set_account_with_vault_epoch(account, 0);
            api
        }
    }

    const FP46C_CID: &str = "UCSMOQeBJ2RAnuFungnQOxLg";
    const FP46C_SUBSCRIBED_BODY: &str = r#"{"responseContext":{"serviceTrackingParams":[{"params":[{"key":"logged_in","value":"1"}]}]},"header":{"c4TabbedHeaderRenderer":{"subscribeButton":{"subscribeButtonRenderer":{"subscribed":true,"channelId":"UCSMOQeBJ2RAnuFungnQOxLg"}}}}}"#;
    const FP46C_LOGGED_OUT_BODY: &str = r#"{"responseContext":{"serviceTrackingParams":[{"params":[{"key":"logged_in","value":"0"}]}]},"header":{"c4TabbedHeaderRenderer":{"subscribeButton":{"subscribeButtonRenderer":{"subscribed":false,"channelId":"UCSMOQeBJ2RAnuFungnQOxLg"}}}}}"#;

    #[test]
    fn fetch_account_subscription_delivers_verified_state() {
        let mock = MockSubOrigin::spawn(FP46C_SUBSCRIBED_BODY);
        let backend = Backend::with_api(mock.session());
        let ctx = egui::Context::default();
        backend.fetch_account_subscription(FP46C_CID.to_owned(), &ctx);
        let delivered = std::cell::Cell::new(false);
        assert!(wait_until(|| {
            while let Some(msg) = backend.try_recv() {
                if let BgMessage::AccountSub {
                    channel_id,
                    subscribed,
                    ..
                } = msg
                {
                    assert_eq!(channel_id, FP46C_CID);
                    assert!(subscribed);
                    delivered.set(true);
                }
            }
            delivered.get()
        }));
    }

    #[test]
    fn fetch_account_subscription_never_delivers_after_account_switch() {
        // Signed-out answers (a revoked session) must not fabricate a state, and the
        // epoch guard must drop anything that lands after an account switch.
        let mock = MockSubOrigin::spawn(FP46C_LOGGED_OUT_BODY);
        let api = mock.session();
        let backend = Backend::with_api(Arc::clone(&api));
        let ctx = egui::Context::default();
        backend.fetch_account_subscription(FP46C_CID.to_owned(), &ctx);
        let _ = api.set_account(None);
        std::thread::sleep(Duration::from_millis(300));
        while let Some(msg) = backend.try_recv() {
            assert!(
                !matches!(msg, BgMessage::AccountSub { .. }),
                "no account-subscription state may cross an account switch"
            );
        }
    }
}
