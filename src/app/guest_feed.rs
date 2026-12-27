//! Signed-out Home Feed — Part B1: the initial personalized guest Home feed.
//!
//! Part A defined the local-signal foundation ([`GuestHomeState`], the storage
//! probes and the content-region contract). This module builds the actual
//! personalized Home content for signed-out users from the active profile's
//! local watch history and local subscriptions — reusing Part A's states and
//! the existing mixed-feed frontend contract (`discovery.page.entries` +
//! `feed_cards`), with no new UI:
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
//! - **State:** every fetch is generation-guarded and every answer is checked
//!   against the account epoch, profile epoch, guest generation and route, so
//!   stale answers following an account/profile switch are rejected. Private
//!   sessions never start or apply a guest build, and no personalized content
//!   ever reaches the shared public feed cache.
//! - **Failure honesty:** a storage or network failure never reads as an
//!   empty profile — the failed source settles with an error surface (or is
//!   covered by the other source's content), and `guest_home_empty()` stays
//!   false.
//!
//! B1 scope: the initial recommendation feed only — no persistent
//! recommendation caching, no advanced pagination (the guest feed carries no
//! continuation), no new UI. Part B2 owns the presentation layer.

use std::collections::HashSet;

use eframe::egui;

use crate::api::{FeedEntry, VideoCard};
use crate::backend::BrowseTab;
use crate::error::AppError;
use crate::storage::{GuestHistorySeeds, GuestSubFeed, StorageCmd, SubFeedItem};

use super::guest_home::{GuestHomeState, GuestSignal};
use super::state::{Route, YtApp};

/// Related entries kept per seed (upstream order is the relevance order).
pub(super) const GUEST_RELATED_PER_SEED: usize = 8;
/// Bound on the related source after mixing seeds.
const GUEST_RELATED_MAX: usize = 24;
/// Bound on the subscription-uploads source.
const GUEST_SUBS_MAX: usize = 18;
/// Per-channel diversity cap applied across the combined feed.
const GUEST_PER_CHANNEL_MAX: usize = 3;
/// Total bound of the combined guest feed (B1 keeps a small, bounded budget).
const GUEST_FEED_MAX: usize = 36;

/// The guest-feed controller state carried on `YtApp`.
#[derive(Default)]
pub(super) struct GuestFeedState {
    /// Generation of the current/last guest build. Bumped on every build
    /// start and every cancellation, so responses from an abandoned build are
    /// rejected by generation alone.
    pub(super) request_gen: u64,
    /// The in-flight build, if any. `None` once the feed settled.
    pub(super) fetch: Option<GuestFeedFetch>,
    /// The `GuestHomeState` the currently rendered Home content was built
    /// for. `None` while the Home content is not guest-built (the public feed,
    /// an offline cache, or nothing yet).
    pub(super) applied_state: Option<GuestHomeState>,
}

/// One in-flight guest-feed build.
pub(super) struct GuestFeedFetch {
    /// The local-signal state this build is for (the Part A states that own
    /// personalized content).
    pub(super) local_state: GuestHomeState,
    /// The bounded on-device watched-id filter set (arrives with the history
    /// seeds; empty when history is not a source — which is exactly when it
    /// cannot be non-empty, since an empty history watched nothing).
    pub(super) watched: HashSet<String>,
    /// Related source (present iff the history signal is `Present`).
    pub(super) related: Option<GuestRelatedFetch>,
    /// Subscription-uploads source (present iff the subscriptions signal is
    /// `Present`).
    pub(super) subs: Option<GuestSubsFetch>,
}

pub(super) struct GuestRelatedFetch {
    /// Bounded recent seeds awaiting their network request (`None` once the
    /// request fired, the seeds were empty, or the read failed).
    pub(super) pending_seeds: Option<Vec<String>>,
    /// The per-seed answer, aligned with the requested seed order (most
    /// recently watched seed first). `None` while the batch is in flight.
    pub(super) result: Option<Result<Vec<Vec<FeedEntry>>, AppError>>,
}

