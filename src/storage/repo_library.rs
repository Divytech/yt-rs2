use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::error::AppError;

use super::models::{
    AutoplayPolicy, BufferProfileSetting, CollectionItem, CollectionKind, CollectionSummary,
    DownloadRecord, HistoryEntry, LocalSubscription, PowerModeSetting, ProfileSettings,
    ProfileSummary, QualityModeSetting, QueueEntry, RepeatMode, ResumeEntry, SearchHistoryItem,
    SubFeedItem, SubscriptionSort, ToneMappingSetting, VideoLibraryFlags, WatchRecordInput,
    compute_progress, sort_sub_feed_latest,
};
use super::schema::now_unix;

fn map_err(ctx: &str, e: rusqlite::Error) -> AppError {
    AppError::Storage(format!("{ctx}: {e}"))
}

fn ensure_builtins(conn: &Connection, profile_id: i64, ts: i64) -> Result<(), AppError> {
    for (kind, name) in [("watch_later", "Watch Later"), ("favorites", "Favorites")] {
        conn.execute(
            "INSERT OR IGNORE INTO collections (profile_id, kind, name, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![profile_id, kind, name, ts, ts],
        )
        .map_err(|e| map_err("seed builtin collections", e))?;
    }
    Ok(())
}

pub fn list_profiles(conn: &Connection) -> Result<Vec<ProfileSummary>, AppError> {
    let mut stmt = conn
        .prepare("SELECT id, name, created_at FROM profiles ORDER BY id ASC")
        .map_err(|e| map_err("prepare list_profiles", e))?;
    let rows = stmt
        .query_map([], |r| {
            Ok(ProfileSummary {
                id: r.get(0)?,
                name: r.get(1)?,
                created_at: r.get(2)?,
            })
        })
        .map_err(|e| map_err("query list_profiles", e))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_err("collect list_profiles", e))
}

pub fn create_profile(conn: &mut Connection, name: &str) -> Result<ProfileSummary, AppError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(AppError::Storage(
            "profile name must be between 1 and 64 characters".to_owned(),
        ));
    }
    let ts = now_unix();
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| map_err("begin create_profile", e))?;
    tx.execute(
        "INSERT INTO profiles (name, created_at, updated_at) VALUES (?1, ?2, ?3)",
        params![trimmed, ts, ts],
    )
    .map_err(|e| map_err("create profile", e))?;
    let id = tx.last_insert_rowid();
    ensure_builtins(&tx, id, ts)?;
    tx.commit()
        .map_err(|e| map_err("commit create_profile", e))?;
    Ok(ProfileSummary {
        id,
        name: trimmed.to_owned(),
        created_at: ts,
    })
}

pub fn rename_profile(conn: &Connection, profile_id: i64, name: &str) -> Result<(), AppError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(AppError::Storage(
            "profile name must be between 1 and 64 characters".to_owned(),
        ));
    }
    let changed = conn
        .execute(
            "UPDATE profiles SET name = ?1, updated_at = ?2 WHERE id = ?3",
            params![trimmed, now_unix(), profile_id],
        )
        .map_err(|e| map_err("rename_profile", e))?;
    if changed == 0 {
        return Err(AppError::Storage("profile not found".to_owned()));
    }
    Ok(())
}

pub fn delete_profile(conn: &mut Connection, profile_id: i64) -> Result<i64, AppError> {
    let total: i64 = conn
        .query_row("SELECT COUNT(*) FROM profiles", [], |r| r.get(0))
        .map_err(|e| map_err("count profiles", e))?;
    if total <= 1 {
        return Err(AppError::Storage(
            "cannot delete the only remaining profile".to_owned(),
        ));
    }
    let changed = conn
        .execute("DELETE FROM profiles WHERE id = ?1", params![profile_id])
        .map_err(|e| map_err("delete_profile", e))?;
    if changed == 0 {
        return Err(AppError::Storage("profile not found".to_owned()));
    }
    conn.query_row("SELECT id FROM profiles ORDER BY id ASC LIMIT 1", [], |r| {
        r.get(0)
    })
    .map_err(|e| map_err("fallback profile", e))
}

pub fn resolve_active_profile(conn: &Connection, wanted_id: i64) -> Result<i64, AppError> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT id FROM profiles WHERE id = ?1",
            params![wanted_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| map_err("lookup active profile", e))?;
    if let Some(id) = found {
        let _ = ensure_builtins(conn, id, now_unix());
        return Ok(id);
    }
    let fallback: i64 = conn
        .query_row("SELECT id FROM profiles ORDER BY id ASC LIMIT 1", [], |r| {
            r.get(0)
        })
        .map_err(|e| map_err("first profile", e))?;
    let _ = ensure_builtins(conn, fallback, now_unix());
    Ok(fallback)
}

pub fn load_profile_settings(
    conn: &Connection,
    profile_id: i64,
) -> Result<ProfileSettings, AppError> {
    let row = conn
        .query_row(
            "SELECT volume, muted, speed, quality_mode, max_auto_height, preferred_codec,
                    hwdec_enabled, audio_lang, captions_enabled, caption_lang, sponsor_skip,
                    buffer_profile, power_mode, background_playback, tone_mapping, interpolation,
                    loudnorm, autoplay_next, loop_enabled, record_watch_history,
                    record_search_history, auto_resume, history_retention_days,
                    search_history_limit, private_mode,
                    persist_queue, autoplay_policy, sub_font_scale, sub_bottom_margin,
                    sub_bg_alpha, ryd_enabled, dearrow_enabled, sb_categories,
                    sb_excluded_channels, hide_shorts, hide_watched, hide_upcoming,
                    blocked_channels, blocked_keywords, shorts_quality_mode,
                    downloads_external_dir
             FROM profiles WHERE id = ?1",
            params![profile_id],
            |r| {
                let qm: String = r.get(3)?;
                let max_h: Option<i64> = r.get(4)?;
                let bp: String = r.get(11)?;
                let pm: String = r.get(12)?;
                let tm: String = r.get(14)?;
                let ret_days: Option<i64> = r.get(22)?;
                let sh_lim: i64 = r.get(23)?;
                let ap_pol: String = r.get(26)?;
                let sub_alpha: i64 = r.get(29)?;
                let sb_excl_json: String = r.get(33)?;
                let blk_ch_json: String = r.get(37)?;
                let blk_kw_json: String = r.get(38)?;
                let sqm: String = r.get(39)?;
                let dl_dir: String = r.get(40)?;
                Ok(ProfileSettings {
                    volume: r.get(0)?,
                    muted: r.get::<_, i64>(1)? != 0,
                    speed: r.get(2)?,
                    quality_mode: QualityModeSetting::from_db_str(&qm),
                    shorts_quality_mode: QualityModeSetting::from_db_str(&sqm),
                    max_auto_height: max_h.and_then(|v| u64::try_from(v).ok()),
                    preferred_codec: r.get(5)?,
                    hwdec_enabled: r.get::<_, i64>(6)? != 0,
                    audio_lang: r.get(7)?,
                    captions_enabled: r.get::<_, i64>(8)? != 0,
                    caption_lang: r.get(9)?,
                    sub_font_scale: r.get::<_, f64>(27)? as f32,
                    sub_bottom_margin: r.get::<_, f64>(28)? as f32,
                    sub_bg_alpha: sub_alpha.clamp(0, 255) as u8,
                    sponsor_skip: r.get::<_, i64>(10)? != 0,
                    sb_categories: r.get(32)?,
                    sb_excluded_channels: serde_json::from_str(&sb_excl_json).unwrap_or_default(),
                    ryd_enabled: r.get::<_, i64>(30)? != 0,
                    dearrow_enabled: r.get::<_, i64>(31)? != 0,
                    buffer_profile: BufferProfileSetting::from_db_str(&bp),
                    power_mode: PowerModeSetting::from_db_str(&pm),
                    background_playback: r.get::<_, i64>(13)? != 0,
                    tone_mapping: ToneMappingSetting::from_db_str(&tm),
                    interpolation: r.get::<_, i64>(15)? != 0,
                    loudnorm: r.get::<_, i64>(16)? != 0,
                    autoplay_next: r.get::<_, i64>(17)? != 0,
                    autoplay_policy: AutoplayPolicy::from_db_str(&ap_pol),
                    persist_queue: r.get::<_, i64>(25)? != 0,
                    loop_enabled: r.get::<_, i64>(18)? != 0,
                    record_watch_history: r.get::<_, i64>(19)? != 0,
                    record_search_history: r.get::<_, i64>(20)? != 0,
                    auto_resume: r.get::<_, i64>(21)? != 0,
                    history_retention_days: ret_days.and_then(|v| u32::try_from(v).ok()),
                    search_history_limit: usize::try_from(sh_lim.max(10)).unwrap_or(100),
                    private_mode: r.get::<_, i64>(24)? != 0,
                    hide_shorts: r.get::<_, i64>(34)? != 0,
                    hide_watched: r.get::<_, i64>(35)? != 0,
                    hide_upcoming: r.get::<_, i64>(36)? != 0,
                    blocked_channels: serde_json::from_str(&blk_ch_json).unwrap_or_default(),
                    blocked_keywords: serde_json::from_str(&blk_kw_json).unwrap_or_default(),
                    downloads_external_dir: dl_dir,
                })
            },
        )
        .map_err(|e| map_err("load_profile_settings", e))?;
    Ok(row.sanitized())
}

