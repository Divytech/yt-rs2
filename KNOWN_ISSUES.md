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

- **Taskbar playback progress visibility (`ITaskbarList3`):** Pass 1 (`7702472`) moved taskbar progress to the UI thread and added the `TaskbarButtonCreated` handshake and HRESULT-checked caching. Pass 2 latched the handshake to prevent loss during COM reentrancy. The first Windows run confirmed visible loading, playing, paused, seek, and video-switch states. Explorer restart resilience remains a live coverage gap. The [corrective reverification](WINDOWS_TEST_RESULTS.md#fp31-windows-corrective-reverification-2026-12-18) closes the two state defects below.
- **`WIN-FP3.1-001` · Low · Closed after Windows reverification:** The original issue held a static normal fill during `Buffering`, including 193‰ after a backward seek and 13‰ in the rate-cap test. The corrected release showed a moving indeterminate stripe in the same rate-cap scenario and restored normal fill at 7‰ after the 4.40s stall and 13‰ after the 8.27s stall.
- **`WIN-FP3.1-002` · Low · Closed after Windows reverification:** The original release left a yellow paused bar at 1000‰ when `jNQXAC9IVRw` reached the end. Replaying it to genuine `Ended` at 18.94s in the corrected release cleared the indicator while the app remained open. The second video started with fresh progress.
- **`WIN-DESKTOP-001` · Medium · Closed for the verified Windows regression.** Previously the app phase remained Paused after unlock and playback advanced during the next lock. The corrective sync was verified with lock pause On and background playback Off. Both consecutive locks paused, then actual playback, app phase and Windows media agreed on Playing after unlock. A manually paused third cycle held 202.70s and stayed Paused. See the [power reverification](WINDOWS_TEST_RESULTS.md#windows-desktop-power-corrective-reverification-2026-12-18).
- **`WIN-DESKTOP-002` · Medium · Closed for the verified Modern Standby regression.** Previously Windows resumed from Modern Standby and the video started without a Play command. On the corrected release, Kernel-Power 506/507 confirmed standby and wake. The player stayed paused at 258.18s with Windows media Paused and resumed only after explicit Play. See the [power reverification](WINDOWS_TEST_RESULTS.md#windows-desktop-power-corrective-reverification-2026-12-18).
- **`WIN-DESKTOP-003` · Low · Open after the Windows corrective retest.** The WinRT toast implementation built and its three focused tests passed. With app desktop and background-error notifications on, Windows notifications on, and Do Not Disturb off, launching a fresh minimized portable instance with `https://youtu.be/00000000000` again logged the unavailable-video error with no visible banner or retained entry. The expected portable Start Menu shortcut was absent after both runs. The reason for the missing shortcut and delivery remains unconfirmed. The disabled run also showed no notification, so suppression remains unverified. See the [Windows retest evidence](WINDOWS_TEST_RESULTS.md#win-desktop-003-windows-notification-reverification-2026-12-18).
- **Slight delay before new thumbnail appears on video switch (Fixed in FixPhase 4):** Card clicks now carry the already-cached card thumbnail URL and rect into the watch viewport (`UiAction::OpenWatchMorph`), so `video_viewport` and the PiP placeholder reuse the `ThumbCache` texture instead of fetching `https://i.ytimg.com/vi/{vid}/hqdefault.jpg` fresh; queue-entry thumbnails cover queue-driven navigation, and the previous video's frame crossfades out during the shared-element morph.
- **Keyboard focus reaching `Load more comments` below the visible viewport (Fixed in FixPhase 4):** `design::scroll_focused_into_view` scrolls the button (and focused grid cards) into view exactly when keyboard focus arrives; verified by the headless `load_more_comments_scrolls_into_view_when_focused` regression test.
- **Non-Windows OS Shell Integrations Untested / Degraded by Design:** Linux (`MPRIS`, `StatusNotifierItem`, desktop notifications) and macOS (`MPNowPlayingInfoCenter`, `NSStatusItem`) shell bridges are not implemented; non-Windows builds cleanly expose in-app PiP, Audio-Only mode, shortcuts, drag-and-drop, and Unix-socket single-instance IPC while marking Windows shell capabilities unavailable.
- **Multi-Viewport PiP WGL Context Sharing Caveat:** Native PiP uses `eframe` / `egui` `show_viewport_immediate` sharing the `GlVideoSurface` texture ID across viewports. Mixed-DPI monitor transitions and PiP rendering while the main window is hidden to tray remain worth checking on additional GPU drivers.
- **Installer-Dependent Integrations:** Per-user Inno Setup installer (`packaging/windows/yt-rs.iss`) with Start Menu `AppUserModelID` (`yt-rs.Desktop`) and clean `--cleanup-user-registrations` uninstall was implemented in Phase 8; background-error/new-upload notification delivery migrated from the legacy `NIF_INFO` tray balloon to WinRT `ToastNotification` (WIN-DESKTOP-003 corrective pass) with a runtime-created AUMID shortcut for portable invocations, while `ToastActivatorCLSID` deep-link activation from toast clicks and Authenticode code signing remain open.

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
| `WIN-FP1-001` | Medium | **FAIL, open — second corrective fix applied 2026-12-18 (`120a19e`), Windows re-verification PENDING.** Playing fast refusal and repeated seeks ended Error at 59.08s in the supplied suite. In the repeated case the latest target changed to 200s, and one seek event reported that target reached before position fell back. An isolated fast-refusal run recovered to 460.70s. Paused fast refusal held at 440s. Held-connection runs recovered and a paused run resumed only after the explicit command. Root cause found and fixed: the recovery refresh's CDN probe reported transport-level connection refusals with the `403` marker, so `try_schedule_recovery` selected the fast expired-URL cadence and the 3-attempt budget collapsed (~4.6s) inside the 13s blackout. Transport refusals now report a distinct reason and keep the outage spacing (attempt 3: 7000ms → 8500ms), so the bounded budget spans the blackout; retry limits, seek targets and pause intent are unchanged. Covered by 3 focused regression tests. |
| `WIN-FP1-005` | Medium | **FAIL, open — second corrective fix applied 2026-12-18 (`dfd3d5f`), Windows re-verification PENDING.** Ordinary 75s and 35s seeks and a private near-end completion passed. Public playback from the 141s mark of `5C_HPTJg5ek` marked local history complete but scheduled recovery around 148.60s on a 148.58s video. Root cause found and fixed: a pending seek whose target lies in the file's final moments cannot pass the 600ms settle hold before `eof-reached` latches, so genuine completion stayed "unsettled" and each recovery reload restored the same near-end target straight back into immediate EOF (the observed attempt-1→2→3 loop). Tail targets within `EOF_SEEK_TAIL_SECS` (1.5s) of the end are now settled as satisfied at a genuinely-at-end position; mid-file targets still recover with the target preserved. Covered by 3 focused regression tests. |
| `WIN-FP1-006` | Low | **PASS, closed for the reported issue.** Native AV1 2160p60 reported 59.9 source fps at 3840×2160 with 10-bit output. The deliberately unavailable 4320p120 request produced the expected notice while the 4K stream kept rendering. |
| `WIN-FP2-003` | Medium | **PASS, closed for the reported issue.** Direct online search warmed 42 results, direct offline startup read the same 42, and an explicit offline Videos filter read its 20 cached items. Private search wrote no search cache or history. The signed-in online search wrote no public cache and the signed-in offline search left the existing public cache row unused and intact. |

### WIN-FP1 second corrective pass status · 2026-12-18

Code fixes `120a19e` (WIN-FP1-001) and `dfd3d5f` (WIN-FP1-005) on top of `3656ade`; both diagnose the exact Windows Pass 2 evidence (see [PROGRESS.md](PROGRESS.md)). Linux gates: fmt clean, Clippy `-D warnings` clean, **187 passed / 0 failed**, release build exit 0, and the mingw-w64 `x86_64-pc-windows-gnu` cross-check clean with zero warnings. Both defects remain open until the [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §8 retests (FP1-W07R relay cases, FP1-W05R near-end/EOF cases) pass on a native Windows run.

### Latest Windows FP1 reverification · 2026-12-19

| ID | Severity | Current status and evidence |
| --- | --- | --- |
| `WIN-FP1-001` | Medium | **Confirmed, FAIL, open.** With the §8 13s media outage, fast-refusal seeks recovered in 2/3 playing, 0/3 repeated and 0/3 paused runs. The seven failures returned Error at 59.08–62.18s with zero rendering, despite the corrected transport reason. Errors were logged before service restoration. Held connections recovered. Root cause of the remaining failures is unconfirmed. [Results and reproduction](WINDOWS_TEST_RESULTS.md#win-fp1-001--cdn-outage-recovery) |
| `WIN-FP1-005` | Medium | **PASS for the requested Windows retest.** Three public near-end runs, private and explicit tail-seek controls, ordinary EOF, and queue advancement completed without unnecessary recovery. Mid-file seek recovery remained possible. The plan's joint closure remains pending on WIN-FP1-001. [Results](WINDOWS_TEST_RESULTS.md#win-fp1-005--genuine-eof-and-its-recovery-guard) |
| `WIN-FP1-007` | Low | **Confirmed, FAIL, open.** In two fresh profiles, play the §8 1080p fixture, pause at 18s, hold new media connections during the 19–32s interruption, seek to 440s at 20s, and explicitly resume at 50s. Playback correctly held at 440s before Resume and rendered advancing positions through 452.02s and 451.83s afterward, but the diagnostic phase continued to read Paused. Visible control impact and cause are unverified. [Run 1](target/windows-fp1-reverify-3656ade5e5ba/stalled-paused/trace.log) · [Run 2](target/windows-fp1-reverify-3656ade5e5ba/stalled-paused-2/trace.log) |

### Manual Wi-Fi follow-up (2026-12-19)

- **WIN-FP1-001 manual Wi-Fi result: PASS.** The user reported successful network recovery, multiple seeks, and paused recovery after disconnecting and reconnecting Wi-Fi. The controlled CDN-only results remain open.
- **WIN-FP1-005 manual result: PASS.** The user reported successful video completion and queue advancement, consistent with the controlled EOF results.
- The WIN-FP1-007 diagnostic playback-phase check remains open. [Manual verification record](WINDOWS_TEST_RESULTS.md#manual-wi-fi-reverification-2026-12-19)

### FP4 Windows runtime findings

See [the verification matrix and archive location](WINDOWS_TEST_RESULTS.md#fp4-windows-ui-motion-and-accessibility-verification).

| ID | Severity | Status, reproduction and evidence |
| --- | --- | --- |
| `WIN-FP4-001` | Low | **Confirmed.** Search for Big Buck Bunny and click the visible Blender result with motion enabled. At about 40–50ms in `card-to-watch-frames.png`, the moving thumbnail overlays a full-size copy of the same art. The duplication clears when the viewport settles. |
| `WIN-FP4-002` | Medium | **Confirmed in UI Automation.** Enter a Search query, focus the populated header Edit and inspect its UIA properties. Both Name and HelpText are empty, although adjacent controls have names. The user reported clear Narrator speech in the prompted sample. The precise Search-field utterance was unrecorded. |
| `WIN-FP4-003` | Low | **Coverage gap.** The native Load more comments focus request brought the button into view, but retained OS focus and a keyboard-only activation were unverified. Mixed-DPI monitor moves and a broader Narrator audit also remain open. |

### FP4.1 stale frame presentation · 2026-12-19

| ID | Severity | Status and evidence |
| --- | --- | --- |
| `WIN-FP4.1-001` | Medium | **Code fix complete; Windows visual verification PENDING.** Manual Windows testing reported the player briefly displaying the video's first frame behind the loading indicator while recovering from a network interruption, seeking, or switching to the next queued video. Root cause: `loadfile` opened every replacement stream at position 0 and `render_if_needed` presented that frame before the post-`FileLoaded` restore/resume seek landed; recovery reloads also dropped the last valid frame to the loading thumbnail. Fixed in `src/mpv/player.rs` (loadfile `start=` at the intended position; bounded presentation hold released by `presentation_hold_released`), `src/mpv/state.rs` (pure release predicate + `EOF_SEEK_TAIL_SECS` settlement) and `src/app/{state,runner}.rs` (`video_texture_visible` retains the last frame while `Recovering`). Covered by 4 deterministic regression tests; `191` Cargo tests pass on Linux. Await the [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §9 FP4.1-W01..W04 visual checks on a freshly compiled Windows EXE before closing. |

The agent's intermittent HTTP 403 fallback on 4K startup (see the 2026-12-19 benchmark section) remains a known issue and is outside FP4.1's scope. No other behavior was changed in this pass.


#### FP4.1 Windows runtime findings

| ID | Severity | Current status and evidence |
| --- | --- | --- |
| `WIN-FP4.1-001` | Medium | **Open.** No premature first frame was seen in the sampled held-connection, ordinary seek or initial queue loading transitions. A rapid seek froze despite showing the new target, the fast-refusal run fell back to a frozen 59.08s, and the queued video returned to its loading thumbnail after initially starting at 96s. Full visual acceptance failed. [Runtime evidence](WINDOWS_TEST_RESULTS.md#fp41-windows-visual-runtime-verification) |
| `WIN-FP4.1-002` | High | **Code fix complete; Windows runtime verification PENDING.** On the fresh Windows release, open `https://youtu.be/aqz-KE-bpKQ?t=35s` or the 4K fixture at 35s. Expected playback at the supplied position. The player showed `mpv loadfile: invalid parameter` and stayed at 00:00. Root cause: the FP4.1 command passed the per-file `start=<pos>` option as the third `loadfile` argument, which since mpv 0.38.0 is the playlist insertion index, so the pinned mpv 0.42 DLL parsed `start=35.000` as an index and returned `-4`. Fixed in `src/mpv/player.rs`: the command is now `loadfile <url> replace -1 start=<pos>` (index placeholder `-1`, options fourth) per the [mpv manual](https://mpv.io/manual/stable/#command-interface-loadfile); loads without a start position keep the previous three-argument form. Covered by 3 deterministic argv-construction regression tests; `194` Cargo tests pass on Linux. The fix is compiled and unit-tested only — no timestamped Windows playback has been run on a rebuilt EXE. Close only after a fresh Windows build plays the 35s timestamp and the saved-resume queue entry. [Windows capture](target/windows-fp41-7f19112/seek-visual/invalid-load.png) and [command result](target/windows-fp41-7f19112/libmpv-command-check.log) |
| `WIN-FP4.1-003` | Medium | **Observed, open.** In a fresh signed-out profile, open Big Buck Bunny from its beginning at 1080p60. One recorded run moved from loading art to a black viewport and stayed at 00:13 with no decoded progression through 37.39s. Other fixtures started. The cause and frequency are unconfirmed. [Startup images](target/windows-fp41-7f19112/startup/timeline.png) and [trace](target/windows-fp41-7f19112/startup/trace.log) |

Physical Wi-Fi checks on the FP4.1 release remain untested. The controlled relay results and prior user observations are attributed separately.


#### FP4.1 corrective Windows retest

| ID | Status and evidence |
| --- | --- |
| `WIN-FP4.1-002` | **Command fix verified.** The corrected call was accepted by the pinned DLL and landed at 35.000s locally. A real 35s URL displayed moving video to 53.88s. No invalid-parameter error occurred on the corrected app runs. Keep the joint saved-resume acceptance open until the queued successor plays continuously. [Results](WINDOWS_TEST_RESULTS.md#fp41-corrective-windows-results) |
| `WIN-FP4.1-001` | **Open.** Spaced seeks and the playing fast-refusal reload showed the expected frame continuity. The rapid pair froze at 200s, and the queued successor showed a black viewport at 634.57s during HTTP 403 recovery before briefly resuming at 96s. The paused scenario was untested because metadata retrieval failed. [Seek evidence](target/windows-fp41-corrective-14e1021/seeks/visual.png) and [queue evidence](target/windows-fp41-corrective-14e1021/queue/reentry.png) |
| `WIN-FP4.1-003` | **Open.** The black initial 1080p60 startup did not recur. This run instead started visibly at 00:00 and later froze in recovery following an upstream 403. The frequency of the prior startup symptom remains unverified. [Startup images](target/windows-fp41-corrective-14e1021/startup/visual.png) |

The short 4K HDR run decoded the requested AV1 resolution but buffered for 22.6s. The SDR native-HTTPS attempt never produced a video frame. The current run did not establish a stable 4K result or identify a new 4K-specific cause. [4K evidence](target/windows-fp41-corrective-14e1021/4k-hdr/visual.png)

### FP4.2 unavailable quality fallback · 2026-12-20

The user's latest manual round (recorded separately in [WINDOWS_TEST_RESULTS.md](WINDOWS_TEST_RESULTS.md#user-manual-verification-round-2026-12-20)) reported that a previously selected 2160p quality prevented another video from playing because that video supports a maximum resolution of 1080p.

| ID | Severity | Status and evidence |
| --- | --- | --- |
| `WIN-FP4.2-001` | High | **Code fix complete; Windows runtime verification PENDING.** With 2160p selected, opening a 1080p-max video produced `requested 2160p is unavailable for this video` on the new-video load path and left the player in `PlaybackPhase::Error` instead of playing. Root cause: the strict WIN-FP1-006 manual-selection error also governed carried-over preferences on newly opened videos (queue/playlist transitions included). Fixed in `src/streams/quality.rs` (pure `manual_fallback_mode`: highest available height within the preferred limit, lowest height above it when every variant exceeds the preference, fps pin dropped when its variant is missing) and `src/app/state.rs` (`load_stream_quality` applies the fallback only on `!is_quality_switch && !is_recovery`; the stored preference is preserved, `effective_quality` tracks the actual selection and a status note names both; the quality menu shows the actual selection via `src/app/runner.rs`). Explicit in-video quality requests and same-video recovery reloads keep the strict WIN-FP1-006 error. Covered by 4 deterministic regression tests (4K preferred → 1080p max → 4K available again, missing fps variants, queue transition) plus the extended strict-switch guard; `198` Cargo tests pass on Linux. Await the [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §10 FP4.2-W01..W04 checks on a freshly compiled Windows EXE before closing. |

The remaining user-manual findings from the same round — rapid seeking freezing on approximately 4/10 attempts, the seek bar temporarily resetting during buffering, a noticeable temporary freeze on quality switching, partial auto-quality adaptation, and 4K60 buffering during poor connectivity — are preserved for subsequent phases and were not touched by this fix.


#### FP4.2 Windows runtime results

| ID | Severity | Current status |
| --- | --- | --- |
| `WIN-FP4.2-001` | High | **CLOSED — Windows-verified fixed** for the reported new-video failure. Direct, queue and local playlist transitions to a 1080p-max video played at 1080p, the 2160p preference returned on a later 4K video, and a missing FPS variant fell back and restored. [Results](WINDOWS_TEST_RESULTS.md#fp42-windows-runtime-verification) |
| `WIN-FP4.2-002` | Medium | **Confirmed, open — deferred to FP4.5** (per the FP4.3 directive). With 2160p preferred, open `YE7VzlLtp-4` and wait for 1080p playback. Issue an unavailable 4320p120 request via the in-video benchmark switch. Expected the Quality menu to remain at 1080p. The notice appeared and 1920x1080 playback continued, but the Quality menu changed to 2160p. [Before](target/windows-fp42-6e2cad1/direct/fallback-menu.png), [after](target/windows-fp42-6e2cad1/direct/strict-while-playing.png), [exact notice and decoded size](target/windows-fp42-6e2cad1/direct/strict-uia.log) |

### FP4.3 rapid-seek freeze and timeline stability · 2026-12-20

The user's 2026-12-20 manual round (recorded separately in [WINDOWS_TEST_RESULTS.md](WINDOWS_TEST_RESULTS.md#user-manual-verification-round-2026-12-20)) reported rapid seeking freezing on approximately 4/10 attempts (requiring another seek or reopening the video) and the seek bar temporarily resetting to an incorrect position during buffering or recovery before returning to the intended timestamp. Both are addressed by the FP4.3 fixes; the other manual findings (temporary freeze on quality switching, partial auto-quality adaptation, 4K60 buffering during poor connectivity) remain preserved for subsequent phases.

| ID | Severity | Status and evidence |
| --- | --- | --- |
| `WIN-FP4.3-001` | High | **Code fix complete (commit `c599f51`); Windows runtime verification PENDING.** Rapid consecutive seeks intermittently froze playback with the clock at the latest target and no decoded frames (Windows FP4.1-corrective case 4b: frozen 19.6 s+; user: ~4/10 attempts). Root cause: `evaluate_seek` held unconditionally while `libmpv` reported `seeking = true`, so the WIN-FP1-001 re-issue budget was unreachable for a stalled in-flight seek and the manual "another seek" remedy was never automated. Fix: the in-flight hold is bounded by `SEEK_IN_FLIGHT_STALL` (8 s); past it the latest target is re-issued under the existing `MAX_SEEK_REISSUES`/backoff budget and finally abandons; the stalled path never confirms `Reached`; the `eof_reached` hold (WIN-FP1-005) is unchanged; pause intent and recovery schedules untouched. Covered by `stalled_in_flight_seek_is_reissued_under_the_bounded_budget`, `eof_hold_semantics_are_unchanged_for_stalled_in_flight_seeks` and the updated `lost_seek_from_fast_refusal_is_reissued_after_backoff` (negative-verified), plus the app-level rapid/paused-seek guards. Await the [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §11 FP4.3-W01..W05 checks on a freshly compiled Windows EXE before closing. If a freeze survives the bounded re-issue window on Windows, capture `YT_TRACE=1` `TRACE_SEEK` output — a stall surviving 10 re-issues points at the demuxer/stream layer and is a documented FP4.4 candidate. |
| `WIN-FP4.3-002` | Medium | **Code fix complete (commit `889d633`); Windows runtime verification PENDING.** During buffering/recovery the seek bar temporarily reset to 00:00 (Windows FP4.1-corrective case 6a: "the clock briefly showed 00:00 while the prior frame was held"). Root cause: `MpvPlayer::load` zeroed the observed timeline even for recovery reloads of the same video, and `time-pos`/`duration` property changes with a null payload ("unavailable" while a file reloads) reset the values to 0.0. Fix: pure `reload_timeline` keeps the intended position (restore/seek target when known, else the last observed position) and last duration for recovery reloads only — fresh videos reset as before; pure `observed_timeline_value` keeps the last known value for unavailable/non-finite/negative payloads while genuine payloads always apply. Presentation-layer only; frame presentation, seeking logic and the playback state machine untouched. Covered by `recovery_reload_keeps_intended_timeline_instead_of_resetting_to_zero` and `unavailable_timeline_property_updates_preserve_last_known_value` (negative-verified). Await the §11 FP4.3-W04 timeline checks before closing. |


#### FP4.3 Windows runtime retest

| ID | Latest evidence |
| --- | --- |
| `WIN-FP4.3-001` | **Windows runtime PASS in the tested scope.** All 10 ordinary rapid pairs resumed at the final target in 0.60-2.14s. The buffered and paused cases also passed. No ordinary seek freeze exceeded 10s. The in-flight retry budget is verified by focused tests. It was not exhausted in the native samples. [Pair results](WINDOWS_TEST_RESULTS.md#fp43-windows-runtime-results) |
| `WIN-FP4.3-002` | **Confirmed, FAIL, open.** After the 13s media outage and rapid 440s then 200s seek, the app acknowledged 200s but displayed 79.35s (01:19) during recovery. The visible thumb was at that earlier location for about 10.0s. Playback ultimately resumed from 200s. The checked timeline did not reset to 00:00. Incorrect rollback remains a failure of this acceptance criterion. [Visual evidence](target/windows-fp43-e624e50/recovery/visual.png), [trace](target/windows-fp43-e624e50/recovery/trace.log) |

User-manual follow-up on the tested FP4.3 EXE: the requested physical Wi-Fi disconnect, 7:20 then 3:20 seek, reconnect and timeline check passed. Keep the separate controlled 01:19 rollback failure open. [Manual evidence](WINDOWS_TEST_RESULTS.md#fp43-user-manual-recovery-follow-up-2026-12-20)

### FP4.4 quality-switch interruption and ABR recovery window · 2026-12-20

The user's 2026-12-20 manual round reported the two FP4.4 objectives: a noticeable
temporary freeze when switching quality manually, and inconsistent Auto resolution
downgrading during sustained poor connectivity (Auto downgrades 4K -> 2K -> 1080p on
some videos but not others).

| ID | Severity | Status and evidence |
| --- | --- | --- |
| `WIN-FP4.4-001` | Medium | **Code fix complete; Windows runtime verification PENDING.** Manual quality switches tore the viewport down to the loading thumbnail (frame dropped, clock at 0:00) and then paid a redundant exact restore seek on top of the `loadfile start=` open (a demuxer flush + keyframe seek + second `PLAYBACK_RESTART` cycle). Fixed in `00bbb56`: same-video switches retain the last frame and the timeline presentation, and the redundant confirm seek is skipped when the stream was opened at the restore target (WIN-FP1-001 recovery target still armed; see `restore_seek_skippable`). Covered by 5 focused regression tests. Await the [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §12 FP4.4-W01/W05/W06 matched before/after latency measurements before closing; **no latency improvement is claimed without those numbers**. |
| `WIN-FP4.4-002` | Medium | **Code fix complete; Windows runtime verification PENDING.** Auto downgrades were inconsistent across videos because the ABR starvation window reset during `Recovering`-phase evaluations: poor connectivity that fails reads looped same-quality recovery reloads (window reset each cycle) instead of downgrading, while slow-but-steady links downgraded normally. Fixed in `11f462d`: `AbrInputs.recovery_hold` retains the window across recovery reloads (user pause still invalidates it); cooldowns, margins and tier selection unchanged. Covered by 3 focused regression tests. Await §12 FP4.4-W02..W04 (controlled bandwidth reduction, recovery, oscillation guard) before closing. |

The progressive byte-range reload architecture is unchanged: quality switches still
reload `libmpv` at the current timestamp rather than swapping DASH segments, so
"seamless" switching is not promised; FP4.4 only removes the avoidable presentation
teardown and the redundant seek cycle from that reload.

### FP4.3 + FP4.4 merge recovery status (pre-verification record)

Both source patches integrated from the verified FP4.2 base. The prior FP4.3 results above remain evidence for the FP4.3-only EXE; no new runtime results exist for the integrated build. WIN-FP4.3-002 remains open for the controlled timeline rollback. WIN-FP4.4-001 and WIN-FP4.4-002 remain pending runtime/measurement verification. WIN-FP4.2-002 stays deferred to FP4.5. Previously deferred notification, UI, CDN and diagnostic issues remain unchanged.

### Integrated FP4.3 and FP4.4 Windows findings (2026-12-20)

| ID | Severity | Merged-build outcome |
| --- | --- | --- |
| `WIN-FP4.3-001` | High | No persistent frozen ordinary seek in ten merged-build pairs. The ten-pair acceptance check failed on a distinct wrong-position symptom below. Preserve the prior FP4.3-only freeze verification as historical evidence. |
| `WIN-FP4.3-002` | Medium | **Confirmed, FAIL, open.** Play `aqz-KE-bpKQ`, refuse its media connections for 13s and issue exact seeks to 440s then 200s about 0.4s apart. Once 03:20 is acknowledged, the clock and thumb should hold until playback restarts. The merged build reverted to 01:08 (68.18s) with an earlier scene for about 14s, then restored 03:20 and advanced from 200.80s. The exact cause of the older observed position remains unconfirmed. The prior user-manual physical Wi-Fi PASS applies to the independent FP4.3 build. [Frames](target/windows-fp43-fp44-merged-e624e50/recovery/recovery-evidence.png), [trace](target/windows-fp43-fp44-merged-e624e50/recovery/trace.log) |
| `WIN-FP4.3-003` | Medium | **Confirmed once, FAIL, open.** In 1080p60 AV1 playback of `aqz-KE-bpKQ`, from roughly 170s issue an exact seek to 115s and 0.40s later to 176s. The sixth pair of ten displayed 02:56 briefly, then continued from 185.07s. Expect decoding to advance from about 176s. The trace marked the wrong position as reached and recorded zero rebuffering and network retries. The cause and reproducibility outside this ten-pair sequence are unconfirmed. [Frames](target/windows-fp43-fp44-merged-e624e50/normal/wrong-seek.png), [trace](target/windows-fp43-fp44-merged-e624e50/normal/trace.log) |
| `WIN-FP4.4-001` | Medium | **Partial verification, open.** The merged EXE retained the frame and timeline in both directions and resumed at the correct decoded sizes. The 1080p switch was faster in two matched runs. Sustained 2160p return was 3.51s and 7.86s slower, with rebuffering. Expect both directions at or below the baseline under matched conditions. The live CDN and starting buffers varied, so the cause of the slower 4K return is unconfirmed. [Timings and loads](BENCHMARKS.md#manual-quality-switch-latency) |
| `WIN-FP4.4-003` | High | **Confirmed once during recovery, FAIL, open.** Play `aqz-KE-bpKQ` at 2160p60 AV1. While recovering after a CDN load failure, select Pause, switch to 1080p, then explicitly Resume. Expect the old scene to stay visible while paused and advancing 1080p from that position afterward. The merged run stayed at 37.15s in `Switching quality`, without a decoded viewport size or movement, for the remaining 16s after Resume. The earlier stream reported HTTP 403 and one rebuffer. The baseline progressed after an equivalent switch from a stable paused stream. A clean merged paused switch and the cause of the failed reload remain unverified. [Merged frames](target/windows-fp43-fp44-merged-e624e50/merged-switch-paused-margin/pause-switch.png), [trace](target/windows-fp43-fp44-merged-e624e50/merged-switch-paused-margin/trace.log) |
| `WIN-FP4.4-002` | Medium | **Windows acceptance UNTESTED, open.** Both timed SDR Auto runs downgraded before the cap. The alternate HDR cap trigger expired on both builds after startup downgrades. Live HTTP 403 and missing decoded playback prevented the merged refusal comparison. The manual controls opened at 1080p HLS with ABR off. Repeat the cap, refusal and manual control with a verified moving 4K60 stream, then capture the first decoded quality after a completed reload. These runs establish neither a starvation-window regression nor the correction. [Controlled-delivery measurements](BENCHMARKS.md#auto-quality-and-controlled-media-delivery) |
| `WIN-FP1-002` / `WIN-FP4.1-003` | Medium | **Existing delivery and startup symptoms observed.** Multiple merged public 4K attempts either received live HTTP 403 during initial loading or opened 1080p H.264 HLS after a 2160p60 AV1 request. The merged quality experiments also included two startup attempts without a decoded frame. The test does not isolate upstream delivery from application reload behavior. [SDR Auto refusal](target/windows-fp43-fp44-merged-e624e50/merged-abr-refusal/trace.log), [HDR manual fallback](target/windows-fp43-fp44-merged-e624e50/merged-abr-manual-triggered/trace.log) |

### FP4.4.1 false missing-audio report during auto downgrading · 2026-12-20

The user's latest manual round (recorded separately in [WINDOWS_TEST_RESULTS.md](WINDOWS_TEST_RESULTS.md#user-manual-verification-round-2026-12-20-fp441-input)) reported: during automatic quality downgrading on a slow connection, Stats for Nerds reports no audio, and the video remains in the loading state until another downgrade selects a quality with audio. Auto downgrading itself was working; the relationship between the missing-audio report and the stalled loading was unconfirmed at report time.

| ID | Severity | Status and evidence |
| --- | --- | --- |
| `WIN-FP4.4-004` | Medium | **Code fix complete (commit `aacf0ff`); Windows runtime verification PENDING.** Root cause: the Stats audio-loss gate `duration > 0 && time_pos > 2 && aid <= 0` was designed for fresh playback where the timeline resets to 0. Since FP4.3/FP4.4 a same-video reload retains the timeline, so the gate stayed open through the whole quality-switch / recovery reload window while `aid` is 0 (libmpv resets track selection on `loadfile replace`; the external `audio-files` track is selected at playback init). On a slow link the reload window is long, so a false red `NO AUDIO (aid=0)` persisted alongside the `Switching quality` loading state until the next downgrade's reload completed with its audio initialized. The audio was never lost — merely not yet initialized. Fix (display-layer only): `audio_loss_indicated` in `src/ui/pages.rs` also requires the playback phase to be settled, suppressing the indication during `Loading`/`SwitchingQuality`/`Recovering`; a genuinely silent video still reports the audio loss once running. Covered by `ui::tests::audio_loss_indication_is_suppressed_during_reload_windows` and `app::tests::auto_downgrade_reload_window_reports_no_false_audio_loss` (both negative-verified against the pre-fix gate). Await the [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §13 FP4.4.1-W01..W03 checks on a freshly compiled Windows EXE before closing. |

Verified by code trace during FP4.4.1, no defect found (documented to close the two open questions from the directive): (1) every non-HLS ABR-capped Auto reload pairs the picked audio stream (`pick_audio_for_policy`, untouched by the `videos`-only cap filter) as `audio-files` before `loadfile`; (2) a failed replacement stream cannot cause an unbounded loading state — fetch failures record `StreamFailure` against the current epoch and the app-level poll schedules the bounded WIN-FP1-001 recovery loop (3 spaced attempts, then Error), while the ABR holds decisions during `SwitchingQuality`/`Loading` so no oscillation occurs. The slow-link reload *duration* itself is inherent to the stream-reload architecture and is unchanged by FP4.4.1; no latency improvement is claimed.

### FP4.4.1 Windows observations (2026-12-21)

| ID | Severity | Confirmation |
| --- | --- | --- |
| `WIN-FP4.4-004` | Medium | **PASS for the reported false red warning.** Two real Auto downgrades and a separate recovery reload showed a nonzero timeline while the audio track was initializing with `aid=0`. Stats displayed the neutral audio segment, and moving video and measured Windows audio returned after each reload. Three attempts were observed in the forced recovery. The genuine silent-video predicate passed its focused test. [FP4.4.1 outcomes](WINDOWS_TEST_RESULTS.md#fp441-windows-runtime-verification-2026-12-21), [Auto screenshot](target/windows-fp441-d633aef/auto/first-reload.png), [recovery screenshot](target/windows-fp441-d633aef/recovery-seek/active-recovery.png) |
| `WIN-FP4.4-005` | Low | **Confirmed, FAIL, open.** Start `aqz-KE-bpKQ` in 2160p60 with Stats visible, pause, switch manually to 1080p, then press Resume. The playhead advanced from 77.38s through 96.37s, the decoded frames moved, and the Windows audio meter measured an active Opus stream. Stats still displayed `[Paused]` through the end of the run. Expect the phase to follow actual playback. The cause is unverified. [Screenshot](target/windows-fp441-d633aef/manual-native/resumed-phase.png), [trace](target/windows-fp441-d633aef/manual-native/trace.log), [audio](target/windows-fp441-d633aef/manual-native/audio.jsonl) |

### FP4.5A mini-player findings (2026-12-21)

| ID | Severity | Status and evidence |
| --- | --- | --- |
| `WIN-FP4.5A-001` | Medium | **Windows runtime verification PENDING (Linux code gates PASS).** The floating bottom-right mini-player (`mini_player_window`) passed all Linux gates (fmt/check/Clippy/219 tests/release build) but has never been observed on a real display: geometry/rounding, live-video rendering and reveal fade, control hit targets and scrubber drag accuracy at OS scaling are unverified. Run WINDOWS_TEST_PLAN.md §14 before closing. |
| `WIN-FP4.5A-002` | Low | **Vestigial `mini_video` setting.** `GlobalConfig.mini_video` is no longer read anywhere (the floating mini-player always presents live video while browsing; the old opt-in and its `ToggleMiniVideo` action were superseded by FP4.5A). The field is kept in the config schema so existing config files keep loading; a future cleanup may remove it with a config version bump. No functional impact. |
| `WIN-FP4.5A-003` | Low | **Mini-player awake-mode shift.** Browsing with a loaded watch now always resolves to `PresentationMode::MiniVideo` (a visible video surface), so with `keep_display_awake` enabled the display stays awake while the mini-player plays, where the pre-FP4.5A audio-style bar (with video off by default) could fall back to system-awake. Consistent with a visible video surface; noted for battery expectations. |
| `WIN-FP4.5A-004` | Low | **First-frame window sizing pass.** A newly shown egui window is laid out in an invisible first sizing pass (egui behavior); in the real multi-pass runtime this is invisible to the user, but one-off harnesses that capture a single frame will not see the mini-player controls on that first frame (headless tests run a warm-up frame). Only affects single-frame capture tooling. |

The audio-style bottom bar is intentionally retained (unchanged) for the Audio-Only
and Picture-in-Picture browsing states; its redesign is explicitly deferred with
the rest of FP4.5B (dragging, resizing, morph animations, audio-only and PiP
redesign). WIN-FP4.2-002 (incorrect quality label after an artificial unavailable
request) and the open FP4.3/FP4.4 runtime items remain unchanged and open.


### FP4.4.1 + FP4.5A integrated candidate (2026-12-21)

Both stage patches are now present in the merge candidate; this is not a fresh runtime or build pass. Preserve historical agent findings and the user's subsequent manual follow-up separately. WIN-FP4.4-004's prior Windows pass remains valid for that tested FP4.4.1 build; reverify on the combined candidate. WIN-FP4.4-005 was reported by the Windows agent; user subsequently reported the two manual follow-ups passed (no new agent retest). The user also noted a noticeable Audio-only to Video delay and temporary thumbnail during loading; lower-priority UI/UX observation, not a new code fix. FP4.5A runtime findings remain pending. Genuine silent-video coverage remains unverified unless separately tested. Earlier open issues are not closed by this merge.

### Integrated Windows observations for FP4.4.1 and FP4.5A

| ID | Severity | Result and evidence |
| --- | --- | --- |
| `WIN-FP4.4-004` | Medium | **PASS in the tested scope.** Two Auto downgrades and an independent recovery reload displayed the neutral audio segment while `aid=0`. Moving video and actual per-process audio output returned. [Auto evidence](target/windows-fp441-fp45a-d633aef/auto/auto-second-pending.png), [recovering](target/windows-fp441-fp45a-d633aef/recovery-seek/recovery-pending.png) |
| `WIN-FP4.4-005` | Low | **Confirmed again, FAIL, open.** Pause during 2160p60 playback, switch to 1080p, then Resume. Position held at 56.47s and video/Opus resumed, but Stats still read `Paused` through committed playback. [Screenshot](target/windows-fp441-fp45a-d633aef/manual-native/stats-after-resume.png), [decoder and meter](target/windows-fp441-fp45a-d633aef/manual-native/analyzed.json) |
| `WIN-FP4.5A-005` | Medium | **Confirmed, FAIL, open.** Play a clip in a 1120×730 app client and press I. The 340px floating window shows moving video, but the title is clipped at the client bottom and the channel is absent. Mute and Close both render in the upper-right and their UI Automation bounds intersect by 26×26px. Expect all metadata and separate control hit areas inside the window. [Screenshot](target/windows-fp441-fp45a-d633aef/browse-native/first-mini.png), [UI bounds](target/windows-fp441-fp45a-d633aef/browse-native/actions.jsonl) |
| `WIN-FP4.5A-006` | High | **Confirmed browsing-path failure, open.** Activate Audio-only while watching a video, go Home, turn off Audio-only using the compact bar and expand the floating window. The UI returned to video mode and continued audio, but no video decoded for over 100s. Watch expansion still had `0x0` decoded size and zero render FPS. Opening a different clip restored video. Expect the same clip’s video to resume without navigation. Exact cause and relationship to the earlier user-observed delay are unverified. [UI operations](target/windows-fp441-fp45a-d633aef/browse-native/actions.jsonl), [trace](target/windows-fp441-fp45a-d633aef/browse-native/trace.log) |
| `WIN-FP4.3-001` | High | **Short regression follow-up.** In a 720p native HTTPS run, the 90s → 52s seek pair settled in telemetry but the clock held near 52.08s until explicit Audio-only reload. The harness also issued a rate change to 1.25× just after settlement. Repeat the pair at fixed speed to isolate the freeze. [Trace](target/windows-fp441-fp45a-d633aef/modes-watch-native/trace.log) |

### FP4.5A.1 corrective fixes (2026-12-21)

| ID | Severity | Status and evidence |
| --- | --- | --- |
| Audio-Only ↔ Video timeline reset | Medium | **Code fix pushed and Windows CI PASS (`50817969526`); live Windows runtime verification PENDING.** `MpvPlayer::load_audio_only` previously zeroed `time_pos`/`duration` and loaded without `start=`; `src/app/state.rs` hardcoded `stream_loaded_at = None`. Now reuses `reload_timeline(...)`, passes `start=` (and `vid=no`) via `loadfile_args_with_vid`, and records `stream_loaded_at = effective_start_pos(seek_pos)`. |
| `WIN-FP4.5A-006` | High | **Code fix pushed and Windows CI PASS (`50817969526`); live Windows runtime verification PENDING.** Three defects on the browsing-bar Video restoration path fixed: (1) `MpvPlayer::load` now sets `vid=auto` both globally and per-file via `loadfile_args_with_vid` (overriding sticky `vid=no`) and logs `set vid=` errors; (2) `BgMessage::RecoveredStreams` now accepts responses for the active `self.watch` while browsing Home/Search/Library instead of dropping them when `current_route().watch_id()` is `None`; (3) `toggle_audio_only` reverts `desktop.audio_only` and keeps the error note if `load_stream_quality` returns `false`. Keep open until Windows confirms real decoded restoration from the compact bar. |
| `WIN-FP4.4-005` | Low | **Code fix pushed and Windows CI PASS (`50817969526`); live Windows runtime verification PENDING.** Added `should_sync_playback` in `src/app/state.rs` and wired it into `src/app/runner.rs` so a `Paused` phase left by an async resume race reconciles back to `Playing` once libmpv reports `paused = false` with `user_paused = false`, even without a discrete `MpvSignal`. Keep open until Windows confirms `[Playing]` returns after Resume following a paused manual quality switch. |

Unchanged open items in this pass: `WIN-FP4.5A-005` (mini-player clipping/control overlap — excluded by strict scope) and `WIN-FP4.3-001` (rapid-seek/speed stall follow-up — excluded by strict scope). Verified CI commit: `93b4c11e1898d26896b79e5dfca13081f780bd3c` (base `18df207c41a4a138093d0c9d9f450389efa91453`, run `50817969526`, `226 passed; 0 failed`, release build + audit + CLI smoke passed). Live Windows runtime checks remain PENDING on the local Windows agent.

### FP4.5A.1 hotfix status (2026-12-21)

| ID | Severity | Status and evidence |
| --- | --- | --- |
| Audio-Only ↔ Video timeline reset | Medium | **CLOSED — user manually verified PASS (2026-12-21) on `dist/windows-fp45a1-fix-fccfaf6/yt-rs.exe`.** Both directions preserve the timeline without resetting to `00:00`. |
| `WIN-FP4.5A-006` | High | **CLOSED — user manually verified PASS (2026-12-21) on `dist/windows-fp45a1-fix-fccfaf6/yt-rs.exe`.** Compact-bar Audio-only → Video restores video decoding and playback without opening another clip. |
| Missing 1440p/2160p quality options (`IOS_PRODUCER` hedge race) | High | **CLOSED — fixed locally and user manually verified PASS (2026-12-21); unpushed.** `resolve_hedged_pair` previously allowed faster `IOS_PRODUCER` (`1080p60` H.264 SDR / AAC max) to preempt `VISIONOS` (`2160p60`/`1440p60`/HDR10/AV1/VP9/Opus). Now awaits primary and uses secondary only on primary failure. `LXb3EKWsInQ` returned 30 streams with 2160p/1440p/Opus **8/8** (was 1/6 on prior builds); live Quality menu showed `2160p` and `1440p`; `1440p60` and `2160p60` decoded live; user confirmed SDR/HDR availability and unsupported resolutions staying hidden. Note: if `VISIONOS` genuinely fails/times out during a mid-playback HTTP-403 recovery (`4k-paused-to-1080p` run), `IOS_PRODUCER` still acts as the working fallback and a pinned `2160p60` recovery briefly enters `phase=Error` (recovery policy left untouched per scope). |
| Thumbnail flash on Audio-only → Video switch | Medium | **CLOSED — fixed locally and user manually verified PASS (2026-12-21); unpushed.** Preserves `has_video_frame` + `retained_video_size` across same-video Audio-only toggles (`vid=no` still stops video decode) and uses the neutral `"Loading..."` surface (no thumbnail/morph) when no retained frame exists. Verified visually in `live-ui-retained` (`00:39 / 10:35`), `live-ui-2` (`00:35 / 10:35`), and user manual tests across both Watch and compact-bar flows. |
| `WIN-FP4.4-005` | Low | **CLOSED — live-verified (`9 ms` and `4 ms` to `phase=Playing` after paused 1080p switch + Resume) and user manually verified PASS (2026-12-21); unpushed.** |

### Selective mini-player repair status (2026-12-21)

| ID | Severity | Status and evidence |
| --- | --- | --- |
| `WIN-FP4.5A-005` | Medium | **CLOSED — fixed locally and user manually verified working on Windows (2026-12-21); unpushed.** Replaced `egui::Window` with `egui::Area` + explicit stage/footer vertical allocation (`META_H = 48`), `12 px` rounded top video corners, soft top scrim, hairline divider, and separated `28×28` `Mute`/`Close` buttons (**6 px gap**, UIA-verified). Added 4-corner drag/snap, aspect-locked resizing (`mini_player_snaps_to_all_four_corners_and_resizes_locked_aspect`), slightly more translucent overlay icon backgrounds, and hover-only overlay icons disappearing 1 s after cursor leave (`mini_player_overlay_icons_show_on_hover_and_hide_after_one_second`; `231/231` tests pass). Verified on `dist/windows-fp45a1-miniplayer-hover/yt-rs.exe` (SHA-256 `1D759E8BB7A5F95F96DC6E185762816E46C9E4081986B5D20A30F0C84B02AAC8`). |

### FP4.5C shared-element morph synchronization status (2026-12-21)

| ID | Severity | Status and evidence |
| --- | --- | --- |
| `WIN-FP4.5C-001` | Low | **Code complete & Windows release compiled (`dist/windows-fp45c-morph-sync/yt-rs.exe`, SHA-256 `C7E26ED903979DB9E753D32B801ACBD2712721B4A763960CF2A50ABAB2F8B8D7`); live visual verification PENDING user manual testing.** Unified Watch page transition, destination controls fade (final `80 ms`), and moving media surface onto one smoothstep elapsed-time clock (`280 ms` Card → Watch & Watch ↔ mini-players; `260 ms` Watch → original card; `100 ms` newly opened thumbnail → first-frame crossfade; `0 ms` reduced motion). Removed hardcoded destination fallback rects and duplicate under-rendered media/thumbnails/CDs; removed the outer pill frame from `audio-mini-popover`. Live runtime/visual checks were not executed per user instruction; keep open until manually verified (including `WIN-FP4-001` duplicate-art check during Card → Watch morph). |



### FP4.5D.5 channel page status (2026-12-22)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| Channel redesign runtime verification | Medium | **CLOSED — user manually verified PASS (2026-12-22) on `dist/windows-fp45d5-channel-page-fix3/yt-rs.exe` (SHA-256 `0E0A082CAAB0B0F1E6EB1C2A74FCA0C4A1914DECD920A5F4D69238190B4C062E`).** Verified after selective fixes: padded full **More info** About dialog (`Phone verified`, clickable `displayCanonicalChannelUrl`, links, stats), unified single-scroll page, `Latest`/`Popular`/`Oldest` sort chips (`chipBarViewModel`), scroll-based infinite loading, clean empty-tab messages, no bogus numeric circles on channel cards, working card `•••` menu, zero tab-switch blink, and full shimmering skeleton loading. |
| Poll bar fidelity | Low | **Honest-fallback limitation (by design).** Community poll bars render only from the parser's percentage strings (derived from `voteRatioIfSelected`); choices without a parseable percentage render as text-only rows. No voting functionality is invented. |
| Channel search availability | Low | **Backend-gated (by design).** The expandable search-within-channel field renders only when the backend supplies `channel_search_params`; channels without it show no search toggle rather than a dead control. |
| `Open in Browser` on Windows | Low | **Inherited behaviour (unchanged scope).** The channel action keeps the pre-existing `ctx.open_url` path from the legacy remote page. If Windows shell-open is needed here, reuse the Share-fix `open_url_in_browser` in a follow-up phase; changing it was outside this visual-redesign scope. |
| Glow blur / backdrop | Low | **Known engine limitation.** No CSS `backdrop-filter: blur` shader in Glow; the About dialog and account menu use solid translucent near-black fills (`RGBA(12, 12, 12, 245)` / `RGBA(8, 8, 8, 240)`). |

### FP4.5D.6 local playlists status (2026-12-23)

| ID | Severity | Status and evidence |
| --- | --- | --- |
| `WIN-FP4.5D6-001` | **High (CLOSED — user manually verified PASS, 2026-12-25)** | **CLOSED — user manually verified PASS (2026-12-25) on `dist/windows-playlist-thumb-fix/yt-rs.exe` (SHA-256 `4B0B6A6461EB5E92D7A82A055D74FEB44A2D9A4A90337C76487E15A336A847E6`, which includes `WIN-FP4.5D6-001` and the playlist thumbnail black-overlay fix).** Root cause: the custom `•••` card menu (`draw_card_action_menu`) rendered in `Order::Tooltip`, which egui hit-tests above the `Order::Foreground` `Add to Playlist` submenu (`ui.menu_button`), so playlist-entry clicks in overlapping regions were swallowed by the parent menu. Fixed by moving the card menu Area to `Order::Foreground` (`src/ui/components.rs`, one production line) with 2 regression tests (`335/335` Windows tests passed; `336/336` after playlist thumbnail fix). |
| Local playlist thumbnail bottom black overlay (`src/ui/library_views.rs`) | Medium | **CLOSED — user manually verified PASS (2026-12-25) on `dist/windows-playlist-thumb-fix/yt-rs.exe` (SHA-256 `4B0B6A6461EB5E92D7A82A055D74FEB44A2D9A4A90337C76487E15A336A847E6`).** Removed flat `Color32::from_black_alpha(102)` bottom 36% scrim from `draw_playlist_cover` and added `playlist_cover_has_no_bottom_black_overlay`. |
| Local playlists redesign runtime verification | Medium | **CLOSED — user manually verified PASS (2026-12-23) on `dist/windows-fp45d6-local-playlists/yt-rs.exe` (SHA-256 `F8DE96DE844E8C62C0C687CE5100080C2AB0855AF22F9E5481A2A7FEF547EF98`).** Tracked priority follow-up: `WIN-FP4.5D6-001` above. |

### FP4.5D.6 Part B online playlist detail status (2026-12-23)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| Online playlist detail Windows runtime verification | Medium | **PENDING user manual testing on CI run `51298716432` artifact (`yt-rs-windows-x64-ci-unsigned.zip`, ID `17647973020`, SHA-256 `e720ba1ea4eb138acf577a7347e6b17310af902af7b4916078a24d524c2d33c0`, commit `c3ff285d2884c36fe5e78b8f8360df8b71410efb`).** Verify: summary panel `238–300px` & responsive `< 850px` / `< 620px` stacking, `112×63px` rounded thumbnails (`80×45px` narrow), all 5 actions (`Play all`, `Shuffle`, `Add to queue`, `Save locally`, `Open in browser`), real-only metadata omission, unavailable video handling, manual `Load More` pagination, `RGBA(8, 8, 8, 240)` menus with `150ms` entrance / Escape & outside-click close, and Light/Dark/Black themes. Automated CI gates passed (audit, fmt, check, Clippy 0 warnings, `265/265` tests, release `--version` smoke). |
| Automatic playlist pagination | Low | **Deferred to D.6B (by scope).** Part B preserves the existing manual `Load More` button (`UiAction::LoadMoreBrowse`). |
| Parts C & D | — | **Implemented & CI green (see section below).** |

### FP4.5D.6 Parts C & D channel playlists & playback queue status (2026-12-23)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| Channel playlist cards & queue Windows runtime verification | Medium | **PENDING user manual testing on CI run `51322424229` artifact (`yt-rs-windows-x64-ci-unsigned.zip`, ID `17658805810`, SHA-256 `d4a184a0cc76656e0e8bd7fc5b06d8ee39fa87353b2d61b387535243db4b0377`, commit `bba91272bbf6c9ccc2609f31e8766c30318fc57c`).** Automated CI gates passed (audit, fmt, locked check, Clippy 0 warnings, `268/268` tests, release `--version` smoke). Verify checklist in [HANDOFF.md](HANDOFF.md). |
| Pre-existing `remove_queued` active-index shift (`src/app/library.rs:1100–1112`) | Low | **Observed, left untouched (no queue semantics changes allowed in Parts C & D).** Deleting the currently active queue entry runs `current.checked_sub(1)`, shifting `queue_idx` to the previous row instead of clearing it (`None`). `reorder_queue` (`src/app/library.rs:1080–1098`) correctly preserves active video identity. |

Earlier open items are unchanged: `WIN-FP4.5D6-001` (priority), WIN-FP4.2-002 (deferred), WIN-FP4.3-002/003,
WIN-FP4.4-001/002/003, and the release blockers in section 8.


### FP4.5D.6B.1 ordered mixed Search results backend status (2026-12-23)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| Mixed ordering backend | — | **Implemented & cloud-verified (see PROGRESS.md).** `BrowsePage.entries` (`SearchEntry`: `Video`/`Live`/`Playlist`/`Channel`) preserves the exact upstream interleaving from a single document-order parse; continuation fragments append in original order with stable-identity dedup; the legacy `videos`/`links` lists are order-preserving projections (never concatenation). All six Linux gates green (`fmt`, locked check, locked Clippy `-D warnings`, 274/274 tests, release build + `--version` smoke, `git diff --check`). Windows runtime verification pending. |
| Search UI still video-grid only | Low | **By scope (B.2 pending).** The Search page renders the unchanged video grid + collapsed ≤100 links list from the projections; nothing consumes the ordered entries for rendering yet. B.2 must read `discovery.page.entries` directly. |
| Channel entry metadata | Low | **Honest-by-design.** Channel entries carry exactly the metadata the legacy `collect_links` extracted (title + target; owner/video-count/thumb empty — not fabricated). Enriching channel metadata is left to B.2 if the reference design requires it. |
| Offline search cache format | Low | **Extended, backward compatible.** Search rows under `search:<hex>` keys now store `Vec<SearchEntry>` in the shared `feed_cache` table; pre-existing video-only rows decode as ordered `Video` entries; unparseable rows drop as cache misses. Private sessions still never write or read the cache. |
| Legacy links cap 100 | Low | **Preserved.** `page.links` remains capped at 100 (legacy UI contract); the ordered entries themselves are capped at `MAX_BROWSE_ITEMS` (2048). |
| One platform-gated test | Low | **Pre-existing.** Pristine `48537e4` runs 269 tests on this Linux sandbox (270 on Windows CI); the B.1 run is 274/274 with zero failures. |

Earlier open items are unchanged: `WIN-FP4.5D6-001` (priority), `WIN-FP4.2-002` (deferred), `WIN-FP4.3-002/003`, `WIN-FP4.4-001/002/003`, and the section 8 release blockers.

### WIN-FP4-LIVE-001 live-stream EOF misclassification status (2026-12-24)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| Live EOF triggers autoplay / unrecoverable pause | **High (CLOSED — user manually verified PASS, 2026-12-24)** | **CLOSED — user manually verified PASS (2026-12-24) on `dist/windows-watch-overlay-flicker-fix/yt-rs.exe` (SHA-256 `C7427FE56EC35103C8BFD3BEF6EFA022ED12A83E8FA558C7335D5981E73CA762`, which includes the uncommitted `WIN-FP4-LIVE-001` tree and Watch overlay flicker fix).** Root causes: (1) active live broadcasts played a finite resolve-time progressive snapshot instead of the advancing live HLS manifest, so mpv hit EOF seconds after load; (2) `EofReached`/`EndFile(Eof)` used the VOD premature-EOF heuristic, so a mid-broadcast EOF was classified `EndedEof` → autoplay advanced (autoplay-on) or latched `Ended` where Play cannot resume (autoplay-off); (3) recovery restored a stale absolute position outside the moved live window. Fix: `PlayerStreams.is_active_live` (strict `videoDetails.isLive`), `PlaybackState.live_stream` + `TransitionOutcome::LiveEof` (EOF consumed, not suppressed), live plan prefers the HLS manifest, bounded `try_schedule_live_recovery` (no stale position, duplicate-signal guard, honest exhaustion error + Retry), and completion decided by the fresh resolve (broadcast ended → normal completion incl. autoplay; still-live → live-edge reload). VOD completion, seek recovery, queue behavior and quality switching are unchanged. All local Windows gates passed (`294/294` tests). |
| Manual per-resolution picks on an active live stream | Low | **Honest limitation (by design).** While a broadcast is active, every quality mode (including manual per-height picks) plays the live HLS manifest, labeled `Live HLS stream`: the per-itag progressive URLs are finite resolve-time snapshots and cannot honor a manual resolution on an ongoing broadcast. Non-live videos keep full manual resolution selection. |
| `is_active_live` trusts `videoDetails.isLive` | Low | **Honest dependency.** The strict active-broadcast flag reads InnerTube `videoDetails.isLive` (the `isLiveContent` fallback stays out because it is true forever on finished-stream archives). If a player response omitted `isLive` during an active broadcast, that load would fall back to VOD semantics (the pre-fix behavior) rather than misclassify a VOD. `VISIONOS` returns the field reliably in all captured fixtures. |
| Watch overlay controls & bottom scrim hover flicker (`src/ui/controls.rs`) | **Medium (CLOSED — user manually verified PASS, 2026-12-24)** | **CLOSED — user manually verified PASS (2026-12-24) on `dist/windows-watch-overlay-flicker-fix/yt-rs.exe` (SHA-256 `C7427FE56EC35103C8BFD3BEF6EFA022ED12A83E8FA558C7335D5981E73CA762`).** Fixed `target == cur == 1.0` decrement oscillation in `overlay_visibility` and `draw_control_row` volume expand via `step_toward`. |

Earlier open items are unchanged: `WIN-FP4.5D6-001` (priority), `WIN-FP4.2-002` (deferred), `WIN-FP4.3-002/003`,
`WIN-FP4.4-001/002/003`, and the section 8 release blockers.

### FP4.5D.7A Account and Local History Redesign status (2026-12-24)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| FP4.5D.7A manual Windows verification | Medium | **CLOSED — user manually verified PASS (2026-12-24).** Windows CI run `51556220216` (commit `5cba57ffe1bbbb6cc31092a64374961734bc628d`, `7,479,865` bytes) passed audit, `fmt`, locked `check`, locked `clippy -D warnings`, `302/302` tests, release build `4m 03s`, `--version` smoke. |
| Signed-in watch history synchronization | **Medium** | **Open — reported during user testing (2026-12-24).** Existing Google account watch history loads correctly, but videos watched inside `yt-rs` while signed in appear only in Local history (not synced back to Google account history). Left untouched by FP4.5D.7B scope. |
| Local history prefix reconciliation cap (`src/app/library.rs`) | Low | **Honest ceiling (`// ponytail:`).** `repo_library::query_history` caps `limit.min(500)` and `StorageCmd::QueryHistory` queries `limit + 1`, so reconciling loaded rows after deletion/`HistoryChanged` caps at `499` rows. |
| Non-Windows date grouping fallback (`src/ui/history.rs`) | Low | **Honest ceiling (`// ponytail:`).** Windows uses Win32 `FileTimeToSystemTime` + `SystemTimeToTzSpecificLocalTime`; non-Windows targets fall back to UTC calendar dates. |
| `WIN-FP4.5D6-001` (Add to playlist) | Priority | **Open (left untouched by scope).** |

### FP4.5D.7B Account and Local Subscriptions Redesign status (2026-12-24)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| FP4.5D.7B manual Windows verification | Medium | **Local Subscriptions CLOSED — user manually verified PASS (2026-12-24) on `dist/windows-local-subs-sort-latest/yt-rs.exe` (SHA-256 `F210920766E3998EDD15780BFDF2FAEE2A7A7CFB235CECBD1DF1462F5B2EBCD7`), covering FP4.5D.7B Local Subscriptions (`d99c6348f486`), the avatars/card-initials/auto-refresh selective fix (`1ae6f2382954`, CI `51588775098`), and the `All channels` mixed latest-upload sort fix (`316/316` tests).** Account Subscriptions (`BrowseTab::Subscriptions`) was not separately called out in the manual pass note; automated CI `51582284658` passed (`309/309` tests). |
| Signed-in watch history synchronization | **Medium** | **Open (left untouched by scope).** Videos watched inside `yt-rs` while signed in appear only in Local history. |
| `WIN-FP4.5D6-001` (Add to playlist) | Priority | **Open (left untouched by scope).** |

Earlier open items remain unchanged: `WIN-FP4.2-002` (deferred), `WIN-FP4.3-002/003`, `WIN-FP4.4-001/002/003`, and section 8 release blockers.

### FP4.5D.7C Favorites and Watch Later Redesign status (2026-12-24)
| Item | Severity | Status and evidence |
| --- | --- | --- |
| FP4.5D.7C manual Windows verification | Medium | **CLOSED — user manually verified PASS (2026-12-24).** Windows CI run `51604964057` (commit `1046c6d0972bf43937acbb7f58fa7e81f09ce218`, artifact `17775124681`, `7,575,461` bytes, SHA-256 `c7dea74c91a9738989dea77ee5a63a3fdb8e9c039148e85a2da69e550cd0cc1a`) passed audit, `fmt`, locked `check`, locked `clippy -D warnings`, `322/322` tests, release build `4m 35s`, and `--version` smoke. |
| Missing Google account subscription-status indicator | **Low–Medium** | **Open — recorded during FP4.5D.7C handoff (2026-12-24).** Account subscribe/unsubscribe actions work during user verification, but the UI lacks a Google account subscription-status indicator. Left untouched by scope. |
| Signed-in watch history synchronization | **Medium** | **Open (left untouched by scope).** Videos watched inside `yt-rs` while signed in appear only in Local history. |
| `WIN-FP4.5D6-001` (Add to playlist) | Priority | **Open (left untouched by scope).** |
| Local collection reconciliation cap (`src/app/library.rs`) | Low | **Honest ceiling (`// ponytail:`).** `reconcile_collection_items` caps in-place refetch at `1000` loaded rows (matching `repo_library::query_collection_items`). |

### FP4.5D.8A Settings redesign status (2026-12-24)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| FP4.5D.8A manual Windows verification | Medium | **CLOSED — user manually verified PASS (2026-12-24); user tested the final fixed build and marked FP4.5D.8A passed/tested** on `dist/windows-fp45d8a-settings/yt-rs.exe` (SHA-256 `61586939382129839D8C7E656B6D8744BDC30FBB4788B9F3CF8A162A991F10C6`). Automated gates passed (`326/326` tests incl. 10 new settings tests, Clippy 0 warnings, release build, `--version`/launch smoke). Checklist in [HANDOFF.md](HANDOFF.md). A resized-window screenshot during verification exposed a settings content-width overflow (toggles pushed off-window); fixed by clamping the scroll content width to the available panel width before final staging. |
| `WIN-FP4.5D6-001` (Add to playlist), signed-in watch history sync | Priority / Medium | **Open (left untouched by scope).** No settings values, defaults, or persistence changed in FP4.5D.8A. |

Earlier open items remain unchanged: `WIN-FP4.2-002` (deferred), `WIN-FP4.3-002/003`, `WIN-FP4.4-001/002/003`, `WIN-FP4.4.1` items, and section 8 release blockers.

### FP4.5D.8B Settings redesign + scroll jerk status (2026-12-25)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| FP4.5D.8B manual Windows verification | Medium | **CLOSED — user manually verified PASS (2026-12-25)** on `dist/windows-fp45d8b/yt-rs.exe`. Automated gates passed (`341/341` tests incl. 5 new settings tests, Clippy 0 warnings, release build, `--version` smoke). |
| Settings scroll jerk (`WIN-FP4.5D8B-001`) | Low | **Open — deferred by user (2026-12-25), to revisit later.** Scrolling Settings (especially Shortcuts) feels jerky: after certain lines the content auto-adjusts up/down slightly. Diagnosis: row geometry and scroll velocity measure constant (no layout feedback); fractional egui scroll offsets sweep the 1px divider lines through half-pixel raster phases. An integer-offset snap fix (same manual-offset pattern as other pages) is built in `dist/windows-fp45d8b-scrollfix/yt-rs.exe` (`343/343` tests pass) but manual scroll-feel verification was deferred by the user; do not close until the user retests it. |

### FP4.5D.9 Immersive Shorts Player status (2026-12-25)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| FP4.5D.9 manual Windows verification | Medium | **CLOSED — user manually verified PASS (2026-12-25)** on `dist/windows-shorts-fixes-thumb/yt-rs.exe` (SHA-256 `AD0788CBCE4348700E10CDF3BB222CCF8F541230D229754DC99D5D7A917A28DC`, `366/366` tests, Clippy 0 warnings, release build, `--version` smoke), covering the Shorts player fixes (removed bottom scrim, white Subscribe pill, maximized left-side vs non-maximized overlapped metadata, `9:16` cover-cropped thumbnails, retained-size/portrait `fit_shorts_size`, line-unit wheel + vertical swipe + Up/Down navigation, Quality popover) and original-quality Shorts thumbnails (`pick_shorts_thumbnail`, portrait `quantize_thumb_px`, `ThumbCache::texture_hq`). |
| Pressing `I` or navigating Back on a Short plays it in the mini-player (`WIN-FP4.5D9-001`) | **Medium (Priority)** | **Open — reported during user testing (2026-12-25).** Pressing `I` or clicking/pressing Back while watching a Short hands the Short off to the mini-player so it keeps playing there, which should not happen for Shorts. Left untouched in this pass per user request; fix separately by stopping/suppressing mini-player handoff for `Route::Shorts`. |
| No confirmed Google account subscription-status indicator | Low–Medium | **Pre-existing / inherited limitation (honest fallback).** Shorts reuses the local subscribe flag plus Google account subscribe/unsubscribe actions inside the More menu when signed in; it does not fabricate confirmed upstream subscription status. |
| Read-only Shorts comments drawer | Low | **By design (inherited from Phase 6).** The Shorts comments drawer reuses the existing read-only `comments_section` / `RepliesView` flow with no comment mutation controls. |
| No global Shorts recommendation endpoint | Low | **Honest fallback.** Prev/Next navigation traverses the available `is_short` context items in existing order; direct `/shorts/` URLs open as a single-item context rather than calling a fabricated Shorts feed endpoint. |
| Outgoing slide card uses cached snapshot | Low | **By design (single `mpv` engine).** During the `300 ms` vertical slide transition, the outgoing Short renders its cached thumbnail/metadata snapshot so only one `mpv` playback engine runs at a time. |

### FP4.5D.10 Picture-in-Picture (PiP) Redesign status (2026-12-25)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| FP4.5D.10 manual Windows verification | Medium | **CLOSED — user manually verified PASS (2026-12-25)** on `dist/windows-pip-watch-fixes/yt-rs.exe` (SHA-256 `8EDDC5D8717C8B746CCC0E549C5A30460FB6B5E54F2A740E04A336FC96150376`), covering FP4.5D.10 PiP Redesign, the native Win32 `WM_SIZING` aspect-ratio resize lock (`sync_pip_aspect_lock`), the normal Watch `16:9` cover-cropped high-res loading thumbnail, `Up next` skeleton loading, and FP4.5D.8C + FP4.5D.8D Storage & Privacy Redesign. |
| Native PiP corner radius (`DWMWCP_ROUND`) | Low | **Honest platform limitation.** Windows 11 applies `DwmSetWindowAttribute(DWMWCP_ROUND)` (~8 px hardware-antialiased rounded corners + shadow) because the `eframe` glow swapchain is opaque (`alpha = 1.0`), avoiding `with_transparent(true)` WGL black-corner/driver artifacts instead of enforcing exact `12 px` per-pixel alpha corners; Windows 10 falls back to square corners. |
| Previously open issues (unchanged) | Various | Preserved verbatim above: `WIN-FP4.5D9-001` (`I` / Back opens Shorts in mini-player, Medium Priority), `WIN-FP4.5D8B-001` (Settings scroll jerk, deferred), signed-in watch history sync, missing Google account subscription-status indicator, and earlier FP4/Phase 8 items. (`WIN-FP4.5D6-001` was verified PASS on 2026-12-25 per [PROGRESS.md](PROGRESS.md).) |

### FP4.5D.10.1 Unified Native Window Header status (2026-12-25)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| FP4.5D.10.1 manual Windows verification | Medium | **CLOSED — user manually verified PASS (2026-12-26)** on `dist/windows-fp45d10_1-watch-stats/yt-rs.exe` (SHA-256 `528FF9D7C640E55C357711BEB6A18BA404B3D70DEC9311EC5A7DCAAF4AB8F8F8`, Windows CI `51812981393` `384/384` + local Windows `400/400`, Clippy 0 warnings, release build, `--version` smoke). |
| Platform corner & non-Windows decoration behavior | Low | **Honest platform limitation.** Windows 11 uses `DwmSetWindowAttribute(DWMWCP_ROUND)` (~8 px hardware corners unmaximized; `DWMWCP_DONOTROUND` maximized/fullscreen); Windows 10 falls back to square corners. macOS and Linux retain native OS title bars (`window_controls: false`). |
| Previously open issues (unchanged) | Various | Preserved verbatim above: `WIN-FP4.5D9-001` (`I` / Back opens Shorts in mini-player, Medium Priority), `WIN-FP4.5D8B-001` (Settings scroll jerk, deferred), missing Google account subscription-status indicator, `WIN-DESKTOP-003` (toast notification retest), and earlier FP4/Phase 8 items. |

### FP4.6B Google Account Watch History Synchronization status (2026-12-26)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| FP4.6B manual Windows verification | Medium | **CLOSED — user manually verified PASS (2026-12-26)** on `dist/windows-fp45d10_1-watch-stats/yt-rs.exe` (SHA-256 `528FF9D7C640E55C357711BEB6A18BA404B3D70DEC9311EC5A7DCAAF4AB8F8F8`; Windows local gates: `fmt` clean, `clippy -D warnings` 0 warnings, `400/400` tests, release build, `--version` smoke). |
| Signed-in watch history synchronization (this issue) | Medium | **CLOSED — user manually verified PASS (2026-12-26)** on `dist/windows-fp45d10_1-watch-stats/yt-rs.exe`. Root cause confirmed: nothing in `yt-rs` ever reported a watch upstream (stream resolution is deliberately anonymous, and no videostats beacon existed). FP4.6B reports each genuine playback start to the signed-in account via the web player's mechanism: a signed-in WEB-client `player` request (with the player build's `signatureTimestamp`, resolved from `iframe_api` + the player script, cached `6 h`, failure cooldown `10 min`) yields `playbackTracking.videostatsPlaybackUrl.baseUrl`, then one credentialed GET with `ver=2`, `c=WEB`, and a fresh 16-char `cpn` nonce records the watch. Gated by signed-in + not private (`private_mode`/latched `private_route`) + the existing "Save watched videos to this local profile" recording preference; one-shot per video load (buffering, seeks, quality switches, and recovery never re-report); epoch-guarded and aborted across account switches/logout; failures are logged and never interrupt playback. Local history is written independently and unchanged. |
| Periodic watch-time pings not sent | Low | **Honest ceiling (`// ponytail:` in `src/api/watch_stats.rs`).** Only the playback-start ping is reported; the web player's periodic `videostatsWatchtimeUrl` pings (`st`/`et`/`rt` watch-time statistics, "continue watching" positions) are not. History entries still appear; account watch-time statistics for yt-rs sessions may read low. Upgrade when account watch-time stats or resume positions matter. |
| Google account with watch history paused | Low | **Server-side behavior.** If the Google account itself has watch-history recording paused in Google settings, YouTube ignores the beacon server-side; the app does not (and cannot reliably) query that setting and never fabricates a local "synced" claim. |
| Offline cached-metadata fallback plays are not reported | Low | **By design.** `handle_offline_watch_fallback` marks playback as errored and never reaches a genuine `Playing` load, so no upstream watch is reported (nothing actually played from YouTube). |
| Live-stream watches | Low | **Reported like VODs.** Active live broadcasts report on genuine playback start, matching youtube.com behavior; live recovery reloads never re-report. |
| Previously open issues (unchanged) | Various | Preserved verbatim above: `WIN-FP4.5D9-001` (`I` / Back opens Shorts in mini-player, Medium Priority), `WIN-FP4.5D8B-001` (Settings scroll jerk, deferred), missing Google account subscription-status indicator, `WIN-DESKTOP-003` (toast notification retest), and earlier FP4/Phase 8 items. |

### FP4.6C Google Account Subscription Status Synchronization status (2026-12-26)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| Missing Google account subscription-status indicator (this issue; open since the FP4.5D.7C handoff, 2026-12-24) | **Low–Medium** | **Implemented in FP4.6C — Windows runtime verification PENDING.** Root cause: the upstream responses already carry the authenticated subscription state and `yt-rs` ignored it. Verified live from the Linux sandbox: the watch `next` response ships `videoSecondaryInfoRenderer.subscribeButton.subscribeButtonRenderer` with `subscribed: bool` + `channelId` (anonymous answers pair `subscribed: false` with `responseContext.serviceTrackingParams` `logged_in: "0"`), and the modern channel `browse` header carries the state in `pageHeaderViewModel.actions[].flexibleActionsViewModel.actionsRows[].actions[]` (`subscribeButtonViewModel.subscribeButtonContent.subscribeState.subscribed` signed-in per the maintained YouTube.js `SubscribeButtonView` parser; the anonymous variant occupies the same slot with a plain sign-in `buttonViewModel` — live-verified), with the legacy `c4TabbedHeaderRenderer.subscribeButton.subscribeButtonRenderer.subscribed` fallback (the same renderer family the ytm-rs reference reads). FP4.6C parses only answers that self-declare `logged_in: "1"` and whose renderer `channelId` matches the browsed channel; everything else maps to Unknown (`None`) — never a fabricated value. Shared `AccountSubState` (Channel / Watch / Shorts views) confirms states from channel pages, watch responses, and confirmed successful subscribe/unsubscribe mutations; failed mutations preserve the previously confirmed state; in-flight mutations show optimistically and revert on failure; the map clears on logout / login / account switch and stale-epoch messages are dropped. The Channel page split button states Subscribed / Not subscribed / Unknown; the Watch and Shorts account menus show the same verified status; a dedicated credentialed channel browse re-asks once per channel revisit (snapshot replay) or sign-in-on-channel, deduplicated through a bounded `account_sub` task slot and skipped in private sessions. Local subscriptions remain completely independent. Linux gates: `fmt` clean, `check` clean (only the 5 pre-existing Linux-only warnings), `clippy -D warnings` error set byte-identical to the pristine baseline, `425/425` tests (+26), release build, `--version` smoke. |
| FP4.6C manual Windows verification | Medium | **CLOSED — user manually verified PASS (2026-12-26)** on `dist/windows-fp46c-account-subs/yt-rs.exe` (SHA-256 `03F00BB041F7FCFF05678BAAAFA0D19C01B82D97BD8E34A70E87F7AC5A785C76`; Windows local gates: `fmt` clean, `clippy -D warnings` 0 warnings, `426/426` tests, release build, `--version` smoke). Passive initial status gap tracked separately in `WIN-FP4.6C-001` below. |
| Passive Google account subscription status shows `Unknown` (`WIN-FP4.6C-001`) | **Medium** | **Open — reported during user testing (2026-12-26).** Viewing a Channel, Watch, or Shorts page directly without clicking Subscribe or Unsubscribe displays the Google account subscription status as `Unknown`; the status only updates after performing an explicit subscribe or unsubscribe action. Needs live signed-in response shape capture against `src/api/account_subs.rs` (`response_logged_in`, `channel_subscription`, `watch_subscription`) to see why passive `browse`/`next` responses return `None`. |
| Private sessions skip the dedicated status refresh | Low | **By design.** The passive page/watch responses still carry the state when signed in (no extra request), but the dedicated revisit/sign-in refresh request is suppressed in private sessions, consistent with enrichment gating; the status may therefore remain Unknown longer in private mode. |
| Shorts local Subscribe pill remains the local library state | Low | **By design.** The Shorts on-player Subscribe pill keeps toggling the local library subscription (unchanged layout); the verified Google-account status for the Shorts channel is shown inside the More menu's GOOGLE ACCOUNT section. |
| Watch-time pings / `notificationPreferenceButton` / bell state | Low | **Out of scope.** Only the subscription state is read from the subscribe renderers; notification-preference toggles and other bell state are not surfaced or mutated. |

### FP4.6C selective corrective fix + FP4.5D.11A.1 mixed-content backend status (2026-12-26)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| Passive Google account subscription status shows `Unknown` (`WIN-FP4.6C-001`) | **Medium** | **CLOSED — user manually verified PASS (2026-12-26)** on `dist/windows-fp46c-fix-fp45d11a1/yt-rs.exe` (SHA-256 `F21928AD5C9443775EA8DFB79EB9213A8B37C574E1259D8F55ED30E776BDD5A7`, `447/447` tests). Fixed: modern channel header walk accepts the live object form `actions.flexibleActionsViewModel`, removed per-navigation `account_subs.clear()`, Watch falls back once to dedicated credentialed channel browse when state is Unknown, and `Backend.sub_seq` drops stale answers older than a confirmed mutation. |
| Initial subscription status needs a mutation | Medium | **CLOSED — user manually verified PASS (2026-12-26)** (same root causes as `WIN-FP4.6C-001` above). |
| Watch/Shorts passive status when the `next` response carries no state | Low | **Mitigated by design.** If the signed-in watch response omits/mangles the subscribe button, the Watch handler asks once through the dedicated credentialed channel browse (bounded task slot, epoch- and mutation-seq-guarded, skipped in private sessions). Never a mutation, never per-frame. |
| Mixed-content entries not yet rendered (FP4.5D.11A.1) | **Low** | **Backend verified PASS (2026-12-26)** on `dist/windows-fp46c-fix-fp45d11a1/yt-rs.exe` (SHA-256 `F21928AD5C9443775EA8DFB79EB9213A8B37C574E1259D8F55ED30E776BDD5A7`). Typed ordered `FeedEntry` list populated for Home, Search, Channel feeds and Watch related (`discovery.page.entries` / `WatchDetails.related_entries`) with legacy projections intact. Frontend rendering (FP4.5D.11A.2) remains PENDING — read `docs/MIXED_FEED_BACKEND_HANDOFF.md`. |
| Offline Home cache stores cards only | Low | **Known limitation (unchanged by design).** Home/feed disk cache keeps the legacy card rows; the typed mixed-content entries are available for live loads. The signed-out Search cache stores the typed entries (legacy rows still deserialize). |
| Unsupported renderers in mixed feeds | Low | **Honest fallback by design.** Unknown renderers are skipped, never guessed; a shelf whose items are all unsupported is dropped rather than fabricating placeholders; missing metadata stays empty. |
| rust-lld linker on Linux CI images | Low | **Sandbox-only note (not a product issue).** rustc 1.101 links linux-gnu binaries through its bundled `rust-lld`, which ignores gcc's `LIBRARY_PATH`; the Linux gates in this sandbox passed `-C link-arg=-L<gtk-prefix>` via `RUSTFLAGS` (environment-only; production build config unchanged). Windows builds are unaffected. |
| Previously open issues (unchanged) | Various | Preserved verbatim above: `WIN-FP4.5D9-001` (`I` / Back opens Shorts in mini-player, Medium Priority), `WIN-FP4.5D8B-001` (Settings scroll jerk, deferred), `WIN-DESKTOP-003` (toast notification retest), and earlier FP4/Phase 8 items. |

### FP4.5D.11A.2A — Clean Mixed-Content Home Feed status (2026-12-26)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| Home mixed-content frontend (`FP4.5D.11A.2A`) | Low | **Implemented and Windows CI green — manual Windows verification PENDING.** Code SHA `5e003ebc174534c4e9fa4e388a374f4254349a76`, CI run `51943343201`, `458/458` tests, artifact `17909409468` (`7,836,389` B, `sha256:522bfe06528b2bf8f133ff9842c13f46cc481c2efbce1e3f253848f365be3eea`). |
| Offline Home cache stores cards only | Low | **Known limitation (unchanged by design).** Offline disk cache persists legacy `VideoCard` rows; Home renders them via `legacy_cards` grid fallback when `entries` is empty. Typed mixed-content entries appear on live loads. |
| No watch-progress bar ratio on Home `VideoCard` | Low | **Honest fallback by design.** Upstream `VideoCard` carries no watch-progress ratio; Home shows the `WATCHED` badge via `card_ctx.watched_ids` rather than inventing progress bars. |
| Remaining mixed-feed UI phases (`FP4.5D.11A.2B/2C/2D`) | Low | **PENDING.** Search, Channel, and Watch related mixed-content frontends were intentionally excluded from this Home-only phase. |
| Previously open issues (unchanged) | Various | Preserved verbatim above: `WIN-FP4.5D9-001` (`I` / Back opens Shorts in mini-player, Medium Priority), `WIN-FP4.5D8B-001` (Settings scroll jerk, deferred), `WIN-DESKTOP-003` (toast notification retest), and earlier FP4/Phase 8 items. |

### FP4.5D.11A.2B — Mixed Search Results Frontend status (2026-12-26)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| Search mixed-content frontend (`FP4.5D.11A.2B`) | Low | **CLOSED — user manually verified PASS (2026-12-26).** Code SHA `a7ecd0e59e48669bf63149284e70426291ae3bf9`, CI run `51952145990`, `466/466` tests, artifact `17913836594` (`7,845,626` B, `sha256:061d5257ffcb660517d991cb8ba5eece554dca8a51849ae90ba2fe138e4ecb15`). |
| No Shorts-only `SearchFilter` param | Low | **Honest fallback by design.** `src/api/discovery.rs::SearchFilter` only defines `All | Videos | Channels | Playlists | Live` (no verified upstream Shorts filter param); genuine upstream topic chips with `search_params` continue to render unchanged. |
| No video description on horizontal Search rows | Low | **Honest fallback by design.** `VideoCard` (`src/api/models.rs`) carries no description field, so horizontal Search video rows retain genuine existing fields without fabricating snippets. |
| Offline Search cache fallback & `search_flat` | Low | **Known compatibility behavior.** When `discovery.page.entries` is empty and `search_cards` is populated, Search maps legacy cards via `FeedEntry::from_card`. `discovery.search_flat` remains maintained for existing FP4.5D.11A.1 backend tests. |
| Remaining mixed-feed UI phases (`FP4.5D.11A.2C/2D`) | Low | **PENDING.** Channel and Watch related mixed-content frontends remain outside this Search-only phase. |
| Previously open issues (unchanged) | Various | Preserved verbatim above: `WIN-FP4.5D9-001` (`I` / Back opens Shorts in mini-player, Medium Priority), `WIN-FP4.5D8B-001` (Settings scroll jerk, deferred), `WIN-DESKTOP-003` (toast notification retest), and earlier FP4/Phase 8 items. |

### FP4.5D.11A.2C — Channel Feed Rendering status (2026-12-26)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| Channel feed rendering (`FP4.5D.11A.2C`) | Low | **CLOSED — user manually verified PASS (2026-12-26).** Code SHA `20ad6b388a7d613c91f81f085eb250098d5dbdfc`, CI run `51958255397`, `473/473` tests, artifact `17915832790` (`7,849,450` B, `sha256:bde1c4f93b52d8184a429e64f0feb8059bbd6c177b1d0fa7500d0df750d20c8e`). |
| Channel loading skeleton does not match new Channel page & tab layouts (`WIN-FP4.5D11A2C-001`) | Low | **Open — logged from user testing (2026-12-26), not fixed.** The loading skeleton rendered while fetching the Channel page and switching tabs does not match the exact new layout of the Channel page and its individual tabs (e.g., 3/2/1 landscape grids, wrapping 6/5/4/3/2/1 portrait Shorts grid, and 3/2/1 stacked Playlist cards). |
| Legacy `page.videos`/`page.links` fallback | Low | **Known compatibility behavior.** When `discovery.page.entries` is empty on a Channel response, Channel falls back to legacy `page.videos` and `page.links` rendering cleanly. |
| Remaining mixed-feed UI phase (`FP4.5D.11A.2D`) | Low | **PENDING.** Watch recommendations mixed-content frontend remains outside this Channel-only phase. |
| Previously open issues (unchanged) | Various | Preserved verbatim above: `WIN-FP4.5D9-001` (`I` / Back opens Shorts in mini-player, Medium Priority), `WIN-FP4.5D8B-001` (Settings scroll jerk, deferred), `WIN-DESKTOP-003` (toast notification retest), and earlier FP4/Phase 8 items. |

### FP4.5D.11A.2D — Watch Page Design status (2026-12-26)

| Item | Severity | Status and evidence |
| --- | --- | --- |
| Watch page design & build/test fix (`FP4.5D.11A.2D`) | Low | **CLOSED — user manually verified PASS (2026-12-26)** on `dist/windows-fp45d11a2d/yt-rs.exe` (SHA-256 `24DE92363817103CD8FF9E1A49ED0F74C5C42A6B1BB5C479B382E47B70346D32`, `481/481` tests). Fixed `0xc0000409` double-panic (`textures_delta.clear()` in `src/ui/pages.rs`) and Watch drawer stroke width / `Area` sizing-pass test (`src/ui/shell.rs`). |
| Previously open issues (unchanged) | Various | Preserved verbatim above: `WIN-FP4.5D9-001` (`I` / Back opens Shorts in mini-player, Medium Priority), `WIN-FP4.5D11A2C-001` (Channel loading skeleton layout mismatch), `WIN-FP4.5D8B-001` (Settings scroll jerk, deferred), `WIN-DESKTOP-003` (toast notification retest), and earlier FP4/Phase 8 items. |

