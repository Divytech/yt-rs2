# Architecture (`yt-rs`)

`yt-rs` is a pure-Rust, zero-Chromium YouTube desktop application built on `eframe`/`egui` (`Glow` OpenGL renderer), `tokio`, `reqwest`, `wry`/`tao`, OS `keyring`, and dynamically loaded `libmpv` (`mpv-2` / FFmpeg + GPU hardware decoding).

## 1. Subsystem & Module Map

| Subsystem | Files | Responsibility |
| --- | --- | --- |
| Entrypoint | [src/main.rs](src/main.rs) | Pre-GUI dispatch (`--login`, `--probe`, `--help`/`--version`), single-instance IPC forwarding (`try_forward_to_existing`), multi-monitor window clamping, `eframe::NativeOptions`, app launch |
| Structured Errors | [src/error.rs](src/error.rs) | `AppError` (`Network`, `Auth`, `Playback`, `Parse`, `Unavailable`, `Cancelled`), `from_reqwest` (`without_url`), UI URL/control sanitization |
| App State & Orchestration | [src/app/mod.rs](src/app/mod.rs), [state.rs](src/app/state.rs), [actions.rs](src/app/actions.rs), [desktop.rs](src/app/desktop.rs), [shortcuts.rs](src/app/shortcuts.rs), [discovery.rs](src/app/discovery.rs), [library.rs](src/app/library.rs), [runner.rs](src/app/runner.rs), [tests.rs](src/app/tests.rs) | `Route` history, `(account_epoch, list_gen, watch_gen, comments_gen, captions_gen)` guards, lazy `MpvPlayer` initialization (`MpvInitContext`), `PresentationMode` single-video-surface coordinator & PiP viewport, centralized `ShortcutMap`, 12-route discovery & scroll snapshot cache, `Vec<QueueEntry>` queue + `RepeatMode`/`AutoplayPolicy`, zero-alloc `CardFilter`, `sb_undo_span`, SponsorBlock/enrichment & E2E tests |
| Async Backend | [src/backend.rs](src/backend.rs) | Bounded Tokio runtime (`2` worker / `4` blocking threads), `mpsc` channel, epoch/gen-tagged `BgMessage`, `TaskSlots` (`AbortHandle` cancellation including `recover_streams`, `suggestions`, `replies`, `live_chat`), anonymized public search fallback cache, background `spawn_blocking` vault persistence |
| UI Pages & Widgets | [src/ui/mod.rs](src/ui/mod.rs), [helpers.rs](src/ui/helpers.rs), [components.rs](src/ui/components.rs), [controls.rs](src/ui/controls.rs), [discovery.rs](src/ui/discovery.rs), [library_views.rs](src/ui/library_views.rs), [pages.rs](src/ui/pages.rs) | `UiAction` enum, `CardViewCtx` context menus, `show_rows` virtualized Feed/Search/Channel/Playlist grids & Related sidebar, interactive `RichToken` links/timestamps, height-cached offscreen comment culling with avatars/badges/sorts, chapter ticks on scrubbar, ASR/`tlang`/styled captions & transcript viewer, queue & library/desktop settings UI, video context menu, Stats for Nerds drawer |
| YouTube API & Parsing | [src/api/mod.rs](src/api/mod.rs), [models.rs](src/api/models.rs), [links.rs](src/api/links.rs), [browse_parse.rs](src/api/browse_parse.rs), [discovery.rs](src/api/discovery.rs), [media_parse.rs](src/api/media_parse.rs), [enrich.rs](src/api/enrich.rs), [innertube.rs](src/api/innertube.rs) | Domain structs (`WatchDetails`, `CommunityPost`, `ChannelAbout`, `LiveChatMessage`, `RichToken`, `DynamicRange`), validated `parse_youtube_link` & HTTPS/CDN URL sanitizers, InnerTube discovery/watch/playlist/caption/official-chapter parsers, opt-in `enrich` (`RYD`, `DeArrow`, `SponsorBlock`, `LiveChat`, confirmed `AccountActionKind`), `InnerTubeSession` (`AccountState` + 128-entry `EnrichCache`) |
| Stream Resolution & Policy | [src/streams/mod.rs](src/streams/mod.rs), [resolver.rs](src/streams/resolver.rs), [chunked.rs](src/streams/chunked.rs), [net.rs](src/streams/net.rs), [quality.rs](src/streams/quality.rs), [abr.rs](src/streams/abr.rs) | `8s`-bounded `PlayerClient` chain + `refresh_player_streams` + `yt-dlp`, independent `QualityMode` (`Auto`, `BestAvailable`, `DataSaver`, `BatterySaver`, strict `Manual`, `Hls`) & audio policy, `AbrController` hysteresis, `BufferProfile` & `NetEstimator` (`net.rs`), `ytchunk://` coalesced LRU scheduler & CDN edge failover |
| Playback Engine | [src/mpv/mod.rs](src/mpv/mod.rs), [state.rs](src/mpv/state.rs), [player.rs](src/mpv/player.rs) | Event-driven `PlaybackPhase`/`PlaybackState` FSM (`Idle`..`Error`, `expected_uri` + `playlist_entry_id` + `file_loaded` correlation, `quick_recoveries <= 3` within `20s`), `MpvPlayer` & RAII `MpvCore` teardown (`stop()` pauses prefetch), `load_audio_only` / `set_video_enabled`, observed properties, async seek, pitch-preserved speed, loudnorm, tone-mapping, interpolation, screenshots |
| Raw `libmpv` FFI | [src/mpv/ffi.rs](src/mpv/ffi.rs) | Trusted-path `libloading` loader (`MpvApi`, libmpv API v2.7), `#[repr(C)]` event/node structs (`MpvEvent*`, `MpvNode*`), `mpv_set_wakeup_callback`, `observe_property`, `command_async` |
| GPU Rendering | [src/render/mod.rs](src/render/mod.rs), [gl_video.rs](src/render/gl_video.rs) | Offscreen `glow::Framebuffer` + `RGBA8` texture (`flip_y = 0`), panic-fenced GL/render callbacks, non-blocking 3-slot `GL_TIMESTAMP` `GpuTimer` (zero conflict with `libplacebo`) |
| Auth & Credentials | [src/auth/mod.rs](src/auth/mod.rs), [session.rs](src/auth/session.rs), [vault.rs](src/auth/vault.rs), [webview.rs](src/auth/webview.rs) | Redacted `Session` `Debug`, `SAPISIDHASH`, control-char filtered cookie export/rotation, volatile-scrubbed chunked `keyring` vault guarded by `CURRENT_AUTH_EPOCH`, nonce-authenticated `--login` IPC |
| Thumbnail Cache | [src/thumbs.rs](src/thumbs.rs) | Visibility-gated `ThumbCache` (`24 MiB` byte-LRU, `6 MiB` minimize trim, `Semaphore(8)`, `AbortHandle` cancel, `30s` fail cooldown, `ImageReader` `16 MiB` cap, quantized `FilterType::Triangle` downscale `<=640x360`) |
| Diagnostics | [src/diagnostics.rs](src/diagnostics.rs) | `--probe` (`current_thread`), `OnceLock`-cached `YT_*` startup flags (`YT_POWER`, `YT_BUFFER`, `YT_QUALITY`, `YT_HWDEC`, `YT_CODEC`, `YT_INTERP`, `YT_STATS`), `TRACE_FIRST_UI` / `TRACE_PERF_SUMMARY` (`ui/cpu_gl/gpu_gl` percentiles) |
| Platform Integration | [src/platform/mod.rs](src/platform/mod.rs), [cli.rs](src/platform/cli.rs), [deeplink.rs](src/platform/deeplink.rs), [instance.rs](src/platform/instance.rs), [power.rs](src/platform/power.rs), [autostart.rs](src/platform/autostart.rs), [window.rs](src/platform/window.rs), [discord.rs](src/platform/discord.rs), [win_shell.rs](src/platform/win_shell.rs), [events.rs](src/platform/events.rs) | Private `0o700`/`0o600` helpers, `screenshots_dir()`, trusted `mpv_search_dirs`, CLI & `yt-rs://` deep links, local single-instance IPC (Named Pipe / Unix socket), Win32 event-driven shell thread (SMTC, tray, taskbar progress, balloon notifications, power/session/display hooks, `RegisterHotKey`), thread-affine keep-awake, HKCU autostart/protocol, monitor clamping, opt-in Discord RPC, `DesktopBridge` |

