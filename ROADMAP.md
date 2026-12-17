# Roadmap (`yt-rs`)

Phase 5 adds the local library and persistent storage on top of the existing playback and performance work. Verification results and environment limits are in [PROGRESS.md](PROGRESS.md) and [BENCHMARKS.md](BENCHMARKS.md).

## Phase 0 — Architecture & Modular Refactoring (`Complete`)
- Split prototype code into decoupled DAG subsystems (`api`, `auth`, `backend`, `streams`, `mpv`, `render`, `ui`, `app`, `platform`, `diagnostics`, `error`, `thumbs`) with a minimal `61`-line `src/main.rs` and zero behavior regressions.

## Phase 1 — Security, Correctness & Stability Hardening (`Complete`)
- Hardened `libmpv` loading paths, FFI panic fences, RAII `MpvCore` teardown, `SAPISIDHASH` / volatile-scrubbed `keyring` vault, `TempCookieJar` RAII, `ytchunk://` `ChunkCookie` + strict `206 Content-Range` + bounded reads, `AccountState` epoch locking, `TaskSlots` abort handles, and structured `AppError`.

## Phase 2 — Advanced Native Video Playback Engine (`Complete`)
- Replaced polling playback coordination with event-driven `libmpv` callbacks (`mpv_set_wakeup_callback` + 28 observed properties + `PlaybackPhase`/`PlaybackState` FSM with `0 Hz` idle/paused wakeups).
- Added stream metadata (`DynamicRange`, `bit_depth`, audio language/label, `is_live`), independent `QualityMode` (`Auto`, `BestAvailable`, `DataSaver`, `BatterySaver`, strict `Manual`, `Hls`) + audio policy, software fallback codec/cap downgrade (`avc1 > vp9`, `<=1080p30`), and bounded 3-step recovery with `*.googlevideo.com` `second_host` failover and `8s` `PlayerClient` timeout.
- Implemented scrubbed timeline coalescing (`120 ms`), buffered range bars, full audio subsystem (volume, pitch-preserved speed, `-16 LUFS` loudnorm, device switcher, audio track switcher), configurable HDR tone-mapping on the `8-bit RGBA8` FBO, optional disabled-by-default interpolation, frame step, PNG screenshots, loop/autoplay, deadlock-free 3-slot `GL_TIMESTAMP` GPU timing, and upgraded Stats for Nerds.

## Phase 3 — Networking, Adaptive Streaming & Buffer Optimization (`Complete`)
- Unified shared HTTP/1.1 keep-alive pooling across `InnerTubeSession`, `ThumbCache`, and `StreamRegistry` (`8s` connect, `45s` idle, `8` idle/host, `tcp_nodelay`, strict TLS).
- Added [src/streams/net.rs](src/streams/net.rs) (`BufferProfile`: `LowLatency`, `Balanced`, `Unstable`, `MemorySaver`; `NetMetrics` EWMA throughput & RTT estimator; adaptive startup/sequential chunking) and upgraded [src/streams/chunked.rs](src/streams/chunked.rs) (LRU cache budgets, in-flight deduplication, multi-worker prefetch, seek-obsolete worker cancellation, pause/stop freeze, `416` & cancellable `429 Retry-After`, `2s` `<64 KiB` slow-drip socket failover with `Connection: close`, `forbidden_latched`, live/HLS bypass).
- Added [src/streams/abr.rs](src/streams/abr.rs) (`AbrController` inside `QualityMode::Auto` with `8s`/`18s` hysteresis cooldowns & strict manual locking), bounded `quick_recoveries`, `Buffer Profile` UI submenu, `YT_NO_CHUNK`/`YT_BUFFER` switches, and full networking telemetry in Stats for Nerds.

## Phase 4 — Comprehensive Resource & Performance Optimization (`Implemented / Playback Bench Blocked on Host Anti-Bot`)
- Bounded Tokio runtime (`worker_threads(2)`, `max_blocking_threads(4)`), `OnceLock`-cached `YT_*` env flags, lazy `MpvPlayer` initialization (`TRACE_FIRST_UI` `3–4 ms`), visibility/minimize gating & `80 ms` drag-resize FBO coalescing, `sync_status_into()` zero-clone state, `O(log N)` `active_caption()`, cached watch stream variants/tracks, `PowerMode` (`Balanced`, `BatterySaver`, `MaxPerformance`), `24 MiB` byte-LRU + quantized downscaled `ThumbCache`, `show_rows` virtualized feeds/sidebars & offscreen comment culling, and `fat` LTO release profile (`11,068,416` B + `2.86 MB` PDB).

