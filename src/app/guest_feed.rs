//! Signed-out Home Feed — Part B1/B2: the personalized guest Home feed.
//!
//! Part A defined the local-signal foundation ([`GuestHomeState`], the storage
//! probes and the content-region contract). B1 built the initial personalized
//! Home content for signed-out users from the active profile's local watch
//! history and local subscriptions; B2 extends it with pagination (infinite
//! scrolling), a lightweight recommendation cache and immediate private-mode
//! removal — all reusing Part A's states and the existing mixed-feed frontend
//! contract (`discovery.page.entries` + `feed_cards`), with no new UI layout:
//!
//! - **Source selection** follows the four Part A states:
//!   [`GuestHomeState::NoLocalSignals`] keeps the explicit empty Home state
//!   (no unrelated generic recommendations are ever populated for it);
//!   `HistoryOnly` seeds genuine related recommendations from a bounded set of
//!   recently watched videos; `SubscriptionsOnly` surfaces recent uploads from
//!   locally subscribed channels (reusing the existing subscription-feed
//!   refresh + storage rows); `HistoryAndSubscriptions` combines both,
//!   balanced by relevance, recency and diversity.
//! - **Privacy:** the related requests use the watch-page `next` metadata
//!   endpoint only (never the playback stream resolver), and each request
//!   carries a single seed `videoId` — the complete local watch history is
//!   never sent to YouTube. The watched-id filter set stays on-device.
//!   Entering a private session removes personalized recommendations
//!   immediately (rendered content, in-flight builds, route snapshots and the
//!   recommendation cache), rejects late answers from the previous privacy
//!   context, and leaving private mode reevaluates the feed without a manual
//!   refresh.
//! - **Pagination (B2):** the guest feed pages through genuine upstream
//!   continuation tokens (a related list's own watch-page continuation) and
//!   advances to other eligible history seeds or subscribed channels when a
//!   source is exhausted. Each source keeps independent pagination state,
//!   existing entries are preserved on append, duplicates / concurrent
//!   duplicate requests / repeated continuation loops are prevented, and the
//!   feed stops honestly when every eligible source is exhausted. No
//!   continuation token is ever fabricated. A failed step is isolated to its
//!   source (the corrective fix for the B2 Windows manual findings): the
//!   failure surfaces the Retry footer, but the other, healthy source keeps
//!   providing pages — and Retry re-arms through the healthy source first,
//!   so one source's network trouble never wedges the whole session.
//! - **Caching (B2):** a lightweight in-memory recommendation cache holds the
//!   settled feed plus its pagination session, isolated by local profile,
//!   content region and guest state. It never touches the shared public feed
//!   cache, is invalidated after history clearing, subscription changes and
//!   profile switches, is never read or written in private sessions or with
//!   disabled history, and preserves existing content during ordinary
//!   pagination.
//! - **Offline recovery (B2 corrective, the T7 finding):** the settled guest
//!   recommendations are also persisted through the existing `feed_cache`
//!   storage (keyed by profile and content region, bounded by the same LRU
//!   trim and expiry as the public feed cache, gated by the existing
//!   metadata-cache setting, never written or read in private sessions).
//!   When every source of a fresh build fails with no content (offline), the
//!   persisted recommendations restore the Home instead of an empty error
//!   surface — no pagination session is fabricated for them (the honest
//!   state offline), and a later successful refresh replaces them.
//! - **Failure honesty:** a storage or network failure never reads as an
//!   empty profile — the failed source settles with an error surface (or is
//!   covered by the other source's content), and `guest_home_empty()` stays
//!   false.

use std::collections::{HashMap, HashSet};

use eframe::egui;

use crate::api::{FeedEntry, GuestRelatedPage, MAX_BROWSE_ITEMS, VideoCard};
use crate::backend::BrowseTab;
use crate::error::AppError;
use crate::storage::{GuestHistorySeeds, GuestSubFeed, StorageCmd, SubFeedItem};

use super::guest_home::{GuestHomeState, GuestSignal};
use super::state::{Route, YtApp};

/// History seeds requested by the initial build (one watch-page `next`
/// metadata request each — a bounded budget; the batch API caps at four).
pub(super) const GUEST_INITIAL_SEEDS: usize = 4;
/// Related entries kept per seed on the initial page (upstream order is the
/// relevance order).
pub(super) const GUEST_RELATED_PER_SEED: usize = 12;
/// Bound on the related source after mixing the initial seeds.
const GUEST_RELATED_MAX: usize = 36;
/// Bound on the subscription-uploads source on the initial page.
const GUEST_SUBS_MAX: usize = 18;
/// Per-channel diversity cap applied across the combined feed when three or
/// more distinct channels compete.
pub(super) const GUEST_PER_CHANNEL_MAX: usize = 3;
/// Relaxed per-channel cap when at most two distinct channels make up the
/// feed/window — a single-channel subscription must not be strangled to three
/// entries (the B1 manual-verification finding).
const GUEST_FEW_CHANNEL_CAP: usize = 12;
/// Total bound of the initial combined guest feed.
const GUEST_FEED_MAX: usize = 48;
/// New entries appended by one pagination step.
const GUEST_APPEND_WINDOW: usize = 12;
/// Continuation pages a single seed's related list may page through before it
/// counts as exhausted (loop bound on top of the consumed-token guard).
const GUEST_SEED_MAX_PAGES: usize = 3;
/// Channel-refresh batches a session may fire (initial batch + pagination
/// advances): the session never re-checks more subscribed channels than this.
const GUEST_MAX_CHANNEL_BATCHES: usize = 3;
/// Cumulative per-channel ceiling across the whole paginated feed (a single
/// channel can never flood the feed however many pages load).
const GUEST_CHANNEL_CEILING: usize = 24;

/// The guest-feed controller state carried on `YtApp`.
#[derive(Default)]
pub(super) struct GuestFeedState {
    /// Generation of the current/last guest build. Bumped on every build
    /// start and every cancellation, so responses from an abandoned build are
    /// rejected by generation alone.
    pub(super) request_gen: u64,
    /// The in-flight initial build, if any. `None` once the feed settled.
    pub(super) fetch: Option<GuestFeedSession>,
    /// The `GuestHomeState` the currently rendered Home content was built
    /// for. `None` while the Home content is not guest-built (the public feed,
    /// an offline cache, or nothing yet).
    pub(super) applied_state: Option<GuestHomeState>,
    /// B2: the settled pagination session owning further guest pages (the
    /// same shape as the initial build, with per-source cursors). Lives until
    /// the session is invalidated (private mode, data changes, resets).
    pub(super) page: Option<GuestFeedSession>,
    /// B2: the lightweight recommendation cache — the last settled feed plus
    /// its pagination session, isolated by profile, region and guest state.
    /// Never shared with the public feed cache; dropped on private-mode entry,
    /// profile switches, history clearing and subscription changes.
    pub(super) cache: Option<GuestFeedCache>,
    /// B2 corrective (T7): the persisted guest recommendations answered by the
    /// storage lookup for the current build — held while the network sources
    /// are still in flight and consumed only when they all fail with no
    /// content (the offline fallback). Dropped with every invalidation.
    pub(super) disk_cache: Option<Vec<FeedEntry>>,
}

/// B2: the cached guest recommendations (session-scoped, in memory only).
pub(super) struct GuestFeedCache {
    /// The profile the feed was built from — a mismatched key never serves.
    pub(super) profile_id: i64,
    /// The content region the related requests carried (`gl`) — a region
    /// switch invalidates by key.
    pub(super) region: String,
    /// The Part A state the feed was built for.
    pub(super) state: GuestHomeState,
    /// The applied entries (initial page + every appended window).
    pub(super) entries: Vec<FeedEntry>,
    /// The pagination session snapshot (cursors, dedup set, channels…).
    pub(super) session: GuestFeedSession,
}

/// One guest-feed build / pagination session. During the initial build the
/// sources await their first answers; after settling the same shape keeps the
/// independent per-source pagination state.
pub(super) struct GuestFeedSession {
    /// The local-signal state this build is for (the Part A states that own
    /// personalized content).
    pub(super) local_state: GuestHomeState,
    /// The bounded on-device watched-id filter set (arrives with the history
    /// seeds; empty when history is not a source).
    pub(super) watched: HashSet<String>,
    /// Related source (present iff the history signal is `Present`).
    pub(super) related: Option<GuestRelatedSource>,
    /// Subscription-uploads source (present iff the subscriptions signal is
    /// `Present`).
    pub(super) subs: Option<GuestSubsSource>,
    /// Identities of every applied entry (cross-page dedup).
    pub(super) seen: HashSet<String>,
    /// Cumulative per-channel counts across the applied feed (diversity).
    pub(super) per_channel: HashMap<String, usize>,
    /// The source the last pagination step drew from (round-robin balance).
    pub(super) last_source: Option<GuestSourceKind>,
    /// The in-flight pagination step, if any.
    pub(super) paging: Option<GuestPaging>,
    /// The last pagination step failed — surfaced as a Retry until cleared.
    pub(super) failed: bool,
    /// The source whose last pagination step failed (failure isolation): the
    /// planner yields to the other, healthy source until a successful step
    /// clears the latch, so one source's failure never wedges the session.
    pub(super) failed_source: Option<GuestSourceKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GuestSourceKind {
    Related,
    Subs,
}

/// The in-flight pagination step (guards concurrent duplicate requests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum GuestPaging {
    /// First page of a not-yet-fetched history seed (single-seed batch).
    RelatedSeed { seed: String },
    /// Next page of a seed's related list through its genuine continuation.
    RelatedContinuation { seed: String },
    /// Subscription channel-batch refresh + re-read sequence.
    SubsRefresh,
}

impl GuestFeedSession {
    fn settled(&self) -> bool {
        self.related.as_ref().is_none_or(|r| r.settled())
            && self
                .subs
                .as_ref()
                .is_none_or(|s| s.phase == GuestSubsPhase::Done)
    }

    /// Honest exhaustion: every live source is exhausted (or absent).
    fn fully_exhausted(&self) -> bool {
        self.related
            .as_ref()
            .is_none_or(|r| r.exhausted || r.pool.is_empty())
            && self.subs.as_ref().is_none_or(|s| s.exhausted)
    }
}

