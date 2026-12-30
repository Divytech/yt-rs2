use std::collections::HashSet;

use serde_json::{Value, json};

use crate::error::AppError;

use super::browse_parse::{
    parse_cards, parse_lockup, parse_playlist_cards, parse_video_renderer, pick_shorts_thumbnail,
    text_of,
};
use super::links::{is_playlist_id, sanitize_external_https_url, sanitize_image_url};
use super::{
    ChannelAbout, ChannelExternalLink, CommunityPost, InnerTubeSession, PollChoice, RemoteTarget,
    VideoCard, is_channel_id, is_video_id,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchFilter {
    #[default]
    All,
    Videos,
    Channels,
    Playlists,
    Live,
}

impl SearchFilter {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Videos,
        Self::Channels,
        Self::Playlists,
        Self::Live,
    ];

    fn params(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::Videos => Some("EgIQAQ=="),
            Self::Channels => Some("EgIQAg=="),
            Self::Playlists => Some("EgIQAw=="),
            Self::Live => Some("EgJAAQ=="),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiscoveryLink {
    pub title: String,
    pub target: RemoteTarget,
    pub owner: String,
    pub video_count: String,
    pub thumb_url: String,
}

/// FP4.5D.11A.1 (built on FP4.5D.6B.1): one typed, ordered mixed-content entry.
/// `BrowsePage.entries` (and the Watch page's `related_entries`) preserve the exact
/// upstream interleaving of every supported content type; they are built during
/// parsing (never by concatenating the separate video/link lists) and carry the
/// genuine parsed metadata unchanged. The legacy `videos`/`links`/`related` lists
/// remain order-preserving projections so the unchanged UI keeps rendering exactly
/// as before.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FeedEntry {
    /// A normal video.
    Video(VideoCard),
    /// An active live broadcast (genuine upstream live badge / lockup badge).
    Live(VideoCard),
    /// An individually identified Short (shortsLockupViewModel / reelItemRenderer —
    /// classified by renderer, never by duration or aspect ratio).
    Short(VideoCard),
    /// An explicit upstream Shorts shelf/group (reelShelfRenderer / gridShelfViewModel
    /// of shorts / titled shelf of shorts). `videos` keeps the shelf's own order.
    ShortsShelf(ShortsShelf),
    /// Any other explicit upstream shelf (Home rich shelves, channel shelves): its
    /// title plus the ordered leaf entries found inside it.
    Shelf(FeedShelf),
    /// A user playlist (PL… / UL… ids).
    Playlist(DiscoveryLink),
    /// A Mix / radio playlist (radio renderer family, LOCKUP_CONTENT_TYPE_MIX lockups,
    /// or RD… ids — structural classification, never title-based).
    Mix(DiscoveryLink),
    /// A channel.
    Channel(DiscoveryLink),
}

/// A titled group of Shorts (reelShelfRenderer, gridShelfViewModel of shorts, or a
/// titled shelf whose items are all Shorts). Every `VideoCard` has `is_short = true`.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ShortsShelf {
    pub title: String,
    pub videos: Vec<VideoCard>,
}

/// A titled upstream shelf carrying mixed leaf entries in their original order.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FeedShelf {
    pub title: String,
    pub entries: Vec<FeedEntry>,
}

impl FeedEntry {
    /// Classifies a parsed video card; live streams and shorts get their own typed
    /// variants (renderer-derived flags, never duration/aspect heuristics).
    pub fn from_card(card: VideoCard) -> Self {
        if card.is_live {
            Self::Live(card)
        } else if card.is_short {
            Self::Short(card)
        } else {
            Self::Video(card)
        }
    }

    /// The playable video card for video-like entries (normal, live, individual
    /// Short). Shelves, playlists, mixes and channels return `None`.
    pub fn video_card(&self) -> Option<&VideoCard> {
        match self {
            Self::Video(card) | Self::Live(card) | Self::Short(card) => Some(card),
            Self::ShortsShelf(_)
            | Self::Shelf(_)
            | Self::Playlist(_)
            | Self::Mix(_)
            | Self::Channel(_) => None,
        }
    }

    /// The navigable link target for playlist/mix/channel entries.
    pub fn link(&self) -> Option<&DiscoveryLink> {
        match self {
            Self::Playlist(link) | Self::Mix(link) | Self::Channel(link) => Some(link),
            Self::Video(_)
            | Self::Live(_)
            | Self::Short(_)
            | Self::ShortsShelf(_)
            | Self::Shelf(_) => None,
        }
    }

    /// Stable de-duplication identity: the video id (live, regular and short videos
    /// share one identity), the link target, or the shelf's first contained id.
    /// Mirrors the legacy per-list de-dup keys.
    pub fn dedup_key(&self) -> String {
        match self {
            Self::Video(card) | Self::Live(card) | Self::Short(card) => format!("v:{}", card.id),
            Self::Playlist(link) | Self::Mix(link) | Self::Channel(link) => match &link.target {
                RemoteTarget::Playlist(id) => format!("p:{id}"),
                RemoteTarget::Channel(id) => format!("c:{id}"),
            },
            Self::ShortsShelf(shelf) => match shelf.videos.first() {
                Some(first) => format!("s:{}", first.id),
                None => format!("s:{}", shelf.title),
            },
            Self::Shelf(shelf) => match shelf.entries.first() {
                Some(first) => format!("h:{}", first.dedup_key()),
                None => format!("h:{}", shelf.title),
            },
        }
    }
}

#[derive(Clone, Debug)]
pub struct ChannelTab {
    pub title: String,
    pub params: Option<String>,
    pub selected: bool,
}

#[derive(Clone, Debug)]
pub struct SearchOption {
    pub title: String,
    pub params: Option<String>,
    pub selected: bool,
}

