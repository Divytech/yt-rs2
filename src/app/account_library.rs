//! Google account library — Playlists & Liked videos (application state).
//!
//! Backend + application-state support for the sidebar's disabled
//! `Playlists` and `Liked videos` entries (see
//! `docs/ACCOUNT_LIBRARY_BACKEND_HANDOFF.md`): two dedicated authenticated
//! destinations built from the verified upstream contracts in
//! `src/api/account_library.rs`, with:
//!
//! - **Dedicated routes** — `Route::AccountPlaylists` / `Route::AccountLikedVideos`
//!   (the sidebar entries stay disabled until the frontend phase; the routes
//!   are the frontend integration contract, activated through
//!   `UiAction::OpenAccountPlaylists` / `UiAction::OpenAccountLikedVideos`).
//! - **Complete pagination** through genuine upstream continuation tokens
//!   only: the playlists list appends playlist-family entries in upstream
//!   order (de-duplicated by target across pages — a playlist never appears
//!   twice in the list), and the Liked-videos list appends video cards in
//!   upstream order **without** video-id de-duplication so legitimate
//!   repeated entries are preserved exactly as the playlist-detail pages
//!   keep them.
//! - **Retryable failures**: a failed initial page or continuation latches
//!   `failed` (content so far is preserved) and Retry re-issues the same step
//!   (a failed fetch never consumes its token — only a settled page does).
//! - **Duplicate-response prevention**: one task slot per destination in the
//!   backend, an `in_flight` gate (an answer only applies while its request is
//!   in flight), a `consumed` token set (a settled token is never followed
//!   again in one session) and generation guards on every message.
//! - **Bounded memory**: [`ACCOUNT_LIBRARY_MAX_ITEMS`] ends pagination
//!   honestly (never a fabricated token).
//! - **Account isolation**: the sessions reset on every account change
//!   (sign-in/out/switch), profile switch and private-session entry/exit;
//!   identity keys (account epoch + profile epoch) additionally guard
//!   warm replays, and every asynchronous answer is rejected unless both
//!   the account epoch and the session generation still match. Private
//!   sessions never fetch account content at all.
//! - **Privacy**: nothing about the account library is ever persisted to
//!   disk, and the answers never touch the public/guest feed caches
//!   (the fetch paths in `src/backend.rs` are dedicated slots).
//! - **Separation**: these sessions are completely separate from the local
//!   `Playlists` / `Favorites` / `Watch Later` library sections — opening a
//!   playlist routes through the existing playlist-detail functionality
//!   (`Route::Remote(RemoteTarget::Playlist(id))`), never into local storage.

use std::collections::HashSet;

use eframe::egui;

use crate::api::{PlaylistEntry, VideoCard};

use super::state::YtApp;

/// Total bound of one account-library session (bounded memory). When the
/// bound is reached the session ends pagination honestly — a fresh
/// activation rebuilds the list from the current upstream state.
pub(super) const ACCOUNT_LIBRARY_MAX_ITEMS: usize = 512;

/// The account playlists session state carried on `YtApp`.
#[derive(Default)]
pub(super) struct AccountPlaylistsState {
    /// Generation of the current/last session. Bumped on every open/reset, so
    /// answers from an abandoned session are rejected by generation alone.
    pub(super) gen_id: u64,
    /// Ordered accumulated playlist entries, de-duplicated by target across
    /// pages (a playlist never legitimately appears twice in the list).
    pub(super) entries: Vec<PlaylistEntry>,
    /// Identities of every applied entry (cross-page duplicate-response
    /// prevention).
    pub(super) seen: HashSet<String>,
    /// The genuine upstream continuation token for the next page
    /// (`None` = exhausted or capped).
    pub(super) continuation: Option<String>,
    /// Continuation tokens already fetched by a settled page (loop
    /// prevention: a settled token is never fetched again in one session).
    pub(super) consumed: HashSet<String>,
    /// A page fetch is in flight (duplicate-response gate).
    pub(super) in_flight: bool,
    /// The session settled its first page.
    pub(super) loaded: bool,
    /// The last step failed — Retry re-arms it (content is preserved).
    pub(super) failed: bool,
    /// The pagination bound ended the session (honest terminal state).
    pub(super) capped: bool,
    /// Identity keys the content was built under — a mismatched key never
    /// serves a warm replay (account / profile isolation: another account's
    /// or profile's list is never reused).
    pub(super) account_epoch: u64,
    pub(super) profile_epoch: u64,
}

