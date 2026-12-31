# Download Manager Backend Handoff

**Scope of this document.** The native download manager backend is complete and covered by automated tests; the Downloads **UI page is intentionally not built yet** (the sidebar entry stays disabled/"Upcoming"). This document is the contract the frontend (AI Studio phase) integrates against: actions, state model, quality selection, progress, offline playback, storage, external dependencies, known limitations, and Windows manual test cases.

Implementation lives in `src/downloads/` (engine, model, paths, merge, persist, manager facade) with app-layer wiring in `src/app/downloads.rs` and persistence in the storage layer (`downloads` table; library.db v4, plus the v5 `downloads_external_dir` profile column for the remembered external destination).

---

## 1. Download actions (the `UiAction` surface)

The future Downloads page drives everything through these `UiAction` variants (already routed by `app/actions.rs` → `app/downloads.rs`):

| Action | Effect |
| --- | --- |
| `DownloadQueryOptions { video_id }` | Async quality listing; the answer arrives through the manager's events as `DownloadEvent::OptionsReady { tag, video_id, result }` (tag = per-request counter starting at 1; correlate with `YtApp.downloads.options_request`). |
| `DownloadEnqueue { request: DownloadRequest }` | Enqueue on the **active local profile**. Refused (notice only, no queueing) during private sessions. |
| `DownloadPause(id)` | Pause a queued/running download; the partial file is kept. |
| `DownloadResume(id)` | Resume a paused download (re-validated via HTTP Range). |
| `DownloadCancel(id)` | Cancel; the partial file is discarded. |
| `DownloadRetry(id)` | Re-arm a failed/cancelled download (resumes any kept partial). |
| `DownloadDelete { download_id, remove_files }` | Delete the record; removes files too when `remove_files` (external files are only removed when the flag is set). D3: a live item is cancelled and persisted terminal-cancelled first, its files are removed only after its engine task wound down (handles closed), a stale cross-profile id is refused, and a failed file removal keeps the record and reports `DeleteFailed` (retry after fixing the cause). |
| `DownloadResumeInterrupted` | Resume every interrupted (paused) download of the active profile — after an application restart. |
| `DownloadPlay(id)` | Play a finished download offline through the existing libmpv player (see §5). |

`DownloadRequest`:

```rust
DownloadRequest {
    video_id: String,          // 11-char YouTube video id
    title: String,             // display title (also drives the file stem)
    channel_name: String,
    thumb_url: String,
    quality: DownloadQualityChoice,
    destination: DownloadDestination,
}

enum DownloadQualityChoice {
    Video { tier: u64, fps: Option<u64> },  // e.g. 1080 / Some(60)
    BestAvailable,                          // highest tier at transfer time
    AudioOnly { lang: Option<String> },      // e.g. Some("en")
}

enum DownloadDestination {
    Managed,                                            // per-profile offline store
    External { directory: PathBuf, file_name: String }, // user-picked absolute dir + stem
}
```

The last successfully enqueued `External { directory }` is remembered per
profile (`ProfileSettings.downloads_external_dir`, library.db schema v5):
the Download dialog prefills it (only while the folder still exists and is
absolute), the existing edit box / Browse button changes it, and it
survives restarts with the profile snapshot. Rejected destinations and
managed enqueues never update it; switching profiles switches the
remembered folder with the profile.

**Sync option listing.** When the video is already loaded (Watch page), the UI can call `crate::downloads::download_options(&PlayerStreams)` directly — no network round-trip. `DownloadQueryOptions` is for any video (one resolve).

**Duplicate protection.** Enqueue refuses the same (profile, video, quality-choice) while non-terminal, and after completion ("delete it first"). Different qualities of the same video are separate items.

**Private sessions.** `set_private_session(true)` (driven by `sync_route_privacy`) refuses new enqueues. Already-running items keep finishing — their records belong to their own profiles. Nothing download-related is ever persisted from a private session.

**Who owns the profile.** A download is attributed to the active local profile at enqueue time; switching profiles keeps other profiles' items running, attributed to them. The UI shows only `items(active_profile)`.

---

## 2. Download state model

Live per-item state (`DownloadStatus`):