pub fn save_profile_settings(
    conn: &Connection,
    profile_id: i64,
    settings: &ProfileSettings,
) -> Result<(), AppError> {
    let s = settings.clone().sanitized();
    let sb_excl = serde_json::to_string(&s.sb_excluded_channels).unwrap_or_else(|_| "[]".into());
    let blk_ch = serde_json::to_string(&s.blocked_channels).unwrap_or_else(|_| "[]".into());
    let blk_kw = serde_json::to_string(&s.blocked_keywords).unwrap_or_else(|_| "[]".into());
    conn.execute(
        "UPDATE profiles SET
            updated_at = ?1,
            volume = ?2,
            muted = ?3,
            speed = ?4,
            quality_mode = ?5,
            max_auto_height = ?6,
            preferred_codec = ?7,
            hwdec_enabled = ?8,
            audio_lang = ?9,
            captions_enabled = ?10,
            caption_lang = ?11,
            sponsor_skip = ?12,
            buffer_profile = ?13,
            power_mode = ?14,
            background_playback = ?15,
            tone_mapping = ?16,
            interpolation = ?17,
            loudnorm = ?18,
            autoplay_next = ?19,
            loop_enabled = ?20,
            record_watch_history = ?21,
            record_search_history = ?22,
            auto_resume = ?23,
            history_retention_days = ?24,
            search_history_limit = ?25,
            private_mode = ?26,
            persist_queue = ?28,
            autoplay_policy = ?29,
            sub_font_scale = ?30,
            sub_bottom_margin = ?31,
            sub_bg_alpha = ?32,
            ryd_enabled = ?33,
            dearrow_enabled = ?34,
            sb_categories = ?35,
            sb_excluded_channels = ?36,
            hide_shorts = ?37,
            hide_watched = ?38,
            hide_upcoming = ?39,
            blocked_channels = ?40,
            blocked_keywords = ?41,
            shorts_quality_mode = ?42,
            downloads_external_dir = ?43
         WHERE id = ?27",
        params![
            now_unix(),
            s.volume,
            i64::from(s.muted),
            s.speed,
            s.quality_mode.as_db_str(),
            s.max_auto_height.map(|v| v as i64),
            s.preferred_codec,
            i64::from(s.hwdec_enabled),
            s.audio_lang,
            i64::from(s.captions_enabled),
            s.caption_lang,
            i64::from(s.sponsor_skip),
            s.buffer_profile.as_db_str(),
            s.power_mode.as_db_str(),
            i64::from(s.background_playback),
            s.tone_mapping.as_db_str(),
            i64::from(s.interpolation),
            i64::from(s.loudnorm),
            i64::from(s.autoplay_next),
            i64::from(s.loop_enabled),
            i64::from(s.record_watch_history),
            i64::from(s.record_search_history),
            i64::from(s.auto_resume),
            s.history_retention_days.map(i64::from),
            s.search_history_limit as i64,
            i64::from(s.private_mode),
            profile_id,
            i64::from(s.persist_queue),
            s.autoplay_policy.as_db_str(),
            f64::from(s.sub_font_scale),
            f64::from(s.sub_bottom_margin),
            i64::from(s.sub_bg_alpha),
            i64::from(s.ryd_enabled),
            i64::from(s.dearrow_enabled),
            s.sb_categories,
            sb_excl,
            i64::from(s.hide_shorts),
            i64::from(s.hide_watched),
            i64::from(s.hide_upcoming),
            blk_ch,
            blk_kw,
            s.shorts_quality_mode.as_db_str(),
            s.downloads_external_dir,
        ],
    )
    .map_err(|e| map_err("save_profile_settings", e))?;
    Ok(())
}

pub fn upsert_history(
    conn: &Connection,
    profile_id: i64,
    input: &WatchRecordInput,
) -> Result<(), AppError> {
    if input.video_id.trim().is_empty() || input.title.trim().is_empty() {
        return Ok(());
    }
    let ts = input.last_watched_at.unwrap_or_else(now_unix);
    let dur = if input.duration_secs.is_finite() {
        input.duration_secs.max(0.0)
    } else {
        0.0
    };
    let pos = if input.position_secs.is_finite() {
        input.position_secs.max(0.0)
    } else {
        0.0
    };
    let (progress, completed) = compute_progress(pos, dur);
    conn.execute(
        "INSERT INTO watch_history
            (profile_id, video_id, channel_id, title, channel_name, thumb_url,
             duration_secs, position_secs, progress, completed, last_watched_at, watch_count)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1)
         ON CONFLICT(profile_id, video_id) DO UPDATE SET
            channel_id = CASE WHEN excluded.channel_id != '' THEN excluded.channel_id ELSE watch_history.channel_id END,
            title = excluded.title,
            channel_name = CASE WHEN excluded.channel_name != '' THEN excluded.channel_name ELSE watch_history.channel_name END,
            thumb_url = CASE WHEN excluded.thumb_url != '' THEN excluded.thumb_url ELSE watch_history.thumb_url END,
            duration_secs = CASE WHEN excluded.duration_secs > 0 THEN excluded.duration_secs ELSE watch_history.duration_secs END,
            position_secs = excluded.position_secs,
            progress = excluded.progress,
            completed = MAX(watch_history.completed, excluded.completed),
            last_watched_at = MAX(watch_history.last_watched_at, excluded.last_watched_at),
            watch_count = watch_history.watch_count + 1",
        params![
            profile_id,
            input.video_id.trim(),
            input.channel_id.trim(),
            input.title.trim(),
            input.channel_name.trim(),
            input.thumb_url.trim(),
            dur,
            pos,
            progress,
            i64::from(completed),
            ts,
        ],
    )
    .map_err(|e| map_err("upsert_history", e))?;
    if let Some(days) = input.retention_days {
        let cutoff = ts.saturating_sub(i64::from(days) * 86_400);
        let _ = conn.execute(
            "DELETE FROM watch_history WHERE profile_id = ?1 AND last_watched_at < ?2",
            params![profile_id, cutoff],
        );
    }
    Ok(())
}

pub fn query_history(
    conn: &Connection,
    profile_id: i64,
    search: &str,
    limit: usize,
    offset: usize,
) -> Result<Vec<HistoryEntry>, AppError> {
    let q = search.trim();
    let lim = i64::try_from(limit.min(500)).unwrap_or(100);
    let off = i64::try_from(offset).unwrap_or(0);
    let map_row = |r: &rusqlite::Row<'_>| {
        Ok(HistoryEntry {
            video_id: r.get(0)?,
            channel_id: r.get(1)?,
            title: r.get(2)?,
            channel_name: r.get(3)?,
            thumb_url: r.get(4)?,
            duration_secs: r.get(5)?,
            position_secs: r.get(6)?,
            progress: r.get(7)?,
            completed: r.get::<_, i64>(8)? != 0,
            last_watched_at: r.get(9)?,
            watch_count: r.get(10)?,
        })
    };
    if q.is_empty() {
        let mut stmt = conn
            .prepare(
                "SELECT video_id, channel_id, title, channel_name, thumb_url,
                        duration_secs, position_secs, progress, completed, last_watched_at, watch_count
                 FROM watch_history
                 WHERE profile_id = ?1
                 ORDER BY last_watched_at DESC
                 LIMIT ?2 OFFSET ?3",
            )
            .map_err(|e| map_err("prepare query_history", e))?;
        let rows = stmt
            .query_map(params![profile_id, lim, off], map_row)
            .map_err(|e| map_err("query_history", e))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| map_err("collect query_history", e))
    } else {
        let pat = format!("%{q}%");
        let mut stmt = conn
            .prepare(
                "SELECT video_id, channel_id, title, channel_name, thumb_url,
                        duration_secs, position_secs, progress, completed, last_watched_at, watch_count
                 FROM watch_history
                 WHERE profile_id = ?1 AND (title LIKE ?2 OR channel_name LIKE ?2)
                 ORDER BY last_watched_at DESC
                 LIMIT ?3 OFFSET ?4",
            )
            .map_err(|e| map_err("prepare search query_history", e))?;
        let rows = stmt
            .query_map(params![profile_id, pat, lim, off], map_row)
            .map_err(|e| map_err("search query_history", e))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| map_err("collect search query_history", e))
    }
}

