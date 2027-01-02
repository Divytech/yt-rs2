//! FP4.6D: authenticated Google-account rating (like/dislike) parsing.
//!
//! Verified response structures (live probes from this sandbox, 2027-01-02,
//! anonymous WEB `next` — the same request shape the app's `post_web` uses):
//! - The watch (`next`) response's segmented like/dislike button carries the
//!   per-video rating entity at
//!   `videoPrimaryInfoRenderer.videoActions.menuRenderer.topLevelButtons[]
//!   .segmentedLikeDislikeButtonViewModel.likeButtonViewModel.likeButtonViewModel
//!   .likeStatusEntity` = `{ key, likeStatus }` — the exact field family the
//!   maintained YouTube.js `LikeButtonView` parser reads
//!   (`like_status_entity.key` / `like_status_entity.like_status`).
//! - The same entity ships as a `frameworkUpdates.entityBatchUpdate.mutations[]`
//!   payload (`payload.likeStatusEntity`) — kept as a fallback path.
//! - The genuine `likeStatus` vocabulary is `LIKE` / `DISLIKE` / `INDIFFERENT`
//!   (live-verified: the response's own `likeEndpoint.status` commands carry
//!   `LIKE` for the like action, `DISLIKE` for the dislike action and
//!   `INDIFFERENT` for removing a rating; an anonymous `next` answers
//!   `INDIFFERENT`).
//! - The entity key binds the entity to its video: it is the percent-encoded
//!   base64 of a protobuf frame whose field 1 is the 11-character video id
//!   (live-verified for regular videos and a Short: decoded key =
//!   `0x12 0x0b <videoId> …`).
//! - InnerTube responses self-declare whether they were answered logged-in
//!   via `responseContext.serviceTrackingParams[].params[]` entries
//!   `{ key: "logged_in", value: "0" | "1" }` (reused from `api::account_subs`).
//!
//! Only ratings from responses answered logged-in are accepted; anything else
//! maps to `None` (Unknown / unavailable) — never a fabricated value, and never
//! an anonymous `INDIFFERENT` mistaken for "the account holds no rating".

use serde_json::Value;

use super::account_subs::response_logged_in;
use super::models::{AccountRating, is_video_id};

/// The authenticated rating of the watch (`next`) response's own video, or
/// `None` (Unknown / unavailable). `Some(AccountRating::Unrated)` is the
/// response's explicit "this account holds no rating" (`INDIFFERENT`).
pub(crate) fn watch_rating(response: &Value) -> Option<AccountRating> {
    // An anonymous answer always carries INDIFFERENT next to
    // `logged_in: "0"` (live-verified) — it never speaks for the account.
    if !response_logged_in(response) {
        return None;
    }
    // The response self-describes the video it was answered for.
    let video_id = response
        .pointer("/currentVideoEndpoint/watchEndpoint/videoId")
        .and_then(Value::as_str)
        .filter(|id| is_video_id(id))?;

    // Primary: the like button's embedded per-video entity (this page's own
    // like button — the same structural slot the like-count title is parsed
    // from). The entity key must bind to the answered video.
    if let Some(buttons) = response
        .pointer("/contents/twoColumnWatchNextResults/results/results/contents")
        .and_then(Value::as_array)
    {
        for item in buttons {
            let Some(top_level) = item
                .pointer("/videoPrimaryInfoRenderer/videoActions/menuRenderer/topLevelButtons")
                .and_then(Value::as_array)
            else {
                continue;
            };
            for button in top_level {
                if let Some(entity) = button.pointer(
                    "/segmentedLikeDislikeButtonViewModel/likeButtonViewModel/likeButtonViewModel/likeStatusEntity",
                ) && let Some(status) = entity["likeStatus"].as_str()
                    && entity_key_binds_video(entity, video_id)
                    && let Some(rating) = like_status_rating(status)
                {
                    return Some(rating);
                }
            }
        }
    }

    // Fallback: the frameworkUpdates entity mutation of the same key shape.
    if let Some(mutations) = response
        .pointer("/frameworkUpdates/entityBatchUpdate/mutations")
        .and_then(Value::as_array)
    {
        for mutation in mutations {
            let entity = &mutation["payload"]["likeStatusEntity"];
            if entity.is_object()
                && let Some(status) = entity["likeStatus"].as_str()
                && entity_key_binds_video(entity, video_id)
                && let Some(rating) = like_status_rating(status)
            {
                return Some(rating);
            }
        }
    }
    None
}