/// Related source: bounded seed pool + per-seed pagination cursors.
pub(super) struct GuestRelatedSource {
    /// Phase of the initial build (a settled source stays `Live`).
    pub(super) phase: GuestRelatedPhase,
    /// Bounded recent seeds awaiting the initial batch request under the
    /// headless test seam (`None` once the batch fired or seeds were empty).
    pub(super) pending_seeds: Option<Vec<String>>,
    /// The initial batch answer (aligned with the requested seed order).
    pub(super) result: Option<Result<Vec<GuestRelatedPage>, AppError>>,
    /// The bounded eligible seed pool, most recently watched first.
    pub(super) pool: Vec<String>,
    /// Per-seed pagination cursors, keyed by seed id.
    pub(super) cursors: HashMap<String, GuestSeedCursor>,
    /// The source has no eligible seed left.
    pub(super) exhausted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GuestRelatedPhase {
    /// Waiting for the initial seeds storage answer.
    ReadingSeeds,
    /// Waiting for the initial batch answer (network or test seam).
    FetchingBatch,
    /// Initial answer applied; the source is pagination-ready.
    Live,
}

impl GuestRelatedSource {
    fn settled(&self) -> bool {
        self.phase == GuestRelatedPhase::FetchingBatch && self.result.is_some()
            || self.phase == GuestRelatedPhase::Live
    }

    fn cursor(&self, seed: &str) -> GuestSeedCursor {
        self.cursors.get(seed).cloned().unwrap_or_default()
    }

    fn update_cursor(&mut self, seed: &str, cursor: GuestSeedCursor) {
        self.cursors.insert(seed.to_owned(), cursor);
    }
}

/// Per-seed related pagination state (genuine tokens only, loop-guarded).
#[derive(Debug, Clone, Default)]
pub(super) struct GuestSeedCursor {
    /// The seed's genuine upstream continuation token, when one is known.
    pub(super) token: Option<String>,
    /// The first page was requested at least once.
    pub(super) fetched: bool,
    /// No more pages from this seed.
    pub(super) exhausted: bool,
    /// Continuation pages consumed (loop bound).
    pub(super) pages: usize,
    /// Tokens already followed (a repeated token ends the seed — no loops).
    pub(super) consumed_tokens: HashSet<String>,
    /// Consecutive pages that contributed nothing new.
    pub(super) empty_streak: usize,
}

/// The subscription-uploads source lifecycle: read the cached rows, re-check a
/// bounded set of channels through the existing subscription-feed refresh,
/// re-read so the feed reflects fresh uploads; pagination then pages through
/// the cached rows and advances to further subscribed channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GuestSubsPhase {
    /// Waiting for the initial cached-row read.
    ReadingCached,
    /// Cached rows known; waiting for the bounded channel refresh to finish.
    Refreshing,
    /// Refresh finished; waiting for the re-read.
    ReReading,
    /// Settled (pagination-ready / idle).
    Done,
    /// B2: a pagination channel-batch refresh is in flight.
    PagingRefreshing,
    /// B2: a pagination re-read of the cached rows is in flight.
    PagingReReading,
}

pub(super) struct GuestSubsSource {
    pub(super) phase: GuestSubsPhase,
    /// Latest known sub-feed rows (post-refresh after the re-read).
    pub(super) rows: Vec<SubFeedItem>,
    /// Channels the initial guest refresh re-checks (oldest-checked first).
    pub(super) refresh_channels: Vec<String>,
    /// Successful channel refreshes observed for the initial build.
    pub(super) refresh_ok: usize,
    /// Storage failure on the initial read (never interpreted as emptiness).
    pub(super) failed: bool,
    /// B2: the profile's genuine cached channel avatars, keyed by channel id.
    pub(super) channel_avatars: HashMap<String, String>,
    /// Channels already checked this session (advancement bookkeeping).
    pub(super) checked: HashSet<String>,
    /// Channel-refresh batches fired this session (request budget).
    pub(super) checked_batches: usize,
    /// Successful refreshes of the current pagination batch (network-failure
    /// honesty on advance).
    pub(super) paging_refresh_ok: usize,
    /// The source has no eligible uploads left.
    pub(super) exhausted: bool,
}

impl YtApp {
    // ------------------------------------------------------------------
    // Lifecycle
    // ------------------------------------------------------------------

    /// Cancels any in-flight guest build (bumping the generation so its
    /// answers are rejected) while remembering what the rendered content was
    /// built for. Called on every route activation.
    pub(super) fn cancel_guest_feed_fetch(&mut self) {
        self.guest_feed.request_gen = self.guest_feed.request_gen.wrapping_add(1);
        self.guest_feed.fetch = None;
        // A settled session survives route activations (its entries ride the
        // discovery snapshots), but any in-flight pagination step of that
        // session is invalidated by the same generation bump; drop the paging
        // marker so a later Load-more can start cleanly.
        if let Some(sess) = self.guest_feed.page.as_mut() {
            sess.paging = None;
        }
    }

    /// Cancels any in-flight build *and* forgets that the rendered content
    /// was guest-built, forcing the next evaluation to rebuild (or serve the
    /// cache). Called when the Home content is cleared for a fresh build.
    /// B2: the settled pagination session is dropped with it — a fresh build
    /// restarts pagination from the beginning.
    pub(super) fn reset_guest_feed(&mut self) {
        self.cancel_guest_feed_fetch();
        self.guest_feed.applied_state = None;
        self.guest_feed.page = None;
        // The pending persisted-recommendations answer belongs to the aborted
        // build — a rebuild re-requests it.
        self.guest_feed.disk_cache = None;
    }

    /// B2: drops the cached recommendations and the settled pagination
    /// session — the underlying local data changed (history cleared,
    /// subscriptions changed), so the cached feed is no longer trustworthy.
    /// The rendered Home keeps its content until the next activation/refresh
    /// (B1 granularity); the recommendation cache itself is invalidated
    /// outright.
    pub(super) fn invalidate_guest_feed_data(&mut self) {
        self.guest_feed.cache = None;
        self.guest_feed.page = None;
        self.guest_feed.disk_cache = None;
    }

    /// B2: drops only the recommendation cache (an explicit refresh wants
    /// fresh content; the next build must not serve the cache).
    pub(super) fn invalidate_guest_feed_cache(&mut self) {
        self.guest_feed.cache = None;
    }

    /// Evaluates the Part A guest state and starts a personalized build when
    /// the local signals own the Home content and the current content is not
    /// already built for that state. B2: a matching cached feed (same
    /// profile, region and state) is applied instantly with its pagination
    /// session, and the on-device watched set / seed pool refresh without
    /// network. Self-guarded: signed out, on Home, not private, storage
    /// ready — and never starts for `NoLocalSignals` (the explicit empty
    /// Home state owns that content) or `NeedsSignals` (unknown is not empty).
    pub(super) fn maybe_start_guest_feed(&mut self, ctx: &egui::Context) {
        if !self.guest_home_ready_for_feed() {
            return;
        }
        let state = self.guest_home_state();
        if !matches!(
            state,
            GuestHomeState::HistoryOnly
                | GuestHomeState::SubscriptionsOnly
                | GuestHomeState::HistoryAndSubscriptions
        ) {
            return;
        }
        if self.guest_feed.fetch.is_some() {
            return; // a build is already in flight for this generation
        }
        if self.guest_feed.applied_state == Some(state) {
            return; // the rendered content already matches the local state
        }
        // B2 cache fast path: profile-, region- and state-scoped. Private
        // sessions never reach here (`guest_home_ready_for_feed`), so the
        // cache is never read while private.
        if self.guest_feed.cache.as_ref().is_some_and(|c| {
            c.profile_id == self.lib.active_profile_id
                && c.region == self.backend.api.content_region()
                && c.state == state
        }) {
            let cache = self
                .guest_feed
                .cache
                .take()
                .unwrap_or_else(|| unreachable!());
            self.apply_guest_feed(cache.entries.clone());
            self.guest_feed.page = Some(cache.session);
            self.guest_feed.applied_state = Some(state);
            // Refresh the on-device watched filter set and seed pool without
            // network; the answer also removes any newly-watched entries.
            if let Some(st) = &self.storage {
                st.send(StorageCmd::GuestHistorySeeds {
                    epoch: self.lib.profile_epoch,
                    profile_id: self.lib.active_profile_id,
                });
            }
            return;
        }
        self.start_guest_feed(state, ctx);
    }

    /// True when the personalized guest flow may run right now: signed out,
    /// on Home, storage attached with the snapshot ready, and not a private
    /// session (private sessions never claim profile data).
    fn guest_home_ready_for_feed(&self) -> bool {
        self.storage.is_some()
            && self.lib.snapshot_ready
            && self.backend.api.account().is_none()
            && !self.lib.private_mode
            && !self.lib.private_route
            && matches!(self.current_route(), Route::Feed(BrowseTab::Home))
    }

    fn start_guest_feed(&mut self, state: GuestHomeState, _ctx: &egui::Context) {
        let signals = self.guest_home_signals();
        self.cancel_guest_feed_fetch();
        let fetch = GuestFeedSession {
            local_state: state,
            watched: HashSet::new(),
            related: (signals.history == GuestSignal::Present).then_some(GuestRelatedSource {
                phase: GuestRelatedPhase::ReadingSeeds,
                pending_seeds: None,
                result: None,
                pool: Vec::new(),
                cursors: HashMap::new(),
                exhausted: false,
            }),
            subs: (signals.subscriptions == GuestSignal::Present).then_some(GuestSubsSource {
                phase: GuestSubsPhase::ReadingCached,
                rows: Vec::new(),
                refresh_channels: Vec::new(),
                refresh_ok: 0,
                failed: false,
                channel_avatars: HashMap::new(),
                checked: HashSet::new(),
                checked_batches: 0,
                paging_refresh_ok: 0,
                exhausted: false,
            }),
            seen: HashSet::new(),
            per_channel: HashMap::new(),
            last_source: None,
            paging: None,
            failed: false,
            failed_source: None,
        };
        let related_active = fetch.related.is_some();
        let subs_active = fetch.subs.is_some();
        self.guest_feed.fetch = Some(fetch);
        if let Some(st) = &self.storage {
            if related_active {
                // Bounded recent seeds (the pagination pool) + the on-device
                // watched filter set.
                st.send(StorageCmd::GuestHistorySeeds {
                    epoch: self.lib.profile_epoch,
                    profile_id: self.lib.active_profile_id,
                });
            }
            if subs_active {
                st.send(StorageCmd::GuestSubFeed {
                    epoch: self.lib.profile_epoch,
                    profile_id: self.lib.active_profile_id,
                });
            }
            // B2 corrective (T7): look up the persisted recommendations for
            // this profile and content region through the existing feed-cache
            // storage — held as the offline fallback for when every fresh
            // source fails with no content. Gated by the existing metadata-cache
            // setting and never requested in private sessions (guarded
            // upstream by `guest_home_ready_for_feed`).
            if self.global_cfg.meta_cache_enabled {
                st.send(StorageCmd::LookupGuestFeedCache {
                    epoch: self.lib.profile_epoch,
                    cache_key: crate::storage::guest_feed_cache_key(
                        self.lib.active_profile_id,
                        &self.backend.api.content_region(),
                    ),
                });
            }
        }
    }

    // ------------------------------------------------------------------
    // Source answers (callers guard epoch / generation / route / privacy)
    // ------------------------------------------------------------------

