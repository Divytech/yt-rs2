# Known Issues & Technical Debt (`yt-rs`)

Verification and resolved issues are logged in [PROGRESS.md](PROGRESS.md). Upcoming work is listed in [ROADMAP.md](ROADMAP.md).

## 1. Security & Residual Risks
- **Un-encrypted plaintext fallback absent by design (`keyring` dependency):** Auth relies on OS credential stores (`Windows Credential Manager` / `macOS Keychain` / `libsecret`); headless/minimal Linux setups without a Secret Service daemon fail sign-in persistence. Single-profile OS keyring slot (no multi-account profile switcher UI).
- **In-memory `ytchunk://` `StreamRegistry` `http://` loopback test gate (Fixed in Phase 8):** Plain `http://` in `StreamRegistry::register` is now strictly gated behind `cfg!(test)` so release binaries only accept `https://` URLs.
- **External `yt-dlp` binary trust (Hardened in FixPhase 1):** Ambient `PATH`/CWD execution was removed; `yt_dlp_fallback` only accepts a validated explicit `YT_YTDLP_PATH`, bundled exe-sibling, or Unix `/usr/bin`/`/usr/local/bin` binary, scrubs the serialized cookie buffer in memory (`auth::scrub_bytes`), and enforces `ChildKillGuard`/`AbortFlagGuard` cleanup alongside `TempCookieJar` `0o600` + Drop zeroization.
- **WebView2 `DeviceBoundSessions` flag:** Embedded sign-in disables `DeviceBoundSessions,EnableBoundSessionCredentials` on Windows so exported session cookies can authenticate API calls outside Edge (`SmartScreen` and HTTPS/origin navigation restrictions remain enabled).

## 2. Playback & Video Output Limitations (Confirmed in Phases 2–3)
- **HDR output constrained by 8-bit `RGBA8` Glow FBO (`src/render/gl_video.rs`):** HDR10/HLG streams (`10-bit` `p010`, `bt.2020`, `pq`) decode cleanly and tone-map to SDR (`hable` default, configurable to `bt.2390`/`mobius`/`reinhard`/`clip`/`auto`), but native OS HDR compositor output (`DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020` / `RGBA16F` scRGB swapchain) is not supported on the current `eframe` Glow FBO integration.
- **Zero-copy `d3d11va` WGL interop unsupported (`hwdec=auto-safe` -> `d3d11va-copy`):** Measured runtime behavior confirms direct `hwdec=d3d11va` throws `gl_tex_create: GL_INVALID_OPERATION` on `eframe` WGL OpenGL (`AMD Radeon 680M`) and drops back to CPU software decode (`9.2%` CPU at 4K30 AV1). Keeping `auto-safe` (`d3d11va-copy`) maintains low CPU (`1.7%–3.7%` SDR) at the cost of D3D11->RAM->GL staging copy-back (`300–721 MiB` local/shared VRAM).
- **Progressive byte-range quality switching requires reload (not seamless DASH segment swap):** Because `yt-rs` plays separate progressive MP4/WebM ranges through `libmpv`, `AbrController` tier changes and manual quality switches reload `libmpv` at the current timestamp (`~1–3s` interruption) rather than seamlessly swapping DASH media segments inside a single decoder instance; conservative hysteresis (`8s`/`18s`) limits switches.
- **Intermittent CDN `403` / upstream access restrictions:** FixPhase 1 hardened recovery refresh (re-fetching `/next` visitorData, verifying stream range reachability before committing to a fallback `PlayerClient`, proactive `expire=` refresh before `mpv` load, `429`/5xx backoff, and session-scoped `TransferGuard` cleanup). Upstream IP/PO-token `403` or `LOGIN_REQUIRED` blocks from YouTube remain outside client control after bounded `3` quick recoveries (`quick_recoveries -> phase=Error`).
- **Cold-start audio underrun & startup drops:** `libmpv` WASAPI output reports occasional `1–6` startup dropped frames (`11–13` on `1080p60` / `4K60` initial clock lock) and an isolated initial audio underrun, with `0` steady-state drops afterward once clock lock stabilizes.

