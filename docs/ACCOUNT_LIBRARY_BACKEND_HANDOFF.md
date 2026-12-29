# Google Account Library Backend Handoff (Playlists & Liked Videos)

**Date:** 2026-12-29 · **Baseline `main` SHA:** `be5adfdf5d356d43df38c20a8f4bebd96d9328a2`
(`docs(issues): log Shorts share link using watch URL (Medium)`)
**Scope:** Backend + application state only. The sidebar's `Playlists` and
`Liked videos` entries stay disabled; no frontend renderer was built. This
document is the full contract for the frontend phase.

---

## 1. Verified upstream endpoint contracts

Everything below was verified live against `www.youtube.com` with the WEB
InnerTube client on 2026-12-29 (the same request shape `post_web` already
uses) and cross-checked against the maintained YouTube.js client
(LuanRT). No browse ID, token or metadata was invented.

| Destination | Request | Evidence |
| --- | --- | --- |
| Account Playlists | `browse` `{"browseId": "FEplaylist_aggregation"}` | `navigation/resolve_url` for youtube.com's own `https://www.youtube.com/feed/playlists` answers `browseEndpoint.browseId = "FEplaylist_aggregation"` (rootVe 6827, `WEB_PAGE_TYPE_BROWSE`); identical to YouTube.js `Innertube.getPlaylists()`. Anonymous probe answers `401 UNAUTHENTICATED` ("Request is missing required authentication credential") — a valid target that genuinely requires the signed-in session. |
| Liked videos | `browse` `{"browseId": "VLLL"}` | `navigation/resolve_url` for `https://www.youtube.com/playlist?list=LL` answers `browseEndpoint.browseId = "VLLL"`; the same `VL` playlist family as the already live-verified `VLWL` (Watch Later) target this codebase ships. Anonymous probe answers an ERROR alert `"The playlist does not exist."` with `logged_in: "0"` — a per-account playlist. |
| Pagination (both) | `browse` `{"continuation": <token>}` | The standard browse continuation path the playlist-detail pages already use (`discover_next`): answers arrive as `onResponseReceivedActions[].appendContinuationItemsAction.continuationItems`; a terminal response without a new token ends pagination cleanly (WIN-FP2-001). |

Rejected candidates (verified live, never used): `FEmy_playlists` is **not**
a valid browse target (`400 INVALID_ARGUMENT`, same as the known-invalid
`FEshorts` control). `FElibrary` exists (the "You" page) but is the generic
library page, not the dedicated playlists destination youtube.com's own
URL resolves to.

Response parsing reuses the existing playlist infrastructure unchanged:

- **Playlists list** — the app's single typed document-order walk
  (`collect_feed_entries`) parses `playlistRenderer` /
  `gridPlaylistRenderer` / `compactPlaylistRenderer` and
  `lockupViewModel` PLAYLIST/MIX lockups with their genuine metadata
  (title, owner, video count, thumbnail), in upstream order. `RD…` ids
  and MIX lockups classify structurally as mixes (never title-based).
- **Liked list** — the WIN-FP2-001-scoped `playlistVideoListRenderer`
  walk (`parse_playlist_cards`) parses `playlistVideoRenderer` entries
  with title/channel/duration/thumbnail; unavailable entries stay as
  honest `[Deleted video]` placeholders; **legitimate repeated entries
  are preserved** (no video-id de-duplication); a Short is classified
  **structurally** by `navigationEndpoint.reelWatchEndpoint` — never a
  duration or aspect-ratio heuristic.
