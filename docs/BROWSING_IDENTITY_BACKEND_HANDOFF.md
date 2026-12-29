# Browsing Identity Backend Handoff (Independent Identities & Private-Session Feed Isolation)

**Date:** 2026-12-29 · **Baseline `main` SHA:** `aca6b4e8f9c63b8a0c4ec4a0ad582949e0037309`
(`fix(account): playlist refresh lag fixes T1/T3 + mark PASS and log header count issue`)
**Scope:** Backend + application state only, per the task contract. No
frontend redesign (the account popup, sidebar and profile switcher are
untouched except one access-restriction gate); no authentication/storage
rewrite; no playlist mutation, playback, mpv, ABR, quality or animation
changes. This document is the exact contract for the frontend phase.

---

## 1. The problem that was fixed

The pre-identity architecture conflated **the connected Google account**
with **the active browsing identity**:

- `InnerTubeSession::post_web` attached the connected session's
  credentials (Authorization header, account cookies, account visitor
  data, `gl="US"`) to *every* browsing request, so with an account
  connected, switching local device profiles kept showing the Google
  account's personalized Home feed, and local profiles' feeds, caches and
  visitors were never actually anonymous.
- Entering a private session with an account connected left the
  previously rendered **account feed on screen** (`guest_feed_private_
  session_started` only acted for signed-out apps), and its refreshes were
  still issued through the credentialed path.

## 2. Identity architecture

### 2.1 The three identities (`src/app/identity.rs`, `src/api/innertube.rs`)

| Identity | Selection | Requests | Home recommendations | History / progress | Account actions |
| --- | --- | --- | --- | --- | --- |
| **Google account** | `BrowsingIdentity::Account` (requires a connected session; never issues a sign-in) | Credentialed (`BrowsingScope::Account`: session cookies, account visitor, `gl="US"`) | YouTube's authenticated recommendations (`FEwhat_to_watch`) | Google watch-history report upstream; no local disk writes (the legacy signed-in rule, now keyed on the identity) | All (library, playlist create/add/remove, subscription status) |
| **Local device profile** | `BrowsingIdentity::Local(profile_id)` — selecting a profile *is* selecting this identity | Anonymous (`BrowsingScope::Local(pid)`: consent cookie only, a per-profile isolated `visitorData` slot, configured content region) | The personalized guest feed from *that profile's* local history/subscriptions (`app::guest_feed`) | Written to that profile's local storage; watch meta caches under the profile's own keys | None (no authenticated mutations) |
| **Private session** | `lib.private_mode` toggle (temporary override, never a stored identity) | Fully isolated anonymous (`BrowsingScope::Private`: consent cookie only, no visitor, nothing cached or persisted) | Anonymous public feed; the previous identity's personalized content is removed on entry | No persistent history, no disk caches, no upstream reports | None |

**The canonical example is now true:** one connected account plus two local
profiles provide three independently selectable browsing identities
(account, profile 1, profile 2), the account stays connected while
browsing either profile (no repeated login/logout), and private mode
temporarily overrides whichever is active — exiting restores it unchanged.

### 2.2 The four separated concerns (§5 of the task)

| Concern | Where it lives |
| --- | --- |
| Connected account & stored credentials | `backend.api`'s `AccountState.session` (untouched sign-in flow, secure credential storage, cookie rotation) |
| Active browsing identity | `YtApp.browsing_identity` (`Account` / `Local(pid)`) + `InnerTubeSession.browsing_scope` (`Account` / `Local(pid)` / `Private`) |
| Active local storage profile | `lib.active_profile_id` (local library, history, subscriptions, queue, settings) |
| Private-session state | `lib.private_mode` / `lib.private_route` (session-level; never persisted in the identity preference) |

### 2.3 The request dispatch (`src/api/innertube.rs`)

- `post_web(endpoint, body)` now **dispatches on the browsing scope**:
  - `Account` — the exact legacy path (credentialed when a session is
    connected; the legacy signed-out shape otherwise), byte-for-byte.
  - `Local(pid)` — `post_web_anonymous_with_visitor`: consent cookie +
    the profile's own isolated visitor slot; the response's genuine
    `visitorData` is remembered *only* into that profile's slot
    (epoch-guarded, bounded to 16 profiles).
  - `Private` — the previous `post_web_anonymous` contract: stateless,
    consent cookie only.
- `post_web_account(endpoint, body)` (new, `pub(crate)`): **always**
  credentialed regardless of the browsing scope, honest
  `AppError::Auth` without a session. Used by the account-scoped calls
  only: `account/account_menu`, `FEplaylist_aggregation`/`VLLL` +
  continuations, `perform_account_action` (playlist create/add/remove),
  the dedicated channel-subscription browse, and the watch-stats WEB
  player call. It never feeds any browsing visitor cache while an
  anonymous scope is active.
