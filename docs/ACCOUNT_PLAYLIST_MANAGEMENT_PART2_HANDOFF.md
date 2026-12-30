# Google Account Playlist Management Handoff — Part 2 (Rename · Delete · Liked-videos Removal · Count Sync)

**Date:** 2026-12-30 · **Baseline `main` SHA:**
`0f1a93cfa54d81e36574de338291658d905c7175`
(`fix(shorts): prevent Shorts from entering mini-player (WIN-FP4.5D9-001 PASS)`)
**Scope:** Backend + application state only, extending the shipped account
playlist management
([docs/ACCOUNT_PLAYLIST_MANAGEMENT_HANDOFF.md](ACCOUNT_PLAYLIST_MANAGEMENT_HANDOFF.md))
and the browsing-identity architecture
([docs/BROWSING_IDENTITY_BACKEND_HANDOFF.md](BROWSING_IDENTITY_BACKEND_HANDOFF.md)).
No frontend dialog or menu was implemented (the three new `UiAction`s are
forward contracts exercised by the backend tests), no local playlist
management was touched, no playback / Shorts / ABR / quality / animation
change, no new dependency, no browsing-identity rewrite. Not pushed to
GitHub.

---

## 1. Verified API contracts and research sources

Per the mandatory research rule, nothing below was guessed. Contracts were
read directly from the sources and cross-checked between maintained,
live implementations. (Rejected candidate: YouTube Data API v3
`playlists.delete` — a different auth surface, not the InnerTube session
this app uses.)

