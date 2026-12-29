//! Dedicated Shorts discovery feed — application state.
//!
//! Backend + application-state support for the sidebar's disabled Shorts
//! entry (see `docs/SHORTS_FEED_BACKEND_HANDOFF.md`): a continuous, ordered,
//! deduplicated Shorts recommendation feed built from upstream's verified
//! reel-sequence mechanism (`src/api/shorts_feed.rs`), with:
//!
//! - **Initial discovery without a selected video** — the seedless guide ->
//!   `reel/reel_item_watch` contract (`open_shorts_feed` / `start_shorts_feed`).
//! - **Pagination** through genuine upstream sequence tokens only, appended
//!   in upstream order and deduplicated by video id across pages (re-posting
//!   the same token re-rolls recommendations — verified live — so dedup is
//!   mandatory).
//! - **Automatic retrieval near the end**: while the immersive player
//!   consumes a feed-sourced context (`ShortsSession::feed_sourced`), each
//!   accepted step checks [`YtApp::maybe_extend_shorts_feed`] against
//!   [`SHORTS_FEED_PREFETCH_AHEAD`]; the future feed renderer calls
//!   [`YtApp::shorts_feed_load_more`] at its own bottom proximity.
//! - **Retryable failures**: a failed seed or page latches `failed` (content
//!   so far is preserved) and `retry_shorts_feed` re-issues the same step
//!   through the same genuine token (a failed fetch never consumes its
//!   token — only a settled page or loop detection does).
//! - **Honest empty/exhausted/capped states**: no continuation upstream =
//!   exhausted; [`SHORTS_FEED_MAX_ITEMS`] bounds memory and ends pagination
//!   honestly (never a fabricated token).
//! - **Cancellation + stale-response rejection**: one task slot in the
//!   backend; every reset aborts it and bumps the session generation so late
//!   answers are dropped (`reset_shorts_feed`). Profile switches, account
//!   switches, private-session entry/exit and region changes all reset the
//!   session; identity keys additionally guard Back/Forward replays.
//! - **Privacy**: private sessions build over the isolated anonymous request
//!   path (`post_web_anonymous` — no signed-in credentials, no cached
//!   visitor data) and nothing about the feed is ever persisted to disk.

use std::collections::HashSet;

use eframe::egui;

use crate::api::VideoCard;

use super::state::YtApp;

/// Total bound of one continuous shorts-feed session (bounded memory). When
/// the bound is reached the session ends pagination honestly — a fresh
/// activation rebuilds the feed from the current upstream recommendations.
pub(super) const SHORTS_FEED_MAX_ITEMS: usize = 512;
/// Remaining-items threshold that triggers the automatic retrieval of the
/// next sequence page near the end of the available list.
pub(super) const SHORTS_FEED_PREFETCH_AHEAD: usize = 3;

/// The dedicated Shorts feed session state carried on `YtApp`.
#[derive(Default)]
pub(super) struct ShortsFeedState {
    /// Generation of the current/last session. Bumped on every open/reset, so
    /// answers from an abandoned session are rejected by generation alone.
    pub(super) gen_id: u64,
    /// Ordered accumulated Shorts, deduplicated by video id across pages.
    pub(super) entries: Vec<VideoCard>,
    /// Identities of every applied entry (cross-page dedup).
    pub(super) seen: HashSet<String>,
    /// The genuine upstream sequence token for the next page
    /// (`None` = exhausted or capped).
    pub(super) continuation: Option<String>,
    /// Continuation tokens already fetched by a settled page (loop
    /// prevention: a settled token is never fetched again in one session).
    pub(super) consumed: HashSet<String>,
    /// A seed or page fetch is in flight.
    pub(super) in_flight: bool,
    /// The session settled its first page (seed applied).
    pub(super) loaded: bool,
    /// The last step failed — Retry re-arms it (content is preserved).
    pub(super) failed: bool,
    /// The pagination bound ended the session (honest terminal state).
    pub(super) capped: bool,
    /// Identity keys the content was built under — a mismatched key never
    /// serves a Back/Forward replay (profile / account / region / privacy
    /// isolation: another profile's personalized feed is never reused).
    pub(super) profile_epoch: u64,
    pub(super) account_epoch: u64,
    pub(super) region: String,
    /// Built through the isolated anonymous request path (private session).
    pub(super) anonymous: bool,
}

