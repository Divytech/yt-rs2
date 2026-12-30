use std::time::Duration;

use reqwest::Url;
use serde_json::{Value, json};

use crate::error::AppError;

use super::browse_parse::text_of;
use super::innertube::read_bounded_json;
use super::links::{is_channel_id, is_playlist_id};
use super::media_parse::parse_sponsor_segments;
use super::models::{LiveChatMessage, SkipSegment, is_video_id};
use super::{InnerTubeSession, TIMEOUT};

/// The explicit privacy selections YouTube's own create-playlist dialog
/// offers (the genuine `privacyStatus` request values of the verified
/// `playlist/create` contract — `PUBLIC`, `UNLISTED`, `PRIVATE`).
///
/// `Public` and `Unlisted` are part of the frontend integration contract
/// (the create dialog's explicit selections) and are exercised by the
/// regression tests; `Private` is the safe default the app itself uses.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaylistPrivacy {
    Public,
    Unlisted,
    Private,
}

impl PlaylistPrivacy {
    /// The genuine upstream `privacyStatus` string of this selection.
    pub fn as_str(self) -> &'static str {
        match self {
            PlaylistPrivacy::Public => "PUBLIC",
            PlaylistPrivacy::Unlisted => "UNLISTED",
            PlaylistPrivacy::Private => "PRIVATE",
        }
    }
}

impl Default for PlaylistPrivacy {
    /// YouTube's own dialog defaults new playlists to private; the app keeps
    /// the same safe default.
    fn default() -> Self {
        PlaylistPrivacy::Private
    }
}

pub const SPONSOR_CATEGORIES: &[&str] = &[
    "sponsor",
    "selfpromo",
    "interaction",
    "intro",
    "outro",
    "preview",
    "music_offtopic",
    "filler",
];

