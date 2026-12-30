//! Browsing identities: the explicit separation between the *connected*
//! Google account, the *active browsing identity*, the *active local
//! storage profile* and the *private-session state*.
//!
//! The pre-identity architecture conflated the first two: `post_web`
//! attached the connected account's credentials to every browsing request,
//! so switching local device profiles kept showing the Google account Home
//! feed, and entering a private session could leave the previously
//! personalized account feed rendered (and its refreshes credentialed).
//! This module owns the identity model and the switching lifecycle:
//!
//! - [`BrowsingIdentity::Account`] — authenticated browsing *as* the
//!   connected Google account (its recommendations, its library routes, its
//!   authorized account actions). Only possible while an account session is
//!   connected; the connected session is never touched by identity
//!   switching (no repeated login/logout).
//! - [`BrowsingIdentity::Local(i64)`] — anonymous browsing scoped to one
//!   local device profile: Home recommendations from that profile's local
//!   history/subscriptions (the guest feed), independent feed state, route
//!   snapshots and caches, no authenticated account mutations.
//! - Private sessions are *not* a third stored identity: they temporarily
//!   override the active identity (fully isolated anonymous requests, no
//!   persistent history, no feed caching, no account mutations), and
//!   exiting private mode restores the previously selected identity
//!   unchanged.
//!
//! The selected non-private identity is remembered across restarts through
//! the existing configuration infrastructure (`GlobalConfig`), with a
//! backward-compatible migration: a configuration that never recorded an
//! explicit choice keeps the legacy derived behaviour (account when
//! connected, local profile otherwise) byte-for-byte.

use eframe::egui;

use crate::api::BrowsingScope;
use crate::storage::BrowsingIdentityPref;

use super::state::{Route, YtApp};

/// The active non-private browsing identity (private sessions override it
/// temporarily; see the module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowsingIdentity {
    /// Browsing as the connected Google account. Only valid while an
    /// account session is connected (never stored in the app otherwise).
    Account,
    /// Anonymous browsing scoped to the local device profile `i64`.
    Local(i64),
}

/// Resolves the startup identity from the persisted preference and the
/// connected-account state:
///
/// - an explicit `Account` preference selects the account when (and only
///   when) a session is connected, falling back to the active local profile;
/// - an explicit `Local` preference selects the active local profile;
/// - `None` (the legacy never-touched configuration) keeps the derived
///   legacy behaviour — the connected account when a session is stored,
///   the active local profile otherwise.
pub fn resolve_browsing_identity(
    pref: Option<BrowsingIdentityPref>,
    account_connected: bool,
    active_profile_id: i64,
) -> BrowsingIdentity {
    match pref {
        Some(BrowsingIdentityPref::Account) | None if account_connected => {
            BrowsingIdentity::Account
        }
        _ => BrowsingIdentity::Local(active_profile_id.max(1)),
    }
}

impl YtApp {
    // ------------------------------------------------------------------
    // Identity accessors (the audit contract: account *availability* is
    // always distinct from the *permission* to browse authenticated).
    // ------------------------------------------------------------------

    /// True when a Google account session is connected (availability only —
    /// never a permission). The account stays connected across identity
    /// switches; it is only signed in/out through the existing flows.
    pub(super) fn account_connected(&self) -> bool {
        self.backend.api.account().is_some()
    }

    /// True when the *active browsing identity* is the connected Google
    /// account. This is the permission gate for authenticated browsing,
    /// account-only routes and account library actions — a connected
    /// account alone never grants it.
    pub(super) fn browsing_as_account(&self) -> bool {
        matches!(
            self.browsing_identity,
            super::identity::BrowsingIdentity::Account
        ) && self.account_connected()
    }

    /// True when browsing requests may carry the connected account's
    /// credentials right now: the account identity is active and the session
    /// is neither private nor a latched private watch route. This gates the
    /// upstream Google watch-history report and the dedicated credentialed
    /// subscription-status refresh.
    pub(super) fn authenticated_browsing(&self) -> bool {
        self.browsing_as_account() && !self.lib.private_mode && !self.lib.private_route
    }

    /// The disk-cache scope for browsing requests: `Some(profile_id)` for
    /// anonymous local browsing (profile-scoped public/search caches apply),
    /// `None` for account browsing and private sessions (never cached).
    pub(super) fn browsing_cache_profile(&self) -> Option<i64> {
        if self.lib.private_mode || self.lib.private_route {
            return None;
        }
        match self.browsing_identity {
            BrowsingIdentity::Local(pid) => Some(pid),
            BrowsingIdentity::Account => None,
        }
    }