/// The genuine `likeStatus` vocabulary (live-verified): any other value is an
/// unverified shape and yields Unknown rather than a guess.
fn like_status_rating(status: &str) -> Option<AccountRating> {
    match status {
        "LIKE" => Some(AccountRating::Liked),
        "DISLIKE" => Some(AccountRating::Disliked),
        "INDIFFERENT" => Some(AccountRating::Unrated),
        _ => None,
    }
}

/// Whether a `likeStatusEntity`'s `key` binds to `video_id`. Genuine keys are
/// percent-encoded base64 protobuf frames whose field 1 embeds the
/// 11-character video id (live-verified: `0x12 0x0b <videoId> …`); only the raw
/// bytes are inspected to confirm the binding — the rest of the frame is never
/// interpreted.
fn entity_key_binds_video(entity: &Value, video_id: &str) -> bool {
    match entity["key"].as_str() {
        Some(key) => decode_entity_key(key).is_some_and(|bytes| {
            bytes
                .windows(video_id.len())
                .any(|window| window == video_id.as_bytes())
        }),
        None => false,
    }
}

/// Decodes a `likeStatusEntity` key: percent-decoding (`%XX`) followed by a
/// tolerant base64 decode (standard and URL-safe alphabets both accepted; the
/// live keys are URL-shaped, e.g. `EgthcXotS0UtYnBLUSA-KAE%3D`). Returns the
/// raw bytes, or `None` for any malformed input.
fn decode_entity_key(key: &str) -> Option<Vec<u8>> {
    let hex_val = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let b64_val = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some(u32::from(c - b'A')),
            b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    };

    // Percent-decode into the actual base64 text.
    let raw = key.as_bytes();
    let mut text = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' {
            let hi = hex_val(*raw.get(i + 1)?)?;
            let lo = hex_val(*raw.get(i + 2)?)?;
            let decoded = (hi << 4) | lo;
            if b64_val(decoded).is_none() && decoded != b'=' {
                return None;
            }
            text.push(decoded);
            i += 3;
        } else {
            text.push(raw[i]);
            i += 1;
        }
    }

    // Tolerant streaming base64 decode; '=' padding terminates.
    let mut bytes = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for &c in &text {
        if c == b'=' {
            break;
        }
        if c.is_ascii_whitespace() {
            continue;
        }
        let value = b64_val(c)?;
        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push(((buffer >> bits) & 0xFF) as u8);
        }
    }
    Some(bytes)
}