- `set_browsing_scope(scope)` — a scope *change* bumps the session epoch
  (every request still in flight for the previous identity settles as
  `AppError::Cancelled`), wipes the account visitor slot and all
  per-profile visitor slots, and returns the new epoch (mirrored into
  the app's `account_epoch` identity guards by
  `YtApp::apply_browsing_scope`).
- `remember_visitor_for_epoch` is scope-aware: the account slot (Account
  scope), the profile's own slot (Local scope), or extract-only (Private
  scope — a private response's visitor is never persisted or reused).
- **Unchanged:** the playback stream resolver's anonymous player clients,
  suggestions/captions (plain GETs), DeArrow/ReturnYieldDislike (public
  third-party GETs), and the whole sign-in/credential infrastructure.

### 2.4 The `account().is_some()` audit (§5)

Every check was classified as **availability** (is an account connected?)
or **permission** (may we browse/authenticate as it?):

| Site class | Resolution |
| --- | --- |
| Sidebar/avatar/account-popup availability, startup account-name refresh | stays `account_connected()` (availability) |
| Feed/search/watch cache gating, guest-feed gates, route accessibility, account library availability, watch-history report, dedicated subscription refresh, account-playlist mutation menus, sidebar's `Your account` section | `browsing_as_account()` / `authenticated_browsing()` (permission — requires the account identity to be *selected*) |
| `fetch_feed` / `fetch_search` cache keys, watch-meta caching | explicit identity-driven cache scope (`browsing_cache_profile()` / `browsing_cache_meta()`) |

## 3. Authentication, storage and cache separation

- **Config persistence (`src/storage/global.rs`):** new optional
  `browsing_identity` preference (`"account"` / `"local"`, serde
  snake_case). `None` (absent in every existing config) keeps the derived
  legacy behaviour — the connected account when a session is stored, the
  active local profile otherwise — so existing users see **no change**
  until they explicitly pick an identity. Unknown tags fail closed (the
  whole config falls back to the sanitized default, the pre-existing
  malformed-config contract). Round-trip tested.
- **Feed cache keys (`src/storage/disk_cache.rs`, `src/backend.rs`):**
  local browsing stores public feeds under profile-scoped keys
  (`feed:home_public:3`) and searches under
  `search:p<profile>:<hex>` (the same SHA-1 digest, tagged by profile).
  Legacy unscoped keys stay valid (old rows keep loading, then age out);
  account browsing and private sessions never cache (private mode is
  additionally blocked by the existing private gates on every cache
  read/write). Two local profiles never share rows — tested.
- **Watch-meta disk cache:** applies only for anonymous (local/legacy
  signed-out) browsing — `fetch_watch(..., cache_meta, ...)` carries the
  identity decision; the account identity never persists watch pages.
- **Disk thumbs / local persistence gate (`private_mode_flag`):** the
  legacy `account.is_some()` rule is now keyed on the *identity* —
  account browsing never writes local-profile disk state; **local
  browsing with a connected account persists normally into its own
  profile**; private sessions stay off.
- **Guest-feed disk cache:** already profile+region scoped
  (`guest:home:<profile>:<region>`) — unchanged, and now also correctly
  reachable for local browsing with a connected account.

## 4. Feed and shorts isolation (§6)

- Home / Music / Gaming / Live / Podcasts / Search / Related / channel
  feeds all go through `post_web` → the identity scope decides
  credentials, visitor and region. Parsers and ranking are untouched.
- Shorts (`src/app/shorts_feed.rs`): the session's `anonymous` flag is
  now `private_mode || (account_connected() && !browsing_as_account())`
  — the account identity keeps its client context; local browsing with a
  connected account (and private sessions) use the fully isolated
  anonymous request path; a plain guest (no connected account) keeps the
  documented signed-out client context. The identity-key check
  (`profile_epoch` + `account_epoch` + region + `anonymous`) resets the
  session on every identity change — discovery and continuation state
  never cross identities.
- Account library destinations (`Route::AccountPlaylists`,
  `Route::AccountLikedVideos`, `Feed(History|Subscriptions|WatchLater)`
  tabs) are **account-only routes**: inaccessible while browsing a local
  profile or a private session (`route_is_account_only` /
  `route_accessible`; the sidebar's `Your account` section and the three
  account-tab renderers render their honest unavailable state through
  `NavBarProps.account_browsing`).

## 5. The switching lifecycle (`YtApp::select_browsing_identity`)

