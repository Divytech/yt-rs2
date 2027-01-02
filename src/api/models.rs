use super::discovery::FeedEntry;

#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct VideoCard {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub channel_id: String,
    pub channel_avatar: String,
    pub meta: String,
    pub duration: String,
    pub thumbnail_url: String,
    pub is_short: bool,
    pub is_live: bool,
    pub is_upcoming: bool,
    pub unavailable: bool,
    /// The genuine per-occurrence playlist-entry identifier
    /// (`playlistVideoRenderer.setVideoId`) — present only on
    /// playlist-detail rows, where it identifies one specific entry of the
    /// playlist (YouTube's own `ACTION_REMOVE_VIDEO` targets it so removing
    /// one occurrence preserves every other occurrence of the same video).
    /// `None` everywhere else.
    pub set_video_id: Option<String>,
}

/// Signed-out Home Feed Part B2: one genuine related-recommendation page for
/// a guest seed — the watch page's typed mixed-content related entries plus
/// the watch page's own related `continuation` token (None when the upstream
/// list has no continuation). The token is upstream-provided only; the guest
/// flow never fabricates one.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct GuestRelatedPage {
    /// Typed ordered entries (videos, live, Shorts shelves, playlists,
    /// mixes, channels) in upstream order.
    pub entries: Vec<FeedEntry>,
    /// The genuine upstream continuation token for this related list, when
    /// the watch page advertised one.
    pub continuation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Chapter {
    pub label: String,
    pub title: String,
    pub secs: f64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct CommentSortOption {
    pub label: String,
    pub token: String,
    pub selected: bool,
}

#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct WatchDetails {
    pub title: String,
    pub channel: String,
    pub channel_id: String,
    pub channel_handle: String,
    pub channel_avatar: String,
    pub channel_verified: bool,
    pub subscribers: String,
    pub views: String,
    pub likes: String,
    pub published: String,
    pub duration_text: String,
    pub duration_secs: u64,
    pub description: String,
    pub hashtags: Vec<String>,
    pub chapters: Vec<Chapter>,
    pub chapters_official: bool,
    pub is_live: bool,
    pub is_upcoming: bool,
    pub premiere_text: String,
    pub playability_reason: String,
    pub related: Vec<VideoCard>,
    #[serde(skip)]
    pub related_token: Option<String>,
    pub comments_token: Option<String>,
    #[serde(skip)]
    pub comment_sorts: Vec<CommentSortOption>,
    #[serde(skip)]
    pub live_chat_token: Option<String>,
    /// FP4.6C: authenticated Google-account subscription state for `channel_id` as
    /// stated by the watch (`next`) response's own `subscribeButtonRenderer`
    /// (`Some(true)`/`Some(false)` only when the response was answered logged-in;
    /// `None` = unknown/unavailable). Never persisted meaningfully: the video-meta
    /// cache is only written while signed out, where this is always `None`.
    #[serde(default)]
    pub account_subscribed: Option<bool>,
    /// FP4.6D: the authenticated Google-account rating for this video as stated by
    /// the watch (`next`) response's own like button entity (`likeStatusEntity`,
    /// values `LIKE` / `DISLIKE` / `INDIFFERENT` — live-verified vocabulary).
    /// `Some(..)` only when the response was answered logged-in and the entity
    /// key binds to this video; `None` = unknown/unavailable (never inferred
    /// from counts, caches or the Liked-videos list). Never persisted
    /// meaningfully: the video-meta cache is only written while signed out,
    /// where this is always `None`.
    #[serde(default)]
    pub account_rating: Option<AccountRating>,
    /// FP4.5D.11A.1: the Watch page's related recommendations as typed, ordered
    /// mixed-content entries (videos, live, shorts, Shorts shelves, playlists,
    /// mixes, channels) in exact upstream order; the legacy `related` list is a
    /// video-only projection. Rows cached before this field deserialize with an
    /// empty list (the legacy projection still renders them exactly as before).
    #[serde(default)]
    pub related_entries: Vec<FeedEntry>,
}

