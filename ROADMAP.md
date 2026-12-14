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

## Phase 7 — Native Desktop Integration (recommended plan)

1. Register platform media controls through the existing playback lifecycle and verify play, pause, seek, and video metadata.
2. Add optional YouTube URL associations and single-instance delivery using typed navigation targets.
3. Evaluate native tray and power behavior with explicit preferences and compare idle resource use before enabling periodic work.