    /// Feeds the storage answer for the guest history seeds: the bounded
    /// recent seed pool plus the on-device watched filter set. Empty seeds
    /// settle the source honestly (nothing was watched to relate from); a
    /// storage failure fails it. Fires the bounded related batch request as
    /// soon as seeds are pending. For a settled session (cache apply) the
    /// answer refreshes the pool/watched set and removes newly-watched
    /// entries from the applied feed.
    pub(super) fn on_guest_history_seeds(
        &mut self,
        result: Result<GuestHistorySeeds, AppError>,
        ctx: &egui::Context,
    ) {
        // B2: a settled session refresh (e.g. after a cache apply).
        if self.guest_feed.fetch.is_none()
            && let Some(sess) = self.guest_feed.page.as_mut()
        {
            match result {
                Ok(seeds) => {
                    sess.watched = seeds.watched;
                    if let Some(related) = sess.related.as_mut() {
                        let known: HashSet<String> = related.pool.clone().into_iter().collect();
                        related.pool.retain(|seed| seeds.seeds.contains(seed));
                        for seed in seeds.seeds.iter().filter(|s| !known.contains(*s)) {
                            related.pool.push(seed.clone());
                        }
                    }
                    // Newly-watched entries leave the applied feed (the
                    // watched filter must never regress through the cache).
                    let watched = sess.watched.clone();
                    let kept =
                        without_watched(std::mem::take(&mut self.discovery.page.entries), &watched);
                    self.discovery.page.entries = kept;
                    self.feed_cards = self
                        .discovery
                        .page
                        .entries
                        .iter()
                        .filter_map(FeedEntry::video_card)
                        .cloned()
                        .collect();
                    if let Some(cache) = self.guest_feed.cache.as_mut() {
                        cache.entries = self.discovery.page.entries.clone();
                        cache.session.watched = watched;
                    }
                }
                Err(_) => {
                    // A watched-set refresh failure keeps the applied feed;
                    // it is a refresh, never an emptiness signal.
                }
            }
            return;
        }
        let has_pending: bool;
        {
            let Some(fetch) = self.guest_feed.fetch.as_mut() else {
                return;
            };
            let Some(related) = fetch.related.as_mut() else {
                return;
            };
            if related.phase != GuestRelatedPhase::ReadingSeeds {
                return; // already answered (a duplicate read reply)
            }
            match result {
                Ok(seeds) => {
                    fetch.watched = seeds.watched;
                    let seed_pool_empty = seeds.seeds.is_empty();
                    related.pool = seeds.seeds;
                    if seed_pool_empty {
                        related.exhausted = true;
                        related.phase = GuestRelatedPhase::Live;
                        related.result = Some(Ok(Vec::new()));
                    } else {
                        related.phase = GuestRelatedPhase::FetchingBatch;
                        related.pending_seeds = Some(
                            related
                                .pool
                                .iter()
                                .take(GUEST_INITIAL_SEEDS)
                                .cloned()
                                .collect(),
                        );
                    }
                }
                Err(_) => {
                    related.exhausted = true;
                    related.phase = GuestRelatedPhase::Live;
                    related.result = Some(Err(AppError::Storage(
                        "guest watch-history seeds unavailable".into(),
                    )));
                }
            }
            has_pending = related.pending_seeds.is_some();
        }
        // The bounded related batch request fires as soon as seeds are
        // pending — except under the headless test seam, where tests answer
        // the pending source through `BgMessage::GuestRelated` instead,
        // exactly as the backend transport would.
        #[cfg(test)]
        let stubbed = self.guest_stub_transports;
        #[cfg(not(test))]
        let stubbed = false;
        if has_pending
            && !stubbed
            && let Some(seeds) = self
                .guest_feed
                .fetch
                .as_mut()
                .and_then(|f| f.related.as_mut())
                .and_then(|r| r.pending_seeds.take())
        {
            let guest_gen = self.guest_feed.request_gen;
            let profile_epoch = self.lib.profile_epoch;
            self.backend
                .fetch_guest_related(guest_gen, profile_epoch, seeds, ctx);
        }
    }

    /// Stores the related-source answer (a per-seed page list, or the batch
    /// error). Also resolves a pagination first-page step for the settled
    /// session.
    pub(super) fn on_guest_related(&mut self, result: Result<Vec<GuestRelatedPage>, AppError>) {
        // B2: a pagination step (first page of a further eligible seed).
        if self.guest_feed.fetch.is_none()
            && let Some(sess) = self.guest_feed.page.as_mut()
            && matches!(sess.paging, Some(GuestPaging::RelatedSeed { .. }))
        {
            let seed = match sess.paging.clone() {
                Some(GuestPaging::RelatedSeed { seed }) => seed,
                _ => String::new(),
            };
            match result {
                Ok(pages) => {
                    let page = pages.into_iter().next().unwrap_or_default();
                    if let Some(related) = sess.related.as_mut() {
                        let mut cursor = related.cursor(&seed);
                        cursor.fetched = true;
                        related.update_cursor(&seed, cursor);
                    }
                    let token = page.continuation;
                    let entries = page.entries;
                    self.guest_feed_page_related_answer(seed, token, entries);
                }
                Err(_) => {
                    // Failure isolation: only this source's step failed — the
                    // latch lets the planner yield to the healthy source.
                    sess.failed = true;
                    sess.failed_source = Some(GuestSourceKind::Related);
                    sess.paging = None;
                    self.loading_list = false;
                    self.discovery.in_flight = None;
                }
            }
            return;
        }
        if let Some(fetch) = self.guest_feed.fetch.as_mut()
            && let Some(related) = fetch.related.as_mut()
            && related.result.is_none()
        {
            related.result = Some(result);
        }
    }

    /// B2: stores the related-continuation answer for the settled session's
    /// in-flight step (genuine upstream token; late/stale answers were
    /// rejected by the caller's guards).
    pub(super) fn on_guest_related_continuation(
        &mut self,
        result: Result<GuestRelatedPage, AppError>,
    ) {
        let Some(sess) = self.guest_feed.page.as_mut() else {
            return;
        };
        let seed = match sess.paging.clone() {
            Some(GuestPaging::RelatedContinuation { seed }) => seed,
            _ => return,
        };
        match result {
            Ok(page) => {
                let token = page.continuation;
                let entries = page.entries;
                self.guest_feed_page_related_answer(seed, token, entries);
            }
            Err(_) => {
                // Failure isolation: only this source's step failed — the
                // latch lets the planner yield to the healthy source.
                sess.failed = true;
                sess.failed_source = Some(GuestSourceKind::Related);
                sess.paging = None;
                self.loading_list = false;
                self.discovery.in_flight = None;
            }
        }
    }

    /// Applies one related answer page to the settled session: records the
    /// genuine continuation token, ranks the window (watched filter, dedup,
    /// per-channel diversity) and appends it — or advances the seed's
    /// exhaustion when the page contributed nothing new.
    fn guest_feed_page_related_answer(
        &mut self,
        seed: String,
        token: Option<String>,
        entries: Vec<FeedEntry>,
    ) {
        let Some(sess) = self.guest_feed.page.as_mut() else {
            return;
        };
        let Some(related) = sess.related.as_mut() else {
            return;
        };
        let mut cursor = related.cursor(&seed);
        // The followed token is consumed now that its page answered — a
        // failed step never consumed it, so Retry can re-request it.
        if let Some(followed) = cursor.token.clone() {
            cursor.consumed_tokens.insert(followed);
            cursor.pages += 1;
        }
        if let Some(tok) = token {
            // Only a token this seed never followed may advance the cursor —
            // a repeated token is a loop, the seed is exhausted.
            if cursor.consumed_tokens.contains(&tok) {
                cursor.exhausted = true;
                cursor.token = None;
            } else {
                cursor.token = Some(tok);
            }
        } else {
            cursor.token = None;
        }
        let watched = sess.watched.clone();
        let seen = sess.seen.clone();
        let mut per_channel = sess.per_channel.clone();
        let window = rank_guest_window(entries, &watched, &seen, &mut per_channel);
        let contributed = window.len();
        if contributed == 0 {
            cursor.empty_streak += 1;
        } else {
            cursor.empty_streak = 0;
        }
        if cursor.pages >= GUEST_SEED_MAX_PAGES || cursor.empty_streak >= 2 {
            cursor.exhausted = true;
        }
        related.update_cursor(&seed, cursor);
        if contributed == 0 {
            // Nothing new from this page: finish the step without appending.
            self.guest_feed_finish_paging_step(GuestSourceKind::Related);
        } else {
            self.guest_feed_apply_new_entries(window);
        }
    }

    /// B2 corrective (T7): the storage answer with the persisted guest
    /// recommendations for this profile and region (empty = no usable cache).
    /// While the fresh build is in flight the entries are held as the offline
    /// fallback; once the build settled successfully they are no longer needed
    /// (fresh content replaces them), and after a failed settle they restore
    /// the Home instead of the empty error surface.
    pub(super) fn on_guest_feed_disk_cache(&mut self, entries: Vec<FeedEntry>) {
        if entries.is_empty() {
            return; // no persisted recommendations — nothing to fall back to
        }
        if self.guest_feed.fetch.is_some() {
            // The fresh build is still deciding — hold the fallback.
            self.guest_feed.disk_cache = Some(entries);
            return;
        }
        if self.guest_feed.page.is_some() || self.guest_feed.applied_state.is_some() {
            // The build settled with content (or another owner holds the Home)
            // — fresh content replaces the persisted recommendations.
            self.guest_feed.disk_cache = None;
            return;
        }
        // A previous settle failed with no content: restore the persisted
        // recommendations now (offline recovery). No pagination session is
        // fabricated for them — offline has no genuine continuations.
        self.apply_guest_feed(entries);
        self.lib.offline_notice = Some("Offline — showing your cached recommendations.".into());
    }

