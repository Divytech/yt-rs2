//! FP4.6C: authenticated Google-account subscription status parsing.
//!
//! Verified response structures (see PROGRESS.md, FP4.6C):
//! - Watch (`next`) responses carry
//!   `contents.twoColumnWatchNextResults.results.results.contents[].videoSecondaryInfoRenderer
//!   .subscribeButton.subscribeButtonRenderer` with `subscribed: bool` and `channelId`
//!   (live-verified anonymously: the renderer exists with `subscribed: false` and a
//!   `logged_in: "0"` response context).
//! - Channel (`browse`) responses carry the state in the modern header actions slot
//!   `header.pageHeaderRenderer.content.pageHeaderViewModel.actions
//!   .flexibleActionsViewModel.actionsRows[].actions[].subscribeButtonViewModel
//!   .subscribeButtonContent.subscribeState.subscribed` — `actions` is a single
//!   OBJECT, live-verified (2026-12-26, anonymous WEB `browse`): the anonymous variant
//!   occupies the same slot with a plain `buttonViewModel` sign-in prompt, and the
//!   signed-in `subscribeButtonViewModel` shape follows the maintained YouTube.js
//!   `SubscribeButtonView` parser (its `channelId` sits at the view-model top level).
//!   An array form of `actions` is tolerated defensively. The legacy
//!   `header.c4TabbedHeaderRenderer.subscribeButton.subscribeButtonRenderer.subscribed`
//!   path is kept as a fallback (the same renderer family the watch page still ships).
//! - InnerTube responses self-declare whether they were answered logged-in via
//!   `responseContext.serviceTrackingParams[].params[]` entries
//!   `{ key: "logged_in", value: "0" | "1" }` (live-verified).
//!
//! Only statuses from responses answered logged-in are accepted; anything else maps to
//! `None` (Unknown / unavailable) — never a fabricated value.

use serde_json::Value;

use super::links::is_channel_id;