- `Queued` — accepted, waiting for a transfer slot (max **2 concurrent** items across all profiles).
- `Resolving` — fetching fresh stream metadata for the requested quality.
- `Running` — bytes moving (or in bounded transient retry).
- `Paused` — user-paused or interrupted by a restart; partial kept.
- `Merging` — tracks done, FFmpeg stream-copy merge running (external destination).
- `Completed { }` — finalized; `local_paths` carry the files.
- `Failed { kind, detail, retryable }` — terminal; `retryable` items can use `DownloadRetry`.
- `Cancelled` — user-cancelled; partial discarded.

Failure kinds (`DownloadFailureKind`): `Network`, `DiskFull`, `DestinationInvalid`, `DestinationIo`, `SourceUnavailable`, `QualityUnavailable`, `LiveStream`, `MergeUnavailable`, `Internal`.

**Reading state (UI polling).** `DownloadManager::items(profile_id) -> Vec<DownloadItemView>` returns a frame-friendly snapshot: id, video id, title, channel, thumbnail URL, kind (`Video` | `AudioOnly`), status, quality label, destination kind, `downloaded_bytes`, `total_bytes: Option<u64>`, `speed_bps`, `eta_secs: Option<f64>`, timestamps, error detail, merge note, `local_paths`. The engine wakes the UI (~2 Hz) via `request_repaint` while transfers are active, so a plain per-frame read stays fresh.

Honesty rules (enforced by tests):

- `total_bytes` is `None` until upstream metadata (`Content-Range`/`Content-Length`) provides it; `percent()` is `None` then too.
- `speed_bps` is an EWMA over ≥500 ms windows; it is zeroed on pause/finish.
- `eta_secs` only exists when total and speed are known.

**Events.** `DownloadManager::take_events()` (drained each frame by `app::downloads`) yields: `OptionsReady`, `Completed { id, video_id, paths }`, `Failed { .. }`, `Cancelled { id, .. }`, `Notice(String)` (recoverable events such as "the source stopped honouring Range; restarted the download from zero"). User-visible notices also land in `YtApp.downloads.notices` / `last_notice` for toasts.

**Authorization model.** A source is accepted for download only when fresh resolution returns a non-live video with actual media formats. Live broadcasts (`isLive`/`is_active_live`) are refused with kind `LiveStream`. DRM-protected content never yields plain URLs in this app's resolution path, so nothing DRM-restricted is ever downloadable through the manager. Stream availability alone never authorizes a download — the engine's transfer failures (403/404) remain the final arbiter and are reported honestly. Downloads never bypass access restrictions: they use the same InnerTube session (account cookies when signed in) and the same direct CDN URLs as playback.

---

## 3. Quality selection

`download_options(&PlayerStreams) -> Vec<DownloadQualityOption>` lists, descending:

- one row per video tier/fps (`label` e.g. `"1080p60 (vp9)"`, paired with the default audio track, `estimated_size` = known video+audio sizes or `None`),
- one row per audio language (`Audio (opus en)` …).

Each option's `choice` is what `DownloadEnqueue` expects. The engine re-resolves at transfer time and matches by itag; if the requested quality disappeared upstream the item fails honestly with `QualityUnavailable` (retry re-resolves again).

## 4. Progress, and how transfers work