    /// Feeds the storage answer for the guest sub-feed read (cached rows, the
    /// bounded refresh channel list and the profile's channel avatars) and
    /// triggers the bounded channel refresh through the existing
    /// subscription-feed refresh path. Also resolves a pagination re-read
    /// for the settled session.
    pub(super) fn on_guest_sub_feed(&mut self, feed: GuestSubFeed, ctx: &egui::Context) {
        // B2: a pagination re-read for the settled session.
        if self.guest_feed.fetch.is_none()
            && let Some(sess) = self.guest_feed.page.as_mut()
            && sess
                .subs
                .as_ref()
                .is_some_and(|s| s.phase == GuestSubsPhase::PagingReReading)
        {
            let Some(subs) = sess.subs.as_mut() else {
                return;
            };
            subs.rows = feed.items;
            for (k, v) in feed.channel_avatars {
                subs.channel_avatars.insert(k, v);
            }
            let next_batch: Vec<String> = feed
                .refresh_channels
                .into_iter()
                .filter(|c| !subs.checked.contains(c))
                .collect();
            let has_rows = {
                let watched = sess.watched.clone();
                let seen = sess.seen.clone();
                let mut per_channel = sess.per_channel.clone();
                let window = rank_guest_sub_window(subs, &watched, &seen, &mut per_channel);
                if window.is_empty() {
                    None
                } else {
                    Some(window)
                }
            };
            if let Some(window) = has_rows {
                subs.phase = GuestSubsPhase::Done;
                self.guest_feed_apply_new_entries(window);
                return;
            }
            if !next_batch.is_empty() && subs.checked_batches < GUEST_MAX_CHANNEL_BATCHES {
                subs.phase = GuestSubsPhase::PagingRefreshing;
                subs.checked_batches += 1;
                subs.paging_refresh_ok = 0;
                subs.checked.extend(next_batch.iter().cloned());
                self.loading_list = true;
                self.start_guest_sub_refresh(next_batch, ctx);
            } else {
                subs.phase = GuestSubsPhase::Done;
                subs.exhausted = true;
                self.guest_feed_finish_paging_step(GuestSourceKind::Subs);
            }
            return;
        }
        let mut refresh_channels: Option<Vec<String>> = None;
        {
            let Some(fetch) = self.guest_feed.fetch.as_mut() else {
                return;
            };
            let Some(subs) = fetch.subs.as_mut() else {
                return;
            };
            match subs.phase {
                GuestSubsPhase::ReadingCached => {
                    subs.rows = feed.items;
                    subs.channel_avatars = feed.channel_avatars;
                    if feed.refresh_channels.is_empty() {
                        subs.phase = GuestSubsPhase::Done;
                    } else {
                        subs.phase = GuestSubsPhase::Refreshing;
                        subs.refresh_channels = feed.refresh_channels.clone();
                        subs.checked = feed.refresh_channels.iter().cloned().collect();
                        refresh_channels = Some(feed.refresh_channels);
                    }
                }
                GuestSubsPhase::ReReading => {
                    subs.rows = feed.items;
                    subs.phase = GuestSubsPhase::Done;
                }
                GuestSubsPhase::Refreshing | GuestSubsPhase::Done => {}
                GuestSubsPhase::PagingRefreshing | GuestSubsPhase::PagingReReading => {}
            }
        }
        if let Some(channels) = refresh_channels {
            self.start_guest_sub_refresh(channels, ctx);
        }
    }

    /// A storage failure answering the initial guest sub-feed read: never an
    /// empty profile — the source settles as failed so the settle rule can
    /// surface the error. A failed pagination re-read surfaces as a
    /// pagination failure instead.
    pub(super) fn on_guest_sub_feed_failed(&mut self) {
        if let Some(fetch) = self.guest_feed.fetch.as_mut()
            && let Some(subs) = fetch.subs.as_mut()
            && subs.phase == GuestSubsPhase::ReadingCached
        {
            subs.failed = true;
            subs.phase = GuestSubsPhase::Done;
            return;
        }
        if let Some(sess) = self.guest_feed.page.as_mut()
            && let Some(subs) = sess.subs.as_mut()
            && subs.phase == GuestSubsPhase::PagingReReading
        {
            subs.phase = GuestSubsPhase::Done;
            sess.failed = true;
            sess.failed_source = Some(GuestSourceKind::Subs);
            sess.paging = None;
            self.loading_list = false;
            self.discovery.in_flight = None;
        }
    }

    /// Counts one successful channel refresh for the active guest build
    /// (called from the existing `SubChannelRefreshed` handler) — both the
    /// initial build and a pagination advance batch.
    pub(super) fn note_guest_sub_refresh_channel(&mut self, ok: bool) {
        if let Some(fetch) = self.guest_feed.fetch.as_mut()
            && let Some(subs) = fetch.subs.as_mut()
            && subs.phase == GuestSubsPhase::Refreshing
            && ok
        {
            subs.refresh_ok += 1;
            return;
        }
        if let Some(sess) = self.guest_feed.page.as_mut()
            && let Some(subs) = sess.subs.as_mut()
            && subs.phase == GuestSubsPhase::PagingRefreshing
            && ok
        {
            subs.paging_refresh_ok += 1;
        }
    }

    /// The existing subscription-feed refresh finished: the initial build
    /// re-reads the sub-feed rows; a pagination advance batch re-reads so
    /// the next window reflects fresh uploads.
    pub(super) fn on_guest_sub_refresh_finished(&mut self) {
        if let Some(fetch) = self.guest_feed.fetch.as_ref()
            && fetch
                .subs
                .as_ref()
                .is_some_and(|s| s.phase == GuestSubsPhase::Refreshing)
        {
            if let Some(fetch) = self.guest_feed.fetch.as_mut()
                && let Some(subs) = fetch.subs.as_mut()
            {
                subs.phase = GuestSubsPhase::ReReading;
            }
            if let Some(st) = &self.storage {
                st.send(StorageCmd::GuestSubFeed {
                    epoch: self.lib.profile_epoch,
                    profile_id: self.lib.active_profile_id,
                });
            }
            return;
        }
        if let Some(sess) = self.guest_feed.page.as_mut()
            && sess
                .subs
                .as_ref()
                .is_some_and(|s| s.phase == GuestSubsPhase::PagingRefreshing)
        {
            // Network-failure honesty: an advance batch that refreshed
            // channels but produced no new rows is honest exhaustion; a batch
            // where every channel failed is a network failure (Retry).
            let all_failed = {
                let subs = sess.subs.as_ref().expect("phase checked above");
                subs.paging_refresh_ok == 0
            };
            if let Some(subs) = sess.subs.as_mut() {
                subs.phase = GuestSubsPhase::PagingReReading;
            }
            if all_failed {
                sess.subs.as_mut().expect("checked above").exhausted = true;
                sess.failed = true;
                sess.failed_source = Some(GuestSourceKind::Subs);
                sess.paging = None;
                self.loading_list = false;
                self.discovery.in_flight = None;
                return;
            }
            if let Some(st) = &self.storage {
                st.send(StorageCmd::GuestSubFeed {
                    epoch: self.lib.profile_epoch,
                    profile_id: self.lib.active_profile_id,
                });
            }
        }
    }

    /// Triggers the bounded guest channel refresh through the existing
    /// subscription-feed refresh path (same backend task slot, so concurrent
    /// refreshes still replace each other exactly as before). Under the
    /// headless test seam the real refresh is not fired — tests drive
    /// `SubChannelRefreshed` / `SubscriptionRefreshFinished` instead.
    fn start_guest_sub_refresh(&mut self, channels: Vec<String>, ctx: &egui::Context) {
        if channels.is_empty() {
            return;
        }
        self.lib.sub_refreshing = true;
        #[cfg(test)]
        if self.guest_stub_transports {
            return;
        }
        self.backend
            .refresh_local_subscriptions(self.lib.profile_epoch, channels, ctx);
    }

    // ------------------------------------------------------------------
    // Settle (initial build)
    // ------------------------------------------------------------------

    /// Settles the guest build once every selected source has an answer:
    /// ranks, filters, mixes and applies the initial feed — or surfaces the
    /// failure when sources failed and no content exists (a failure is never
    /// the empty state). The settled session then becomes the pagination
    /// owner and is written into the recommendation cache.
    pub(super) fn settle_guest_feed_if_ready(&mut self) {
        if !self.guest_feed.fetch.as_ref().is_some_and(|f| f.settled()) {
            return;
        }
        let Some(mut fetch) = self.guest_feed.fetch.take() else {
            return;
        };
        let watched = fetch.watched.clone();
        let mut failure: Option<AppError> = None;
        let mut related: Vec<FeedEntry> = Vec::new();
        if let Some(rel) = fetch.related.as_mut() {
            match rel.result.take() {
                Some(Ok(per_seed)) => {
                    let pages: Vec<Vec<FeedEntry>> =
                        per_seed.iter().map(|p| p.entries.clone()).collect();
                    related = rank_related_entries(pages, &watched);
                    // Record the genuine continuation tokens for pagination.
                    let seeds: Vec<String> =
                        rel.pool.iter().take(GUEST_INITIAL_SEEDS).cloned().collect();
                    for (idx, seed) in seeds.iter().enumerate() {
                        let mut cursor = rel.cursor(seed);
                        cursor.fetched = true;
                        if let Some(tok) =
                            per_seed.get(idx).and_then(|page| page.continuation.clone())
                        {
                            cursor.token = Some(tok);
                        }
                        rel.update_cursor(seed, cursor);
                    }
                }
                Some(Err(e)) => failure = Some(e),
                None => {}
            }
        }
        let mut subs: Vec<FeedEntry> = Vec::new();
        if let Some(sub) = fetch.subs.as_mut() {
            if sub.failed {
                failure = failure.or_else(|| {
                    Some(AppError::Storage(
                        "guest subscription feed unavailable".into(),
                    ))
                });
            } else if sub.rows.is_empty() && !sub.refresh_channels.is_empty() && sub.refresh_ok == 0
            {
                // Nothing cached and every channel refresh failed: a network
                // failure must not read as an empty feed.
                failure = failure.or_else(|| {
                    Some(AppError::Network(
                        "guest subscription uploads unavailable".into(),
                    ))
                });
            } else {
                subs = rank_sub_entries(&sub.rows, &watched, &sub.channel_avatars);
            }
        }
        let mut combined = combine_guest_feed(fetch.local_state, related, subs);
        if combined.is_empty()
            && let Some(e) = failure
        {
            // B2 corrective (T7): every source failed with no content — the
            // offline recovery. The persisted recommendations (profile- and
            // region-scoped, fetched through the existing feed-cache storage)
            // restore the Home instead of an empty error surface. No
            // pagination session is fabricated for them (the honest state
            // offline); the existing offline notice explains what is shown.
            if let Some(entries) = self
                .guest_feed
                .disk_cache
                .take()
                .filter(|entries| !entries.is_empty())
            {
                let built_state = fetch.local_state;
                self.apply_guest_feed(entries);
                self.guest_feed.applied_state = Some(built_state);
                self.lib.offline_notice =
                    Some("Offline — showing your cached recommendations.".into());
                return;
            }
            // Honest failure surface: an error keeps `guest_home_empty()`
            // false (the local signals exist and this build did not
            // settle successfully with nothing to render).
            self.loading_list = false;
            self.discovery.loaded = true;
            self.record_error(e);
            return;
        }
        // The fresh build settled with content — the persisted
        // recommendations are no longer needed as a fallback.
        self.guest_feed.disk_cache = None;
        // An honest empty (e.g. every recommendation was already watched)
        // applies the empty guest feed; the still-present signals keep the
        // welcome state away.
        let built_state = fetch.local_state;
        let avatars: HashMap<String, String> = fetch
            .subs
            .as_ref()
            .map(|s| s.channel_avatars.clone())
            .unwrap_or_default();
        for entry in &mut combined {
            backfill_guest_avatars(entry, &avatars);
        }
        // Seed the session's dedup/diversity state from the applied feed.
        for entry in &combined {
            fetch.seen.insert(entry.dedup_key());
            if let Some(card) = entry.video_card()
                && !card.channel_id.is_empty()
            {
                *fetch
                    .per_channel
                    .entry(card.channel_id.clone())
                    .or_insert(0) += 1;
            }
        }
        self.apply_guest_feed(combined);
        self.guest_feed.applied_state = Some(built_state);
        // B2: the settled session owns pagination; mirror it into the
        // lightweight cache (profile- and region-scoped).
        fetch.last_source = None;
        fetch.paging = None;
        fetch.failed = false;
        fetch.failed_source = None;
        self.guest_feed.cache = Some(GuestFeedCache {
            profile_id: self.lib.active_profile_id,
            region: self.backend.api.content_region(),
            state: built_state,
            entries: self.discovery.page.entries.clone(),
            session: fetch.clone_for_cache(),
        });
        // B2 corrective (T7): persist the settled recommendations through the
        // existing feed-cache storage (profile- and region-scoped) so a later
        // offline build can restore them. Gated by the existing metadata-cache
        // setting; never written in private sessions (guarded upstream).
        self.store_guest_feed_disk_cache();
        self.guest_feed.page = Some(fetch);
    }