/// The account Liked-videos session state carried on `YtApp`.
#[derive(Default)]
pub(super) struct AccountLikedState {
    /// Generation of the current/last session (same contract as the
    /// playlists session).
    pub(super) gen_id: u64,
    /// Ordered accumulated liked videos in exact upstream order — **no
    /// video-id de-duplication**: legitimate repeated entries are preserved
    /// (duplicate-response prevention happens at the token/flight level, and
    /// the local `Favorites` section stays completely separate).
    pub(super) entries: Vec<VideoCard>,
    /// The genuine upstream continuation token for the next page
    /// (`None` = exhausted or capped).
    pub(super) continuation: Option<String>,
    /// Continuation tokens already fetched by a settled page (loop
    /// prevention; a failed fetch never consumes its token).
    pub(super) consumed: HashSet<String>,
    /// A page fetch is in flight (duplicate-response gate).
    pub(super) in_flight: bool,
    /// The session settled its first page.
    pub(super) loaded: bool,
    /// The last step failed — Retry re-arms it (content is preserved).
    pub(super) failed: bool,
    /// The pagination bound ended the session (honest terminal state).
    pub(super) capped: bool,
    /// Identity keys the content was built under (account / profile
    /// isolation).
    pub(super) account_epoch: u64,
    pub(super) profile_epoch: u64,
}

impl YtApp {
    /// True when the account library routes may fetch account content at all
    /// right now: a signed-in session and no private session. Private
    /// sessions never fetch account data (the same restriction that keeps
    /// the account avatar and history reporting off).
    fn account_library_available(&self) -> bool {
        self.backend.api.account().is_some() && !self.lib.private_mode
    }

    /// `Route::AccountPlaylists` activation. A still-valid settled session
    /// (Back / Forward replay, return from a playlist detail page) reuses the
    /// accumulated list without a refetch — including an honestly empty
    /// account and a failed continuation (the renderer's Retry re-arms that);
    /// a stale, unsettled session starts a fresh build.
    pub(super) fn open_account_playlists(&mut self, ctx: &egui::Context) {
        if self.account_playlists_identity_valid()
            && (self.account_playlists.loaded || self.account_playlists.in_flight)
        {
            return;
        }
        self.start_account_playlists(ctx);
    }

    /// `Route::AccountLikedVideos` activation (same replay contract as the
    /// playlists session).
    pub(super) fn open_account_liked(&mut self, ctx: &egui::Context) {
        if self.account_liked_identity_valid()
            && (self.account_liked.loaded || self.account_liked.in_flight)
        {
            return;
        }
        self.start_account_liked(ctx);
    }

    /// Starts a fresh account playlists build (initial activation, dead page
    /// retry, or an identity key change).
    pub(super) fn start_account_playlists(&mut self, ctx: &egui::Context) {
        self.backend.abort_account_playlists();
        self.account_playlists = AccountPlaylistsState {
            gen_id: self.account_playlists.gen_id.wrapping_add(1),
            profile_epoch: self.lib.profile_epoch,
            account_epoch: self.account_epoch,
            in_flight: true,
            ..Default::default()
        };
        if !self.account_library_available() {
            // Honest signed-out / private shape: no credentialed request is
            // ever made; the route renders its unavailable state and the
            // session latches failure so Retry re-arms it after sign-in.
            self.account_playlists.in_flight = false;
            self.account_playlists.failed = true;
            return;
        }
        // Headless test seam: the page answer is injected through
        // `BgMessage::AccountPlaylistsPage` instead of a real request (the
        // same seam the guest feed and the Shorts feed use).
        #[cfg(test)]
        if self.guest_stub_transports {
            return;
        }
        self.backend
            .fetch_account_playlists(self.account_playlists.gen_id, ctx);
    }

