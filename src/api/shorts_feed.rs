//! Dedicated Shorts discovery feed — InnerTube backend.
//!
//! Verified upstream mechanism (live-probed against `www.youtube.com` with
//! the WEB client on 2026-12-28, cross-checked against the YouTube.js client
//! contract; see `docs/SHORTS_FEED_BACKEND_HANDOFF.md`):
//!
//! 1. The WEB `guide` response carries a Shorts entry (icon `TAB_SHORTS_CAIRO`)
//!    whose `serviceEndpoint` is a **seedless** `reelWatchEndpoint`
//!    (`inputType: "REEL_WATCH_INPUT_TYPE_SEEDLESS"`,
//!    `sequenceProvider: "REEL_WATCH_SEQUENCE_PROVIDER_RPC"`,
//!    `updateKey: "SHORTS_SEEDLESS_ENDPOINT…"`). This is how youtube.com's own
//!    sidebar opens the Shorts feed without a selected video. The legacy
//!    `reel/reel_watch` endpoint is dead (404); `FEshorts` is **not** a valid
//!    `browse` target on WEB, MWEB or ANDROID (400 INVALID_ARGUMENT) and is
//!    never used.
//! 2. Posting that seedless endpoint to `reel/reel_item_watch` answers
//!    `status: "REEL_ITEM_WATCH_STATUS_SUCCEEDED"` with a `replacementEndpoint`
//!    (the first Short to enter the feed — a genuine `reelWatchEndpoint` with
//!    `videoId` and a portrait `thumbnail`) plus `sequenceContinuation` (the
//!    genuine sequence token for the feed).
//! 3. Posting `reel/reel_watch_sequence` with `sequenceParams = <token>` pages
//!    the feed: `entries` (each a `command.reelWatchEndpoint` with a real
//!    Shorts `videoId` and portrait thumbnail — roughly 8–10 per page) plus
//!    the next `continuationEndpoint.continuationCommand.token`
//!    (`request: "CONTINUATION_REQUEST_TYPE_REEL_WATCH_SEQUENCE"`).
//!
//! Nothing is fabricated: every token comes from an upstream response, the
//! initial request shape is upstream's own, and re-posting the same token
//! re-rolls recommendations (verified live), so callers must de-duplicate by
//! video id. Classification of a genuine Short is structural — an entry is a
//! Short because it arrives through the reel sequence provider carrying a
//! `reelWatchEndpoint` with a valid `videoId` — never a duration or
//! aspect-ratio heuristic.

use std::collections::HashSet;

use serde_json::{Value, json};

use super::innertube::InnerTubeSession;
use super::models::{VideoCard, is_video_id};
use crate::error::AppError;

/// The genuine upstream sequence request type that maps to the
/// `reel/reel_watch_sequence` endpoint.
const SEQUENCE_CONTINUATION_REQUEST: &str = "CONTINUATION_REQUEST_TYPE_REEL_WATCH_SEQUENCE";
/// Upstream seed status on a successful seedless reel item watch.
const REEL_ITEM_WATCH_SUCCEEDED: &str = "REEL_ITEM_WATCH_STATUS_SUCCEEDED";
/// Structural marker of the sidebar's seedless Shorts endpoint.
const SEEDLESS_INPUT_TYPE: &str = "REEL_WATCH_INPUT_TYPE_SEEDLESS";
/// Longest continuation token accepted from a response (defensive bound;
/// genuine tokens are a few hundred bytes).
const MAX_SEQUENCE_TOKEN_LEN: usize = 8 * 1024;

/// The seedless initial discovery answer: the first Short to enter the feed
/// (upstream's `replacementEndpoint`) plus the genuine sequence continuation
/// token (`None` when upstream provided none — an honest single-item feed).
#[derive(Debug, Clone, PartialEq)]
pub struct ShortsFeedSeed {
    pub first: VideoCard,
    pub continuation: Option<String>,
}

/// One page of the Shorts feed: the ordered Short cards of that page plus the
/// genuine upstream continuation token for the next page (`None` = the feed
/// is exhausted). The token is upstream-provided only; it is never fabricated.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ShortsFeedPage {
    pub cards: Vec<VideoCard>,
    pub continuation: Option<String>,
}