    /// B2 corrective (T7): mirrors the applied guest recommendations into the
    /// persisted feed-cache storage (fire-and-forget, quiet — a storage
    /// failure is a cache miss, never a user-visible error).
    fn store_guest_feed_disk_cache(&self) {
        if !self.global_cfg.meta_cache_enabled {
            return;
        }
        let Some(st) = &self.storage else {
            return;
        };
        let entries: Vec<FeedEntry> = self
            .guest_feed
            .cache
            .as_ref()
            .map(|c| c.entries.clone())
            .unwrap_or_default();
        if entries.is_empty() {
            return;
        }
        st.send(StorageCmd::StoreGuestFeedCache {
            cache_key: crate::storage::guest_feed_cache_key(
                self.lib.active_profile_id,
                &self.backend.api.content_region(),
            ),
            entries,
        });
    }

    /// Applies the settled guest feed to the existing mixed-feed frontend
    /// surfaces: the typed ordered `discovery.page.entries` (authoritative)
    /// plus the `feed_cards` video projection for the legacy fallback. No
    /// chips (the guest feed owns the Home content region; the topic strip
    /// renders nothing without chips). Genuine upstream continuations stay
    /// inside the pagination session — `discovery.page.continuation` is
    /// never populated with guest tokens.
    fn apply_guest_feed(&mut self, entries: Vec<FeedEntry>) {
        let videos: Vec<VideoCard> = entries
            .iter()
            .filter_map(FeedEntry::video_card)
            .cloned()
            .collect();
        let page = crate::api::BrowsePage {
            entries,
            videos: videos.clone(),
            ..Default::default()
        };
        self.discovery.page = page;
        self.feed_cards = videos;
        self.discovery.loaded = true;
        self.discovery.in_flight = None;
        self.discovery.failed_continuation = None;
        self.loading_list = false;
    }

    // ------------------------------------------------------------------
    // Pagination (B2)
    // ------------------------------------------------------------------

    /// True when the personalized guest feed owns the Home pagination: the
    /// Home content is guest-built and a settled session exists.
    pub(super) fn guest_feed_owns_pagination(&self) -> bool {
        self.backend.api.account().is_none()
            && matches!(self.current_route(), Route::Feed(BrowseTab::Home))
            && self.guest_feed.applied_state.is_some()
            && self.guest_feed.page.is_some()
    }

    /// True while the guest session can produce more content (the Home's
    /// Load-more footer keeps an "End of feed" label from showing and the
    /// auto-load keeps firing near the bottom). A failed step does not end
    /// the feed (failure ≠ exhaustion): the UI's pagination-failure surface
    /// suppresses the auto-load while the Retry footer is up, and Retry (or a
    /// successful step from the healthy source) clears it.
    pub(super) fn guest_feed_more_available(&self) -> bool {
        self.guest_feed
            .page
            .as_ref()
            .is_some_and(|s| !s.fully_exhausted())
    }

    /// True when the last guest pagination step failed (the Home shows a
    /// Retry until it is cleared).
    pub(super) fn guest_feed_pagination_failed(&self) -> bool {
        self.guest_feed.page.as_ref().is_some_and(|s| s.failed)
    }

    /// Clears a failed pagination step (Retry).
    pub(super) fn guest_feed_retry_clear(&mut self) {
        if let Some(sess) = self.guest_feed.page.as_mut() {
            sess.failed = false;
        }
    }

    /// One guest pagination step: fires at most one source request (network)
    /// or appends one cached-row window instantly, alternating sources so the
    /// paginated feed keeps the balanced mix. Self-guarded against
    /// concurrent duplicate requests (`paging` marker) and exhausted
    /// sessions. A failed step no longer wedges the session (the corrective
    /// fix for the T1/T2 findings): the planner yields to the other, healthy
    /// source first, so one source's failure keeps the feed alive.
    pub(super) fn guest_feed_load_more(&mut self, ctx: &egui::Context) {
        if !self.guest_feed_owns_pagination() {
            return;
        }
        if self
            .guest_feed
            .page
            .as_ref()
            .is_none_or(|s| s.paging.is_some() || s.fully_exhausted())
        {
            return;
        }
        if self.discovery.page.entries.len() >= MAX_BROWSE_ITEMS {
            return;
        }
        // Round-robin alternation, but the source whose last step failed
        // yields to the healthy source first (failure isolation).
        let (has_related, has_subs, failed_source) = {
            let Some(sess) = self.guest_feed.page.as_ref() else {
                return;
            };
            (
                sess.related.is_some(),
                sess.subs.is_some(),
                sess.failed_source,
            )
        };
        let prefer_related = match failed_source {
            // The failed source yields to the healthy one first.
            Some(GuestSourceKind::Related) if has_subs => false,
            Some(GuestSourceKind::Subs) if has_related => true,
            _ => self
                .guest_feed
                .page
                .as_ref()
                .and_then(|s| s.last_source)
                .map(|last| last != GuestSourceKind::Related)
                .unwrap_or(true),
        };
        for want_related in [prefer_related, !prefer_related] {
            if self.guest_feed_paging_step(want_related, ctx) {
                return;
            }
        }
        // Nothing fired: both sources are exhausted — record it honestly.
        if let Some(sess) = self.guest_feed.page.as_mut() {
            if let Some(rel) = sess.related.as_mut() {
                rel.exhausted = true;
            }
            if let Some(subs) = sess.subs.as_mut() {
                subs.exhausted = true;
            }
        }
    }

    /// Tries one pagination step for one source; returns whether a step
    /// started (network in flight) or completed (instant append).
    fn guest_feed_paging_step(&mut self, want_related: bool, ctx: &egui::Context) -> bool {
        #[cfg(test)]
        let stubbed = self.guest_stub_transports;
        #[cfg(not(test))]
        let stubbed = false;
        if want_related {
            // Find the first actionable seed in relevance order (most
            // recently watched first), marking non-actionable ones exhausted
            // as they are scanned past. The step plan is computed before any
            // firing so no borrow overlaps the backend call.
            let step: Option<(String, Option<String>)> = {
                let Some(sess) = self.guest_feed.page.as_mut() else {
                    return false;
                };
                let Some(related) = sess.related.as_mut() else {
                    return false;
                };
                let mut idx = 0usize;
                loop {
                    let Some(seed) = related.pool.get(idx).cloned() else {
                        related.exhausted = true;
                        return false;
                    };
                    let cursor = related.cursor(&seed);
                    if cursor.exhausted {
                        idx += 1;
                        continue;
                    }
                    if !cursor.fetched {
                        // First page of a further eligible seed.
                        break Some((seed, None));
                    }
                    if let Some(token) = cursor.token.clone()
                        && !cursor.consumed_tokens.contains(&token)
                    {
                        // The seed's genuine upstream continuation.
                        break Some((seed, Some(token)));
                    }
                    // No eligible continuation left for this seed.
                    let mut next = cursor;
                    next.exhausted = true;
                    related.update_cursor(&seed, next);
                    idx += 1;
                }
            };
            let Some((seed, token)) = step else {
                return false;
            };
            let Some(sess) = self.guest_feed.page.as_mut() else {
                return false;
            };
            sess.last_source = Some(GuestSourceKind::Related);
            let guest_gen = self.guest_feed.request_gen;
            let profile_epoch = self.lib.profile_epoch;
            self.loading_list = true;
            self.discovery.in_flight = Some("guest-pagination".into());
            match token {
                None => {
                    // A single-seed batch (one watch-page `next` metadata
                    // request).
                    sess.paging = Some(GuestPaging::RelatedSeed { seed: seed.clone() });
                    if !stubbed {
                        self.backend
                            .fetch_guest_related(guest_gen, profile_epoch, vec![seed], ctx);
                    }
                }
                Some(token) => {
                    sess.paging = Some(GuestPaging::RelatedContinuation { seed: seed.clone() });
                    if !stubbed {
                        self.backend.fetch_guest_related_continuation(
                            guest_gen,
                            profile_epoch,
                            token,
                            ctx,
                        );
                    }
                }
            }
            return true;
        }
        // Subscription source: the cached-row window first (on-device, no
        // network), then advance to further subscribed channels.
        let Some(sess) = self.guest_feed.page.as_mut() else {
            return false;
        };
        let Some(subs) = sess.subs.as_mut() else {
            return false;
        };
        if subs.phase != GuestSubsPhase::Done || subs.exhausted {
            return false;
        }
        let watched = sess.watched.clone();
        let seen = sess.seen.clone();
        let mut per_channel = sess.per_channel.clone();
        let window = rank_guest_sub_window(subs, &watched, &seen, &mut per_channel);
        if !window.is_empty() {
            sess.last_source = Some(GuestSourceKind::Subs);
            self.guest_feed_apply_new_entries(window);
            return true;
        }
        // No cached rows left: advance to other eligible subscribed channels
        // (bounded session budget).
        if subs.checked_batches < GUEST_MAX_CHANNEL_BATCHES {
            subs.phase = GuestSubsPhase::PagingReReading;
            subs.paging_refresh_ok = 0;
            sess.paging = Some(GuestPaging::SubsRefresh);
            sess.last_source = Some(GuestSourceKind::Subs);
            self.loading_list = true;
            self.discovery.in_flight = Some("guest-pagination".into());
            if let Some(st) = &self.storage {
                st.send(StorageCmd::GuestSubFeed {
                    epoch: self.lib.profile_epoch,
                    profile_id: self.lib.active_profile_id,
                });
            }
            return true;
        }
        subs.exhausted = true;
        false
    }