## 2. Dependency Direction (Acyclic DAG)

```
main
 └─> app ({actions, state, runner, tests})
      ├──> ui ({pages, controls, components, helpers}) ──> thumbs, api, backend::BrowseTab, mpv::{PlaybackStatus, ToneMapping, AudioDeviceEntry}, streams::{quality, net}
      ├──> backend ──> api, streams::resolver, auth, error
      ├──> mpv::player ──> mpv::{ffi, state}, render::gl_video, streams::{chunked, net}, diagnostics
      │                    ├── render::gl_video ──> mpv::ffi
      │                    └── streams::chunked ──> mpv::ffi, streams::net, diagnostics
      ├──> streams::{abr, net, quality}
      └──> diagnostics ──> api, auth, streams::{resolver, quality, net}, mpv::PlaybackStatus

Cross-cutting foundations (no upward deps):
  streams::net
  streams::quality ──> api
  streams::abr ──> api, streams::quality
  streams::resolver ──> api, auth, error, platform
  api ──> auth, error
  auth ──> platform
  mpv::ffi ──> platform
  mpv::state (std + serde only)
  error (std only + reqwest error conversion)
```

## 3. Ownership, Lifetimes & Locked Invariants

- **Zero-LLVM `libmpv` FFI & Trusted DLL Loading:** Never pull `bindgen` / `libmpv2-sys`. `MpvApi` loads `libmpv-2.dll` strictly from `exe.parent()` (plus workspace root in debug/test builds, never CWD) on Windows, verifies `mpv_client_api_version() >> 16 == 2`, and declares `_lib: Library` last.
- **GL FBO, `flip_y = 0`, HDR Tone Mapping & `GL_TIMESTAMP`:** `GlVideoSurface` renders `mpv` frames into an 8-bit `glow::RGBA8` GL texture sampled top-down by `egui` (`flip_y = 0`). Because `eframe` Glow presents via an 8-bit SDR surface (no swapchain HDR10 scRGB/PQ metadata), HDR10/HLG streams decode in 10-bit (`p010`) and tone-map to SDR via user-selectable `tone-mapping` (default `hable`, `hdr-compute-peak=no`). `GpuTimer` uses 3 double-buffered `GL_TIMESTAMP` pairs rather than `GL_TIME_ELAPSED`, avoiding `GL_INVALID_OPERATION` collisions with `libplacebo`'s internal `GL_TIME_ELAPSED` timer queries. All `extern "C"` GL (`gl_get_proc_address`, `on_mpv_render_update`), wakeup (`on_mpv_wakeup`), and `stream_cb` (`ytchunk_*`) callbacks catch unwinding panics at the FFI boundary.
- **HW Decode Mode (`auto-safe` -> `d3d11va-copy`):** Empirical testing on Windows WGL (`eframe` Glow + AMD Radeon 680M) confirmed direct zero-copy `hwdec=d3d11va` fails OpenGL texture interop (`gl_tex_create: GL_INVALID_OPERATION`) and silently drops back to CPU software decode (`9.2%` CPU at 4K30 AV1), whereas `hwdec=auto-safe` (`d3d11va-copy`) sustains 4K60 (`1.8%–3.7%` CPU SDR, `10.0%` HDR10). Controlled software fallback disables `hwdec` cleanly when runtime `hwdec` error logs appear (`hwdec_fallbacks`).
- **Deterministic Teardown (`MpvCore` RAII + `MpvPlayer::shutdown`):**
  1. `mpv_render_context_set_update_callback(..., None, null)`
  2. `mpv_render_context_free` (while GL context is current)
  3. `mpv_set_wakeup_callback(..., None, null)`
  4. `mpv_terminate_destroy`
  5. `GlVideoSurface::destroy(gl)` (deletes 6 `GpuTimer` queries, FBO, and frees `update_ctx` / `proc_ctx` raw boxes; cleans up newly created texture if framebuffer init fails)
  6. `drop(Box::from_raw(wakeup_ctx))` and `drop(Box::from_raw(stream_ctx))`