/// The subscription-uploads source lifecycle: read the cached rows, re-check a
/// bounded set of channels through the existing subscription-feed refresh,
/// then re-read so the feed reflects fresh uploads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GuestSubsPhase {
    /// Waiting for the initial cached-row read.
    ReadingCached,
    /// Cached rows known; waiting for the bounded channel refresh to finish.
    Refreshing,
    /// Refresh finished; waiting for the re-read.
    ReReading,
    /// Settled.
    Done,
}

pub(super) struct GuestSubsFetch {
    pub(super) phase: GuestSubsPhase,
    /// Latest known sub-feed rows (post-refresh after the re-read).
    pub(super) rows: Vec<SubFeedItem>,
    /// Channels the guest refresh re-checks (oldest-checked first).
    pub(super) refresh_channels: Vec<String>,
    /// Successful channel refreshes observed for this build (distinguishes an
    /// honest "no uploads" from an all-channels-failed refresh).
    pub(super) refresh_ok: usize,
    /// Storage failure on the initial read (never interpreted as emptiness).
    pub(super) failed: bool,
}

impl GuestSubsFetch {
    fn settled(&self) -> bool {
        self.phase == GuestSubsPhase::Done
    }
}

impl GuestFeedFetch {
    fn settled(&self) -> bool {
        self.related.as_ref().is_none_or(|r| r.result.is_some())
            && self.subs.as_ref().is_none_or(GuestSubsFetch::settled)
    }
}

impl YtApp {
    // ------------------------------------------------------------------
    // Lifecycle
    // ------------------------------------------------------------------

    /// Cancels any in-flight guest build (bumping the generation so its
    /// answers are rejected) while remembering what the rendered content was
    /// built for. Called on every route activation and on profile switches.
    pub(super) fn cancel_guest_feed_fetch(&mut self) {
        self.guest_feed.request_gen = self.guest_feed.request_gen.wrapping_add(1);
        self.guest_feed.fetch = None;
    }

    /// Cancels any in-flight build *and* forgets that the rendered content
    /// was guest-built, forcing the next evaluation to rebuild. Called when
    /// the Home content is cleared for a fresh build.
    pub(super) fn reset_guest_feed(&mut self) {
        self.cancel_guest_feed_fetch();
        self.guest_feed.applied_state = None;
    }

    /// Evaluates the Part A guest state and starts a personalized build when
    /// the local signals own the Home content and the current content is not
    /// already built for that state. Self-guarded: signed out, on Home, not
    /// private, storage ready — and never starts for `NoLocalSignals` (the
    /// explicit empty Home state owns that content; no unrelated generic
    /// recommendations are populated) or `NeedsSignals` (unknown is not
    /// empty; the public feed keeps rendering).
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
        let fetch = GuestFeedFetch {
            local_state: state,
            watched: HashSet::new(),
            related: (signals.history == GuestSignal::Present).then_some(GuestRelatedFetch {
                pending_seeds: None,
                result: None,
            }),
            subs: (signals.subscriptions == GuestSignal::Present).then_some(GuestSubsFetch {
                phase: GuestSubsPhase::ReadingCached,
                rows: Vec::new(),
                refresh_channels: Vec::new(),
                refresh_ok: 0,
                failed: false,
            }),
        };
        let related_active = fetch.related.is_some();
        let subs_active = fetch.subs.is_some();
        self.guest_feed.fetch = Some(fetch);
        if let Some(st) = &self.storage {
            if related_active {
                // Bounded recent seeds + the on-device watched filter set.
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
        }
    }

    // ------------------------------------------------------------------
    // Source answers (callers guard epoch / generation / route / privacy)
    // ------------------------------------------------------------------

