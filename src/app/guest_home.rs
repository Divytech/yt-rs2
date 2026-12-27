//! Signed-out Home Feed — Part A: the local-signal foundation for the guest
//! Home.
//!
//! The old behavior — redirecting an empty signed-out Home response to Music
//! Discover — is removed; the user stays on Home in every case. This module
//! defines the backend states Part B (and the future welcome screen /
//! recommendation flow) will consume:
//!
//! - [`GuestSignal`] distinguishes a *genuinely empty* local signal from one
//!   that is merely *unusable* (storage snapshot still loading, storage
//!   unavailable, a private session, or watch-history recording disabled).
//!   Loading, unavailable storage, network failures and disabled history are
//!   never mistaken for a genuinely empty history.
//! - [`GuestHomeSignals`] carries both signals; [`GuestHomeState`] exposes the
//!   four required combinations plus the not-yet-known `NeedsSignals` state.
//! - [`YtApp::guest_home_empty`] is the explicit empty Home state for the
//!   future welcome screen: signed out, still on Home, the public Home
//!   response settled successfully with nothing to render, no error surfaced,
//!   and both local sources genuinely empty.
//!
//! Scope notes (Part A): no recommendation ranking or multi-source fetching
//! happens here — when local signals exist, any valid public Home response is
//! preserved unchanged until Part B supplies personalized recommendations.
//! The states respect profile isolation (every signal comes from the active
//! profile's storage snapshot only), private mode (signals are not read or
//! claimed in private sessions), watch-history settings, offline behaviour
//! (an offline cached feed keeps `guest_home_empty` false), and the existing
//! local content filters (they keep applying to the public feed exactly as
//! before; emptiness is evaluated after they run).

use crate::backend::BrowseTab;

use super::state::{Route, YtApp};

/// Availability of one local personalization signal (watch history or local
/// subscriptions) for the signed-out Home.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GuestSignal {
    /// Not usable for decisions: the storage snapshot has not loaded yet,
    /// storage is unavailable, the session is private, or (history only)
    /// recording is disabled. This is *not* emptiness.
    Unavailable,
    /// The signal was read successfully and is genuinely empty.
    Empty,
    /// The signal was read successfully and has at least one entry.
    Present,
}

/// The local-signal snapshot for the guest Home. Part B's recommendation flow
/// will branch on exactly these two signals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct GuestHomeSignals {
    /// Live emptiness of the active profile's watch history, answered by
    /// `StorageCmd::ProbeGuestHome`; a disabled `record_watch_history`
    /// setting makes it `Unavailable`.
    pub(super) history: GuestSignal,
    /// Live emptiness of the active profile's local (non-Google-account)
    /// subscriptions, answered by the same probe.
    pub(super) subscriptions: GuestSignal,
}

/// The four local-history/subscription backend states requested for Part A,
/// plus the not-yet-known state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GuestHomeState {
    /// Local signals cannot be read or trusted yet (snapshot loading,
    /// storage unavailable, or a private session). No decision may treat
    /// this as empty.
    NeedsSignals,
    /// No local history and no local subscriptions (both genuinely empty).
    /// The future welcome screen owns the Home content region in this state.
    NoLocalSignals,
    /// Local watch history only.
    HistoryOnly,
    /// Local subscriptions only.
    SubscriptionsOnly,
    /// Both local history and local subscriptions.
    HistoryAndSubscriptions,
}

impl YtApp {
    /// Reads both local signals for the active profile. Derived live from the
    /// `ProbeGuestHome` storage answers (re-probed on every signed-out Home
    /// activation), so profile switches, snapshot arrivals and edits are
    /// reflected by the next Home visit — there is no cached copy to go stale.
    pub(super) fn guest_home_signals(&self) -> GuestHomeSignals {
        // Private sessions never claim profile data: the probe must not run and
        // its answers must not feed the guest Home.
        let usable = self.storage.is_some()
            && self.lib.snapshot_ready
            && !self.lib.private_mode
            && !self.lib.private_route;
        if !usable {
            return GuestHomeSignals {
                history: GuestSignal::Unavailable,
                subscriptions: GuestSignal::Unavailable,
            };
        }
        // A missing or failed probe answer is "unknown", never "empty".
        let (Some(history_empty), Some(subscriptions_empty)) =
            (self.lib.guest_history_empty, self.lib.guest_subs_empty)
        else {
            return GuestHomeSignals {
                history: GuestSignal::Unavailable,
                subscriptions: GuestSignal::Unavailable,
            };
        };
        let history = if !self.lib.record_watch_history {
            // History recording disabled is a settings state, not emptiness.
            GuestSignal::Unavailable
        } else if history_empty {
            GuestSignal::Empty
        } else {
            GuestSignal::Present
        };
        let subscriptions = if subscriptions_empty {
            GuestSignal::Empty
        } else {
            GuestSignal::Present
        };
        GuestHomeSignals {
            history,
            subscriptions,
        }
    }

    /// The four local-history/subscription backend states, or `NeedsSignals`
    /// while the signals cannot be read or trusted.
    pub(super) fn guest_home_state(&self) -> GuestHomeState {
        let GuestHomeSignals {
            history,
            subscriptions,
        } = self.guest_home_signals();
        match (history, subscriptions) {
            (GuestSignal::Unavailable, _) | (_, GuestSignal::Unavailable) => {
                GuestHomeState::NeedsSignals
            }
            (GuestSignal::Empty, GuestSignal::Empty) => GuestHomeState::NoLocalSignals,
            (GuestSignal::Present, GuestSignal::Empty) => GuestHomeState::HistoryOnly,
            (GuestSignal::Empty, GuestSignal::Present) => GuestHomeState::SubscriptionsOnly,
            (GuestSignal::Present, GuestSignal::Present) => GuestHomeState::HistoryAndSubscriptions,
        }
    }

    /// The explicit empty Home state for the future welcome screen: the user
    /// is signed out, still on Home, the public Home response settled
    /// successfully (not loading, not failed) with no renderable cards, and
    /// both local history and local subscriptions are genuinely empty.
    ///
    /// False whenever any local signal exists (Part B supplies personalized
    /// recommendations there), while loading, on storage/network failures, in
    /// private sessions, or when an offline cached feed is showing.
    ///
    /// Part B1 keeps this as the tested backend contract for the Part B2
    /// welcome screen (no UI ships in B1, so there is no production consumer
    /// yet — the B1 guest feed produces exactly this state via the empty
    /// `NoLocalSignals` branch of the `BgMessage::Feed` gate).
    #[allow(dead_code)]
    pub(super) fn guest_home_empty(&self) -> bool {
        self.backend.api.account().is_none()
            && matches!(self.current_route(), Route::Feed(BrowseTab::Home))
            && !self.loading_list
            && self.discovery.loaded
            && self.feed_cards.is_empty()
            && self.error.is_none()
            && self.guest_home_state() == GuestHomeState::NoLocalSignals
    }
}