    /// Starts a fresh account Liked-videos build.
    pub(super) fn start_account_liked(&mut self, ctx: &egui::Context) {
        self.backend.abort_account_liked();
        self.account_liked = AccountLikedState {
            gen_id: self.account_liked.gen_id.wrapping_add(1),
            profile_epoch: self.lib.profile_epoch,
            account_epoch: self.account_epoch,
            in_flight: true,
            ..Default::default()
        };
        if !self.account_library_available() {
            self.account_liked.in_flight = false;
            self.account_liked.failed = true;
            return;
        }
        // Headless test seam: `BgMessage::AccountLikedPage` instead of a real
        // request.
        #[cfg(test)]
        if self.guest_stub_transports {
            return;
        }
        self.backend
            .fetch_account_liked(self.account_liked.gen_id, ctx);
    }

    /// True when the playlists session's identity keys still match the
    /// current app (account and profile).
    fn account_playlists_identity_valid(&self) -> bool {
        self.account_playlists.account_epoch == self.account_epoch
            && self.account_playlists.profile_epoch == self.lib.profile_epoch
    }

    /// True when the liked session's identity keys still match the current
    /// app (account and profile).
    fn account_liked_identity_valid(&self) -> bool {
        self.account_liked.account_epoch == self.account_epoch
            && self.account_liked.profile_epoch == self.lib.profile_epoch
    }

    /// Backend contract for the future playlists renderer: request the next
    /// page now (bottom proximity). No-op when a page is already in flight,
    /// the list is exhausted/capped, or the last step failed (Retry re-arms
    /// that). Unconsumed until the renderer lands — the same forward-contract
    /// pattern as the Shorts feed's `shorts_feed_load_more`.
    #[allow(dead_code)]
    pub(super) fn account_playlists_load_more(&mut self, ctx: &egui::Context) {
        self.account_playlists_fetch_page_if_possible(ctx);
    }

    /// Backend contract for the future Liked-videos renderer (same guards as
    /// the playlists pagination). Unconsumed until the renderer lands.
    #[allow(dead_code)]
    pub(super) fn account_liked_load_more(&mut self, ctx: &egui::Context) {
        self.account_liked_fetch_page_if_possible(ctx);
    }

    /// Requests the next genuine playlists page under the single-flight,
    /// exhausted, capped, consumed-token and failure-latch guards.
    #[allow(dead_code)]
    fn account_playlists_fetch_page_if_possible(&mut self, ctx: &egui::Context) {
        if !self.account_playlists.loaded
            || self.account_playlists.in_flight
            || self.account_playlists.failed
            || self.account_playlists.capped
            || self.account_playlists.entries.len() >= ACCOUNT_LIBRARY_MAX_ITEMS
        {
            return;
        }
        let Some(token) = self.account_playlists.continuation.clone() else {
            return;
        };
        if !self.account_playlists.consumed.insert(token.clone()) {
            // A token never repeats in one session — upstream loop: the
            // honest terminal state.
            self.account_playlists.continuation = None;
            return;
        }
        self.account_playlists.in_flight = true;
        // Headless test seam: `BgMessage::AccountPlaylistsMore` instead of a
        // real request.
        #[cfg(test)]
        if self.guest_stub_transports {
            return;
        }
        self.backend.fetch_account_playlists_continuation(
            self.account_playlists.gen_id,
            token,
            ctx,
        );
    }

    /// Requests the next genuine Liked-videos page (same guards).
    #[allow(dead_code)]
    fn account_liked_fetch_page_if_possible(&mut self, ctx: &egui::Context) {
        if !self.account_liked.loaded
            || self.account_liked.in_flight
            || self.account_liked.failed
            || self.account_liked.capped
            || self.account_liked.entries.len() >= ACCOUNT_LIBRARY_MAX_ITEMS
        {
            return;
        }
        let Some(token) = self.account_liked.continuation.clone() else {
            return;
        };
        if !self.account_liked.consumed.insert(token.clone()) {
            self.account_liked.continuation = None;
            return;
        }
        self.account_liked.in_flight = true;
        // Headless test seam: `BgMessage::AccountLikedMore` instead of a real
        // request.
        #[cfg(test)]
        if self.guest_stub_transports {
            return;
        }
        self.backend
            .fetch_account_liked_continuation(self.account_liked.gen_id, token, ctx);
    }

