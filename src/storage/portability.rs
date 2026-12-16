use std::fs;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppError;
use crate::platform;

use super::models::{
    CollectionKind, CollectionSummary, ProfileSettings, SubscriptionSort, compute_progress,
};
use super::repo_library;
use super::schema::now_unix;

pub const PORTABLE_FORMAT: &str = "yt-rs-library";
pub const PORTABLE_VERSION: u32 = 1;
pub const MAX_IMPORT_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportSummary {
    pub format_label: String,
    pub settings_updated: bool,
    pub subscriptions_added: usize,
    pub playlists_created: usize,
    pub playlist_items_added: usize,
    pub history_added: usize,
    pub resume_added: usize,
    pub searches_added: usize,
    pub skipped: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PortableExport {
    pub format: String,
    pub version: u32,
    pub exported_at: i64,
    pub settings: ProfileSettings,
    pub subscriptions: Vec<PortableSubscription>,
    pub playlists: Vec<PortablePlaylist>,
    pub watch_later: Vec<PortablePlaylistItem>,
    pub favorites: Vec<PortablePlaylistItem>,
    pub history: Vec<PortableHistoryItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resume: Vec<PortableResumeItem>,
    pub search_history: Vec<PortableSearchItem>,
}

impl Default for PortableExport {
    fn default() -> Self {
        Self {
            format: PORTABLE_FORMAT.to_owned(),
            version: PORTABLE_VERSION,
            exported_at: 0,
            settings: ProfileSettings::default(),
            subscriptions: Vec::new(),
            playlists: Vec::new(),
            watch_later: Vec::new(),
            favorites: Vec::new(),
            history: Vec::new(),
            resume: Vec::new(),
            search_history: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PortableSubscription {
    pub channel_id: String,
    pub channel_name: String,
    pub group_name: String,
    pub handle: String,
    pub subscribed_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PortablePlaylist {
    pub name: String,
    pub items: Vec<PortablePlaylistItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PortablePlaylistItem {
    pub video_id: String,
    pub title: String,
    pub channel_name: String,
    pub duration: String,
    pub thumb_url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PortableHistoryItem {
    pub video_id: String,
    pub channel_id: String,
    pub title: String,
    pub channel_name: String,
    pub duration_secs: f64,
    pub position_secs: f64,
    pub completed: bool,
    pub last_watched_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PortableSearchItem {
    pub query: String,
    pub searched_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PortableResumeItem {
    pub video_id: String,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub completed: bool,
    pub updated_at: i64,
}

fn collect_export_pages<T>(
    page_size: usize,
    mut page: impl FnMut(usize) -> Result<Vec<T>, AppError>,
) -> Result<Vec<T>, AppError> {
    // ponytail: Assemble explicit exports in memory. Stream the format if large exports need more than this bound.
    const MAX_EXPORT_ROWS: usize = 100_000;
    let mut items = Vec::new();
    loop {
        let rows = page(items.len())?;
        let last_page = rows.len() < page_size;
        items.extend(rows);
        if items.len() > MAX_EXPORT_ROWS {
            return Err(AppError::Storage(
                "export exceeds 100,000 records; use a SQLite backup for the full library".into(),
            ));
        }
        if last_page {
            return Ok(items);
        }
    }
}

fn write_export(dest: &Path, bytes: &[u8]) -> Result<(), AppError> {
    if bytes.len() as u64 > MAX_IMPORT_BYTES {
        return Err(AppError::Storage(
            "export exceeds 32 MiB; use a SQLite backup for the full library".into(),
        ));
    }
    platform::write_atomic(dest, bytes).map_err(|e| AppError::Storage(format!("write export: {e}")))
}

pub fn build_portable_export(
    conn: &Connection,
    profile_id: i64,
) -> Result<PortableExport, AppError> {
    let settings = repo_library::load_profile_settings(conn, profile_id)?.sanitized();
    let subs = repo_library::list_subscriptions(conn, profile_id, "", SubscriptionSort::Recent)?
        .into_iter()
        .map(|s| PortableSubscription {
            channel_id: s.channel_id,
            channel_name: s.channel_name,
            group_name: s.group_name,
            handle: s.handle,
            subscribed_at: s.subscribed_at,
        })
        .collect();

    let colls: Vec<CollectionSummary> = repo_library::list_collections(conn, profile_id)?;
    let mut playlists = Vec::new();
    let mut watch_later = Vec::new();
    let mut favorites = Vec::new();
    for c in colls {
        let items = collect_export_pages(500, |offset| {
            repo_library::query_collection_items(conn, c.id, "", 500, offset)
        })?
        .into_iter()
        .map(|it| PortablePlaylistItem {
            video_id: it.video_id,
            title: it.title,
            channel_name: it.channel_name,
            duration: it.duration,
            thumb_url: String::new(),
        })
        .collect();
        match c.kind {
            CollectionKind::Playlist => playlists.push(PortablePlaylist {
                name: c.name,
                items,
            }),
            CollectionKind::WatchLater => watch_later = items,
            CollectionKind::Favorites => favorites = items,
        }
    }

    let history = collect_export_pages(500, |offset| {
        repo_library::query_history(conn, profile_id, "", 500, offset)
    })?
    .into_iter()
    .map(|h| PortableHistoryItem {
        video_id: h.video_id,
        channel_id: h.channel_id,
        title: h.title,
        channel_name: h.channel_name,
        duration_secs: h.duration_secs,
        position_secs: h.position_secs,
        completed: h.completed,
        last_watched_at: h.last_watched_at,
    })
    .collect();

    let resume = collect_export_pages(500, |offset| {
        repo_library::list_resume_entries(conn, profile_id, 500, offset)
    })?
    .into_iter()
    .map(|r| PortableResumeItem {
        video_id: r.video_id,
        position_secs: r.position_secs,
        duration_secs: r.duration_secs,
        completed: r.completed,
        updated_at: r.updated_at,
    })
    .collect();

    let search_history = repo_library::list_search_history(conn, profile_id, "", 1000)?
        .into_iter()
        .map(|s| PortableSearchItem {
            query: s.query,
            searched_at: s.searched_at,
        })
        .collect();

    Ok(PortableExport {
        format: PORTABLE_FORMAT.to_owned(),
        version: PORTABLE_VERSION,
        exported_at: now_unix(),
        settings,
        subscriptions: subs,
        playlists,
        watch_later,
        favorites,
        history,
        resume,
        search_history,
    })
}

pub fn export_profile_json(
    conn: &Connection,
    profile_id: i64,
    dest: &Path,
) -> Result<(), AppError> {
    let payload = build_portable_export(conn, profile_id)?;
    let bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|e| AppError::Storage(format!("serialize export: {e}")))?;
    write_export(dest, &bytes)
}

pub fn export_subscriptions_csv(
    conn: &Connection,
    profile_id: i64,
    dest: &Path,
) -> Result<(), AppError> {
    let subs = repo_library::list_subscriptions(conn, profile_id, "", SubscriptionSort::Name)?;
    let mut csv = String::from("\u{FEFF}channel_id,channel_name,group_name,url\n");
    for s in subs {
        let url = format!("https://www.youtube.com/channel/{}", s.channel_id);
        csv.push_str(&format!(
            "{},{},{},{}\n",
            csv_cell(&s.channel_id),
            csv_cell(&s.channel_name),
            csv_cell(&s.group_name),
            csv_cell(&url),
        ));
    }
    write_export(dest, csv.as_bytes())
}

pub fn export_playlist_csv(
    conn: &Connection,
    collection_id: i64,
    dest: &Path,
) -> Result<(), AppError> {
    let items = collect_export_pages(500, |offset| {
        repo_library::query_collection_items(conn, collection_id, "", 500, offset)
    })?;
    let mut csv = String::from("\u{FEFF}position,title,channel,duration,video_id,url\n");
    for it in items {
        let url = format!("https://www.youtube.com/watch?v={}", it.video_id);
        csv.push_str(&format!(
            "{},{},{},{},{},{}\n",
            it.position + 1,
            csv_cell(&it.title),
            csv_cell(&it.channel_name),
            csv_cell(&it.duration),
            csv_cell(&it.video_id),
            csv_cell(&url),
        ));
    }
    write_export(dest, csv.as_bytes())
}

pub fn import_remote_playlist(
    conn: &mut Connection,
    profile_id: i64,
    title: &str,
    videos: Vec<crate::api::VideoCard>,
) -> Result<(), AppError> {
    let title = title.trim();
    let title = if title.is_empty() {
        "YouTube playlist"
    } else {
        title
    };
    let end = title.floor_char_boundary(title.len().min(100));
    let now = now_unix();
    let tx = conn
        .transaction()
        .map_err(|e| AppError::Storage(format!("start playlist import: {e}")))?;
    let (id, _) = ensure_collection_tx(
        &tx,
        profile_id,
        CollectionKind::Playlist,
        &title[..end],
        now,
    )?;
    let mut next_pos = query_collection_next_pos(&tx, id)?;
    let mut added = 0usize;
    for card in videos {
        if insert_collection_item_tx(
            &tx,
            id,
            &mut next_pos,
            &PortablePlaylistItem {
                video_id: card.id,
                title: card.title,
                channel_name: card.channel,
                duration: card.duration,
                thumb_url: card.thumbnail_url,
            },
            now,
        )? {
            added += 1;
        }
    }
    if added > 0 {
        touch_collection_tx(&tx, id, now)?;
    }
    tx.commit()
        .map_err(|e| AppError::Storage(format!("commit playlist import: {e}")))
}

pub fn import_from_path(
    conn: &mut Connection,
    profile_id: i64,
    path: &Path,
) -> Result<ImportSummary, AppError> {
    let meta =
        fs::metadata(path).map_err(|e| AppError::Storage(format!("inspect import file: {e}")))?;
    if meta.len() > MAX_IMPORT_BYTES {
        return Err(AppError::Storage(format!(
            "import file exceeds {} MiB limit",
            MAX_IMPORT_BYTES / (1024 * 1024)
        )));
    }
    use std::io::Read;
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_IMPORT_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| AppError::Storage(format!("read import file: {e}")))?;
    let fallback_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported Playlist");
    import_bytes(conn, profile_id, &bytes, fallback_name)
}

pub fn import_bytes(
    conn: &mut Connection,
    profile_id: i64,
    bytes: &[u8],
    fallback_playlist_name: &str,
) -> Result<ImportSummary, AppError> {
    if (bytes.len() as u64) > MAX_IMPORT_BYTES {
        return Err(AppError::Storage(
            "import payload exceeds size limit".into(),
        ));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| AppError::Storage("import file must be valid UTF-8".into()))?;
    let trimmed = text.trim_start_matches('\u{FEFF}').trim();
    if trimmed.is_empty() {
        return Err(AppError::Storage("import file is empty".into()));
    }

    let mut summary = ImportSummary::default();
    let ts = now_unix();
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| AppError::Storage(format!("begin import tx: {e}")))?;

    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        import_json_or_ndjson(
            &tx,
            profile_id,
            trimmed,
            fallback_playlist_name,
            ts,
            &mut summary,
        )?;
    } else {
        import_csv(
            &tx,
            profile_id,
            trimmed,
            fallback_playlist_name,
            ts,
            &mut summary,
        )?;
    }

    tx.commit()
        .map_err(|e| AppError::Storage(format!("commit import tx: {e}")))?;
    Ok(summary)
}

fn import_json_or_ndjson(
    tx: &Transaction<'_>,
    profile_id: i64,
    text: &str,
    fallback_name: &str,
    ts: i64,
    summary: &mut ImportSummary,
) -> Result<(), AppError> {
    if let Ok(val) = serde_json::from_str::<Value>(text) {
        if let Some(obj) = val.as_object() {
            if obj.get("format").and_then(|v| v.as_str()) == Some(PORTABLE_FORMAT) {
                return import_yt_rs_v1(tx, profile_id, &val, ts, summary);
            }
            if obj.get("app").and_then(|v| v.as_str()) == Some("ytm-rs settings") {
                return import_ytm_settings(tx, profile_id, obj, summary);
            }
            if obj.get("tracks").and_then(|v| v.as_array()).is_some() {
                return import_ytm_playlist(tx, profile_id, obj, fallback_name, ts, summary);
            }
            if let Some(subs) = obj.get("subscriptions").and_then(|v| v.as_array()) {
                summary.format_label = "FreeTube subscriptions JSON".into();
                return import_freetube_subs(tx, profile_id, subs, ts, summary);
            }
            if obj.get("videos").and_then(|v| v.as_array()).is_some() {
                summary.format_label = "FreeTube playlist JSON".into();
                return import_freetube_playlist_obj(
                    tx,
                    profile_id,
                    obj,
                    fallback_name,
                    ts,
                    summary,
                );
            }
            return Err(AppError::Storage(
                "unrecognized JSON export structure".into(),
            ));
        }

        if let Some(arr) = val.as_array() {
            if arr
                .iter()
                .any(|it| it.get("titleUrl").is_some() || it.get("header").is_some())
            {
                return import_takeout_json_array(tx, profile_id, arr, ts, summary);
            }
            if arr
                .iter()
                .any(|it| it.get("id").is_some() && it.get("name").is_some())
            {
                summary.format_label = "FreeTube subscriptions array".into();
                return import_freetube_subs(tx, profile_id, arr, ts, summary);
            }
            if arr.is_empty() {
                summary.format_label = "Empty JSON array".into();
                return Ok(());
            }
            return Err(AppError::Storage(
                "unrecognized JSON array export format".into(),
            ));
        }
    }

    // Try NDJSON (e.g., FreeTube profiles / playlists `.db` files)
    let mut parsed_any = false;
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        let val: Value = serde_json::from_str(l)
            .map_err(|_| AppError::Storage("malformed JSON/NDJSON import file".into()))?;
        if let Some(obj) = val.as_object()
            && obj.get("videos").and_then(|v| v.as_array()).is_some()
        {
            import_freetube_playlist_obj(tx, profile_id, obj, fallback_name, ts, summary)?;
            parsed_any = true;
        }
    }
    if parsed_any {
        summary.format_label = "FreeTube playlists NDJSON".into();
        Ok(())
    } else {
        Err(AppError::Storage(
            "unsupported or unrecognized JSON/NDJSON import format".into(),
        ))
    }
}

fn import_yt_rs_v1(
    tx: &Transaction<'_>,
    profile_id: i64,
    val: &Value,
    ts: i64,
    summary: &mut ImportSummary,
) -> Result<(), AppError> {
    let ver = val.get("version").and_then(|v| v.as_u64()).unwrap_or(0);
    if ver != u64::from(PORTABLE_VERSION) {
        return Err(AppError::Storage(format!(
            "unsupported yt-rs export version {ver}"
        )));
    }
    let data: PortableExport = serde_json::from_value(val.clone())
        .map_err(|e| AppError::Storage(format!("invalid yt-rs export payload: {e}")))?;
    summary.format_label = "yt-rs library export v1".into();

    if val.get("settings").is_some() {
        let clean = data.settings.sanitized();
        repo_library::save_profile_settings(tx, profile_id, &clean)?;
        summary.settings_updated = true;
    }

    for sub in &data.subscriptions {
        if insert_sub_tx(tx, profile_id, sub, ts)? {
            summary.subscriptions_added += 1;
        } else {
            summary.skipped += 1;
        }
    }

    for pl in &data.playlists {
        let (coll_id, created) =
            ensure_collection_tx(tx, profile_id, CollectionKind::Playlist, &pl.name, ts)?;
        if created {
            summary.playlists_created += 1;
        }
        let mut next_pos = query_collection_next_pos(tx, coll_id)?;
        let mut added_here = 0usize;
        for it in &pl.items {
            if insert_collection_item_tx(tx, coll_id, &mut next_pos, it, ts)? {
                summary.playlist_items_added += 1;
                added_here += 1;
            } else {
                summary.skipped += 1;
            }
        }
        if added_here > 0 {
            touch_collection_tx(tx, coll_id, ts)?;
        }
    }

    if !data.watch_later.is_empty() {
        let (wl_id, _) = ensure_collection_tx(
            tx,
            profile_id,
            CollectionKind::WatchLater,
            "Watch Later",
            ts,
        )?;
        let mut next_pos = query_collection_next_pos(tx, wl_id)?;
        let mut added_here = 0usize;
        for it in &data.watch_later {
            if insert_collection_item_tx(tx, wl_id, &mut next_pos, it, ts)? {
                summary.playlist_items_added += 1;
                added_here += 1;
            } else {
                summary.skipped += 1;
            }
        }
        if added_here > 0 {
            touch_collection_tx(tx, wl_id, ts)?;
        }
    }

    if !data.favorites.is_empty() {
        let (fav_id, _) =
            ensure_collection_tx(tx, profile_id, CollectionKind::Favorites, "Favorites", ts)?;
        let mut next_pos = query_collection_next_pos(tx, fav_id)?;
        let mut added_here = 0usize;
        for it in &data.favorites {
            if insert_collection_item_tx(tx, fav_id, &mut next_pos, it, ts)? {
                summary.playlist_items_added += 1;
                added_here += 1;
            } else {
                summary.skipped += 1;
            }
        }
        if added_here > 0 {
            touch_collection_tx(tx, fav_id, ts)?;
        }
    }

    for h in &data.history {
        if insert_history_tx(tx, profile_id, h, ts)? {
            summary.history_added += 1;
        } else {
            summary.skipped += 1;
        }
    }

    for r in &data.resume {
        if insert_resume_tx(tx, profile_id, r, ts)? {
            summary.resume_added += 1;
        } else {
            summary.skipped += 1;
        }
    }

    for s in &data.search_history {
        if insert_search_tx(
            tx,
            profile_id,
            &s.query,
            if s.searched_at > 0 { s.searched_at } else { ts },
        )? {
            summary.searches_added += 1;
        } else {
            summary.skipped += 1;
        }
    }

    Ok(())
}

fn import_ytm_settings(
    tx: &Transaction<'_>,
    profile_id: i64,
    obj: &serde_json::Map<String, Value>,
    summary: &mut ImportSummary,
) -> Result<(), AppError> {
    let ver = obj.get("version").and_then(|v| v.as_u64()).unwrap_or(0);
    if ver != 1 {
        return Err(AppError::Storage(format!(
            "unsupported ytm-rs settings version {ver}"
        )));
    }
    let Some(map) = obj.get("settings").and_then(|v| v.as_object()) else {
        return Err(AppError::Storage("ytm-rs settings object missing".into()));
    };
    summary.format_label = "ytm-rs settings JSON".into();

    let mut cur = ProfileSettings::default();
    if let Some(v) = map.get("volume").and_then(parse_setting_f64) {
        cur.volume = v;
    }
    if let Some(v) = map.get("muted").and_then(parse_setting_bool) {
        cur.muted = v;
    }
    if let Some(v) = map
        .get("playbackSpeed")
        .or_else(|| map.get("speed"))
        .and_then(parse_setting_f64)
    {
        cur.speed = v;
    }
    if let Some(v) = map
        .get("sponsorBlock")
        .or_else(|| map.get("sponsorblock"))
        .and_then(parse_setting_bool)
    {
        cur.sponsor_skip = v;
    }
    if let Some(v) = map
        .get("backgroundPlayback")
        .or_else(|| map.get("background_playback"))
        .and_then(parse_setting_bool)
    {
        cur.background_playback = v;
    }

    let clean = cur.sanitized();
    repo_library::save_profile_settings(tx, profile_id, &clean)?;
    summary.settings_updated = true;
    Ok(())
}

fn import_ytm_playlist(
    tx: &Transaction<'_>,
    profile_id: i64,
    obj: &serde_json::Map<String, Value>,
    fallback_name: &str,
    ts: i64,
    summary: &mut ImportSummary,
) -> Result<(), AppError> {
    summary.format_label = "ytm-rs playlist JSON".into();
    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_name);
    let (coll_id, created) =
        ensure_collection_tx(tx, profile_id, CollectionKind::Playlist, name, ts)?;
    if created {
        summary.playlists_created += 1;
    }
    let tracks = obj
        .get("tracks")
        .and_then(|v| v.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut next_pos = query_collection_next_pos(tx, coll_id)?;
    let mut added_here = 0usize;
    for tr in tracks {
        let vid = tr.get("videoId").and_then(|v| v.as_str()).unwrap_or("");
        let title = tr.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let artist = tr
            .get("artists")
            .and_then(|v| v.as_str())
            .or_else(|| tr.get("artist").and_then(|v| v.as_str()))
            .unwrap_or("");
        let dur_secs = tr
            .get("durationSeconds")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let item = PortablePlaylistItem {
            video_id: vid.to_owned(),
            title: title.to_owned(),
            channel_name: artist.to_owned(),
            duration: format_mm_ss(dur_secs),
            thumb_url: String::new(),
        };
        if insert_collection_item_tx(tx, coll_id, &mut next_pos, &item, ts)? {
            summary.playlist_items_added += 1;
            added_here += 1;
        } else {
            summary.skipped += 1;
        }
    }
    if added_here > 0 {
        touch_collection_tx(tx, coll_id, ts)?;
    }
    Ok(())
}

fn import_freetube_subs(
    tx: &Transaction<'_>,
    profile_id: i64,
    arr: &[Value],
    ts: i64,
    summary: &mut ImportSummary,
) -> Result<(), AppError> {
    for row in arr {
        let ch_id = row
            .get("id")
            .or_else(|| row.get("channelId"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let ch_name = row
            .get("name")
            .or_else(|| row.get("channelName"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let sub = PortableSubscription {
            channel_id: ch_id.to_owned(),
            channel_name: ch_name.to_owned(),
            group_name: String::new(),
            handle: String::new(),
            subscribed_at: ts,
        };
        if insert_sub_tx(tx, profile_id, &sub, ts)? {
            summary.subscriptions_added += 1;
        } else {
            summary.skipped += 1;
        }
    }
    Ok(())
}

fn import_freetube_playlist_obj(
    tx: &Transaction<'_>,
    profile_id: i64,
    obj: &serde_json::Map<String, Value>,
    fallback_name: &str,
    ts: i64,
    summary: &mut ImportSummary,
) -> Result<(), AppError> {
    let name = obj
        .get("playlistName")
        .or_else(|| obj.get("name"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_name);
    let (coll_id, created) =
        ensure_collection_tx(tx, profile_id, CollectionKind::Playlist, name, ts)?;
    if created {
        summary.playlists_created += 1;
    }
    let videos = obj
        .get("videos")
        .and_then(|v| v.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut next_pos = query_collection_next_pos(tx, coll_id)?;
    let mut added_here = 0usize;
    for v in videos {
        let vid = v.get("videoId").and_then(|x| x.as_str()).unwrap_or("");
        let title = v.get("title").and_then(|x| x.as_str()).unwrap_or("");
        let author = v.get("author").and_then(|x| x.as_str()).unwrap_or("");
        let secs = v.get("lengthSeconds").and_then(|x| x.as_u64()).unwrap_or(0);
        let item = PortablePlaylistItem {
            video_id: vid.to_owned(),
            title: title.to_owned(),
            channel_name: author.to_owned(),
            duration: format_mm_ss(secs),
            thumb_url: String::new(),
        };
        if insert_collection_item_tx(tx, coll_id, &mut next_pos, &item, ts)? {
            summary.playlist_items_added += 1;
            added_here += 1;
        } else {
            summary.skipped += 1;
        }
    }
    if added_here > 0 {
        touch_collection_tx(tx, coll_id, ts)?;
    }
    Ok(())
}

fn import_takeout_json_array(
    tx: &Transaction<'_>,
    profile_id: i64,
    arr: &[Value],
    ts: i64,
    summary: &mut ImportSummary,
) -> Result<(), AppError> {
    let mut is_search = false;
    let mut is_watch = false;
    for row in arr {
        let title = row.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let title_url = row.get("titleUrl").and_then(|v| v.as_str()).unwrap_or("");
        if let Some(q) = title.strip_prefix("Searched for ") {
            is_search = true;
            if insert_search_tx(tx, profile_id, q.trim(), ts)? {
                summary.searches_added += 1;
            } else {
                summary.skipped += 1;
            }
            continue;
        }
        if let Some(vid) = extract_video_id_from_url(title_url) {
            is_watch = true;
            let clean_title = title.strip_prefix("Watched ").unwrap_or(title).trim();
            let ch_name = row
                .get("subtitles")
                .and_then(|s| s.as_array())
                .and_then(|a| a.first())
                .and_then(|c| c.get("name"))
                .and_then(|n| n.as_str())
                .unwrap_or("");
            let item = PortableHistoryItem {
                video_id: vid,
                channel_id: String::new(),
                title: if clean_title.is_empty() {
                    "YouTube Video".into()
                } else {
                    clean_title.to_owned()
                },
                channel_name: ch_name.to_owned(),
                duration_secs: 0.0,
                position_secs: 0.0,
                completed: false,
                last_watched_at: ts,
            };
            if insert_history_tx(tx, profile_id, &item, ts)? {
                summary.history_added += 1;
            } else {
                summary.skipped += 1;
            }
        } else {
            summary.skipped += 1;
        }
    }
    summary.format_label = match (is_watch, is_search) {
        (true, false) => "Google Takeout watch-history.json".into(),
        (false, true) => "Google Takeout search-history.json".into(),
        _ => "Google Takeout history JSON".into(),
    };
    Ok(())
}

fn import_csv(
    tx: &Transaction<'_>,
    profile_id: i64,
    text: &str,
    fallback_name: &str,
    ts: i64,
    summary: &mut ImportSummary,
) -> Result<(), AppError> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let Some(first) = lines.next() else {
        return Err(AppError::Storage("empty CSV import".into()));
    };
    let mut cols = parse_csv_row(first);
    let mut lower: Vec<String> = cols.iter().map(|c| c.to_ascii_lowercase()).collect();

    // Google Takeout playlists sometimes prepend a metadata block ("Playlist Id,Title,...")
    // before the actual "Video Id,Playlist Video Creation Timestamp" item header.
    if lower.first().map(String::as_str) == Some("playlist id")
        && let Some(meta_vals) = lines.next()
    {
        let meta_row = parse_csv_row(meta_vals);
        let pl_title = meta_row
            .iter()
            .position(|_| true)
            .and_then(|_| {
                let idx = lower.iter().position(|h| h == "title")?;
                meta_row.get(idx).cloned()
            })
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| fallback_name.to_owned());
        if let Some(next_header) = lines.next() {
            cols = parse_csv_row(next_header);
            lower = cols.iter().map(|c| c.to_ascii_lowercase()).collect();
            return import_takeout_playlist_csv_rows(
                tx, profile_id, &pl_title, &lower, lines, ts, summary,
            );
        }
    }

    if lower.iter().any(|c| c == "channel id" || c == "channel_id") {
        summary.format_label = "Subscriptions CSV".into();
        let id_idx = lower
            .iter()
            .position(|c| c == "channel id" || c == "channel_id")
            .unwrap_or(0);
        let name_idx = lower
            .iter()
            .position(|c| c == "channel title" || c == "channel_name" || c == "title")
            .unwrap_or(id_idx);
        let grp_idx = lower.iter().position(|c| c == "group_name");
        for line in lines {
            let row = parse_csv_row(line);
            let ch_id = row.get(id_idx).map(String::as_str).unwrap_or("");
            let ch_name = row.get(name_idx).map(String::as_str).unwrap_or(ch_id);
            let grp = grp_idx
                .and_then(|i| row.get(i))
                .map(String::as_str)
                .unwrap_or("");
            let sub = PortableSubscription {
                channel_id: ch_id.to_owned(),
                channel_name: ch_name.to_owned(),
                group_name: grp.to_owned(),
                handle: String::new(),
                subscribed_at: ts,
            };
            if insert_sub_tx(tx, profile_id, &sub, ts)? {
                summary.subscriptions_added += 1;
            } else {
                summary.skipped += 1;
            }
        }
        return Ok(());
    }

    if lower
        .iter()
        .any(|c| c == "videoid" || c == "video id" || c == "video_id")
    {
        return import_takeout_playlist_csv_rows(
            tx,
            profile_id,
            fallback_name,
            &lower,
            lines,
            ts,
            summary,
        );
    }

    Err(AppError::Storage(format!(
        "unrecognized CSV header: {}",
        cols.join(",")
    )))
}

fn import_takeout_playlist_csv_rows<'a>(
    tx: &Transaction<'_>,
    profile_id: i64,
    playlist_name: &str,
    headers: &[String],
    lines: impl Iterator<Item = &'a str>,
    ts: i64,
    summary: &mut ImportSummary,
) -> Result<(), AppError> {
    let vid_idx = headers
        .iter()
        .position(|c| c == "videoid" || c == "video id" || c == "video_id")
        .ok_or_else(|| AppError::Storage("missing videoId column in CSV".into()))?;
    let title_idx = headers.iter().position(|c| c == "title");
    let artist_idx = headers
        .iter()
        .position(|c| c == "artists" || c == "channel" || c == "artist");
    let dur_idx = headers
        .iter()
        .position(|c| c == "durationseconds" || c == "duration");

    summary.format_label = if headers.iter().any(|c| c == "artists") {
        "ytm-rs playlist CSV".into()
    } else {
        "Playlist CSV".into()
    };

    let (coll_id, created) =
        ensure_collection_tx(tx, profile_id, CollectionKind::Playlist, playlist_name, ts)?;
    if created {
        summary.playlists_created += 1;
    }

    let mut next_pos = query_collection_next_pos(tx, coll_id)?;
    let mut added_here = 0usize;
    for line in lines {
        let row = parse_csv_row(line);
        let vid = row.get(vid_idx).map(String::as_str).unwrap_or("");
        let title = title_idx
            .and_then(|i| row.get(i))
            .map(String::as_str)
            .unwrap_or("");
        let ch = artist_idx
            .and_then(|i| row.get(i))
            .map(String::as_str)
            .unwrap_or("");
        let dur_raw = dur_idx
            .and_then(|i| row.get(i))
            .map(String::as_str)
            .unwrap_or("");
        let dur = if let Ok(secs) = dur_raw.parse::<u64>() {
            format_mm_ss(secs)
        } else {
            dur_raw.to_owned()
        };
        let item = PortablePlaylistItem {
            video_id: vid.to_owned(),
            title: title.to_owned(),
            channel_name: ch.to_owned(),
            duration: dur,
            thumb_url: String::new(),
        };
        if insert_collection_item_tx(tx, coll_id, &mut next_pos, &item, ts)? {
            summary.playlist_items_added += 1;
            added_here += 1;
        } else {
            summary.skipped += 1;
        }
    }
    if added_here > 0 {
        touch_collection_tx(tx, coll_id, ts)?;
    }
    Ok(())
}

fn insert_sub_tx(
    tx: &Transaction<'_>,
    profile_id: i64,
    sub: &PortableSubscription,
    ts: i64,
) -> Result<bool, AppError> {
    let cid = sub.channel_id.trim();
    let cname = sub.channel_name.trim();
    if !is_safe_id(cid, 64) || cname.is_empty() {
        return Ok(false);
    }
    let changed = tx
        .execute(
            "INSERT OR IGNORE INTO subscriptions(
                profile_id, channel_id, channel_name, handle, group_name, subscribed_at
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                profile_id,
                cid,
                cname,
                sub.handle.trim(),
                sub.group_name.trim(),
                if sub.subscribed_at > 0 {
                    sub.subscribed_at
                } else {
                    ts
                },
            ],
        )
        .map_err(|e| AppError::Storage(format!("import sub: {e}")))?;
    Ok(changed > 0)
}

fn ensure_collection_tx(
    tx: &Transaction<'_>,
    profile_id: i64,
    kind: CollectionKind,
    name: &str,
    ts: i64,
) -> Result<(i64, bool), AppError> {
    let clean = {
        let t = name.trim();
        if t.is_empty() { "Imported Playlist" } else { t }
    };
    let kind_str = match kind {
        CollectionKind::Playlist => "playlist",
        CollectionKind::WatchLater => "watch_later",
        CollectionKind::Favorites => "favorites",
    };
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM collections WHERE profile_id = ?1 AND kind = ?2 AND name = ?3 COLLATE NOCASE",
            params![profile_id, kind_str, clean],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| AppError::Storage(format!("lookup import collection: {e}")))?;
    if let Some(id) = existing {
        return Ok((id, false));
    }
    tx.execute(
        "INSERT INTO collections(profile_id, kind, name, created_at, updated_at)
         VALUES(?1, ?2, ?3, ?4, ?4)",
        params![profile_id, kind_str, clean, ts],
    )
    .map_err(|e| AppError::Storage(format!("create import collection: {e}")))?;
    Ok((tx.last_insert_rowid(), true))
}

fn query_collection_next_pos(tx: &Transaction<'_>, collection_id: i64) -> Result<i64, AppError> {
    tx.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM collection_items WHERE collection_id = ?1",
        params![collection_id],
        |r| r.get(0),
    )
    .map_err(|e| AppError::Storage(format!("query next import pos: {e}")))
}

fn touch_collection_tx(tx: &Transaction<'_>, collection_id: i64, ts: i64) -> Result<(), AppError> {
    tx.execute(
        "UPDATE collections SET updated_at = ?1 WHERE id = ?2",
        params![ts, collection_id],
    )
    .map_err(|e| AppError::Storage(format!("bump imported collection timestamp: {e}")))?;
    Ok(())
}

fn insert_collection_item_tx(
    tx: &Transaction<'_>,
    collection_id: i64,
    next_pos: &mut i64,
    item: &PortablePlaylistItem,
    ts: i64,
) -> Result<bool, AppError> {
    let vid = item.video_id.trim();
    if !is_safe_id(vid, 32) {
        return Ok(false);
    }
    let changed = tx
        .execute(
            "INSERT OR IGNORE INTO collection_items(
                collection_id, video_id, position, title, channel_name, duration, thumb_url, added_at
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                collection_id,
                vid,
                *next_pos,
                item.title.trim(),
                item.channel_name.trim(),
                item.duration.trim(),
                item.thumb_url.trim(),
                ts,
            ],
        )
        .map_err(|e| AppError::Storage(format!("import playlist item: {e}")))?;
    if changed > 0 {
        *next_pos += 1;
    }
    Ok(changed > 0)
}

fn insert_history_tx(
    tx: &Transaction<'_>,
    profile_id: i64,
    h: &PortableHistoryItem,
    ts: i64,
) -> Result<bool, AppError> {
    let vid = h.video_id.trim();
    if !is_safe_id(vid, 32) || h.title.trim().is_empty() {
        return Ok(false);
    }
    let dur = if h.duration_secs.is_finite() {
        h.duration_secs.max(0.0)
    } else {
        0.0
    };
    let pos = if h.position_secs.is_finite() {
        h.position_secs.max(0.0)
    } else {
        0.0
    };
    let (prog, computed_completed) = compute_progress(pos, dur);
    let completed = h.completed || computed_completed;
    let when = if h.last_watched_at > 0 {
        h.last_watched_at
    } else {
        ts
    };
    let changed = tx
        .execute(
            "INSERT OR IGNORE INTO watch_history(
                profile_id, video_id, channel_id, title, channel_name, thumb_url,
                duration_secs, position_secs, progress, completed, last_watched_at, watch_count
             ) VALUES(?1, ?2, ?3, ?4, ?5, '', ?6, ?7, ?8, ?9, ?10, 1)",
            params![
                profile_id,
                vid,
                h.channel_id.trim(),
                h.title.trim(),
                h.channel_name.trim(),
                dur,
                pos,
                prog,
                i64::from(completed),
                when,
            ],
        )
        .map_err(|e| AppError::Storage(format!("import history: {e}")))?;
    Ok(changed > 0)
}

fn insert_resume_tx(
    tx: &Transaction<'_>,
    profile_id: i64,
    r: &PortableResumeItem,
    ts: i64,
) -> Result<bool, AppError> {
    let vid = r.video_id.trim();
    if !is_safe_id(vid, 32)
        || !r.position_secs.is_finite()
        || !r.duration_secs.is_finite()
        || r.duration_secs <= 1.0
    {
        return Ok(false);
    }
    let pos = r.position_secs.clamp(0.0, r.duration_secs);
    let (_, computed_completed) = compute_progress(pos, r.duration_secs);
    let completed = r.completed || computed_completed;
    let when = if r.updated_at > 0 { r.updated_at } else { ts };
    let changed = tx
        .execute(
            "INSERT OR IGNORE INTO playback_resume(
                profile_id, video_id, position_secs, duration_secs, completed, updated_at
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                profile_id,
                vid,
                pos,
                r.duration_secs,
                i64::from(completed),
                when,
            ],
        )
        .map_err(|e| AppError::Storage(format!("import resume: {e}")))?;
    Ok(changed > 0)
}

fn insert_search_tx(
    tx: &Transaction<'_>,
    profile_id: i64,
    query: &str,
    when: i64,
) -> Result<bool, AppError> {
    let q = query.trim();
    if q.is_empty() || q.len() > 256 {
        return Ok(false);
    }
    let changed = tx
        .execute(
            "INSERT OR IGNORE INTO search_history(profile_id, query, searched_at)
             VALUES(?1, ?2, ?3)",
            params![profile_id, q, when],
        )
        .map_err(|e| AppError::Storage(format!("import search: {e}")))?;
    Ok(changed > 0)
}

fn is_safe_id(s: &str, max_len: usize) -> bool {
    !s.is_empty()
        && s.len() <= max_len
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'@' | b'.'))
}

