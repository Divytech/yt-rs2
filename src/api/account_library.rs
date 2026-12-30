//! Google account library — Playlists & Liked videos (InnerTube backend).
//!
//! Verified upstream endpoint contracts (live-probed against
//! `www.youtube.com` with the WEB client on 2026-12-29, cross-checked against
//! the maintained YouTube.js client; see
//! `docs/ACCOUNT_LIBRARY_BACKEND_HANDOFF.md`):
//!
//! 1. **Account Playlists** — `browse` with `browseId: "FEplaylist_aggregation"`.
//!    This is the target youtube.com's own `/feed/playlists` URL resolves to
//!    through `navigation/resolve_url` (`WEB_PAGE_TYPE_BROWSE`, rootVe `6827`),
//!    and the same browseId the maintained YouTube.js client's `getPlaylists()`
//!    uses. Anonymous requests are answered `401 UNAUTHENTICATED` ("Request is
//!    missing required authentication credential") — a valid target that
//!    genuinely requires the signed-in session. (`FEmy_playlists` is NOT a
//!    valid target — `400 INVALID_ARGUMENT`, verified live — and is never
//!    used.)
//! 2. **Liked videos** — `browse` with `browseId: "VLLL"`: the playlist form of
//!    the account's Liked-videos playlist id `LL`, exactly the youtube.com
//!    `/playlist?list=LL` URL resolves to and the same `VL` playlist family as
//!    the live-verified `VLWL` (Watch Later) target this codebase already uses.
//!    Anonymous requests answer an honest ERROR alert ("The playlist does not
//!    exist.") with `logged_in: "0"` — a per-account playlist only exists for
//!    the signed-in session.
//! 3. **Pagination** for both pages is the standard browse continuation
//!    (`{"continuation": <genuine upstream token>}` — never a fabricated one),
//!    answered through `onResponseReceivedActions[].appendContinuationItemsAction
//!    .continuationItems`; a terminal response that carries no new token ends
//!    pagination cleanly (the same WIN-FP2-001 lesson the playlist-detail
//!    pages already implement).
//!
//! The response payloads reuse the playlist infrastructure the rest of the app
//! already parses with: the account playlists page is walked by the same typed
//! mixed-content walk (`collect_feed_entries` — `playlistRenderer` /
//! `gridPlaylistRenderer` / `compactPlaylistRenderer` and
//! `lockupViewModel` PLAYLIST/MIX lockups, in upstream order), and the liked
//! page is a playlist page (`playlistVideoListRenderer` items through the
//! existing `parse_playlist_cards` walk, preserving upstream order and
//! legitimate repeated entries). Shorts classification stays structural —
//! `playlistVideoRenderer.navigationEndpoint.reelWatchEndpoint` — never a
//! duration or aspect-ratio heuristic. Nothing is persisted to disk and no
//! guest/public cache is ever involved.

use std::collections::HashSet;

use serde_json::{Value, json};

use super::discovery::{
    DiscoveryLink, FeedEntry, continuation_token, find_playlist_items_container,
};
use super::innertube::InnerTubeSession;
use super::models::VideoCard;
use crate::error::AppError;

/// The account's playlists page (`FEplaylist_aggregation`) — verified live via
/// `navigation/resolve_url` for youtube.com's own `/feed/playlists` URL and
/// cross-checked against YouTube.js `getPlaylists()`.
pub(crate) const ACCOUNT_PLAYLISTS_BROWSE_ID: &str = "FEplaylist_aggregation";
/// The Liked-videos playlist browse form (`VL` + `LL`) — verified live via
/// `navigation/resolve_url` for youtube.com's `/playlist?list=LL` URL; the same
/// family as the live-verified `VLWL` Watch Later target.
pub(crate) const LIKED_VIDEOS_BROWSE_ID: &str = "VLLL";
/// Longest continuation token accepted from a response (defensive bound;
/// genuine tokens are a few hundred bytes).
const MAX_CONTINUATION_TOKEN_LEN: usize = 8 * 1024;

/// One playlist-family entry of the account's playlists list: the typed
/// discovery link (title / target / owner / video count / thumbnail —
/// genuine parsed upstream metadata, nothing invented) plus the structural
/// Mix classification (`RD…` ids and the radio / MIX lockup families).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PlaylistEntry {
    pub link: DiscoveryLink,
    pub is_mix: bool,
}