    /// Whether the watch-metadata disk cache may apply for the active
    /// identity (anonymous local / legacy signed-out browsing; never for the
    /// account identity or private sessions).
    pub(super) fn browsing_cache_meta(&self) -> bool {
        !self.lib.private_mode && !self.lib.private_route && !self.browsing_as_account()
    }

    /// The API browsing scope for the current identity + private state.
    /// Private sessions always override the identity (fully isolated
    /// anonymous requests).
    pub(super) fn effective_browsing_scope(&self) -> BrowsingScope {
        if self.lib.private_mode {
            BrowsingScope::Private
        } else {
            match self.browsing_identity {
                BrowsingIdentity::Account => BrowsingScope::Account,
                BrowsingIdentity::Local(pid) => BrowsingScope::Local(pid),
            }
        }
    }

    /// Applies the identity-derived browsing scope to the InnerTube session
    /// and mirrors the post-switch epoch into `account_epoch` (the
    /// identity guards below reject every answer from a previous scope).
    /// A no-op while the scope is already current — safe on every route
    /// activation and privacy resync.
    pub(super) fn apply_browsing_scope(&mut self) {
        let next_epoch = self
            .backend
            .api
            .set_browsing_scope(self.effective_browsing_scope());
        if next_epoch != self.account_epoch {
            self.account_epoch = next_epoch;
        }
    }

    /// Persists the explicit identity selection through the existing
    /// configuration infrastructure (`GlobalConfig::browsing_identity`),
    /// keeping the never-touched legacy `None` untouched until the user
    /// actually selects an identity.
    pub(super) fn persist_browsing_identity_pref(&mut self) {
        let pref = match self.browsing_identity {
            BrowsingIdentity::Account => Some(BrowsingIdentityPref::Account),
            BrowsingIdentity::Local(_) => {
                // Only record a local selection for a profile that still
                // exists; a vanished profile keeps the derived behaviour.
                let pid = match self.browsing_identity {
                    BrowsingIdentity::Local(pid) => pid,
                    BrowsingIdentity::Account => unreachable!(),
                };
                self.lib
                    .profiles
                    .iter()
                    .any(|p| p.id == pid)
                    .then_some(BrowsingIdentityPref::Local)
            }
        };
        if self.global_cfg.browsing_identity != pref {
            self.global_cfg.browsing_identity = pref;
            if let Some(st) = &self.storage {
                st.send(crate::storage::StorageCmd::SaveGlobalConfig(
                    self.global_cfg.clone(),
                ));
            }
        }
    }

    // ------------------------------------------------------------------
    // Identity switching lifecycle (§7 of the task contract).
    // ------------------------------------------------------------------

    /// Selects the active (non-private) browsing identity:
    ///
    /// - `Account` — requires a connected account (no sign-in is issued);
    /// - `Local(pid)` — anonymous browsing as that local device profile
    ///   (also switches the active local storage profile when `pid`
    ///   differs, reusing the existing profile-switch lifecycle).
    ///
    /// The switching lifecycle immediately removes the previous identity's
    /// personalized content, cancels/invalidates obsolete requests (the
    /// scope change bumps the session epoch — late answers arrive as
    /// `Cancelled` and are rejected by the generation guards), resets
    /// incompatible continuation state and route snapshots, keeps
    /// account-only routes inaccessible while browsing locally, and
    /// rebuilds the current route over the new identity without a manual
    /// refresh. Private sessions stay private: the selection takes effect
    /// as the restored identity when the session ends.
    pub(super) fn select_browsing_identity(
        &mut self,
        target: BrowsingIdentity,
        ctx: &egui::Context,
    ) {
        match target {
            BrowsingIdentity::Account => {
                if !self.account_connected() {
                    // Selecting the account requires a connected account —
                    // never an implicit sign-in.
                    return;
                }
                if self.browsing_identity == BrowsingIdentity::Account {
                    return;
                }
                self.flush_playback_progress(true);
                self.flush_dirty_settings(true);
                self.flush_dirty_queue(true);
                self.browsing_identity = BrowsingIdentity::Account;
                self.persist_browsing_identity_pref();
                self.browsing_identity_switch_reset(ctx);
            }
            BrowsingIdentity::Local(pid) => {
                let pid = pid.max(1);
                if pid != self.lib.active_profile_id {
                    // A different local storage profile: the existing
                    // profile-switch lifecycle owns the snapshot reload and
                    // (since this task) also the local browsing identity —
                    // switch_profile selects it as the active identity.
                    self.switch_profile(pid);
                    if matches!(self.current_route(), Route::ShortsFeed) {
                        self.start_shorts_feed(ctx);
                    }
                    return;
                }
                if self.browsing_identity == BrowsingIdentity::Local(pid) {
                    return;
                }
                self.flush_playback_progress(true);
                self.flush_dirty_settings(true);
                self.flush_dirty_queue(true);
                self.browsing_identity = BrowsingIdentity::Local(pid);
                self.persist_browsing_identity_pref();
                self.browsing_identity_switch_reset(ctx);
            }
        }
    }

