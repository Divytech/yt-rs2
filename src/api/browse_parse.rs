use serde_json::Value;

use super::links::{is_channel_id, sanitize_image_url};
use super::models::{
    AccountRating, Chapter, Comment, CommentSortOption, VideoCard, WatchDetails, is_video_id,
};

pub(super) fn text_of(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        return s.to_owned();
    }
    if let Some(s) = v["simpleText"].as_str() {
        return s.to_owned();
    }
    if let Some(s) = v["content"].as_str() {
        return s.to_owned();
    }
    v["runs"]
        .as_array()
        .map(|runs| {
            runs.iter()
                .filter_map(|r| r["text"].as_str())
                .collect::<String>()
        })
        .unwrap_or_default()
}

pub(super) fn pick_thumbnail(sources: Option<&Vec<Value>>, id: &str) -> String {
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
        .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
}

/// Prefer the highest-resolution sanitized poster URL for vertical Shorts cards.
pub(super) fn pick_shorts_thumbnail(sources: Option<&Vec<Value>>, id: &str) -> String {
    sources
        .and_then(|arr| {
            arr.iter()
                .filter_map(|s| {
                    let clean = sanitize_image_url(s["url"].as_str()?)?;
                    Some((s["width"].as_u64().unwrap_or(0), clean))
                })
                .max_by_key(|(w, _)| *w)
                .map(|(_, u)| u)
        })
        .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/oardefault.jpg"))
}

fn extract_avatar_url(sources: Option<&Vec<Value>>) -> String {
    sources
        .and_then(|arr| {
            arr.iter()
                .filter_map(|s| {
                    let clean = sanitize_image_url(s["url"].as_str()?)?;
                    Some((s["width"].as_u64().unwrap_or(0), clean))
                })
                .min_by_key(|(w, _)| w.abs_diff(68))
                .map(|(_, u)| u)
        })
        .unwrap_or_default()
}

fn join_non_empty<'a>(parts: impl IntoIterator<Item = &'a str>, sep: &str) -> String {
    let mut out = String::new();
    for p in parts {
        let t = p.trim();
        if t.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str(sep);
        }
        out.push_str(t);
    }
    out
}

#[derive(Default)]
struct CollaboratorInfo {
    name: String,
    channel_id: String,
    avatar_url: String,
}

/// Extracts genuine metadata for the first listed collaborator from a
/// `showDialogCommand` ("Collaborators" modal) without guessing or mixing
/// identities across entries.
fn extract_first_collaborator(cmd: &Value) -> Option<CollaboratorInfo> {
    let vm = &cmd
        .pointer("/showDialogCommand/panelLoadingStrategy/inlineContent/dialogViewModel/customContent/listViewModel/listItems")
        .and_then(Value::as_array)?
        .first()?["listItemViewModel"];
    let channel_id = vm
        .pointer("/rendererContext/commandContext/onTap/innertubeCommand/browseEndpoint/browseId")
        .and_then(Value::as_str)
        .filter(|id| is_channel_id(id))
        .or_else(|| {
            vm.pointer("/title/commandRuns")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find_map(|run| {
                    run.pointer("/onTap/innertubeCommand/browseEndpoint/browseId")
                        .and_then(Value::as_str)
                        .filter(|id| is_channel_id(id))
                })
        })
        .unwrap_or_default()
        .to_owned();
    let avatar_url = extract_avatar_url(
        vm.pointer("/leadingAccessory/avatarViewModel/image/sources")
            .and_then(Value::as_array),
    );
    if channel_id.is_empty() && avatar_url.is_empty() {
        return None;
    }
    Some(CollaboratorInfo {
        name: text_of(&vm["title"]).trim().to_owned(),
        channel_id,
        avatar_url,
    })
}

fn extract_avatar_stack_url(stack: &Value) -> String {
    extract_avatar_url(
        stack
            .pointer("/avatars/0/avatarViewModel/image/sources")
            .and_then(Value::as_array),
    )
}

fn extract_vr_collaborator(v: &Value) -> Option<CollaboratorInfo> {
    for key in [
        "ownerText",
        "longBylineText",
        "shortBylineText",
        "bylineText",
    ] {
        if let Some(runs) = v[key]["runs"].as_array() {
            for r in runs {
                if let Some(collab) = extract_first_collaborator(&r["navigationEndpoint"]) {
                    return Some(collab);
                }
            }
        }
    }
    v.pointer("/avatar/avatarStackViewModel/rendererContext/commandContext/onTap/innertubeCommand")
        .and_then(extract_first_collaborator)
}

fn extract_browse_channel_id(v: &Value) -> String {
    for key in [
        "ownerText",
        "longBylineText",
        "shortBylineText",
        "bylineText",
    ] {
        if let Some(runs) = v[key]["runs"].as_array() {
            for r in runs {
                if let Some(id) = r
                    .pointer("/navigationEndpoint/browseEndpoint/browseId")
                    .and_then(Value::as_str)
                    .filter(|id| is_channel_id(id))
                {
                    return id.to_owned();
                }
            }
        }
    }
    if let Some(id) = v
        .pointer("/channelThumbnailSupportedRenderers/channelThumbnailWithLinkRenderer/navigationEndpoint/browseEndpoint/browseId")
        .and_then(Value::as_str)
        .filter(|id| is_channel_id(id))
    {
        return id.to_owned();
    }
    extract_vr_collaborator(v)
        .map(|c| c.channel_id)
        .unwrap_or_default()
}

fn has_badge_style(v: &Value, needle: &str) -> bool {
    v["badges"].as_array().into_iter().flatten().any(|b| {
        b.pointer("/metadataBadgeRenderer/style")
            .and_then(Value::as_str)
            .is_some_and(|s| s.contains(needle))
            || b.pointer("/metadataBadgeRenderer/label")
                .and_then(Value::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case(needle))
    }) || v["thumbnailOverlays"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|o| {
            o.pointer("/thumbnailOverlayTimeStatusRenderer/style")
                .and_then(Value::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case(needle))
        })
}

