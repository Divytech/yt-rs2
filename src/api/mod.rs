mod account_subs;
mod browse_parse;
mod discovery;
mod enrich;
mod innertube;
mod links;
mod media_parse;
mod models;
mod watch_stats;

pub(crate) use account_subs::{channel_subscription, watch_subscription};
pub use browse_parse::{parse_cards, parse_watch, sanitize_chapters};
#[cfg(test)]
pub use discovery::ChannelTab; // FP4.5D.5: construct backend tabs in UI regression tests.
pub use discovery::{
    BrowsePage, ChipOption, DiscoveryLink, MAX_BROWSE_ITEMS, PlaylistAction, SearchEntry,
    SearchFilter, SearchGroup,
};
pub use enrich::{
    AccountActionKind, DeArrowInfo, RydVotes, SPONSOR_CATEGORIES, parse_sb_categories,
};
pub use innertube::InnerTubeSession;
#[cfg(test)]
pub use innertube::build_http_client;
pub(crate) use innertube::{CONSENT, TIMEOUT, WEB_UA, YOUTUBE};
pub use links::{
    RemoteTarget, VideoLink, YouTubeLink, is_channel_id, is_playlist_id, parse_youtube_link,
    sanitize_external_https_url,
};
pub(crate) use media_parse::normalize_fps;
pub use media_parse::{VISIONOS_UA, active_caption, parse_player, parse_yt_dlp_json};
pub use models::*;
pub(crate) use watch_stats::playback_nonce;