/// Adjusts an exact-integer like-count text by `delta` (±1 from a confirmed
/// rating transition). Abbreviated or otherwise formatted texts ("1.2K",
/// "12M", empty, non-numeric) are returned unchanged — an exact count is
/// never fabricated from an abbreviated string.
pub(crate) fn adjust_like_count_text(count: &str, delta: i64) -> String {
    if delta == 0 {
        return count.to_owned();
    }
    let trimmed = count.trim();
    let plain = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let comma_grouped = |s: &str| {
        let parts: Vec<&str> = s.split(',').collect();
        parts.len() > 1
            && parts[0].len() <= 3
            && !parts[0].is_empty()
            && parts[0].bytes().all(|b| b.is_ascii_digit())
            && parts[1..]
                .iter()
                .all(|p| p.len() == 3 && p.bytes().all(|b| b.is_ascii_digit()))
    };
    let (digits, grouped) = if plain(trimmed) {
        (trimmed.to_owned(), false)
    } else if comma_grouped(trimmed) {
        (trimmed.replace(',', ""), true)
    } else {
        return count.to_owned();
    };
    let Ok(mut value) = digits.parse::<i64>() else {
        return count.to_owned();
    };
    value = (value + delta).max(0);
    if !grouped {
        return value.to_string();
    }
    // Re-format with the same thousands separators the text arrived with.
    let plain = value.to_string();
    let mut grouped_text = String::with_capacity(plain.len() + plain.len() / 3);
    for (idx, ch) in plain.chars().enumerate() {
        if idx > 0 && (plain.len() - idx) % 3 == 0 {
            grouped_text.push(',');
        }
        grouped_text.push(ch);
    }
    grouped_text
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const VID: &str = "aqz-KE-bpKQ";

    /// The live-verified entity key of `VID` (percent-encoded base64 of
    /// `0x12 0x0b aqz-KE-bpKQ 0x20 0x3e 0x28 0x01`).
    const VID_KEY: &str = "EgthcXotS0UtYnBLUSA-KAE%3D";

    fn logged_in_ctx(on: bool) -> Value {
        json!({
            "responseContext": {
                "serviceTrackingParams": [
                    {"service": "CSI", "params": [
                        {"key": "c", "value": "WEB"},
                        {"key": "logged_in", "value": if on { "1" } else { "0" }},
                    ]},
                ]
            }
        })
    }

    /// A watch response whose segmented like/dislike button carries the given
    /// embedded `likeStatusEntity` (the live-verified structural slot).
    fn watch_response(entity: Value) -> Value {
        json!({
            "responseContext": logged_in_ctx(true)["responseContext"],
            "currentVideoEndpoint": {"watchEndpoint": {"videoId": VID}},
            "contents": {
                "twoColumnWatchNextResults": {
                    "results": {"results": {"contents": [
                        {"videoPrimaryInfoRenderer": {
                            "title": {"runs": [{"text": "Film"}]},
                            "videoActions": {"menuRenderer": {"topLevelButtons": [
                                {"segmentedLikeDislikeButtonViewModel": {
                                    "likeButtonViewModel": {"likeButtonViewModel": {
                                        "likeStatusEntity": entity,
                                        "toggleButtonViewModel": {"toggleButtonViewModel": {
                                            "defaultButtonViewModel": {"buttonViewModel": {"title": "111K"}}
                                        }}
                                    }}
                                }}
                            ]}}
                        }},
                        {"videoSecondaryInfoRenderer": {"owner": {}}}
                    ]}}
                }
            }
        })
    }

    fn entity(key: &str, status: &str) -> Value {
        json!({"key": key, "likeStatus": status})
    }

    #[test]
    fn parses_liked_from_embedded_button_entity() {
        let response = watch_response(entity(VID_KEY, "LIKE"));
        assert_eq!(watch_rating(&response), Some(AccountRating::Liked));
    }

    #[test]
    fn parses_disliked_from_embedded_button_entity() {
        let response = watch_response(entity(VID_KEY, "DISLIKE"));
        assert_eq!(watch_rating(&response), Some(AccountRating::Disliked));
    }

    #[test]
    fn parses_explicitly_unrated_from_embedded_button_entity() {
        // The response's explicit "the account holds no rating".
        let response = watch_response(entity(VID_KEY, "INDIFFERENT"));
        assert_eq!(watch_rating(&response), Some(AccountRating::Unrated));
    }

    #[test]
    fn anonymous_answer_is_unknown_even_with_indifferent_entity() {
        // Live-verified: anonymous responses carry INDIFFERENT next to
        // logged_in "0" — an anonymous answer never speaks for the account.
        let mut response = watch_response(entity(VID_KEY, "INDIFFERENT"));
        response["responseContext"] = logged_in_ctx(false)["responseContext"].clone();
        assert_eq!(watch_rating(&response), None);
    }

    #[test]
    fn missing_entity_or_missing_login_is_unknown() {
        let mut response = watch_response(entity(VID_KEY, "LIKE"));
        response["contents"] = json!({});
        assert_eq!(watch_rating(&response), None);

        let response = logged_in_ctx(true);
        assert_eq!(watch_rating(&response), None);
    }

    #[test]
    fn unverified_like_status_value_is_unknown() {
        let response = watch_response(entity(VID_KEY, "SOMETHING_NEW"));
        assert_eq!(watch_rating(&response), None);
    }

    #[test]
    fn entity_key_bound_to_another_video_is_rejected() {
        // A well-formed entity about a different video must never leak onto
        // this watch page's rating state.
        let response = watch_response(entity("EgtkUXc0dzlXZ1hjUSA-KAE%3D", "LIKE"));
        assert_eq!(watch_rating(&response), None);
    }

    #[test]
    fn malformed_entity_key_is_rejected() {
        let response = watch_response(entity("!!not-base64!!", "LIKE"));
        assert_eq!(watch_rating(&response), None);
        let response = watch_response(entity("%%%%", "LIKE"));
        assert_eq!(watch_rating(&response), None);
    }

    #[test]
    fn missing_current_video_endpoint_is_unknown() {
        let mut response = watch_response(entity(VID_KEY, "LIKE"));
        response["currentVideoEndpoint"] = Value::Null;
        assert_eq!(watch_rating(&response), None);
    }

    /// The frameworkUpdates mutation of the same key shape is accepted when
    /// the embedded button carries no entity (the live fallback path).
    #[test]
    fn parses_from_framework_updates_fallback() {
        let mut response = watch_response(Value::Null);
        response["frameworkUpdates"] = json!({
            "entityBatchUpdate": {"mutations": [
                {"entityKey": "EgZ0b3BiYXI", "payload": {"topbarEntity": {}}},
                {"payload": {"likeStatusEntity": entity(VID_KEY, "DISLIKE")}},
                {"payload": {"likeStatusEntity": entity("EgtkUXc0dzlXZ1hjUSA-KAE%3D", "LIKE")}}
            ]}
        });
        assert_eq!(watch_rating(&response), Some(AccountRating::Disliked));
    }

    /// A Short's `next` response carries the identical structures
    /// (live-verified on `uisqNPOnl9Y`): the same parser must accept it.
    #[test]
    fn parses_short_watch_response() {
        const SHORT: &str = "uisqNPOnl9Y";
        const SHORT_KEY: &str = "Egt1aXNxTlBPbmw5WSA-KAE%3D";
        let response = json!({
            "responseContext": logged_in_ctx(true)["responseContext"],
            "currentVideoEndpoint": {"watchEndpoint": {"videoId": SHORT}},
            "contents": {
                "twoColumnWatchNextResults": {
                    "results": {"results": {"contents": [
                        {"videoPrimaryInfoRenderer": {
                            "videoActions": {"menuRenderer": {"topLevelButtons": [
                                {"segmentedLikeDislikeButtonViewModel": {
                                    "likeButtonViewModel": {"likeButtonViewModel": {
                                        "likeStatusEntity": entity(SHORT_KEY, "LIKE")
                                    }}
                                }}
                            ]}}
                        }}
                    ]}}
                }
            }
        });
        assert_eq!(watch_rating(&response), Some(AccountRating::Liked));
    }

    #[test]
    fn decodes_live_verified_entity_keys() {
        // Live-verified keys (2027-01-02 anonymous `next` probes): every one
        // decodes and embeds its video id.
        for (key, vid) in [
            ("EgthcXotS0UtYnBLUSA-KAE%3D", "aqz-KE-bpKQ"),
            ("EgtkUXc0dzlXZ1hjUSA-KAE%3D", "dQw4w9WgXcQ"),
            ("Egs1Q19IUFRKZzVlayA-KAE%3D", "5C_HPTJg5ek"),
            ("Egt1aXNxTlBPbmw5WSA-KAE%3D", "uisqNPOnl9Y"),
        ] {
            let bytes = decode_entity_key(key).expect("decodes");
            assert!(
                bytes.windows(vid.len()).any(|w| w == vid.as_bytes()),
                "{key} must embed {vid}"
            );
        }
        assert_eq!(
            decode_entity_key("EgthcXotS0UtYnBLUSA-KAE="),
            decode_entity_key("EgthcXotS0UtYnBLUSA-KAE%3D")
        );
        assert_eq!(decode_entity_key(""), Some(Vec::new()));
        assert_eq!(decode_entity_key("!!!"), None);
    }

    #[test]
    fn adjusts_exact_like_count_texts() {
        assert_eq!(adjust_like_count_text("1234", 1), "1235");
        assert_eq!(adjust_like_count_text("1234", -1), "1233");
        assert_eq!(adjust_like_count_text("1,234", 1), "1,235");
        assert_eq!(adjust_like_count_text("1,234", -1), "1,233");
        assert_eq!(adjust_like_count_text("0", -1), "0");
        assert_eq!(adjust_like_count_text("0", 1), "1");
        assert_eq!(adjust_like_count_text(" 42 ", 1), "43");
        assert_eq!(adjust_like_count_text("42", 0), "42");
    }

    #[test]
    fn abbreviated_like_count_texts_are_never_fabricated() {
        for abbreviated in ["1.2K", "12M", "1,2K", "K", "", "Liked by you", "1 234"] {
            assert_eq!(
                adjust_like_count_text(abbreviated, 1),
                abbreviated,
                "abbreviated texts stay unchanged"
            );
            assert_eq!(
                adjust_like_count_text(abbreviated, -1),
                abbreviated,
                "abbreviated texts stay unchanged"
            );
        }
        // Exact commas stay exact: never expanded into an abbreviated form.
        assert_eq!(adjust_like_count_text("9,999", 1), "10,000");
    }
}
