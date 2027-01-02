# Windows test handoff for the FP1/FP2 corrective pass

2026-12-17 · branch `fix/fp1-fp2-corrective` (from `220ca9a`)

**2026-12-29 backend handoff:** the browsing-identity phase (independent
browsing identities + private-session feed isolation; baseline `aca6b4e`)
is fully documented in
[docs/BROWSING_IDENTITY_BACKEND_HANDOFF.md](docs/BROWSING_IDENTITY_BACKEND_HANDOFF.md)
— identity architecture, the frontend action/state contract, and the
Linux gate results (682/682 tests, clippy identical to the 5-finding
baseline, release build + version smoke). Windows runtime verification of
that phase is **PENDING** (not claimed); its frontend integration
(identity switcher in the account popup / sidebar) is the next phase.

The [FP4 Windows outcome](#fp4-windows-outcome) has the current UI validation. The [Corrective Pass 2 Windows follow-up](#corrective-pass-2-windows-runtime-follow-up) preserves the prior FP1 and FP2 verdicts.

The latest taskbar results are in the [FP3.1 Windows corrective reverification](#fp31-windows-corrective-reverification). The [initial runtime outcome](#fp31-windows-runtime-outcome) and [corrective implementation](#fp31-taskbar-state-corrective-pass-2026-12-18) preserve the earlier record.

The [native desktop smoke outcome](#windows-native-desktop-smoke-outcome) records the separate Windows integration tests.

The [Windows desktop power runtime outcome](#windows-desktop-power-runtime-outcome) records the latest lock and Modern Standby retests.

The [Windows notification runtime outcome](#windows-notification-runtime-outcome) records the WIN-DESKTOP-003 reverification.

The [Windows desktop notification corrective pass](#windows-desktop-notification-corrective-pass-2026-12-18) records the WIN-DESKTOP-003 fix and the pending DESK-W10 retest.

The [manual Wi-Fi follow-up](#manual-wi-fi-follow-up-2026-12-19) records four user-verified passes. The [controlled FP1 Windows reverification](#win-fp1-windows-runtime-reverification-2026-12-19) records the CDN relay and EOF results. The [second corrective pass](#win-fp1-second-corrective-pass-2026-12-18) preserves the implementation and cloud test record.

The [FP4.2 quality fallback fix](#fp42-quality-fallback-fix-2026-12-20) records the unavailable-resolution fallback correction and its pending Windows retests.

The [FP4.3 rapid-seek and timeline fixes](#fp43-rapid-seek-freeze-and-timeline-stability-fixes-2026-12-20) record the bounded in-flight seek hold and the recovery-reload timeline preservation, with their pending Windows retests.

This handoff supersedes the previous one for the three corrective fixes. The prior runtime
report ([WINDOWS_TEST_RESULTS.md](WINDOWS_TEST_RESULTS.md)) is preserved as evidence and is not
modified. The new [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) contains the exact instructions
and the automated `bench/verify_fp_fixes.ps1` suite; the local agent only builds, runs and
records — no source study or fixes are expected.

## What was fixed (on the Linux sandbox, evidence recorded in PROGRESS.md)

1. **WIN-FP2-001 — false continuation on complete finite playlists.** Live-response
   investigation proved playlist pages no longer ship `playlistVideoListRenderer`; YouTube still
   appends a trailing `continuationItemViewModel` on complete playlists whose token returns an
   empty terminal response (`responseContext` only), which the client misreported as
   `YouTube returned an unrecognized continuation`. `src/api/discovery.rs` now treats that as a
   terminal page and suppresses the continuation once the parsed items cover the header's
   advertised `numVideosText` total. Live Linux runs: finite playlist `videos=16 more=false`
   (was `more=true` + Load More error); long playlist still pages 100 → 200 → 300.
2. **WIN-FP1-001 — lost seek during CDN fast-refusal outage.** Seeks were fire-and-forget, so
   the demuxer failure dropped the 440s target and recovery restored a stale position.
   `MpvPlayer` now retains the pending seek and re-issues it with bounded backoff
   (`MAX_SEEK_REISSUES = 10`, 350 ms → 2.8 s) whenever `libmpv` goes idle short of the target,
   and recovery reloads restore to the pending target instead of the stale failure-time
   position. Verified by 6 deterministic unit tests (fast refusal, stalled 445.05s
   non-regression, bounded budget, latest-target-wins, stale-recovery ordering).
3. **WIN-FP1-004 — documentation mismatch.** `docs/RELEASE.md` now documents the validated
   trusted yt-dlp policy (absolute `YT_YTDLP_PATH` or exe-sibling; never ambient `PATH`). Code
   unchanged; no security weakening.

## Build status (Linux sandbox; Windows runner required for Windows claims)

- `cargo fmt --check` clean; `cargo check --locked --all-targets` exit 0;
  `cargo clippy --locked --all-targets -- -D warnings` zero warnings;
  `cargo test --locked` **160 passed / 0 failed** (149 prior + 11 new regression tests);
  `cargo build --release --locked` exit 0 (Linux `yt-rs` 19,587,952 bytes).
- **Windows compilation was NOT verified locally and must not be claimed:** this sandbox has no
  root (cannot install `gcc-mingw-w64`) and `cargo check --target x86_64-pc-windows-gnu` fails
  while linking host proc-macro crates (`ld: signal 7`, environmental). Use GitHub Actions:
  push this branch / open the PR — `windows-build.yml` (push/PR trigger) runs fmt, check,
  clippy, test, release build, CLI smoke and uploads the unsigned exe artifact. The plan's §1
  lists the identical local commands for the Windows agent.

## Windows testing instructions (exact)

1. Follow [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §1: run the five gates, stage
   `target\release\yt-rs.exe` next to the pinned `libmpv-2.dll`, record SHA-256 + `--version`.
2. Run the automated suite (no relay): `.\bench\verify_fp_fixes.ps1 -ExePath <staged exe>`.
   All three FP2 cases must print PASS (`ALL_PASS` at the end).
3. Run the seek cases with the loopback HTTPS CONNECT relay (fast-refusal mode, outage
   t=19s→32s): `.\bench\verify_fp_fixes.ps1 -ExePath <staged exe> -SeekCases -RelayPort 12799`.
   Then repeat the first seek case with the relay in stalled (hold-9s) mode. The previously
   failing `fp1_seek_fast_refusal` must land in `[435, 470]` seconds, and `fp1_seek_repeated`
   in `[195, 235]` (latest target wins).
4. Re-run the §4 regression spot checks (playback/auth/data-integrity) and the
   `verify_phase6.ps1 -Suite browse` smoke.

## Remaining work / priorities for the next agent

1. **Windows re-verification of the three fixes** per the plan (§2 automated, §3 relay, §4
   regression). Mark `WIN-FP1-001`/`WIN-FP2-001` closed only after every case passes; append a
   dated section to `WINDOWS_TEST_RESULTS.md` (do not rewrite prior evidence).
2. Still open from the earlier validation (unchanged, out of scope here): live CDN 403/429/5xx
   evidence (`WIN-FP1-002`), startup frame drops (`WIN-FP1-003`, FP5 territory), Windows
   disk-full/kill fault injection and native restore UI (`WIN-FP2-002`), unexecuted FP1/FP2
   NOT TESTED cases, the Phase 7 taskbar progress issue, and the deferred FixPhase 3
   (native-integration) work.
3. Do not start FixPhase 3, FP5 or FP6 from this branch; keep the corrective pass isolated.

**VERDICT: PASS (Linux gates + live browse evidence + deterministic seek tests; Windows re-verification pending)**

## Windows corrective regression outcome

The [fresh Windows release](dist/windows-fp-corrective-220ca9a71bf7/yt-rs.exe) built in 3m 18s from Git base `220ca9a71bf7efb31cbcdbe1803e93664f641df6` and the pre-existing corrective working-tree edits. Formatting, check, Clippy and all 161 tests passed. [Windows test results](WINDOWS_TEST_RESULTS.md) includes the artifact hashes, exact statuses and local logs.

- **FP1 remains incomplete.** WIN-FP1-001 still fails under fast connection refusal, including while user-paused. Both affected runs briefly printed a 440s settlement, then ended Paused at 59.08s. The stalled and latest-target cases passed. A normal 75s seek reached the duration during a separate upstream recovery. WIN-FP1-004 is closed. Live HTTP fault, HLS/DVR and external fallback coverage remains open.
- **FP2 remains incomplete.** WIN-FP2-001 is closed. The finite case suppressed Load More and the long playlist paged 100→200→300. Native synthetic backup, restore, export and import passed. Direct offline search startup failed despite a populated cache. A filter refresh after startup recovered 20 cached cards.
- This Windows test session changed only the four tracked test documents. Test harnesses and artifacts remain in ignored workspace directories. The earlier authentication evidence remains in the original Windows report.

### Next cloud agent priorities and required retests

1. Investigate WIN-FP1-001 and WIN-FP1-005 together. Trace pending-target lifetime across the 440s settlement, observed pause and end-file transitions, and stale recovery restores. Repeat fast refusal with playing and paused inputs, the held-connection case, and the newer 200s target. Verify final decoded playback position independently of the benchmark settlement message. Repeat ordinary forward/backward seek, timeline drag, quality switch and persisted resume.
2. Investigate WIN-FP2-003. Compare direct startup search and an explicit filter refresh with an existing cache. Establish whether the initial search is issued before the cache worker is attached. Repeat cold-cache population, warm-cache direct offline startup, filtered fallback, and finite and long playlist pagination.
3. Keep the verified native recovery checks and locked gates in the next Windows run. Complete remaining upstream, auth-edge, device and OS storage fault cases when suitable fixtures are available. Review WIN-FP1-006 after the seek recovery issue.

**FP1 VERDICT: FAIL**

**FP2 VERDICT: FAIL**

## Second corrective pass outcome · 2026-12-17

- **Code fixes applied & verified via Windows MSVC build bridge (`D:\trail`):**
  - **WIN-FP1-001 & WIN-FP1-005:** Direction-aware bounded `seek_reached` + `SEEK_SETTLE_HOLD` (`600ms`), `eof-reached` & `MPV_EVENT_COMMAND_REPLY` tracking, `StreamFailure::Io` recovery handling, spaced non-403 I/O retries (`400ms`, `3500ms`, `7000ms`), `user_paused` & pending-seek preservation across reloads, and clean `BENCH_SETTLED` gating.
  - **WIN-FP1-006:** `58|59 => 60` fps normalization + non-destructive rollback on failed mid-playback manual quality switches (`self.quality` preserved, `status_note` surfaced).
  - **WIN-FP2-003:** Deferred startup discovery routes (`Feed`/`Search`/`Remote`) until `StorageEvent::Snapshot` clears the boot privacy latch (or fails safe into private mode on `Snapshot(Err)`), adding `TRACE_DISCOVERY_CACHE` telemetry under `YT_TRACE=1`.
- **Windows Cargo gates (all exited 0):** `cargo fmt --check`, `cargo check --locked --all-targets`, `cargo clippy --locked --all-targets -- -D warnings` (`0` warnings), `cargo test --locked` (**165 passed; 0 failed; 0 ignored**), and `cargo build --release --locked`. GitHub Actions Windows CI run `50042079814` (`112fc2bf0ca1`) also completed with `success` across both `Build, Lint & Test (Windows x64)` and `Dependency & License Policy Audit`.
- **Next step on Windows:** Stage `target\release\yt-rs.exe` next to `libmpv-2.dll` and run `.\bench\verify_fp_fixes.ps1` (with `-SeekCases -RelayPort 12799` for fast-refusal, paused fast-refusal, held-connection, and repeated seeks) plus the 4K60 quality-switch spot check per [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md). Live runtime verification remains **PENDING**.

## Corrective Pass 2 Windows runtime follow-up

The [Pass 2 report](WINDOWS_TEST_RESULTS.md) records a fresh [Windows release](dist/windows-fp-pass2-1caafead96e3/yt-rs.exe) at `1caafead96e3` and 169 passing local tests. The source tree matches cloud fix `112fc2b`. The supplied suite passed five discovery cases and the paused fast-refusal case. It failed playing fast refusal and repeated seeks.

1. **WIN-FP1-001 remains open.** Reproduce both failed fast-refusal cases. Final Error at 59.08s followed a preserved recovery target, and the repeated case even reported 200s reached before falling back. Compare actual reconnect and final decoded position with the successful isolated fast-refusal run, paused case and held-connection runs.
2. **WIN-FP1-005 remains open.** Repeat the public near-end `5C_HPTJg5ek?t=141s` case and compare it with the private run that ended at 148.59s. The public run triggered recovery at the duration after saving a completed history row. Ordinary seeks and resume passed.
3. **WIN-FP1-006 passed.** The 4K60 playback and true unavailable-tier handling both worked. Repeat them alongside resolved seek fixes as a focused Windows regression check.
4. **WIN-FP2-003 passed.** Direct startup, offline filter, private isolation and signed-in cache isolation all passed. The finite and long playlist regressions also passed.

**FP1 VERDICT: FAIL**

**FP2 VERDICT: PASS** for the requested Corrective Pass 2 scope.

## FP4 Windows outcome

Reused the hash-matched [Windows release](dist/windows-fp-pass2-1caafead96e3/yt-rs.exe) at `1caafead96e3`. The [Windows test results](WINDOWS_TEST_RESULTS.md) and `dist/fp4-windows-audit-1caafead96e3.zip` contain the matrix and captured evidence. No implementation changes were made.

1. Reproduce `WIN-FP4-001` from the Blender search result. The captured morph briefly shows duplicate thumbnail art before settling. Repeat the card transition and mini-player return with both motion settings. Confirm Back changes the route in the starting test state before attempting the interrupted return and rapid card switching. The posted-input sequences did not establish these acceptance cases.
2. Reproduce `WIN-FP4-002` with a populated Search field and verify the UIA name and spoken label. Repeat keyboard focus through Load more comments and test activation. A short user-assisted Narrator check passed with clear focused labels.
3. Retest fullscreen fade, skeleton and mini reveal timing, and mixed-DPI transitions when the hardware and capture setup allow. The Windows session exercised sidebar resizing, theater transitions, four themes, timeline drag, narrow layout, fullscreen controls and a native PiP window. Leave the deferred FP1 seek issues and playback frame pacing to FP5.

**FP4 VERDICT: FAIL**

## Windows Taskbar Progress Fix outcome (2026-12-17)

- **Code fix (`src/platform/win_shell.rs`, `src/platform/events.rs`):** Moved `ITaskbarList3` ownership to UI-thread `WinTaskbarProgress` inside `DesktopBridge`, resolving the main `HWND` via `EnumThreadWindows`, hooking `TaskbarButtonCreated` (+ `ChangeWindowMessageFilterEx` `MSGFLT_ALLOW`) via `GWLP_WNDPROC` (restored cleanly on `WM_NCDESTROY`/shutdown), gating & re-applying progress on `TaskbarButtonCreated` / Explorer restart, and checking `HRESULT` before caching applied state.
- **Windows CI (`50092542855`, `066863d2600e`):** Passed `cargo fmt --check`, `cargo check --locked --all-targets`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` (**172 passed; 0 failed**), `cargo build --release --locked`, CLI smoke checks, and `Dependency & License Policy Audit`.
- **Next step on Windows:** Verify the taskbar progress indicator visually on a real Windows desktop per [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §6 (`YT_TRACE=1`, playing/paused/loading/seek/private/Explorer restart). Live Windows runtime verification was NOT run from Linux and remains **PENDING**.

## Windows Taskbar Progress Fix — Focused Corrective Pass 2 (2026-12-18)

- **What changed (single-issue scope, `src/platform/win_shell.rs` + `src/platform/events.rs`):**
  Pass 1 was audited line-by-line against the official Microsoft `ITaskbarList3` /
  `TaskbarButtonCreated` documentation (GUIDs, vtable slots, `TBPF` flags and the documented
  "receive `TaskbarButtonCreated` before calling any `ITaskbarList3` method" contract all
  verified correct). One residual defect remained and is now fixed: the handshake message could
  be **silently dropped** when it was dispatched during a COM STA message pump triggered by
  `apply_pending`'s own RPCs, because `taskbar_wnd_proc` could not borrow the already-borrowed
  `UI_TASKBAR` state. The wndproc now records the event in a lossless `Cell<bool>` latch before
  attempting the borrow, and every UI-thread `sync_desired` drains it (idempotent cache reset,
  COM re-create and full re-apply). No retries, timeouts, buffering, VSync, render cadence,
  hardware decode, FP4 or FP5 code was touched; `reference/` untouched; no new features.
- **Tests:** 3 new focused OS-independent regression tests (handshake-while-borrowed,
  handshake-before-attach, taskbar-per-frame position sync past the SMTC dedup key).
- **Gates (Linux sandbox, actual results):** `cargo fmt --check` exit 0;
  `cargo check --locked --all-targets` exit 0 (0 warnings);
  `cargo clippy --locked --all-targets -- -D warnings` exit 0;
  `cargo test --locked` **174 passed; 0 failed; 0 ignored**;
  `cargo build --release --locked` exit 0 (`5m 45s`, `yt-rs` `19,599,344` bytes).
- **Windows compilation via CI — exact blocker:** this sandbox has no GitHub credentials
  (`git push` → `could not read Username for 'https://github.com'`) and cannot cross-compile
  (no root for a mingw/MSVC cross toolchain). **Procedure:** push `main` (or open a PR) with
  this commit — `.github/workflows/windows-build.yml` runs fmt/check/clippy/`cargo test
  --locked`/release build/CLI smoke on `windows-latest`. Expected: 175 Windows tests (172 + 3
  new). No Windows runtime verification is claimed from Linux.
- **Next agent (Windows):** stage `target\release\yt-rs.exe` next to the pinned `libmpv-2.dll`,
  then run [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §6 (playing/paused/loading/seek/
  private/Explorer-restart cases). The Explorer-restart case must now recover even when the
  restart lands mid-playback (per-frame COM RPCs in flight). Mark the KNOWN_ISSUES §7 taskbar
  entry closed only after §6 passes fully.

**VERDICT: PASS (Linux gates 5/5; Windows CI push blocked — blocker and procedure recorded; live Windows visual verification PENDING)**

## FP3.1 Windows runtime outcome

The fresh [Windows release](dist/windows-fp3-1-f9afd7b38ace/yt-rs.exe) built from Git base `f9afd7b38ace` and the existing taskbar corrective edits. Locked release, format, Clippy and all 175 Windows tests passed. The [runtime report](WINDOWS_TEST_RESULTS.md#fp31-windows-taskbar-playback-progress-2026-12-18) and [native taskbar captures](target/windows-fp3-1-f9afd7b38ace/taskbar-playback-evidence.png) record visible loading and normal progress, pause/resume, seeks in both directions, video switching and exit clearing.

1. **WIN-FP3.1-001** remains open. Repeat a mid-playback buffer underrun and look for the indeterminate stripe, then verify normal fill returns at the actual position. Static normal fill was visible after a backward seek and in the isolated throttled run.
2. **WIN-FP3.1-002** remains open. Replay `jNQXAC9IVRw` to normal EOF with the window left open. Verify the taskbar clears at `Ended`, then verify a second video starts with a fresh indicator. The tested release retained yellow `state=8` at 1000‰ until shutdown.
3. Section 6's Explorer restart, private/live suppression and taskbar preference cases remain untested. Use a visible Explorer-owned taskbar and repeat the passing playback checks when the two state defects are corrected.

**FP3.1 VERDICT: FAIL**

## FP3.1 taskbar state corrective pass (2026-12-18)

- **What was fixed (single-issue scope, `src/app/desktop.rs` + `src/platform/events.rs` + `src/platform/win_shell.rs`):** the two open FP3.1 taskbar state defects, mapping only.
  - **WIN-FP3.1-001 (buffering):** `PlaybackPhase::Buffering` was missing from the snapshot `loading` phase set, so mid-playback buffer underruns surfaced as a frozen `TBPF_NORMAL` fill (the static 193‰/13‰ fills in the runtime report). Buffering now sets `loading`, so the button shows the documented `TBPF_INDETERMINATE` "activity" stripe, and normal determinate progress returns at the actual position when playback resumes (`SetProgressValue` clears the indeterminate flag per the Microsoft `SetProgressValue` remarks).
  - **WIN-FP3.1-002 (genuine Ended):** the snapshot had no terminal signal, and mpv's keep-open pause at EOF mapped completion to a full yellow `TBPF_PAUSED` bar at 1000‰. `MediaSnapshot.ended` now carries `phase == PlaybackPhase::Ended` (not part of the SMTC dedup key — SMTC/tray/Discord behavior unchanged), and `compute_taskbar_state` maps it to `TBPF_NOPROGRESS` ahead of the determinate branch, so completion is no longer overridden by the ordinary paused state.
- **Official documentation consulted:** `ITaskbarList3::SetProgressState` / `TBPFLAGS` (`TBPF_NOPROGRESS` 0x0 "dismiss the progress bar when the operation is complete"; `TBPF_INDETERMINATE` 0x1 "activity without specifying what proportion"; `TBPF_PAUSED` 0x8 "stopped ... but can be resumed") and `SetProgressValue` ("call ... will switch a progress indicator currently in an indeterminate mode to a normal display"). The existing constants and vtable slots were already correct; only the state mapping was wrong.
- **Tests:** 2 new focused app-level regression tests (`taskbar_shows_indeterminate_while_buffering_and_restores_progress_on_resume`, `taskbar_clears_indicator_at_genuine_ended_eof`) driving the real phase machine through `sync_desktop_outputs` and asserting the exact `compute_taskbar_state` output. Negative-verified: with the fix reverted they fail with the precise Windows-observed values `(TBPF_NORMAL, 126‰ frozen)` and `(paused, TBPF_PAUSED, 1000‰)`.
- **Gates (Linux sandbox, actual results):** `cargo fmt --check` exit 0; `cargo check --locked --all-targets` exit 0; `cargo clippy --locked --all-targets -- -D warnings` exit 0; `cargo test --locked` **176 passed; 0 failed; 0 ignored**; `cargo build --release --locked` exit 0 (Linux `yt-rs` 19,594,992 bytes). Sandbox toolchain and the user-space GTK/webkit dev prefix were rebuilt after a recycle (`scripts/setup-gtk-prefix.sh` + `scripts/env.sh`).
- **Windows compilation via CI — exact blocker:** this sandbox has no GitHub credentials (`git push` → no authentication) and no root for a cross toolchain. **Procedure:** push this commit (or open a PR) — `.github/workflows/windows-build.yml` runs fmt/check/clippy/`cargo test --locked`/release build/CLI smoke on `windows-latest`. Expected: 177 Windows tests (175 + 2 new). No Windows runtime verification is claimed from Linux.
- **Next agent (Windows):** re-run [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §6 on a real Windows desktop: FP3.1-W06 (mid-playback buffer underrun → indeterminate stripe; normal fill at the actual position after resume — the rate-cap no-seek repro is the fastest), FP3.1-W07 (replay `jNQXAC9IVRw` to EOF with the window open → indicator clears at `Ended`; a second video then starts with a fresh indicator), plus the six previously passing cases (startup/normal, pause/resume, forward and backward seeks, video switch, clean exit) and the still-untested Explorer-restart, private/live suppression and taskbar-preference cases. Mark `WIN-FP3.1-001`/`WIN-FP3.1-002` in KNOWN_ISSUES §7 closed only after W06 and W07 pass.

**VERDICT: PASS (Linux gates 5/5; Windows CI push blocked — blocker and procedure recorded; live Windows re-verification of W06/W07 PENDING)**

## FP3.1 Windows corrective reverification

The [fresh Windows release](dist/windows-fp3-1-reverify-fb76b8bf67a6/yt-rs.exe) built successfully from Git base `fb76b8bf67a6` and the existing state fixes. `WIN-FP3.1-001` and `WIN-FP3.1-002` both passed on the native Explorer taskbar and are closed for the reported defects. Brief playback, pause/resume, and video switching passed. Both focused Windows tests, format and Clippy passed. See the [Windows report](WINDOWS_TEST_RESULTS.md#fp31-windows-corrective-reverification-2026-12-18) and `dist/fp3-1-windows-reverify-audit-fb76b8bf67a6.zip`.

Retain the rate-cap and genuine-EOF cases for future changes to taskbar state mapping. Explorer restart, private/live suppression and the taskbar preference remain coverage gaps in the broader §6 checklist. No implementation code changed during this verification.

**FP3.1 CORRECTIVE REVERIFICATION VERDICT: PASS**

## Windows native desktop smoke outcome

The hash-matched [Windows release](dist/windows-fp3-1-reverify-fb76b8bf67a6/yt-rs.exe) was reused at source HEAD `91ded6002299`. Native media commands and the Play/Pause key, tray hide/double-click restore/Exit, background playback, fullscreen/PiP, audio routing, startup command, protocol link, and single-instance forwarding passed. The [Windows smoke report](WINDOWS_TEST_RESULTS.md#windows-native-desktop-integration-smoke-2026-12-18) links the evidence.

- `WIN-DESKTOP-001` remains open. Repeat two lock/unlock cycles with background playback off and lock pause on. Check actual position and decoder progress alongside the app phase and Windows media session status.
- `WIN-DESKTOP-002` remains open on the tested Modern Standby host. Verify the same playing instance stays paused after Windows sleep and wake until the user presses Play. Capture Kernel-Power and playback traces again.
- `WIN-DESKTOP-003` remains open. Repeat the hidden unavailable-video case with Windows notifications enabled and Do Not Disturb off. Check the visible banner and Notification Center. The approved retry reproduced the missing notification and restored the prior Windows setting.
- Automatic launch on a fresh Windows logon remains untested. The actual Run command launched the test window hidden with a tray icon, and the temporary HKCU startup and protocol entries were removed.

**VERDICT: FAIL** for the desktop integration smoke.

## Windows desktop power corrective pass (2026-12-18)

- **What was fixed (two single-issue commits after `0f96c42`):**
  - **WIN-DESKTOP-001 (lock/unlock desync, `src/app/desktop.rs` + `src/platform/events.rs` test hook):** OS lock/unlock pauses only called `mpv.set_paused` and relied on the later mpv `pause` property event to move `PlaybackPhase`, but the per-frame resync in `runner.rs` is gated on `PlaybackPhase::is_active()`, which excludes `Paused` — so after unlock decoding resumed while the app kept `phase=Paused`, the media snapshot computed `playing=false, paused=false` (Windows media: **Stopped**) and the second lock's `phase==Playing` guard never fired. New `YtApp::set_playback_paused_synced` mirrors `UiAction::TogglePause`'s optimistic sync (mpv core + observed status + phase in one step); `SessionLocked`/`SessionUnlocked` drive it, keeping lock pause non-user-intent (unlock auto-resumes) while background-playback and manual-pause guards are unchanged.
  - **WIN-DESKTOP-002 (Modern Standby, `src/platform/win_shell.rs` + `src/app/desktop.rs`):** per Microsoft Learn, `PowerRegisterSuspendResumeNotification` (powerbase.h / powrprof.dll, Windows 8+, `DEVICE_NOTIFY_CALLBACK`, callback `Type` = `PBT_APMSUSPEND`/`PBT_APMRESUMESUSPEND`/`PBT_APMRESUMEAUTOMATIC`) is the documented suspend/resume mechanism that works where the legacy `WM_POWERBROADCAST` never reaches windows (the 2026-12-18 smoke saw Kernel-Power 506/507 with no broadcast). The shell thread registers it with the same strict-System32 dynamic-loading pattern as `wtsapi32.dll` and forwards the events into the existing `SystemSuspend`/`SystemResume` channel (legacy `WM_POWERBROADCAST` arm kept as the classic-S3 fallback; both idempotent). `SystemSuspend` now pauses **with user intent** so wake stays paused until an explicit Play; unregistration is balanced in `ShellState::cleanup`. No new crates, no architecture change; notifications, taskbar progress, FP4/FP5 untouched.
- **Tests:** 2 new focused, negative-verified regression tests
  (`lock_unlock_cycles_keep_phase_smtc_and_pause_intent_in_sync`,
  `modern_standby_suspend_pauses_with_user_intent_and_wake_stays_paused_until_play`).
- **Gates (Linux sandbox, actual results):** `cargo fmt --check` exit 0;
  `cargo check --locked --all-targets` exit 0; `cargo clippy --locked --all-targets -- -D warnings` exit 0;
  `cargo test --locked` **178 passed; 0 failed; 0 ignored**; `cargo build --release --locked` exit 0
  (Linux `yt-rs` 19,597,168 bytes).
- **Windows compilation via CI — exact blocker:** the new registration code is `#[cfg(windows)]` and this sandbox cannot compile it (`cargo check --target x86_64-pc-windows-msvc` fails in `cc-rs` with `failed to find tool "lib.exe"`; no MSVC cross toolchain, no root) and cannot push (`could not read Username for 'https://github.com'`). **Procedure:** push the two fix commits (or open a PR) — `.github/workflows/windows-build.yml` runs fmt/check/clippy/`cargo test --locked`/release build/CLI smoke on `windows-latest`; expected **179 Windows tests**. No Windows runtime verification is claimed from Linux.
- **Next agent (Windows):** stage `target\release\yt-rs.exe` next to the pinned `libmpv-2.dll` and run [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §7 — DESK-W08 (two lock/unlock cycles; position freezes per lock; Playing reported after unlock; manual pause not resumed; background playback preserved) and DESK-W09 (Start → Power → Sleep and wake without Play; Kernel-Power 506/507 capture; stays Paused until explicit Play; second cycle). Mark `WIN-DESKTOP-001`/`WIN-DESKTOP-002` in KNOWN_ISSUES §7 closed only after those pass. WIN-DESKTOP-003 (notifications) stays out of scope.

**VERDICT: PASS (Linux gates 5/5; 2 negative-verified regression tests; Windows CI push blocked — blocker and procedure recorded; live Windows re-verification PENDING)**

## Windows desktop power runtime outcome

The [fresh Windows release](dist/windows-desktop-power-0f96c42ec1e3/yt-rs.exe) built from Git base `0f96c42ec1e3` and the existing corrective edits. The release and both focused Windows tests passed. The Windows compiler emitted one `unused_unsafe` warning at `src/platform/win_shell.rs:1702`. No source code changed during verification.

- `WIN-DESKTOP-001` passed. Both real lock/unlock cycles preserved the held position and returned the app and Windows media to Playing. A third cycle preserved the manual pause at 202.70s.
- `WIN-DESKTOP-002` passed. Kernel-Power confirmed the Modern Standby cycle. Playback stayed at 258.18s after wake until explicit Play, then the app and Windows media returned to Playing.
- The [Windows report](WINDOWS_TEST_RESULTS.md#windows-desktop-power-corrective-reverification-2026-12-18) links the OS events, position samples and Windows media timeline. The separate notification issue retains its previous status.

**VERDICT: PASS** for the requested Windows power regressions.

## Windows desktop notification corrective pass (2026-12-18)

- **What was fixed (single-issue scope, `src/platform/win_shell.rs`):** WIN-DESKTOP-003 only — background playback error notifications never appeared in the Windows Notification Center. The delivery path was the legacy `Shell_NotifyIcon` balloon (`NIM_MODIFY` + `NIF_INFO`). The official Microsoft documentation pinned both halves of the cause: `Shell_NotifyIconW` remarks document that on Windows 11 balloon banners are transient and "will not be displayed in the Notification Center" once dismissed or timed out, and "How to enable desktop toast notifications through an AppUserModelID" requires a Start-Menu shortcut carrying the AUMID ("Without a valid shortcut installed in the Start screen or in All Programs, you cannot raise a toast notification from a desktop app") — the portable test exe had the process AUMID but no such shortcut, so no toast path was eligible.
  - `ShellCommand::ShowNotification` now routes through `ShellState::show_notification`, preferring a WinRT toast built on the shell thread (STA COM, the same `combase.dll` strict-System32 loading and raw-vtable style as `WinSmtc`): `RoGetActivationFactory("Windows.UI.Notifications.ToastNotificationManager")` → `CreateToastNotifierWithId("yt-rs.Desktop")` (slot 7) → `XmlDocument` activation + `IXmlDocumentIO::LoadXml` (slot 6) with an escaped two-line `ToastGeneric` payload → `IToastNotificationFactory::CreateToastNotification` (slot 6) → `IToastNotifier::Show` (slot 6).
  - A failed `Show` HRESULT latches through `ToastHealth` and downgrades the session to the unchanged legacy balloon (no flapping between backends); `NIN_BALLOONUSERCLICK` routing and tray behavior are untouched.
  - Shell-thread startup calls `ensure_toast_shortcut()`, the documented user-scoped pattern: create `%APPDATA%\Microsoft\Windows\Start Menu\Programs\yt-rs.lnk` with `System.AppUserModel.ID = yt-rs.Desktop` (`IShellLinkW::SetPath` slot 20, `IPropertyStore::SetValue` slot 4 with `PKEY_AppUserModel_ID`, `Commit` slot 5, `IPersistFile::Save` slot 6) only when neither it nor the installer's AUMID shortcut exists. Toast activation has no `ToastActivatorCLSID`, so clicking a toast launches the shortcut target and the single-instance forwarder restores the running app (ponytail ceiling; documented in code).
  - The Windows-only `unused_unsafe` warning at `win_shell.rs:1702` (the `powrprof.dll` load inside an `unsafe fn`) was removed by dropping the redundant unsafe block around the safe `load_system32_library` call.
- **Tests:** 3 new focused OS-independent regression tests (`toast_notification_xml_escapes_markup_and_drops_control_characters`, `notification_backend_prefers_winrt_toast_over_legacy_balloon`, `failed_toast_show_downgrades_delivery_to_the_legacy_balloon`). Negative-verified: reverting the backend picker to balloon-only and the XML builder to an unescaped pass-through makes all three fail.
- **Gates (Linux sandbox, actual results):** `cargo fmt --check` exit 0; `cargo check --locked --all-targets` exit 0 (0 warnings); `cargo clippy --locked --all-targets -- -D warnings` exit 0; `cargo test --locked` **181 passed; 0 failed; 0 ignored**; `cargo build --release --locked` exit 0 (Linux `yt-rs` 19,599,984 bytes).
- **Windows compilation cross-verified locally:** a user-space mingw-w64 prefix lets this sandbox run `cargo check --locked --target x86_64-pc-windows-gnu --all-targets` — the full `#[cfg(windows)]` tree including the new toast code compiles with **zero warnings** (this caught and fixed one missing unsafe block and one dead-code field before commit; the removed `unused_unsafe` warning no longer appears). `cargo check --target x86_64-pc-windows-msvc` still fails in `cc-rs` (`failed to find tool "lib.exe"`) and pushing still needs credentials. **Procedure:** push this commit (or open a PR) — `.github/workflows/windows-build.yml` runs fmt/check/clippy/`cargo test --locked`/release build/CLI smoke on `windows-latest`; expected **182 Windows tests** (181 + 1 pre-existing windows-only updater test). No Windows runtime verification is claimed from Linux.
- **Next agent (Windows):** stage `target\release\yt-rs.exe` next to the pinned `libmpv-2.dll` and repeat DESK-W10 from the 2026-12-18 smoke: fresh portable store, app desktop notifications and background-error notifications enabled, Windows notifications on and Do Not Disturb off, launch `yt-rs.exe --minimized --portable-dir <test-store> https://youtu.be/00000000000`; verify the `yt-rs Playback Error` toast banner appears, a matching entry is retained in the Windows Notification Center (Win+N), the `%APPDATA%\Microsoft\Windows\Start Menu\Programs\yt-rs.lnk` shortcut was created carrying the `yt-rs.Desktop` AUMID, and a toast click restores the running instance. Mark `WIN-DESKTOP-003` in KNOWN_ISSUES §7 closed only after the banner and the Notification Center entry are both observed.

**VERDICT: PASS (Linux gates 5/5 + mingw-w64 windows-gnu cross-check clean + 3 negative-verified regression tests; Windows CI push blocked — blocker and procedure recorded; live Windows verification of DESK-W10 PENDING)**

## Windows notification runtime outcome

The [fresh Windows release](dist/windows-desktop-notify-83e012d58af6/yt-rs.exe) and all three focused Windows tests passed. `WIN-DESKTOP-003` remains open. The minimized portable run produced the expected error, with app and Windows notifications enabled and Do Not Disturb off. The native banner and Notification Center entry were both absent. The expected portable Start Menu shortcut was also absent. Both test processes closed and Windows notification settings were restored.

Use the [reverification evidence](WINDOWS_TEST_RESULTS.md#win-desktop-003-windows-notification-reverification-2026-12-18) to reproduce the missing shortcut and delivery. Establish actual enabled delivery before using the disabled run as evidence of suppression. No source edits were made during verification.

**VERDICT: FAIL** for WIN-DESKTOP-003 Windows delivery.

## WIN-FP1 second corrective pass (2026-12-18)

- **Scope (two single-issue commits on top of `3656ade`):** the two open FP1 playback defects from the Corrective Pass 2 Windows run. No rendering, VSync, hardware decode, notification, taskbar, FP4/FP5 or player-architecture changes; `reference/` untouched; no retry limits increased.
- **What was fixed:**
  - **WIN-FP1-001 (`120a19e`, `src/streams/resolver.rs` + `src/app/state.rs`):** the recovery refresh's CDN probe collapsed transport-level connection refusals and HTTP status rejections into one `"HTTP 403 / unreachable"` reason; the Windows transport test confirmed no actual HTTP 403 during the fast-refusal blackout, yet the marker made `try_schedule_recovery` pick the fast expired-URL cadence so the 3-attempt budget collapsed (~4.6s) inside the 13s outage and the player went `Error` at the stale 59.08s position. `url_range_reachable` now returns a classified `CdnProbe` and transport refusals report `"...unreachable on CDN probe (connection failed)"` (no `403` marker), so the bounded outage spacing applies; attempt-3 spacing rises 7000ms → 8500ms so the three attempts plus refresh latency span the observed 13s blackout. Genuine HTTP rejections keep the fast refresh cadence; `MAX_RECOVERIES`, pending-seek targets and `user_paused` preservation are unchanged.
  - **WIN-FP1-005 (`dfd3d5f`, `src/mpv/state.rs`):** a pending seek targeting the file's final moments can never pass the 600ms settle hold before `eof-reached` latches (`evaluate_seek` holds on EOF), so genuine completion stayed "unsettled", was misclassified as "stream interrupted before reaching target", and every recovery reload restored the same near-end target straight back into immediate EOF — the Windows 5C_HPTJg5ek attempt-1→2→3 loop. `settle_eof_satisfied_seek` now runs at the top of both EOF handlers: at a genuinely-at-end position, a pending/restore target within `EOF_SEEK_TAIL_SECS` (1.5s, aligned with `seek_reached`'s overshoot boundary) is satisfied by reaching the end, so completion is `Ended`. Mid-file targets stay armed for recovery (WIN-FP1-001 semantics intact) and an EOF far from the position still recovers through the unchanged position rule.
- **Tests:** 6 new focused regression tests (3 per fix), all negative-verified against the pre-fix code in the red phase: `cdn_probe_separates_transport_refusal_from_http_rejection`, `cdn_probe_transport_refusal_keeps_outage_retry_spacing`, `expired_url_403_recovery_keeps_fast_refresh_cadence`, `genuine_eof_settles_tail_seeks_but_preserves_mid_file_targets`, `near_end_seek_at_genuine_eof_completes_without_recovery`, `near_end_recovery_reload_terminates_at_ended_not_recovery_loop`.
- **Gates (Linux sandbox, actual results):** `cargo fmt --check` exit 0; `cargo clippy --locked --all-targets -- -D warnings` exit 0; `cargo test --locked` **187 passed; 0 failed; 0 ignored** (181 prior + 6 new); `cargo build --release --locked` exit 0 (Linux `yt-rs` 19,600,752 bytes, SHA-256 `6177cb2dda1f0595765a9ac628a5887d69a34c853441f8afe09823c3531f8171`). Windows compilation cross-verified locally: `cargo check --locked --target x86_64-pc-windows-gnu --all-targets` exit 0 with zero warnings via the user-space mingw-w64 prefix (both prefixes were rebuilt from Debian `.deb`s after a sandbox recycle; `env.sh` in the workspace scripts dir). Pushing still needs credentials — push these two commits and run `.github/workflows/windows-build.yml`; expected **188 Windows tests**.
- **Next agent (Windows):** run [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §8 — FP1-W07R (relay fast-refusal: `fp1_seek_fast_refusal` ∈ `[435, 470]`, `fp1_seek_repeated` ∈ `[195, 235]`, paused case unchanged; a transport-refused refresh must log the new `connection failed` reason and attempts must be spaced ~3.5s/~8.5s, surviving past t=32s) and FP1-W05R (public `5C_HPTJg5ek?t=141s` must end `Ended` at ~148.6s with zero recovery attempts; private near-end, ordinary EOF, ordinary seeks and the mid-video seek-through-outage guard unchanged). Mark `WIN-FP1-001`/`WIN-FP1-005` in KNOWN_ISSUES §7 closed only after both retest groups pass. Do not start FP5.

**VERDICT: PASS (Linux gates 5/5 + mingw-w64 windows-gnu cross-check clean, 0 warnings + 6 negative-verified regression tests; native Windows re-verification of FP1-W07R/FP1-W05R PENDING)**


## WIN-FP1 Windows runtime reverification (2026-12-19)

- **Build passed.** [Fresh Windows EXE](dist/windows-fp1-reverify-3656ade5e5ba/yt-rs.exe), Git base `3656ade5e5ba5224156b2ed2a9e4edd5c0b20692` plus the existing corrective edits. SHA-256 `69f9e43842ec6fdef41342360ef771913484bb369fb8705c80613f629d2fc38e`. All six focused Windows tests passed.
- **WIN-FP1-001 failed.** Fast refusal while Playing passed 2/3. Repeated seeks and fast refusal while Paused each passed 0/3. Failures ended at 59.08–62.18s with zero rendering and logged a terminal error before media access returned. Held-connection playback recovered. [Detailed results and traces](WINDOWS_TEST_RESULTS.md#win-fp1-001--cdn-outage-recovery)
- **WIN-FP1-005 passed.** Public and private genuine EOF, a seek into the final second, ordinary EOF, and automatic queue advancement passed with zero unnecessary recovery. The middle-of-file interruption still scheduled and completed recovery in successful outage runs. The joint closure gate in the plan remains pending. [EOF and queue evidence](WINDOWS_TEST_RESULTS.md#win-fp1-005--genuine-eof-and-its-recovery-guard)
- **WIN-FP1-007 remains open.** Held-connection pause intent was preserved. Both explicit Resume runs displayed Paused in diagnostics while decoded playback advanced. Visible play/pause controls were outside the check. [Known issues](KNOWN_ISSUES.md#latest-windows-fp1-reverification--2026-12-19)
- Next cloud pass should first determine why an outage still reaches terminal Error ahead of restoration when the corrected transport reason is present. Compare the successful single-seek runs with the failed single, repeated and paused runs, including the timing of additional connection signals after a seek appears reached. Separately check playback-phase synchronization after Resume from the held-connection case. After changes, repeat all three fast-refusal variants three times each, both held-connection paths, explicit Resume phase and decoded progression, then the genuine EOF and queue guards.

**VERDICT: FAIL** for the requested Windows reverification. FP1 remains incomplete.

## Manual Wi-Fi follow-up (2026-12-19)

The user manually disconnected and reconnected Wi-Fi and verified that network recovery, multiple seeks, paused recovery, and video completion with queue advancement all passed. [Manual results](WINDOWS_TEST_RESULTS.md#manual-wi-fi-reverification-2026-12-19)

**VERDICT: PASS** for the manual scenarios. For the next development pass, retain the controlled CDN fast-refusal and diagnostic phase retests already listed above.


## Windows 60-second AV1 and VSync results (2026-12-19)

The current [verified EXE](dist/windows-fp1-reverify-3656ade5e5ba/yt-rs.exe) passed the four matched benchmark windows. With VSync on, 1080p60 SDR averaged 59.9 render FPS and 4K60 HDR averaged 59.7. The supplemental 4K60 SDR run averaged 59.9. The historical sustained ~50 FPS result did not recur.

With VSync off, HDR UI FPS rose to 168.4 and CPU rose to 11.20%, with 35 renderer drops versus 13 with VSync on. Video rendered at 59.4 FPS on average. Every qualifying window used hardware decode and recorded no decoder drops or rebuffers. The two initial 4K SDR runs fell back to 1080p after HTTP 403. Keep that startup issue separate from the confirmed steady playback measurements. The benchmark report includes manual reproduction and raw evidence. [Benchmarks](BENCHMARKS.md#windows-60-second-av1-and-vsync-comparison-2026-12-19)

**VERDICT: PASS** for the requested measurement windows.

## FP4.1 stale-frame presentation fix (2026-12-19)

**Scope (single commit on top of `7f19112`):** the manual Windows visual glitch — the
player briefly displayed the video's first frame behind the loading indicator while
recovering from a network interruption, seeking, or switching to the next queued video.
Presentation-layer only; no networking, CDN recovery, quality selection, buffering, HDR,
hardware-decoding, rendering, VSync, audio, autoplay or desktop-integration changes; no
new dependencies; no retry-limit changes; `reference/` untouched.

**What was fixed (evidence in [PROGRESS.md](PROGRESS.md)):**

1. `MpvPlayer::load` opened every replacement stream at position 0 and
   `render_if_needed` presented that frame before the app's post-`FileLoaded` restore or
   resume seek landed (`ApplyRestore` in `src/app/state.rs`, `maybe_apply_pending_resume`
   in `src/app/library.rs`). `loadfile` now carries the per-file `start=<pos>` option so
   the first decoded frame is already at the intended position.
2. A bounded presentation hold in `src/mpv/player.rs` arms on every load and skips
   `mpv_render_context_render` (without consuming render-update flags) until the pure
   `presentation_hold_released` predicate in `src/mpv/state.rs` confirms playback is
   initialized at the latest intent position: a playback restart (or genuine EOF) was
   observed, no seek is in flight, and any pending seek target is reached — or settled at
   the end via the existing WIN-FP1-005 `EOF_SEEK_TAIL_SECS` semantics. Safety releases:
   bounded 10s timeout and pending-seek abandonment. `stop()` clears the hold.
3. Recovery reloads of the same video retain `has_video_frame`, and the new
   `video_texture_visible` gate in `src/app/runner.rs` keeps presenting the retained last
   valid frame while the phase is `Recovering`; a fresh video switch keeps the existing
   loading presentation (thumbnail + "Loading...") with no frame from either video.

**Seek targets, user pause intent and bounded retry behaviour are unchanged** (the
WIN-FP1-001 pending-seek tracker and WIN-FP1-005 tail settlement semantics are reused, not
altered). Verified 60 FPS playback performance is untouched (the hold only affects loads).

**Linux gates (this sandbox):** fmt clean, check exit 0, Clippy `-D warnings` clean,
**191 passed / 0 failed** (187 prior + 4 new focused regression tests), release build exit
0 with `CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` env overrides
(fat LTO is OOM-killed at this sandbox's 4 GB RAM; profile files unchanged; binary SHA-256
`8a5373012de07d0964fd55f7f80c8cbb8c729e1cd671ecca39ee6a18e81c5873`). The sandbox lacks root,
GTK dev headers and webkit2gtk, so pkg-config stubs and stub shared libraries generated from
the sys-crate FFI symbol lists (never invoked by any test) satisfied the link. Windows
cross-compilation is unsupported here (no mingw) — use GitHub Actions `windows-build.yml` or
the local Windows agent. **Windows visual verification is PENDING: no runtime success is
claimed from Linux tests.**

**Next agent (Windows):** compile the EXE from this commit, then run
[WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §9 FP4.1-W01..W04 (seek last-frame retention,
recovery retention with `TRACE_FRAME_HOLD action=release` evidence under `YT_TRACE=1`,
video-switch loading presentation including a resume-position queue entry, and position +
pause-intent regression) and re-run the §8 WIN-FP1 expectations unchanged. Close
`WIN-FP4.1-001` in KNOWN_ISSUES only after the §4 visual checks pass. Record the user's
manual 4K/500 MB finding separately (already appended to WINDOWS_TEST_RESULTS.md). Do not
start any other phase from this pass.


## FP4.1 Windows runtime outcome

The fast-forward pull reported current at `7f191122def1dc38762400f8d70e232c537e018e`. The successful Windows build included the existing uncommitted FP4.1 patch. [EXE](dist/windows-fp41-7f19112/yt-rs.exe) and [build log](target/windows-fp41-7f19112/build.log)

The highest-priority failure is WIN-FP4.1-002. The app's start-position command returned `mpv loadfile: invalid parameter` on the pinned DLL. The DLL-only check reproduced the exact error with a local fixture while the no-start command succeeded. WIN-FP4.1-003 tracks the black 1080p startup at 00:13. WIN-FP4.1-001 remains open from the rapid seek freeze, fast-refusal recovery failure, and the queued video returning to its loading thumbnail after an initially correct resume.

The spaced seeks displayed the intended segments, and both held-connection cases retained a valid frame then rendered from the correct target. The queue advanced at EOF and first presented the saved 96s position. The separate 4K check confirmed hardware decoding at 3840x2160 AV1 and also recorded repeated buffering. [Visual results](WINDOWS_TEST_RESULTS.md#fp41-windows-visual-runtime-verification)

Repeat timestamped startup first, then normal startup, spaced and rapid seeks, playing and paused reconnection through an actual reload, the saved-resume queue transition, and a short stable 4K60 sample. Verify moving video and the visible clock after every transition. The focused Windows unit tests passed 4/4. [Unit test log](target/windows-fp41-7f19112/focused-tests.log)

Physical Wi-Fi while playing and while paused remains UNTESTED on this EXE. The automated relay results are recorded separately.

**VERDICT: FAIL** for FP4.1 Windows visual acceptance.

## FP4.1 loadfile command corrective (2026-12-19)

**Scope (single commit on top of `14e1021`):** WIN-FP4.1-002 only — the `mpv loadfile: invalid parameter` error on every start-position launch. The tested patch was verified first: the FP4.1 fix is committed at `14e1021` and the working tree matched it, so the exact failing command form was corrected rather than reconstructed. No playback state machine, frame presentation, networking, UI or rendering code was changed. WIN-FP4.1-001 and WIN-FP4.1-003 were not attempted.

**Root cause:** since mpv 0.38.0 the third `loadfile` argument is the playlist insertion index, and per-file options moved to the fourth argument with `-1` as the placeholder index ([mpv manual](https://mpv.io/manual/stable/#command-interface-loadfile)). The pinned DLL is mpv v0.42.0 (`docs/LICENSING.md`), so it parsed `start=35.000` as an index and returned `-4`, which matches the Windows DLL-only reproduction. The no-start command never used that argument and was unaffected.

**What was fixed:** `MpvPlayer::load` in `src/mpv/player.rs` now builds its command through the pure `loadfile_args` helper, which emits `loadfile <url> replace -1 start=<pos>` when a valid start position exists and keeps the previous three-argument form otherwise. Three regression tests cover the command construction.

**Linux gates (this sandbox):** `cargo fmt --check` clean; `cargo check --locked --all-targets` exit 0; Clippy `-D warnings` zero warnings; `cargo test --locked` **194 passed / 0 failed** (191 prior + 3 new). One unrelated test, `streams::chunked::tests::fetches_valid_206_and_handles_seek_across_chunks`, failed intermittently in one full run; it passes 5/5 in isolation and failed the same way on the baseline without this change. This sandbox had no Rust toolchain and no GTK, WebKit or OpenSSL development packages; rustup was installed under the git-ignored `.cache` directory and the system packages with `apt`. No Windows build was produced here.

**Windows runtime verification remains PENDING.** No timestamped playback has run on a rebuilt EXE.

**Next agent (Windows):** compile the EXE from this commit, then run the two checks that hit this error: open `https://youtu.be/aqz-KE-bpKQ?t=35s` (and the 4K fixture at 35s) and confirm moving video from the supplied position with no `mpv loadfile` error; repeat the saved-resume queue transition from the §9 FP4.1 matrix and confirm the successor stays visible past its resume position. Close `WIN-FP4.1-002` in KNOWN_ISSUES only after both pass. The black 1080p startup (WIN-FP4.1-003) and the remaining WIN-FP4.1-001 cases stay open and untouched.

**VERDICT: PASS** for the Linux code gates and the command construction tests; Windows runtime verification pending.


## FP4.1 corrective Windows runtime outcome

The fresh Windows release passed the two stop gates. It includes the existing command correction over Git base `14e1021dec79ff4b8aed31c35c6cab64ba8e0d03`. [Tested EXE](dist/windows-fp41-corrective-14e1021/yt-rs.exe) and [build log](target/windows-fp41-corrective-14e1021/build.log)

The pinned DLL accepted the corrected command and started a local clip at 35.000s. The timestamped YouTube launch showed the correct scene and reached 53.88s. Normal 1080p60 began correctly, spaced seeks progressed, and the playing fast-refusal reload retained a valid frame and moved from 440s after recovery.

The remaining cases are the rapid seek freeze, an early HTTP 403 recovery stall after 1080p60 startup, and the automatic successor going black and briefly showing 10:35 instead of its saved 01:36. The queue subsequently showed the intended time for about one second and returned to loading. Neither 4K attempt produced stable playback. The paused replay was inconclusive because the watch-details request failed before playback. [Full results, visual frames and manual steps](WINDOWS_TEST_RESULTS.md#fp41-corrective-windows-results)

For the next retest, prioritize the saved-resume queue transition and rapid seeks while the stream is actively playing. Then verify paused reconnection and repeat the 4K60 guard with adequate throughput. The local and timestamped command results are already verified. The joint saved-resume acceptance remains open.

**VERDICT: FAIL** for the full visual runtime pass.

## FP4.2 quality fallback fix (2026-12-20)

**Scope (single defect, commit `0be4c3d` on top of `6e2cad1`):** WIN-FP4.2-001 only — a previously selected 2160p quality prevented another video from playing because that video supports a maximum resolution of 1080p. No networking, CDN recovery, seeking, buffering, HDR, hardware decoding, rendering, autoplay, audio or animation code was touched; the ABR algorithm and the quality selector UI structure are unchanged; no new dependencies.

**Root cause:** `load_stream_quality` applied the strict WIN-FP1-006 manual-selection error (`requested 2160p is unavailable for this video`) to the new-video load path (`BgMessage::Watch`, queue/playlist transitions, ended-video replay), so a carried-over preference the new video cannot satisfy produced `PlaybackPhase::Error` and no playback instead of a fallback.

**What was fixed:** `src/streams/quality.rs` gained the pure `manual_fallback_mode` (highest available height within the preferred limit; lowest height above it when every variant exceeds the preference; fps pin dropped when its variant is missing, best fps at the height is then used). `src/app/state.rs` applies it only when `!is_quality_switch && !is_recovery`, preserves `self.quality` as the stored preference for later videos, tracks the actual selection in the new `effective_quality` field, and emits a status note naming both (e.g. `2160p60 unavailable on this video; playing 1080p`). `src/app/runner.rs` shows the actual selection in the quality menu; profile persistence still stores the preference. Explicit in-video quality switches (`UiAction::SelectQuality`, `YT_QUALITY`) and same-video recovery reloads keep the strict WIN-FP1-006 handling.

**Linux gates (this sandbox):** `cargo fmt --check` clean; `cargo check --locked --all-targets` exit 0; Clippy `-D warnings` zero warnings; `cargo test --locked` **198 passed / 0 failed** (194 prior + 4 new focused regression tests, negative-verified by disabling the fallback); `cargo build --release --locked` exit 0 with `CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` env overrides (fat LTO is OOM-killed at this sandbox's 4 GB RAM; profile files unchanged; Linux binary 25,524,928 B, SHA-256 `aef65a1dabb3816f2bb407a415dbee9ef45bcf0122229ad4b4099276e97e0637`). The sandbox lacks root, GTK dev headers and webkit2gtk; pkg-config stubs and stub shared libraries (real runtime libs via dev symlinks where present, FFI symbols from the sys-crate lists; never invoked by any test) satisfied the link. Windows cross-compilation is unsupported here (no mingw) — use GitHub Actions `windows-build.yml` or the local Windows agent. **Windows runtime verification is PENDING: no runtime success is claimed from Linux tests.**

**Next agent (Windows):** compile the EXE from `0be4c3d`, then run [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §10 FP4.2-W01..W04 (4K preferred → 1080p-max video plays at 1080p with the fallback note and accurate menu display, preference restored on the next 4K video, queue/playlist transition fallback, strict explicit switch plus fps-variant regression unchanged). The user's 2026-12-20 manual outcomes are recorded verbatim and separately in [WINDOWS_TEST_RESULTS.md](WINDOWS_TEST_RESULTS.md#user-manual-verification-round-2026-12-20). The other manual findings (rapid seeking freezing on ~4/10 attempts, seek-bar reset during buffering, temporary freeze on quality switching, partial auto-quality adaptation, 4K60 buffering during poor connectivity) stay open for subsequent phases. Do not start any other phase from this pass.

**VERDICT: PASS** for the Linux code gates; Windows runtime verification pending.


## FP4.2 Windows runtime outcome

Fresh locked release passed on base `6e2cad193ca3d263f9ec3e3cce7138587d7059f6` with the existing FP4.2 patch. [Tested EXE](dist/windows-fp42-6e2cad1/yt-rs.exe) and [build log](target/windows-fp42-6e2cad1/build.log)

The native 2160p menu selection played 4K. The 1080p-max fixture automatically played at 1080p; direct, queue and local playlist transitions showed the fallback notice. The next 4K clip restored the original preference. 1080p60 fell back to 1080p24 and restored on the next capable clip. The explicit unavailable request preserved playback and displayed the correct notice.

WIN-FP4.2-002 remains open. The Quality label reverted to 2160p after rejecting an explicit request while video continued at 1080p. Reverify that label against Stats through the rejected switch on a fallback stream. [Windows results and evidence](WINDOWS_TEST_RESULTS.md#fp42-windows-runtime-verification)

**VERDICT: FAIL** for full FP4.2 acceptance. WIN-FP4.2-001's original fallback failure is verified fixed.

## FP4.3 rapid-seek freeze and timeline-stability fixes (2026-12-20)

**Scope (two single-issue commits on top of `e624e50`):** the two user-reported playback defects from the 2026-12-20 manual round — (1) rapid seeking intermittently freezing playback (~4/10 attempts, requiring another seek or reopening) and (2) the seek bar temporarily resetting to an incorrect position during buffering/recovery. No adaptive bitrate, networking-architecture, recovery-schedule, quality-fallback, HDR, hardware-decoding, rendering, animation, autoplay or desktop-integration changes; no retry limits increased; no errors suppressed; `reference/` untouched; no new dependencies. Both corrections are bounded and cancellable by any newer user seek.

**Root causes (diagnosed independently, evidence-backed):**

1. **WIN-FP4.3-001 (commit `c599f51`, `src/mpv/state.rs` + `src/app/tests.rs`):** `evaluate_seek`'s first branch returned `Hold` unconditionally while `libmpv` reported `seeking = true`, so a seek stuck in flight (rapid double-seek: the superseded fetch is aborted and the replacement range fetch can stall inside its bounded retries; `time-pos` already reports the target while no `PLAYBACK_RESTART` and no decoded frames arrive — Windows FP4.1-corrective case 4b held this state for 19.6 s+) never reached the WIN-FP1-001 re-issue budget. The freeze persisted until the user manually issued another seek — precisely the remedy the supervisor should have applied itself. The in-flight hold is now bounded by `SEEK_IN_FLIGHT_STALL` (8 s: above every recorded healthy seek completion, well below the observed freeze); past it the latest target is re-issued under the existing `MAX_SEEK_REISSUES`/backoff budget (mpv coalesces a re-issued same-target seek without restarting a covering range fetch) and finally abandons. The stalled path never confirms `Reached` — position-at-target without a restart is the frozen-clock symptom — and the `eof_reached` hold (WIN-FP1-005 tail semantics) is unchanged.
2. **WIN-FP4.3-002 (commit `889d633`, `src/mpv/state.rs` + `src/mpv/player.rs`):** `MpvPlayer::load` zeroed `observed.time_pos`/`duration` on every load — including recovery reloads of the same video, where the retained frame proves the file did not change — and `apply_observed_property` reset `time-pos`/`duration` to 0.0 on every null-payload property change (libmpv's "unavailable" signal while a file reloads). Both flashed 00:00 on the seek bar through the reload window (Windows case 6a: "the clock briefly showed 00:00 while the prior frame was held"). The new pure `reload_timeline` keeps the intended position (restore/seek target when known, else the last observed position) and last duration for recovery reloads only; the new pure `observed_timeline_value` keeps the last known value for unavailable/non-finite/negative payloads while genuine payloads (including a legitimate zero duration) always apply. Fresh videos reset the timeline exactly as before.

**Tests:** 6 new/updated deterministic regression tests, each fix's tests negative-verified by reverting the fix and observing the failure: `stalled_in_flight_seek_is_reissued_under_the_bounded_budget`, `eof_hold_semantics_are_unchanged_for_stalled_in_flight_seeks`, the updated `lost_seek_from_fast_refusal_is_reissued_after_backoff`, `recovery_reload_keeps_intended_timeline_instead_of_resetting_to_zero`, `unavailable_timeline_property_updates_preserve_last_known_value`, plus the app-level guards `rapid_consecutive_seeks_track_latest_target_and_ignore_stale_completion` and `paused_rapid_seek_keeps_pause_intent_while_latest_target_settles` (consecutive seeks, stale seek completion, paused seeking).

**Linux gates (this sandbox):** `cargo fmt --check` clean; `cargo check --locked --all-targets` exit 0; Clippy `-D warnings` zero warnings; `cargo test --locked` **204 passed / 0 failed** (198 baseline re-verified before editing + 6 new); `cargo build --release --locked` exit 0 with `CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` (fat LTO is OOM-killed at this sandbox's 4 GB RAM; profile files unchanged; Linux binary 25,536,704 B, SHA-256 `d1a65d4fa00a6513a363c8fea2edfb48070a8a91c06b6ad199ecd2ccea148749`). The sandbox lost its Rust toolchain and stub setup to a recycle; rustup 1.100.1 (+rustfmt+clippy) was reinstalled under `my-project/.cargo`, the half-extracted registry pruned and re-fetched, and `.build-stubs/` regenerated via `scripts/make_stubs.py`. Windows cross-compilation is unsupported here — use GitHub Actions `windows-build.yml` or the local Windows agent. **Windows runtime verification is PENDING: no runtime success is claimed from Linux tests.**

**Next agent (Windows):** compile the EXE from `889d633` (or push both commits and let `windows-build.yml` run), then execute [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §11 FP4.3-W01..W05 (at least 10 rapid-seek attempts with the clock settling on the latest target and no frozen window past ~10 s; a seek issued while buffering; paused rapid seeking with pause intent preserved; timeline stability through a recovery reload with no 00:00 flash; and the short playback regression checks). Close `WIN-FP4.3-001` and `WIN-FP4.3-002` in KNOWN_ISSUES only after their §11 checks pass. `WIN-FP4.2-001` is already Windows-verified (FP4.2 run); `WIN-FP4.2-002` (incorrect quality label after an artificial unavailable request) is deferred to FP4.5 as directed. If a rapid-seek freeze still reproduces on Windows past the bounded re-issue window, capture `YT_TRACE=1` `TRACE_SEEK` lines — a stall that survives 10 bounded re-issues points at the demuxer/stream layer and belongs in FP4.4 (documented there as a candidate, not expanded in this phase). Do not start any other phase from this pass.

**VERDICT: PASS** for the Linux code gates; Windows runtime verification pending.


## FP4.3 Windows runtime outcome

The fresh Windows release compiled successfully from base `e624e500374ae0c31b81bb39e64ded343baef933` with the existing FP4.3 changes. [Tested EXE](dist/windows-fp43-e624e50/yt-rs.exe) and [build log](target/windows-fp43-e624e50/build.log)

All 10 normal rapid pairs resumed at the final target in 0.60-2.14s. The buffered pair recovered after bandwidth returned. The paused pair stayed paused until explicit Resume. Genuine beginning and tail seeks passed, and a short hardware-decoded 4K60 AV1 run completed with zero rebuffers. No opening title flash appeared in the reviewed seek and recovery captures.

WIN-FP4.3-002 remains open. In the fast-refusal case the window displayed 03:20, fell back to 01:19 with a stale earlier scene for about 10s, then advanced from 03:20 after recovery. The buffer seek held its timeline. The remaining manual retest is the recovery clock and seek bar after the latest target is accepted. [Results, frames and manual steps](WINDOWS_TEST_RESULTS.md#fp43-windows-runtime-results)

**VERDICT: FAIL** for FP4.3 overall because the recovery timeline rollback remains.

## FP4.4 quality-switch interruption and ABR recovery-window fix (2026-12-20)

**Historical independent FP4.4 branch (two commits on top of `e624e50`, before the missing FP4.3 fixes were integrated):** the user-reported manual quality-switch
freeze (`00bbb56`) and the inconsistent Auto resolution downgrading during sustained poor
connectivity (`11f462d`). No streaming-engine rewrite, no new dependencies, no ABR
cooldown/margin/tier changes, no timeout, cache-size or retry-limit changes; quality
fallback (FP4.2), rapid-seeking behavior (FP4.3), HDR, hardware decoding, rendering,
VSync, UI animations, autoplay and desktop integrations are untouched.

**Root causes (evidence in [PROGRESS.md](PROGRESS.md)):**

1. A same-video quality switch dropped the last valid frame (`retain_frame` was
   recovery-only) so the viewport tore down to the loading thumbnail with the clock
   reset to 0:00, and `ApplyRestore` re-issued an exact seek to the position the
   replacement stream was ALREADY opened at (`loadfile ... start=<pos>`), adding a full
   demuxer-flush + keyframe seek + `SEEK` -> `PLAYBACK_RESTART` cycle to every switch
   (and keeping the FP4.1 presentation hold armed for a second restart).
2. `AbrController::evaluate` treated the `Recovering` phase as `paused`, which RESETS
   the 2 s starvation window. Poor connectivity that fails reads (slow-drip rotation /
   idle deadlines -> `StreamFailure::Io` -> recovery reloads) therefore looped
   same-quality recoveries instead of downgrading, while slow-but-steady links
   downgraded — the observed "Auto downgrades on some videos but not others".

**What was fixed:** `MpvPlayer::load` retains the last frame and the timeline
presentation across same-video quality switches (`video_texture_visible` gained a
`switching_quality` gate), and the new `restore_seek_skippable` + recorded
`stream_loaded_at` skip the redundant restore seek when the stream was opened at the
restore target (guard-rail: the WIN-FP1-001 pending-seek tracker is still armed, so a
mid-load failure recovers to the target; the first restart at the target completes the
switch). `AbrInputs` gained `recovery_hold`: decisions hold during a recovery reload but
the starvation window is retained, so the first post-recovery evaluation downgrades
immediately; a user pause still invalidates the window.

**Linux gates (this sandbox):** fmt clean, check exit 0, Clippy `-D warnings` clean,
**205 passed / 0 failed** (198 prior + 7 new focused regression tests, each
negative-verified), release build exit 0 with `CARGO_PROFILE_RELEASE_LTO=off
CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` env overrides (fat LTO is OOM-killed at this
sandbox's 4 GB RAM; profile files unchanged). The sandbox lacked a Rust toolchain and
GTK/WebKit/dbus development packages; rustup (stable 1.100.1) and the git-ignored
`.build-stubs/` pkg-config/link stubs were regenerated for the build. Windows
cross-compilation is unsupported here — use GitHub Actions `windows-build.yml` or the
local Windows agent. **Windows runtime verification is PENDING: no runtime success and
no performance improvement is claimed from Linux tests.**

**Next agent (Windows):** compile the EXE from the merged FP4.3+FP4.4 source (the independent FP4.4 commit `11f462d` is not the complete integrated candidate), then run
[WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §12 FP4.4-W01..W06 — the matched
before/after quality-switch latency (previous `e624e50` EXE vs the new one, using the
`YT_BENCH` switch steps' `BENCH_SETTLED` timings), the controlled bandwidth reduction
and recovery downgrade/upgrade cycle, the stable 4K60 regression, and the switch
position/pause-intent plus rapid-seek regression checks. Record the numbers before
closing WIN-FP4.4-001/WIN-FP4.4-002. The user's targeted FP4.3 Wi-Fi recovery follow-up is recorded as
PASS; keep the agent-controlled timeline-rollback failure (`WIN-FP4.3-002`) separate and
open. WIN-FP4.2-002 stays open for FP4.5. Do not start any other phase from this pass.

**VERDICT: PASS** for the Linux code gates; Windows runtime verification pending.

## FP4.3 + FP4.4 merge recovery (2026-12-20)

**Base:** GitHub commit `e624e500374ae0c31b81bb39e64ded343baef933` (FP4.2). Both modified-file archives were compared independently against this exact base. Each of the 11 affected base blobs was retrieved through GitHub and matched its Git blob SHA.

**Inputs:** FP4.3 archive SHA-256 `6139c11c8c0ee6f700278c56caf74ba546a4eb6b13d2341815083127916af410`; FP4.4 archive SHA-256 `c16c5a04b6dd2c467822bf0d691112e2e0edd0097cbbc3615077a0e94717e6e5`.

**Merged source:** 6 Rust source files. Three-way merge of common files; the only source conflict was in `src/mpv/player.rs` within `MpvPlayer::load`. The resolution reuses FP4.3's `reload_timeline` for recovery and quality switches (`retain_frame || keep_timeline`), preserving the latest restore/start position and duration while resetting genuinely new videos; retains FP4.4's aspect/dimension preservation on quality switches only. Both phases' other changes are preserved: bounded stalled-seek reissue, missing timeline property retention, redundant restore seek elimination, quality-switch frame retention, ABR starvation-window retention and playback presentation guards. The 13 additional regression test names from the two branches (6 FP4.3 + 7 FP4.4) are preserved, including extended existing tests. No dependency or unrelated source changes.

**Documentation:** restored the actual FP4.3 Windows agent run from the subsequently supplied logs, including 10/10 successful rapid pair tests and the controlled 79.35s rollback. Replaced the FP4.4 branch's mistaken attribution of the FP4.3 pass to pre-FP4.3 code. User manual physical Wi-Fi check recorded separately. Both independent development histories retained. FP4.4 test plan renumbered to §12; §11 retains FP4.3. Primary latency baseline now uses the prior verified FP4.3-only EXE so FP4.4's improvement can be isolated.

**Verification performed in this merge workspace:** authenticated GitHub blob hashes matched; three-way merge and static integration checks passed; the union of original new regression test names is intact; git diff whitespace and patch round-trip checks passed. The sandbox has no Rust compiler/Cargo; full Git checkout over HTTPS failed certificate verification, so Cargo fmt, check, Clippy, unit tests, release build and Windows runtime are **NOT RUN on the merged candidate**. Prior independent branch PASS counts are historical, not proof of the merged build.

**Safe apply / next Windows agent:**
1. Back up both input ZIPs and the existing local workspace; inspect git status. Do not discard uncommitted changes. If possible use a fresh local recovery branch from `e624e50`; if local code is already at FP4.3 or FP4.4, compare/back up the changed paths before replacing them with the integrated files.
2. Extract the merged archive into the yt-rs repository root (only the eleven provided files; no other files should be changed). Inspect the resulting diff before building. No GitHub branch or main was changed by this merge.
3. Run `cargo fmt --check`, `cargo check --locked --all-targets`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, and `cargo build --release --locked` on the integrated code. Do not change source if compilation fails; return the exact failure. Run §11+§12 combined verification as detailed in the test plan and stage a fresh EXE with the pinned DLL. Validate the prior build hashes and record the merged commit and EXE hash. Commit only after appropriate review and checks; do not force-push.
4. Windows runtime verification and FP4.4 latency/ABR measurements are pending. Do not close earlier controlled timeline rollback or untested issues on historical results.

**VERDICT: PASS** for merge integrity only; Cargo and runtime verification pending.

## Integrated FP4.3 and FP4.4 Windows handoff (2026-12-20)

The merged working tree over `e624e500374ae0c31b81bb39e64ded343baef933` passed formatting, locked all-target check and Clippy, all 212 tests, and the locked release build in 226.75s. The build-input fingerprint is `d67ed784041fecb5038413a75232cb8fc7527f5faccd5f4c11820eb60dd69499`. The [staged EXE](dist/windows-fp43-fp44-merged-e624e50/yt-rs.exe) is 17,428,480 bytes at SHA-256 `ebff86ac7f774ec68dd470b96b96f33e82fe295700b5588f24d845b716cc58c6`, beside the pinned DLL. Windows verification preserved the merged source and lockfile. [Full Windows evidence](WINDOWS_TEST_RESULTS.md#integrated-fp43-and-fp44-windows-verification-2026-12-20)

1. **FP4.3 priority.** Reproduce `WIN-FP4.3-002` with a 13s media refusal and seeks to 440s then 200s. The merged frame and timeline showed 68.18s for about 14s before recovering at 200s. `WIN-FP4.3-003` is a separate ordinary-seek position failure. Pair six of ten requested 115s then 176s from about 170s and decoded from 185.07s despite no rebuffer or retries. Retest with actual advancing video and verify the latest intended source position. The serial buffered pair, paused rapid pair, and genuine start and tail seeks passed. The earlier manual physical Wi-Fi pass belongs to the FP4.3-only EXE. [Issue evidence](KNOWN_ISSUES.md#integrated-fp43-and-fp44-windows-findings-2026-12-20)
2. **FP4.4 priority.** `WIN-FP4.4-001` retained the frame and timeline in both directions and shortened both 1080p transitions. Both 4K returns took longer to reach sustained motion and rebuffered. Recheck both directions using an equivalent CDN/cache condition. `WIN-FP4.4-003` stalled the paused 1080p switch at 37.15s following a prior playback recovery. Recheck both a stable paused switch and a pause/switch/resume during a reload. The absence of 1080p motion for 16s after explicit Resume is confirmed. The reason for the stalled reload is open. [Switch timings](BENCHMARKS.md#manual-quality-switch-latency), [paused evidence](target/windows-fp43-fp44-merged-e624e50/merged-switch-paused-margin/pause-switch.png)
3. **Auto acceptance gap.** `WIN-FP4.4-002` remains open. The timed cap started after both SDR downgrades and the later HDR trials could not establish the required starting tier. The 1080p HLS fallback also invalidated the manual 4K controls. Repeat the capped and refusal tests on a verified moving 4K60 stream, including at least 40 seconds of stable restored delivery. Compare the first decoded tiers and timestamps after a real recovery reload. [Controlled-delivery results](BENCHMARKS.md#auto-quality-and-controlled-media-delivery)
4. **Accepted shared playback checks.** The native HTTPS queue run proved genuine EOF, automatic advancement, saved 96s position in the 1080p successor, and restoration of the stored 2160p preference on another clip. The recorded manual quality switches and controlled seek recovery showed no sampled opening-frame flash. The earlier scene at 01:08 during refusal is captured under `WIN-FP4.3-002`. The native SDR VSync-on sample sustained AV1 4K60 for 60.26s at 59.84 render FPS with zero decoder drops and zero in-window rebuffers. This qualifying run was on battery. [Shared results](WINDOWS_TEST_RESULTS.md#shared-regression-checks), [4K measurements](BENCHMARKS.md#shared-60-second-4k60-check)

**VERDICT: FAIL** for FP4.3 and **VERDICT: FAIL** for FP4.4. Both remain open. The integrated release build passed, and all source files and dependencies remained at the tested inputs. [Focused manual retests](WINDOWS_TEST_RESULTS.md#failed-or-inconclusive-cases-for-manual-verification)

## FP4.4.1 false missing-audio report during auto downgrading (2026-12-20)

**Scope (single defect, commit `aacf0ff` on top of `d633aef`, the integrated FP4.3+FP4.4 source):** the user's latest manual round reported that during automatic quality downgrading on a slow connection, Stats for Nerds reports no audio while the video stays in the loading state until another downgrade selects a quality with audio. Auto downgrading itself was working. No ABR, networking, playback-engine, seek, recovery, quality-fallback, HDR or hardware-decode changes; no timeouts, caches or retry limits changed; no new dependencies; display-layer change only.

**Root cause (code trace):** the audio-loss display gate `duration > 0 && time_pos > 2 && aid <= 0` was designed for fresh playback where the timeline resets to 0. Since FP4.3/FP4.4 a same-video reload RETAINS the observed timeline, so `duration`/`time_pos` keep their pre-reload values through the whole quality-switch / recovery window, while `aid` is 0 until the replacement file initializes its audio track (libmpv resets track selection on `loadfile replace` and selects the external `audio-files` track at playback init). On a slow link that window is long, so the red `NO AUDIO (aid=0)` persisted alongside the `Switching quality` loading state — the reported symptom — and cleared when the next downgrade's reload completed with its audio track selected. The audio was never unavailable, incorrectly selected or lost during the reload: it was merely not yet initialized. Both open questions from the directive were closed by trace: (1) every non-HLS ABR-capped Auto reload pairs the picked audio stream (`pick_audio_for_policy` over the untouched `audios` list) as `audio-files` before `loadfile`; (2) a failed replacement stream cannot cause an unbounded loading state — fetch failures record `StreamFailure` against the current epoch and the app-level poll schedules the bounded WIN-FP1-001 recovery loop, while the ABR holds decisions during the reload phases. The slow-link reload duration itself is inherent to the stream-reload architecture and is unchanged; no latency improvement is claimed.

**What was fixed:** new pure `audio_loss_indicated` in `src/ui/pages.rs` additionally requires the playback phase to be settled, suppressing the false indication during `Loading` / `SwitchingQuality` / `Recovering` reload windows (both the compact "No audio track is playing" label and the stats `NO AUDIO (aid=…)` line). A genuinely silent video still reports the audio loss once playback is running; audio-only playback, audio language preferences, playback position and pause intent are untouched.

**Tests:** 2 focused regression tests, both negative-verified by restoring the pre-fix gate and observing them fail: `ui::tests::audio_loss_indication_is_suppressed_during_reload_windows` (phase suppression matrix, settled silent-stream, fresh-load cases) and `app::tests::auto_downgrade_reload_window_reports_no_false_audio_loss` (ABR starvation → downgrade → `SwitchingQuality` window with retained timeline + `aid=0` → no false loss; switch lands → playing; genuine settled aid=0 still reports; audio pairing asserted via `pick_audio_for_policy`).

**Linux gates (this sandbox):** `cargo fmt --check` clean; `cargo check --locked --all-targets` exit 0 (subsumed by the Clippy run); Clippy `--locked --all-targets -- -D warnings` zero warnings; `cargo test --locked` **213 passed / 0 failed** (211 baseline re-verified before editing + 2 new); `cargo build --release --locked` exit 0 with `CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` env overrides (fat LTO is OOM-killed at this sandbox's 4 GB RAM; profile files unchanged; Linux binary 25,535,424 B, SHA-256 `707002498e2c62006bc67198d87ba23401c2aa16059da7b34a08e935ebe45cce`, staged at `dist/fp441-d633aef/yt-rs`). The sandbox toolchain was re-provisioned after a recycle (rustup 1.100.1, registry re-fetched, `.build-stubs/` regenerated and gitignored). Windows cross-compilation is unsupported here — use GitHub Actions `windows-build.yml` or the local Windows agent. **Windows runtime verification is PENDING: no runtime success and no performance claim is made from Linux tests.**

**Next agent (Windows):** compile the EXE from `aacf0ff`, then run [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §13 FP4.4.1-W01..W03 (no false `NO AUDIO` during the slow-connection auto-downgrade and recovery windows with audio present once the switch lands; the bounded recovery loop resolves a failed replacement stream; silent-video detection, audio-only playback and the manual-switch display regressions preserved). Close WIN-FP4.4-004 only after W01/W02 pass on the Windows EXE. The latest user-manual round (rapid seeking PASS, recovery timeline PASS, quality-switch latency UNTESTED due to poor connectivity, auto quality adaptation PARTIAL PASS with this symptom) is recorded separately in [WINDOWS_TEST_RESULTS.md](WINDOWS_TEST_RESULTS.md#user-manual-verification-round-2026-12-20-fp441-input). All agent-reported failures remain open and untouched: WIN-FP4.3-002/-003, WIN-FP4.4-001/-002/-003, WIN-FP4.2-002 (deferred to FP4.5). Do not start any other phase from this pass. Stopped after FP4.4.1 as directed.

**VERDICT: PASS** for the Linux code gates; Windows runtime verification pending.

## FP4.4.1 Windows handoff (2026-12-21)

Fresh `cargo build --release --locked` passed in 212.75s on `d633aefe9427458b541091b6d295085b9c694435` plus the local FP4.4.1 source patch. Formatting, locked Clippy and 214 tests passed. Build-input fingerprint `f05aec43d37cdcbf9e659884a96c4ce5a65256c31994ca1040ec7a2339e13a53`. [EXE and pinned DLL directory](dist/windows-fp441-d633aef), [staged EXE identity](target/windows-fp441-d633aef/staged.txt)

- `WIN-FP4.4-004` passed for the reported false red warning. Confirmed two automatic downgrades (2160p → 480p → 360p) from actual 4K60 and a separate 720p recovery reload. Each recorded `aid=0` during initialization without the red warning, then decoded advancing video with Opus and a positive Windows session meter. The reduced link was restored, and the controlled hard-refusal reload recovered after three attempts. [Windows results](WINDOWS_TEST_RESULTS.md#fp441-windows-runtime-verification-2026-12-21)
- `WIN-FP4.4-005` remains open. Pause a moving 2160p60 video, switch to 1080p, and press Resume. The pause position held correctly and 1080p video and audio resumed. Stats still displayed `[Paused]` while the timeline and video advanced. Capture the phase, clock and audio after explicit Resume when retesting. [Evidence](target/windows-fp441-d633aef/manual-native/resumed-phase.png)
- The short native HTTPS 4K60 AV1 regression passed. A genuine silent public video and interactive Audio-only playback still require live UI checks. The focused unit test verified the settled `aid=0` indication. [Remaining manual checks](WINDOWS_TEST_RESULTS.md#failed-or-inconclusive-checks-for-manual-verification)

**VERDICT: PASS** for WIN-FP4.4-004 and the fresh release build. **VERDICT: FAIL** for full Windows FP4.4.1 verification due to the stale phase label. The runtime evidence is limited to the tested paths. Earlier phase findings remain recorded separately.

## FP4.5A functional in-app mini-player handoff (2026-12-21)

**Base:** GitHub `main` at `d633aef` (the integrated FP4.3+FP4.4 candidate; commit verified present on the fresh pull). Scope: FP4.5A only — the functional in-app floating bottom-right video mini-player. The supplied `youtube_miniplayer_simulator.html` was used strictly as the reference for the mini-player component and its interactions; no other UI (Watch layout, navigation, search, header, cards, typography, colors, branding) was ported, restyled or restructured, and no HTML playback logic was translated into Rust.

**What was implemented (9 modified files, no new files, no dependency changes):**

1. **Floating mini-player** (`src/ui/pages.rs`): `mini_player_window` — an egui `Window` anchored bottom-right (20/16 px margins), 340 px wide, rounded 12 px with border and shadow per the HTML reference, presenting the live GL video texture. Controls are exactly the HTML reference set plus mute: Expand (top-left; reuses the existing `ReturnToWatchMorph` so the pre-existing mini→watch shared-element morph survives), Close (top-right; stops playback), centered Play/Pause pill, thin red scrubber at the stage bottom (click-to-seek, drag-to-scrub, live excluded, hover time), the title + channel metadata row, and Mute. Clicking the video surface toggles play/pause. The render-target size is fed through `video_size_px` exactly like the old `MiniVideo` path.
2. **Presentation routing** (`src/app/runner.rs`, `src/app/desktop.rs`): normal video playback browsing (not PiP, not Audio-Only) shows the floating mini-player with the live texture (`PresentationMode::MiniVideo` whenever a watch is loaded while browsing; the old opt-in `global_cfg.mini_video` gate is superseded). The audio-style bottom bar remains unchanged for the Audio-Only and PiP browsing states.
3. **I-key toggle + mini-player button** (`src/app/shortcuts.rs`, `src/app/desktop.rs`, `src/app/controls.rs`): `ShortcutAction::ToggleMiniPlayer` (default plain `I`, rebindable, conflict-checked, listed in Settings). From Watch/fullscreen it exits fullscreen and returns to the most recent non-Watch history entry (deep-link launches fall back to Home), preserving search results, filters and scroll position. From browsing it expands Watch without reloading the video or resetting playback settings (the existing same-video short-circuit in `activate_route`). Ignored while a text field holds keyboard focus (existing guard shared by all shortcuts); key-repeat events are filtered for this action only so holding `I` cannot re-toggle. The Watch control row gained a `Miniplayer` button with identical behavior. Selecting the currently playing video expands Watch without restarting playback; selecting a different video opens it in Watch (existing `open_watch` behavior, unchanged). Closing the mini-player stops playback and dismisses it (existing `CloseMini`).
4. **Removed:** the superseded `UiAction::ToggleMiniVideo` variant and its handler; the old mini bar's video-thumbnail branch (unreachable in its remaining Audio-Only/PiP states). `GlobalConfig.mini_video` stays in the config schema (old config files still load; the field is simply no longer read).
5. **Untouched:** playback engine, networking, buffering, quality selection/ABR, recovery, HDR, autoplay, queue, audio-only and PiP behavior; FP4.2 resolution fallback; FP4.3 seek stability; FP4.4 presentation improvements.

**Linux gates (this sandbox):** fmt clean, check exit 0, Clippy `-D warnings` clean, **219 passed / 0 failed** (212 prior + 7 net new focused tests — see PROGRESS.md for the list; the e2e navigation test was updated for the new flow; new egui windows need one warm-up frame in headless tests because their first frame is an invisible sizing pass), release build exit 0 with `CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` (fat LTO OOM-killed at 4 GB RAM; profiles untouched). Binary: 25,432,128 B, SHA-256 `ec47980ba1309c86aaa3f6f3c7d41800e3f23353c8b7919e1c3459977674ed73`. Sandbox rebuilt from scratch (rustup 1.100.1 + git-ignored `.build-stubs/` pkg-config/link stubs; never invoked by tests).

**Next agent (Windows):** compile the EXE from this source, then run [WINDOWS_TEST_PLAN.md](WINDOWS_TEST_PLAN.md) §14 FP4.5A-W01..W08 — floating geometry/rounding, live-video presentation and reveal fade, I-key round-trips (including from fullscreen and while typing in search), mini-player button, browse-page preservation (search results/filter/scroll), no-reload expansion (watch_gen stable), currently-playing card expansion vs. different video, close-stops-playback, scrubber seek, mute, audio-only and PiP bar fallback states, and a short playback/autoplay regression. Record observations before closing WIN-FP4.5A-001. Windows runtime verification remains pending; **no visual claim is made from Linux code gates alone.** Do not start FP4.5B (dragging/resizing/morph/audio-only/PiP redesign) from this pass.

**VERDICT: PASS** for the Linux code gates; Windows runtime verification pending.


## Integrated FP4.4.1 + FP4.5A handoff (2026-12-21)

**Use this merged candidate, not either individual modified-file ZIP.** The common GitHub base is [d633aef](https://github.com/Divytech/yt-rs2/commit/d633aefe9427458b541091b6d295085b9c694435). Apply all 15 files in the candidate to a clean checkout at that commit. Verify HEAD before applying; do not overlay onto a different base without reviewing its changes. The package is a modified-file overlay, not a full repository or EXE.

Both source patches are retained: FP4.4.1 false missing-audio suppression and its two regression tests; FP4.5A live floating mini-player, I shortcut, controls, and navigation/tests. The pre-existing FP4.3/4.4 base stays unchanged except where the supplied patches explicitly edit it. No additional functional changes. The 4.4.1 Windows records from the prior local test session are preserved; the user follow-up is separately recorded.

**Next agent:** verify the combined source with `cargo fmt --check`, `cargo check --locked --all-targets`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, and a fresh locked release build. Perform Windows test plan §14 (FP4.5A W01–W08) and §13 regression guards. Retest the historical stale phase-label finding (WIN-FP4.4-005) without treating the earlier manual pass as proof of a new code fix. Do not change unrelated features or implement FP4.5B/C. Record actual gate and test outputs, then commit/push the verified combined tree. Confirm the remote SHA and a clean tree before sending the next cloud prompt.

**VERDICT: PASS** for the merge itself; build and runtime acceptance are pending because this merge environment has no Cargo/Rust toolchain and only the required verified base file subset.

## Integrated FP4.4.1 + FP4.5A Windows handoff

The local overlay matched all nine Rust files in the merged ZIP over `d633aef`. Windows formatting, locked Clippy, 222 tests and the 286.02s locked release passed. The staged EXE hashes to `8c4a6bf309e08e0d938cefa0afe47c18533568dbb1c308bd1fe491b4f26c8070`. Testing used isolated signed-out profiles at 2% volume. [EXE](dist/windows-fp441-fp45a-d633aef/yt-rs.exe), [Windows results](WINDOWS_TEST_RESULTS.md#integrated-fp441--fp45a-windows-verification-2026-12-21)

- `WIN-FP4.4-004` passed on the merged build. Two Auto downgrades and one forced recovery showed no false red audio warning and returned measured audio. `WIN-FP4.4-005` reproduced after the paused quality switch. Stats kept `Paused` while moving 1080p and audio had resumed. [Evidence](target/windows-fp441-fp45a-d633aef/manual-native/stats-after-resume.png)
- Reproduce `WIN-FP4.5A-005` in a normal 1120×730 window. Press I while playing and check that title and channel fit inside the client and the Mute and Close hit areas are separate. Current builds show a clipped metadata row and overlapping control bounds. [Geometry](target/windows-fp441-fp45a-d633aef/browse-native/first-mini.png)
- `WIN-FP4.5A-006` needs a separate compact-bar and Watch toggle retest. Direct Watch toggling restored video. The browsing bar returned the floating controls without decoded video for over 100s. [Operation log](target/windows-fp441-fp45a-d633aef/browse-native/actions.jsonl), [decoded trace](target/windows-fp441-fp45a-d633aef/browse-native/trace.log)
- The route and I-key checks, no-reload expansion and same-card selection, playback pill, Mute/Unmute, Close, native PiP and queue advance passed their observed checks. Retest physical click/drag, scroll restoration, active captions and a known silent upload. Isolate the rapid 90s → 52s pair at 1× because the measured stall also included a nearby speed change. [Manual cases](WINDOWS_TEST_RESULTS.md#failed-or-inconclusive-retests)

**VERDICT: FAIL** for full Windows acceptance of both phases. Await the user's approval before pushing the combined worktree. FP4.5B remains outside this verification.

## FP4.5A.1 corrective fixes handoff (2026-12-21)

**Base & pushed commits (`Divytech/yt-rs2`, branch `main`):**
- Verified base: `18df207c41a4a138093d0c9d9f450389efa91453` (baseline Windows CI run `50801664229`: success).
- Source fixes commit: `9461fdd817679cc8fe49773ba2fcde5e462a0381` (5 source files; CI run `50816847646` passed audit/fmt/check/clippy, failed 2 new tests using bare `mock_watch`).
- Test fixture fix commit: `93b4c11e1898d26896b79e5dfca13081f780bd3c` (local `mock_av_watch` helper in `src/app/tests.rs`).
- Passing Windows CI run: `50817969526` (`https://github.com/Divytech/yt-rs2/actions/runs/50817969526`) — audit + fmt + check + clippy + `cargo test --locked` (**226 passed; 0 failed**, 10.14s) + `cargo build --release --locked` (3m 47s) + CLI smoke checks passed.
- Artifact: `yt-rs-windows-x64-ci-unsigned.zip` (Artifact ID `17445447288`, SHA-256 `bf1a5b07992734bfed4086e5ed0a898e61532cbe72f82206f6e9b35b380f3ad4`).

**Modified source files (5):**
1. `src/mpv/player.rs` — `load_audio_only` now takes `start_pos`/`keep_timeline` and reuses `reload_timeline` + `loadfile_args_with_vid(..., Some("no"))`; `load` calls `set_video_enabled(true)` and passes per-file `vid=auto` via `loadfile_args_with_vid`; `set_video_enabled` logs failed `set vid=` return codes; added `loadfile_vid_option_combines_with_start_for_mode_switches`.
2. `src/app/state.rs` — `load_stream_quality` returns `bool`, passes `seek_pos` and `is_recovery || is_quality_switch` to `load_audio_only`, records `stream_loaded_at = MpvPlayer::effective_start_pos(seek_pos)` on `Ok`, and removes the duplicate `set_video_enabled(true)` call; `BgMessage::RecoveredStreams` matches `self.watch.as_ref().is_some_and(|w| w.streams.video_id == video_id)` so browsing-route recoveries apply; added `should_sync_playback`.
3. `src/app/desktop.rs` — `toggle_audio_only` reverts `desktop.audio_only` if `load_stream_quality` returns `false` and does not overwrite an error/fallback `status_note`.
4. `src/app/runner.rs` — uses `super::state::should_sync_playback` so `Paused` reconciles back to `Playing` once libmpv reports `paused = false` with `user_paused = false` and no discrete signal.
5. `src/app/tests.rs` — added `mock_av_watch` helper plus `audio_only_toggle_preserves_timeline_position_and_records_load_start`, `recovered_streams_apply_while_browsing_and_audio_only_toggle_reverts_on_failure`, and `stats_phase_reconciles_from_paused_when_mpv_reports_unpaused_without_signals`.

**Docs updated (3):** `PROGRESS.md`, `HANDOFF.md`, `KNOWN_ISSUES.md`.

**Unchanged by scope:** Mini-player geometry/styling/controls/animations (`WIN-FP4.5A-005`), ABR, networking, rapid seeking (`WIN-FP4.3-001`), autoplay, queue, recovery scheduling, and FP4.5B.

**Next agent (Windows runtime verification only):**
1. Download `yt-rs-windows-x64-ci-unsigned.zip` from run `50817969526` (or pull `93b4c11e1898d26896b79e5dfca13081f780bd3c` and run the release binary).
2. Retest on Windows:
   - Audio-Only ↔ Video in both directions: confirm timeline does not flash `00:00` during loading.
   - `WIN-FP4.5A-006`: Audio-Only → Home → disable Audio-Only via compact bar: confirm video decodes and renders in the floating mini-player (and after Expand) without opening another clip; also test when URLs are near expiry.
   - `WIN-FP4.4-005`: 2160p60 → pause → switch to 1080p → Resume: confirm Stats returns to `Playing` promptly with moving video and audio.
3. Keep `WIN-FP4.5A-005` and `WIN-FP4.3-001` open for their separate phases.

**VERDICT: PASS** for code and Windows CI gates (run `50817969526`, 226/226 tests); live Windows runtime verification remains PENDING.

## FP4.5A.1 hotfix — missing 1440p/2160p & Audio-only → Video thumbnail flash (2026-12-21)

- **Base HEAD:** `fccfaf63edeb337d85610c29342925ef2c0b8964` (`main`, unpushed local edits preserved; no pull/reset/push).
- **Staged Windows release EXE:** [dist/windows-fp45a1-fix-fccfaf6/yt-rs.exe](dist/windows-fp45a1-fix-fccfaf6/yt-rs.exe) (`17,462,272` B, SHA-256 `A59D19AA7FDEFD9BFE5470F0AE4B11887E9CC454C60DB4255E7B8763577FD36D`), staged with pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`). (Note: cached `build.rs` metadata prints `commit d633aefe9427` in `--version` because `build.rs` omits `rerun-if-changed=.git/HEAD`; source is `fccfaf6` + the 9 modified files below.)
- **Changed files (9 source files + docs):** `src/streams/resolver.rs`, `src/mpv/player.rs`, `src/app/{state,actions,desktop,runner,tests}.rs`, `src/ui/{mod,pages}.rs`.
- **Root causes & fixes:**
  1. `resolve_hedged_pair` let faster `IOS_PRODUCER` (`6` H.264 SDR formats, `1080p60` max, AAC only) preempt slower `VISIONOS` (`22–30` formats, `2160p60`/`1440p60`, HDR10/VP9/AV1/Opus) once `VISIONOS` exceeded `900 ms`. Fixed to retain the secondary `Ok` fallback and await the in-flight primary, falling back only when primary fails.
  2. `load_audio_only` unconditionally cleared `has_video_frame` and `video_viewport`/`draw_pip_viewport` painted a thumbnail placeholder whenever `tex_id` was `None`. Fixed to retain `has_video_frame` + `retained_video_size` across same-video Audio-only toggles (`keep_timeline == true`; still `vid=no` audio-only decode and still cleared on fresh loads/`Stop`), and to show the neutral `"Loading..."` surface instead of a thumbnail when no retained frame exists.
- **Gates:** `cargo fmt --check` clean, `cargo clippy --locked --all-targets -- -D warnings` 0 warnings, `cargo test --locked` **229 passed; 0 failed**, `cargo build --release --locked` passed (3m 54s).
- **Live & manual results:** Automated checks and all 5 user manual verification cases on `dist/windows-fp45a1-fix-fccfaf6/yt-rs.exe` marked **PASS** (2026-12-21). See [PROGRESS.md](PROGRESS.md) and [WINDOWS_TEST_RESULTS.md](WINDOWS_TEST_RESULTS.md). Unpushed; awaiting explicit approval before committing/pushing.

**VERDICT: PASS** (automated and user manual verification passed; unpushed).

## Selective mini-player repair handoff (2026-12-21)

- **Base HEAD:** `fccfaf63edeb337d85610c2925ef2c0b8964` (`main`, unpushed local edits preserved; no pull/reset/push).
- **Staged Windows release EXE:** [dist/windows-fp45a1-miniplayer-fix/yt-rs.exe](dist/windows-fp45a1-miniplayer-fix/yt-rs.exe) (`17,491,968` B, SHA-256 `09D5BD12432649DFB1AE7C17147DD96FFD80D3983A0F3547BC278B9B081C6670`), staged with pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`). (Note: cached `build.rs` metadata prints `commit d633aefe9427` because `build.rs` omits `rerun-if-changed=.git/HEAD`.)
- **Changed files in this pass (3):** `src/ui/pages.rs`, `src/app/runner.rs`, `src/ui/mod.rs` (on top of the already-verified FP4.5A.1 fixes in the working tree).
- **Fixes:**
  1. Repaired visual layout: switched to `egui::Area` + `Frame::NONE` with explicit vertical allocation for stage + `48 px` dark metadata footer (zero clipping), `12 px` rounded top video corners, soft `46 px` top scrim, hairline divider, and separated `28×28` `Expand`/`Mute`/`Close` buttons (**6 px gap** between Mute and Close).
  2. Added 4-corner drag-and-snap inside `browse_bounds` with a subtle snap-target preview (`pointer.press_origin()` drag offset; plain click still toggles Play/Pause).
  3. Added aspect-ratio-locked resizing via the inward bottom corner grip (`20×20`) and inner vertical edge (`8 px`), pinned at the docked corner and clamped for vertical Shorts (`0.4..=3.0`). Corner/width persist in session temp data (`mini-player-state`); zero config/SQLite schema changes.
- **Gates:** `cargo fmt --check` clean, `cargo clippy --locked --all-targets -- -D warnings` 0 warnings, `cargo test --locked` **`230 passed; 0 failed`**, `cargo build --release --locked` passed (`5m 36s`).
- **Live evidence:** UIA bounds (`WIN_RECT=(208,208)-(1464,1007)`, **6 px** Mute/Close gap, `34 px` bottom clearance below channel) and decoded video screenshots ([02_mini_live_later.png](target/windows-fp45a1-miniplayer-fix/live-video/02_mini_live_later.png)).
- **Pending manual check:** Live OS mouse drag across all 4 corners, live locked-aspect resize (16:9 and vertical Short), click-to-pause vs drag, and Expand morph. Keep `WIN-FP4.5A-005` open until user confirms; await explicit approval before committing/pushing.

**VERDICT: PASS** (automated gates 230/230, fresh Windows release EXE, UIA bounds, and live decoded visuals verified; awaiting user manual test confirmation & push approval).

## Mini-player hover-only translucent icons follow-up (2026-12-21)

- **Base HEAD:** `fccfaf63edeb337d85610c2925ef2c0b8964` (`main`, unpushed local edits preserved).
- **Staged Windows release EXE:** [dist/windows-fp45a1-miniplayer-hover/yt-rs.exe](dist/windows-fp45a1-miniplayer-hover/yt-rs.exe) (`17,491,968` B, SHA-256 `1D759E8BB7A5F95F96DC6E185762816E46C9E4081986B5D20A30F0C84B02AAC8`), staged with pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`). (Previous `dist/windows-fp45a1-miniplayer-fix/yt-rs.exe` remained open and untouched.)
- **Changed files (2):** `src/ui/pages.rs`, `src/ui/mod.rs`.
- **Changes:** Slightly softened overlay icon backgrounds (kept visible, not removed: `Expand`/`Mute`/`Close` `black_alpha(115)` / hover `165`, `Play`/`Pause` pill `black_alpha(125)` / hover `175`, top scrim `black_alpha(105)`), and made overlay icons + top scrim appear only on hover (or dragging/resizing), linger `0.85 s`, fade out across `0.85..1.0 s`, and hide completely at `1.0 s` with zero idle repaints. Red scrubber and resize grip stay visible; AccessKit/keyboard interaction stays registered.
- **Gates & verification:** `cargo fmt --check` clean, `cargo clippy --locked --all-targets -- -D warnings` 0 warnings (`5.08s`), `cargo test --locked` **`231 passed; 0 failed`** (`2.90s`, +1 `mini_player_overlay_icons_show_on_hover_and_hide_after_one_second`), `cargo build --release --locked` passed (`5m 02s`). Automated hover screenshot run was canceled; **user manually verified working on Windows (2026-12-21)**. Unpushed; awaiting approval before committing/pushing.

**VERDICT: PASS** (automated gates 231/231, fresh release EXE, and user manual check passed; unpushed).

## Edge-docked CD audio-only mini-player, mode icons, `#FF0033` seekbar & morph handoff (2026-12-21)

- **Base HEAD:** `e19f3d8` (`main`, uncommitted working-tree edits from this pass).
- **Staged Windows release EXE:** [dist/windows-fp45a1-audio-miniplayer/yt-rs.exe](dist/windows-fp45a1-audio-miniplayer/yt-rs.exe) (`17,567,232` B, SHA-256 `941D2F4007F1C8A3EB84B0BC0911507815D87F31B368CAF2588DDF611DABD2E6`), pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Changed files (8):** `src/ui/{design,timeline,pages,mod}.rs`, `src/thumbs.rs`, `src/app/{state,desktop,runner}.rs`.
- **Summary:** Seekbars everywhere set to `#FF0033` (`SEEKBAR_COLOR`, leaving global accent unchanged); `Audio-Only` headphones icon added left of `Mute` on video mini-player; new wall-attached rotating-CD `audio_mini_player_window` (`Right` wall `[CD][metadata]`, `Left` wall `[metadata][CD]`, Play/Pause on CD hover, fluid popover with `Expand` / `Video` / `Mute` / `Close` and 1 s linger); bidirectional Watch ↔ mini-player morphs (`ExitMorph` + `I`-key `MorphSeed` + audio mini-player return morph).
- **Gates:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings (`6.67s`); `cargo test --locked` **`234 passed; 0 failed`** (`2.71s`); `cargo build --release --locked` passed (`2m 54s`).
- **User manual verification (2026-12-21):** Automated live runtime testing was skipped per user request; user manually tested `dist/windows-fp45a1-audio-miniplayer/yt-rs.exe` on Windows and marked it **PASS**. Uncommitted/unpushed; awaiting approval before commit/push.

**VERDICT: PASS** (automated gates 234/234, fresh release EXE, and user manual verification passed; uncommitted).

## FP4.5C handoff — synchronized shared-element morphs & pill-less audio popup (2026-12-21)

- **Base HEAD:** `2cfa6d4ba8b2a09909de22263ec46bb608b77eb0` (clean at preflight; uncommitted edits in 8 files, unpushed pending user approval).
- **Staged Windows release EXE:** [dist/windows-fp45c-morph-sync/yt-rs.exe](dist/windows-fp45c-morph-sync/yt-rs.exe) (`17,608,192` B, SHA-256 `C7E26ED903979DB9E753D32B801ACBD2712721B4A763960CF2A50ABAB2F8B8D7`), pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Changed files (8):** `src/ui/{design,components,pages,mod}.rs`, `src/app/{state,actions,desktop,runner}.rs`.
- **Specifications:** Smoothstep `t = u * u * (3 - 2 * u)` on one shared clock: Card → Watch `280 ms`, Watch → original card `260 ms`, Watch ↔ video/audio mini-player `280 ms`, destination controls fade final `80 ms` (`200..280 ms`), newly opened video thumbnail → first-frame crossfade `100 ms`, reduced-motion `0 ms`. Zero hardcoded destination rects (`video_mini_card_rect` / `audio_mini_card_rect` + live `visible-card-rects`); single transitioning media surface; mid-flight `I` interruption continuity; outer pill container removed from `audio-mini-popover`.
- **Compilation & checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings (`6.56s`); `cargo test --locked` **`234 passed; 0 failed`** (`2.82s`); `cargo build --release --locked` passed (`4m 05s`).
- **Pending manual verification:** Live Windows visual verification was **NOT executed** (per user instruction). Verify sync on Watch ↔ video/audio mini-player, Card → Watch + 100 ms first-frame crossfade, Watch → visible card Back return (and instant cut when scrolled away), rapid `I` interrupts, resized/relocated mini-players, reduced-motion mode, and pill-less audio popup icons. Await approval before pushing; do not start FP4.5D.

**VERDICT: PASS** (build/lint/unit-test gates passed; live runtime/visual verification **PENDING** user manual testing).

## FP4.5D.1 handoff — Watch player controls polish (2026-12-22)

- **Base HEAD:** `9314ca968d210f2e34c5b52e28767ad02230f60b` (clean working tree before edits; uncommitted/unpushed pending approval).
- **Staged Windows release EXE:** [dist/windows-fp45d1-watch-controls/yt-rs.exe](dist/windows-fp45d1-watch-controls/yt-rs.exe) (`16,998,912` B, SHA-256 `48A0039E5CB1348644DDDE9ADE8F878CC888EB7D471D5CA3DC7962DD9A39C04E`), pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Changed files (7):** `src/ui/{controls,timeline,helpers,icons,pages,mod}.rs`, `src/app/tests.rs`.
- **Summary:** Unified `watch_overlay_controls` across normal & fullscreen Watch (`38 px` buttons, `~12%` white Play/Pause, hover-expandable rounded volume slider `180/140 ms`, `#FF0033` timeline `4/6 px` + `12/14 px` handle, top-left background-less actual decoded quality/FPS badge, `2,000 ms` auto-hide / `160 ms` fade, direct `Stop`/`Prev`/`Next`/`Miniplayer` removed from Watch bar only with `I` and handlers preserved); scrollable `Chapters` popup (text+timestamp only — no existing preview pipeline) and `~83%` opacity `12 px` rounded `Playback settings` gear menu with `Stats for Nerds` toggle, dedicated `SponsorBlock` submenu, and all existing advanced options.
- **Limitations:** No per-chapter preview thumbnails (`Chapter` lacks preview URLs; no new extractor added); no `backdrop-filter: blur` shader in Glow.
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings (`2.76s`); `cargo test --locked` **`234 passed; 0 failed`** (`2.47s`); `cargo build --release --locked` passed (`3m 03s`).
- **User manual verification (2026-12-22):** Automated live runtime checks were skipped per user instruction; user manually tested `dist/windows-fp45d1-watch-controls/yt-rs.exe` on Windows and marked it **PASS**. Do not start FP4.5D.2 or push before approval.

**VERDICT: PASS** (build/lint/unit-test gates, fresh release EXE, and user manual verification passed; uncommitted/unpushed).

## FP4.5D.2 handoff — Watch page redesign & two FP4.5D.1 corrections (2026-12-22)

- **Base HEAD:** `d166276a2655bc155a9bb336a46e3affad083e09` (clean working tree at preflight; uncommitted/unpushed pending approval).
- **Staged Windows release EXE:** [dist/windows-fp45d2-watch-page/yt-rs.exe](dist/windows-fp45d2-watch-page/yt-rs.exe) (`16,885,248` B, SHA-256 `3503B970BBB97949929A3447E7B51E27FCBA5BF5D3C948CB85B4FE1822A8354A`), pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Changed files (6):** `src/ui/{design,components,controls,discovery,pages,mod}.rs`.
- **Summary:**
  - **Correction A:** Actual decoded quality/FPS badge moved to top-right (`18 px` right, `16 px` top, `Align2::RIGHT_TOP`), background-free.
  - **Correction B:** Settings menu background set to near-black `RGBA(8, 8, 8, 212)`; normal Watch mode compacted to `260 px` target width with tighter `30 px` rows and label/value ellipsis clamping; fullscreen retains `324 px` / `36 px` rows, `12 px` radius, `150 ms` entrance, scrollable body, and all options/submenus.
  - **Watch page redesign:** Responsive 2-column grid (`24 px` gap wide, `Up next` below comments under `1000 px`), `20–25 px` bold title + DeArrow + hashtags, `40 px` channel avatar (with initials fallback) + verified + subs + high-contrast `Subscribe (Local)` button (`37 px` / `9 px`), flush-right engagement cluster with split Like/Dislike pill (Google Account when signed in; read-only counts when signed out), rounded `Share`/`Save`/`••• More` popovers preserving local-library vs Google-account separation, `12 px` animated expandable description (`220 ms`/`180 ms`), collapsible `10 px` transcript card, redesigned comments with `34/29 px` avatars + initials + badges + `180 ms` reply thread border + sort `ComboBox`, and horizontal `Up next` recommendation cards (`7 px` thumbnail radius, `140 ms` hover). Respects Light, Dark, Black, System themes, and reduced motion.
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings (`5.56s`); `cargo test --locked` **`235 passed; 0 failed`** (`2.85s`); `cargo build --release --locked` passed (`5m 25s`).
- **Limitations:** No CSS `backdrop-filter: blur` shader in Glow; description expand caches collapsed/full heights on first pass per width bucket.
- **Pending manual tests:**
  1. Top-right quality badge alignment (`1080p60`/`2160p60`/`Audio`, no bg, hides when idle).
  2. Settings menu width/padding in normal Watch (`~260 px`, zero label/value overlap) vs fullscreen (`~324 px`), near-black ~83% opacity background, scrolling & all submenus.
  3. Watch layout resizing across wide (`>= 1190 px`), mid (`1000–1190 px`), narrow (`< 1000 px` — `Up next` moves below comments), and Theater toggle.
  4. Channel row (`40 px` avatar/initials fallback, verified, subs, `Subscribe (Local)`), Like/Dislike split pill (signed in & signed out), and `Share` / `Save` / `••• More` popovers (local vs Google Account sections, Escape/outside click).
  5. Description expand/collapse (`220 ms` / `180 ms`, clickable timestamps/links), Transcript collapse/search/follow/copy/seek, Comments sort/badges/`Read more`/threaded replies/`Load more comments`.
  6. `Up next` card hover (`140 ms`), thumbnail radius (`7 px`), right-click menu, click morph into Watch.
  7. Light, Dark, Black, and System themes + Reduced Motion toggle.
  8. Quick sanity check that FP4.5D.1 controls, mini-players, PiP, and Audio-only/Video switching still work unchanged.

**VERDICT: PASS** (build/lint/unit-test gates and fresh Windows release EXE passed; live runtime/visual verification **PENDING** user manual testing; uncommitted/unpushed).

## Watch-page video aspect-ratio lock handoff (2026-12-22)

- **Base / commit (`Divytech/yt-rs2`, `main`):** Base `9bb3b1637127259cc23ec809da280e13b8cae4de` → fix commit `6cc0b32afd229b507e6e28c8a391d8c3163b2c79`.
- **Changed files (2 code + 2 docs):** `src/ui/pages.rs` (`watch_stage_height` helper + `watch_page` stage height calculation), `src/ui/mod.rs` (`watch_stage_height_locks_aspect_without_letterboxing`), `PROGRESS.md`, `HANDOFF.md`.
- **Untouched by strict scope:** Mini-players (`mini_player_window`, `audio_mini_player_window`), fullscreen Watch, `video_viewport`, `fit_aspect`, playback, controls, and other pages.
- **Windows CI (`50988352012`, `https://github.com/Divytech/yt-rs2/actions/runs/50988352012`):** Audit + fmt + check + clippy + `cargo test --locked` (**236 passed; 0 failed**, 9.90s) + `cargo build --release --locked` (2m 19s) + CLI smoke checks passed. Artifact: `yt-rs-windows-x64-ci-unsigned.zip` (ID `17518092138`, SHA-256 `550820c32cef1ca414af05037afdc6c66ae4cebc9b03683811f79020dd876f212`).
- **User manual verification (2026-12-22):** User manually tested on Windows and marked it **PASS**.

**VERDICT: PASS** (code, Windows CI run `50988352012` with 236/236 tests, and user manual verification passed).

## Watch-page action icons & Share fixes handoff (2026-12-22)

- **Commits (`Divytech/yt-rs2`, `main`):** Base `1dd6d43cfc1381ede6369780adfdc558f2189a03` → `e4b66a71` → `dc083646` → `03654400` → `4322934f` → final green `e50259b9135f20556be8bdb9885e921e1f99e1d2`.
- **Changed files (4 code + 2 docs):** `src/ui/pages.rs`, `src/app/actions.rs`, `src/platform/mod.rs`, `src/platform/win_shell.rs`, `PROGRESS.md`, `HANDOFF.md`.
- **Untouched by strict scope:** `Cargo.toml`/`Cargo.lock`, mini-players, fullscreen Watch, player controls, other pages. (Restored stale `select_stream_quality` → `load_stream_quality` at `src/app/actions.rs:600` to fix CI compilation.)
- **Summary:** Replaced Watch-page Like, Dislike, Share, and Save labels with crisp `18×18` procedural vector icons (filled when liked/disliked/saved, outlined when inactive, `37×37` icon-only Share/Save, snug icon+count for Like/Dislike). Fixed all 3 Share popover actions on Windows via native Win32 `write_clipboard_text` (`CF_UNICODETEXT`) and `open_url_in_browser` (`ShellExecuteW`, HTTP/HTTPS validated) because `eframe` omits `clipboard`/`links`.
- **Windows CI (`51016671986`, `https://github.com/Divytech/yt-rs2/actions/runs/51016671986`):** Audit + fmt + check + clippy + `cargo test --locked` (**239 passed; 0 failed**, 10.32s) + `cargo build --release --locked` (3m 38s). Artifact: `yt-rs-windows-x64-ci-unsigned.zip` (ID `17530275782`, SHA-256 `a852faa457980a45eee82d56acae70955af88db33e9d4cfdb7ea755d53bac623`).
- **User manual verification (2026-12-22):** User manually tested on Windows and marked it **PASS** (icon states, compact Share/Save layout, and all 3 Share options).

**VERDICT: PASS** (code, Windows CI run `51016671986` with 239/239 tests, and user manual verification passed).

## FP4.5D.3 handoff — Home & Search page redesign (2026-12-22)

- **Base / commit (`Divytech/yt-rs2`, `main`):** Base `581833de51930778aec08eba8c31b0a9424254bc` → final green `610e4bc8d8fb78d3eeefd6c051211db1a5345a16` (via `1a09f24e`, `e703ad31`, `435cd6d7`, `e30a96d3`, `f5021639`).
- **Changed files (4 code + 2 docs):** `src/ui/design.rs`, `src/ui/components.rs`, `src/ui/pages.rs`, `src/ui/discovery.rs`, `PROGRESS.md`, `HANDOFF.md`.
- **Untouched by strict scope:** Watch page & controls (`src/ui/controls.rs`), mini-player/PiP, sidebar/navigation/global search bar, `remote_page`/other discovery & library pages, `src/api/`, `src/storage/`, `src/auth/`, `src/mpv/`, `Cargo.toml`/`Cargo.lock`.
- **Windows CI (`51038309664`, `https://github.com/Divytech/yt-rs2/actions/runs/51038309664`):** Both `Dependency & License Policy Audit` and `Build, Lint & Test (Windows x64)` **success** — fmt, check, clippy (`-D warnings`), `cargo test --locked` (**`243 passed; 0 failed`**, `11.10s`), `cargo build --release --locked` passed.
- **Artifact:** `yt-rs-windows-x64-ci-unsigned.zip` (Artifact ID `17537874716`, `7,152,883` bytes, SHA-256 `29a127c096c847c9e2160a7b08b4bad44457ed9786a4fc7af3c86682f83cf2a6`, download: `https://github.com/Divytech/yt-rs2/actions/runs/51038309664/artifacts/17537874716`). Stage `yt-rs.exe` beside the pinned `libmpv-2.dll`.
- **Limitations:** `VideoCard` lacks `channel_avatar` URL and `description` snippet fields (API/backend changes prohibited), so cards use zero-network initials avatars and omit description snippets; no CSS blur shader in Glow (`RGBA(8, 8, 8, 212)` solid translucent fill).
- **Follow-up commit (`20fc8e1c06573ea974540297d1488063841df6ea`, CI `51043268361`):** Added `VideoCard::channel_avatar` + `browse_parse.rs` avatar extraction, circular `ThumbCache` avatars with initials fallback, clickable avatar/channel name opening `RemoteTarget::Channel` without opening Watch, and header `Icon::Refresh` before the search bar (removing the text `Refresh` button from `browse_controls`). Passed fmt, check, clippy (`-D warnings`), `cargo test --locked` (**`245 passed; 0 failed`**, `10.02s`), and `cargo build --release --locked`. Artifact: `yt-rs-windows-x64-ci-unsigned.zip` (ID `17540124772`, `7,155,240` bytes, SHA-256 `89fa282e4812e608979754093e2572ad8a09b112fef2ca4eebd29251ae21f8c6`).
- **User manual verification (2026-12-22):** User manually tested on Windows and marked FP4.5D.3 and the follow-up **PASS** (avatars, clickable channels, header refresh icon).

**VERDICT: PASS** (code, Windows CI runs `51038309664` & `51043268361`, artifact uploads, and user manual verification passed).

## FP4.5D.4 handoff — Navigation shell redesign (2026-12-22)

- **Commits (`Divytech/yt-rs2`, `main`):** Base `217965599bbc0712077f41f80c237add14587cbc` → `26f387f2` (base64 bridge fix + `cargo fmt`) → `d1b58b10` (const colors, `TextEdit::frame(egui::Frame::NONE)`, `Pos2` import) → `009d0ee5` (`.clamp(...)` popup bounds) → final green **`cf785f35a20c144738a7479ad9de3ee4186eb419`** (user removed unused `Icon::Star` for `clippy::dead_code`).
- **Changed files (3 code + 2 docs):** `src/ui/design.rs`, `src/ui/icons.rs`, `src/ui/shell.rs`, `PROGRESS.md`, `HANDOFF.md`.
- **Untouched by strict scope:** Home, Search, Watch, player controls, mini-players, PiP, morphs, other discovery/library views, `src/app/*`, `src/api/*`, `src/auth/*`, `src/storage/*`, `src/mpv/*`, `Cargo.toml`/`Cargo.lock`, `.github/workflows/*`.
- **Key highlights:** `60 px` header (`104 px` compact at `<= 620 px`), centered pill-shaped search input (`38 px` height, `19 px` radius = half height), `190 px` / `56 px` `220 ms` animated sidebar with `3 px` `#FF0033` left accent strip and narrow-window auto-collapse (`<= 850 px`), `36 px` circular account avatar with near-black `RGBA(8, 8, 8, 240)` `12 px` / `150 ms` popup preserving all account/profile/toggle options, and anchored near-black suggestions popup with recent searches (suppressed in private mode) and keyboard navigation. Respects Light/Dark/Black themes, DPI scaling, and reduced motion.
- **Limitations:** No avatar URL in `ProfileSummary`/`Session` (uses initials / `Icon::User` / `Icon::Private` fallback); no CSS `backdrop-filter: blur` shader in Glow (`RGBA(8, 8, 8, 240)` translucent fill).
- **Windows CI (`51074710549`, `https://github.com/Divytech/yt-rs2/actions/runs/51074710549`):** Both `Dependency & License Policy Audit` (`157704030610`) and `Build, Lint & Test (Windows x64)` (`157704031597`) **success** — `Verify formatting`, `Check all targets (--locked)`, `Clippy (-D warnings)`, `Unit & integration tests (--locked)`, `Build release binary (--locked)`, `Smoke-test standalone release CLI`, and `Upload unsigned CI binary` all passed.
- **Artifact:** `yt-rs-windows-x64-ci-unsigned.zip` (Artifact ID `17552059956`, `7,157,824` bytes, SHA-256 `93db2fa2bcfd77c111c9cd72587adb95ac3fc9d8f3c9d7eea79fc28f0f676e9e`, `https://github.com/Divytech/yt-rs2/actions/runs/51074710549/artifacts/17552059956`). Extract `yt-rs.exe` beside the pinned `libmpv-2.dll`.
- **User manual verification (2026-12-22):** User manually tested on Windows and marked FP4.5D.4 **PASS**.

**VERDICT: PASS** (Windows CI run `51074710549` green including fmt, check, Clippy, tests, release build, CLI smoke test, and artifact upload; user manual verification **PASS**).

## FP4.5D.5 handoff — Channel page redesign (2026-12-22)

- **Base HEAD (`Divytech/yt-rs2`, `main`):** `4d235a8f5d8b028fec6791ec0b4528f461def4a1` (clean at preflight; uncommitted/unpushed edits in 4 code files + docs pending approval).
- **Reference:** `yt-rs-channel-page-reference.html` used strictly as a frontend visual/interaction reference — no JS, sample data, tabs, posts, poll data or actions were ported.
- **Changed files (4 code + 3 docs):** `src/ui/design.rs` (+42 token lines), `src/ui/discovery.rs` (channel branch + channel page + tests, +~2,500 lines), `src/ui/components.rs` (visibility-only change: `draw_duration_badge_styled` → `pub(super)`), `src/api/mod.rs` (test-only `#[cfg(test)] pub use discovery::ChannelTab`), `PROGRESS.md`, `HANDOFF.md`, `KNOWN_ISSUES.md`.
- **Untouched by strict scope:** remote/local playlist pages (`remote_page` playlist branch, `queue_page`, `browse_controls` verified identical), Watch/controls, mini-players, PiP, morphs, Home, Search, shell, playback/MPV/ABR/networking, `src/app/*`, `src/auth/*`, `src/storage/*`, `Cargo.toml`/`Cargo.lock`, `.github/workflows/*`. No FP4.5D.6 work.
- **Key highlights:** compact rounded banner `clamp(86, 13vw, 152px)` r12 (none when backend returns none), 80/68/54px circular avatar with initials fallback, `clamp(24, 2.1vw, 30)px` title + verified badge, handle/stat meta, separate local (37px) and Google-account (near-black `RGBA(8, 8, 8, 240)` 150ms anchored menu) subscription actions, About dialog (r13 modal, real description/links/details), backend-only tabs with animated 3px `#FF0033` underline, 180ms expandable channel search running the existing `SearchChannel` action, existing Home card grid, and 680px community post column with returned poll bars, images, metadata and attached videos. Themes, DPI, reduced motion and AccessKit labels respected; all popovers Escape/outside-click closable.
- **Limitations:** poll bars render only from returned percentage strings (text-only otherwise, never invented); channel search hidden without backend `channel_search_params`; no Glow blur shader (solid translucent fills); `Open in Browser` keeps the inherited `ctx.open_url` path; channels without parsed tabs show no tab bar (honest fallback).
- **Cloud verification (Linux sandbox, exact results):** `cargo fmt --check` clean (`0.95s`); `cargo check --locked --all-targets` 0 warnings; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings (`1.82s` warm); `cargo test --locked` **`257 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`5.61s`); `cargo build --release --locked` passed (`8m 04s`; Linux x64 binary `19,550,576` B). Windows runtime verification was **not** performed from Linux; run the existing Windows CI workflow only after push approval, then stage the artifact beside the pinned `libmpv-2.dll`.
- **Windows manual-verification checklist:**
  1. Open a channel (avatar click on Home/Search cards): banner height/radius at several window widths; no banner for channels without one; initials avatar when artwork is missing.
  2. Channel head: title size, `✓` verified badge, handle/subscribers/video count, one-line description preview + `More`.
  3. Subscribe (Local) toggles subscription state; signed-out shows no Google account button; signed-in opens the near-black menu and Subscribe/Unsubscribe (Account) work.
  4. `More` opens the About dialog (description, links, joined/videos/views/country), Escape/backdrop/X close it.
  5. Tabs: only backend tabs appear; selected tab has the 3px red underline; switching tabs loads content and moves the underline.
  6. Channel search: toggle expands the pill (180ms), typing + Enter or the arrow button searches within the channel.
  7. Community tab: post cards with author/avatar/time, text, images, poll bars matching returned percentages + total votes, attached video opens the player, likes row.
  8. Open a remote playlist from the channel page: legacy playlist layout and behaviour unchanged.
  9. Themes (Light/Dark/Black/System), reduced-motion toggle, and window resize across the 620/850px breakpoints.

**VERDICT: PASS** (code, fmt, locked Clippy, 257/257 tests, Linux release build; live Windows visual/runtime verification **PENDING** user manual testing; uncommitted/unpushed; do not start FP4.5D.6 or push before approval).

### FP4.5D.5 local Windows release build & staged EXE (2026-12-22)
- **Base HEAD:** `4d235a8f5d8b028fec6791ec0b4528f461def4a1` (compiled existing uncommitted FP4.5D.5 edits; zero source changes made).
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`19.26s`); `cargo test --locked` **`258 passed; 0 failed; 0 ignored`** (`2.64s`); `cargo build --release --locked` passed (`3m 35s`); `--version` smoke printed `yt-rs 0.1.0 (alpha, commit d633aefe9427, release, x86_64-pc-windows-msvc)` (cached `build.rs` commit metadata).
- **Staged EXE:** [dist/windows-fp45d5-channel-page/yt-rs.exe](dist/windows-fp45d5-channel-page/yt-rs.exe) (`17,042,944` B, SHA-256 `AFAB14E9BF42184AAC1001D7B63F4A184E7CC8FADDFF57A2B43D72E76195D74F`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Pending manual verification:** Live UI testing of the checklist above is **PENDING** your run of the staged EXE. Do not push or start FP4.5D.6 before approval.

**VERDICT: PASS** (local Windows gates, `--version` smoke, and staged release EXE passed; manual testing **PENDING**).

### FP4.5D.5 selective channel-page fixes & staged EXE (2026-12-22)
- **Changed files (5 code files on top of FP4.5D.5):** `src/api/models.rs` (+3 fields on `ChannelAbout`), `src/api/discovery.rs` (`chipBarViewModel` Latest/Popular/Oldest parsing, soft `aboutChannelViewModel` continuation fetch, redirect link unwrapping, `http://www.youtube.com/` → `https://`, `CHECK_CIRCLE_FILLED` verified fallback, +1 test), `src/app/discovery.rs` (+8 lines keeping `about`/`topic_chips` across sort reloads), `src/ui/components.rs` (`pub(super) fn home_grid_inline` for unified scroll without touching `home_grid_scrolled`), `src/ui/discovery.rs` (padded compact **More info** About dialog, single unified outer `ScrollArea`, `egui::Id::unique` popup IDs, styled sort chips, scroll-based infinite auto-load removing `"Load More"`, clean `"No shorts"`/`"No posts"`/`"No videos"` empty states, +1 test).
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`4.58s`); `cargo test --locked` **`260 passed; 0 failed; 0 ignored`** (`2.60s`); `cargo build --release --locked` passed (`3m 26s`); `--version` smoke passed.
- **Staged EXE:** [dist/windows-fp45d5-channel-page-fix/yt-rs.exe](dist/windows-fp45d5-channel-page-fix/yt-rs.exe) (`17,077,248` B, SHA-256 `3D5B585E1D9D5EC6F650E593192BB64F794EE0FD01AF706582C03A05141DBFC6`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Manual checks:**
  1. Open a channel (e.g. `@tmkocmoviesofficial`) → click `More`: verify clean margins/dividers, full description, clickable external links, and dynamic `More info` rows (`Phone verified`, clickable `www.youtube.com/@...`, country, joined date, subscribers, video count, total views).
  2. Scroll down: verify banner, avatar, title, tabs, and sort chips scroll smoothly together with videos/posts.
  3. Check `Latest` / `Popular` / `Oldest` chips directly under the tab bar; switch sorts and verify the header & `More` dialog stay populated.
  4. Verify no `"Load More"` button appears on the channel page and scrolling to the bottom automatically loads more videos/posts.
  5. Open an empty tab (e.g., Shorts or Posts with no items) and verify concise `"No shorts"` / `"No posts"` copy (no `"YouTube returned ..."`).

**VERDICT: PASS** (local Windows gates, `--version` smoke, and staged release EXE passed; manual testing **PENDING**).

### FP4.5D.5 channel-page fix pass 2 & staged EXE (2026-12-22)
- **Changed files (3):** `src/ui/components.rs` (`show_avatar: bool` on `paint_home_card` + `skeleton_home_inline`), `src/ui/discovery.rs` (`draw_card_action_menu` wired into `channel_page`, inline skeleton during tab loading, +1 test), `src/app/discovery.rs` (preserve channel head & optimistic tab selection on same-channel tab switches; keep header/chips steady with skeleton reload on sort-chip switches).
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`5.21s`); `cargo test --locked` **`261 passed; 0 failed; 0 ignored`** (`2.59s`); `cargo build --release --locked` passed (`4m 46s`); `--version` smoke passed.
- **Staged EXE:** [dist/windows-fp45d5-channel-page-fix2/yt-rs.exe](dist/windows-fp45d5-channel-page-fix2/yt-rs.exe) (`17,100,288` B, SHA-256 `B09D189C96EC145A242DBAAAA1C1558A39E2585A7A4D2D12AF98BFD7CC6569C0`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Manual checks:**
  1. Channel video cards show clean `[title]` + `[•••]` + views/age with **no** `1`/`2`/`4` avatar circles.
  2. Clicking `•••` (or right-clicking) on any channel card opens the near-black action menu (`Play Next`, `Add to Queue`, `Watch Later`, etc.).
  3. Switching between `Home` / `Videos` / `Shorts` / `Live` / `Posts` and `Latest` / `Popular` / `Oldest` keeps the banner, avatar, title, and tab bar intact and shows shimmering skeleton cards only inside the tab grid.

**VERDICT: PASS** (local Windows gates, `--version` smoke, and staged release EXE passed; manual testing **PENDING**).

### FP4.5D.5 channel-page fix pass 3 & staged EXE (2026-12-22)
- **Changed files (3):** `src/app/runner.rs` (stable `route-fade` key across same-channel tab switches eliminating the `150 ms` blink), `src/ui/components.rs` (`pub(super)` shimmer helpers + `rows` parameter on `skeleton_home_inline`), `src/ui/discovery.rs` (`channel_head_skeleton` on initial channel load, 2 skeleton rows on tab switch, 1 skeleton row on video infinite scroll, extended test).
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`3.28s`); `cargo test --locked` **`261 passed; 0 failed; 0 ignored`** (`2.51s`); `cargo build --release --locked` passed (`3m 38s`); `--version` smoke passed.
- **Staged EXE:** [dist/windows-fp45d5-channel-page-fix3/yt-rs.exe](dist/windows-fp45d5-channel-page-fix3/yt-rs.exe) (`17,111,040` B, SHA-256 `0E0A082CAAB0B0F1E6EB1C2A74FCA0C4A1914DECD920A5F4D69238190B4C062E`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **User manual verification (2026-12-22):** User manually tested [dist/windows-fp45d5-channel-page-fix3/yt-rs.exe](dist/windows-fp45d5-channel-page-fix3/yt-rs.exe) on Windows and marked FP4.5D.5 (including all selective channel-page fixes) **PASS**. Uncommitted/unpushed pending approval.

**VERDICT: PASS** (local Windows gates, `--version` smoke, staged release EXE, and user manual verification passed).

### FP4.5D.6 local playlists build/test fixes & staged EXE (2026-12-23)
- **Base HEAD:** `a0183fdcab302ae6a356db6d3bb2d7927a4cad1c` (`fix(test): use PlatformCapabilities::detect() in playlist_tests`). Uncommitted/unpushed pending approval.
- **Changed file (1):** `src/ui/library_views.rs` (+17/-5):
  - Added `+ std::fmt::Debug` to `draw_playlist_icon_btn`'s `id_salt` (`egui 0.37.0` `AsIdSalt`).
  - Fixed `unused_assignments` on `submit_label` in `draw_playlist_dialog`.
  - Added `#[allow(clippy::too_many_arguments)]` on `draw_playlist_btn`, `draw_playlist_icon_btn`, and `draw_playlist_cover`.
  - Fixed `f32` precision check in `playlist_layout_tokens_and_responsive_helpers_match_spec` (`playlist_summary_width(920.0)` ≈ `248.4` within `0.01`).
  - Fixed `playlist_grid_renders_menu_with_rgba_8_8_8_240_and_gates_delete_behind_confirm` by running a hidden first-frame `egui::Area` sizing pass for both the menu and Delete dialog and clearing `textures_delta` immediately after every `ctx.run_ui(...)`.
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`7.71s`); `cargo test --locked` **`264 passed; 0 failed; 0 ignored`** (`2.66s`); `cargo build --release --locked` passed (`4m 27s`); `--version` smoke printed `yt-rs 0.1.0 (alpha, commit d633aefe9427, release, x86_64-pc-windows-msvc)` (cached `build.rs` metadata).
- **Staged EXE:** [dist/windows-fp45d6-local-playlists/yt-rs.exe](dist/windows-fp45d6-local-playlists/yt-rs.exe) (`17,274,880` B, SHA-256 `F8DE96DE844E8C62C0C687CE5100080C2AB0855AF22F9E5481A2A7FEF547EF98`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **User manual verification (2026-12-23):** User manually tested [dist/windows-fp45d6-local-playlists/yt-rs.exe](dist/windows-fp45d6-local-playlists/yt-rs.exe) on Windows and marked FP4.5D.6 local playlists **PASS**. Priority follow-up logged in [KNOWN_ISSUES.md](KNOWN_ISSUES.md) (`WIN-FP4.5D6-001`): `Add to playlist` from the `•••` (3-dot) menu is not working. Uncommitted/unpushed pending approval.

**VERDICT: PASS** (local Windows gates, `--version` smoke, staged release EXE, and user manual verification passed; priority bug `WIN-FP4.5D6-001` logged for follow-up).

## FP4.5D.6 Part B handoff — Online playlist detail redesign (2026-12-23)

- **Commit (`Divytech/yt-rs2`, `main`):** `c3ff285d2884c36fe5e78b8f8360df8b71410efb` (base Part A: `9c73198b44c0517da05bc147100b06b1c9ce021f`; supersedes `9c1f9196` and `79ebcfa9`).
- **Changed code file (1):** `src/ui/discovery.rs` (`RemoteTarget::Playlist` branch in `remote_page` → `remote_playlist_page` + private helpers, 2 new tests replacing `fp45d5_playlist_page_keeps_legacy_layout`).
- **Untouched by strict scope:** `channel_page`, Part A local playlists (`src/ui/library_views.rs`, `src/storage/*`), `src/ui/design.rs`, `src/api/*`, `src/app/*`, Search, queue UI, playback behavior. Automatic pagination deferred to D.6B. Part C **not started**. Unrelated priority bug `WIN-FP4.5D6-001` remains open.
- **Windows CI (`51298716432`):** **ALL GREEN** — `Dependency & License Policy Audit` success; `Verify formatting` passed; `Check all targets (--locked)` passed; `Clippy (-D warnings)` 0 warnings; `cargo test --locked` **`265 passed; 0 failed; 0 ignored`** (`10.91s`, including both `fp45d6b_` tests); release `--version` smoke `yt-rs 0.1.0 (alpha, commit c3ff285d2884, release, x86_64-pc-windows-msvc)`.
- **CI artifact:** `yt-rs-windows-x64-ci-unsigned.zip` (ID `17647973020`, `7,315,691` bytes, SHA-256 `e720ba1ea4eb138acf577a7347e6b17310af902af7b4916078a24d524c2d33c0`, `https://github.com/Divytech/yt-rs2/actions/runs/51298716432/artifacts/17647973020`).
- **Windows manual-verification checklist (stage `yt-rs.exe` next to pinned `libmpv-2.dll`):**
  1. Wide (`>= 850px`): confirm summary panel width stays within `238–300px` with an independently scrollable video list; resize across `< 850px` and `< 620px` to verify single-scroll responsive stacking.
  2. Thumbnails & rows: verify `112×63px` rounded thumbnails (`80×45px` narrow), duration/`LIVE` badge, 1-based read-only indices, 2-line title / 1-line metadata truncation, and clicking cover or title plays from that item.
  3. Metadata honesty: confirm only real title, owner (`page.byline`), privacy (`page.privacy`), and video count (`+` when more pages exist) render, with missing fields omitted cleanly.
  4. Actions: verify `Play all`, `Shuffle`, `Add to queue`, `Save locally`, and `Open in browser` work from both the summary panel and its `•••` menu.
  5. Unavailable rows & pagination: verify unavailable videos show `Unavailable` status with play disabled, and manual `Load More` loads additional items cleanly.
  6. Menus & themes: verify summary and row `•••` menus use `RGBA(8, 8, 8, 240)` with `150ms` entrance animation, Escape/outside-click close, screen clamping, reduced-motion instant reveal, and clean contrast across Light/Dark/Black themes.

**VERDICT: PASS** (Windows CI run `51298716432` green, 265/265 tests, artifact uploaded; interactive Windows manual testing **PENDING**).

## FP4.5D.6 Parts C & D handoff — Channel playlist cards and playback queue redesign (2026-12-23)

- **Commit (`Divytech/yt-rs2`, `main`):** `bba91272bbf6c9ccc2609f31e8766c30318fc57c` (base Part B: `c3ff285d2884c36fe5e78b8f8360df8b71410efb`; supersedes `5caa4244`, `0251b429`, `e4ade3c1`).
- **Changed code files (3):** `src/api/discovery.rs` (optional `DiscoveryLink` metadata parsing + 1 test), `src/api/mod.rs` (re-export `DiscoveryLink`), `src/ui/discovery.rs` (Part C `channel_playlist_grid` in `channel_page` + Part D `queue_page` redesign + 2 tests).
- **Untouched by strict scope:** Parts A & B designs (`src/ui/library_views.rs`, `remote_playlist_page`), channel banner/avatar/tabs/subscribe/community posts, Home/Search/Watch/mini-player/PiP/navigation, playback engine, and queue semantics (`src/app/library.rs`). Unrelated priority bug `WIN-FP4.5D6-001` remains open.
- **Windows CI (`51322424229`):** **ALL GREEN** — `Dependency & License Policy Audit` success; `cargo fmt --check` passed; `cargo check --locked --all-targets` passed; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings; `cargo test --locked` **`268 passed; 0 failed; 0 ignored`** (`11.37s`, all 3 new tests passed); release build `2m 50s`; `--version` smoke `yt-rs 0.1.0 (alpha, commit bba91272bbf6, release, x86_64-pc-windows-msvc)`.
- **CI artifact:** `yt-rs-windows-x64-ci-unsigned.zip` (ID `17658805810`, `7,370,901` bytes, SHA-256 `d4a184a0cc76656e0e8bd7fc5b06d8ee39fa87353b2d61b387535243db4b0377`, `https://github.com/Divytech/yt-rs2/actions/runs/51322424229/artifacts/17658805810`).
- **Windows manual-verification checklist (stage `yt-rs.exe` next to pinned `libmpv-2.dll`):**
  1. **Channel playlists (Part C):** open a channel's Playlists tab; confirm responsive 16:9 stacked thumbnail cards (`12px` card radius, `140ms` hover), real-only title/owner/video count (missing fields omitted cleanly), `•••` menu (`RGBA(8, 8, 8, 240)`, `150ms`), clicking a card opens the redesigned Part B online playlist page, and scrolling loads continuation pages cleanly.
  2. **Queue layout (Part D):** confirm horizontal rows with `112×63px` thumbnails (`96×54px` narrow `< 850px`), `80px` min desktop row height, `32×32px` icon buttons, `14px` 2-line title, `12px` metadata, and current item highlighted with subtle background + **3px `#FF0033` left indicator**.
  3. **Queue controls & reordering:** test drag-and-drop (and `Alt+Up`/`Alt+Down`), up/down buttons, removal, row `•••` menu, `Previous`/`Next`, `Shuffle`, `Repeat`, `Autoplay queue`, all 4 `Autoplay policy` options (`RGBA(8, 8, 8, 240)`, `150ms`), `Persist queue`, and restart restoration; verify the current video identity stays highlighted after reordering.
  4. **Clear confirmation & empty state:** click `Clear queue` and verify confirmation modal opens without clearing; test `Cancel`/Escape/`×`/backdrop close safely, then confirm clearing shows empty state and `Restore queue` when a saved queue exists.
  5. **Themes & motion:** verify contrast and transitions across Light/Dark/Black themes and reduced-motion mode.

**VERDICT: PASS** (Windows CI run `51322424229` green, 268/268 tests, artifact uploaded; interactive Windows manual testing **PENDING**).

### Playlist pagination (>100 videos), scroll-to-load, channel links & row-overlap rebuild (2026-12-23)
- **Base HEAD:** `1acb1f6e928de1dc961eecd11443fadd2addd1f8` (includes `139d702` row-overlap fix). Uncommitted/unpushed pending approval.
- **Changed files (2):**
  - `src/api/discovery.rs` (`+88/-3`): added `find_playlist_items_container(content)` so video parsing and `continuation_token()` stay scoped to `playlistVideoListRenderer` or the video `itemSectionRenderer` instead of letting a shallower sibling `sectionListRenderer` shelf continuation hijack paging after 100 videos; added regression test.
  - `src/ui/discovery.rs` (`+341/-53`): removed manual `Load More` button from `draw_remote_playlist_videos_pane`, added `maybe_auto_load_playlist_more` (`420px` threshold, `2.0s` per-token cooldown) for both wide and stacked scroll areas, made `card.channel` clickable when `card.channel_id` is present (`OpenRemote(RemoteTarget::Channel)` without triggering playback), updated `fp45d6b_online_playlist_summary_width_and_actions_match_spec`, and added `fp45d6b_online_playlist_channel_click_opens_channel_and_scrolls_to_load`.
- **Thumbnails overlap note:** Verified commit `139d702` (`ui.new_child` replacing `ui.scope_builder`) is included in this fresh EXE with zero remaining `scope_builder` cursor rewinds in either `draw_remote_playlist_row` or `draw_playlist_video_row` (the previously open `dist/windows-fp45d6-local-playlists/yt-rs.exe` predated `139d702`).
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings**; `cargo test --locked` **`270 passed; 0 failed; 0 ignored`** (`3.02s`); `cargo build --release --locked` passed (`7m 12s`); `--version` smoke passed (`EXIT=0`).
- **Staged EXE:** [dist/windows-fp45d6-playlist-fixes/yt-rs.exe](dist/windows-fp45d6-playlist-fixes/yt-rs.exe) (`17,552,384` B, SHA-256 `C1656144B14F2BB540FFB1A3C601F9C491E513BBD913674959DC4DE3B36F967A`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **User manual verification (2026-12-23):** User manually tested [dist/windows-fp45d6-playlist-fixes/yt-rs.exe](dist/windows-fp45d6-playlist-fixes/yt-rs.exe) on Windows and marked all 4 playlist fixes **PASS**. Uncommitted/unpushed pending approval.
- **Still open:** `WIN-FP4.5D6-001` (`Add to playlist` from 3-dot menu) was outside this pass and remains open.

**VERDICT: PASS** (local Windows gates, `--version` smoke, staged release EXE, and user manual verification passed).

## FP4.5D.6B.1 handoff — Backend support for correctly ordered mixed Search results (2026-12-23)

- **Base HEAD (`Divytech/yt-rs2`, `main`):** `48537e4d715ef67b9cdea39d88e30a91b9339d88` (verified present; working tree clean at preflight). Backend-only change; **stops before B.2** (Search UI mixed-row rendering + automatic pagination — not started, by instruction).
- **Changed files (11 code + 3 docs):** `src/api/discovery.rs` (`SearchEntry` enum, `BrowsePage.entries`, `collect_search_entries` document-order walk, `build_link` refactor, `parse_page_with_mode(..., is_search)` projection-based videos/links, search continuation fragment parsing), `src/api/browse_parse.rs` (`pub(super)` reuse of the existing video/lockup/thumbnail parsers), `src/api/mod.rs` (re-export), `src/app/discovery.rs` (`apply_search_page` ordered accumulation + dedup + caps, entries cleared on filter change), `src/app/state.rs` (offline `SearchCached` restores ordered entries), `src/backend.rs` (`SearchCached` carries entries; ordered-entries cache store/lookup; `lookup_search_cache_async`), `src/storage/disk_cache.rs` (`CachedSearch`, `store_search_entries_cache`/`load_search_entries_cache` with legacy-row fallback), `src/storage/worker.rs` + `src/storage/mod.rs` (new cache commands), `src/app/tests.rs` (8 fixtures migrated), plus `PROGRESS.md`/`HANDOFF.md`/`KNOWN_ISSUES.md`.
- **Design contract for B.2:** read `discovery.page.entries` (`Vec<SearchEntry>`) — it is the authoritative, exact-upstream-order list for the Search route; `search_cards` and `page.links` (≤100) are order-preserving projections kept only so the unchanged UI keeps working, and must not be used to rebuild mixed order.
- **Untouched by strict scope:** Search UI (`search_page`/filter strip/video grid/collapsed links list), automatic pagination, playback, playlists, queue, channel UI, Home, navigation, auth, `Cargo.toml`/`Cargo.lock`, CI.
- **Cloud verification (Linux sandbox, exact results):** `cargo fmt --check` clean; `cargo check --locked --all-targets` 0 warnings; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings; `cargo test --locked` **`274 passed; 0 failed`**; `cargo build --release --locked` passed (`8m 10.9s`); `--version` smoke `yt-rs 0.1.0 (alpha, commit 48537e4d715e, release, x86_64-unknown-linux-gnu)`; `git diff --check` clean. Windows compilation and live visual/runtime verification were **not** performed from this Linux sandbox.
- **Windows manual-verification checklist (optional at this stage — backend only):**
  1. Search any term with mixed results: the video grid and the collapsed "Channels & playlists" list render exactly as before (regression check, no visual change expected).
  2. Load More still pages; repeated items are not duplicated; pagination ends cleanly.
  3. Search filters (All/Videos/Channels/Playlists/Live) and topic chips still reset and reload results correctly.
  4. Offline: disconnect, search a previously cached public query — cached results (videos, and now playlists/channels in cache) render with the offline banner; Private Session still blocks cache store/restore and search history.
  5. Navigate away and back (snapshot restore): the same results, order, scroll position and filter are preserved.
- **FP4.5D.6B.2 remaining:** mixed-row Search UI rendering from `page.entries` and automatic pagination (sentinel within 420 logical px of list end, single request per route/query/filter+token, append-once, scroll preservation, stale-route cancellation, terminal/failure feedback, no Load More on affected routes) are **pending** and were not started.

**VERDICT: PASS** (code, fmt, locked Clippy, 274/274 tests, Linux release build, `--version` smoke, `git diff --check`; live Windows verification **PENDING**; FP4.5D.6B.2 not started; uncommitted/unpushed pending approval).

### FP4.5D.6B.1 local Windows release build & staged EXE (2026-12-23)
- **Base HEAD:** `48537e4d715ef67b9cdea39d88e30a91b9339d88` (compiled existing uncommitted working tree directly; zero source changes made).
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings**; `cargo test --locked` **`275 passed; 0 failed; 0 ignored`** (`2.63s`); `cargo build --release --locked` passed (`4m 35s`); `--version` smoke passed (`EXIT=0`, cached `build.rs` commit `d633aefe9427`).
- **Staged EXE:** [dist/windows-fp45d6b1-search-order/yt-rs.exe](dist/windows-fp45d6b1-search-order/yt-rs.exe) (`17,641,984` B, SHA-256 `D2E71319E1AED2EB0E458ADC658903E3D39235CBBB8F78BDD370D3A0B9AAE6B1`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Pending manual verification:** Live Windows runtime testing of the checklist above remains **PENDING**. Uncommitted/unpushed pending approval.

**VERDICT: PASS** (local Windows gates, `--version` smoke, and staged release EXE passed; manual testing **PENDING**).

### FP4.5D.6B.2 selective fixes — Search channel avatars & maximized layout (2026-12-23)
- **Base HEAD:** `0ff4fde308a38ced680d2b6da5f5dad36f9b1117`. Uncommitted/unpushed pending approval. Note: no screenshots were attached to the user's message.
- **Changed files (3):**
  - `src/api/discovery.rs` (`+47/-6`): added `channel_link_meta(renderer)` (parses `thumbnail.thumbnails`/`avatar.thumbnails` normalizing `//` → `https://`, plus `subscriberCountText` and `videoCountText`) for `channelRenderer`/`gridChannelRenderer` in both `collect_search_entries` and `collect_links`; added regression test.
  - `src/api/browse_parse.rs` (`+3`): added `decoratedAvatarViewModel` fallback for `videoRenderer` `channel_avatar`.
  - `src/ui/components.rs` (`+104/-83`): raised `SEARCH_MAX_WIDTH` (`1090 -> 1600`), desktop `thumb_w` cap (`340 -> 360`), and horizontally centered Search rows and skeletons on wide/maximized viewports with the scrollbar pinned right.
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`3.65s`); `cargo test --locked` **`280 passed; 0 failed; 0 ignored`** (`2.95s`); `cargo build --release --locked` passed (`5m 45s`); `--version` smoke passed (`EXIT=0`).
- **Staged EXE:** [dist/windows-fp45d6b2-search-fixes/yt-rs.exe](dist/windows-fp45d6b2-search-fixes/yt-rs.exe) (`17,697,792` B, SHA-256 `52C600E984E58CED2484C480F2BA6CBE45933C551B901DA94832884A1C31D5A5`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **User manual verification (2026-12-23):** User manually tested [dist/windows-fp45d6b2-search-fixes/yt-rs.exe](dist/windows-fp45d6b2-search-fixes/yt-rs.exe) on Windows and marked the Search channel-avatar, video avatar fallback, and maximized-layout fixes **PASS**. Uncommitted/unpushed pending approval.

**VERDICT: PASS** (local Windows gates, `--version` smoke, staged release EXE, and user manual verification passed).

## WIN-FP4-LIVE-001 handoff — live-stream EOF misclassification fix (2026-12-24)

- **Base HEAD:** `253562d9d074` (verified present; fresh clone; working tree clean at preflight). Committed locally (NOT pushed); working tree clean. Zero dependency changes.
- **Changed files (9 code, +761/−63, plus this doc round):** `src/api/models.rs` (`PlayerStreams.is_active_live` — strict `videoDetails.isLive`, no `isLiveContent` fallback), `src/api/media_parse.rs` (parse + distinction test), `src/mpv/state.rs` (`PlaybackState.live_stream`, `TransitionOutcome::LiveEof` from `EofReached(true)`/`EndFile(Eof)` while live; VOD paths untouched), `src/app/state.rs` (live classification on every load; `live_uses_hls` plan preference — "Live HLS stream"/"Audio-Only Live HLS"; `live_window_seek` restore policy — recovery reopens at the live edge, quality switches keep only in-window positions; `try_schedule_live_recovery` with the same `MAX_RECOVERIES` quick budget, duplicate-EOF guard, honest exhaustion error; live `RecoverableError` routing; `RecoveredStreams` completion decided by the **fresh** resolve — ended broadcast → `complete_playback_eof`, still-live → live-edge reload), `src/streams/quality.rs` (`live_uses_hls` + tests), and `is_active_live` in the fixtures (`src/app/tests.rs` + the 5 new app tests, `src/app/library.rs`, `src/streams/abr.rs`, `src/streams/resolver.rs`).
- **Behavior contract:** an active live broadcast never completes on its own EOF. EOF is a temporary interruption → bounded same-stream recovery with fresh stream information (runner's existing `recover_streams` pipeline); the fresh resolve distinguishes confirmed completion (broadcast ended → normal completion incl. autoplay) from a still-live stream (reload at the live edge, no stale `start=` position). Autoplay is **not** disabled globally; VOD completion, seek recovery, queue behavior and quality switching are unchanged.
- **Cloud verification (Linux sandbox, exact results):** `cargo fmt --check` clean; `cargo check --locked --all-targets` 0 warnings; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings; `cargo test --locked` **`291 passed; 0 failed`** (12 new focused tests); `cargo build --release --locked` passed (`7m 26s`); `--version` smoke `yt-rs 0.1.0 (alpha, commit 253562d9d074, release, x86_64-unknown-linux-gnu)`; `git diff --check` clean.
- **Windows manual-verification checklist (compile the EXE from this tree first):**
  1. **Autoplay on, active live stream:** open an ongoing live broadcast and watch several minutes. Expect continuous live playback at the edge (Stats/quality label shows `Live HLS stream`), **no switching to other videos**, autoplay counter untouched.
  2. **Autoplay off, active live stream:** same watch with autoplay disabled. Expect no "pause after a few seconds"; a deliberate intentional pause + Play still resumes; if the stream hiccups, the app briefly reloads and continues the same broadcast.
  3. **Quality switch on live:** switch quality (Auto/Manual) while live. Expect the switch to land on the live HLS variant keeping the current in-window position (not restarting from a stale position or 0:00).
  4. **Broadcast ends while watching:** when the streamer ends the broadcast, expect the video to complete once (full progress, flush) and autoplay to advance exactly once per policy.
  5. **Persistent failure:** disconnect networking during live playback. Expect up to 3 bounded recovery attempts (400 ms / 1.2 s / 3 s spacing) and then an honest `live stream recovery exhausted` error surface with a working Retry; retry after reconnecting resumes the same stream.
  6. **VOD regressions:** normal videos complete and autoplay as before; rapid seeks and the seek-recovery paths behave as in FP4.3/FP4.4; queue advance/reorder and manual `HLS` mode on non-live videos unchanged.
- **Honest limitations recorded in KNOWN_ISSUES.md:** per-resolution manual picks on an *active* live stream play the live HLS manifest (progressive per-itag URLs are finite snapshots); `is_active_live` trusts InnerTube `videoDetails.isLive`.

**VERDICT: PASS** (all Linux gates; Windows runtime verification **PENDING**; committed locally, NOT pushed).

### WIN-FP4-LIVE-001 local Windows release build & staged EXE (2026-12-24)
- **Base HEAD:** `253562d9d0747c600e172c6979bdd08d3cb2c9a4` (compiled existing uncommitted working tree directly; zero source changes made).
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings**; `cargo test --locked` **`292 passed; 0 failed; 0 ignored`** (`2.99s`); `cargo build --release --locked` passed (`6m 53s`); `--version` smoke passed (`EXIT=0`, cached `build.rs` commit `d633aefe9427`).
- **Staged EXE:** [dist/windows-win-fp4-live-001/yt-rs.exe](dist/windows-win-fp4-live-001/yt-rs.exe) (`17,699,840` B, SHA-256 `036D5456DC77C783410EEA042B0DB5D75896F38DFB7E427AA8B08550E0369415`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **User manual verification (2026-12-24):** User manually verified `WIN-FP4-LIVE-001` **PASS** on [dist/windows-watch-overlay-flicker-fix/yt-rs.exe](dist/windows-watch-overlay-flicker-fix/yt-rs.exe) (SHA-256 `C7427FE56EC35103C8BFD3BEF6EFA022ED12A83E8FA558C7335D5981E73CA762`). Uncommitted/unpushed pending approval.

**VERDICT: PASS** (local Windows gates, `--version` smoke, staged release EXE, and user manual verification passed).

### Selective fix — Watch overlay controls & bottom scrim hover flicker (2026-12-24)
- **Base HEAD:** `253562d9d0747c600e172c6979bdd08d3cb2c9a4` (preserved existing uncommitted `WIN-FP4-LIVE-001` edits intact; uncommitted/unpushed pending approval).
- **Root cause:** In `src/ui/controls.rs`, `overlay_visibility` and `draw_control_row`'s volume-expand `move_toward` used `if target > cur { ... } else { (cur - step).max(0.0) }`, which fell into the decrement branch whenever `cur == target == 1.0`. That strobed `alpha` (`1.000 <-> 1.0 - dt/0.16`, verified `1.000 <-> 0.896` at 60 Hz, deeper flash on heavier `watch_page` frames) across the controls, top-right quality badge, and bottom scrim mesh on every hover frame in both normal and fullscreen Watch (playing and paused), and similarly bounced the expanded volume slider on Mute hover.
- **Changed files (2):**
  - `src/ui/controls.rs` (`+13/-16`): extracted `step_toward(cur, target, step)` handling `>`, `<`, and `==` cleanly in both `overlay_visibility` and `draw_control_row`.
  - `src/ui/mod.rs` (`+345`): added `watch_overlay_alpha_and_scrim_do_not_oscillate_on_hover` and `volume_slider_expand_does_not_oscillate_at_full_width`.
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`3.25s`); `cargo test --locked` **`294 passed; 0 failed; 0 ignored`** (`2.57s`); `cargo build --release --locked` passed (`3m 03s`); `--version` smoke passed (`EXIT=0`, cached `build.rs` commit `d633aefe9427`).
- **Staged EXE:** [dist/windows-watch-overlay-flicker-fix/yt-rs.exe](dist/windows-watch-overlay-flicker-fix/yt-rs.exe) (`17,699,840` B, SHA-256 `C7427FE56EC35103C8BFD3BEF6EFA022ED12A83E8FA558C7335D5981E73CA762`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **User manual verification (2026-12-24):** User manually tested [dist/windows-watch-overlay-flicker-fix/yt-rs.exe](dist/windows-watch-overlay-flicker-fix/yt-rs.exe) on Windows and marked both the Watch overlay controls/bottom scrim hover flicker fix and `WIN-FP4-LIVE-001` **PASS**. Uncommitted/unpushed pending approval.

**VERDICT: PASS** (local Windows gates, `--version` smoke, staged release EXE, and user manual verification passed).

## FP4.5D.7A handoff — Account and Local History Redesign (2026-12-24)

- **Base HEAD:** `7bb79b9ced5f55c27d151d4ed937687081374a08` (CI run `51541760285`, 294 baseline tests).
- **Final verified code commit (`Divytech/yt-rs2`, `main`):** `5cba57ffe1bbbb6cc31092a64374961734bc628d` (zero `Cargo.toml`/`Cargo.lock` or unrelated module changes).
- **Modified/created code files (10):** `src/ui/design.rs`, `src/ui/history.rs` (new), `src/ui/components.rs`, `src/ui/mod.rs`, `src/ui/library_views.rs`, `src/ui/pages.rs`, `src/app/library.rs`, `src/app/discovery.rs`, `src/app/runner.rs`, `src/app/tests.rs`.
- **What changed:** Redesigned Local Watch History (responsive thumbnails/row sizes, `3px` `#FF0033` progress bar, completed checkmarks, rounded search field, chronological `Today`/`Yesterday`/calendar date grouping, compact Manage history menu, individual delete, Delete recent history `1..=3650` days & Clear all confirmations), replaced visible Local Watch History pagination with `420px` bottom auto-load infinite scrolling (append + dedup by `video_id`, cross-batch date group merging, single in-flight guard, stale-response drop, error stops auto-retry, prefix reconcile capped at `499` rows), redesigned Account Watch History (`BrowseTab::History`) with the same visual style and `420px` continuation auto-load (preserving sign-in gate, feed ordering, context menus, account/local separation, no fabricated dates/progress/management controls), and added the collapsible Local Search History panel (chips, individual remove, Clear searches confirmation, profile/private isolation). Fixed `egui 0.37` `ui.horizontal` clamping `ScrollArea` height to `64.0px` by positioning the column with `available_rect_before_wrap` + `allocate_space` + `new_child`.
- **Windows GitHub CI (`51556220216`, `https://github.com/Divytech/yt-rs2/actions/runs/51556220216`):** **PASS**
  - `Dependency & License Policy Audit` (`159339989006`): `success`
  - `Build, Lint & Test (Windows x64)` (`159339989705`): `success` (`fmt`, locked `check`, locked `clippy -D warnings`, **`302 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** in `10.28s`, release build `4m 03s`, smoke `yt-rs 0.1.0 (alpha, commit 5cba57ffe1bb, release, x86_64-pc-windows-msvc)`, artifact `7,479,865` bytes)
- **Windows build status:** CI release build succeeded and artifact uploaded on run `51556220216`.
- **Manual Windows verification:** **PASS (user manually verified 2026-12-24).**
- **Unresolved / left open:** `WIN-FP4.5D6-001` (Add to playlist) and newly reported **signed-in watch history synchronization** (Google account history loads correctly, but videos watched inside `yt-rs` while signed in appear only in Local history) remain open by scope; prefix reconciliation caps at `499` rows; non-Windows date grouping uses UTC fallback. Stopped after FP4.5D.7A.

**VERDICT: PASS** (Windows CI run `51556220216` green with `302/302` tests and release artifact; user manual verification **PASS**).

## FP4.5D.7B handoff — Account and Local Subscriptions Redesign (2026-12-24)

- **Base HEAD:** `07dccb27635422a8a704ecf36c85191276df2148` (D.7A docs commit, CI run `51557997700` success, 302 baseline tests).
- **Final verified code commit (`Divytech/yt-rs2`, `main`):** `d99c6348f4862e75562d01b8a335bdb6124e6b10` (zero `Cargo.toml`/`Cargo.lock` or backend/storage/mpv/streams/auth/api/render/platform changes).
- **Modified/created code files (11):** `src/ui/design.rs`, `src/ui/components.rs`, `src/ui/subscriptions.rs` (new), `src/ui/mod.rs`, `src/ui/pages.rs`, `src/ui/library_views.rs`, `src/app/runner.rs`, `src/app/discovery.rs`, `src/app/state.rs`, `src/app/library.rs`, `src/app/tests.rs`.
- **What changed:** Redesigned Account Subscriptions (`BrowseTab::Subscriptions`) with a responsive Home-style video grid (reusing Home card helpers, `16:9` r10 thumbnails, `36px` avatar/initials fallback, topic chips, backend-supplied channel/playlist links, `RGBA(8,8,8,240)` r11 context menus, auth gate, loading/empty/error states) and `420px` bottom auto-load infinite scrolling (no `Load More` button; single in-flight guard, dedup, consumed-token protection, `failed_continuation` latch stops auto-retry, scroll position preserved). Redesigned Local Subscriptions (`LibrarySection::Subscriptions`) with a two-column layout (`256–296px`, compact `216–250px`, stacked `<700px`), mandatory **`"Uploads"`** rename (never `"Cached uploads"`), header `Refresh feeds` (disabled in private mode, while refreshing, or when empty) & `Add channel` dialog with validation, rounded channel search, `Recent`/`A–Z` sort, group filter, `All channels`, `40px`/`62px` channel rows, channel `•••` menu (`Open channel`, `Unsubscribe locally` confirmation clearing `sub_channel_filter` when active), `Export CSV`, `Unwatched only` and `Hide Shorts` chips, accurate watched badges, and `local-subs` video context menus.
- **Windows GitHub CI (`51582284658`, `https://github.com/Divytech/yt-rs2/actions/runs/51582284658`):** **PASS**
  - `Dependency & License Policy Audit` (`159427051044`): `success`
  - `Build, Lint & Test (Windows x64)` (`159427051497`): `success` (`fmt`, locked `check`, locked `clippy -D warnings`, **`309 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** in `10.64s`, release build `3m 56s`, smoke `yt-rs 0.1.0 (alpha, commit d99c6348f486, release, x86_64-pc-windows-msvc)`, artifact `yt-rs-windows-x64-ci-unsigned.zip` ID `17767486488`, `7,542,178` bytes, SHA-256 `fd134581f19b0da2f660fb62bfee8c16591c2e070614f03483a95ccf98167d10`)
- **Manual Windows verification:** Local Subscriptions **PASS (user manually verified 2026-12-24 on [dist/windows-local-subs-sort-latest/yt-rs.exe](dist/windows-local-subs-sort-latest/yt-rs.exe), SHA-256 `F210920766E3998EDD15780BFDF2FAEE2A7A7CFB235CECBD1DF1462F5B2EBCD7`)**. Account Subscriptions was not separately called out.
- **Unresolved / left open:** `WIN-FP4.5D6-001` (Add to playlist) and **signed-in watch history synchronization** (Google account history loads, but videos watched inside `yt-rs` while signed in appear only in Local history) remain open by scope. Stopped after FP4.5D.7B.

**VERDICT: PASS** (Windows CI run `51582284658` green with `309/309` tests and release artifact; Local Subscriptions manual Windows verification **PASS**).

### FP4.5D.7B selective fix — Local Subscriptions avatars, card initials & auto-refresh (2026-12-24)

- **Final verified code commit (`Divytech/yt-rs2`, `main`):** `1ae6f2382954ae3b529b9d947c296f79d9e274c9` (from `8df9cdd005ef03ebeec5de82f98eccc3c4548ff7`; 9 code files: `src/api/innertube.rs`, `src/backend.rs`, `src/storage/{worker,repo_library}.rs`, `src/app/{state,library,tests}.rs`, `src/ui/{subscriptions,helpers}.rs`).
- **What changed:**
  - Fetches & persists real channel avatar URLs from the channel browse response (`fetch_channel_feed` + `extract_channel_avatar`; `upsert_subscription_feed` keeps non-empty stored `avatar_url`).
  - Fixes numeric initial circles (`1`/`3`/`9`/`5`) caused by missing `ownerText` in channel Videos tab `lockupViewModel` responses — both on save (`save_sub_channel_feed` + `ON CONFLICT` update) and for already-stored rows at render time (`build_card`).
  - Immediately fetches a newly subscribed channel's feed & avatar on subscribe (`toggle_subscribe_current` and `AddManualSubscription`), automatically refreshes on visiting Local Subscriptions (respecting private/snapshot/empty/in-flight guards), removes the `Refresh feeds` / `Refreshing…` button completely (shows a subtle spinner next to the video count while refreshing).
- **Windows GitHub CI (`51588775098`, `https://github.com/Divytech/yt-rs2/actions/runs/51588775098`):** **PASS**
  - `Dependency & License Policy Audit` (`159448650525`): `success`
  - `Build, Lint & Test (Windows x64)` (`159448651089`): `success` (`fmt`, locked `check`, locked `clippy -D warnings`, **`312 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** in `10.19s`, release build `3m 55s`, smoke `yt-rs 0.1.0 (alpha, commit 1ae6f2382954, release, x86_64-pc-windows-msvc)`, artifact `yt-rs-windows-x64-ci-unsigned.zip` ID `17769264197`, `7,551,685` bytes, SHA-256 `af441b7f499e2a9ad7bdc4ec3dd2bd37ce146315e63f0d335dbd7aaae3b39871`)
- **Manual Windows verification:** **PASS (user manually verified 2026-12-24 on [dist/windows-local-subs-sort-latest/yt-rs.exe](dist/windows-local-subs-sort-latest/yt-rs.exe), SHA-256 `F210920766E3998EDD15780BFDF2FAEE2A7A7CFB235CECBD1DF1462F5B2EBCD7`).**
- **Left untouched by scope:** Account Subscriptions, Home, Search, Channel, History, Playlist, Queue, Watch, `WIN-FP4.5D6-001`, and signed-in watch history sync.

**VERDICT: PASS** (Windows CI run `51588775098` green with `312/312` tests and release artifact; user manual Windows verification **PASS**).

### Selective fix — Local subscriptions "All channels" mixed latest-upload sort (2026-12-24)
- **Base HEAD:** `6fecb77` (uncommitted/unpushed pending approval; zero `Cargo.toml`/`Cargo.lock` or SQLite schema migrations).
- **Changed files (3):**
  - `src/storage/models.rs`: added `parse_relative_age_secs`, `sub_feed_sort_key` (active `LIVE`/watching first, then `discovered_at - age_secs` descending, then unparseable fallback; legacy empty-`meta` fallback), `sort_sub_feed_latest`, and 2 unit tests.
  - `src/storage/repo_library.rs`: kept `discovered_at` synchronized with `meta` on `upsert_subscription_feed` conflict; ranked up to `1000` cached rows via `sort_sub_feed_latest` before truncating in `list_subscription_feed`; added SQLite regression test.
  - `src/ui/subscriptions.rs`: sorted `feed_items` via `sub_feed_sort_key` in `draw_local_subscriptions_section`; added UI render-order regression test.
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`32.65s`); `cargo test --locked` **`316 passed; 0 failed; 0 ignored`** (`2.90s`); `cargo build --release --locked` passed (`3m 31s`); `--version` smoke passed (`EXIT=0`, cached `build.rs` commit `d633aefe9427`); `git diff --check` clean.
- **Staged EXE:** [dist/windows-local-subs-sort-latest/yt-rs.exe](dist/windows-local-subs-sort-latest/yt-rs.exe) (`18,095,616` B, SHA-256 `F210920766E3998EDD15780BFDF2FAEE2A7A7CFB235CECBD1DF1462F5B2EBCD7`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **User manual verification (2026-12-24):** User manually tested [dist/windows-local-subs-sort-latest/yt-rs.exe](dist/windows-local-subs-sort-latest/yt-rs.exe) (SHA-256 `F210920766E3998EDD15780BFDF2FAEE2A7A7CFB235CECBD1DF1462F5B2EBCD7`) on Windows and marked the entire Local Subscriptions tab development (FP4.5D.7B redesign, avatars/card-initials/auto-refresh selective fix, and `All channels` mixed latest-upload sort) **PASS**. Uncommitted/unpushed pending approval.

**VERDICT: PASS** (local Windows gates, `--version` smoke, staged release EXE, and user manual Windows verification passed).

## FP4.5D.8A — Settings navigation, Appearance, Window, Audio and Power (2026-12-24)

- **Implemented (1 file, `src/ui/library_views.rs`):** searchable vertical settings navigation (220 px / 190 px compact / stacked below 760 px) replacing the horizontal tabs; four clickable theme-preview cards for the existing schemes; Reduce motion as a 42×24 px toggle; Window settings regrouped (System integration; Window and playback interaction); Audio and power regrouped (Audio playback; Audio output; Power) with the existing custom RGBA(8,8,8,240) r11 dropdown menus for close behavior and audio devices. All existing actions, capability gates, tray-dependent close options, device identifiers, and the other four categories' content are unchanged. No commit/push — local only, pending user approval. D.8B not started.
- **Gates (final code):** `cargo fmt --check`, `cargo check --locked --all-targets`, `cargo clippy --locked --all-targets -- -D warnings` (0 warnings), `cargo test --locked` (**326 passed; 0 failed; 0 ignored**, +10 new settings tests), `cargo build --release --locked`, `git diff --check` — all passed.
- **Executable:** [dist/windows-fp45d8a-settings/yt-rs.exe](dist/windows-fp45d8a-settings/yt-rs.exe) (`18,122,752` B, SHA-256 `61586939382129839D8C7E656B6D8744BDC30FBB4788B9F3CF8A162A991F10C6`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`). `--version` smoke passed; launch smoke passed (settings route alive after 6 s).
- **Manual verification: PASS — user manually tested FP4.5D.8A (2026-12-24)** on the final staged EXE (SHA-256 `61586939382129839D8C7E656B6D8744BDC30FBB4788B9F3CF8A162A991F10C6`, theme-preview long-line fix included). All previously reported bugs remain open.

### Windows manual verification checklist (FP4.5D.8A)

1. Open **Settings**: 28 px heading, vertical category panel on the left, search field top-right. Click each of the seven categories — all open.
2. **Appearance:** click Light / Dark / Black / Follow system cards — the whole app theme changes and the selected card stays highlighted. Toggle **Reduce motion** — switches animate (or are instant when on). Click **Reset appearance** — theme returns to Follow system and Reduce motion turns off, other settings unchanged.
3. **Window:** toggle SMTC / Taskbar progress / Tray icon. Turn the tray icon **off**, open "When closing the window" — *Minimize to system tray* is disabled; turn tray back on — it becomes selectable. Toggle always-on-top (main + PiP) and mouse-wheel volume.
4. **Audio and power:** toggle Audio-only and Continue-audio; open the device dropdown (Autoselect + your real devices), pick one, click **Refresh devices**; toggle Keep-display-awake and Pause-on-lock.
5. **Search:** type `discord` (lands on Integrations), `audio only` (Audio and power), then nonsense (empty state + **Clear search** restores all categories).
6. **Other categories still work:** Notifications toggle, Integrations (Start minimized stays disabled until Launch-at-login is on), Shortcuts (Rebind / Reset), About (Export diagnostics / Check for updates).
7. **Responsive + keyboard:** shrink the window below ~760 px — categories stack above the content with no clipped toggles/buttons. Tab through a toggle/dropdown and activate with Space/Enter; focus ring visible. Repeat step 2 in Light mode for readability.

**VERDICT: PASS** (automated gates + staging + launch smoke passed; **user manual Windows verification PASS**).



## FP4.5D.7C handoff — Favorites and Watch Later Redesign (2026-12-24)
- **Base HEAD (`Divytech/yt-rs2`, `main`):** `5253ce047ce4e9edcfcb5721a89d2b47ab393371` (CI run `51595878186` `success`, `316` baseline tests).
- **Final verified code commit:** `1046c6d0972bf43937acbb7f58fa7e81f09ce218` (zero dependency or schema changes).
- **Changed files (14):** `src/ui/design.rs`, `src/ui/components.rs`, `src/ui/collections.rs` (new), `src/ui/mod.rs`, `src/ui/pages.rs`, `src/ui/library_views.rs`, `src/ui/helpers.rs`, `src/ui/history.rs` (test fixture), `src/ui/subscriptions.rs` (test fixture), `src/app/library.rs`, `src/app/discovery.rs`, `src/app/state.rs`, `src/app/runner.rs`, `src/app/tests.rs`.
- **What changed:**
  - Redesigned **Favorites** (`LibrarySection::Favorites`) and **Local Watch Later** (`LibrarySection::WatchLater`) with responsive thumbnails & duration badges, rounded search field, `Play all` / `Add to queue` / `Export CSV`, drag-and-drop handle **without visible row numbers** (internal positions preserved), `RGBA(8,8,8,240)` r11 `•••` / right-click menus, radio-list copy/move dialog, and infinite scrolling with in-place reconciliation (Playlists `Previous`/`Next` untouched).
  - Redesigned **Google account Watch Later** (`BrowseTab::WatchLater`) with signed-out gate, backend-supplied chips/links, responsive rows without local controls/row numbers/drag handles, `account-watch-later` `RGBA(8,8,8,240)` r11 menu, and guarded infinite scroll (`420px` threshold, single in-flight, `failed_continuation` latch).
- **Windows GitHub CI (`51604964057`, `https://github.com/Divytech/yt-rs2/actions/runs/51604964057`):** **PASS**
  - `Dependency & License Policy Audit` (`159502721779`): `success`
  - `Build, Lint & Test (Windows x64)` (`159502722261`): `success` (`fmt`, locked `check`, locked `clippy -D warnings`, **`322 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** in `19.00s`, release build `4m 35s`, smoke `yt-rs 0.1.0 (alpha, commit 1046c6d0972b, release, x86_64-pc-windows-msvc)`, artifact `yt-rs-windows-x64-ci-unsigned.zip` ID `17775124681`, `7,575,461` bytes, SHA-256 `c7dea74c91a9738989dea77ee5a63a3fdb8e9c039148e85a2da69e550cd0cc1a`)
- **Manual Windows verification checklist (PASS — user manually verified 2026-12-24):**
  - Open **Favorites** & **Local watch later**: verify no visible row numbers (drag handle only), no `Previous`/`Next`/`Load More`, responsive sizing at wide/mid/narrow widths, rounded search + clear.
  - Verify `Play all`, `Add to queue` (complete collection even when filtered), clicking a row (plays from clicked video onward), and `Export CSV`.
  - Verify drag-and-drop reorder persists, `•••`/right-click `Move up`/`Move down`/`Copy to collection…`/`Move to collection…`/`Remove` reconcile cleanly without blank flicker.
  - Open **Watch Later** (account): verify signed-out gate when signed out, real rows + `420px` infinite scroll when signed in, no local controls/drag handles/row numbers, and complete separation from Local watch later.
  - Confirm **Playlists** still retains its existing `Previous`/`Next` pagination.
- **Unresolved / left open:** `WIN-FP4.5D6-001` (Add to playlist), signed-in watch history synchronization, and missing Google account subscription-status indicator. Stopped after FP4.5D.7C.

**VERDICT: PASS** (Windows CI run `51604964057` green with `322/322` tests and release artifact; user manual Windows verification **PASS**).

## Merge resolution handoff — FP4.5D.8A (`af04a0e`) × FP4.5D.7C (`b5e3c3b`) (2026-12-24)
- **Parents:** `af04a0e` (FP4.5D.8A) and `b5e3c3b` (FP4.5D.7C), common ancestor `5253ce0`, `backup/fp45d8a` preserved untouched.
- **Resolved conflicts:** `src/ui/library_views.rs` (`library_page()` guard covers all 6 custom-header sections incl. `WatchLater`, `Favorites`, and `Desktop`; D.7C collections architecture + D.8A settings redesign & overflow fix intact; 3 D.7C `LibraryPageProps` fields added to `settings_tests`) and `KNOWN_ISSUES.md` (both sections and all open issues preserved).
- **Checks:** `fmt`, `cargo check --locked --all-targets`, `clippy -D warnings` (0 warnings), `cargo test --locked` (**`333 passed; 0 failed; 0 ignored`**), `cargo build --release --locked` (`3m 39s`), `--version` smoke (`EXIT=0`).
- **Staged EXE:** [dist/windows-fp45d7c-fp45d8a-merge/yt-rs.exe](dist/windows-fp45d7c-fp45d8a-merge/yt-rs.exe) (`18,158,592` B, SHA-256 `C450A05C412D8407EAAFFE84BB1C2E8BA62795C7095DB0C470434B4BA1CE0350`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Manual verification:** **PASS (user verified 2026-12-24).** Committed locally; awaiting explicit approval before pushing to `origin/main`.

**VERDICT: PASS** (merge conflicts resolved, all automated gates green, staged EXE verified by user).

## WIN-FP4.5D6-001 handoff — Fix: `Add to playlist` in the video `•••` menu (2026-12-25)

- **Base HEAD (`Divytech/yt-rs2`, `main`):** `188990ee9dd163e0800b26b7df7289f6c89976e8` (Windows baseline `333` tests).
- **Root cause:** The custom three-dot card action menu (`draw_card_action_menu`, `src/ui/components.rs`) was an `egui::Area` with `Order::Tooltip`, while the `Add to Playlist` submenu (`ui.menu_button` — the app's only submenu) renders in `Order::Foreground`. egui hit-tests `Tooltip` layers above `Foreground`, so when the submenu overlapped its parent menu (routine near screen edges), playlist-entry clicks were swallowed by the parent menu's items (reproduced headlessly: a playlist-row click dispatched `UiAction::MarkWatched` instead of `AddCardToPlaylist`). Dispatch (`handle_library_action`), storage (`AddToCollection`), and reconciliation (`CollectionsChanged`) were verified correct; the click never reached them.
- **Fix (1 production line, `src/ui/components.rs:440`):** The card action menu Area order is now `Order::Foreground`, matching egui's own menu nesting. The right-click context-menu path (egui-native popup, already `Foreground`) was never affected. No other surface hosts a `menu_button`, so nothing else needed changing.
- **Changed files (2):**
  - `src/ui/components.rs`: the order fix + explanatory comment; new regression test `fp45d6_add_to_playlist_submenu_dispatches_action` (opens the `•••` menu, clicks `Add to Playlist`, clicks the playlist entry, asserts the exact `AddCardToPlaylist { collection_id, card }` dispatch; fails on pre-fix code).
  - `src/app/tests.rs`: new end-to-end regression test `fp45d6_add_card_to_playlist_persists_reconciles_and_dedups` (real storage worker: create playlist → add card → `CollectionsChanged` count reconciliation → duplicate re-add ignored → invalid id ignored → persists across restart, verified via snapshot + direct `query_collection_items` row).
- **Linux gates (all pass):** `cargo fmt --check` clean; `cargo check --locked --all-targets` clean; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings; `cargo test --locked` **`334 passed; 0 failed; 0 ignored`** (332 Linux baseline + 2 new; Windows `333` baseline includes one platform-gated test not run on Linux); `cargo build --release --locked` success (`7m 52s`); `git diff --check` clean.
- **Scope:** No changes to settings, playback/quality/seeking, miniplayer/PiP, queue, auth, history sync, subscriptions, account playlists, storage schema, or dependencies.
- **Status:** **CLOSED — user manually verified PASS (2026-12-25).**

### WIN-FP4.5D6-001 local Windows release build & staged EXE (2026-12-25)
- **Base HEAD:** `188990ee9dd163e0800b26b7df7289f6c89976e8` (compiled existing uncommitted working tree directly; zero source edits).
- **Stale-mtime catch:** Updated `src/ui/components.rs` and `src/app/tests.rs` timestamps (`24-12-2026 18:13:08` -> current time) after initial `cargo test` skipped recompiling and ran the old `333`-test binary.
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`7.41s`); `cargo test --locked` **`335 passed; 0 failed; 0 ignored`** (`5.45s`, both new `fp45d6_add_*` tests verified executed); `cargo build --release --locked` passed (`5m 15s`); `--version` smoke passed (`EXIT=0`, cached `build.rs` commit `d633aefe9427`).
- **Staged EXE:** [dist/windows-win-fp45d6-001/yt-rs.exe](dist/windows-win-fp45d6-001/yt-rs.exe) (`18,158,592` B, `25-12-2026 09:05:23`, SHA-256 `2E796C4E896EFA4FF590FA2BB89697DED9B1667066B46DBB00537F1C50D16A69`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **User manual verification (2026-12-25):** User manually verified `WIN-FP4.5D6-001` **PASS** on [dist/windows-playlist-thumb-fix/yt-rs.exe](dist/windows-playlist-thumb-fix/yt-rs.exe) (SHA-256 `4B0B6A6461EB5E92D7A82A055D74FEB44A2D9A4A90337C76487E15A336A847E6`).

**VERDICT: PASS** (local Windows gates, `--version` smoke, staged release EXE, and user manual verification passed).

### Selective fix — Remove bottom black overlay on local playlist thumbnails (2026-12-25)
- **Base HEAD:** `188990ee9dd163e0800b26b7df7289f6c89976e8` (preserved `WIN-FP4.5D6-001` edits intact).
- **Changed file (1):** `src/ui/library_views.rs` (`+46/-13`) — removed the flat `Color32::from_black_alpha(102)` bottom `36%` scrim from `draw_playlist_cover` (matches `draw_rp_cover`; count/duration badges keep their dark pill background) and added `playlist_cover_has_no_bottom_black_overlay`.
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`3.14s`); `cargo test --locked` **`336 passed; 0 failed; 0 ignored`** (plus targeted `1/1` re-run after removing a duplicate test-only copy); `cargo build --release --locked` passed (`3m 25s`); `--version` smoke passed (`EXIT=0`, cached `build.rs` commit `d633aefe9427`).
- **Staged EXE:** [dist/windows-playlist-thumb-fix/yt-rs.exe](dist/windows-playlist-thumb-fix/yt-rs.exe) (`18,158,080` B, `25-12-2026 09:16:49`, SHA-256 `4B0B6A6461EB5E92D7A82A055D74FEB44A2D9A4A90337C76487E15A336A847E6`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **User manual verification (2026-12-25):** User manually tested [dist/windows-playlist-thumb-fix/yt-rs.exe](dist/windows-playlist-thumb-fix/yt-rs.exe) (SHA-256 `4B0B6A6461EB5E92D7A82A055D74FEB44A2D9A4A90337C76487E15A336A847E6`) and marked both the playlist thumbnail overlay fix and `WIN-FP4.5D6-001` **PASS** (approved for commit and push).

**VERDICT: PASS** (local Windows gates, `--version` smoke, staged release EXE, and user manual verification passed).

### FP4.5D.8B — Advanced Settings Redesign (2026-12-25)
- **Base:** D.8A complete (`336 passed` Windows baseline). Only the Notifications, Integrations, Keyboard Shortcuts, and About and Updates panes were redesigned in `src/ui/library_views.rs`, reusing the D.8A settings components/tokens; D.8A categories untouched.
- **Changed files:** `src/ui/library_views.rs`, `src/ui/helpers.rs` (new `CancelShortcutRebind` action), `src/app/desktop.rs` (its handler arm), `src/platform/version.rs` (removed orphaned `about_summary`), `PROGRESS.md`, `HANDOFF.md`. No deletions, no new dependencies.
- **Behavior preserved:** notification dependents disable without clearing stored preferences and Private Session suppression stays; startup/protocol toggles reflect actual OS state and minimized-on-autostart stays gated on it; all 28 shortcuts keep their defaults/handlers (Escape cancel unchanged; a Cancel button now dispatches the new action); About shows real build/storage values and the real update status (unconfigured endpoint reported honestly).
- **Checks:** `cargo fmt --check` clean; `cargo check --locked --all-targets` passed; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings**; `cargo test --locked` **`341 passed; 0 failed; 0 ignored`** (+5 new focused settings tests); `cargo build --release --locked` passed (`4m 41s`); `--version` smoke exit 0 (`yt-rs 0.1.0 (alpha, commit d633aefe9427, release, x86_64-pc-windows-msvc)`).
- **Staged EXE:** [dist/windows-fp45d8b/yt-rs.exe](dist/windows-fp45d8b/yt-rs.exe) (`18,178,048` B, SHA-256 `5A06A981AF4786062128BF39F670F99A9C028ABC406FF39ADB47E25D8F84D600`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Remaining limitations:** signed-update endpoint still unconfigured by default (status line says so); previously recorded issues (incl. `WIN-DESKTOP-003`) unchanged; settings scroll jerk tracked in [KNOWN_ISSUES.md](KNOWN_ISSUES.md).
- **Manual verification (2026-12-25):** User tested PASS.

**VERDICT: PASS** (automated gates passed; user manual verification passed).

### FP4.5D.8B follow-up — Settings scroll jerk fix (2026-12-25)
- **Report:** Settings scrolling (especially Shortcuts) felt jerky, with slight auto-adjust up/down at certain lines.
- **Cause:** fractional egui scroll offsets made the 1px row divider lines sweep through half-pixel raster phases (fade/shift per line). Row geometry and scroll velocity measured constant — no layout feedback.
- **Fix:** `settings_scroll_content` in `src/ui/library_views.rs` now snaps the offset to whole pixels per frame via a stored manual offset (`vertical_scroll_offset` + `unclamped_offset().y.round()`), matching the other pages' pattern. One file, no behavior change beyond pixel-stable scrolling.
- **Checks:** fmt clean; locked check passed; Clippy **0 warnings**; `cargo test --locked` **343 passed** (+2 scroll tests); release build passed; `--version` exit 0. Real-app wheel measurement on the built EXE: steady boundary velocity, no reversals.
- **Staged EXE:** [dist/windows-fp45d8b-scrollfix/yt-rs.exe](dist/windows-fp45d8b-scrollfix/yt-rs.exe) (`18,178,560` B, SHA-256 `11CEFD9F68985200485A3A0D2315169567796E1C1DF45798F3A722BD69B1BE07`) beside pinned `libmpv-2.dll`. Note: the original `dist/windows-fp45d8b/yt-rs.exe` is locked by the still-running instance, hence the `-scrollfix` folder.
- **Manual verification:** Deferred by user (2026-12-25); tracked as a known issue in [KNOWN_ISSUES.md](KNOWN_ISSUES.md).

**VERDICT: PASS** (automated gates passed; manual scroll-feel verification deferred — known issue open).

### FP4.5D.8C + FP4.5D.8D — Storage and Privacy Redesign (2026-12-25)
- **Starting HEAD:** `6a88c19466cbff96d5c24325cf1c8777ee788934` (343 Windows tests baseline). **Code commit:** `eea69eb5cb851e7dbf247890483ea517bae06e20`. **Windows CI run:** `https://github.com/Divytech/yt-rs2/actions/runs/51758200715` (`success`).
- **Changed files:** `src/ui/storage.rs` (new), `src/ui/mod.rs`, `src/ui/library_views.rs`, `PROGRESS.md`, `HANDOFF.md`. Desktop Settings (D.8A/D.8B), backend schemas, dependencies, and CI workflows untouched.
- **Scope delivered:** `LibrarySection::Storage` redesigned with 6 searchable categories (Local profiles, Privacy and playback, Content filters, Storage and cache, Import and export, Backups and recovery), responsive `220/190 px` rail stacking below `760 px`, integer-snapped scroll, private-session banner, active-profile scope labels, separate `Order::Foreground` modal backdrop/card confirmations for delete profile, clear caches, clear profile activity, restore backup (explicitly warning ALL local profiles are replaced), and delete backup, plus inline validation for profile names and blocked filter rules.
- **Checks:** `cargo fmt --check` clean; `cargo check --locked --all-targets` passed; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings**; `cargo test --locked` **`348 passed; 0 failed; 0 ignored`** (+5 new tests in `src/ui/storage.rs`); `Dependency & License Policy Audit` success; release build passed (`2m 26s`).
- **Release artifact:** `yt-rs-windows-x64-ci-unsigned.zip` (Artifact ID `17838450217`, `7,634,098` B, SHA-256 `63da92cf05a758951407cb29c399dd25ca40e8bd3111ea0369d8e433c7dc642d`) — `https://github.com/Divytech/yt-rs2/actions/runs/51758200715/artifacts/17838450217`.
- **Remaining limitations:** all existing issues in [KNOWN_ISSUES.md](KNOWN_ISSUES.md) remain open and unchanged.
- **Manual Windows verification (2026-12-25):** **PASS** — user manually tested and verified FP4.5D.8C + FP4.5D.8D on [dist/windows-pip-watch-fixes/yt-rs.exe](dist/windows-pip-watch-fixes/yt-rs.exe) (SHA-256 `8EDDC5D8717C8B746CCC0E549C5A30460FB6B5E54F2A740E04A336FC96150376`).

**VERDICT: PASS** (automated Windows CI green; user manual verification passed).

### FP4.5D.9 — Immersive Shorts Player (2026-12-25)
- **Starting HEAD:** `da2e4fbda0dfed409f00add5dfeec57a9a652f11` (348 Windows tests baseline). **Code commit:** `d11652fc4be5781be183c20a21c1d2f13d0e64c7`. **Windows CI run:** `https://github.com/Divytech/yt-rs2/actions/runs/51785814466` (`success`).
- **Changed files:** `src/ui/shorts.rs` (new), `src/ui/mod.rs`, `src/ui/helpers.rs`, `src/ui/pages.rs`, `src/app/state.rs`, `src/app/actions.rs`, `src/app/runner.rs`, `src/app/tests.rs`, plus `PROGRESS.md`/`HANDOFF.md`/`KNOWN_ISSUES.md`. Unrelated pages, settings, ABR/HDR, miniplayer/PiP, queue, dependencies, and CI workflows untouched.
- **Checks:** `Dependency & License Policy Audit` success; `fmt` clean; locked `check` passed; locked `clippy -D warnings` **0 warnings**; `cargo test --locked` **`358 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** in `11.54s` (+10 new Shorts tests: 6 unit in `ui::shorts::tests` + 4 integration in `app::tests::fp45d9_shorts_tests`); release build & `--version` smoke (`yt-rs 0.1.0 (alpha, commit d11652fc4be5, release, x86_64-pc-windows-msvc)`) passed.
- **Release artifact:** `yt-rs-windows-x64-ci-unsigned.zip` (Artifact ID `17849420713`, `7,679,777` B, SHA-256 `223ed4486f66d617e5f831d441da9b2b656a66b1168c0487c53105bcda45e9bb`) — `https://github.com/Divytech/yt-rs2/actions/runs/51785814466/artifacts/17849420713`.
- **Windows manual testing checklist (PENDING):**
  - Open a Short from a feed/search/channel card and via direct `/shorts/` URL: verify header & sidebar stay intact, `8 px` top/bottom margins, dynamic `9:16` player sizing with no max-height cap, `16 px` corners, real aspect ratio preserved on resize, and no Full Watch View button, arrow counter, redundant heading, Remix, or soundtrack UI.
  - Check right-side circular action dock (`48×48 px`, `14 px` gap, dark translucent circles, hover transition, honest counts/labels, signed-out gates for Like/Dislike/Save) and top `40×40 px` overlay circles (Play/Pause, Mute/Unmute, More options).
  - Check bottom scrim: `36×36 px` circular channel avatar & name, Subscribe button (local state; account sub/unsub in More menu when signed in), title & expandable description, and `3 px` bottom progress bar.
  - Navigate Prev/Next via stationary `42×42 px` arrows, mouse wheel (`~64 px` threshold), and `ArrowUp`/`ArrowDown`: verify `300 ms` vertical slide moves player+dock+metadata together while header/sidebar/arrows stay stationary, `420 ms` rapid-step guard holds, reduced motion snaps instantly, and Back returns directly to the originating feed.
  - Open the dismissible comments drawer and verify `Escape` closes popover → comments drawer → normal dialog/fullscreen; verify independent Shorts EOF loop does not mutate global loop/repeat/autoplay settings.
  - Regression check: open a normal Watch video and confirm `ArrowDown` still adjusts volume, Watch layout is unchanged, and normal autoplay/repeat still works.
- **Manual Windows verification:** **PENDING**. Stopped after FP4.5D.9.

**VERDICT: PASS** (automated Windows CI green with 358/358 tests and release artifact; manual Windows verification PENDING).

### FP4.5D.9 follow-up — Selective Shorts Player fixes & Quality selector (2026-12-25)
- **Base HEAD:** `2711bb8` (uncommitted local edits; awaiting user approval before commit/push).
- **Changed files (2):** `src/ui/shorts.rs`, `src/app/runner.rs` (+ `PROGRESS.md`/`HANDOFF.md`). Zero changes to `Cargo.toml`/`Cargo.lock`, playback backend, `streams/`, `mpv/`, or unrelated UI.
- **Fixes delivered:**
  1. Removed `paint_bottom_scrim` dark translucent overlay from live and outgoing Short cards (subtle 1 px drop shadow only when metadata overlaps in non-maximized mode).
  2. Subscribe button unsubscribed pill is now white (`Color32::WHITE`) with dark `#0F0F0F` text across both layouts.
  3. Maximized window (`self.global_cfg.window.maximized`) moves channel avatar/name, Subscribe button, title, views, description, and timestamp to a dedicated left column beside the `9:16` video; non-maximized keeps metadata overlapped on the video.
  4. Added `cover_uv` / `paint_cover_thumb` so `16:9`/`4:3` loading, error, and outgoing thumbnails center-crop cleanly into `9:16` without squeezing.
  5. Added `retained_size` prop + `fit_shorts_size` so `0×0` dimensions during buffering/reload keep `retained_size` or portrait `(9, 16)` instead of snapping to `16:9` with top/bottom black bars. Note: shared `ytchunk://`/`libmpv` buffering policy was not altered; lower quality can now be picked in Shorts directly if high-bitrate `1080×1920` buffers slowly.
  6. Fixed mouse wheel (`MouseWheelUnit::Line` / `Page` scaled to `SHORTS_WHEEL_THRESHOLD`), added vertical drag/swipe navigation on `player_rect` (without triggering pause), and preserved `ArrowUp`/`ArrowDown` shortcuts.
  7. Added top-right circular **Quality** button + `More -> Quality` entry + scrollable `ShortsPop::Quality` menu reusing `QualityMode`, `cached_variants`, `has_hls`, and `UiAction::SelectQuality`.
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`3.70s`); `cargo test --locked` **`364 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`5.22s`, +6 new Shorts tests); `cargo build --release --locked` passed (`3m 29s`); `--version` smoke `EXIT=0` (`yt-rs 0.1.0 (alpha, commit d633aefe9427, release, x86_64-pc-windows-msvc)`).
- **Staged EXE:** [dist/windows-shorts-fixes/yt-rs.exe](dist/windows-shorts-fixes/yt-rs.exe) (`18,437,632` B, `25-12-2026 18:33:48`, SHA-256 `464B430E27EE0B9DD9D1C3DE189A3F54B4D3A70712EFA4EBEF49BCB96FCF7A31`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Manual test checklist (PENDING):**
  - Open a Short **maximized**: verify metadata (avatar/name, white Subscribe pill, title, views, expandable description) sits cleanly on the **left** outside the video, with zero black bottom scrim on the video.
  - Restore/un-maximize the window: verify metadata **overlaps** the bottom of the video without a dark translucent black box and text remains readable over bright scenes.
  - Check loading thumbnail & mid-buffering resize: verify thumbnail fills `9:16` without horizontal squeezing and playback never flashes/switches to `16:9` with top/bottom black bars mid-buffering.
  - Navigate via **mouse wheel** (1 notch = 1 Short), **vertical drag/swipe** (up = next, down = prev, no pause toggle on swipe), and **Up/Down arrow keys**.
  - Open the **Quality** button (top-right next to More, and inside `More -> Quality`): switch between `Auto`, `Data Saver`, and listed resolutions and verify playback switches cleanly.

- **User manual verification (2026-12-25):** **PASS** (verified on [dist/windows-shorts-fixes-thumb/yt-rs.exe](dist/windows-shorts-fixes-thumb/yt-rs.exe), SHA-256 `AD0788CBCE4348700E10CDF3BB222CCF8F541230D229754DC99D5D7A917A28DC`). Mid-priority follow-up logged in [KNOWN_ISSUES.md](KNOWN_ISSUES.md) (`I` / Back opens Shorts in mini-player).

**VERDICT: PASS** (automated gates, `364/364` tests, release build, `--version` smoke, staged release EXE, and user manual verification passed).

### FP4.5D.9 follow-up 2 — Original-quality Shorts thumbnails (2026-12-25)
- **Root causes fixed:** `pick_thumbnail` picked `width ≈ 360` for `shortsLockupViewModel` cards; `quantize_thumb_px` clamped every thumbnail to `(640, 360)` (crushing portrait posters to `202×360`); and `hqdefault`/`mqdefault`/cached small grid textures weren't upgraded to original-resolution `oardefault.jpg`/`maxresdefault.jpg` posters.
- **Changed files (4):** `src/api/browse_parse.rs`, `src/api/discovery.rs`, `src/thumbs.rs`, `src/ui/shorts.rs` (+ `PROGRESS.md`/`HANDOFF.md`). Landscape grid quantization unchanged.
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`6.20s`); `cargo test --locked` **`366 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`5.23s`); `cargo build --release --locked` passed (`4m 46s`); `--version` smoke `EXIT=0`.
- **Staged EXE:** [dist/windows-shorts-fixes-thumb/yt-rs.exe](dist/windows-shorts-fixes-thumb/yt-rs.exe) (`18,471,424` B, `25-12-2026 18:46:18`, SHA-256 `AD0788CBCE4348700E10CDF3BB222CCF8F541230D229754DC99D5D7A917A28DC`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **User manual verification (2026-12-25):** **PASS** — user tested [dist/windows-shorts-fixes-thumb/yt-rs.exe](dist/windows-shorts-fixes-thumb/yt-rs.exe) (SHA-256 `AD0788CBCE4348700E10CDF3BB222CCF8F541230D229754DC99D5D7A917A28DC`) and approved pushing. Mid-priority bug added to [KNOWN_ISSUES.md](KNOWN_ISSUES.md): pressing `I` or Back on a Short plays it in the mini-player.

**VERDICT: PASS** (automated gates, `366/366` tests, release build, `--version` smoke, staged release EXE, and user manual verification passed).

### FP4.5D.10 — Picture-in-Picture (PiP) Redesign (2026-12-25)
- **Starting HEAD:** `2061eaad9a18a36e36768f0976d0bec59baa1ab6` (CI run `51791347139`).
- **Green code commit:** `a9bd2b2b951fdbb9a90d8f9358fa46a897efa052` (CI run `51796143225`, `https://github.com/Divytech/yt-rs2/actions/runs/51796143225`).
- **Changed files (4 source + 3 docs):** `src/ui/pip.rs` (new), `src/ui/mod.rs`, `src/app/desktop.rs`, `src/app/tests.rs`, plus `PROGRESS.md`/`HANDOFF.md`/`KNOWN_ISSUES.md`. Zero changes to `Cargo.toml`/`Cargo.lock`, `src/app/runner.rs`, `src/app/actions.rs`, `src/mpv/*`, Watch, Shorts, miniplayer, auth, storage, settings, or CI workflows.
- **Summary:** Replaced the PiP overlay with the minimal frameless floating player using the real embedded `packaging/windows/yt-rs.ico` (`19×19` icon, `16` compact), ellipsis-truncated title, top-right Minimize / Return to main player / Close buttons (`~28×28`, `24` compact; no Pin button), center Back 10s / Play-Pause / Forward 10s transport (`40`/`48`/`40`, `15 px` gap), bottom seek bar + timestamp/`LIVE` badge + mute/volume slider (`72→50 px`, restores prior non-zero volume) + Captions toggle (disabled when unavailable), responsive `<=430 px` compact sizing, immediate `150 ms` enter/leave fade (no inactivity timer; held visible during drag/resize/slider/keyboard focus), always-visible enabled captions (`12%` hidden / `17%` visible), keyboard controls (`Space`, `ArrowLeft`/`ArrowRight`, `M`, `C`, `Tab`), aspect-ratio-locked resizing from all 8 edges/corners, Win11 DWM `DWMWCP_ROUND` rounded corners, and preserved `"PiP — {title}"` OS window title.
- **Checks:** `Dependency & License Policy Audit` success; `fmt` clean; locked `check` passed; locked `clippy -D warnings` **0 warnings**; `cargo test --locked` **`376 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`11.46s`, +10 FP4.5D.10 tests); release build & `--version` smoke (`yt-rs 0.1.0 (alpha, commit a9bd2b2b951f, release, x86_64-pc-windows-msvc)`) passed.
- **Release artifact:** `yt-rs-windows-x64-ci-unsigned.zip` (Artifact ID `17853120953`, `7,718,894` B, SHA-256 `1c50aa41fb62fba5ab7bdf0493a57b78ef9a97a27418b5b38b3d3093b8e06f50`) — `https://github.com/Divytech/yt-rs2/actions/runs/51796143225/artifacts/17853120953`.
- **Windows manual testing checklist (PENDING):**
  - Open PiP during normal playback: verify playback continues seamlessly without restart/reset, window stays always-on-top, Win11 shows DWM rounded corners (~8 px hardware radius; see `KNOWN_ISSUES.md`), and no title bar/extra border or excluded controls appear.
  - Check top overlay (`yt-rs` icon + ellipsis-truncated long title; Minimize, Return to main player, Close), center transport (Back 10s, Play/Pause, Forward 10s), and bottom bar (seek, timestamp, Mute/volume restore, Captions toggle).
  - Verify immediate control visibility: hovering in fades controls in (`150 ms`); moving cursor out immediately begins fading out (`150 ms`, no linger timer); no flicker moving between buttons; dragging, resizing, scrubbing, volume drag, and keyboard focus keep controls visible.
  - Resize from all 8 edges/corners down below `430 px` width: verify video aspect ratio holds, compact sizing kicks in cleanly without overlap, and dragging works smoothly from open video area.
  - Test captions on/off (remain visible when controls hidden, lift cleanly when controls appear), live/unseekable streams (`LIVE` badge, seek disabled), mute/unmute restoring prior non-zero volume, keyboard shortcuts (`Space`, `ArrowLeft`/`ArrowRight`, `M`, `C`, `Tab`), Minimize/taskbar restore (audio/video continues), Return to main player (same playback position), and Close.
- **Manual Windows verification (2026-12-25):** **PASS** — user manually tested and verified FP4.5D.10 on [dist/windows-pip-watch-fixes/yt-rs.exe](dist/windows-pip-watch-fixes/yt-rs.exe) (SHA-256 `8EDDC5D8717C8B746CCC0E549C5A30460FB6B5E54F2A740E04A336FC96150376`).

**VERDICT: PASS** (automated Windows CI green with 376/376 tests and unsigned release artifact; user manual verification passed).

### Selective fix — PiP native aspect-ratio resize lock, Watch loading thumbnail & Up next skeleton (2026-12-25)
- **Base HEAD:** `2f1c6ce` (uncommitted; do not push before user approval).
- **Changed files (5 source + docs):** `src/ui/pip.rs`, `src/app/desktop.rs`, `src/ui/mod.rs`, `src/ui/components.rs`, `src/ui/pages.rs`, plus `PROGRESS.md`/`HANDOFF.md`.
- **Fixes:** (1) Win32 `WM_SIZING` aspect-ratio lock via `sync_pip_aspect_lock` + `clamp_sizing_rect` (all 8 edges/corners, opposite edge/corner pinned, `retained_size` fallback, `last_inner_size = Some(target)`); (2) Watch loading thumbnail upgrades to `maxresdefault.jpg` / `hq720.jpg` via `texture_hq` with immediate frame-0 cached fallback and `cover_uv` trimming baked-in `4:3` `hqdefault.jpg` bars; (3) `skeleton_related(ui, 8)` shimmer rows under `Up next` while Watch loads.
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings**; `cargo test --locked` **`377 passed; 1 failed`** parallel (contended 12k remove `521.62 ms` > `500 ms`; solo `--test-threads=1` passed in `0.10s`); `cargo build --release --locked` passed (`4m 43s`); `--version` smoke `EXIT=0`.
- **Staged EXE:** [dist/windows-pip-watch-fixes/yt-rs.exe](dist/windows-pip-watch-fixes/yt-rs.exe) (`18,531,328` B, `25-12-2026 20:11:57`, SHA-256 `8EDDC5D8717C8B746CCC0E549C5A30460FB6B5E54F2A740E04A336FC96150376`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **User manual verification (2026-12-25):** **PASS** — user tested [dist/windows-pip-watch-fixes/yt-rs.exe](dist/windows-pip-watch-fixes/yt-rs.exe) (SHA-256 `8EDDC5D8717C8B746CCC0E549C5A30460FB6B5E54F2A740E04A336FC96150376`) and approved pushing (PiP aspect-ratio lock, Watch loading thumbnail, `Up next` skeleton, FP4.5D.10 PiP Redesign, and FP4.5D.8C + FP4.5D.8D Storage & Privacy Redesign).

**VERDICT: PASS** (release build, smoke check, staged EXE, and user manual verification passed).

### FP4.5D.10.1 — Unified Native Window Header (2026-12-25)
- **Starting HEAD:** `7ae134e4382c947b0d4f65a0f5188ec8b9a81a6f` (CI run `51804599452`).
- **Green code commit:** `d0f2bf9f16c0b4a1d0477c588a38eb1e74082445` (CI run `51812981393`, `https://github.com/Divytech/yt-rs2/actions/runs/51812981393`).
- **Changed files (7 source + 3 docs):** `src/ui/helpers.rs`, `src/main.rs`, `src/app/desktop.rs`, `src/platform/win_shell.rs`, `src/ui/shell.rs`, `src/ui/mod.rs`, `src/app/runner.rs`, plus `PROGRESS.md`/`HANDOFF.md`/`KNOWN_ISSUES.md`. Zero changes to `src/ui/pip.rs`, Sidebar, Home, Search, Watch, Shorts, miniplayer, playback engine, auth, settings, storage, network, `Cargo.toml`/`Cargo.lock`, or CI workflows.
- **Summary:** Replaced the separate Windows title bar on the main window with a single `56` logical px integrated header (`window_controls: cfg!(windows)`; native decorations preserved on macOS/Linux). Added the top-right attached translucent control pill (`top: 0`, `right: 0`, `34`/`31 px` tall, rounded SW corner only, left+bottom border) containing the Account avatar, `1 px` vertical divider, Minimize, Maximize/Restore, and Close (`#BC3444` hover + white icon, `120 ms` transition respecting reduced motion and dark/black/light themes). Wired Win32 `WM_NCCALCSIZE`, `WM_GETMINMAXINFO` (`480×360` min, work-area max), 8-edge `WM_NCHITTEST` resize, `HTMAXBUTTON` Win11 Snap Layouts + `MAX_BTN_NC_HOVER`, `HTCAPTION` drag/double-click maximize on empty header/brand regions (never overlapping interactive controls or open `account_popup`), DWM `DWMWCP_ROUND`/`DWMWCP_DONOTROUND`, and fullscreen guarding inside the existing `taskbar_wnd_proc`.
- **Checks:** `Dependency & License Policy Audit` success; `fmt` clean; locked `check` passed; locked `clippy -D warnings` **0 warnings**; `cargo test --locked` **`384 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`12.07s`, +6 FP4.5D.10.1 tests); release build (`2m 34s`) & `--version` smoke (`yt-rs 0.1.0 (alpha, commit d0f2bf9f16c0, release, x86_64-pc-windows-msvc)`) passed.
- **Release artifact:** `yt-rs-windows-x64-ci-unsigned.zip` (Artifact ID `17859221604`, `7,730,576` B, SHA-256 `e5290fbda559648e39ac08369ab95f412c314b3d7364adbbae1f9beddd0540e3`) — `https://github.com/Divytech/yt-rs2/actions/runs/51812981393/artifacts/17859221604`.
- **Windows manual testing checklist (PENDING):**
  - Verify there is no separate Windows title bar on the main window, the header is compact (`56 px`), and the attached pill sits flush against the top-right edge (`0 px` top/right margin) with rounded bottom-left corner only.
  - Resize cleanly across `1920`, `1247`, `850`, `540`, and `480 px` widths (both normal and Private mode): confirm no overlap/wrap, `"yt-rs"` text hides at `<=480 px`, compact pill scales down at `<=650 px`, and all 8 edges/corners resize smoothly down to `480×360`.
  - Test dragging and double-click maximize on the brand area and empty header gaps; verify clicking interactive buttons, search field, or the open Account popup never drags the window.
  - Test Minimize, Maximize/Restore (icon updates across button click, double-click, Snap Layouts, and `Win+Up/Down`), maximized taskbar clearance, Win11 Snap Layouts hover on Maximize (`HTMAXBUTTON`), rounded vs square DWM corners, and Close (respecting close-to-tray / exit confirmation).
  - Check Dark, Black, and Light themes, Close button `#BC3444` hover + white icon, Account popup alignment below the pill, search clear/submit/paste/suggestions, fullscreen clean entry/exit (no chrome interception), and unchanged PiP/Watch/Shorts behavior.
- **Manual Windows verification (2026-12-26):** **PASS** — user manually tested and verified FP4.5D.10.1 (unified native Windows header & attached control pill) on [dist/windows-fp45d10_1-watch-stats/yt-rs.exe](dist/windows-fp45d10_1-watch-stats/yt-rs.exe) (SHA-256 `528FF9D7C640E55C357711BEB6A18BA404B3D70DEC9311EC5A7DCAAF4AB8F8F8`).

**VERDICT: PASS** (automated Windows CI green with 384/384 tests and user manual verification passed).

### FP4.6B — Google Account Watch History Synchronization (2026-12-26)
- **Baseline HEAD:** `dd8f4b5dc62fe81674645943f8b897520ec112f5` (latest main). Linux baseline: `383` tests; Windows CI baseline: `384`.
- **Root cause:** nothing reported watches upstream — stream resolution is deliberately anonymous and no videostats beacon existed. Fixed by reporting each genuine playback start to the signed-in account the way the web player does (signed-in WEB `player` call with the player build's `signatureTimestamp` → `playbackTracking.videostatsPlaybackUrl.baseUrl` → one credentialed GET with `ver=2`, `c=WEB`, fresh `cpn` nonce).
- **Changed files (5 source + 3 docs):** `src/api/watch_stats.rs` (new; reporting + sts cache + nonce), `src/api/innertube.rs` (sts cache field, shared `persist_rotated_cookies`/`read_bounded_bytes` helpers, `pub(crate)` visibility), `src/api/mod.rs` (module decl), `src/backend.rs` (`report_watch_history` task, `watch_stats` abort slot in `abort_all`, `#[cfg(test)] with_api`), `src/app/state.rs` (`upstream_watch_reported` one-shot latch armed by fresh loads, consumed once at first `Playing`; `upstream_watch_report_due` eligibility), plus `PROGRESS.md`/`HANDOFF.md`/`KNOWN_ISSUES.md`. Zero changes to `Cargo.toml`/`Cargo.lock`, UI layouts, History/Search/Home/Watch layouts, playback engine, quality selection/recovery, Shorts, miniplayer/PiP, Google subscriptions, storage schema, or local-history persistence.
- **Privacy and consent gates:** reports only while signed in, outside private sessions (both `private_mode` and the latched `private_route` of a watch opened while private), and only with the existing "Save watched videos to this local profile" recording preference enabled. Eligibility is decided once per video load at the moment playback genuinely starts; toggles mid-playback do not retroactively report. Local history stays independent (covered by a dedicated restart test).
- **Checks (Linux, actual):** `fmt` clean; locked `check` passed with zero new warnings; locked `clippy -D warnings` failed only on the 5 pre-existing Linux-only FP4.5D.10.1 dead-code items (error set byte-identical to the pristine baseline; Windows CI unaffected); `cargo test --locked` **`399 passed; 0 failed`** (+16 focused tests: 9 api, 3 backend, 4 app); release build passed (`8m 38s`); `--version` smoke `EXIT=0` (`yt-rs 0.1.0 (alpha, commit dd8f4b5dc62f, release, x86_64-unknown-linux-gnu)`); `git diff --check` clean.
- **Windows manual verification checklist (PENDING — the GitHub issue stays open until this passes):**
  - Sign in with a Google account, play a normal video for ~30+ seconds, then open the in-app **Account History** page (and/or https://www.youtube.com/feed/history in a browser): the video must appear in the account's watch history.
  - Play a **Short** while signed in: it must also appear in the Google account's watch history (matches youtube.com behavior).
  - Play the same video again from the start (replay/queue): history must not duplicate incorrectly (a re-watch may appear again, as on youtube.com).
  - Seek, buffer, switch quality mid-video, and force a stream recovery (e.g. toggle network): no duplicate history entries and no playback interruption from the reporting.
  - Toggle **Private session**: plays made while private (and plays on a watch route opened while private, even after the toggle is switched off) must never appear in the Google account's history.
  - Turn off **"Save watched videos to this local profile"** (Storage settings): plays must not be reported upstream; local history is untouched by this toggle's upstream side.
  - **Sign out** mid-playback and immediately open another video: no report must be sent under the signed-out session (no errors, playback continues).
  - Keep **Local History** in mind: entries must keep appearing locally exactly as before while signed in.
  - Signed-out playback: nothing reported anywhere upstream.
- **Honest limitations:** no test claims real Google synchronization passed (all networked tests use loopback mocks); the sandbox/CI IP is anonymous-gated (`LOGIN_REQUIRED`) so real account verification must happen on Windows. Periodic watch-time pings are not sent (ponytail ceiling). Google-side "history paused" cannot be queried and is honored server-side.

**VERDICT: PASS** (automated gates; Google account runtime synchronization PENDING Windows manual verification).

### Windows local build — FP4.5D.10.1 (`dd8f4b5`) + uncommitted signed-in watch history sync (2026-12-26)
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`25.54s`); `cargo test --locked` **`400 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`5.24s`); `cargo build --release --locked` passed (`3m 27s`); `--version` smoke `EXIT=0`; `git diff --check` clean.
- **Staged EXE:** [dist/windows-fp45d10_1-watch-stats/yt-rs.exe](dist/windows-fp45d10_1-watch-stats/yt-rs.exe) (`18,588,672` B, `26-12-2026 09:41:15`, SHA-256 `528FF9D7C640E55C357711BEB6A18BA404B3D70DEC9311EC5A7DCAAF4AB8F8F8`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Manual verification (2026-12-26):** **PASS** — user tested [dist/windows-fp45d10_1-watch-stats/yt-rs.exe](dist/windows-fp45d10_1-watch-stats/yt-rs.exe) (SHA-256 `528FF9D7C640E55C357711BEB6A18BA404B3D70DEC9311EC5A7DCAAF4AB8F8F8`) and marked both FP4.5D.10.1 (attached control pill / unified header) and FP4.6B (signed-in watch history sync) passed/tested (approved to push).

**VERDICT: PASS** (Windows gates, `400/400` tests, release build, smoke check, staged EXE, and user manual verification passed).

## FP4.6C — Google Account Subscription Status Synchronization handoff (2026-12-26)

Linux implementation complete on top of `main` at `b05eedac3be9c81bd5cc96b911c0bf2599b3f0d4`
(FP4.6B preserved untouched). Windows runtime verification is **PENDING** until the user
manually tests the executable; only Linux automated gates were run in this sandbox (the
datacenter IP is anonymous-gated by YouTube, so a real signed-in run is impossible from
here — same limitation FP4.6B hit).

## What was fixed (evidence in PROGRESS.md, FP4.6C section)

The upstream responses already carried the authenticated subscription state and yt-rs
ignored it. FP4.6C parses it honestly and shares it across the Channel, Watch and Shorts
views:

1. **Verified status only.** The watch `next` response's
   `videoSecondaryInfoRenderer.subscribeButton.subscribeButtonRenderer` (`subscribed`,
   `channelId`) and the channel `browse` header (modern
   `subscribeButtonViewModel.subscribeButtonContent.subscribeState.subscribed` or legacy
   `c4TabbedHeaderRenderer.subscribeButton.subscribeButtonRenderer.subscribed`) are
   accepted **only** when the response self-declares `logged_in: "1"` in
   `responseContext.serviceTrackingParams` and the renderer's `channelId` matches the
   browsed channel. Anything else maps to **Unknown** — never a fabricated value.
2. **Three authentic states, one shared map.** `YtApp.account_subs`
   (`AccountSubState`): Subscribed / Not subscribed / Unknown per channel, confirmed by
   channel pages, watch responses and confirmed successful mutations. Failed mutations
   preserve the previous confirmed state; in-flight mutations show optimistically and
   revert on failure; logout / login / account switch clears everything and
   stale-epoch messages are dropped.
3. **Where the status appears.** Channel page: the existing split button states the
   status (Subscribed (Account) / Not subscribed (Account) / "Google account" when
   Unknown) and the anchored account menu carries a status row. Watch page and Shorts
   player: the More menu's GOOGLE ACCOUNT section shows the same verified status. Local
   subscriptions are completely independent and their buttons/behavior are unchanged.
4. **Fresh answers.** A channel page revisit replays the route snapshot, so a dedicated
   credentialed channel browse re-asks the verified state once per revisit (also on
   sign-in landing on an already-loaded channel page); deduplicated through a bounded
   task slot, aborted on account switch, skipped in private sessions. No per-frame
   requests — status only arrives with page loads, watch loads, or the single revisit
   refresh.

## Linux build status (all gates actual, from this sandbox)

- `cargo fmt --check` clean.
- `cargo check --locked --all-targets` exit 0 — only the 5 pre-existing Linux-only
  warnings from the FP4.5D.10.1 chrome code; zero new.
- `cargo clippy --locked --all-targets -- -D warnings` fails **only** on those same 5
  pre-existing Linux-only dead-code items; the error set is byte-identical (`diff`
  empty) to the pristine baseline checkout. Windows CI compiles these items as used.
- `cargo test --locked` **425 passed / 0 failed / 0 ignored** (baseline 399 + 26 new
  FP4.6C tests; all FP4.6B regressions intact).
- `cargo build --release --locked` exit 0 (8m 01s; resource-conscious env only:
  `CARGO_BUILD_JOBS=2`, `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0`,
  `CARGO_PROFILE_TEST_DEBUG=0`; no production build config changes and no
  release-profile overrides were needed).
- `--version` smoke: `yt-rs 0.1.0 (alpha, commit b05eedac3be9, release,
  x86_64-unknown-linux-gnu)` `EXIT=0`. `git diff --check` clean.

## Windows manual verification checklist (exact)

Build the Windows release from this branch (the standard five gates + release build +
`--version` smoke), stage `target\release\yt-rs.exe` beside the pinned `libmpv-2.dll`,
then verify signed in with a real Google account:

1. **Channel page status (subscribed channel):** open a channel the account is
   subscribed to on youtube.com. The split button must show **Subscribed (Account)**
   (subscribed styling), and the anchored account menu status row must read
   **Status: Subscribed**. Repeat with a not-subscribed channel (**Not subscribed
   (Account)** / **Status: Not subscribed**).
2. **Watch / Shorts parity:** on the same channels' videos, the Watch page More menu
   (and the Shorts More menu) GOOGLE ACCOUNT section must show the same verified
   status the Channel page shows.
3. **Mutation updates:** Subscribe (YT) / Unsubscribe (YT) from any of the three views
   must flip the status immediately on success (toast "Subscribed/Unscribed on your
   YouTube account"), and the Channel page status must agree on the next visit.
4. **Failed mutation:** with network offline (or any transient failure), the state must
   keep the previous confirmed status (no fabricated flip), with an error surfaced.
5. **External changes:** subscribe/unsubscribe the channel on youtube.com or another
   device, then revisit the channel page in yt-rs (navigate away and back) — the status
   must reflect the change after the revisit refresh.
6. **Account switch / logout:** sign out — the split button must fall back to
   "Google account" (Unknown); sign into a different account and re-check a channel
   both accounts differ on. No stale state may survive the switch.
7. **Local subscriptions independent:** the local Subscribe button (Local library
   subscription hover text) keeps working exactly as before and never reflects account
   state; the local Subscriptions page is unchanged.
8. **Private session:** in a private session, the dedicated revisit refresh is skipped
   (the passive page status may still appear after a manual refresh); nothing else may
   change.

## Remaining work / priorities for the next agent

1. Windows runtime verification of the checklist above; mark the
   **Missing Google account subscription-status indicator** issue CLOSED only after the
   user confirms.
2. Still open (out of scope, unchanged): `WIN-FP4.5D9-001` (`I` / Back opens Shorts in
   mini-player), `WIN-FP4.5D8B-001` (Settings scroll jerk, deferred),
   `WIN-DESKTOP-003` (toast notification retest), and earlier FP4/Phase 8 items.
3. Roadmap decisions recorded in PROGRESS.md: **FP4.5D.11 account/profile redesign:
   SKIPPED by user.** **FP4.5D.11A mixed content feeds: PENDING.**
   **FP4.5D.12 final UI polish: PENDING.**

**VERDICT: PASS** (Linux gates, `425/425` tests, release build, `--version` smoke;
Windows runtime verification PENDING).

### Windows local build — FP4.6C Google Account Subscription Status Sync (2026-12-26)
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`26.75s`); `cargo test --locked` **`426 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`5.22s`); `cargo build --release --locked` passed (`3m 37s`); `--version` smoke `EXIT=0`; `git diff --check` clean.
- **Staged EXE:** [dist/windows-fp46c-account-subs/yt-rs.exe](dist/windows-fp46c-account-subs/yt-rs.exe) (`18,664,960` B, `26-12-2026 13:00:27`, SHA-256 `03F00BB041F7FCFF05678BAAAFA0D19C01B82D97BD8E34A70E87F7AC5A785C76`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Manual verification (2026-12-26):** **PASS** — user tested [dist/windows-fp46c-account-subs/yt-rs.exe](dist/windows-fp46c-account-subs/yt-rs.exe) (SHA-256 `03F00BB041F7FCFF05678BAAAFA0D19C01B82D97BD8E34A70E87F7AC5A785C76`) and marked FP4.6C **PASS**; logged follow-up issue in [KNOWN_ISSUES.md](KNOWN_ISSUES.md) (`WIN-FP4.6C-001` — passive status shows `Unknown` until a subscribe/unsubscribe action is performed). No commit or push performed.

**VERDICT: PASS** (Windows gates, `426/426` tests, release build, smoke check, staged EXE, and user manual verification passed; `WIN-FP4.6C-001` open).

## FP4.6C selective corrective fix + FP4.5D.11A.1 mixed-content backend handoff (2026-12-26)

Two backend-only tasks on top of `main` at `cd549fd72aee99eff4ac916cd24625f20813bc9e`
(the user-verified FP4.6C commit, which already includes FP4.6B watch-history sync).
Windows runtime verification of both is **PENDING** until the user manually tests;
the Linux datacenter IP is anonymous-gated, so no real signed-in run is possible
from this sandbox.

### FP4.6C fix — initial subscription-state retrieval (WIN-FP4.6C-001)

Root cause, established from live evidence before any edit:

1. **`api::account_subs::channel_subscription` treated the modern channel header's
   `pageHeaderViewModel.actions` as an array**, but live WEB `browse` responses
   ship it as a single **object** `{"flexibleActionsViewModel": …}` (live-verified
   2026-12-26 from this sandbox; the maintained YouTube.js `PageHeaderView` parser
   uses `parseItem` on `data.actions` — a single object). The walk never matched,
   so every modern channel response parsed to `None` → the Channel page, the
   dedicated revisit refresh and the sign-in-landing refresh all showed Unknown.
   The legacy `c4TabbedHeaderRenderer` path is dead in current responses.
2. **`YtApp` route activation cleared the shared `AccountSubState` on every
   Watch/Shorts navigation**, wiping verified states until the next mutation
   (mutations confirm through their own success path, which is why the user only
   ever saw status after clicking Subscribe/Unsubscribe).

Fix summary: object-form header walk (array tolerated defensively); watch
`subscribeButtonViewModel` tolerance under the same `logged_in` gate; the
per-navigation clear removed (state is account-scoped, cleared on logout/login/
account switch only); a Watch response carrying no verifiable state triggers one
bounded dedicated credentialed channel browse (never a mutation, never per-frame,
skipped in private sessions); `Backend.sub_seq` snapshots on
`BgMessage::Discovery/Watch/AccountSub` so an older initial fetch can never
overwrite a newer confirmed mutation. The `logged_in: "1"` gate, Unknown
semantics, working mutations and local-subscription independence are unchanged.

### FP4.5D.11A.1 — unified mixed-content feed backend

`SearchEntry` became the shared `FeedEntry` (`Video | Live | Short |
ShortsShelf | Shelf | Playlist | Mix | Channel`); `BrowsePage.entries` is
populated for **every** route by one document-order walk (explicit shelves
become typed shelf entries; unknown renderers are skipped honestly);
`WatchDetails.related_entries` carries the Watch page's typed ordered entries
(serde-defaulted for cached rows). Classification is structural only (shorts by
renderer, mixes by radio renderers / `LOCKUP_CONTENT_TYPE_MIX` / `RD…` ids,
live by genuine badges — never duration/aspect/title heuristics). All legacy
projections (`videos`, `links`, `related`, `search_cards`, a new flat
`discovery.search_flat` for the unchanged Search UI) keep every existing UI
rendering exactly as before. **The frontend handoff for the next AI Studio agent
is [docs/MIXED_FEED_BACKEND_HANDOFF.md](docs/MIXED_FEED_BACKEND_HANDOFF.md).**

### Linux build status (all gates actual, this sandbox)

- `cargo fmt --check` clean.
- `cargo check --locked --all-targets` exit 0 — only the 5 pre-existing
  Linux-only warnings from the FP4.5D.10.1 chrome code; zero new.
- `cargo clippy --locked --all-targets -- -D warnings` fails **only** on those
  same 5 pre-existing Linux-only dead-code items (same set and locations as the
  documented pristine-baseline record at this HEAD; Windows CI compiles them as
  used); zero findings in any file this phase touched.
- `cargo test --locked` **`446 passed; 0 failed; 0 ignored; 0 measured; 0
  filtered out`** (FP4.6C-fix +8 and FP4.5D.11A.1 +12 focused regressions on top
  of the previous suites; all FP4.6B/FP4.6C regressions intact).
- `cargo build --release --locked` **passed** (`9m 43s`) with the documented
  sandbox memory-fallback overrides (environment-only; no production build
  config changes): `CARGO_PROFILE_RELEASE_LTO=off`,
  `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`, on top of the standard
  `CARGO_BUILD_JOBS=2`, `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0`,
  `CARGO_PROFILE_TEST_DEBUG=0`. A first attempt without the overrides was
  killed by the sandbox OOM limit at the final link (no swap, 4.1 GiB RAM) and
  produced no binary; the retry with the overrides finished cleanly.
- Link-environment note (Linux sandbox only): rustc 1.101 links linux-gnu
  binaries through its bundled `rust-lld`, which ignores gcc's `LIBRARY_PATH`;
  the GTK dev prefix must be passed as `-C link-arg=-L<gtk-prefix>` via
  `RUSTFLAGS`. Windows builds are unaffected.
- `--version` smoke: `yt-rs 0.1.0 (alpha, commit cd549fd72aee, release,
  x86_64-unknown-linux-gnu)` `EXIT=0`. `git diff --check` clean.

## Windows manual-verification checklist (exact)

Build the Windows release from this tree (the standard five gates + release
build + `--version` smoke), stage `target\release\yt-rs.exe` beside the pinned
`libmpv-2.dll`, then verify signed in with a real Google account:

1. **Channel page — subscribed channel:** open a channel the account is
   subscribed to. Without touching Subscribe/Unsubscribe, the split button must
   show **Subscribed (Account)** and the anchored account menu **Status:
   Subscribed** once the page loads. Repeat with a not-subscribed channel
   (**Not subscribed (Account)** / **Status: Not subscribed**).
2. **Watch / Shorts parity:** open videos of the same channels directly (from
   Home/Search, not via the channel page). The Watch page More menu (and the
   Shorts More menu) GOOGLE ACCOUNT section must show the same verified status
   without any mutation.
3. **State survives navigation:** confirm a channel, click one of its videos,
   go back to the channel page — the status must still be correct (no Unknown
   after navigation).
4. **External changes:** subscribe/unsubscribe the channel on youtube.com or
   another device, then revisit the channel page in yt-rs — the status must
   reflect the upstream change after the revisit refresh.
5. **Mutations unchanged:** Subscribe (YT) / Unsubscribe (YT) still flip the
   status immediately on success (toast), and a failed mutation (network
   offline) keeps the previously confirmed status.
6. **No flicker over a mutation:** while a channel page is loading, click
   Subscribe quickly; the confirmed subscribed state must not be overwritten
   by the slower initial page answer.
7. **Account switch / logout:** sign out — Unknown everywhere; sign into a
   different account and re-check a channel the accounts disagree on.
8. **Local subscriptions independent:** the local Subscribe button and local
   Subscriptions page keep working exactly as before.
9. **Mixed-feed backend (no visual change expected):** Search, Home, channel
   tabs, Watch related and their pagination/filters must render exactly as
   before this phase (shorts rows, collapsed links list, Load More, offline
   cache, private session).
10. **FP4.5D.11A.2 (frontend rendering)** is the next phase; consume
    [docs/MIXED_FEED_BACKEND_HANDOFF.md](docs/MIXED_FEED_BACKEND_HANDOFF.md).

**VERDICT: PASS** (Linux gates, `446/446` tests, release build with documented
env-only memory overrides, `--version` smoke; Windows runtime verification for
both tasks PENDING).

### Windows local build & `dist/` cleanup — WIN-FP4.6C-001 fix + FP4.5D.11A.1 (2026-12-26)
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`28.06s`); `cargo test --locked` **`447 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`5.29s`); `cargo build --release --locked` passed (`4m 53s`); `--version` smoke `EXIT=0`; `git diff --check` clean.
- **Staged EXE (only remaining build in `dist/`):** [dist/windows-fp46c-fix-fp45d11a1/yt-rs.exe](dist/windows-fp46c-fix-fp45d11a1/yt-rs.exe) (`18,748,928` B, `26-12-2026 15:31:36`, SHA-256 `F21928AD5C9443775EA8DFB79EB9213A8B37C574E1259D8F55ED30E776BDD5A7`) beside one pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`). All 24 old `dist/windows-*` folders and duplicate DLLs were removed.
- **Manual verification (2026-12-26):** **PASS** — user tested [dist/windows-fp46c-fix-fp45d11a1/yt-rs.exe](dist/windows-fp46c-fix-fp45d11a1/yt-rs.exe) (SHA-256 `F21928AD5C9443775EA8DFB79EB9213A8B37C574E1259D8F55ED30E776BDD5A7`) and marked **WIN-FP4.6C-001** (passive Google account subscription status) and **FP4.5D.11A.1** (mixed-feed backend) passed/tested.

**VERDICT: PASS** (Windows gates, `447/447` tests, release build, smoke check, cleanup, staged EXE, and user manual verification passed).

### Selective fix — Faster channel load, direct Google account Subscribe/Unsubscribe toggle & browser fallback (2026-12-26)
- **Changed files (7 source + docs):** `src/api/discovery.rs`, `src/backend.rs`, `src/app/discovery.rs`, `src/app/state.rs`, `src/app/tests.rs`, `src/ui/discovery.rs`, `src/ui/design.rs`, plus `PROGRESS.md`/`HANDOFF.md`/`KNOWN_ISSUES.md`.
- **Changes:** (1) Moved channel `about_tok` fetch off the critical path into non-blocking `Backend::fetch_channel_about` and preserved `prev_about` across same-channel tab switches; (2) replaced the Channel-page Google account dropdown with a direct single toggle (`Subscribe (Account)` ↔ `Unsubscribe (Account)`); (3) removed the standalone Channel `Open in browser` button and made `ctx.open_url(https://www.youtube.com/channel/{cid})` the automatic fallback when account `SubscribeChannel`/`UnsubscribeChannel` fails.
- **Checks:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` **0 warnings** (`7.26s`); `cargo test --locked` **`449 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`5.25s`); `cargo build --release --locked` passed (`3m 11s`); `--version` smoke `EXIT=0`; `git diff --check` clean.
- **Staged EXE:** [dist/windows-channel-fixes/yt-rs.exe](dist/windows-channel-fixes/yt-rs.exe) (`18,763,776` B, `26-12-2026 16:07:32`, SHA-256 `070391014FAE30791A606D652AFEE3F1766B3AE9966823425007184457EE61B0`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Manual verification (2026-12-26):** **PASS** — user tested [dist/windows-channel-fixes/yt-rs.exe](dist/windows-channel-fixes/yt-rs.exe) (SHA-256 `070391014FAE30791A606D652AFEE3F1766B3AE9966823425007184457EE61B0`) and approved pushing (channel load speed, direct account Subscribe/Unsubscribe toggle, and browser fallback on failure).

**VERDICT: PASS** (Windows gates, `449/449` tests, release build, smoke check, staged EXE, and user manual verification passed).

### FP4.5D.11A.2A — Clean Mixed-Content Home Feed (2026-12-26)
- **Baseline SHA:** `194dc1a9c41f817f6f5a93c39a18bab3e15ddc8f` (run `51936188522`).
- **Final code SHA:** `5e003ebc174534c4e9fa4e388a374f4254349a76` (run `51943343201`, `https://github.com/Divytech/yt-rs2/actions/runs/51943343201`).
- **Changed files (8 source/test + 3 docs):** `src/ui/home.rs` (new), `src/ui/components.rs`, `src/ui/mod.rs`, `src/app/runner.rs`, `src/app/discovery.rs`, `src/app/state.rs`, `src/app/actions.rs`, `src/app/tests.rs`, plus `PROGRESS.md`/`HANDOFF.md`/`KNOWN_ISSUES.md`.
- **Windows CI results:** `Dependency & License Policy Audit` **success**; `Build, Lint & Test (Windows x64)` **success** — `fmt` clean, `check --locked --all-targets` clean, `clippy --locked --all-targets -- -D warnings` 0 warnings, `test --locked` **`458 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`18.21s`), release build (`3m 21s`), `--version` smoke (`yt-rs 0.1.0 (alpha, commit 5e003ebc1745, release, x86_64-pc-windows-msvc)`).
- **CI artifact:** `yt-rs-windows-x64-ci-unsigned`, ID `17909409468`, size `7,836,389` B, SHA-256 `sha256:522bfe06528b2bf8f133ff9842c13f46cc481c2efbce1e3f253848f365be3eea`, URL `https://api.github.com/repos/Divytech/yt-rs2/actions/artifacts/17909409468`.
- **Windows manual checklist:**
  - Verify Home omits `Continue Watching Locally`, `Local Subscriptions (Device)`, collapsed `Channels and playlists` links, and top `Load more` button (while History/Local Subs/Watch Later pages still work).
  - Verify single-line sticky topic chip strip scrolls horizontally with overflow-only arrows, highlights active chip cleanly across Dark/Black/Light themes, and keeps chips visible when switching topics.
  - Verify mixed-content order: videos/live/playlists/mixes/channels grid (3/2/1 cols across widths), stacked-cover Playlist/Mix cards opening `RemoteTarget::Playlist`, Channel cards opening `RemoteTarget::Channel`, Shorts shelves with `24×24` red/white icon and 5/4/3/2/1 visible cards + overflow arrows, clicking a Short opens immersive Shorts player with ordered shelf context.
  - Verify bottom-proximity infinite scroll loads next page once, shows spinner while loading, shows **Retry** only on append failure, and displays `"End of feed"` when exhausted.
  - Verify offline Home fallback renders legacy cards without crashing.
- **Pending:** FP4.5D.11A.2B / 2C / 2D remain pending. **Manual Windows verification: PENDING.**

**VERDICT: PASS** (Windows CI gates, `458/458` tests, release build, smoke check, and artifact upload passed; manual Windows verification PENDING).

### Home Category Strip Selective Fix — Divider Line & Bottom Chip Clipping (2026-12-26)
- **Changed file:** [src/ui/home.rs](src/ui/home.rs) only (base `7cdc65b`; no commit/push yet).
- **Fixes:**
  1. Removed the full-width 1 px `pal.divider` horizontal line under the Home category chip strip (and the unused `HomePalette::divider` field).
  2. Set `ui.spacing_mut().interact_size.y = HOME_CHIP_HEIGHT` inside `home-topic-chips-hscroll` so 36 px chips no longer shift down and clip their bottom border/corners at `scroll_view_rect.bottom()`, aligning them vertically with the overflow chevron buttons.
  3. Added regression test `home_topic_strip_has_no_bottom_divider_and_clips_no_chips_or_cards`.
- **Gates:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` `0` warnings; `cargo test --locked` **`459 passed; 0 failed`** (`5.21s`); `cargo build --release --locked` passed (`3m 49s`).
- **Staged EXE:** [dist/windows-home-chip-fix/yt-rs.exe](dist/windows-home-chip-fix/yt-rs.exe) (`18,891,776` B, SHA-256 `D742343F124568DB89BF0BFD26A2941A533008AF31D1C4E4EE439AE169A3548B`) alongside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`). `D:\series\yt-rs.exe` was left untouched.
- **Note:** `--version` prints cached incremental `build.rs` SHA `d633aefe9427` (source tree is `7cdc65b` + `src/ui/home.rs`).
- **Manual verification (2026-12-26):** **PASS** — user tested [dist/windows-home-chip-fix/yt-rs.exe](dist/windows-home-chip-fix/yt-rs.exe) (SHA-256 `D742343F124568DB89BF0BFD26A2941A533008AF31D1C4E4EE439AE169A3548B`) and approved pushing.

**VERDICT: PASS** (build/tests/staging and user manual verification passed).

### FP4.5D.11A.2B — Mixed Search Results Frontend (2026-12-26)
- **Baseline SHA:** `a5b15e09a45f3f905ce0d51f3976a4efcdb2804a` (run `51948454452`).
- **Final code SHA:** `a7ecd0e59e48669bf63149284e70426291ae3bf9` (run `51952145990`, `https://github.com/Divytech/yt-rs2/actions/runs/51952145990`).
- **Changed files (4 source/test + 3 docs):** `src/ui/components.rs`, `src/app/runner.rs`, `src/app/actions.rs`, `src/app/tests.rs`, plus `PROGRESS.md`/`HANDOFF.md`/`KNOWN_ISSUES.md`.
- **Windows CI results:** `Dependency & License Policy Audit` **success**; `Build, Lint & Test (Windows x64)` **success** — `fmt` clean, `check --locked --all-targets` clean, `clippy --locked --all-targets -- -D warnings` 0 warnings, `test --locked` **`466 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`12.22s`), release build (`4m 13s`), `--version` smoke (`yt-rs 0.1.0 (alpha, commit a7ecd0e59e48, release, x86_64-pc-windows-msvc)`).
- **CI artifact:** `yt-rs-windows-x64-ci-unsigned`, ID `17913836594`, size `7,845,626` B, SHA-256 `sha256:061d5257ffcb660517d991cb8ba5eece554dca8a51849ae90ba2fe138e4ecb15`, URL `https://api.github.com/repos/Divytech/yt-rs2/actions/artifacts/17913836594`.
- **Honest limitations:** No verified upstream Shorts-only `SearchFilter` param exists (filter bar keeps `All | Videos | Channels | Playlists | Live` plus genuine upstream topic chips); `VideoCard` carries no description field (horizontal video rows retain genuine existing fields); offline cache fallback renders card-only rows when `entries` is empty; `discovery.search_flat` remains maintained for FP4.5D.11A.1 backend tests.
- **Windows manual checklist:**
  - Verify Search results preserve upstream order across Video, Live, Shorts shelf, standalone Shorts, Shelf, Mix, Playlist, and Channel rows without collapsed `"Channels and playlists"` links.
  - Verify Shorts appear in portrait 2:3 `r12` shelf cards with the `24×24` red/white Shorts icon, overflow-only `30×30` prev/next arrows, 3-dot `"search"` menu, and clicking a Short opens the Shorts player with ordered shelf context.
  - Verify Playlist/Mix rows show stacked cover lips and distinct `"Playlist"`/`"Mix"` tags and badges, routing to `RemoteTarget::Playlist`; Channel rows route to `RemoteTarget::Channel`.
  - Verify Search pagination appends and deduplicates entries cleanly, shows loading spinner / failure footer cleanly, and offline card-only cache fallback renders without crashing.
  - Verify Home feed (`src/ui/home.rs`) and category chip strip remain unchanged.
- **Pending:** FP4.5D.11A.2C and FP4.5D.11A.2D remain pending. **Manual Windows verification (2026-12-26): PASS** — user manually tested and approved FP4.5D.11A.2B (code SHA `a7ecd0e59e48669bf63149284e70426291ae3bf9`, CI run `51952145990`, artifact `17913836594`).

**VERDICT: PASS** (Windows CI gates, `466/466` tests, release build, smoke check, artifact upload, and user manual verification passed).

### FP4.5D.11A.2C — Channel Feed Rendering (2026-12-26)
- **Baseline SHA:** `cb5dc19be8b335d2a0375e67a64f757a2ad1f0a8`.
- **Final code SHA:** `20ad6b388a7d613c91f81f085eb250098d5dbdfc` (run `51958255397`, `https://github.com/Divytech/yt-rs2/actions/runs/51958255397`).
- **Changed files (6 source/test + 3 docs):** `src/ui/home.rs`, `src/ui/discovery.rs`, `src/ui/components.rs`, `src/app/actions.rs`, `src/app/discovery.rs`, `src/app/tests.rs`, plus `PROGRESS.md`/`HANDOFF.md`/`KNOWN_ISSUES.md`.
- **Windows CI results:** `Dependency & License Policy Audit` **success**; `Build, Lint & Test (Windows x64)` **success** — `fmt` clean, `check --locked --all-targets` clean, `clippy --locked --all-targets -- -D warnings` 0 warnings, `test --locked` **`473 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`11.57s`), release build passed, `--version` smoke (`yt-rs 0.1.0 (alpha, commit 20ad6b388a7d, release, x86_64-pc-windows-msvc)`).
- **CI artifact:** `yt-rs-windows-x64-ci-unsigned`, ID `17915832790`, size `7,849,450` B, SHA-256 `sha256:bde1c4f93b52d8184a429e64f0feb8059bbd6c177b1d0fa7500d0df750d20c8e`, URL `https://api.github.com/repos/Divytech/yt-rs2/actions/artifacts/17915832790/zip`.
- **Windows manual checklist:**
  - Verify Channel **Home** tab renders mixed `Video`, `Live`, `Short`, `ShortsShelf`, `Shelf`, `Playlist`, `Mix`, and `Channel` items in upstream order with explicit shelf boundaries, `24×24` red/white Shorts icon, 3/2/1 landscape grid, and 5/4/3/2/1 horizontal Shorts shelf.
  - Verify Channel **Videos** and **Live** tabs render dedicated 3/2/1 responsive landscape grids with NO mixed Home shelves; verify LIVE/upcoming/replay badges and Latest/Popular/Oldest sort chips (stale cards clear immediately while reloading).
  - Verify Channel **Shorts** tab renders a vertically scrolling wrapping `2:3` `r10` portrait grid (`6/5/4/3/2/1` across widths, NOT a horizontal shelf), HQ covers, 2-line titles, genuine metadata, 3-dot context menu, and clicking a Short opens the immersive Shorts player with ordered channel Shorts context.
  - Verify Channel **Playlists** tab renders 3/2/1 large stacked-cover cards (replacing dense 6-col grid), genuine metadata, existing playlist menu, and `RemoteTarget::Playlist(id)` navigation.
  - Verify banner, avatar, Google/local subscription controls, tab bar, channel search, About dialog, Community/Posts tab, pagination/infinite scroll, scroll restoration, sidebar toggle resize, Home feed, and Search results remain unchanged.
- **Pending:** FP4.5D.11A.2D (Watch recommendations) remains pending. Low UI issue logged in `KNOWN_ISSUES.md` (loading skeleton does not match the exact new Channel page and tab layouts). **Manual Windows verification (2026-12-26): PASS** — user manually tested and approved FP4.5D.11A.2C (code SHA `20ad6b388a7d613c91f81f085eb250098d5dbdfc`, CI run `51958255397`, artifact `17915832790`).

**VERDICT: PASS** (Windows CI gates, `473/473` tests, release build, smoke check, artifact upload, and user manual verification passed).

### FP4.5D.11A.2D — Watch Page Design & Build/Test Fix (2026-12-26)
- **Baseline SHA:** `2fa6d6b` (plus `src/ui/pages.rs` `textures_delta.clear()` double-panic fix and `src/ui/shell.rs` Watch drawer stroke width + `Area` sizing-pass test fixes).
- **Windows gates:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` (`0` warnings); `cargo test --locked` **`481 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`5.38s`); `cargo build --release --locked` passed (`4m 54s`).
- **Staged EXE:** [dist/windows-fp45d11a2d/yt-rs.exe](dist/windows-fp45d11a2d/yt-rs.exe) (`19,030,016` B, SHA-256 `24DE92363817103CD8FF9E1A49ED0F74C5C42A6B1BB5C479B382E47B70346D32`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Manual Windows verification (2026-12-26):** **PASS** — user manually tested and approved FP4.5D.11A.2D and approved pushing before implementing the stacked narrow-layout Up Next responsive grid follow-up.

**VERDICT: PASS** (`fmt`, strict `clippy`, `481/481` tests, release build, staging, and user manual verification passed).

### Watch Stacked Up Next Responsive Grid with Morph Animation (2026-12-26)
- **Changed files:** [src/ui/home.rs](src/ui/home.rs) (`pub(super)` on 2 layout constants only) and [src/ui/pages.rs](src/ui/pages.rs) (base `87e2944`; uncommitted pending user test).
- **Behavior:** When Watch switches below comments (`!wide`, including narrow windows and Theater mode), Up Next renders as a responsive `3 -> 2 -> 1` card grid (`>=760`, `>=480`, `<480`), shrinking smoothly with window width, reusing `paint_home_*` cards and `draw_home_shorts_shelf`, with a `280 ms` (`MORPH_SECS`) smoothstep morph when column count changes plus an appear fade when entering stacked layout (instant under reduced motion). Wide side-by-side Up Next rail is untouched.
- **Gates:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` (`0` warnings); `cargo test --locked` **`482 passed; 0 failed`** (`5.42s`); `cargo build --release --locked` passed (`6m 55s`).
- **Staged EXE:** [dist/windows-watch-below-grid/yt-rs.exe](dist/windows-watch-below-grid/yt-rs.exe) (`19,036,160` B, SHA-256 `C4EBD1A8406A34B9868C31C1ABA5C38AC0B42D54EACAAFC5DF0C1A97D30FD519`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Manual Windows verification (2026-12-26):** **PASS** — user manually tested and approved [dist/windows-watch-below-grid/yt-rs.exe](dist/windows-watch-below-grid/yt-rs.exe) (SHA-256 `C4EBD1A8406A34B9868C31C1ABA5C38AC0B42D54EACAAFC5DF0C1A97D30FD519`) and approved pushing.

**VERDICT: PASS** (build/tests/staging and user manual verification passed).

### Watch Sidebar ↔ Below-Comments Morph Animation (2026-12-26)
- **Changed file:** [src/ui/pages.rs](src/ui/pages.rs) only (base `fdccddf`; uncommitted pending user test).
- **Behavior:** Crossing the Watch side-by-side breakpoint (`1088 px`) in either direction (`wide -> below` or `below -> wide`) now runs a synchronized `280 ms` (`MORPH_SECS`) smoothstep morph matching the Up Next grid morph — player width eases smoothly, the right rail keeps its true width and slides out/in clipped to `full` with faded divider (zero text squishing), and the below-comments Up Next grid crossfades + slides `20 px` on the same clock. Reverses smoothly mid-flight and snaps instantaneously under reduced motion.
- **Gates:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` (`0` warnings); `cargo test --locked` **`483 passed; 0 failed`** (`5.59s`); `cargo build --release --locked` passed (`7m 10s`).
- **Staged EXE:** [dist/windows-watch-sidebar-morph/yt-rs.exe](dist/windows-watch-sidebar-morph/yt-rs.exe) (`19,040,256` B, SHA-256 `A1F860349A487D677B3AA8E66EFB3D82B05DBFFE2326DB78B75BA0DC7C9C069D`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Manual Windows verification (2026-12-26):** **PASS** — user manually tested and approved [dist/windows-watch-sidebar-morph/yt-rs.exe](dist/windows-watch-sidebar-morph/yt-rs.exe) (SHA-256 `A1F860349A487D677B3AA8E66EFB3D82B05DBFFE2326DB78B75BA0DC7C9C069D`) and approved pushing.

**VERDICT: PASS** (build/tests/staging and user manual verification passed).


### FP4.7 — Aspect-Ratio-Independent Quality Selection (2026-12-27)

- **Baseline SHA:** `6f36262f676355abb88031864fd70cb2a21bf5c5` (uncommitted working tree; not pushed).
- **Changed files (13 source/test + docs):** `src/api/models.rs` (`MediaFormat.quality_tier`), `src/api/media_parse.rs` (tier helpers + both parsers + tier sort), `src/api/mod.rs` (test re-export), `src/streams/quality.rs` (tier-based variants/selection/fallback + 7 regression tests), `src/streams/abr.rs` (tier ladders), `src/streams/resolver.rs` (`available_tiers` re-export), `src/app/state.rs` (`current_quality_tier`, ABR cap, summary label, headless mirror), `src/app/runner.rs` (`playing_tier` prop), `src/ui/helpers.rs` + `src/ui/controls.rs` (badge prefers advertised tier; `WatchControls.playing_tier`), `src/ui/pages.rs` (`WatchPageProps.playing_tier`), `src/ui/mod.rs` (badge tests), `src/app/tests.rs` (tier fixtures + end-to-end regression), plus `PROGRESS.md`/`HANDOFF.md`/`KNOWN_ISSUES.md`/`docs/MIXED_FEED_BACKEND_HANDOFF.md`.
- **Behavior:** quality classification now uses the advertised quality tier (from `qualityLabel`/`format_note` when present and sane; else the conservative aspect-aware dimension classification: wider-than-16:9 → `w*9/16`, otherwise `min(w,h)`). The 2:1 reference now advertises 144p..2160p tiers (1080p = 1920x960, 2160p = 3840x1920), the 4:3 2160p stays 2160p (2880x2160), the ultrawide 2160p (3840x1608) is 2160p, square/portrait classify by the smaller dimension, and 16:9 is unchanged. Menu variants, manual selection, FP4.2 fallback, ABR comparisons/caps, stream summary, and the playing badge all use tiers; Stats for Nerds keeps the actual decoded resolution; playback/seek/buffering/live-HLS/autoplay/history-sync behavior untouched. Recorded limitation: live metadata probes of the three reference videos answered `LOGIN_REQUIRED` from the Linux sandbox IP (VisionOS + Android clients), so classification is covered by synthetic fixtures from the user-verified ladder.
- **Linux gates:** `cargo fmt --check` clean; `cargo check --locked --all-targets` clean (only the 5 pre-existing baseline Linux warnings); `cargo clippy --locked --all-targets -- -D warnings` error set byte-identical to the pristine baseline; `cargo test --locked` **`495 passed; 0 failed; 0 ignored`** (+13 tests); `cargo build --release --locked` passed (`8m 05s`); `--version` smoke `EXIT=0` (`yt-rs 0.1.0 (alpha, commit 6f36262f6763, release, x86_64-unknown-linux-gnu)`); `git diff --check` clean.
- **Windows gates:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` (`0` warnings, `14.19s`); `cargo test --locked` **`496 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`5.34s`); `cargo build --release --locked` passed (`7m 58s`); staged [dist/windows-build-6f36262f/yt-rs.exe](dist/windows-build-6f36262f/yt-rs.exe) (`19,043,328` B, SHA-256 `B7676DDA513649DC01E7340CFB407A65B0DE61B2165D7F3B2A8DA8C38F85A099`).
- **Manual Windows verification (2026-12-27):** **PASS** — user manually tested and approved **FP4.7** and approved pushing.

**VERDICT: PASS** (Linux & Windows automated gates, `496/496` tests, release build, staging, and user manual verification passed).

### FP4.7 Task B — Mixed-Feed Backend Completeness Across Discovery Categories (2026-12-27)

- **Baseline SHA:** `6f36262f676355abb88031864fd70cb2a21bf5c5` (same working tree; not pushed).
- **Confirmed findings:** the backend already preserves genuine typed mixed entries for every sidebar category — Music/Gaming/Live browse topic channels (channel-mode parse), Podcasts/Subscriptions browse feeds (feed-mode parse, identical to Home), all through the same FP4.5D.11A.1 typed walk that sets `page.entries` for every route; the app accumulates them with stable-identity dedup for all `Route::Feed(tab)` tabs; continuations keep types/order/page-token; route snapshots replay them; offline cache rows are card-only by design (legacy fallback shape, unchanged compatibility). **No backend rewrite was needed and none was made** — only `DiscoveryState.loaded` widened to `pub(super)` for tests.
- **Changed files (2 source/test + docs):** `src/api/discovery.rs` (+1 API regression test), `src/app/discovery.rs` (visibility only), `src/app/tests.rs` (+4 regressions), plus `docs/MIXED_FEED_BACKEND_HANDOFF.md` §10 (frontend handoff for category feeds) and the three progress docs.
- **Linux gates:** shared with the FP4.7 run above — `fmt` clean, `check` clean (pre-existing baseline warnings only), `clippy -D warnings` byte-identical to the pristine baseline, `cargo test --locked` **`495 passed; 0 failed`**, release build, `--version` smoke, `git diff --check` clean.
- **Manual Windows verification (2026-12-27):** **PASS** — user manually tested and approved **FP4.7 Task B** on [dist/windows-build-6f36262f/yt-rs.exe](dist/windows-build-6f36262f/yt-rs.exe) (SHA-256 `B7676DDA513649DC01E7340CFB407A65B0DE61B2165D7F3B2A8DA8C38F85A099`) and approved pushing.

**VERDICT: PASS** (targeted-test verification, no rewrite; Linux & Windows automated gates, `496/496` tests, release build, staging, and user manual verification passed).

### FP4.5D.11A.2E — Sidebar Category Mixed Feeds (Music, Gaming, Live, Podcasts) (2026-12-27)

- **Baseline SHA:** `6f36262f676355abb88031864fd70cb2a21bf5c5` (uncommitted working tree; no git operations performed).
- **Changed files (8 source/test + 3 docs):** `src/ui/home.rs` (salted shared category renderer, `RetryBrowse` footer action, +4 unit tests), `src/ui/mod.rs` (export), `src/ui/helpers.rs` (`UiAction::RetryBrowse`), `src/app/actions.rs` (Retry clears failed latch then loads next), `src/app/discovery.rs` (`is_mixed_feed_route`, chip/fragment preservation, `auto_page` extension), `src/app/state.rs` (`failed_continuation` latch on append error for mixed routes), `src/app/runner.rs` (category `Route::Feed` dispatch through `category_feed_page` + filter/fallback), `src/app/tests.rs` (+4 integration tests), plus `PROGRESS.md`/`HANDOFF.md`/`KNOWN_ISSUES.md`.
- **Behavior:** Music, Gaming, Live, and Podcasts now consume `discovery.page.entries` via the approved Home mixed-feed renderer with a per-category id salt: responsive 3/2/1 video grid, Shorts shelves, Playlist/Mix/Channel cards, generic titled shelves, single-line horizontally scrollable backend chips, upstream ordering/shelf boundaries, and card interactions preserved. Manual Load More buttons are removed; automatic bottom-proximity pagination uses the existing `LoadMoreBrowse` path with guards for in-flight duplicates, consumed/repeated tokens, failed tokens, and failed-continuation latches. `Retry` appears only on pagination failure and emits `RetryBrowse` so the same token can be re-armed once without automatic retry loops. Per-category scroll/chip/Shorts/auto-load state and Back/Forward snapshot restore are isolated by salt; offline card-only cached responses with empty `entries` fall back to the legacy card grid with the offline notice. `HomeFeedProps` and shared `draw_home_*` signatures are unchanged; backend parsing/networking/cache schema and all out-of-scope pages are untouched.
- **Windows gates (final edit):** `cargo fmt --check` clean; `cargo check --locked --all-targets` clean; `cargo clippy --locked --all-targets -- -D warnings` (`0` warnings, `6.21s`); `cargo test --locked` **`504 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`5.76s`); `cargo build --release --locked` passed (`4m 44s` final; `4m 49s` first).
- **Staged EXE:** [dist/windows-fp45d11a2e/yt-rs.exe](dist/windows-fp45d11a2e/yt-rs.exe) (`19,072,000` B, SHA-256 `9827924B7E8FABCFB79841CB53778FF08C7F0340359356ACC330304A42154B42`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`). `--version`: `yt-rs 0.1.0 (alpha, commit d633aefe9427, release, x86_64-pc-windows-msvc)` (cached incremental `build.rs` SHA). `--probe`: default query resolved `5C_HPTJg5ek` (`Rust in 100 Seconds — Fireship`), `22` video streams, `45` audio streams, HLS manifest present, `1` caption, video/audio reachability HTTP `206` (`1024` bytes each), exit `0`.
- **Manual Windows checklist:**
  - Open Music, Gaming, Live, and Podcasts from the sidebar; verify mixed content (videos/live, Shorts shelves, Playlist/Mix cards, Channel cards, generic titled shelves) renders in upstream order with shelf boundaries, responsive 3/2/1 grid, working Playlist/Mix/Channel/Short card interactions and navigation.
  - Verify category chips render in a single horizontally scrollable row with overflow arrows and selection updates; no legacy `Channels and Playlists` collapsible section or manual `Load More` button appears.
  - Verify scrolling near the bottom auto-loads the next page once with a spinner, ignores duplicate requests, stops on repeated/exhausted tokens, shows `Retry` only after an append failure, and clicking `Retry` retries once without a loop.
  - Verify switching categories, Back/Forward scroll and content restoration, Refresh, local filters (hide Shorts/watched/upcoming/blocked channels/keywords + bypass), and offline cached card-only fallback with its notice.
  - Verify Home, Search, Channel tabs, Watch recommendations, Subscriptions, History, Watch Later, Settings, auth, mini-player/PiP, Shorts player, and playback remain unchanged.
- **Manual Windows verification (2026-12-27):** **PASS** — user manually tested and approved **FP4.5D.11A.2E** on [dist/windows-fp45d11a2e/yt-rs.exe](dist/windows-fp45d11a2e/yt-rs.exe) (SHA-256 `9827924B7E8FABCFB79841CB53778FF08C7F0340359356ACC330304A42154B42`, `504/504` tests). Logged **enhancement (not a bug)** in [KNOWN_ISSUES.md](KNOWN_ISSUES.md) to add/expand scroll-to-load more content on Music, Gaming, Live, and Podcasts. Out of scope: Subscriptions/History/Watch Later legacy account pages, offline cache format changes.

**VERDICT: PASS** (Windows automated gates, `504/504` tests, release build, `--version` & `--probe` smoke, staging, and user manual verification passed).

### FP4.5D.12A — Channel Loading Skeleton Layout Fix (2026-12-27)

- **Baseline SHA:** `6c63ada4f76588f8ccd0d7e28285bc01d0334fa9` (uncommitted working tree; no git operations performed).
- **Changed files (3 source/test + 3 docs):** `src/ui/components.rs` (removed unused `skeleton_home_inline`), `src/ui/home.rs` (`skeleton_home_mixed(ui, avail_w, rows)` parameterized, gap only between rows, Home unchanged at `rows = 2`), `src/ui/discovery.rs` (Channel header/tab/grid skeleton rewrite + 4 focused `fp45d12a` tests), plus `PROGRESS.md`/`HANDOFF.md`/`KNOWN_ISSUES.md`.
- **Behavior:** Initial Channel loading shows a header skeleton aligned with the real banner/avatar/title/meta/description/action pills, the bottom-aligned tab bar (with overflow-safe search toggle) and a 2-row active-tab content skeleton. Once the header is loaded, tab switches and sort/filter chips keep the loaded header/tabs/chips steady and show only a 2-row active-tab skeleton below the `12 px` content spacer. Active-tab skeleton dispatch: Home/Videos/Live/Posts/Other use `home::skeleton_home_mixed` (`3/2/1` landscape `16:9` cards, `16 px` column / `28 px` row gaps); Shorts uses the dedicated wrapping `6/5/4/3/2/1` portrait `2:3` grid (`10 px` radius, `12 px` column / `25 px` row gaps, meta bars aligned to the real clamped 2-line title + meta geometry); Playlists mirrors the `3/2/1` stacked-cover card (`10 px` cover / `11 px` cap radii, `16 px` column / `28 px` row gaps, trailing `28 px` matching `channel_playlist_grid`). Loading-more footer places one skeleton row at the next grid row using the active tab's gap (`0` extra for Playlists because its real grid already leaves `28 px`), preserving the legacy Posts-only spinner. Reuses existing shimmer helpers and reduced-motion behavior; no new animation system. No backend parsing/networking/pagination, completed Channel content layout, Home/Search/Watch, category feeds, Channel navigation/subscriptions, playback/quality, Settings, or unrelated animation changes.
- **Windows gates (final edit):** `cargo fmt --check` clean; `cargo check --locked --all-targets` clean; `cargo clippy --locked --all-targets -- -D warnings` (`0` warnings); `cargo test --locked` **`508 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`5.40s`, +4 tests); `cargo build --release --locked` passed (`4m 52s`).
- **Staged EXE:** [dist/windows-fp45d12a/yt-rs.exe](dist/windows-fp45d12a/yt-rs.exe) (`19,072,000` B, SHA-256 `31682768EAA47BAE668C5E6A1CB1CED1A21E634E231C8F412C7E0F627285997D`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`). `--version`: `yt-rs 0.1.0 (alpha, commit d633aefe9427, release, x86_64-pc-windows-msvc)` (cached incremental `build.rs` SHA), exit `0`. `--probe`: default query resolved `5C_HPTJg5ek` (`Rust in 100 Seconds — Fireship`), `22` video streams, `45` audio streams, HLS manifest present, `1` caption, video/audio reachability HTTP `206` (`1024` bytes each), exit `0`.
- **Manual Windows checklist (PENDING):**
  - Open a Channel you have not visited yet: verify the initial loading layout shows banner, avatar, info bars, action pills, tab bar (with or without search toggle as fits), and a 2-row landscape Home skeleton without jumping into a differently shaped layout when the real header loads. Check both signed-out (1 action pill) and signed-in (2 action pills).
  - Switch between Channel tabs (Videos, Live, Shorts, Playlists) and sort/filter chips: verify the loaded banner/avatar/title/meta/actions/tabs/chips remain steady and only the content region shows the matching active-tab skeleton for 2 rows.
  - Compare skeleton columns/card shapes to the real grids across window widths: Videos/Live landscape `3/2/1`; Shorts portrait `6/5/4/3/2/1` with 2-line/title+meta bar spacing; Playlists stacked-cover `3/2/1`. Compare row/card spacing before and after content arrives; verify no large layout jump.
  - Scroll to load more on Videos, Shorts, and Playlists: verify the 1-row footer skeleton aligns where the next grid row would start (no doubled `28 px` gap on Playlists); verify Posts-only loading spinner behavior is unchanged.
  - Verify reduced-motion mode renders static/faint placeholders without new animation, and dark/light themes remain legible.
  - Verify completed Channel content, Home, Search, Watch, sidebar category feeds, Channel navigation/subscriptions, playback/quality, Settings, and unrelated animations are unchanged.
- **Manual Windows verification (2026-12-27):** **PASS** — user manually tested and approved **FP4.5D.12A** (`WIN-FP4.5D11A2C-001`) on [dist/windows-fp45d12a/yt-rs.exe](dist/windows-fp45d12a/yt-rs.exe) (SHA-256 `31682768EAA47BAE668C5E6A1CB1CED1A21E634E231C8F412C7E0F627285997D`, `508/508` tests) and approved pushing.

**VERDICT: PASS** (Windows automated gates, `508/508` tests, release build, `--version` & `--probe` smoke, staging, and user manual verification passed).

## Signed-out Home Feed — Part A backend + region contract (2026-12-27)

Base: `main` at `95bf98d76ed39c19c069fe08733dc0393d4bf0bb` plus the Part A
working tree this ZIP was built from. Part A is **backend and configuration
only**: no UI redesign, no playback/scrolling/animation changes, no
Google-account changes, no new dependencies. FP4.5D.12B (scroll fix) remains
OPEN at 0% and is untouched.

### 1. Content-region configuration contract

Precedence (applied once in `YtApp::new` via `api::region::resolve_region`):

1. **Manual override** — `GlobalConfig.content_region: Option<String>`
   (app-level config file, `None` = automatic; **no settings UI writes it yet**;
   validated by `sanitized()`: only assigned ISO 3166-1 alpha-2 codes survive,
   case-insensitive, `UK` folds to `GB`, anything else reverts to automatic).
2. **Detected system country** — `api::region::detect_system_region()`:
   Windows calls native `GetUserDefaultGeoName` (kernel32, the same raw
   `#[link]` FFI pattern `win_shell.rs` already uses; no new crate); other
   platforms parse the regional locale env (`LC_ALL` > `LC_MESSAGES` > `LANG`
   > `LC_CTYPE`, e.g. `en_IN.UTF-8` → `IN`; `C`/`POSIX`/region-less/script-tagged
   locales yield none). No GPS, no external IP-geolocation service, no extra server.
3. **Safe fallback** — `api::region::FALLBACK_REGION` = `"US"` (also applied
   whenever `InnerTubeSession::set_content_region` receives an invalid value).

Where it applies:

- `InnerTubeSession` carries the resolved region (`content_region()`,
  `set_content_region()`). `post_web` sends `gl = <region>` **only for
  signed-out requests**; signed-in requests keep the exact previous fixed
  `"US"`. This covers signed-out discovery (`browse` Home/categories/channel,
  `search`, `next`, `navigation/resolve_url`) and is the hook for the future
  guest recommendation flow.
- **Unchanged by design:** the playback resolver's own `gl: "US"` client
  contexts (`src/streams/resolver.rs`), authentication/cookie handling, and
  all signed-in recommendation behaviour.
- **Compatibility:** existing profiles/configs are untouched —
  `content_region` is a new optional GlobalConfig field (`#[serde(default)]`),
  no DB schema change, no portability change. Offline feed cache keys remain
  per-tab and signed-out-state-scoped (`feed:home_public`, …); a changed
  region may serve previously cached cards until expiry (documented, unchanged
  cache schema).
- Validation is centralized in `api::region::normalize_region` (249 assigned
  codes embedded; UN M.49 numeric answers like `244` rejected) — reuse it for
  any future settings UI; do not hand-roll another validator.

### 2. Guest Home backend-state contract (Part B consumption)

The old behavior — redirecting an empty signed-out Home response to Music
Discover — is **removed**. The user stays on Home in every case; the existing
"No videos to show" surface renders until Part B replaces it.

Read the states from `src/app/guest_home.rs` (methods on `YtApp`):

| API | Meaning |
| --- | --- |
| `guest_home_signals() -> GuestHomeSignals` | Per-signal availability: `GuestSignal::{Unavailable, Empty, Present}` for `history` and `subscriptions`. |
| `guest_home_state() -> GuestHomeState` | The four required combinations — `NoLocalSignals` (no local history AND no local subscriptions; the future welcome-screen state), `HistoryOnly`, `SubscriptionsOnly`, `HistoryAndSubscriptions` — plus `NeedsSignals` while the signals cannot be read or trusted. |
| `guest_home_empty() -> bool` | The explicit empty Home state for the welcome screen: signed out, still on Home, the public Home response settled successfully (not loading, not failed) with no renderable cards after the existing local filters, no error surfaced, and both local sources genuinely empty. |

Invariants Part B must preserve:

- **Unknown ≠ empty.** `Unavailable` / `NeedsSignals` cover: storage snapshot
  still loading, storage unavailable, probe not yet answered or failed
  (failed probes stay silent by design), and watch-history recording disabled.
  Never render the welcome screen on top of them.
- **Privacy.** Private sessions (`private_mode` or `private_route`) never claim
  profile data as guest signals — the probe is skipped and signals read
  `Unavailable`.
- **Profile isolation.** Signals come only from the active profile
  (`StorageCmd::ProbeGuestHome { epoch: profile_epoch, profile_id }`; answers
  whose epoch no longer matches are dropped; `clear_profile_view` resets them
  to unknown).
- **Live answers.** The probe is a pair of COUNT queries
  (`repo_library::library_counts`), fired on every signed-out Home activation
  (`open_discovery` top + the deferred post-snapshot `refresh_discovery`
  path). Do not back it with `lib.watched_ids` (completed-watches only) or
  `lib.history_items` (search-filtered view).
- **Public feed preservation.** When local signals exist, any valid public
  Home response keeps rendering until Part B supplies personalized
  recommendations. `guest_home_empty()` is false whenever any local signal
  exists (even with an empty public response) — Part B owns that state's
  content then.
- Known limitation for Part B: a profile switch while sitting on Home leaves
  the signals `NeedsSignals` until the next Home activation (re-probe). Mid-session
  mutations while on Home are picked up the same way.

### 3. Part B boundaries (NOT implemented here)

No recommendation ranking, no multi-source recommendation fetching, no
welcome-screen UI, and no settings UI for the region override exist in
Part A. `guest_home_empty()`/`guest_home_state()` currently have no production
consumer — they are the tested backend contract for Part B (hence the
documented `#[allow(dead_code)]` on `app::guest_home`).

### 4. Regression coverage (16 new tests)

Region: normalization/validation (`UK`→`GB`, `XX`/`USA`/`244`/malformed
rejected, whitespace trimmed), all 249 assigned codes round-trip, regional
locale parsing, pure `GetUserDefaultGeoName` buffer extraction, precedence
(manual > detected > fallback). Config: legacy JSON (no `content_region`)
loads as automatic; invalid values revert to automatic; save/load round-trip.
Wire: loopback InnerTube server asserting request `context.client.gl` for
signed-out (configured region) vs signed-in (`US`) and invalid-region fallback.
Guest Home: the four combinations; profile isolation; loading/storage/private
never empty; disabled history ≠ empty; the explicit empty Home state
(settled + empty public response + no local signals, false while
loading/on error/with cards/with signals); signed-in Home unchanged; e2e
navigation now stays on Home (redirect removed). The headless constructors
intentionally leave the region on the safe `US` default so tests stay
deterministic regardless of the sandbox locale.

### 5. Verification status

Linux sandbox gates at the final edit: `cargo fmt --check` clean;
`cargo check --locked --all-targets` clean apart from 8 pre-existing baseline
warning lines; `cargo clippy --locked --all-targets -- -D warnings` identical
to the pristine baseline (the 5 known Linux-only dead-code/unused-import
errors in `src/platform/win_shell.rs` / `src/ui/mod.rs`; zero new
diagnostics); `cargo test --locked` `523 passed; 0 failed` (baseline runs
`507` on Linux); `cargo build --release --locked` passed with the documented
environment-only memory fallback (`CARGO_PROFILE_RELEASE_LTO=off`,
`CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`; production profile untouched).

Windows gates (2026-12-27, after fixing 2 Windows-only Clippy errors in
`src/api/region.rs`: `//` comment on `extern "system"` block and
`#[cfg(any(not(windows), test))]` on `region_from_locale`): `cargo fmt --check`
clean; `cargo clippy --locked --all-targets -- -D warnings` `0` warnings / `0`
errors; `cargo test --locked` `524 passed; 0 failed; 0 ignored` (`5.38s`);
`cargo build --release --locked` passed (`7m 14s`, full `fat` LTO release
profile). Staged `dist/windows-signedout-home-part-a/yt-rs.exe` (`19,085,312`
B, SHA-256 `BFEA4EA19121A2AF33D0C34D3BB3ECBD1BE893385A2A4B08C07FB8531ED0CB6E`)
beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256
`0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
`--version` exited `0` (note cached `build.rs` SHA `d633aefe9427`).
**Manual Windows verification (2026-12-27): PASS** — user manually tested and
approved **Signed-out Home Feed — Part A** and approved pushing.

**VERDICT: PASS** (Windows automated gates, `524/524` tests, release build,
staging, `--version` smoke, and user manual verification passed).

## Signed-out Home Feed — Part B1: the initial personalized guest Home feed (2026-12-27)

Base: `main` at `b44ed41d7ad39174c3b434b9c7a13153b9be65b2` (Signed-out Home
Feed Part A, Windows-verified) plus the Part B1 working tree this ZIP was
built from. Part B1 is **backend only**: no new UI (the existing mixed Home
renderer surfaces the feed), no playback/scrolling/animation changes, no
persistent recommendation caching, no pagination (the guest feed carries no
continuation), no new dependencies. FP4.5D.12B (scroll fix) remains OPEN at
0% and is untouched.

### 1. What B1 delivers

The signed-out Home is now the **personalized guest feed**, built from the
active profile's local signals through Part A's states
(`YtApp::guest_home_state()`, `src/app/guest_home.rs` — reused, not
reimplemented):

| Part A state | B1 Home content |
| --- | --- |
| `NoLocalSignals` | The explicit empty Home state (`YtApp::guest_home_empty()`): the user stays on Home, the public response settles (chips kept), **no cards are applied — no unrelated generic recommendations are ever populated**. The Part B2 welcome screen owns this region. |
| `NeedsSignals` | The public Home feed keeps rendering exactly as in Part A (loading / storage trouble / private sessions / disabled history are never emptiness). |
| `HistoryOnly` | Genuine related recommendations of a bounded set of recent watched videos. |
| `SubscriptionsOnly` | Recent uploads from locally subscribed channels, via the existing subscription-feed refresh + storage rows. |
| `HistoryAndSubscriptions` | Both sources combined, balanced. |

The public `FEwhat_to_watch` fetch still fires on Home activation (it also
settles the loaded state and keeps the offline cache warm), but for states 2–4
its cards are **discarded at apply time** — the guest feed owns the Home
content (`BgMessage::Feed` handler gate, `src/app/state.rs`). The public
fetch's error is swallowed for those states (the guest sources surface their
own honest failures). `FeedCached` (offline) is untouched: a cached public
feed still renders while checking for updates (Part A invariant).

### 2. Source selection, request budget, ranking

New small dedicated module **`src/app/guest_feed.rs`** (controller +
generation guards + pure ranking functions), with:

- **Related source (history)**: `StorageCmd::GuestHistorySeeds` reads the 3
  most recently watched video ids (`repo_library::guest_history_seeds`, B1's
  recency-is-relevance proxy) plus a bounded 250-id on-device watched filter
  set (`guest_watched_ids`). `Backend::fetch_guest_related` then issues one
  `InnerTubeSession::fetch_related_entries_batch` (≤4 seeds honored) where
  each seed is a single watch-page `next` metadata request — **the playback
  stream resolver is never invoked**, and the only local data sent to YouTube
  is one seed `videoId` per request (never the complete history). Per-seed
  failures degrade gracefully (empty contribution); all seeds failing is an
  honest `Err`. `gl` comes from Part A's content region automatically
  (signed-out `post_web`).
- **Subscriptions source**: `StorageCmd::GuestSubFeed` reads cached
  `subscription_feed` rows (the existing `list_subscription_feed` query, 24
  rows) plus the bounded channel list to re-check
  (`guest_sub_refresh_channels`: oldest-checked first, 12 channels), then
  triggers the **existing** `Backend::refresh_local_subscriptions` path; when
  it finishes (`SubscriptionRefreshFinished`) the rows are re-read so the feed
  reflects fresh uploads.
- **Ranking/mixing** (pure functions, directly unit-tested): related — seeds
  in recency order, upstream order inside each seed, ≤8 kept per seed, ≤24
  total; sub uploads — latest-first, ≤18 total; combined — balanced
  round-robin interleave (related first, then one upload at a time) with a
  cross-source stable-identity dedup (`FeedEntry::dedup_key`), a per-channel
  diversity cap (≤3 entries per channel) and a total bound of 36. Already
  watched videos are removed locally — top-level entries **and shelf
  internals** (emptied shelves are dropped); genuine upstream shelf
  boundaries, Shorts shelves, playlists, mixes, live and channel entries pass
  through unchanged.
- **Apply**: the settled feed lands on the existing mixed-feed surfaces —
  `discovery.page.entries` (authoritative typed ordered entries) plus the
  `feed_cards` video-only projection (legacy fallback); no continuation, no
  chips. The existing local content filters keep applying at render time.

### 3. State, privacy and staleness

- **Generation guards**: every build bumps `GuestFeedState::request_gen`;
  answers carrying an older generation are dropped (route re-activations
  cancel in-flight builds). Every answer is additionally checked against the
  account epoch, profile epoch, the route (must still be Home) and the
  signed-out + non-private state — stale answers following an account or
  profile switch are rejected outright.
- **Profile isolation**: all seeds/rows/refresh reads are profile-scoped
  storage commands; `clear_profile_view` (called on every profile switch,
  profile deletion and backup restore) resets the in-flight build and the
  applied-state memory with the previous profile.
- **Private mode**: private sessions never start a build (signals stay
  `Unavailable`/`NeedsSignals`) and never apply one; the public feed renders.
- **Disabled history**: the history signal reads `Unavailable` → state
  `NeedsSignals` (Part A contract) → no personalization; the public Home
  renders unchanged.
- **Failure honesty**: a storage or network failure never reads as an empty
  profile — the sub-feed read failure and the seeds read failure fail their
  sources; an all-channels-failed refresh with nothing cached is a network
  failure; when the whole feed would be empty *and* a source failed, the
  error surfaces through the existing error surface (so `guest_home_empty()`
  stays false). A partial failure with content from the other source
  renders that content silently.
- **No shared-cache pollution**: the guest flow never writes the public feed
  cache (only the public fetch does, with public cards as before).

### 4. Superseded Part A transitional invariants (deliberate B1 changes)

- *"Any valid public Home response keeps rendering until Part B supplies
  personalized recommendations"* — Part B (B1) now supplies them: for
  `HistoryOnly`/`SubscriptionsOnly`/`HistoryAndSubscriptions` the public
  cards are discarded at apply time (the public fetch itself still runs; see
  limitations).
- *"`guest_home_empty()` is false whenever any local signal exists (even
  with an empty public response)"* — still true.
- *"A public response with cards is not the empty state"* — for
  `NoLocalSignals` it now **is** the empty state by design (REQUIRED
  BEHAVIOUR 1: no unrelated generic recommendations); the updated Part A
  regression asserts the new contract.

### 5. Known limitations (documented for Part B2)

- The public `FEwhat_to_watch` request still fires on every signed-out Home
  activation even when its cards are then discarded (one extra request;
  B2 may defer it until the guest state is known).
- A guest build is only re-evaluated when the Part A **state** changes
  (probe answers / route activation / refresh), not when the underlying
  history rows change mid-visit; the newest watches land on the next Home
  activation.
- Sub-feed rows are plain `FeedEntry::Video` mappings (the cached rows carry
  no live/short classification); related entries keep all genuine types.
- The per-channel cap bypasses shelves/playlists/mixes (no single channel
  identity), and `guest_home_empty()` remains consumed only by tests (the
  B2 welcome screen is its production consumer) — hence its method-level
  `#[allow(dead_code)]`.

### 6. Contract required by Part B2 (frontend)

- **Read the feed** from the existing surfaces: `discovery.page.entries`
  (typed `FeedEntry`s, mixed-content renderer) with `feed_cards` as the
  legacy video-only projection; `loading_list` is the loading surface; no
  continuation — no Load-more for the guest feed in B1.
- **The empty state** is `YtApp::guest_home_empty()` (Part A contract,
  unchanged): render the welcome screen there.
- **B1 keeps a test seam**: headless apps (`new_headless*`) stub the two
  guest network transports (`YtApp::guest_stub_transports`, `#[cfg(test)]`)
  and answer them through `BgMessage::GuestRelated` /
  `SubChannelRefreshed`+`SubscriptionRefreshFinished` injections — B2 UI
  tests should do the same rather than hitting the network.
- Budgets (storage): seeds 3, watched filter 250, sub rows 24, guest refresh
  channels 12; ranking: 8/seed, 24 related, 18 subs, 3/channel, 36 total.
  Tune in `src/app/guest_feed.rs` / `src/storage/worker.rs` if B2's design
  needs more.

### 7. Verification status

Linux sandbox: `cargo fmt --check` clean; `cargo check --locked --all-targets` shows only
the 8 pre-existing baseline warning lines; `cargo clippy --locked
--all-targets -- -D warnings` fails with exactly the 5 known Linux-only
baseline errors (`src/platform/win_shell.rs` dead code ×4,
`src/ui/mod.rs` unused import ×1) — zero new diagnostics; `cargo test
--locked` **539 passed; 0 failed** (`+16` new focused tests: 4 pure ranking
tests in `app::guest_feed`, 1 loopback wire test in `api::innertube` asserting
`next`-only traffic + graceful degradation, 11 app-level flow tests covering
the four combinations, source selection, bounded seeds, related/sub refresh
apply, balanced mixing, stale rejection (generation / profile / account /
route), private mode, disabled history, network/storage failures, signed-in
Home unchanged, public-error gating and refresh restart);
`cargo build --release --locked` passed with the documented environment-only
memory fallback (`CARGO_PROFILE_RELEASE_LTO=off`,
`CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`; production profile untouched).

Windows gates (2026-12-27, zero source edits needed): `cargo fmt --check`
clean; `cargo clippy --locked --all-targets -- -D warnings` `0` warnings / `0`
errors (`48.57s`); `cargo test --locked` **`540 passed; 0 failed; 0 ignored`**
(`5.47s`); `cargo build --release --locked` passed (`6m 30s`, full `fat` LTO
release profile). Staged `dist/windows-signedout-home-part-b1/yt-rs.exe`
(`19,197,440` B, SHA-256
`E94CB08D4BDC3C5012E18B3FE07AA23FE0B7E1A799726A646A5900D39AE92CD2`) beside
pinned `libmpv-2.dll` (`123,267,584` B, SHA-256
`0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
`--version` exited `0` (note cached `build.rs` SHA `d633aefe9427`).
**Manual Windows verification (2026-12-27): PASS** — user manually tested and
approved **Signed-out Home Feed — Part B1** and approved pushing.

**VERDICT: PASS** (Windows automated gates, `540/540` tests, release build,
staging, `--version` smoke, and user manual verification passed).

## Signed-out Home Feed — Part B2: pagination, caching, private-mode correction & guest avatars (2026-12-28)

Base: `main` at `112b96e2f4a4b7ac2949228e6a7eed5691d6a833` (Signed-out Home
Feed Part B1, Windows-verified) plus the Part B2 working tree this ZIP was
built from. B2 is backend + feed mechanics: no new UI layout (the existing
mixed Home renderer surfaces everything), no playback/scrolling/animation
changes, no new dependencies. FP4.5D.12B (scroll fix) remains OPEN at 0% and
is untouched.

### 1. The B1 manual-verification findings and what changed

| B1 finding | B2 behavior |
| --- | --- |
| Private mode kept previous recommendations until a manual Home refresh | Entering private removes them **immediately**: rendered Home content cleared + anonymous public Home re-fetch, in-flight build/pagination session/recommendation cache dropped (generation bump rejects late answers; the message handlers reject private sessions outright), and every Home route snapshot that would restore guest content is dropped — from any route. Leaving private re-probes and rebuilds **without a manual refresh**. |
| Related recommendations "limited results" | Initial budgets raised (4 seeds × 12 kept, ≤36 related, ≤48 combined) and the feed pages: genuine per-seed related continuations plus advancement to further eligible history seeds (bounded pool of 12). |
| Subscription recommendations "only three videos appeared" | The per-channel cap relaxes to 12 when at most two distinct channels make up the feed/window (a one-channel subscription is a legitimate feed of its own), and pagination appends further cached-row windows (on-device, no network) plus channel-batch advancement. |
| Several guest cards displayed generic letter avatars | Sub-feed rows now carry their channel's genuine cached avatar (`subscriptions.avatar_url`, maintained by the existing channel-refresh path); related entries missing upstream artwork are backfilled from the same store (shelf internals included). Zero per-video requests; the generic initial remains only when no genuine artwork is known. |

### 2. Pagination contract (infinite scrolling)

- The Home's existing near-bottom auto-load (`UiAction::LoadMoreBrowse` →
  `load_next_browse_page`) routes to the guest pagination session when the
  guest feed owns the Home (`guest_feed_owns_pagination`); the public browse
  continuation is never consulted and **`discovery.page.continuation` is
  never populated with guest tokens** — the UI signal is the separate
  `HomeFeedProps.guest_more` flag (+ `pagination_failed` OR-guest), so no
  marker can ever be mistaken for a public continuation token.
- **Related source:** per-seed `GuestSeedCursor` holds the *genuine upstream*
  token (`api::innertube::fetch_related_page` returns the watch page's own
  related continuation; `fetch_related_continuation` pages it through the
  same `next` continuation path the Watch page uses). A repeated token / 3
  consumed pages / 2 consecutive empty pages exhaust a seed → advance to the
  next eligible seed (pool order = recency). Failed steps surface the
  existing Retry footer (`guest_feed_retry_clear` on `RetryBrowse`); the
  failed token is only consumed when its page answers, so Retry re-requests
  the same step.
- **Subscriptions source:** cached-row windows append instantly (on-device);
  row exhaustion advances to other eligible subscribed channels through the
  existing `refresh_local_subscriptions` path (≤3 batches/≤36 channels per
  session) with a re-read after each batch. An all-channels-failed advance
  batch is a network failure (Retry), never honest exhaustion.
- **Per step:** one source only, alternating (`last_source` round-robin);
  watched-filtered, stable-identity-deduped against everything applied,
  per-channel capped (3 per batch, relaxed to 12 for ≤2-channel windows),
  cumulative ceiling 24/channel, window ≤12, total ≤`MAX_BROWSE_ITEMS`.
  Existing entries are preserved in order on append.
- **Honesty:** exhaustion reports "End of feed" (`guest_feed_more_available`
  false); nothing is fabricated and no unrelated content is fetched. A
  storage failure on a pagination re-read surfaces Retry (never emptiness).

### 3. Caching contract

`GuestFeedCache` (in-memory, `YtApp.guest_feed.cache`): {profile_id, region,
state, entries, session}. Written at settle, mirrored on every append;
consumed by `maybe_start_guest_feed` on a fresh Home open (instant apply +
pagination-session restore + an on-device seeds re-read that also removes
newly-watched entries). Never shared with the public feed cache. Dropped on:
private-mode entry, profile switch (`clear_profile_view`), history clearing
(`ClearAllHistory`), real subscription changes (`SubscriptionsChanged` — the
guest refresh itself stays quiet) and explicit refresh (`RefreshBrowse`
clears it so the rebuild refetches). Key mismatches (profile/region/state)
never serve. Private sessions and disabled history never read/write it (the
whole flow is state-guarded upstream).

### 4. Test seam for future parts (unchanged + additions)

- Headless apps stub the guest transports (`guest_stub_transports`) and
  answer through `BgMessage::GuestRelated` / the new
  `BgMessage::GuestRelatedContinuation` /
  `SubChannelRefreshed`+`SubscriptionRefreshFinished` injections — B3-style
  UI tests should do the same. The helper `open_home_for_pagination`
  activates the Home discovery owner the way the production boot does
  (the headless constructor skips `activate_route`).
- Budgets (storage): seed pool 12 (initial batch 4), watched 250, sub rows
  96, refresh 12 channels/batch ≤3 batches; ranking: 12/seed, 36 related,
  18 subs, 48 combined, 3/channel (12 for ≤2-channel feeds), append window
  12, ≤3 continuation pages/seed, ceiling 24/channel. Tune in
  `src/app/guest_feed.rs` / `src/storage/worker.rs`.

### 5. Verification status

Linux sandbox: `cargo fmt --check` clean; `cargo check --locked --all-targets`
only the 8 pre-existing baseline warning lines; `cargo clippy --locked
--all-targets -- -D warnings` error set **byte-identical to the pristine
`112b96e` baseline** (git-worktree comparison; the 5 known Linux-only errors,
zero new diagnostics); `cargo test --locked` **553 passed; 0 failed** (`+14`
over B1's 539: 11 app-level flow tests — immediate private removal +
reevaluation-on-exit, off-route private snapshot dropping, related
continuation appending/dedup/seed advancement/token-loop exhaustion, stale
continuation rejection (generation/profile/route), pagination failure +
Retry recovery, subs cached-row windows + honest exhaustion, cache
isolation/invalidation (region key, profile switch, history clear,
subscription change), cache pagination-progress restore, sub-row avatar
artwork, related-entry avatar backfill, bounded seed budget — and 3 pure
ranking tests in `app::guest_feed`); `cargo build --release --locked` passed
with the documented environment-only memory fallback.

Windows gates (2026-12-28, zero source edits needed): `cargo fmt --check`
clean; `cargo clippy --locked --all-targets -- -D warnings` `0` warnings / `0`
errors (`34.41s`); `cargo test --locked` **`554 passed; 0 failed; 0 ignored`**
(`5.24s`); `cargo build --release --locked` passed (`5m 15s`, full `fat` LTO
release profile). Staged `dist/windows-signedout-home-part-b2/yt-rs.exe`
(`19,306,496` B, SHA-256
`589995C95DB238EF75795C1D7B62CA3655A717B1A74B77964C0C18648A30A89E`) beside
pinned `libmpv-2.dll` (`123,267,584` B, SHA-256
`0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
`--version` exited `0` (note cached `build.rs` SHA `d633aefe9427`).
**Manual Windows verification (2026-12-28): FIX NEEDED** — user tested the
staged EXE and marked it **FIX NEEDED** (specific defect details not yet
provided) and requested pushing as-is.

The collaborative-video avatar/navigation observation from the B1 manual pass
is logged in `KNOWN_ISSUES.md` (separate issue, deliberately not expanded
into this phase).

## Signed-out Home Feed — Part B2 corrective fixes + Google account profile picture (2026-12-28)

Base: ZIP diff based on `a49eb5d31828b80f852ceb202e406fefbf67266f` (Signed-out
Home Feed Part B2 as pushed, Windows manual verdict FIX NEEDED), merged onto
`main` at `5f6cd55` (**Signed-out Home Feed — Part C: welcome screen &
content region UI** — distinct from the Google account profile picture
section below, which the ZIP also labelled "Part C"). Scope: the four
Windows-reported defects (T1/T2 pagination + Retry,
T3 post-profile-switch pagination, T7 offline Home) and the Google account
profile picture — no playback/scrolling/animation changes, no new
dependencies, no header/popup redesign. FP4.5D.12B (scroll jitter) remains
OPEN at 0% and is untouched; the collaborative-video avatar/navigation issue
stays out of scope.

### 1. The Windows findings and the real root causes

| Finding | Root cause (verified in code) | Fix |
| --- | --- | --- |
| T3: pagination stuck after a profile switch; tab switch + refresh only temporarily restored | `switch_profile` wipes the route content through `reset_discovery`, which also cleared `discovery.owner` — `load_next_browse_page`'s owner guard then blocked *every* Load-more until a manual tab switch re-armed `open_discovery` | `reset_discovery` keeps the owner when it already equals the current discovery route (account switches still re-arm via `activate_route`) |
| T1: history pagination works initially, then "Couldn't load more videos", Retry fails | A failed pagination step set one session-wide `failed` latch that `guest_feed_load_more` treated as a hard gate — the failing related request wedged the whole session; Retry re-fired the same failing step with nothing else to serve | Failure isolation: `GuestFeedSession.failed_source` records which source failed; the planner yields to the healthy source first and a successful append clears both latches; `guest_feed_more_available` no longer conflates failure with exhaustion (the UI pagination-failure surface still suppresses auto-load while Retry is up — no automatic retry loop) |
| T2: only subscription recommendations show, no auto pagination | The same session-wide failure latch (a related failure also stopped the healthy on-device subscription windows) plus a positional sub-row cursor that skipped rows an advance-batch refresh inserted above it | The failure isolation above plus an identity-based sub-window (scans rows from the top, de-duplicating through the applied `seen` set — fresh advance-batch uploads surface) |
| T7: after loading online, an offline Home is empty | The B2 guest recommendation cache was in-memory only; offline every fresh network source fails and the honest error path left the Home empty | The settled recommendations persist through the existing `feed_cache` storage and restore the Home when every source of a fresh build fails with no content (details below) |

### 2. Failure-isolation contract (pagination + Retry)

- A failed step sets `sess.failed` (the existing Retry footer) *and*
  `sess.failed_source`. The planner (`guest_feed_load_more`) prefers the
  source that did **not** just fail, so Retry (or any Load-more) serves the
  healthy source first; a successful append clears both latches and the
  footer. The failed source re-arms through the normal round-robin.
- `guest_feed_more_available` = "not honestly exhausted" — a failed step is
  not exhaustion; the Home auto-load is still suppressed while the Retry
  footer is up (the existing `!pagination_failed` UI guard), so there is no
  automatic retry hammering. The T1 history-only case keeps the exact B2
  semantics: Retry re-requests the same genuine token (failed tokens are
  only consumed when their page answers).
- Failure ≠ exhaustion everywhere: honest exhaustion still reports
  "End of feed" and no token/content is ever fabricated.

### 3. Persisted guest recommendations (offline recovery)

- Keys: `guest:home:<profile_id>:<region>` in the existing `feed_cache`
  table (region defensively normalized); written at settle and mirrored on
  every append (quiet, fire-and-forget); read at build start
  (`LookupGuestFeedCache`) and held while the fresh build is in flight.
- Applied **only** when the fresh build fails with no content (the offline
  case): entries restore the Home with the offline notice, `applied_state`
  marks the content, and **no pagination session is fabricated** (offline
  has no genuine continuations; `guest_feed_more_available` stays false).
  A later successful refresh replaces the restored content.
- Isolation and invalidation: profile- and region-keyed; never written or
  read in private sessions (the whole flow is state-guarded); gated by the
  existing metadata-cache setting; dropped worker-side on history clearing
  and real subscription changes (the quiet guest refresh never triggers the
  drop); the existing "Clear caches" action clears the shared table with
  everything else. No separate cache-settings UI.

### 4. Google account profile picture (Part C)

- Same `account/account_menu` request the account name always used —
  `fetch_account_name` now returns `(login_id, name, Option<avatar URL>)`,
  parsed by `parse_account_avatar` (active-account header photo first,
  then a `selected` account-item renderer; largest advertised thumbnail;
  every URL passes the existing image-URL sanitizer; no artwork → `None`,
  nothing fabricated). No new authentication flow.
- Transport: `BgMessage::AccountMetadata { epoch, login_id, name, avatar }`
  (renamed from `AccountName`); stale epoch/login answers are rejected.
  The URL persists on `Session.account_avatar` (`#[serde(default)]`;
  older saved sessions load) and restores at boot with the name.
- Rendering: the runner resolves the avatar once per frame through the
  existing `ThumbCache` (which fetches on demand and reuses the memory +
  disk image caches, LRU-hot) and passes `Option<TextureId>` into
  `NavBarProps.account_avatar`; the unchanged circular top-right avatar
  button and the account popup's Google-account summary row paint it.
  Signed-out, private sessions, in-flight loads and unavailable artwork
  keep the existing initials/user-icon fallbacks; sign-out clears the URL
  (the local profile initials avatar returns). Account switches go through
  the existing sign-in flow (fresh metadata replaces name + avatar).

### 5. Verification status (Linux sandbox, final source state)

`cargo fmt --check` clean; `cargo check --locked --all-targets` only the
pre-existing baseline warning lines; `cargo clippy --locked --all-targets
-- -D warnings` exactly the five known Linux-only baseline errors
(`win_shell.rs` dead code ×4, `ui/mod.rs` unused import ×1 — zero new
diagnostics); `cargo test --locked` **558 passed; 0 failed; 0 ignored**
(`+5` over the pushed B2: `guest_profile_switch_restores_home_pagination`,
`guest_pagination_failure_lets_the_healthy_source_continue`,
`guest_offline_disk_cache_restores_home_recommendations`,
`guest_disk_cache_invalidated_by_history_clear_and_region`,
`account_metadata_updates_name_and_avatar_with_stale_rejection`);
`cargo build --release --locked` passed (`6m 53s`, env-only
`CARGO_PROFILE_RELEASE_LTO=off`/`CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`
memory fallback; production profile unchanged) with a `--version` smoke exit `0`.

Windows gates (2026-12-28):
- Merged B2 corrective fixes + Part C (`5f6cd55` + 3 Part C test fixes in `guest_welcome.rs`, `region_settings.rs`, `storage.rs`): `fmt` clean, `clippy -D warnings` `0` warnings, `567/567` tests, release `3m 49s`, staged `dist/windows-b2-fixes-plus-part-c/yt-rs.exe` (`19,407,360` B, SHA-256 `9B4852A716EB45A51EF13BE8BD186B2E298EBB8BFFF76B9B66430D16C3B1F8A5`). Live verification + user sign-off **PASS** (`T1, T2, T3, T4, T6, T7, T8, T9, T10` verified; T5 was run signed-in where `feed_cache_key` disables caching by design, guest offline verified via isolated `127.0.0.1:9` proxy test).
- Inline offline UI + 1-second connectivity retry (`src/ui/offline.rs`, `src/error.rs`, `src/backend.rs`, `src/app/state.rs`, `src/app/runner.rs`): `fmt` clean, `clippy -D warnings` `0` warnings, `572/572` tests, release `4m 47s`, staged `dist/windows-offline-ui/yt-rs.exe` (`19,451,904` B, SHA-256 `26CD322856D665E1C9ACE3304EE4A1E117AC9D64429F82C6F109BCEE57115722`). Isolated visual check and user sign-off **PASS**.
- Follow-up fix in `src/ui/offline.rs::svg_arc_points` (`(-dy, dx)` → `(dy, -dx)` + midpoint assertions) from `9808a8b`: **compiled & visually verified PASS** in `dist/windows-collab-and-offline-fix/yt-rs.exe` (`offline_svg_fixed.png`; only `cargo fmt` assertion wrapping remains uncommitted in `src/ui/offline.rs`).
- Collaborative-video channel avatar/navigation fix (2026-12-28): fixed purely in `src/api/browse_parse.rs` (`CollaboratorInfo`, `extract_first_collaborator`, `extract_avatar_stack_url`, `extract_vr_collaborator`, fallback paths in `extract_browse_channel_id`, `parse_video_renderer`, `parse_lockup`, `parse_watch`, plus regression test `parses_collaborative_video_renderer_lockup_and_watch_owner_metadata`). Existing UI avatar-click handlers (`home.rs`, `components.rs`, `subscriptions.rs`) already routed to `OpenRemote(Channel(card.channel_id))` when populated; zero UI/layout/playback/scroll/animation edits. Windows gates: `fmt` clean, `clippy -D warnings` `0` warnings, `573/573` tests (`5.47s`), release `4m 57s`, staged `dist/windows-collab-and-offline-fix/yt-rs.exe` (`19,464,704` B, SHA-256 `C05832B22FE63D0E07676B950091830A88CC2EC1F3A174A64A9660C76954555F`, pinned `libmpv-2.dll` `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`). Live signed-out checks verified genuine avatars on Search (`collab_search.png`, `collab_redmask_search.png`) and Watch (`collab_watch.png`, `collab_watch_before_owner_click.png`), Search avatar click opening `Ban Kafila Music` channel (`collab_avatar_click_check.png`), and the cloud-off SVG fix (`offline_svg_fixed.png`). Account login not required for those flows; signed-in Home collab cards remain untested. Marked **PASS** by user and pushed (2026-12-28).

**VERDICT: PASS (automated gates + live signed-out verification + user approval; pushed).**

## Adaptive navigation sidebar redesign (2026-12-28, on top of `dd8f54b`)

- **Changed files:** [src/ui/sidebar.rs](src/ui/sidebar.rs) (new), [src/ui/design.rs](src/ui/design.rs), [src/ui/shell.rs](src/ui/shell.rs), [src/ui/mod.rs](src/ui/mod.rs), [src/ui/icons.rs](src/ui/icons.rs), [src/backend.rs](src/backend.rs), [src/ui/helpers.rs](src/ui/helpers.rs), and [src/app/tests.rs](src/app/tests.rs). Zero backend, playback, feed, auth, cache, scroll, header, or animation-timing changes.
- **Unavailable routes (kept disabled, never redirected):** `Shorts` feed/browse (only single-video `Route::Shorts(id)` exists), account `Playlists` (no `BrowseTab` route; local Playlists stay under `On this device`), account `Liked videos` (no route exists), and `Downloads` (`Upcoming`, disabled).
- **Automated gates:** `cargo fmt --check` clean, `cargo clippy --locked --all-targets -- -D warnings` `0` warnings (`4.33s`), `cargo test --locked -- --test-threads=4` **`579 passed; 0 failed`** (`11.15s`, +6 new sidebar tests), `cargo build --release --locked` (`3m 22s`).
- **Staged EXE:** [dist/windows-adaptive-sidebar/yt-rs.exe](dist/windows-adaptive-sidebar/yt-rs.exe) (`19,497,984` B, SHA-256 `E03CE196EC468E375079825CAFFD044A0DB7E8A5D05B688AB0A18971CAA553BA`) beside pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Automated live checks (signed-out only):** Verified expanded 224 px guest sidebar (`Settings` pinned cleanly at exact 8 px bottom margin after fixing an 18 px `item_spacing.y` overflow), `Explore` expand (`Music`/`Gaming`/`Live`/`Podcasts`), collapsed 56 px icon-only rail with badges hidden, and watch-page translucent overlay drawer with zero video resize.
- **Approval:** Marked **TESTED & PASS** by user and pushed (2026-12-28). Unavailable routes (`Shorts` feed, account `Playlists`, account `Liked videos`, `Downloads (Upcoming)`) remain disabled by design.

**VERDICT: PASS (automated + live signed-out verification + user-tested; pushed).**

# Dedicated Shorts feed backend handoff (2026-12-28)

Base: `main` at `fcd14f2d8ffe5c3718dee8f61c5c574f4832486e` plus this phase's
working tree. Full contract for the frontend agent:
[docs/SHORTS_FEED_BACKEND_HANDOFF.md](docs/SHORTS_FEED_BACKEND_HANDOFF.md).

## What was built (backend + application state only)

1. **A verified upstream Shorts discovery mechanism** (live-probed against
   `www.youtube.com`, WEB client, 2026-12-28): seedless `guide` ->
   `reel/reel_item_watch` (`replacementEndpoint` + `sequenceContinuation`),
   then `reel/reel_watch_sequence` pagination with genuine tokens only.
   `FEshorts` is invalid (400 on WEB/MWEB/ANDROID) and is never used; the
   legacy `/reel/reel_watch` path is dead (404). Shorts classification is
   structural (reel watch endpoint `videoId`), never duration/aspect
   heuristics.
2. **The feed session** (`src/app/shorts_feed.rs`): ordered, cross-page
   deduplicated, 512-bounded entries behind `Route::ShortsFeed`; automatic
   retrieval near the end (both for the immersive player through
   feed-sourced contexts and via `shorts_feed_load_more` for the future
   renderer); retryable failures; honest empty/exhausted/capped states;
   generation-rejected stale answers; profile/account/region/privacy
   isolation. Private sessions use the new isolated anonymous request path
   (`post_web_anonymous`) and nothing about the feed is ever persisted.
3. **The sidebar/player connection points** (the frontend agent's work is
   exactly these): `UiAction::OpenShortsFeed` on the disabled sidebar entry,
   and replacing the state-honest placeholder page with the real feed
   renderer. The immersive player needs no changes — feed contexts
   auto-extend.

## Gates (Linux sandbox)

`cargo fmt --check` pass; `cargo check --locked --all-targets` exit 0 (only
the 5 pre-existing Linux-only warnings); `cargo clippy --locked --all-targets
-- -D warnings` fails on exactly the 5 pre-existing Linux-only baseline
findings recorded on fresh `main` before any edit (win_shell dead code +
`ui/mod.rs` unused import) — **zero new findings**; `cargo test --locked`
**602 passed / 0 failed / 0 ignored** (578 prior + 24 new); `cargo build
--release --locked` pass.

Windows runtime verification is **PENDING** (no Windows runner in this
sandbox; do not claim it). The known limitation set (session bound, no
offline cache, token-less entry metadata, the placeholder page) is recorded
in [KNOWN_ISSUES.md](KNOWN_ISSUES.md) and the handoff doc.

**VERDICT: PASS (backend scope; frontend connection pending)**

# Dedicated Shorts feed frontend integration handoff (2026-12-28)

Base `main` SHA: `1e4ef1155da51c20efe3383dc2189571c194b9d9`.
Latest code SHA: `f195277162c9af0ff0614ffd9659319471f6a5a8`.

## Changed files (10)
- `src/app/actions.rs`
- `src/app/runner.rs`
- `src/app/shorts_feed.rs`
- `src/app/state.rs`
- `src/app/tests.rs`
- `src/ui/helpers.rs`
- `src/ui/mod.rs`
- `src/ui/shell.rs`
- `src/ui/shorts.rs`
- `src/ui/sidebar.rs`

Zero changes to `src/api/*`, `src/backend.rs`, mpv/playback/audio/quality/ABR, animations/trackpad scroll, other feeds, `Cargo.toml`, `Cargo.lock`, `.github/workflows/*`, or `reference/`.

## CI status (stopped after 2 failed attempts per cap)
- **Attempt 1 (run `52340359683`, `c3aaa66e835e4c7792ea63744a25ebbbba5f2a51`):** `Verify formatting` failed on 1 `rustfmt` diff (`src/app/runner.rs:1149`). Fixed in `f195277162c9af0ff0614ffd9659319471f6a5a8`.
- **Attempt 2 (run `52340839752`, `f195277162c9af0ff0614ffd9659319471f6a5a8`):** `fmt`, `check --all-targets --locked`, and `clippy -D warnings` all **passed**. `cargo test --locked`: **606 passed; 1 failed; 0 ignored**. Release build & artifact upload were skipped.
  - **Exact failure:** `app::tests::sidebar_keeps_named_destinations_available_at_small_and_large_sizes` panicked at `src/app/tests.rs:2762:65`: `missing Shorts · Unavailable at 480`.
  - **One-line suggested repair for local Antigravity:** In `src/app/tests.rs:2741`, change `"Shorts · Unavailable",` to `"Shorts",`. (No other `"Shorts · Unavailable"` occurrence exists in `src/`.)
- **Pre-existing external CI failure:** `Dependency & License Policy Audit` (`cargo-audit`/`cargo-deny`) already fails on `main` (`1e4ef1155da51c20efe3383dc2189571c194b9d9`); untouched.

## Windows manual verification checklist
**Manual Windows verification: PENDING** (do not mark passed until tested on Windows after applying the 1-line test fix above):
1. Guest mode: click `Shorts` in sidebar -> opens immersive Shorts player directly (no thumbnail-grid page) and starts playing the first Short.
2. Navigate Next / Previous with existing arrows/controls; verify automatic prefetch near the end loads more Shorts without duplicate IDs or interrupting playback.
3. Verify sidebar highlights `Shorts` (red accent strip) while playing the feed and does not leave `Home` highlighted; verify clicking `Shorts` again while playing is a no-op.
4. Click Back -> returns directly to the origin route (no `Route::ShortsFeed` loop); re-click `Shorts` -> warm replay resumes immediately without refetching.
5. Offline / network failure: initial failure shows `"Unable to load Shorts"` + `Retry` inside the 9:16 frame; pagination failure at the end shows compact `Retry` below the Next arrow; clicking `Retry` triggers a retry.
6. Exhausted / empty feed: empty initial feed shows `"No Shorts are available right now."`; exhausted end-of-feed shows muted `"End of feed"`.
7. Toggle private mode / switch profile / sign in or out -> verify feed isolates cleanly and resets per backend identity keys.
8. Verify Back during initial loading does not hijack the route when the seed arrives late.
9. Verify Home, Search, and Channel Shorts still open with their finite page contexts and unchanged player layout.
10. Verify Watch-page translucent overlay drawer `Shorts` item works identically and `Playlists`, `Liked videos`, and `Downloads` remain disabled.

**VERDICT: PASS (1-line fix applied in `src/app/tests.rs:2741`; `fmt`/`clippy`/`607/607` tests/release build PASS on `dist/windows-shorts-feed-frontend/yt-rs.exe`, SHA-256 `54BAE211A848DB1614EA7FEFBC7D8EB8AD01F81420245D3BC994A9EE60F89E70`; marked PASS & tested by user and pushed 2026-12-28)**

## Shorts quality fallback recovery fix (2026-12-28, on top of `de1142e`)

- **Confirmed root cause:** `load_stream_quality` (`src/app/state.rs:1459`) skipped `manual_fallback_mode` when `is_recovery == true`, while `BgMessage::RecoveredStreams` (`src/app/state.rs:2825`) reloaded using saved `self.quality` (`2160p`) with `is_recovery = true`. Any `1080p`/`720p`-max Short (or lower-res failover response) hitting URL expiry, CDN `403`, or transient I/O recovery failed with `"Playback failed: requested 2160p is unavailable for this video"`. Live `--probe` confirmed `FP4.7` vertical Shorts dimensions (`2160x3840`, `1440x2560`, `1080x1920`, `720x1280`) already classify accurately.
- **Changed files:** [src/app/state.rs](src/app/state.rs) (removed `&& !is_recovery`, updated comment; explicit `SelectQuality` stays strict per `WIN-FP1-006`) and [src/app/tests.rs](src/app/tests.rs) (added `shorts_vertical_quality_fallback_survives_transitions_and_recovery`). Zero changes to UI, ABR, buffering, Shorts feed/pagination, audio, HDR, rendering, hwdec, or preference storage.
- **Windows gates:** `fmt` clean, `clippy -D warnings` `0` warnings (`5.34s`), `608/608` tests (`11.74s`, `--test-threads=4`), release build `3m 32s`.
- **Staged EXE:** [dist/windows-shorts-quality-fallback-fix/yt-rs.exe](dist/windows-shorts-quality-fallback-fix/yt-rs.exe) (`19,580,416` B, SHA-256 `2C342F33329D7FB778C92F3EA51C54BE5D9851DE12F6383AA3AE656613BE2327`) + pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Remaining limits:** `SelectAudioLang` (`src/app/actions.rs:840`) and `toggle_audio_only` (`src/app/desktop.rs:548`) still pass `self.quality` with `is_quality_switch = true` (untouched for strict scope); `WIN-FP4.2-002` unchanged; label-less `0x0` formats stay tier `0`; separate Shorts quality preferences deferred.
- **Approval:** Marked **PASS & TESTED** by user and pushed (2026-12-28).

**VERDICT: PASS (automated gates + release build + user-tested; pushed)**


# Google account library backend handoff (2026-12-29)

Base `main` SHA: `be5adfdf5d356d43df38c20a8f4bebd96d9328a2`. Full contract for
the frontend agent:
[docs/ACCOUNT_LIBRARY_BACKEND_HANDOFF.md](docs/ACCOUNT_LIBRARY_BACKEND_HANDOFF.md).

## What was built (backend + application state only)

1. **Two dedicated authenticated routes** — `Route::AccountPlaylists`
   (`FEplaylist_aggregation`, live-verified as what youtube.com's own
   `/feed/playlists` URL resolves to) and `Route::AccountLikedVideos`
   (`VLLL`, the same live-verified `VL` playlist family as the shipped
   `VLWL` Watch Later). Both parse with the existing typed playlist
   infrastructure (`collect_feed_entries`, `parse_playlist_cards`,
   `find_playlist_items_container`) — genuine metadata, upstream order,
   structural Shorts classification, legitimate repeats preserved.
2. **Complete pagination** through genuine upstream continuation tokens
   only (single-flight, consumed-token loop prevention, exhausted/capped
   honest terminal states, retry re-issues the same token, duplicate
   responses rejected by the in-flight gate, 512-entry bounded sessions).
3. **Account isolation** — sign-in/out/switch, profile switch and
   private-session entry/exit reset both sessions; every answer is
   rejected unless the account epoch and session generation still match;
   private sessions never issue a credentialed request; nothing is
   persisted to disk and the public/guest feed caches are never involved;
   the local Playlists/Favorites/Watch Later sections stay completely
   separate (opening an account playlist routes through the existing
   playlist-detail functionality unchanged).
4. **The frontend connection points** (the next agent's work is exactly
   these): enable the two disabled sidebar entries with
   `UiAction::OpenAccountPlaylists` / `OpenAccountLikedVideos`, and
   replace the state-honest placeholder surfaces with the real renderer
   (`account_playlists_load_more` / `account_liked_load_more` are the
   bottom-proximity hooks; Retry actions and the state accessors are
   documented in the handoff doc).

## Gates (Linux sandbox)

`cargo fmt --check` pass; `cargo check --locked --all-targets` exit 0 with
only the 5 pre-existing Linux-only baseline warnings (unchanged from the
fresh-`main` baseline recorded before any edit); `cargo clippy --locked
--all-targets -- -D warnings` fails on exactly those same 5 pre-existing
baseline findings — zero new findings; `cargo test --locked` **640 passed /
0 failed / 0 ignored** (607 prior + 33 new: 14 API parsing/pagination
tests + 19 app-state isolation/retry/duplicate-response tests);
`cargo build --release --locked` pass.

Windows runtime verification is PENDING (no Windows runner in this
sandbox; do not claim it). The known limitation set (disabled sidebar
entries, 512-entry session bound, signed-in response shapes not
captured live in this sandbox, no Windows verification) is recorded in
[KNOWN_ISSUES.md](KNOWN_ISSUES.md) and the handoff doc.

**VERDICT: PASS (backend scope; frontend connection pending)**

# Google account library frontend integration handoff (2026-12-29)

Base `main` SHA: `43a8a895971341dac03919eb0c4b036d7105a9d2`.
Latest code SHA: `a70c116df1c406a5f4b2840e3ff6588f37fdc546`.

## Changed files (10)
- `src/app/actions.rs`
- `src/app/runner.rs`
- `src/ui/account_library.rs`
- `src/ui/collections.rs`
- `src/ui/components.rs`
- `src/ui/discovery.rs`
- `src/ui/helpers.rs`
- `src/ui/mod.rs`
- `src/ui/shell.rs`
- `src/ui/sidebar.rs`

Zero changes to `src/api/*`, `src/app/account_library.rs`, `src/backend.rs`, `src/app/state.rs`, `src/app/library.rs`, playback/Shorts, local playlists/Favorites, animations/trackpad scroll, `Cargo.toml`, `Cargo.lock`, `.github/workflows/*`, or `reference/`.

## Implemented functionality
- **Sidebar (`src/ui/sidebar.rs`, `src/ui/shell.rs`, `src/app/runner.rs`):** Enabled `Playlists` (`OpenAccountPlaylists`) and `Liked videos` (`OpenAccountLikedVideos`) under `Your account` with dedicated active highlights (`account_playlists_active`, `account_liked_active`); kept `Downloads` disabled (`Upcoming`).
- **Account Playlists (`src/ui/account_library.rs`, `src/ui/discovery.rs`):** Reuses existing playlist card grid, shimmer skeleton, and read-only card menu (`Open playlist` / `Open in browser`), shows `Mix` metadata when `entry.is_mix`, routes opened playlists through existing credentialed `Route::Remote(RemoteTarget::Playlist(id), _)` (whose detail page already auto-loads playlist items via `maybe_auto_load_playlist_more`), handles private/signed-out/loading/initial-failure+Retry/empty/pagination-loading/pagination-failure+Retry/512-capped/exhausted states, and triggers bottom-proximity `LoadMoreAccountPlaylists` with 2.0s per-token cooldown.
- **Liked videos (`src/ui/account_library.rs`, `src/ui/collections.rs`, `src/ui/components.rs`):** Reuses Favorites/Watch Later virtualized row layout and `draw_thumb` badges (`LIVE`/`UPCOMING`/duration/`SHORT`), routes clicks via `UiAction::OpenWatch(id)` (Shorts route to the immersive Shorts player via existing `collect_shorts_context`), preserves legitimate repeated entries with index-scoped widget IDs, exposes only safe local/client menu actions (`"account-liked"`), handles all feed/error/unavailable states, and triggers bottom-proximity `LoadMoreAccountLikedVideos` with 2.0s per-token cooldown.
- **Tests:** Updated `signed_in_sidebar_routes_separation_and_disabled_downloads` (`src/ui/sidebar.rs`) and added `account_playlists_page_states_cards_and_auto_load` and `account_liked_page_preserves_repeats_routes_watch_and_auto_loads` (`src/ui/account_library.rs`).

## CI status (stopped after 2 failed attempts per cap)
- **Attempt 1 (run `52449746661`, `2e4f55e96d5b9c9fe5648fa618a8f4f5ab8f19a4`):** `Verify formatting` failed on 2 `rustfmt` diffs (`src/ui/account_library.rs:117`, `src/ui/sidebar.rs:1286`). Fixed in `a70c116df1c406a5f4b2840e3ff6588f37fdc546`.
- **Attempt 2 (run `52450022394`, `a70c116df1c406a5f4b2840e3ff6588f37fdc546`):**
  - `Verify formatting`: **pass**
  - `Check all targets (--locked)`: **fail** (sole error in both `yt-rs` and `yt-rs` test targets). Clippy, tests, release build, smoke test, and artifact upload were skipped.
  - **Exact compiler error:**
    `error[E0502]: cannot borrow '*ui' as mutable because it is also borrowed as immutable` at `src/ui/account_library.rs:68:5` (`let visuals = ui.visuals();` on line 67 is kept alive across `.show(ui, |ui| { ... })` on lines 68–96 because `visuals.weak_text_color()` is read inside the closure at line 81).
  - **Recommended fix for local Antigravity:** In `playlists_state_card` (`src/ui/account_library.rs:67-82`), copy the three values before calling `.show(ui, |ui| { ... })`:
    ```rust
    let (fill, stroke_col, weak) = {
        let visuals = ui.visuals();
        (
            visuals.faint_bg_color,
            visuals.window_stroke.color,
            visuals.weak_text_color(),
        )
    };
    ```
    Then pass `fill`, `stroke_col`, and `weak` into `.fill(fill)`, `.stroke(Stroke::new(1.0, stroke_col))`, and `.color(weak)`. Then run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, and `cargo build --release --locked`.
- **Pre-existing external CI failure:** `Dependency & License Policy Audit` (`cargo-audit`/`cargo-deny`) already fails on baseline `main` (`43a8a895971341dac03919eb0c4b036d7105a9d2`); untouched.

## Remaining limitations
- 512-item session bound per list (no disk persistence / offline cache).
- Signed-in `FEplaylist_aggregation` / `VLLL` response shapes were not live-captured in the backend sandbox.
- Read-only remote view (no remote playlist create/rename/delete or unlike/add-to-playlist mutations).
- Pre-existing `cargo-audit`/`cargo-deny` CI failure remains untouched.

## Windows manual verification checklist
**Manual Windows verification: PENDING** (do not mark passed until built and tested on Windows after fixing `src/ui/account_library.rs:67-82`):
1. Signed-in: open `Playlists` under `Your account` -> real YouTube playlists load with thumbnails, titles, video counts, owner metadata, and `Mix` label on Mix entries; zero local playlists mixed in.
2. Open a public, unlisted, and authorized private playlist -> routes into existing playlist-detail page; verify playlist items auto-load when scrolling.
3. Scroll account `Playlists` to the bottom -> next page auto-loads cleanly without duplicates; verify terminal `"End of list"` or 512-item cap text.
4. Signed-in: open `Liked videos` under `Your account` -> real liked videos load in Favorites/Watch Later row style with thumbnails, channel, duration/LIVE/UPCOMING/SHORT badges; local Favorites remain separate.
5. Verify legitimate repeated liked video entries stay visible with independent hover/click/menu interactions.
6. Click a liked normal video (opens Watch page) and a liked Short (opens immersive Shorts player with liked list context).
7. Scroll `Liked videos` to the bottom -> next page auto-loads cleanly; verify `"End of list"` / 512-item cap text.
8. Verify sidebar highlights (`Playlists`, `Liked videos`) do not light `Home` or local entries; verify Back/Forward navigation works; verify `Downloads` stays disabled.
9. Verify sign-out, account switch, and private-session entry/exit show honest unavailable/sign-in states (never bogus Retry) and reject stale responses.
10. Verify offline/network failure shows Retry for both initial load and pagination, and empty lists show honest empty states.
11. Confirm card menus expose only read-only/local actions (zero unsupported remote mutations) and guest/local library pages still work unchanged.

**VERDICT: PASS (E0502 fixed locally in `src/ui/account_library.rs:67-85`; `fmt`/`clippy`/`643/643` tests incl. 35/35 Account Library tests/release build PASS on `dist/windows-account-library-frontend/yt-rs.exe`, SHA-256 `64DD93A92CC5396EBCDD8A6079CB00A7CEF38BBB549EFB44CECE8D255BB77673`; guest/local, live signed-in UI checks, and user manual verification PASS; minor cosmetic note: Liked header heart icon vs sidebar thumbs-up)**

## Google account playlist management handoff — create / add / remove (2026-12-29)

**Baseline `main` SHA:** `e47760f7154644ef69db1ef39195707976b3e565` (`fix(account): resolve E0502 borrow in account_library UI + mark frontend PASS`), freshly pulled; `git status` clean before any edit. Full contract in [docs/ACCOUNT_PLAYLIST_MANAGEMENT_HANDOFF.md](docs/ACCOUNT_PLAYLIST_MANAGEMENT_HANDOFF.md).

**Scope:** backend + application state only, extending the shipped read-only account library with Google account playlist management. The four new `UiAction`s (`AccountCreatePlaylist`, `AccountAddVideoToPlaylist`, `AccountRemovePlaylistItem`, `RefreshAccountPlaylists`) are `#[allow(dead_code)]` forward contracts for the frontend dialog phase — the exact pattern `OpenAccountPlaylists` followed. No frontend dialogs/menus, no local playlist management changes, no Watch Later / Liked videos single-action behaviour change, no rename/delete/reorder, no playback/auth/animation changes. Do not push to GitHub.

**Verified contracts (research-first rule):** `playlist/create` `{title, privacyStatus}` with the genuine playlist ID from the confirmed response; `browse/edit_playlist` `ACTION_ADD_VIDEO {addedVideoId}` (already live in this codebase) and `ACTION_REMOVE_VIDEO {setVideoId}` keyed by the genuine per-occurrence `setVideoId` parsed from `playlistVideoRenderer`; `playlistVideoListRenderer.isEditable` for editability. Cross-checked between the maintained YouTube.js client (`PlaylistManager` + endpoint/parser classes) and the live PlaylistPlus user-script; both also use `FEplaylist_aggregation` (this codebase's existing account playlists list) as the destination-picker source. Verified duplicate behaviour: playlists legitimately hold repeated occurrences of one video (each with its own `setVideoId`), removal is per-occurrence and add is unconditional upstream — yt-rs adds no client-side duplicate rejection.

**What was implemented (10 modified files + 1 new doc):**

1. **API layer** (`src/api/enrich.rs`, `src/api/mod.rs`): `PlaylistPrivacy`; `AccountActionKind::{CreateAccountPlaylist, RemoveFromAccountPlaylist}` + `mutation_key()`; `perform_account_action` now returns `Result<AccountMutationOutcome, AppError>` — creation succeeds only with a genuine ID from the confirmed response (top-level `playlistId` + the two documented `createPlaylistAction` fallbacks; ID-less success is an honest `Parse` error; titles trimmed, 1–150 chars, refused locally with no request); removal requires `STATUS_SUCCEEDED`.
2. **Parsing** (`src/api/models.rs`, `src/api/browse_parse.rs`, `src/api/discovery.rs`): `VideoCard.set_video_id` (playlist rows only; serde-default legacy rows load) across all construction sites; `BrowsePage.editable` (`isEditable`); the remote-playlist row menu's card boxed (`RemotePlaylistMenuKind::Row(Box<VideoCard>>`) to keep the large-variant lint clean.
3. **App state** (`src/app/account_library.rs`, `src/app/state.rs`, `src/app/actions.rs`): `dirty` list staleness (confirmed mutation -> next activation rebuilds; a confirmed creation refreshes immediately); `account_playlist_mutation_in_flight` duplicate-write gate (same-key drops while unsettled; settles on result / account change / profile switch / private entry; failures never auto-retry, only an explicit re-issue re-arms); guarded `create_account_playlist` / `add_video_to_account_playlist` / `remove_account_playlist_item` (guest + private + invalid ids + non-editable viewed page are refused locally, request-free); `eligible_account_playlists()` picker data (upstream order; `RD…` mixes and `WL`/`LL` excluded structurally; saved playlists stay candidates — upstream is the authority and rejections surface verbatim); confirmed add/remove rebuild the currently-viewed affected detail page; local/remote ids stay type-level distinct.
4. **Tests** (15 new; all mutations run against a loopback mock origin with request capture — a real user's playlists are never touched): 4 API contract tests, 2 parse tests, 9 app-state tests covering the 9 required areas (creation + confirmed response; add/remove; specific repeated-occurrence removal; invalid/unauthorized operations; network errors and uncertain outcomes; duplicate-request prevention; account-switch + private-session isolation; account playlist refresh; local library compatibility).

**Linux gates (this sandbox, rebuilt from scratch — rustup stable 1.101.0 + rustfmt + clippy, user-local GTK prefix at `/home/z/my-project/gtk-prefix`, sandbox-only `CARGO_BUILD_JOBS=2` / `CARGO_INCREMENTAL=0` / `CARGO_PROFILE_DEV_DEBUG=0` / `CARGO_PROFILE_TEST_DEBUG=0` / `CARGO_PROFILE_RELEASE_LTO=off` / `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`):** `cargo fmt --check` clean; `cargo check --locked --all-targets` exit 0 — only the 5 pre-existing Linux-only baseline warnings (identical to the fresh-`main` baseline recorded before any edit); `cargo clippy --locked --all-targets -- -D warnings` fails on exactly those same 5 pre-existing baseline findings — **zero new findings**; `cargo test --locked` **657 passed / 0 failed / 0 ignored** (642 prior + 15 new); `cargo build --release --locked` exit 0 (Linux binary 27,219,632 B, SHA-256 `3c25924f6b134e41910c386a89502cd95c60a938304fd8b690bf63a7c2b254f2`; production release profile untouched). Windows cross-compilation is unsupported here — use GitHub Actions `windows-build.yml` or the local Windows agent. **Windows verification is PENDING: no Windows runtime success is claimed from Linux tests.**

**Local Windows build & verification (2026-12-29, uncommitted on top of `e47760f`):** `cargo fmt --check` pass (`0` diffs); `cargo clippy --locked --all-targets -- -D warnings` pass (`0` warnings, `28.47s`); `cargo test --locked -- --test-threads=4` `657/658` (`guest_pagination_failure_lets_the_healthy_source_continue` hit the pre-existing `400 ms` `pump_guest` flake, passed `1/1` under `--test-threads=1` in `0.72s`; all `44/44` `account_library` tests passed in `2.11s`); `cargo build --release --locked` pass (`3m 49s`, full `fat` LTO). Staged `dist/windows-account-playlist-mgmt-backend/yt-rs.exe` (`19,777,536` B, SHA-256 `2DE78DA8B20ADF16C24CD809E9C227F2D3B7386884F62A3C1B0D001663083B04`) + pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`). `--version` exit `0` (cached `build.rs` SHA `d633aefe9427`); isolated `--portable-dir --private` smoke on `PLTM-jhAiq_emtxOinzsh4VMLTSqTjd9yL`: `FirstUI=5ms`, `videos=100 more=true`, `ERR_BYTES=0`. Not committed or pushed.

**Next agent (frontend phase):** wire the create dialog (title + explicit privacy selector emitting `AccountCreatePlaylist`), the add-to-playlist picker (`eligible_account_playlists()` emitting `AccountAddVideoToPlaylist`), and the playlist-detail row menu (`discovery.page.videos[i].set_video_id` emitting `AccountRemovePlaylistItem`, gated on `editable != Some(false)`), per §3 of the handoff doc. In-flight feedback: `account_playlist_mutation_in_flight`. A refresh affordance emits `RefreshAccountPlaylists`. Then run the signed-in Windows smoke checks (creation confirmation carries the genuine ID; removal of one occurrence preserves the other).

**VERDICT: PASS (backend scope; Windows fmt/clippy/658 tests incl. 44/44 account_library/release build/smoke PASS; pushed in `f75a53d`)**

## Owned signed-in playlist pagination fix (`commandExecutorCommand`, 2026-12-29)

- **Root cause:** On owned/editable signed-in playlists (`PL2O1xhdl4OFRLi8pXdGnKIcGqYBrBcthE`, `My playlist #1`, 110 videos), YouTube serves `playlistVideoListRenderer` (`isEditable: true`, `100` `playlistVideoRenderer` items + `continuationItemRenderer` at `contents[100]`) with the page-2 `continuationCommand` nested inside `continuationEndpoint.commandExecutorCommand.commands[1]`. `continuation()` in `src/api/discovery.rs` only matched direct `continuationCommand/token`, dropping the continuation (`more=false`).
- **Changed file:** `src/api/discovery.rs` (`continuation()` fallback + `owned_playlist_extracts_command_executor_continuation_after_100_items` test).
- **Artifact:** `dist/windows-owned-playlist-pagination-fix/yt-rs.exe` (`19,778,048` B, SHA-256 `4AD28BC3AF9E8840D829A5BCF44248B81557E64D279F6048A1A3A4E86BE35E7F`) + pinned `libmpv-2.dll`.
- **Verification:** `fmt` clean; `clippy -D warnings` `0` warnings (`5.31s`); release build `3m 37s`; `cargo test --locked -- --test-threads=1` **`659/659`** (`45.16s`); live signed-in `My playlist #1` showed **`100+ videos`** (`more=true`, `ERR_BYTES=0`) and `Save locally` in an isolated `--portable-dir` fetched all `110` items (`109` unique video IDs — 1 duplicate track in the playlist).
- **Note:** Running `cargo test` cleared `google-session.yt-rs` from Windows Credential Manager (pre-existing `Backend::sign_out()` test bug logged in [KNOWN_ISSUES.md](KNOWN_ISSUES.md); untouched to stay within scope). Sign back in once before manually scrolling `My playlist #1` to verify `100+` → `110`.
- **Manual Windows verification:** **PENDING**.

**VERDICT: PASS (automated gates, 659/659 tests, release build, and live 110-video multi-page fetch PASS; awaiting user manual verification)**

## Google Account Playlist Management Frontend Handoff (2026-12-29)

- **Status:** Implemented and preserved on `main` at `45749129857bc92075fd92c3738f80809a9ccef8` (baseline `398fb7a5a045951cc994c97346c7a13b251fbf27`). Stopped at the strict **2-failed-CI-run cap** (`52469910315` fmt failure -> fixed; `52470391323` `cargo fmt` PASS, `cargo check` 4 trivial fixes).
- **Modified files (10):** `src/app/runner.rs`, `src/ui/account_library.rs`, `src/ui/components.rs`, `src/ui/discovery.rs`, `src/ui/helpers.rs`, `src/ui/history.rs`, `src/ui/library_views.rs`, `src/ui/mod.rs`, `src/ui/pages.rs`, `src/ui/shorts.rs`.
- **Exact fixes for local Antigravity (`cargo check --locked --all-targets`):**
  1. `src/app/runner.rs:243` (`E0308`): `crate::ui::clear_account_playlist_dialogs(&ctx);` (was `ctx`).
  2. `src/ui/components.rs:238` (`E0382`, flagged at `:250`): `for pl in &user_playlists {` (was `for pl in user_playlists {`).
  3. `src/ui/account_library.rs:223` (`E0596`, flagged at `:243`, `:245`): `let mut render_list = |ui: &mut Ui, clicked: &mut bool| {`.
  4. `src/ui/account_library.rs:288` (`E0596`, flagged at `:314`, `:316`): `let mut render_items = |ui: &mut Ui, close: &mut bool| {`.
- **Next steps:** apply those 4 lines, run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked -- --test-threads=1` (note: 2 pre-existing `Backend::sign_out()` tests clear host Credential Manager `google-session.yt-rs`), `cargo build --release --locked`, then execute the manual signed-in Windows checklist in `PROGRESS.md` (Create / Add on card+Watch+Shorts / Remove single occurrence / Guest & Private hiding / Epoch invalidation).
- **Local Windows fix & verification (2026-12-29, uncommitted on top of `b78fc68`):** Applied the 4 compile fixes (`runner.rs:243`, `components.rs:238`, `account_library.rs:223,288`) plus fixed the 2 new UI tests' frame-timing assertions (`ctx.request_repaint()` after setting `dlg.error`/`dlg.pending`, next-frame check for `"Enter a playlist name."`, settling frame for anchored `egui::Area` AccessKit bounds, `textures_delta.clear()` before `.expect(...)`). Gates: `cargo fmt --check` pass (`0` diffs); `cargo clippy --locked --all-targets -- -D warnings` pass (`0` warnings, `5.83s`); `cargo test --locked -- --test-threads=1` **`661 passed; 0 failed; 0 ignored`** (`44.96s`); `cargo build --release --locked` pass (`3m 37s`, full `fat` LTO). Staged `dist/windows-account-playlist-mgmt-frontend/yt-rs.exe` (`19,844,096` B, SHA-256 `FC9CF6CD8AF599CAAE0B13E8C56A8BA32D7BE9122F8840EFCABA63ECCB31B08F`) + pinned `libmpv-2.dll`. `--version` exit `0` (cached `build.rs` SHA `d633aefe9427`); isolated `--portable-dir --private` smoke: `FirstUI=4ms`, `StorageInit=32.605ms`, `ERR_BYTES=0`. *(Note: `cargo test` hit the 2 pre-existing `Backend::sign_out()` tests that clear `google-session.yt-rs` — sign back in once before running the signed-in manual checklist.)*
- **Manual Windows verification:** **PASS (tested by user, 2026-12-29).**

**VERDICT: PASS (4 compile fixes + 2 UI test timing fixes; fmt/clippy/661/661 tests/release build/smoke and user manual verification PASS)**

## Account playlist refresh fixes handoff (T1/T3, 2026-12-29)

- **Baseline `main` SHA:** `ad56f73b74941b72f2b4b6a03b2da629682783f4` (working tree changes only; not committed/pushed).
- **Scope:** T1 (newly created Google-account playlist missing from `Playlists` until manual Refresh) and T3 (adding a normal video or Short to an account playlist updated its cover count but the item was missing inside the playlist until manual Refresh). No API contract, local playlist/Favorites, account/profile architecture, private-session feed, timeout, playback/Shorts/feed generation, or UI design/animation/scrolling changes.
- **T1 fix:** `AccountPlaylistsPage::contains_playlist` (`src/api/account_library.rs`) matches the created ID structurally; `Backend::fetch_account_playlists_after_create` (`src/backend.rs`) uses the existing single account-playlists task slot to retry `FEplaylist_aggregation` up to 5 attempts with 250 ms linear backoff (2.5 s max), stopping as soon as the created ID appears upstream, returning errors immediately, and never fabricating/splicing entries. `start_account_playlists_after_create` (`src/app/account_library.rs`) wires it from the confirmed `AccountActionDone` create branch (`src/app/state.rs`); manual Refresh and other rebuilds remain single-read.
- **T3 fix:** `invalidate_playlist_discovery` (`src/app/discovery.rs`) removes saved snapshots for the mutated `Route::Remote(RemoteTarget::Playlist(id), _)` only, marks an owned stale in-memory playlist page unloaded so reopening fetches fresh upstream data (covers the Watch/Shorts/AccountPlaylists non-discovery detour), and preserves immediate refresh when that playlist is open. Called from `mark_account_playlists_dirty` (`src/app/account_library.rs`) on confirmed add/remove only; failed mutations keep caches.
- **Tests/gates (Windows x64):** 6 new focused tests in `src/app/tests.rs::account_library_tests` (stale-to-fresh convergence & ordering, immediate stop when present, immediate stop on error, bounded exhaustion with no fabricated entries, saved-snapshot + unrelated-snapshot + failed-mutation + Short-reopen coverage, in-memory page invalidation + stale-generation rejection + Short-reopen coverage). `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings; `cargo test --locked` **667 passed; 0 failed; 0 ignored**; `cargo build --release --locked` pass (`3m 43s`) producing `target\release\yt-rs.exe` (`19,857,408` B, SHA-256 `8D7BE25F3B1A754C65316AD20D70E2F80DC09657A45632CA80AF71F4C15A7C53`). `--version` exit `0`; isolated `--portable-dir <temp> --private` Home smoke exit `0` (`TRACE_FIRST_UI elapsed_ms=4 route=feed`, `TRACE_STORAGE_INIT elapsed_ms=38.949`, benign `close:3`, `STDERR_LINES=0`).
- **Manual Windows verification:** **PASS (tested by user, 2026-12-29).** Remaining low-priority bug logged in [KNOWN_ISSUES.md](KNOWN_ISSUES.md): playlist header video count remains stale after adding a Short until refreshing or reopening the playlist.
- **Reminder:** `cargo test` still triggers the 2 pre-existing `Backend::sign_out()` tests that clear `google-session.yt-rs` from Windows Credential Manager; untouched/out of scope.

**VERDICT: PASS (T1/T3 automated scope: fmt/clippy/667 tests/release build/smoke and user manual verification PASS)**

## Browsing Identity Frontend Integration Handoff (2026-12-29)

- **Status:** Implemented and preserved on `main` at `3ecee291bf2fa40b63f2c1d9ae06f146969f362b` (baseline `084462c65d5e3a4e327c0d597dec5a2af5e507f2`). Stopped at the strict **2-failed-CI-run cap**.
- **Modified files (4):** `src/app/runner.rs`, `src/ui/helpers.rs`, `src/ui/shell.rs`, `src/ui/sidebar.rs`.
- **CI outcome:**
  - `a225f97243` (run `52534072478`): failed `cargo fmt --check` (2 hunks in `src/ui/shell.rs`).
  - `3ecee291bf` (run `52534417282`): `cargo fmt --check` **PASS**, `cargo check --locked --all-targets` **PASS**, `cargo clippy --locked --all-targets -- -D warnings` **PASS**, `cargo test --locked` **684 passed; 1 failed** (`ui::shell::tests::browsing_identity_switcher_and_header_reflect_active_identity` at `src/ui/shell.rs:3359:9`). Release build and smoke skipped.
- **Exact fix for local Antigravity:**
  - In `src/ui/shell.rs:3306` (`node_selected` inside `browsing_identity_switcher_and_header_reflect_active_identity`), `WidgetInfo::selected(egui::Role::Button, enabled, active, label)` exposes the toggled state on `accesskit::Node` (rather than `is_selected()`, which returned `None` -> coerced to `false`). Read `n.toggled()` (matching `egui::accesskit::Toggled::True` / `Toggled::False`) or `n.is_selected().or_else(|| n.toggled().map(|t| t == egui::accesskit::Toggled::True))` in that helper, then run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked -- --test-threads=1` *(reminder: 2 pre-existing `Backend::sign_out()` tests clear host Credential Manager `google-session.yt-rs`)*, and `cargo build --release --locked`.
- **Local Windows fix & verification (2026-12-29, uncommitted on top of `7d476ea`):** Fixed `node_selected` in `src/ui/shell.rs:3307-3316` to fall back to `n.toggled().map(|t| t == egui::accesskit::Toggled::True)`. Gates: `cargo fmt --check` pass (`0` diffs); `cargo clippy --locked --all-targets -- -D warnings` pass (`0` warnings, `10.43s`); `cargo test --locked -- --test-threads=1` **`685 passed; 0 failed; 0 ignored`** (`55.33s`); `cargo build --release --locked` pass (`6m 42s`, full `fat` LTO). Staged `dist/windows-browsing-identity-frontend/yt-rs.exe` (`19,910,144` B, SHA-256 `068AF662234D7BCC0ED0A44F938A60502AF52F3B0C509DA0DBBA875CD06517BD`) + pinned `libmpv-2.dll`. `--version` exit `0` (cached `build.rs` SHA `d633aefe9427`); isolated `--portable-dir --private` smoke: `FirstUI=8ms`, `StorageInit=52.273ms`, `ERR_BYTES=0`. *(Note: `cargo test` hit the 2 pre-existing `Backend::sign_out()` tests that clear `google-session.yt-rs` — sign back in once before running the signed-in manual checklist.)*
- **Manual & live Windows verification (2026-12-29): FIX NEEDED.** T2–T7 and T10–T12 pass (T4/T6 aside from T1a's missing PFP; T10 aside from T8's miniplayer Short). **Open fixes needed:** **T1a** (Google PFP/name dropped after `set_browsing_scope` epoch bump), **T1b** (`resolve_browsing_identity` returns `Local` when `pref == None`), **T8** (Shorts keeps same Short and miniplayer across identity switches), **T9** (Google-account watch writes leak into `Default`'s local `watch_history` because `flush_playback_progress` lacks `self.browsing_as_account()`), and **Local history thumbnail black bars** (`hqdefault.jpg` 4:3 letterboxed).

**VERDICT: FAIL (FIX NEEDED — T1, T8, T9, and local history thumbnail black bars)**

## Browsing-Identity & Local History Thumbnail Fixes Handoff (2026-12-29)

- **Status:** Fixed and verified locally (uncommitted on top of `cc01ce7`; **not committed or pushed**, awaiting user approval).
- **Artifact:** `dist/windows-bi-fixes/yt-rs.exe` (`19,912,704` B, SHA-256 `F302BBE1D4A9BF719C2A112252742D66ED2F3959CDC2BA83D720004630EE8181`) + pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Changed files (8):** `src/app/identity.rs`, `src/app/shorts_feed.rs`, `src/app/state.rs`, `src/app/library.rs`, `src/ui/mod.rs`, `src/thumbs.rs`, `src/ui/history.rs`, `src/app/tests.rs`.
- **Root causes fixed:**
  - **T1a:** startup `refresh_account_name` ran before `apply_browsing_scope()`, so the scope epoch bump discarded the `AccountMetadata` answer; now runs after `apply_browsing_scope()` and refreshes on identity switch when `account_name` or `account_avatar` is missing.
  - **T1b:** `resolve_browsing_identity(None, true, ...)` fell into `_ => Local`; now selects `BrowsingIdentity::Account`.
  - **T8:** switching identities or toggling private mode did not clear `self.shorts`/`self.watch`/`mpv`/`Route::Shorts(old_id)`; added `reset_active_shorts_player()`, restarted `Route::ShortsFeed` after `switch_profile` and after `sync_privacy_and_global()` in `TogglePrivateSession`, and cleared `feed_sourced` on normal Watch routes.
  - **T9:** `flush_playback_progress` and `on_video_switching` lacked `self.browsing_as_account()`, leaking Google-account watches into local profile 1; guarded both and updated legacy `fp46b` test.
  - **Local history thumbnails:** `draw_thumb` painted 4:3 letterboxed `hqdefault.jpg` with uncropped `0..1` UVs; re-exported `ui::cover_uv` (`pub(crate)`), added `ThumbCache::paint_cover`, and wired `draw_thumb` to it.
- **Verification (Windows x64):** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` `0` warnings; `cargo build --release --locked` pass (`3m 56s`); `cargo test --locked -- --test-threads=1` **`689 passed; 0 failed; 0 ignored`** (`48.00s`); live isolated signed-in verification confirmed T1b, T1a (fresh launch + after Local restart), T8 (distinct Shorts feeds + no stuck miniplayer), T9 (`0` local rows on Google watch; profile 2 only on `LocalSeeded`), and crisp 16:9 edge-to-edge local history thumbnails.
- **Reminder:** Running `cargo test` triggered the 2 pre-existing `Backend::sign_out()` tests and cleared `google-session.yt-rs` from Windows Credential Manager (`* NONE *`). Sign in once more before manually testing signed-in flows.
- **Manual Windows verification (2026-12-29): PASS (tested by user).** T1a, T1b, T8, T9, and local history thumbnail cover cropping all approved. Note logged in [KNOWN_ISSUES.md](KNOWN_ISSUES.md): Google account history does not show newly watched videos instantly and requires a manual refresh.

**VERDICT: PASS (automated gates, 689/689 tests, release build, live signed-in checks, and user manual verification PASS)**

## WIN-FP4.5D9-001 handoff: Shorts mini-player leak fixed in code (2026-12-29)

- **Baseline:** fresh `main` clone `9fb91dc60b0e0d460c59b25e3a053eeae63c78d1` in an isolated Temp directory; uncommitted/not pushed; main local project untouched.
- **Root cause:** `Route::watch_id()` includes `Route::Shorts(_)`, so `toggle_mini_player` (`src/app/desktop.rs`), `presentation_mode`, and the runner mini-player treated a loaded Short as a normal Watch after leaving the immersive player; generic activation preserved `watch` on Back/sidebar navigation.
- **Changed files (3 source + 3 docs):** `src/app/desktop.rs` (`I` no-op on `Route::Shorts(_)`), `src/app/state.rs` (`stop_shorts_playback_when_leaving` called from `navigate`/`go_back`/`go_forward` for non-player destinations: flush progress, `mpv.stop()`, abort watch group, bump `watch_gen`, Idle/clear `watch`), `src/app/tests.rs` (5 new regressions), plus `PROGRESS.md`/`HANDOFF.md`/`KNOWN_ISSUES.md`. Player-to-player transitions still go through `activate_route`; normal-video mini-player, PiP, Shorts feed logic, quality/ABR/audio, identity, animations/scrolling untouched.
- **Verification (Windows x64):** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings; focused `fp45d9_shorts_tests` 14 passed and `miniplayer` 12 passed; `cargo test --locked` **694 passed; 0 failed; 0 ignored**; `cargo build --release --locked` pass (`7m 20s`) → `target\release\yt-rs.exe` (`19,914,240` B, SHA-256 `F0966C24814877542F6F40E4B773C8CF59EF9104543BB90564D6C8AF54E990E3`). `--version` exit 0. Isolated `--portable-dir <temp> --private` smokes exit 0 with empty stderr: Home (`FirstUI=6ms`, `StorageInit=41.652ms`) and Shorts route (`FirstUI=8ms route=shorts`, `StorageInit=37.593ms`).
- **Manual verification (2026-12-29): PASS (tested by user).** Shorts `I` stays immersive, Back/sidebar stop cleanly with no mini-player or residual audio, Shorts Next/Prev work, and normal video `I`/Back mini-player round-trip is unchanged.

**VERDICT: PASS (WIN-FP4.5D9-001 automated gates, 694 tests, release build, smokes, and user manual verification PASS)**

## Google Account Playlist Management Part 2 handoff — rename / delete / Liked-videos removal / count sync (2026-12-30)

**Baseline `main` SHA:** `0f1a93cfa54d81e36574de338291658d905c7175` (fresh clone; `git status` clean before any edit). Full contract in [docs/ACCOUNT_PLAYLIST_MANAGEMENT_PART2_HANDOFF.md](docs/ACCOUNT_PLAYLIST_MANAGEMENT_PART2_HANDOFF.md).

**Scope:** backend + application state only. The four mandatory features — playlist rename (`browse/edit_playlist` `ACTION_SET_PLAYLIST_NAME`), playlist delete (`playlist/delete` confirmed by the `handlePlaylistDeletionCommand` echo), Liked-videos removal (reusing the existing verified `like/removelike`), and the logged playlist-header count staleness fix — plus the optional cover-customization investigation (deferred with documented reasons). No frontend dialogs/menus (the three new `UiAction`s `AccountRenamePlaylist` / `AccountDeletePlaylist` / `AccountRemoveFromLikedVideos` are `#[allow(dead_code)]` forward contracts), no local playlist management change, no playback/Shorts/ABR/identity-architecture change, no new dependency. Do not push to GitHub.

**Verified contracts (research-first):** rename from YouTube.js `PlaylistManager.setName` + `PlaylistEditEndpoint` (`browse/edit_playlist`); delete cross-checked across YouTube.js `DeletePlaylistEndpoint` (`playlist/delete`, `{playlistId}`), kaset's live-probed API discovery (bare `playlistId`, `VL` stripped), and the reference implementation's `handlePlaylistDeletionCommand.playlistId == Some(id)` echo requirement (the exact confirmation rule adopted — a deletion is never reported without it); unlike = the app's existing `AccountActionKind::RemoveLike`; the authoritative count = `playlistHeaderRenderer.numVideosText` (the field WIN-FP2-001 already trusts) plus the aggregation rows' count texts. Nothing was guessed; no code was copied from the GPL reference (contract study only).

**What was implemented (11 source files + 1 new doc):** `AccountActionKind::{RenameAccountPlaylist, DeleteAccountPlaylist}` + `PlaylistDeleted` outcome with echo confirmation and honest failures (`src/api/enrich.rs`); `BrowsePage.advertised_count` + `PlaylistEntry::advertised_count()` + shared `parse_count_text` (plain plurals only — formatted counts stay unknown) (`src/api/discovery.rs`, `src/api/account_library.rs`); one bounded convergence spine for account-playlists reads (`PlaylistListConvergence`, 5 attempts / 250 ms backoff / final page authoritative) with the post-delete/-rename/-count public fetches (`src/backend.rs`); guarded `rename_account_playlist` / `delete_account_playlist` / `remove_from_account_liked` with system-family protection (the `VL` strip applied before the guards — `VLWL` can never bypass it), the shared duplicate-write gate, post-confirmation refreshes (title/disappearance/count convergence, detail-snapshot drops, open-dead-page navigation, Liked-list rebuild + `account_liked_state` sync, never-loaded `dirty`) (`src/app/account_library.rs`, `src/app/state.rs`, `src/app/actions.rs`); the playlist-detail badge rendering the authoritative advertised total instead of the loaded-row count (`src/ui/discovery.rs`).

**Count fix specifics:** the logged bug had two diagnosed causes — the aggregation list was only marked `dirty` (never refreshed while displayed or replayable, so the count sat stale until a manual refresh/reopen) and the detail badge was calculated from partially loaded rows. Both are fixed: a confirmed add/remove now rebuilds the settled list through the `UntilCount` convergence (the advertised pre-mutation count ± 1 — genuine upstream metadata, never a locally calculated total) while the open-detail-page refresh (T3) and the post-create convergence (T1) are preserved unchanged; the badge now reads `numVideosText`.

**Linux gates (this sandbox):** `cargo fmt --check` pass (`0` diffs); `cargo check --locked --all-targets` exit `0` — only the 5 pre-existing Linux-only baseline warnings; `cargo clippy --locked --all-targets -- -D warnings` fails on exactly those same 5 pre-existing findings — **zero new findings**; `cargo test --locked` **711 passed; 0 failed; 0 ignored** (694 prior + 17 new; all mutations loopback-mocked with request capture); `cargo build --release --locked` pass (Linux binary `27,349,552` B, SHA-256 `cd1b4f88ca1b0a8772b6500f84fb5ad85aa2388970a93733ed93ea11bdb43d65`); `--version` smoke exit `0`. No display server in this sandbox — no GUI runtime smoke, and **no Windows verification is claimed**.

**Next agent (frontend phase):** the rename dialog (title field emitting `AccountRenamePlaylist`), the delete confirmation dialog (the explicit action emitting `AccountDeletePlaylist` — destructive, never blindly retried), and the Liked-videos row menu item (emitting `AccountRemoveFromLikedVideos`), per §3 of the handoff doc; gate the affordances on the account identity and hide them for the system families; in-flight feedback through `account_playlist_mutation_in_flight`. Then the signed-in Windows smoke checks (rename converges the list title; delete removes the playlist only after the echo and navigates an open page away; a Short add updates the header count without a manual refresh; the Liked row disappears after the removal).

**VERDICT: PASS (backend scope; fmt/clippy zero new findings/711 tests/release build/version smoke PASS; frontend + signed-in verification pending)**

**Local Windows build & verification (2026-12-30, on top of `0f1a93c`):** `cargo fmt --check` pass (`0` diffs); `cargo clippy --locked --all-targets -- -D warnings` pass (`0` warnings, `38.72s`); `cargo test --locked -- --test-threads=1` **`712 passed; 0 failed; 0 ignored`** (`59.45s`; `google-session.yt-rs` confirmed intact afterward); `cargo build --release --locked` pass (`7m 14s`, full `fat` LTO). Staged `dist/windows-account-playlist-mgmt-part2/yt-rs.exe` (`19,936,768` B, SHA-256 `2660BDF436DE54A746556E5968461078D2306AA3A62980063F8647C7FD13C78D`) + pinned `libmpv-2.dll`. `--version` exit `0` (cached `build.rs` SHA `d633aefe9427`); isolated `--portable-dir --private` Home smoke exit `0` (`FirstUI=9ms`, `StorageInit=58.054ms`, `STDERR_BYTES=0`). **Manual Windows verification (2026-12-30): PASS (tested by user).** Frontend dialogs remain the next phase.

## Google account playlist management Part 2 — Frontend Handoff (2026-12-30)

- **Latest code commit:** `43ae3f056f652a87ad017e71528c3d27e6528e29` (prior Attempt 1 `421cdc04b337e48be418b20a3287e35d1ac4022a`; baseline `1ce39621ab4c5667d02b9524df3a9afdd06bf94c`).
- **Implemented:**
  - `Rename playlist` menu item + dialog (`src/ui/account_library.rs`, `src/ui/discovery.rs`): pre-filled with current title, validates trimmed length 1–150, disables duplicate submissions while in flight, emits `UiAction::AccountRenamePlaylist { playlist_id, title }`.
  - `Delete playlist` menu item + destructive confirmation dialog (`src/ui/account_library.rs`, `src/ui/discovery.rs`): shows playlist name and honest Google-account permission note (does not claim ownership), Enter never submits, emits `UiAction::AccountDeletePlaylist { playlist_id }` only after clicking `Delete`; hidden for Mixes, `WL`/`LL`/`RD…` (including `VL…`-prefixed), and explicitly non-editable detail pages (`isEditable == false`). Playlist stays listed until backend confirmation.
  - `Remove from Liked videos` (`src/ui/components.rs`): appears in the 3-dot menu on `Route::AccountLikedVideos` only when Google browsing identity is active (`account_playlists.is_some()`), disabled while `mutation_in_flight`, emits `UiAction::AccountRemoveFromLikedVideos { video_id }`, never touches local `Favorites`.
  - Identity isolation (`src/app/identity.rs`, `src/ui/account_library.rs`, `src/ui/helpers.rs`): all mutation controls require active Google browsing identity (non-private); switching identities calls `clear_account_playlist_dialogs(ctx)` immediately and dialogs also auto-close on epoch mismatch or private mode.
- **CI outcome (Run `52680903009`):** `Build, Lint & Test (Windows x64)` (`163034482500`) **PASS** (`fmt`, `check`, `clippy -D warnings`, `717/717` tests, release build, `--version` smoke, artifact ID `18211188914`, SHA-256 `bd13ed71c9a8d259f5788f9807757aa23aea551ec82363f1b77fa466a0ee475e`). `Dependency & License Policy Audit` (`163034482165`) retains the pre-existing `cargo-audit`/`cargo-deny` failure.
- **Deferred:** Custom playlist covers (unverified main-site WEB upload contract; see `docs/ACCOUNT_PLAYLIST_MANAGEMENT_PART2_HANDOFF.md` §6).
- **Windows manual verification checklist (PENDING — not claimed passed):**
  1. Signed in as Google identity on `Account > Playlists`: open `...` menu on an owned playlist → confirm `Rename playlist` and `Delete playlist` appear; confirm they are hidden on Mixes and system playlists (`WL`/`LL`/`RD…`).
  2. Click `Rename playlist`: confirm current title is pre-filled, blank or >150 char names show inline validation without sending a request, valid rename disables duplicate submits (`Renaming…`) and list/detail title updates after confirmation.
  3. Click `Delete playlist`: confirm title and Google-account warning appear, pressing Enter or Cancel does not delete, clicking destructive `Delete` keeps the playlist until upstream confirms and navigates away if deleted from the playlist detail page.
  4. On `Account > Playlists` detail page of a non-editable playlist (`isEditable: false`): confirm `Rename playlist` and `Delete playlist` are hidden; for a saved/non-owned playlist where ownership is unknown, confirm upstream rejection surfaces verbatim without removing the playlist.
  5. On `Account > Liked videos`: open `...` menu → click `Remove from Liked videos` → verify row disappears after refresh, watch page like state syncs, and local `Favorites` is unaffected.
  6. Open a rename or delete dialog, then switch to a local profile or Private Session → confirm dialog closes immediately and no mutation controls appear in local or private mode.

## Google account playlist deletion confirmation handoff (2026-12-30)

- **Baseline:** fresh `main` clone `4218ec7a8576052cd817c8c55d7125d89aecdcef` (isolated Temp workspace; uncommitted/not pushed; automated tests used loopback mocks only — no real playlist deleted).
- **Root cause:** `src/api/enrich.rs` only accepted the `command.commandExecutorCommand.commands[].handlePlaylistDeletionCommand.playlistId` echo. Live WEB `playlist/delete` success arrives as an error-free `STATUS_SUCCEEDED`/bare shape without that envelope, so confirmed deletions fell into `AppError::Parse` ("unexpected response format"), skipped the post-delete refresh, and only disappeared on manual Refresh. Rename/create/add/remove were unaffected (separate contracts).
- **Changed files (4 source + 3 docs):** `src/api/enrich.rs` (recursive requested-ID echo search; `STATUS_SUCCEEDED` direct confirmation; explicit failure status stays a genuine error; ambiguous error-free answers run bounded complete-list read-back — 5 rounds, terminal-page pagination, never re-sends delete, incomplete pagination ≠ proof — and settle as new `PlaylistDeleteUnconfirmed`), `src/app/state.rs` (unconfirmed arm: one authoritative list refresh + honest uncertainty note; confirmed arm unchanged; epoch guard unchanged), `src/app/account_library.rs` (`refresh_account_playlists_after_unconfirmed_delete`, no local removal/detail invalidation), `src/app/tests.rs` (mock exact delete bodies + regressions), plus `PROGRESS.md`/`HANDOFF.md`/`KNOWN_ISSUES.md`. Confirmation dialog, system-playlist protection, creation/rename/item ops, Liked videos, local playlists, identity architecture, playback/UI/covers/animations untouched.
- **Verification (Windows x64):** `cargo fmt --check` clean; strict Clippy 0 warnings; focused API/app delete + duplicate/stale-epoch tests pass; `cargo test --locked` **720 passed; 0 failed; 0 ignored**; `cargo build --release --locked` pass (`5m 17s`) → `target\release\yt-rs.exe` (`20,003,840` B, SHA-256 `3E75DE29FED5EA1D04C4D4BC22C29E6AE871EC0105C08ACC7AD3D0D2DD0FE629`). `--version` exit 0; isolated private Home smoke exit 0 (`FirstUI=4ms`, `StorageInit=35.041ms`, empty stderr).
- **Manual Windows verification:** **PASS (tested by user, 2026-12-30).** The user verified the deletion confirmation fix on Windows: successful deletion disappears automatically with the success note and no format error; genuine failures remain visible. See `PROGRESS.md` for the full evidence.

**VERDICT: PASS (deletion-confirmation fix: fmt/clippy/720 tests/release build/smoke and user manual verification PASS)**

## Independent default playback quality settings handoff (2026-12-30)

- **Status:** Implemented and pushed to `main` at **`28c145de8922a06dc5c020c859e6ba431e77be50`** (prior attempt `89f86c8dab8cfb983772d4b272ba727d0f95d86f`; baseline `4218ec7a8576052cd817c8c55d7125d89aecdcef`). Stopped at the strict **2-failed-CI-run cap**.
- **Modified files (14):** `src/storage/models.rs`, `src/storage/schema.rs`, `src/storage/repo_library.rs`, `src/ui/helpers.rs`, `src/app/library.rs`, `src/app/state.rs`, `src/app/actions.rs`, `src/app/runner.rs`, `src/ui/library_views.rs`, `src/ui/history.rs`, `src/ui/collections.rs`, `src/ui/subscriptions.rs`, `src/ui/storage.rs`, `src/app/tests.rs`.
- **CI outcome (2/2 failed runs used):**
  - Run `52699544569` (`89f86c8dab8cfb983772d4b272ba727d0f95d86f`): `Build, Lint & Test (Windows x64)` (`163095335966`) failed `cargo fmt --check` (4 formatting diffs in `src/app/tests.rs` and `src/ui/library_views.rs`).
  - Run `52699994145` (`28c145de8922a06dc5c020c859e6ba431e77be50`): `cargo fmt --check` **PASS**; `Build, Lint & Test (Windows x64)` (`163096788503`) failed `cargo check --locked --all-targets` on **1 error only**:
    - `src/app/tests.rs:4493:26` — `error[E0422]: cannot find struct, variant or union type \`VideoLink\` in this scope` (`Route::WatchLink(VideoLink {`).
  - `Dependency & License Policy Audit` retains the pre-existing `cargo-audit`/`cargo-deny` failure (unrelated, untouched).
  - `clippy`, `cargo test --locked` (expected 720 prior + 3 new tests), release build, and CLI smoke were **not reached**.
- **Exact one-line fix for next local/CI run:**
  - Change `Route::WatchLink(VideoLink {` at `src/app/tests.rs:4493` to `Route::WatchLink(crate::api::VideoLink {` (or add `use crate::api::VideoLink;`).
  - Then run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked -- --test-threads=1`, and `cargo build --release --locked`.
  - New tests added: `storage::schema::tests::migrates_v2_quality_mode_into_independent_shorts_quality_mode`, `ui::library_views::tests::settings_playback_quality_dropdowns_are_independent_and_complete`, and `app::tests::independent_playback_quality_defaults_overrides_and_profile_isolation`.
- **Windows manual verification checklist (PENDING — not claimed passed):**
  1. Open Settings → verify **Playback** appears between **Window** and **Audio and power**, and searching for playback/quality/normal/Shorts matches it properly.
  2. Under **Default video quality**, confirm **Normal videos** and **Shorts** are independent dropdowns, each listing: `Auto`, `Best available`, `Data Saver`, `Battery Saver`, `4320p (8K)`, `2160p (4K)`, `1440p (QHD)`, `1080p (Full HD)`, `720p (HD)`, `480p`, `360p`, `240p`, and `144p`.
  3. Set different defaults (e.g., `2160p (4K)` for Normal videos, `720p (HD)` for Shorts); verify changing one never modifies the other.
  4. Open a normal video and confirm it starts at the Normal videos default; open Shorts and step through multiple Shorts and confirm they use the Shorts default.
  5. Test unavailable preferred resolution (e.g., `2160p (4K)` on a `1080p` video/Short) → confirm fallback applies cleanly without overwriting the saved default.
  6. Manually change quality inside the player → confirm it applies as a temporary override for the current video only, and opening the next video/Short reverts to its saved default.
  7. Change Settings defaults while a video is actively playing → confirm current playback does not restart or switch quality.
  8. Switch between two local profiles and restart the app → confirm both preferences persist independently per profile, and existing pre-upgrade profiles migrate their saved `quality_mode` to both defaults.
  9. Check visual spacing, typography, dropdown styling, and info hint across **Dark**, **Black**, and **Light** themes.

**Local Windows fix & verification (2026-12-30, on top of `b106612`):** Fixed `src/app/tests.rs:4493` (`crate::api::VideoLink`). Gates: `cargo fmt --check` pass (`0` diffs); `cargo clippy --locked --all-targets -- -D warnings` pass (`0` warnings, `12.84s`); `cargo test --locked -- --test-threads=1` **`723 passed; 0 failed; 0 ignored`** (`57.02s`; `google-session.yt-rs` confirmed intact afterward); `cargo build --release --locked` pass (`3m 45s`, full `fat` LTO). Staged `dist/windows-independent-playback-quality/yt-rs.exe` (`20,015,104` B, SHA-256 `EF03F7DE35D53F1AABE29CFC58F269D9BF11BB6DF6E94DC3BAA71D89AF718C5A`) + pinned `libmpv-2.dll`. `--version` exit `0` (cached `build.rs` SHA `d633aefe9427`); isolated `--portable-dir --private` Home smoke exit `0` (`FirstUI=4ms`, `StorageInit=29.789ms`, `STDERR_BYTES=0`). **Manual Windows verification (2026-12-30): PASS (tested by user).**

**VERDICT: PASS (local fix + Windows fmt/clippy/723 tests/release build/smoke and user manual verification PASS)**

---

# Native Download Manager Backend Handoff (2026-12-30, Linux backend phase)

**Baseline `main`:** `afcf373212ae3fa7d068e55cbd05704c01bc224b` (fresh clone, clean tree). Nothing was pushed; the work exists as local modifications and is delivered as `yt-rs-download-backend-modified-files.zip`.

**Status:** Backend complete and verified on Linux (automated tests; Windows runtime verification **pending**). The Downloads **UI page is not built** — the frontend contract lives in **[docs/DOWNLOAD_MANAGER_BACKEND_HANDOFF.md](docs/DOWNLOAD_MANAGER_BACKEND_HANDOFF.md)** and covers: the `UiAction::Download*` action surface, the state model (`DownloadStatus`/`DownloadItemView`/events), quality selection, progress/error honesty rules, the offline-playback contract, storage/deletion behaviour, optional-FFmpeg policy, known limitations, and Windows manual test cases.

**What the next engineer/AI should know (short version of the full handoff doc):**
1. **Architecture.** `src/downloads/` is a self-contained subsystem (`DownloadManager` facade in `mod.rs`, transfer engine in `engine.rs`, model/paths/merge/persist beside it). It runs on the existing backend Tokio runtime, uses the existing reqwest client, and persists through the existing SQLite storage worker (library.db v4 `downloads` table). It never touches the mpv playback engine; offline playback loads local files through the unchanged `MpvPlayer::load`.
2. **Correctness invariants (all test-enforced).** Partial data lives in hidden `.part` siblings and is only appended after `206 Content-Range` validation (or `200` at offset 0); incompatible/lying responses discard the partial and restart from zero; totals come from upstream metadata only (unknown stays unknown); disk-full (`ENOSPC`) is a retryable `DiskFull` failure with the partial kept.
3. **Identity/privacy.** Downloads are attributed to the active local profile (files under `data/downloads/<profile_id>/`, rows cascade on profile delete). Private sessions refuse new enqueues; running items keep finishing under their own profile. Account browsing does not disable downloads (files are local-device artifacts; stream resolution uses the same authenticated session as playback).
4. **Resource bounds.** Max 2 concurrent transfers; 1 MiB Range chunks with 64 KiB reads (bounded memory); downloads pace down to ≤4 MiB/s while local playback is active; progress persistence is debounced (5 s).
5. **Frontend integration points.** Emit `UiAction::Download*` variants; read `manager.items(profile)` each frame; drain `manager.take_events()` (already wired into `YtApp` as `downloads: DownloadsSession` with notices); call `download_options(&watch.streams)` synchronously on the Watch page or `DownloadQueryOptions` elsewhere. `DownloadPlay(id)` plays finished items offline.
6. **Verification done.** `cargo test --locked`: **758 passed / 0 failed** (722 pre-existing + 36 new; none weakened). `cargo fmt --check` and `cargo build --release --locked` pass. `cargo clippy --locked --all-targets -- -D warnings` fails **only** on the pre-existing `platform/win_shell.rs` Linux dead-code set — byte-identical failure exists on the untouched baseline clone (logs preserved); zero new diagnostics from this work.
7. **Not done / next steps.** Downloads page UI (AI Studio phase), Windows runtime verification (manual cases in the handoff doc §9), optional per-download audio-track picker, captions/subtitle download support.

**VERDICT: PASS (backend + Linux automated verification; clippy pre-existing-baseline-only failure documented; Windows runtime verification PENDING)**

**Local Windows verification & fixes (2026-12-30, uncommitted on top of `afcf373` — not pushed):** Fixed 4 Windows issues: `src/downloads/tests.rs:876-888` (`E0433` Unix-only `PermissionsExt::from_mode`), `src/downloads/engine.rs:515-545` (replaced `.append(true)` with `.create(true).truncate(false).read(true).write(true)` + `SeekFrom::Start(len)` to fix Windows `ERROR_ACCESS_DENIED` on `file.set_len(0)` during partial discard/restart), `src/downloads/paths.rs` (Windows `112 | 39` disk-full classification + `(112, 5)` test error codes), and `src/downloads/merge.rs` (case-insensitive `.exe` check). All 5 gates passed: `cargo fmt --check` clean, `cargo check --locked --all-targets` (`4.37s`), `cargo clippy --locked --all-targets -- -D warnings` (`0` warnings, `5.53s`), `cargo test --locked -- --test-threads=1` **`759 passed; 0 failed; 0 ignored`** (`68.20s`, `36/36` `downloads::`, `9/9` `streams::resolver::`, `google-session.yt-rs` intact), `cargo build --release --locked` (`4m 06s`). Staged `dist/windows-download-manager-backend/yt-rs.exe` (`20,321,280` B, SHA-256 `D9EEE7120F92B37C4D8A2BD5D71AC938141418234173A5EF4FBE764C2FFBB13D`) + pinned `libmpv-2.dll`. `--version` exit `0` (cached `build.rs` SHA `d633aefe9427`); isolated `--portable-dir --private` smoke exit `0` (`STDERR_BYTES=0`, `DOWNLOADS_DIR_EXISTS=True`, `SCHEMA_VERSION=[(4,)]`, `DOWNLOADS_TABLE=[('downloads',)]`, `FirstUI=4ms`, `StorageInit=36.008ms`). Audit follow-ups logged in `KNOWN_ISSUES.md` (cross-profile `download_id` `INSERT OR REPLACE` collision on restart, `CON.foo` embedded-dot names, `\\?\` verbatim canonicalized external paths). Manual §9 checklist remains **PENDING**.

---

# Downloads Frontend Integration Handoff (2026-12-30)

- **Status:** Pushed to `main` (`1fae60d280eb5fed3b12971b90da3b77dce62566` + `c280b72b760cb7790730f0ec5c42c77559d50163`, 1 new + 16 modified = 17 files). **Stopped at 2/2 CI cap** on `Verify formatting`:
  - Run `52748813161` (`1fae60d`): 19 `rustfmt` diffs, all in `src/ui/downloads.rs` (all other 16 files passed `fmt`).
  - Run `52749255970` (`c280b72`): **1 remaining `rustfmt` diff** at `src/ui/downloads.rs:1911` (`if submit && authorized && let Some(opt) = selected_opt {` → multi-line `if submit\n    && authorized\n    && let Some(opt) = selected_opt\n{`).
  - `check`, `clippy -D warnings`, `cargo test --locked`, `cargo build --release --locked`, and CLI smoke were **not reached**.
- **Backend authorization blocker (intentional safe gate):** `PlayerStreams` / `resolve_for_download` / `download_options` do **not** expose an explicit per-video download authorization/entitlement field. Production callers pass `download_authorized: None`, keeping Watch `•••`, card context-menu `Download`, and the Download dialog `Download` confirm button **disabled** with `DOWNLOAD_AUTH_BLOCKER_NOTE`. To enable real downloads once the backend adds authorization, pass `Some(true)` only when the backend confirms explicit permission.
- **Unresolved backend limitations (unchanged):** cross-profile `download_id` `INSERT OR REPLACE` collision on restart (`Medium`), `CON.foo` embedded-dot reserved names (`Low`), verbatim `\\?\` canonicalized external paths (`Low`), and pre-existing `Dependency & License Policy Audit` CI job failure.
- **Next steps:** Run `cargo fmt` (fixes `src/ui/downloads.rs:1911`), then run `cargo fmt --check`, `cargo check --locked --all-targets`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked -- --test-threads=1`, and `cargo build --release --locked`.
- **Windows manual verification checklist (PENDING — not claimed passed):**
  1. Confirm **Downloads** appears enabled under **On this device** for both guest and signed-in users (not under **Your account** and no longer marked **Upcoming**).
  2. Check layout, spacing, typography, filters (`All`/`Active`/`Completed`/`Issues`), search input, and empty states across **Dark**, **AMOLED Black**, and **Light** themes and narrow/wide window sizes.
  3. Confirm Watch `•••` menu and video card context menus display **Download** as disabled with the authorization blocker tooltip (never bypassed when only stream URLs exist).
  4. Verify profile isolation: switching local profiles shows only that profile's downloads (`DownloadManager::items(active_profile_id)`).
  5. Verify private sessions show the private banner, disable Resume/Retry/Resume interrupted, and clear any open download/confirmation dialog immediately.
  6. Once backend download authorization is wired: test quality picker (only backend options, estimated size shown only when known), **Offline in yt-rs** vs **Save as files**, native Windows folder picker (`CREATE_NO_WINDOW`), FFmpeg detected/missing notice, pause/resume/cancel confirm/retry/play offline, delete confirmation checkbox default (`true` for Managed / `false` for External), and unknown-total indeterminate progress sweep.
  7. Confirm zero regressions to playback, Shorts, feeds, scrolling, animations, or Google account flows.

**Local Windows fix & verification (2026-12-30, pushed as `2892f50`):** Fixed `src/app/runner.rs` (`LibrarySection` import), `src/ui/account_library.rs` (2 test `CardViewCtx` fields), `src/ui/downloads.rs` (`Pos2` scoped to `mod tests`, `TextEdit::frame(egui::Frame::NONE)`, `thumb_w: f32`, `rustfmt` wrap, 2 type aliases, `.clamp`, and test viewport/settling/`textures_delta.clear()`/y-order selection), and `src/ui/sidebar.rs` (test viewport height `960.0`). All 5 gates passed: `fmt` clean, `check` clean (`4.94s`), `clippy -D warnings` `0` warnings (`5.41s`), `cargo test --locked -- --test-threads=1` **`768 passed; 0 failed; 0 ignored`** (`68.91s`, `9/9` `ui::downloads::tests`, `google-session.yt-rs` intact), `cargo build --release --locked` (`3m 57s`). Staged `dist/windows-downloads-frontend/yt-rs.exe` (`20,584,448` B, SHA-256 `5DFCEAEEF58D9BBADB7BB11B16232DF13587FCAE22102E98CA9F664C22EB90C5`) + pinned `libmpv-2.dll`. `--version` exit `0` (cached `build.rs` SHA `d633aefe9427`); isolated `--portable-dir --private` smokes passed for `home` (`FirstUI=5ms`, `StorageInit=33.454ms`, `STDERR=0`) and `library:downloads` (`FirstUI=3ms`, `StorageInit=29.346ms`, `STDERR=0`).

**Option A — stream-eligibility wiring (2026-12-30, uncommitted on top of `2892f50` — not pushed):** Wired `download_authorized` in `src/app/runner.rs` (Watch checks `!is_live && !is_active_live &&` playable formats; non-live/non-upcoming cards pass `Some(true)` and validate in `resolve_for_download`). Caveat: stream availability is not a YouTube license/ToS authorization flag. Gates: `fmt` clean, `check` clean, `clippy -D warnings` `0` warnings, **`768/768` tests**, `cargo build --release --locked` (`5m 31s`). Staged `dist/windows-downloads-enabled/yt-rs.exe` (`20,584,448` B, SHA-256 `EF4AC7B8F734819CCF532B204F51D083F207AC6E3FB00B0DDF9FC54C70900900`) + pinned `libmpv-2.dll`. `google-session.yt-rs` intact; `home` and `library:downloads` smokes passed (`STDERR=0`); live card menu (`Download enabled=True`) and `Download video` dialog (`1080p25 (av01) · 861 MB`, `Download enabled=True`) verified visually. Manual end-to-end download verification remains **PENDING**.

**Downloads speed upgrade (2026-12-30, on top of `2892f50`):** Upgraded `src/downloads/engine.rs` natively (zero new deps, `src/streams/chunked.rs` untouched): open-handle reuse + `5 s` batched `sync_all()`, `2 s / 64 KiB` slow-drip detection with `Connection: close` rotation and shared `alternate_cdn_host` failover, and `4`-worker parallel Range transfer (`1 MiB` `<= 8 MiB`, `2 MiB` `> 8 MiB`, bounded `BTreeMap` reorder buffer for contiguous `.part` prefix writes, short-`206` tail re-queue, overshoot `RangeBroken` guard) after sequential chunk-0 Range probe. Fixed `add_bytes`/`set_track` order to prevent final-chunk double-counting. Added `connection_close` to `fixtures.rs` and 2 tests in `tests.rs` (`slow_drip_rotates_with_connection_close_and_completes`, `large_track_uses_parallel_2mib_chunks_and_exact_bytes`). Gates: `fmt` clean, `check` clean (`8.64s`), `clippy -D warnings` `0` warnings (`10.82s`), **`770/770` tests** (`76.31s`, `google-session.yt-rs` intact), `cargo build --release --locked` (`7m 14s`). Staged `dist/windows-downloads-fast/yt-rs.exe` (`20,660,736` B, SHA-256 `985AA6B4BC3817F7CDCF5545ED6A855959C5935F21D5CA48EDE0BBDF97339122`) + pinned `libmpv-2.dll`. `--version` exit `0`; isolated `home` (`FirstUI=6ms`) and `library:downloads` (`FirstUI=5ms`) smokes `STDERR=0`. Live YouTube speed trace (`1080p25 (av01)`, `817 MB`, `STDERR=0`): peaked **`16.9 MB/s`** (~`135 Mbps`), sustained **`7.63 MB/s` avg** (~`61 Mbps`, `143.7 MB` on disk at `T=20.7s`). **Manual Windows verification (2026-12-30): PASS (tested by user).**

## D1 handoff: downloaded media offline playback lifecycle (2026-12-31)

**What was wrong.** `DownloadPlay` loaded the local files into libmpv (`mpv.load` + `begin_load`) and nothing else: the route stayed on the Downloads page, `YtApp.watch` stayed `None`, so the presentation mode resolved to `MiniPlayer` (`renders_video() == false` — the GL render loop never ran) and the mini-player gate (`watch.is_some()`) never opened. Result: audio played with no visible player anywhere, and `DownloadDelete` never stopped the mpv instance that still held the files open (audio until termination, undeletable files on Windows locks).

**What the fix does (player engine untouched):**
- `DownloadPlay` routes through `Route::Watch(video_id)`; the route activation consumes the parked `LocalPlaybackPlan` **before** the same-video seek shortcut and **without any online fetch**. The runner's deferred loader hands the plan to the player right after lazy `ensure_mpv` (`pending_local_play`).
- `start_offline_playback` presents a full offline `WatchLoad` first (title/channel/thumb-driven pages, empty stream/caption lists, `Downloaded (local)`/`Downloaded (audio only)` summaries) and then loads the local media — managed separate tracks through `mpv.load(video, audio)`, merged external exports as a single file, audio-only through `mpv.load_audio_only` — after syncing volume/speed/loop/loudness exactly like the online path. Watch page, mini-player, PiP, fullscreen, seeking and volume all work through the existing implementations.
- The active playback is **owned** by `(profile_id, download_id)` + the exact local uri in `PlaybackState::expected_uri` (`LocalPlayOwner`). `DownloadDelete` of the owner stops playback and releases file handles **before** the engine removes files (progress flushed, watch state cleared, its Watch page left); unrelated deletions never touch the playing one. The claim self-heals: any other load or stop drops it via the per-frame drain.
- Transitions: a different online watch supersedes the claim and resolves online (offline→online); a parked plan for the same video wins over the same-video shortcut (online→offline); local-file failures report honest errors instead of arming the online recovery pipeline; EOF completes (no live recovery, no Google watch-history reporting for local plays).

**Windows manual verification checklist (PENDING):**
1. Play a managed video download from the Downloads page: Watch page opens with video + audio; seek, volume, fullscreen, PiP and mini-player (navigate away) all behave like an online watch; Stats for Nerds shows `Downloaded (local)`.
2. Play an audio-only download: audio plays with the ordinary controls; no video decode (CPU noticeably lower); `Downloaded (audio only)`.
3. Play a merged external export (FFmpeg was available): single file plays with embedded audio.
4. Play a separate-track external export (no FFmpeg): video + external audio track pair plays.
5. Delete the playing download from the Downloads page while it plays: playback stops immediately (file handles released), the Watch page is left, and both files are removed (no sharing-violation failures on Windows).
6. Delete an unrelated download while one plays: playback is untouched.
7. Watch a video online, then `DownloadPlay` the same video: the local copy takes over (no re-resolve); watch another video online afterwards: it resolves online normally.
8. Offline (network disconnected): `DownloadPlay` still works end-to-end (no online resolution anywhere in the path); a local-file error surfaces as an honest playback error (no recovery loop).
9. Resume: stop part-way, replay — the local resume position applies (stored watch progress).
10. Restart recovery regression: interrupted downloads still auto-resume; `library:downloads` smoke still exits 0.

**Automated coverage:** 8 new tests (7 in `src/app/tests.rs` — routing, plan shapes, delete-stops/ preserves, claim supersession, no-online-recovery, render surfaces; 1 in `src/downloads/tests.rs` — plan ownership/metadata). Linux gates: fmt clean, check clean (5 pre-existing baseline warnings only), clippy fails only on the pre-existing baseline (diff-proven against a pristine stash), full suite green, release build green. See PROGRESS.md "D1" for exact numbers.

**Local Windows build & verification (2026-12-30, on top of `a2620c0`):** `cargo fmt --check` pass (`0` diffs), `cargo check --locked --all-targets` pass (`20.27s`), `cargo clippy --locked --all-targets -- -D warnings` pass (`0` warnings, `23.94s`), `cargo test --locked -- --test-threads=1` **`778 passed; 0 failed; 0 ignored`** (`78.32s`; `google-session.yt-rs` intact), `cargo build --release --locked` pass (`6m 45s`, full `fat` LTO). Staged `dist/windows-offline-playback-d1/yt-rs.exe` (`20,675,584` B, SHA-256 `24EDA2C22E33AD11CA516AE8F73C0F776F15F62A42BDD201F4D1DDE4AA29E6A3`) + pinned `libmpv-2.dll`. `--version` exit `0`; isolated `home` (`FirstUI=16ms`) and `library:downloads` (`FirstUI=6ms`) smokes `STDERR=0`. **Manual Windows verification (2026-12-30): PASS (tested by user).**

## D2B handoff: download manager fixes — smooth progress, remembered external folder, working FFmpeg merging (2026-12-31)

**What was wrong.**
1. *Progress bar freezes and jumps.* Parallel Range workers counted bytes only when their chunks were committed to the contiguous `.part` prefix — out-of-order chunks already fully received sat uncounted in the reorder buffer, so the bar (and speed/ETA) stalled until the gap closed and then jumped several MiB.
2. *External downloads re-picked the folder every time.* The external destination field always started empty; nothing remembered the last used folder.
3. *FFmpeg merging never worked.* The merge wrote a temporary `.<name>.merge.part` and let FFmpeg infer the muxer from the extension — `.part` is not a recognized extension, so every merge failed ("Unable to choose an output format") and exports honestly fell back to separate audio + video files.

**What the fixes do.**
- **Verified-byte progress (`src/downloads/engine.rs`).** `ProgressShared` now tracks two layers per track: the committed on-disk prefix (what a resume trusts) and `buffered` — fully verified chunk bytes received by parallel workers ahead of the prefix. The readout (size, percentage, speed, ETA) is the sum: it keeps moving during out-of-order phases. Buffered bytes are counted exactly once at arrival (the same ~2 Hz throttled UI wakes now fire on arrivals), moved — never re-counted — to the committed layer on write, and dropped whenever a parallel phase exits (pause/cancel/restart re-anchor to the disk truth; a paused record persists exactly the resumable prefix). Duplicate ranges are guarded, retries deliver disjoint ranges. Nothing else changed: chunk sizes, worker count, buffering bound, `sync_all` cadence, budgets and resume semantics are untouched; the playback pacer now feeds from received bytes (same 4 MiB/s cap).
- **Remembered external destination (schema v5).** `profiles.downloads_external_dir` (per-profile, default empty) migrates in place from v4 with the usual pre-migration backup. An external `DownloadEnqueue` the manager **accepts** stores the folder through the existing `mark_settings_dirty` → `flush_dirty_settings` → `SaveSettings` pipeline; rejected destinations and managed enqueues never touch it. The Download dialog prefills the field with the remembered folder — only when it is absolute and still exists (a vanished folder is dropped gracefully; the edit box and the existing Browse button change it). Restored across restarts with the profile snapshot; isolated per profile; no new settings page.
- **Explicit FFmpeg muxer (`src/downloads/merge.rs`).** `finalize_plan` derives the container from the track codecs (MP4 for `avc1`/`av01`/`hevc` + `aac`/`mp4a`, Matroska otherwise) and passes it to the merge, which now runs `ffmpeg -c copy -f <mp4|matroska> .<name>.merge.part` — the extension-independent, explicit format selection. The muxer argument is a fixed vocabulary (`mp4`/`matroska` only). On success the finalized file is verified to exist and be non-empty before the intermediate track files are deleted; a failed merge preserves both source tracks, records the honest `merge_note`, and cleans the temporary file. The Downloads page labels the merge phase "Processing".

**Windows manual verification checklist (PENDING):**
1. Start a large external video download (e.g. 1080p60) and watch the progress bar through a parallel phase: percentage, downloaded/total, speed and ETA should update smoothly (~2 Hz) without freezing or jumping; a mid-download pause shows the byte count of the on-disk partial (slightly below the last moving value) and resumes to completion with the correct final size.
2. External export with FFmpeg present (`ffmpeg.exe` beside the exe or `YT_FFMPEG_PATH`): after both tracks finish, the item shows "Processing", then a **single** `Title.mp4` (H.264/AAC) or `Title.mkv` (VP9/Opus) appears in the chosen folder — no separate `.video`/`.audio` leftovers, no `.merge.part`, no console window flash; the file plays end-to-end.
3. External export without FFmpeg: two separate track files plus the "FFmpeg is not installed…" note; both play through the offline path (D1 pair playback).
4. Destination memory: pick a folder via Browse and complete the export; open the Download dialog again (any video, after a restart too) — the folder is prefilled; delete/renamed folder → field starts empty (no crash, Browse still works); the setting is per profile (switching profiles gives each profile its own folder).
5. Retry/pause/cancel mid-download: progress never exceeds the true total (no double counting after retries); cancelled downloads leave no partials; failed merges keep both tracks.

**Automated coverage.** 12 new tests: three progress regressions (out-of-order stall counts buffered bytes and keeps moving; truncated-then-retried chunk never double counts — final readout equals the true total; pause drops buffered bytes and the persisted record equals the disk prefix), four real-FFmpeg merge tests (MP4 and MKV stream-copy of real lavfi-generated `libx264`/`aac` and `libvpx-vp9`/`libopus` media, decode-verified through `ffmpeg -f null`; corrupt-input failure preserves sources and reports the reason; muxer vocabulary), one end-to-end real-media export through the engine (exactly one decodable `.mkv`, single-file playback plan), one D1 regression (merged export = single-file plan, fallback = pair), the v4→v5 migration round-trip with profile isolation and sanitization, the headless app remember/restore test (managed/rejected enqueues don't touch the setting), and the dialog prefill test (existing folder prefilled, missing folder dropped). Linux gates: fmt clean; check clean (5 pre-existing baseline warnings only); clippy fails only on the pre-existing baseline (diff-proven against a pristine stash of `57c93c3`); `789 passed; 0 failed`; release build green. See PROGRESS.md "D2B" for exact numbers.

**Local Windows build & automated verification (2026-12-31, uncommitted on top of `57c93c3` — not pushed):** `cargo fmt --check` pass (`0` diffs), `cargo check --locked --all-targets` pass (`28.54s`), `cargo clippy --locked --all-targets -- -D warnings` pass (`0` warnings, `15.21s`), `cargo test --locked -- --test-threads=1` **`790 passed; 0 failed; 0 ignored`** (`69.08s`; `google-session.yt-rs` intact), `cargo build --release --locked` pass (`4m 11s`, full `fat` LTO). Staged `dist/windows-downloads-d2b/yt-rs.exe` (`20,698,112` B, SHA-256 `F84CA3817D15955E3038CCC9A7A1DD3D8F7DC97623E71EC35166F82DF72E6246`) + pinned `libmpv-2.dll`. `--version` exit `0`; isolated `home` (`FirstUI=3ms`) and `library:downloads` (`FirstUI=2ms`) smokes `STDERR=0`; SQLite schema `v5` with `profiles.downloads_external_dir` confirmed. Manual Windows verification above remains **PENDING**.

## D2A handoff: recurring mid-transfer download failures — diagnosis and recovery fix (2026-12-31)

**The report.** After D2B, the first two downloads completed, then most downloads failed after transferring for a few seconds with **"The downloaded quality is no longer available upstream."** The D2B progress bar, remembered destination, FFmpeg merging and D1 offline playback were working and had to be preserved. The D1-era `QualityUnavailable` sighting that "could not be reproduced" during D2B verification is the same defect.

**Diagnosis (D2B `e97b197` vs the passing D1 `57c93c3`, identical controlled loopback fixtures on both).**
- The D2B delta touches **no transfer-recovery logic** (progress accounting + pacing relocation + UI/storage/merge only). The failure reproduces **identically on both commits** — the defect is a latent fragility of the D1-era refresh chain that D1's manual verification never triggered; the repeated downloads of D2B testing (CDN rate limiting) exposed it.
- First actual failure: (1) a mid-transfer `401/403` was classified as URL expiry and escalated to a re-resolve immediately; (2) the download refresh ran with CDN verification, and its probe hit media URLs still inside the rate-limited window — the probe rejection discarded the primary client (VISIONOS) and the chain answered from the fallback client (IOS_PRODUCER, a different itag set); (3) the strict itag remap missed and the item was **terminated** with `QualityUnavailable`, although the source recovered seconds later and the requested quality never disappeared. A genuine persistent 403 additionally mis-surfaced as a resolution-layer `Network` error.

**The fix (smallest safe change; `src/downloads/engine.rs`, `src/streams/resolver.rs`).**
- **Mid-transfer 403 is transient until proven otherwise.** The sequential loop and parallel workers back off (500 ms / 1 s / 2 s, ≤3 rejections, fresh connection each time, streak reset whenever bytes advance) before escalating to a URL refresh; a rejection surviving all backoffs *and* four fresh re-resolves (the unchanged `MAX_RERESOLVES = 4` per track run) fails honestly as retryable `SourceUnavailable "the source kept rejecting the download (HTTP 403)"`. Expiry-driven refreshes keep their immediate fast path.
- **The download re-resolve no longer CDN-probes fresh URLs** (`refresh_player_streams_from_base` → `verify_reachability = false`, mirroring the initial resolution). The engine validates every chunk itself and bounds re-resolves; a probe here rejected the primary client whenever any of its formats was briefly rate-limited — the exact degradation of the failure chain — and spent CDN requests under the very throttling that caused the refresh. **The playback refresh keeps its verified-URL semantics unchanged.**
- **A degraded refresh retries instead of killing the item.** `re_resolve_tracks` distinguishes a refresh that answered from a different InnerTube client (`RefreshError::RepresentationGone { client_degraded: true }`, detected via `playback_ua`) from a same-client format rotation; the degraded miss is retried briefly (1 s, same bounded budget) because the primary client usually recovers, while a same-client rotation still fails immediately and honestly with `QualityUnavailable`. **Bytes from a different representation are never appended** — the remap only accepts the exact itag, and `Content-Range` validation keeps guarding the file prefix.
- Unchanged: D1 offline playback lifecycle, D2B verified-byte progress accounting, remembered external destination, FFmpeg merging, chunk sizes/worker count/buffering bound, transient/throttle budgets, `.part`/sync cadence, resume semantics, ABR, ordinary playback.

**Regression coverage (6 new tests in `src/downloads/tests.rs`, controlled loopback fixtures + synthetic media).** `mid_transfer_rejection_window_recovers_without_quality_loss` (the reproduction: transient 403 window with a healthy degraded fallback available → completes byte-exact, never touches the fallback representation, bounded resolution traffic), `genuine_access_denial_fails_honestly_without_retry_storm` (persistent 403 → honest retryable `SourceUnavailable`, strict-prefix partial, no storm), `representation_rotation_fails_honestly_with_quality_unavailable` (same-client rotation → immediate honest `QualityUnavailable`), `near_expiry_urls_refresh_and_complete` (margin-expiring URLs re-resolve to the same itags and complete), `consecutive_authorized_transfers_complete_repeatedly`, `download_completes_while_playback_is_active` (paced yet byte-exact). Existing coverage untouched: D2B progress/merge regressions, D1 offline playback lifecycle tests.

**Linux gates (fresh sandbox):** `cargo fmt --check` pass; `cargo check --locked --all-targets` pass (pre-existing baseline warnings only); `cargo clippy --locked --all-targets -- -D warnings` fails only on the documented pre-existing Linux baseline — **diff-proven identical to pristine `e97b197` via a stash comparison, zero new diagnostics**; `cargo test --locked` **`795 passed; 0 failed`** (789 baseline + 6 new); `cargo build --release --locked` pass.

**Windows manual verification checklist (PENDING — not yet performed on a real Windows machine):**
1. Several consecutive downloads in one session (with and without playback running) all complete; progress stays smooth through the D2B verified-byte readout.
2. A download that hits a transient mid-transfer hiccup (e.g. VPN switch / brief network blip / CDN throttling after heavy use) recovers and completes instead of failing with "quality no longer available"; the Downloads page shows no misleading quality loss.
3. A genuinely refused source (e.g. members-only video whose URLs 403) fails with the honest "the source kept rejecting the download (HTTP 403)" (retryable) and keeps the partial; Retry after access is restored completes it.
4. Pause/resume/cancel/retry and restart recovery still behave as documented (the recovery paths share the fixed classification).
5. Offline playback of a completed download (D1) and merged external exports (D2B) still work.

**Local Windows build & verification (2026-12-31, on top of `e97b197`):** `cargo fmt --check` pass (`0` diffs), `cargo check --locked --all-targets` pass (`27.46s`), `cargo clippy --locked --all-targets -- -D warnings` pass (`0` warnings, `14.19s`), `cargo test --locked -- --test-threads=1` **`796 passed; 0 failed; 0 ignored`** (`99.62s`; `google-session.yt-rs` intact), `cargo build --release --locked` pass (`5m 48s`, full `fat` LTO). Staged `dist/windows-downloads-d2a/yt-rs.exe` (`20,700,160` B, SHA-256 `62462C65DC9B7C1E9389FB528915BD7B4EE55763EA291663FCFA3674B1604115`) + pinned `libmpv-2.dll`. `--version` exit `0`; isolated `home` (`FirstUI=3ms`) and `library:downloads` (`FirstUI=3ms`) smokes `STDERR=0`. **T1–T9 verification (2026-12-31): PASS** — T1–T4, T6, T8, T9 verified live (`9/9` completed incl. `244 MB` / `712 MB` / `971 MB` 4K, `2/2` simultaneous, concurrent play + download, pause/resume `.part` integrity, `28.1 MB/s` peak, 4K offline play + `90%` seek `drops=0/0`), **T7 PASS** (user-confirmed Wi-Fi off), **T5 PASS with docs-only note** (recovers automatically after disconnect/reconnect without showing an explicit disconnected state, though post-recovery speed fluctuates noticeably and remains under `5 MB/s` — logged in `KNOWN_ISSUES.md`).

## D3 handoff: download manager deletion, profile isolation and filesystem fixes (2026-12-31)

**Baseline `main`:** `8b119fb576a80db4ec8a913731b858bae3954e68` (fresh clone; D1 + D2A + D2B). Nothing was pushed; the work is delivered as `yt-rs-D3-storage-fixes.zip` (13 modified source files + the three updated docs, preserving repository structure).

**What was wrong.**
1. *Deleting a download left the files on disk, and the user never saw the "Also delete saved files" option.* The removal was a best-effort fire-and-forget under possibly-open file handles, and nothing verified the confirmation flow end-to-end.
2. *Cross-profile `download_id` collision (documented audit finding).* `downloads.download_id` is a global `INTEGER PRIMARY KEY` written via `INSERT OR REPLACE`, while startup only loaded the active profile's records — a session on an empty second profile re-allocated an id another profile owned and silently overwrote its row.
3. *Windows filename/path edges (documented).* Reserved stems with additional dots (`CON.2026`), `\\?\`-verbatim canonicalized external destinations, and no overwrite protection for same-stem exports.

**What the fixes do.**
- **Delete now deletes (`src/downloads/mod.rs`, `paths.rs`, `persist.rs`, `model.rs`).** A live item is cancelled, immediately persisted as terminal *cancelled* (a crash mid-cleanup can never auto-resume a deleted download), and its files are removed only after its engine task fully returned (new `Entry::engine_done`, set by the spawn wrapper and re-armed on resume/retry) — a bounded 15 s wait off the UI thread that reports failure instead of deleting under open handles. `remove_track_files` returns a per-file reason: missing = already gone, locked/permission = 4 attempts at 250 ms then an honest failure. **A failed removal never silently discards the record**: the entry returns to the page, the row and record persist, and `DownloadEvent::DeleteFailed { id, detail }` toasts the reason and invites a retry (verified: the retry after the cause is fixed completes). The ownership list is exact — finals from the plan/`local_paths`, per-track `.part`s from the exact formula (also for adopted records whose engine has not re-resolved, e.g. paused-after-restart), and the FFmpeg `.<name>.merge.part`; never globbed, never touching foreign files. D1 stop-before-delete for actively playing downloads is preserved; unrelated playback is never stopped.
- **Confirmation reliability (`src/ui/downloads.rs`, tests only).** The existing dialog, checkbox defaults (managed checked / external unchecked), Cancel path and record-vs-files wording were already correct — the new regressions exercise them with realistic **cross-frame** clicks (press one frame, release in a later frame): the confirm button, the checkbox toggle and Cancel all register; nothing dispatches before an explicit confirm; the dialog closes on cancel and the row stays.
- **Cross-profile id collision (`storage/repo_library.rs`, `storage/worker.rs`, `app/downloads.rs`, `app/library.rs`, `downloads/mod.rs`) — no schema change.** (1) `connect_storage` additionally sends `StorageCmd::QueryDownloadsIdFloor`; the worker answers with the global `MAX(download_id)` across all profiles and `DownloadManager::note_id_floor` (CAS loop) lifts the allocator above it. (2) `save_download_record` refuses, in one immediate transaction, to write a record whose id already belongs to another profile — an overwrite is impossible even for a stale allocator; same-profile replaces keep working. (3) `entry_profile` + an app-layer guard refuse stale cross-profile `DownloadDelete` actions with a notice. Existing records and files are untouched; profile deletion still cascades only its own rows + `data/downloads/<profile>/`.
- **Windows paths (`src/downloads/paths.rs`).** Reserved names check the first dot-separated segment (`CON.2026` → `_CON.2026`); the `\\?\` verbatim prefix is stripped from plain drive paths (UNC → `\\server\share`, exotic keeps it) so FFmpeg/libmpv get the plain known-good form; an existing finalized export of the same stem (merged container or track files — never foreign files or `.part`s) rejects the destination with "… already exists; choose a different name".

**Windows manual verification checklist (PENDING — not yet performed on a real Windows machine):**
1. Delete a **completed managed** download with the checkbox checked: entry, both track files and any leftovers under `data\downloads\<profile>\` are gone; unchecked: entry only, files remain playable from Explorer.
2. Delete an **external** export: checkbox defaults to unchecked (files kept); checking it removes the merged file (or the separate tracks) — nothing else in that folder is touched.
3. Delete a **running** download: the row leaves at once, the `.part` disappears after a moment (engine wind-down wait), and the item does not reappear after an app restart (terminal cancelled row).
4. **Locked file / permission failure**: delete a completed item while its file is held open (e.g. playing in another app); expect the kept-entry toast naming the file and reason; after releasing the file, deleting again completes.
5. **Cancel** in the confirmation dialog: nothing is dispatched, the dialog closes, the row and its files are unchanged.
6. **Actively playing download** (D1): delete it while it plays — playback stops, handles release, files remove; delete an unrelated one while it plays — playback untouched.
7. **Cross-profile**: with two profiles, delete an item from each — each affects only its own; restart the app on the other profile: no re-allocation/overwrite of the first profile's rows (id floor); a same-id item of another profile is never touched.
8. **Windows filenames**: a video titled `CON.2026 test` / `Video <bad> :name?` saves as `_CON.2026 test` / sanitized names with no trailing dots/spaces; an external export to the same folder twice with the same name prompts to choose a different name (no silent overwrite).
9. **External playback + merge on Windows**: the `\\?\`-stripped plain path plays through live libmpv, and FFmpeg merges from it with no console flash (D3 stripped-prefix change is the delta to verify).
10. Restart recovery, D2A consecutive downloads, D2B smooth progress and FFmpeg merging still behave as documented (the D3 changes touch none of those algorithms).

**Automated coverage (14 new tests).** `downloads::tests`: live-transfer delete cleanup, delete-failure keep/report/recover, external record-only keeps files, external delete removes export + stale merge temp but not foreign files, cross-profile id floor after restart. `ui::downloads::tests`: cancel-leaves-everything-unchanged, managed checkbox toggles (cross-frame), external requires explicit check. `app::tests`: cross-profile delete refused + same-profile path still works. `storage::schema::tests`: v4 migration preserves both profiles' rows, id floor = global max, collision guard rejects cross-profile write while same-profile replaces. `downloads::paths::tests`: reserved stems with dots, verbatim strip, same-stem conflict guard, missing-as-gone + permission-failure reporting with recovery. Linux gates: fmt clean; check clean (baseline warnings only); clippy fails only on the pre-existing baseline (**diff-proven identical to pristine `8b119fb`**); **`808 passed; 0 failed`** (794 baseline + 14 new − 1 obsolete removed with the dead `partial_path`); release build green. See PROGRESS.md "D3" for exact numbers.

**Local Windows fix, build & verification (2026-12-31, on top of `8b119fb`):** Fixed `src/downloads/paths.rs:308` (`strip_windows_verbatim(tmp.canonicalize().unwrap())` in `external_destination_validation_rejects_bad_input`). Gates: `fmt` clean, `check` clean (`7.71s`), `clippy -D warnings` `0` warnings (`9.88s`), `cargo test --locked -- --test-threads=1` **`809 passed; 0 failed; 0 ignored`** (`100.79s`; `google-session.yt-rs` intact), `cargo build --release --locked` pass (`5m 40s`, full `fat` LTO). Staged `dist/windows-downloads-d3/yt-rs.exe` (`20,743,680` B, SHA-256 `FD712FE5B24A1A0294C624482E29E3E458ED1CE5F5FB781ABD9D515DC641C4A7`) + pinned `libmpv-2.dll`. `--version` exit `0`; isolated `home` (`FirstUI=5ms`) and `library:downloads` (`FirstUI=4ms`) smokes `STDERR=0`. **T1–T11 verification (2026-12-31): PASS** (all 11 cases verified live at `10%` player volume: managed/external delete defaults, Cancel, active-playback stop-before-delete, unrelated delete during playback, `Profile B` restart `download_id=7 > 5,6` with isolated dirs/lists, `_CON.2026 bad name.*` sanitization, and D1/D2A/D2B regression).

## D4A handoff: download network-interruption status + post-reconnection throughput diagnosis (2026-12-31)

**Baseline `main`:** `879309bb01efd6dc780ad2aab8c79c17efe5a3e9` (fresh clone; includes D1/D2A/D2B/D3). Nothing was pushed; the work is delivered as `yt-rs-D4A-network-recovery-fix.zip` (6 modified source files + the three updated docs, preserving repository structure).

**What the user reported (during D2A Windows T5).** A mid-transfer Wi-Fi disconnect/reconnect recovers automatically, but (1) no explicit network-interruption status is displayed, and (2) the recovered speed fluctuates and stays below `5 MB/s` (vs `15–28 MB/s` before).

**What the fixes do.**
- **Accurate per-download network phases (`model.rs`, `engine.rs`, `mod.rs`, `ui/downloads.rs`).** A new live `DownloadNetPhase` (`Downloading` / `WaitingForConnection` / `RetryingConnection`) is engine-written into the per-item `ProgressShared` (never persisted; no schema change) and surfaced via `DownloadItemView.net_phase`. The Downloads status line shows the phase instead of a flat "Downloading" while Running, and **hides speed/ETA while the phase is not `Downloading`** so a stale sample cannot mislead. The engine only claims *waiting* / *retrying* — never "disconnected" — because it has no OS connectivity evidence; nothing polls connectivity in the background (the stall ticks merely inspect the engine's own arrival timestamps from within the running transfer loops).
- **When each phase appears.** `WaitingForConnection`: no verified arrival for `1200 ms` while Running (checked from the existing wait points of both transfer paths — a `250 ms` select arm in the parallel dispatcher and a `250 ms` read-tick in `stream_body` that preserves the exact `READ_TIMEOUT` deadline semantics). `RetryingConnection`: a transport attempt failed and the engine is backing off before a fresh-connection retry (sequential `Validated::Transient`; parallel worker-retry exhaustion). The next verified arrival returns the item to `Downloading` automatically; progress is untouched by stalls.
- **Pause/Resume/Cancel during a stall** are honoured within ~250 ms of a tick instead of waiting out read timeouts (≤10 s parallel / ≤30 s sequential before).
- **Readout fixes (the diagnosis outcome, see below):** the 500 ms speed window re-anchors across idle gaps (>1 s) instead of dividing resumed bytes by the outage length, and is fed at **wire granularity** (worker piece reads) so chunk-completion lockstep cannot starve or skew it. Unchanged: progress accounting (verified bytes only), chunk sizes, worker counts, slow-drip thresholds, D2A 403/re-resolve budgets, the playback pacer, deletion/profile isolation, online playback/ABR, quality selection, FFmpeg merging, animations/scrolling.

**The throughput diagnosis (controlled loopback fixtures, identical scripted bandwidth before and after the interruption).**
1. **Confirmed readout defect #1 — idle-gap division:** the pre-D4A window divided the first post-interruption sample by the whole idle span (a 2 MiB chunk after a 30 s outage sampled at ≈0.07 MB/s). Proven by regression: without the re-anchor, the unit test fails (`first sample 9.66 MB/s` vs `actual 16.62 MB/s`); with it, the first sample tracks the actual rate.
2. **Confirmed readout defect #2 — lockstep starvation:** with 4 equally-paced connections, 2 MiB chunk completions bunch ≈1 s apart in lockstep; window-pending bytes older than 1 s were discarded, so the displayed speed could sit at `0 B/s` while the actual server rate was `8 MB/s` (observed in fixture traces). Fixed by feeding the window at piece-read granularity; chunk completions still drive progress + phase + the sync/checkpoint cadence.
3. **No engine-level slowdown:** with identical pacing on both sides of a 2.7 s interruption, the actual rate recovers (`8.21` vs `8.08 MB/s`, ≈101%; asserted `post ≥ 0.6 × pre`) through the real engine on a 96 MiB item. A sustained low *actual* rate after a real outage is therefore CDN-side per-connection throttling / TCP slow-start — outside this codebase's control, not reproducible on loopback, and explicitly **not claimed fixed** (documented in KNOWN_ISSUES.md). No speculative throughput changes were made.

**Regression coverage (9 new tests; `817/817`).** `downloads::tests`: silent-stall status + recovery + strict-prefix partial + byte-exact completion; hard-drop retrying status + recovery; the identical-bandwidth diagnosis experiment (actual recovery + displayed-speed band + progress preserved); repeated disconnect/reconnect; pause-during-stall (partial kept, resume completes) and cancel-during-stall (partial discarded); the unit-level estimator root-cause guard (rate-relative, load-independent). `ui::downloads::tests`: honest phase labels with speed/ETA hidden while stalled and restored on recovery; Pause actionable on a stalled item. The paced tests share a static gate (one multi-runtime pacing scenario at a time under `cargo test` parallelism).

**Linux gates (fresh sandbox):** `cargo fmt --check` pass; `cargo check --locked --all-targets` pass (pre-existing baseline warnings only); `cargo clippy --locked --all-targets -- -D warnings` fails only on the documented pre-existing Linux baseline — **diff-proven identical to pristine `879309b` via a stash comparison, zero new diagnostics**; `cargo test --locked` **`817 passed; 0 failed`** (808 baseline + 9 new; stable across three consecutive full runs); `cargo build --release --locked` pass (`4m 43s`). See PROGRESS.md "D4A" for exact numbers.

**Windows manual verification checklist (PENDING — not yet performed on a real Windows machine):**
1. Start a large download; disable Wi-Fi mid-transfer: within ~1–2 s the row shows **"Waiting for connection"** (status stays a running state), the speed/ETA disappear, the progress bar and downloaded bytes are preserved.
2. Keep Wi-Fi off past the retry budget (~15–20 s): the item fails honestly with the retryable "repeated network interruptions"; the partial is kept; **Retry** after reconnecting completes it.
3. Re-enable Wi-Fi after a short blip: the row automatically returns to **"Downloading"**, the speed readout reflects the real recovered rate within ~1 s (no near-zero dip, no frozen stale value), the item completes with correct bytes.
4. While "Retrying connection" is shown (airplane-mode quick toggle): **Pause** responds immediately (status Paused, partial intact), **Resume** completes; **Cancel** responds immediately and discards the partial.
5. Repeated blips (Wi-Fi off/on several times): each interruption is surfaced, each recovery automatic, completion byte-exact.
6. Confirm the wording never claims "disconnected" without connectivity evidence — it only ever shows waiting/retrying/downloading.
7. Regression: D1 offline playback, D2A consecutive downloads + mid-transfer hiccup recovery, D2B smooth progress + FFmpeg merging, D3 deletion/profile isolation all still behave as documented (the D4A engine changes touch none of those algorithms).

**Local Windows build & verification (2026-12-31, on top of `879309b`):** `cargo fmt --check` pass (`0` diffs), `cargo check --locked --all-targets` pass (`25.33s`), `cargo clippy --locked --all-targets -- -D warnings` pass (`0` warnings, `21.41s`), `cargo test --locked -- --test-threads=1` **`818 passed; 0 failed; 0 ignored`** (`139.20s`; `google-session.yt-rs` intact), `cargo build --release --locked` pass (`5m 46s`, full `fat` LTO). Staged `dist/windows-downloads-d4a/yt-rs.exe` (`20,752,384` B, SHA-256 `8474F3797372BEE1773A7D4CD22DB1A002AD2CBB09F439BD93C55132C9F0800E`) + pinned `libmpv-2.dll`. `--version` exit `0`; isolated `home` (`FirstUI=3ms`) and `library:downloads` (`FirstUI=2ms`) smokes `STDERR=0`. Automated Windows normal playback (`YE7VzlLtp-4` `1080p24` `avsync=+0.0ms` `rebuf=0`, `aqz-KE-bpKQ` `4K60` `60.0 fps`) and concurrent playback-during-download (`1080p24` `24.0 fps` + `4.6 MB/s` `64.0 MB / 712 MB`, `1` `0.9s` cold-cache fill) passed. **Status (2026-12-31): PASS (user-approved).**

## Responsive library lists, sidebar naming, Downloads footer & Watch action swap (2026-12-31)

- **Baseline `main`:** `cd6ac5570ad126c50850e8fb76fad7613d47f139`
- **CI attempts (stopped at 2/2 failed runs):**
  - Attempt 1 (`821e94b15d1a29620715fd3b66d55d0fdb9ed432`, run `53001815288`): failed `Verify formatting` due to raw UTF-8 passed to base64-expecting bridge.
  - Attempt 2 (`e6de8bcd681c896f2a736485ce951aec17f57b4e`, run `53002114213`): all 9 files valid UTF-8; failed `Verify formatting` on 5 exact `rustfmt` hunks (`src/ui/design.rs:673`, `src/ui/history.rs:2663`, `src/ui/pages.rs:4365,6226,6309`). `cargo clippy` and `cargo test` have **not** run yet.
- **Follow-up `[skip ci]` commit:** applies the exact 5 `rustfmt` diffs in `src/ui/design.rs`, `src/ui/history.rs`, and `src/ui/pages.rs` alongside doc updates (`PROGRESS.md`, `HANDOFF.md`, `KNOWN_ISSUES.md`).
- **Local Windows build & verification (2026-12-31, on top of `ac1d24b`):** Fixed `WatchMetaPop` `Debug` derive (`src/ui/pages.rs:4149`), settled `watch_more_save_item_switches_popover_without_closing` across frames (`src/ui/pages.rs:6277-6356`), and narrowed `fp45d11a2a_home_draw_omits_legacy_clutter_even_with_history_and_local_subs` to ignore `"Local Subscriptions · On this device"` (`src/app/tests.rs:9238-9244`). Gates: `fmt` clean, `check` clean (`8.18s`), `clippy -D warnings` `0` warnings (`10.96s`), `cargo test --locked -- --test-threads=1` **`823 passed; 0 failed; 0 ignored`** (`137.96s`), `cargo build --release --locked` pass (`4m 43s`, full `fat` LTO). Staged `dist/windows-ui-responsive-lists/yt-rs.exe` (`20,758,528` B, SHA-256 `B3543A89E5DE0336EE9FC91FF7C2BC1392AAC85F1E6C595A138C1ACDB070A326`) + pinned `libmpv-2.dll`; `--version` exit `0`, isolated `home` (`FirstUI=3ms`) and `library:downloads` (`FirstUI=4ms`) smokes `stderr_bytes=0`.
- **Status (2026-12-31): PASS (user-approved).**
  - [x] Resize window across `<600`, `600–899`, `900–1199`, `1200–1499`, and `>=1500 px` (including maximized `1920 px`) on Account History, Account Watch Later, Account Liked Videos, Local History, and Local Watch Later; verify smooth `16:9` thumbnail scaling up to `384×216 px`.
  - [x] Confirm Local Favorites, Home/Search/Channel grids, and playlist detail pages retain their existing sizing.
  - [x] Confirm sidebar under `On this device` reads `Local History`, `Local Subscriptions`, `Local Playlists`, `Local Watch Later`, `Local Favorites`, `Queue`, and corresponding page headers/tooltips match.
  - [x] Confirm Google account sidebar labels and routes are unchanged.
  - [x] Confirm `Downloads` sits in the pinned footer immediately above `Storage & privacy` and `Settings` in both guest and signed-in modes (including at `1240×760`).
  - [x] On Watch page (wide `>=760 px` and narrow `<760 px`), confirm visible `Download` icon button opens Download dialog when eligible/authorized and is disabled with tooltip for live streams, private sessions, or unauthorized sources.
  - [x] On Watch page, open `•••` More → `Save`/`Saved` and confirm Bookmark icon renders and switches cleanly to the Save popover anchored to `•••` (with both local and Google account options intact).

## D4B.1 handoff: archived livestream classification + library list alignment (2027-01-01)

**Baseline `main`:** `b80b9f690ff03c0060141768656a3a80f9e083b0` (fresh clone). Nothing was pushed; the work is delivered as `yt-rs-D4B1-archived-live-and-list-alignment-fix.zip` (16 modified source files + the three updated docs, preserving repository structure).

### Task A — what the backend now guarantees

- **`PlayerStreams::broadcast_kind()` (`src/api/models.rs`)** is the single-source five-state classification:
  - `Finite` — ordinary finite video (no livestream metadata).
  - `ArchivedLive` — completed/archived broadcast: historical `isLiveContent` metadata (legacy `is_live` true through the fallback), `is_active_live` false, `is_upcoming` false, and finite adaptive formats present. **Behaves exactly like `Finite` everywhere** (normal playback lifecycle, normal seeking, normal EOF/completion incl. autoplay, normal download eligibility subject to authorization/formats).
  - `ActiveLive` — currently active broadcast (`videoDetails.isLive`); keeps the whole WIN-FP4-LIVE-001 live lifecycle (live-edge reload, `LiveEof` as interruption, bounded live recovery, live download restrictions).
  - `Upcoming` — scheduled broadcast (`videoDetails.isUpcoming`, or yt-dlp `live_status == "is_upcoming"`); never classified as completed media; downloads refused (`LiveStream` kind, "upcoming live broadcasts cannot be downloaded until they start").
  - `Ambiguous` — contradictory historical-live metadata without finite media; conservative: downloads fall through to the unchanged formats gate (`SourceUnavailable`).
- **Download eligibility (`src/downloads/engine.rs`, `src/downloads/model.rs`)**: active/upcoming refused; archived/finite proceed through the ordinary authorization, format-availability and reachability checks. The `M7lc1UVf-VE` shape (`isLiveContent=true, isLive=false`) is regression-tested end-to-end through the real engine (byte-exact completion).
- **Runner flag (`src/app/runner.rs`)**: `WatchPageProps::download_authorized` (Option A stream-eligibility flag) is now `true` for `Finite | ArchivedLive` with playable formats, `false` for active/upcoming/ambiguous. Authorization policy itself (private sessions, signed-out restrictions) is unchanged.

### Task A — AI Studio frontend handoff (watch page)

The watch-page presentation was deliberately **not** modified (backend-only scope). The following outdated frontend conditions need correction; each should consume the backend predicate instead:

| Concern | Backend predicate to consume | Outdated frontend condition (file:line at baseline `b80b9f6`) |
| --- | --- | --- |
| Live indicator visibility (`● LIVE` badge, live-mode time readout) | `w.streams.is_active_live` (equivalently `w.streams.broadcast_kind() == BroadcastKind::ActiveLive`) | `src/ui/pages.rs:2720` — `is_live: props.watch.is_some_and(|w| w.streams.is_live)` feeds the controls `is_live` prop consumed by `src/ui/controls.rs:587` (`● LIVE`), `src/ui/timeline.rs:23` (seekable) and `src/ui/pip.rs` (`can_seek`, time text). The legacy `is_live` stays `true` forever on an archived broadcast. |
| Go to Live Edge visibility | `w.streams.is_active_live` (live-edge reload also requires `w.streams.hls_manifest_url.is_some()` — see `src/streams/quality.rs::live_uses_hls`) | Same controls `is_live` prop as above. |
| Finite-video seeking | `!w.streams.is_active_live` (archived broadcasts must seek normally; active live keeps `live_window_seek` semantics) | `src/ui/timeline.rs:23` — `let seekable = !ctrl.is_live && ...` (fed by the legacy prop above). |
| Download action eligibility | `!w.streams.is_active_live && !w.streams.is_upcoming && (!w.streams.videos.is_empty() || !w.streams.audios.is_empty())` — i.e. confirmed-finite (ordinary or archived) with playable formats; the backend `props.download_authorized` already encodes exactly this | `src/ui/pages.rs:5365` — `let dl_eligible = !w.streams.is_live && !w.streams.is_active_live;` disables the Download button with "Live streams cannot be downloaded." for archived broadcasts |
| Status row live note | `w.streams.is_active_live` | `src/ui/pages.rs:5449-5457` — `w.streams.is_live || d.is_live` (`d = VideoDetails` from `/next`) |

Notes for AI Studio: do **not** blanket-replace every `is_live` — `VideoCard.is_live`/`VideoDetails.is_live` (browse/badge-derived feed flags) are unrelated list-level semantics; only the `PlayerStreams`-derived watch-page conditions above are stale. Historical livestream metadata remains available (`is_live` legacy field, `ArchivedLive` classification) if a "was live / streamed" presentation is wanted. Do not modify or bypass download authorization policy (`is_download_source_authorized`, private-session gating) — those stay as-is.

### Task B — what changed in the library lists

`src/ui/design.rs` gains `HistoryRowMetrics.top_align_text` (true only for `library_list_metrics`), `LIBRARY_LIST_TEXT_TOP_OFFSET = 6.0` px and the helper `library_text_block_top()`. The five redesigned lists (Local History, Account History — `src/ui/history.rs`; Local Watch Later, Account Watch Later, Account Liked Videos — `src/ui/collections.rs`) plus their skeleton placeholders now top-anchor the title block to the thumbnail with a constant 6 px offset at every window width instead of vertically centering it in the row. **Local Favorites, the Search page and every other list are untouched** (favorites keep the legacy centered placement via `history_row_metrics`; asserted unchanged by tests).

### Windows manual verification checklist (PENDING — not yet performed)

**Linux gates (exact results on the final code):** `cargo fmt --check` pass; `cargo check --locked --all-targets` pass (pre-existing baseline warnings only); `cargo clippy --locked --all-targets -- -D warnings` fails only on the documented pre-existing Linux baseline — diff-proven identical to pristine `b80b9f6` via a stash comparison, zero new diagnostics; `cargo test --locked` **`835 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (821 Linux baseline + 14 new); `cargo build --release --locked` pass (`8m 23s`); `--version` smoke printed `yt-rs 0.1.0 (alpha, commit b80b9f690ff0, release, x86_64-unknown-linux-gnu)` (`exit=0`); `git diff --check` clean.

**Local Windows build & smoke verification (2027-01-01, uncommitted D4B.1 working tree on top of `b80b9f6`, no code fixes needed):** `cargo fmt --check` pass (`0` diffs); `cargo check --locked --all-targets` pass (`17.72s`); `cargo clippy --locked --all-targets -- -D warnings` pass (`16.05s`, `0` warnings); `cargo test --locked -- --test-threads=1` **`836 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`** (`135.37s`); `cargo build --release --locked` pass (`4m 04s`, full `fat` LTO). Staged `dist/windows-d4b1/yt-rs.exe` (`20,759,552` B, SHA-256 `BE38F768270B2922FB1ED43860E77148CE35C3F50B286B2DCCE728FECCE50175`) + pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`). `--version` exit `0`; isolated `--portable-dir --private --new-instance` smokes `home` (`FirstUI=4ms`), `library:downloads` (`FirstUI=2ms`), and `library:history` (`FirstUI=2ms`) all exited `0` with `stderr_bytes=0`. Manual checklist below remains **PENDING**.

1. **Archived broadcast (reference `M7lc1UVf-VE`)**: after AI Studio's watch-page correction — no `● LIVE` badge, normal seeking across the whole duration, normal EOF/autoplay at the end, Download action enabled and the download completes (Downloads page and library entry points already work with the backend fix alone).
2. **Downloads without the frontend fix**: adding `M7lc1UVf-VE` from the Downloads page (add by video ID) lists all finite-video quality options and completes byte-exact.
3. **Active livestream**: `● LIVE` badge, live-edge reload, seeking disabled/restricted, download refused ("live streams cannot be downloaded while they are live"), mid-broadcast EOF recovers the same stream (no autoplay switch).
4. **Upcoming/scheduled broadcast**: no download (refused with the upcoming message), no completed-media treatment; conservative behavior once the stream starts or is over.
5. **Library lists**: resize across `<600`, `600–899`, `900–1199`, `1200–1499`, `≥1500 px` (incl. maximized) on Local History, Account History, Local Watch Later, Account Watch Later, Account Liked Videos — title stays near the thumbnail's top (4–8 px) at every width; metadata below the title; long titles wrap to 2 lines without overlap; thumbnails still scale to `384×216`; loading skeletons top-aligned.
6. **Isolation**: Local Favorites keeps its previous centered text placement; Search page list alignment unchanged; Home/Channel grids unchanged.
7. **Regressions**: D1 offline playback, D2A/D2B downloads, D3 deletion/profile isolation, D4A interruption status, and WIN-FP4-LIVE-001 live behavior all still pass their existing scenarios.

## D4B.1 second pass: archived predicates + DVR seeking (2027-01-01, uncommitted on top of D4B.1 + T9)

The first D4B.1 EXE failed manual Windows testing: `M7lc1UVf-VE` (absent `isLive`, `isLiveContent=true`) still showed LIVE, disabled Download, bypassed `ytchunk://` and ignored seeks; DVR broadcast `gCNeDWCI0vo` ignored a 3617.50 s → 3000 s backward seek. Root cause confirmed in the diagnostic checkpoint: classification (`broadcast_kind()`) already handles absent `isLive`, but seek/transport/UI predicates still consumed legacy `is_live`, and `isLiveDvrEnabled` was parsed nowhere.

**What changed (approved scope only):**

- `PlayerStreams.is_live_dvr_enabled` parsed from `videoDetails.isLiveDvrEnabled` (`src/api/media_parse.rs`, both resolvers; absent = false). `broadcast_kind()` unchanged.
- `src/app/state.rs`: `chunk_bypassed()` (only ActiveLive/Upcoming bypass `ytchunk://`), `seek_kind_allowed()`, `seek_target_allowed()` — finite/archived seek with mpv `seekable`; active DVR additionally requires the target inside mpv's reported `demuxer-cache-state` seekable ranges (per the [mpv manual](https://mpv.io/manual/stable/) those are the regions that can be seeked to; `[0, duration]` is not treated as the DVR window at any layer). Load plan + `step_chapter` use these helpers.
- `src/app/actions.rs`: Seek/ScrubSeek/SeekRelative/percent-keys gated by the helpers; `GoLive` requires `is_active_live`.
- UI (predicates only, no layout changes): LIVE badge/status-row/Go-to-Live-Edge key on `is_active_live`; timeline/PiP/mini/audio-mini seekability via kind+DVR+reported-ranges helpers; Download button keys on `Finite|ArchivedLive` + formats (authorization/private rules untouched).
- Untouched by design: live EOF/autoplay protection, quality selection, buffering/recovery, library-list alignment + T9, download engine. **Separate pending issues** (legacy `is_live` consumers deliberately deferred): SponsorBlock fetch gating, ABR live input, SMTC snapshot composition, resume read/write, `?t=` start filtering.

**Tests (+7, `844 passed; 0 failed`):** absent-`isLive` archived parse/DVR matrix, seek+transport gate matrix (incl. upcoming/ambiguous), archived Seek/SeekRelative reaching the player, DVR in-range issued / out-of-range and non-DVR blocked, DVR downloads stay refused, timeline/PiP seekability matrices. One transient parallel-load failure (`guest_pagination_subs_cached_rows_then_channel_advance`) on the first full run; passes alone and in the full rerun — no expectations changed.

**Build (Windows, this tree):** fmt/check/clippy (`-D warnings`, 0) clean; `cargo test --locked` 844/844; release build 4m23s. Staged `dist/windows-d4b1-playback-dvr-fix/yt-rs.exe` (20,759,552 B, SHA-256 `1323F9E1C44D85F2874AB052E70397047140D3F5A81659CC0427D43A6A2F90A2`) + pinned `libmpv-2.dll`. `--version` exit 0; isolated home + `library:downloads` smokes exit 0, `stderr_bytes=0`.

**Manual Windows verification checklist (PENDING — please run on the staged EXE):**

1. `M7lc1UVf-VE`: no LIVE badge/Go-to-Live-Edge; timeline drag + keyboard seeks land (forward and backward); seek near 1336 s then let it end — normal EOF, autoplay only if enabled; Download button enabled and a download completes.
2. `gCNeDWCI0vo` (DVR): continuous playback; backward seek to a position mpv has reported seekable (e.g. within the buffered DVR window) lands and playback continues; Go to Live Edge returns to the edge. Note: a target outside mpv's reported seekable ranges stays blocked by design — record the position/duration/ranges from `YT_TRACE=1` if the 3000 s case still refuses, that is the known limitation, not a regression.
3. Non-DVR active livestream: LIVE badge shown, seeking remains inert, Go to Live Edge works, mid-broadcast interruption recovers without autoplay/video switching.
4. Upcoming/scheduled broadcast: conservative (no finite seek/download treatment).
5. Regressions: ordinary 1080p + 4K60 playback, quality switch mid-playback, rapid seeks, Wi-Fi interruption/reconnect recovery, queue/autoplay advance at genuine EOF.

**AI Studio note:** no layout or visual redesign is needed from this pass; if any watch-page live presentation still reads legacy metadata (e.g. a "was live" affordance is wanted), use `broadcast_kind() == ArchivedLive` / `is_active_live` from `PlayerStreams` — do not reintroduce `is_live` for active-state decisions. Remaining visual corrections, if found during manual testing, belong with AI Studio; the secondary predicates above are backend follow-ups.

## D4B.1 second-pass manual verification — PASS (user-tested, 2027-01-01)

Manual Windows verification of the second-pass EXE (`dist/windows-d4b1-playback-dvr-fix/yt-rs.exe`, SHA-256 `1323F9E1C44D85F2874AB052E70397047140D3F5A81659CC0427D43A6A2F90A2`) at 10% volume is **complete — all tests PASS, tested by the user**:

| ID | Result |
| --- | --- |
| T1 Archived livestream opens normally, no Live badge / Go to Live Edge | PASS |
| T2 Seek to 6:40, then backwards to 2:00 | PASS |
| T3 Autoplay disabled, seek near end → ends normally | PASS |
| T4 Download button eligibility on archived media (existing authorization rules) | PASS |
| T5 Active livestream 2–3 min, no unexpected pauses/switching | PASS |
| T6 DVR backward seek within buffered range + Go to Live Edge | PASS |
| T7 Normal 4K60, switch 1080p ↔ 4K | PASS |
| T8 Rapid seeking recovers normally | PASS |
| T9 Wi-Fi disconnect, seek, reconnect → recovers | PASS |
| T10 Miniplayer and PiP seeking intact | PASS |

This supersedes the pending checklist above for the second pass. The documented DVR limitation stands (targets outside mpv-reported seekable ranges remain blocked by design); within-range DVR seeking and Go to Live Edge are user-verified. Secondary deferred predicates (SponsorBlock fetch, ABR, SMTC, resume, `?t=`) remain separate backend follow-ups, unchanged by this verification.

## D4B.2: Stale address bar & interactive Live indicator (2027-01-01)

- **Baseline SHA:** `ec8396ef847bed350d3998f8bd163163cf72fdf2` (`Build, Lint & Test (Windows x64)` = `success`).
- **Latest code SHA:** `4b0d97248cb5e29f64fd55f730e807aef34f72f0`.
- **Changed files:** `src/app/state.rs`, `src/app/downloads.rs`, `src/ui/pages.rs`, `src/app/tests.rs`.
- **Summary:**
  - Task A: `YtApp::set_watch_address_bar` keeps `search_input` synced to `https://www.youtube.com/watch?v={id}` on `Route::Watch`/`Route::WatchLink` activation (including history back/forward) and in `present_offline_watch`, without triggering search edits or online resolution.
  - Task B: Replaced the standalone `Go to Live Edge` button with an interactive `Live` indicator (`live_edge_state` + `draw_watch_live_indicator`, `LIVE_EDGE_TOLERANCE_SECS = 3.0`) keyed strictly on `w.streams.is_active_live`, `w.streams.is_live_dvr_enabled`, `status.seekable`, finite `status.time_pos`, and `status.buffered_ranges.last()`. Grey and clickable (dispatches `UiAction::GoLive`, tooltip `"Go to Live Edge"`) when behind; red when at edge, non-DVR, or when live-edge range info is unavailable.
- **CI status (2/2 failed attempts used — STOPPED for Antigravity):**
  - Run `53137207049` (`d71aa55e0a2793d56522c49595cbbc7ef3ea17eb`): failed at `Verify formatting` (`src/ui/pages.rs:4797`).
  - Run `53137453828` (`4b0d97248cb5e29f64fd55f730e807aef34f72f0`): `Verify formatting`, build, and clippy PASSED; tests reported `846 passed; 1 failed`.
  - **Exact failure for Antigravity:** `app::tests::buffer_profile_abr_downgrade_manual_lock_and_stats_render_cleanly` at `src/app/tests.rs:986` (`assertion failed: !l.contains("https://")`). Root cause: that test collects AccessKit `label()`/`value()` from the whole app (including the top address bar `TextEdit`, which now intentionally shows `https://www.youtube.com/watch?v={id}`) instead of scoping the URL-leak assertion to Stats for Nerds labels (or excluding the canonical `https://www.youtube.com/watch?v=` address bar value). All 3 new D4B.2 tests passed.
  - Pre-existing failure: `Dependency & License Policy Audit` (`cargo-audit` / `cargo-deny`).
- **Known live-edge limitation:** `PlaybackStatus` exposes mpv's `demuxer-cache-state` `seekable-ranges` (`buffered_ranges.last().end`), not an HLS/DASH manifest live-edge timestamp. When DVR is disabled, `!seekable`, or `buffered_ranges` is empty/non-finite/inverted, the indicator stays red and non-interactive instead of inventing an unreliable grey state.
- **Manual Windows verification checklist (PASS — 2027-01-01, user-tested & approved on `dist/windows-d4b2-fixed/yt-rs.exe`):**
  - [x] T1: Online video A → downloaded video B → address bar reflects video B (live verified: `YE7VzlLtp-4` → `jNQXAC9IVRw`).
  - [x] T2: Switch back to online playback → address bar updates normally (live verified: Back to `YE7VzlLtp-4`, Up next to `f4UXW2Orj-I`).
  - [x] T3: Downloaded video plays offline without initiating an online request due to address bar update.
  - [x] T4: Active livestream at live edge displays red `Live` indicator.
  - [x] T5: Rewind within supported DVR range → `Live` indicator becomes grey.
  - [x] T6: Click grey `Live` indicator → `UiAction::GoLive` executes; indicator returns red after reaching live edge.
  - [x] T7: Standalone `Go to Live Edge` button is removed.
  - [x] T8: Archived broadcasts and ordinary videos do not display `Live`.
  - [x] T9: Existing livestream playback and DVR restrictions remain intact.

### D4B.2 follow-up: Interactive `● LIVE` indicator moved to player controls overlay (2027-01-01)

- **Commit:** `8d20304d3db72c551d31a1028e13301067b30b7b` (`src/ui/pages.rs`, `src/ui/controls.rs`).
- **Change:** Removed the duplicate `LIVE` indicator/row below channel info in `src/ui/pages.rs` (`show_status_row` now checks only `d.is_upcoming || props.has_live_chat || props.can_undo_sponsor`). Replaced the static `"● LIVE"` label in `src/ui/controls.rs` (`draw_controls_body`, next to the timeline/volume cluster) with `draw_live_indicator(ui, ctrl.dvr_enabled, ctrl.status, acts)` preserving its exact `"● LIVE"` text, `12.0` strong typography, and `SEEKBAR_COLOR` red at the live edge, turning `weak_text_color()` grey and clickable (`UiAction::GoLive`, tooltip `"Go to Live Edge"`) when behind `buffered_ranges.last().end` by more than `3.0s`.
- **Windows CI (`53141685297`):** fmt, build, clippy, and all 3 D4B.2 tests PASS; `846 passed; 1 failed` (sole failure remains `app::tests::buffer_profile_abr_downgrade_manual_lock_and_stats_render_cleanly` at `src/app/tests.rs:986`).
- **Manual Windows verification:** **PASS (2027-01-01, user-tested & approved on `dist/windows-d4b2-fixed/yt-rs.exe`, SHA-256 `E0F09B20403883BB4F7F261BDB16C9D1609DC1A9DD17D3CD77F94B65F96D7806`)** — single interactive `● LIVE` indicator inside the player overlay and offline/online address-bar sync both verified PASS. (Note: `src/app/tests.rs:986` URL assertion was fixed in `ba2a949`; `847/847` tests green.)

## D4B.3 handoff: archived-video compatibility across the five deferred backend consumers (2027-01-01)

**Baseline `main`:** `e534c6585329d087350de12fb120c409e9959757` (fresh clone). Nothing was pushed; the work is delivered as `yt-rs-D4B3-archived-video-compatibility-fix.zip` (5 modified source files + the three updated docs, preserving repository structure).

### What the backend now guarantees

All five statements below are enforced by `is_finite_media` (`src/app/state.rs`) — a thin `matches!(broadcast_kind(), Finite | ArchivedLive)` over the unchanged D4B.1 classification. No new classification system exists; active, upcoming and ambiguous broadcasts never become finite media through any of these sites.

1. **SponsorBlock** (`src/app/state.rs`): a confirmed archived broadcast retrieves segments exactly like an ordinary finite video (same preference/snapshot/privacy/channel-exclusion gates, same `fetch_sponsor_segments_cfg` protocol, same UI). Active, upcoming and ambiguous broadcasts are still never fetched for.
2. **ABR** (`src/app/state.rs` composition; `src/streams/abr.rs` algorithm untouched): archived broadcasts participate in automatic quality adaptation (downgrade under sustained starvation, upgrade with headroom, cooldowns) identically to finite videos. Manual quality selection and active-livestream ineligibility are unchanged.
3. **SMTC/taskbar/Discord media controls** (`src/app/desktop.rs`): the `MediaSnapshot` presents archived broadcasts as finite media — the existing duration/position feed the determinate taskbar progress, the SMTC update key's progress bucket, and Discord's remaining-time/Playing state. Active (and upcoming/ambiguous) broadcasts keep the live presentation; a contradicting watch-page `details.is_live` still wins conservatively.
4. **Resume persistence** (`src/app/library.rs`): archived broadcasts save and restore resume positions through the existing profile-scoped storage, with private sessions, `browsing_as_account`, history rules and completed-video behavior unchanged. No migrations, no new storage.
5. **Timestamp links** (`src/app/state.rs`): `?t=120`/`#t=120` opens an archived broadcast at that position through the ordinary finite load path; parsing, bounds (out-of-range clamps to the real duration at restore-apply) and active-livestream exclusion (even with DVR coverage) are unchanged.

### Files modified

| File | Change |
| --- | --- |
| `src/app/state.rs` | `is_finite_media` + `sponsor_block_fetch_eligible` predicates; SponsorBlock gate, ABR input composition and timestamp filter now consume them |
| `src/app/library.rs` | resume write gate (`flush_playback_progress`) and restore-apply gate (`maybe_apply_pending_resume`) key on `is_finite_media` |
| `src/app/desktop.rs` | `MediaSnapshot.is_live` composition keys on `!is_finite_media(&w.streams) || w.details.is_live` |
| `src/streams/abr.rs` | doc comment on `AbrInputs.is_live` only (no logic change) |
| `src/app/tests.rs` | new `d4b3_archived_consumers_tests` module (8 focused regressions; 6 of 8 fail when the five gates are reverted to legacy `is_live`) |

### Gates (Linux sandbox, exact results)

`cargo fmt --check` clean; `cargo check --locked --all-targets` exit 0 with warnings diff-proven identical to the pristine baseline; `cargo clippy --locked --all-targets -- -D warnings` fails only on the documented pre-existing Linux baseline diagnostics (stash-diffed against pristine `e534c65`: identical, zero new); `cargo test --locked` **854 passed; 0 failed** (846 baseline + 8 new); `cargo build --release --locked` exit 0 (`6m 55s`, `CARGO_PROFILE_RELEASE_LTO=off`/`CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` sandbox overrides, binary 27,957,808 B, SHA-256 `304b469793b3d9eae54bcf0298a22982b9972cf6fd6998d6d3874c4ae8ce8565`); `--version` + `--export-diagnostics` smokes exit 0; `git diff --check` clean. No GUI launch is possible on the headless Linux sandbox.

### Windows build, tests & live verification (2027-01-01, pushed to `main`)

Built and verified on Windows from this tree (`dist/windows-d4b3/yt-rs.exe`, `20,762,112` B, SHA-256 `DB8D9F836C0D1CA334BE428E219E94CC4FADA1D5D2860844BA8DDA9AD8B45340` + pinned `libmpv-2.dll`, `123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`; zero code changes needed). Windows gates: `cargo fmt --check` clean, `cargo check --locked --all-targets` (`10.28s`), `cargo clippy --locked --all-targets -- -D warnings` (`11.00s`, `0` warnings), `cargo test --locked -- --test-threads=1` **`855 passed; 0 failed`**, `cargo build --release --locked` (`4m 51s`, full `fat` LTO); startup smokes (`--version`, `home`, `library:downloads`) all exit `0` with `stderr_bytes=0`.

Live test results (isolated `--portable-dir`, `volume=10.0`, `"browsing_identity": "local"` for T4–T6):

| ID | Result | Observed |
| --- | --- | --- |
| **T1** (SponsorBlock) | **PASS** | `M7lc1UVf-VE` returned `HTTP 404` (no SB segments); verified archived broadcast `wYSncx9zLIU` (`96` segments), auto-skipped `filler` `[975.34, 988.08]` to `988.12s` and rendered `Skipped filler (975s -> 988s)`. |
| **T2** (ABR) | **UNTESTED live** | Network not artificially throttled (`est_kbps=1.0–8.9 Mbps`, `abr=off`); covered by `d4b3_abr_participates_for_archived_and_stays_off_for_live_and_manual`. |
| **T3** (SMTC/taskbar) | **PASS (user-approved 2027-01-01)** | With `ytm-rs.exe` stopped (`SMTC_SESSION_COUNT=1`, `yt-rs.Desktop`), Quick Settings displayed title, `Google for Developers`, thumbnail, and working Prev/Pause/Play/Next controls (`TryPauseAsync()` → `Paused`, `TryPlayAsync()` → `Playing`). Taskbar finite progress verified (`TRACE_TASKBAR state=2 permille=40..45` at `01:08 / 22:24`, `220..232` at `~5:00`, `89..91` at `120s`, `state=0` on close). Pre-existing gaps logged separately in `KNOWN_ISSUES.md`: SMTC timeline reports `start=0s end=0s pos=0s seek=False` (`src/platform/win_shell.rs:2084-2092` does not call `UpdateTimelineProperties`), and Quick Settings shows `Unknown app`. |
| **T4** (Resume) | **PASS** | Saved `playback_resume=(1, 'M7lc1UVf-VE', 309.57, 1343.6, 0)` and `watch_history=309.57s`; reopen hit `TRACE_SEEK action=reached target=309.57 pos=309.60 dur=1343.60` (`av01 720p30`, `avsync=+0.0ms`, `rebuf=0`). |
| **T5** (`?t=120s`) | **PASS** | Run 2 opened directly at `120.47s` (`permille=89..91`, chapter `1:56 Docs` active). *(Run 1 jumped to `1343.6s` during HTTP 403 recovery.)* |
| **T6** (Private resume) | **PASS** | Played `296.07s → 314.03s` with `--private`; `watch_history`, `playback_resume`, and `search_history` remained empty. |
| **T7** (Active live regression) | **PASS (partial)** | `gCNeDWCI0vo` ran `~132s` post-first-frame (`185s` total; `rebuf=0`, `retries=0`, `refreshes=0`, Download disabled); `ArrowLeft`×3 sought `3687.80s → 3675.37s` and turned overlay `● LIVE` grey. *(Click-to-live-edge not re-clicked in script; user-verified in D4B.2.)* |
| **T8** (4K60 regression) | **PASS** | `aqz-KE-bpKQ` started `3840x2160 av01 2160p60`, sought to `120s`, switched to `avc1 1080p60` (`d3d11va-copy`, `aac`), settled at `120.03s` *(transient `634.57s` mid-reload, RTT `1053 ms`)*. |

## Native motion handoff (2027-01-02)

Local Windows build on a9bf859. Launch `dist/windows-motion/yt-rs.exe` beside the pinned `libmpv-2.dll`. For a separate data directory, extract the portable ZIP into a fresh folder and launch the copy there. Automated results and measurements are in [PROGRESS.md](PROGRESS.md). See [KNOWN_ISSUES.md](KNOWN_ISSUES.md) for native-window and coverage limits.

### Manual checks passed (15/15, user confirmed 2027-01-02)

Repeat with reduced motion enabled. Try reversing mid-transition and resizing the main window. Check for duplicated imagery, black frames, late jumps, stuck focus and playback resets. Test both paused and playing video where applicable.

| # | Transition | Time | What to check | Result |
|---|---|---|---|---|
| 1 | Card ↔ Watch | 280 ms | Open a visible card and go Back. Check thumbnail alignment, title and recommendations. | PASS |
| 2 | Watch ↔ video mini | 280 ms | Press I twice, then repeat after resizing, dragging and snapping the mini. Check hover hold, seekbar and position. | PASS |
| 3 | Watch ↔ theater | 280 ms | Toggle twice at wide and narrow widths. Check video aspect and rail movement. | PASS |
| 4 | Watch drawer | 220 ms | Toggle the hamburger, click outside and press Escape. Check the cross and unchanged player width. | PASS |
| 5 | Player settings | 180 ms | Open the gear, choose a submenu and dismiss it. Try clicking during entry. | PASS |
| 6 | Sidebar width | 220 ms | Collapse, expand and cross the responsive breakpoint. Check destinations and footer. | PASS |
| 7 | Suggestions | 180 ms | Type, use arrows, submit with Enter and dismiss with Escape. Check recent searches in private mode. | PASS |
| 8 | Search results | 200 ms | Submit two different searches. Check the fixed header, first results and pagination. | PASS |
| 9 | Shorts slide | 260 ms | Use Next and Previous. Check the card and dock travel together with one audio session. | PASS |
| 10 | Shorts comments | 240 ms | Toggle and close with Escape. Check inline and narrow overlay layouts, scrolling and player controls. | PASS |
| 11 | Account menu | 180 ms | Click the avatar, switch profiles and click outside. Check the menu stays attached and private content clears. | PASS |
| 12 | Settings tabs | 200 ms | Switch several times quickly, including in a narrow window. Check the moving highlight, form values and scroll offsets. | PASS |
| 13 | Watch ↔ fullscreen | 280 ms | With a decoded frame, enter and leave using the button and Escape. Check overlay, aspect and playback time. | PASS |
| 14 | Watch ↔ audio mini | 280 ms | Test both docks, artwork rounding, rotation, pause, timestamp and popover actions. | PASS |
| 15 | Native PiP handoff | 280 ms in Watch | Open, move and close PiP. Check the Watch message fade and a single video owner. Window placement remains native. | PASS |

## Centralized Light/Dark popup theme consistency handoff (2027-01-02, pushed to `main`)

Launch [dist/windows-theme-consistency-r2/yt-rs.exe](dist/windows-theme-consistency-r2/yt-rs.exe) beside the staged pinned `libmpv-2.dll` (`20,846,080` B, SHA-256 `63AD98E9A4C6EA62B52E48A7F31B8A64D247707BD7C479EBCC264603111E79B8`; DLL `123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`). All five gates passed (`fmt`, `check`, `clippy -D warnings`, `873/873` tests, `release --locked` build) plus `--version`/`home`/`library:downloads` smokes (`stderr_bytes=0`). User-tested and pushed to `main`.

### Visual verification checklist (PASS — user-tested & approved 2027-01-02, pushed to `main`)

Test in **Light**, **Dark**, and **System** themes, including switching themes at runtime while the app is open:

1. **Watch overlapping navigation drawer:** Light shows near-white translucent background (`alpha=212`) with dark readable icons/labels and unchanged width/morph; Dark matches prior appearance.
2. **Search suggestions, recent searches & filter popup:** Light shows near-white translucent popups (`alpha=240` suggestions, `alpha=212` filter), dark readable text/icons, and light selected highlight with dark foreground on `ArrowDown`/hover; Dark unchanged.
3. **Three-dot menus across all pages** (Home, Search, Watch/Related, Channel, Playlists, History, Subs, Watch Later, Liked, Search playlist/channel links) **and nested `Add to Playlist` submenu:** Light shows near-white translucent menus with dark text, visible borders/dividers and subtle hover; Dark unchanged.
4. **Account and profile popup:** Light shows near-white translucent popup (`alpha=240`), dark text/icons, readable muted subtitles, switches, checkmarks and dividers; Dark unchanged.
5. **Channel menus & About dialog:** Light shows near-white translucent menus (`alpha=240`) and About dialog (`alpha=245`) with dark title/body/icons, readable blue links and hairline dividers; Dark unchanged.
6. **Dialogs & dropdowns:** Account playlist Create/Remove/Rename/Delete dialogs, local playlist menu/dialog + transfer `ComboBox`, Settings dropdown, Content Region dropdown, local collection/history/subscription menus, Queue menus & Clear Queue dialog, and Shorts Share/Save popover all follow the active theme with preserved alpha.
7. **Dark exceptions (must stay dark in Light mode):** Video overlay controls, video/audio mini-player hover overlay icons over media, and PiP controls remain dark with readable light foregrounds regardless of theme. *(Updated 2027-01-02 r2: in-player gear/chapters popup, video mini-player bottom metadata bar, and audio mini-player card now follow Light/Dark theme per user request.)*
8. **Follow-up r2 build ([dist/windows-theme-consistency-r2/yt-rs.exe](dist/windows-theme-consistency-r2/yt-rs.exe), `20,846,080` B, SHA-256 `63AD98E9A4C6EA62B52E48A7F31B8A64D247707BD7C479EBCC264603111E79B8`; `873/873` tests green):** verify in Light and Dark modes that (a) the in-player gear/chapters popup switches cleanly with preserved `alpha=212`, (b) the video mini-player metadata footer and audio mini-player card are near-white with dark text in Light mode (video stage stays dark), and (c) scrolling outside an open 3-dot menu/popover on feeds or the Watch page dismisses it immediately while scrolling inside a tall menu keeps it open.
9. **No regressions:** Popup positions, sizes, translucency, and the 15 approved motion transitions/timings remain unchanged.

## FP4.6D handoff: Google account rating state synchronization (2027-01-02, pushed to `main`)

**Baseline `main`:** `8f141729b11664c13e123dedb27e44ce2bf250ca` (fresh clone). Nothing was pushed; the work is delivered as `yt-rs-FP46D-account-rating-sync.zip` (10 modified/new source files + the three updated docs, preserving repository structure). All Linux gates passed (details in [PROGRESS.md](PROGRESS.md)); the Windows runtime checklist below is the open verification — **no live Windows verification is claimed from the Linux sandbox**.

### What the backend now guarantees (backend + application-state only)

1. **Initialization (Task A/B):** opening a video or Short while browsing as the connected Google account initializes the Like/Dislike selected state from the watch response's own verified `likeStatusEntity` (`LIKE` → Like selected, `DISLIKE` → Dislike selected, `INDIFFERENT` → neither selected). Anonymous / guest / local-profile / private answers never initialize a rating (Unknown — buttons unselected, never a guess), the video-meta disk cache never carries a rating, and every video switch or account switch resets to the honest Unknown before the answer arrives.
2. **Interaction (Task B):** clicking an already-selected rating removes it; clicking the opposite rating replaces the old one; a failing mutation reverts to the previously confirmed state; reopening a video or restarting the app restores the actual upstream rating (a fresh answer re-initializes the state). One rating mutation is in flight at a time — duplicates and double-clicks are dropped (the settled result re-arms the control).
3. **Count consistency (Task C):** a successful transition adjusts the displayed like-count text by the honest delta only when the previous state was verified (unrated/disliked → liked: +1; liked → disliked/unrated: −1; dislike-only transitions: unchanged) and only for exact-integer texts — abbreviated counts (`1.2K`, `12M`) are never fabricated into exact numbers, failed mutations never move the count, and the post-unlike Liked-videos refresh behavior is unchanged. The mutation endpoints themselves (`like/like`, `like/removelike`, `like/dislike`) are untouched.
4. **Ordering guards:** stale navigation generations, stale account epochs, and watch answers that predate a confirmed rating mutation for the same video never overwrite fresher state; a mutation that settles for a different video never leaks onto the open one.

### Windows manual verification checklist (PASS — user-verified 2027-01-02 on `dist/windows-fp46d/yt-rs.exe`, pushed to `main`)

Tested on the Windows release build ([dist/windows-fp46d/yt-rs.exe](dist/windows-fp46d/yt-rs.exe), `20,864,512` B, SHA-256 `89E9AE8828B2E29F501CE46DD3DA5883B0759B875DDC3A7F1BFCA50275A7B6C2`):

| # | Check | Expected | Result |
| --- | --- | --- | --- |
| W1 | Open a video you already **Liked** on YouTube | Like button shows selected (Liked) immediately; count shows the correct public number | PASS |
| W2 | Open a video you already **Disliked** on YouTube | Dislike button shows selected | PASS |
| W3 | Open a video you never rated | Neither button selected | PASS |
| W4 | On W1's video, click the selected Like | Rating is removed (button unselects; `Removed rating on your YouTube account.` toast; Liked list drops the video) — **no second Like is sent and the count does not increase** | PASS |
| W5 | Click Like, then Dislike, then Like on an unrated video | Each replaces the previous rating; the like count text ends where it started after the final unlike | PASS |
| W6 | Like an unrated video with an exact count (e.g. `123`) and then unlike it | Count shows `124`, then back to `123`; a video with an abbreviated count (`1.2K`) keeps its text unchanged through both transitions | PASS |
| W7 | Disconnect the network, click Like | Button shows the optimistic selection briefly, then reverts with the honest error; the count never moves; the control works again after reconnecting | PASS |
| W8 | Reopen the W1 video (Back → open again) and restart the app | The actual upstream rating is restored each time (Like selected again) | PASS |
| W9 | Open a Short you already liked; step to the next Short | The Short's Like shows selected; stepping resets it for the new Short; disliking the Short settles with the same count behavior | PASS |
| W10 | Switch to a local profile (account connected), then open the liked video; also try a private session | No rating shows (unselected, no account chrome); the Like/Dislike account buttons are hidden in private mode | PASS |
| W11 | Sign out and back in on the liked video | The rating state clears with the session and re-initializes from the fresh signed-in answer | PASS |
| W12 | Rapidly double-click Like on an unrated video | Exactly one Like mutation is issued (no count double-increment); the settled button state is correct | PASS |

All rows W1–W12 marked **PASS** by the user on 2027-01-02; the FP4.6D verification item is closed in [KNOWN_ISSUES.md](KNOWN_ISSUES.md).

## FP4.6D follow-up handoff: initial like-count off-by-one fix (2027-01-02, pushed to `main`)

**Baseline:** the user-applied FP4.6D state (`8f141729b11664c13e123dedb27e44ce2bf250ca` + `yt-rs-FP46D-account-rating-sync.zip`). Windows runtime testing confirmed the rating selected-state works (previously liked videos open with Like selected) but the initial count on those videos was one less than expected; freshly liking an unrated video was correct. This follow-up fixes only that, as `yt-rs-FP46D-count-fix.zip` (2 modified source files + the three updated docs). All Linux gates passed (details in [PROGRESS.md](PROGRESS.md)); **no live Windows verification is claimed from the Linux sandbox**.

### Root cause (one sentence)

The authenticated watch response ships **two like-counters** on the segmented like button — the unselected counter (`defaultButtonViewModel`, legacy `defaultText`) is the count *without* the account's own rating and the selected counter (`toggledButtonViewModel`, legacy `toggledText`) is the current public count *including* it — and `parse_watch` read the unselected one unconditionally, so only previously-liked videos opened one short (the same `defaultText`/`toggledText` semantics Invidious documents in its own parser; the `toggledButtonViewModel` slot is present in the live response shape).

### What changed (backend parse only)

1. `src/api/browse_parse.rs` — `parse_watch` parses the account rating before the like-count walk and, **only when the account already likes the video**, reads the selected counter first, honestly falling back to the unselected counter when the response ships no selected title (never a computed `+1`). Unrated, disliked, unknown and all anonymous/guest responses keep the unselected counter exactly as before (guests and fresh ratings were already correct). The legacy renderer family gets the identical state-aware `toggledText` selection. The displayed number always comes verbatim from the response — nothing is incremented, decremented or fabricated at parse time.
2. Mutations are untouched and now compose with the corrected base: opening a previously-liked video shows the true public count, and unlike/re-like adjust from there by exactly one (never a double decrement from an off-by-one base).
3. Everything else — rating-state machine, guards, endpoints, optimistic UI, selected-state binding, comment likes, layouts — is unchanged.

### Windows manual verification (PASS — user-verified 2027-01-02 on `dist/windows-fp46d/yt-rs.exe`, pushed to `main`)

| # | Check | Expected | Result |
| --- | --- | --- | --- |
| C1 | Re-open a video you already **Liked** on YouTube (with an exact like count, e.g. `847`) | Like button selected **and** the count shows the same number as youtube.com shows (`847`, not `846`) | PASS |
| C2 | On that same liked video, click the selected Like to remove it, then re-like it | Count decrements by exactly one (`846`) and returns (`847`); one request per action; a video with an abbreviated count (`1.2K`) keeps its text unchanged through both transitions | PASS |

Both rows C1–C2 and the full W1–W12 checklist marked **PASS** by the user on 2027-01-02; the FP4.6D follow-up is closed in [KNOWN_ISSUES.md](KNOWN_ISSUES.md).

## D4D-A Windows test handoff (2027-01-02, PASS)

Run `D:\Bot\yt-rs2\dist\windows-d4d-a\yt-rs.exe` with the adjacent `libmpv-2.dll`. The previous FP4.6D package remains in `dist/windows-fp46d`. See [PROGRESS.md](PROGRESS.md) for build and trace results. This supersedes the D4B.2 requirement to populate the search field on Watch navigation.

**User acceptance — PASS.** The user approved the Windows candidate for main. The checklist below remains available for repeat testing. A real mid-playback 403 without a pending seek is still unverified.

### Manual regression checklist

- [ ] Open `aqz-KE-bpKQ`. In Settings confirm 1080p60, 1440p60 and 2160p60 are selectable. Verify the decoded dimensions in Stats, sound and movement at each tier. Repeat while paused and after rapid scrubbing. Watch the seekbar throughout each switch.
- [ ] Seek twice in quick succession, then immediately switch quality. The last target should hold through the replacement. Repeat with a seek to zero, a timestamp link, a saved resume and Video → Audio-only → Video.
- [ ] The timestamp-link 403 case was observed once. For the remaining case, record an HTTP 403 during ordinary playback with no pending seek, the last good position, restart point and whether the queue advanced. Expect recovery at the last valid position.
- [ ] Let a finite video and an archived broadcast end naturally with autoplay on. Verify one advance. Check live DVR seeking and return to the live edge on an active stream.
- [ ] With a blank field and again with a typed draft, open cards, switch videos, play queue entries, let autoplay advance, open a local download offline and use Back/Forward between Watch pages. Check the field remains unchanged.
- [ ] Submit a search and a pasted timestamped link. Check suggestions and history, Share, Copy link, Copy link at current time and Open in browser against the playing video.
- [ ] Check miniplayer, PiP, fullscreen and transitions in Light and Dark. Reopen previously liked and disliked videos while signed in and verify selected state and count.