    /// Feeds the storage answer for the guest history seeds: the bounded
    /// recent seed ids plus the on-device watched filter set. Empty seeds
    /// settle the source honestly (nothing was watched to relate from); a
    /// storage failure fails it. Fires the bounded related batch request as
    /// soon as seeds are pending.
    pub(super) fn on_guest_history_seeds(
        &mut self,
        result: Result<GuestHistorySeeds, AppError>,
        ctx: &egui::Context,
    ) {
        let has_pending: bool;
        {
            let Some(fetch) = self.guest_feed.fetch.as_mut() else {
                return;
            };
            let Some(related) = fetch.related.as_mut() else {
                return;
            };
            if related.result.is_some() || related.pending_seeds.is_some() {
                return; // already answered (a duplicate read reply)
            }
            match result {
                Ok(seeds) => {
                    fetch.watched = seeds.watched;
                    if seeds.seeds.is_empty() {
                        related.result = Some(Ok(Vec::new()));
                    } else {
                        related.pending_seeds = Some(seeds.seeds);
                    }
                }
                Err(_) => {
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

    /// Stores the related-source answer (a per-seed entry list, or the batch
    /// error).
    pub(super) fn on_guest_related(&mut self, result: Result<Vec<Vec<FeedEntry>>, AppError>) {
        if let Some(fetch) = self.guest_feed.fetch.as_mut()
            && let Some(related) = fetch.related.as_mut()
            && related.result.is_none()
        {
            related.result = Some(result);
        }
    }

    /// Feeds the storage answer for the guest sub-feed read (cached rows plus
    /// the bounded refresh channel list) and triggers the bounded channel
    /// refresh through the existing subscription-feed refresh path.
    pub(super) fn on_guest_sub_feed(&mut self, feed: GuestSubFeed, ctx: &egui::Context) {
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
                    if feed.refresh_channels.is_empty() {
                        subs.phase = GuestSubsPhase::Done;
                    } else {
                        subs.phase = GuestSubsPhase::Refreshing;
                        subs.refresh_channels = feed.refresh_channels.clone();
                        refresh_channels = Some(feed.refresh_channels);
                    }
                }
                GuestSubsPhase::ReReading => {
                    subs.rows = feed.items;
                    subs.phase = GuestSubsPhase::Done;
                }
                GuestSubsPhase::Refreshing | GuestSubsPhase::Done => {}
            }
        }
        if let Some(channels) = refresh_channels {
            self.start_guest_sub_refresh(channels, ctx);
        }
    }

    /// A storage failure answering the initial guest sub-feed read: never an
    /// empty profile — the source settles as failed so the settle rule can
    /// surface the error. A failed re-read keeps the cached rows.
    pub(super) fn on_guest_sub_feed_failed(&mut self) {
        if let Some(fetch) = self.guest_feed.fetch.as_mut()
            && let Some(subs) = fetch.subs.as_mut()
            && subs.phase == GuestSubsPhase::ReadingCached
        {
            subs.failed = true;
            subs.phase = GuestSubsPhase::Done;
        }
    }

    /// Counts one successful channel refresh for the active guest build
    /// (called from the existing `SubChannelRefreshed` handler).
    pub(super) fn note_guest_sub_refresh_channel(&mut self, ok: bool) {
        if let Some(fetch) = self.guest_feed.fetch.as_mut()
            && let Some(subs) = fetch.subs.as_mut()
            && subs.phase == GuestSubsPhase::Refreshing
            && ok
        {
            subs.refresh_ok += 1;
        }
    }

    /// The existing subscription-feed refresh finished: re-read the sub-feed
    /// rows for the active guest build so it reflects fresh uploads.
    pub(super) fn on_guest_sub_refresh_finished(&mut self) {
        let want_reread = self.guest_feed.fetch.as_ref().is_some_and(|f| {
            f.subs
                .as_ref()
                .is_some_and(|s| s.phase == GuestSubsPhase::Refreshing)
        });
        if !want_reread {
            return;
        }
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
    // Settle
    // ------------------------------------------------------------------

    /// Settles the guest build once every selected source has an answer:
    /// ranks, filters, mixes and applies the feed — or surfaces the failure
    /// when sources failed and no content exists (a failure is never the
    /// empty state).
    pub(super) fn settle_guest_feed_if_ready(&mut self) {
        if !self.guest_feed.fetch.as_ref().is_some_and(|f| f.settled()) {
            return;
        }
        let Some(fetch) = self.guest_feed.fetch.take() else {
            return;
        };
        let watched = fetch.watched;
        let mut failure: Option<AppError> = None;
        let mut related: Vec<FeedEntry> = Vec::new();
        if let Some(rel) = fetch.related {
            match rel.result {
                Some(Ok(per_seed)) => {
                    related = rank_related_entries(per_seed, &watched);
                }
                Some(Err(e)) => failure = Some(e),
                None => {}
            }
        }
        let mut subs: Vec<FeedEntry> = Vec::new();
        if let Some(sub) = fetch.subs {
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
                subs = rank_sub_entries(&sub.rows, &watched);
            }
        }
        let combined = combine_guest_feed(fetch.local_state, related, subs);
        if combined.is_empty()
            && let Some(e) = failure
        {
            // Honest failure surface: an error keeps `guest_home_empty()`
            // false (the local signals exist and this build did not
            // settle successfully with nothing to render).
            self.loading_list = false;
            self.discovery.loaded = true;
            self.record_error(e);
            return;
        }
        // An honest empty (e.g. every recommendation was already watched)
        // applies the empty guest feed; the still-present signals keep the
        // welcome state away.
        let built_state = fetch.local_state;
        self.apply_guest_feed(combined);
        self.guest_feed.applied_state = Some(built_state);
    }

    /// Applies the settled guest feed to the existing mixed-feed frontend
    /// surfaces: the typed ordered `discovery.page.entries` (authoritative)
    /// plus the `feed_cards` video projection for the legacy fallback. No
    /// continuation (B1 has no guest pagination) and no chips (the guest feed
    /// owns the Home content region; the topic strip renders nothing without
    /// chips).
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
fn rank_sub_entries(rows: &[SubFeedItem], watched: &HashSet<String>) -> Vec<FeedEntry> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for item in rows {
        if out.len() >= GUEST_SUBS_MAX {
            break;
        }
        if watched.contains(&item.video_id) || !seen.insert(item.video_id.clone()) {
            continue;
        }
        out.push(FeedEntry::Video(VideoCard {
            id: item.video_id.clone(),
            title: item.title.clone(),
            channel: item.channel_name.clone(),
            channel_id: item.channel_id.clone(),
            channel_avatar: String::new(),
            meta: item.meta.clone(),
            duration: item.duration.clone(),
            thumbnail_url: item.thumb_url.clone(),
            is_short: false,
            is_live: false,
            is_upcoming: false,
            unavailable: false,
        }));
    }
    out
}

/// Combines the sources for the final feed: a single source passes through;
/// both sources interleave (one related entry, then one upload — related
/// first because recency-of-watches is the strongest relevance signal) so
/// neither source monopolizes the top; then the combined pass applies the
/// cross-source stable-identity dedup, the per-channel diversity cap and the
/// total bound.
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
    let mut seen: HashSet<String> = HashSet::new();
    let mut per_channel: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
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
                if *count >= GUEST_PER_CHANNEL_MAX {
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
    fn rank_sub_entries_maps_rows_recency_ordered_and_filtered() {
        let rows: Vec<SubFeedItem> = ["up0000001", "up0000002", "up0000003"]
            .iter()
            .enumerate()
            .map(|(i, id)| SubFeedItem {
                video_id: id.to_string(),
                channel_id: format!("UCch{}", i % 2),
                title: format!("Upload {id}"),
                channel_name: "Ch".into(),
                meta: "1 view".into(),
                duration: "1:00".into(),
                thumb_url: String::new(),
                discovered_at: i as i64,
            })
            .collect();
        let out = rank_sub_entries(&rows, &watched(&["up0000002"]));
        let ids: Vec<&str> = out
            .iter()
            .filter_map(|e| e.video_card().map(|c| c.id.as_str()))
            .collect();
        assert_eq!(ids, ["up0000001", "up0000003"]);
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

        // Per-channel cap: channel "a" contributes at most the cap.
        let flood: Vec<FeedEntry> = (0..10).map(|i| vid(&format!("cap{:09}", i), "a")).collect();
        let out = combine_guest_feed(GuestHomeState::HistoryOnly, flood, Vec::new());
        let channel_a = out
            .iter()
            .filter(|e| e.video_card().is_some_and(|c| c.channel_id == "UCa"))
            .count();
        assert_eq!(channel_a, GUEST_PER_CHANNEL_MAX);

        // Cross-source dedup: the same video in related and uploads appears once.
        let shared = vid("shared00001", "x");
        let out = combine_guest_feed(
            GuestHomeState::HistoryAndSubscriptions,
            vec![shared.clone()],
            vec![shared],
        );
        assert_eq!(out.len(), 1);
    }
}