- **`ytchunk://` Concurrency, Failover & Range Verification:** `MpvPlayer::load` and `stop` call `StreamRegistry::bump_epoch()` (and `stop()` pauses stream prefetch) before registering URIs so stale URIs cannot re-open or overwrite failure diagnostics across video switches. `ChunkCookie` separates lock-free `Arc<CancelSignal>` from `Mutex<ChunkReader>`. HTTP responses require matching `206 Content-Range` (or whole-object `200 OK` at offset 0), handle `416` / `429 Retry-After`, cap streamed bytes via `resp.chunk()`, reject truncated EOFs, coalesce duplicate range requests over a bounded LRU cache, abort slow-drip sockets (`<64 KiB` in `2s`) via `Connection: close` retry, latch HTTP `403` (`forbidden_latched`) to stop demuxer retry storms, and rotate transient I/O / 1-hop `403` errors onto alternate `*.googlevideo.com` CDN edge hosts.
- **Auth Epoch, Keyring & IPC Hardening:** Unchanged from Phase 1: `InnerTubeSession` unifies `epoch`, `vault_epoch`, `session`, and `visitor_data` under one lock; `vault` scrubs plaintext secrets and enforces `CURRENT_AUTH_EPOCH`; `--login` authenticates via `stdin` nonce; `yt-dlp` cookies use RAII `TempCookieJar`.