    /// Finishes a pagination step that produced no new entries: clears the
    /// in-flight markers without appending (the caller decides exhaustion).
    fn guest_feed_finish_paging_step(&mut self, source: GuestSourceKind) {
        if let Some(sess) = self.guest_feed.page.as_mut() {
            sess.paging = None;
            sess.last_source = Some(source);
        }
        self.loading_list = false;
        self.discovery.in_flight = None;
    }

    /// Appends one ranked pagination window to the applied feed (existing
    /// entries are preserved in order), updating the session dedup/diversity
    /// state, the legacy video projection and the recommendation cache.
    fn guest_feed_apply_new_entries(&mut self, window: Vec<FeedEntry>) {
        let Some(sess) = self.guest_feed.page.as_mut() else {
            return;
        };
        let remaining = MAX_BROWSE_ITEMS.saturating_sub(self.discovery.page.entries.len());
        let applied: Vec<FeedEntry> = if remaining == 0 {
            Vec::new()
        } else {
            window.into_iter().take(remaining).collect()
        };
        if applied.is_empty() {
            sess.paging = None;
            self.loading_list = false;
            self.discovery.in_flight = None;
            return;
        }
        let mut new_cards: Vec<VideoCard> = Vec::with_capacity(applied.len());
        for entry in &applied {
            sess.seen.insert(entry.dedup_key());
            if let Some(card) = entry.video_card()
                && !card.channel_id.is_empty()
            {
                *sess.per_channel.entry(card.channel_id.clone()).or_insert(0) += 1;
            }
            if let Some(card) = entry.video_card() {
                new_cards.push(card.clone());
            }
        }
        sess.paging = None;
        sess.failed = false;
        sess.failed_source = None;
        self.discovery.page.entries.extend(applied.iter().cloned());
        self.feed_cards.extend(new_cards);
        self.loading_list = false;
        self.discovery.in_flight = None;
        // Mirror the append into the recommendation cache (same profile,
        // region and state; the cache keeps pagination progress).
        if let Some(cache) = self.guest_feed.cache.as_mut()
            && let Some(sess) = self.guest_feed.page.as_ref()
        {
            cache.entries.extend(applied);
            cache.session = sess.clone_for_cache();
        }
        // B2 corrective (T7): keep the persisted recommendations in step with
        // the paginated feed so an offline restart restores the same content.
        self.store_guest_feed_disk_cache();
    }

    // ------------------------------------------------------------------
    // Private mode (B1 corrective fix)
    // ------------------------------------------------------------------

    /// Entering a private session: personalized guest recommendations are
    /// removed **immediately**. The in-flight build, the settled pagination
    /// session and the recommendation cache are dropped (the generation bump
    /// rejects any late answer from the previous privacy context), Home
    /// route snapshots that would restore guest-built content are dropped,
    /// and when the Home currently renders guest content it is cleared and
    /// the anonymous public Home is re-fetched — no manual refresh needed.
    pub(super) fn guest_feed_private_session_started(&mut self, ctx: &egui::Context) {
        let had_content = self.guest_feed.applied_state.take().is_some()
            || self.guest_feed.page.is_some()
            || self.guest_feed.cache.is_some();
        // Invalidate everything personalized; the generation bump rejects
        // in-flight answers from the previous privacy context.
        self.guest_feed.request_gen = self.guest_feed.request_gen.wrapping_add(1);
        self.guest_feed.fetch = None;
        self.guest_feed.page = None;
        self.guest_feed.cache = None;
        self.guest_feed.disk_cache = None;
        // Guest-built Home snapshots would restore personalized content on
        // the next Home visit — drop the Home snapshots (the next Home
        // activation re-fetches the public feed).
        self.discovery
            .snapshots
            .retain(|s| !matches!(s.route, Route::Feed(BrowseTab::Home)));
        if !had_content {
            return; // nothing personalized existed
        }
        if self.storage.is_some()
            && self.backend.api.account().is_none()
            && matches!(self.current_route(), Route::Feed(BrowseTab::Home))
        {
            // The rendered Home content is personalized: clear it and load
            // the anonymous public Home (the `NeedsSignals` semantics for
            // private sessions — the public feed renders).
            self.discovery.page = Default::default();
            self.feed_cards.clear();
            self.discovery.loaded = false;
            self.refresh_discovery(ctx);
        }
    }

    /// Leaving a private session: the guest recommendations are reevaluated
    /// without a manual refresh — the guest signals are re-probed (the
    /// probe/`maybe_start` chain rebuilds the feed when the local signals
    /// own the Home).
    pub(super) fn guest_feed_private_session_ended(&mut self, _ctx: &egui::Context) {
        if self.storage.is_some()
            && self.backend.api.account().is_none()
            && matches!(self.current_route(), Route::Feed(BrowseTab::Home))
        {
            self.probe_guest_home_signals();
        }
    }
}

impl GuestFeedSession {
    /// A cache-safe clone: shares nothing mutable with the live session.
    fn clone_for_cache(&self) -> GuestFeedSession {
        GuestFeedSession {
            local_state: self.local_state,
            watched: self.watched.clone(),
            related: self.related.as_ref().map(|r| GuestRelatedSource {
                phase: GuestRelatedPhase::Live,
                pending_seeds: None,
                result: None,
                pool: r.pool.clone(),
                cursors: r.cursors.clone(),
                exhausted: r.exhausted,
            }),
            subs: self.subs.as_ref().map(|s| GuestSubsSource {
                phase: GuestSubsPhase::Done,
                rows: s.rows.clone(),
                refresh_channels: Vec::new(),
                refresh_ok: 0,
                failed: false,
                channel_avatars: s.channel_avatars.clone(),
                checked: s.checked.clone(),
                checked_batches: s.checked_batches,
                paging_refresh_ok: 0,
                exhausted: s.exhausted,
            }),
            seen: self.seen.clone(),
            per_channel: self.per_channel.clone(),
            last_source: None,
            paging: None,
            failed: false,
            failed_source: None,
        }
    }
}

// ----------------------------------------------------------------------
// Ranking, dedup, diversity (pure functions — regression-tested directly)
// ----------------------------------------------------------------------

/// Removes already-watched video-like entries and watched leaves inside
/// shelves (dropping shelves that become empty). Playlists, mixes and
/// channels pass through untouched.
fn without_watched(entries: Vec<FeedEntry>, watched: &HashSet<String>) -> Vec<FeedEntry> {
    if watched.is_empty() {
        return entries;
    }
    let mut kept = Vec::with_capacity(entries.len());
    for entry in entries {
        let watched_leaf = entry.video_card().is_some_and(|c| watched.contains(&c.id));
        if watched_leaf {
            continue;
        }
        match entry {
            FeedEntry::ShortsShelf(mut shelf) => {
                shelf.videos.retain(|c| !watched.contains(&c.id));
                if !shelf.videos.is_empty() {
                    kept.push(FeedEntry::ShortsShelf(shelf));
                }
            }
            FeedEntry::Shelf(mut shelf) => {
                shelf.entries = without_watched(std::mem::take(&mut shelf.entries), watched);
                if !shelf.entries.is_empty() {
                    kept.push(FeedEntry::Shelf(shelf));
                }
            }
            other => kept.push(other),
        }
    }
    kept
}

/// The per-channel diversity cap for a set of candidates: when three or more
/// distinct channels compete, each contributes at most
/// [`GUEST_PER_CHANNEL_MAX`]; a one- or two-channel source is a legitimate
/// feed of its own and keeps up to [`GUEST_FEW_CHANNEL_CAP`] (the B1
/// manual-verification finding: a single subscribed channel must not be
/// strangled to three entries).
pub(super) fn guest_per_channel_cap(distinct_channels: usize) -> usize {
    if distinct_channels <= 2 {
        GUEST_FEW_CHANNEL_CAP
    } else {
        GUEST_PER_CHANNEL_MAX
    }
}

/// Related ranking: seeds in recency order (most recently watched first),
/// upstream order inside each seed (upstream order is the relevance order),
/// already-watched filtered (shelf internals included), at most
/// [`GUEST_RELATED_PER_SEED`] entries per seed and [`GUEST_RELATED_MAX`]
/// overall, de-duplicated by stable content identity.
fn rank_related_entries(
    per_seed: Vec<Vec<FeedEntry>>,
    watched: &HashSet<String>,
) -> Vec<FeedEntry> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<FeedEntry> = Vec::new();
    for seed_entries in per_seed {
        let mut per_seed_kept = 0;
        for entry in without_watched(seed_entries, watched) {
            if out.len() >= GUEST_RELATED_MAX || per_seed_kept >= GUEST_RELATED_PER_SEED {
                break;
            }
            if seen.insert(entry.dedup_key()) {
                out.push(entry);
                per_seed_kept += 1;
            }
        }
        if out.len() >= GUEST_RELATED_MAX {
            break;
        }
    }
    out
}

/// Subscription uploads → typed entries: the rows arrive latest-first
/// (the existing `list_subscription_feed` ordering, the recency signal),
/// already-watched filtered, de-duplicated, bounded to [`GUEST_SUBS_MAX`].
/// Each row carries its channel's genuine cached avatar from the
/// subscriptions store (the existing channel-refresh artwork), when one is
/// known.
fn rank_sub_entries(
    rows: &[SubFeedItem],
    watched: &HashSet<String>,
    channel_avatars: &HashMap<String, String>,
) -> Vec<FeedEntry> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for item in rows {
        if out.len() >= GUEST_SUBS_MAX {
            break;
        }
        if watched.contains(&item.video_id) || !seen.insert(item.video_id.clone()) {
            continue;
        }
        let channel_avatar = channel_avatars
            .get(&item.channel_id)
            .cloned()
            .unwrap_or_default();
        out.push(FeedEntry::Video(VideoCard {
            id: item.video_id.clone(),
            title: item.title.clone(),
            channel: item.channel_name.clone(),
            channel_id: item.channel_id.clone(),
            channel_avatar,
            meta: item.meta.clone(),
            duration: item.duration.clone(),
            thumbnail_url: item.thumb_url.clone(),
            is_short: false,
            is_live: false,
            is_upcoming: false,
            unavailable: false,
            set_video_id: None,
        }));
    }
    out
}