pub fn delete_history_entry(
    conn: &Connection,
    profile_id: i64,
    video_id: &str,
) -> Result<(), AppError> {
    conn.execute(
        "DELETE FROM watch_history WHERE profile_id = ?1 AND video_id = ?2",
        params![profile_id, video_id],
    )
    .map_err(|e| map_err("delete_history_entry", e))?;
    Ok(())
}

pub fn delete_history_range(
    conn: &Connection,
    profile_id: i64,
    from_unix: i64,
    to_unix: i64,
) -> Result<usize, AppError> {
    let n = conn
        .execute(
            "DELETE FROM watch_history WHERE profile_id = ?1 AND last_watched_at BETWEEN ?2 AND ?3",
            params![profile_id, from_unix.min(to_unix), from_unix.max(to_unix)],
        )
        .map_err(|e| map_err("delete_history_range", e))?;
    Ok(n)
}

pub fn clear_history(conn: &Connection, profile_id: i64) -> Result<(), AppError> {
    conn.execute(
        "DELETE FROM watch_history WHERE profile_id = ?1",
        params![profile_id],
    )
    .map_err(|e| map_err("clear_history", e))?;
    Ok(())
}

pub fn upsert_resume(
    conn: &Connection,
    profile_id: i64,
    video_id: &str,
    position_secs: f64,
    duration_secs: f64,
) -> Result<(), AppError> {
    if video_id.trim().is_empty()
        || !position_secs.is_finite()
        || !duration_secs.is_finite()
        || duration_secs <= 1.0
    {
        return Ok(());
    }
    let pos = position_secs.clamp(0.0, duration_secs);
    let (_, completed) = compute_progress(pos, duration_secs);
    conn.execute(
        "INSERT INTO playback_resume (profile_id, video_id, position_secs, duration_secs, completed, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(profile_id, video_id) DO UPDATE SET
            position_secs = excluded.position_secs,
            duration_secs = excluded.duration_secs,
            completed = excluded.completed,
            updated_at = excluded.updated_at",
        params![profile_id, video_id.trim(), pos, duration_secs, i64::from(completed), now_unix()],
    )
    .map_err(|e| map_err("upsert_resume", e))?;
    Ok(())
}

pub fn record_watch(
    conn: &mut Connection,
    profile_id: i64,
    save_history: bool,
    save_resume: bool,
    input: &WatchRecordInput,
) -> Result<(), AppError> {
    if !save_history && !save_resume {
        return Ok(());
    }
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| map_err("begin record_watch", e))?;
    if save_history {
        upsert_history(&tx, profile_id, input)?;
    }
    if save_resume {
        upsert_resume(
            &tx,
            profile_id,
            &input.video_id,
            input.position_secs,
            input.duration_secs,
        )?;
    }
    tx.commit().map_err(|e| map_err("commit record_watch", e))
}

pub fn get_resume(
    conn: &Connection,
    profile_id: i64,
    video_id: &str,
) -> Result<Option<ResumeEntry>, AppError> {
    conn.query_row(
        "SELECT video_id, position_secs, duration_secs, completed, updated_at
         FROM playback_resume WHERE profile_id = ?1 AND video_id = ?2",
        params![profile_id, video_id],
        |r| {
            Ok(ResumeEntry {
                video_id: r.get(0)?,
                position_secs: r.get(1)?,
                duration_secs: r.get(2)?,
                completed: r.get::<_, i64>(3)? != 0,
                updated_at: r.get(4)?,
            })
        },
    )
    .optional()
    .map_err(|e| map_err("get_resume", e))
}

pub fn list_resume_entries(
    conn: &Connection,
    profile_id: i64,
    limit: usize,
    offset: usize,
) -> Result<Vec<ResumeEntry>, AppError> {
    let lim = i64::try_from(limit.min(500)).unwrap_or(500);
    let off = i64::try_from(offset).unwrap_or(0);
    let mut stmt = conn
        .prepare(
            "SELECT video_id, position_secs, duration_secs, completed, updated_at
             FROM playback_resume
             WHERE profile_id = ?1
             ORDER BY updated_at DESC, video_id ASC
             LIMIT ?2 OFFSET ?3",
        )
        .map_err(|e| map_err("prepare list_resume_entries", e))?;
    stmt.query_map(params![profile_id, lim, off], |r| {
        Ok(ResumeEntry {
            video_id: r.get(0)?,
            position_secs: r.get(1)?,
            duration_secs: r.get(2)?,
            completed: r.get::<_, i64>(3)? != 0,
            updated_at: r.get(4)?,
        })
    })
    .map_err(|e| map_err("query list_resume_entries", e))?
    .collect::<Result<Vec<_>, _>>()
    .map_err(|e| map_err("collect list_resume_entries", e))
}

pub fn clear_resume_entry(
    conn: &Connection,
    profile_id: i64,
    video_id: &str,
) -> Result<(), AppError> {
    conn.execute(
        "DELETE FROM playback_resume WHERE profile_id = ?1 AND video_id = ?2",
        params![profile_id, video_id],
    )
    .map_err(|e| map_err("clear_resume_entry", e))?;
    Ok(())
}

pub fn upsert_subscription(
    conn: &Connection,
    profile_id: i64,
    sub: &LocalSubscription,
) -> Result<(), AppError> {
    if sub.channel_id.trim().is_empty() || sub.channel_name.trim().is_empty() {
        return Err(AppError::Storage(
            "subscription missing channel ID or name".into(),
        ));
    }
    let ts = if sub.subscribed_at > 0 {
        sub.subscribed_at
    } else {
        now_unix()
    };
    conn.execute(
        "INSERT INTO subscriptions
            (profile_id, channel_id, channel_name, avatar_url, handle, group_name,
             subscribed_at, last_checked_at, latest_video_id, latest_title)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(profile_id, channel_id) DO UPDATE SET
            channel_name = excluded.channel_name,
            avatar_url = CASE WHEN excluded.avatar_url != '' THEN excluded.avatar_url ELSE subscriptions.avatar_url END,
            handle = CASE WHEN excluded.handle != '' THEN excluded.handle ELSE subscriptions.handle END,
            group_name = CASE WHEN excluded.group_name != '' THEN excluded.group_name ELSE subscriptions.group_name END",
        params![
            profile_id,
            sub.channel_id.trim(),
            sub.channel_name.trim(),
            sub.avatar_url.trim(),
            sub.handle.trim(),
            sub.group_name.trim(),
            ts,
            sub.last_checked_at,
            sub.latest_video_id,
            sub.latest_title,
        ],
    )
    .map_err(|e| map_err("upsert_subscription", e))?;
    Ok(())
}

pub fn remove_subscription(
    conn: &Connection,
    profile_id: i64,
    channel_id: &str,
) -> Result<(), AppError> {
    conn.execute(
        "DELETE FROM subscriptions WHERE profile_id = ?1 AND channel_id = ?2",
        params![profile_id, channel_id],
    )
    .map_err(|e| map_err("remove_subscription", e))?;
    Ok(())
}

pub fn list_subscriptions(
    conn: &Connection,
    profile_id: i64,
    search: &str,
    sort: SubscriptionSort,
) -> Result<Vec<LocalSubscription>, AppError> {
    let q = search.trim();
    let order = match sort {
        SubscriptionSort::Recent => "subscribed_at DESC, channel_name COLLATE NOCASE ASC",
        SubscriptionSort::Name => "channel_name COLLATE NOCASE ASC",
    };
    let sql = if q.is_empty() {
        format!(
            "SELECT channel_id, channel_name, avatar_url, handle, group_name,
                    subscribed_at, last_checked_at, latest_video_id, latest_title
             FROM subscriptions WHERE profile_id = ?1 ORDER BY {order}"
        )
    } else {
        format!(
            "SELECT channel_id, channel_name, avatar_url, handle, group_name,
                    subscribed_at, last_checked_at, latest_video_id, latest_title
             FROM subscriptions WHERE profile_id = ?1
             AND (channel_name LIKE ?2 OR group_name LIKE ?2 OR channel_id LIKE ?2)
             ORDER BY {order}"
        )
    };
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| map_err("prepare list_subs", e))?;
    let map_row = |r: &rusqlite::Row<'_>| {
        Ok(LocalSubscription {
            channel_id: r.get(0)?,
            channel_name: r.get(1)?,
            avatar_url: r.get(2)?,
            handle: r.get(3)?,
            group_name: r.get(4)?,
            subscribed_at: r.get(5)?,
            last_checked_at: r.get(6)?,
            latest_video_id: r.get(7)?,
            latest_title: r.get(8)?,
        })
    };
    if q.is_empty() {
        stmt.query_map(params![profile_id], map_row)
            .map_err(|e| map_err("query list_subs", e))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| map_err("collect list_subs", e))
    } else {
        let pat = format!("%{q}%");
        stmt.query_map(params![profile_id, pat], map_row)
            .map_err(|e| map_err("query search list_subs", e))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| map_err("collect search list_subs", e))
    }
}