const MAX_RYD_JSON: usize = 32 * 1024;
const MAX_DEARROW_JSON: usize = 64 * 1024;
const MAX_SPONSOR_JSON: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct RydVotes {
    pub likes: u64,
    pub dislikes: u64,
    pub rating: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeArrowInfo {
    pub title: Option<String>,
    pub votes: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountActionKind {
    Like,
    RemoveLike,
    Dislike,
    SubscribeChannel(String),
    UnsubscribeChannel(String),
    AddToPlaylist {
        playlist_id: String,
        video_id: String,
    },
    /// Create a Google-account playlist with an explicit title and a
    /// supported privacy selection (`playlist/create` — verified contract;
    /// see `docs/ACCOUNT_PLAYLIST_MANAGEMENT_HANDOFF.md`).
    CreateAccountPlaylist {
        title: String,
        privacy: PlaylistPrivacy,
    },
    /// Remove one specific playlist entry from a Google-account playlist
    /// (`browse/edit_playlist` `ACTION_REMOVE_VIDEO` keyed by the genuine
    /// per-occurrence `setVideoId` parsed from the playlist detail page —
    /// other occurrences of the same video stay untouched).
    RemoveFromAccountPlaylist {
        playlist_id: String,
        set_video_id: String,
    },
    /// Rename a Google-account playlist (`browse/edit_playlist`
    /// `ACTION_SET_PLAYLIST_NAME` — the verified contract shared by the
    /// maintained YouTube.js client's `PlaylistManager.setName` and the
    /// reference implementation's `edit_playlist`). Only an authorized,
    /// editable playlist may be renamed; upstream stays the authority and
    /// the app refuses system families locally without a request.
    RenameAccountPlaylist {
        playlist_id: String,
        title: String,
    },
    /// Delete a Google-account playlist (`playlist/delete` with
    /// `{"playlistId": <id>}` — the verified contract of the maintained
    /// YouTube.js client's `DeletePlaylistEndpoint` and the live-probed
    /// kaset API discovery; the reference implementation requires the
    /// response's `handlePlaylistDeletionCommand` echo). Destructive:
    /// never blindly retried after an ambiguous outcome.
    DeleteAccountPlaylist {
        playlist_id: String,
    },
}

impl AccountActionKind {
    /// A stable key identifying this mutation for duplicate in-flight
    /// prevention (the same mutation is never re-issued while it is still in
    /// flight). Different mutations remain distinct.
    pub fn mutation_key(&self) -> String {
        match self {
            AccountActionKind::Like => "like".to_owned(),
            AccountActionKind::RemoveLike => "remove-like".to_owned(),
            AccountActionKind::Dislike => "dislike".to_owned(),
            AccountActionKind::SubscribeChannel(cid) => format!("subscribe:{cid}"),
            AccountActionKind::UnsubscribeChannel(cid) => format!("unsubscribe:{cid}"),
            AccountActionKind::AddToPlaylist {
                playlist_id,
                video_id,
            } => format!("add:{playlist_id}:{video_id}"),
            AccountActionKind::CreateAccountPlaylist { title, privacy } => {
                format!("create:{privacy:?}:{title}")
            }
            AccountActionKind::RemoveFromAccountPlaylist {
                playlist_id,
                set_video_id,
            } => format!("remove:{playlist_id}:{set_video_id}"),
            AccountActionKind::RenameAccountPlaylist { playlist_id, title } => {
                format!("rename:{playlist_id}:{title}")
            }
            AccountActionKind::DeleteAccountPlaylist { playlist_id } => {
                format!("delete:{playlist_id}")
            }
        }
    }
}

/// The confirmed outcome of an account mutation. `Applied` means upstream
/// answered success (the `STATUS_SUCCEEDED` / error-free shapes the transport
/// verifies); `PlaylistCreated` additionally carries the genuine playlist ID
/// from the confirmed `playlist/create` response — success is never reported
/// without it; `PlaylistDeleted` carries the playlist ID of a deletion
/// confirmed by the `playlist/delete` response (its deletion echo or an
/// explicit `STATUS_SUCCEEDED`) or by a bounded complete-list read-back —
/// a deletion is only reported after that confirmation.
/// `PlaylistDeleteUnconfirmed` reports an ambiguous `playlist/delete`
/// answer whose bounded read-back could not confirm the disappearance; the
/// caller refreshes the authoritative list and reports the uncertainty
/// instead of claiming (or denying) the deletion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountMutationOutcome {
    Applied,
    PlaylistCreated { playlist_id: String },
    PlaylistDeleted { playlist_id: String },
    PlaylistDeleteUnconfirmed { playlist_id: String },
}

pub fn parse_sb_categories(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for tok in raw.split(',') {
        let clean = tok.trim().to_ascii_lowercase();
        if SPONSOR_CATEGORIES.contains(&clean.as_str()) && !out.contains(&clean) {
            out.push(clean);
        }
    }
    if out.is_empty() {
        for c in ["sponsor", "selfpromo", "intro", "outro"] {
            out.push(c.to_owned());
        }
    }
    out
}

/// Normalizes a requested playlist title: trimmed, non-empty and at most
/// 150 characters (YouTube's own playlist-title bound). `None` = the title
/// is unusable and the creation must be refused instead of guessed.
pub(crate) fn sanitize_playlist_title(raw: &str) -> Option<&str> {
    let title = raw.trim();
    if title.is_empty() || title.len() > 150 {
        return None;
    }
    Some(title)
}

/// Collects every `handlePlaylistDeletionCommand.playlistId` echo in a
/// `playlist/delete` response, wherever upstream nested it (the
/// `command.commandExecutorCommand.commands[]` envelope, a top-level
/// `actions[]` entry, or a bare command). Identity is matched structurally
/// against the requested ID by the caller — never by title.
fn playlist_deletion_echo_ids(value: &Value) -> Vec<String> {
    let mut ids = Vec::new();
    match value {
        Value::Object(map) => {
            if let Some(id) = map
                .get("handlePlaylistDeletionCommand")
                .and_then(|cmd| cmd.get("playlistId"))
                .and_then(Value::as_str)
            {
                ids.push(id.to_owned());
            }
            for child in map.values() {
                ids.extend(playlist_deletion_echo_ids(child));
            }
        }
        Value::Array(items) => {
            for item in items {
                ids.extend(playlist_deletion_echo_ids(item));
            }
        }
        _ => {}
    }
    ids
}

impl InnerTubeSession {
    pub async fn fetch_sponsor_segments_with(
        &self,
        video_id: &str,
        categories: &[String],
    ) -> Vec<SkipSegment> {
        self.fetch_sponsor_segments_from(
            "https://sponsor.ajay.app/api/skipSegments",
            video_id,
            categories,
        )
        .await
    }

    async fn fetch_sponsor_segments_from(
        &self,
        endpoint: &str,
        video_id: &str,
        categories: &[String],
    ) -> Vec<SkipSegment> {
        if !is_video_id(video_id) {
            return Vec::new();
        }
        let Ok(mut url) = Url::parse(endpoint) else {
            return Vec::new();
        };
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("videoID", video_id);
            let mut added = 0;
            for cat in categories {
                let clean = cat.trim().to_ascii_lowercase();
                if SPONSOR_CATEGORIES.contains(&clean.as_str()) {
                    pairs.append_pair("category", &clean);
                    added += 1;
                }
            }
            if added == 0 {
                for fallback in ["sponsor", "selfpromo", "intro", "outro"] {
                    pairs.append_pair("category", fallback);
                }
            }
        }
        let Ok(resp) = self
            .http
            .get(url)
            .timeout(Duration::from_secs(4))
            .send()
            .await
        else {
            return Vec::new();
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        read_bounded_json(resp, "sponsorblock", MAX_SPONSOR_JSON)
            .await
            .map_or_else(|_| Vec::new(), |v| parse_sponsor_segments(&v))
    }

    pub async fn fetch_ryd_votes(&self, video_id: &str) -> Result<Option<RydVotes>, AppError> {
        self.fetch_ryd_votes_from("https://returnyoutubedislikeapi.com/votes", video_id)
            .await
    }

    async fn fetch_ryd_votes_from(
        &self,
        endpoint: &str,
        video_id: &str,
    ) -> Result<Option<RydVotes>, AppError> {
        if !is_video_id(video_id) {
            return Ok(None);
        }
        if let Some(cached) = self.cached_ryd(video_id) {
            return Ok(cached);
        }
        let mut url = Url::parse(endpoint).map_err(|e| AppError::Parse(e.to_string()))?;
        url.query_pairs_mut().append_pair("videoId", video_id);
        let resp = self
            .http
            .get(url)
            .timeout(Duration::from_secs(4))
            .send()
            .await
            .map_err(|e| AppError::from_reqwest("Return YouTube Dislike", e))?;
        if resp.status().as_u16() == 404 {
            self.store_ryd(video_id, None);
            return Ok(None);
        }
        let resp = resp
            .error_for_status()
            .map_err(|e| AppError::from_reqwest("Return YouTube Dislike", e))?;
        let v = read_bounded_json(resp, "Return YouTube Dislike", MAX_RYD_JSON).await?;
        let parsed = v["dislikes"].as_u64().map(|dislikes| RydVotes {
            likes: v["likes"].as_u64().unwrap_or(0),
            dislikes,
            rating: v["rating"].as_f64().unwrap_or(0.0),
        });
        self.store_ryd(video_id, parsed.clone());
        Ok(parsed)
    }

    pub async fn fetch_dearrow(&self, video_id: &str) -> Result<Option<DeArrowInfo>, AppError> {
        self.fetch_dearrow_from("https://sponsor.ajay.app/api/branding", video_id)
            .await
    }

    async fn fetch_dearrow_from(
        &self,
        endpoint: &str,
        video_id: &str,
    ) -> Result<Option<DeArrowInfo>, AppError> {
        if !is_video_id(video_id) {
            return Ok(None);
        }
        if let Some(cached) = self.cached_dearrow(video_id) {
            return Ok(cached);
        }
        let mut url = Url::parse(endpoint).map_err(|e| AppError::Parse(e.to_string()))?;
        url.query_pairs_mut().append_pair("videoID", video_id);
        let resp = self
            .http
            .get(url)
            .timeout(Duration::from_secs(4))
            .send()
            .await
            .map_err(|e| AppError::from_reqwest("DeArrow", e))?;
        if resp.status().as_u16() == 404 {
            self.store_dearrow(video_id, None);
            return Ok(None);
        }
        let resp = resp
            .error_for_status()
            .map_err(|e| AppError::from_reqwest("DeArrow", e))?;
        let v = read_bounded_json(resp, "DeArrow", MAX_DEARROW_JSON).await?;
        let picked = v["titles"]
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .filter(|t| {
                        let raw = t["title"].as_str().unwrap_or_default().trim();
                        !raw.is_empty()
                            && raw.len() <= 200
                            && !raw.chars().any(char::is_control)
                            && !t["original"].as_bool().unwrap_or(false)
                    })
                    .max_by_key(|t| {
                        let locked = i64::from(t["locked"].as_bool().unwrap_or(false)) * 10_000;
                        locked.saturating_add(t["votes"].as_i64().unwrap_or(0))
                    })
            })
            .map(|t| DeArrowInfo {
                title: t["title"].as_str().map(|s| s.trim().to_owned()),
                votes: t["votes"].as_i64().unwrap_or(0),
            });
        self.store_dearrow(video_id, picked.clone());
        Ok(picked)
    }

    pub async fn fetch_live_chat(
        &self,
        continuation: &str,
    ) -> Result<(Vec<LiveChatMessage>, Option<String>, u64), AppError> {
        if continuation.is_empty() || continuation.len() > 8192 {
            return Err(AppError::Parse("invalid live chat token".into()));
        }
        let resp = self
            .post_web(
                "live_chat/get_live_chat",
                json!({"continuation": continuation}),
            )
            .await?;
        let chat = &resp["continuationContents"]["liveChatContinuation"];
        let mut msgs = Vec::new();
        for action in chat["actions"].as_array().into_iter().flatten().take(120) {
            let item = &action["addChatItemAction"]["item"];
            let msg = &item["liveChatTextMessageRenderer"];
            let paid = &item["liveChatPaidMessageRenderer"];
            let r = if !msg.is_null() {
                msg
            } else if !paid.is_null() {
                paid
            } else {
                continue;
            };
            let id = r["id"].as_str().unwrap_or_default().to_owned();
            let author = text_of(&r["authorName"]);
            let text = text_of(&r["message"]);
            let timestamp = text_of(&r["timestampText"]);
            let amount = text_of(&r["purchaseAmountText"]);
            let badges = if amount.is_empty() {
                String::new()
            } else {
                format!("[{amount}]")
            };
            if !text.is_empty() {
                msgs.push(LiveChatMessage {
                    id,
                    author,
                    badges,
                    text,
                    timestamp,
                });
            }
        }
        let mut next_tok = None;
        let mut wait_ms: u64 = 4000;
        for cont in chat["continuations"].as_array().into_iter().flatten() {
            let d = cont["timedContinuationData"]
                .as_object()
                .or_else(|| cont["invalidationContinuationData"].as_object())
                .or_else(|| cont["reloadContinuationData"].as_object());
            if let Some(obj) = d
                && let Some(tok) = obj.get("continuation").and_then(Value::as_str)
                && !tok.is_empty()
                && tok.len() <= 8192
            {
                next_tok = Some(tok.to_owned());
                if let Some(ms) = obj.get("timeoutMs").and_then(Value::as_u64) {
                    wait_ms = ms.clamp(2000, 15_000);
                }
                break;
            }
        }
        let _ = TIMEOUT;
        Ok((msgs, next_tok, wait_ms))
    }

    pub async fn perform_account_action(
        &self,
        video_id: Option<&str>,
        kind: &AccountActionKind,
    ) -> Result<AccountMutationOutcome, AppError> {
        if self.account().is_none() {
            return Err(AppError::Auth(
                "Sign in with a Google account first for account actions.".into(),
            ));
        }
        let (endpoint, body) = match kind {
            AccountActionKind::Like => {
                let vid = video_id
                    .filter(|id| is_video_id(id))
                    .ok_or_else(|| AppError::Parse("invalid video ID for like".into()))?;
                ("like/like", json!({"target": {"videoId": vid}}))
            }
            AccountActionKind::RemoveLike => {
                let vid = video_id
                    .filter(|id| is_video_id(id))
                    .ok_or_else(|| AppError::Parse("invalid video ID for remove-like".into()))?;
                ("like/removelike", json!({"target": {"videoId": vid}}))
            }
            AccountActionKind::Dislike => {
                let vid = video_id
                    .filter(|id| is_video_id(id))
                    .ok_or_else(|| AppError::Parse("invalid video ID for dislike".into()))?;
                ("like/dislike", json!({"target": {"videoId": vid}}))
            }
            AccountActionKind::SubscribeChannel(cid) => {
                if !is_channel_id(cid) {
                    return Err(AppError::Parse("invalid channel ID for subscribe".into()));
                }
                ("subscription/subscribe", json!({"channelIds": [cid]}))
            }
            AccountActionKind::UnsubscribeChannel(cid) => {
                if !is_channel_id(cid) {
                    return Err(AppError::Parse("invalid channel ID for unsubscribe".into()));
                }
                ("subscription/unsubscribe", json!({"channelIds": [cid]}))
            }
            AccountActionKind::AddToPlaylist {
                playlist_id,
                video_id: vid,
            } => {
                if !is_playlist_id(playlist_id) || !is_video_id(vid) {
                    return Err(AppError::Parse("invalid playlist or video ID".into()));
                }
                (
                    "browse/edit_playlist",
                    json!({
                        "playlistId": playlist_id,
                        "actions": [{
                            "action": "ACTION_ADD_VIDEO",
                            "addedVideoId": vid,
                        }]
                    }),
                )
            }
            AccountActionKind::CreateAccountPlaylist { title, privacy } => {
                let title = sanitize_playlist_title(title).ok_or_else(|| {
                    AppError::Parse("a playlist title of 1 to 150 characters is required".into())
                })?;
                (
                    "playlist/create",
                    json!({
                        "title": title,
                        "privacyStatus": privacy.as_str(),
                    }),
                )
            }
            AccountActionKind::RemoveFromAccountPlaylist {
                playlist_id,
                set_video_id,
            } => {
                if !is_playlist_id(playlist_id) {
                    return Err(AppError::Parse(
                        "invalid playlist ID for playlist item removal".into(),
                    ));
                }
                let set_video_id = set_video_id.trim();
                if set_video_id.is_empty() || set_video_id.len() > 128 {
                    return Err(AppError::Parse(
                        "a genuine playlist entry ID is required to remove this item".into(),
                    ));
                }
                (
                    "browse/edit_playlist",
                    json!({
                        "playlistId": playlist_id,
                        "actions": [{
                            "action": "ACTION_REMOVE_VIDEO",
                            "setVideoId": set_video_id,
                        }]
                    }),
                )
            }
            AccountActionKind::RenameAccountPlaylist { playlist_id, title } => {
                if !is_playlist_id(playlist_id) {
                    return Err(AppError::Parse(
                        "invalid playlist ID for playlist rename".into(),
                    ));
                }
                let title = sanitize_playlist_title(title).ok_or_else(|| {
                    AppError::Parse("a playlist title of 1 to 150 characters is required".into())
                })?;
                (
                    "browse/edit_playlist",
                    json!({
                        "playlistId": playlist_id,
                        "actions": [{
                            "action": "ACTION_SET_PLAYLIST_NAME",
                            "playlistName": title,
                        }]
                    }),
                )
            }
            AccountActionKind::DeleteAccountPlaylist { playlist_id } => {
                // The verified contract sends the browse prefix-less id
                // (kaset strips `VL…` before the request; the reference and
                // YouTube.js send the bare id in `playlistId`).
                let playlist_id = playlist_id.strip_prefix("VL").unwrap_or(playlist_id);
                if !is_playlist_id(playlist_id) {
                    return Err(AppError::Parse(
                        "invalid playlist ID for playlist deletion".into(),
                    ));
                }
                ("playlist/delete", json!({ "playlistId": playlist_id }))
            }
        };
        let resp = self.post_web_account(endpoint, body).await?;
        if let Some(err) = resp.get("error") {
            let msg = err["message"]
                .as_str()
                .unwrap_or("YouTube rejected this account action");
            return Err(AppError::Auth(msg.to_owned()));
        }
        if endpoint == "browse/edit_playlist"
            && let Some(status) = resp["status"].as_str()
            && status != "STATUS_SUCCEEDED"
        {
            return Err(AppError::Unavailable(format!(
                "YouTube playlist update failed ({status})"
            )));
        }
        if matches!(kind, AccountActionKind::CreateAccountPlaylist { .. }) {
            // The genuine playlist ID comes from the confirmed response only —
            // never from a locally generated placeholder. YouTube's current
            // shape answers a top-level `playlistId`; two documented fallback
            // shapes carry it inside `actions[].createPlaylistAction.playlistId`
            // (verified against the maintained YouTube.js client and the
            // PlaylistPlus user-script, both live implementations of this
            // contract).
            let playlist_id = resp["playlistId"]
                .as_str()
                .or_else(|| {
                    resp["actions"].as_array().and_then(|actions| {
                        actions.iter().find_map(|action| {
                            action
                                .pointer("/createPlaylistAction/playlistId")
                                .and_then(Value::as_str)
                        })
                    })
                })
                .filter(|id| is_playlist_id(id))
                .ok_or_else(|| {
                    AppError::Parse("YouTube confirmed the playlist without a playlist ID".into())
                })?;
            return Ok(AccountMutationOutcome::PlaylistCreated {
                playlist_id: playlist_id.to_owned(),
            });
        }
        if matches!(kind, AccountActionKind::DeleteAccountPlaylist { .. }) {
            // Confirmed deletion shapes (all identity-checked):
            // - the upstream `handlePlaylistDeletionCommand` echo of exactly
            //   the requested ID, wherever it is nested (the Music
            //   reference's `command.commandExecutorCommand.commands[]`
            //   envelope or a top-level `actions[]` entry);
            // - an explicit top-level `STATUS_SUCCEEDED` with no echo of a
            //   different playlist (the same confirmation family
            //   `browse/edit_playlist` uses).
            // An explicit non-success status is a genuine failure. Any
            // other error-free answer (a bare `{}` / `responseContext`-only
            // body, or an echo of a different playlist) is ambiguous: the
            // write is never re-sent, and a bounded complete-list read-back
            // decides — absence is only proof once pagination reaches a
            // terminal page without the ID. If the read-back cannot
            // confirm, the honest outcome is `PlaylistDeleteUnconfirmed`.
            let requested = match kind {
                AccountActionKind::DeleteAccountPlaylist { playlist_id } => {
                    playlist_id.strip_prefix("VL").unwrap_or(playlist_id)
                }
                _ => unreachable!("the guard above narrows the kind"),
            };
            if let Some(status) = resp["status"].as_str()
                && status != "STATUS_SUCCEEDED"
            {
                return Err(AppError::Unavailable(format!(
                    "YouTube playlist deletion failed ({status})"
                )));
            }
            let echoes = playlist_deletion_echo_ids(&resp);
            let echo_matches = echoes.iter().any(|id| id == requested);
            let status_succeeded = resp["status"].as_str() == Some("STATUS_SUCCEEDED");
            if echo_matches || (status_succeeded && echoes.is_empty()) {
                return Ok(AccountMutationOutcome::PlaylistDeleted {
                    playlist_id: requested.to_owned(),
                });
            }
            return Ok(
                if self.playlist_absent_from_complete_list(requested).await {
                    AccountMutationOutcome::PlaylistDeleted {
                        playlist_id: requested.to_owned(),
                    }
                } else {
                    AccountMutationOutcome::PlaylistDeleteUnconfirmed {
                        playlist_id: requested.to_owned(),
                    }
                },
            );
        }
        Ok(AccountMutationOutcome::Applied)
    }

    /// Bounded authoritative read-back after an ambiguous `playlist/delete`
    /// answer: re-reads the account playlists list (following genuine
    /// continuation tokens to a terminal page) until the requested ID is
    /// absent from the *complete* list. Absence from an incomplete first
    /// page is never treated as proof — a fetch error, a repeated token or
    /// the page bound all yield `false` (unconfirmed), as does the ID
    /// still being listed after the last bounded round. The delete write
    /// itself is never re-sent from here.
    async fn playlist_absent_from_complete_list(&self, playlist_id: &str) -> bool {
        const MAX_ROUNDS: u32 = 5;
        const RETRY_BASE: Duration = Duration::from_millis(250);
        let mut attempt = 1;
        loop {
            match self.playlist_presence_in_complete_list(playlist_id).await {
                Some(false) => return true,
                Some(true) => {
                    if attempt >= MAX_ROUNDS {
                        return false;
                    }
                }
                // Incomplete read (error / token loop / page bound): one
                // bounded retry round cannot complete a broken pagination,
                // so report unconfirmed immediately rather than guessing.
                None => return false,
            }
            tokio::time::sleep(RETRY_BASE * attempt).await;
            attempt += 1;
        }
    }

    /// One complete-list presence scan: `Some(true)` when the ID is listed
    /// on any page, `Some(false)` only when a terminal page was reached
    /// without it, `None` when pagination could not be completed.
    async fn playlist_presence_in_complete_list(&self, playlist_id: &str) -> Option<bool> {
        const MAX_PAGES: usize = 32;
        let mut seen_tokens: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            pages += 1;
            if pages > MAX_PAGES {
                return None;
            }
            let page = match token.as_deref() {
                None => self.fetch_account_playlists().await,
                Some(t) => self.fetch_account_playlists_continuation(t).await,
            };
            let page = page.ok()?;
            if page.contains_playlist(playlist_id) {
                return Some(true);
            }
            let Some(next) = page.continuation else {
                return Some(false);
            };
            if next.trim().is_empty() || seen_tokens.iter().any(|t| t == &next) {
                return None;
            }
            seen_tokens.push(next.clone());
            token = Some(next);
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;
    use crate::auth::Session;

    async fn serve_sequence(
        responses: Vec<(&'static str, &'static str)>,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            for (status, body) in responses {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn mock_ryd_dearrow_sponsorblock_and_cache_clearing() {
        assert_eq!(
            parse_sb_categories("sponsor, invalid, filler, SPONSOR"),
            vec!["sponsor".to_owned(), "filler".to_owned()]
        );
        let rt = tokio::runtime::Runtime::new().unwrap();
        let api = InnerTubeSession::new(None);
        let (ryd_url, t1) = rt.block_on(serve_sequence(vec![(
            "200 OK",
            r#"{"likes":100,"dislikes":42,"rating":3.9}"#,
        )]));
        let votes = rt
            .block_on(api.fetch_ryd_votes_from(&format!("{ryd_url}/votes"), "aqz-KE-bpKQ"))
            .unwrap()
            .unwrap();
        assert_eq!(votes.dislikes, 42);
        // Cached hit still serves without another request even after mock server closes.
        let cached = rt
            .block_on(api.fetch_ryd_votes_from(&format!("{ryd_url}/votes"), "aqz-KE-bpKQ"))
            .unwrap()
            .unwrap();
        assert_eq!(cached.dislikes, 42);
        api.clear_enrichment_cache();
        t1.abort();

        let (da_url, t2) = rt.block_on(serve_sequence(vec![(
            "200 OK",
            r#"{"titles":[{"title":"Clickbait","original":true,"votes":999},{"title":"Clean Title","locked":true,"votes":2},{"title":"Bad\u0007Control","votes":500}]}"#,
        )]));
        let info = rt
            .block_on(api.fetch_dearrow_from(&format!("{da_url}/branding"), "aqz-KE-bpKQ"))
            .unwrap()
            .unwrap();
        assert_eq!(info.title.as_deref(), Some("Clean Title"));
        t2.abort();

        let (sb_url, t3) = rt.block_on(serve_sequence(vec![(
            "200 OK",
            r#"[{"category":"sponsor","segment":[10.0,22.5],"UUID":"abc"}]"#,
        )]));
        let segs = rt.block_on(api.fetch_sponsor_segments_from(
            &format!("{sb_url}/skip"),
            "aqz-KE-bpKQ",
            &["sponsor".into()],
        ));
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].category, "sponsor");
        t3.abort();
    }

    #[test]
    fn mock_live_chat_and_account_actions_verify_backend_confirmation() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        // Signed-out account operations are refused locally without mutating anything.
        let anon = InnerTubeSession::new(None);
        assert!(matches!(
            rt.block_on(anon.perform_account_action(Some("aqz-KE-bpKQ"), &AccountActionKind::Like)),
            Err(AppError::Auth(_))
        ));

        let (base_url, task) = rt.block_on(serve_sequence(vec![
            (
                "200 OK",
                r#"{"continuationContents":{"liveChatContinuation":{
                    "actions":[
                        {"addChatItemAction":{"item":{"liveChatTextMessageRenderer":{
                            "id":"m1","authorName":{"simpleText":"Bob"},"message":{"simpleText":"Hello"},"timestampText":{"simpleText":"1:02"}
                        }}}},
                        {"addChatItemAction":{"item":{"liveChatPaidMessageRenderer":{
                            "id":"m2","authorName":{"simpleText":"Sup"},"message":{"simpleText":"Nice!"},"purchaseAmountText":{"simpleText":"$5"}
                        }}}}
                    ],
                    "continuations":[{"timedContinuationData":{"continuation":"next-lc","timeoutMs":500}}]
                }}}"#,
            ),
            ("200 OK", r#"{"error":{"message":"backend rejected"}}"#),
            ("200 OK", r#"{"status":"STATUS_FAILED"}"#),
            ("200 OK", r#"{"status":"STATUS_SUCCEEDED"}"#),
        ]));
        let sess = Session::new("SAPISID=s1; SIDCC=c1".into(), None);
        let api = InnerTubeSession::with_base_url(base_url, Some(sess));
        let (msgs, next_tok, wait_ms) = rt.block_on(api.fetch_live_chat("chat-init")).unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[1].badges, "[$5]");
        assert_eq!(next_tok.as_deref(), Some("next-lc"));
        assert_eq!(wait_ms, 2000); // clamped >= 2000ms

        let rejected =
            rt.block_on(api.perform_account_action(Some("aqz-KE-bpKQ"), &AccountActionKind::Like));
        assert!(matches!(rejected, Err(AppError::Auth(_))));

        let pl_failed = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::AddToPlaylist {
                playlist_id: "WL".into(),
                video_id: "aqz-KE-bpKQ".into(),
            },
        ));
        assert!(matches!(pl_failed, Err(AppError::Unavailable(_))));

        let pl_ok = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::AddToPlaylist {
                playlist_id: "WL".into(),
                video_id: "aqz-KE-bpKQ".into(),
            },
        ));
        assert_eq!(pl_ok, Ok(AccountMutationOutcome::Applied));
        task.abort();
    }

    /// A mock InnerTube origin that serves one canned JSON body per request
    /// (in order) and records every captured request body. Mutation tests
    /// must never touch a real account — this server is loopback-only.
    async fn serve_capture_sequence(
        responses: Vec<&'static str>,
    ) -> (
        String,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        tokio::task::JoinHandle<()>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured: std::sync::Arc<std::sync::Mutex<Vec<String>>> =
            std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let cap = std::sync::Arc::clone(&captured);
        let handle = tokio::spawn(async move {
            for body in responses {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = vec![0u8; 65536];
                let mut had = 0usize;
                while let Ok(n) = sock.read(&mut buf[had..]).await {
                    if n == 0 {
                        break;
                    }
                    had += n;
                    if had >= 4 && buf[..4] == *b"POST" {
                        // Read until the end of headers + the declared body.
                        let text = String::from_utf8_lossy(&buf[..had]).to_string();
                        if let Some(pos) = text.find("\r\n\r\n") {
                            let len = text
                                .lines()
                                .find(|l| l.to_ascii_lowercase().starts_with("content-length:"))
                                .and_then(|l| l.split(':').nth(1))
                                .and_then(|v| v.trim().parse::<usize>().ok())
                                .unwrap_or(0);
                            if had - pos - 4 >= len {
                                break;
                            }
                        }
                    }
                }
                if let Ok(mut rec) = cap.lock() {
                    rec.push(String::from_utf8_lossy(&buf[..had]).to_string());
                }
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        (format!("http://{addr}"), captured, handle)
    }

    /// Signs a session into a loopback mock origin.
    fn mock_api(base_url: String) -> InnerTubeSession {
        InnerTubeSession::with_base_url(base_url, Some(Session::new("SAPISID=s1".into(), None)))
    }

    #[test]
    fn playlist_create_sends_verified_body_and_parses_confirmed_playlist_id() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        // Current upstream shape: a top-level playlistId.
        let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![
            r#"{"playlistId":"PLmock000000000000000"}"#,
        ]));
        let api = mock_api(base);
        let outcome = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::CreateAccountPlaylist {
                title: "  Rust gems  ".into(),
                privacy: PlaylistPrivacy::Public,
            },
        ));
        assert_eq!(
            outcome,
            Ok(AccountMutationOutcome::PlaylistCreated {
                playlist_id: "PLmock000000000000000".into()
            })
        );
        // The request body carries the trimmed title and the genuine
        // `privacyStatus` value of the explicit selection.
        let req = captured.lock().unwrap().join("");
        assert!(req.contains("\"title\":\"Rust gems\""), "{req}");
        assert!(req.contains("\"privacyStatus\":\"PUBLIC\""), "{req}");
        assert!(req.contains("playlist/create"), "{req}");
        task.abort();

        // Documented fallback shape: actions[].createPlaylistAction.playlistId.
        let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![
            r#"{"actions":[{"createPlaylistAction":{"playlistId":"PLfbck00000000000000"}}]}"#,
        ]));
        let api = mock_api(base);
        let outcome = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::CreateAccountPlaylist {
                title: "Unlisted things".into(),
                privacy: PlaylistPrivacy::Unlisted,
            },
        ));
        assert_eq!(
            outcome,
            Ok(AccountMutationOutcome::PlaylistCreated {
                playlist_id: "PLfbck00000000000000".into()
            })
        );
        assert!(
            captured
                .lock()
                .unwrap()
                .join("")
                .contains("playlist/create")
        );
        task.abort();

        // A confirmed-looking response without a playlist ID is never a
        // success — the ID is the confirmed creation, never fabricated.
        let (base, _captured, task) = rt.block_on(serve_capture_sequence(vec![
            r#"{"status":"STATUS_SUCCEEDED"}"#,
        ]));
        let api = mock_api(base);
        let outcome = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::CreateAccountPlaylist {
                title: "No id".into(),
                privacy: PlaylistPrivacy::Private,
            },
        ));
        assert!(matches!(outcome, Err(AppError::Parse(_))));
        task.abort();
    }

    #[test]
    fn playlist_create_refuses_invalid_input_and_signed_out_sessions() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        // Signed-out sessions never reach the network.
        let anon = InnerTubeSession::new(None);
        assert!(matches!(
            rt.block_on(anon.perform_account_action(
                None,
                &AccountActionKind::CreateAccountPlaylist {
                    title: "T".into(),
                    privacy: PlaylistPrivacy::Private,
                }
            )),
            Err(AppError::Auth(_))
        ));

        let (base, captured, task) =
            rt.block_on(serve_capture_sequence(vec![r#"{"playlistId":"PLx"}"#]));
        let api = mock_api(base);
        // An empty or whitespace-only title is refused locally (no request).
        for bad in ["", "   "] {
            let outcome = rt.block_on(api.perform_account_action(
                None,
                &AccountActionKind::CreateAccountPlaylist {
                    title: bad.into(),
                    privacy: PlaylistPrivacy::Private,
                },
            ));
            assert!(matches!(outcome, Err(AppError::Parse(_))));
        }
        // An over-length title (YouTube's own bound is 150) is refused too.
        let outcome = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::CreateAccountPlaylist {
                title: "x".repeat(151),
                privacy: PlaylistPrivacy::Private,
            },
        ));
        assert!(matches!(outcome, Err(AppError::Parse(_))));
        assert!(
            captured.lock().unwrap().is_empty(),
            "no request may be sent for a refused title"
        );
        task.abort();
    }

    #[test]
    fn playlist_item_removal_sends_set_video_id_and_preserves_occurrence_scoping() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![
            r#"{"status":"STATUS_SUCCEEDED"}"#,
            r#"{"status":"STATUS_FAILED"}"#,
        ]));
        let api = mock_api(base);
        let outcome = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::RemoveFromAccountPlaylist {
                playlist_id: "PLmock000000000000000".into(),
                set_video_id: "A1B2C3D4E5".into(),
            },
        ));
        assert_eq!(outcome, Ok(AccountMutationOutcome::Applied));
        // The removal targets the genuine per-occurrence entry identifier
        // (`setVideoId`), never the video id — that is what preserves the
        // other occurrences of the same video upstream.
        let req = captured.lock().unwrap().join("");
        assert!(req.contains("\"action\":\"ACTION_REMOVE_VIDEO\""), "{req}");
        assert!(req.contains("\"setVideoId\":\"A1B2C3D4E5\""), "{req}");
        assert!(
            req.contains("\"playlistId\":\"PLmock000000000000000\""),
            "{req}"
        );
        assert!(!req.contains("addedVideoId"), "{req}");
        assert!(req.contains("browse/edit_playlist"), "{req}");

        // A non-succeeded status is an honest failure (never a success).
        let failed = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::RemoveFromAccountPlaylist {
                playlist_id: "PLmock000000000000000".into(),
                set_video_id: "Z9Y8X7".into(),
            },
        ));
        assert!(matches!(failed, Err(AppError::Unavailable(_))));
        task.abort();

        // Invalid entry ids / playlist ids are refused locally (no request).
        let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![
            r#"{"status":"STATUS_SUCCEEDED"}"#,
        ]));
        let api = mock_api(base);
        for bad in ["", "  ", &"x".repeat(129)] {
            let outcome = rt.block_on(api.perform_account_action(
                None,
                &AccountActionKind::RemoveFromAccountPlaylist {
                    playlist_id: "PLmock000000000000000".into(),
                    set_video_id: bad.into(),
                },
            ));
            assert!(matches!(outcome, Err(AppError::Parse(_))));
        }
        let outcome = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::RemoveFromAccountPlaylist {
                playlist_id: "bad id!".into(),
                set_video_id: "A1B2C3D4E5".into(),
            },
        ));
        assert!(matches!(outcome, Err(AppError::Parse(_))));
        assert!(captured.lock().unwrap().is_empty());
        task.abort();
    }

    #[test]
    fn playlist_item_add_sends_verified_action_shape() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![
            r#"{"status":"STATUS_SUCCEEDED"}"#,
        ]));
        let api = mock_api(base);
        let outcome = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::AddToPlaylist {
                playlist_id: "PLmock000000000000000".into(),
                video_id: "aqz-KE-bpKQ".into(),
            },
        ));
        assert_eq!(outcome, Ok(AccountMutationOutcome::Applied));
        let req = captured.lock().unwrap().join("");
        assert!(req.contains("\"action\":\"ACTION_ADD_VIDEO\""), "{req}");
        assert!(req.contains("\"addedVideoId\":\"aqz-KE-bpKQ\""), "{req}");
        assert!(
            req.contains("\"playlistId\":\"PLmock000000000000000\""),
            "{req}"
        );
        task.abort();
    }

    #[test]
    fn playlist_rename_sends_verified_action_shape() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![
            r#"{"status":"STATUS_SUCCEEDED"}"#,
            r#"{"status":"STATUS_FAILED"}"#,
        ]));
        let api = mock_api(base);
        let outcome = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::RenameAccountPlaylist {
                playlist_id: "PLmock000000000000000".into(),
                title: "  Renamed list  ".into(),
            },
        ));
        assert_eq!(outcome, Ok(AccountMutationOutcome::Applied));
        // The verified rename contract: `ACTION_SET_PLAYLIST_NAME` with the
        // trimmed playlist name inside `browse/edit_playlist`.
        let req = captured.lock().unwrap().join("");
        assert!(req.contains("browse/edit_playlist"), "{req}");
        assert!(
            req.contains("\"action\":\"ACTION_SET_PLAYLIST_NAME\""),
            "{req}"
        );
        assert!(req.contains("\"playlistName\":\"Renamed list\""), "{req}");
        assert!(
            req.contains("\"playlistId\":\"PLmock000000000000000\""),
            "{req}"
        );

        // A non-succeeded status is an honest failure (never a success).
        let failed = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::RenameAccountPlaylist {
                playlist_id: "PLmock000000000000000".into(),
                title: "Try again".into(),
            },
        ));
        assert!(matches!(failed, Err(AppError::Unavailable(_))));
        task.abort();

        // Invalid titles / playlist ids are refused locally (no request).
        let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![
            r#"{"status":"STATUS_SUCCEEDED"}"#,
        ]));
        let api = mock_api(base);
        for bad_title in ["", "   ", "x".repeat(151).as_str()].map(str::to_owned) {
            let outcome = rt.block_on(api.perform_account_action(
                None,
                &AccountActionKind::RenameAccountPlaylist {
                    playlist_id: "PLmock000000000000000".into(),
                    title: bad_title.clone(),
                },
            ));
            assert!(matches!(outcome, Err(AppError::Parse(_))));
        }
        let outcome = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::RenameAccountPlaylist {
                playlist_id: "bad id!".into(),
                title: "Fine title".into(),
            },
        ));
        assert!(matches!(outcome, Err(AppError::Parse(_))));
        assert!(
            captured.lock().unwrap().is_empty(),
            "no request may be sent for a refused rename"
        );
        task.abort();
    }

    #[test]
    fn playlist_delete_sends_verified_body_and_requires_confirmed_echo() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        // The verified confirmation shape: the response echoes the deleted
        // playlist ID in `handlePlaylistDeletionCommand`.
        let confirmed = r#"{"command":{"commandExecutorCommand":{"commands":[
            {"handlePlaylistDeletionCommand":{"playlistId":"PLmock000000000000000"}}
        ]}}}"#;
        let (base, captured, task) =
            rt.block_on(serve_capture_sequence(vec![confirmed, confirmed]));
        let api = mock_api(base);
        let outcome = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::DeleteAccountPlaylist {
                playlist_id: "PLmock000000000000000".into(),
            },
        ));
        assert_eq!(
            outcome,
            Ok(AccountMutationOutcome::PlaylistDeleted {
                playlist_id: "PLmock000000000000000".into()
            })
        );
        // The verified delete contract: `playlist/delete` with the bare
        // `playlistId` (the browse `VL` prefix is stripped before the
        // request — kaset's live-verified cleanPlaylistId).
        let req = captured.lock().unwrap().join("");
        assert!(req.contains("playlist/delete"), "{req}");
        assert!(
            req.contains("\"playlistId\":\"PLmock000000000000000\""),
            "{req}"
        );
        assert!(!req.contains("sourcePlaylistId"), "{req}");

        // A `VL…` browse-prefixed target deletes the same bare playlist.
        let outcome = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::DeleteAccountPlaylist {
                playlist_id: "VLPLmock000000000000000".into(),
            },
        ));
        assert_eq!(
            outcome,
            Ok(AccountMutationOutcome::PlaylistDeleted {
                playlist_id: "PLmock000000000000000".into()
            })
        );
        task.abort();

        // Signed-in account-playlists read-back bodies for the ambiguous
        // variants below: the requested playlist absent (terminal page),
        // still present, and absent-but-paginated (incomplete proof).
        let agg_absent = r#"{"responseContext":{"serviceTrackingParams":[{"service":"CSI","params":[{"key":"logged_in","value":"1"}]}]},"contents":{"twoColumnBrowseResultsRenderer":{"tabs":[{"tabRenderer":{"selected":true,"content":{"richGridRenderer":{"contents":[{"richItemRenderer":{"content":{"playlistRenderer":{"playlistId":"PLkept0000000000000000","title":{"simpleText":"Kept"},"thumbnail":{"thumbnails":[{"url":"https://i.ytimg.com/vi/aaaaaaaaaaa/hqdefault.jpg","width":360}]},"videoCountShortText":{"simpleText":"1 video"}}}}}]}}}}]}}}"#;
        let agg_present = r#"{"responseContext":{"serviceTrackingParams":[{"service":"CSI","params":[{"key":"logged_in","value":"1"}]}]},"contents":{"twoColumnBrowseResultsRenderer":{"tabs":[{"tabRenderer":{"selected":true,"content":{"richGridRenderer":{"contents":[{"richItemRenderer":{"content":{"playlistRenderer":{"playlistId":"PLmock000000000000000","title":{"simpleText":"Doomed"},"thumbnail":{"thumbnails":[{"url":"https://i.ytimg.com/vi/aaaaaaaaaaa/hqdefault.jpg","width":360}]},"videoCountShortText":{"simpleText":"1 video"}}}}}]}}}}]}}}"#;
        let agg_absent_continued = r#"{"responseContext":{"serviceTrackingParams":[{"service":"CSI","params":[{"key":"logged_in","value":"1"}]}]},"contents":{"twoColumnBrowseResultsRenderer":{"tabs":[{"tabRenderer":{"selected":true,"content":{"richGridRenderer":{"contents":[{"richItemRenderer":{"content":{"playlistRenderer":{"playlistId":"PLkept0000000000000000","title":{"simpleText":"Kept"},"thumbnail":{"thumbnails":[{"url":"https://i.ytimg.com/vi/aaaaaaaaaaa/hqdefault.jpg","width":360}]},"videoCountShortText":{"simpleText":"1 video"}}}}},{"continuationItemRenderer":{"continuationEndpoint":{"continuationCommand":{"token":"next-token","request":"CONTINUATION_REQUEST_TYPE_BROWSE"}}}}]}}}}]}}}"#;
        let delete_req = || AccountActionKind::DeleteAccountPlaylist {
            playlist_id: "PLmock000000000000000".into(),
        };

        // Verified variant: an explicit top-level `STATUS_SUCCEEDED` (no
        // echo of another playlist) confirms the deletion directly — this
        // is the shape the live WEB client answers that the echo-only
        // parser used to misreport as a format error.
        let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![
            r#"{"status":"STATUS_SUCCEEDED"}"#,
        ]));
        let api = mock_api(base);
        let outcome = rt.block_on(api.perform_account_action(None, &delete_req()));
        assert_eq!(
            outcome,
            Ok(AccountMutationOutcome::PlaylistDeleted {
                playlist_id: "PLmock000000000000000".into()
            })
        );
        assert_eq!(captured.lock().unwrap().len(), 1, "no read-back needed");
        task.abort();

        // Verified variant: the deletion echo nested under top-level
        // `actions[]` instead of the command envelope.
        let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![
            r#"{"actions":[{"handlePlaylistDeletionCommand":{"playlistId":"PLmock000000000000000"}}]}"#,
        ]));
        let api = mock_api(base);
        let outcome = rt.block_on(api.perform_account_action(None, &delete_req()));
        assert_eq!(
            outcome,
            Ok(AccountMutationOutcome::PlaylistDeleted {
                playlist_id: "PLmock000000000000000".into()
            })
        );
        assert_eq!(captured.lock().unwrap().len(), 1, "no read-back needed");
        task.abort();

        // Ambiguous variant: a bare error-free body. The destructive write
        // is never re-sent; a bounded complete-list read-back that reaches
        // a terminal page without the ID confirms the deletion.
        let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![r#"{}"#, agg_absent]));
        let api = mock_api(base);
        let outcome = rt.block_on(api.perform_account_action(None, &delete_req()));
        assert_eq!(
            outcome,
            Ok(AccountMutationOutcome::PlaylistDeleted {
                playlist_id: "PLmock000000000000000".into()
            })
        );
        {
            let reqs = captured.lock().unwrap().clone();
            assert_eq!(reqs.len(), 2, "one delete + one read-back page");
            assert!(reqs[0].contains("playlist/delete"), "{}", reqs[0]);
            assert!(reqs[1].contains("FEplaylist_aggregation"), "{}", reqs[1]);
        }
        task.abort();

        // Ambiguous variant whose read-back still lists the playlist on
        // every bounded round: honestly unconfirmed, never a claimed
        // deletion, and still exactly one delete request.
        let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![
            r#"{"responseContext":{}}"#,
            agg_present,
            agg_present,
            agg_present,
            agg_present,
            agg_present,
        ]));
        let api = mock_api(base);
        let outcome = rt.block_on(api.perform_account_action(None, &delete_req()));
        assert_eq!(
            outcome,
            Ok(AccountMutationOutcome::PlaylistDeleteUnconfirmed {
                playlist_id: "PLmock000000000000000".into()
            })
        );
        {
            let reqs = captured.lock().unwrap().clone();
            assert_eq!(
                reqs.iter()
                    .filter(|req| req.contains("playlist/delete"))
                    .count(),
                1,
                "the delete write is never blindly re-sent"
            );
            assert_eq!(reqs.len(), 6, "one delete + five bounded read-backs");
        }
        task.abort();

        // An echo of a different playlist is not this deletion's
        // confirmation by itself — the read-back decides (absent here).
        let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![
            r#"{"command":{"commandExecutorCommand":{"commands":[
                {"handlePlaylistDeletionCommand":{"playlistId":"PLother000000000000000"}}
            ]}}}"#,
            agg_absent,
        ]));
        let api = mock_api(base);
        let outcome = rt.block_on(api.perform_account_action(None, &delete_req()));
        assert_eq!(
            outcome,
            Ok(AccountMutationOutcome::PlaylistDeleted {
                playlist_id: "PLmock000000000000000".into()
            })
        );
        assert_eq!(captured.lock().unwrap().len(), 2);
        task.abort();

        // Absence from an incomplete paginated list is not proof: the
        // first page lacks the ID but pagination cannot complete, so the
        // outcome stays unconfirmed.
        let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![
            r#"{}"#,
            agg_absent_continued,
            r#"{"error":{"message":"continuation unavailable"}}"#,
        ]));
        let api = mock_api(base);
        let outcome = rt.block_on(api.perform_account_action(None, &delete_req()));
        assert_eq!(
            outcome,
            Ok(AccountMutationOutcome::PlaylistDeleteUnconfirmed {
                playlist_id: "PLmock000000000000000".into()
            })
        );
        assert_eq!(captured.lock().unwrap().len(), 3);
        task.abort();

        // Genuine failures stay visible and never trigger a read-back
        // success claim (or a second delete request).
        for (body, is_status_failure) in [
            (r#"{"status":"STATUS_FAILED"}"#, true),
            (
                r#"{"error":{"message":"You do not own this playlist"}}"#,
                false,
            ),
        ] {
            let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![body]));
            let api = mock_api(base);
            let outcome = rt.block_on(api.perform_account_action(None, &delete_req()));
            if is_status_failure {
                assert!(matches!(outcome, Err(AppError::Unavailable(_))));
            } else {
                assert!(matches!(outcome, Err(AppError::Auth(_))));
            }
            assert_eq!(captured.lock().unwrap().len(), 1);
            task.abort();
        }

        // Invalid playlist ids are refused locally (no request).
        let (base, captured, task) = rt.block_on(serve_capture_sequence(vec![confirmed]));
        let api = mock_api(base);
        let outcome = rt.block_on(api.perform_account_action(
            None,
            &AccountActionKind::DeleteAccountPlaylist {
                playlist_id: "bad id!".into(),
            },
        ));
        assert!(matches!(outcome, Err(AppError::Parse(_))));
        assert!(
            captured.lock().unwrap().is_empty(),
            "no request may be sent for a refused delete"
        );
        task.abort();

        // Signed-out sessions never reach the network.
        let anon = InnerTubeSession::new(None);
        assert!(matches!(
            rt.block_on(anon.perform_account_action(
                None,
                &AccountActionKind::DeleteAccountPlaylist {
                    playlist_id: "PLmock000000000000000".into(),
                }
            )),
            Err(AppError::Auth(_))
        ));
    }
}