    /// The common identity-switch reset: applies the new browsing scope
    /// (cancelling every request still in flight for the previous identity),
    /// drops the previous identity's rendered content, feed state, route
    /// snapshots and account sessions, and rebuilds the current route over
    /// the new identity.
    fn browsing_identity_switch_reset(&mut self, ctx: &egui::Context) {
        self.apply_browsing_scope();
        self.backend.abort_list();
        self.reset_discovery();
        // Shorts: identities never share a feed or an active Shorts session —
        // content, pagination, in-flight fetch and any active/docked Short go
        // now; the next activation rebuilds over the new scope.
        self.reset_shorts_feed();
        self.reset_active_shorts_player();
        // Account library sessions belong to the account identity only.
        self.reset_account_playlists();
        self.reset_account_liked();
        // An unsettled account playlist mutation settles as cancelled —
        // its result must never apply under the new identity.
        self.account_playlist_mutation_in_flight = None;
        crate::ui::clear_account_playlist_dialogs(ctx);
        crate::ui::clear_download_dialogs(ctx);
        // Guest (local) recommendations: the personalized session and its
        // caches belong to the previous local identity.
        self.reset_guest_feed();
        self.invalidate_guest_feed_data();
        // History/progress attribution: the watch opened under the
        // previous identity never records into the new one's storage.
        self.lib.discard_watch_progress = true;
        self.lib.pending_resume_seek = None;
        self.thumbs.clear();
        self.backend.api.clear_enrichment_cache();
        self.clear_suggestions();
        self.sync_privacy_and_global();
        if self.account_connected()
            && (self.account_name.is_none() || self.account_avatar.is_none())
        {
            self.backend.refresh_account_name(ctx);
        }
        let route = self.current_route().clone();
        self.activate_route(route, ctx);
    }

    /// Called when an account session signs in: the browsing identity
    /// becomes the account when the persisted preference selected it (or
    /// was never explicitly chosen — the legacy auto-select), and stays on
    /// the active local profile when the user explicitly chose local
    /// browsing. A no-op when the identity already matches.
    pub(super) fn account_signed_in(&mut self, ctx: &egui::Context) {
        let auto_account = match self.global_cfg.browsing_identity {
            None | Some(BrowsingIdentityPref::Account) => true,
            Some(BrowsingIdentityPref::Local) => false,
        };
        if auto_account
            && !matches!(self.browsing_identity, BrowsingIdentity::Account)
            && self.account_connected()
        {
            self.browsing_identity = BrowsingIdentity::Account;
            self.persist_browsing_identity_pref();
            self.browsing_identity_switch_reset(ctx);
        }
    }

    /// Called when the account session signs out: the account identity is
    /// impossible without a session — fall back to the active local storage
    /// profile (the derived legacy behaviour). A no-op when browsing
    /// locally already.
    pub(super) fn account_signed_out(&mut self, ctx: &egui::Context) {
        if matches!(self.browsing_identity, BrowsingIdentity::Account) {
            self.browsing_identity = BrowsingIdentity::Local(self.lib.active_profile_id.max(1));
            self.persist_browsing_identity_pref();
            self.browsing_identity_switch_reset(ctx);
        }
    }

    /// True when the given route is an account-only destination
    /// (the Google account's History / Subscriptions / Watch-later tabs and
    /// the Playlists / Liked-videos pages): they stay inaccessible while
    /// browsing as a local profile or a private session.
    pub(super) fn route_is_account_only(&self, route: &Route) -> bool {
        match route {
            Route::AccountPlaylists | Route::AccountLikedVideos => true,
            Route::Feed(tab) => tab.requires_auth(),
            _ => false,
        }
    }

    /// True when the given route is currently accessible for the active
    /// browsing identity (account-only destinations require browsing as
    /// the connected account, non-privately).
    pub(super) fn route_accessible(&self, route: &Route) -> bool {
        !self.route_is_account_only(route) || self.authenticated_browsing()
    }
}
