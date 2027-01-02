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

use super::state::{Route, YtApp};

/// Total bound of one account-library session (bounded memory). When the
/// bound is reached the session ends pagination honestly — a fresh
/// activation rebuilds the list from the current upstream state.
pub(super) const ACCOUNT_LIBRARY_MAX_ITEMS: usize = 512;

/// One eligible destination of the add-to-account-playlist picker: a
/// playlist the signed-in account owns, parsed from the verified
/// account-playlists list (`FEplaylist_aggregation` — the same source
/// youtube.com's own picker and the maintained YouTube.js /
/// PlaylistPlus implementations use). Upstream stays the authority on edit
/// permission: a saved playlist that is not the account's own parses into the
/// list too (the list response carries no ownership flag), and a rejected
/// add surfaces its genuine upstream error verbatim.
///
/// Forward contract: consumed by the frontend picker phase; the backend
/// tests exercise it directly.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EligibleAccountPlaylist {
    pub(super) playlist_id: String,
    pub(super) title: String,
}

/// The special upstream playlist families that are never destinations of the
/// account-playlist picker: `WL` (Watch Later) and `LL` (Liked videos) are
/// system playlists with their own dedicated upstream flows (the existing
/// Watch Later save and like/dislike actions), and every `RD…` id is an
/// auto-generated radio mix, not an editable playlist.
#[allow(dead_code)]
fn is_special_playlist_id(id: &str) -> bool {
    matches!(id, "WL" | "LL") || id.starts_with("RD")
}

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
    /// A confirmed account-playlist mutation made the list stale — the next
    /// `Route::AccountPlaylists` activation rebuilds it instead of replaying
    /// the accumulated (now outdated) list.
    pub(super) dirty: bool,
    /// Identity keys the content was built under — a mismatched key never
    /// serves a warm replay (account / profile isolation: another account's
    /// or profile's list is never reused).
    pub(super) account_epoch: u64,
    pub(super) profile_epoch: u64,
}