fn extract_video_id_from_url(url: &str) -> Option<String> {
    let idx = url.find("v=")?;
    let tail = &url[idx + 2..];
    let raw = tail.split('&').next().unwrap_or(tail);
    let trimmed = raw.trim();
    if crate::api::is_video_id(trimmed) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn format_mm_ss(secs: u64) -> String {
    if secs == 0 {
        return String::new();
    }
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn csv_cell(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

fn parse_csv_row(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;
    while let Some(c) = chars.next() {
        match c {
            '"' if in_quotes => {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            }
            '"' if !in_quotes && cur.is_empty() => {
                in_quotes = true;
            }
            ',' if !in_quotes => {
                out.push(cur.trim().to_owned());
                cur.clear();
            }
            other => cur.push(other),
        }
    }
    out.push(cur.trim().to_owned());
    out
}

fn parse_setting_f64(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
}

fn parse_setting_bool(v: &Value) -> Option<bool> {
    v.as_bool().or_else(|| match v.as_str() {
        Some("true" | "1" | "on") => Some(true),
        Some("false" | "0" | "off") => Some(false),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::dirs::StoragePaths;
    use crate::storage::schema::open_library_db;

    struct TempDir(std::path::PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let p =
                std::env::temp_dir().join(format!("yt_rs_port_{tag}_{}_{n}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn roundtrips_yt_rs_export_deduplicates_and_excludes_secrets() {
        let dir = TempDir::new("roundtrip");
        let p1 = StoragePaths::for_root(&dir.0.join("src"));
        p1.ensure_dirs().unwrap();
        let mut db1 = open_library_db(&p1.library_db_path(), None).unwrap();

        repo_library::upsert_subscription(
            &db1,
            1,
            &super::super::models::LocalSubscription {
                channel_id: "UCsBjURrPoezykLs9EqgamOA".into(),
                channel_name: "Fireship".into(),
                avatar_url: String::new(),
                handle: "@Fireship".into(),
                group_name: "Tech".into(),
                subscribed_at: 100,
                last_checked_at: 0,
                latest_video_id: None,
                latest_title: None,
            },
        )
        .unwrap();
        let pl_id = repo_library::create_playlist(&db1, 1, "Watch Soon").unwrap();
        repo_library::add_item_to_collection(
            &mut db1,
            pl_id,
            "5C_HPTJg5ek",
            "Rust in 100s",
            "Fireship",
            "2:26",
            "",
        )
        .unwrap();

        let export_path = dir.0.join("lib_export.json");
        export_profile_json(&db1, 1, &export_path).unwrap();
        let exported_text = fs::read_to_string(&export_path).unwrap();
        assert!(!exported_text.contains("SAPISID"));
        assert!(!exported_text.contains("cookie"));
        assert!(!exported_text.contains("visitor_data"));

        let p2 = StoragePaths::for_root(&dir.0.join("dst"));
        p2.ensure_dirs().unwrap();
        let mut db2 = open_library_db(&p2.library_db_path(), None).unwrap();

        let s1 = import_from_path(&mut db2, 1, &export_path).unwrap();
        assert_eq!(s1.subscriptions_added, 1);
        assert_eq!(s1.playlists_created, 1);
        assert_eq!(s1.playlist_items_added, 1);

        // Second import deduplicates cleanly without inflating items.
        let s2 = import_from_path(&mut db2, 1, &export_path).unwrap();
        assert_eq!(s2.subscriptions_added, 0);
        assert_eq!(s2.playlists_created, 0);
        assert_eq!(s2.playlist_items_added, 0);
    }

    #[test]
    fn imports_ytm_freetube_takeout_and_rejects_oversized_or_corrupt() {
        let dir = TempDir::new("compat");
        let p = StoragePaths::for_root(&dir.0);
        p.ensure_dirs().unwrap();
        let mut db = open_library_db(&p.library_db_path(), None).unwrap();

        // 1. ytm-rs settings JSON
        let ytm_set = br#"{"app":"ytm-rs settings","version":1,"settings":{"volume":"75","muted":"true","playbackSpeed":"1.25"}}"#;
        let s = import_bytes(&mut db, 1, ytm_set, "s").unwrap();
        assert!(s.settings_updated);
        let loaded = repo_library::load_profile_settings(&db, 1).unwrap();
        assert!((loaded.volume - 75.0).abs() < 0.01);
        assert!(loaded.muted);

        // 2. ytm-rs BOM playlist CSV
        let ytm_csv = "\u{FEFF}position,title,artists,album,durationSeconds,videoId,url\n1,\"Hello, World\",Artist,,125,dQw4w9WgXcQ,https://www.youtube.com/watch?v=dQw4w9WgXcQ\n";
        let s = import_bytes(&mut db, 1, ytm_csv.as_bytes(), "Fav Tracks").unwrap();
        assert_eq!(s.playlist_items_added, 1);

        // 3. FreeTube subscriptions JSON
        let ft_subs =
            br#"{"subscriptions":[{"id":"UC_x5XG1OV2P6uZZ5FSM9Ttw","name":"Google Developers"}]}"#;
        let s = import_bytes(&mut db, 1, ft_subs, "subs").unwrap();
        assert_eq!(s.subscriptions_added, 1);

        // 4. Google Takeout subscriptions.csv & watch-history.json
        let takeout_csv = b"Channel Id,Channel Url,Channel Title\nUCsBjURrPoezykLs9EqgamOA,https://www.youtube.com/channel/UCsBjURrPoezykLs9EqgamOA,Fireship\n";
        let s = import_bytes(&mut db, 1, takeout_csv, "subs").unwrap();
        assert_eq!(s.subscriptions_added, 1);

        let takeout_watch = br#"[{"title":"Watched Rust Async","titleUrl":"https://www.youtube.com/watch?v=5C_HPTJg5ek","subtitles":[{"name":"Fireship"}]}]"#;
        let s = import_bytes(&mut db, 1, takeout_watch, "watch").unwrap();
        assert_eq!(s.history_added, 1);

        // 5. Unsupported future version fails without mutating DB.
        let future = br#"{"format":"yt-rs-library","version":999}"#;
        assert!(import_bytes(&mut db, 1, future, "bad").is_err());

        // 6. Malformed JSON fails atomically.
        assert!(import_bytes(&mut db, 1, b"{not json", "bad").is_err());
    }

    #[test]
    fn exports_and_imports_resume_full_search_history_and_large_collections() {
        let dir = TempDir::new("resume-search-large");
        let p1 = StoragePaths::for_root(&dir.0.join("src"));
        p1.ensure_dirs().unwrap();
        let mut db1 = open_library_db(&p1.library_db_path(), None).unwrap();

        repo_library::upsert_resume(&db1, 1, "5C_HPTJg5ek", 123.5, 300.0).unwrap();
        for i in 0..750 {
            repo_library::record_search(&mut db1, 1, &format!("query-{i:04}"), 1000).unwrap();
        }
        let pl = repo_library::create_playlist(&db1, 1, "Big Export").unwrap();
        {
            let tx = db1.transaction().unwrap();
            tx.execute(
                "WITH RECURSIVE seq(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM seq WHERE n < 2499)
                 INSERT INTO collection_items(collection_id, video_id, position, title, added_at)
                 SELECT ?1, printf('exvid%06d', n), n, printf('Title %d', n), 1 FROM seq",
                [pl],
            )
            .unwrap();
            tx.commit().unwrap();
        }

        let json_path = dir.0.join("full_export.json");
        let csv_path = dir.0.join("big_playlist.csv");
        let start = std::time::Instant::now();
        export_profile_json(&db1, 1, &json_path).unwrap();
        export_playlist_csv(&db1, pl, &csv_path).unwrap();
        assert!(start.elapsed().as_secs_f64() < 2.0);
        // Atomic writes leave no .tmp leftovers.
        assert!(
            fs::read_dir(&dir.0)
                .unwrap()
                .flatten()
                .all(|e| !e.file_name().to_string_lossy().contains(".tmp"))
        );

        let p2 = StoragePaths::for_root(&dir.0.join("dst"));
        p2.ensure_dirs().unwrap();
        let mut db2 = open_library_db(&p2.library_db_path(), None).unwrap();
        let summary = import_from_path(&mut db2, 1, &json_path).unwrap();
        assert_eq!(summary.resume_added, 1);
        assert_eq!(summary.searches_added, 750);
        assert_eq!(summary.playlist_items_added, 2500);

        let restored_resume = repo_library::get_resume(&db2, 1, "5C_HPTJg5ek")
            .unwrap()
            .expect("resume roundtripped");
        assert!((restored_resume.position_secs - 123.5).abs() < 0.01);

        // Idempotent repeat import skips duplicates and never inflates rows.
        let again = import_from_path(&mut db2, 1, &json_path).unwrap();
        assert_eq!(again.resume_added, 0);
        assert_eq!(again.searches_added, 0);
        assert_eq!(again.playlist_items_added, 0);

        // Legacy v1 payload without `resume` field still imports cleanly.
        let legacy_v1 = br#"{"format":"yt-rs-library","version":1,"history":[{"video_id":"dQw4w9WgXcQ","title":"Old","duration_secs":200.0,"position_secs":190.0}]}"#;
        let legacy_sum = import_bytes(&mut db2, 1, legacy_v1, "legacy").unwrap();
        assert_eq!(legacy_sum.history_added, 1);
        let h = repo_library::query_history(&db2, 1, "Old", 10, 0).unwrap();
        assert!(h[0].completed);
    }
}