#[derive(Clone, Debug)]
pub struct SearchGroup {
    pub title: String,
    pub options: Vec<SearchOption>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaylistAction {
    Play,
    Enqueue,
    Shuffle,
    SaveLocal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChipOption {
    pub title: String,
    pub continuation: Option<String>,
    pub browse_params: Option<String>,
    pub search_params: Option<String>,
    pub selected: bool,
}

#[derive(Default, Debug, Clone)]
pub struct BrowsePage {
    pub videos: Vec<VideoCard>,
    pub links: Vec<DiscoveryLink>,
    /// FP4.5D.6B.1: typed search results in exact upstream order (only search-endpoint
    /// responses populate this; videos/links stay authoritative for every other route).
    pub entries: Vec<FeedEntry>,
    pub continuation: Option<String>,
    pub title: String,
    pub description: String,
    pub channel_id: Option<String>,
    pub handle: String,
    pub verified: bool,
    pub privacy: String,
    pub tabs: Vec<ChannelTab>,
    pub artwork: Option<String>,
    pub banner: Option<String>,
    pub byline: String,
    pub search_groups: Vec<SearchGroup>,
    pub topic_chips: Vec<ChipOption>,
    pub channel_search_params: Option<String>,
    pub posts: Vec<CommunityPost>,
    pub about: Option<ChannelAbout>,
    /// Deferred engagement-panel token used to load `about` off the critical path.
    pub about_token: Option<String>,
    /// FP4.6C: authenticated Google-account subscription state for `channel_id` as
    /// stated by the channel `browse` response header (`Some` only when the response
    /// was answered logged-in and speaks about this channel; `None` = unknown).
    pub account_subscribed: Option<bool>,
    /// Account playlist management: whether the signed-in account may edit
    /// this playlist, as stated by the playlist detail response's
    /// `playlistVideoListRenderer.isEditable` (`Some` only on playlist pages
    /// that ship the flag; `None` = unknown and upstream stays the authority
    /// on the mutation).
    pub editable: Option<bool>,
    /// Playlist detail pages: the advertised item total from the playlist
    /// header (`playlistHeaderRenderer.numVideosText`, e.g. "16 videos") —
    /// authoritative upstream metadata, never derived from the loaded
    /// (possibly partial) row list. `None` when the page's header does not
    /// advertise a count; the loaded-row label remains the fallback display.
    pub advertised_count: Option<usize>,
}

pub const MAX_BROWSE_ITEMS: usize = 2048;

fn pick_link_thumb(sources: Option<&Vec<Value>>) -> String {
    sources
        .and_then(|arr| {
            arr.iter()
                .filter_map(|s| {
                    let clean = sanitize_image_url(s["url"].as_str()?)?;
                    Some((s["width"].as_u64().unwrap_or(0), clean))
                })
                .min_by_key(|(w, _)| w.abs_diff(360))
                .map(|(_, u)| u)
        })
        .unwrap_or_default()
}

fn normalize_count_text(raw: String) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn channel_link_meta(renderer: &Value) -> (String, String, String) {
    let thumb_sources = renderer
        .pointer("/thumbnail/thumbnails")
        .or_else(|| renderer.pointer("/avatar/thumbnails"))
        .and_then(Value::as_array);
    let thumb_url = pick_link_thumb(thumb_sources);
    let first = normalize_count_text(text_of(&renderer["subscriberCountText"]));
    let second = normalize_count_text(text_of(&renderer["videoCountText"]));
    (first, second, thumb_url)
}

fn playlist_link_meta(renderer: &Value) -> (String, String, String) {
    let owner = [
        text_of(&renderer["shortBylineText"]),
        text_of(&renderer["longBylineText"]),
        text_of(&renderer["ownerText"]),
    ]
    .into_iter()
    .find(|s| !s.trim().is_empty())
    .map(|s| s.trim().to_owned())
    .unwrap_or_default();

    let mut video_count = [
        text_of(&renderer["videoCountShortText"]),
        text_of(&renderer["videoCountText"]),
        text_of(&renderer["thumbnailText"]),
    ]
    .into_iter()
    .map(normalize_count_text)
    .find(|s| !s.is_empty())
    .unwrap_or_default();
    if video_count.is_empty()
        && let Some(overlays) = renderer["thumbnailOverlays"].as_array()
    {
        for ov in overlays {
            let txt = text_of(&ov["thumbnailOverlayBottomPanelRenderer"]["text"])
                .if_empty_or(|| text_of(&ov["thumbnailOverlaySidePanelRenderer"]["text"]));
            let norm = normalize_count_text(txt);
            if !norm.is_empty() {
                video_count = norm;
                break;
            }
        }
    }
    if video_count.is_empty()
        && let Some(n) = renderer["videoCount"]
            .as_u64()
            .or_else(|| renderer["videoCount"].as_str().and_then(|s| s.parse().ok()))
    {
        video_count = if n == 1 {
            "1 video".to_owned()
        } else {
            format!("{n} videos")
        };
    }

    let thumb_sources = renderer
        .pointer("/thumbnail/thumbnails")
        .or_else(|| renderer.pointer("/thumbnails/0/thumbnails"))
        .or_else(|| {
            renderer
                .pointer("/thumbnailRenderer/playlistVideoThumbnailRenderer/thumbnail/thumbnails")
        })
        .or_else(|| {
            renderer
                .pointer("/thumbnailRenderer/playlistCustomThumbnailRenderer/thumbnail/thumbnails")
        })
        .and_then(Value::as_array);
    let thumb_url = pick_link_thumb(thumb_sources);
    (owner, video_count, thumb_url)
}

fn lockup_link_meta(renderer: &Value) -> (String, String, String) {
    let thumb_sources = renderer
        .pointer("/contentImage/collectionThumbnailViewModel/primaryThumbnail/thumbnailViewModel/image/sources")
        .or_else(|| renderer.pointer("/contentImage/thumbnailViewModel/image/sources"))
        .and_then(Value::as_array);
    let thumb_url = pick_link_thumb(thumb_sources);

    let mut video_count = renderer
        .pointer("/contentImage/collectionThumbnailViewModel/primaryThumbnail/thumbnailViewModel/overlays")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find_map(|o| {
            o.pointer("/thumbnailOverlayBadgeViewModel/thumbnailBadges")
                .and_then(Value::as_array)?
                .iter()
                .find_map(|b| {
                    let s = normalize_count_text(text_of(&b["thumbnailBadgeViewModel"]["text"]));
                    (!s.is_empty()).then_some(s)
                })
        })
        .unwrap_or_default();
    if video_count.is_empty() {
        video_count = renderer
            .pointer("/contentImage/thumbnailViewModel/overlays")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find_map(|o| {
                o.pointer("/thumbnailBottomOverlayViewModel/badges")
                    .and_then(Value::as_array)?
                    .iter()
                    .find_map(|b| {
                        let s =
                            normalize_count_text(text_of(&b["thumbnailBadgeViewModel"]["text"]));
                        (!s.is_empty()).then_some(s)
                    })
            })
            .unwrap_or_default();
    }

    let owner = renderer
        .pointer("/metadata/lockupMetadataViewModel/metadata/contentMetadataViewModel/metadataRows")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|row| row["metadataParts"].as_array().into_iter().flatten())
        .map(|part| text_of(&part["text"]).trim().to_owned())
        .find(|s| {
            let lower = s.to_ascii_lowercase();
            !s.is_empty()
                && !matches!(
                    lower.as_str(),
                    "playlist"
                        | "course"
                        | "podcast"
                        | "mix"
                        | "view full playlist"
                        | "view full course"
                        | "view full podcast"
                )
                && !lower.starts_with("updated ")
        })
        .unwrap_or_default();

    (owner, video_count, thumb_url)
}

/// Validates and assembles a discovery link exactly like the legacy `insert_link` path
/// (channel/playlist id shape, non-empty title) without pushing it anywhere.
fn build_link(
    id: &str,
    title: String,
    is_channel: bool,
    owner: String,
    video_count: String,
    thumb_url: String,
) -> Option<DiscoveryLink> {
    let target = if is_channel && is_channel_id(id) {
        RemoteTarget::Channel(id.to_owned())
    } else if !is_channel && is_playlist_id(id) {
        RemoteTarget::Playlist(id.to_owned())
    } else {
        return None;
    };
    (!title.is_empty()).then_some(DiscoveryLink {
        title,
        target,
        owner,
        video_count,
        thumb_url,
    })
}

fn insert_link(
    page: &mut BrowsePage,
    id: &str,
    title: String,
    is_channel: bool,
    owner: String,
    video_count: String,
    thumb_url: String,
) {
    if let Some(link) = build_link(id, title, is_channel, owner, video_count, thumb_url)
        && page.links.len() < 100
        && !page
            .links
            .iter()
            .any(|existing| existing.target == link.target)
    {
        page.links.push(link);
    }
}

/// FP4.5D.6B.1 / FP4.5D.11A.1: single document-order walk producing the typed
/// ordered mixed-content entries. Mirrors the renderer set handled by
/// `collect_cards` and `collect_links` (reusing `parse_video_renderer`,
/// `parse_lockup`, `playlist_link_meta`, `lockup_link_meta` and `build_link`), so
/// every entry keeps its genuine parsed metadata; explicit shelves
/// (reelShelfRenderer / gridShelfViewModel / shelfRenderer / richShelfRenderer)
/// become typed shelf entries whose leaf items keep their own order, and unknown
/// renderers are skipped honestly.
pub(super) fn collect_feed_entries(
    value: &Value,
    out: &mut Vec<FeedEntry>,
    seen: &mut HashSet<String>,
) {
    if out.len() >= MAX_BROWSE_ITEMS {
        return;
    }
    let mut push_video = |card: Option<VideoCard>, out: &mut Vec<FeedEntry>| {
        if let Some(card) = card
            && out.len() < MAX_BROWSE_ITEMS
            && seen.insert(format!("v:{}", card.id))
        {
            out.push(FeedEntry::from_card(card));
        }
    };
    match value {
        Value::Object(map) => {
            if let Some(vr) = map
                .get("videoRenderer")
                .or_else(|| map.get("gridVideoRenderer"))
                .or_else(|| map.get("videoCardRenderer"))
                .or_else(|| map.get("compactVideoRenderer"))
                .or_else(|| map.get("playlistVideoRenderer"))
            {
                push_video(parse_video_renderer(vr, false), out);
                return;
            }
            if let Some(lv) = map.get("lockupViewModel") {
                if matches!(
                    lv["contentType"].as_str(),
                    Some("LOCKUP_CONTENT_TYPE_PLAYLIST" | "LOCKUP_CONTENT_TYPE_MIX")
                ) {
                    if let Some(id) = lv["contentId"].as_str() {
                        let (owner, video_count, thumb_url) = lockup_link_meta(lv);
                        if let Some(link) = build_link(
                            id,
                            text_of(&lv["metadata"]["lockupMetadataViewModel"]["title"]),
                            false,
                            owner,
                            video_count,
                            thumb_url,
                        ) && out.len() < MAX_BROWSE_ITEMS
                            && seen.insert(format!("p:{id}"))
                        {
                            // Structural classification: a MIX lockup (or an RD…
                            // auto-generated id) is a Mix, never a user playlist.
                            let is_mix = lv["contentType"].as_str()
                                == Some("LOCKUP_CONTENT_TYPE_MIX")
                                || id.starts_with("RD");
                            out.push(if is_mix {
                                FeedEntry::Mix(link)
                            } else {
                                FeedEntry::Playlist(link)
                            });
                        }
                    }
                } else {
                    // Video (or unclassified) lockups: parse_lockup rejects non-video kinds.
                    push_video(parse_lockup(lv), out);
                }
                return;
            }
            if let Some(short) = map.get("shortsLockupViewModel") {
                push_video(short_card(short), out);
                return;
            }
            // Legacy shorts row item (older shelves / channel layouts).
            if let Some(reel) = map.get("reelItemRenderer") {
                push_video(reel_card(reel), out);
                return;
            }
            // Explicit Shorts shelf: reelShelfRenderer (watch related / search).
            if map.contains_key("reelShelfRenderer") {
                if let Some(shelf) = shorts_shelf(
                    text_of(&map["reelShelfRenderer"]["title"]),
                    &map["reelShelfRenderer"]["items"],
                ) && out.len() < MAX_BROWSE_ITEMS
                    && seen.insert(shelf.dedup_key())
                {
                    out.push(FeedEntry::ShortsShelf(shelf));
                }
                return;
            }
            if let Some(grid) = map.get("gridShelfViewModel") {
                let title = text_of(&grid["header"]["sectionHeaderViewModel"]["headline"]);
                push_titled_shelf(&title, &grid["contents"], out, seen);
                return;
            }
            if let Some(shelf) = map.get("shelfRenderer") {
                let title = text_of(&shelf["title"]);
                let items = shelf["content"]["horizontalListRenderer"]["items"]
                    .as_array()
                    .cloned()
                    .map(Value::Array)
                    .unwrap_or_else(|| shelf["content"].clone());
                push_titled_shelf(&title, &items, out, seen);
                return;
            }
            // Home rich sections (richSectionRenderer -> richShelfRenderer).
            if let Some(rich) = map.get("richShelfRenderer") {
                let title = text_of(&rich["title"]);
                let items: Vec<Value> = rich["contents"]
                    .as_array()
                    .map(|slots| {
                        slots
                            .iter()
                            .map(|slot| slot["richItemRenderer"]["content"].clone())
                            .collect()
                    })
                    .unwrap_or_default();
                push_titled_shelf(&title, &Value::Array(items), out, seen);
                return;
            }
            if let Some(r) = map
                .get("channelRenderer")
                .or_else(|| map.get("gridChannelRenderer"))
            {
                if let Some(id) = r["channelId"].as_str() {
                    let (owner, video_count, thumb_url) = channel_link_meta(r);
                    let link = build_link(
                        id,
                        text_of(&r["title"]),
                        true,
                        owner,
                        video_count,
                        thumb_url,
                    );
                    if let Some(link) = link
                        && out.len() < MAX_BROWSE_ITEMS
                        && seen.insert(format!("c:{id}"))
                    {
                        out.push(FeedEntry::Channel(link));
                    }
                }
                return;
            }
            if let Some(r) = map
                .get("playlistRenderer")
                .or_else(|| map.get("gridPlaylistRenderer"))
                .or_else(|| map.get("compactPlaylistRenderer"))
            {
                if let Some(id) = r["playlistId"].as_str() {
                    let (owner, video_count, thumb_url) = playlist_link_meta(r);
                    if let Some(link) = build_link(
                        id,
                        text_of(&r["title"]),
                        false,
                        owner,
                        video_count,
                        thumb_url,
                    ) && out.len() < MAX_BROWSE_ITEMS
                        && seen.insert(format!("p:{id}"))
                    {
                        // RD… ids are auto-generated radio/mix playlists (structural,
                        // never title-based).
                        out.push(if id.starts_with("RD") {
                            FeedEntry::Mix(link)
                        } else {
                            FeedEntry::Playlist(link)
                        });
                    }
                }
                return;
            }
            if let Some(r) = map
                .get("radioRenderer")
                .or_else(|| map.get("compactRadioRenderer"))
                .or_else(|| map.get("gridMixRenderer"))
                .or_else(|| map.get("mixRenderer"))
            {
                if let Some(id) = r["playlistId"].as_str() {
                    let (owner, video_count, thumb_url) = playlist_link_meta(r);
                    if let Some(link) = build_link(
                        id,
                        text_of(&r["title"]),
                        false,
                        owner,
                        video_count,
                        thumb_url,
                    ) && out.len() < MAX_BROWSE_ITEMS
                        && seen.insert(format!("p:{id}"))
                    {
                        out.push(FeedEntry::Mix(link));
                    }
                }
                return;
            }
            for child in map.values() {
                collect_feed_entries(child, out, seen);
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_feed_entries(child, out, seen);
            }
        }
        _ => {}
    }
}

/// A `shortsLockupViewModel` parsed into a Short video card (renderer-classified).
fn short_card(short: &Value) -> Option<VideoCard> {
    let id = short
        .pointer("/onTap/innertubeCommand/reelWatchEndpoint/videoId")
        .and_then(Value::as_str)
        .filter(|id| is_video_id(id))?;
    Some(VideoCard {
        id: id.to_owned(),
        title: text_of(&short["overlayMetadata"]["primaryText"]),
        channel: String::new(),
        channel_id: String::new(),
        channel_avatar: String::new(),
        meta: text_of(&short["overlayMetadata"]["secondaryText"]),
        duration: String::new(),
        thumbnail_url: pick_shorts_thumbnail(short["thumbnail"]["sources"].as_array(), id),
        is_short: true,
        is_live: false,
        is_upcoming: false,
        unavailable: false,
        set_video_id: None,
    })
}

/// A legacy `reelItemRenderer` parsed into a Short video card.
fn reel_card(reel: &Value) -> Option<VideoCard> {
    let id = reel["videoId"].as_str().filter(|id| is_video_id(id))?;
    Some(VideoCard {
        id: id.to_owned(),
        title: text_of(&reel["headline"]),
        channel: String::new(),
        channel_id: String::new(),
        channel_avatar: String::new(),
        meta: text_of(&reel["viewCountText"]),
        duration: String::new(),
        thumbnail_url: pick_shorts_thumbnail(reel["thumbnail"]["thumbnails"].as_array(), id),
        is_short: true,
        is_live: false,
        is_upcoming: false,
        unavailable: false,
        set_video_id: None,
    })
}

/// Builds an explicit Shorts shelf from a titled shorts container's items. Returns
/// `None` when no item parses — an honest fallback for unsupported renderers.
fn shorts_shelf(title: String, items: &Value) -> Option<ShortsShelf> {
    let mut videos = Vec::new();
    let mut seen = HashSet::new();
    walk_short_items(items, &mut videos, &mut seen);
    if videos.is_empty() {
        return None;
    }
    Some(ShortsShelf { title, videos })
}

/// Collects shorts (shortsLockupViewModel / reelItemRenderer) from a shelf's items,
/// de-duplicated by video id in first-seen order.
fn walk_short_items(value: &Value, out: &mut Vec<VideoCard>, seen: &mut HashSet<String>) {
    match value {
        Value::Object(map) => {
            if let Some(short) = map.get("shortsLockupViewModel") {
                if let Some(card) = short_card(short)
                    && seen.insert(card.id.clone())
                {
                    out.push(card);
                }
                return;
            }
            if let Some(reel) = map.get("reelItemRenderer") {
                if let Some(card) = reel_card(reel)
                    && seen.insert(card.id.clone())
                {
                    out.push(card);
                }
                return;
            }
            for child in map.values() {
                walk_short_items(child, out, seen);
            }
        }
        Value::Array(items) => {
            for child in items {
                walk_short_items(child, out, seen);
            }
        }
        _ => {}
    }
}

/// Classifies a titled shelf: all-shorts containers become a typed `ShortsShelf`,
/// anything else becomes a generic `Shelf` whose leaf entries keep their own order
/// (mixed/unsupported shelves never fabricate content; empty shelves are dropped).
fn push_titled_shelf(
    title: &str,
    items: &Value,
    out: &mut Vec<FeedEntry>,
    seen: &mut HashSet<String>,
) {
    if out.len() >= MAX_BROWSE_ITEMS {
        return;
    }
    let mut shelf_seen = HashSet::new();
    let mut leaves = Vec::new();
    collect_feed_entries(items, &mut leaves, &mut shelf_seen);
    if leaves.is_empty() {
        return;
    }
    if leaves
        .iter()
        .all(|entry| matches!(entry, FeedEntry::Short(_)))
    {
        let mut videos = Vec::new();
        for entry in leaves {
            if let FeedEntry::Short(card) = entry {
                videos.push(card);
            }
        }
        let shelf = ShortsShelf {
            title: title.to_owned(),
            videos,
        };
        if seen.insert(shelf.dedup_key()) {
            out.push(FeedEntry::ShortsShelf(shelf));
        }
    } else {
        let shelf = FeedShelf {
            title: title.to_owned(),
            entries: leaves,
        };
        if seen.insert(shelf.dedup_key()) {
            out.push(FeedEntry::Shelf(shelf));
        }
    }
}

impl ShortsShelf {
    fn dedup_key(&self) -> String {
        match self.videos.first() {
            Some(first) => format!("s:{}", first.id),
            None => format!("s:{}", self.title),
        }
    }
}

impl FeedShelf {
    fn dedup_key(&self) -> String {
        match self.entries.first() {
            Some(first) => format!("h:{}", first.dedup_key()),
            None => format!("h:{}", self.title),
        }
    }
}

/// FP4.5D.11A.1: expands the typed ordered entries into a flat leaf list (shelves
/// expanded to their contents in order) — used for the legacy video projections and
/// the unchanged Search UI's flat rows so they keep matching the pre-mixed-content
/// flatten exactly.
pub fn flatten_feed_entries(entries: &[FeedEntry]) -> Vec<FeedEntry> {
    fn push_flat(entry: &FeedEntry, out: &mut Vec<FeedEntry>) {
        match entry {
            FeedEntry::ShortsShelf(shelf) => {
                for card in &shelf.videos {
                    out.push(FeedEntry::Short(card.clone()));
                }
            }
            FeedEntry::Shelf(shelf) => {
                for leaf in &shelf.entries {
                    push_flat(leaf, out);
                }
            }
            other => out.push(other.clone()),
        }
    }
    let mut flat = Vec::with_capacity(entries.len());
    for entry in entries {
        push_flat(entry, &mut flat);
    }
    flat
}

/// FP4.5D.11A.1: bounded document-order walk for the Watch page's related
/// recommendations (same typed mixed-content walk as the browse feeds, capped like
/// the legacy `related` list).
pub(super) fn collect_related_entries(value: &Value, limit: usize) -> Vec<FeedEntry> {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    collect_feed_entries_bounded(value, &mut entries, &mut seen, limit);
    entries
}

fn collect_feed_entries_bounded(
    value: &Value,
    out: &mut Vec<FeedEntry>,
    seen: &mut HashSet<String>,
    limit: usize,
) {
    if out.len() >= limit {
        return;
    }
    collect_feed_entries(value, out, seen);
    out.truncate(limit);
}

fn collect_links(value: &Value, page: &mut BrowsePage) {
    match value {
        Value::Object(map) => {
            for (key, renderer) in map {
                match key.as_str() {
                    "channelRenderer" | "gridChannelRenderer" => {
                        if let Some(id) = renderer["channelId"].as_str() {
                            let (owner, video_count, thumb_url) = channel_link_meta(renderer);
                            insert_link(
                                page,
                                id,
                                text_of(&renderer["title"]),
                                true,
                                owner,
                                video_count,
                                thumb_url,
                            );
                        }
                    }
                    "playlistRenderer"
                    | "gridPlaylistRenderer"
                    | "compactPlaylistRenderer"
                    | "compactRadioRenderer" => {
                        if let Some(id) = renderer["playlistId"].as_str() {
                            let (owner, video_count, thumb_url) = playlist_link_meta(renderer);
                            insert_link(
                                page,
                                id,
                                text_of(&renderer["title"]),
                                false,
                                owner,
                                video_count,
                                thumb_url,
                            );
                        }
                    }
                    "lockupViewModel" => {
                        if let Some(id) = renderer["contentId"].as_str()
                            && matches!(
                                renderer["contentType"].as_str(),
                                Some("LOCKUP_CONTENT_TYPE_PLAYLIST" | "LOCKUP_CONTENT_TYPE_MIX")
                            )
                        {
                            let (owner, video_count, thumb_url) = lockup_link_meta(renderer);
                            insert_link(
                                page,
                                id,
                                text_of(&renderer["metadata"]["lockupMetadataViewModel"]["title"]),
                                false,
                                owner,
                                video_count,
                                thumb_url,
                            );
                        }
                    }
                    _ => collect_links(renderer, page),
                }
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_links(child, page);
            }
        }
        _ => {}
    }
}

fn find_key<'a>(value: &'a Value, target: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map
            .get(target)
            .or_else(|| map.values().find_map(|child| find_key(child, target))),
        Value::Array(items) => items.iter().find_map(|child| find_key(child, target)),
        _ => None,
    }
}

/// Returns the container scoped to the playlist's video entries and pagination token,
/// excluding sibling `sectionListRenderer` recommendation shelves.
pub(super) fn find_playlist_items_container(content: &Value) -> Option<&Value> {
    if let Some(pvlr) = find_key(content, "playlistVideoListRenderer") {
        return Some(pvlr);
    }
    let sections = find_key(content, "sectionListRenderer")?["contents"].as_array()?;
    sections.iter().find_map(|entry| {
        let isr = entry.get("itemSectionRenderer")?;
        let has_video = isr["contents"].as_array()?.iter().any(|item| {
            item.get("playlistVideoRenderer").is_some()
                || item.get("lockupViewModel").is_some_and(|lv| {
                    let kind = lv["contentType"].as_str().unwrap_or_default();
                    kind.is_empty() || kind == "LOCKUP_CONTENT_TYPE_VIDEO"
                })
        });
        has_video.then_some(isr)
    })
}