pub fn upsert_subscription_feed(
    conn: &mut Connection,
    profile_id: i64,
    channel_id: &str,
    avatar_url: Option<&str>,
    items: &[SubFeedItem],
) -> Result<(), AppError> {
    let ts = now_unix();
    let av = avatar_url.unwrap_or_default().trim();
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| map_err("begin upsert_sub_feed", e))?;
    if let Some(first) = items.first() {
        let _ = tx.execute(
            "UPDATE subscriptions
             SET last_checked_at = ?1,
                 latest_video_id = ?2,
                 latest_title = ?3,
                 avatar_url = CASE WHEN ?4 != '' THEN ?4 ELSE avatar_url END
             WHERE profile_id = ?5 AND channel_id = ?6",
            params![ts, first.video_id, first.title, av, profile_id, channel_id],
        );
    } else {
        let _ = tx.execute(
            "UPDATE subscriptions
             SET last_checked_at = ?1,
                 avatar_url = CASE WHEN ?2 != '' THEN ?2 ELSE avatar_url END
             WHERE profile_id = ?3 AND channel_id = ?4",
            params![ts, av, profile_id, channel_id],
        );
    }
    for it in items {
        tx.execute(
            "INSERT INTO subscription_feed
                (profile_id, video_id, channel_id, title, channel_name, meta, duration, thumb_url, discovered_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(profile_id, video_id) DO UPDATE SET
                title = excluded.title,
                channel_name = excluded.channel_name,
                meta = excluded.meta,
                duration = excluded.duration,
                thumb_url = excluded.thumb_url,
                discovered_at = excluded.discovered_at",
            params![
                profile_id,
                it.video_id,
                channel_id,
                it.title,
                it.channel_name,
                it.meta,
                it.duration,
                it.thumb_url,
                it.discovered_at.max(1),
            ],
        )
        .map_err(|e| map_err("insert sub_feed", e))?;
    }
    tx.commit().map_err(|e| map_err("commit sub_feed", e))
}

pub fn mark_subscription_checked(
    conn: &Connection,
    profile_id: i64,
    channel_id: &str,
) -> Result<(), AppError> {
    conn.execute(
        "UPDATE subscriptions SET last_checked_at = ?1 WHERE profile_id = ?2 AND channel_id = ?3",
        params![now_unix().max(1), profile_id, channel_id],
    )
    .map_err(|e| map_err("mark_subscription_checked", e))?;
    Ok(())
}

pub fn list_subscription_feed(
    conn: &Connection,
    profile_id: i64,
    limit: usize,
) -> Result<Vec<SubFeedItem>, AppError> {
    let lim = limit.min(300);
    // ponytail: sorts up to 1000 cached rows in Rust without schema migration; add a published_at column if feeds grow past 1000 rows.
    let fetch_lim = i64::try_from(lim.max(1000)).unwrap_or(1000);
    let mut stmt = conn
        .prepare(
            "SELECT video_id, channel_id, title, channel_name, meta, duration, thumb_url, discovered_at
             FROM subscription_feed WHERE profile_id = ?1
             ORDER BY discovered_at DESC, rowid ASC LIMIT ?2",
        )
        .map_err(|e| map_err("prepare list_sub_feed", e))?;
    let mut items = stmt
        .query_map(params![profile_id, fetch_lim], |r| {
            Ok(SubFeedItem {
                video_id: r.get(0)?,
                channel_id: r.get(1)?,
                title: r.get(2)?,
                channel_name: r.get(3)?,
                meta: r.get(4)?,
                duration: r.get(5)?,
                thumb_url: r.get(6)?,
                discovered_at: r.get(7)?,
            })
        })
        .map_err(|e| map_err("query list_sub_feed", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_err("collect list_sub_feed", e))?;
    sort_sub_feed_latest(&mut items);
    items.truncate(lim);
    Ok(items)
}

pub fn list_collections(
    conn: &Connection,
    profile_id: i64,
) -> Result<Vec<CollectionSummary>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT c.id, c.kind, c.name, COUNT(i.id), c.updated_at,
                    COALESCE((
                        SELECT ci.thumb_url
                        FROM collection_items ci
                        WHERE ci.collection_id = c.id AND ci.thumb_url <> ''
                        ORDER BY ci.position ASC, ci.id ASC
                        LIMIT 1
                    ), '')
             FROM collections c
             LEFT JOIN collection_items i ON i.collection_id = c.id
             WHERE c.profile_id = ?1
             GROUP BY c.id
             ORDER BY CASE c.kind
                WHEN 'watch_later' THEN 0
                WHEN 'favorites' THEN 1
                ELSE 2
             END, c.name COLLATE NOCASE ASC",
        )
        .map_err(|e| map_err("prepare list_collections", e))?;
    stmt.query_map(params![profile_id], |r| {
        let kind_s: String = r.get(1)?;
        let cnt: i64 = r.get(3)?;
        Ok(CollectionSummary {
            id: r.get(0)?,
            kind: CollectionKind::from_db_str(&kind_s),
            name: r.get(2)?,
            item_count: usize::try_from(cnt.max(0)).unwrap_or(0),
            updated_at: r.get(4)?,
            cover_thumb_url: r.get(5)?,
        })
    })
    .map_err(|e| map_err("query list_collections", e))?
    .collect::<Result<Vec<_>, _>>()
    .map_err(|e| map_err("collect list_collections", e))
}

pub fn resolve_builtin_collection_id(
    conn: &Connection,
    profile_id: i64,
    kind: CollectionKind,
) -> Result<i64, AppError> {
    conn.query_row(
        "SELECT id FROM collections WHERE profile_id = ?1 AND kind = ?2 LIMIT 1",
        params![profile_id, kind.as_db_str()],
        |r| r.get(0),
    )
    .map_err(|e| map_err("resolve builtin collection", e))
}

pub fn create_playlist(conn: &Connection, profile_id: i64, name: &str) -> Result<i64, AppError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 100 {
        return Err(AppError::Storage(
            "playlist name must be between 1 and 100 characters".to_owned(),
        ));
    }
    let ts = now_unix();
    conn.execute(
        "INSERT INTO collections (profile_id, kind, name, created_at, updated_at)
         VALUES (?1, 'playlist', ?2, ?3, ?4)",
        params![profile_id, trimmed, ts, ts],
    )
    .map_err(|e| map_err("create_playlist", e))?;
    Ok(conn.last_insert_rowid())
}

pub fn rename_playlist(
    conn: &Connection,
    profile_id: i64,
    collection_id: i64,
    new_name: &str,
) -> Result<(), AppError> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() || trimmed.len() > 100 {
        return Err(AppError::Storage(
            "playlist name must be between 1 and 100 characters".to_owned(),
        ));
    }
    let n = conn
        .execute(
            "UPDATE collections SET name = ?1, updated_at = ?2
             WHERE id = ?3 AND profile_id = ?4 AND kind = 'playlist'",
            params![trimmed, now_unix(), collection_id, profile_id],
        )
        .map_err(|e| map_err("rename_playlist", e))?;
    if n == 0 {
        return Err(AppError::Storage("editable playlist not found".to_owned()));
    }
    Ok(())
}

pub fn delete_playlist(
    conn: &Connection,
    profile_id: i64,
    collection_id: i64,
) -> Result<(), AppError> {
    let n = conn
        .execute(
            "DELETE FROM collections WHERE id = ?1 AND profile_id = ?2 AND kind = 'playlist'",
            params![collection_id, profile_id],
        )
        .map_err(|e| map_err("delete_playlist", e))?;
    if n == 0 {
        return Err(AppError::Storage("deletable playlist not found".to_owned()));
    }
    Ok(())
}

pub fn add_item_to_collection(
    conn: &mut Connection,
    collection_id: i64,
    video_id: &str,
    title: &str,
    channel_name: &str,
    duration: &str,
    thumb_url: &str,
) -> Result<bool, AppError> {
    if video_id.trim().is_empty() {
        return Ok(false);
    }
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| map_err("begin add_item", e))?;
    let next_pos: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM collection_items WHERE collection_id = ?1",
            params![collection_id],
            |r| r.get(0),
        )
        .map_err(|e| map_err("next collection pos", e))?;
    let ts = now_unix();
    let inserted = tx
        .execute(
            "INSERT OR IGNORE INTO collection_items
                (collection_id, video_id, position, title, channel_name, duration, thumb_url, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                collection_id,
                video_id.trim(),
                next_pos,
                title.trim(),
                channel_name.trim(),
                duration.trim(),
                thumb_url.trim(),
                ts
            ],
        )
        .map_err(|e| map_err("insert collection item", e))?;
    if inserted > 0 {
        tx.execute(
            "UPDATE collections SET updated_at = ?1 WHERE id = ?2",
            params![ts, collection_id],
        )
        .map_err(|e| map_err("bump collection time", e))?;
    }
    tx.commit().map_err(|e| map_err("commit add_item", e))?;
    Ok(inserted > 0)
}