## 3. Resource Optimization & Caching Debt (Remaining after Phase 4 -> Phase 5/6)
- **HTTP/2 dependency intentionally omitted (`h2` absent from `Cargo.lock`):** Keeping `--locked` avoids adding `h2`; concurrent multi-socket HTTP/1.1 keep-alive (`pool_max_idle_per_host=8`) also avoids single-TCP HTTP/2 head-of-line blocking across concurrent 4K chunks, though HLS/API multiplexing isn't HTTP/2-pipelined.
- **Hedged `PlayerClient` fallback latency (`src/streams/resolver.rs`, Fixed in FixPhase 1):** Client pairs (`VisionOs`/`IosProducer` -> `Ios`/`Android`) now run staggered hedged probes (`900 ms` delay) and immediately propagate terminal `playabilityStatus` errors instead of waiting sequentially across all clients.
- **Mid-session `MpvPlayer` teardown assumption (`src/render/gl_video.rs`):** `eframe` owns the registered `TextureHandle`; clean on exit (`on_exit`), though re-initializing `MpvPlayer` mid-session would require explicit texture handle release.
- **No-VSync `ui_fps` bursts during active visible video decode:** With `YT_NO_VSYNC=1`, `on_mpv_render_update` + `request_repaint()` still drives unthrottled repaints while visible Watch playback runs (`59.9 Hz` under default VSync, `0 Hz` when idle/paused/minimized).

## 4. Platform & Verification Gaps
- Non-Windows targets (`macOS`, `Linux`) compile targets exist in `platform.rs` / `Cargo.toml` but remain **unbuilt and untested**.
- Live Phase 4 `/player` runtime re-benchmarking (`play_1080p60`, `2160p60 HDR10`, `minimized_1080p60`, `hidden_1080p60`, `hwdec` variants, `PowerMode` watts, `60s` playback stability) is blocked on this host IP by YouTube's anonymous anti-bot gate (`playabilityStatus LOGIN_REQUIRED: Sign in to confirm you're not a bot`).
- Non-privileged Windows ETW tracing (`wpr -start GeneralProfile`) fails with `0xc5585011`; system profiling uses unprivileged PDH counters (`GPU Engine`, `GPU Process Memory`, `Energy Meter`) and `Win32_Process`.
- Live interactive GUI authentication (`--login` WebView2 flow), signed-in `Subscriptions`/`History`/`WatchLater`, live `yt-dlp` fallback, multi-device WASAPI hotplug audition, and hardware loudspeaker audio audition remain manually verified rather than automated.
## 5. Phase 5 storage limits

- Subscription refresh is manual. It processes up to 50 channels per click in `last_checked_at` LRU order (`<= 3` concurrent requests), rotating across >50 subscriptions cleanly across refreshes. The local upload list displays cached results.
- Subscription lists and playlist summaries load as profile-wide arrays. History and playlist items are paged, and a playback queue holds up to 50,000 IDs.
- Resume and completion use fixed thresholds. Window geometry is validated against broad coordinate bounds. Actual multi-monitor and DPI-change behavior still needs desktop testing.
- Text exports have size and record limits. SQLite backups cover the library database only (`restore_from_backup` validates backups, runs schema migrations such as `v1 -> v2`, and rolls back cleanly on failure). Portable JSON exports paginated search history alongside watch history/resume entries and omits OS keyring account credentials.
- Crash recovery and disk-full behavior need dedicated OS/process-level fault injection; in-process lock contention, interrupted transactions, WAL corruption recovery, migration rollback, interrupted thumbnail writes, and clean restart persistence are covered in the suite.
- Phase 5 native runtime results are recorded in [BENCHMARKS.md](BENCHMARKS.md). Live playback performance depends on usable YouTube streams for the test host.

## 6. Phase 6 feature & upstream limits

- **Google account comment mutations disabled by design:** Comment posting, replying, editing, deleting, and liking are not exposed because YouTube web writes require OAuth2 / Data API credentials or interactive anti-bot/PO-token challenges that should not be spoofed or faked. Supported `SAPISIDHASH` account operations (`Like`, `RemoveLike`, `Dislike`, `SubscribeChannel`, `UnsubscribeChannel`, `AddToPlaylist` to `WL`) verify HTTP/JSON confirmation before updating UI state.
- **Finite short playlist continuations (`WIN-FP2-001`):** FixPhase 2 narrowed continuation extraction to `playlistVideoListRenderer` and added fixture coverage. The live finite playlist still emitted a false continuation on the tested Windows release. See the validation findings below.
- **Offline public search fallback constraints:** Anonymized SHA-1 `"search:<hex>"` caching applies only to signed-out, non-private browsing so private or account-personalized queries never hit disk caches.
- **External APIs remain opt-in & rate-limited:** Return YouTube Dislike, DeArrow, and SponsorBlock are cached in memory per account epoch (max `128` entries) and suppressed automatically under `PrivateSession`, rather than persisted across sessions unless explicitly saved via settings.

## 7. Phase 7 Desktop Integrations (Check Back Later)

- **Taskbar playback progress bar (`ITaskbarList3`) not visible on Windows taskbar:** `SetProgressState` / `SetProgressValue` calls in `src/platform/win_shell.rs` did not visibly render progress on the Windows taskbar icon during Phase 7 testing; revisit `find_main_app_hwnd` resolution, `TaskbarButtonCreated` timing, and `CoCreateInstance` return/HRESULT diagnostics later. (Deferred to the native-integration FixPhase.)
- **Slight delay before new thumbnail appears on video switch (Fixed in FixPhase 4):** Card clicks now carry the already-cached card thumbnail URL and rect into the watch viewport (`UiAction::OpenWatchMorph`), so `video_viewport` and the PiP placeholder reuse the `ThumbCache` texture instead of fetching `https://i.ytimg.com/vi/{vid}/hqdefault.jpg` fresh; queue-entry thumbnails cover queue-driven navigation, and the previous video's frame crossfades out during the shared-element morph.
- **Keyboard focus reaching `Load more comments` below the visible viewport (Fixed in FixPhase 4):** `design::scroll_focused_into_view` scrolls the button (and focused grid cards) into view exactly when keyboard focus arrives; verified by the headless `load_more_comments_scrolls_into_view_when_focused` regression test.
- **Non-Windows OS Shell Integrations Untested / Degraded by Design:** Linux (`MPRIS`, `StatusNotifierItem`, desktop notifications) and macOS (`MPNowPlayingInfoCenter`, `NSStatusItem`) shell bridges are not implemented; non-Windows builds cleanly expose in-app PiP, Audio-Only mode, shortcuts, drag-and-drop, and Unix-socket single-instance IPC while marking Windows shell capabilities unavailable.
- **Multi-Viewport PiP WGL Context Sharing Caveat:** Native PiP uses `eframe` / `egui` `show_viewport_immediate` sharing the `GlVideoSurface` texture ID across viewports. Mixed-DPI monitor transitions and PiP rendering while the main window is hidden to tray remain worth checking on additional GPU drivers.
- **Installer-Dependent Integrations:** Per-user Inno Setup installer (`packaging/windows/yt-rs.iss`) with Start Menu `AppUserModelID` (`yt-rs.Desktop`) and clean `--cleanup-user-registrations` uninstall was implemented in Phase 8; modern WinRT `ToastNotification` migration (from current Win32 `NIF_INFO` tray balloon) and Authenticode code signing remain open.