/// Whether the response says it was answered for a logged-in session
/// (`responseContext.serviceTrackingParams[].params[]` `logged_in` = "1").
pub(crate) fn response_logged_in(response: &Value) -> bool {
    response["responseContext"]["serviceTrackingParams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|section| section["params"].as_array())
        .flatten()
        .any(|param| {
            param["key"].as_str() == Some("logged_in") && param["value"].as_str() == Some("1")
        })
}

/// Extract the authenticated subscription state of `channel_id` from a channel
/// `browse` response header. `Some(true)` = subscribed, `Some(false)` = not
/// subscribed, `None` = not established (answered signed-out, missing metadata or
/// channel mismatch — the caller must show Unknown, never guess).
pub(crate) fn channel_subscription(response: &Value, channel_id: &str) -> Option<bool> {
    if !is_channel_id(channel_id) || !response_logged_in(response) {
        return None;
    }
    // Legacy layout: `c4TabbedHeaderRenderer.subscribeButton.subscribeButtonRenderer`.
    let legacy =
        &response["header"]["c4TabbedHeaderRenderer"]["subscribeButton"]["subscribeButtonRenderer"];
    if legacy.is_object() {
        return renderer_subscription(legacy, channel_id);
    }
    // Modern layout: `pageHeaderViewModel.actions.flexibleActionsViewModel
    // .actionsRows[].actions[].subscribeButtonViewModel`. `actions` is a single
    // object in live responses (verified 2026-12-26); an array form is tolerated
    // defensively so a future layout flip cannot silently break the walk.
    let actions_slot =
        &response["header"]["pageHeaderRenderer"]["content"]["pageHeaderViewModel"]["actions"];
    let mut rows: Vec<&Value> = Vec::new();
    if let Some(actions) = actions_slot.as_array() {
        for action in actions {
            if let Some(action_rows) = action["flexibleActionsViewModel"]["actionsRows"].as_array()
            {
                rows.extend(action_rows.iter());
            }
        }
    } else if let Some(action_rows) =
        actions_slot["flexibleActionsViewModel"]["actionsRows"].as_array()
    {
        rows.extend(action_rows.iter());
    }
    for row in rows {
        let Some(items) = row["actions"].as_array() else {
            continue;
        };
        for item in items {
            let view_model = &item["subscribeButtonViewModel"];
            if !view_model.is_object() {
                continue;
            }
            // channelId must match when present; a mismatched renderer is rejected.
            let stated = view_model["channelId"].as_str().unwrap_or(channel_id);
            if !is_channel_id(stated) || stated != channel_id {
                continue;
            }
            if let Some(subscribed) =
                view_model["subscribeButtonContent"]["subscribeState"]["subscribed"].as_bool()
            {
                return Some(subscribed);
            }
        }
    }
    None
}

/// Extract the authenticated subscription state from a watch (`next`) response.
/// Returns `(channelId, subscribed)` only when the response was answered logged-in and
/// carries a well-formed subscribe button for the video's channel — either the current
/// `subscribeButtonRenderer` (live-verified shape) or the `subscribeButtonViewModel`
/// view-model family the channel header already migrated to (same `channelId` +
/// `subscribeButtonContent.subscribeState.subscribed` semantics).
pub(crate) fn watch_subscription(response: &Value) -> Option<(String, bool)> {
    if !response_logged_in(response) {
        return None;
    }
    let contents =
        response["contents"]["twoColumnWatchNextResults"]["results"]["results"]["contents"]
            .as_array()?;
    for item in contents {
        let secondary = &item["videoSecondaryInfoRenderer"];
        if !secondary.is_object() {
            continue;
        }
        let button = &secondary["subscribeButton"];
        let renderer = &button["subscribeButtonRenderer"];
        if renderer.is_object() {
            let channel_id = renderer["channelId"].as_str()?;
            if !is_channel_id(channel_id) {
                return None;
            }
            let subscribed = renderer["subscribed"].as_bool()?;
            return Some((channel_id.to_owned(), subscribed));
        }
        let view_model = &button["subscribeButtonViewModel"];
        if view_model.is_object() {
            let channel_id = view_model["channelId"].as_str()?;
            if !is_channel_id(channel_id) {
                return None;
            }
            let subscribed =
                view_model["subscribeButtonContent"]["subscribeState"]["subscribed"].as_bool()?;
            return Some((channel_id.to_owned(), subscribed));
        }
    }
    None
}

/// A `subscribeButtonRenderer`'s `subscribed` flag, accepted only for the channel
/// being browsed (the renderer's `channelId` must match when present).
fn renderer_subscription(renderer: &Value, channel_id: &str) -> Option<bool> {
    let stated = renderer["channelId"].as_str().unwrap_or(channel_id);
    if !is_channel_id(stated) || stated != channel_id {
        return None;
    }
    renderer["subscribed"].as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CID: &str = "UCSMOQeBJ2RAnuFungnQOxLg";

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

    fn subscribe_button_renderer(subscribed: bool, channel_id: &str) -> Value {
        json!({
            "buttonText": {"runs": [{"text": if subscribed { "Subscribed" } else { "Subscribe" }}]},
            "subscribed": subscribed,
            "enabled": true,
            "type": "FREE",
            "channelId": channel_id,
            "subscribedButtonText": {"runs": [{"text": "Subscribed"}]},
            "unsubscribeButtonText": {"runs": [{"text": "Unsubscribe"}]}
        })
    }

    /// Modern signed-in channel header (subscribeButtonViewModel shape per the
    /// YouTube.js `SubscribeButtonView` parser). `actions` is a single OBJECT —
    /// live-verified shape (2026-12-26): the anonymous variant occupies the same
    /// slot with a plain `buttonViewModel` sign-in prompt.
    fn modern_header(subscribed: bool) -> Value {
        json!({
            "header": {"pageHeaderRenderer": {"pageTitle": "Blender", "content": {
                "pageHeaderViewModel": {
                    "title": {"dynamicTextViewModel": {"text": {"content": "Blender"}}},
                    "actions": {
                        "flexibleActionsViewModel": {"actionsRows": [
                            {"actions": [
                                {"subscribeButtonViewModel": {
                                    "channelId": CID,
                                    "isSignedOut": false,
                                    "subscribeButtonContent": {
                                        "buttonText": if subscribed { "Subscribed" } else { "Subscribe" },
                                        "subscribeState": {"subscribed": subscribed},
                                        "onTapCommand": {"subscribeEndpoint": {"channelIds": [CID]}}
                                    },
                                    "unsubscribeButtonContent": {
                                        "buttonText": "Unsubscribe",
                                        "subscribeState": {"subscribed": !subscribed}
                                    }
                                }}
                            ]}
                        ]}
                    }
                }
            }}}
        })
    }

    #[test]
    fn parses_subscribed_state_from_modern_channel_header() {
        let mut response = modern_header(true);
        response["responseContext"] = logged_in_ctx(true)["responseContext"].clone();
        assert_eq!(channel_subscription(&response, CID), Some(true));
    }

    #[test]
    fn parses_unsubscribed_state_from_modern_channel_header() {
        let mut response = modern_header(false);
        response["responseContext"] = logged_in_ctx(true)["responseContext"].clone();
        assert_eq!(channel_subscription(&response, CID), Some(false));
    }

    #[test]
    fn parses_subscribed_state_from_legacy_c4_header() {
        let response = json!({
            "responseContext": logged_in_ctx(true)["responseContext"],
            "header": {"c4TabbedHeaderRenderer": {
                "title": "Blender",
                "subscribeButton": {"subscribeButtonRenderer":
                    subscribe_button_renderer(true, CID)}
            }}
        });
        assert_eq!(channel_subscription(&response, CID), Some(true));
    }

    #[test]
    fn channel_status_is_unknown_when_answered_signed_out() {
        // Signed-out answers still ship a subscribe button renderer (live-verified:
        // anonymous responses show `subscribed: false` next to `logged_in: "0"`),
        // so it must never be mistaken for the account's state.
        let response = json!({
            "responseContext": logged_in_ctx(false)["responseContext"],
            "header": {"c4TabbedHeaderRenderer": {
                "title": "Blender",
                "subscribeButton": {"subscribeButtonRenderer":
                    subscribe_button_renderer(false, CID)}
            }}
        });
        assert_eq!(channel_subscription(&response, CID), None);
    }

    #[test]
    fn channel_status_is_unknown_without_subscribe_metadata() {
        let mut response = logged_in_ctx(true);
        response["header"] = json!({"pageHeaderRenderer": {"pageTitle": "Blender"}});
        assert_eq!(channel_subscription(&response, CID), None);
    }

    #[test]
    fn channel_status_is_rejected_on_channel_mismatch() {
        let mut response = modern_header(true);
        response["responseContext"] = logged_in_ctx(true)["responseContext"].clone();
        let other = "UCXuqSBlHAE6Xw-yeJA0Tunw";
        // Ask for a different channel than the renderer speaks about.
        assert_eq!(channel_subscription(&response, other), None);

        // Legacy renderer whose channelId disagrees with the browsed channel.
        let legacy = json!({
            "responseContext": logged_in_ctx(true)["responseContext"],
            "header": {"c4TabbedHeaderRenderer": {
                "subscribeButton": {"subscribeButtonRenderer":
                    subscribe_button_renderer(true, other)}
            }}
        });
        assert_eq!(channel_subscription(&legacy, CID), None);
    }

    #[test]
    fn channel_status_is_unknown_for_invalid_channel_id() {
        let mut response = modern_header(true);
        response["responseContext"] = logged_in_ctx(true)["responseContext"].clone();
        assert_eq!(channel_subscription(&response, "@handle"), None);
    }

    /// The anonymous `buttonViewModel` sign-in prompt occupying the same actions
    /// slot must never be mistaken for a subscription state (live-verified shape).
    #[test]
    fn channel_status_is_unknown_for_anonymous_button_view_model() {
        let response = json!({
            "responseContext": logged_in_ctx(true)["responseContext"],
            "header": {"pageHeaderRenderer": {"content": {"pageHeaderViewModel": {
                "actions": {"flexibleActionsViewModel": {"actionsRows": [
                    {"actions": [{"buttonViewModel": {
                        "title": "Subscribe",
                        "onTap": {"innertubeCommand": {"signInEndpoint": {"nextPageUrl": "https://www.youtube.com/sign_in"}}}
                    }}]}
                ]}}
            }}}}
        });
        assert_eq!(channel_subscription(&response, CID), None);
    }

    /// An array-shaped `actions` slot is tolerated defensively (both forms must
    /// yield the verified state).
    #[test]
    fn channel_status_tolerates_array_actions_slot() {
        let mut response = modern_header(true);
        response["responseContext"] = logged_in_ctx(true)["responseContext"].clone();
        // Reshape `actions` from the live object form into an array wrapper.
        let object_form =
            response["header"]["pageHeaderRenderer"]["content"]["pageHeaderViewModel"]["actions"]
                .clone();
        response["header"]["pageHeaderRenderer"]["content"]["pageHeaderViewModel"]["actions"] =
            json!([object_form]);
        assert_eq!(channel_subscription(&response, CID), Some(true));
    }

    /// Watch (`next`) response carrying a `videoSecondaryInfoRenderer` with the
    /// given subscribe button renderer (or none).
    fn watch_response(subscribe_button: Option<Value>) -> Value {
        let secondary = match subscribe_button {
            Some(button) => json!({
                "owner": {"videoOwnerRenderer": {"title": {"runs": [{"text": "Blender"}]}}},
                "subscribeButton": {"subscribeButtonRenderer": button}
            }),
            None => json!({"owner": {}}),
        };
        json!({
            "responseContext": logged_in_ctx(true)["responseContext"],
            "contents": {
                "twoColumnWatchNextResults": {
                    "results": {"results": {"contents": [
                        {"videoPrimaryInfoRenderer": {"title": {"runs": [{"text": "Film"}]}}},
                        {"videoSecondaryInfoRenderer": secondary}
                    ]}}
                }
            }
        })
    }

    #[test]
    fn parses_subscription_from_watch_response() {
        let response = watch_response(Some(subscribe_button_renderer(true, CID)));
        assert_eq!(watch_subscription(&response), Some((CID.to_owned(), true)));
    }

    #[test]
    fn parses_unsubscribed_from_watch_response() {
        let response = watch_response(Some(subscribe_button_renderer(false, CID)));
        assert_eq!(watch_subscription(&response), Some((CID.to_owned(), false)));
    }

    #[test]
    fn watch_status_is_unknown_when_answered_signed_out() {
        let mut response = watch_response(Some(subscribe_button_renderer(false, CID)));
        response["responseContext"] = logged_in_ctx(false)["responseContext"].clone();
        assert_eq!(watch_subscription(&response), None);
    }

    #[test]
    fn watch_status_is_unknown_without_subscribe_button() {
        let response = watch_response(None);
        assert_eq!(watch_subscription(&response), None);
    }

    #[test]
    fn watch_status_rejects_invalid_channel_id() {
        let response = watch_response(Some(subscribe_button_renderer(true, "@Blender")));
        assert_eq!(watch_subscription(&response), None);
    }

    /// The watch `subscribeButton` slot may follow the channel header's migration to
    /// the `subscribeButtonViewModel` family (same verified fields: top-level
    /// `channelId` + `subscribeButtonContent.subscribeState.subscribed`).
    #[test]
    fn parses_subscription_from_watch_view_model_button() {
        let response = json!({
            "responseContext": logged_in_ctx(true)["responseContext"],
            "contents": {
                "twoColumnWatchNextResults": {
                    "results": {"results": {"contents": [
                        {"videoPrimaryInfoRenderer": {"title": {"runs": [{"text": "Film"}]}}},
                        {"videoSecondaryInfoRenderer": {
                            "owner": {"videoOwnerRenderer": {"title": {"runs": [{"text": "Blender"}]}}},
                            "subscribeButton": {"subscribeButtonViewModel": {
                                "channelId": CID,
                                "subscribeButtonContent": {
                                    "buttonText": "Subscribed",
                                    "subscribeState": {"subscribed": true}
                                },
                                "unsubscribeButtonContent": {
                                    "buttonText": "Unsubscribe",
                                    "subscribeState": {"subscribed": false}
                                }
                            }}
                        }}
                    ]}}
                }
            }
        });
        assert_eq!(watch_subscription(&response), Some((CID.to_owned(), true)));
    }

    /// A `buttonViewModel` sign-in prompt in the watch subscribe slot (the
    /// signed-out shape) must never produce a state, even when answered logged-in
    /// by mistake — no verifiable `subscribed` field exists.
    #[test]
    fn watch_status_is_unknown_for_button_view_model_without_state() {
        let response = json!({
            "responseContext": logged_in_ctx(true)["responseContext"],
            "contents": {
                "twoColumnWatchNextResults": {
                    "results": {"results": {"contents": [
                        {"videoSecondaryInfoRenderer": {
                            "owner": {},
                            "subscribeButton": {"buttonViewModel": {"title": "Subscribe"}}
                        }}
                    ]}}
                }
            }
        });
        assert_eq!(watch_subscription(&response), None);
    }
}