pub fn remove_item_from_collection(
    conn: &mut Connection,
    collection_id: i64,
    video_id: &str,
) -> Result<(), AppError> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| map_err("begin remove_item", e))?;
    let removed_pos: Option<i64> = tx
        .query_row(
            "DELETE FROM collection_items WHERE collection_id = ?1 AND video_id = ?2 RETURNING position",
            params![collection_id, video_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| map_err("delete collection item", e))?;
    if let Some(pos) = removed_pos {
        tx.execute(
            "UPDATE collection_items SET position = position - 1 WHERE collection_id = ?1 AND position > ?2",
            params![collection_id, pos],
        )
        .map_err(|e| map_err("compact collection positions", e))?;
        tx.execute(
            "UPDATE collections SET updated_at = ?1 WHERE id = ?2",
            params![now_unix(), collection_id],
        )
        .map_err(|e| map_err("touch collection remove", e))?;
    }
    tx.commit().map_err(|e| map_err("commit remove_item", e))
}

#[allow(dead_code)]
fn renumber_positions(conn: &Connection, collection_id: i64) -> Result<(), AppError> {
    let mut stmt = conn
        .prepare("SELECT id, position FROM collection_items WHERE collection_id = ?1 ORDER BY position ASC, id ASC")
        .map_err(|e| map_err("prepare renumber", e))?;
    let rows: Vec<(i64, i64)> = stmt
        .query_map(params![collection_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| map_err("query renumber", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_err("collect renumber", e))?;
    let mut upd = conn
        .prepare("UPDATE collection_items SET position = ?1 WHERE id = ?2")
        .map_err(|e| map_err("prepare update position", e))?;
    for (idx, (item_id, cur_pos)) in rows.into_iter().enumerate() {
        let target = idx as i64;
        if cur_pos != target {
            upd.execute(params![target, item_id])
                .map_err(|e| map_err("update position", e))?;
        }
    }
    Ok(())
}

pub fn move_collection_item(
    conn: &mut Connection,
    collection_id: i64,
    video_id: &str,
    destination: crate::storage::models::CollectionMove,
) -> Result<(), AppError> {
    use crate::storage::models::CollectionMove;

    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| map_err("begin move item", e))?;
    // Resolve both rows inside the transaction so a stale drop cannot move a replacement.
    let (dir, target) = match destination {
        CollectionMove::Up => (-1i64, None),
        CollectionMove::Down => (1i64, None),
        CollectionMove::Onto(id) => (0i64, Some(id)),
    };
    let positions = tx
        .query_row(
            "SELECT a.position, b.position FROM collection_items a
         JOIN collection_items b ON b.collection_id = a.collection_id
         WHERE a.collection_id = ?1 AND a.video_id = ?2
         AND b.position = CASE
            WHEN ?4 IS NOT NULL THEN
                (SELECT position FROM collection_items WHERE collection_id = ?1 AND video_id = ?4)
            WHEN ?3 < 0 THEN
                (SELECT MAX(position) FROM collection_items WHERE collection_id = ?1 AND position < a.position)
            ELSE
                (SELECT MIN(position) FROM collection_items WHERE collection_id = ?1 AND position > a.position)
         END",
            params![collection_id, video_id, dir, target],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(|e| map_err("find collection move endpoints", e))?;
    if let Some((from, to)) = positions.filter(|(a, b)| a != b) {
        tx.execute(
            "UPDATE collection_items SET position = CASE WHEN position = ?2 THEN ?3 ELSE position + ?4 END
             WHERE collection_id = ?1 AND position BETWEEN MIN(?2, ?3) AND MAX(?2, ?3)",
            params![collection_id, from, to, if from < to { -1 } else { 1 }],
        )
        .map_err(|e| map_err("shift collection positions", e))?;
        tx.execute(
            "UPDATE collections SET updated_at = ?1 WHERE id = ?2",
            params![now_unix(), collection_id],
        )
        .map_err(|e| map_err("touch collection move", e))?;
    }
    tx.commit().map_err(|e| map_err("commit move item", e))?;
    Ok(())
}

pub fn transfer_collection_item(
    conn: &mut Connection,
    src_collection_id: i64,
    dst_collection_id: i64,
    video_id: &str,
    remove_from_src: bool,
) -> Result<(), AppError> {
    if src_collection_id == dst_collection_id {
        return Ok(());
    }
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| map_err("begin transfer_item", e))?;
    let row: Option<(String, String, String, String)> = tx
        .query_row(
            "SELECT title, channel_name, duration, thumb_url FROM collection_items
             WHERE collection_id = ?1 AND video_id = ?2",
            params![src_collection_id, video_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(|e| map_err("fetch transfer src item", e))?;
    let Some((title, channel_name, duration, thumb_url)) = row else {
        return Ok(());
    };
    let next_pos: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM collection_items WHERE collection_id = ?1",
            params![dst_collection_id],
            |r| r.get(0),
        )
        .map_err(|e| map_err("transfer dst pos", e))?;
    let ts = now_unix();
    tx.execute(
        "INSERT OR IGNORE INTO collection_items
            (collection_id, video_id, position, title, channel_name, duration, thumb_url, added_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            dst_collection_id,
            video_id,
            next_pos,
            title,
            channel_name,
            duration,
            thumb_url,
            ts
        ],
    )
    .map_err(|e| map_err("insert transfer dst", e))?;
    if remove_from_src {
        let removed_pos: Option<i64> = tx
            .query_row(
                "DELETE FROM collection_items WHERE collection_id = ?1 AND video_id = ?2 RETURNING position",
                params![src_collection_id, video_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| map_err("delete transfer src", e))?;
        if let Some(pos) = removed_pos {
            tx.execute(
                "UPDATE collection_items SET position = position - 1 WHERE collection_id = ?1 AND position > ?2",
                params![src_collection_id, pos],
            )
            .map_err(|e| map_err("compact transfer src positions", e))?;
        }
    }
    tx.execute(
        "UPDATE collections SET updated_at = ?1 WHERE id IN (?2, ?3)",
        params![ts, src_collection_id, dst_collection_id],
    )
    .map_err(|e| map_err("touch transfer collections", e))?;
    tx.commit().map_err(|e| map_err("commit transfer_item", e))
}

pub fn query_collection_items(
    conn: &Connection,
    collection_id: i64,
    search: &str,
    limit: usize,
    offset: usize,
) -> Result<Vec<CollectionItem>, AppError> {
    let q = search.trim();
    let lim = i64::try_from(limit.min(1000)).unwrap_or(200);
    let off = i64::try_from(offset).unwrap_or(0);
    let map_row = |r: &rusqlite::Row<'_>| {
        Ok(CollectionItem {
            id: r.get(0)?,
            collection_id: r.get(1)?,
            video_id: r.get(2)?,
            position: r.get(3)?,
            title: r.get(4)?,
            channel_name: r.get(5)?,
            duration: r.get(6)?,
            thumb_url: r.get(7)?,
            added_at: r.get(8)?,
        })
    };
    if q.is_empty() {
        let mut stmt = conn
            .prepare(
                "SELECT id, collection_id, video_id, position, title, channel_name, duration, thumb_url, added_at
                 FROM collection_items WHERE collection_id = ?1 ORDER BY position ASC LIMIT ?2 OFFSET ?3",
            )
            .map_err(|e| map_err("prepare query_collection_items", e))?;
        stmt.query_map(params![collection_id, lim, off], map_row)
            .map_err(|e| map_err("query_collection_items", e))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| map_err("collect query_collection_items", e))
    } else {
        let pat = format!("%{q}%");
        let mut stmt = conn
            .prepare(
                "SELECT id, collection_id, video_id, position, title, channel_name, duration, thumb_url, added_at
                 FROM collection_items
                 WHERE collection_id = ?1 AND (title LIKE ?2 OR channel_name LIKE ?2 OR video_id LIKE ?2)
                 ORDER BY position ASC LIMIT ?3 OFFSET ?4",
            )
            .map_err(|e| map_err("prepare search query_collection_items", e))?;
        stmt.query_map(params![collection_id, pat, lim, off], map_row)
            .map_err(|e| map_err("search query_collection_items", e))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| map_err("collect search query_collection_items", e))
    }
}

#[allow(dead_code)]
pub fn collection_queue(
    conn: &Connection,
    collection_id: i64,
    start_video_id: Option<&str>,
) -> Result<Vec<String>, AppError> {
    Ok(
        collection_queue_entries(conn, collection_id, start_video_id)?
            .into_iter()
            .map(|e| e.video_id)
            .collect(),
    )
}