/// FP4.6D: the authenticated Google-account rating of one video, parsed from
/// verified upstream response fields only (see `api::account_ratings`).
/// `Unrated` is the response's explicit "the account holds no rating"
/// (`INDIFFERENT`); the absence of a verified answer is modeled by
/// `Option<AccountRating>::None` (Unknown), never by guessing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AccountRating {
    Liked,
    Disliked,
    Unrated,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Comment {
    pub id: String,
    pub author: String,
    pub author_avatar: String,
    pub published: String,
    pub likes: String,
    pub text: String,
    pub reply_token: Option<String>,
    pub is_pinned: bool,
    pub is_hearted: bool,
    pub is_edited: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ChannelExternalLink {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ChannelAbout {
    pub country: String,
    pub joined: String,
    pub total_views: String,
    pub video_count: String,
    pub subscriber_count: String,
    pub phone_verified: String,
    pub display_url: String,
    pub canonical_url: String,
    pub external_links: Vec<ChannelExternalLink>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PollChoice {
    pub text: String,
    pub votes: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CommunityPost {
    pub id: String,
    pub author: String,
    pub author_avatar: String,
    pub published: String,
    pub text: String,
    pub likes: String,
    pub reply_count: String,
    pub image_url: Option<String>,
    pub poll_total_votes: String,
    pub poll_choices: Vec<PollChoice>,
    pub attached_video: Option<VideoCard>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LiveChatMessage {
    pub id: String,
    pub author: String,
    pub badges: String,
    pub text: String,
    pub timestamp: String,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DynamicRange {
    #[default]
    Sdr,
    Hlg,
    Hdr10,
}

impl DynamicRange {
    pub fn is_hdr(self) -> bool {
        !matches!(self, Self::Sdr)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaFormat {
    pub itag: u64,
    pub is_video: bool,
    pub codec: String,
    pub width: u64,
    pub height: u64,
    /// FP4.7: the advertised quality tier (the `1080` in `1080p60`) — independent of
    /// physical dimensions. A 2:1 1080p stream is 1920x960, a 4:3 2160p stream is
    /// 2880x2160 and an ultrawide 2160p stream is 3840x1608; raw pixel height
    /// misclassifies all of these. Populated from the upstream `qualityLabel`
    /// (`adaptiveFormats`) or `format_note` (yt-dlp) when present and sane, else from
    /// a conservative aspect-aware dimension classification. `0` = unknown (audio
    /// formats, video formats with neither a usable label nor dimensions). Physical
    /// `width`/`height` always keep the actual decoded dimensions.
    pub quality_tier: u64,
    pub fps: u64,
    pub bitrate: u64,
    pub content_length: Option<u64>,
    pub dynamic_range: DynamicRange,
    pub bit_depth: u8,
    pub audio_lang: Option<String>,
    pub audio_label: Option<String>,
    pub is_default_audio: bool,
    pub url: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CaptionTrack {
    pub lang: String,
    pub label: String,
    pub base_url: String,
    pub is_auto: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CaptionTranslationLang {
    pub code: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptionCue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SkipSegment {
    pub category: String,
    pub start: f64,
    pub end: f64,
}

/// D4B.1: how a resolved video's broadcast metadata classifies it.
///
/// Distinguishes the five broadcast states the backend must tell apart so
/// consumers do not misread *historical* livestream metadata (`videoDetails
/// .isLiveContent`, which stays `true` forever on the archive VOD of a
/// finished broadcast) as an *active* broadcast:
///
/// * [`BroadcastKind::Finite`] and [`BroadcastKind::ArchivedLive`] are both
///   confirmed finite media — they play and download through the ordinary
///   finite-video lifecycle (normal seeking, normal EOF/completion, normal
///   download eligibility subject to authorization and format
///   availability). `ArchivedLive` additionally records that the video has
///   livestream history, which stays useful for display ("was live").
/// * [`BroadcastKind::ActiveLive`] keeps the WIN-FP4-LIVE-001 live
///   lifecycle (live-edge reload, `LiveEof` as an interruption, live
///   recovery instead of autoplay, live download restrictions).
/// * [`BroadcastKind::Upcoming`] and [`BroadcastKind::Ambiguous`] are the
///   conservative buckets: an upcoming or scheduled broadcast, and
///   contradictory/missing metadata that cannot confirm a completed finite
///   object, are never treated as completed downloadable media.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BroadcastKind {
    /// Ordinary finite video (no livestream metadata at all).
    #[default]
    Finite,
    /// Completed/archived broadcast: historical `isLiveContent` metadata,
    /// not currently live, not upcoming, and finite media is available.
    /// Behaves exactly like [`BroadcastKind::Finite`] everywhere.
    ArchivedLive,
    /// Currently active broadcast (`videoDetails.isLive`).
    ActiveLive,
    /// Upcoming or scheduled broadcast (`videoDetails.isUpcoming`).
    Upcoming,
    /// Contradictory broadcast metadata: historical livestream metadata is
    /// present but no finite media confirms a completed broadcast. Handled
    /// conservatively (not eligible as completed media).
    Ambiguous,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PlayerStreams {
    pub video_id: String,
    pub title: String,
    pub author: String,
    pub is_live: bool,
    /// WIN-FP4-LIVE-001: strictly an *active* broadcast (`videoDetails.isLive`), without the
    /// `isLiveContent` fallback used by `is_live` (which stays `true` forever on the archive
    /// VOD of a finished stream). Only an active broadcast may treat EOF as a temporary
    /// interruption; a past-live VOD completes like any normal video.
    pub is_active_live: bool,
    /// D4B.1: `videoDetails.isUpcoming` (or yt-dlp `live_status == "is_upcoming"`).
    /// An upcoming or scheduled broadcast must never be classified as a
    /// completed/archived one even though its `isLiveContent` is already `true`.
    pub is_upcoming: bool,
    /// D4B.1 (DVR pass): `videoDetails.isLiveDvrEnabled` — the broadcast
    /// supports DVR-window seeking while active. Only meaningful together
    /// with `is_active_live`; it never changes `broadcast_kind()` (an active
    /// DVR broadcast stays `ActiveLive` for EOF/downloads) and on its own it
    /// grants no seek: the app additionally requires the target to fall
    /// inside mpv's reported seekable ranges.
    pub is_live_dvr_enabled: bool,
    pub videos: Vec<MediaFormat>,
    pub audios: Vec<MediaFormat>,
    pub hls_manifest_url: Option<String>,
    pub captions: Vec<CaptionTrack>,
    pub translation_languages: Vec<CaptionTranslationLang>,
    pub playback_ua: String,
}

impl PlayerStreams {
    /// D4B.1: classify the broadcast state of this resolved video from its
    /// own metadata (see [`BroadcastKind`]).
    ///
    /// The rules, in order:
    ///
    /// 1. `is_active_live` (strict `videoDetails.isLive`) wins first — an
    ///    active broadcast always follows the live lifecycle.
    /// 2. `is_upcoming` (`videoDetails.isUpcoming`) is next — a scheduled
    ///    broadcast has `isLiveContent == true` but is not completed media.
    /// 3. `is_live` without the two above is only reachable through the
    ///    legacy `isLiveContent` fallback (historical livestream metadata).
    ///    With finite media (adaptive video or audio formats) backing it,
    ///    that is a completed/archived broadcast; without finite media the
    ///    metadata is contradictory and classified conservatively.
    /// 4. Anything else is an ordinary finite video.
    pub fn broadcast_kind(&self) -> BroadcastKind {
        if self.is_active_live {
            return BroadcastKind::ActiveLive;
        }
        if self.is_upcoming {
            return BroadcastKind::Upcoming;
        }
        if self.is_live {
            if !self.videos.is_empty() || !self.audios.is_empty() {
                return BroadcastKind::ArchivedLive;
            }
            return BroadcastKind::Ambiguous;
        }
        BroadcastKind::Finite
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RichToken {
    Text(String),
    Url { display: String, target: String },
    YouTube { display: String, raw: String },
    Hashtag(String),
    Timestamp { label: String, secs: f64 },
}

pub fn parse_rich_tokens(input: &str) -> Vec<RichToken> {
    let mut tokens = Vec::new();
    let mut text_buf = String::new();
    let flush_text = |buf: &mut String, out: &mut Vec<RichToken>| {
        if !buf.is_empty() {
            out.push(RichToken::Text(std::mem::take(buf)));
        }
    };
    for line in input.split_inclusive('\n') {
        for piece in line.split_inclusive(char::is_whitespace) {
            let ws_len = piece
                .chars()
                .rev()
                .take_while(|c| c.is_whitespace())
                .map(char::len_utf8)
                .sum::<usize>();
            let (word, ws) = piece.split_at(piece.len() - ws_len);
            if !word.is_empty() {
                let lead = word
                    .chars()
                    .take_while(|c| matches!(c, '(' | '[' | '"' | '\''))
                    .map(char::len_utf8)
                    .sum::<usize>();
                let tail = word[lead..]
                    .chars()
                    .rev()
                    .take_while(|c| {
                        matches!(c, ')' | ']' | ',' | '.' | ';' | '!' | '?' | '"' | '\'')
                    })
                    .map(char::len_utf8)
                    .sum::<usize>();
                let core_end = word.len() - tail;
                let (prefix, core, suffix) =
                    (&word[..lead], &word[lead..core_end], &word[core_end..]);
                let parsed = if let Some(secs) = super::browse_parse::parse_timestamp_secs(core) {
                    Some(RichToken::Timestamp {
                        label: core.to_owned(),
                        secs,
                    })
                } else if (core.starts_with("https://") || core.starts_with("http://"))
                    && let Some(clean) = super::links::sanitize_external_https_url(core)
                {
                    if super::links::parse_youtube_link(&clean).is_some() {
                        Some(RichToken::YouTube {
                            display: core.to_owned(),
                            raw: clean,
                        })
                    } else {
                        Some(RichToken::Url {
                            display: core.to_owned(),
                            target: clean,
                        })
                    }
                } else if let Some(tag) = core.strip_prefix('#')
                    && (2..=48).contains(&tag.len())
                    && tag.chars().all(|c| c.is_alphanumeric() || c == '_')
                {
                    Some(RichToken::Hashtag(core.to_owned()))
                } else {
                    None
                };
                if let Some(tok) = parsed {
                    text_buf.push_str(prefix);
                    flush_text(&mut text_buf, &mut tokens);
                    tokens.push(tok);
                    text_buf.push_str(suffix);
                } else {
                    text_buf.push_str(word);
                }
            }
            text_buf.push_str(ws);
        }
    }
    flush_text(&mut text_buf, &mut tokens);
    tokens
}

#[derive(Debug, Clone)]
pub struct WatchLoad {
    pub streams: PlayerStreams,
    pub details: WatchDetails,
}

#[derive(Debug, Clone)]
pub struct ResolvedPlayback {
    pub streams: PlayerStreams,
    pub search_hits: Vec<VideoCard>,
}

pub fn is_video_id(input: &str) -> bool {
    input.len() == 11
        && input
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn parse_video_id_input(input: &str) -> Option<String> {
    match super::parse_youtube_link(input)? {
        super::YouTubeLink::Video(link) => Some(link.id),
        super::YouTubeLink::Remote(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_video_id_from_urls_and_raw_ids() {
        assert_eq!(
            parse_video_id_input("5C_HPTJg5ek").as_deref(),
            Some("5C_HPTJg5ek")
        );
        assert_eq!(
            parse_video_id_input("https://www.youtube.com/watch?v=5C_HPTJg5ek&t=12s").as_deref(),
            Some("5C_HPTJg5ek")
        );
        assert_eq!(
            parse_video_id_input("https://youtu.be/LXb3EKWsInQ?si=abc").as_deref(),
            Some("LXb3EKWsInQ")
        );
        assert_eq!(
            parse_video_id_input("https://youtube.com/shorts/abcDEF123_-?feature=share").as_deref(),
            Some("abcDEF123_-")
        );
        assert_eq!(parse_video_id_input("rust programming"), None);
    }
}
