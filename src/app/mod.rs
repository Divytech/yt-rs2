mod actions;
mod desktop;
mod discovery;
mod library;
mod runner;
mod shortcuts;
mod state;
#[cfg(test)]
mod tests;

pub use actions::parse_initial_route;
pub use state::{Route, YtApp};