    /// Explicit retry of the failed playlists step (Retry affordance). A
    /// failed initial page restarts the build; a failed continuation
    /// re-issues the same genuine token (a failed fetch never consumes it).
    pub(super) fn retry_account_playlists(&mut self, ctx: &egui::Context) {
        if !self.account_playlists.failed {
            return;
        }
        if !self.account_playlists.loaded {
            self.start_account_playlists(ctx);
            return;
        }
        self.account_playlists.failed = false;
        let Some(token) = self.account_playlists.continuation.clone() else {
            return;
        };
        self.account_playlists.consumed.insert(token.clone());
        self.account_playlists.in_flight = true;
        // Headless test seam: `BgMessage::AccountPlaylistsMore` instead of a
        // real request.
        #[cfg(test)]
        if self.guest_stub_transports {
            return;
        }
        self.backend.fetch_account_playlists_continuation(
            self.account_playlists.gen_id,
            token,
            ctx,
        );
    }

    /// Explicit retry of the failed liked step (same contract).
    pub(super) fn retry_account_liked(&mut self, ctx: &egui::Context) {
        if !self.account_liked.failed {
            return;
        }
        if !self.account_liked.loaded {
            self.start_account_liked(ctx);
            return;
        }
        self.account_liked.failed = false;
        let Some(token) = self.account_liked.continuation.clone() else {
            return;
        };
        self.account_liked.consumed.insert(token.clone());
        self.account_liked.in_flight = true;
        // Headless test seam: `BgMessage::AccountLikedMore` instead of a real
        // request.
        #[cfg(test)]
        if self.guest_stub_transports {
            return;
        }
        self.backend
            .fetch_account_liked_continuation(self.account_liked.gen_id, token, ctx);
    }

    /// Applies a settled initial playlists page: the entries enter the list
    /// in upstream order and the genuine continuation arms pagination. A
    /// late duplicate delivery (nothing in flight) is dropped — duplicate
    /// responses never apply twice. Caller: `BgMessage::AccountPlaylistsPage`
    /// (epoch + generation guarded).
    pub(super) fn apply_account_playlists_page(&mut self, page: crate::api::AccountPlaylistsPage) {
        if !self.account_playlists.in_flight {
            return;
        }
        self.account_playlists.in_flight = false;
        self.account_playlists.failed = false;
        self.account_playlists.loaded = true;
        self.push_account_playlists(page.playlists);
        if self.account_playlists.entries.len() >= ACCOUNT_LIBRARY_MAX_ITEMS {
            // Bounded memory: the session ends pagination honestly (never a
            // silent overflow).
            self.account_playlists.continuation = None;
            self.account_playlists.capped = true;
        } else {
            // A token keeps its genuine value — upstream provided it; the
            // renderer decides whether to follow it (the same honest
            // contract as the Shorts feed).
            self.account_playlists.continuation = page.continuation;
        }
    }

    /// Applies one settled playlists continuation page (same guards).
    /// Caller: `BgMessage::AccountPlaylistsMore` (epoch + generation
    /// guarded).
    pub(super) fn apply_account_playlists_more(&mut self, page: crate::api::AccountPlaylistsPage) {
        if !self.account_playlists.in_flight {
            return;
        }
        self.account_playlists.in_flight = false;
        self.account_playlists.failed = false;
        self.push_account_playlists(page.playlists);
        if self.account_playlists.entries.len() >= ACCOUNT_LIBRARY_MAX_ITEMS {
            // Bounded memory: the session ends pagination honestly.
            self.account_playlists.continuation = None;
            self.account_playlists.capped = true;
        } else {
            self.account_playlists.continuation = page.continuation;
        }
    }

    /// Applies a settled initial Liked-videos page (same guards). Caller:
    /// `BgMessage::AccountLikedPage` (epoch + generation guarded).
    pub(super) fn apply_account_liked_page(&mut self, page: crate::api::AccountLikedPage) {
        if !self.account_liked.in_flight {
            return;
        }
        self.account_liked.in_flight = false;
        self.account_liked.failed = false;
        self.account_liked.loaded = true;
        self.push_account_liked(page.cards);
        if self.account_liked.entries.len() >= ACCOUNT_LIBRARY_MAX_ITEMS {
            self.account_liked.continuation = None;
            self.account_liked.capped = true;
        } else {
            self.account_liked.continuation = page.continuation;
        }
    }