fn continuation(value: &Value, depth: usize) -> Option<(usize, &str)> {
    fn valid(v: &Value) -> Option<&str> {
        v.as_str().filter(|t| !t.is_empty() && t.len() <= 8192)
    }
    if let Some(token) = value
        .pointer("/continuationItemRenderer/continuationEndpoint/continuationCommand/token")
        .and_then(valid)
        .or_else(|| {
            // Owned/editable signed-in playlist pages wrap the page-2 continuationCommand
            // inside continuationEndpoint.commandExecutorCommand.commands[].
            value
                .pointer(
                    "/continuationItemRenderer/continuationEndpoint/commandExecutorCommand/commands",
                )
                .and_then(Value::as_array)?
                .iter()
                .find_map(|cmd| cmd.pointer("/continuationCommand/token").and_then(valid))
        })
        .or_else(|| {
            value
                .pointer("/continuationItemViewModel/continuationCommand/innertubeCommand/continuationCommand/token")
                .and_then(valid)
        })
        .or_else(|| {
            value
                .pointer("/nextContinuationData/continuation")
                .and_then(valid)
        })
    {
        return Some((depth, token));
    }
    match value {
        Value::Object(map) => map
            .values()
            .filter_map(|v| continuation(v, depth + 1))
            .min_by_key(|p| p.0),
        Value::Array(items) => items
            .iter()
            .filter_map(|v| continuation(v, depth + 1))
            .min_by_key(|p| p.0),
        _ => None,
    }
}

fn search_groups(response: &Value) -> Vec<SearchGroup> {
    fn find_dialog(value: &Value) -> Option<&Value> {
        match value {
            Value::Object(map) => map
                .get("searchFilterOptionsDialogRenderer")
                .or_else(|| map.values().find_map(find_dialog)),
            Value::Array(list) => list.iter().find_map(find_dialog),
            _ => None,
        }
    }
    find_dialog(response)
        .and_then(|dialog| dialog["groups"].as_array())
        .into_iter()
        .flatten()
        .take(8)
        .filter_map(|group| {
            let group = &group["searchFilterGroupRenderer"];
            let title = text_of(&group["title"]);
            let options = group["filters"]
                .as_array()?
                .iter()
                .take(16)
                .filter_map(|filter| {
                    let filter = &filter["searchFilterRenderer"];
                    let title = text_of(&filter["label"]);
                    let endpoint = filter.pointer("/navigationEndpoint/searchEndpoint")?;
                    if title.is_empty()
                        || filter["status"].as_str() == Some("FILTER_STATUS_DISABLED")
                    {
                        return None;
                    }
                    let params = endpoint["params"]
                        .as_str()
                        .filter(|params| params.len() <= 1024)
                        .map(str::to_owned);
                    Some(SearchOption {
                        title,
                        params,
                        selected: filter["status"].as_str() == Some("FILTER_STATUS_SELECTED"),
                    })
                })
                .collect::<Vec<_>>();
            (!options.is_empty()).then_some(SearchGroup { title, options })
        })
        .collect()
}

fn push_chip_from_endpoint(title: String, ep: &Value, selected: bool, out: &mut Vec<ChipOption>) {
    if title.is_empty() || out.iter().any(|c| c.title == title) {
        return;
    }
    let continuation = ep
        .pointer("/continuationCommand/token")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty() && t.len() <= 8192)
        .map(str::to_owned);
    let browse_params = ep
        .pointer("/browseEndpoint/params")
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty() && p.len() <= 1024)
        .map(str::to_owned);
    let search_params = ep
        .pointer("/searchEndpoint/params")
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty() && p.len() <= 1024)
        .map(str::to_owned);
    if continuation.is_some() || browse_params.is_some() || search_params.is_some() {
        out.push(ChipOption {
            title,
            continuation,
            browse_params,
            search_params,
            selected,
        });
    }
}

fn collect_chips(value: &Value, out: &mut Vec<ChipOption>) {
    if out.len() >= 24 {
        return;
    }
    match value {
        Value::Object(map) => {
            if let Some(bar) = map.get("feedFilterChipBarRenderer")
                && let Some(contents) = bar["contents"].as_array()
            {
                for item in contents.iter().take(24) {
                    let chip = &item["chipCloudChipRenderer"];
                    push_chip_from_endpoint(
                        text_of(&chip["text"]),
                        &chip["navigationEndpoint"],
                        chip["isSelected"].as_bool().unwrap_or(false),
                        out,
                    );
                }
                return;
            }
            if let Some(bar) = map.get("chipBarViewModel")
                && let Some(chips) = bar["chips"].as_array()
            {
                for item in chips.iter().take(24) {
                    let chip = &item["chipViewModel"];
                    let ep = chip
                        .pointer("/tapCommand/innertubeCommand")
                        .unwrap_or(&chip["navigationEndpoint"]);
                    push_chip_from_endpoint(
                        text_of(&chip["text"]),
                        ep,
                        chip["selected"].as_bool().unwrap_or(false),
                        out,
                    );
                }
                return;
            }
            for child in map.values() {
                collect_chips(child, out);
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_chips(child, out);
            }
        }
        _ => {}
    }
}