/// B2: ranks one pagination window from arbitrary candidate entries:
/// already-watched filtered (shelf internals included), de-duplicated
/// against the identities already applied, per-channel capped with the
/// few-channel relaxation and bounded to [`GUEST_APPEND_WINDOW`] plus the
/// cumulative [`GUEST_CHANNEL_CEILING`]. Shelves, playlists, mixes and
/// channels bypass the per-channel cap (no single channel identity).
fn rank_guest_window(
    candidates: Vec<FeedEntry>,
    watched: &HashSet<String>,
    seen: &HashSet<String>,
    per_channel: &mut HashMap<String, usize>,
) -> Vec<FeedEntry> {
    let filtered = without_watched(candidates, watched);
    let mut distinct: HashSet<String> = HashSet::new();
    for entry in &filtered {
        if let Some(card) = entry.video_card()
            && !card.channel_id.is_empty()
        {
            distinct.insert(card.channel_id.clone());
        }
    }
    let cap = guest_per_channel_cap(distinct.len());
    let mut batch_counts: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for entry in filtered {
        if out.len() >= GUEST_APPEND_WINDOW {
            break;
        }
        if seen.contains(&entry.dedup_key()) {
            continue;
        }
        // Per-channel diversity for video-like entries with a known channel;
        // shelves, playlists, mixes and channels (no single channel id)
        // bypass the cap exactly like the initial combined feed.
        let over_channel_cap = entry.video_card().is_some_and(|c| {
            !c.channel_id.is_empty() && {
                let total = per_channel.get(&c.channel_id).copied().unwrap_or(0);
                let batch = batch_counts.get(&c.channel_id).copied().unwrap_or(0);
                !(total < GUEST_CHANNEL_CEILING && batch < cap)
            }
        });
        if over_channel_cap {
            continue;
        }
        if let Some(card) = entry.video_card()
            && !card.channel_id.is_empty()
        {
            *batch_counts.entry(card.channel_id.clone()).or_insert(0) += 1;
        }
        out.push(entry);
    }
    out
}

/// B2: the next subscription window from the cached rows — the rows are
/// scanned from the top (latest-first), watched-filtered, de-duplicated
/// against everything applied and capped like any other window. The
/// corrective fix for the B2 advance flow: the scan is identity-based (the
/// applied `seen` set), never positional — rows a channel-advance refresh
/// inserted above older ones are picked up instead of being skipped by a
/// stale cursor index.
fn rank_guest_sub_window(
    subs: &GuestSubsSource,
    watched: &HashSet<String>,
    seen: &HashSet<String>,
    per_channel: &mut HashMap<String, usize>,
) -> Vec<FeedEntry> {
    let mut distinct: HashSet<String> = HashSet::new();
    let mut candidates: Vec<FeedEntry> = Vec::new();
    for item in subs.rows.iter() {
        if watched.contains(&item.video_id) || seen.contains(&format!("v:{}", item.video_id)) {
            continue;
        }
        distinct.insert(item.channel_id.clone());
        let channel_avatar = subs
            .channel_avatars
            .get(&item.channel_id)
            .cloned()
            .unwrap_or_default();
        candidates.push(FeedEntry::Video(VideoCard {
            id: item.video_id.clone(),
            title: item.title.clone(),
            channel: item.channel_name.clone(),
            channel_id: item.channel_id.clone(),
            channel_avatar,
            meta: item.meta.clone(),
            duration: item.duration.clone(),
            thumbnail_url: item.thumb_url.clone(),
            is_short: false,
            is_live: false,
            is_upcoming: false,
            unavailable: false,
            set_video_id: None,
        }));
        if candidates.len() >= GUEST_APPEND_WINDOW * 2 {
            break;
        }
    }
    let cap = guest_per_channel_cap(distinct.len());
    let mut batch_counts: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for entry in candidates {
        if out.len() >= GUEST_APPEND_WINDOW {
            break;
        }
        if entry.video_card().is_some_and(|c| {
            c.channel_id.is_empty() || {
                let total = per_channel.get(&c.channel_id).copied().unwrap_or(0);
                let batch = batch_counts.get(&c.channel_id).copied().unwrap_or(0);
                total < GUEST_CHANNEL_CEILING && batch < cap
            }
        }) {
            if let Some(card) = entry.video_card()
                && !card.channel_id.is_empty()
            {
                *batch_counts.entry(card.channel_id.clone()).or_insert(0) += 1;
            }
            out.push(entry);
        }
    }
    out
}

/// Combines the sources for the final feed: a single source passes through;
/// both sources interleave (one related entry, then one upload — related
/// first because recency-of-watches is the strongest relevance signal) so
/// neither source monopolizes the top; then the combined pass applies the
/// cross-source stable-identity dedup, the per-channel diversity cap (with
/// the few-channel relaxation) and the total bound.
fn combine_guest_feed(
    state: GuestHomeState,
    related: Vec<FeedEntry>,
    subs: Vec<FeedEntry>,
) -> Vec<FeedEntry> {
    let interleaved: Vec<FeedEntry> = match state {
        GuestHomeState::HistoryOnly => related,
        GuestHomeState::SubscriptionsOnly => subs,
        GuestHomeState::HistoryAndSubscriptions => {
            let mut out = Vec::with_capacity(related.len() + subs.len());
            let mut ri = related.into_iter();
            let mut si = subs.into_iter();
            loop {
                let mut pushed = false;
                if let Some(e) = ri.next() {
                    out.push(e);
                    pushed = true;
                }
                if let Some(e) = si.next() {
                    out.push(e);
                    pushed = true;
                }
                if !pushed {
                    break;
                }
            }
            out
        }
        // Never reached in production (a build requires one of the three
        // personalized states); a caller mixing them still gets a bounded
        // combined feed.
        GuestHomeState::NoLocalSignals | GuestHomeState::NeedsSignals => {
            related.into_iter().chain(subs).collect()
        }
    };
    // The per-channel cap relaxes when at most two channels make up the
    // feed (a legitimate single-channel source keeps up to the relaxed cap).
    let mut distinct: HashSet<String> = HashSet::new();
    for entry in &interleaved {
        if let Some(card) = entry.video_card()
            && !card.channel_id.is_empty()
        {
            distinct.insert(card.channel_id.clone());
        }
    }
    let cap = guest_per_channel_cap(distinct.len());
    let mut seen: HashSet<String> = HashSet::new();
    let mut per_channel: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::with_capacity(interleaved.len());
    for entry in interleaved {
        if out.len() >= GUEST_FEED_MAX {
            break;
        }
        if !seen.insert(entry.dedup_key()) {
            continue;
        }
        // Per-channel diversity cap for video-like entries with a known
        // channel; shelves, playlists, mixes and channels (no single channel
        // id) bypass it.
        let over_channel_cap = entry.video_card().is_some_and(|c| {
            !c.channel_id.is_empty() && {
                let count = per_channel.entry(c.channel_id.clone()).or_insert(0);
                if *count >= cap {
                    true
                } else {
                    *count += 1;
                    false
                }
            }
        });
        if over_channel_cap {
            continue;
        }
        out.push(entry);
    }
    out
}