## 4. Threading Model

- **Main UI & OpenGL Thread (`eframe`):** Owns `YtApp`, `ThumbCache`, `MpvPlayer`, GL context, `PlaybackState`, and `GlVideoSurface`. `mpv` wakeup/render callbacks notify `egui_ctx.request_repaint()`, eliminating background polling loops when `Idle`, `Paused`, `Ended`, or `Error` (`0 Hz` sleep unless a timed recovery/bench trigger is pending).
- **Shared Tokio Runtime (`Backend.rt`):** Multi-thread Tokio pool driving InnerTube API requests, `recover_streams` refreshes, `ThumbCache` decodes (`spawn_blocking`), SponsorBlock fetches, vault operations, `yt-dlp`, and `ytchunk://` range prefetch tasks.
- **`libmpv` Demuxer Thread(s):** Invoke `ytchunk_*` C callbacks and `on_mpv_wakeup`; `ytchunk_read`/`seek` hold `ChunkCookie::reader` while `ytchunk_cancel` fires `CancelSignal` lock-free.
- **`libmpv` Render Callback Thread:** Invokes `on_mpv_render_update` (`AtomicBool::store(true)` + `egui_ctx.request_repaint()`).

## 5. Persistent storage

`app::library` coordinates local profile generations, debounced settings, playback lifecycle writes, and paged results. `ui::library_views` renders the existing UI components with typed actions. `storage::worker` owns both SQLite connections on a dedicated thread and wakes egui when typed results arrive. `backend` requests disposable public metadata through the worker, and `thumbs` uses the disk image backing from its blocking image tasks. The schema, module responsibilities, paths, and privacy boundaries are documented in [STORAGE.md](STORAGE.md).

