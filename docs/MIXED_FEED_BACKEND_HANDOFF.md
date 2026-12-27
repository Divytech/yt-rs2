# FP4.5D.11A.1 — Mixed-Content Feed Backend Handoff (for the AI Studio frontend agent)

Date: 2026-12-26
Base: `main` at `cd549fd72aee99eff4ac916cd24625f20813bc9e` (FP4.6C) plus the
uncommitted FP4.6C-fix + FP4.5D.11A.1 working tree this ZIP was built from.

This phase supplies **backend data only**. The existing UIs keep working exactly
as before through the legacy projections described below. FP4.5D.11A.2 (visual
presentation) is **pending** and is the reader's task. You do **not** need to
reimplement content classification or ordering — consume the typed entries the
backend already produces.

## 1. Where to read the ordered entries

| Surface | Field | Notes |
| --- | --- | --- |
| Search results | `YtApp.discovery.page.entries: Vec<FeedEntry>` | Authoritative, exact upstream order, accumulated across continuation pages (de-duplicated by stable identity, bounded by `MAX_BROWSE_ITEMS = 2048`). |
| Home feed (`FEwhat_to_watch`) | `YtApp.discovery.page.entries` | Same accumulation while the Feed route is active; rides in the route snapshot on Back/Forward. |
| Channel feeds (Home tab, Videos tab, Shorts tab, Search-in-channel) | `YtApp.discovery.page.entries` | Same accumulation; the channel page's header fields stay on `discovery.page` (`title`, `artwork`, `byline`, `tabs`, …). |
| Watch recommendations | `WatchLoad.details.related_entries: Vec<FeedEntry>` (`YtApp.watch`) | Initial page (cap 25) plus continuation appends (bounded at 300, de-duplicated, never contains the playing video). |

The legacy lists every current UI reads (`discovery.page.videos`,
`discovery.page.links`, `feed_cards`, `search_cards`,
`WatchDetails.related`, the collapsed Search links list) are **order-preserving
projections** of the same walk and stay maintained. Do not rebuild mixed order
from them — they are video-only/link-only.

The unchanged Search UI consumes one more projection worth knowing about:
`YtApp.discovery.search_flat: Vec<FeedEntry>` — `page.entries` with every shelf
expanded to its leaf rows in order (exactly the rows the pre-11A.1 Search page
rendered). FP4.5D.11A.2 should replace that flat consumption with a real
mixed-content rendering of `page.entries`.

## 2. The Rust data types (exact)

From `src/api/discovery.rs` (re-exported at `crate::api`):

```rust
pub enum FeedEntry {
    Video(VideoCard),
    Live(VideoCard),        // active live broadcast (genuine upstream badge)
    Short(VideoCard),        // individual Short (renderer-classified)
    ShortsShelf(ShortsShelf),// explicit upstream Shorts shelf/group
    Shelf(FeedShelf),        // any other explicit upstream shelf (title + leaves)
    Playlist(DiscoveryLink), // user playlist (PL…/UL…)
    Mix(DiscoveryLink),      // radio/mix playlist (RD…, radio renderers, MIX lockups)
    Channel(DiscoveryLink),
}

pub struct ShortsShelf {
    pub title: String,          // shelf title, e.g. "Shorts"
    pub videos: Vec<VideoCard>, // every card has is_short = true, shelf's own order
}

pub struct FeedShelf {
    pub title: String,          // shelf title, e.g. "Holiday shelf", "Featured channels"
    pub entries: Vec<FeedEntry>, // ordered leaf entries inside the shelf
}
```

`VideoCard` fields (all genuine upstream metadata; nothing is fabricated):

```rust
pub struct VideoCard {
    pub id: String,             // stable video id
    pub title: String,
    pub channel: String,        // channel name (may be empty for shorts lockups)
    pub channel_id: String,     // UC… id when upstream stated it
    pub channel_avatar: String,  // avatar URL when upstream stated it
    pub meta: String,           // "1.2M views · 2 years ago" style row
    pub duration: String,       // "12:34", "LIVE", "UPCOMING" (empty for shorts)
    pub thumbnail_url: String,  // picked thumbnail (portrait thumbs preserved for shorts)
    pub is_short: bool,         // renderer-derived ONLY (never duration/aspect-ratio)
    pub is_live: bool,
    pub is_upcoming: bool,
    pub unavailable: bool,
}
```

`DiscoveryLink` fields:

```rust
pub struct DiscoveryLink {
    pub title: String,
    pub target: RemoteTarget,   // RemoteTarget::Playlist(id) | RemoteTarget::Channel(id)
    pub owner: String,          // channel name when upstream stated it
    pub video_count: String,    // "12 videos" when upstream stated it
    pub thumb_url: String,      // https URL when upstream stated it
}
```

## 3. Content-type identification (how to tell them apart)