impl PlaylistEntry {
    /// The entry's advertised item count parsed from its genuine upstream
    /// count text ("12 videos" / "1,234 videos"), when that text carries a
    /// plain number. This is the authoritative per-playlist total the
    /// aggregation list publishes — the convergence refresh after a confirmed
    /// add/remove waits for this value to reflect the mutation (never a
    /// locally fabricated count).
    pub fn advertised_count(&self) -> Option<usize> {
        super::discovery::parse_count_text_of(&self.link.video_count)
    }
}

/// One page of the account's playlists: the ordered playlist-family entries
/// plus the genuine upstream continuation token for the next page (`None` =
/// the list is exhausted). The token is upstream-provided only; it is never
/// fabricated.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct AccountPlaylistsPage {
    pub playlists: Vec<PlaylistEntry>,
    pub continuation: Option<String>,
}

impl AccountPlaylistsPage {
    /// True when this page contains `playlist_id` as a parsed playlist target
    /// (identity match only — never a title or locally fabricated entry).
    pub fn contains_playlist(&self, playlist_id: &str) -> bool {
        self.playlists.iter().any(|entry| {
            matches!(
                &entry.link.target,
                super::RemoteTarget::Playlist(id) if id == playlist_id
            )
        })
    }
}

/// One page of the account's Liked videos: the ordered video cards (genuine
/// upstream metadata, structural Shorts flags, legitimate repeated entries
/// preserved) plus the genuine continuation token for the next page.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct AccountLikedPage {
    pub cards: Vec<VideoCard>,
    pub continuation: Option<String>,
}

/// Scopes a browse response to its selected tab content when the response uses
/// the `twoColumnBrowseResultsRenderer` tab layout (the account library pages
/// do); otherwise the whole response is the content.
fn selected_browse_content(response: &Value) -> &Value {
    response
        .pointer("/contents/twoColumnBrowseResultsRenderer/tabs")
        .and_then(Value::as_array)
        .and_then(|tabs| {
            tabs.iter().find_map(|tab| {
                let tab = &tab["tabRenderer"];
                (tab["selected"].as_bool() == Some(true))
                    .then(|| tab.get("content"))
                    .flatten()
            })
        })
        .unwrap_or(response)
}

/// A human-readable message from an upstream `{"error": …}` payload (defensive:
/// never leaks anything but the upstream text).
fn upstream_error_message(error: &Value) -> String {
    let detail = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("no message");
    format!("YouTube rejected the account library request: {detail}")
}

/// True when the response carries an upstream ERROR alert (`alerts[]
/// .alertRenderer.type == "ERROR"`) — the signed-out shape the per-account
/// playlist pages answer with.
fn error_alert(response: &Value) -> Option<String> {
    response
        .get("alerts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|alert| {
            let renderer = &alert["alertRenderer"];
            let text: String = renderer
                .get("text")
                .and_then(|t| {
                    t.get("simpleText")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .or_else(|| {
                            t.get("runs").and_then(Value::as_array).map(|runs| {
                                runs.iter()
                                    .filter_map(|r| r.get("text").and_then(Value::as_str))
                                    .collect::<Vec<_>>()
                                    .join("")
                            })
                        })
                })
                .unwrap_or_default();
            (renderer.get("type").and_then(Value::as_str) == Some("ERROR") && !text.is_empty())
                .then_some(text)
        })
        .next()
}

/// Extracts playlist-family entries from already-scoped page content using the
/// app's single typed document-order walk (`collect_feed_entries`): user
/// playlists, mixes and PLAYLIST/MIX lockups keep their genuine parsed
/// metadata and upstream order; other content types on the page are skipped
/// honestly (this destination is the playlists list).
fn playlist_family_entries(content: &Value) -> Vec<PlaylistEntry> {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    super::discovery::collect_feed_entries(content, &mut entries, &mut seen);
    entries
        .into_iter()
        .filter_map(|entry| match entry {
            FeedEntry::Playlist(link) => Some(PlaylistEntry {
                link,
                is_mix: false,
            }),
            FeedEntry::Mix(link) => Some(PlaylistEntry { link, is_mix: true }),
            _ => None,
        })
        .collect()
}

