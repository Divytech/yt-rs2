# Windows test handoff for the FP1/FP2 corrective pass

2026-12-17 · branch `fix/fp1-fp2-corrective` (from `220ca9a`)

The [Windows corrective regression outcome](#windows-corrective-regression-outcome) below supersedes the pending Windows status in this Linux handoff.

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