- `FeedEntry::Video` — normal video.
- `FeedEntry::Live` — the upstream response said this is an active live
  broadcast (badge / length text; structural, not a duration heuristic).
- `FeedEntry::Short` — an individually identified Short. Classification is by
  renderer (`shortsLockupViewModel`, `reelItemRenderer`) — **never** by duration
  or aspect ratio. In Search results, loose Shorts appear as consecutive
  `Short` entries; group consecutive runs without crossing intervening content
  types.
- `FeedEntry::ShortsShelf` — an explicit upstream Shorts shelf
  (`reelShelfRenderer` in Watch related, `gridShelfViewModel` of shorts in
  Search, all-shorts `richShelfRenderer`/`shelfRenderer` in Home/Channel).
  The boundary is explicit: render one shelf row with the title.
- `FeedEntry::Shelf` — any other explicit titled shelf (Home rich shelves,
  channel "Videos"/"Featured channels"/"Posts-adjacent" shelves). The leaves
  are typed entries in the shelf's own order.
- `FeedEntry::Playlist` — user playlist (`PL…`/`UL…` ids).
- `FeedEntry::Mix` — radio/mix playlist. Structural classification only:
  `radioRenderer` family, `LOCKUP_CONTENT_TYPE_MIX` lockups, or `RD…` ids.
  Never title-based.
- `FeedEntry::Channel` — a channel result.

## 4. Example mixed-content representation

Upstream order `video, shorts shelf(2), playlist, video, mix, shorts shelf(1)`
parses to exactly:

```rust
page.entries == [
    FeedEntry::Video(/* "Video A" */),
    FeedEntry::ShortsShelf(ShortsShelf {
        title: "Shorts",
        videos: [ /* short 1, short 2 — is_short = true */ ],
    }),
    FeedEntry::Playlist(/* "Playlist C" */),
    FeedEntry::Video(/* "Video D" */),
    FeedEntry::Mix(/* "Mix E" */),
    FeedEntry::ShortsShelf(ShortsShelf { title: "More Shorts", videos: [ /* 1 */ ] }),
];
```

The regression `mixed_feed_preserves_interleaved_upstream_order` in
`src/api/discovery.rs` asserts this shape end to end.

## 5. Existing navigation and action handlers (do not reinvent)

- Normal video click — the existing `UiAction` used by every video card
  (search/channel/home grids, Watch related): the cards are the same
  `VideoCard`s those UIs already render. Reuse the current card click handler
  for `Video`/`Live`/`Short`.
- Shorts click — Shorts already navigate to the Shorts player through the
  existing card action (`Short` cards carry `is_short = true`, same as
  before). Shorts player source-context navigation is unchanged.
- Playlist / Mix click — `DiscoveryLink.target` is the same `RemoteTarget`
  the collapsed Search links list uses; reuse its click handler (route to
  `RemoteTarget::Playlist(id)`).
- Channel click — `RemoteTarget::Channel(id)`, same as today's link rows.
- Shelves are **not** navigation targets themselves; only their leaves are.
- Do not enqueue a playlist, channel or shelf as an ordinary video: use the
  existing playlist click semantics for `Playlist`/`Mix`, and card semantics
  only for the video-like variants (`Video`/`Live`/`Short`).
- Existing autoplay policy and Shorts navigation behavior are untouched by
  this phase.

## 6. Pagination and continuation behavior

- All four surfaces accumulate entries across continuation pages in upstream
  order, de-duplicated by `FeedEntry::dedup_key()` (stable identity:
  `v:<video id>`, `p:<playlist id>`, `c:<channel id>`, `s:<shelf first id>`,
  `h:<shelf first key>`).
- Continuation tokens: `discovery.page.continuation` (Search/Home/Channel) and
  `WatchDetails.related_token` (related). The existing single-in-flight +
  consumed-token safeguards are unchanged.
- A nested shelf's own continuation token can never hijack the active feed's
  page token (shallowest-token rule; regression:
  `nested_shelf_continuation_cannot_hijack_the_page_token`).
- Filter chips / channel tab selection / search filters rebuild the list from
  a fresh page — entries reset with the same accumulation rules.
- Refresh (route re-activation) resets and refetches; the revisit path replays
  the snapshot and re-asks.

## 7. Thumbnail selection

- Normal/Live cards: the same `pick_thumbnail` the current grids use (closest
  to 360 px wide; https-sanitized).
- Shorts (loose or in shelves): `pick_shorts_thumbnail` keeps the
  high-quality **portrait** thumbnail the upstream shorts renderer ships —
  unchanged from the existing Shorts rows.
- Playlist/Mix/Channel links: `thumb_url` on the `DiscoveryLink` (https URL
  when upstream stated one; empty string otherwise — never fabricated).

## 8. Unsupported content types and honest fallbacks

- Renderers the backend does not know are **skipped**, never guessed
  (`unsupported_renderers_are_skipped_honestly`). A shelf whose items are all
  unsupported is dropped entirely rather than fabricating placeholders.
