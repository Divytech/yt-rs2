mod actions;
mod desktop;
mod discovery;
// Signed-out Home Feed Part A: the guest-Home states are the Part B backend
// contract (see the module docs); their in-crate consumers are the Part A
// regression tests — production consumption (welcome screen / guest
// recommendations) lands with Part B.
#[allow(dead_code)]
mod guest_home;
mod library;
mod runner;
mod shortcuts;
mod state;
#[cfg(test)]
mod tests;

pub use actions::parse_initial_route;
pub use state::{Route, YtApp};