pub fn collection_queue_entries(
    conn: &Connection,
    collection_id: i64,
    start_video_id: Option<&str>,
) -> Result<Vec<QueueEntry>, AppError> {
    // ponytail: Queue up to 50,000 items.
    const MAX_QUEUE_ITEMS: usize = 50_000;
    let mut stmt = conn
        .prepare(
            "SELECT video_id, title, channel_name, duration, thumb_url
             FROM collection_items WHERE collection_id = ?1 AND position >=
             CASE WHEN ?2 IS NULL THEN 0 ELSE COALESCE((SELECT position FROM collection_items
                 WHERE collection_id = ?1 AND video_id = ?2), 9223372036854775807) END
             ORDER BY position LIMIT ?3",
        )
        .map_err(|e| map_err("prepare collection queue", e))?;
    let items = stmt
        .query_map(
            params![collection_id, start_video_id, MAX_QUEUE_ITEMS as i64 + 1],
            |r| {
                Ok(QueueEntry {
                    video_id: r.get(0)?,
                    title: r.get(1)?,
                    channel_name: r.get(2)?,
                    duration: r.get(3)?,
                    thumb_url: r.get(4)?,
                    manual: false,
                    unavailable: false,
                })
            },
        )
        .map_err(|e| map_err("load collection queue", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_err("read collection queue", e))?;
    if items.len() > MAX_QUEUE_ITEMS {
        return Err(AppError::Storage(
            "playlist queue exceeds 50,000 videos".into(),
        ));
    }
    Ok(items)
}

pub fn list_watched_ids(
    conn: &Connection,
    profile_id: i64,
    limit: usize,
) -> Result<HashSet<String>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT video_id FROM watch_history
             WHERE profile_id = ?1 AND (completed = 1 OR progress >= 0.85)
             ORDER BY last_watched_at DESC LIMIT ?2",
        )
        .map_err(|e| map_err("prepare list_watched_ids", e))?;
    let set = stmt
        .query_map(params![profile_id, limit as i64], |r| r.get::<_, String>(0))
        .map_err(|e| map_err("query list_watched_ids", e))?
        .collect::<Result<HashSet<_>, _>>()
        .map_err(|e| map_err("collect list_watched_ids", e))?;
    Ok(set)
}

pub fn set_video_watched(
    conn: &mut Connection,
    profile_id: i64,
    input: &WatchRecordInput,
    watched: bool,
) -> Result<(), AppError> {
    let vid = input.video_id.trim();
    if vid.is_empty() {
        return Ok(());
    }
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| map_err("begin set_video_watched", e))?;
    if watched {
        let ts = now_unix();
        let dur = if input.duration_secs.is_finite() && input.duration_secs > 1.0 {
            input.duration_secs
        } else {
            60.0
        };
        tx.execute(
            "INSERT INTO watch_history
                (profile_id, video_id, channel_id, title, channel_name, thumb_url,
                 duration_secs, position_secs, progress, completed, last_watched_at, watch_count)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, 1.0, 1, ?8, 1)
             ON CONFLICT(profile_id, video_id) DO UPDATE SET
                completed = 1,
                progress = 1.0,
                position_secs = MAX(watch_history.position_secs, excluded.duration_secs),
                last_watched_at = ?8",
            params![
                profile_id,
                vid,
                input.channel_id.trim(),
                if input.title.trim().is_empty() {
                    vid
                } else {
                    input.title.trim()
                },
                input.channel_name.trim(),
                input.thumb_url.trim(),
                dur,
                ts,
            ],
        )
        .map_err(|e| map_err("mark watched", e))?;
        tx.execute(
            "DELETE FROM playback_resume WHERE profile_id = ?1 AND video_id = ?2",
            params![profile_id, vid],
        )
        .map_err(|e| map_err("clear resume on watched", e))?;
    } else {
        tx.execute(
            "UPDATE watch_history SET completed = 0, progress = 0.0, position_secs = 0.0
             WHERE profile_id = ?1 AND video_id = ?2",
            params![profile_id, vid],
        )
        .map_err(|e| map_err("mark unwatched history", e))?;
        tx.execute(
            "DELETE FROM playback_resume WHERE profile_id = ?1 AND video_id = ?2",
            params![profile_id, vid],
        )
        .map_err(|e| map_err("mark unwatched resume", e))?;
    }
    tx.commit()
        .map_err(|e| map_err("commit set_video_watched", e))
}

pub fn load_queue_state(
    conn: &Connection,
    profile_id: i64,
) -> Result<(Vec<QueueEntry>, Option<usize>, RepeatMode), AppError> {
    let (idx_raw, rep_raw): (Option<i64>, String) = conn
        .query_row(
            "SELECT queue_active_idx, queue_repeat_mode FROM profiles WHERE id = ?1",
            params![profile_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| map_err("query queue meta", e))?;
    let mut stmt = conn
        .prepare(
            "SELECT video_id, title, channel_name, duration, thumb_url, manual
             FROM playback_queue WHERE profile_id = ?1 ORDER BY position ASC LIMIT 50000",
        )
        .map_err(|e| map_err("prepare load_queue_state", e))?;
    let entries = stmt
        .query_map(params![profile_id], |r| {
            Ok(QueueEntry {
                video_id: r.get(0)?,
                title: r.get(1)?,
                channel_name: r.get(2)?,
                duration: r.get(3)?,
                thumb_url: r.get(4)?,
                manual: r.get::<_, i64>(5)? != 0,
                unavailable: false,
            })
        })
        .map_err(|e| map_err("query load_queue_state", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_err("collect load_queue_state", e))?;
    let idx = idx_raw
        .and_then(|i| usize::try_from(i).ok())
        .filter(|&i| i < entries.len());
    Ok((entries, idx, RepeatMode::from_db_str(&rep_raw)))
}

pub fn save_queue_state(
    conn: &mut Connection,
    profile_id: i64,
    entries: &[QueueEntry],
    active_idx: Option<usize>,
    repeat_mode: RepeatMode,
) -> Result<(), AppError> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| map_err("begin save_queue_state", e))?;
    tx.execute(
        "DELETE FROM playback_queue WHERE profile_id = ?1",
        params![profile_id],
    )
    .map_err(|e| map_err("clear playback_queue", e))?;
    {
        let mut stmt = tx
            .prepare(
                "INSERT INTO playback_queue
                    (profile_id, position, video_id, title, channel_name, duration, thumb_url, manual)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )
            .map_err(|e| map_err("prepare insert playback_queue", e))?;
        // ponytail: Persist up to 50,000 queue entries matching load_queue_state; upgrade when incremental queue delta writes are needed.
        const MAX_SAVED_QUEUE: usize = 50_000;
        for (pos, entry) in entries.iter().take(MAX_SAVED_QUEUE).enumerate() {
            stmt.execute(params![
                profile_id,
                pos as i64,
                entry.video_id,
                entry.title,
                entry.channel_name,
                entry.duration,
                entry.thumb_url,
                i64::from(entry.manual),
            ])
            .map_err(|e| map_err("insert playback_queue row", e))?;
        }
    }
    let idx_val = active_idx
        .filter(|&i| i < entries.len().min(50_000))
        .map(|i| i as i64);
    tx.execute(
        "UPDATE profiles SET queue_active_idx = ?1, queue_repeat_mode = ?2 WHERE id = ?3",
        params![idx_val, repeat_mode.as_db_str(), profile_id],
    )
    .map_err(|e| map_err("update queue meta", e))?;
    tx.commit()
        .map_err(|e| map_err("commit save_queue_state", e))
}

pub fn video_library_flags(
    conn: &Connection,
    profile_id: i64,
    video_id: &str,
    channel_id: &str,
) -> Result<VideoLibraryFlags, AppError> {
    let in_watch_later: bool = conn
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM collection_items i
                JOIN collections c ON c.id = i.collection_id
                WHERE c.profile_id = ?1 AND c.kind = 'watch_later' AND i.video_id = ?2
            )",
            params![profile_id, video_id],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
        != 0;
    let in_favorites: bool = conn
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM collection_items i
                JOIN collections c ON c.id = i.collection_id
                WHERE c.profile_id = ?1 AND c.kind = 'favorites' AND i.video_id = ?2
            )",
            params![profile_id, video_id],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
        != 0;
    let subscribed_channel = !channel_id.is_empty()
        && conn
            .query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM subscriptions WHERE profile_id = ?1 AND channel_id = ?2
                )",
                params![profile_id, channel_id],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            != 0;
    Ok(VideoLibraryFlags {
        in_watch_later,
        in_favorites,
        subscribed_channel,
    })
}