impl ShortsFeedState {
    /// True when no further page is fetchable (exhausted or capped) — the
    /// honest terminal state. (Renderer contract — the placeholder page
    /// reads the field directly to keep its closure borrows disjoint.)
    #[allow(dead_code)]
    pub(super) fn exhausted(&self) -> bool {
        self.continuation.is_none()
    }
}

impl YtApp {
    /// `Route::ShortsFeed` activation. A still-valid settled session (Back /
    /// Forward replay, return from Watch) opens the first Short directly in
    /// the immersive player without a refetch; a stale or empty session starts
    /// a fresh seedless build. The session survives route changes by design —
    /// its in-flight page completes into it.
    pub(super) fn open_shorts_feed(&mut self, ctx: &egui::Context) {
        if self.shorts_feed.loaded
            && !self.shorts_feed.entries.is_empty()
            && self.shorts_feed_identity_valid()
        {
            // Replay: reuse the accumulated feed directly in the player.
            self.enter_shorts_feed_player(ctx);
            return;
        }
        self.start_shorts_feed(ctx);
    }

    /// Replaces the transient `Route::ShortsFeed` history slot with the first
    /// feed Short so Back returns straight to the caller route without looping,
    /// starts playback with the full feed context, and immediately prefetches
    /// the next sequence page when near the end of the loaded list.
    pub(super) fn enter_shorts_feed_player(&mut self, ctx: &egui::Context) {
        let Some(first_id) = self.shorts_feed.entries.first().map(|c| c.id.clone()) else {
            return;
        };
        self.shorts
            .load_context(self.shorts_feed.entries.clone(), &first_id);
        self.shorts.feed_sourced = true;
        self.morph_seed = None;
        self.exit_morph = None;
        let route = super::state::Route::Shorts(first_id);
        if let Some(slot) = self.history.get_mut(self.hist_idx) {
            *slot = route.clone();
        } else {
            self.history.push(route.clone());
            self.hist_idx = self.history.len() - 1;
        }
        self.activate_route(route, ctx);
        self.maybe_extend_shorts_feed(ctx);
    }

    /// Starts a fresh seedless Shorts feed build (initial activation, dead
    /// seed retry, or an identity key change).
    pub(super) fn start_shorts_feed(&mut self, ctx: &egui::Context) {
        self.backend.abort_shorts_feed();
        self.shorts_feed = ShortsFeedState {
            gen_id: self.shorts_feed.gen_id.wrapping_add(1),
            profile_epoch: self.lib.profile_epoch,
            account_epoch: self.account_epoch,
            region: self.backend.api.content_region(),
            // Browsing identities: private sessions and browsing a local
            // profile while an account is connected build over the fully
            // isolated anonymous request path; the account identity uses
            // its client context, and a plain guest (no connected account)
            // keeps the documented signed-out client context.
            anonymous: self.lib.private_mode
                || (self.account_connected() && !self.browsing_as_account()),
            in_flight: true,
            ..Default::default()
        };
        // Headless test seam: the seed answer is injected through
        // `BgMessage::ShortsFeedSeed` instead of a real request (the same
        // seam the guest feed uses).
        #[cfg(test)]
        if self.guest_stub_transports {
            return;
        }
        self.backend
            .fetch_shorts_feed(self.shorts_feed.gen_id, self.shorts_feed.anonymous, ctx);
    }

    /// True when the session's identity keys still match the current app
    /// (profile, account, content region and privacy shape).
    fn shorts_feed_identity_valid(&self) -> bool {
        self.shorts_feed.profile_epoch == self.lib.profile_epoch
            && self.shorts_feed.account_epoch == self.account_epoch
            && self.shorts_feed.region == self.backend.api.content_region()
            && self.shorts_feed.anonymous
                == (self.lib.private_mode
                    || (self.account_connected() && !self.browsing_as_account()))
    }

    /// Backend contract for the future feed renderer: request the next page
    /// now (bottom proximity). No-op when a page is already in flight, the
    /// feed is exhausted/capped, or the last step failed (Retry re-arms that).
    /// Unconsumed until the feed renderer lands — the same forward-contract
    /// pattern as the sidebar's `OpenShortsFeed` action.
    #[allow(dead_code)]
    pub(super) fn shorts_feed_load_more(&mut self, ctx: &egui::Context) {
        self.shorts_feed_fetch_page_if_possible(ctx);
    }