- **Signed-out trap** — a page with no entries answered `logged_in: "0"`
  surfaces as `AppError::Auth`, never as a fake empty account ("The
  playlist does not exist." / the 401 payload).

## 2. New routes, actions and data models

### Routes (`src/app/state.rs`)

- `Route::AccountPlaylists` — the account playlists page.
- `Route::AccountLikedVideos` — the liked-videos page.
- `route_is_empty` / `retry_current_route` / `activate_route` are wired;
  the TRACE route labels are `account_playlists` / `account_liked_videos`.

### UI actions (`src/ui/helpers.rs`)

| Action | Meaning |
| --- | --- |
| `OpenAccountPlaylists` | Navigate to `Route::AccountPlaylists`. |
| `OpenAccountLikedVideos` | Navigate to `Route::AccountLikedVideos`. |
| `RetryAccountPlaylists` | Re-arm the failed playlists step (initial page restarts the build; failed pagination re-issues the same genuine token). |
| `RetryAccountLikedVideos` | Same for liked videos. |

The two `Open*` actions are `#[allow(dead_code)]` forward contracts — the
sidebar entries stay disabled until the frontend phase (the exact pattern
`OpenShortsFeed` followed).

### Data models (`src/api/account_library.rs`)

```rust
pub struct PlaylistEntry {            // one playlists-list row
    pub link: DiscoveryLink,           // title / RemoteTarget::Playlist(id) /
                                      //   owner / video_count / thumb_url
    pub is_mix: bool,                  // structural RD… / MIX classification
}
pub struct AccountPlaylistsPage {     // one page
    pub playlists: Vec<PlaylistEntry>, // upstream order
    pub continuation: Option<String>,  // genuine upstream token only
}
pub struct AccountLikedPage {         // one page
    pub cards: Vec<VideoCard>,        // upstream order, repeats preserved,
                                      //   structural is_short
    pub continuation: Option<String>,
}
```

### App state (`src/app/account_library.rs`)

`YtApp.account_playlists: AccountPlaylistsState` and
`YtApp.account_liked: AccountLikedState`:

- `entries`, `continuation`, `consumed` (settled tokens), `seen`
  (playlists only — target-keyed), `in_flight`, `loaded`, `failed`,
  `capped`, `gen_id`, `account_epoch`, `profile_epoch`.
- **Bounded memory:** `ACCOUNT_LIBRARY_MAX_ITEMS = 512` per session; the
  bound ends pagination honestly (`capped`), never silently.

### Backend transport (`src/backend.rs`)

- `BgMessage::{AccountPlaylistsPage, AccountPlaylistsMore,
  AccountLikedPage, AccountLikedMore}` — each carries `epoch` +
  `gen_id`; both must match the current app state or the answer is
  dropped.
- One task slot per destination (`account_playlists`, `account_liked`):
  at most one request per destination is ever in flight; a new request
  aborts the previous one.
- `Backend::{fetch_account_playlists, fetch_account_playlists_continuation,
  fetch_account_liked, fetch_account_liked_continuation,
  abort_account_playlists, abort_account_liked}`.
- **Nothing here touches the public/guest feed caches** — the answers are
  never persisted and never enter `CachedFeed`.

## 3. Pagination contract

`YtApp::account_playlists_load_more(ctx)` / `account_liked_load_more(ctx)`
are the renderer's bottom-proximity hooks (the same forward-contract
pattern as `shorts_feed_load_more` — currently `#[allow(dead_code)]` until
the frontend phase). Guards: single-flight, exhausted (`continuation` is
`None`), capped, failed (Retry re-arms), and a settled token is never
re-followed in one session (loop prevention). Playlists append
de-duplicated by target across pages; liked videos append in exact
upstream order with **no video-id de-duplication** so legitimate repeated
entries are preserved. Duplicate delivered responses are rejected by the
`in_flight` gate (an answer only applies while its request is in flight).

## 4. Account isolation

- **Local vs account separation** — the account sessions live on `YtApp`
  and never write to the local `Playlists` / `Favorites` / `Watch Later`
  collections; opening an account playlist routes through the existing
  playlist-detail functionality (`Route::Remote(RemoteTarget::Playlist(id),
  _)`) unchanged, so public, unlisted and authorized private playlists all
  resolve through the same credentialed browse the page always used.
- **Account isolation** — sign-in, sign-out and account switches call
  `reset_account_playlists()` / `reset_account_liked()` (via
  `reset_account_session_ui`): content, pagination, in-flight fetches and
  generation go with the account. Every asynchronous answer is rejected
  unless both the account epoch and session generation still match.
- **Profile isolation** — profile switches reset both sessions
  (`clear_profile_view`); an active account route rebuilds on the next
  activation, and the frame loop's dead-session guard rebuilds it even
  without navigation.
- **Private sessions** — entering private mode drops both sessions
  immediately; the routes render their honest unavailable state and
  **never issue a credentialed request** while private (the same
  restriction that keeps the account avatar and history reporting off).
  Leaving private mode re-enables the build.
- **Nothing is persisted** — no account library content ever reaches disk
  or the guest/public caches.

## 5. Frontend integration contract (the next agent's work)