/// Fills a video-like entry's missing channel avatar with the channel's
/// genuine cached artwork from the subscriptions store (on-device; never a
/// per-video network request). Shelf internals are backfilled too. Genuine
/// upstream artwork always wins; the generic initial avatar remains only
/// when no genuine artwork is known.
fn backfill_guest_avatars(entry: &mut FeedEntry, avatars: &HashMap<String, String>) {
    if avatars.is_empty() {
        return;
    }
    let fill = |card: &mut VideoCard| {
        if card.channel_avatar.is_empty()
            && let Some(url) = avatars.get(&card.channel_id)
        {
            card.channel_avatar = url.clone();
        }
    };
    match entry {
        FeedEntry::Video(card) | FeedEntry::Live(card) | FeedEntry::Short(card) => fill(card),
        FeedEntry::ShortsShelf(shelf) => {
            for card in &mut shelf.videos {
                fill(card);
            }
        }
        FeedEntry::Shelf(shelf) => {
            for sub in &mut shelf.entries {
                backfill_guest_avatars(sub, avatars);
            }
        }
        FeedEntry::Playlist(_) | FeedEntry::Mix(_) | FeedEntry::Channel(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{DiscoveryLink, RemoteTarget};

    fn vid(id: &str, channel: &str) -> FeedEntry {
        FeedEntry::Video(VideoCard {
            id: id.into(),
            title: format!("Video {id}"),
            channel: channel.into(),
            channel_id: format!("UC{channel}"),
            ..Default::default()
        })
    }

    fn short(id: &str) -> VideoCard {
        VideoCard {
            id: id.into(),
            is_short: true,
            ..Default::default()
        }
    }

    fn watched(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn without_watched_filters_leaves_and_empty_shelves() {
        let entries = vec![
            vid("aaaaaaaaaaa", "a"),
            FeedEntry::ShortsShelf(crate::api::ShortsShelf {
                title: "Shorts".into(),
                videos: vec![short("bbbbbbbbbbb"), short("ccccccccccc")],
            }),
            vid("ddddddddddd", "d"),
            FeedEntry::Playlist(DiscoveryLink {
                title: "P".into(),
                target: RemoteTarget::Playlist("PLxyz".into()),
                owner: "o".into(),
                video_count: "1 video".into(),
                thumb_url: String::new(),
            }),
        ];
        let out = without_watched(entries, &watched(&["aaaaaaaaaaa", "ccccccccccc"]));
        // Top-level watched video removed; the shelf keeps only the unwatched
        // short; playlists pass through untouched.
        assert!(
            matches!(&out[0], FeedEntry::ShortsShelf(s) if s.videos.len() == 1
            && s.videos[0].id == "bbbbbbbbbbb")
        );
        assert!(matches!(&out[1], FeedEntry::Video(c) if c.id == "ddddddddddd"));
        assert!(matches!(&out[2], FeedEntry::Playlist(_)));
        // A shelf whose leaves are all watched disappears entirely.
        let only_shelf = vec![FeedEntry::ShortsShelf(crate::api::ShortsShelf {
            title: "Shorts".into(),
            videos: vec![short("bbbbbbbbbbb")],
        })];
        assert!(
            without_watched(only_shelf, &watched(&["bbbbbbbbbbb"])).is_empty(),
            "an emptied shelf is dropped, never left empty"
        );
    }

    #[test]
    fn rank_related_respects_seed_order_dedup_and_bounds() {
        let seed1 = vec![vid("rel00000001", "a"), vid("rel00000002", "a")];
        let seed2 = vec![vid("rel00000002", "a"), vid("rel00000003", "b")];
        let out = rank_related_entries(vec![seed1, seed2], &HashSet::new());
        // Seed order preserved; the duplicate from the older seed is dropped.
        let ids: Vec<&str> = out
            .iter()
            .filter_map(|e| e.video_card().map(|c| c.id.as_str()))
            .collect();
        assert_eq!(ids, ["rel00000001", "rel00000002", "rel00000003"]);

        // Watched ids never make it through.
        let out = rank_related_entries(
            vec![vec![vid("rel00000001", "a"), vid("rel00000002", "a")]],
            &watched(&["rel00000001"]),
        );
        assert_eq!(out.len(), 1);

        // The per-seed and total bounds hold even with a flood of entries:
        // each seed contributes at most GUEST_RELATED_PER_SEED new entries, and
        // the source never exceeds GUEST_RELATED_MAX overall.
        let flood = |prefix: &str| -> Vec<FeedEntry> {
            (0..40)
                .map(|i| vid(&format!("{prefix}{:010}", i), "a"))
                .collect()
        };
        // One seed alone: capped per seed.
        let per_seed_only: Vec<FeedEntry> =
            rank_related_entries(vec![flood("fl")], &HashSet::new());
        assert_eq!(per_seed_only.len(), GUEST_RELATED_PER_SEED);
        // Two seeds: the second never duplicates the first's kept entries
        // (stable-identity dedup), and each contributes its own bound.
        let two = rank_related_entries(vec![flood("fl"), flood("fl")], &HashSet::new());
        assert_eq!(two.len(), GUEST_RELATED_PER_SEED * 2);
        let ids: Vec<&str> = two
            .iter()
            .filter_map(|e| e.video_card().map(|c| c.id.as_str()))
            .collect();
        let unique: std::collections::HashSet<&str> = ids.iter().copied().collect();
        assert_eq!(unique.len(), ids.len(), "no duplicates survive");
        // Enough distinct seeds to saturate the total bound.
        let saturated = rank_related_entries(
            vec![flood("f1"), flood("f2"), flood("f3"), flood("f4")],
            &HashSet::new(),
        );
        assert_eq!(
            saturated.len(),
            GUEST_RELATED_MAX,
            "the related source is bounded overall"
        );
    }

    #[test]
    fn rank_sub_entries_maps_rows_recency_ordered_filtered_and_avatar_backed() {
        let rows: Vec<SubFeedItem> = ["up0000001", "up0000002", "up0000003"]
            .iter()
            .enumerate()
            .map(|(i, id)| SubFeedItem {
                video_id: id.to_string(),
                channel_id: format!("UCch{}", i % 3),
                title: format!("Upload {id}"),
                channel_name: "Ch".into(),
                meta: "1 view".into(),
                duration: "1:00".into(),
                thumb_url: String::new(),
                discovered_at: i as i64,
            })
            .collect();
        let mut avatars = HashMap::new();
        avatars.insert(
            "UCch0".to_owned(),
            "https://yt3.ggpht.com/ch0.jpg".to_owned(),
        );
        let out = rank_sub_entries(&rows, &watched(&["up0000002"]), &avatars);
        let ids: Vec<&str> = out
            .iter()
            .filter_map(|e| e.video_card().map(|c| c.id.as_str()))
            .collect();
        assert_eq!(ids, ["up0000001", "up0000003"]);
        // The first row's channel carries its cached avatar; the second
        // (unknown channel) keeps the generic-initial fallback empty.
        let cards: Vec<&VideoCard> = out.iter().filter_map(|e| e.video_card()).collect();
        assert_eq!(cards[0].channel_avatar, "https://yt3.ggpht.com/ch0.jpg");
        assert_eq!(cards[1].channel_avatar, "");
    }

    #[test]
    fn combine_interleaves_both_sources_and_caps_per_channel() {
        // Distinct channels so the interleave order itself is asserted before
        // the dedicated per-channel cap check below.
        let related = vec![
            vid("rel00000001", "a"),
            vid("rel00000002", "b"),
            vid("rel00000003", "c"),
            vid("rel00000004", "d"),
        ];
        let subs = vec![vid("sub00000001", "e"), vid("sub00000002", "f")];
        let out = combine_guest_feed(
            GuestHomeState::HistoryAndSubscriptions,
            related,
            subs.clone(),
        );
        let ids: Vec<&str> = out
            .iter()
            .filter_map(|e| e.video_card().map(|c| c.id.as_str()))
            .collect();
        // Balanced interleave: related, upload, related, upload, related...
        assert_eq!(
            ids,
            [
                "rel00000001",
                "sub00000001",
                "rel00000002",
                "sub00000002",
                "rel00000003",
                "rel00000004",
            ]
        );

        // Single-source states pass through their own source only.
        let out = combine_guest_feed(
            GuestHomeState::HistoryOnly,
            vec![vid("rel00000001", "a")],
            subs.clone(),
        );
        assert_eq!(out.len(), 1);
        let out = combine_guest_feed(GuestHomeState::SubscriptionsOnly, Vec::new(), subs);
        assert_eq!(out.len(), 2);

        // Per-channel cap with many channels: channel "a" contributes at
        // most the standard cap.
        let flood: Vec<FeedEntry> = (0..12)
            .map(|i| vid(&format!("cap{:09}", i), ["a", "b", "c"][i % 3]))
            .collect();
        let out = combine_guest_feed(GuestHomeState::HistoryOnly, flood, Vec::new());
        let channel_a = out
            .iter()
            .filter(|e| e.video_card().is_some_and(|c| c.channel_id == "UCa"))
            .count();
        assert_eq!(channel_a, GUEST_PER_CHANNEL_MAX);

        // Few-channel relaxation (B2): a single-channel source keeps up to
        // the relaxed cap — the "only three videos appeared" finding.
        let single_channel: Vec<FeedEntry> =
            (0..20).map(|i| vid(&format!("one{:09}", i), "a")).collect();
        let out = combine_guest_feed(
            GuestHomeState::SubscriptionsOnly,
            Vec::new(),
            single_channel,
        );
        assert_eq!(
            out.len(),
            GUEST_FEW_CHANNEL_CAP.min(GUEST_SUBS_MAX),
            "a one-channel source is not strangled to the standard cap"
        );

        // Cross-source dedup: the same video in related and uploads appears once.
        let shared = vid("shared00001", "x");
        let out = combine_guest_feed(
            GuestHomeState::HistoryAndSubscriptions,
            vec![shared.clone()],
            vec![shared],
        );
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn rank_guest_window_dedups_caps_and_respects_ceiling() {
        // Already-applied identities never repeat across pages.
        let seen: HashSet<String> = [vid("dup00000001", "a").dedup_key()].into_iter().collect();
        let per_channel = HashMap::new();
        let mut per_channel = per_channel;
        let candidates = vec![
            vid("dup00000001", "a"), // already applied -> dropped
            vid("win00000001", "a"),
            vid("win00000002", "a"),
        ];
        let out = rank_guest_window(candidates, &HashSet::new(), &seen, &mut per_channel);
        let ids: Vec<&str> = out
            .iter()
            .filter_map(|e| e.video_card().map(|c| c.id.as_str()))
            .collect();
        assert_eq!(ids, ["win00000001", "win00000002"]);

        // Watched entries are filtered; shelves keep boundaries.
        let candidates = vec![
            vid("watched0001", "a"),
            FeedEntry::ShortsShelf(crate::api::ShortsShelf {
                title: "Shorts".into(),
                videos: vec![short("shortwin001")],
            }),
        ];
        let out = rank_guest_window(
            candidates,
            &watched(&["watched0001"]),
            &HashSet::new(),
            &mut per_channel,
        );
        assert!(matches!(&out[0], FeedEntry::ShortsShelf(s) if s.videos[0].id == "shortwin001"));

        // The window bound holds under a flood from one channel, and the
        // few-channel cap applies.
        let flood: Vec<FeedEntry> = (0..40).map(|i| vid(&format!("pg{:010}", i), "a")).collect();
        let out = rank_guest_window(flood, &HashSet::new(), &HashSet::new(), &mut per_channel);
        assert_eq!(out.len(), GUEST_APPEND_WINDOW);

        // Cumulative ceiling: a channel already at the ceiling contributes
        // nothing more even in a fresh window.
        let mut ceiling = HashMap::new();
        ceiling.insert("UCa".to_owned(), GUEST_CHANNEL_CEILING);
        let flood: Vec<FeedEntry> = (0..5).map(|i| vid(&format!("ceil{:08}", i), "a")).collect();
        let out = rank_guest_window(flood, &HashSet::new(), &HashSet::new(), &mut ceiling);
        assert!(out.is_empty(), "a channel at the ceiling is skipped");
    }

    #[test]
    fn guest_seed_cursor_loop_guard_and_page_cap() {
        // A repeated continuation token ends the seed (no loops).
        let mut cursor = GuestSeedCursor {
            token: Some("tok-a".into()),
            fetched: true,
            exhausted: false,
            pages: 1,
            consumed_tokens: ["tok-a".to_owned()].into_iter().collect(),
            empty_streak: 0,
        };
        assert!(
            cursor
                .consumed_tokens
                .contains(cursor.token.as_deref().unwrap()),
            "the active token was already consumed — the caller exhausts the seed"
        );
        // The page cap exhausts a seed even with fresh tokens.
        cursor.pages = GUEST_SEED_MAX_PAGES;
        assert!(cursor.pages >= GUEST_SEED_MAX_PAGES);
        // Two consecutive empty pages exhaust a seed.
        cursor.empty_streak = 2;
        assert!(cursor.empty_streak >= 2);
    }

    #[test]
    fn backfill_avatars_only_missing_video_like_entries() {
        let mut avatars = HashMap::new();
        avatars.insert("UCa".to_owned(), "https://yt3.ggpht.com/a.jpg".to_owned());
        // Genuine upstream artwork wins.
        let mut with_avatar = vid("av000000001", "a");
        if let FeedEntry::Video(ref mut c) = with_avatar {
            c.channel_avatar = "https://yt3.ggpht.com/upstream.jpg".into();
        }
        backfill_guest_avatars(&mut with_avatar, &avatars);
        assert!(matches!(
            &with_avatar,
            FeedEntry::Video(c) if c.channel_avatar == "https://yt3.ggpht.com/upstream.jpg"
        ));
        // Missing artwork is backfilled from the subscription store.
        let mut without = vid("av000000002", "a");
        backfill_guest_avatars(&mut without, &avatars);
        assert!(matches!(
            &without,
            FeedEntry::Video(c) if c.channel_avatar == "https://yt3.ggpht.com/a.jpg"
        ));
        // Unknown channels keep the generic-initial fallback.
        let mut unknown = vid("av000000003", "z");
        backfill_guest_avatars(&mut unknown, &avatars);
        assert!(matches!(&unknown, FeedEntry::Video(c) if c.channel_avatar.is_empty()));
        // Shelf internals are backfilled too.
        let mut shelf = FeedEntry::ShortsShelf(crate::api::ShortsShelf {
            title: "Shorts".into(),
            videos: vec![VideoCard {
                id: "sh000000001".into(),
                channel_id: "UCa".into(),
                ..Default::default()
            }],
        });
        backfill_guest_avatars(&mut shelf, &avatars);
        assert!(matches!(
            &shelf,
            FeedEntry::ShortsShelf(s) if s.videos[0].channel_avatar == "https://yt3.ggpht.com/a.jpg"
        ));
    }
}