## 8. Phase 8 Production Readiness & Release Blockers

- See [the Phase 9 report](docs/PHASE9.md) for current Windows artifact, audit and smoke evidence. A local process smoke run does not establish clean-machine installation, upgrade or removal.
- **`libmpv-2.dll` / FFmpeg License Provenance Blocker:** Before public redistribution, maintainers must record and pin the exact `libmpv-2.dll` build URL, SHA-256, and GPL vs. LGPL license compliance (see [docs/LICENSING.md](docs/LICENSING.md)).
- **Unsigned Builds & SmartScreen:** Without an Authenticode signing certificate configured via `-SignCertPath`, release binaries remain unsigned and will trigger Windows SmartScreen warnings.
- **Unconfigured Update Endpoint by Default:** The verified ECDSA P-256 + SHA-256 updater (`src/platform/updater.rs`) intentionally ships unconfigured with no fake URL; an offline signing keypair and HTTPS release manifest host are required before enabling live update checks.

## Phase 9 Windows verification

- **Frame pacing.** On the Radeon 680M with a 1920x1200 60 Hz display and Balanced power plan, both the pre-redesign and first redesigned builds sometimes rendered roughly 50 fps for 60 fps AV1. The separate no-vsync experiment approached 60 fps with higher CPU consumption. A later run reproduced the default pacing without a concurrent release build during playback. See [measurements](BENCHMARKS.md).
- **Release evidence.** Packaging and hardware playback were exercised on one Windows system. The clean-machine lifecycle, account changes and accessibility review remain open. The pinned DLL matched a GPL-enabled upstream build. The release is unsigned and public distribution is on hold. See [the remaining checks](docs/PHASE9.md).

## FP1 and FP2 Windows validation findings

Tested release `bd95013c4d038379bd77eefbcc0bc94b78bcc594`, 2026-12-17. Reproduction and case evidence are in [WINDOWS_TEST_RESULTS.md](WINDOWS_TEST_RESULTS.md). Corrective-pass status (branch `fix/fp1-fp2-corrective`) is recorded inline; runtime issues stay open until Windows re-verification passes.