| Operation | Contract | Evidence |
| --- | --- | --- |
| **Rename playlist** | `POST browse/edit_playlist` with `{"playlistId": <id>, "actions": [{"action": "ACTION_SET_PLAYLIST_NAME", "playlistName": <title>}]}`; success answers `{"status": "STATUS_SUCCEEDED"}` (the same verified family as `ACTION_ADD_VIDEO` / `ACTION_REMOVE_VIDEO`, already live in this codebase) | [YouTube.js `PlaylistManager.setName`](https://github.com/LuanRT/YouTube.js/blob/main/src/core/managers/PlaylistManager.ts) builds `playlistEditEndpoint` with `ACTION_SET_PLAYLIST_NAME` + `playlistName`; [`PlaylistEditEndpoint.getApiPath()`](https://github.com/LuanRT/YouTube.js/blob/main/src/parser/classes/endpoints/PlaylistEditEndpoint.ts) = `browse/edit_playlist` (title + privacy + description actions ride the same endpoint); the read-only reference repo's `edit_playlist` sends the identical action shape (GPL reference, studied for the contract only — no code copied) |
| **Delete playlist** | `POST playlist/delete` with `{"playlistId": <id>}` (a `VL…` browse prefix is stripped before the request — the *clean playlist id*). **Success is confirmed only by the response echo** `command.commandExecutorCommand.commands[].handlePlaylistDeletionCommand.playlistId == <id>` | [YouTube.js `DeletePlaylistEndpoint`](https://github.com/LuanRT/YouTube.js/blob/main/src/parser/classes/endpoints/DeletePlaylistEndpoint.ts): `API_PATH = 'playlist/delete'`, request type `DeletePlaylistServiceRequest = { playlistId?: string }` (the `PlaylistManager.delete` `deletePlaylistServiceEndpoint { sourcePlaylistId }` maps onto it); **kaset**'s [API discovery doc](https://github.com/sozercan/kaset/blob/main/docs/api-discovery.md) (live-probed): `try await request("playlist/delete", body: ["playlistId": cleanPlaylistId])` with ownership gating and cache invalidation notes; the read-only reference's `delete_playlist` requires `handlePlaylistDeletionCommand.playlistId == Some(id)` ("YouTube did not confirm playlist deletion" otherwise) — the exact confirmation rule this implementation adopts |
| **Remove video from Liked videos** | `POST like/removelike` with `{"target": {"videoId": <id>}}` — the app's existing verified `AccountActionKind::RemoveLike`, **reused unchanged** (the account's Liked videos list is YouTube's like set) | Already live-verified in this codebase (watch-page unlike); identical to YouTube.js `LikeEndpoint` `like/removelike` and the reference's `save_collection` unlike path |
| **Authoritative playlist count** | `playlistHeaderRenderer.numVideosText` on the playlist detail (`browse VL…`) response — e.g. "16 videos" — parsed by the existing WIN-FP2-001 continuation-suppression code, now also surfaced for display; the aggregation rows' `videoCountShortText` / `videoCountText` carry the per-playlist totals on `FEplaylist_aggregation` | The same `numVideosText` field this codebase already trusts to drop false continuations (`src/api/discovery.rs::playlist_header_video_count`, WIN-FP2-001); kaset's API discovery documents the aggregation count texts; YouTube.js `Playlist` parses `numVideosText` for its `item_count` |

**Duplicate entries and occurrence semantics (unchanged from Part 1):**
removal is keyed by the per-occurrence `setVideoId`, an add of an
already-present video creates a further occurrence, and no client-side
duplicate rejection is performed — upstream behaviour.

## 2. What was implemented

### 2.1 API layer (`src/api/enrich.rs`, `src/api/mod.rs`)

- `AccountActionKind::RenameAccountPlaylist { playlist_id, title }` —
  validates `is_playlist_id` and the title (trimmed, 1–150 chars; refused
  locally with **no request** otherwise), posts the verified
  `ACTION_SET_PLAYLIST_NAME` body, and requires `STATUS_SUCCEEDED`.
- `AccountActionKind::DeleteAccountPlaylist { playlist_id }` — strips a
  `VL` browse prefix, validates the id, posts `playlist/delete` with the
  bare `playlistId`, and **only reports success after the confirmed
  echo**: the response's `command.commandExecutorCommand.commands[]
  .handlePlaylistDeletionCommand.playlistId` must equal the requested id
  (a mismatched, absent, or error-shaped answer is an honest
  `AppError::Parse` / `AppError::Auth` failure — never a locally claimed
  deletion, and the destructive write is never blindly retried).
- New outcome `AccountMutationOutcome::PlaylistDeleted { playlist_id }`
  (carrying the echoed id); `mutation_key()` extended for both variants
  (`rename:{id}:{title}`, `delete:{id}`).
- `sanitize_playlist_title` re-exported `pub(crate)` for the app layer.

### 2.2 Parsing layer (`src/api/discovery.rs`, `src/api/account_library.rs`)

- `BrowsePage.advertised_count: Option<usize>` — the authoritative
  advertised total parsed from `playlistHeaderRenderer.numVideosText`
  (the same parse WIN-FP2-001 uses for continuation suppression, now also
  surfaced for display). `None` when the header advertises no plain count.
- `PlaylistEntry::advertised_count()` — the aggregation row's advertised
  total parsed from its genuine count text. Only a plain plural
  ("12 videos", "1,234 videos", "12") parses; formatted texts ("1.2K
  videos") stay unknown (never a fabricated match for the convergence).
  The shared `parse_count_text` helper backs both parsers.

### 2.3 Backend (`src/backend.rs`)

- `PlaylistListConvergence` — the bounded convergence condition of an
  account-playlists read: `Once` (plain), `UntilPresent` (post-create —
  the preserved T1 fix), `UntilAbsent` (post-delete), `UntilTitle`
  (post-rename), `UntilCount` (post add/remove of one entry occurrence).
  Every condition reads only genuine parsed upstream metadata (the
  entry's presence, its parsed advertised count, or its title). Max 5
  attempts, 250 ms linear backoff, immediate error stop; the final
  upstream page is always returned as authoritative — entries are never
  spliced locally.
- Public fetches: `fetch_account_playlists_after_delete`,
  `fetch_account_playlists_after_rename`, `fetch_account_playlists_for_count`
  (plus the preserved `fetch_account_playlists_after_create` and plain
  `fetch_account_playlists`, now all routed through the one convergence
  spine).

### 2.4 Application state (`src/app/account_library.rs`, `src/app/state.rs`, `src/app/actions.rs`)

- `rename_account_playlist(playlist_id, title, ctx)` — guards: signed-in
  account **identity** browsing (`account_library_available`), non-private,
  valid id, title trimmed 1–150, not the system families, not a duplicate
  in-flight write. The mutation carries the **trimmed** title and the
  **bare** (VL-stripped) id so the request and every downstream consumer
  agree.
- `delete_account_playlist(playlist_id, ctx)` — the same guards (the `VL`
  strip happens *before* the structural protection so a `VLWL` /
  `VL…`-prefixed target can never bypass it), the same duplicate gate, and
  the explicit-action requirement: the method is only reachable through the
  `UiAction::AccountDeletePlaylist` the confirmation dialog emits.
- `remove_from_account_liked(video_id, ctx)` — reuses
  `AccountActionKind::RemoveLike` (the existing verified unlike), gated by
  the same availability + duplicate-write checks (`liked-remove:{id}`).
  The local `Favorites` collection is never touched.
- Post-confirmation refreshes (`BgMessage::AccountActionDone`, all
  epoch-guarded; the duplicate gate settles for every Part-2 kind and the
  liked removal):
  - **Rename** — the playlists list rebuilds through the convergence
    spine until the renamed playlist's title reflects the confirmed name;
    the playlist's cached detail snapshots are dropped and an open detail
    page refreshes (`mark_account_playlists_dirty`, the preserved T3 path).
  - **Delete** — the playlist leaves the account views **only after the
    confirmed echo**: its saved detail snapshots are dropped, an
    in-memory page it owns is marked unloaded, and a currently-open detail
    page of the deleted playlist navigates to `Route::AccountPlaylists`
    (the dead playlist's page is never refreshed); the settled list
    rebuilds until the deleted ID disappears upstream. A
    never-loaded list only turns `dirty` (the next activation builds
    fresh — no pointless fetch).
  - **Item add/remove** (the count-sync fix, §4) — the open detail page
    refreshes (T3 preserved) and the settled list rebuilds through
    `UntilCount` (its advertised pre-mutation count ± 1); a never-loaded
    list only turns `dirty`.
  - **Unlike** — the Liked-videos list rebuilds fresh when it holds
    content (a new `dirty` flag on `AccountLikedState`, consumed by the
    next `Route::AccountLikedVideos` activation otherwise), and the
    video's account like status synchronizes when its watch page is
    current (the existing `account_liked_state` rule).
- All list rebuilds go through the one reset-based
  `start_account_playlists_refresh` (generation bump, blank session,
  in-flight gate) — the same contract as the post-create refresh, so an
  activation arriving mid-refresh never double-fetches.

### 2.5 UI action contracts (`src/ui/helpers.rs`, dispatched in `src/app/actions.rs`)

| Action | Meaning |
| --- | --- |
| `AccountRenamePlaylist { playlist_id, title }` | Rename the account playlist (guarded app-state method; title validated before any request). |
| `AccountDeletePlaylist { playlist_id }` | The **explicit deletion action** the confirmation dialog emits (destructive, never blindly retried). |
| `AccountRemoveFromLikedVideos { video_id }` | Remove the video from the account's Liked videos (unlike reuse). |

All three are `#[allow(dead_code)]` forward contracts until the frontend
phase (the exact pattern Part 1 followed); the backend tests exercise
them through the real `apply_actions` path.

### 2.6 Playlist detail badge (`src/ui/discovery.rs`)

`remote_playlist_video_count_label` now takes the page's advertised total:
the playlist detail header shows the authoritative upstream count
("251 videos"), never a total calculated from the partially loaded rows;
the loaded-row label ("100+ videos") remains only the fallback for pages
whose header advertises no count. This is a data-source change on the
existing label — no layout or design change.

## 3. Frontend integration instructions

1. **Rename dialog** — a title field (pre-filled from the list entry's
   title) emitting `UiAction::AccountRenamePlaylist { playlist_id, title }`.
   Validate client-side (trim; 1–150 chars) for instant feedback; the
   backend re-checks and refuses without a request. Disable the confirm
   button while `YtApp.account_playlist_mutation_in_flight` matches the
   rename key. The confirmed note ("Renamed playlist to …") and the
   automatic title-convergence refresh come from the backend.
2. **Delete confirmation dialog** — show the playlist's title (from the
   list entry), a destructive-styled confirm button, and an explicit
   cancel. Only the confirm emits `UiAction::AccountDeletePlaylist {
   playlist_id }`. Recommended pattern: require either a typed
   confirmation or a two-step arming (an "Delete playlist?" menu item
   that opens the dialog counts as the explicit deletion action). The
   backend never issues a delete without this action, never re-issues one
   that is in flight, and never auto-retries an ambiguous outcome.
3. **Liked-videos row menu** — a "Remove from Liked videos" item on each
   row of `Route::AccountLikedVideos` emitting
   `UiAction::AccountRemoveFromLikedVideos { video_id }` (the row's
   `VideoCard.id`). The watch page's like button state
   (`account_liked_state`) and the list refresh come from the backend.
4. **Where to put them** — the existing list-page card menu
   (`channel_playlist_menu` via `draw_account_playlists_menu`) and the
   Liked rows (`draw_account_liked_page`) are the natural hosts; entries
   are available from `YtApp.account_playlists.entries` (id + title +
   `advertised_count()`).
5. **In-flight feedback** — `account_playlist_mutation_in_flight.is_some()`
   covers every account-library write (playlist and liked-removal
   included); same-key re-emissions are dropped (safe for double-clicks).
6. **System-family protection** — `WL`, `LL`, `RD…` (and any `VL…`
   browse-prefixed form of them) are refused locally with no request; the
   frontend should still hide the affordances for them (the
   `eligible_account_playlists`-style structural check is the pattern).

## 4. Playlist count synchronization fix (the logged header-count bug)

**Diagnosed root causes** (the KNOWN_ISSUES entry "Playlist header video
count remains stale after adding a Short until refreshing or reopening"):

1. **The aggregation list was never refreshed while it mattered.** A
   confirmed add/remove only set the `dirty` flag, which is consumed by the
   *next* `Route::AccountPlaylists` activation — a list that is currently
   displayed (or replayable via Back/Forward) kept showing the stale
   per-playlist count until the user left and returned, or hit Refresh.
2. **The detail-page badge was calculated from the loaded rows**
   (`page.videos.len()`), i.e. from partially loaded playlist items —
   structurally wrong for any playlist over one page (it shows "100+
   videos" regardless of the true total) and blind to the authoritative
   `numVideosText` the response already carries.

**The fix** (both surfaces, both honest):

- The authoritative advertised total is parsed onto
  `BrowsePage.advertised_count` (from `numVideosText`) and the badge
  renders from it — never from the loaded rows (fallback label only when
  the header advertises no count).
- After a confirmed add/remove, the affected playlist's **open detail page
  still refreshes immediately** (the preserved T3 path), and the settled
  **aggregation list now rebuilds immediately** through the bounded
  `UntilCount` convergence: the read repeats until the affected
  playlist's advertised count reflects the mutation (its pre-mutation
  parsed count + 1 for an add, − 1 for a remove — the genuine count the
  aggregation publishes, never a locally calculated total; an unparseable
  formatted pre-count falls back to the plain single-read rebuild). Same
  contract for rename (`UntilTitle`) and delete (`UntilAbsent`).
- The existing automatic refresh fixes are preserved: the post-create
  convergence (T1) is untouched (its tests pass unchanged), and the T3
  snapshot invalidation / open-page refresh is untouched (its test was
  updated only where it asserted the superseded dirty-only behaviour —
  it now asserts the immediate rebuild that replaces it).
- A never-loaded list is never fetched needlessly: the confirmed mutation
  only marks it dirty; the next activation builds fresh.

## 5. Automated test results (Linux sandbox)

On top of `main` `0f1a93c` (694 prior tests on Linux):

- `cargo fmt --check`: **pass** (0 diffs).
- `cargo check --locked --all-targets`: exit `0` — only the **5
  pre-existing Linux-only baseline warnings** (win_shell dead code +
  `ui/mod.rs` unused import), byte-identical to the fresh-`main` baseline
  recorded before any edit.
- `cargo clippy --locked --all-targets -- -D warnings`: fails on exactly
  the **5 pre-existing Linux-only baseline findings — zero new
  findings**.
- `cargo test --locked`: **711 passed; 0 failed; 0 ignored** (694 prior +
  17 new — 2 API contract tests in `src/api/enrich.rs`, 1 parse test in
  `src/api/discovery.rs` (+ 2 extended WIN-FP2-001 tests asserting the
  surfaced count), 1 parse test in `src/api/account_library.rs`, 13
  app-state tests in `src/app/tests.rs::account_library_tests`). **Every
  mutation test runs against a loopback mock origin with request capture —
  no real Google account is ever touched by automated tests.**
- `cargo build --release --locked`: pass (sandbox-only env overrides; the
  production release profile in `Cargo.toml` is untouched; Linux binary
  27,349,552 B, SHA-256
  `cd1b4f88ca1b0a8772b6500f84fb5ad85aa2388970a93733ed93ea11bdb43d65`).
  `--version` smoke: exit `0` (`yt-rs 0.1.0 (alpha, commit
  0f1a93cfa54d, release, x86_64-unknown-linux-gnu)`). The sandbox has no
  display server, so no GUI runtime smoke is claimed here.

New regression coverage by required area:

| Required area | Tests |
| --- | --- |
| Playlist rename | `playlist_rename_sends_verified_action_shape` (verified body + trimmed title + `STATUS_SUCCEEDED` requirement + local refusals), `account_playlist_rename_confirmed_response_refreshes_list_and_detail_state` (request body, title convergence, snapshot drop, note) |
| Authorized playlist deletion | `playlist_delete_sends_verified_body_and_requires_confirmed_echo` (verified body, VL strip, echo requirement, wrong-echo/echo-less refusal, local refusals, signed-out refusal), `account_playlist_delete_confirmed_removes_playlist_from_views_only_after_success` (in-flight keeps the playlist listed; converged disappearance after the echo) |
| System playlist protection | `system_playlist_families_are_protected_from_rename_and_delete` (WL / LL / RD… / `VLWL` / `RD…` rename + delete → zero requests) |
| Unlike and Liked-videos synchronization | `account_liked_removal_reuses_unlike_and_refreshes_the_list` (exact `like/removelike` body + fresh rebuild), `account_liked_removal_from_watch_syncs_like_state_and_marks_list_stale` (`account_liked_state` sync + dirty activation) |
| Playlist header count refresh after adding Shorts | `confirmed_add_converges_the_list_count_to_the_advertised_post_mutation_total` (a Short add converges the advertised count 10 → 11, one stale retry then stop), `confirmed_add_count_convergence_is_bounded_and_honest` (never-converging read gives up after 5 attempts with the authoritative page), `confirmed_add_with_unparseable_pre_count_falls_back_to_a_plain_refresh`, `never_loaded_list_stays_dirty_after_a_confirmed_item_mutation`; parse side: the 3 extended/new `advertised_count` tests |
| Failed and duplicate mutation handling | `account_playlist_delete_unconfirmed_answer_is_an_honest_failure` (echo-less answer: honest error, list untouched, no auto-retry), `part2_mutations_prevent_duplicate_in_flight_writes` (rename / delete / liked-removal: one request per in-flight write, explicit re-arm after settle) |
| Browsing identity isolation | `account_liked_removal_preserves_local_favorites_and_is_identity_isolated` (private + local-identity refusals are request-free; local library untouched), `part2_mutations_reject_stale_epoch_answers` (a confirmed deletion answered after sign-out never applies) |
| Existing playlist management compatibility | the full prior Part-1 suite (create / add / remove / picker / pagination) passes unchanged except the one superseded assertion documented in §4 |
| Optional cover customization | not implemented — feasibility documented in §6 (no tests, no code) |

## 6. Optional feature: playlist cover customization — DEFERRED

The reference support page
(<https://support.google.com/youtube/answer/15400119>) documents the
user-facing flow on web/mobile but not the API. The verified
machine-readable contract found in research is:

- **Upload** (verified live in the read-only GPL reference,
  `webmusic.rs::upload_playlist_cover`): a two-step resumable upload —
  `POST https://music.youtube.com/playlist_image_upload/playlist_custom_thumbnail`
  with the `X-Goog-Upload-Protocol: resumable` / `X-Goog-Upload-Command:
  start` headers (Referer `https://music.youtube.com/playlist?list=<id>`,
  WEB_REMIX client 67 context, SAPISID-signed), then the JPEG bytes to the
  returned `X-Goog-Upload-URL` with `X-Goog-Upload-Command: upload,
  finalize`; the answer's `encryptedBlobId` identifies the upload.
- **Apply** (`browse/edit_playlist`): `ACTION_SET_CUSTOM_THUMBNAIL` with
  `addedCustomThumbnail: { imageKey: { type:
  "PLAYLIST_IMAGE_TYPE_CUSTOM_THUMBNAIL", name: "studio_square_thumbnail"
  }, playlistScottyEncryptedBlobId: <blob> }`; **remove** via
  `ACTION_REMOVE_CUSTOM_THUMBNAIL`.

**Why deferred** (the task's four conditions are not all met):

1. The verified upload surface belongs to the **YouTube Music / WEB_REMIX
   client** on `music.youtube.com`. yt-rs impersonates the WEB client on
   `www.youtube.com`; no maintained implementation researched (YouTube.js,
   kaset, NewPipe surface) documents a verified equivalent upload endpoint
   for the main-site WEB client. Using the music surface with this app's
   client identity would be an unverified contract guess.
2. The upload is a **binary resumable transport with its own signing
   context** — a new request pipeline beside the app's JSON-only
   `post_web_account` path (per the task: no major architectural changes).
3. The image-side contract (JPEG? dimensions? file bound? the
   `studio_square_thumbnail` shape) is undocumented in the sources found;
   validating "image upload and mutation responses" reliably is not
   possible without live credential probes this sandbox does not have.

No AI-generated covers are implemented (explicitly out of scope), and no
image or credential is sent to any third-party service. A future phase
should verify the main-site upload surface with a signed-in probe (or
deliberately adopt the WEB_REMIX context for the upload call only) before
implementing.

## 7. Remaining limitations (honest)

- **Frontend not built** — the rename dialog, the delete confirmation
  dialog and the Liked-videos row menu are the next phase; the three
  actions are forward contracts exercised by the backend tests.
- **Ownership is upstream's call for delete** — the aggregation list
  carries no per-item ownership flag, so a saved (non-owned) playlist can
  reach `playlist/delete`; YouTube rejects it and the app surfaces the
  genuine error (the structural system-family protection is local and
  request-free). The viewed-playlist `isEditable` flag covers the
  detail-page removal path (Part 1), not the list-page delete.
- **Count convergence is bounded** — if the aggregation still advertises
  the pre-mutation count after ~2.5 s (5 attempts), the refresh settles
  the latest authoritative page and stops (honest give-up; the count then
  reflects upstream on the next activation). Formatted pre-counts
  ("1.2K videos") cannot verify convergence and use the plain
  single-read rebuild.
- **Liked-list refresh is single-read** — a confirmed unlike rebuilds the
  list once; if YouTube's `VLLL` read lags behind the write (the same
  read-after-write lag class), the unliked row can reappear until the next
  activation. No convergence loop was added there (no reported bug; scope
  discipline).
- **Signed-in mutation shapes unverified live** — this sandbox has no
  Google credentials; the request/response shapes are verified from
  maintained live implementations (YouTube.js, kaset's live-probed API
  discovery, the reference repo) and the existing live-verified paths in
  this codebase (`browse/edit_playlist`, `like/removelike`,
  `commandExecutorCommand` parsing). A signed-in smoke check on Windows
  is the natural follow-up. No Windows verification is claimed.
- The pre-existing CI/test side effects documented in KNOWN_ISSUES.md
  (cargo-audit/cargo-deny failure, the `Backend::sign_out()` Credential
  Manager test side effect, the 5 Linux-only baseline warnings) remain
  untouched.
