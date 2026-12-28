# Dedicated Shorts Feed — Backend Handoff (for the frontend agent)

Date: 2026-12-28
Base: `main` at `fcd14f2d8ffe5c3718dee8f61c5c574f4832486e` (adaptive navigation sidebar
redesign) plus this phase's working tree.

This phase supplies **backend and application-state support only** for the
sidebar's disabled Shorts entry. The existing immersive Shorts player is
untouched and keeps working exactly as before. The sidebar, the feed page
renderer and the player-surface design are **your** work — this document is
the exact contract to build against.

## 0. What already exists and must keep working

- Existing Shorts opened through Home / Search / Channel pages build their
  finite page context (`collect_shorts_context`) and open the unchanged
  `Route::Shorts(id)` immersive player. Pagination inside that context is
  bounded by the page's own list. **None of this changed** (regression:
  `shorts_feed_page_contexts_keep_their_exact_finite_behavior`).
- The Shorts player (`src/ui/shorts.rs`) is unchanged except for two additive
  members on `ShortsSession` (see §5): `feed_sourced: bool` (defaults `false`)
  and `remaining()` / `extend_context_from_feed()` helpers.

## 1. The verified upstream mechanism (nothing invented)

Live-probed against `www.youtube.com` (WEB client `2.20261222.00.00`) on
2026-12-28 and cross-checked with YouTube.js / yt-dlp sources; fixture shapes
in `src/api/shorts_feed.rs` tests are the captured live shapes:

1. **Seedless discovery (no selected video):** the WEB `guide` response's
   Shorts entry (icon `TAB_SHORTS_CAIRO`) carries
   `serviceEndpoint.reelWatchEndpoint` with
   `inputType: "REEL_WATCH_INPUT_TYPE_SEEDLESS"`,
   `sequenceProvider: "REEL_WATCH_SEQUENCE_PROVIDER_RPC"` and
   `updateKey: "SHORTS_SEEDLESS_ENDPOINT…"`. That is upstream's own sidebar
   click. We copy its request fields verbatim and POST them to
   `reel/reel_item_watch`.
2. The answer carries `status: "REEL_ITEM_WATCH_STATUS_SUCCEEDED"`,
   `replacementEndpoint` (the first Short: `videoId` + portrait thumbnail) and
   `sequenceContinuation` (the genuine sequence token).
3. **Pagination:** POST `reel/reel_watch_sequence` with
   `sequenceParams = <token>` → `entries[]` (each a `command.reelWatchEndpoint`
   with a real Shorts `videoId`, ~8–10 per page) + the next
   `continuationEndpoint.continuationCommand.token`
   (`request: "CONTINUATION_REQUEST_TYPE_REEL_WATCH_SEQUENCE"`).

Explicitly **not** used (all verified invalid or dead):
- `browse` with `browseId: "FEshorts"` — 400 `INVALID_ARGUMENT` on WEB, MWEB
  and ANDROID (live-probed); no major client uses it.
- `/youtubei/v1/reel/reel_watch` — 404 (dead; the current path is
  `reel/reel_item_watch`).
- Duration/aspect-ratio heuristics — classification is structural only
  (a Short is an entry that arrives through the reel sequence carrying a
  `reelWatchEndpoint` with a valid `videoId`).

Upstream behaviors the backend already handles (regressions cover each):
- The same token re-POSTed returns **different** entries (recommendations
  re-roll per call) → cross-page dedup by video id is mandatory.
- A video can repeat across pages → dedup handles it.
- An invalid token returns a JSON `{"error": …}` payload → surfaced as
  `AppError::Unavailable`, never as an "empty feed".

## 2. The new route / action contract

| Piece | Name | Behavior |
| --- | --- | --- |
| Route | `Route::ShortsFeed` | The dedicated feed page (sidebar destination). Activates `YtApp::open_shorts_feed` — a still-valid settled session replays without refetch; otherwise a fresh seedless build starts. The session **survives route changes by design** (an in-flight page completes into it); identity changes (profile/account/region/privacy) reset it. |
| Sidebar action | `UiAction::OpenShortsFeed` | `navigate(Route::ShortsFeed)`. Currently `#[allow(dead_code)]` because the sidebar is yours to wire (the exact pattern the repo used for `UiAction::Stop`). |
| Load-more | `YtApp::shorts_feed_load_more(&ctx)` | Call it at your bottom proximity (e.g. when rendering within a few rows of the end). Self-guarded: single in-flight, exhausted/capped/failed latches. |
| Retry | `UiAction::RetryShortsFeed` (and `retry_current_route` while on the feed route) | Re-arms the failed seed/page through the same genuine token. The placeholder page already wires a Retry button. |
| Player handoff | `UiAction::OpenWatch(id)` with the ShortsFeed route active | Unchanged semantics: `collect_shorts_context` returns the whole feed, the existing player opens `Route::Shorts(id)` with the feed as its context. |

