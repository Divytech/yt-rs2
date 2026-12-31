use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::api::is_channel_id;
use crate::mpv::ToneMapping;
use crate::streams::net::{BufferProfile, PowerMode};
use crate::streams::quality::QualityMode;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoplayPolicy {
    Off,
    #[default]
    QueueOrPlaylist,
    Related,
    QueueThenRelated,
}

impl AutoplayPolicy {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::QueueOrPlaylist => "queue",
            Self::Related => "related",
            Self::QueueThenRelated => "both",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s.trim() {
            "off" => Self::Off,
            "related" => Self::Related,
            "both" => Self::QueueThenRelated,
            _ => Self::QueueOrPlaylist,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::QueueOrPlaylist => "Queue / Playlist Only",
            Self::Related => "Related Videos Only",
            Self::QueueThenRelated => "Queue Then Related",
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatMode {
    #[default]
    Off,
    One,
    All,
}

impl RepeatMode {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::One => "one",
            Self::All => "all",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s.trim() {
            "one" => Self::One,
            "all" => Self::All,
            _ => Self::Off,
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Repeat: Off",
            Self::One => "Repeat: One",
            Self::All => "Repeat: Queue",
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QueueEntry {
    pub video_id: String,
    pub title: String,
    pub channel_name: String,
    pub duration: String,
    pub thumb_url: String,
    pub manual: bool,
    #[serde(skip)]
    pub unavailable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileSummary {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileSettings {
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub quality_mode: QualityModeSetting,
    pub shorts_quality_mode: QualityModeSetting,
    pub max_auto_height: Option<u64>,
    pub preferred_codec: Option<String>,
    pub hwdec_enabled: bool,
    pub audio_lang: Option<String>,
    pub captions_enabled: bool,
    pub caption_lang: Option<String>,
    pub sub_font_scale: f32,
    pub sub_bottom_margin: f32,
    pub sub_bg_alpha: u8,
    pub sponsor_skip: bool,
    pub sb_categories: String,
    pub sb_excluded_channels: Vec<String>,
    pub ryd_enabled: bool,
    pub dearrow_enabled: bool,
    pub buffer_profile: BufferProfileSetting,
    pub power_mode: PowerModeSetting,
    pub background_playback: bool,
    pub tone_mapping: ToneMappingSetting,
    pub interpolation: bool,
    pub loudnorm: bool,
    pub autoplay_next: bool,
    pub autoplay_policy: AutoplayPolicy,
    pub persist_queue: bool,
    pub loop_enabled: bool,
    pub record_watch_history: bool,
    pub record_search_history: bool,
    pub auto_resume: bool,
    pub history_retention_days: Option<u32>,
    pub search_history_limit: usize,
    pub private_mode: bool,
    pub hide_shorts: bool,
    pub hide_watched: bool,
    pub hide_upcoming: bool,
    pub blocked_channels: Vec<String>,
    pub blocked_keywords: Vec<String>,
    /// Last successfully used external download destination folder (D2B):
    /// prefilled by the Download dialog and updated when an external
    /// download is enqueued. Empty = nothing remembered yet. Per profile.
    pub downloads_external_dir: String,
}

impl Default for ProfileSettings {
    fn default() -> Self {
        Self {
            volume: 100.0,
            muted: false,
            speed: 1.0,
            quality_mode: QualityModeSetting::Auto,
            shorts_quality_mode: QualityModeSetting::Auto,
            max_auto_height: None,
            preferred_codec: None,
            hwdec_enabled: true,
            audio_lang: None,
            captions_enabled: false,
            caption_lang: None,
            sub_font_scale: 1.0,
            sub_bottom_margin: 20.0,
            sub_bg_alpha: 205,
            sponsor_skip: true,
            sb_categories: "sponsor,selfpromo,intro,outro".to_owned(),
            sb_excluded_channels: Vec::new(),
            ryd_enabled: false,
            dearrow_enabled: false,
            buffer_profile: BufferProfileSetting::Balanced,
            power_mode: PowerModeSetting::Balanced,
            background_playback: true,
            tone_mapping: ToneMappingSetting::Hable,
            interpolation: false,
            loudnorm: false,
            autoplay_next: false,
            autoplay_policy: AutoplayPolicy::QueueOrPlaylist,
            persist_queue: true,
            loop_enabled: false,
            record_watch_history: true,
            record_search_history: true,
            auto_resume: true,
            history_retention_days: None,
            search_history_limit: 100,
            private_mode: false,
            hide_shorts: false,
            hide_watched: false,
            hide_upcoming: false,
            blocked_channels: Vec::new(),
            blocked_keywords: Vec::new(),
            downloads_external_dir: String::new(),
        }
    }
}

impl ProfileSettings {
    pub fn sanitized(mut self) -> Self {
        if !self.volume.is_finite() {
            self.volume = 100.0;
        }
        self.volume = self.volume.clamp(0.0, 100.0);
        if !self.speed.is_finite() {
            self.speed = 1.0;
        }
        self.speed = self.speed.clamp(0.25, 2.0);
        self.max_auto_height = self.max_auto_height.filter(|&h| (144..=4320).contains(&h));
        self.preferred_codec = self.preferred_codec.and_then(|c| {
            let clean = c.trim().to_ascii_lowercase();
            matches!(clean.as_str(), "av01" | "vp9" | "avc1").then_some(clean)
        });
        self.audio_lang = self
            .audio_lang
            .map(|s| s.trim().chars().take(16).collect::<String>())
            .filter(|s| !s.is_empty());
        self.caption_lang = self
            .caption_lang
            .map(|s| s.trim().chars().take(16).collect::<String>())
            .filter(|s| !s.is_empty());
        if !self.sub_font_scale.is_finite() {
            self.sub_font_scale = 1.0;
        }
        self.sub_font_scale = self.sub_font_scale.clamp(0.6, 2.0);
        if !self.sub_bottom_margin.is_finite() {
            self.sub_bottom_margin = 20.0;
        }
        self.sub_bottom_margin = self.sub_bottom_margin.clamp(4.0, 160.0);
        self.sb_categories = crate::api::parse_sb_categories(&self.sb_categories).join(",");
        self.sb_excluded_channels.retain(|c| is_channel_id(c));
        self.sb_excluded_channels.truncate(256);
        self.blocked_channels
            .retain(|c| !c.trim().is_empty() && c.len() <= 128 && !c.chars().any(char::is_control));
        self.blocked_channels.truncate(256);
        self.blocked_keywords = self
            .blocked_keywords
            .into_iter()
            .map(|k| k.trim().chars().take(64).collect::<String>())
            .filter(|k| !k.is_empty() && !k.chars().any(char::is_control))
            .take(128)
            .collect();
        self.history_retention_days = self.history_retention_days.map(|d| d.clamp(1, 3650));
        self.search_history_limit = self.search_history_limit.clamp(10, 1000);
        // Remembered external download folder: absolute paths only (the
        // enqueue path validates existence separately — a folder that went
        // missing between runs is simply not prefilled, never fatal).
        self.downloads_external_dir = self
            .downloads_external_dir
            .trim()
            .chars()
            .take(1024)
            .filter(|c| !c.is_control())
            .collect::<String>();
        if !std::path::Path::new(&self.downloads_external_dir).is_absolute() {
            self.downloads_external_dir.clear();
        }
        self
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QualityModeSetting {
    #[default]
    Auto,
    BestAvailable,
    DataSaver,
    BatterySaver,
    Manual {
        height: u64,
        fps: Option<u64>,
    },
    Hls,
}

impl From<QualityMode> for QualityModeSetting {
    fn from(m: QualityMode) -> Self {
        match m {
            QualityMode::Auto => Self::Auto,
            QualityMode::BestAvailable => Self::BestAvailable,
            QualityMode::DataSaver => Self::DataSaver,
            QualityMode::BatterySaver => Self::BatterySaver,
            QualityMode::Manual { height, fps } => Self::Manual { height, fps },
            QualityMode::Hls => Self::Hls,
        }
    }
}

impl From<QualityModeSetting> for QualityMode {
    fn from(s: QualityModeSetting) -> Self {
        match s {
            QualityModeSetting::Auto => Self::Auto,
            QualityModeSetting::BestAvailable => Self::BestAvailable,
            QualityModeSetting::DataSaver => Self::DataSaver,
            QualityModeSetting::BatterySaver => Self::BatterySaver,
            QualityModeSetting::Manual { height, fps } => Self::Manual { height, fps },
            QualityModeSetting::Hls => Self::Hls,
        }
    }
}

impl QualityModeSetting {
    pub fn as_db_str(self) -> String {
        match self {
            Self::Auto => "auto".into(),
            Self::BestAvailable => "best".into(),
            Self::DataSaver => "datasaver".into(),
            Self::BatterySaver => "batterysaver".into(),
            Self::Hls => "hls".into(),
            Self::Manual {
                height,
                fps: Some(f),
            } => format!("manual:{height}p{f}"),
            Self::Manual { height, fps: None } => format!("manual:{height}p"),
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s.trim() {
            "best" => Self::BestAvailable,
            "datasaver" => Self::DataSaver,
            "batterysaver" => Self::BatterySaver,
            "hls" => Self::Hls,
            other => {
                if let Some(rest) = other.strip_prefix("manual:")
                    && let Some((h, f)) = rest.split_once('p')
                    && let Ok(height) = h.parse::<u64>()
                    && (144..=4320).contains(&height)
                {
                    let fps = f.parse::<u64>().ok().filter(|&v| (1..=240).contains(&v));
                    return Self::Manual { height, fps };
                }
                Self::Auto
            }
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BufferProfileSetting {
    LowLatency,
    #[default]
    Balanced,
    Unstable,
    MemorySaver,
}

impl From<BufferProfile> for BufferProfileSetting {
    fn from(b: BufferProfile) -> Self {
        match b {
            BufferProfile::LowLatency => Self::LowLatency,
            BufferProfile::Balanced => Self::Balanced,
            BufferProfile::Unstable => Self::Unstable,
            BufferProfile::MemorySaver => Self::MemorySaver,
        }
    }
}

impl From<BufferProfileSetting> for BufferProfile {
    fn from(s: BufferProfileSetting) -> Self {
        match s {
            BufferProfileSetting::LowLatency => Self::LowLatency,
            BufferProfileSetting::Balanced => Self::Balanced,
            BufferProfileSetting::Unstable => Self::Unstable,
            BufferProfileSetting::MemorySaver => Self::MemorySaver,
        }
    }
}

impl BufferProfileSetting {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::LowLatency => "low",
            Self::Balanced => "balanced",
            Self::Unstable => "unstable",
            Self::MemorySaver => "memory",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s.trim() {
            "low" => Self::LowLatency,
            "unstable" => Self::Unstable,
            "memory" => Self::MemorySaver,
            _ => Self::Balanced,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerModeSetting {
    #[default]
    Balanced,
    BatterySaver,
    MaxPerformance,
}

impl From<PowerMode> for PowerModeSetting {
    fn from(p: PowerMode) -> Self {
        match p {
            PowerMode::Balanced => Self::Balanced,
            PowerMode::BatterySaver => Self::BatterySaver,
            PowerMode::MaxPerformance => Self::MaxPerformance,
        }
    }
}

impl From<PowerModeSetting> for PowerMode {
    fn from(s: PowerModeSetting) -> Self {
        match s {
            PowerModeSetting::Balanced => Self::Balanced,
            PowerModeSetting::BatterySaver => Self::BatterySaver,
            PowerModeSetting::MaxPerformance => Self::MaxPerformance,
        }
    }
}

impl PowerModeSetting {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Balanced => "balanced",
            Self::BatterySaver => "battery",
            Self::MaxPerformance => "max",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s.trim() {
            "battery" => Self::BatterySaver,
            "max" => Self::MaxPerformance,
            _ => Self::Balanced,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToneMappingSetting {
    #[default]
    Hable,
    Bt2390,
    Mobius,
    Reinhard,
    Clip,
    Auto,
}

impl From<ToneMapping> for ToneMappingSetting {
    fn from(t: ToneMapping) -> Self {
        match t {
            ToneMapping::Hable => Self::Hable,
            ToneMapping::Bt2390 => Self::Bt2390,
            ToneMapping::Mobius => Self::Mobius,
            ToneMapping::Reinhard => Self::Reinhard,
            ToneMapping::Clip => Self::Clip,
            ToneMapping::Auto => Self::Auto,
        }
    }
}

impl From<ToneMappingSetting> for ToneMapping {
    fn from(s: ToneMappingSetting) -> Self {
        match s {
            ToneMappingSetting::Hable => Self::Hable,
            ToneMappingSetting::Bt2390 => Self::Bt2390,
            ToneMappingSetting::Mobius => Self::Mobius,
            ToneMappingSetting::Reinhard => Self::Reinhard,
            ToneMappingSetting::Clip => Self::Clip,
            ToneMappingSetting::Auto => Self::Auto,
        }
    }
}

impl ToneMappingSetting {
    pub fn as_db_str(self) -> &'static str {
        ToneMapping::from(self).as_mpv()
    }

    pub fn from_db_str(s: &str) -> Self {
        match s.trim() {
            "bt.2390" => Self::Bt2390,
            "mobius" => Self::Mobius,
            "reinhard" => Self::Reinhard,
            "clip" => Self::Clip,
            "auto" => Self::Auto,
            _ => Self::Hable,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub video_id: String,
    pub channel_id: String,
    pub title: String,
    pub channel_name: String,
    pub thumb_url: String,
    pub duration_secs: f64,
    pub position_secs: f64,
    pub progress: f64,
    pub completed: bool,
    pub last_watched_at: i64,
    pub watch_count: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WatchRecordInput {
    pub video_id: String,
    pub channel_id: String,
    pub title: String,
    pub channel_name: String,
    pub thumb_url: String,
    pub duration_secs: f64,
    pub position_secs: f64,
    pub last_watched_at: Option<i64>,
    pub retention_days: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResumeEntry {
    pub video_id: String,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub completed: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubscriptionSort {
    Recent,
    Name,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalSubscription {
    pub channel_id: String,
    pub channel_name: String,
    pub avatar_url: String,
    pub handle: String,
    pub group_name: String,
    pub subscribed_at: i64,
    pub last_checked_at: i64,
    pub latest_video_id: Option<String>,
    pub latest_title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubFeedItem {
    pub video_id: String,
    pub channel_id: String,
    pub title: String,
    pub channel_name: String,
    pub meta: String,
    pub duration: String,
    pub thumb_url: String,
    pub discovered_at: i64,
}

/// Signed-out Home Feed Part B1: the bounded guest-feed inputs read from the
/// active profile — recent watch-history seeds plus the bounded
/// already-watched id filter set. Both stay on-device; only the seed ids ever
/// travel to YouTube (one `videoId` per related request).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuestHistorySeeds {
    /// Recent watched video ids, most recently watched first (B1 recency is
    /// the relevance proxy), bounded by the guest seed budget.
    pub seeds: Vec<String>,
    /// Bounded recent watched ids used to suppress already-watched
    /// recommendations locally.
    pub watched: HashSet<String>,
}

/// Signed-out Home Feed Part B1: the cached recent subscription-feed rows for
/// the guest feed plus the bounded channel list a guest refresh should check.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuestSubFeed {
    /// Recent uploads from locally subscribed channels, latest first.
    pub items: Vec<SubFeedItem>,
    /// Subscribed channels to re-check, oldest-checked first (may be empty
    /// when nothing needs a check).
    pub refresh_channels: Vec<String>,
    /// Signed-out Home Feed Part B2: the active profile's genuine cached
    /// channel avatars (`subscriptions.avatar_url`, populated by the existing
    /// channel-refresh path), keyed by channel id — on-device artwork for
    /// guest cards without per-video network requests.
    pub channel_avatars: std::collections::HashMap<String, String>,
}

/// Parses a relative upload age (e.g. `"34 minutes ago"`, `"1h ago"`,
/// `"Streamed live 2 hours ago"`, `"14K views · 2 days ago"`, `"just now"`)
/// into elapsed seconds.
pub fn parse_relative_age_secs(text: &str) -> Option<i64> {
    let unit_secs = |unit: &str| match unit {
        "second" | "seconds" | "sec" | "secs" | "s" => Some(1_i64),
        "minute" | "minutes" | "min" | "mins" | "m" => Some(60),
        "hour" | "hours" | "hr" | "hrs" | "h" => Some(3_600),
        "day" | "days" | "d" => Some(86_400),
        "week" | "weeks" | "wk" | "wks" | "w" => Some(7 * 86_400),
        "month" | "months" | "mo" | "mos" => Some(30 * 86_400),
        "year" | "years" | "yr" | "yrs" | "y" => Some(365 * 86_400),
        _ => None,
    };
    for raw_seg in text.split(['·', '•', '|']) {
        let seg = raw_seg.trim().to_ascii_lowercase();
        if seg.is_empty() {
            continue;
        }
        if seg == "just now" || seg == "moments ago" || seg == "less than a minute ago" {
            return Some(0);
        }
        let tokens: Vec<&str> = seg.split_whitespace().collect();
        for (i, tok) in tokens.iter().enumerate() {
            if *tok == "ago" {
                if i >= 2
                    && let Ok(n) = tokens[i - 2].parse::<i64>()
                    && n >= 0
                    && let Some(mult) = unit_secs(tokens[i - 1])
                {
                    return Some(n.saturating_mul(mult));
                }
                if i >= 1 {
                    let prev = tokens[i - 1];
                    let split = prev.find(|c: char| !c.is_ascii_digit()).unwrap_or(0);
                    if split > 0
                        && let Ok(n) = prev[..split].parse::<i64>()
                        && let Some(mult) = unit_secs(&prev[split..])
                    {
                        return Some(n.saturating_mul(mult));
                    }
                }
            }
        }
    }
    None
}

/// Sort key placing active live streams first, then videos ordered by newest
/// estimated upload time (`discovered_at - age_secs`), then items with no
/// parseable upload age (falling back to `discovered_at` descending).
pub fn sub_feed_sort_key(item: &SubFeedItem) -> (u8, std::cmp::Reverse<i64>) {
    let text = if item.meta.is_empty() {
        item.channel_name.as_str()
    } else {
        item.meta.as_str()
    };
    let is_live = item.duration.eq_ignore_ascii_case("LIVE")
        || text.split(['·', '•', '|']).any(|s| {
            let t = s.trim();
            t.eq_ignore_ascii_case("live") || t.to_ascii_lowercase().contains("watching")
        });
    if is_live {
        return (0, std::cmp::Reverse(item.discovered_at));
    }
    if let Some(age) = parse_relative_age_secs(text) {
        return (1, std::cmp::Reverse(item.discovered_at.saturating_sub(age)));
    }
    (2, std::cmp::Reverse(item.discovered_at))
}

/// Stably sorts local subscription feed items across all channels newest-first.
pub fn sort_sub_feed_latest(items: &mut [SubFeedItem]) {
    items.sort_by_key(sub_feed_sort_key);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollectionKind {
    Playlist,
    WatchLater,
    Favorites,
}

impl CollectionKind {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Playlist => "playlist",
            Self::WatchLater => "watch_later",
            Self::Favorites => "favorites",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s {
            "watch_later" => Self::WatchLater,
            "favorites" => Self::Favorites,
            _ => Self::Playlist,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectionSummary {
    pub id: i64,
    pub kind: CollectionKind,
    pub name: String,
    pub item_count: usize,
    pub updated_at: i64,
    #[serde(default)]
    pub cover_thumb_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CollectionMove {
    Up,
    Down,
    Onto(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectionItem {
    pub id: i64,
    pub collection_id: i64,
    pub video_id: String,
    pub position: i64,
    pub title: String,
    pub channel_name: String,
    pub duration: String,
    pub thumb_url: String,
    pub added_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHistoryItem {
    pub query: String,
    pub searched_at: i64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct VideoLibraryFlags {
    pub in_watch_later: bool,
    pub in_favorites: bool,
    pub subscribed_channel: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StorageStats {
    pub library_db_bytes: u64,
    pub cache_db_bytes: u64,
    pub thumb_disk_bytes: u64,
    pub thumb_disk_count: u64,
    pub meta_entry_count: u64,
    pub history_count: u64,
    pub subscription_count: u64,
    pub playlist_count: u64,
    pub backup_count: u64,
}

#[derive(Debug, Clone)]
pub struct ProfileSnapshot {
    pub profile_id: i64,
    pub profiles: Vec<ProfileSummary>,
    pub settings: ProfileSettings,
    pub collections: Vec<CollectionSummary>,
    pub history: Vec<HistoryEntry>,
    pub watched_ids: HashSet<String>,
    pub subscriptions: Vec<LocalSubscription>,
    pub sub_feed: Vec<SubFeedItem>,
    pub search_history: Vec<SearchHistoryItem>,
    pub queue: Vec<QueueEntry>,
    pub queue_idx: Option<usize>,
    pub queue_repeat: RepeatMode,
    pub stats: StorageStats,
}

/// Download manager backend: one persistent download record (library.db
/// v4 `downloads` table). The live engine (`crate::downloads`) owns the
/// richer runtime state and maps to/from this flat shape; stringly-typed
/// on purpose so the storage layer stays independent of the engine
/// module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRecord {
    pub download_id: u64,
    pub profile_id: i64,
    pub video_id: String,
    pub title: String,
    pub channel_name: String,
    pub thumb_url: String,
    /// "video" | "audio"
    pub kind: String,
    /// "queued" | "running" | "paused" | "completed" | "failed" | "cancelled"
    pub status: String,
    /// "managed" | "external"
    pub destination_kind: String,
    pub tier: u64,
    pub fps: Option<u64>,
    pub audio_lang: Option<String>,
    pub quality_label: String,
    pub video_itag: Option<u64>,
    pub audio_itag: Option<u64>,
    pub total_bytes: Option<u64>,
    pub downloaded_bytes: u64,
    /// Canonical external directory (external destinations only).
    pub external_dir: Option<String>,
    pub external_file_name: Option<String>,
    /// Machine-readable failure kind (see `downloads::DownloadFailureKind`).
    pub error_kind: Option<String>,
    pub error_detail: Option<String>,
    pub retryable: bool,
    /// Why an external export kept separate tracks instead of merging.
    pub merge_note: Option<String>,
    /// JSON array of finalized local paths (completed items only).
    pub local_paths_json: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Computes `(progress, completed)` using completion margins (`>= 90%`, or within final `15s`
/// on videos `>= 30s`) while clamping invalid/zero durations cleanly.
pub fn compute_progress(position_secs: f64, duration_secs: f64) -> (f64, bool) {
    if !position_secs.is_finite() || !duration_secs.is_finite() || duration_secs <= 1.0 {
        return (0.0, false);
    }
    let pos = position_secs.clamp(0.0, duration_secs);
    let ratio = (pos / duration_secs).clamp(0.0, 1.0);
    let finish_floor = if duration_secs >= 30.0 {
        (duration_secs - 15.0).max(duration_secs * 0.90)
    } else {
        duration_secs * 0.90
    };
    (ratio, pos >= finish_floor)
}

/// Validates a persisted resume position against the currently loaded duration.
pub fn valid_resume_position(
    saved_pos: f64,
    completed: bool,
    current_duration: f64,
) -> Option<f64> {
    if completed || !saved_pos.is_finite() || saved_pos < 5.0 {
        return None;
    }
    if current_duration.is_finite() && current_duration > 10.0 {
        let (_, now_done) = compute_progress(saved_pos, current_duration);
        if now_done || saved_pos >= current_duration - 5.0 {
            return None;
        }
    }
    Some(saved_pos)
}

#[cfg(test)]
mod tests {
    use super::{SubFeedItem, parse_relative_age_secs, sort_sub_feed_latest};

    fn item(id: &str, ch: &str, meta: &str, dur: &str, discovered_at: i64) -> SubFeedItem {
        SubFeedItem {
            video_id: id.into(),
            channel_id: ch.into(),
            title: id.into(),
            channel_name: ch.into(),
            meta: meta.into(),
            duration: dur.into(),
            thumb_url: String::new(),
            discovered_at,
        }
    }

    #[test]
    fn parses_relative_ages_across_youtube_formats() {
        assert_eq!(parse_relative_age_secs("just now"), Some(0));
        assert_eq!(
            parse_relative_age_secs("14K views · 34 minutes ago"),
            Some(2_040)
        );
        assert_eq!(parse_relative_age_secs("1h ago"), Some(3_600));
        assert_eq!(
            parse_relative_age_secs("Streamed live 2 hours ago"),
            Some(7_200)
        );
        assert_eq!(
            parse_relative_age_secs("Premiered 3 days ago"),
            Some(3 * 86_400)
        );
        assert_eq!(parse_relative_age_secs("2 weeks ago"), Some(14 * 86_400));
        assert_eq!(parse_relative_age_secs("1 month ago"), Some(30 * 86_400));
        assert_eq!(parse_relative_age_secs("2 years ago"), Some(730 * 86_400));
        assert_eq!(parse_relative_age_secs("10K views"), None);
        assert_eq!(parse_relative_age_secs("Taarak Channel"), None);
    }

    #[test]
    fn sub_feed_sort_mixes_channels_by_latest_upload() {
        let mut items = vec![
            item("b_old", "UCb", "50K views · 2 days ago", "10:00", 2_000),
            item("b_new", "UCb", "1K views · 10 minutes ago", "05:00", 2_000),
            item("a_mid", "UCa", "Streamed live 2 hours ago", "55:00", 1_000),
            item("a_yr", "UCa", "9M views · 1 year ago", "12:00", 1_000),
            item("c_live", "UCc", "2.1K watching", "LIVE", 900),
            item("d_unknown", "UCd", "4K views", "04:00", 5_000),
            SubFeedItem {
                video_id: "e_legacy".into(),
                channel_id: "UCe".into(),
                title: "e_legacy".into(),
                channel_name: "8K views · 30 minutes ago".into(),
                meta: String::new(),
                duration: "08:00".into(),
                thumb_url: String::new(),
                discovered_at: 1_500,
            },
        ];
        sort_sub_feed_latest(&mut items);
        let ids: Vec<&str> = items.iter().map(|i| i.video_id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "c_live",
                "b_new",
                "e_legacy",
                "a_mid",
                "b_old",
                "a_yr",
                "d_unknown"
            ]
        );
    }
}
