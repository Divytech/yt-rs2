# Google Account Playlist Management Handoff (Create · Add · Remove)

**Date:** 2026-12-29 · **Baseline `main` SHA:**
`e47760f7154644ef69db1ef39195707976b3e565`
(`fix(account): resolve E0502 borrow in account_library UI + mark frontend PASS`)
**Scope:** Backend + application state only, extending the existing read-only
account library ([docs/ACCOUNT_LIBRARY_BACKEND_HANDOFF.md](ACCOUNT_LIBRARY_BACKEND_HANDOFF.md))
and its shipped frontend. No frontend dialog or menu was implemented, no
local playlist management was touched, Watch Later / Liked videos behaviour
is unchanged for single user actions, and no playlist rename / deletion /
reordering was added.

---

## 1. Verified API contracts and research sources

Per the mandatory research rule, nothing below was guessed. Contracts were
read directly from the sources and cross-checked between **two independent,
maintained live implementations** of the same InnerTube endpoints:

| Operation | Contract | Evidence |
| --- | --- | --- |
| Create playlist | `POST playlist/create` with `{"title": <str>, "privacyStatus": "PUBLIC" \| "UNLISTED" \| "PRIVATE"}`; the confirmed response carries the genuine new playlist ID as a top-level `"playlistId"` (fallback shapes: `actions[].createPlaylistAction.playlistId`) | [YouTube.js `PlaylistManager.create`](https://github.com/LuanRT/YouTube.js/blob/main/src/core/managers/PlaylistManager.ts) builds `createPlaylistServiceEndpoint`; [`CreatePlaylistServiceEndpoint.getApiPath()`](https://github.com/LuanRT/YouTube.js/blob/main/src/parser/classes/endpoints/CreatePlaylistServiceEndpoint.ts) = `playlist/create` with `title` / `privacyStatus` / `videoIds`; the response ID is read as `response.data.playlistId`. The [PlaylistPlus user-script](https://greasyfork.org/en/scripts/574930-playlistplus) (live) posts `playlist/create` and parses `resp?.playlistId \|\| resp?.actions?.[0]?.createPlaylistAction?.playlistId \|\| …` |
| Add video to playlist | `POST browse/edit_playlist` with `{"playlistId", "actions": [{"action": "ACTION_ADD_VIDEO", "addedVideoId"}]}`; success answers `{"status": "STATUS_SUCCEEDED"}` | Already live-verified in this codebase (`AccountActionKind::AddToPlaylist`, `src/api/enrich.rs`, with its own mock-HTTP tests); identical to YouTube.js `addVideos` and PlaylistPlus `mutator.addVideos` |
| Remove specific playlist entry | `POST browse/edit_playlist` with `{"playlistId", "actions": [{"action": "ACTION_REMOVE_VIDEO", "setVideoId"}]}` — keyed by the **per-occurrence** `setVideoId`, never the video ID | YouTube.js `removeVideos` maps each matching occurrence to `{"action": "ACTION_REMOVE_VIDEO", "setVideoId": video.key('set_video_id')}`; PlaylistPlus `removeVideos` batches the same shape. `setVideoId` is parsed from each `playlistVideoRenderer` (YouTube.js [`PlaylistVideo.set_video_id = data?.setVideoId`](https://github.com/LuanRT/YouTube.js/blob/main/src/parser/classes/PlaylistVideo.ts)) |
| Playlist editability flag | `playlistVideoListRenderer.isEditable` on the playlist detail (`browse VL…`) response | YouTube.js [`PlaylistVideoList.is_editable = data.isEditable`](https://github.com/LuanRT/YouTube.js/blob/main/src/parser/classes/PlaylistVideoList.ts); `PlaylistManager.removeVideos` refuses when `!playlist.info.is_editable` |
| Eligible destination list | `browse FEplaylist_aggregation` — the already-live account playlists list | PlaylistPlus `loadOwnedPlaylists()` reads the same feed for its destination picker; YouTube.js `getPlaylists()` is the same target (live-verified in the previous phase) |

**Duplicate entries (verified upstream behaviour):** one playlist can hold
multiple occurrences of the same video — each occurrence carries its own
`setVideoId` (that is exactly why removal is keyed by `setVideoId`), and
YouTube.js `removeVideos` handles a video ID matching several occurrences.
`ACTION_ADD_VIDEO` is sent unconditionally by both reference clients (no
client-side duplicate check), and the account-library phase already
verified that genuine upstream playlists legitimately contain repeated
entries. yt-rs therefore performs **no client-side duplicate rejection**: an
add of an already-present video follows upstream behaviour, and the
confirmed result is reported honestly.

Rejected candidates (never used): the YouTube Data API v3
(`playlists.insert` / `playlistItems.insert`) — different auth surface,
not the InnerTube session this app uses; `playlist/edit` dialogs — not
present in either reference client.

## 2. New actions and application-state interfaces

### API layer (`src/api/enrich.rs`)

```rust
pub enum PlaylistPrivacy { Public, Unlisted, Private }  // as_str():
                                    // "PUBLIC" | "UNLISTED" | "PRIVATE"
pub enum AccountActionKind {
    // …existing Like / RemoveLike / Dislike / Subscribe / Unsubscribe /
    //    AddToPlaylist { playlist_id, video_id }…
    CreateAccountPlaylist { title: String, privacy: PlaylistPrivacy },
    RemoveFromAccountPlaylist { playlist_id: String, set_video_id: String },
}
pub enum AccountMutationOutcome { Applied, PlaylistCreated { playlist_id } }
impl AccountActionKind { pub fn mutation_key(&self) -> String }
```

`InnerTubeSession::perform_account_action` now returns
`Result<AccountMutationOutcome, AppError>`:

- **Create** — validates the title (trimmed, 1–150 chars — YouTube's own
  bound; refused locally with `AppError::Parse` and **no request** otherwise),
  posts `playlist/create`, and succeeds **only** with a genuine playlist ID
  from the confirmed response (top-level `playlistId`, then the two
  documented `createPlaylistAction` fallback shapes; an ID-less success
  answer is an honest `AppError::Parse` — never a fabricated ID).
- **Remove** — validates the playlist ID (`is_playlist_id`) and the
  per-occurrence `setVideoId` (non-empty, ≤ 128 chars), posts
  `browse/edit_playlist` `ACTION_REMOVE_VIDEO`, and requires
  `STATUS_SUCCEEDED` (any other status is an honest failure; other
  occurrences of the same video are untouched because the action targets
  one `setVideoId`).
- **Add** (existing variant, reused) — unchanged request shape.

### Parsing layer (`src/api/models.rs`, `src/api/browse_parse.rs`, `src/api/discovery.rs`)

- `VideoCard.set_video_id: Option<String>` — the genuine
  `playlistVideoRenderer.setVideoId`, captured only where upstream sends it
  (playlist detail rows); `None` on every other feed. `#[serde(default)]`
  keeps persisted legacy rows loading (regression-tested).
- `BrowsePage.editable: Option<bool>` — `playlistVideoListRenderer
  .isEditable` on playlist detail pages; `None` when the page does not state
  it (the modern lockup layout) — upstream stays the authority.

### App state (`src/app/account_library.rs`, `src/app/state.rs`)

- `AccountPlaylistsState.dirty` — a confirmed playlist mutation marks the
  list stale; the next `Route::AccountPlaylists` activation rebuilds it
  instead of replaying the outdated list (a fresh build clears it).
- `YtApp.account_playlist_mutation_in_flight: Option<String>` — the
  mutation key of the write currently in flight (**duplicate-request
  prevention**: a same-key write is dropped while unsettled; the gate
  settles when the result arrives, on account change, on profile switch and
  on private-session entry, and an explicit re-issue is allowed after a
  settled failure — no blind automatic retries).
- New `YtApp` methods (the frontend contracts):
  - `create_account_playlist(title, privacy, ctx)` — guards: signed-in,
    non-private, title valid, not a duplicate in-flight write; then
    `backend.perform_account_action`.
  - `add_video_to_account_playlist(playlist_id, video_id, ctx)` — guards:
    signed-in, non-private, `is_playlist_id` + `is_video_id`, not a
    duplicate; the destination is always a remote playlist ID (never a
    local collection id — the local flow uses `AddCurrentToPlaylist(i64)`).
  - `remove_account_playlist_item(playlist_id, set_video_id, ctx)` — the
    same guards plus the editability refusal: when the currently-viewed
    playlist detail page states `editable == Some(false)`, the removal is
    refused locally (no request).
  - `eligible_account_playlists() -> Vec<EligibleAccountPlaylist
    {playlist_id, title}>` — the add-picker destinations from the settled
    account playlists list, upstream order; structurally excludes `RD…`
    mixes and the system families `WL` / `LL`; saved playlists stay
    candidates because the list response carries no ownership flag —
    upstream is the authority and a rejected add surfaces its genuine error
    verbatim.
  - `mark_account_playlists_dirty(playlist_id, ctx)` — the confirmed
    mutation refresh: list `dirty = true` + immediate rebuild of the
    currently-viewed detail page of that playlist (`refresh_discovery`).
- `BgMessage::AccountActionDone` now carries
  `Result<AccountMutationOutcome, AppError>`; on a confirmed
  `PlaylistCreated` the account playlists list refreshes immediately
  (`start_account_playlists`).

### UI action contracts (`src/ui/helpers.rs`, dispatched in `src/app/actions.rs`)

| Action | Meaning |
| --- | --- |
| `AccountCreatePlaylist { title, privacy }` | Create the account playlist (guarded app-state method). |
| `AccountAddVideoToPlaylist { playlist_id, video_id }` | Add a normal video or Short to the chosen eligible playlist. |
| `AccountRemovePlaylistItem { playlist_id, set_video_id }` | Remove one specific entry occurrence. |
| `RefreshAccountPlaylists` | Force a fresh build of the account playlists list. |

All four are `#[allow(dead_code)]` forward contracts until the frontend
dialog phase (the exact pattern the account library routes followed); the
backend tests exercise them through the real `apply_actions` path.

## 3. Frontend integration instructions

1. **Create dialog** — a title field + an explicit privacy selector
   (`PlaylistPrivacy::{Public, Unlisted, Private}`, default `Private`) emits
   `UiAction::AccountCreatePlaylist`. Disable the confirm button while
   `YtApp.account_playlist_mutation_in_flight` matches the create key; the
   confirmed note ("Created playlist <id>…") and the automatic list refresh
   come from the backend.
2. **Add-to-playlist picker** — offer `app.eligible_account_playlists()`
   (id + title, upstream order) for the current video/Short; selecting one
   emits `UiAction::AccountAddVideoToPlaylist`. Any upstream rejection
   (saved playlist not owned, etc.) arrives as the honest error surface.
3. **Row removal** — on a playlist detail page (`Route::Remote(RemoteTarget
   .Playlist(_))`), each row's `discovery.page.videos[i].set_video_id`
   identifies that specific occurrence (only rows parsed from
   `playlistVideoRenderer` carry one); the item menu emits
   `UiAction::AccountRemovePlaylistItem`. Gate the menu item on
   `discovery.page.editable != Some(false)` (the backend re-checks).
4. **In-flight feedback** — `account_playlist_mutation_in_flight.is_some()`
   means a playlist write is unsettled; same-key re-emissions are dropped by
   the backend (safe for double-clicks).
5. **Refresh** — a refresh affordance emits `UiAction::RefreshAccountPlaylists`
   (also fires automatically after a confirmed creation).

## 4. Error handling and permission requirements

- **Only authenticated, authorized accounts** — every mutation path
  re-checks `backend.api.account().is_some()` and `!private_mode`
  (`account_library_available`); guest and private sessions never issue a
  credentialed request (regression-tested with a request-counting mock).
- **Ownership / edit permissions** — the per-occurrence `setVideoId` and the
  `isEditable` flag come from upstream only; a locally-confirmed
  non-editable page refuses removal without a request, and for everything
  else upstream's answer is authoritative (rejections surface verbatim
  through the existing error surface).
- **Never report success without confirmation** — creation succeeds only
  with the genuine ID from the response; add/remove succeed only on
  `STATUS_SUCCEEDED`; failures keep prior content, never mark data stale
  and never auto-retry (writes are only re-armed by an explicit user
  action).
- **Local vs remote isolation** — local collection ids (`i64`) and remote
  playlist ids are distinct types on distinct actions; account mutations
  never touch `lib.queue` / collections / history / watched ids
  (regression-tested).
- **Stale answers** — every result is epoch-guarded in
  `BgMessage::AccountActionDone` (an account switch bumps the epoch and
  aborts in-flight tasks; a stale answer never re-arms or mutates the new
  session's state) and the in-flight gate is cleared by every
  account/profile/private reset.

## 5. Automated test results (Linux sandbox)

On top of `main` `e47760f` (642 prior tests on Linux):

- `cargo fmt --check`: pass (`0` diffs).
- `cargo check --locked --all-targets`: exit `0` — only the **5 pre-existing
  Linux-only baseline warnings** (win_shell dead code + `ui/mod.rs` unused
  import), identical to the fresh-`main` baseline recorded before any edit.
- `cargo clippy --locked --all-targets -- -D warnings`: fails on exactly the
  **5 pre-existing Linux-only baseline findings — zero new findings**
  (`VideoCard`'s growth is boxed in `RemotePlaylistMenuKind::Row` to keep the
  large-variant lint clean).
- `cargo test --locked`: **657 passed; 0 failed; 0 ignored** (642 prior + 15
  new — 4 API contract tests in `src/api/enrich.rs`, 2 parse tests in
  `src/api/discovery.rs`, 9 app-state tests in
  `src/app/tests.rs::account_library_tests`). **Every mutation test runs
  against a loopback mock origin with request capture — no real user
  playlist is ever modified by automated tests.**
- `cargo build --release --locked`: pass (sandbox-only
  `CARGO_PROFILE_RELEASE_LTO=off` /
  `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` env overrides; the production
  release profile in `Cargo.toml` is untouched; Linux binary 27,219,632 B,
  SHA-256
  `3c25924f6b134e41910c386a89502cd95c60a938304fd8b690bf63a7c2b254f2`).

New regression coverage by required area:

| Required area | Tests |
| --- | --- |
| Playlist creation and confirmed response | `playlist_create_sends_verified_body_and_parses_confirmed_playlist_id` (top-level ID, fallback shape, ID-less refusal), `account_playlist_create_confirmed_response_refreshes_the_list` (genuine ID in note, list refresh, verified request body) |
| Adding and removing playlist items | `playlist_item_add_sends_verified_action_shape`, `playlist_item_removal_sends_set_video_id_and_preserves_occurrence_scoping`, `confirmed_item_mutations_refresh_affected_account_data` |
| Removal of a specific repeated video occurrence | `playlist_detail_rows_parse_per_occurrence_set_video_ids_and_editability` (two occurrences, distinct `setVideoId`s, order preserved), plus the removal body keyed by `setVideoId` |
| Invalid or unauthorized playlist operations | `playlist_create_refuses_invalid_input_and_signed_out_sessions`, `playlist_item_removal_sends_set_video_id_and_preserves_occurrence_scoping` (local refusals, zero requests), `non_editable_playlist_pages_refuse_removal_locally` |
| Network errors and uncertain mutation outcomes | `failed_playlist_mutations_are_honest_and_never_blindly_retried` (upstream rejection + unreachable origin: honest error, content preserved, no auto-retry, explicit re-arm) |
| Duplicate-request prevention | `account_playlist_mutations_prevent_duplicate_in_flight_writes` (same-key drops while in flight, exactly one request; re-arm after settle) |
| Account switching and private-session isolation | `playlist_mutations_are_isolated_by_account_and_private_sessions` (private mode: zero requests; sign-out epoch bump: stale answer rejected) |
| Account playlist refresh | `account_playlist_create_confirmed_response_refreshes_the_list`, `confirmed_item_mutations_refresh_affected_account_data` (`dirty` rebuild + viewed-page refresh), `refresh_account_playlists_action_rebuilds_the_session` |
| Existing local playlist compatibility | `account_playlist_mutations_leave_local_collections_untouched`, `legacy_cached_video_card_json_without_set_video_id_deserializes`, `legacy_cached_entry_json_still_deserializes` |

## 6. Outstanding limitations

- **Frontend not built** — the create dialog, add-to-playlist picker and the
  playlist item menu are the next phase; the actions are forward contracts
  exercised by the backend tests.
- **Eligibility is structural, ownership is upstream's call** — the
  account playlists list carries no per-item ownership flag, so saved
  playlists appear as picker candidates; YouTube rejects the edit and the
  app surfaces the genuine error. (The detail page `isEditable` flag covers
  the viewed-playlist removal path.)
- **Signed-in mutation shapes unverified live** — this sandbox has no Google
  credentials; the request/response shapes are verified from two maintained
  live implementations (YouTube.js, PlaylistPlus) and the existing
  live-verified `browse/edit_playlist` `ACTION_ADD_VIDEO` path in this
  codebase. A signed-in smoke check on Windows is the natural follow-up.
- **Rename / delete / reorder out of scope** — per the strict scope; the
  verified contracts for those actions (`ACTION_SET_PLAYLIST_NAME`,
  `deletePlaylistServiceEndpoint`, `ACTION_MOVE_VIDEO_AFTER`) are documented
  in the research sources above for a future phase.
- **Windows verification: not performed** (no Windows runner in this
  sandbox; do not claim it). The 5 baseline Linux-only warnings remain
  documented in KNOWN_ISSUES.md.