The sidebar's current disabled entry lives in `src/ui/sidebar.rs` (`label:
"Shorts"`, `badge: Some("Unavailable")`, `action: None`). Replace the `None`
action with `UiAction::OpenShortsFeed` and drop the badge when you wire it —
the backend needs no further change. (`SelectTab` cannot express this route:
`BrowseTab` maps to `FE…` browse targets, which the Shorts feed is not.)

## 3. Feed data model (read these, do not rebuild them)

```rust
// src/app/shorts_feed.rs
pub(super) const SHORTS_FEED_MAX_ITEMS: usize = 512;      // bounded memory
pub(super) const SHORTS_FEED_PREFETCH_AHEAD: usize = 3;  // auto-fetch threshold

pub(super) struct ShortsFeedState {
    pub(super) gen_id: u64,                 // generation (stale-answer rejection)
    pub(super) entries: Vec<VideoCard>,     // ordered, deduped, bounded
    pub(super) seen: HashSet<String>,       // applied identities
    pub(super) continuation: Option<String>,// genuine next-page token (None = exhausted)
    pub(super) consumed: HashSet<String>,   // settled tokens (loop prevention)
    pub(super) in_flight: bool,             // a seed or page fetch is running
    pub(super) loaded: bool,                 // the seed settled
    pub(super) failed: bool,                 // last step failed → Retry
    pub(super) capped: bool,                 // session bound reached (terminal)
    pub(super) profile_epoch: u64,          // identity keys — a mismatch never
    pub(super) account_epoch: u64,          //   serves a Back/Forward replay
    pub(super) region: String,
    pub(super) anonymous: bool,            // private session build
}
```

`YtApp.shorts_feed` is the single source of truth. The entries are ordinary
`VideoCard`s with `is_short = true`, a genuine portrait `thumbnail_url` and
empty title/channel (the sequence payload carries no title upstream — never
fabricate one; the player already sources titles from the watch load).

API layer (`src/api/shorts_feed.rs`, re-exported at `crate::api`):

```rust
pub struct ShortsFeedSeed { pub first: VideoCard, pub continuation: Option<String> }
pub struct ShortsFeedPage { pub cards: Vec<VideoCard>, pub continuation: Option<String> }

impl InnerTubeSession {
    pub async fn fetch_shorts_feed_seed(&self, anonymous: bool) -> Result<ShortsFeedSeed, AppError>;
    pub async fn fetch_shorts_feed_page(&self, token: &str, anonymous: bool) -> Result<ShortsFeedPage, AppError>;
}
```

Backend transport (`src/backend.rs`): `Backend::fetch_shorts_feed(gen_id,
anonymous, ctx)` / `Backend::fetch_shorts_feed_continuation(gen_id, token,
anonymous, ctx)` occupy one task slot (at most one request in flight);
answers arrive as `BgMessage::ShortsFeedSeed { epoch, gen_id, result }` and
`BgMessage::ShortsFeedPage { epoch, gen_id, result }` and are applied only
while `epoch == account_epoch && gen_id == shorts_feed.gen_id`.

## 4. State transitions

```
            open / start                     seed settles                 page settles
  Idle ─────────────────▶ Loading ─────────────────────▶ Loaded ─────────────▶ Loaded
                             │  ▲                          │  ▲    (entries grow,
                             │  └── RetryShortsFeed         │  └──  dedup, session
                             ▼                             ▼         context extends)
                        Failed(seed)                   Failed(page)
                       (global error + latch)          (content preserved, latch)
                                                        │
                             exhausted (no continuation upstream, repeated
                             token, or the 512-item cap)  ▼
                                          Loaded ──▶ Exhausted/Capped (terminal)

  Any state ──profile switch / account switch / private toggle / region change──▶ Idle
             (in-flight fetch aborted; generation bumped; late answers rejected)
