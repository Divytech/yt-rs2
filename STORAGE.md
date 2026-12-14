# Phase 5 storage and local library

Open **Library** to browse watch and search history, local subscriptions, playlists, Watch Later, and Favorites. **Storage** contains profile management, privacy switches, cache controls, import and export, and backups. These collections belong to the selected local profile. YouTube account controls and sign-in remain separate.

## Files and ownership

| Path | Contents |
| --- | --- |
| Platform data directory `library.db` | SQLite library, profiles, and profile preferences |
| Platform configuration directory `global.json` | Config version, active profile ID, window geometry, cache preferences, and backup retention |
| Platform cache directory `cache.db` and `thumbs/` | Disposable indexes, bounded metadata, and compressed images |
| Platform data directory `backups/` | Online SQLite snapshots and JSON manifests |
| Platform data directory `logs/` and `tmp/` | Reserved diagnostic and temporary-work directories |
| Documents `yt-rs/` | Explicit import/export destinations, with a data-directory fallback for export |

On Windows, platform directories resolve through the current user's Local AppData and roaming AppData. Set `YT_DATA_DIR` to an explicit writable root to use `data/`, `config/`, and `cache/` beneath it. Portable exports go into `data/exports/`. A writable executable directory with a `portable.txt` marker selects `yt-rs-data/` beside the executable.

## Schema version 1

| Database | Table | Identity and contents |
| --- | --- | --- |
| Library | `profiles` | Integer ID and case-insensitive unique name, with playback and privacy settings |
| Library | `watch_history` | Profile and video, with metadata, position, duration, progress, completion, last watched time, and watch count |
| Library | `playback_resume` | Profile and video, with resume position, duration, completion, and update time |
| Library | `subscriptions` | Profile and stable channel ID, with name, group, and refresh metadata |
| Library | `subscription_feed` | Profile and video, linked to its subscribed channel |
| Library | `collections` | Profile, kind, and unique name per kind, with Watch Later and Favorites supplied for each profile |
| Library | `collection_items` | Collection and video, with position and local display metadata. Each video appears once per collection. |
| Library | `search_history` | Profile and search term, ordered by most recent use |
| Cache | `thumb_cache_index` | Hashed image key, file size, MIME type, access time, and expiration |
| Cache | `video_meta_cache`, `feed_cache` | Public metadata, eligible feeds, and SHA-1 `"search:<hex>"` offline public search caches, with access and expiration timestamps |

## Schema version 2 (Phase 6)

Transitional `v1 -> v2` migration adds `playback_queue` (profile-scoped ordered `QueueEntry` rows with display metadata and `manual` flag, foreign-key cascaded to `profiles`) alongside `profiles` columns for persistent queue index/repeat mode (`queue_active_idx`, `queue_repeat_mode`), `persist_queue`, `autoplay_policy`, subtitle overlay styling (`sub_font_scale`, `sub_bottom_margin`, `sub_bg_alpha`), opt-in enrichments (`ryd_enabled`, `dearrow_enabled`, `sb_categories`, `sb_excluded_channels`), and local content filters (`hide_shorts`, `hide_watched`, `hide_upcoming`, `blocked_channels`, `blocked_keywords`). Pre-migration v1 databases are backed up automatically before altering tables.

`storage::schema` owns DDL, indexes, foreign keys, and transactional `user_version` changes. It runs a quick integrity check and quarantines confirmed corruption with its database sidecars. Ordinary open failures, such as a busy or inaccessible database, surface as errors. Failed migrations roll back. Configured upgrades from an existing schema save a pre-migration copy using the SQLite backup API. Both databases use WAL and a five-second busy timeout. The library uses `synchronous=FULL`, and the disposable cache uses `synchronous=OFF`. The worker checkpoints on clean shutdown.

`storage::worker` owns the SQLite connections on one thread. Initialization, queries, writes, maintenance, import, and backup run on that thread. Its 256-entry request queue bounds outstanding work. `storage::repo_library` owns parameterized queries and transactions. History loads 50 rows per page and collections load 100, with one lookahead row. Subscription channels are virtualized after loading their profile list. Queues load video IDs only and accept up to 50,000 entries. Manual subscription refresh runs up to three calls concurrently across at most 50 channels. Each response carries the profile generation that requested it.

## Persistence and privacy

- Playback preferences are saved after a 500 ms debounce. Playback progress is recorded after meaningful playback, at intervals of at least five seconds and on pause, video change, stop, and normal exit. Resume requires at least five seconds of saved progress and a valid seekable, unfinished video. Completion uses 90% with at most 15 seconds of remaining playback. Restart seeks to zero and clears the saved resume entry.
- Profile preferences, history, resume, subscription membership, collections, and search terms use the selected profile ID. Profile switches clear prior profile lists and forms and reject stale storage results. Private mode suppresses automatic history, search, resume, and disk cache writes. Explicit library actions such as creating a playlist, importing data, and exporting a backup remain available. Existing local data is available in a private session.
- Windows Credential Manager, macOS Keychain, or Linux Secret Service holds the sign-in secret. Library exports omit credentials, stream URLs, and thumbnail URLs. The metadata cache omits player stream payloads and continuation tokens. Search terms are persisted through the profile's search history setting.
- When a connection fails, eligible cached metadata can display with an age warning. Local collections and previously cached thumbnails remain available offline. Playback requires a playable source.
- Clearing disposable caches removes thumbnail files and cache records. Clearing profile activity removes watch, resume, and search records. Ordinary deletion provides no forensic erasure guarantee. Backups and exports may still contain historical activity. Explicit diagnostics can reveal timing or playback information and should be treated as local artifacts.

## Cache policies

The thumbnail pipeline keeps the Phase 4 24 MiB memory LRU and 6 MiB minimized target. The compressed disk cache defaults to 64 MiB, with an 8–512 MiB configuration range and a 2 MiB limit per image. Hash-derived filenames, atomic writes, HTTP cache directives, a 14-day maximum TTL, and index/file reconciliation bound disk use. Corrupt or missing images are eligible for refetch. Metadata keeps up to 1,000 video entries, fresh for six hours and usable as fallback for up to seven days. The feed cache keeps up to 64 keys, fresh for 15 minutes and usable for up to three days. Disk caching is limited to anonymous browsing and eligible public feeds. A profile's private setting loads before disk caching is enabled, so the initial route may skip metadata caching.

## Moving and recovering data

- The portable JSON format is `yt-rs-library` version 1. It includes profile settings, subscriptions, playlists, Watch Later, Favorites, watch history, and search history. It merges into the selected profile and deduplicates stable IDs. Subscription CSV and playlist CSV are also available.
- Import recognizes supported ytm-rs settings and playlist JSON, FreeTube subscription JSON and playlist JSON/NDJSON, and supported YouTube Takeout subscription/playlist CSV and watch/search history JSON shapes. Compatibility follows the fixture structures checked by the parser. Imports accept UTF-8 up to 32 MiB and commit as one transaction. Text exports above 32 MiB fail with a message directing the user to SQLite backup.
- SQLite `.ytdb` backups include every profile's library data and profile settings. Their JSON manifests carry format, schema version, time, and size. Restore requires confirmation, checks integrity, schema version, and foreign keys, and creates a pre-restore snapshot before copying the selected database into the live connection. Global config and the OS keyring live outside the backup. Retention defaults to five snapshots.

See [BENCHMARKS.md](BENCHMARKS.md) for measured results, [PROGRESS.md](PROGRESS.md) for verification, and [KNOWN_ISSUES.md](KNOWN_ISSUES.md) for remaining limitations.