- Bounded `Range` chunks (1 MiB) over the existing reqwest client; memory stays bounded (64 KiB reads).
- **Verified-byte accounting (D2B):** the reported `downloaded_bytes`/percentage/speed/ETA include both the contiguous on-disk prefix and **fully verified chunks received by parallel workers ahead of it** (validated `206` bodies sitting in the reorder buffer). Out-of-order arrivals therefore move the progress bar instead of freezing it until the gap closes; committed chunks move (never re-count) their bytes to the on-disk layer, and every parallel-phase exit (pause/cancel/restart) drops buffered bytes so a paused record persists exactly the resumable prefix. Duplicate ranges never count twice and retries deliver disjoint ranges.
- Hidden `.part` siblings (same directory as the final file) guarantee the final rename is atomic on one filesystem.
- **Range validation before appending**: a `206` must carry `Content-Range: bytes <requested-start>-…/<total>` matching the current file length (and a consistent `Content-Length`); a `200` is accepted only from offset 0. A lying/broken response discards the partial and restarts from zero (once) — incompatible or corrupted response data is never appended. A server that keeps misbehaving fails the item honestly.
- Transient transport failures retry with backoff (≤8 attempts); `429` honours `Retry-After` (≤5 waits). **A mid-transfer `401/403` is not automatically URL expiry (D2A):** it is treated as transient rejection (rate limiting) first — bounded backoffs of 500 ms/1 s/2 s (≤3, streak reset whenever bytes advance, fresh connection each attempt) — and only a rejection that survives them escalates to a re-resolve; an expiring URL (`expire=` within 90 s) still refreshes immediately. Re-resolves remap the **same itags** to fresh URLs (≤4 per track run), never probe the fresh URLs (the engine's per-chunk validation is the arbiter), retry briefly when the resolution chain degraded to a fallback client that lacks the active itag, and fail honestly — a same-client upstream rotation as non-retryable `QualityUnavailable`, a rejection that survives the full bounded budget as retryable `SourceUnavailable "the source kept rejecting the download (HTTP 403)"`.
- Pause/cancel checkpoints between reads: a paused item stops within one read (~64 KiB), flushes, and persists `Paused`.
- Disk-space failures (`ENOSPC`) are reported as kind `DiskFull` (retryable — the partial is kept so freeing space and retrying continues). Destination permission problems surface as `DestinationIo`.
- **Pacing**: while local playback is active (`set_playback_active`, maintained each frame by `app::downloads` from the mpv phase), the aggregate download rate is capped at ~4 MiB/s so a download never starves the player.
- Progress checkpoints persist every ~5 s (debounced); the partial file on disk is the authoritative truth on resume.

## 5. Offline playback contract (existing libmpv + Watch page, D1 fixed)

`DownloadManager::local_playback_plan(id) -> Option<LocalPlaybackPlan>` is available only for `Completed` items. The plan carries the owning `profile_id`, the `download_id`, `video_id`, `title`, `channel_name`, `thumb_url`, an `audio_only` flag, and the finalized `video_path` / `audio_path` local files:

- **Managed (default)** destination keeps the video and audio track as separate files (mpv plays the pair through the same `audio-files` mechanism streaming uses) — no FFmpeg needed.
- **Merged external files** carry their audio inside the container; only the single file is handed to the player.
- **Separate-track external exports** (FFmpeg unavailable/failed) play like managed ones — video file + external audio track.
- **Audio-only downloads** play through `mpv.load_audio_only` (video decoding disabled), presented by the same Watch page with the ordinary controls.

`DownloadPlay(id)` routes through the existing Watch page (`Route::Watch(video_id)`); the route activation consumes the parked plan **without any online stream resolution** — the runner hands the local files to `mpv.load`/`mpv.load_audio_only` right after the lazy `ensure_mpv` (if the player is not initialized yet, the plan parks in `YtApp.downloads.pending_local_play` and loads on the first ready frame). The offline watch presents through the same state an online one uses:

- `YtApp.watch` is a `WatchLoad` built from the plan (title, channel, empty stream/caption lists), so the **Watch page, mini-player, PiP, fullscreen, seeking and volume all work through the existing implementations** (the mini-player gate is `watch.is_some()`; the presentation modes resolve exactly like an online watch).
- `stream_summary` honestly reads `Downloaded (local)` / `Downloaded (audio only)`; quality menus stay empty (local files have one quality), and a quality-preset click during offline playback only notes the failure — playback continues.
- Watch progress/resume is recorded locally like any watch; nothing is reported to the upstream Google watch history for a purely local playback.
- Local-file failures are never recovered by re-resolving online streams — they surface as honest playback errors.

**Active-download playback ownership (D1).** The active offline playback is claimed by `(profile_id, download_id)` plus the exact local uri loaded in the player (`PlaybackState::expected_uri` must match). The claim is dropped automatically whenever any other load (online watch, another download) or a stop happens. Consequences:

- `DownloadDelete { remove_files }` of the download that owns the active playback **stops playback first and releases the file handles** (so file deletion cannot fail on open handles and audio cannot keep running), tears down the watch state it presented, and leaves its Watch page.
- Deleting an unrelated download (including same-id items of another profile) never touches the playing one.
- Offline-to-online and online-to-offline transitions reuse the ordinary watch-switch path: opening another video online resets the claim and resolves online; a parked offline plan for the same video takes precedence over the same-video seek shortcut.

## 6. Storage and deletion behaviour

- Records: `downloads` table (library.db schema v4; the v5 bump adds `profiles.downloads_external_dir`. Auto-migrated with a pre-migration backup like every version bump). Rows cascade on profile deletion, and the profile's managed files (`data/downloads/<profile_id>/`) are removed with them.
- Files: managed downloads live under `data/downloads/<profile_id>/` (portable mode aware); external exports in the user-chosen directory. Final names are `<safe-title>.<video-id>.video.<ext>` / `…audio.<ext>` (managed) or `<safe-stem>.video.<ext>` / `…audio.<ext>` (external fallback). Filenames are sanitized for Windows + Linux (reserved names, separators, control chars, length caps).
- `DownloadDelete { remove_files }` removes the record; files only when flagged. D3 hardening: the file list is exact-ownership (finalized tracks / merged export, per-track `.part`s by their exact `<stem>.<id>.<track>.part` formula, the FFmpeg `.<name>.merge.part` temp); a live item's files are removed only after its engine task fully returned (bounded 15 s wait, off the UI thread — a timeout or a locked/permission failure keeps the record and surfaces `DownloadEvent::DeleteFailed` for a retry); missing files count as gone; unrelated files and other profiles' items are never touched.
- Backups: SQLite backups include the records (the media files are not part of backups, like thumbnails).
- `ClearProfileActivity`, `ClearAllCaches` and library import/export deliberately do **not** touch downloads (they are device-local media, not activity).
- Restart recovery: records with status `running`/`queued` at shutdown are re-enqueued automatically on the next start (auto-resume), validating the partial through HTTP Range. `paused` items stay paused for an explicit resume. When the source no longer supports the resume, the item fails honestly.

## 7. External dependency requirements

- **None are mandatory.** Python, yt-dlp and FFmpeg are all optional; ordinary browsing and playback (including offline playback of managed downloads) never need them.
- **FFmpeg (optional)** is discovered only through validated, trusted paths — the `YT_FFMPEG_PATH` environment variable (must be absolute + executable), an `ffmpeg(.exe)` next to the app binary, or `/usr/bin/ffmpeg` / `/usr/local/bin/ffmpeg` (`C:\ffmpeg\bin\ffmpeg.exe` on Windows). The ambient `PATH` and CWD are never searched. It is only used for **stream copy** (`-c copy -map 0:v:0 -map 1:a:0 -f <muxer>`) of already-downloaded local files; the engine never re-encodes media and never installs binaries. No credentials, cookies or URLs are passed to the subprocess, and its output is sanitized of local paths. Container choice: MP4 when every codec is MP4-compatible (avc1/av01/hevc + aac/mp4a), Matroska otherwise (vp9/opus etc.) — the muxer is passed **explicitly via `-f`** (the temporary `.merge.part` output gives FFmpeg nothing to infer from), and the finalized file is verified (exists + non-empty) before the intermediate tracks are deleted. If FFmpeg is unavailable, or stream-copy fails, the export completes with **separate tracks** and a `merge_note` explaining why — playback is unaffected.

## 8. Known limitations (honest list)

1. No Downloads UI yet (deliberate — this handoff is the integration contract).
2. No proactive free-space query (no portable std API without new system deps); disk-full is handled gracefully at write time via `ENOSPC`.
3. Only the default audio track is paired with video downloads (no per-download audio picker yet — the option list offers languages for audio-only).
4. Captions, thumbnails metadata and subtitles are not downloaded (media tracks only).
5. `BestAvailable` is evaluated at transfer time, so the actual tier can change between listing and download.
6. Managed downloads do not deduplicate across profiles (two profiles can hold separate copies of the same video).
7. Merged external exports need MP4-compatible or Matroska-compatible codecs (stream copy only — no re-encode).
8. Restart recovery re-resolves by itag; if upstream rotated formats, the resume fails with `QualityUnavailable` instead of silently switching quality.
9. Very short `Retry-After` values below one second are treated as 1 s.
10. The pre-existing Linux dead-code warnings in `platform/win_shell.rs` (Windows-only shell integration stubs) fail `cargo clippy -D warnings` on Linux; this is a baseline condition of `main` and unchanged by the download manager (proven by the gate logs in this delivery).

## 9. Windows manual test cases (pending — runtime verification not yet performed)

The backend is exercised by Linux CI tests only so far; these cases verify the Windows-specific layers on a real Windows machine before release:

1. **Download & browse simultaneously.** Enqueue a 1080p60 download, play another video; playback must stay smooth (pacer) and the download must still progress.
2. **Pause/resume/cancel/retry.** Each transition visible in the UI state; partial files (`.part`) appear/disappear under `data\downloads\<profile>\`.
3. **Restart recovery.** Kill the app mid-download (Task Manager), relaunch: the item auto-resumes and completes with the correct bytes.
4. **Windows filenames.** Download a video titled with reserved/unsafe characters (`<>:"/\|?*`, trailing dots, `CON`); the file must land with a safe name; external export to `Documents` works.
5. **FFmpeg present** (`ffmpeg.exe` beside the exe or `YT_FFMPEG_PATH`): external video download shows "Processing" after both tracks finish, then yields a single merged MP4 (H.264/AAC) or MKV (VP9/Opus) — no separate `.video`/`.audio` leftovers, no `.merge.part`, no console window flashes (`CREATE_NO_WINDOW`), and the file plays end-to-end; the progress bar moves smoothly (~2 Hz) through the parallel phase.
6. **FFmpeg absent**: external video download yields two track files plus a visible "FFmpeg is not installed…" note.
7. **Offline playback.** `DownloadPlay` on a finished item plays through libmpv with working audio (separate tracks case) without any network.
8. **Disk full.** Fill the drive; the item fails with "Disk full" (retryable), partial kept; after freeing space, retry completes it.
9. **Private session.** Enqueue is refused; downloads from the private session are never visible afterwards.
10. **Profile isolation.** Downloads of two profiles list independently; deleting a profile removes its records and files only.
11. **Anti-virus / Defender** interaction on the `.part` rename dance (no partial quarantines).
12. **Signed-in 4K HDR download** (e.g. VP9 2160p) completes and plays offline.

---

## 10. Reference notes for integrators

- Module map: `src/downloads/mod.rs` (manager facade + `EngineDeps`), `engine.rs` (transfer loop, pacer, progress, resolve), `model.rs` (types + option listing + `LocalPlaybackPlan`/`LocalPlayOwner`), `paths.rs` (sanitization/validation), `merge.rs` (FFmpeg), `persist.rs` (record bridge), `tests.rs`/`fixtures.rs` (loopback HTTP fixtures — no real network).
- Storage: `StorageCmd::{SaveDownloadRecord, QueryDownloads, DeleteDownloadRecord}` and `StorageEvent::DownloadsLoaded` (see `storage/worker.rs`); `downloads` table in `storage/schema.rs` (v4; schema is now v5 for the profile setting), record shape in `storage/models.rs::DownloadRecord`.
- App wiring: `app/downloads.rs` (action routing, events, offline playback lifecycle: Watch-page presentation, ownership claim/stop-before-delete, local-file guards), `app/state.rs` (`activate_route` offline branch — no online fetch for a parked plan; recovery guards), `app/runner.rs` (per-frame drain + deferred offline play), `app/library.rs` (storage hook, profile switch query, private flag, shutdown flush).
- Automated coverage (42 tests in `src/downloads/`: the original 36, the D1 plan-shape test, and 5 D2B regressions — out-of-order buffered progress, retry double-count, pause drop, merged-export single-file plan, real-media end-to-end merge): successful transfer with byte-exact files, pause/resume from the paused prefix, lying `Content-Range` discard-and-restart, no-Range restart-from-zero, always-416 honest failure, truncated-body retry, cancel+retry, retry-after-source-loss resuming the kept partial, restart recovery, profile isolation (records + files + DB), private-session rejection, duplicate/invalid input rejection, quality-unavailable failure, external export with and without FFmpeg, read-only destination failure, delete (record + files), concurrency limit of two, playback plan gating, events, live-source refusal, async options listing, id-allocator advance across restarts. `src/downloads/merge.rs` adds 4 real-FFmpeg merge tests (MP4 + MKV stream-copy of lavfi-generated `libx264`/`aac` and `libvpx-vp9`/`libopus` media, decode-verified; corrupt-input failure preserving sources; muxer vocabulary).
- D1 offline-playback lifecycle tests (`src/app/tests.rs`, synthetic local media + headless app): `download_play_routes_through_watch_page_without_online_resolution`, `download_play_supports_audio_only_and_separate_track_plans`, `delete_of_active_download_stops_playback_and_clears_state`, `delete_of_unrelated_download_preserves_offline_playback`, `online_watch_supersedes_offline_playback_ownership`, `offline_playback_failures_never_schedule_online_recovery`, `offline_watch_renders_through_existing_surfaces`.