pub fn record_search(
    conn: &mut Connection,
    profile_id: i64,
    query: &str,
    limit: usize,
) -> Result<(), AppError> {
    let trimmed = query.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Ok(());
    }
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| map_err("begin record_search", e))?;
    tx.execute(
        "INSERT INTO search_history (profile_id, query, searched_at)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(profile_id, query) DO UPDATE SET searched_at = excluded.searched_at",
        params![profile_id, trimmed, now_unix()],
    )
    .map_err(|e| map_err("insert search_history", e))?;
    let keep = i64::try_from(limit.clamp(10, 1000)).unwrap_or(100);
    tx.execute(
        "DELETE FROM search_history
         WHERE profile_id = ?1 AND query NOT IN (
             SELECT query FROM search_history WHERE profile_id = ?1 ORDER BY searched_at DESC LIMIT ?2
         )",
        params![profile_id, keep],
    )
    .map_err(|e| map_err("trim search_history", e))?;
    tx.commit().map_err(|e| map_err("commit record_search", e))
}

pub fn list_search_history(
    conn: &Connection,
    profile_id: i64,
    prefix: &str,
    limit: usize,
) -> Result<Vec<SearchHistoryItem>, AppError> {
    let lim = i64::try_from(limit.min(1000)).unwrap_or(50);
    let q = prefix.trim();
    if q.is_empty() {
        let mut stmt = conn
            .prepare(
                "SELECT query, searched_at FROM search_history
                 WHERE profile_id = ?1 ORDER BY searched_at DESC LIMIT ?2",
            )
            .map_err(|e| map_err("prepare list_search_history", e))?;
        stmt.query_map(params![profile_id, lim], |r| {
            Ok(SearchHistoryItem {
                query: r.get(0)?,
                searched_at: r.get(1)?,
            })
        })
        .map_err(|e| map_err("query list_search_history", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_err("collect list_search_history", e))
    } else {
        let pat = format!("%{q}%");
        let mut stmt = conn
            .prepare(
                "SELECT query, searched_at FROM search_history
                 WHERE profile_id = ?1 AND query LIKE ?2 ORDER BY searched_at DESC LIMIT ?3",
            )
            .map_err(|e| map_err("prepare prefix list_search_history", e))?;
        stmt.query_map(params![profile_id, pat, lim], |r| {
            Ok(SearchHistoryItem {
                query: r.get(0)?,
                searched_at: r.get(1)?,
            })
        })
        .map_err(|e| map_err("query prefix list_search_history", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_err("collect prefix list_search_history", e))
    }
}

pub fn delete_search_entry(
    conn: &Connection,
    profile_id: i64,
    query: &str,
) -> Result<(), AppError> {
    conn.execute(
        "DELETE FROM search_history WHERE profile_id = ?1 AND query = ?2",
        params![profile_id, query],
    )
    .map_err(|e| map_err("delete_search_entry", e))?;
    Ok(())
}

pub fn clear_search_history(conn: &Connection, profile_id: i64) -> Result<(), AppError> {
    conn.execute(
        "DELETE FROM search_history WHERE profile_id = ?1",
        params![profile_id],
    )
    .map_err(|e| map_err("clear_search_history", e))?;
    Ok(())
}

pub fn clear_profile_activity_data(conn: &mut Connection, profile_id: i64) -> Result<(), AppError> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| map_err("begin clear_activity", e))?;
    tx.execute(
        "DELETE FROM watch_history WHERE profile_id = ?1",
        params![profile_id],
    )
    .map_err(|e| map_err("clear history activity", e))?;
    tx.execute(
        "DELETE FROM playback_resume WHERE profile_id = ?1",
        params![profile_id],
    )
    .map_err(|e| map_err("clear resume activity", e))?;
    tx.execute(
        "DELETE FROM search_history WHERE profile_id = ?1",
        params![profile_id],
    )
    .map_err(|e| map_err("clear search activity", e))?;
    tx.execute(
        "DELETE FROM playback_queue WHERE profile_id = ?1",
        params![profile_id],
    )
    .map_err(|e| map_err("clear queue activity", e))?;
    tx.execute(
        "UPDATE profiles SET queue_active_idx = NULL WHERE id = ?1",
        params![profile_id],
    )
    .map_err(|e| map_err("clear queue idx activity", e))?;
    tx.commit().map_err(|e| map_err("commit clear_activity", e))
}