## 6. Online discovery

The link parser in [src/api/links.rs](src/api/links.rs) validates YouTube URLs (`/watch`, `youtu.be`, `/shorts/`, `/live/`, `/embed/`, `/v/`, `/e/`, `/channel/`, `/c/`, `/user/`, Unicode `@handles`), direct playlist IDs, and external HTTPS/CDN image URLs. [src/api/discovery.rs](src/api/discovery.rs) decodes home/search/channel/playlist pages, `feedFilterChipBarRenderer` chips, `About` external links, `CommunityPost` polls, and continuations; [src/api/enrich.rs](src/api/enrich.rs) handles configurable SponsorBlock, opt-in RYD/DeArrow (cleared on account epoch or `clear_enrichment_cache`, suppressed in private sessions), Live Chat polling, and server-confirmed account actions. [src/app/discovery.rs](src/app/discovery.rs) retains up to 12 `DiscoverySnapshot` entries with filters and scroll offsets across Back/Forward navigation, while `storage::worker` caches anonymized SHA-1 `"search:<hex>"` public search results only when signed-out and non-private. The queue persists via SQLite schema v2 (`playback_queue`) and advances cleanly on a single accepted EOF per stream epoch.

## 7. Native Desktop Integrations (Phase 7)

- **Event-Driven Shell Isolation:** [src/platform/events.rs](src/platform/events.rs) exposes `DesktopBridge`, which bridges the UI thread to the single-instance IPC listener ([src/platform/instance.rs](src/platform/instance.rs)), the thread-affine keep-awake worker ([src/platform/power.rs](src/platform/power.rs)), opt-in Discord RPC ([src/platform/discord.rs](src/platform/discord.rs)), and on Windows the hidden `GetMessageW` Win32 shell thread ([src/platform/win_shell.rs](src/platform/win_shell.rs)). All OS events (`PlatformEvent`) wake `egui` on demand (`0%` idle polling) and clean up deterministically on `DesktopBridge::shutdown()`.
- **Single-Decoder `PresentationMode` Invariant:** [src/app/desktop.rs](src/app/desktop.rs) resolves exactly one active mode per frame (`Main`, `MiniPlayer`, `PictureInPicture`, `BackgroundAudio`, `Fullscreen`). A single `MpvPlayer` and single `GlVideoSurface` texture serve either the main Watch viewport or the native `eframe` immediate PiP viewport — never duplicated decoders or dual GL surfaces. Entering `BackgroundAudio` switches `libmpv` to audio-only (`vid=no` / audio stream only) so video bytes are neither downloaded nor decoded.
- **Privacy & Security Boundaries:** `DesktopBridge` suppresses SMTC metadata, clears Discord Rich Presence, and mutes non-critical notifications whenever `PrivateSession` is active. Clipboard reads happen solely on explicit user action, drag-and-drop enforces a strict import-extension allowlist, and local IPC rejects remote named-pipe clients and caps payloads at `2048` bytes.

## 8. Production Readiness, Logging & Verified Updates (Phase 8)