/// Extracts the seedless reel watch request from a WEB `guide` response (the
/// sidebar's own Shorts entry). Only a genuine seedless endpoint is accepted
/// — the guide entry whose `serviceEndpoint.reelWatchEndpoint.inputType` is
/// `REEL_WATCH_INPUT_TYPE_SEEDLESS`. Returns the ready-to-post request body
/// (the endpoint's own fields, nothing invented) or `None` when the guide
/// carries no seedless Shorts entry (honest unavailable; no fabricated shape).
fn seedless_reel_request(guide: &Value) -> Option<Value> {
    let mut found: Option<&Value> = None;
    walk_guide_entries(guide, &mut found);
    let endpoint = found?;
    let mut body = json!({});
    for key in [
        "playerParams",
        "params",
        "sequenceProvider",
        "inputType",
        "updateKey",
        "loggingContext",
        "ustreamerConfig",
    ] {
        if let Some(v) = endpoint.get(key) {
            body[key] = v.clone();
        }
    }
    Some(body)
}

/// Walks a guide response collecting the first seedless reel watch endpoint.
fn walk_guide_entries<'a>(value: &'a Value, found: &mut Option<&'a Value>) {
    if found.is_some() {
        return;
    }
    match value {
        Value::Object(map) => {
            if let Some(entry) = map.get("guideEntryRenderer")
                && let Some(endpoint) =
                    entry
                        .pointer("/serviceEndpoint/reelWatchEndpoint")
                        .filter(|ep| {
                            ep.get("inputType")
                                .and_then(Value::as_str)
                                .is_some_and(|t| t == SEEDLESS_INPUT_TYPE)
                        })
            {
                *found = Some(endpoint);
                return;
            }
            for child in map.values() {
                walk_guide_entries(child, found);
            }
        }
        Value::Array(items) => {
            for child in items {
                walk_guide_entries(child, found);
            }
        }
        _ => {}
    }
}

/// Builds a Short video card from a reel watch endpoint (`replacementEndpoint`
/// or a sequence `entries[]` command). Classification is structural: the
/// endpoint itself carries the Shorts `videoId`. Title/channel meta are not
/// part of the sequence payload upstream and stay empty (never fabricated).
fn shorts_entry_card(endpoint: &Value) -> Option<VideoCard> {
    let id = endpoint
        .pointer("/videoId")
        .and_then(Value::as_str)
        .filter(|id| is_video_id(id))?;
    let thumbnail_url = super::browse_parse::pick_shorts_thumbnail(
        endpoint
            .pointer("/thumbnail/thumbnails")
            .and_then(Value::as_array),
        id,
    );
    Some(VideoCard {
        id: id.to_owned(),
        title: String::new(),
        channel: String::new(),
        channel_id: String::new(),
        channel_avatar: String::new(),
        meta: String::new(),
        duration: String::new(),
        thumbnail_url,
        is_short: true,
        is_live: false,
        is_upcoming: false,
        unavailable: false,
        set_video_id: None,
    })
}

/// Parses the `reel/reel_item_watch` seedless answer: `replacementEndpoint`
/// (the first Short) plus `sequenceContinuation`. Honest failures: a non-
/// successful `status`, a missing/unusable replacement endpoint or an absent
/// continuation all surface as errors or `None` — never a fabricated entry.
fn parse_shorts_seed_response(resp: &Value) -> Result<ShortsFeedSeed, AppError> {
    if let Some(status) = resp.get("status").and_then(Value::as_str)
        && status != REEL_ITEM_WATCH_SUCCEEDED
    {
        return Err(AppError::Unavailable(format!(
            "the Shorts feed returned status {status}"
        )));
    }
    if let Some(error) = resp.get("error") {
        return Err(AppError::Unavailable(upstream_error_message(error)));
    }
    let first = resp
        .pointer("/replacementEndpoint/reelWatchEndpoint")
        .and_then(shorts_entry_card)
        .ok_or_else(|| {
            AppError::Unavailable("the Shorts feed did not provide a starting Short".into())
        })?;
    let continuation = resp
        .get("sequenceContinuation")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty() && t.len() <= MAX_SEQUENCE_TOKEN_LEN)
        .map(str::to_owned);
    Ok(ShortsFeedSeed {
        first,
        continuation,
    })
}