fn collect_posts(value: &Value, out: &mut Vec<CommunityPost>) {
    if out.len() >= 100 {
        return;
    }
    match value {
        Value::Object(map) => {
            if let Some(bp) = map
                .get("backstagePostRenderer")
                .or_else(|| map.get("sharedPostRenderer"))
            {
                let id = bp["postId"].as_str().unwrap_or_default().to_owned();
                let author = text_of(&bp["authorText"]);
                let published = text_of(&bp["publishedTimeText"]);
                let text = text_of(&bp["contentText"]);
                let likes = text_of(&bp["voteCount"]);
                let reply_count = text_of(
                    &bp["actionButtons"]["commentActionButtonsRenderer"]["replyButton"]["buttonRenderer"]
                        ["text"],
                );
                let author_avatar = bp["authorThumbnail"]["thumbnails"]
                    .as_array()
                    .and_then(|arr| arr.last())
                    .and_then(|t| t["url"].as_str())
                    .and_then(sanitize_image_url)
                    .unwrap_or_default();
                let image_url = bp
                    .pointer("/backstageAttachment/backstageImageRenderer/image/thumbnails")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.last())
                    .and_then(|t| t["url"].as_str())
                    .and_then(sanitize_image_url);
                let poll = &bp["backstageAttachment"]["pollRenderer"];
                let poll_total_votes = text_of(&poll["totalVotes"]);
                let poll_choices: Vec<PollChoice> = poll["choices"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .take(10)
                            .filter_map(|c| {
                                let t = text_of(&c["text"]);
                                (!t.is_empty()).then(|| PollChoice {
                                    text: t,
                                    votes: c["voteRatioIfSelected"]
                                        .as_f64()
                                        .map(|r| format!("{:.0}%", r * 100.0))
                                        .unwrap_or_default(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let attached_video = parse_cards(&bp["backstageAttachment"], 1)
                    .into_iter()
                    .next();
                if !text.is_empty()
                    || image_url.is_some()
                    || !poll_choices.is_empty()
                    || attached_video.is_some()
                {
                    out.push(CommunityPost {
                        id,
                        author,
                        author_avatar,
                        published,
                        text,
                        likes,
                        reply_count,
                        image_url,
                        poll_total_votes,
                        poll_choices,
                        attached_video,
                    });
                }
                return;
            }
            for child in map.values() {
                collect_posts(child, out);
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_posts(child, out);
            }
        }
        _ => {}
    }
}

fn clean_channel_external_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Ok(url) = reqwest::Url::parse(trimmed)
        && url.path() == "/redirect"
        && url
            .host_str()
            .is_some_and(|h| h == "www.youtube.com" || h == "youtube.com")
        && let Some((_, target)) = url.query_pairs().find(|(k, _)| k == "q")
    {
        return sanitize_external_https_url(&target);
    }
    if let Some(rest) = trimmed
        .strip_prefix("http://www.youtube.com/")
        .or_else(|| trimmed.strip_prefix("http://youtube.com/"))
    {
        return sanitize_external_https_url(&format!("https://www.youtube.com/{rest}"));
    }
    sanitize_external_https_url(trimmed)
}

fn find_about_panel_token(value: &Value) -> Option<String> {
    fn walk(v: &Value, depth: usize) -> Option<&str> {
        if depth > 24 {
            return None;
        }
        match v {
            Value::Object(map) => {
                if let Some(panel) = map.get("showEngagementPanelEndpoint")
                    && let Some(tok) = panel
                        .pointer(
                            "/engagementPanel/engagementPanelSectionListRenderer/content/sectionListRenderer/contents/0/itemSectionRenderer/contents/0/continuationItemRenderer/continuationEndpoint/continuationCommand/token",
                        )
                        .and_then(Value::as_str)
                        .filter(|t| !t.is_empty() && t.len() <= 8192)
                {
                    return Some(tok);
                }
                map.values().find_map(|c| walk(c, depth + 1))
            }
            Value::Array(items) => items.iter().find_map(|c| walk(c, depth + 1)),
            _ => None,
        }
    }
    walk(value, 0).map(str::to_owned)
}

fn find_channel_about(value: &Value) -> Option<ChannelAbout> {
    fn walk(v: &Value) -> Option<&Value> {
        match v {
            Value::Object(map) => map
                .get("channelAboutFullMetadataRenderer")
                .or_else(|| map.get("aboutChannelViewModel"))
                .or_else(|| map.values().find_map(walk)),
            Value::Array(items) => items.iter().find_map(walk),
            _ => None,
        }
    }
    let about = walk(value)?;
    let external_links = about["primaryLinks"]
        .as_array()
        .or_else(|| about["links"].as_array())
        .map(|arr| {
            arr.iter()
                .take(16)
                .filter_map(|item| {
                    let link = &item["channelExternalLinkViewModel"];
                    let raw_url = link
                        .pointer("/link/commandRuns/0/onTap/innertubeCommand/urlEndpoint/url")
                        .and_then(Value::as_str)
                        .or_else(|| {
                            item.pointer("/navigationEndpoint/urlEndpoint/url")
                                .and_then(Value::as_str)
                        })
                        .or_else(|| link.pointer("/link/content").and_then(Value::as_str))?;
                    let clean_url = clean_channel_external_url(raw_url)?;
                    let title = text_of(&link["title"]).if_empty_or(|| text_of(&item["title"]));
                    Some(ChannelExternalLink {
                        title: if title.is_empty() {
                            clean_url.clone()
                        } else {
                            title
                        },
                        url: clean_url,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let canonical_url = about["canonicalChannelUrl"]
        .as_str()
        .and_then(clean_channel_external_url)
        .unwrap_or_default();
    Some(ChannelAbout {
        country: text_of(&about["country"]),
        joined: text_of(&about["joinedDateText"]),
        total_views: text_of(&about["viewCountText"]),
        video_count: text_of(&about["videoCountText"]),
        subscriber_count: text_of(&about["subscriberCountText"]),
        phone_verified: text_of(&about["phoneVerifiedLabel"]),
        display_url: text_of(&about["displayCanonicalChannelUrl"]),
        canonical_url,
        external_links,
    })
}

trait StrFallback {
    fn if_empty_or(self, f: impl FnOnce() -> String) -> String;
}

impl StrFallback for String {
    fn if_empty_or(self, f: impl FnOnce() -> String) -> String {
        if self.trim().is_empty() { f() } else { self }
    }
}

pub(super) fn continuation_token(value: &Value) -> Option<String> {
    continuation(value, 0).map(|(_, token)| token.to_owned())
}

fn parse_page(response: &Value, channel_id: Option<&str>) -> BrowsePage {
    parse_page_with_mode(response, channel_id, false, false)
}

/// FP4.5D.6B.1: search responses parse the typed ordered entries (authoritative) and derive
/// the legacy `videos`/`links` lists as order-preserving projections of it.
fn parse_search_page(response: &Value) -> BrowsePage {
    parse_page_with_mode(response, None, false, true)
}

fn parse_page_with_mode(
    response: &Value,
    channel_id: Option<&str>,
    allow_unavailable: bool,
    is_search: bool,
) -> BrowsePage {
    let tabs = response
        .pointer("/contents/twoColumnBrowseResultsRenderer/tabs")
        .and_then(Value::as_array);
    let active_content = tabs.and_then(|tabs| {
        tabs.iter().find_map(|tab| {
            let tab = &tab["tabRenderer"];
            (tab["selected"].as_bool() == Some(true))
                .then(|| tab.get("content"))
                .flatten()
        })
    });
    let search = response.pointer("/contents/twoColumnSearchResultsRenderer/primaryContents");
    let content = active_content.or(search).unwrap_or(response);
    let metadata = &response["metadata"];
    let channel = &metadata["channelMetadataRenderer"];
    let playlist = &metadata["playlistMetadataRenderer"];
    let legacy_header = &response["header"]["c4TabbedHeaderRenderer"];
    let page_hdr = &response["header"]["pageHeaderRenderer"]["content"]["pageHeaderViewModel"];
    let playlist_header = &response["header"]["playlistHeaderRenderer"];
    let header_handle = text_of(&legacy_header["channelHandleText"]);
    let handle = channel["vanityChannelUrl"]
        .as_str()
        .and_then(|u| u.rsplit('/').next())
        .filter(|h| h.starts_with('@'))
        .map(str::to_owned)
        .or_else(|| header_handle.starts_with('@').then_some(header_handle))
        .unwrap_or_default();
    let verified = legacy_header["badges"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|b| {
            let r = &b["metadataBadgeRenderer"];
            r["style"].as_str().is_some_and(|s| s.contains("VERIFIED"))
                || r["tooltip"]
                    .as_str()
                    .is_some_and(|t| t.eq_ignore_ascii_case("Verified"))
        })
        || page_hdr
            .pointer("/title/dynamicTextViewModel/text/attachmentRuns")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|run| {
                run.pointer("/element/type/imageType/image/sources/0/clientResource/imageName")
                    .and_then(Value::as_str)
                    == Some("CHECK_CIRCLE_FILLED")
            });
    let banner = legacy_header["banner"]["thumbnails"]
        .as_array()
        .and_then(|arr| arr.last())
        .and_then(|t| t["url"].as_str())
        .or_else(|| {
            page_hdr
                .pointer("/banner/imageBannerViewModel/image/sources")
                .and_then(Value::as_array)
                .and_then(|arr| arr.last())
                .and_then(|t| t["url"].as_str())
        })
        .and_then(sanitize_image_url);
    let artwork = channel
        .pointer("/avatar/thumbnails/0/url")
        .or_else(|| {
            page_hdr.pointer(
                "/image/decoratedAvatarViewModel/avatar/avatarViewModel/image/sources/0/url",
            )
        })
        .or_else(|| {
            playlist_header.pointer(
                "/playlistHeaderBanner/heroPlaylistThumbnailRenderer/thumbnail/thumbnails/0/url",
            )
        })
        .and_then(Value::as_str)
        .and_then(sanitize_image_url);
    // Scope playlist videos and pagination token to the playlist items container so sibling
    // `sectionListRenderer` recommendation shelves (which sit at a shallower JSON depth than
    // `itemSectionRenderer.contents[100]`) do not hijack `continuation_token` after 100 videos.
    let playlist_scope = allow_unavailable
        .then(|| find_playlist_items_container(content))
        .flatten();
    // FP4.5D.6B.1 / FP4.5D.11A.1: every feed walks the active content container once
    // and keeps the typed ordered mixed-content entries (videos, live, shorts, shelves,
    // playlists, mixes, channels) in exact upstream order; the legacy videos/links
    // lists remain order-preserving projections of that walk (never rebuilt by
    // concatenation).
    let mut feed_entries = Vec::new();
    {
        let mut entry_seen = HashSet::new();
        collect_feed_entries(content, &mut feed_entries, &mut entry_seen);
    }
    let videos = if is_search {
        flatten_feed_entries(&feed_entries)
            .iter()
            .filter_map(FeedEntry::video_card)
            .cloned()
            .collect()
    } else if allow_unavailable {
        parse_playlist_cards(playlist_scope.unwrap_or(content), MAX_BROWSE_ITEMS)
    } else {
        parse_cards(content, MAX_BROWSE_ITEMS)
    };
    let mut topic_chips = Vec::new();
    collect_chips(content, &mut topic_chips);
    if topic_chips.is_empty() {
        collect_chips(&response["header"], &mut topic_chips);
    }
    let mut posts = Vec::new();
    collect_posts(content, &mut posts);
    let about = find_channel_about(content).or_else(|| find_channel_about(response));
    let mut page = BrowsePage {
        videos,
        // FP4.6C: authenticated account subscription state for the browsed channel
        // (`None` when the response was answered signed-out or carries no state).
        account_subscribed: channel_id
            .and_then(|id| super::account_subs::channel_subscription(response, id)),
        continuation: continuation_token(playlist_scope.unwrap_or(content)),
        title: channel["title"]
            .as_str()
            .or(playlist["title"].as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| text_of(&page_hdr["title"]["dynamicTextViewModel"]["text"])),
        description: channel["description"]
            .as_str()
            .or(playlist["description"].as_str())
            .unwrap_or_default()
            .to_owned(),
        channel_id: channel_id.map(str::to_owned),
        handle,
        verified,
        privacy: text_of(&playlist_header["privacy"]).if_empty_or(|| {
            playlist_header["privacyBadge"]["privacyBadgeRenderer"]["tooltip"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        }),
        artwork,
        banner,
        byline: if channel_id.is_some() {
            text_of(&legacy_header["subscriberCountText"])
                .if_empty_or(|| text_of(&page_hdr["metadata"]["contentMetadataViewModel"]["metadataRows"][1]["metadataParts"][0]["text"]))
        } else {
            text_of(&playlist_header["ownerText"])
        },
        search_groups: if search.is_some() {
            search_groups(response)
        } else {
            Vec::new()
        },
        topic_chips,
        posts,
        about,
        ..BrowsePage::default()
    };
    // FP4.5D.11A.1: the typed ordered entries are authoritative for every route.
    page.entries = feed_entries;
    // Account playlist management: the playlist detail page states whether the
    // signed-in account may edit this playlist (`playlistVideoListRenderer
    // .isEditable`, the same flag the maintained YouTube.js client's
    // `PlaylistVideoList` parser reads). Only the classic playlist layout
    // ships it; the lockup layout leaves it unknown (`None`) and upstream
    // stays the authority on the mutation.
    if allow_unavailable {
        page.editable = playlist_scope
            .and_then(|scope| scope.get("isEditable"))
            .and_then(Value::as_bool);
    }
    if is_search {
        // Legacy projection so the unchanged Search UI keeps rendering the collapsed
        // channel/playlist list exactly as `collect_links` did (first 100, document order).
        page.links = page
            .entries
            .iter()
            .filter_map(FeedEntry::link)
            .take(100)
            .cloned()
            .collect();
    } else {
        collect_links(content, &mut page);
    }
    // WIN-FP2-001: the live playlist layout no longer ships `playlistVideoListRenderer`, and
    // YouTube still appends a trailing continuation item to complete finite playlists. When the
    // header's advertised total is already covered by the parsed items, drop the token so Load
    // More is not offered; pages below the advertised total (100 -> 200 -> 300) keep paginating.
    // The same advertised total is surfaced on the page as the authoritative count (never
    // calculated from the partially loaded rows).
    if allow_unavailable {
        page.advertised_count = playlist_header_video_count(playlist_header);
        if let Some(total) = page.advertised_count
            && page.videos.len() >= total
        {
            page.continuation = None;
        }
    }
    if let Some(id) = channel_id
        && let Some(tabs) = tabs
    {
        for value in tabs {
            if let Some(exp) = value.get("expandableTabRenderer")
                && let Some(params) = exp
                    .pointer("/endpoint/browseEndpoint/params")
                    .and_then(Value::as_str)
                    .filter(|p| !p.is_empty() && p.len() <= 1024)
            {
                page.channel_search_params = Some(params.to_owned());
                continue;
            }
            let tab = &value["tabRenderer"];
            let endpoint = &tab["endpoint"]["browseEndpoint"];
            let Some(title) = tab["title"].as_str() else {
                continue;
            };
            let selected = tab["selected"].as_bool().unwrap_or(false);
            if endpoint["browseId"].as_str() != Some(id) && !selected {
                continue;
            }
            page.tabs.push(ChannelTab {
                title: title.to_owned(),
                params: endpoint["params"]
                    .as_str()
                    .filter(|p| p.len() <= 1024)
                    .map(str::to_owned),
                selected,
            });
        }
    }
    page
}

/// Classifies a continuation response into a page. Returns `None` when the payload is neither an
/// action array, a `continuationContents` object, nor a valid terminal response, so the caller
/// can surface a parse error.
fn parse_continuation_response(response: &Value, endpoint: &'static str) -> Option<BrowsePage> {
    let actions = [
        "onResponseReceivedActions",
        "onResponseReceivedEndpoints",
        "onResponseReceivedCommands",
    ];
    let mut saw_action_array = false;
    let mut merged_items = Vec::new();
    for key in actions {
        if let Some(arr) = response[key].as_array() {
            saw_action_array = true;
            for value in arr {
                let items = value
                    .pointer("/appendContinuationItemsAction/continuationItems")
                    .or_else(|| value.pointer("/reloadContinuationItemsCommand/continuationItems"));
                if let Some(list) = items.and_then(Value::as_array) {
                    merged_items.extend(list.iter().cloned());
                }
            }
        }
    }
    if !merged_items.is_empty() {
        return Some(parse_page_with_mode(
            &Value::Array(merged_items),
            None,
            endpoint == "browse",
            endpoint == "search",
        ));
    }
    if saw_action_array {
        return Some(BrowsePage::default());
    }
    let contents = &response["continuationContents"];
    if contents.is_object() {
        return Some(parse_page_with_mode(
            contents,
            None,
            endpoint == "browse",
            endpoint == "search",
        ));
    }
    // WIN-FP2-001: complete finite playlists still advertise a trailing continuation token, and
    // following it returns a valid InnerTube response with no continuation payload at all. Treat
    // that as a terminal page so Load More ends pagination instead of erroring.
    if response.get("responseContext").is_some() {
        return Some(BrowsePage::default());
    }
    None
}

/// Parses a leading plain count out of a genuine upstream count text
/// ("16 videos", "1,234 videos") — the shared authority behind both the
/// playlist header's advertised total and the aggregation rows' counts.
/// Public for the account library's convergence refresh (same module
/// family, same genuine count texts).
pub(crate) fn parse_count_text_of(raw: &str) -> Option<usize> {
    parse_count_text(raw)
}

fn parse_count_text(raw: &str) -> Option<usize> {
    let trimmed = raw.trim();
    let digits: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',')
        .collect();
    let cleaned = digits.trim_matches(',');
    if cleaned.is_empty() {
        return None;
    }
    // Only a plain plural ("16 videos", "1,234 videos") is a parseable
    // total; a formatted text ("1.2K videos") stays unknown — never a
    // fabricated match for the convergence.
    let rest = trimmed[digits.len()..].trim_start();
    if !rest.is_empty() && !rest.to_ascii_lowercase().starts_with("video") {
        return None;
    }
    cleaned
        .replace(',', "")
        .parse::<usize>()
        .ok()
        .filter(|n| *n > 0)
}

/// Advertised item total from the playlist header (`numVideosText`, e.g. "16 videos"), used to
/// suppress false continuations on complete finite playlists (WIN-FP2-001) and as the
/// authoritative count surfaced for display.
fn playlist_header_video_count(playlist_header: &Value) -> Option<usize> {
    parse_count_text(&text_of(&playlist_header["numVideosText"]))
}

impl InnerTubeSession {
    pub async fn discover_feed(
        &self,
        id: &str,
        params: Option<&str>,
    ) -> Result<BrowsePage, AppError> {
        let mut body = json!({"browseId": id});
        if let Some(params) = params {
            body["params"] = json!(params);
        }
        let response = self.post_web("browse", body).await?;
        let is_channel = is_channel_id(id);
        let mut page = parse_page_with_mode(
            &response,
            is_channel.then_some(id),
            id.starts_with("VL"),
            false,
        );
        // Modern YouTube channel pages defer `aboutChannelViewModel` to an engagement-panel
        // continuation token. Return the channel immediately and let the app fetch About
        // softly in the background instead of blocking every load/tab switch on a second RTT.
        if is_channel && page.about.is_none() {
            page.about_token = find_about_panel_token(&response);
        }
        Ok(page)
    }

    pub async fn fetch_channel_about(&self, token: &str) -> Result<Option<ChannelAbout>, AppError> {
        let about_resp = self
            .post_web("browse", json!({"continuation": token}))
            .await?;
        Ok(find_channel_about(&about_resp))
    }

    pub async fn discover_channel_search(
        &self,
        channel_id: &str,
        params: Option<&str>,
        query: &str,
    ) -> Result<BrowsePage, AppError> {
        if !is_channel_id(channel_id) {
            return Err(AppError::Parse("invalid channel ID for search".into()));
        }
        let mut body = json!({
            "browseId": channel_id,
            "query": query.trim(),
        });
        if let Some(p) = params {
            body["params"] = json!(p);
        }
        let response = self.post_web("browse", body).await?;
        Ok(parse_page(&response, Some(channel_id)))
    }

    pub async fn discover_search(
        &self,
        query: &str,
        filter: SearchFilter,
        params: Option<&str>,
    ) -> Result<BrowsePage, AppError> {
        let mut body = json!({"query": query});
        if let Some(params) = params.or_else(|| filter.params()) {
            body["params"] = json!(params);
        }
        let response = self.post_web("search", body).await?;
        Ok(parse_search_page(&response))
    }

    pub async fn discover_remote(
        &self,
        target: &RemoteTarget,
        params: Option<&str>,
    ) -> Result<BrowsePage, AppError> {
        let id = match target {
            RemoteTarget::Channel(id)
                if id.starts_with('@') || id.starts_with("c/") || id.starts_with("user/") =>
            {
                let response = self
                    .post_web("navigation/resolve_url", json!({"url": target.url()}))
                    .await?;
                response
                    .pointer("/endpoint/browseEndpoint/browseId")
                    .and_then(Value::as_str)
                    .filter(|id| is_channel_id(id))
                    .ok_or_else(|| AppError::Unavailable("channel could not be resolved".into()))?
                    .to_owned()
            }
            RemoteTarget::Channel(id) if is_channel_id(id) => id.clone(),
            RemoteTarget::Playlist(id) if is_playlist_id(id) => format!("VL{id}"),
            _ => return Err(AppError::Parse("invalid YouTube browse target".into())),
        };
        let page = self.discover_feed(&id, params).await?;
        if page.title.is_empty()
            && page.videos.is_empty()
            && page.links.is_empty()
            && page.posts.is_empty()
            && page.tabs.is_empty()
        {
            return Err(AppError::Unavailable(
                "this YouTube page could not be read".into(),
            ));
        }
        Ok(page)
    }

    pub async fn discover_next(&self, search: bool, token: &str) -> Result<BrowsePage, AppError> {
        let endpoint = if search { "search" } else { "browse" };
        self.discover_continuation(endpoint, token).await
    }

    pub async fn discover_related(&self, token: &str) -> Result<BrowsePage, AppError> {
        self.discover_continuation("next", token).await
    }

    async fn discover_continuation(
        &self,
        endpoint: &'static str,
        token: &str,
    ) -> Result<BrowsePage, AppError> {
        let response = self
            .post_web(endpoint, json!({"continuation": token}))
            .await?;
        parse_continuation_response(&response, endpoint)
            .ok_or_else(|| AppError::Parse("YouTube returned an unrecognized continuation".into()))
    }

    pub async fn collect_remote_playlist(&self, id: String) -> Result<BrowsePage, AppError> {
        let mut playlist = self
            .discover_remote(&RemoteTarget::Playlist(id), None)
            .await?;
        let mut consumed = HashSet::new();
        while let Some(token) = playlist.continuation.take() {
            if playlist.videos.len() >= MAX_BROWSE_ITEMS
                || consumed.len() >= 64
                || !consumed.insert(token.clone())
            {
                return Err(AppError::Unavailable(
                    "playlist exceeded the page limit or repeated a continuation".into(),
                ));
            }
            let page = self.discover_next(false, &token).await?;
            if page.videos.is_empty() {
                break;
            }
            if playlist.videos.len() + page.videos.len() > MAX_BROWSE_ITEMS {
                return Err(AppError::Unavailable(
                    "playlist exceeded the video limit".into(),
                ));
            }
            playlist.videos.extend(page.videos);
            playlist.continuation = page.continuation;
        }
        Ok(playlist)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_page_preserves_exact_upstream_mixed_order_and_metadata() {
        // FP4.5D.6B.1: Video A -> Playlist B -> Video C -> Channel D must stay in exactly
        // that interleaved order, with genuine metadata and consistent projections.
        let page = parse_search_page(&json!({
            "contents": {"twoColumnSearchResultsRenderer": {"primaryContents": [
                {"videoRenderer": {"videoId": "aaaaaaaaaaa", "title": {"simpleText": "Video A"},
                    "ownerText": {"runs": [{"text": "Chan A"}]},
                    "viewCountText": {"simpleText": "1.2M views"},
                    "publishedTimeText": {"simpleText": "2 years ago"}}},
                {"playlistRenderer": {"playlistId": "PLbbbbbbbb1", "title": {"simpleText": "Playlist B"},
                    "videoCountText": {"runs": [{"text": "12 videos"}]},
                    "shortBylineText": {"runs": [{"text": "Owner B"}]},
                    "thumbnail": {"thumbnails": [{"url": "https://i.ytimg.com/vi/a/hqdefault.jpg", "width": 360}]}}},
                {"videoRenderer": {"videoId": "ccccccccccc", "title": {"simpleText": "Video C"}}},
                {"channelRenderer": {"channelId": "UC0123456789012345678901", "title": {"simpleText": "Channel D"}}},
                {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "page-two"}}}}
            ]}}
        }));
        assert_eq!(page.entries.len(), 4);
        assert!(
            matches!(&page.entries[0], FeedEntry::Video(c) if c.id == "aaaaaaaaaaa" && c.channel == "Chan A")
        );
        let FeedEntry::Playlist(playlist) = &page.entries[1] else {
            panic!("second entry must be the playlist");
        };
        assert_eq!(playlist.title, "Playlist B");
        assert_eq!(playlist.owner, "Owner B");
        assert_eq!(playlist.video_count, "12 videos");
        assert_eq!(playlist.thumb_url, "https://i.ytimg.com/vi/a/hqdefault.jpg");
        assert!(matches!(&page.entries[2], FeedEntry::Video(c) if c.id == "ccccccccccc"));
        assert!(matches!(&page.entries[3], FeedEntry::Channel(l) if l.title == "Channel D"));
        // Channel entries keep the legacy honest metadata (nothing fabricated).
        let FeedEntry::Channel(channel) = &page.entries[3] else {
            unreachable!()
        };
        assert!(
            channel.owner.is_empty()
                && channel.video_count.is_empty()
                && channel.thumb_url.is_empty()
        );
        // Legacy projections are order-preserving views of the entries, never concatenations.
        assert_eq!(
            page.videos
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            ["aaaaaaaaaaa", "ccccccccccc"]
        );
        assert_eq!(page.links.len(), 2);
        assert_eq!(page.links[0].title, "Playlist B");
        assert_eq!(page.links[1].title, "Channel D");
        assert_eq!(page.continuation.as_deref(), Some("page-two"));
    }

    #[test]
    fn search_channel_renderer_parses_protocol_relative_avatar_and_metadata() {
        let page = parse_search_page(&json!({
            "contents": {"twoColumnSearchResultsRenderer": {"primaryContents": [
                {"channelRenderer": {
                    "channelId": "UC0123456789012345678901",
                    "title": {"simpleText": "Linus Tech Tips"},
                    "subscriberCountText": {"simpleText": "@LinusTechTips"},
                    "videoCountText": {"simpleText": "17M subscribers"},
                    "thumbnail": {"thumbnails": [
                        {"url": "//yt3.ggpht.com/abc=s88-c-k-c0x00ffffff-no-rj-mo", "width": 88},
                        {"url": "//yt3.ggpht.com/abc=s176-c-k-c0x00ffffff-no-rj-mo", "width": 176}
                    ]}
                }}
            ]}}
        }));
        assert_eq!(page.entries.len(), 1);
        let FeedEntry::Channel(channel) = &page.entries[0] else {
            panic!("expected channel entry");
        };
        assert_eq!(channel.owner, "@LinusTechTips");
        assert_eq!(channel.video_count, "17M subscribers");
        assert_eq!(
            channel.thumb_url,
            "https://yt3.ggpht.com/abc=s176-c-k-c0x00ffffff-no-rj-mo"
        );
    }

    #[test]
    fn search_page_types_live_streams_and_deduplicates_repeated_results() {
        let page = parse_search_page(&json!({
            "contents": [
                {"videoRenderer": {"videoId": "ddddddddddd", "title": {"simpleText": "Live D"},
                    "lengthText": {"simpleText": "LIVE"}}},
                {"videoRenderer": {"videoId": "ddddddddddd", "title": {"simpleText": "Live D duplicate"}}},
                {"playlistRenderer": {"playlistId": "PLdup000001", "title": {"simpleText": "Mix"}}},
                {"playlistRenderer": {"playlistId": "PLdup000001", "title": {"simpleText": "Mix duplicate"}}},
                {"videoRenderer": {"videoId": "eeeeeeeeeee", "title": {"simpleText": "Video E"}}}
            ]
        }));
        // Live streams get the typed Live variant; duplicates keep the first occurrence
        // and order is preserved.
        assert!(
            matches!(&page.entries[0], FeedEntry::Live(c) if c.id == "ddddddddddd" && c.is_live)
        );
        assert_eq!(page.entries.len(), 3);
        assert!(matches!(&page.entries[1], FeedEntry::Playlist(l) if l.title == "Mix"));
        assert!(
            matches!(&page.entries[2], FeedEntry::Video(c) if c.id == "eeeeeeeeeee" && !c.is_live)
        );
        assert_eq!(page.videos.len(), 2);
    }

    #[test]
    fn search_continuation_fragment_parses_ordered_entries_for_append() {
        // Search continuations (onResponseReceivedActions) parse into ordered entries too.
        let page = parse_continuation_response(
            &json!({
                "responseContext": "x",
                "onResponseReceivedActions": [
                    {"appendContinuationItemsAction": {"continuationItems": [
                        {"videoRenderer": {"videoId": "fffffffffff", "title": {"simpleText": "Video F"}}},
                        {"playlistRenderer": {"playlistId": "PLgggggggg1", "title": {"simpleText": "Playlist G"}}},
                        {"channelRenderer": {"channelId": "UC0123456789012345678901", "title": {"simpleText": "Channel H"}}}
                    ]}}
                ]
            }),
            "search",
        )
        .expect("search continuation page");
        assert_eq!(page.entries.len(), 3);
        assert!(matches!(&page.entries[0], FeedEntry::Video(c) if c.id == "fffffffffff"));
        assert!(matches!(&page.entries[1], FeedEntry::Playlist(l) if l.title == "Playlist G"));
        assert!(matches!(&page.entries[2], FeedEntry::Channel(l) if l.title == "Channel H"));
        // FP4.5D.11A.1: non-search continuations (browse/next) populate the typed
        // ordered entries as well — mixed-content ordering holds across pagination.
        let browse = parse_continuation_response(
            &json!({
                "onResponseReceivedActions": [
                    {"appendContinuationItemsAction": {"continuationItems": [
                        {"videoRenderer": {"videoId": "fffffffffff", "title": {"simpleText": "Video F"}}}
                    ]}}
                ]
            }),
            "browse",
        )
        .expect("browse continuation page");
        assert_eq!(browse.entries.len(), 1);
        assert!(matches!(&browse.entries[0], FeedEntry::Video(c) if c.id == "fffffffffff"));
        assert_eq!(browse.videos.len(), 1);
    }

    #[test]
    fn extracts_primary_channel_and_playlist_results_with_continuation() {
        let page = parse_page(
            &json!({
                "contents": {"twoColumnSearchResultsRenderer": {"primaryContents": [
                    {"channelRenderer": {"channelId": "UC0123456789012345678901", "title": {"simpleText": "Channel"}}},
                    {"playlistRenderer": {"playlistId": "PLtest", "title": {"simpleText": "Playlist"}}},
                    {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "page-two"}}}}
                ], "secondaryContents": {"playlistRenderer": {"playlistId": "PLother", "title": {"simpleText": "Other"}}}}}
            }),
            None,
        );
        assert_eq!(page.links.len(), 2);
        assert_eq!(
            page.links[1].target,
            RemoteTarget::Playlist("PLtest".into())
        );
        assert_eq!(page.continuation.as_deref(), Some("page-two"));
    }

    #[test]
    fn extracts_continuation_from_modern_playlist_view_model() {
        let page = parse_page(
            &json!({"contents": [
                {"lockupViewModel": {"contentId": "aqz-KE-bpKQ",
                    "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
                    "metadata": {"lockupMetadataViewModel": {"title": {"content": "A video"}}}}},
                {"continuationItemViewModel": {"continuationCommand": {"innertubeCommand": {
                    "continuationCommand": {"token": "next-playlist-page"}
                }}}}
            ]}),
            None,
        );
        assert_eq!(page.videos.len(), 1);
        assert_eq!(page.continuation.as_deref(), Some("next-playlist-page"));
    }

    #[test]
    fn channel_pages_only_parse_selected_content_and_channel_tabs() {
        let id = "UC0123456789012345678901";
        let page = parse_page(
            &json!({
                "metadata": {"channelMetadataRenderer": {"title": "Channel", "description": "About"}},
                "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [
                    {"tabRenderer": {"title": "Home", "selected": true, "content": [
                        {"videoRenderer": {"videoId": "aqz-KE-bpKQ", "title": {"simpleText": "Video"}}}
                    ]}},
                    {"tabRenderer": {"title": "Videos", "endpoint": {"browseEndpoint": {"browseId": id, "params": "video-tab"}}}},
                    {"tabRenderer": {"title": "Invalid", "endpoint": {"browseEndpoint": {"browseId": "FEhistory"}}}}
                ]}}
            }),
            Some(id),
        );
        assert_eq!(page.title, "Channel");
        assert_eq!(page.videos[0].id, "aqz-KE-bpKQ");
        assert_eq!(page.tabs.len(), 2);
        assert_eq!(page.tabs[1].params.as_deref(), Some("video-tab"));
    }

    #[test]
    fn parses_channel_metadata_about_links_community_polls_chips_and_mixes() {
        let cid = "UC0123456789012345678901";
        let page = parse_page(
            &json!({
                "header": {"c4TabbedHeaderRenderer": {
                    "title": "Test Creator",
                    "channelHandleText": {"runs": [{"text": "@testcreator"}]},
                    "badges": [{"metadataBadgeRenderer": {"tooltip": "Verified"}}],
                    "banner": {"thumbnails": [{"url": "https://yt3.googleusercontent.com/banner=w1080"}]},
                    "subscriberCountText": {"simpleText": "1.2M subscribers"}
                }},
                "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [
                    {"tabRenderer": {"title": "Videos", "selected": true, "content": {
                        "richGridRenderer": {
                            "header": {"feedFilterChipBarRenderer": {"contents": [
                                {"chipCloudChipRenderer": {"text": {"simpleText": "Latest"}, "isSelected": true, "navigationEndpoint": {"continuationCommand": {"token": "chip-latest"}}}},
                                {"chipCloudChipRenderer": {"text": {"simpleText": "Popular"}, "isSelected": false, "navigationEndpoint": {"continuationCommand": {"token": "chip-popular"}}}}
                            ]}},
                            "contents": [{"lockupViewModel": {
                                "contentId": "RDaqz-KE-bpKQ",
                                "contentType": "LOCKUP_CONTENT_TYPE_PLAYLIST",
                                "metadata": {"lockupMetadataViewModel": {"title": {"content": "Mix - Test"}}}
                            }}]
                        }
                    }}},
                    {"tabRenderer": {"title": "Posts", "endpoint": {"browseEndpoint": {"browseId": cid, "params": "posts-tab"}}}},
                    {"expandableTabRenderer": {"title": "Search", "endpoint": {"browseEndpoint": {"browseId": cid, "params": "ch-search-params"}}}}
                ]}},
                "onResponseReceivedEndpoints": [{"showEngagementPanelEndpoint": {"engagementPanel": {
                    "engagementPanelSectionListRenderer": {"content": {"sectionListRenderer": {"contents": [{
                        "itemSectionRenderer": {"contents": [{"aboutChannelRenderer": {"metadata": {"aboutChannelViewModel": {
                            "country": "United States",
                            "joinedDateText": {"content": "Joined Jan 1, 2020"},
                            "viewCountText": "10,000 views",
                            "videoCountText": "120 videos",
                            "canonicalChannelUrl": "https://www.youtube.com/@testcreator",
                            "links": [
                                {"channelExternalLinkViewModel": {"title": {"content": "Docs"}, "link": {"content": "https://docs.example.org"}}},
                                {"channelExternalLinkViewModel": {"title": {"content": "Bad"}, "link": {"content": "javascript:alert(1)"}}}
                            ]
                        }}}}]}
                    }]}}}
                }}}]
            }),
            Some(cid),
        );
        assert_eq!(page.handle, "@testcreator");
        assert!(page.verified);
        assert_eq!(
            page.banner.as_deref(),
            Some("https://yt3.googleusercontent.com/banner=w1080")
        );
        assert_eq!(page.topic_chips.len(), 2);
        assert_eq!(
            page.topic_chips[1].continuation.as_deref(),
            Some("chip-popular")
        );
        assert_eq!(
            page.channel_search_params.as_deref(),
            Some("ch-search-params")
        );
        let posts_page = parse_page(
            &json!({
                "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [
                    {"tabRenderer": {"title": "Posts", "selected": true, "content": [
                        {"backstagePostRenderer": {
                            "postId": "Ugpost123",
                            "authorText": {"simpleText": "Test Creator"},
                            "publishedTimeText": {"simpleText": "3 hours ago"},
                            "contentText": {"simpleText": "Vote below!"},
                            "voteCount": {"simpleText": "55"},
                            "backstageAttachment": {"pollRenderer": {"choices": [
                                {"text": {"simpleText": "Rust"}, "voteRatioIfSelected": 0.8},
                                {"text": {"simpleText": "C++"}}
                            ]}}
                        }}
                    ]}}
                ]}}
            }),
            Some(cid),
        );
        assert_eq!(posts_page.posts.len(), 1);
        assert_eq!(posts_page.posts[0].poll_choices.len(), 2);
        assert_eq!(posts_page.posts[0].poll_choices[0].votes, "80%");
        let about = page.about.expect("about panel parsed");
        assert_eq!(about.country, "United States");
        assert_eq!(about.external_links.len(), 1);
        assert_eq!(about.external_links[0].url, "https://docs.example.org/");
        assert!(
            page.links.iter().any(|l| {
                matches!(&l.target, RemoteTarget::Playlist(id) if id == "RDaqz-KE-bpKQ")
            })
        );
    }

    #[test]
    fn finite_playlist_ignores_recommendation_shelf_and_trailing_continuation() {
        let mut playlist_items: Vec<Value> = (0..16)
            .map(|i| {
                json!({
                    "playlistVideoRenderer": {
                        "videoId": format!("vid000000{i:02}"),
                        "title": {"simpleText": format!("Essence {i}")},
                        "isPlayable": true
                    }
                })
            })
            .collect();
        playlist_items.push(json!({
            "playlistVideoRenderer": {
                "title": {"simpleText": "[Private video]"},
                "isPlayable": false
            }
        }));
        let response = json!({
            "metadata": {"playlistMetadataRenderer": {"title": "Essence of linear algebra"}},
            "contents": {
                "twoColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "selected": true,
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [
                                        {
                                            "itemSectionRenderer": {
                                                "contents": [{
                                                    "playlistVideoListRenderer": {
                                                        "contents": playlist_items
                                                    }
                                                }]
                                            }
                                        },
                                        {
                                            "itemSectionRenderer": {
                                                "contents": [{
                                                    "shelfRenderer": {
                                                        "title": {"simpleText": "Recommended videos"},
                                                        "content": {
                                                            "horizontalListRenderer": {
                                                                "items": [{
                                                                    "gridVideoRenderer": {
                                                                        "videoId": "rec99999999",
                                                                        "title": {"simpleText": "Unrelated Recommendation"}
                                                                    }
                                                                }]
                                                            }
                                                        }
                                                    }
                                                }]
                                            }
                                        },
                                        {
                                            "continuationItemRenderer": {
                                                "continuationEndpoint": {
                                                    "continuationCommand": {
                                                        "token": "trailing-recommendation-shelf-token"
                                                    }
                                                }
                                            }
                                        }
                                    ]
                                }
                            }
                        }
                    }]
                }
            }
        });
        let page = parse_page_with_mode(&response, None, true, false);
        assert_eq!(page.videos.len(), 17);
        assert!(page.videos[16].unavailable);
        assert!(!page.videos.iter().any(|v| v.id == "rec99999999"));
        assert_eq!(page.continuation, None);
    }

    // WIN-FP2-001 regression fixtures mirroring the live 2026-12 WEB responses: playlists ship a
    // sectionListRenderer -> itemSectionRenderer -> lockupViewModel list with a trailing
    // continuationItemViewModel (token nested under innertubeCommand) and no
    // playlistVideoListRenderer at all.
    fn live_lockup(id: &str) -> Value {
        debug_assert_eq!(id.len(), 11, "fixture ids must be 11-char video ids");
        json!({
            "lockupViewModel": {
                "contentId": id,
                "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
                "contentImage": {"thumbnailViewModel": {"image": {"sources": [
                    {"url": format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"), "width": 336, "height": 188}
                ]}}},
                "metadata": {"lockupMetadataViewModel": {
                    "title": {"content": format!("Video {id}")},
                    "metadata": {"contentMetadataViewModel": {"metadataRows": [
                        {"metadataParts": [{"text": {"content": "Channel"}}]},
                        {"metadataParts": [{"text": {"content": "1M views"}}]}
                    ]}}
                }}
            }
        })
    }

    fn live_playlist_page(items: Vec<Value>, advertised: &str) -> Value {
        let mut contents = items;
        contents.push(json!({
            "continuationItemViewModel": {
                "trigger": "CONTINUATION_TRIGGER_ON_ITEM_SHOWN",
                "continuationCommand": {
                    "innertubeCommand": {
                        "continuationCommand": {"token": "live-trailing-token", "request": "CONTINUATION_REQUEST_TYPE_BROWSE"}
                    }
                }
            }
        }));
        json!({
            "header": {"playlistHeaderRenderer": {
                "title": {"simpleText": "Live shaped playlist"},
                "numVideosText": {"runs": [{"text": advertised}, {"text": " videos"}]}
            }},
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{
                "tabRenderer": {
                    "selected": true,
                    "content": {"sectionListRenderer": {"contents": [
                        {"itemSectionRenderer": {"contents": contents}}
                    ]}}
                }
            }]}}
        })
    }

    #[test]
    fn live_shaped_finite_playlist_drops_false_continuation_on_complete_count() {
        let items: Vec<Value> = (0..3)
            .map(|i| live_lockup(&format!("lockup0000{i}")))
            .collect();
        let page = parse_page_with_mode(&live_playlist_page(items, "3"), None, true, false);
        assert_eq!(page.videos.len(), 3);
        assert_eq!(page.videos[0].id, "lockup00000");
        assert_eq!(page.continuation, None);
        // The advertised upstream total is surfaced as the authoritative
        // playlist count (never derived from the loaded rows).
        assert_eq!(page.advertised_count, Some(3));
    }

    #[test]
    fn live_shaped_long_playlist_keeps_continuation_below_advertised_count() {
        let items: Vec<Value> = (0..2)
            .map(|i| live_lockup(&format!("lockup0000{i}")))
            .collect();
        let page = parse_page_with_mode(&live_playlist_page(items, "1,769"), None, true, false);
        assert_eq!(page.videos.len(), 2);
        assert_eq!(page.continuation.as_deref(), Some("live-trailing-token"));
        // The comma-formatted advertised total parses into the authoritative
        // count (the count badge shows 1,769 — not the 2 loaded rows).
        assert_eq!(page.advertised_count, Some(1769));
    }

    #[test]
    fn playlist_page_without_advertised_count_leaves_it_unknown() {
        let items: Vec<Value> = (0..3)
            .map(|i| live_lockup(&format!("lockup0000{i}")))
            .collect();
        let page = parse_page_with_mode(&live_playlist_page(items, "0"), None, true, false);
        assert_eq!(page.videos.len(), 3);
        // A zero/absent advertised total is `None` (the loaded-row label is
        // the fallback display), and the WIN-FP2-001 suppression cannot fire
        // without a parseable total — the genuine trailing token stays.
        assert_eq!(page.advertised_count, None);
        assert_eq!(page.continuation.as_deref(), Some("live-trailing-token"));
    }

    #[test]
    fn live_playlist_ignores_shallower_section_shelf_continuation_after_100_items() {
        let mut contents: Vec<Value> = (0..100)
            .map(|i| live_lockup(&format!("vid{i:08}")))
            .collect();
        contents.push(json!({
            "continuationItemViewModel": {
                "continuationCommand": {
                    "innertubeCommand": {
                        "continuationCommand": {"token": "real-page-2-token"}
                    }
                }
            }
        }));
        let response = json!({
            "header": {"pageHeaderRenderer": {"pageTitle": "Big Playlist"}},
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{
                "tabRenderer": {
                    "selected": true,
                    "content": {"sectionListRenderer": {"contents": [
                        {"itemSectionRenderer": {"contents": contents}},
                        {"continuationItemViewModel": {
                            "continuationCommand": {
                                "innertubeCommand": {
                                    "continuationCommand": {"token": "shallow-shelf-token"}
                                }
                            }
                        }}
                    ]}}
                }
            }]}}
        });
        let page = parse_page_with_mode(&response, None, true, false);
        assert_eq!(page.videos.len(), 100);
        assert_eq!(
            page.continuation.as_deref(),
            Some("real-page-2-token"),
            "must pick itemSectionRenderer continuation instead of shallower shelf token"
        );

        // If itemSectionRenderer has no continuation, sibling shelf token must not leak.
        let no_more = json!({
            "header": {"pageHeaderRenderer": {"pageTitle": "Exactly 100"}},
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{
                "tabRenderer": {
                    "selected": true,
                    "content": {"sectionListRenderer": {"contents": [
                        {"itemSectionRenderer": {"contents": [live_lockup("vid00000001")]}},
                        {"continuationItemViewModel": {
                            "continuationCommand": {
                                "innertubeCommand": {
                                    "continuationCommand": {"token": "shallow-shelf-token"}
                                }
                            }
                        }}
                    ]}}
                }
            }]}}
        });
        let page2 = parse_page_with_mode(&no_more, None, true, false);
        assert_eq!(page2.videos.len(), 1);
        assert_eq!(page2.continuation, None);
    }

    #[test]
    fn terminal_empty_continuation_response_ends_pagination_without_error() {
        // Exactly what YouTube returns for the trailing token of a complete finite playlist.
        let response = json!({
            "responseContext": {"visitorData": "Cgt2aXNpdG9y", "serviceTrackingParams": []},
            "trackingParams": "CAAQhGci"
        });
        let page = parse_continuation_response(&response, "browse").expect("terminal page");
        assert!(page.videos.is_empty());
        assert!(page.continuation.is_none());

        let response = json!({"responseContext": {"visitorData": "Cgt2aXNpdG9y"}});
        let search_page = parse_continuation_response(&response, "search").expect("terminal page");
        assert!(search_page.videos.is_empty());
        assert!(search_page.continuation.is_none());
    }

    #[test]
    fn action_array_continuation_still_pages_and_carries_next_token() {
        // The verified long-playlist 100 -> 200 -> 300 sequence replies with
        // onResponseReceivedActions.appendContinuationItemsAction carrying lockup items plus the
        // next trailing continuation item.
        let response = json!({
            "responseContext": {"visitorData": "Cgt2aXNpdG9y"},
            "onResponseReceivedActions": [{
                "appendContinuationItemsAction": {"continuationItems": [
                    live_lockup("lockup10001"),
                    {"continuationItemViewModel": {"continuationCommand": {"innertubeCommand": {
                        "continuationCommand": {"token": "next-page-token"}
                    }}}}
                ]}
            }]
        });
        let page = parse_continuation_response(&response, "browse").expect("paged result");
        assert_eq!(page.videos.len(), 1);
        assert_eq!(page.videos[0].id, "lockup10001");
        assert_eq!(page.continuation.as_deref(), Some("next-page-token"));
    }

    #[test]
    fn unrecognizable_continuation_response_still_reports_parse_error() {
        assert!(parse_continuation_response(&json!({"trackingParams": "xyz"}), "browse").is_none());
        assert!(parse_continuation_response(&Value::Null, "next").is_none());
    }

    #[test]
    fn owned_playlist_extracts_command_executor_continuation_after_100_items() {
        let mut items: Vec<Value> = (0..100)
            .map(|i| {
                json!({
                    "playlistVideoRenderer": {
                        "videoId": format!("vid{i:08}"),
                        "title": {"simpleText": format!("Track {i}")},
                        "setVideoId": format!("SET{i:04}")
                    }
                })
            })
            .collect();
        items.push(json!({
            "continuationItemRenderer": {
                "trigger": "CONTINUATION_TRIGGER_ON_ITEM_SHOWN",
                "continuationEndpoint": {
                    "commandExecutorCommand": {
                        "commands": [
                            {"continuationCommand": {"token": ""}},
                            {"continuationCommand": {"request": "CONTINUATION_REQUEST_TYPE_BROWSE", "token": "owned-page-2-token"}}
                        ]
                    }
                }
            }
        }));
        let response = json!({
            "header": {"pageHeaderRenderer": {"pageTitle": "My playlist #1"}},
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{
                "tabRenderer": {
                    "selected": true,
                    "content": {"sectionListRenderer": {"contents": [
                        {"itemSectionRenderer": {"contents": [{
                            "playlistVideoListRenderer": {
                                "isEditable": true,
                                "contents": items
                            }
                        }]}},
                        {"continuationItemRenderer": {
                            "continuationEndpoint": {
                                "continuationCommand": {"token": "shallow-shelf-token"}
                            }
                        }}
                    ]}}
                }
            }]}}
        });
        let page = parse_page_with_mode(&response, None, true, false);
        assert_eq!(page.videos.len(), 100);
        assert_eq!(page.editable, Some(true));
        assert_eq!(
            page.continuation.as_deref(),
            Some("owned-page-2-token"),
            "must extract continuation from commandExecutorCommand.commands[] inside playlistVideoListRenderer"
        );
    }

    #[test]
    fn parses_chip_bar_view_model_and_full_about_panel() {
        let ch_json = json!({
            "header": {
                "pageHeaderRenderer": {
                    "content": {
                        "pageHeaderViewModel": {
                            "title": {
                                "dynamicTextViewModel": {
                                    "text": {
                                        "content": "Demo Channel",
                                        "attachmentRuns": [{
                                            "element": {"type": {"imageType": {"image": {"sources": [
                                                {"clientResource": {"imageName": "CHECK_CIRCLE_FILLED"}}
                                            ]}}}}
                                        }]
                                    }
                                }
                            }
                        }
                    }
                }
            },
            "contents": {
                "twoColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "title": "Videos",
                            "selected": true,
                            "content": {
                                "richGridRenderer": {
                                    "header": {
                                        "chipBarViewModel": {
                                            "chips": [
                                                {"chipViewModel": {
                                                    "text": "Latest",
                                                    "selected": true,
                                                    "tapCommand": {"innertubeCommand": {"continuationCommand": {"token": "tok-latest"}}}
                                                }},
                                                {"chipViewModel": {
                                                    "text": "Popular",
                                                    "selected": false,
                                                    "tapCommand": {"innertubeCommand": {"continuationCommand": {"token": "tok-popular"}}}
                                                }},
                                                {"chipViewModel": {
                                                    "text": "Oldest",
                                                    "selected": false,
                                                    "tapCommand": {"innertubeCommand": {"continuationCommand": {"token": "tok-oldest"}}}
                                                }}
                                            ]
                                        }
                                    }
                                }
                            }
                        }
                    }]
                }
            },
            "onResponseReceivedEndpoints": [{
                "showEngagementPanelEndpoint": {
                    "engagementPanel": {
                        "engagementPanelSectionListRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "itemSectionRenderer": {
                                            "contents": [{
                                                "continuationItemRenderer": {
                                                    "continuationEndpoint": {
                                                        "continuationCommand": {"token": "tok-about-panel"}
                                                    }
                                                }
                                            }]
                                        }
                                    }]
                                }
                            }
                        }
                    }
                }
            }]
        });
        let page = parse_page(&ch_json, Some("UC1234567890123456789012"));
        assert!(page.verified);
        let titles: Vec<_> = page.topic_chips.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, vec!["Latest", "Popular", "Oldest"]);
        assert_eq!(
            find_about_panel_token(&ch_json).as_deref(),
            Some("tok-about-panel")
        );

        let about_json = json!({
            "onResponseReceivedEndpoints": [{
                "appendContinuationItemsAction": {
                    "continuationItems": [{
                        "aboutChannelRenderer": {
                            "metadata": {
                                "aboutChannelViewModel": {
                                    "country": "India",
                                    "joinedDateText": {"content": "Joined Feb 5, 2026"},
                                    "subscriberCountText": "1.2M subscribers",
                                    "videoCountText": "3,941 videos",
                                    "viewCountText": "3,666,032,254 views",
                                    "phoneVerifiedLabel": "Phone verified",
                                    "displayCanonicalChannelUrl": "www.youtube.com/@demo",
                                    "canonicalChannelUrl": "http://www.youtube.com/@demo",
                                    "links": [{
                                        "channelExternalLinkViewModel": {
                                            "title": {"content": "Site"},
                                            "link": {
                                                "content": "example.org/home",
                                                "commandRuns": [{
                                                    "onTap": {
                                                        "innertubeCommand": {
                                                            "urlEndpoint": {
                                                                "url": "https://www.youtube.com/redirect?event=channel_description&q=https%3A%2F%2Fexample.org%2Fhome"
                                                            }
                                                        }
                                                    }
                                                }]
                                            }
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }]
        });
        let about = find_channel_about(&about_json).expect("about parsed");
        assert_eq!(about.country, "India");
        assert_eq!(about.joined, "Joined Feb 5, 2026");
        assert_eq!(about.subscriber_count, "1.2M subscribers");
        assert_eq!(about.video_count, "3,941 videos");
        assert_eq!(about.total_views, "3,666,032,254 views");
        assert_eq!(about.phone_verified, "Phone verified");
        assert_eq!(about.display_url, "www.youtube.com/@demo");
        assert_eq!(about.canonical_url, "https://www.youtube.com/@demo");
        assert_eq!(about.external_links.len(), 1);
        assert_eq!(about.external_links[0].url, "https://example.org/home");
    }

    #[test]
    fn parses_playlist_link_metadata_without_fabricating_missing_fields() {
        let json = json!({
            "contents": {
                "twoColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "selected": true,
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [
                                        {
                                            "gridPlaylistRenderer": {
                                                "playlistId": "PL_GRID_META_1",
                                                "title": {"simpleText": "Grid Set"},
                                                "ownerText": {"simpleText": "Northbound"},
                                                "videoCountShortText": {"simpleText": "14  videos"},
                                                "thumbnails": [{
                                                    "thumbnails": [
                                                        {"url": "javascript:alert(1)", "width": 360},
                                                        {"url": "https://i.ytimg.com/vi/abc123def45/hqdefault.jpg", "width": 480}
                                                    ]
                                                }]
                                            }
                                        },
                                        {
                                            "lockupViewModel": {
                                                "contentId": "PL_LOCKUP_META_2",
                                                "contentType": "LOCKUP_CONTENT_TYPE_PLAYLIST",
                                                "contentImage": {
                                                    "collectionThumbnailViewModel": {
                                                        "primaryThumbnail": {
                                                            "thumbnailViewModel": {
                                                                "image": {
                                                                    "sources": [
                                                                        {"url": "https://i.ytimg.com/vi/xyz987uvw65/mqdefault.jpg", "width": 320}
                                                                    ]
                                                                },
                                                                "overlays": [{
                                                                    "thumbnailOverlayBadgeViewModel": {
                                                                        "thumbnailBadges": [{
                                                                            "thumbnailBadgeViewModel": {
                                                                                "text": "8 videos"
                                                                            }
                                                                        }]
                                                                    }
                                                                }]
                                                            }
                                                        }
                                                    }
                                                },
                                                "metadata": {
                                                    "lockupMetadataViewModel": {
                                                        "title": {"content": "Lockup Set"},
                                                        "metadata": {
                                                            "contentMetadataViewModel": {
                                                                "metadataRows": [{
                                                                    "metadataParts": [
                                                                        {"text": {"content": "Playlist"}},
                                                                        {"text": {"content": "Field Notes"}},
                                                                        {"text": {"content": "Updated today"}}
                                                                    ]
                                                                }]
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        },
                                        {
                                            "playlistRenderer": {
                                                "playlistId": "PL_MINIMAL_3",
                                                "title": {"simpleText": "Bare List"}
                                            }
                                        }
                                    ]
                                }
                            }
                        }
                    }]
                }
            }
        });

        let page = parse_page(&json, None);
        let grid = page
            .links
            .iter()
            .find(|l| l.target == RemoteTarget::Playlist("PL_GRID_META_1".to_owned()))
            .expect("grid playlist parsed");
        assert_eq!(grid.owner, "Northbound");
        assert_eq!(grid.video_count, "14 videos");
        assert_eq!(
            grid.thumb_url,
            "https://i.ytimg.com/vi/abc123def45/hqdefault.jpg"
        );

        let lockup = page
            .links
            .iter()
            .find(|l| l.target == RemoteTarget::Playlist("PL_LOCKUP_META_2".to_owned()))
            .expect("lockup playlist parsed");
        assert_eq!(lockup.owner, "Field Notes");
        assert_eq!(lockup.video_count, "8 videos");
        assert_eq!(
            lockup.thumb_url,
            "https://i.ytimg.com/vi/xyz987uvw65/mqdefault.jpg"
        );

        let minimal = page
            .links
            .iter()
            .find(|l| l.target == RemoteTarget::Playlist("PL_MINIMAL_3".to_owned()))
            .expect("minimal playlist parsed");
        assert!(minimal.owner.is_empty());
        assert!(minimal.video_count.is_empty());
        assert!(minimal.thumb_url.is_empty());
    }

    // ---- FP4.5D.11A.1: mixed-content backend regressions ----

    /// Fixture: a verified-shape `shortsLockupViewModel` (live-verified structure).
    fn short_item(video_id: &str) -> Value {
        json!({
            "shortsLockupViewModel": {
                "onTap": {"innertubeCommand": {"reelWatchEndpoint": {"videoId": video_id}}},
                "overlayMetadata": {
                    "primaryText": {"content": format!("Short {video_id}")},
                    "secondaryText": {"content": "1.2M views"}
                },
                "thumbnail": {"sources": [
                    {"url": "https://i.ytimg.com/vi/vertical.jpg", "width": 360}
                ]}
            }
        })
    }

    /// Fixture: a verified-shape `lockupViewModel` video item.
    fn lockup_video(video_id: &str) -> Value {
        json!({
            "lockupViewModel": {
                "contentId": video_id,
                "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
                "metadata": {"lockupMetadataViewModel": {
                    "title": {"content": format!("Video {video_id}")},
                    "metadata": {"contentMetadataViewModel": {"metadataRows": [
                        {"metadataParts": [{"text": {"content": "Blender"}}]}
                    ]}}
                }},
                "contentImage": {"thumbnailViewModel": {"image": {"sources": [
                    {"url": "https://i.ytimg.com/vi/hq.jpg", "width": 360}
                ]}}}
            }
        })
    }

    #[test]
    fn mixed_feed_preserves_interleaved_upstream_order() {
        // §9 example: video -> Shorts shelf -> playlist -> video -> mix -> Shorts shelf
        // must stay in exactly that interleaved order with explicit shelf boundaries.
        let page = parse_search_page(&json!({
            "contents": {"twoColumnSearchResultsRenderer": {"primaryContents": [
                {"itemSectionRenderer": {"contents": [
                    {"videoRenderer": {"videoId": "aaaaaaaaaaa", "title": {"simpleText": "Video A"}}},
                    {"reelShelfRenderer": {"title": {"simpleText": "Shorts"}, "items": [
                        short_item("bbbbbbbbbb1"), short_item("bbbbbbbbbb2")
                    ]}},
                    {"playlistRenderer": {"playlistId": "PLcccccccc1", "title": {"simpleText": "Playlist C"}}},
                    {"videoRenderer": {"videoId": "ddddddddddd", "title": {"simpleText": "Video D"}}},
                    {"radioRenderer": {"playlistId": "RDeeeeeeee1", "title": {"simpleText": "Mix E"}}},
                    {"gridShelfViewModel": {
                        "header": {"sectionHeaderViewModel": {"headline": {"content": "More Shorts"}}},
                        "contents": [short_item("fffffffff11")]
                    }}
                ]}}
            ]}}
        }));
        let kinds: Vec<&str> = page
            .entries
            .iter()
            .map(|entry| match entry {
                FeedEntry::Video(_) => "video",
                FeedEntry::Live(_) => "live",
                FeedEntry::Short(_) => "short",
                FeedEntry::ShortsShelf(_) => "shorts-shelf",
                FeedEntry::Shelf(_) => "shelf",
                FeedEntry::Playlist(_) => "playlist",
                FeedEntry::Mix(_) => "mix",
                FeedEntry::Channel(_) => "channel",
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "video",
                "shorts-shelf",
                "playlist",
                "video",
                "mix",
                "shorts-shelf"
            ]
        );
        // Shelf boundaries + titles + per-shelf order are preserved.
        let FeedEntry::ShortsShelf(shelf) = &page.entries[1] else {
            panic!("second entry must be the reel shelf");
        };
        assert_eq!(shelf.title, "Shorts");
        assert_eq!(shelf.videos.len(), 2);
        assert!(shelf.videos.iter().all(|v| v.is_short));
        assert_eq!(shelf.videos[0].id, "bbbbbbbbbb1");
        assert_eq!(shelf.videos[1].id, "bbbbbbbbbb2");
        // Shorts never get classified by duration — the cards carry no duration at all.
        assert!(shelf.videos.iter().all(|v| v.duration.is_empty()));
        let FeedEntry::ShortsShelf(grid) = &page.entries[5] else {
            panic!("last entry must be the grid shelf");
        };
        assert_eq!(grid.title, "More Shorts");
        assert_eq!(grid.videos.len(), 1);
        assert_eq!(grid.videos[0].id, "fffffffff11");
        // Legacy video projection keeps order and still includes individual shorts.
        assert_eq!(
            page.videos
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            [
                "aaaaaaaaaaa",
                "bbbbbbbbbb1",
                "bbbbbbbbbb2",
                "ddddddddddd",
                "fffffffff11"
            ]
        );
    }

    #[test]
    fn multiple_separated_shorts_shelves_stay_separate() {
        let page = parse_search_page(&json!({
            "contents": {"twoColumnSearchResultsRenderer": {"primaryContents": [
                {"itemSectionRenderer": {"contents": [
                    {"reelShelfRenderer": {"title": {"simpleText": "First"}, "items": [
                        short_item("aaaaaaaaaa1")
                    ]}},
                    {"videoRenderer": {"videoId": "bbbbbbbbbbb", "title": {"simpleText": "Between"}}},
                    {"reelShelfRenderer": {"title": {"simpleText": "Second"}, "items": [
                        short_item("cccccccccc1")
                    ]}}
                ]}}
            ]}}
        }));
        assert_eq!(page.entries.len(), 3);
        assert!(matches!(&page.entries[0], FeedEntry::ShortsShelf(s) if s.title == "First"));
        assert!(matches!(&page.entries[1], FeedEntry::Video(c) if c.id == "bbbbbbbbbbb"));
        assert!(matches!(&page.entries[2], FeedEntry::ShortsShelf(s) if s.title == "Second"));
    }

    #[test]
    fn content_type_classification_is_structural_never_heuristic() {
        let page = parse_search_page(&json!({
            "contents": {"twoColumnSearchResultsRenderer": {"primaryContents": [
                {"itemSectionRenderer": {"contents": [
                    // Live: genuine upstream LIVE length badge.
                    {"videoRenderer": {"videoId": "aaaaaaaaaaa", "title": {"simpleText": "Live A"},
                        "lengthText": {"simpleText": "LIVE"}}},
                    // Radio renderer family -> Mix.
                    {"radioRenderer": {"playlistId": "RDradio00001", "title": {"simpleText": "Radio Mix"}}},
                    // RD-prefixed playlistRenderer -> Mix (structural id convention).
                    {"playlistRenderer": {"playlistId": "RDeeeeeeee1", "title": {"simpleText": "RD playlist"}}},
                    // PL playlist -> Playlist.
                    {"playlistRenderer": {"playlistId": "PLffffffff1", "title": {"simpleText": "User playlist"}}},
                    // LOCKUP MIX lockup -> Mix; LOCKUP PLAYLIST lockup -> Playlist.
                    {"lockupViewModel": {"contentId": "RDmmmmmmmm1", "contentType": "LOCKUP_CONTENT_TYPE_MIX",
                        "metadata": {"lockupMetadataViewModel": {"title": {"content": "Lockup Mix"}}}}},
                    {"lockupViewModel": {"contentId": "PLnnnnnnnn1", "contentType": "LOCKUP_CONTENT_TYPE_PLAYLIST",
                        "metadata": {"lockupMetadataViewModel": {"title": {"content": "Lockup playlist"}}}}}
                ]}}
            ]}}
        }));
        assert!(matches!(&page.entries[0], FeedEntry::Live(c) if c.is_live));
        assert!(matches!(&page.entries[1], FeedEntry::Mix(l) if l.title == "Radio Mix"));
        assert!(matches!(&page.entries[2], FeedEntry::Mix(l) if l.title == "RD playlist"));
        assert!(matches!(&page.entries[3], FeedEntry::Playlist(l) if l.title == "User playlist"));
        assert!(matches!(&page.entries[4], FeedEntry::Mix(l) if l.title == "Lockup Mix"));
        assert!(matches!(&page.entries[5], FeedEntry::Playlist(l) if l.title == "Lockup playlist"));
        // Legacy links projection includes mixes exactly like playlists did
        // (radio + RD playlist + user playlist + lockup mix + lockup playlist).
        assert_eq!(page.links.len(), 5);
    }

    #[test]
    fn home_rich_grid_and_rich_shelves_parse_as_ordered_entries() {
        // Live-verified Home shapes: richGridRenderer contents with richItemRenderer
        // slots plus richSectionRenderer -> richShelfRenderer sections.
        let home_grid = json!({
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{
                "tabRenderer": {
                    "selected": true,
                    "content": {"richGridRenderer": {"contents": [
                        {"richItemRenderer": {"content": {
                            "videoRenderer": {"videoId": "aaaaaaaaaaa", "title": {"simpleText": "Home A"}}
                        }}},
                        {"richSectionRenderer": {"content": {"richShelfRenderer": {
                            "title": {"simpleText": "Shorts"},
                            "contents": [
                                {"richItemRenderer": {"content": short_item("bbbbbbbbbb1")}},
                                {"richItemRenderer": {"content": short_item("bbbbbbbbbb2")}}
                            ]
                        }}}},
                        {"richItemRenderer": {"content": {
                            "videoRenderer": {"videoId": "ccccccccccc", "title": {"simpleText": "Home C"}}
                        }}},
                        {"richSectionRenderer": {"content": {"richShelfRenderer": {
                            "title": {"simpleText": "Holiday shelf"},
                            "contents": [
                                {"richItemRenderer": {"content": lockup_video("ddddddddddd")}}
                            ]
                        }}}}
                    ]}}
                }
            }]}}
        });
        let page = parse_page(&home_grid, None);
        let kinds: Vec<&str> = page
            .entries
            .iter()
            .map(|entry| match entry {
                FeedEntry::Video(_) => "video",
                FeedEntry::Live(_) => "live",
                FeedEntry::Short(_) => "short",
                FeedEntry::ShortsShelf(_) => "shorts-shelf",
                FeedEntry::Shelf(_) => "shelf",
                FeedEntry::Playlist(_) => "playlist",
                FeedEntry::Mix(_) => "mix",
                FeedEntry::Channel(_) => "channel",
            })
            .collect();
        assert_eq!(kinds, ["video", "shorts-shelf", "video", "shelf"]);
        let FeedEntry::ShortsShelf(shorts) = &page.entries[1] else {
            panic!("rich section of shorts must be a ShortsShelf");
        };
        assert_eq!(shorts.title, "Shorts");
        assert_eq!(shorts.videos.len(), 2);
        let FeedEntry::Shelf(shelf) = &page.entries[3] else {
            panic!("non-shorts rich section must be a generic Shelf");
        };
        assert_eq!(shelf.title, "Holiday shelf");
        assert_eq!(shelf.entries.len(), 1);
        assert!(matches!(&shelf.entries[0], FeedEntry::Video(c) if c.id == "ddddddddddd"));
        // The legacy video projection is unchanged (flatten in order).
        assert_eq!(
            page.videos
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            [
                "aaaaaaaaaaa",
                "bbbbbbbbbb1",
                "bbbbbbbbbb2",
                "ccccccccccc",
                "ddddddddddd"
            ]
        );
    }

    #[test]
    fn channel_home_shelves_preserve_titles_and_leaf_order() {
        // Live-verified channel home tab shape: sectionListRenderer -> shelfRenderer
        // with horizontalListRenderer items (lockup videos / gridChannelRenderer).
        let page = parse_page(
            &json!({
                "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{
                    "tabRenderer": {"selected": true, "content": {"sectionListRenderer": {"contents": [
                        {"itemSectionRenderer": {"contents": [
                            {"shelfRenderer": {"title": {"simpleText": "Videos"}, "content": {
                                "horizontalListRenderer": {"items": [
                                    lockup_video("aaaaaaaaaaa"), lockup_video("bbbbbbbbbbb")
                                ]}}}},
                            {"shelfRenderer": {"title": {"simpleText": "Featured channels"}, "content": {
                                "horizontalListRenderer": {"items": [
                                    {"gridChannelRenderer": {"channelId": "UC0123456789012345678901",
                                        "title": {"simpleText": "Channel One"}}},
                                    {"gridChannelRenderer": {"channelId": "UC0234567890123456789012",
                                        "title": {"simpleText": "Channel Two"}}}
                                ]}}}}
                        ]}}
                    ]}}}
                }]}}
            }),
            None,
        );
        assert_eq!(page.entries.len(), 2);
        let FeedEntry::Shelf(video_shelf) = &page.entries[0] else {
            panic!("video shelf");
        };
        assert_eq!(video_shelf.title, "Videos");
        assert_eq!(video_shelf.entries.len(), 2);
        assert!(matches!(&video_shelf.entries[0], FeedEntry::Video(c) if c.id == "aaaaaaaaaaa"));
        let FeedEntry::Shelf(channel_shelf) = &page.entries[1] else {
            panic!("channel shelf");
        };
        assert_eq!(channel_shelf.title, "Featured channels");
        assert!(
            matches!(&channel_shelf.entries[0], FeedEntry::Channel(l) if l.title == "Channel One")
        );
        assert!(
            matches!(&channel_shelf.entries[1], FeedEntry::Channel(l) if l.title == "Channel Two")
        );
    }

    /// FP4.7-TaskB: the sidebar discovery categories parse through the same
    /// typed-entry path as Home/Channel. Music/Gaming/Live browse topic
    /// channels (`discover_feed` with a `UC…` browseId -> channel mode);
    /// Podcasts browses `FEpodcasts_destination` and Subscriptions browses
    /// `FEsubscriptions` (feed mode). Both modes keep the interleaved typed
    /// entries — nothing is dropped for being requested by a category feed —
    /// and category continuations parse through the same bounded walk.
    #[test]
    fn discovery_category_browse_modes_fill_typed_entries() {
        // Topic-channel mode (Music `UC-9-kyTW8ZkZNDHQJ6FgpwQ`, Gaming, Live):
        // the exact call shape `discover_feed` makes for `UC…` browseIds.
        let topic_channel = json!({
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{
                "tabRenderer": {
                    "selected": true,
                    "content": {"sectionListRenderer": {"contents": [
                        {"itemSectionRenderer": {"contents": [
                            {"shelfRenderer": {"title": {"simpleText": "Trending music"}, "content": {
                                "horizontalListRenderer": {"items": [
                                    lockup_video("aaaaaaaaaaa"),
                                    lockup_video("bbbbbbbbbbb")
                                ]}}}},
                            {"shelfRenderer": {"title": {"simpleText": "Shorts"}, "content": {
                                "horizontalListRenderer": {"items": [
                                    short_item("cccccccccc1"), short_item("cccccccccc2")
                                ]}}}}
                        ]}}
                    ]}}
                }
            }]}}
        });
        let page = parse_page_with_mode(
            &topic_channel,
            Some("UC-9-kyTW8ZkZNDHQJ6FgpwQ"),
            false,
            false,
        );
        assert_eq!(
            page.entries.len(),
            2,
            "both shelves survive the channel-mode walk"
        );
        assert!(matches!(&page.entries[0], FeedEntry::Shelf(s)
                if s.title == "Trending music" && s.entries.len() == 2));
        assert!(matches!(&page.entries[1], FeedEntry::ShortsShelf(s)
                if s.title == "Shorts" && s.videos.len() == 2
                    && s.videos.iter().all(|v| v.is_short)));
        // The channel-mode header identity is attached for the category page.
        assert_eq!(page.channel_id.as_deref(), Some("UC-9-kyTW8ZkZNDHQJ6FgpwQ"));

        // Feed mode (Podcasts `FEpodcasts_destination`, Subscriptions
        // `FEsubscriptions`): the exact call shape `discover_feed` makes for
        // non-`UC…` browseIds — same as the verified Home rich-grid shapes.
        let feed_mode = json!({
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{
                "tabRenderer": {
                    "selected": true,
                    "content": {"richGridRenderer": {"contents": [
                        {"richItemRenderer": {"content": {
                            "videoRenderer": {"videoId": "ddddddddddd", "title": {"simpleText": "Podcast D"}}
                        }}},
                        {"richSectionRenderer": {"content": {"richShelfRenderer": {
                            "title": {"simpleText": "Shorts"},
                            "contents": [{"richItemRenderer": {"content": short_item("eeeeeeeeee1")}}]
                        }}}}
                    ]}}
                }
            }]}}
        });
        let page = parse_page_with_mode(&feed_mode, None, false, false);
        assert_eq!(page.entries.len(), 2);
        assert!(matches!(&page.entries[0], FeedEntry::Video(c) if c.id == "ddddddddddd"));
        assert!(matches!(&page.entries[1], FeedEntry::ShortsShelf(s)
                if s.title == "Shorts" && s.videos.len() == 1));

        // Category continuations (`discover_next` browse endpoint) parse the
        // same typed walk with the page-level token preserved.
        let continuation = parse_continuation_response(
            &json!({
                "onResponseReceivedEndpoints": [
                    {"appendContinuationItemsAction": {"continuationItems": [
                        lockup_video("fffffffffff"),
                        {"reelShelfRenderer": {"title": {"simpleText": "Shorts"}, "items": [
                            short_item("11111111111")
                        ]}},
                        {"continuationItemRenderer": {"continuationEndpoint": {
                            "continuationCommand": {"token": "category-next"}}
                        }}
                    ]}}
                ]
            }),
            "browse",
        )
        .expect("category continuation page");
        assert_eq!(continuation.entries.len(), 2);
        assert!(
            matches!(&continuation.entries[1], FeedEntry::ShortsShelf(s) if s.videos.len() == 1)
        );
        assert_eq!(continuation.continuation.as_deref(), Some("category-next"));
    }

    #[test]
    fn watch_related_entries_include_shorts_shelves() {
        // Live-verified watch `next` related shape: lockupViewModel results plus a
        // reelShelfRenderer Shorts shelf and a trailing continuation item.
        let page = parse_continuation_response(
            &json!({
                "onResponseReceivedEndpoints": [
                    {"appendContinuationItemsAction": {"continuationItems": [
                        lockup_video("aaaaaaaaaaa"),
                        lockup_video("bbbbbbbbbbb"),
                        {"reelShelfRenderer": {"title": {"simpleText": "Shorts"}, "items": [
                            short_item("cccccccccc1")
                        ]}},
                        {"continuationItemRenderer": {"continuationEndpoint": {
                            "continuationCommand": {"token": "next-related"}}}}
                    ]}}
                ]
            }),
            "next",
        )
        .expect("related continuation page");
        let kinds: Vec<&str> = page
            .entries
            .iter()
            .map(|entry| match entry {
                FeedEntry::Video(_) => "video",
                FeedEntry::Live(_) => "live",
                FeedEntry::Short(_) => "short",
                FeedEntry::ShortsShelf(_) => "shorts-shelf",
                FeedEntry::Shelf(_) => "shelf",
                FeedEntry::Playlist(_) => "playlist",
                FeedEntry::Mix(_) => "mix",
                FeedEntry::Channel(_) => "channel",
            })
            .collect();
        assert_eq!(kinds, ["video", "video", "shorts-shelf"]);
        // The page-level continuation wins over any nested shelf token (§11).
        assert_eq!(page.continuation.as_deref(), Some("next-related"));
    }

    #[test]
    fn nested_shelf_continuation_cannot_hijack_the_page_token() {
        // §11: a nested shelf continuation (deeper) must not win over the page-level
        // continuation item.
        let page = parse_search_page(&json!({
            "contents": {"twoColumnSearchResultsRenderer": {"primaryContents": [
                {"itemSectionRenderer": {"contents": [
                    {"shelfRenderer": {"title": {"simpleText": "Nested"}, "content": {
                        "horizontalListRenderer": {"items": [
                            lockup_video("aaaaaaaaaaa"),
                            {"continuationItemRenderer": {"continuationEndpoint": {
                                "continuationCommand": {"token": "shelf-token"}}}}
                        ]}}}},
                    {"videoRenderer": {"videoId": "bbbbbbbbbbb", "title": {"simpleText": "B"}}},
                    {"continuationItemRenderer": {"continuationEndpoint": {
                        "continuationCommand": {"token": "page-token"}}}}
                ]}}
            ]}}
        }));
        assert_eq!(page.continuation.as_deref(), Some("page-token"));
        // The shelf's own items still land as shelf leaves.
        let FeedEntry::Shelf(shelf) = &page.entries[0] else {
            panic!("shelf entry");
        };
        assert_eq!(shelf.entries.len(), 1);
    }

    #[test]
    fn unsupported_renderers_are_skipped_honestly() {
        let page = parse_search_page(&json!({
            "contents": {"twoColumnSearchResultsRenderer": {"primaryContents": [
                {"itemSectionRenderer": {"contents": [
                    // A shelf of entirely unsupported renderers is dropped, not fabricated.
                    {"shelfRenderer": {"title": {"simpleText": "Unknown"}, "content": {
                        "horizontalListRenderer": {"items": [
                            {"promotedSparklesWebRenderer": {"some": "ad"}},
                            {"unsupportedRenderer": {"a": "b"}}
                        ]}}}},
                    {"videoRenderer": {"videoId": "aaaaaaaaaaa", "title": {"simpleText": "Video A"}}}
                ]}}
            ]}}
        }));
        assert_eq!(page.entries.len(), 1);
        assert!(matches!(&page.entries[0], FeedEntry::Video(c) if c.id == "aaaaaaaaaaa"));
        // A shorts shelf with zero parseable items is dropped too.
        let empty_shelf = parse_search_page(&json!({
            "contents": {"twoColumnSearchResultsRenderer": {"primaryContents": [
                {"itemSectionRenderer": {"contents": [
                    {"reelShelfRenderer": {"title": {"simpleText": "Empty"}, "items": []}}
                ]}}
            ]}}
        }));
        assert!(empty_shelf.entries.is_empty());
    }

    #[test]
    fn legacy_cached_entry_json_still_deserializes() {
        // Offline cache compatibility: cached rows written by the pre-FP4.5D.11A.1
        // build (Video/Live/Playlist/Channel variants only) deserialize unchanged.
        let legacy = serde_json::json!([
            {"Video": {"id": "aaaaaaaaaaa", "title": "Video A", "channel": "C", "channel_id": "",
             "channel_avatar": "", "meta": "", "duration": "", "thumbnail_url": "",
             "is_short": false, "is_live": false, "is_upcoming": false, "unavailable": false}},
            {"Playlist": {"title": "P", "target": {"Playlist": "PLpppppppp1"},
             "owner": "o", "video_count": "", "thumb_url": ""}},
            {"Channel": {"title": "Ch", "target": {"Channel": "UC0123456789012345678901"},
             "owner": "o", "video_count": "", "thumb_url": ""}}
        ]);
        let entries: Vec<FeedEntry> = serde_json::from_value(legacy).expect("legacy rows load");
        assert_eq!(entries.len(), 3);
        assert!(matches!(&entries[0], FeedEntry::Video(c) if c.id == "aaaaaaaaaaa"));
        assert!(matches!(&entries[1], FeedEntry::Playlist(l) if l.title == "P"));
        assert!(matches!(&entries[2], FeedEntry::Channel(l) if l.title == "Ch"));
        // WatchDetails rows cached before `related_entries` existed load with an
        // empty list (serde default).
        let legacy_details = serde_json::json!({
            "title": "T", "channel": "C", "channel_id": "UC0123456789012345678901",
            "channel_handle": "", "channel_avatar": "", "channel_verified": false,
            "subscribers": "", "views": "", "likes": "", "published": "",
            "duration_text": "", "duration_secs": 0, "description": "", "hashtags": [],
            "chapters": [], "chapters_official": false, "is_live": false,
            "is_upcoming": false, "premiere_text": "", "playability_reason": "",
            "related": [], "comments_token": null
        });
        let details: crate::api::WatchDetails =
            serde_json::from_value(legacy_details).expect("legacy watch row loads");
        assert!(details.related_entries.is_empty());
    }

    #[test]
    fn playlist_detail_rows_parse_per_occurrence_set_video_ids_and_editability() {
        // A playlist detail page (`browse VL…`) in the classic layout: the
        // same video appears twice — a legitimate repeated entry — and each
        // occurrence carries its own genuine `setVideoId` (the identifier
        // YouTube's own `ACTION_REMOVE_VIDEO` targets, so removing one
        // occurrence preserves the other). The items container states
        // `isEditable` (the flag the maintained YouTube.js `PlaylistVideoList`
        // parser reads).
        let json = json!({
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{
                "tabRenderer": {
                    "selected": true,
                    "content": {"playlistVideoListRenderer": {
                        "playlistId": "PLdup000000000000001",
                        "isEditable": true,
                        "contents": [
                            {"playlistVideoRenderer": {
                                "videoId": "aqz-KE-bpKQ",
                                "setVideoId": "OCC1",
                                "title": {"simpleText": "First occurrence"},
                                "lengthSeconds": "61",
                                "isPlayable": true
                            }},
                            {"playlistVideoRenderer": {
                                "videoId": "aqz-KE-bpKQ",
                                "setVideoId": "OCC2",
                                "title": {"simpleText": "Second occurrence (repeat)"},
                                "lengthSeconds": "61",
                                "isPlayable": true
                            }},
                            {"playlistVideoRenderer": {
                                "videoId": "5qap5aO4i9A",
                                "title": {"simpleText": "Unrelated video"},
                                "lengthSeconds": "120",
                                "isPlayable": true
                            }}
                        ]
                    }}
                }
            }]}}
        });
        let page = parse_page_with_mode(&json, None, true, false);
        assert_eq!(
            page.videos.len(),
            3,
            "repeated entries preserved, order kept"
        );
        assert_eq!(page.videos[0].id, "aqz-KE-bpKQ");
        assert_eq!(page.videos[0].set_video_id.as_deref(), Some("OCC1"));
        assert_eq!(page.videos[1].id, "aqz-KE-bpKQ");
        assert_eq!(
            page.videos[1].set_video_id.as_deref(),
            Some("OCC2"),
            "the second occurrence keeps its own entry id"
        );
        assert_eq!(page.videos[2].set_video_id, None, "no invented ids");
        assert_eq!(
            page.editable,
            Some(true),
            "isEditable parsed from the container"
        );

        // A non-editable playlist (someone else's saved playlist) states it.
        let not_editable = json!({
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{
                "tabRenderer": {
                    "selected": true,
                    "content": {"playlistVideoListRenderer": {
                        "playlistId": "PLother0000000000000",
                        "isEditable": false,
                        "contents": [
                            {"playlistVideoRenderer": {
                                "videoId": "aqz-KE-bpKQ",
                                "setVideoId": "OCC9",
                                "title": {"simpleText": "Row"},
                                "isPlayable": true
                            }}
                        ]
                    }}
                }
            }]}}
        });
        let page = parse_page_with_mode(&not_editable, None, true, false);
        assert_eq!(page.editable, Some(false));
        assert_eq!(page.videos[0].set_video_id.as_deref(), Some("OCC9"));

        // The modern lockup-based playlist layout ships neither the flag nor
        // per-row setVideoIds — editability stays unknown (`None`) and rows
        // carry no invented ids; upstream stays the authority.
        let lockup_layout = json!({
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [{
                "tabRenderer": {
                    "selected": true,
                    "content": {"richGridRenderer": {"contents": [
                        {"richItemRenderer": {"content": {
                            "lockupViewModel": {
                                "contentId": "aqz-KE-bpKQ",
                                "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
                                "metadata": {"lockupMetadataViewModel": {
                                    "title": {"content": "Lockup row"},
                                    "metadata": {"contentMetadataViewModel": {"metadataRows": [
                                        {"metadataParts": [{"text": {"content": "Channel"}}]}
                                    ]}}
                                }}
                            }
                        }}}
                    ]}}
                }
            }]}}
        });
        let page = parse_page_with_mode(&lockup_layout, None, true, false);
        assert_eq!(page.editable, None);
        assert_eq!(page.videos[0].set_video_id, None);

        // Non-playlist feeds never carry a setVideoId (search rows).
        let search = parse_search_page(&json!({
            "contents": {"twoColumnSearchResultsRenderer": {"primaryContents": [
                {"itemSectionRenderer": {"contents": [
                    {"videoRenderer": {"videoId": "aaaaaaaaaaa", "title": {"simpleText": "V"}}}
                ]}}
            ]}}
        }));
        assert!(search.videos[0].set_video_id.is_none());
    }

    #[test]
    fn legacy_cached_video_card_json_without_set_video_id_deserializes() {
        // Offline cache compatibility: VideoCard rows written by the
        // pre-playlist-management build load unchanged (serde default None).
        let legacy = serde_json::json!([
            {"id": "aaaaaaaaaaa", "title": "Video A", "channel": "C", "channel_id": "",
             "channel_avatar": "", "meta": "", "duration": "", "thumbnail_url": "",
             "is_short": false, "is_live": false, "is_upcoming": false, "unavailable": false}
        ]);
        let cards: Vec<VideoCard> = serde_json::from_value(legacy).expect("legacy cards load");
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].set_video_id, None);
    }
}