- Missing metadata stays empty (e.g. shorts lockups carry no channel or
  duration upstream — the fields are empty strings, never invented).
- Community posts, About panels, chips and channel header metadata are NOT
  part of the entries; they remain where they were (`page.posts`, `page.about`,
  `page.topic_chips`, header fields).

## 9. Available legacy projections (still maintained, use only as fallback)

- `discovery.page.videos` / `feed_cards` / `search_cards` — video cards
  (incl. individual shorts) in document order, feeding the unchanged grids.
- `discovery.page.links` — the collapsed channels/playlists list (first 100,
  mixes included), for the current collapsed list.
- `WatchDetails.related` — video-only related list.
- `discovery.search_flat` — shelf-expanded flat Search rows for the current
  flat Search UI.
- Offline caches: signed-out public Search cache stores the typed entries
  (old rows deserialize unchanged); Home/feed caches remain card-only; Watch
  video-meta cache rows written before this phase deserialize with an empty
  `related_entries` (render the legacy `related` projection in that case).

## 10. Sidebar discovery categories — verified 2026-12-27 (FP4.7 Task B)

The sidebar category routes parse through the same typed pipeline as
Home/Channel, and the backend verification (2026-12-27) confirmed **no
backend rewrite is needed** — every category preserves the typed ordered
entries. Targeted regressions: `discovery_category_browse_modes_fill_typed_entries`
(api) and `category_feed_*` (app).

| Category | Browse target (`BrowseTab::browse_target`) | Parse mode | Mixed entries |
| --- | --- | --- | --- |
| Home + category chips | `FEwhat_to_watch` (+ chip continuation) | feed mode | Yes — same as FP4.5D.11A.1 (`home_feed_page` already consumes them) |
| Music | `UC-9-kyTW8ZkZNDHQJ6FgpwQ` (topic channel) | channel mode | Yes — shelves (trending/shorts), playlists, mixes, channels, videos |
| Gaming | `UCOpNcN46UbXVtpKMrmU4Abg` (topic channel) | channel mode | Yes |
| Live | `UC4R8DWoMoI7CAwX8_LjQHig` (topic channel) | channel mode | Yes (live + video + shelf leaves) |
| Podcasts | `FEpodcasts_destination` + params | feed mode | Yes — Home-style rich grid |
| Subscriptions (signed in) | `FEsubscriptions` | feed mode | Yes, when upstream provides mixed content |

How to consume, per category:

- **Read `YtApp.discovery.page.entries: Vec<FeedEntry>`** on every
  `Route::Feed(tab)` — exactly the same typed ordered list as Home. Nothing
  is discarded for being requested by a category feed; upstream ordering,
  shelf boundaries/titles, Shorts-shelf grouping and stable-identity dedup
  (`FeedEntry::dedup_key()`, bounded at `MAX_BROWSE_ITEMS = 2048`) all apply.
- **Pagination:** all category tabs keep `discovery.page.continuation` and
  accumulate entries across `UiAction::LoadMoreBrowse` →
  `load_next_browse_page()` → `BgMessage::Discovery { append: true }`.
  Note: the automatic bottom-proximity infinite scroll (`auto_page`) is
  currently armed only for Search/Home/Subscriptions/History/WatchLater;
  Music/Gaming/Live/Podcasts paginate on the explicit Load-more action — the
  mixed frontend may trigger `UiAction::LoadMoreBrowse` at bottom proximity
  to reuse the existing button, or extend `auto_page` deliberately.
  A failed category append records the error (it does not latch
  `failed_continuation` outside Home/Subscriptions/WatchLater, so a manual
  retry is possible — surface a Retry affordance on error).
- **Route snapshots:** navigating away and back (Back/Forward) replays the
  category's typed entries from the discovery snapshot — no refetch
  (`discovery.loaded` stays `true`).
- **Offline cache fallback:** feed cache rows are card-only by design
  (`FeedCached` fills `feed_cards`; `discovery.page.entries` stays empty).
  Render the legacy `feed_cards` grid in that case, exactly like Home's
  `legacy_cards` fallback.
- **Legacy projections stay maintained:** `feed_cards` (video cards incl.
  individual shorts, document order) keeps feeding the current category UI
  until the mixed renderer lands. Do not rebuild mixed order from it.
- **Channel header fields:** Music/Gaming/Live are channel-mode pages — the
  category page's header identity lives on `discovery.page` (`title`,
  `channel_id`, `byline`, `artwork`, …) and is filled from the topic
  channel's browse response; render or ignore it as the design requires.
- **Do not manufacture mixed content** when upstream returned only videos,
  and do not combine category feeds; do not remove user-configured local
  filters (`filter_feed_entries` / `filter_cards` are already applied the
  same way Home applies them — see `src/app/runner.rs`).