## Phase 5 — Persistent Storage, Local Library & Intelligent Caching
- Transactional SQLite (`rusqlite` bundled + backup) dedicated DB worker separated cleanly from OS keyring auth secrets (`keyring` remains exclusive credential store).
- Separate platform data/config/cache/log/backup directories; persistent profiles (`Watch history`, `Resume playback`, `Local subscriptions`, `Playlists`, `Watch Later`, `Favorites`, `Search history`, `Settings`), offline library mode, memory+disk thumbnail & metadata LRU/TTL cache, versioned JSON/CSV import/export, SQLite online backup/restore, private-session isolation, and functional library UI.

## Phase 6 — YouTube Feature Expansion

The discovery, playlist, queue, and Watch expansion is tracked in the [Phase 6 feature audit](PHASE6.md). The matrix records verified behavior, backend constraints, and incomplete capabilities. Windows runtime measurements are in [BENCHMARKS.md](BENCHMARKS.md).

## Phase 7 — Native Desktop Integrations (`Complete`)

- Modularized `src/platform/` (`cli`, `deeplink`, `instance`, `power`, `autostart`, `window`, `discord`, `win_shell`, `events`) with zero dependency changes (`Cargo.toml`/`Cargo.lock` untouched).
- Added Windows SMTC & hardware media keys, event-driven system tray & taskbar progress, Win32 balloon notifications, thread-affine keep-awake & suspend/lock/display handling, opt-in `HKCU` autostart and `yt-rs://` deep links, local single-instance IPC, multi-monitor window clamping, opt-in Discord Rich Presence, centralized `ShortcutMap` + rebind UI, single-decoder `PresentationMode` + frameless hover-overlay PiP viewport, audio-only playback (`MpvPlayer::load_audio_only`), drag-and-drop / explicit `Paste Link`, and persistent `DesktopConfig` in `Library -> Desktop`.
- Verified on Windows (`fmt`, `check`, `clippy` 0 warnings, `102/102` tests, live desktop checks); two minor polish items (taskbar progress visibility and brief thumbnail delay on video switch) deferred to check back later in [KNOWN_ISSUES.md](KNOWN_ISSUES.md).

## Phase 8 — Production Readiness, Security Audit, Packaging & Distribution (`Implemented — Pending Windows Verification`)

1. Security & safety hardening: System32-pinned Windows DLL loading (`combase.dll`, `wtsapi32.dll`, `bcrypt.dll`), HTTPS-only redirect & `ytchunk://` stream enforcement, secret-sanitized rotating logs + panic crash reports + diagnostic export, and full unsafe/FFI & licensing audit ([docs/SECURITY.md](docs/SECURITY.md), [docs/LICENSING.md](docs/LICENSING.md)).
2. Release identity, recovery & verified updates: dynamic `build.rs` metadata + `yt-rs.ico`, `--safe-mode` (preserves saved settings), `--portable` / `--portable-dir` + read-only fallback, `--cleanup-user-registrations`, and pure-Rust SHA-256 + Windows CNG ECDSA P-256 updater core (`src/platform/updater.rs`, unconfigured by default).
3. Windows packaging & automation: Inno Setup per-user installer (`packaging/windows/yt-rs.iss`), `scripts/{build_release,audit_deps,smoke_test_package}.ps1`, `deny.toml`, upgraded CI + manual release workflows, `LICENSE`, `THIRD_PARTY_NOTICES.txt`, and user/release docs (`docs/PHASE8_REPORT.md`).
4. Follow-up evidence and remaining distribution gates are recorded in [PROGRESS.md](PROGRESS.md) and [KNOWN_ISSUES.md](KNOWN_ISSUES.md).

## Phase 9 - Native UI, motion and release certification (in progress)

The requested redesign started while Phase 8 distribution checks were still open. Neither stable release nor public redistribution is approved. See the [feature matrix and remaining work](docs/PHASE9.md).

## FixPhase 4 — UI/UX, Morph Animations & Accessibility (2026-12-17, Linux agent)

Completed the Phase 9 motion backlog and accessibility defects: shared-element
card→watch / mini→watch morphs with cached-thumbnail carry-over (fixes the
video-switch thumbnail delay), theater layout animation, route/fullscreen/
skeleton-to-content fades, mini-player reveal fade, focus-driven
scroll-into-view, cross-platform clippy hygiene, and headless regression tests.
Windows-only verification (screen readers, mixed-DPI, real-display morph review)
is queued in [docs/FIXPHASE4_WINDOWS.md](docs/FIXPHASE4_WINDOWS.md). FixPhase 3
(native desktop integration) remains deferred.