1. Enable the sidebar's `Playlists` entry (`src/ui/sidebar.rs`, currently
   `badge: Some("Unavailable")`, `action: None`) →
   `action: Some(UiAction::OpenAccountPlaylists)`, `selected` driven by a
   new `NavBarProps` field, exactly like the Shorts entry was wired.
2. Same for `Liked videos` → `UiAction::OpenAccountLikedVideos`.
3. Replace the state-honest placeholder surfaces
   (`src/ui/account_library.rs::account_playlists_state_view` /
   `account_liked_state_view`) with the real renderer:
   - Loading: `app.account_playlists_loading()` /
     `app.account_liked_loading()`.
   - Empty: `loaded && entries.is_empty()`.
   - Failed: `failed` (initial or pagination) → Retry button emits
     `RetryAccountPlaylists` / `RetryAccountLikedVideos`.
   - Unavailable: signed-out or private session → the honest sign-in
     surface (no request ever fires).
   - Bottom proximity → `account_playlists_load_more(ctx)` /
     `account_liked_load_more(ctx)`.
   - Playlist rows → `UiAction::OpenRemote(link.target.clone())`.
   - Liked rows → `UiAction::OpenWatch(id)` — `open_watch` already routes
     a structurally-classified Short into the immersive Shorts player
     with the liked list as its player context (`collect_shorts_context`).
   - Pagination states: `continuation.is_some()` = more available;
     `capped` = honest session bound; `consumed`-guarded retry re-issues
     the same genuine token.

## 6. Test results (Linux sandbox)

On top of `main` `be5adfd`:

- `cargo fmt --check`: pass (`0` diffs).
- `cargo check --locked --all-targets`: exit `0` — only the **5
  pre-existing Linux-only baseline warnings** (win_shell dead code +
  `ui/mod.rs` unused import), unchanged from the fresh-`main` baseline
  recorded before any edit.
- `cargo clippy --locked --all-targets -- -D warnings`: fails on exactly
  the **5 pre-existing Linux-only baseline findings** — **zero new
  findings**.
- `cargo test --locked`: **640 passed; 0 failed; 0 ignored** (607 prior +
  33 new: 14 API parsing/pagination tests in
  `src/api/account_library.rs`, 19 app-state tests in
  `src/app/tests.rs::account_library_tests`).
- `cargo build --release --locked`: pass (sandbox-only
  `CARGO_PROFILE_RELEASE_LTO=off` /
  `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` environment overrides; the
  production release profile in `Cargo.toml` is untouched).

New test coverage (focused regression tests):

- Account playlist parsing (ordered entries, genuine metadata, structural
  mix classification, lockup + renderer families, non-playlist content
  skipped honestly).
- Liked-video parsing (order, structural Shorts flags, unavailable
  placeholders, legitimate repeats preserved).
- Pagination and continuation handling (single-flight, order, upstream
  token-only, exhausted terminal state, loop prevention, bounded
  sessions).
- Private playlist authorization handling (opening an account playlist
  routes through the existing `Route::Remote` playlist-detail path).
- Duplicate-response prevention (in-flight gate; both destinations).
- Network failure and retry (initial + pagination, content preserved,
  token re-issued).
- Account/profile isolation (stale epoch/generation rejection, sign-out,
  profile switch, warm replay).
- Private-session restrictions (no fetch, content dropped, honest
  unavailable state, re-enable on exit).
- Existing local library compatibility (local collections untouched).

## 7. Outstanding limitations

- **Frontend not built:** the sidebar entries remain disabled and the
  routes render state-honest placeholder surfaces (this phase is backend
  + application state only, by scope).
- **Session bound:** 512 entries per session (bounded memory; a fresh
  activation rebuilds). Very large accounts page through 512 items then
  end honestly (`capped`).
- **No playlist-item enumeration in the list session:** opening a
  playlist uses the existing playlist-detail functionality and its
  pagination — items were not re-implemented here.
- **Signed-in shape unverified live:** the signed-in `FEplaylist_aggregation`
  / `VLLL` response bodies could not be captured without credentials in
  this sandbox; the parsers cover the renderer families YouTube.js
  documents for these pages plus the shapes this codebase already parses
  for `VLWL`/History, and treat unknown renderers as honest empties
  (never fabricated). A signed-in smoke check on Windows is the natural
  follow-up.
- **Windows verification:** not performed (no Windows runner in this
  sandbox; do not claim it). The 5 baseline Linux-only warnings remain
  documented in KNOWN_ISSUES.md.