/// Parses the account playlists page (`FEplaylist_aggregation` response):
/// ordered playlist-family entries plus the genuine continuation token. A
/// page that carries neither playlists nor a token while the response was not
/// answered logged-in is a credential problem, not an empty account — it
/// surfaces as an honest auth error instead of a fabricated empty list.
pub(crate) fn parse_account_playlists_page(
    response: &Value,
) -> Result<AccountPlaylistsPage, AppError> {
    if let Some(error) = response.get("error") {
        return Err(AppError::Unavailable(upstream_error_message(error)));
    }
    if let Some(alert) = error_alert(response) {
        return Err(AppError::Unavailable(format!(
            "YouTube answered the account playlists request with: {alert}"
        )));
    }
    let content = selected_browse_content(response);
    let playlists = playlist_family_entries(content);
    let continuation = continuation_token(content).filter(|t| valid_token(t));
    if playlists.is_empty() && continuation.is_none() {
        // No playlists parsed at all. Genuine empty accounts answer logged-in
        // (the request was credentialed); a signed-out answer must never look
        // like "this account has no playlists".
        if !super::account_subs::response_logged_in(response) {
            return Err(AppError::Auth(
                "The account playlists request was answered signed out.".into(),
            ));
        }
    }
    Ok(AccountPlaylistsPage {
        playlists,
        continuation,
    })
}

/// Parses an account-playlists continuation response
/// (`onResponseReceivedActions[].appendContinuationItemsAction`).
pub(crate) fn parse_account_playlists_continuation(
    response: &Value,
) -> Result<AccountPlaylistsPage, AppError> {
    parse_continuation_items(response).map(|items| {
        let playlists = playlist_family_entries(&Value::Array(items));
        AccountPlaylistsPage {
            playlists,
            continuation: continuation_token(response).filter(|t| valid_token(t)),
        }
    })
}

/// Parses the account Liked-videos page (`VLLL` response): the ordered video
/// cards from the playlist items container (the same WIN-FP2-001-scoped
/// `playlistVideoListRenderer` walk the playlist-detail pages use — upstream
/// order and legitimate repeated entries preserved, unavailable entries kept
/// as honest placeholders) plus the genuine continuation token.
pub(crate) fn parse_account_liked_page(response: &Value) -> Result<AccountLikedPage, AppError> {
    if let Some(error) = response.get("error") {
        return Err(AppError::Unavailable(upstream_error_message(error)));
    }
    if let Some(alert) = error_alert(response) {
        return Err(AppError::Unavailable(format!(
            "YouTube answered the Liked videos request with: {alert}"
        )));
    }
    let content = selected_browse_content(response);
    let scope = find_playlist_items_container(content).unwrap_or(content);
    let cards =
        super::browse_parse::parse_playlist_cards(scope, super::discovery::MAX_BROWSE_ITEMS);
    let continuation = continuation_token(scope).filter(|t| valid_token(t));
    if cards.is_empty()
        && continuation.is_none()
        && !super::account_subs::response_logged_in(response)
    {
        // The signed-out shape ("The playlist does not exist.") must surface
        // as an auth problem, never as an empty liked list.
        return Err(AppError::Auth(
            "The Liked videos request was answered signed out.".into(),
        ));
    }
    Ok(AccountLikedPage {
        cards,
        continuation,
    })
}

/// Parses a liked-videos continuation response.
pub(crate) fn parse_account_liked_continuation(
    response: &Value,
) -> Result<AccountLikedPage, AppError> {
    parse_continuation_items(response).map(|items| {
        let cards = super::browse_parse::parse_playlist_cards(
            &Value::Array(items),
            super::discovery::MAX_BROWSE_ITEMS,
        );
        AccountLikedPage {
            cards,
            continuation: continuation_token(response).filter(|t| valid_token(t)),
        }
    })
}