    /// Automatic retrieval of additional recommendations when the immersive
    /// player approaches the end of a feed-sourced context. Self-guarded: it
    /// never issues a second concurrent request and never extends a page
    /// context (Home/Search/Channel Shorts keep their exact finite behavior).
    pub(super) fn maybe_extend_shorts_feed(&mut self, ctx: &egui::Context) {
        if !self.shorts.feed_sourced || self.shorts.remaining() > SHORTS_FEED_PREFETCH_AHEAD {
            return;
        }
        self.shorts_feed_fetch_page_if_possible(ctx);
    }

    /// Requests the next genuine sequence page under the single-flight,
    /// exhausted, capped, consumed-token and failure-latch guards.
    fn shorts_feed_fetch_page_if_possible(&mut self, ctx: &egui::Context) {
        if !self.shorts_feed.loaded
            || self.shorts_feed.in_flight
            || self.shorts_feed.failed
            || self.shorts_feed.capped
            || self.shorts_feed.entries.len() >= SHORTS_FEED_MAX_ITEMS
        {
            return;
        }
        let Some(token) = self.shorts_feed.continuation.clone() else {
            return;
        };
        if !self.shorts_feed.consumed.insert(token.clone()) {
            // A token never repeats in one session — upstream loop or a
            // re-roll: the honest terminal state.
            self.shorts_feed.continuation = None;
            return;
        }
        self.shorts_feed.in_flight = true;
        // Headless test seam: the page answer is injected through
        // `BgMessage::ShortsFeedPage` instead of a real request.
        #[cfg(test)]
        if self.guest_stub_transports {
            return;
        }
        self.backend.fetch_shorts_feed_continuation(
            self.shorts_feed.gen_id,
            token,
            self.shorts_feed.anonymous,
            ctx,
        );
    }

    /// Explicit retry of the failed shorts-feed step (Retry affordance).
    /// A failed seed restarts the build; a failed page re-issues the same
    /// genuine token (a failed fetch never consumes it).
    pub(super) fn retry_shorts_feed(&mut self, ctx: &egui::Context) {
        if !self.shorts_feed.failed {
            return;
        }
        self.shorts_feed.failed = false;
        if !self.shorts_feed.loaded {
            self.start_shorts_feed(ctx);
            return;
        }
        let Some(token) = self.shorts_feed.continuation.clone() else {
            return;
        };
        self.shorts_feed.consumed.insert(token.clone());
        self.shorts_feed.in_flight = true;
        // Headless test seam: the retried page answer is injected through
        // `BgMessage::ShortsFeedPage` instead of a real request.
        #[cfg(test)]
        if self.guest_stub_transports {
            return;
        }
        self.backend.fetch_shorts_feed_continuation(
            self.shorts_feed.gen_id,
            token,
            self.shorts_feed.anonymous,
            ctx,
        );
    }

    /// Applies a settled seed: the first Short enters the feed and the
    /// genuine sequence continuation arms pagination. Caller:
    /// `BgMessage::ShortsFeedSeed` (generation-guarded).
    pub(super) fn apply_shorts_feed_seed(&mut self, seed: crate::api::ShortsFeedSeed) {
        self.shorts_feed.in_flight = false;
        self.shorts_feed.failed = false;
        self.shorts_feed.loaded = true;
        self.push_shorts_feed_cards(vec![seed.first]);
        self.shorts_feed.continuation = seed.continuation;
    }

    /// Applies one settled sequence page: new cards append in upstream order
    /// (deduplicated by video id across pages), the next genuine token arms
    /// the following page, and a live feed-sourced player session receives
    /// the same extension. Caller: `BgMessage::ShortsFeedPage`
    /// (generation-guarded).
    pub(super) fn apply_shorts_feed_page(&mut self, page: crate::api::ShortsFeedPage) {
        self.shorts_feed.in_flight = false;
        self.shorts_feed.failed = false;
        self.push_shorts_feed_cards(page.cards);
        if self.shorts_feed.entries.len() >= SHORTS_FEED_MAX_ITEMS {
            // Bounded memory: the session ends pagination honestly.
            self.shorts_feed.continuation = None;
            self.shorts_feed.capped = true;
        } else {
            self.shorts_feed.continuation = page.continuation;
        }
    }