Selecting an identity (or toggling private mode) performs, in order:

1. **Attribution flushes** — playback progress, dirty settings and the
   queue are flushed to the identity being left.
2. **Scope change** — `apply_browsing_scope()` → `set_browsing_scope` →
   epoch bump: every in-flight request for the previous identity is
   cancelled; the app mirrors the new epoch into `account_epoch`, so all
   generation guards (`BgMessage` epoch/gen checks, the guest
   generations, the Shorts/AccountLibrary identity keys) reject late
   answers. Tested directly.
3. **Content removal** — `reset_discovery()` (route content, feed/search
   cards, **every route snapshot** — no cross-identity replay),
   `reset_shorts_feed`, `reset_account_playlists/liked`, `reset_guest_feed`
   + its caches, thumbs, suggestions, enrichment cache; an unsettled
   account playlist mutation settles as cancelled.
4. **Attribution guards** — `discard_watch_progress = true`,
   `pending_resume_seek = None` (the watch opened under the previous
   identity never records into the new one's storage).
5. **Privacy flags resync** — `sync_route_privacy()` re-derives the
   private latch, the disk persistence gate and the network cache gate
   from the new identity.
6. **Rebuild** — the current route re-activates over the new identity
   without a manual refresh.

**Sign-in/sign-out hooks:** a successful sign-in selects the account
identity when the persisted preference chose it (or was never set — the
legacy auto-select); an explicit local selection survives sign-ins. Sign-out
falls back to the active local profile. Switching profiles
(`UiAction::SwitchProfile`, `--profile` CLI, the account popup's profile
rows) selects that profile as the browsing identity — the account stays
connected throughout. Explicit local-library operations keep targeting
`lib.active_profile_id` (which the identity follows).

**Private sessions** toggle on top of any identity: entry removes the
previous identity's personalized content — **including the account's Home
feed (the fixed bug)** and its route snapshots — and the active route
refetches anonymously through the Private scope; exit clears the private
content and refetches over the restored identity's scope.

## 6. Frontend contract (§8 — the next agent's work)

### State interfaces (`src/app/identity.rs`, all `pub(super)` — expose as needed)

| Query | Meaning |
| --- | --- |
| `app.browsing_identity: BrowsingIdentity` | The active non-private identity (`Account` or `Local(pid)`). |
| `account_connected()` | A Google account is connected (popup/switcher availability). |
| `browsing_as_account()` | The account identity is active (permission for authenticated browsing, account routes, account actions). |
| `authenticated_browsing()` | Account identity active and neither private nor a latched private watch route. |
| `route_accessible(&route)` | Whether a route may open under the active identity. |
| `browsing_cache_profile()` / `browsing_cache_meta()` | The active cache scope (used by the backend fetches). |

### Actions (`src/ui/helpers.rs`)

| Action | Behavior |
| --- | --- |
| `UiAction::SelectAccountBrowsing` | Select the connected account as the browsing identity (no-op without a session; never issues a sign-in). Currently `#[allow(dead_code)]` — emit it from the account popup/identity switcher. |
| `UiAction::SwitchProfile(i64)` | Select that local profile as the browsing identity (storage profile + anonymous browsing; account stays connected). Already wired to the existing profile switcher rows. |
| `UiAction::TogglePrivateSession` | Enter/exit private mode (existing behavior, now scope-aware). |
| `UiAction::SignIn` / `UiAction::SignOut` | Existing flows; they now also select/fall back the identity. |

### Props (`src/ui/shell.rs` `NavBarProps`)

- `signed_in` — connected-account availability (account popup, avatar).
- `account_browsing` — **new**: the active identity is the account
  (non-private). The sidebar's `Your account` section and the three
  account-tab renderers already consume it: they show their honest
  unavailable state while browsing locally/privately. The next phase's
  identity switcher should render from `browsing_identity` +
  `account_connected()` + `account_browsing` (and the profile list via
  the existing `active_profile_id`/`profiles` props).

### Rendering contract already enforced

- Sidebar `Your account` section: `p.signed_in && p.account_browsing`
  (`src/ui/sidebar.rs`).
- The Google-account History/Subscriptions/Watch-later tabs and the
  Playlists/Liked pages receive `account_browsing` as their
  signed-in/unavailable parameter (`src/app/runner.rs`).
- Account-playlist mutation menus (`AccountPlaylistMenuCtx`,
  `AccountPlaylistCandidate`) are populated only while
  `authenticated_browsing()`.

## 7. Research sources (nothing guessed — all contracts read from the code first)

- **Existing verified implementation** (primary): `post_web_anonymous`
  (the live-verified private-Session Shorts request path,
  `docs/SHORTS_FEED_BACKEND_HANDOFF.md` §"Private session"), the
  guest-feed per-profile isolation machinery
  (`docs/ACCOUNT_LIBRARY_BACKEND_HANDOFF.md` §4, the Signed-out Home Feed
  Part A/B1/B2 sections in `PROGRESS.md`), the epoch/generation guard
  conventions (`set_account_with_vault_epoch`,
  `remember_visitor_for_epoch`, profile/account epochs), and the
  profile-switch / private-toggle lifecycles (`switch_profile`,
  `TogglePrivateSession`, `clear_profile_view`).
- **Endpoint contracts**: no new endpoints, parameters or response shapes
  were introduced anywhere in this task — every request goes through the
  same live-verified `post_web` / `post_web_anonymous` shapes; only the
  credential/visitor context selection changed.
- InnerTube `visitorData` semantics (per-scope isolation) follow the
  documented WEB-client context contract this codebase already
  live-verified (the Shorts feed handoff's client-context table; the
  account-library handoff's live-verified credentialed-vs-anonymous
  probes).

## 8. Automated test results (Linux sandbox)

Sandbox: rustup stable `1.101.0` + rustfmt + clippy; user-local GTK
prefix (`/home/z/my-project/gtk-prefix`) with the documented env
(`scripts/yt_env.sh`); `CARGO_BUILD_JOBS=2`, `CARGO_INCREMENTAL=0`,
`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`,
`CARGO_PROFILE_RELEASE_LTO=off`,
`CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` (environment-only; production
profiles untouched).

- `cargo fmt --check`: **pass** (0 diffs).
- `cargo check --locked --all-targets`: exit 0 — only the 5 documented
  pre-existing Linux-only baseline warnings (unused
  `last_header_chrome_map_id` import, `sync_main_window_chrome`,
  `resolve_header_hit`, `rect_contains`, `ChromeHit`).
- `cargo clippy --locked --all-targets -- -D warnings`: fails on exactly
  those same 5 pre-existing baseline findings — **zero new findings**.
- `cargo test --locked`: **682 passed; 0 failed** (666 baseline + 16 new;
  every account-adjacent regression browses as the account through the
  production action path, loopback mock origins only — no real Google
  account was touched).
- `cargo build --release --locked`: pass (see PROGRESS.md for the artifact
  digest).

### The 16 new regression tests

- `api::innertube::browsing_scope_local_requests_stay_anonymous_and_isolated`
  — anonymous requests never carry the account's credentials (captured
  raw request bytes vs a loopback mock), per-profile visitor slots are
  isolated and wiped on every scope change, private stays stateless,
  account browsing is credentialed.