pub fn library_counts(conn: &Connection, profile_id: i64) -> Result<(u64, u64, u64), AppError> {
    let hist: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM watch_history WHERE profile_id = ?1",
            params![profile_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let subs: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM subscriptions WHERE profile_id = ?1",
            params![profile_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let playlists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM collections WHERE profile_id = ?1 AND kind = 'playlist'",
            params![profile_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    Ok((
        u64::try_from(hist.max(0)).unwrap_or(0),
        u64::try_from(subs.max(0)).unwrap_or(0),
        u64::try_from(playlists.max(0)).unwrap_or(0),
    ))
}

/// Signed-out Home Feed Part B1: the bounded set of recent watch-history video
/// ids used as related-recommendation seeds, most recently watched first
/// (recency is B1's relevance proxy; `watch_history` is one row per video so
/// the ids are distinct by construction).
pub fn guest_history_seeds(
    conn: &Connection,
    profile_id: i64,
    limit: usize,
) -> Result<Vec<String>, AppError> {
    let lim = limit.clamp(1, 50);
    let mut stmt = conn
        .prepare(
            "SELECT video_id FROM watch_history
             WHERE profile_id = ?1
             ORDER BY last_watched_at DESC, video_id ASC LIMIT ?2",
        )
        .map_err(|e| map_err("prepare guest_history_seeds", e))?;
    let seeds = stmt
        .query_map(params![profile_id, lim as i64], |r| r.get::<_, String>(0))
        .map_err(|e| map_err("query guest_history_seeds", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_err("collect guest_history_seeds", e))?;
    Ok(seeds)
}

/// Signed-out Home Feed Part B1: the bounded already-watched id filter set for
/// the guest feed (any watch state counts — a half-watched video is still not
/// something to recommend again), most recent first. This set never leaves the
/// device; it only filters results locally.
pub fn guest_watched_ids(
    conn: &Connection,
    profile_id: i64,
    limit: usize,
) -> Result<HashSet<String>, AppError> {
    let lim = limit.clamp(1, 1000);
    let mut stmt = conn
        .prepare(
            "SELECT video_id FROM watch_history
             WHERE profile_id = ?1
             ORDER BY last_watched_at DESC, video_id ASC LIMIT ?2",
        )
        .map_err(|e| map_err("prepare guest_watched_ids", e))?;
    let ids = stmt
        .query_map(params![profile_id, lim as i64], |r| r.get::<_, String>(0))
        .map_err(|e| map_err("query guest_watched_ids", e))?
        .collect::<Result<HashSet<_>, _>>()
        .map_err(|e| map_err("collect guest_watched_ids", e))?;
    Ok(ids)
}

/// Signed-out Home Feed Part B1: the subscribed channels the guest feed should
/// re-check for uploads, oldest-checked first (the same ordering the existing
/// Subscriptions auto-refresh uses), bounded to the small guest request budget.
pub fn guest_sub_refresh_channels(
    conn: &Connection,
    profile_id: i64,
    limit: usize,
) -> Result<Vec<String>, AppError> {
    let lim = limit.clamp(1, 50);
    let mut stmt = conn
        .prepare(
            "SELECT channel_id FROM subscriptions
             WHERE profile_id = ?1
             ORDER BY last_checked_at ASC, channel_id ASC LIMIT ?2",
        )
        .map_err(|e| map_err("prepare guest_sub_channels", e))?;
    let ids = stmt
        .query_map(params![profile_id, lim as i64], |r| r.get::<_, String>(0))
        .map_err(|e| map_err("query guest_sub_channels", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_err("collect guest_sub_channels", e))?;
    Ok(ids)
}

/// Signed-out Home Feed Part B2: the active profile's genuine cached channel
/// avatars from the `subscriptions` store (kept fresh by the existing
/// subscription-feed refresh path), keyed by channel id. On-device only —
/// guest cards use these for artwork instead of per-video network requests.
pub fn guest_channel_avatars(
    conn: &Connection,
    profile_id: i64,
) -> Result<HashMap<String, String>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT channel_id, avatar_url FROM subscriptions
             WHERE profile_id = ?1 AND avatar_url <> ''",
        )
        .map_err(|e| map_err("prepare guest_channel_avatars", e))?;
    let avatars = stmt
        .query_map(params![profile_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| map_err("query guest_channel_avatars", e))?
        .collect::<Result<HashMap<_, _>, _>>()
        .map_err(|e| map_err("collect guest_channel_avatars", e))?;
    Ok(avatars)
}

// ---------------------------------------------------------------------------
// Download manager backend (library.db v4 `downloads`)
// ---------------------------------------------------------------------------

const DOWNLOAD_COLUMNS: &str = "download_id, profile_id, video_id, title, channel_name, \
     thumb_url, kind, status, destination_kind, tier, fps, audio_lang, quality_label, \
     video_itag, audio_itag, total_bytes, downloaded_bytes, external_dir, external_file_name, \
     error_kind, error_detail, retryable, merge_note, local_paths_json, created_at, updated_at";

fn download_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DownloadRecord> {
    let as_u64 = |v: i64| -> u64 { v.max(0) as u64 };
    Ok(DownloadRecord {
        download_id: as_u64(r.get::<_, i64>(0)?),
        profile_id: r.get(1)?,
        video_id: r.get(2)?,
        title: r.get(3)?,
        channel_name: r.get(4)?,
        thumb_url: r.get(5)?,
        kind: r.get(6)?,
        status: r.get(7)?,
        destination_kind: r.get(8)?,
        tier: as_u64(r.get::<_, i64>(9)?),
        fps: r.get::<_, Option<i64>>(10)?.map(|v| v.max(0) as u64),
        audio_lang: r.get(11)?,
        quality_label: r.get(12)?,
        video_itag: r.get::<_, Option<i64>>(13)?.map(|v| v.max(0) as u64),
        audio_itag: r.get::<_, Option<i64>>(14)?.map(|v| v.max(0) as u64),
        total_bytes: r.get::<_, Option<i64>>(15)?.map(|v| v.max(0) as u64),
        downloaded_bytes: as_u64(r.get::<_, i64>(16)?),
        external_dir: r.get(17)?,
        external_file_name: r.get(18)?,
        error_kind: r.get(19)?,
        error_detail: r.get(20)?,
        retryable: r.get::<_, i64>(21)? != 0,
        merge_note: r.get(22)?,
        local_paths_json: r.get(23)?,
        created_at: r.get(24)?,
        updated_at: r.get(25)?,
    })
}

/// Upsert one download record (the engine generates the ids).
///
/// D3: refuses to write a record whose `download_id` already belongs to a
/// different profile — the ids are a global primary key, and the old
/// `INSERT OR REPLACE` silently overwrote the other profile's row when a
/// session that only loaded its own profile's records re-allocated an
/// existing id (see KNOWN_ISSUES "Cross-profile download_id collision").
pub fn save_download_record(
    conn: &mut Connection,
    record: &DownloadRecord,
) -> Result<(), AppError> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| map_err("begin save_download_record", e))?;
    let existing_owner: Option<i64> = tx
        .query_row(
            "SELECT profile_id FROM downloads WHERE download_id = ?1",
            params![record.download_id as i64],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| map_err("check download record owner", e))?;
    if existing_owner.is_some_and(|owner| owner != record.profile_id) {
        return Err(AppError::Storage(format!(
            "download id {} already belongs to another profile; keeping both records untouched",
            record.download_id
        )));
    }
    let n = tx
        .execute(
            "INSERT OR REPLACE INTO downloads (download_id, profile_id, video_id, title, \
             channel_name, thumb_url, kind, status, destination_kind, tier, fps, audio_lang, \
             quality_label, video_itag, audio_itag, total_bytes, downloaded_bytes, external_dir, \
             external_file_name, error_kind, error_detail, retryable, merge_note, \
             local_paths_json, created_at, updated_at) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,\
             ?22,?23,?24,?25,?26)",
            params![
                record.download_id as i64,
                record.profile_id,
                record.video_id,
                record.title,
                record.channel_name,
                record.thumb_url,
                record.kind,
                record.status,
                record.destination_kind,
                record.tier as i64,
                record.fps.map(|v| v as i64),
                record.audio_lang,
                record.quality_label,
                record.video_itag.map(|v| v as i64),
                record.audio_itag.map(|v| v as i64),
                record.total_bytes.map(|v| v as i64),
                record.downloaded_bytes as i64,
                record.external_dir,
                record.external_file_name,
                record.error_kind,
                record.error_detail,
                i64::from(record.retryable),
                record.merge_note,
                record.local_paths_json,
                record.created_at,
                record.updated_at,
            ],
        )
        .map_err(|e| map_err("upsert download record", e))?;
    if n == 0 {
        return Err(AppError::Storage(
            "download record could not be saved".to_owned(),
        ));
    }
    tx.commit()
        .map_err(|e| map_err("commit save_download_record", e))
}

/// Highest allocated download id across **all** profiles (`0` when the
/// table is empty). Seeds the manager's id allocator (D3) so a session
/// starting on an empty profile can never re-allocate an id that another
/// profile already owns.
pub fn downloads_id_floor(conn: &Connection) -> Result<u64, AppError> {
    conn.query_row(
        "SELECT COALESCE(MAX(download_id), 0) FROM downloads",
        [],
        |r| r.get::<_, i64>(0).map(|v| v.max(0) as u64),
    )
    .map_err(|e| map_err("query downloads_id_floor", e))
}

/// List one profile's download records (most recent first, bounded).
pub fn list_downloads(
    conn: &Connection,
    profile_id: i64,
    limit: usize,
) -> Result<Vec<DownloadRecord>, AppError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {DOWNLOAD_COLUMNS} FROM downloads WHERE profile_id = ?1 \
             ORDER BY updated_at DESC, download_id DESC LIMIT ?2"
        ))
        .map_err(|e| map_err("prepare list_downloads", e))?;
    let rows = stmt
        .query_map(params![profile_id, limit as i64], download_from_row)
        .map_err(|e| map_err("query list_downloads", e))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_err("collect list_downloads", e))
}

/// Delete one download record; returns whether the row existed.
pub fn delete_download_record(
    conn: &Connection,
    profile_id: i64,
    download_id: u64,
) -> Result<bool, AppError> {
    let n = conn
        .execute(
            "DELETE FROM downloads WHERE profile_id = ?1 AND download_id = ?2",
            params![profile_id, download_id as i64],
        )
        .map_err(|e| map_err("delete download record", e))?;
    Ok(n > 0)
}

#[cfg(test)]
mod tests {
    use super::{list_subscription_feed, upsert_subscription, upsert_subscription_feed};
    use crate::storage::models::{LocalSubscription, SubFeedItem};
    use crate::storage::schema::open_library_db;

    #[test]
    fn sub_feed_ranks_beyond_sql_limit_and_refreshes_discovered_at() {
        let dir = std::env::temp_dir().join(format!("yt-rs-subfeed-sort-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("library.db");
        let mut conn = open_library_db(&db_path, None).unwrap();

        let profile_id = 1_i64;
        for (cid, name) in [("UC_EARLY", "Early"), ("UC_LATE", "Late")] {
            upsert_subscription(
                &conn,
                profile_id,
                &LocalSubscription {
                    channel_id: cid.into(),
                    channel_name: name.into(),
                    avatar_url: String::new(),
                    handle: String::new(),
                    group_name: String::new(),
                    subscribed_at: 100,
                    last_checked_at: 100,
                    latest_video_id: None,
                    latest_title: None,
                },
            )
            .unwrap();
        }

        // Earlier-refreshed channel has a brand-new upload (10 minutes ago).
        upsert_subscription_feed(
            &mut conn,
            profile_id,
            "UC_EARLY",
            None,
            &[SubFeedItem {
                video_id: "early_new".into(),
                channel_id: "UC_EARLY".into(),
                title: "Early New".into(),
                channel_name: "Early".into(),
                meta: "10K views · 10 minutes ago".into(),
                duration: "10:00".into(),
                thumb_url: String::new(),
                discovered_at: 10_000,
            }],
        )
        .unwrap();

        // Later-refreshed channel has 105 older uploads (2 years ago), exceeding limit=100.
        let late_items: Vec<SubFeedItem> = (0..105)
            .map(|i| SubFeedItem {
                video_id: format!("late_{i}"),
                channel_id: "UC_LATE".into(),
                title: format!("Late {i}"),
                channel_name: "Late".into(),
                meta: "50K views · 2 years ago".into(),
                duration: "08:00".into(),
                thumb_url: String::new(),
                discovered_at: 20_000,
            })
            .collect();
        upsert_subscription_feed(&mut conn, profile_id, "UC_LATE", None, &late_items).unwrap();

        let feed = list_subscription_feed(&conn, profile_id, 100).unwrap();
        assert_eq!(feed.len(), 100);
        assert_eq!(feed[0].video_id, "early_new");

        // Re-fetching `early_new` updates `discovered_at` alongside `meta` so age stays aligned.
        upsert_subscription_feed(
            &mut conn,
            profile_id,
            "UC_EARLY",
            None,
            &[SubFeedItem {
                video_id: "early_new".into(),
                channel_id: "UC_EARLY".into(),
                title: "Early New".into(),
                channel_name: "Early".into(),
                meta: "12K views · 1 day ago".into(),
                duration: "10:00".into(),
                thumb_url: String::new(),
                discovered_at: 96_400,
            }],
        )
        .unwrap();
        let feed2 = list_subscription_feed(&conn, profile_id, 10).unwrap();
        assert_eq!(feed2[0].video_id, "early_new");
        assert_eq!(feed2[0].discovered_at, 96_400);
        assert_eq!(feed2[0].meta, "12K views · 1 day ago");

        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