pub(super) fn parse_video_renderer(vr: &Value, allow_unavailable: bool) -> Option<VideoCard> {
    let raw_id = vr["videoId"].as_str().filter(|id| is_video_id(id));
    let title = text_of(&vr["title"]);
    let playable = vr["isPlayable"].as_bool().unwrap_or(true);
    let unavailable = !playable
        || raw_id.is_none()
        || matches!(title.as_str(), "[Deleted video]" | "[Private video]");
    if unavailable && !allow_unavailable {
        return None;
    }
    let id = raw_id.unwrap_or_default();
    let channel = [
        text_of(&vr["ownerText"]),
        text_of(&vr["longBylineText"]),
        text_of(&vr["shortBylineText"]),
        text_of(&vr["bylineText"]),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_default();
    let duration = text_of(&vr["lengthText"]);
    let duration = if duration.is_empty() {
        vr["thumbnailOverlays"]
            .as_array()
            .and_then(|arr| {
                arr.iter().find_map(|o| {
                    let s = text_of(&o["thumbnailOverlayTimeStatusRenderer"]["text"]);
                    (!s.is_empty()).then_some(s)
                })
            })
            .unwrap_or_default()
    } else {
        duration
    };
    let views = [
        text_of(&vr["shortViewCountText"]),
        text_of(&vr["viewCountText"]),
        text_of(&vr["metadataText"]),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_default();
    let published = text_of(&vr["publishedTimeText"]);
    let is_upcoming = !vr["upcomingEventData"].is_null() || has_badge_style(vr, "UPCOMING");
    let is_live =
        !is_upcoming && (has_badge_style(vr, "LIVE") || duration.eq_ignore_ascii_case("LIVE"));
    let is_short = !vr["navigationEndpoint"]["reelWatchEndpoint"].is_null();
    let mut channel_avatar = extract_avatar_url(
        vr.pointer(
            "/channelThumbnailSupportedRenderers/channelThumbnailWithLinkRenderer/thumbnail/thumbnails",
        )
        .or_else(|| vr.pointer("/channelThumbnail/thumbnails"))
        .or_else(|| vr.pointer("/avatar/thumbnails"))
        .or_else(|| {
            vr.pointer("/avatar/decoratedAvatarViewModel/avatar/avatarViewModel/image/sources")
        })
        .and_then(Value::as_array),
    );
    if channel_avatar.is_empty() {
        channel_avatar = extract_avatar_stack_url(&vr["avatar"]["avatarStackViewModel"]);
    }
    if channel_avatar.is_empty()
        && let Some(collab) = extract_vr_collaborator(vr)
    {
        channel_avatar = collab.avatar_url;
    }
    Some(VideoCard {
        id: id.to_owned(),
        title: if title.is_empty() && unavailable {
            "[Unavailable video]".to_owned()
        } else {
            title
        },
        channel,
        channel_id: extract_browse_channel_id(vr),
        channel_avatar,
        meta: join_non_empty([views.as_str(), published.as_str()], " · "),
        duration,
        thumbnail_url: if id.is_empty() {
            String::new()
        } else {
            pick_thumbnail(vr["thumbnail"]["thumbnails"].as_array(), id)
        },
        is_short,
        is_live,
        is_upcoming,
        unavailable,
        // The genuine per-occurrence playlist-entry identifier: only
        // playlist-detail rows (`playlistVideoRenderer`) carry it upstream.
        set_video_id: vr["setVideoId"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 128)
            .map(str::to_owned),
    })
}

pub(super) fn parse_lockup(lv: &Value) -> Option<VideoCard> {
    let id = lv["contentId"].as_str()?;
    let kind = lv["contentType"].as_str().unwrap_or_default();
    if !kind.is_empty() && kind != "LOCKUP_CONTENT_TYPE_VIDEO" {
        return None;
    }
    if !is_video_id(id) {
        return None;
    }

    let meta_vm = &lv["metadata"]["lockupMetadataViewModel"];
    let title = text_of(&meta_vm["title"]);
    if title.is_empty() {
        return None;
    }

    let rows = meta_vm["metadata"]["contentMetadataViewModel"]["metadataRows"].as_array();
    let row_text = |idx: usize| -> String {
        rows.and_then(|r| r.get(idx))
            .and_then(|row| row["metadataParts"].as_array())
            .map(|parts| {
                let strs: Vec<&str> = parts
                    .iter()
                    .filter_map(|p| p["text"]["content"].as_str())
                    .collect();
                join_non_empty(strs, " · ")
            })
            .unwrap_or_default()
    };
    let lockup_collab = || {
        meta_vm
            .pointer(
                "/image/avatarStackViewModel/rendererContext/commandContext/onTap/innertubeCommand",
            )
            .and_then(extract_first_collaborator)
            .or_else(|| {
                rows.and_then(|r| r.first())
                    .and_then(|row| row["metadataParts"].as_array())
                    .into_iter()
                    .flatten()
                    .find_map(|part| {
                        part.pointer("/text/commandRuns")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .find_map(|run| {
                                run.pointer("/onTap/innertubeCommand")
                                    .and_then(extract_first_collaborator)
                            })
                    })
            })
    };
    let channel_id = rows
        .and_then(|r| r.first())
        .and_then(|row| row["metadataParts"].as_array())
        .into_iter()
        .flatten()
        .find_map(|part| {
            part.pointer("/text/commandRuns")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find_map(|run| {
                    run.pointer("/onTap/innertubeCommand/browseEndpoint/browseId")
                        .and_then(Value::as_str)
                        .filter(|cid| is_channel_id(cid))
                })
        })
        .or_else(|| {
            meta_vm
                .pointer("/image/decoratedAvatarViewModel/rendererContext/commandContext/onTap/innertubeCommand/browseEndpoint/browseId")
                .and_then(Value::as_str)
                .filter(|cid| is_channel_id(cid))
        })
        .map(str::to_owned)
        .or_else(|| lockup_collab().map(|c| c.channel_id))
        .unwrap_or_default();

    let mut badge_style = "";
    let duration = lv["contentImage"]["thumbnailViewModel"]["overlays"]
        .as_array()
        .and_then(|overlays| {
            overlays.iter().find_map(|o| {
                o["thumbnailBottomOverlayViewModel"]["badges"]
                    .as_array()?
                    .iter()
                    .find_map(|b| {
                        let bm = &b["thumbnailBadgeViewModel"];
                        if badge_style.is_empty() {
                            badge_style = bm["badgeStyle"].as_str().unwrap_or_default();
                        }
                        bm["text"].as_str()
                    })
            })
        })
        .unwrap_or_default()
        .to_owned();

    let thumb = pick_thumbnail(
        lv["contentImage"]["thumbnailViewModel"]["image"]["sources"].as_array(),
        id,
    );
    let is_upcoming = badge_style.contains("UPCOMING") || duration.eq_ignore_ascii_case("UPCOMING");
    let is_live =
        !is_upcoming && (badge_style.contains("LIVE") || duration.eq_ignore_ascii_case("LIVE"));
    let is_short = !lv
        .pointer("/rendererContext/commandContext/onTap/innertubeCommand/reelWatchEndpoint")
        .unwrap_or(&Value::Null)
        .is_null();
    let mut channel_avatar = extract_avatar_url(
        meta_vm
            .pointer("/image/decoratedAvatarViewModel/avatar/avatarViewModel/image/sources")
            .or_else(|| {
                meta_vm.pointer(
                    "/image/contentPreviewImageViewModel/avatar/avatarViewModel/image/sources",
                )
            })
            .and_then(Value::as_array),
    );
    if channel_avatar.is_empty() {
        channel_avatar = extract_avatar_stack_url(&meta_vm["image"]["avatarStackViewModel"]);
    }
    if channel_avatar.is_empty()
        && let Some(collab) = lockup_collab()
    {
        channel_avatar = collab.avatar_url;
    }
    Some(VideoCard {
        id: id.to_owned(),
        title,
        channel: row_text(0),
        channel_id,
        channel_avatar,
        meta: row_text(1),
        duration,
        thumbnail_url: thumb,
        is_short,
        is_live,
        is_upcoming,
        unavailable: false,
        set_video_id: None,
    })
}

fn collect_cards(v: &Value, out: &mut Vec<VideoCard>, limit: usize, allow_unavailable: bool) {
    if out.len() >= limit {
        return;
    }
    match v {
        Value::Object(map) => {
            if let Some(vr) = map
                .get("videoRenderer")
                .or_else(|| map.get("gridVideoRenderer"))
                .or_else(|| map.get("videoCardRenderer"))
                .or_else(|| map.get("compactVideoRenderer"))
                .or_else(|| map.get("playlistVideoRenderer"))
            {
                if let Some(card) = parse_video_renderer(
                    vr,
                    allow_unavailable && map.contains_key("playlistVideoRenderer"),
                ) {
                    out.push(card);
                }
                return;
            }
            if let Some(lv) = map.get("lockupViewModel") {
                if let Some(card) = parse_lockup(lv) {
                    out.push(card);
                }
                return;
            }
            if let Some(short) = map.get("shortsLockupViewModel") {
                if let Some(id) = short
                    .pointer("/onTap/innertubeCommand/reelWatchEndpoint/videoId")
                    .and_then(Value::as_str)
                    .filter(|id| is_video_id(id))
                {
                    out.push(VideoCard {
                        id: id.to_owned(),
                        title: text_of(&short["overlayMetadata"]["primaryText"]),
                        channel: String::new(),
                        channel_id: String::new(),
                        channel_avatar: String::new(),
                        meta: text_of(&short["overlayMetadata"]["secondaryText"]),
                        duration: String::new(),
                        thumbnail_url: pick_shorts_thumbnail(
                            short["thumbnail"]["sources"].as_array(),
                            id,
                        ),
                        is_short: true,
                        is_live: false,
                        is_upcoming: false,
                        unavailable: false,
                        set_video_id: None,
                    });
                }
                return;
            }
            for child in map.values() {
                collect_cards(child, out, limit, allow_unavailable);
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_cards(child, out, limit, allow_unavailable);
            }
        }
        _ => {}
    }
}

pub fn parse_cards(resp: &Value, limit: usize) -> Vec<VideoCard> {
    let mut cards = Vec::new();
    collect_cards(resp, &mut cards, limit, false);
    cards
}

pub fn parse_playlist_cards(resp: &Value, limit: usize) -> Vec<VideoCard> {
    let mut cards = Vec::new();
    collect_cards(resp, &mut cards, limit, true);
    cards
}

pub fn parse_timestamp_secs(raw: &str) -> Option<f64> {
    let mut parts = raw.split(':');
    let a: u64 = parts.next()?.parse().ok()?;
    let b: u64 = parts.next()?.parse().ok()?;
    match (parts.next(), parts.next()) {
        (None, None) if b < 60 => Some(a.checked_mul(60)?.checked_add(b)? as f64),
        (Some(c), None) if b < 60 => {
            let c: u64 = c.parse().ok()?;
            if c >= 60 {
                return None;
            }
            Some(a.checked_mul(3600)?.checked_add(b * 60 + c)? as f64)
        }
        _ => None,
    }
}

fn fmt_chapter_label(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    let h = s / 3600;
    if h > 0 {
        format!("{h}:{:02}:{:02}", (s % 3600) / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub fn sanitize_chapters(chapters: Vec<Chapter>, duration_secs: Option<f64>) -> Vec<Chapter> {
    let limit = duration_secs.filter(|d| d.is_finite() && *d > 0.0);
    let mut clean: Vec<Chapter> = chapters
        .into_iter()
        .filter_map(|mut c| {
            let title = c.title.trim();
            if title.is_empty() || !c.secs.is_finite() || c.secs < 0.0 {
                return None;
            }
            if let Some(max_d) = limit
                && c.secs >= max_d
            {
                return None;
            }
            c.title = title.to_owned();
            if c.label.trim().is_empty() {
                c.label = fmt_chapter_label(c.secs);
            }
            Some(c)
        })
        .collect();
    clean.sort_by(|a, b| a.secs.total_cmp(&b.secs));
    let mut out: Vec<Chapter> = Vec::with_capacity(clean.len());
    for ch in clean {
        if let Some(prev) = out.last()
            && (ch.secs - prev.secs).abs() < 1.0
        {
            continue;
        }
        out.push(ch);
    }
    out
}

pub fn parse_chapters(description: &str) -> Vec<Chapter> {
    let mut chapters = Vec::new();
    for line in description.lines() {
        let trimmed = line.trim();
        let Some((ts_idx, ts_tok)) =
            trimmed
                .split_whitespace()
                .enumerate()
                .find_map(|(idx, tok)| {
                    let clean =
                        tok.trim_matches(|c: char| c == '(' || c == ')' || c == '[' || c == ']');
                    parse_timestamp_secs(clean).map(|secs| (idx, (clean, secs)))
                })
        else {
            continue;
        };
        let (label, secs) = ts_tok;
        let title = if ts_idx == 0 {
            trimmed
                .split_once(label)
                .map(|(_, rest)| rest)
                .unwrap_or_default()
        } else {
            trimmed
                .split_once(label)
                .map(|(before, _)| before)
                .unwrap_or_default()
        };
        let title =
            title.trim_matches(|c: char| c == '-' || c == '–' || c == ':' || c.is_whitespace());
        if !title.is_empty() {
            chapters.push(Chapter {
                label: label.to_owned(),
                title: title.to_owned(),
                secs,
            });
        }
    }
    sanitize_chapters(chapters, None)
}

fn extract_official_chapters(resp: &Value, duration_secs: Option<f64>) -> Vec<Chapter> {
    let mut chapters = Vec::new();
    if let Some(map) = resp
        .pointer("/playerOverlays/playerOverlayRenderer/decoratedPlayerBarRenderer/decoratedPlayerBarRenderer/playerBar/multiMarkersPlayerBarRenderer/markersMap")
        .and_then(Value::as_array)
    {
        for entry in map {
            if let Some(arr) = entry.pointer("/value/chapters").and_then(Value::as_array) {
                for item in arr.iter().take(200) {
                    let ch = &item["chapterRenderer"];
                    let title = text_of(&ch["title"]);
                    let start_ms = ch["timeRangeStartMillis"]
                        .as_f64()
                        .or_else(|| ch["timeRangeStartMillis"].as_str().and_then(|s| s.parse().ok()));
                    if !title.is_empty()
                        && let Some(ms) = start_ms
                    {
                        let secs = ms / 1000.0;
                        chapters.push(Chapter {
                            label: fmt_chapter_label(secs),
                            title,
                            secs,
                        });
                    }
                }
            }
        }
    }
    if chapters.is_empty()
        && let Some(panels) = resp["engagementPanels"].as_array()
    {
        for panel in panels {
            if let Some(items) = panel
                .pointer(
                    "/engagementPanelSectionListRenderer/content/macroMarkersListRenderer/contents",
                )
                .and_then(Value::as_array)
            {
                for item in items.iter().take(200) {
                    let r = &item["macroMarkersListItemRenderer"];
                    let title = text_of(&r["title"]);
                    let label = text_of(&r["timeDescription"]);
                    let secs = r
                        .pointer("/onTap/watchEndpoint/startTimeSeconds")
                        .and_then(Value::as_f64)
                        .or_else(|| parse_timestamp_secs(&label));
                    if !title.is_empty()
                        && let Some(s) = secs
                    {
                        chapters.push(Chapter {
                            label: if label.is_empty() {
                                fmt_chapter_label(s)
                            } else {
                                label
                            },
                            title,
                            secs: s,
                        });
                    }
                }
            }
        }
    }
    if chapters.is_empty()
        && let Some(mutations) = resp
            .pointer("/frameworkUpdates/entityBatchUpdate/mutations")
            .and_then(Value::as_array)
    {
        for m in mutations {
            if let Some(markers) = m
                .pointer("/payload/macroMarkersListEntity/markersList/markers")
                .and_then(Value::as_array)
            {
                for mk in markers.iter().take(200) {
                    let title = mk["title"].as_str().unwrap_or_default().trim();
                    let ms = mk["startMillis"]
                        .as_f64()
                        .or_else(|| mk["startMillis"].as_str().and_then(|s| s.parse().ok()));
                    if !title.is_empty()
                        && let Some(ms) = ms
                    {
                        let secs = ms / 1000.0;
                        chapters.push(Chapter {
                            label: fmt_chapter_label(secs),
                            title: title.to_owned(),
                            secs,
                        });
                    }
                }
            }
        }
    }
    sanitize_chapters(chapters, duration_secs)
}

pub fn parse_watch(resp: &Value) -> WatchDetails {
    let contents = resp["contents"]["twoColumnWatchNextResults"]["results"]["results"]["contents"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();

    let mut title = String::new();
    let mut views = String::new();
    let mut likes = String::new();
    let mut published = String::new();
    let mut channel = String::new();
    let mut channel_id = String::new();
    let mut channel_handle = String::new();
    let mut channel_avatar = String::new();
    let mut channel_verified = false;
    let mut subscribers = String::new();
    let mut description = String::new();
    let mut hashtags: Vec<String> = Vec::new();
    let mut comments_token = None;
    let mut comment_sorts = Vec::new();
    let mut primary_live = false;
    let mut primary_upcoming = false;
    let mut premiere_text = String::new();

    // FP4.6D: the authenticated account rating, accepted only when the watch
    // response was answered logged-in and its like button entity binds to this
    // video (see `api::account_ratings`). Parsed before the like-count walk:
    // the segmented like button ships both state counters, and the count that
    // matches the confirmed rating state is the current public count.
    let account_rating = super::watch_rating(resp);

    for item in contents {
        if let Some(p) = item.get("videoPrimaryInfoRenderer") {
            if title.is_empty() {
                title = text_of(&p["title"]);
            }
            if views.is_empty() {
                views = text_of(&p["viewCount"]["videoViewCountRenderer"]["shortViewCount"]);
                if views.is_empty() {
                    views = text_of(&p["viewCount"]["videoViewCountRenderer"]["viewCount"]);
                }
            }
            if p["viewCount"]["videoViewCountRenderer"]["isLive"]
                .as_bool()
                .unwrap_or(false)
            {
                primary_live = true;
            }
            if published.is_empty() {
                published = text_of(&p["dateText"]);
            }
            if premiere_text.is_empty() {
                let d_low = published.to_ascii_lowercase();
                if d_low.contains("premieres") || d_low.contains("scheduled") {
                    premiere_text = published.clone();
                    primary_upcoming = true;
                }
            }
            if let Some(runs) = p["superTitleLink"]["runs"].as_array() {
                for r in runs {
                    let s = r["text"].as_str().unwrap_or_default().trim();
                    if s.starts_with('#')
                        && hashtags.len() < 8
                        && !hashtags.iter().any(|h| h.eq_ignore_ascii_case(s))
                    {
                        hashtags.push(s.to_owned());
                    }
                }
            }
            if likes.is_empty()
                && let Some(buttons) = p
                    .pointer("/videoActions/menuRenderer/topLevelButtons")
                    .and_then(Value::as_array)
            {
                // FP4.6D follow-up (initial like-count off-by-one): the segmented
                // like button ships both state counters so the web client can
                // swap states without a round-trip — the unselected counter
                // (`defaultButtonViewModel`, legacy `defaultText`) is the count
                // *without* the account's own rating (what would display after
                // removing it) and the selected counter (`toggledButtonViewModel`,
                // legacy `toggledText`) is the count *including* it (the same
                // two-counter semantics Invidious documents for `defaultText` vs
                // `toggledText`; live-verified structure in this response shape).
                // For a video the account already likes, only the selected
                // counter is the current public count — reading the unselected
                // one displayed one less. The counter matching the confirmed
                // rating state is read; never a computed +1, and a missing
                // selected counter honestly falls back to the unselected one.
                let selected_counter = account_rating == Some(AccountRating::Liked);
                for btn in buttons {
                    let modern_unselected = btn
                        .pointer("/segmentedLikeDislikeButtonViewModel/likeButtonViewModel/likeButtonViewModel/toggleButtonViewModel/toggleButtonViewModel/defaultButtonViewModel/buttonViewModel/title")
                        .and_then(Value::as_str);
                    let modern = if selected_counter {
                        btn.pointer("/segmentedLikeDislikeButtonViewModel/likeButtonViewModel/likeButtonViewModel/toggleButtonViewModel/toggleButtonViewModel/toggledButtonViewModel/buttonViewModel/title")
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .or(modern_unselected)
                    } else {
                        modern_unselected
                    };
                    let legacy_unselected = text_of(
                        &btn["segmentedLikeDislikeButtonRenderer"]["likeButton"]["toggleButtonRenderer"]
                            ["defaultText"],
                    );
                    let legacy = if selected_counter {
                        let legacy_selected = text_of(
                            &btn["segmentedLikeDislikeButtonRenderer"]["likeButton"]["toggleButtonRenderer"]
                                ["toggledText"],
                        );
                        if legacy_selected.trim().is_empty() {
                            legacy_unselected
                        } else {
                            legacy_selected
                        }
                    } else {
                        legacy_unselected
                    };
                    if let Some(val) = modern.filter(|s| !s.trim().is_empty()) {
                        likes = val.trim().to_owned();
                        break;
                    }
                    if !legacy.trim().is_empty() {
                        likes = legacy.trim().to_owned();
                        break;
                    }
                }
            }
        }
        if let Some(s) = item.get("videoSecondaryInfoRenderer") {
            let owner = &s["owner"]["videoOwnerRenderer"];
            let nav = if owner["navigationEndpoint"].is_object() {
                &owner["navigationEndpoint"]
            } else {
                &owner["title"]["runs"][0]["navigationEndpoint"]
            };
            let collab = extract_first_collaborator(nav);
            if channel.is_empty() {
                channel = text_of(&owner["title"]);
            }
            if channel.is_empty() {
                channel = text_of(&owner["attributedTitle"]);
            }
            if channel.is_empty()
                && let Some(c) = &collab
            {
                channel.clone_from(&c.name);
            }
            if channel_id.is_empty()
                && let Some(id) = nav["browseEndpoint"]["browseId"].as_str()
            {
                channel_id = id.trim().to_owned();
            }
            if channel_id.is_empty()
                && let Some(c) = &collab
            {
                channel_id.clone_from(&c.channel_id);
            }
            if channel_handle.is_empty()
                && let Some(url) = nav["commandMetadata"]["webCommandMetadata"]["url"]
                    .as_str()
                    .or_else(|| nav["browseEndpoint"]["canonicalBaseUrl"].as_str())
                && let Some(handle) = url.trim().strip_prefix('/')
                && handle.starts_with('@')
            {
                channel_handle = handle.to_owned();
            }
            if !channel_verified {
                channel_verified = owner["badges"].as_array().into_iter().flatten().any(|b| {
                    let r = &b["metadataBadgeRenderer"];
                    r["style"]
                        .as_str()
                        .is_some_and(|st| st.contains("VERIFIED"))
                        || r["tooltip"]
                            .as_str()
                            .is_some_and(|t| t.eq_ignore_ascii_case("Verified"))
                });
            }
            if channel_avatar.is_empty()
                && let Some(url) = owner["thumbnail"]["thumbnails"]
                    .as_array()
                    .and_then(|arr| arr.last())
                    .and_then(|t| t["url"].as_str())
                    .and_then(sanitize_image_url)
            {
                channel_avatar = url;
            }
            if channel_avatar.is_empty() {
                channel_avatar =
                    extract_avatar_stack_url(&owner["avatarStack"]["avatarStackViewModel"]);
            }
            if channel_avatar.is_empty()
                && let Some(c) = &collab
            {
                channel_avatar.clone_from(&c.avatar_url);
            }
            if subscribers.is_empty() {
                subscribers = text_of(&owner["subscriberCountText"]);
            }
            if description.is_empty() {
                description = text_of(&s["attributedDescription"]);
            }
        }
        if item["itemSectionRenderer"]["sectionIdentifier"].as_str() == Some("comment-item-section")
        {
            if comments_token.is_none() {
                comments_token = item["itemSectionRenderer"]["contents"]
                    .as_array()
                    .and_then(|arr| {
                        arr.iter().find_map(|c| {
                            c["continuationItemRenderer"]["continuationEndpoint"]["continuationCommand"]["token"]
                                .as_str()
                        })
                    })
                    .map(str::to_owned);
            }
            if comment_sorts.is_empty()
                && let Some(menu) = item
                    .pointer("/itemSectionRenderer/header/commentsHeaderRenderer/sortMenu/sortFilterSubMenuRenderer/subMenuItems")
                    .and_then(Value::as_array)
            {
                for opt in menu.iter().take(4) {
                    let label = opt["title"].as_str().unwrap_or_default().trim();
                    let token = opt["serviceEndpoint"]["continuationCommand"]["token"]
                        .as_str()
                        .unwrap_or_default();
                    if !label.is_empty() && !token.is_empty() && token.len() <= 8192 {
                        comment_sorts.push(CommentSortOption {
                            label: label.to_owned(),
                            token: token.to_owned(),
                            selected: opt["selected"].as_bool().unwrap_or(false),
                        });
                    }
                }
            }
        }
    }

    let micro = &resp["microformat"]["playerMicroformatRenderer"];
    let duration_secs = micro["lengthSeconds"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| micro["lengthSeconds"].as_u64())
        .unwrap_or(0);
    let duration_text = if duration_secs > 0 {
        fmt_chapter_label(duration_secs as f64)
    } else {
        String::new()
    };
    let live_details = &micro["liveBroadcastDetails"];
    let is_live = primary_live || live_details["isLiveNow"].as_bool().unwrap_or(false);
    let is_upcoming = !is_live
        && (primary_upcoming
            || (live_details.is_object()
                && !live_details["isLiveNow"].as_bool().unwrap_or(true)
                && live_details["endTimestamp"].is_null()));
    if premiere_text.is_empty()
        && let Some(ts) = live_details["startTimestamp"].as_str()
        && !ts.is_empty()
    {
        premiere_text = ts.to_owned();
    }

    let live_chat_token = resp
        .pointer(
            "/contents/twoColumnWatchNextResults/conversationBar/liveChatRenderer/continuations",
        )
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter().find_map(|c| {
                c.pointer("/reloadContinuationData/continuation")
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty() && t.len() <= 8192)
                    .map(str::to_owned)
            })
        });

    let dur_opt = (duration_secs > 0).then_some(duration_secs as f64);
    let official_chapters = extract_official_chapters(resp, dur_opt);
    let chapters_official = !official_chapters.is_empty();
    let chapters = if chapters_official {
        official_chapters
    } else {
        sanitize_chapters(parse_chapters(&description), dur_opt)
    };

    let secondary =
        &resp["contents"]["twoColumnWatchNextResults"]["secondaryResults"]["secondaryResults"];
    let related = parse_cards(secondary, 25);
    // FP4.5D.11A.1: the same related container as typed ordered mixed-content
    // entries (Shorts shelves included); `related` stays the video-only projection.
    let related_entries = super::discovery::collect_related_entries(secondary, 25);

    // FP4.6C: authenticated account subscription state, accepted only when the
    // watch response was answered logged-in and its subscribe button renderer speaks
    // about this video's channel (see `api::account_subs`).
    let account_subscribed = super::watch_subscription(resp)
        .filter(|(cid, _)| !channel_id.is_empty() && cid == &channel_id)
        .map(|(_, subscribed)| subscribed);

    WatchDetails {
        title,
        channel,
        channel_id,
        channel_handle,
        channel_avatar,
        channel_verified,
        subscribers,
        views,
        likes,
        published,
        duration_text,
        duration_secs,
        description,
        hashtags,
        chapters,
        chapters_official,
        is_live,
        is_upcoming,
        premiere_text,
        playability_reason: String::new(),
        related,
        related_entries,
        related_token: super::discovery::continuation_token(secondary),
        comments_token,
        comment_sorts,
        live_chat_token,
        account_subscribed,
        account_rating,
    }
}

pub fn parse_comments(resp: &Value) -> (Vec<Comment>, Option<String>) {
    let items = ["onResponseReceivedEndpoints", "onResponseReceivedActions"]
        .into_iter()
        .filter_map(|key| resp[key].as_array())
        .flatten()
        .filter_map(|command| {
            command["reloadContinuationItemsCommand"]["continuationItems"]
                .as_array()
                .or_else(|| {
                    command["appendContinuationItemsAction"]["continuationItems"].as_array()
                })
        })
        .flatten()
        .collect::<Vec<_>>();
    let mut reply_tokens = std::collections::HashMap::new();
    let mut pinned_keys = std::collections::HashSet::new();
    for item in &items {
        let thread = &item["commentThreadRenderer"];
        let key = thread
            .pointer("/commentViewModel/commentViewModel/commentKey")
            .and_then(Value::as_str)
            .or_else(|| {
                thread
                    .pointer("/comment/commentRenderer/commentId")
                    .and_then(Value::as_str)
            });
        if let Some(id) = key {
            if !thread
                .pointer("/commentViewModel/commentViewModel/pinnedText")
                .unwrap_or(&Value::Null)
                .is_null()
                || !thread
                    .pointer("/comment/commentRenderer/pinnedCommentBadge")
                    .unwrap_or(&Value::Null)
                    .is_null()
            {
                pinned_keys.insert(id);
            }
            if let Some(token) = thread
                .pointer("/replies/commentRepliesRenderer/contents")
                .and_then(Value::as_array)
                .and_then(|arr| {
                    arr.iter().find_map(|value| {
                        value.pointer("/continuationItemRenderer/continuationEndpoint/continuationCommand/token")
                            .or_else(|| value.pointer("/continuationItemRenderer/button/buttonRenderer/command/continuationCommand/token"))
                            .and_then(Value::as_str)
                    })
                })
                .filter(|token| token.len() <= 8192)
            {
                reply_tokens.insert(id, token);
            }
        }
    }

    let mut hearted_toolbar_keys = std::collections::HashSet::new();
    if let Some(mutations) = resp["frameworkUpdates"]["entityBatchUpdate"]["mutations"].as_array() {
        for m in mutations {
            if m.pointer("/payload/engagementToolbarStateEntityPayload/heartState")
                .and_then(Value::as_str)
                == Some("TOOLBAR_HEART_STATE_HEARTED")
                && let Some(k) = m["entityKey"].as_str()
            {
                hearted_toolbar_keys.insert(k);
            }
        }
    }

    let mut comments = Vec::new();
    if let Some(mutations) = resp["frameworkUpdates"]["entityBatchUpdate"]["mutations"].as_array() {
        for m in mutations {
            let payload = &m["payload"]["commentEntityPayload"];
            if payload.is_null() {
                continue;
            }
            let text = payload["properties"]["content"]["content"]
                .as_str()
                .unwrap_or_default()
                .trim();
            if text.is_empty() {
                continue;
            }
            let entity_key = m["entityKey"].as_str().unwrap_or_default();
            let comment_id = payload["properties"]["commentId"]
                .as_str()
                .or((!entity_key.is_empty()).then_some(entity_key))
                .unwrap_or_default()
                .to_owned();
            let published = payload["properties"]["publishedTime"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            let toolbar_key = payload["toolbarStateKey"].as_str().unwrap_or_default();
            let is_hearted = (!toolbar_key.is_empty()
                && hearted_toolbar_keys.contains(toolbar_key))
                || payload["toolbar"]["hearted"].as_bool().unwrap_or(false);
            let is_edited = published.to_ascii_lowercase().contains("(edited)");
            let author_avatar = payload["author"]["avatarThumbnailUrl"]
                .as_str()
                .and_then(sanitize_image_url)
                .unwrap_or_default();
            comments.push(Comment {
                id: comment_id,
                reply_token: (!entity_key.is_empty())
                    .then(|| reply_tokens.get(entity_key).copied())
                    .flatten()
                    .map(str::to_owned),
                author: payload["author"]["displayName"]
                    .as_str()
                    .unwrap_or("User")
                    .to_owned(),
                author_avatar,
                published,
                likes: payload["toolbar"]["likeCountNotliked"]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
                text: text.to_owned(),
                is_pinned: (!entity_key.is_empty() && pinned_keys.contains(entity_key))
                    || payload["author"]["isPinned"].as_bool().unwrap_or(false),
                is_hearted,
                is_edited,
            });
        }
    }

    let next_token = items.iter().rev().find_map(|item| {
        item.pointer("/continuationItemRenderer/continuationEndpoint/continuationCommand/token")
            .and_then(Value::as_str)
            .filter(|token| token.len() <= 8192)
            .map(str::to_owned)
    });
    (comments, next_token)
}

pub(super) fn parse_account_handle(resp: &Value) -> Option<String> {
    fn walk(v: &Value) -> Option<String> {
        match v {
            Value::Object(map) => {
                if let Some(hdr) = map.get("activeAccountHeaderRenderer") {
                    for key in ["channelHandle", "accountName"] {
                        let s = text_of(&hdr[key]);
                        if !s.trim().is_empty() {
                            return Some(s.trim().to_owned());
                        }
                    }
                }
                for child in map.values() {
                    if let Some(found) = walk(child) {
                        return Some(found);
                    }
                }
                None
            }
            Value::Array(items) => items.iter().find_map(walk),
            _ => None,
        }
    }
    walk(resp)
}

/// Google account profile picture (Part C): extracts the active Google
/// account's genuine avatar URL from an `account/account_menu` response —
/// never fabricating one. Only the active account's artwork is considered
/// (the `activeAccountHeaderRenderer` photo first, then a `selected`
/// `accountItemRenderer`), and the largest advertised thumbnail wins (the
/// avatar button renders at 36 px but the popup and future UI may want
/// more). Every candidate URL must pass the existing image-URL sanitizer
/// (HTTPS + trusted Google/YouTube image hosts); anything else is
/// discarded.
pub(super) fn parse_account_avatar(resp: &Value) -> Option<String> {
    fn thumbnails_of(v: &Value) -> Vec<&Value> {
        v.get("thumbnails")
            .and_then(Value::as_array)
            .map(|arr| arr.as_slice())
            .unwrap_or(&[])
            .iter()
            .filter(|t| t.is_object())
            .collect()
    }
    fn pick_thumb(v: &Value) -> Option<String> {
        thumbnails_of(v)
            .iter()
            .filter_map(|t| {
                let url = t.get("url").and_then(Value::as_str)?;
                Some((t.get("width").and_then(Value::as_i64).unwrap_or(0), url))
            })
            .max_by_key(|(w, _)| *w)
            .and_then(|(_, url)| sanitize_image_url(url))
    }
    fn walk(v: &Value) -> Option<String> {
        match v {
            Value::Object(map) => {
                if let Some(hdr) = map.get("activeAccountHeaderRenderer") {
                    for key in ["accountPhoto", "photo", "avatar"] {
                        if let Some(url) = pick_thumb(&hdr[key]) {
                            return Some(url);
                        }
                    }
                }
                // The account-switcher list marks the active account.
                if let Some(item) = map.get("accountItemRenderer")
                    && item.get("selected").and_then(Value::as_bool) == Some(true)
                {
                    for key in ["photo", "avatar"] {
                        if let Some(url) = pick_thumb(&item[key]) {
                            return Some(url);
                        }
                    }
                }
                for child in map.values() {
                    if let Some(found) = walk(child) {
                        return Some(found);
                    }
                }
                None
            }
            Value::Array(items) => items.iter().find_map(walk),
            _ => None,
        }
    }
    walk(resp)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_youtube_search_hits() {
        let fixture = json!({
            "contents": {
                "twoColumnSearchResultsRenderer": {
                    "primaryContents": {
                        "sectionListRenderer": {
                            "contents": [{
                                "itemSectionRenderer": {
                                    "contents": [
                                        {"shelfRenderer": {"title": {"simpleText": "Related"}}},
                                        {"videoRenderer": {
                                            "videoId": "dQw4w9WgXcQ",
                                            "title": {"runs": [{"text": "Intro to Rust"}]},
                                            "ownerText": {"runs": [{"text": "Rust Channel"}]},
                                            "lengthText": {"simpleText": "12:34"},
                                            "shortViewCountText": {"simpleText": "100K views"},
                                            "publishedTimeText": {"simpleText": "1 year ago"},
                                            "thumbnail": {"thumbnails": [{"url": "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg", "width": 360}]}
                                        }},
                                        {"videoRenderer": {
                                            "videoId": "abcDEF123_-",
                                            "title": {"simpleText": "Live Stream"},
                                            "longBylineText": {"runs": [{"text": "Live Dev"}]}
                                        }}
                                    ]
                                }
                            }]
                        }
                    }
                }
            }
        });
        let hits = parse_cards(&fixture, 5);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].id, "dQw4w9WgXcQ");
        assert_eq!(hits[0].meta, "100K views · 1 year ago");
        assert_eq!(
            hits[0].thumbnail_url,
            "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"
        );
        assert!(hits[1].duration.is_empty());
    }

    #[test]
    fn parses_lockup_cards_for_explore_and_related() {
        let fixture = json!({
            "results": [
                {"lockupViewModel": {
                    "contentId": "PLplaylistIdNotVideo",
                    "contentType": "LOCKUP_CONTENT_TYPE_PLAYLIST",
                    "metadata": {"lockupMetadataViewModel": {"title": {"content": "Skip playlist"}}}
                }},
                {"lockupViewModel": {
                    "contentId": "0y6RKiIk6cs",
                    "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
                    "contentImage": {"thumbnailViewModel": {
                        "image": {"sources": [
                            {"url": "https://example.invalid/small.jpg", "width": 168},
                            {"url": "https://example.invalid/med.jpg", "width": 336}
                        ]},
                        "overlays": [{"thumbnailBottomOverlayViewModel": {"badges": [{"thumbnailBadgeViewModel": {"text": "12:30"}}]}}]
                    }},
                    "metadata": {"lockupMetadataViewModel": {
                        "title": {"content": "Rust for Dummies"},
                        "metadata": {"contentMetadataViewModel": {"metadataRows": [
                            {"metadataParts": [{"text": {"content": "Let's Get Rusty"}}]},
                            {"metadataParts": [{"text": {"content": "617K"}}, {"text": {"content": "1y ago"}}]}
                        ]}}
                    }}
                }}
            ]
        });
        let cards = parse_cards(&fixture, 10);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].id, "0y6RKiIk6cs");
        assert_eq!(cards[0].channel, "Let's Get Rusty");
        assert_eq!(cards[0].meta, "617K · 1y ago");
        assert_eq!(cards[0].duration, "12:30");
        assert_eq!(cards[0].thumbnail_url, "https://example.invalid/med.jpg");
    }

    #[test]
    fn parses_watch_details_chapters_and_comments_token() {
        let fixture = json!({
            "contents": {"twoColumnWatchNextResults": {
                "results": {"results": {"contents": [
                    {"videoPrimaryInfoRenderer": {
                        "title": {"runs": [{"text": "Watch Title"}]},
                        "viewCount": {"videoViewCountRenderer": {"shortViewCount": {"simpleText": "2.7M views"}}},
                        "dateText": {"simpleText": "Jan 1, 2025"}
                    }},
                    {"videoSecondaryInfoRenderer": {
                        "owner": {"videoOwnerRenderer": {
                            "title": {"runs": [{"text": "Fireship"}]},
                            "subscriberCountText": {"simpleText": "4.35M subscribers"}
                        }},
                        "attributedDescription": {"content": "Intro text\n0:00 Start\n01:05 Ownership\nEnd"}
                    }},
                    {"itemSectionRenderer": {
                        "sectionIdentifier": "comment-item-section",
                        "contents": [{"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "tok123"}}}}]
                    }}
                ]}},
                "secondaryResults": {"secondaryResults": {"results": []}}
            }}
        });
        let watch = parse_watch(&fixture);
        assert_eq!(watch.title, "Watch Title");
        assert_eq!(watch.channel, "Fireship");
        assert_eq!(watch.subscribers, "4.35M subscribers");
        assert_eq!(watch.views, "2.7M views");
        assert_eq!(watch.comments_token.as_deref(), Some("tok123"));
        assert_eq!(watch.chapters.len(), 2);
        assert_eq!(watch.chapters[1].secs, 65.0);
        assert_eq!(watch.chapters[1].title, "Ownership");
    }

    #[test]
    fn parses_comments_batch_mutations() {
        let fixture = json!({
            "frameworkUpdates": {"entityBatchUpdate": {"mutations": [{
                "payload": {"commentEntityPayload": {
                    "properties": {"content": {"content": "Added rust to my resume"}, "publishedTime": "1 year ago"},
                    "author": {"displayName": "@baskingball5"},
                    "toolbar": {"likeCountNotliked": "42"}
                }}
            }]}},
            "onResponseReceivedEndpoints": [{"appendContinuationItemsAction": {"continuationItems": [
                {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "next_tok"}}}}
            ]}}]
        });
        let (comments, next) = parse_comments(&fixture);
        assert_eq!(comments.len(), 1);
        assert_eq!(comments[0].author, "@baskingball5");
        assert_eq!(comments[0].likes, "42");
        assert_eq!(next.as_deref(), Some("next_tok"));
    }

    #[test]
    fn associates_reply_continuation_with_its_parent_entity() {
        let response = serde_json::json!({
            "frameworkUpdates": {"entityBatchUpdate": {"mutations": [
                {"entityKey": "entity-one", "payload": {"commentEntityPayload": {
                    "author": {"displayName": "Author"},
                    "properties": {"commentId": "comment-one", "content": {"content": "See 1:24"}}
                }}}
            ]}},
            "onResponseReceivedEndpoints": [{"appendContinuationItemsAction": {"continuationItems": [
                {"commentThreadRenderer": {
                    "commentViewModel": {"commentViewModel": {"commentKey": "entity-one"}},
                    "replies": {"commentRepliesRenderer": {"contents": [
                        {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "replies"}}}}
                    ]}}
                }},
                {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "next-comments"}}}}
            ]}}]
        });
        let (comments, next) = parse_comments(&response);
        assert_eq!(comments[0].id, "comment-one");
        assert_eq!(comments[0].reply_token.as_deref(), Some("replies"));
        assert_eq!(next.as_deref(), Some("next-comments"));
        assert_eq!(parse_timestamp_secs("18446744073709551615:30"), None);
    }

    #[test]
    fn parses_watch_enrichment_chapters_sorts_comments_and_deleted_playlist_rows() {
        let watch_json = serde_json::json!({
            "contents": {"twoColumnWatchNextResults": {
                "results": {"results": {"contents": [
                    {"videoPrimaryInfoRenderer": {
                        "title": {"runs": [{"text": "Official Chapters Video"}]},
                        "superTitleLink": {"runs": [{"text": "#RustLang"}]},
                        "viewCount": {"videoViewCountRenderer": {"viewCount": {"simpleText": "1,234 views"}, "isLive": true}},
                        "dateText": {"simpleText": "Premieres Dec 1, 2026"},
                        "badges": [{"metadataBadgeRenderer": {"label": "LIVE"}}],
                        "videoActions": {"menuRenderer": {"topLevelButtons": [{
                            "segmentedLikeDislikeButtonViewModel": {
                                "likeButtonViewModel": {"likeButtonViewModel": {
                                    "toggleButtonViewModel": {"toggleButtonViewModel": {
                                        "defaultButtonViewModel": {"buttonViewModel": {"title": "42K"}}
                                    }}
                                }}
                            }
                        }]}}
                    }},
                    {"videoSecondaryInfoRenderer": {
                        "owner": {"videoOwnerRenderer": {
                            "title": {"runs": [{"text": "Rust Channel", "navigationEndpoint": {
                                "browseEndpoint": {"browseId": "UC0123456789012345678901", "canonicalBaseUrl": "/@rustchan"}
                            }}]},
                            "badges": [{"metadataBadgeRenderer": {"tooltip": "Verified"}}],
                            "subscriberCountText": {"simpleText": "500K subscribers"}
                        }},
                        "attributedDescription": {"content": "0:00 Ignored when official\n1:00 Also ignored"}
                    }},
                    {"itemSectionRenderer": {
                        "sectionIdentifier": "comment-item-section",
                        "header": {"commentsHeaderRenderer": {
                            "sortMenu": {"sortFilterSubMenuRenderer": {"subMenuItems": [
                                {"title": "Top comments", "selected": true, "serviceEndpoint": {"continuationCommand": {"token": "sort-top"}}},
                                {"title": "Newest first", "selected": false, "serviceEndpoint": {"continuationCommand": {"token": "sort-new"}}}
                            ]}}
                        }},
                        "contents": [
                            {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "comments-tok"}}}}
                        ]
                    }}
                ]}},
                "conversationBar": {"liveChatRenderer": {"continuations": [
                    {"reloadContinuationData": {"continuation": "live-chat-tok"}}
                ]}}
            }},
            "frameworkUpdates": {"entityBatchUpdate": {"mutations": [
                {"payload": {"macroMarkersListEntity": {"markersList": {"markers": [
                    {"title": "Intro", "startMillis": "0"},
                    {"title": "Body", "startMillis": "45000"},
                    {"title": "Beyond Duration", "startMillis": "200000"}
                ]}}}}
            ]}}
        });
        let details = parse_watch(&watch_json);
        assert!(details.chapters_official);
        assert_eq!(details.chapters.len(), 3);
        let bounded = sanitize_chapters(details.chapters.clone(), Some(120.0));
        assert_eq!(bounded.len(), 2);
        assert_eq!(bounded[1].title, "Body");
        assert_eq!(details.likes, "42K");
        assert_eq!(details.hashtags, vec!["#RustLang"]);
        assert!(details.channel_verified);
        assert_eq!(details.channel_handle, "@rustchan");
        assert!(details.is_live);
        assert!(!details.is_upcoming);
        assert_eq!(details.premiere_text, "Premieres Dec 1, 2026");
        let upcoming = parse_watch(&serde_json::json!({
            "contents": {"twoColumnWatchNextResults": {"results": {"results": {"contents": [
                {"videoPrimaryInfoRenderer": {"dateText": {"simpleText": "Premieres Dec 1, 2026"}}}
            ]}}}}
        }));
        assert!(upcoming.is_upcoming);
        assert_eq!(details.live_chat_token.as_deref(), Some("live-chat-tok"));
        assert_eq!(details.comment_sorts.len(), 2);
        assert_eq!(details.comment_sorts[1].token, "sort-new");

        let sanitized = sanitize_chapters(
            vec![
                Chapter {
                    label: "0:00".into(),
                    title: "Zero".into(),
                    secs: 0.0,
                },
                Chapter {
                    label: "0:00".into(),
                    title: "Regress".into(),
                    secs: 0.0,
                },
                Chapter {
                    label: "0:30".into(),
                    title: "Mid".into(),
                    secs: 30.0,
                },
                Chapter {
                    label: "2:30".into(),
                    title: "Past".into(),
                    secs: 150.0,
                },
            ],
            Some(90.0),
        );
        assert_eq!(sanitized.len(), 2);

        let comment_resp = serde_json::json!({
            "frameworkUpdates": {"entityBatchUpdate": {"mutations": [
                {"entityKey": "tb-1", "payload": {"engagementToolbarStateEntityPayload": {
                    "heartState": "TOOLBAR_HEART_STATE_HEARTED"
                }}},
                {"entityKey": "ek-1", "payload": {"commentEntityPayload": {
                    "properties": {
                        "commentId": "c1",
                        "content": {"content": "Pinned comment (edited)"},
                        "publishedTime": "1 day ago (edited)"
                    },
                    "author": {
                        "displayName": "@alice",
                        "avatarThumbnailUrl": "https://yt3.ggpht.com/a/avatar=s88"
                    },
                    "toolbarStateKey": "tb-1",
                    "toolbar": {
                        "likeCountLiked": "12"
                    }
                }}}
            ]}},
            "onResponseReceivedEndpoints": [{"appendContinuationItemsAction": {"continuationItems": [
                {"commentThreadRenderer": {
                    "commentViewModel": {"commentViewModel": {
                        "commentKey": "ek-1",
                        "pinnedText": {"content": "Pinned"}
                    }}
                }}
            ]}}]
        });
        let (comments, _) = parse_comments(&comment_resp);
        assert_eq!(comments.len(), 1);
        assert!(comments[0].is_pinned);
        assert!(comments[0].is_hearted);
        assert!(comments[0].is_edited);
        assert_eq!(
            comments[0].author_avatar,
            "https://yt3.ggpht.com/a/avatar=s88"
        );

        let playlist = serde_json::json!({
            "contents": [
                {"playlistVideoRenderer": {"videoId": "aqz-KE-bpKQ", "title": {"simpleText": "Playable"}}},
                {"playlistVideoRenderer": {"title": {"simpleText": "[Deleted video]"}, "isPlayable": false}}
            ]
        });
        let rows = parse_playlist_cards(&playlist, 20);
        assert_eq!(rows.len(), 2);
        assert!(!rows[0].unavailable);
        assert!(rows[1].unavailable);

        let tokens = super::super::models::parse_rich_tokens(
            "Jump to 1:23 or https://example.org/guide?a=1 and javascript:bad #TopicOne",
        );
        assert!(
            tokens.contains(&super::super::models::RichToken::Timestamp {
                label: "1:23".into(),
                secs: 83.0,
            })
        );
        assert!(tokens.contains(&super::super::models::RichToken::Url {
            display: "https://example.org/guide?a=1".into(),
            target: "https://example.org/guide?a=1".into(),
        }));
        assert!(tokens.contains(&super::super::models::RichToken::Hashtag(
            "#TopicOne".into()
        )));
    }

    /// FP4.6D: `parse_watch` fills the authenticated account rating from the
    /// response's own like button entity — verified answers only (an
    /// anonymous response never initializes a rating).
    #[test]
    fn parses_watch_account_rating_from_verified_entity() {
        let watch_with_rating = |logged_in: bool, status: &str| {
            serde_json::json!({
                "responseContext": {"serviceTrackingParams": [
                    {"service": "CSI", "params": [
                        {"key": "logged_in", "value": if logged_in { "1" } else { "0" }},
                    ]}
                ]},
                "currentVideoEndpoint": {"watchEndpoint": {"videoId": "aqz-KE-bpKQ"}},
                "contents": {"twoColumnWatchNextResults": {
                    "results": {"results": {"contents": [
                        {"videoPrimaryInfoRenderer": {
                            "title": {"runs": [{"text": "Blender Film"}]},
                            "videoActions": {"menuRenderer": {"topLevelButtons": [{
                                "segmentedLikeDislikeButtonViewModel": {
                                    "likeButtonViewModel": {"likeButtonViewModel": {
                                        "likeStatusEntity": {
                                            "key": "EgthcXotS0UtYnBLUSA-KAE%3D",
                                            "likeStatus": status
                                        },
                                        "toggleButtonViewModel": {"toggleButtonViewModel": {
                                            "defaultButtonViewModel": {"buttonViewModel": {"title": "111K"}}
                                        }}
                                    }}
                                }
                            }]}}
                        }},
                        {"videoSecondaryInfoRenderer": {"owner": {}}}
                    ]}}
                }}
            })
        };
        let liked = parse_watch(&watch_with_rating(true, "LIKE"));
        assert_eq!(liked.account_rating, Some(crate::api::AccountRating::Liked));
        assert_eq!(liked.likes, "111K");
        let disliked = parse_watch(&watch_with_rating(true, "DISLIKE"));
        assert_eq!(
            disliked.account_rating,
            Some(crate::api::AccountRating::Disliked)
        );
        let unrated = parse_watch(&watch_with_rating(true, "INDIFFERENT"));
        assert_eq!(
            unrated.account_rating,
            Some(crate::api::AccountRating::Unrated)
        );
        // An anonymous answer carries the same INDIFFERENT shape — never a
        // usable account rating (Unknown).
        let anonymous = parse_watch(&watch_with_rating(false, "INDIFFERENT"));
        assert_eq!(anonymous.account_rating, None);
        // The entity key must bind to this video's id.
        let mut foreign = watch_with_rating(true, "LIKE");
        foreign["currentVideoEndpoint"]["watchEndpoint"]["videoId"] =
            serde_json::json!("dQw4w9WgXcQ");
        assert_eq!(parse_watch(&foreign).account_rating, None);
    }

    /// FP4.6D follow-up (initial like-count off-by-one): a watch response for a
    /// video the account already likes carries two like-counters — the
    /// unselected counter (`defaultButtonViewModel`, legacy `defaultText`) is
    /// the count without the account's own rating and the selected counter
    /// (`toggledButtonViewModel`, legacy `toggledText`) is the current public
    /// count including it. The parse must read the counter matching the
    /// confirmed rating state, never a computed +1.
    fn watch_with_counters(
        logged_in: bool,
        status: &str,
        unselected: &str,
        selected: &str,
    ) -> Value {
        serde_json::json!({
            "responseContext": {"serviceTrackingParams": [
                {"service": "CSI", "params": [
                    {"key": "logged_in", "value": if logged_in { "1" } else { "0" }},
                ]}
            ]},
            "currentVideoEndpoint": {"watchEndpoint": {"videoId": "aqz-KE-bpKQ"}},
            "contents": {"twoColumnWatchNextResults": {
                "results": {"results": {"contents": [
                    {"videoPrimaryInfoRenderer": {
                        "title": {"runs": [{"text": "Blender Film"}]},
                        "videoActions": {"menuRenderer": {"topLevelButtons": [{
                            "segmentedLikeDislikeButtonViewModel": {
                                "likeButtonViewModel": {"likeButtonViewModel": {
                                    "likeStatusEntity": {
                                        "key": "EgthcXotS0UtYnBLUSA-KAE%3D",
                                        "likeStatus": status
                                    },
                                    "toggleButtonViewModel": {"toggleButtonViewModel": {
                                        "defaultButtonViewModel": {"buttonViewModel": {"title": unselected}},
                                        "toggledButtonViewModel": {"buttonViewModel": {"title": selected}}
                                    }}
                                }}
                            }
                        }]}}
                    }},
                    {"videoSecondaryInfoRenderer": {"owner": {}}}
                ]}}
            }}
        })
    }

    #[test]
    fn liked_watch_reads_selected_counter_for_like_count() {
        // The account already likes this video: the unselected counter is the
        // count without the account's own rating (one less) and the selected
        // counter is the current public count — only the selected counter may
        // be displayed.
        let details = parse_watch(&watch_with_counters(true, "LIKE", "846", "847"));
        assert_eq!(
            details.account_rating,
            Some(crate::api::AccountRating::Liked)
        );
        assert_eq!(details.likes, "847");

        // Abbreviated counters ship the same text in both states: the selected
        // choice must stay a no-op on the displayed text.
        let details = parse_watch(&watch_with_counters(true, "LIKE", "1.2K", "1.2K"));
        assert_eq!(details.likes, "1.2K");

        // A missing selected counter honestly falls back to the unselected
        // one (the count the app displayed before this fix) — never a
        // fabricated +1.
        let mut missing_selected = watch_with_counters(true, "LIKE", "846", "847");
        if let Some(tbv) = missing_selected.pointer_mut(
            "/contents/twoColumnWatchNextResults/results/results/contents/0/videoPrimaryInfoRenderer/videoActions/menuRenderer/topLevelButtons/0/segmentedLikeDislikeButtonViewModel/likeButtonViewModel/likeButtonViewModel/toggleButtonViewModel/toggleButtonViewModel",
        ) {
            tbv["toggledButtonViewModel"] = Value::Null;
        }
        let details = parse_watch(&missing_selected);
        assert_eq!(
            details.account_rating,
            Some(crate::api::AccountRating::Liked)
        );
        assert_eq!(details.likes, "846");
    }

    #[test]
    fn unrated_disliked_and_anonymous_watch_keep_unselected_counter() {
        // Explicitly unrated: the unselected counter already is the public
        // count (the selected one would be the count after liking — one more).
        let unrated = parse_watch(&watch_with_counters(true, "INDIFFERENT", "847", "848"));
        assert_eq!(
            unrated.account_rating,
            Some(crate::api::AccountRating::Unrated)
        );
        assert_eq!(unrated.likes, "847");
        // Disliked: the account's dislike does not touch the like count.
        let disliked = parse_watch(&watch_with_counters(true, "DISLIKE", "847", "848"));
        assert_eq!(
            disliked.account_rating,
            Some(crate::api::AccountRating::Disliked)
        );
        assert_eq!(disliked.likes, "847");
        // Unknown rating (unverified status value): unchanged behavior.
        let unknown = parse_watch(&watch_with_counters(true, "SOMETHING_NEW", "847", "848"));
        assert_eq!(unknown.account_rating, None);
        assert_eq!(unknown.likes, "847");
        // Guest (anonymous answer): unchanged behavior.
        let anonymous = parse_watch(&watch_with_counters(false, "INDIFFERENT", "111K", "111K"));
        assert_eq!(anonymous.account_rating, None);
        assert_eq!(anonymous.likes, "111K");
    }

    #[test]
    fn legacy_renderers_read_the_counter_matching_the_rating_state() {
        let legacy_watch = |default: &str, toggled: &str| {
            serde_json::json!({
                "responseContext": {"serviceTrackingParams": [
                    {"service": "CSI", "params": [
                        {"key": "logged_in", "value": "1"},
                    ]}
                ]},
                "currentVideoEndpoint": {"watchEndpoint": {"videoId": "aqz-KE-bpKQ"}},
                "contents": {"twoColumnWatchNextResults": {
                    "results": {"results": {"contents": [
                        {"videoPrimaryInfoRenderer": {
                            "videoActions": {"menuRenderer": {"topLevelButtons": [{
                                "segmentedLikeDislikeButtonRenderer": {
                                    "likeButton": {"toggleButtonRenderer": {
                                        "defaultText": {"simpleText": default},
                                        "toggledText": {"simpleText": toggled},
                                        "defaultServiceEndpoint": {"likeEndpoint": {
                                            "status": "LIKE",
                                            "target": {"videoId": "aqz-KE-bpKQ"}
                                        }}
                                    }}
                                }
                            }]}}
                        }},
                        {"videoSecondaryInfoRenderer": {"owner": {}}}
                    ]}}
                }}
            })
        };
        // The legacy answer announces the account's Like through the
        // frameworkUpdates entity (the button-embedded slot is a view-model
        // era structure); the counters keep the same two-state semantics.
        let with_entity = |mut resp: Value, status: &str| {
            resp["frameworkUpdates"] = serde_json::json!({
                "entityBatchUpdate": {"mutations": [
                    {"payload": {"likeStatusEntity": {
                        "key": "EgthcXotS0UtYnBLUSA-KAE%3D",
                        "likeStatus": status
                    }}}
                ]}
            });
            resp
        };
        let liked = parse_watch(&with_entity(legacy_watch("846", "847"), "LIKE"));
        assert_eq!(liked.account_rating, Some(crate::api::AccountRating::Liked));
        assert_eq!(liked.likes, "847");
        let unrated = parse_watch(&with_entity(legacy_watch("847", "848"), "INDIFFERENT"));
        assert_eq!(
            unrated.account_rating,
            Some(crate::api::AccountRating::Unrated)
        );
        assert_eq!(unrated.likes, "847");
        // A liked legacy response without a toggledText honestly falls back
        // to the defaultText.
        let mut missing_toggled = legacy_watch("846", "");
        missing_toggled["frameworkUpdates"] =
            with_entity(Value::Null, "LIKE")["frameworkUpdates"].clone();
        let fallback = parse_watch(&missing_toggled);
        assert_eq!(
            fallback.account_rating,
            Some(crate::api::AccountRating::Liked)
        );
        assert_eq!(fallback.likes, "846");
    }

    #[test]
    fn parses_channel_avatars_for_video_and_lockup_cards() {
        let resp = serde_json::json!({
            "contents": [
                {"videoRenderer": {
                    "videoId": "aqz-KE-bpKQ",
                    "title": {"simpleText": "Video Card"},
                    "ownerText": {"runs": [{"text": "ChOne"}]},
                    "channelThumbnailSupportedRenderers": {
                        "channelThumbnailWithLinkRenderer": {
                            "thumbnail": {"thumbnails": [
                                {"url": "https://yt3.ggpht.com/av1=s68", "width": 68, "height": 68}
                            ]}
                        }
                    }
                }},
                {"lockupViewModel": {
                    "contentId": "5C_HPTJg5ek",
                    "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
                    "metadata": {"lockupMetadataViewModel": {
                        "title": {"content": "Lockup Card"},
                        "image": {"decoratedAvatarViewModel": {"avatar": {"avatarViewModel": {
                            "image": {"sources": [
                                {"url": "https://yt3.ggpht.com/av2=s88", "width": 88, "height": 88}
                            ]}
                        }}}},
                        "metadata": {"contentMetadataViewModel": {"metadataRows": [
                            {"metadataParts": [{"text": {"content": "ChTwo"}}]},
                            {"metadataParts": [{"text": {"content": "1K views"}}]}
                        ]}}
                    }}
                }}
            ]
        });
        let cards = parse_cards(&resp, 10);
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].channel_avatar, "https://yt3.ggpht.com/av1=s68");
        assert_eq!(cards[1].channel_avatar, "https://yt3.ggpht.com/av2=s88");
    }

    #[test]
    fn shorts_lockup_picks_highest_resolution_thumbnail_url() {
        let resp = json!({
            "items": [
                {"shortsLockupViewModel": {
                    "onTap": {"innertubeCommand": {"reelWatchEndpoint": {"videoId": "vidSHORT001"}}},
                    "overlayMetadata": {
                        "primaryText": {"content": "Tall Short"},
                        "secondaryText": {"content": "12K views"}
                    },
                    "thumbnail": {"sources": [
                        {"url": "https://i.ytimg.com/vi/vidSHORT001/oar2_360.jpg", "width": 360, "height": 640},
                        {"url": "https://i.ytimg.com/vi/vidSHORT001/oar2_1080.jpg", "width": 1080, "height": 1920}
                    ]}
                }}
            ]
        });
        let cards = parse_cards(&resp, 10);
        assert_eq!(cards.len(), 1);
        assert_eq!(
            cards[0].thumbnail_url,
            "https://i.ytimg.com/vi/vidSHORT001/oar2_1080.jpg"
        );
        assert_eq!(
            pick_shorts_thumbnail(None, "vidSHORT001"),
            "https://i.ytimg.com/vi/vidSHORT001/oardefault.jpg"
        );
    }

    #[test]
    fn parses_collaborative_video_renderer_lockup_and_watch_owner_metadata() {
        let dialog = |title: &str, bid: &str, av: &str, use_title_run: bool| {
            let item = if use_title_run {
                json!({"listItemViewModel": {
                    "title": {"content": title, "commandRuns": [{"onTap": {
                        "innertubeCommand": {"browseEndpoint": {"browseId": bid}}
                    }}]},
                    "leadingAccessory": {"avatarViewModel": {"image": {"sources": [
                        {"url": av, "width": 68, "height": 68}
                    ]}}}
                }})
            } else {
                json!({"listItemViewModel": {
                    "title": {"content": title},
                    "leadingAccessory": {"avatarViewModel": {"image": {"sources": [
                        {"url": av, "width": 68, "height": 68}
                    ]}}},
                    "rendererContext": {"commandContext": {"onTap": {
                        "innertubeCommand": {"browseEndpoint": {"browseId": bid}}
                    }}}
                }})
            };
            json!({"showDialogCommand": {"panelLoadingStrategy": {"inlineContent": {
                "dialogViewModel": {"customContent": {"listViewModel": {"listItems": [
                    item,
                    {"listItemViewModel": {
                        "title": {"content": "Second Collab"},
                        "rendererContext": {"commandContext": {"onTap": {
                            "innertubeCommand": {"browseEndpoint": {"browseId": "UCTyJBpNC7mdjCT5aF5oulww"}}
                        }}}
                    }}
                ]}}}
            }}}})
        };

        let resp = json!({
            "contents": [
                // 1) videoRenderer with avatarStackViewModel + showDialogCommand only (NvSoTQd84fs shape)
                {"videoRenderer": {
                    "videoId": "NvSoTQd84fs",
                    "title": {"simpleText": "Collab VR"},
                    "ownerText": {"runs": [{
                        "text": "Ban Kafila Music and Masoom Sharma",
                        "navigationEndpoint": dialog(
                            "Ban Kafila Music",
                            "UCx8wzY2UJ5S4zhmBom2Y7uw",
                            "https://yt3.ggpht.com/collab_vr_1=s68",
                            false,
                        )
                    }]},
                    "avatar": {"avatarStackViewModel": {
                        "avatars": [{"avatarViewModel": {"image": {"sources": [
                            {"url": "https://yt3.ggpht.com/collab_vr_stack=s68", "width": 68, "height": 68}
                        ]}}}]
                    }}
                }},
                // 2) videoRenderer with channelThumbnailSupportedRenderers (UaBY_GgwPo0 shape)
                {"videoRenderer": {
                    "videoId": "UaBY_GgwPo0",
                    "title": {"simpleText": "Collab VR CTSR"},
                    "ownerText": {"runs": [{"text": "Redmask Gaming and TOTAL TRIGER"}]},
                    "channelThumbnailSupportedRenderers": {
                        "channelThumbnailWithLinkRenderer": {
                            "thumbnail": {"thumbnails": [
                                {"url": "https://yt3.ggpht.com/ctsr_av=s68", "width": 68, "height": 68}
                            ]},
                            "navigationEndpoint": {
                                "browseEndpoint": {"browseId": "UCpMZ9CgrDbNlOsiQIaQNm5Q"}
                            }
                        }
                    }
                }},
                // 3) lockupViewModel with avatarStackViewModel + showDialogCommand (uPEW0H0J-YQ shape)
                {"lockupViewModel": {
                    "contentId": "uPEW0H0J-YQ",
                    "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
                    "metadata": {"lockupMetadataViewModel": {
                        "title": {"content": "Collab Lockup"},
                        "image": {"avatarStackViewModel": {
                            "avatars": [{"avatarViewModel": {"image": {"sources": [
                                {"url": "https://yt3.ggpht.com/lockup_av=s68", "width": 68, "height": 68}
                            ]}}}],
                            "rendererContext": {"commandContext": {"onTap": {
                                "innertubeCommand": dialog(
                                    "Pellet Drum Productions",
                                    "UCBQMWMTmYTswX1I4174gAOg",
                                    "https://yt3.ggpht.com/lockup_dialog_av=s68",
                                    false,
                                )
                            }}}
                        }},
                        "metadata": {"contentMetadataViewModel": {"metadataRows": [
                            {"metadataParts": [{"text": {"content": "Pellet Drum Productions and Bintu Pabra"}}]},
                            {"metadataParts": [{"text": {"content": "10K views"}}]}
                        ]}}
                    }}
                }},
                // 4) Unverified/invalid browseId in first collaborator must never be guessed or mixed with #2
                {"lockupViewModel": {
                    "contentId": "YKcxElFT1Ao",
                    "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
                    "metadata": {"lockupMetadataViewModel": {
                        "title": {"content": "Unverified Collab"},
                        "image": {"avatarStackViewModel": {
                            "rendererContext": {"commandContext": {"onTap": {
                                "innertubeCommand": dialog(
                                    "Unknown",
                                    "NOT_A_UC_ID",
                                    "https://evil.example/avatar.png",
                                    false,
                                )
                            }}}
                        }},
                        "metadata": {"contentMetadataViewModel": {"metadataRows": [
                            {"metadataParts": [{"text": {"content": "Unknown and Second"}}]}
                        ]}}
                    }}
                }}
            ]
        });

        let cards = parse_cards(&resp, 10);
        assert_eq!(cards.len(), 4);
        assert_eq!(cards[0].channel_id, "UCx8wzY2UJ5S4zhmBom2Y7uw");
        assert_eq!(
            cards[0].channel_avatar,
            "https://yt3.ggpht.com/collab_vr_stack=s68"
        );
        assert_eq!(cards[1].channel_id, "UCpMZ9CgrDbNlOsiQIaQNm5Q");
        assert_eq!(cards[1].channel_avatar, "https://yt3.ggpht.com/ctsr_av=s68");
        assert_eq!(cards[2].channel_id, "UCBQMWMTmYTswX1I4174gAOg");
        assert_eq!(
            cards[2].channel_avatar,
            "https://yt3.ggpht.com/lockup_av=s68"
        );
        // Never mixes contributor 1 with invalid contributor 0, never keeps untrusted image host.
        assert_eq!(cards[3].channel_id, "");
        assert_eq!(cards[3].channel_avatar, "");

        // 5) Watch page videoOwnerRenderer with avatarStack + attributedTitle + title.commandRuns
        let watch_next = json!({
            "contents": {"twoColumnWatchNextResults": {"results": {"results": {"contents": [
                {"videoPrimaryInfoRenderer": {"title": {"runs": [{"text": "Collab Watch"}]}}},
                {"videoSecondaryInfoRenderer": {"owner": {"videoOwnerRenderer": {
                    "attributedTitle": {"content": "Ban Kafila Music and Masoom Sharma"},
                    "avatarStack": {"avatarStackViewModel": {
                        "avatars": [{"avatarViewModel": {"image": {"sources": [
                            {"url": "https://yt3.ggpht.com/watch_av=s68", "width": 68, "height": 68}
                        ]}}}]
                    }},
                    "navigationEndpoint": dialog(
                        "Ban Kafila Music",
                        "UCx8wzY2UJ5S4zhmBom2Y7uw",
                        "https://yt3.ggpht.com/watch_dialog_av=s68",
                        true,
                    )
                }}}}
            ]}}}}
        });
        let details = parse_watch(&watch_next);
        assert_eq!(details.channel, "Ban Kafila Music and Masoom Sharma");
        assert_eq!(details.channel_id, "UCx8wzY2UJ5S4zhmBom2Y7uw");
        assert_eq!(details.channel_avatar, "https://yt3.ggpht.com/watch_av=s68");
    }
}