/// Parses one `reel/reel_watch_sequence` answer: ordered Short cards plus
/// the next continuation token. Entries without a valid `reelWatchEndpoint`
/// `videoId` are skipped (honest fallback — never guessed), duplicates within
/// the page are de-duplicated in first-seen order, and a continuation whose
/// `request` type is not `CONTINUATION_REQUEST_TYPE_REEL_WATCH_SEQUENCE` ends
/// the feed (following it through the sequence endpoint would be inventing a
/// contract), which surfaces as `None`.
fn parse_shorts_sequence_page(resp: &Value) -> Result<ShortsFeedPage, AppError> {
    if let Some(error) = resp.get("error") {
        return Err(AppError::Unavailable(upstream_error_message(error)));
    }
    let mut cards = Vec::new();
    let mut seen = HashSet::new();
    if let Some(entries) = resp.get("entries").and_then(Value::as_array) {
        for entry in entries {
            if let Some(card) = entry
                .pointer("/command/reelWatchEndpoint")
                .and_then(shorts_entry_card)
                && seen.insert(card.id.clone())
            {
                cards.push(card);
            }
        }
    }
    let continuation = resp
        .pointer("/continuationEndpoint/continuationCommand")
        .and_then(|cmd| {
            let request = cmd.get("request").and_then(Value::as_str);
            if request.is_some_and(|r| r != SEQUENCE_CONTINUATION_REQUEST) {
                // A foreign continuation request type cannot be followed
                // through the sequence endpoint — treat the feed as ended.
                return None;
            }
            cmd.get("token")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty() && t.len() <= MAX_SEQUENCE_TOKEN_LEN)
                .map(str::to_owned)
        });
    Ok(ShortsFeedPage {
        cards,
        continuation,
    })
}

/// Human-readable message from an upstream `{"error": …}` payload (defensive:
/// never leaks anything but the upstream text).
fn upstream_error_message(error: &Value) -> String {
    let detail = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("no message");
    format!("YouTube rejected the Shorts feed request: {detail}")
}

impl InnerTubeSession {
    /// Seedless initial Shorts discovery — no selected video required.
    ///
    /// Follows the exact youtube.com sidebar contract: read the seedless
    /// `reelWatchEndpoint` out of the `guide` response, post it to
    /// `reel/reel_item_watch`, and return the first Short plus the genuine
    /// sequence continuation. With `anonymous` the isolated anonymous request
    /// path is used (private sessions: no signed-in credentials, no cached
    /// visitor data); otherwise the normal client context applies (signed-in
    /// requests are authenticated, guests carry the configured content region).
    pub async fn fetch_shorts_feed_seed(
        &self,
        anonymous: bool,
    ) -> Result<ShortsFeedSeed, AppError> {
        let guide = if anonymous {
            self.post_web_anonymous("guide", json!({})).await?
        } else {
            self.post_web("guide", json!({})).await?
        };
        let body = seedless_reel_request(&guide).ok_or_else(|| {
            AppError::Unavailable("the Shorts feed is not offered by the guide right now".into())
        })?;
        let resp = if anonymous {
            self.post_web_anonymous("reel/reel_item_watch", body)
                .await?
        } else {
            self.post_web("reel/reel_item_watch", body).await?
        };
        parse_shorts_seed_response(&resp)
    }