| ID | Severity | Evidence and current status |
| --- | --- | --- |
| `WIN-FP1-001` | Medium | **Confirmed in one controlled runtime case.** During a 13s CDN outage with fast connection refusal, a 440s seek finished paused at 48.05s. The relay refused 181 tunnel attempts and the app reported 37 retries and zero URL refreshes. A held-connection variant recovered to 445.05s before the second seek. **Corrective pass 2026-12-17:** root cause identified (fire-and-forget seek with no retained target; stale recovery restore position). `MpvPlayer` now tracks the pending seek and re-issues it with bounded backoff, and recovery restores to the pending target (`src/mpv/state.rs`, `src/mpv/player.rs`, `src/app/state.rs`, `src/app/runner.rs`). Covered by 6 deterministic unit tests; **awaits Windows relay re-verification** ([WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §3) before closing. |
| `WIN-FP1-002` | Medium | **Inherited upstream limitation.** Previous records document intermittent CDN HTTP 403 and anonymous `LOGIN_REQUIRED`. Current public and signed-in samples worked and controlled HTTP tests passed. Live 403 refresh and upstream throttling remain unconfirmed on this build. Unchanged by the corrective pass. |
| `WIN-FP1-003` | Low | **Inherited startup frame drops observed again.** Two public A/V runs reported 12 renderer drops and zero decoder drops in early playback. The capture still reported 59.9 render fps at 15s. The previously recorded WASAPI underrun and physical audio quality were unverified in this run. Unchanged by the corrective pass (playback performance belongs to FP5). |
| `WIN-FP1-004` | Low | **Confirmed documentation mismatch (fixed in docs).** The dependency matrix in [docs/RELEASE.md](docs/RELEASE.md) described ambient PATH lookup for Windows `yt-dlp.exe`. Corrected 2026-12-17 to state the validated resolver policy: an absolute `YT_YTDLP_PATH` override or an exe-sibling `yt-dlp.exe` (never ambient `PATH`/CWD; Unix builds accept `/usr/bin`/`/usr/local/bin`). Code unchanged — discovery security was not weakened. Live `yt-dlp` fallback execution remains unexecuted on Windows. |
| `WIN-FP2-001` | Medium | **Confirmed twice against YouTube.** The finite 16-item playlist `PLZHQObOWTQDPD3MizzM2xVFitgF8hE_ab` advertised more results and Load More produced an unrecognized-continuation error. It reproduced in the stock browse suite and an empty portable store. The existing parser regression passed. **Corrective pass 2026-12-17:** live root cause identified — playlist pages no longer use `playlistVideoListRenderer`, and YouTube still appends a trailing `continuationItemViewModel` on complete playlists whose token returns an empty terminal response. Fixed in `src/api/discovery.rs`: empty terminal continuation responses end pagination cleanly, and the advertised `numVideosText` total suppresses the false continuation once all items are parsed. Live Linux run now reports `videos=16 more=false` with no error while the long playlist still pages 100→200→300. **Awaiting Windows reverification** ([WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §2) before closing. |
| `WIN-FP2-002` | Medium | **Inherited coverage gap.** The SQLite suite passed lock contention, interrupted transactions, malformed input and WAL recovery. Windows disk-full, process termination during real writes, and native restore UI still need end-to-end evidence. Unchanged by the corrective pass. |

### Windows corrective regression status · 2026-12-17

The [corrective runtime report](WINDOWS_TEST_RESULTS.md#corrective-build-regression-on-windows--2026-12-17) records the dirty working-tree build from Git base `220ca9a71bf7`.

| ID | Severity | Status and evidence |
| --- | --- | --- |
| `WIN-FP1-001` | Medium | **Code fix complete; Windows relay re-verification PENDING.** Previously a 440s seek ended Paused at 59.08s in both standard and user-paused fast-refusal variants after printing a premature settlement. Fixed in the second corrective pass: direction-aware bounded `seek_reached` + `600ms` settle hold, `eof-reached` & `MPV_EVENT_COMMAND_REPLY` observation, `StreamFailure::Io` recovery wiring, non-403 I/O retry spacing (`400ms`/`3500ms`/`7000ms`), and full `user_paused`/`pending_seek` preservation across recovery reloads (`165` Cargo tests pass). |
| `WIN-FP1-002` | Medium | **Open coverage gap.** Native HTTPS playback passed. The release did not encounter a live HTTP 403, 429 or 5xx during the checked sample. Controlled HTTP tests passed. |
| `WIN-FP1-004` | Low | **Closed.** Windows testing matched the corrected release guide to the resolver and the passing trusted-path test. Live external fallback remains a separate acceptance gap. |
| `WIN-FP1-005` | Medium | **Code fix complete; Windows runtime re-verification PENDING.** Previously a 75s seek reached the duration (`634.57s`) during upstream recovery. Fixed via bounded forward/backward `seek_reached` + `eof-reached` handling and `StreamFailure::Io` recovery instead of letting premature EOF complete (`eof_seek_interruption_triggers_recovery_preserving_target_and_pause` passes). |
| `WIN-FP1-006` | Low | **Code fix complete; Windows runtime re-verification PENDING.** Normalized `58|59 => 60` fps consistently and fixed `load_stream_quality` so failed manual switches during active playback revert `self.quality` and emit `status_note` without halting playback or entering `PlaybackPhase::Error` (`manual_2160p60_matches_normalized_59fps_and_rejects_30fps_only` & `quality_switch_failure_preserves_active_playback_and_previous_quality` pass). |
| `WIN-FP2-001` | Medium | **Closed for the reported Windows regression.** Both finite cases stayed at 16 items with `more=false` and no error. The long playlist paged 100→200→300. The full stock suite and the parser's terminal-payload test passed. |
| `WIN-FP2-002` | Medium | **Partially verified.** A native Windows backup/restore and JSON export/import passed with isolated synthetic data. Disk-full and process termination during a real write remain open. |
| `WIN-FP2-003` | Medium | **Code fix complete; Windows runtime re-verification PENDING.** Startup `Route::Feed`/`Search`/`Remote` now defer until `StorageEvent::Snapshot` clears the boot privacy latch (or fall back safely on `Snapshot(Err)`), enabling both offline `SearchCached` lookup and online cache warmup (`startup_search_waits_for_snapshot_to_enable_offline_cache_unless_private` & `snapshot_error_unblocks_deferred_startup_search_without_hanging` pass). |

### Windows Corrective Pass 2 runtime status

The [Pass 2 results](WINDOWS_TEST_RESULTS.md) record the Windows x64 release at `1caafead96e3`, which matches the cloud corrective code.

| ID | Severity | Outcome and evidence |
| --- | --- | --- |
| `WIN-FP1-001` | Medium | **FAIL, open.** Playing fast refusal and repeated seeks ended Error at 59.08s in the supplied suite. In the repeated case the latest target changed to 200s, and one seek event reported that target reached before position fell back. An isolated fast-refusal run recovered to 460.70s. Paused fast refusal held at 440s. Held-connection runs recovered and a paused run resumed only after the explicit command. |
| `WIN-FP1-005` | Medium | **FAIL, open.** Ordinary 75s and 35s seeks and a private near-end completion passed. Public playback from the 141s mark of `5C_HPTJg5ek` marked local history complete but scheduled recovery around 148.60s on a 148.58s video. The branch that treated this final transition as interrupted remains undetermined. |
| `WIN-FP1-006` | Low | **PASS, closed for the reported issue.** Native AV1 2160p60 reported 59.9 source fps at 3840×2160 with 10-bit output. The deliberately unavailable 4320p120 request produced the expected notice while the 4K stream kept rendering. |
| `WIN-FP2-003` | Medium | **PASS, closed for the reported issue.** Direct online search warmed 42 results, direct offline startup read the same 42, and an explicit offline Videos filter read its 20 cached items. Private search wrote no search cache or history. The signed-in online search wrote no public cache and the signed-in offline search left the existing public cache row unused and intact. |

### FP4 Windows runtime findings

See [the verification matrix and archive location](WINDOWS_TEST_RESULTS.md#fp4-windows-ui-motion-and-accessibility-verification).

| ID | Severity | Status, reproduction and evidence |
| --- | --- | --- |
| `WIN-FP4-001` | Low | **Confirmed.** Search for Big Buck Bunny and click the visible Blender result with motion enabled. At about 40–50ms in `card-to-watch-frames.png`, the moving thumbnail overlays a full-size copy of the same art. The duplication clears when the viewport settles. |
| `WIN-FP4-002` | Medium | **Confirmed in UI Automation.** Enter a Search query, focus the populated header Edit and inspect its UIA properties. Both Name and HelpText are empty, although adjacent controls have names. The user reported clear Narrator speech in the prompted sample. The precise Search-field utterance was unrecorded. |
| `WIN-FP4-003` | Low | **Coverage gap.** The native Load more comments focus request brought the button into view, but retained OS focus and a keyboard-only activation were unverified. Mixed-DPI monitor moves and a broader Narrator audit also remain open. |