/// Merges the continuation item lists of an `onResponseReceivedActions` /
/// `onResponseReceivedEndpoints` / `onResponseReceivedCommands` answer. An
/// action array with no usable items is a clean terminal response (`Ok` with
/// an empty page — the caller ends pagination when no token follows).
fn parse_continuation_items(response: &Value) -> Result<Vec<Value>, AppError> {
    if let Some(error) = response.get("error") {
        return Err(AppError::Unavailable(upstream_error_message(error)));
    }
    if let Some(alert) = error_alert(response) {
        return Err(AppError::Unavailable(format!(
            "YouTube answered the account library request with: {alert}"
        )));
    }
    let mut merged_items = Vec::new();
    for key in [
        "onResponseReceivedActions",
        "onResponseReceivedEndpoints",
        "onResponseReceivedCommands",
    ] {
        for value in response[key].as_array().into_iter().flatten() {
            let items = value
                .pointer("/appendContinuationItemsAction/continuationItems")
                .or_else(|| value.pointer("/reloadContinuationItemsCommand/continuationItems"));
            if let Some(list) = items.and_then(Value::as_array) {
                merged_items.extend(list.iter().cloned());
            }
        }
    }
    Ok(merged_items)
}

/// A continuation token is only followed when upstream provided it, it is
/// non-empty and inside the defensive length bound.
fn valid_token(token: &str) -> bool {
    !token.is_empty() && token.len() <= MAX_CONTINUATION_TOKEN_LEN
}

fn require_signed_in(session: &InnerTubeSession) -> Result<(), AppError> {
    if session.account().is_none() {
        return Err(AppError::Auth(
            "Sign in with a Google account first for your playlists and liked videos.".into(),
        ));
    }
    Ok(())
}

impl InnerTubeSession {
    /// The signed-in account's playlists page (`FEplaylist_aggregation`,
    /// verified live — see the module docs). `Err(Auth)` when no account
    /// session is signed in.
    pub async fn fetch_account_playlists(&self) -> Result<AccountPlaylistsPage, AppError> {
        require_signed_in(self)?;
        let response = self
            .post_web_account("browse", json!({"browseId": ACCOUNT_PLAYLISTS_BROWSE_ID}))
            .await?;
        parse_account_playlists_page(&response)
    }

    /// The next page of the account's playlists, fetched with a genuine
    /// upstream continuation token (never a fabricated one).
    pub async fn fetch_account_playlists_continuation(
        &self,
        token: &str,
    ) -> Result<AccountPlaylistsPage, AppError> {
        require_signed_in(self)?;
        if !valid_token(token.trim()) {
            return Err(AppError::Parse("invalid account playlists token".into()));
        }
        let response = self
            .post_web_account("browse", json!({"continuation": token.trim()}))
            .await?;
        parse_account_playlists_continuation(&response)
    }

    /// The signed-in account's Liked-videos page (`VLLL`, verified live — see
    /// the module docs). `Err(Auth)` when no account session is signed in.
    pub async fn fetch_account_liked(&self) -> Result<AccountLikedPage, AppError> {
        require_signed_in(self)?;
        let response = self
            .post_web_account("browse", json!({"browseId": LIKED_VIDEOS_BROWSE_ID}))
            .await?;
        parse_account_liked_page(&response)
    }