    /// One continuation page of the Shorts feed, fetched with a genuine
    /// upstream sequence token (never a fabricated one). With `anonymous` the
    /// isolated anonymous request path is used (private sessions).
    pub async fn fetch_shorts_feed_page(
        &self,
        token: &str,
        anonymous: bool,
    ) -> Result<ShortsFeedPage, AppError> {
        let trimmed = token.trim();
        if trimmed.is_empty() || trimmed.len() > MAX_SEQUENCE_TOKEN_LEN {
            return Err(AppError::Parse("invalid Shorts feed token".into()));
        }
        let body = json!({"sequenceParams": trimmed});
        let resp = if anonymous {
            self.post_web_anonymous("reel/reel_watch_sequence", body)
                .await?
        } else {
            self.post_web("reel/reel_watch_sequence", body).await?
        };
        parse_shorts_sequence_page(&resp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live-captured shape of the WEB guide's seedless Shorts entry
    /// (2026-12-28; tracking ids shortened, structure exact).
    fn guide_response() -> Value {
        json!({
            "responseContext": {"visitorData": "Cgs…"},
            "items": [
                {"guideEntryRenderer": {
                    "icon": {"iconType": "TAB_HOME_CAIRO"},
                    "formattedTitle": {"simpleText": "Home"},
                    "serviceEndpoint": {"clickTrackingParams": "x", "commandMetadata": {}, "browseEndpoint": {"browseId": "FEwhat_to_watch"}}
                }},
                {"guideEntryRenderer": {
                    "icon": {"iconType": "TAB_SHORTS_CAIRO"},
                    "formattedTitle": {"simpleText": "Shorts"},
                    "accessibility": {"accessibilityData": {"label": "Shorts"}},
                    "serviceEndpoint": {
                        "clickTrackingParams": "y",
                        "commandMetadata": {"webCommandMetadata": {"url": "/shorts/", "webPageType": "WEB_PAGE_TYPE_SHORTS", "rootVe": 37414}},
                        "reelWatchEndpoint": {
                            "playerParams": "8AEBuAQPkAcC",
                            "overlay": {"reelPlayerOverlayRenderer": {"style": "REEL_PLAYER_OVERLAY_STYLE_SHORTS"}},
                            "params": "CA8%3D",
                            "sequenceProvider": "REEL_WATCH_SEQUENCE_PROVIDER_RPC",
                            "inputType": "REEL_WATCH_INPUT_TYPE_SEEDLESS",
                            "updateKey": "EhhTSE9SVFNfU0VFRExFU1NfRU5EUE9JTlQg5gEoAQ%3D%3D",
                            "loggingContext": {
                                "vssLoggingContext": {"serializedContextData": "CgIIDA%3D%3D"},
                                "qoeLoggingContext": {"serializedContextData": "CgIIDA%3D%3D"}
                            },
                            "ustreamerConfig": "CAw="
                        }
                    },
                    "isPrimary": true
                }},
                {"guideEntryRenderer": {
                    "icon": {"iconType": "TAB_SUBSCRIPTIONS_CAIRO"},
                    "formattedTitle": {"simpleText": "Subscriptions"},
                    "serviceEndpoint": {"commandMetadata": {}, "browseEndpoint": {"browseId": "FEsubscriptions"}}
                }}
            ]
        })
    }

    /// Live-captured shape of the seedless `reel/reel_item_watch` answer
    /// (2026-12-28; only the fields the parser reads are kept exact).
    fn seed_response() -> Value {
        json!({
            "responseContext": {"visitorData": "Cgs…"},
            "overlay": {"reelPlayerOverlayRenderer": {"style": "REEL_PLAYER_OVERLAY_STYLE_SHORTS"}},
            "playerResponse": {"playabilityStatus": {"status": "OK"}},
            "status": "REEL_ITEM_WATCH_STATUS_SUCCEEDED",
            "trackingParams": "z",
            "replacementEndpoint": {
                "clickTrackingParams": "w",
                "commandMetadata": {"webCommandMetadata": {"url": "/shorts/82CdUcXW9XE", "webPageType": "WEB_PAGE_TYPE_SHORTS", "rootVe": 37414}},
                "reelWatchEndpoint": {
                    "videoId": "82CdUcXW9XE",
                    "playerParams": "8AEByAMTuAQPogYV",
                    "thumbnail": {
                        "thumbnails": [{"url": "https://i.ytimg.com/vi/82CdUcXW9XE/frame0.jpg", "width": 1080, "height": 1920}],
                        "isOriginalAspectRatio": true
                    },
                    "params": "CA8wAroB",
                    "loggingContext": {"vssLoggingContext": {"serializedContextData": "CgIIDA%3D%3D"}},
                    "ustreamerConfig": "CAw="
                }
            },
            "sequenceContinuation": "GmYKCzgyQ2RVY1hXOVhFGAAgAUJTCAAQIBo18gYy",
            "frameworkUpdates": {}
        })
    }

    /// Live-captured shape of one `reel/reel_watch_sequence` page
    /// (2026-12-28; one seed entry shown, fields exact, tokens shortened).
    fn sequence_page(entries: Vec<Value>, token: &str) -> Value {
        json!({
            "responseContext": {"visitorData": "Cgs…"},
            "entries": entries,
            "trackingParams": "t",
            "continuationEndpoint": {
                "clickTrackingParams": "c",
                "continuationCommand": {
                    "token": token,
                    "request": "CONTINUATION_REQUEST_TYPE_REEL_WATCH_SEQUENCE"
                }
            }
        })
    }

    fn sequence_entry(video_id: &str) -> Value {
        json!({
            "command": {
                "clickTrackingParams": "e",
                "commandMetadata": {"webCommandMetadata": {"url": format!("/shorts/{video_id}"), "webPageType": "WEB_PAGE_TYPE_SHORTS", "rootVe": 37414}},
                "reelWatchEndpoint": {
                    "videoId": video_id,
                    "playerParams": "8AEByAMTugUG",
                    "thumbnail": {
                        "thumbnails": [{"url": format!("https://i.ytimg.com/vi/{video_id}/frame0.jpg"), "width": 1080, "height": 1920}],
                        "isOriginalAspectRatio": true
                    },
                    "params": "CAUaEwi",
                    "inputType": "REEL_WATCH_INPUT_TYPE_SEEDLESS_SEQUENCE",
                    "loggingContext": {"vssLoggingContext": {"serializedContextData": "CgIIDA%3D%3D"}},
                    "ustreamerConfig": "CAwqCAoGEgJlbhgE"
                }
            }
        })
    }

    #[test]
    fn guide_yields_the_seedless_shorts_request_with_upstream_fields_only() {
        let body = seedless_reel_request(&guide_response()).expect("seedless request");
        assert_eq!(body["inputType"], "REEL_WATCH_INPUT_TYPE_SEEDLESS");
        assert_eq!(body["params"], "CA8%3D");
        assert_eq!(body["sequenceProvider"], "REEL_WATCH_SEQUENCE_PROVIDER_RPC");
        assert_eq!(body["playerParams"], "8AEBuAQPkAcC");
        assert_eq!(
            body["updateKey"],
            "EhhTSE9SVFNfU0VFRExFU1NfRU5EUE9JTlQg5gEoAQ%3D%3D"
        );
        assert_eq!(body["ustreamerConfig"], "CAw=");
        assert!(
            body.get("overlay").is_none(),
            "display-only overlay is not a request field"
        );
    }

    #[test]
    fn guide_without_seedless_entry_is_honestly_unavailable() {
        assert!(seedless_reel_request(&json!({"items": []})).is_none());
        // A non-seedless (seeded) reel endpoint must not be used for discovery.
        let seeded = json!({"guideEntryRenderer": {"serviceEndpoint": {"reelWatchEndpoint": {
            "videoId": "aTkfP1fFLV8", "inputType": "REEL_WATCH_INPUT_TYPE_UNKNOWN"
        }}}});
        assert!(seedless_reel_request(&seeded).is_none());
    }

    #[test]
    fn seed_response_parses_first_short_and_sequence_continuation() {
        let seed = parse_shorts_seed_response(&seed_response()).expect("seed");
        assert_eq!(seed.first.id, "82CdUcXW9XE");
        assert!(seed.first.is_short);
        assert_eq!(
            seed.first.thumbnail_url,
            "https://i.ytimg.com/vi/82CdUcXW9XE/frame0.jpg"
        );
        assert_eq!(
            seed.continuation.as_deref(),
            Some("GmYKCzgyQ2RVY1hXOVhFGAAgAUJTCAAQIBo18gYy")
        );
        // Sequence entries carry no title upstream — the field stays empty,
        // never invented.
        assert_eq!(seed.first.title, "");
    }

    #[test]
    fn seed_response_without_replacement_endpoint_fails_honestly() {
        let err = parse_shorts_seed_response(&json!({
            "status": "REEL_ITEM_WATCH_STATUS_SUCCEEDED"
        }))
        .expect_err("missing replacement endpoint");
        assert!(matches!(err, AppError::Unavailable(_)));
        let err = parse_shorts_seed_response(&json!({
            "status": "REEL_ITEM_WATCH_STATUS_FAILED"
        }))
        .expect_err("failed status");
        assert!(matches!(err, AppError::Unavailable(_)));
    }

    #[test]
    fn sequence_page_preserves_order_and_dedups_within_page() {
        let page = parse_shorts_sequence_page(&sequence_page(
            vec![
                sequence_entry("crjD5zN2tzg"),
                sequence_entry("crjD5zN2tzg"), // duplicate within the page
                json!({"command": {"watchEndpoint": {"videoId": "notAShortViaWatch"}}}), // not a reel endpoint
                sequence_entry("9fOzf3-Fj4E"),
                json!({"command": {"reelWatchEndpoint": {"videoId": "short"}}}), // invalid video id
            ],
            "next-token",
        ))
        .expect("page");
        let ids: Vec<&str> = page.cards.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["crjD5zN2tzg", "9fOzf3-Fj4E"]);
        assert!(page.cards.iter().all(|c| c.is_short));
        assert_eq!(page.continuation.as_deref(), Some("next-token"));
    }

    #[test]
    fn sequence_page_without_continuation_is_exhausted() {
        let page = parse_shorts_sequence_page(&json!({
            "entries": [sequence_entry("UwZUcEmMWxs")]
        }))
        .expect("page");
        assert_eq!(page.cards.len(), 1);
        assert_eq!(page.continuation, None);
    }

    #[test]
    fn sequence_page_empty_entries_with_token_is_honest() {
        let page = parse_shorts_sequence_page(&sequence_page(vec![], "token-only")).expect("page");
        assert!(page.cards.is_empty());
        // An upstream token-only page keeps its genuine token — the caller
        // decides whether to follow it (loop bounds live there).
        assert_eq!(page.continuation.as_deref(), Some("token-only"));
    }

    #[test]
    fn sequence_page_error_payload_is_an_error_never_an_empty_feed() {
        let err = parse_shorts_sequence_page(&json!({
            "error": {"code": 400, "message": "Request contains an invalid argument.", "status": "INVALID_ARGUMENT"}
        }))
        .expect_err("error payload");
        match err {
            AppError::Unavailable(msg) => {
                assert!(msg.contains("invalid argument"), "{msg}");
            }
            other => panic!("expected Unavailable, got {other:?}"),
        }
    }

    #[test]
    fn foreign_continuation_request_type_ends_the_feed() {
        let page = parse_shorts_sequence_page(&json!({
            "entries": [sequence_entry("jl32LLeAunc")],
            "continuationEndpoint": {"continuationCommand": {
                "token": "watch-next-token",
                "request": "CONTINUATION_REQUEST_TYPE_WATCH_NEXT"
            }}
        }))
        .expect("page");
        assert_eq!(page.cards.len(), 1);
        assert_eq!(
            page.continuation, None,
            "a watch-next token must not be followed through the sequence endpoint"
        );
    }

    #[test]
    fn shorts_classification_is_structural_never_duration_based() {
        // A short-duration watch video never parses as a Short: it carries no
        // reel watch endpoint.
        let watch_only =
            json!({"command": {"watchEndpoint": {"videoId": "aaaaaaaaaaa", "lengthSeconds": 30}}});
        let page = parse_shorts_sequence_page(&sequence_page(vec![watch_only], "t")).expect("page");
        assert!(page.cards.is_empty());
        // And the reel endpoint's card is a Short regardless of any duration.
        let page =
            parse_shorts_sequence_page(&sequence_page(vec![sequence_entry("bbbbbbbbbbb")], "t"))
                .expect("page");
        assert!(page.cards[0].is_short && page.cards[0].duration.is_empty());
    }

    #[test]
    fn thumbnail_falls_back_to_the_shorts_placeholder_when_upstream_omits_it() {
        let no_thumb = json!({
            "entries": [json!({"command": {"reelWatchEndpoint": {"videoId": "ccccccccccc"}}})],
            "continuationEndpoint": {"continuationCommand": {"token": "t", "request": "CONTINUATION_REQUEST_TYPE_REEL_WATCH_SEQUENCE"}}
        });
        let page = parse_shorts_sequence_page(&no_thumb).expect("page");
        assert_eq!(
            page.cards[0].thumbnail_url,
            "https://i.ytimg.com/vi/ccccccccccc/oardefault.jpg"
        );
    }
}