    /// Applies one settled Liked-videos continuation page (same guards).
    /// Caller: `BgMessage::AccountLikedMore` (epoch + generation guarded).
    pub(super) fn apply_account_liked_more(&mut self, page: crate::api::AccountLikedPage) {
        if !self.account_liked.in_flight {
            return;
        }
        self.account_liked.in_flight = false;
        self.account_liked.failed = false;
        self.push_account_liked(page.cards);
        if self.account_liked.entries.len() >= ACCOUNT_LIBRARY_MAX_ITEMS {
            self.account_liked.continuation = None;
            self.account_liked.capped = true;
        } else {
            self.account_liked.continuation = page.continuation;
        }
    }

    /// Records a failed playlists page: the failure latches (Retry re-arms)
    /// while every applied entry is preserved and the failed step's token
    /// stays re-issuable.
    pub(super) fn record_account_playlists_failure(&mut self) {
        self.account_playlists.in_flight = false;
        self.account_playlists.failed = true;
        if let Some(token) = self.account_playlists.continuation.clone() {
            self.account_playlists.consumed.remove(&token);
        }
    }

    /// Records a failed liked page (same contract).
    pub(super) fn record_account_liked_failure(&mut self) {
        self.account_liked.in_flight = false;
        self.account_liked.failed = true;
        if let Some(token) = self.account_liked.continuation.clone() {
            self.account_liked.consumed.remove(&token);
        }
    }

    /// Appends playlist entries the session has not seen yet, in upstream
    /// order. A page crossing the session bound applies only up to it
    /// (bounded memory — never a silent overflow).
    fn push_account_playlists(&mut self, playlists: Vec<PlaylistEntry>) {
        let room = ACCOUNT_LIBRARY_MAX_ITEMS.saturating_sub(self.account_playlists.entries.len());
        self.account_playlists.entries.extend(
            playlists
                .into_iter()
                .filter(|entry| {
                    let key = match &entry.link.target {
                        crate::api::RemoteTarget::Playlist(id) => format!("p:{id}"),
                        crate::api::RemoteTarget::Channel(_) => String::new(),
                    };
                    !key.is_empty() && self.account_playlists.seen.insert(key)
                })
                .take(room),
        );
    }

    /// Appends liked video cards in exact upstream order — **no video-id
    /// de-duplication** (legitimate repeated entries are preserved), only
    /// the session bound applies.
    fn push_account_liked(&mut self, cards: Vec<VideoCard>) {
        let room = ACCOUNT_LIBRARY_MAX_ITEMS.saturating_sub(self.account_liked.entries.len());
        self.account_liked
            .entries
            .extend(cards.into_iter().take(room));
    }

    /// Full reset of the playlists session (account switch, profile change,
    /// private-session entry or exit, refresh): drops the content, aborts
    /// the in-flight fetch and bumps the generation so late answers are
    /// rejected. Nothing about the account library is ever persisted, so a
    /// reset is complete on its own.
    pub(super) fn reset_account_playlists(&mut self) {
        self.backend.abort_account_playlists();
        self.account_playlists.gen_id = self.account_playlists.gen_id.wrapping_add(1);
        self.account_playlists = AccountPlaylistsState::default();
    }

    /// Full reset of the liked session (same contract).
    pub(super) fn reset_account_liked(&mut self) {
        self.backend.abort_account_liked();
        self.account_liked.gen_id = self.account_liked.gen_id.wrapping_add(1);
        self.account_liked = AccountLikedState::default();
    }

    /// True when the account-playlists route should render its loading
    /// surface (backend contract for the future renderer).
    pub(super) fn account_playlists_loading(&self) -> bool {
        self.account_playlists.in_flight && !self.account_playlists.loaded
    }

    /// True when the playlists session has settled content.
    pub(super) fn account_playlists_has_content(&self) -> bool {
        self.account_playlists.loaded && !self.account_playlists.entries.is_empty()
    }

    /// True when the Liked-videos route should render its loading surface
    /// (backend contract for the future renderer).
    pub(super) fn account_liked_loading(&self) -> bool {
        self.account_liked.in_flight && !self.account_liked.loaded
    }

    /// True when the liked session has settled content.
    pub(super) fn account_liked_has_content(&self) -> bool {
        self.account_liked.loaded && !self.account_liked.entries.is_empty()
    }
}