    /// Records a failed seed/page: the failure latches (Retry re-arms) while
    /// every applied entry is preserved and the failed step's token stays
    /// re-issuable.
    pub(super) fn record_shorts_feed_failure(&mut self) {
        self.shorts_feed.in_flight = false;
        self.shorts_feed.failed = true;
        if let Some(token) = self.shorts_feed.continuation.clone() {
            self.shorts_feed.consumed.remove(&token);
        }
    }

    /// Appends cards the session has not seen yet, in upstream order, and
    /// propagates the extension to a live feed-sourced player context. A
    /// page crossing the session bound applies only up to it (bounded
    /// memory — never a silent overflow).
    fn push_shorts_feed_cards(&mut self, cards: Vec<VideoCard>) -> usize {
        let room = SHORTS_FEED_MAX_ITEMS.saturating_sub(self.shorts_feed.entries.len());
        let fresh: Vec<VideoCard> = cards
            .into_iter()
            .filter(|card| self.shorts_feed.seen.insert(card.id.clone()))
            .take(room)
            .collect();
        self.shorts_feed.entries.extend(fresh.iter().cloned());
        if self.shorts.feed_sourced {
            // The immersive player's context came from this feed: extend the
            // same ordered list so stepping continues seamlessly (the cursor
            // index is untouched — appends never shift it).
            self.shorts.extend_context_from_feed(&fresh);
        }
        fresh.len()
    }

    /// Full reset (profile switch, account change, private-session entry or
    /// exit, refresh): drops the content, aborts the in-flight fetch and
    /// bumps the generation so late answers are rejected. Nothing about the
    /// shorts feed is ever persisted, so a reset is complete on its own.
    pub(super) fn reset_shorts_feed(&mut self) {
        self.backend.abort_shorts_feed();
        self.shorts_feed.gen_id = self.shorts_feed.gen_id.wrapping_add(1);
        self.shorts_feed = ShortsFeedState::default();
    }

    /// Stops and clears an active or docked feed-sourced Shorts player when
    /// switching browsing identities or toggling private mode so a Short from
    /// the previous identity never keeps playing or carries into a miniplayer.
    /// If currently viewing `Route::Shorts(_)`, replaces the route slot with
    /// `Route::ShortsFeed` so the caller rebuilds a fresh feed for the new
    /// identity. Unrelated non-Short Watch playback is untouched.
    pub(super) fn reset_active_shorts_player(&mut self) {
        let on_shorts_route = matches!(self.current_route(), super::state::Route::Shorts(_));
        if !on_shorts_route && !self.shorts.feed_sourced {
            return;
        }
        if let Some(mpv) = &mut self.mpv {
            mpv.stop();
        }
        self.playback.mark_stop();
        self.status.phase = self.playback.phase;
        self.status.time_pos = 0.0;
        self.status.duration = 0.0;
        self.status.buffered_ranges.clear();
        self.desktop.pip_open = false;
        self.watch_gen = self.watch_gen.wrapping_add(1);
        self.loading_watch = false;
        self.watch = None;
        self.cached_variants.clear();
        self.cached_audio_tracks.clear();
        self.pending_autoplay = None;
        self.shorts = crate::ui::ShortsSession::default();
        if on_shorts_route {
            let feed = super::state::Route::ShortsFeed;
            if let Some(slot) = self.history.get_mut(self.hist_idx) {
                *slot = feed;
            } else {
                self.history.push(feed);
                self.hist_idx = self.history.len() - 1;
            }
        }
    }

    /// True when the shorts-feed route should render its loading surface
    /// (backend contract for the future feed renderer).
    #[allow(dead_code)]
    pub(super) fn shorts_feed_loading(&self) -> bool {
        self.shorts_feed.in_flight && !self.shorts_feed.loaded
    }

    /// True when the shorts-feed route has settled content (backend contract
    /// for the future feed renderer).
    pub(super) fn shorts_feed_has_content(&self) -> bool {
        self.shorts_feed.loaded && !self.shorts_feed.entries.is_empty()
    }
}