/// The account playlists list refresh mode: a plain single read, or one
/// of the bounded post-mutation convergence reads (each re-reads the list
/// until genuine parsed upstream metadata reflects the confirmed mutation,
/// max 5 attempts / 250 ms linear backoff / immediate error stop — the
/// documented honest contract of the post-create refresh).
#[derive(Clone, Debug)]
enum AccountPlaylistsRefresh {
    Plain,
    /// The created playlist ID appears upstream (post-create).
    AfterCreate {
        playlist_id: String,
    },
    /// The deleted playlist ID is gone upstream (post-delete).
    AfterDelete {
        playlist_id: String,
    },
    /// The renamed playlist's title reflects the confirmed new name.
    AfterRename {
        playlist_id: String,
        title: String,
    },
    /// The mutated playlist's advertised item count reflects the confirmed
    /// add (+1) / remove (-1) of one entry occurrence.
    UntilCount {
        playlist_id: String,
        count: usize,
    },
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
    /// A confirmed account unlike made the list stale — the next
    /// `Route::AccountLikedVideos` activation rebuilds it instead of
    /// replaying the accumulated (now outdated) list.
    pub(super) dirty: bool,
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
        // Browsing identities: the account library is an account-only
        // destination — it requires *browsing as* the connected account (a
        // connected account alone no longer grants it while browsing a
        // local profile), and never operates in private sessions.
        self.authenticated_browsing()
    }

    /// `Route::AccountPlaylists` activation. A still-valid settled session
    /// (Back / Forward replay, return from a playlist detail page) reuses the
    /// accumulated list without a refetch — including an honestly empty
    /// account and a failed continuation (the renderer's Retry re-arms that);
    /// a stale, unsettled session — or one made stale by a confirmed playlist
    /// mutation (`dirty`) — starts a fresh build.
    pub(super) fn open_account_playlists(&mut self, ctx: &egui::Context) {
        if self.account_playlists_identity_valid()
            && !self.account_playlists.dirty
            && (self.account_playlists.loaded || self.account_playlists.in_flight)
        {
            return;
        }
        self.start_account_playlists(ctx);
    }

    /// `Route::AccountLikedVideos` activation (same replay contract as the
    /// playlists session, plus the confirmed-unlike staleness flag).
    pub(super) fn open_account_liked(&mut self, ctx: &egui::Context) {
        if self.account_liked_identity_valid()
            && !self.account_liked.dirty
            && (self.account_liked.loaded || self.account_liked.in_flight)
        {
            return;
        }
        self.start_account_liked(ctx);
    }

    /// Starts a fresh account playlists build (initial activation, dead page
    /// retry, or an identity key change).
    pub(super) fn start_account_playlists(&mut self, ctx: &egui::Context) {
        self.start_account_playlists_refresh(AccountPlaylistsRefresh::Plain, ctx);
    }

    /// Starts the post-create account playlists refresh: the confirmed
    /// `playlist/create` supplied the genuine new ID, and the backend waits
    /// briefly for it to appear upstream before settling the fresh list.
    pub(super) fn start_account_playlists_after_create(
        &mut self,
        playlist_id: &str,
        ctx: &egui::Context,
    ) {
        self.start_account_playlists_refresh(
            AccountPlaylistsRefresh::AfterCreate {
                playlist_id: playlist_id.to_owned(),
            },
            ctx,
        );
    }

    /// Starts a fresh account playlists build. The reset bumps the session
    /// generation (late answers from the previous build are rejected),
    /// blanks the accumulated entries and marks the build in flight; the
    /// settled page is always the authoritative upstream list (entries are
    /// never spliced or merged locally). `mode` selects the bounded
    /// post-mutation convergence for the read when the task asks for one
    /// (see [`AccountPlaylistsRefresh`]).
    fn start_account_playlists_refresh(
        &mut self,
        mode: AccountPlaylistsRefresh,
        ctx: &egui::Context,
    ) {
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
        let gen_id = self.account_playlists.gen_id;
        match mode {
            AccountPlaylistsRefresh::Plain => {
                self.backend.fetch_account_playlists(gen_id, ctx);
            }
            AccountPlaylistsRefresh::AfterCreate { playlist_id } => {
                self.backend
                    .fetch_account_playlists_after_create(gen_id, playlist_id, ctx);
            }
            AccountPlaylistsRefresh::AfterDelete { playlist_id } => {
                self.backend
                    .fetch_account_playlists_after_delete(gen_id, playlist_id, ctx);
            }
            AccountPlaylistsRefresh::AfterRename { playlist_id, title } => {
                self.backend
                    .fetch_account_playlists_after_rename(gen_id, playlist_id, title, ctx);
            }
            AccountPlaylistsRefresh::UntilCount { playlist_id, count } => {
                self.backend
                    .fetch_account_playlists_for_count(gen_id, playlist_id, count, ctx);
            }
        }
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

    // ------------------------------------------------------------------
    // Account playlist management (create / add / remove — backend +
    // application-state contracts; the dialogs and menus are the frontend
    // phase). Everything here reuses the existing account authentication and
    // the shared `perform_account_action` mutation infrastructure.
    // ------------------------------------------------------------------

    /// The eligible, editable destination playlists for the signed-in
    /// account, in upstream order from the settled account-playlists session.
    /// Mixes and the special system families are excluded structurally;
    /// nothing is invented (an empty session answers an empty picker).
    ///
    /// Forward contract: consumed by the frontend picker phase; the backend
    /// tests exercise it directly.
    #[allow(dead_code)]
    pub(super) fn eligible_account_playlists(&self) -> Vec<EligibleAccountPlaylist> {
        self.account_playlists
            .entries
            .iter()
            .filter(|entry| !entry.is_mix)
            .filter_map(|entry| {
                let id = match &entry.link.target {
                    crate::api::RemoteTarget::Playlist(id) => id,
                    crate::api::RemoteTarget::Channel(_) => return None,
                };
                (!is_special_playlist_id(id) && crate::api::is_playlist_id(id)).then(|| {
                    EligibleAccountPlaylist {
                        playlist_id: id.clone(),
                        title: entry.link.title.clone(),
                    }
                })
            })
            .collect()
    }

    /// True when a duplicate of this playlist mutation is still in flight —
    /// the caller drops it instead of re-issuing the write (writes are never
    /// re-sent blind after ambiguous outcomes; only an explicit user retry
    /// re-arms one).
    fn account_playlist_mutation_duplicate(&self, key: &str) -> bool {
        self.account_playlist_mutation_in_flight.as_deref() == Some(key)
    }

    /// Marks the playlist mutation `key` as the one in flight (replacing any
    /// previous one, which the backend's single mutation slot has already
    /// replaced task-wise).
    fn mark_account_playlist_mutation(&mut self, key: String) {
        self.account_playlist_mutation_in_flight = Some(key);
    }

    /// Clears the in-flight playlist mutation gate (the result settled).
    pub(super) fn settle_account_playlist_mutation(&mut self) {
        self.account_playlist_mutation_in_flight = None;
    }

    /// Refreshes the account data affected by a confirmed playlist mutation:
    /// the account playlists list becomes stale (`dirty` — the next
    /// `Route::AccountPlaylists` activation rebuilds it), cached detail
    /// contents for `playlist_id` (saved snapshot or in-memory page) are
    /// invalidated so reopening fetches fresh upstream entries, and a
    /// currently-open detail page of `playlist_id` rebuilds immediately.
    pub(super) fn mark_account_playlists_dirty(&mut self, playlist_id: &str, ctx: &egui::Context) {
        self.account_playlists.dirty = true;
        self.invalidate_playlist_discovery(playlist_id, ctx);
    }

    /// Creates a Google-account playlist (`playlist/create`): the explicit
    /// title and privacy selection go upstream, the confirmed response
    /// supplies the genuine playlist ID and the account playlists list
    /// refreshes after the confirmation (see the `AccountActionDone`
    /// handler). Guest and private sessions are refused locally — no
    /// credentialed request is ever made for them.
    pub(super) fn create_account_playlist(
        &mut self,
        title: &str,
        privacy: crate::api::PlaylistPrivacy,
        ctx: &egui::Context,
    ) {
        let action = crate::api::AccountActionKind::CreateAccountPlaylist {
            title: title.to_owned(),
            privacy,
        };
        let key = action.mutation_key();
        if !self.account_library_available() || self.account_playlist_mutation_duplicate(&key) {
            return;
        }
        self.mark_account_playlist_mutation(key);
        self.backend.perform_account_action(None, action, ctx);
    }

    /// Adds a normal video or Short to the chosen account playlist
    /// (`browse/edit_playlist` `ACTION_ADD_VIDEO`). The destination is a
    /// remote playlist ID from the eligible account playlists (never a local
    /// collection id — the local library is untouched by this flow); the
    /// upstream order is preserved (the add appends at the end) and duplicate
    /// entries follow verified upstream behaviour (an add of an already
    /// present video creates a further occurrence, each identified by its own
    /// `setVideoId`).
    pub(super) fn add_video_to_account_playlist(
        &mut self,
        playlist_id: &str,
        video_id: &str,
        ctx: &egui::Context,
    ) {
        let action = crate::api::AccountActionKind::AddToPlaylist {
            playlist_id: playlist_id.to_owned(),
            video_id: video_id.to_owned(),
        };
        let key = action.mutation_key();
        if !self.account_library_available()
            || !crate::api::is_playlist_id(playlist_id)
            || !crate::api::is_video_id(video_id)
            || self.account_playlist_mutation_duplicate(&key)
        {
            return;
        }
        self.mark_account_playlist_mutation(key);
        self.backend.perform_account_action(None, action, ctx);
    }

    /// Removes one specific playlist entry from the signed-in account's
    /// playlist (`browse/edit_playlist` `ACTION_REMOVE_VIDEO` keyed by the
    /// genuine per-occurrence `setVideoId` parsed from the playlist detail
    /// page). Other occurrences of the same video stay untouched (removal is
    /// keyed by the entry, never by the video). When the currently-viewed
    /// playlist detail page states `isEditable: false`, the removal is
    /// refused locally — upstream remains the authority for every page that
    /// does not state the flag.
    pub(super) fn remove_account_playlist_item(
        &mut self,
        playlist_id: &str,
        set_video_id: &str,
        ctx: &egui::Context,
    ) {
        let action = crate::api::AccountActionKind::RemoveFromAccountPlaylist {
            playlist_id: playlist_id.to_owned(),
            set_video_id: set_video_id.to_owned(),
        };
        let key = action.mutation_key();
        if !self.account_library_available()
            || !crate::api::is_playlist_id(playlist_id)
            || self.account_playlist_mutation_duplicate(&key)
        {
            return;
        }
        // Ownership / edit permission: a playlist detail page that explicitly
        // states non-editability (`playlistVideoListRenderer.isEditable` =
        // false) is never mutated from here.
        if let Route::Remote(crate::api::RemoteTarget::Playlist(cur), _) = self.current_route()
            && cur == playlist_id
            && self.discovery.page.editable == Some(false)
        {
            return;
        }
        self.mark_account_playlist_mutation(key);
        self.backend.perform_account_action(None, action, ctx);
    }

    /// Renames a Google-account playlist (`browse/edit_playlist`
    /// `ACTION_SET_PLAYLIST_NAME` — the verified rename contract). The new
    /// title is validated (trimmed, 1–150 characters) and refused locally
    /// with no request; system families (`WL` / `LL` / `RD…` mixes) are
    /// protected structurally; upstream stays the authority for everything
    /// else (a non-owned playlist's rejection surfaces verbatim). After the
    /// confirmed success the affected metadata refreshes (see
    /// `AccountActionDone`): the playlists list converges to the new title
    /// and the playlist's cached detail pages fetch fresh upstream data.
    pub(super) fn rename_account_playlist(
        &mut self,
        playlist_id: &str,
        title: &str,
        ctx: &egui::Context,
    ) {
        // The mutation carries the validated (trimmed) title so the
        // request and the post-confirmation convergence target agree.
        let Some(title) = crate::api::sanitize_playlist_title(title).map(str::to_owned) else {
            return;
        };
        // The same normalization the API layer applies: the browse `VL`
        // prefix is stripped before the structural guards so a `VL…` target
        // can never bypass the system-family protection, and the action
        // carries the bare id every downstream consumer (invalidation,
        // convergence) compares against.
        let playlist_id = playlist_id.strip_prefix("VL").unwrap_or(playlist_id);
        let action = crate::api::AccountActionKind::RenameAccountPlaylist {
            playlist_id: playlist_id.to_owned(),
            title: title.clone(),
        };
        let key = action.mutation_key();
        if !self.account_library_available()
            || is_special_playlist_id(playlist_id)
            || !crate::api::is_playlist_id(playlist_id)
            || self.account_playlist_mutation_duplicate(&key)
        {
            return;
        }
        self.mark_account_playlist_mutation(key);
        self.backend.perform_account_action(None, action, ctx);
    }

    /// Deletes a Google-account playlist (`playlist/delete` with the
    /// verified `playlistId` body; success is only reported after a
    /// confirmed deletion echo/status or a bounded complete-list read-back,
    /// and an ambiguous answer settles as an honest unconfirmed outcome).
    /// Destructive and explicitly
    /// user-armed: the app refuses system families (`WL` / `LL` / `RD…`)
    /// locally with no request, never re-issues a delete that is still in
    /// flight, and never blindly retries an ambiguous outcome — only an
    /// explicit user action re-arms the write. The playlist leaves the
    /// account views only after the confirmed success (see
    /// `AccountActionDone`).
    pub(super) fn delete_account_playlist(&mut self, playlist_id: &str, ctx: &egui::Context) {
        // The same normalization the API layer applies: the browse `VL`
        // prefix is stripped before the structural guards so a `VL…` target
        // (e.g. `VLWL`) can never bypass the system-family protection, and
        // the action carries the bare id every downstream consumer
        // (invalidation, convergence) compares against.
        let playlist_id = playlist_id.strip_prefix("VL").unwrap_or(playlist_id);
        let action = crate::api::AccountActionKind::DeleteAccountPlaylist {
            playlist_id: playlist_id.to_owned(),
        };
        let key = action.mutation_key();
        if !self.account_library_available()
            || is_special_playlist_id(playlist_id)
            || !crate::api::is_playlist_id(playlist_id)
            || self.account_playlist_mutation_duplicate(&key)
        {
            return;
        }
        self.mark_account_playlist_mutation(key);
        self.backend.perform_account_action(None, action, ctx);
    }

    /// Removes a video from the signed-in account's Liked videos by reusing
    /// the existing verified unlike operation (`like/removelike` — the
    /// same `AccountActionKind::RemoveLike` the watch page uses; the
    /// account's Liked videos list is exactly YouTube's like set). The local
    /// `Favorites` collection is a separate local library and is never
    /// touched by this flow. After the confirmed success the Liked-videos
    /// list refreshes (a fresh build when it holds content, staleness for
    /// the next activation otherwise) and the video's account like status
    /// synchronizes (see `AccountActionDone`).
    pub(super) fn remove_from_account_liked(&mut self, video_id: &str, ctx: &egui::Context) {
        if !self.account_library_available() || !crate::api::is_video_id(video_id) {
            return;
        }
        // Duplicate-request prevention: the same video's liked-removal is
        // never re-issued while still in flight (the backend's single
        // account-mutation slot would otherwise replace it mid-flight).
        let key = format!("liked-remove:{video_id}");
        if self.account_playlist_mutation_duplicate(&key) {
            return;
        }
        self.mark_account_playlist_mutation(key);
        // FP4.6D: when the removed video is the currently open one, its
        // rating state gets the optimistic pending target with the known
        // from-state — the settled result then updates the buttons and the
        // honest like-count delta exactly like a watch-page unlike.
        if self.current_route().watch_id() == Some(video_id) {
            let from = self.account_rating.shown();
            self.account_rating
                .mark_pending(video_id, from, crate::api::AccountRating::Unrated);
        }
        self.backend.perform_account_action(
            Some(video_id.to_owned()),
            crate::api::AccountActionKind::RemoveLike,
            ctx,
        );
    }

    /// The bounded post-mutation refresh of the account playlists list after
    /// a confirmed playlist-item add/remove: the list is only refreshed when
    /// it holds (or is fetching) content — a never-loaded list stays honest
    /// (`dirty` makes the next activation build fresh). The convergence
    /// target is the affected playlist's advertised count after the
    /// mutation (its pre-mutation parsed count ± 1 — the genuine count
    /// upstream publishes, never a locally calculated total); an
    /// unparseable pre-count (a formatted or empty count text) falls back to
    /// the plain single-read rebuild, which still replaces the session with
    /// the authoritative upstream page.
    pub(super) fn refresh_account_playlists_after_item_mutation(
        &mut self,
        playlist_id: &str,
        added: bool,
        ctx: &egui::Context,
    ) {
        if !(self.account_playlists.loaded || self.account_playlists.in_flight) {
            self.account_playlists.dirty = true;
            return;
        }
        let pre_count = self.account_playlists.entries.iter().find(|entry| {
            matches!(
                &entry.link.target,
                crate::api::RemoteTarget::Playlist(id) if id == playlist_id
            )
        });
        let mode = match pre_count.and_then(|entry| entry.advertised_count()) {
            Some(count) => AccountPlaylistsRefresh::UntilCount {
                playlist_id: playlist_id.to_owned(),
                count: if added {
                    count.saturating_add(1)
                } else {
                    count.saturating_sub(1)
                },
            },
            None => AccountPlaylistsRefresh::Plain,
        };
        self.start_account_playlists_refresh(mode, ctx);
    }

    /// The bounded post-rename refresh of the account playlists list (same
    /// has-content contract as the item-mutation refresh; the convergence
    /// target is the confirmed new title).
    pub(super) fn refresh_account_playlists_after_rename(
        &mut self,
        playlist_id: &str,
        new_title: &str,
        ctx: &egui::Context,
    ) {
        if !(self.account_playlists.loaded || self.account_playlists.in_flight) {
            self.account_playlists.dirty = true;
            return;
        }
        self.start_account_playlists_refresh(
            AccountPlaylistsRefresh::AfterRename {
                playlist_id: playlist_id.to_owned(),
                title: new_title.to_owned(),
            },
            ctx,
        );
    }

    /// The bounded post-delete refresh of the account playlists list (same
    /// has-content contract; the convergence target is the deleted ID's
    /// disappearance upstream).
    pub(super) fn refresh_account_playlists_after_delete(
        &mut self,
        playlist_id: &str,
        ctx: &egui::Context,
    ) {
        if !(self.account_playlists.loaded || self.account_playlists.in_flight) {
            self.account_playlists.dirty = true;
            return;
        }
        self.start_account_playlists_refresh(
            AccountPlaylistsRefresh::AfterDelete {
                playlist_id: playlist_id.to_owned(),
            },
            ctx,
        );
    }

    /// The refresh after an *unconfirmed* deletion answer: the bounded
    /// read-back could not prove the disappearance, so the settled list is
    /// re-read once (plain single read — the read-back already spent its
    /// bounded rounds) and the playlist is never locally removed or its
    /// detail pages invalidated. A never-loaded list only turns `dirty`.
    pub(super) fn refresh_account_playlists_after_unconfirmed_delete(
        &mut self,
        ctx: &egui::Context,
    ) {
        if !(self.account_playlists.loaded || self.account_playlists.in_flight) {
            self.account_playlists.dirty = true;
            return;
        }
        self.start_account_playlists_refresh(AccountPlaylistsRefresh::Plain, ctx);
    }

    /// Drops the deleted playlist's cached discovery content: saved route
    /// snapshots for it are removed and an in-memory page still owned by it
    /// is marked unloaded — but unlike the add/remove invalidation, the
    /// dead playlist's page is never refreshed; a currently-open detail page
    /// of the deleted playlist navigates to `Route::AccountPlaylists`
    /// instead (its fresh build is already covered by the post-delete list
    /// refresh, so the activation's in-flight guard never double-fetches).
    pub(super) fn invalidate_deleted_playlist_discovery(
        &mut self,
        playlist_id: &str,
        ctx: &egui::Context,
    ) {
        let is_playlist = |route: &Route| {
            matches!(
                route,
                Route::Remote(crate::api::RemoteTarget::Playlist(id), _) if id == playlist_id
            )
        };
        self.discovery.snapshots.retain(|s| !is_playlist(&s.route));
        if self.discovery.owner.as_ref().is_some_and(is_playlist) {
            self.discovery.loaded = false;
        }
        if is_playlist(self.current_route()) {
            self.navigate(Route::AccountPlaylists, ctx);
        }
    }

    /// The post-unlike refresh of the account Liked-videos list: a session
    /// that holds (or is fetching) content rebuilds fresh immediately (the
    /// unliked video no longer belongs); a never-loaded session stays honest
    /// (`dirty` makes the next activation build fresh). The local
    /// `Favorites` collection is untouched (separate local library).
    pub(super) fn refresh_account_liked_after_unlike(&mut self, ctx: &egui::Context) {
        if self.account_liked.loaded || self.account_liked.in_flight {
            self.start_account_liked(ctx);
        } else {
            self.account_liked.dirty = true;
        }
    }
}