- **Identity & Build Metadata:** [build.rs](build.rs) derives PE `VS_VERSION_INFO` and `packaging/windows/yt-rs.ico` dynamically from `Cargo.toml` (`package.version`), exporting `YT_BUILD_COMMIT`, `YT_BUILD_PROFILE`, `YT_BUILD_TARGET`, and `YT_RELEASE_CHANNEL` consumed by [src/platform/version.rs](src/platform/version.rs) (`BuildInfo`, strict `SemVer`).
- **Rotating Logging, Crash Reports & Safe Mode:** [src/platform/logging.rs](src/platform/logging.rs) provides bounded rotating logs (`1 MiB` x 3), a local sanitized panic hook (`crash-<session>.txt`), and user-triggered secret-free diagnostic bundles (`--export-diagnostics` / UI). Every log line passes through `error::sanitize_log_text` stripping inline URLs and auth cookies/headers. `--safe-mode` disables hardware decoding, interpolation, and optional desktop/enrichment integrations in memory (`effective_desktop_config`) without modifying saved `GlobalConfig`.
- **Portable Storage & System32 Hardening:** `platform::portable_status()` resolves `YT_DATA_DIR`, `--portable` / `--portable-dir`, and `portable.txt`, probing directory writability and falling back cleanly to per-user storage (`PortableStatus::ReadOnlyFallback`) with a startup warning if read-only. Windows system DLLs (`combase.dll`, `wtsapi32.dll`, `bcrypt.dll`) load exclusively via `platform::load_system32_library()` (`GetSystemDirectoryW`).
- **Verified Updater Core:** [src/platform/updater.rs](src/platform/updater.rs) implements pure-Rust FIPS 180-4 SHA-256 and Windows CNG ECDSA P-256 manifest verification with HTTPS, platform/arch, safe filename, size, and SemVer rollback guards, plus bounded cancellable atomic staging (unconfigured by default; never auto-executes).

## 9. Native presentation

- The platform window keeps system chrome. The main viewport decodes the largest embedded PNG in the packaging ICO once. PiP remains a native secondary viewport.
- The storage worker persists the scheme and sidebar preference in global.json. The existing desktop reduced-motion setting applies to both palettes. Older files use System by default. No SQLite migration is needed.
- ui::design installs semantic colors and typography on both egui styles. Follow system delegates selection to egui. Black uses the dark palette on a black panel. Video, badges, captions and overlays have their own contrast requirements.
- ui::shell owns navigation geometry and search selection. ui::icons draws original paths and gives buttons accessible labels. Hover, rail width, timeline emphasis and overlay visibility use egui interpolation keyed by widget or scope ID. Fullscreen requests one inactivity deadline and uses the existing texture. No second render surface or continuous animation timer was added.
- FixPhase 4 adds a shared motion layer in ui::design: `motion` (existing egui `animate_bool_responsive` wrapper), `appear`/`appear_on_change` (one-shot 150 ms appear fades keyed by first sight or a changing key — route navigation, fullscreen toggles, skeleton-to-content, mini reveal), `ease_out_cubic`, `MORPH_SECS` (220 ms shared-element window), and `scroll_focused_into_view` (focus-driven scroll-into-view). Card clicks emit `UiAction::OpenWatchMorph { id, thumb_url, from_rect }` and mini-player video clicks emit `ReturnToWatchMorph { from_rect }`; `YtApp::morph_seed` carries the rect + cached thumbnail URL, the runner converts it into a per-frame `ViewportFx`, and `video_viewport` paints the interpolated thumbnail rect with a video-texture crossfade. The same seed/queue-entry URL replaces fresh `hqdefault.jpg` placeholder fetches, fixing the documented video-switch thumbnail delay. The theater toggle animates player height and related-rail geometry through the same `style.animation_time` policy; reduced motion disables every custom transition instantly.
- ui::timeline maps a single track to played, buffered, chapter and sponsor positions. Drag events go through the existing coalesced scrub path. A final seek commits the position. Queue drag payloads capture the source index and video ID only at drag start. The application reorders once on drop and remaps the active position independently of duplicate IDs.
- Settings categories use the existing typed actions. Shell interaction state is transient. Route history, async cancellation, profile isolation and decoder ownership stay in app.
- The tray and main window share the packaged icon. The shell thread loads resource 1 as a shared Win32 icon. Windows owns the handle.
- The mini-player starts with transport controls. The optional mini_video preference enables the existing main texture in a small aspect-fitted rectangle while browsing. PiP, audio-only and hidden modes take precedence. The reveal scales only the painted rectangle, keeping the render target fixed during the animation.
- The storage worker resolves collection moves by video ID inside an immediate SQLite transaction. A drop shifts only the affected position range. Missing endpoints and drops onto the same row leave the ordering intact. Button moves use the same path.