- `storage::global::browsing_identity_pref_is_backward_compatible_and_round_trips`
  — legacy configs load with `None`, explicit selections round-trip,
  unknown tags fail closed.
- `storage::disk_cache::profiled_cache_keys_isolate_local_profiles_and_keep_legacy_valid`
  — profile-scoped feed/search keys, structural validation, no row
  sharing, legacy keys stay valid.
- `app::tests::browsing_identity_tests` (13): google account browsing;
  two independent local profiles with the account connected; Google →
  local → Google round trip (content reset + late-answer rejection);
  local A → B switching (snapshots + guest sessions reset); private-mode
  entry/exit with the account identity (the fixed feed-isolation bug)
  and with a local identity; upstream watch-history attribution (never
  for local/private browsing); independent Shorts sessions; cache-scope
  and route-snapshot isolation; stale response rejection; account
  mutation restrictions (local + private refusals are request-free);
  stored-preference migration/persistence semantics; the
  `SwitchProfile`/`SelectAccountBrowsing` action paths.

## 9. Remaining limitations (honest)

- The **frontend integration is the next phase**: no identity switcher UI
  ships here — `SelectAccountBrowsing` is a forward-contract action, and
  the sidebar/account popup keep their existing design (only the
  account-destination access restriction changed). Selecting the account
  identity is currently reachable through this action only (tests use it;
  the popup does not emit it yet).
- While browsing as the account, local-profile disk state is not written
  (the legacy signed-in rule, now identity-keyed) — by design, unchanged.
- The watch-metadata disk cache stays shared across local profiles
  (anonymous page data keyed by video id; unchanged from the legacy
  signed-out behaviour) — feed/search/guest caches are fully isolated.
- No Windows manual verification has been performed or claimed for this
  phase; Linux gates only. The pre-existing `cargo-audit`/`cargo-deny`
  CI failure and the `Backend::sign_out()` Credential Manager test side
  effect documented in KNOWN_ISSUES.md remain untouched.