```

- **Loading** = `in_flight && !loaded`; render skeletons.
- **Failed** = `failed`; render the error + Retry (the seed failure also sets
  the app's global `error` surface, so the offline "back online" path already
  re-enters through `retry_current_route`).
- **Empty but loaded** (seed error or exhausted): render the honest empty
  state — never fabricated content.
- **Back/Forward replay:** `open_shorts_feed` keeps a session whose identity
  keys still match (profile, account, region, privacy) — no refetch.

## 5. Pagination and retry integration

- Call `YtApp::shorts_feed_load_more(ctx)` from your renderer's bottom
  proximity. It no-ops when a page is already in flight, the feed is
  exhausted/capped, or the last step failed.
- **Immersive-player path (already wired, no work for you):** when a Short is
  opened from the feed route, `ShortsSession.feed_sourced` is set; every
  accepted player step then calls `maybe_extend_shorts_feed` which fetches the
  next page automatically once
  `session.remaining() <= SHORTS_FEED_PREFETCH_AHEAD` (3) and the extended
  page appends to the live player context (`extend_context_from_feed`) —
  stepping never hits a wall.
- A failed page latches `failed` but preserves content; `UiAction::RetryShortsFeed`
  re-issues the same genuine token (a failed fetch never consumes it).
- A page whose continuation echoes an already-consumed token ends the feed
  (loop prevention) — exhaustion, not an error.

## 6. Exact instructions to connect the sidebar and the player

1. **Sidebar (`src/ui/sidebar.rs`):** the disabled Shorts entry currently has
   `badge: Some("Unavailable")` and `action: None`. Set
   `action: Some(UiAction::OpenShortsFeed)` (and remove the "Unavailable"
   badge / update the accessible label). Nothing else changes; the route,
   fetches, isolation and pagination all already work.
2. **Feed page renderer (replace the placeholder in `src/app/runner.rs`):**
   the `Route::ShortsFeed` arm currently renders a state-honest placeholder
   (loading spinner / failed + Retry / settled count). Replace it with your
   design. Read `YtApp.shorts_feed` directly (the placeholder uses raw field
   access only to keep its closure borrows disjoint from `offline_ui`; your
   page can use the helper methods `shorts_feed_loading()` /
   `shorts_feed_has_content()` if your closure shape allows, or the fields).
   Use the existing card/thumbnail infrastructure (`ThumbCache`, the Shorts
   portrait thumbnail selection) and `UiAction::OpenWatch(id)` for entry
   clicks — that hands the whole feed to the immersive player automatically.
   Call `shorts_feed_load_more(ctx)` near the end of the rendered list.
3. **Immersive player:** no changes needed — `feed_sourced` contexts already
   auto-extend. The player keeps its exact behavior for every page-sourced
   context (`feed_sourced == false`).
4. **Accessibility / states:** `route_is_empty(Route::ShortsFeed)` and
   `retry_current_route` already cover the feed route (empty = no settled
   content; retry = `retry_shorts_feed`).

## 7. Account and privacy behaviour (already implemented)

| Mode | Request path | Notes |
| --- | --- | --- |
| Signed-in | `post_web` (SAPISIDHASH + visitor, `gl` fixed `US`) | The same authenticated InnerTube client every other feed uses. |
| Guest (signed-out) | `post_web` anonymous context + consent cookie, `gl` = configured content region | The verified anonymous shorts mechanism; region preference respected (live-probed: `gl=JP` vs `gl=US` return completely different feeds). |
| Private session | `post_web_anonymous`: **no** Authorization header, **no** account cookies, **no** cached visitorData; consent cookie only | Isolated anonymous requests; toggling private on/off resets the feed immediately and rebuilds over the current shape when the route is active (same no-manual-refresh contract as the guest Home). |

Nothing about the Shorts feed is ever written to disk (no feed cache, no
history rows) — a reset is complete in memory. Profile switches, account
changes, and region changes all reset the session (identity keys additionally
guard replays), so another profile's personalized feed is never reused.

**Documented upstream behaviour differences:** the endpoint is the same in
all modes; personalization comes from the request context (authenticated vs
anonymous). Signed-in behaviour was not live-tested with real credentials on
Linux (no account in the sandbox) — the request shape is identical to every
other authenticated feed call in the app. The sequence entries carry no
title/channel metadata upstream; the player's watch load provides them.

## 8. Known limitations

- **Session bound:** one continuous feed session holds at most 512 entries;
  reaching the cap ends pagination honestly (`capped`). A fresh activation
  rebuilds from current recommendations.
- **Token-less metadata:** sequence entries carry only `videoId` + portrait
  thumbnail (no title/author) — cards are honest and empty until the watch
  load fills the player surface.
- **No offline cache:** the Shorts feed is never persisted; offline shows the
  failed/retry state (by design — private-safe and simple; extend deliberately
  if offline shorts become a requirement).
- **Re-rolled recommendations:** retrying a token returns different items
  (upstream behaviour); dedup keeps the list clean but retry is not
  idempotent by design.
- **Placeholder page:** `Route::ShortsFeed` renders a state surface until the
  frontend phase lands.

## 9. Automated test outcomes (Linux sandbox, this phase)

- `cargo test --locked` (full suite): see PROGRESS.md for the recorded counts
  — all pass, including the 24 new dedicated tests (11 API parsing, 12 app
  state, 1 anonymous-request isolation).
- New regressions (names): `shorts_feed_initial_discovery_loads_seed_and_arms_pagination`,
  `shorts_feed_initial_discovery_failure_is_retryable`,
  `shorts_feed_pagination_appends_in_order_and_dedups_across_pages`,
  `shorts_feed_network_failure_is_retryable_with_content_preserved`,
  `shorts_feed_repeated_continuation_token_is_an_honest_terminal_state`,
  `shorts_feed_stale_answers_are_rejected_by_generation`,
  `shorts_feed_profile_switch_isolates_sessions_and_rejects_late_answers`,
  `shorts_feed_private_session_is_anonymous_and_isolated`,
  `shorts_feed_player_context_spans_the_feed_and_auto_extends_near_end`,
  `shorts_feed_page_contexts_keep_their_exact_finite_behavior`,
  `shorts_feed_bounded_session_ends_honestly_at_the_cap`,
  `shorts_feed_route_replay_keeps_a_valid_session_without_refetch`,
  `post_web_anonymous_never_leaks_signed_in_credentials_and_keeps_region`,
  plus the 11 `src/api/shorts_feed.rs` parser tests.
- **Windows runtime verification was NOT performed** (Linux sandbox; no
  Windows runner) — the network contract itself was live-verified against
  `www.youtube.com` from the sandbox (see PROGRESS.md).
