mod account_library;
mod account_ratings;
mod account_subs;
mod browse_parse;
mod discovery;
mod enrich;
mod innertube;
mod links;
mod media_parse;
mod region;
mod shorts_feed;

#[cfg(test)]
pub(crate) use media_parse::advertised_quality_tier;
mod models;
mod watch_stats;

pub(crate) use account_ratings::{adjust_like_count_text, watch_rating};
pub(crate) use account_subs::{channel_subscription, watch_subscription};
pub use browse_parse::{parse_cards, parse_watch, sanitize_chapters};
#[cfg(test)]
pub use discovery::ChannelTab; // FP4.5D.5: construct backend tabs in UI regression tests.
pub use discovery::{
    BrowsePage, ChipOption, DiscoveryLink, FeedEntry, MAX_BROWSE_ITEMS, PlaylistAction,
    SearchFilter, SearchGroup, flatten_feed_entries,
};
// FP4.5D.11A.1: named by regression tests (the production code only matches the
// `FeedEntry::ShortsShelf`/`FeedEntry::Shelf` variants, which need no import).
#[cfg(test)]
pub use discovery::{FeedShelf, SearchOption, ShortsShelf};
// Google account library (Playlists & Liked videos): the verified backend
// contract pages (`FEplaylist_aggregation` / `VLLL`).
pub use account_library::{AccountLikedPage, AccountPlaylistsPage, PlaylistEntry};
pub(crate) use enrich::sanitize_playlist_title;
pub use enrich::{
    AccountActionKind, AccountMutationOutcome, DeArrowInfo, PlaylistPrivacy, RydVotes,
    SPONSOR_CATEGORIES, parse_sb_categories,
};
#[cfg(test)]
pub use innertube::build_http_client;
pub use innertube::{BrowsingScope, InnerTubeSession};
pub(crate) use innertube::{CONSENT, TIMEOUT, WEB_UA, YOUTUBE};
pub use links::{
    RemoteTarget, VideoLink, YouTubeLink, is_channel_id, is_playlist_id, parse_youtube_link,
    sanitize_external_https_url,
};
pub(crate) use media_parse::normalize_fps;
pub use media_parse::{VISIONOS_UA, active_caption, parse_player, parse_yt_dlp_json};
pub use models::*;
pub use region::{detect_system_region, normalize_region, resolve_region};
pub use shorts_feed::{ShortsFeedPage, ShortsFeedSeed};
// The fallback constant is part of the Part B contract but is only referenced
// by tests and `region.rs` itself in this crate.
#[cfg(test)]
pub use region::FALLBACK_REGION;
pub(crate) use watch_stats::playback_nonce;
