mod actions;
// Google account library (Playlists & Liked videos): the backend +
// application-state support behind the sidebar's disabled account entries
// (see the module docs).
mod account_library;
mod desktop;
// Download manager backend: the app-side wiring (UiAction contract,
// per-frame event draining, offline playback handoff). See
// docs/DOWNLOAD_MANAGER_BACKEND_HANDOFF.md.
mod discovery;
mod downloads;
// Browsing identities: the explicit separation between the connected
// Google account, the active browsing identity, the active local storage
// profile and the private-session state (see the module docs).
mod identity;
// Signed-out Home Feed Part A: the guest-Home states are the backend contract
// consumed by Part B's guest feed (`app::guest_feed`) and the future welcome
// screen.
mod guest_home;
// Signed-out Home Feed Part B1: the personalized guest Home feed built from
// the local signals (see the module docs).
mod guest_feed;
mod library;
mod runner;
// Dedicated Shorts discovery feed: the backend + application-state support
// behind the sidebar's Shorts entry (see the module docs).
mod shortcuts;
mod shorts_feed;
mod state;
#[cfg(test)]
mod tests;

pub use actions::parse_initial_route;
pub use state::{Route, YtApp};