    /// The next page of the account's Liked videos, fetched with a genuine
    /// upstream continuation token (never a fabricated one).
    pub async fn fetch_account_liked_continuation(
        &self,
        token: &str,
    ) -> Result<AccountLikedPage, AppError> {
        require_signed_in(self)?;
        if !valid_token(token.trim()) {
            return Err(AppError::Parse("invalid liked videos token".into()));
        }
        let response = self
            .post_web_account("browse", json!({"continuation": token.trim()}))
            .await?;
        parse_account_liked_continuation(&response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::links::is_playlist_id;
    use serde_json::json;

    fn logged_in_ctx(on: bool) -> Value {
        json!({
            "responseContext": {"serviceTrackingParams": [
                {"service": "CSI", "params": [
                    {"key": "logged_in", "value": if on { "1" } else { "0" }}
                ]}
            ]}
        })
    }

    /// A signed-in account playlists page in the two-column browse layout:
    /// one user playlist, one mix (radio renderer family) and one lockup
    /// playlist, in upstream order, plus a genuine continuation token.
    fn playlists_page() -> Value {
        let mut page = json!({
            "responseContext": {"serviceTrackingParams": [
                {"service": "CSI", "params": [{"key": "logged_in", "value": "1"}]}
            ]},
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [
                {"tabRenderer": {
                    "title": "Playlists",
                    "selected": true,
                    "content": {"richGridRenderer": {"contents": [
                        {"richItemRenderer": {"content": {
                            "playlistRenderer": {
                                "playlistId": "PLaaaaaaaaaaaaaaaaaaaa",
                                "title": {"simpleText": "My coding playlist"},
                                "thumbnail": {"thumbnails": [
                                    {"url": "https://i.ytimg.com/vi/aaaaaaaaaaa/hqdefault.jpg", "width": 360}
                                ]},
                                "videoCountShortText": {"simpleText": "12 videos"},
                                "shortBylineText": {"runs": [{"text": "Alice"}]}
                            }
                        }}},
                        {"richItemRenderer": {"content": {
                            "playlistRenderer": {
                                "playlistId": "RDcccccccccccccccccccccc",
                                "title": {"simpleText": "Mix – Lo-fi beats"},
                                "thumbnail": {"thumbnails": [
                                    {"url": "https://i.ytimg.com/vi/ccccccccccc/hqdefault.jpg", "width": 360}
                                ]},
                                "thumbnailText": {"runs": [{"text": "50 videos"}]}
                            }
                        }}},
                        {"richItemRenderer": {"content": {
                            "lockupViewModel": {
                                "contentId": "PLbbbbbbbbbbbbbbbbbbbb",
                                "contentType": "LOCKUP_CONTENT_TYPE_PLAYLIST",
                                "metadata": {"lockupMetadataViewModel": {
                                    "title": {"content": "Saved for later"}
                                }},
                                "contentImage": {"collectionThumbnailViewModel": {
                                    "primaryThumbnail": {"thumbnailViewModel": {"image": {"sources": [
                                        {"url": "https://i.ytimg.com/vi/bbbbbbbbbbb/hqdefault.jpg", "width": 360}
                                    ]}}}
                                }}
                            }
                        }}},
                        {"richItemRenderer": {"content": {
                            "videoRenderer": {
                                "videoId": "ddddddddddd",
                                "title": {"simpleText": "A stray video on the page"}
                            }
                        }}}
                    ]}}
                }}
            ]}},
            "continuation": {}
        });
        // Continuation token appended at the rich grid level (upstream shape).
        page["contents"]["twoColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]
            ["richGridRenderer"]["contents"]
            .as_array_mut()
            .unwrap()
            .push(json!({"continuationItemRenderer": {"continuationEndpoint": {
                "continuationCommand": {"token": "next-playlists-token", "request": "CONTINUATION_REQUEST_TYPE_BROWSE"}
            }}}));
        page
    }

    /// A signed-in liked-videos page in the playlist layout.
    fn liked_page() -> Value {
        json!({
            "responseContext": {"serviceTrackingParams": [
                {"service": "CSI", "params": [{"key": "logged_in", "value": "1"}]}
            ]},
            "header": {"playlistHeaderRenderer": {
                "title": {"simpleText": "Liked videos"},
                "numVideosText": {"runs": [{"text": "3 videos"}]}
            }},
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [
                {"tabRenderer": {
                    "title": "Liked videos",
                    "selected": true,
                    "content": {"playlistVideoListRenderer": {"contents": [
                        {"playlistVideoRenderer": {
                            "videoId": "aaaaaaaaaaa",
                            "title": {"simpleText": "Normal video"},
                            "shortBylineText": {"runs": [{"text": "Channel A"}]},
                            "lengthText": {"simpleText": "4:20"},
                            "thumbnail": {"thumbnails": [
                                {"url": "https://i.ytimg.com/vi/aaaaaaaaaaa/hqdefault.jpg", "width": 360}
                            ]}
                        }},
                        {"playlistVideoRenderer": {
                            "videoId": "bbbbbbbbbbb",
                            "title": {"simpleText": "A liked Short"},
                            "shortBylineText": {"runs": [{"text": "Channel B"}]},
                            "thumbnail": {"thumbnails": [
                                {"url": "https://i.ytimg.com/vi/bbbbbbbbbbb/oardefault.jpg", "width": 360}
                            ]},
                            "navigationEndpoint": {
                                "reelWatchEndpoint": {"videoId": "bbbbbbbbbbb"}
                            }
                        }},
                        {"playlistVideoRenderer": {
                            "videoId": "",
                            "title": {"simpleText": "[Deleted video]"}
                        }},
                        {"playlistVideoRenderer": {
                            "videoId": "ccccccccccc",
                            "title": {"simpleText": "Seen twice"},
                            "shortBylineText": {"runs": [{"text": "Channel C"}]}
                        }},
                        {"playlistVideoRenderer": {
                            "videoId": "ccccccccccc",
                            "title": {"simpleText": "Seen twice (legitimate repeat)"},
                            "shortBylineText": {"runs": [{"text": "Channel C"}]}
                        }},
                        {"continuationItemRenderer": {"continuationEndpoint": {
                            "continuationCommand": {"token": "liked-token-1", "request": "CONTINUATION_REQUEST_TYPE_BROWSE"}
                        }}}
                    ]}}
                }}
            ]}}
        })
    }

    fn liked_continuation(items: Vec<Value>, token: Option<&str>) -> Value {
        let mut page = json!({
            "onResponseReceivedActions": [
                {"appendContinuationItemsAction": {"continuationItems": items}}
            ]
        });
        if let Some(token) = token {
            page["onResponseReceivedActions"][0]["appendContinuationItemsAction"]
                ["continuationItems"]
                .as_array_mut()
                .unwrap()
                .push(json!({"continuationItemRenderer": {"continuationEndpoint": {
                    "continuationCommand": {"token": token, "request": "CONTINUATION_REQUEST_TYPE_BROWSE"}
                }}}));
        }
        page
    }

    fn liked_video(id: &str, title: &str) -> Value {
        json!({
            "playlistVideoRenderer": {
                "videoId": id,
                "title": {"simpleText": title},
                "shortBylineText": {"runs": [{"text": "Channel"}]}
            }
        })
    }

    #[test]
    fn playlists_page_parses_ordered_entries_with_genuine_metadata() {
        let page = parse_account_playlists_page(&playlists_page()).expect("page");
        assert_eq!(page.playlists.len(), 3);
        let first = &page.playlists[0];
        assert_eq!(first.link.title, "My coding playlist");
        assert_eq!(
            first.link.target,
            crate::api::RemoteTarget::Playlist("PLaaaaaaaaaaaaaaaaaaaa".into())
        );
        assert_eq!(first.link.owner, "Alice");
        assert_eq!(first.link.video_count, "12 videos");
        assert_eq!(
            first.link.thumb_url,
            "https://i.ytimg.com/vi/aaaaaaaaaaa/hqdefault.jpg"
        );
        assert!(!first.is_mix);
        // RD… ids classify structurally as mixes (never title-based).
        assert!(page.playlists[1].is_mix, "the RD… playlist is a mix");
        assert_eq!(page.playlists[1].link.title, "Mix – Lo-fi beats");
        // The lockup playlist keeps its parsed metadata.
        assert_eq!(page.playlists[2].link.title, "Saved for later");
        assert_eq!(
            page.playlists[2].link.target,
            crate::api::RemoteTarget::Playlist("PLbbbbbbbbbbbbbbbbbbbb".into())
        );
        assert_eq!(page.continuation.as_deref(), Some("next-playlists-token"));
    }

    #[test]
    fn playlist_entries_parse_their_advertised_counts_for_convergence() {
        let page = parse_account_playlists_page(&playlists_page()).expect("page");
        // The plain upstream count text ("12 videos") parses into the
        // authoritative per-playlist total the post-mutation convergence
        // waits for; formatted or empty texts stay unknown (no fabricated
        // match).
        assert_eq!(page.playlists[0].advertised_count(), Some(12));
        let mut formatted = page.playlists[0].clone();
        formatted.link.video_count = "1.2K videos".into();
        assert_eq!(formatted.advertised_count(), None);
        let mut empty = page.playlists[0].clone();
        empty.link.video_count = String::new();
        assert_eq!(empty.advertised_count(), None);
        let mut comma = page.playlists[0].clone();
        comma.link.video_count = "1,234 videos".into();
        assert_eq!(comma.advertised_count(), Some(1234));
    }

    #[test]
    fn playlists_page_skips_non_playlist_content_honestly() {
        // The stray videoRenderer on the aggregation page is not a playlist —
        // it must not appear in the playlists list (the video itself stays
        // untouched, simply not part of this destination).
        let page = parse_account_playlists_page(&playlists_page()).expect("page");
        assert!(
            page.playlists
                .iter()
                .all(|p| is_playlist_id(match &p.link.target {
                    crate::api::RemoteTarget::Playlist(id) => id.as_str(),
                    crate::api::RemoteTarget::Channel(_) => "",
                }))
        );
    }

    #[test]
    fn playlists_page_without_content_and_signed_out_is_an_auth_error() {
        // The anonymous 401 error payload surfaces as an honest error.
        let err = parse_account_playlists_page(&json!({
            "error": {"code": 401, "message": "Request is missing required authentication credential.", "status": "UNAUTHENTICATED"}
        }))
        .expect_err("must be an error");
        assert!(matches!(err, AppError::Unavailable(_)));

        // A response shape with no playlists answered signed-out is an auth
        // problem, never "this account has no playlists".
        let err = parse_account_playlists_page(&json!({
            "responseContext": logged_in_ctx(false)["responseContext"],
            "contents": {}
        }))
        .expect_err("must be an auth error");
        assert!(matches!(err, AppError::Auth(_)));
    }

    #[test]
    fn playlists_page_empty_answered_logged_in_is_an_honest_empty_list() {
        let page = parse_account_playlists_page(&json!({
            "responseContext": logged_in_ctx(true)["responseContext"],
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [
                {"tabRenderer": {"selected": true, "content": {"richGridRenderer": {"contents": []}}}}
            ]}}
        }))
        .expect("page");
        assert!(page.playlists.is_empty());
        assert_eq!(page.continuation, None);
    }

    #[test]
    fn playlists_error_alert_surfaces_the_upstream_text() {
        let err = parse_account_playlists_page(&json!({
            "responseContext": logged_in_ctx(false)["responseContext"],
            "alerts": [{"alertRenderer": {
                "type": "ERROR",
                "text": {"runs": [{"text": "The playlists could not be read."}]}
            }}]
        }))
        .expect_err("must be an error");
        match err {
            AppError::Unavailable(msg) => {
                assert!(msg.contains("The playlists could not be read."), "{msg}");
            }
            other => panic!("expected Unavailable, got {other:?}"),
        }
    }

    #[test]
    fn playlists_continuation_merges_items_and_keeps_the_token() {
        let page = parse_account_playlists_continuation(&json!({
            "onResponseReceivedActions": [
                {"appendContinuationItemsAction": {"continuationItems": [
                    {"richItemRenderer": {"content": {"playlistRenderer": {
                        "playlistId": "PLdddddddddddddddddddd",
                        "title": {"simpleText": "Next page playlist"}
                    }}}},
                    {"continuationItemRenderer": {"continuationEndpoint": {
                        "continuationCommand": {"token": "playlists-token-2", "request": "CONTINUATION_REQUEST_TYPE_BROWSE"}
                    }}}
                ]}}
            ]
        }))
        .expect("page");
        assert_eq!(page.playlists.len(), 1);
        assert_eq!(page.playlists[0].link.title, "Next page playlist");
        assert_eq!(page.continuation.as_deref(), Some("playlists-token-2"));
    }

    #[test]
    fn playlists_continuation_without_token_is_exhausted() {
        let page = parse_account_playlists_continuation(&json!({
            "onResponseReceivedActions": [
                {"appendContinuationItemsAction": {"continuationItems": [
                    {"richItemRenderer": {"content": {"playlistRenderer": {
                        "playlistId": "PLeeeeeeeeeeeeeeeeeeee",
                        "title": {"simpleText": "Last playlist"}
                    }}}}
                ]}}
            ]
        }))
        .expect("page");
        assert_eq!(page.playlists.len(), 1);
        assert_eq!(page.continuation, None);
    }

    #[test]
    fn liked_page_parses_cards_in_order_with_structural_shorts_flags() {
        let page = parse_account_liked_page(&liked_page()).expect("page");
        assert_eq!(page.cards.len(), 5);
        let first = &page.cards[0];
        assert_eq!(first.id, "aaaaaaaaaaa");
        assert_eq!(first.title, "Normal video");
        assert_eq!(first.channel, "Channel A");
        assert_eq!(first.duration, "4:20");
        assert!(
            !first.is_short,
            "a playlist item without a reelWatchEndpoint is a normal video"
        );
        // The liked Short is classified structurally by its navigation
        // endpoint — never by duration or aspect ratio.
        let short = &page.cards[1];
        assert_eq!(short.id, "bbbbbbbbbbb");
        assert!(short.is_short);
        // Unavailable entries stay as honest placeholders.
        assert!(page.cards[2].unavailable);
        // Legitimate repeated entries are preserved (never de-duplicated).
        assert_eq!(page.cards[3].id, "ccccccccccc");
        assert_eq!(page.cards[4].id, "ccccccccccc");
        assert_eq!(page.continuation.as_deref(), Some("liked-token-1"));
    }

    #[test]
    fn liked_page_signed_out_alert_is_an_auth_error_not_an_empty_list() {
        // Live-verified anonymous VLLL shape: ERROR alert "The playlist does
        // not exist." with logged_in = "0".
        let err = parse_account_liked_page(&json!({
            "responseContext": logged_in_ctx(false)["responseContext"],
            "alerts": [{"alertRenderer": {
                "type": "ERROR",
                "text": {"runs": [{"text": "The playlist does not exist."}]}
            }}]
        }))
        .expect_err("must be an error");
        match err {
            AppError::Unavailable(msg) => {
                assert!(msg.contains("The playlist does not exist."), "{msg}");
            }
            other => panic!("expected Unavailable, got {other:?}"),
        }
        // A quiet signed-out empty response is an auth problem too.
        let err = parse_account_liked_page(&json!({
            "responseContext": logged_in_ctx(false)["responseContext"],
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [
                {"tabRenderer": {"selected": true, "content": {}}}
            ]}}
        }))
        .expect_err("must be an auth error");
        assert!(matches!(err, AppError::Auth(_)));
    }

    #[test]
    fn liked_page_empty_answered_logged_in_is_an_honest_empty_list() {
        let page = parse_account_liked_page(&json!({
            "responseContext": logged_in_ctx(true)["responseContext"],
            "contents": {"twoColumnBrowseResultsRenderer": {"tabs": [
                {"tabRenderer": {"selected": true, "content": {
                    "playlistVideoListRenderer": {"contents": []}
                }}}
            ]}}
        }))
        .expect("page");
        assert!(page.cards.is_empty());
        assert_eq!(page.continuation, None);
    }

    #[test]
    fn liked_continuation_appends_cards_and_follows_only_genuine_tokens() {
        let page = parse_account_liked_continuation(&liked_continuation(
            vec![liked_video("ddddddddddd", "Page two video")],
            Some("liked-token-2"),
        ))
        .expect("page");
        assert_eq!(page.cards.len(), 1);
        assert_eq!(page.cards[0].id, "ddddddddddd");
        assert_eq!(page.continuation.as_deref(), Some("liked-token-2"));

        // Terminal page: no token — exhausted.
        let page = parse_account_liked_continuation(&liked_continuation(
            vec![liked_video("eeeeeeeeeee", "The last one")],
            None,
        ))
        .expect("page");
        assert_eq!(page.cards.len(), 1);
        assert_eq!(page.continuation, None);
    }

    #[test]
    fn liked_continuation_error_payload_is_an_error_never_an_empty_page() {
        let err = parse_account_liked_continuation(&json!({
            "error": {"code": 400, "message": "Request contains an invalid argument.", "status": "INVALID_ARGUMENT"}
        }))
        .expect_err("must be an error");
        match err {
            AppError::Unavailable(msg) => {
                assert!(msg.contains("invalid argument"), "{msg}");
            }
            other => panic!("expected Unavailable, got {other:?}"),
        }
    }

    #[test]
    fn token_validation_rejects_empty_and_oversized_tokens() {
        assert!(!valid_token(""));
        assert!(!valid_token(&"x".repeat(MAX_CONTINUATION_TOKEN_LEN + 1)));
        assert!(valid_token("a-genuine-token"));
    }

    #[test]
    fn browse_ids_are_the_live_verified_targets() {
        assert_eq!(ACCOUNT_PLAYLISTS_BROWSE_ID, "FEplaylist_aggregation");
        assert_eq!(LIKED_VIDEOS_BROWSE_ID, "VLLL");
    }
}
