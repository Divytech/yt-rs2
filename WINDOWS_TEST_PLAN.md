# Windows validation plan for the FP1/FP2 corrective pass

2026-12-17 · branch `fix/fp1-fp2-corrective` (built from `220ca9a`)

This plan validates the three corrective fixes on real Windows hardware:

- **WIN-FP2-001** — false continuation on complete finite playlists (root cause: live playlist
  responses no longer use `playlistVideoListRenderer`; YouTube still appends a trailing
  `continuationItemViewModel` whose token returns an empty terminal response).
  Fix: `src/api/discovery.rs` treats a valid-but-empty continuation response as a terminal page
  and drops the continuation when the parsed items already cover the header's advertised
  `numVideosText` total.
- **WIN-FP1-001 / WIN-FP1-005** — seek loss during fast CDN refusal (playing & paused) and premature
  EOF/overshoot during recovery (`59.08s` / `634.57s` jumps). Fix: `src/mpv/state.rs`, `src/mpv/player.rs`,
  `src/app/{state,actions,runner,library}.rs` enforce direction-aware bounded `seek_reached` with a
  `600ms` settle hold, observe `eof-reached` & `MPV_EVENT_COMMAND_REPLY`, consume `StreamFailure::Io`
  alongside `Forbidden`, space non-403 I/O recovery retries (`400ms -> 3.5s -> 7.0s`), preserve
  `user_paused` & pending seek targets across reloads, and gate `BENCH_SETTLED` cleanly.
- **WIN-FP1-006** — 4K60 notice & quality-switch state consistency. Fix: `src/streams/quality.rs`
  and `src/api/media_parse.rs` normalize `58|59 => 60` consistently; `src/app/state.rs` preserves
  the active `self.quality` and `Playing`/`Paused` phase on failed mid-playback manual switches,
  surfacing only `status_note`.
- **WIN-FP2-003** — direct startup `Route::Search(_)` running before `StorageEvent::Snapshot`
  clears the boot privacy latch. Fix: `src/app/{discovery,library}.rs` defer startup
  `Route::Feed` / `Route::Search` / `Route::Remote` until `Snapshot` completes (or unblocks into
  private fallback on `Snapshot(Err)`), enabling both offline `SearchCached` hits and online warmup.
- **WIN-FP1-004** — `docs/RELEASE.md` dependency matrix now documents the validated trusted
  yt-dlp path policy (absolute `YT_YTDLP_PATH` override or exe-sibling; no ambient `PATH`).

The Windows agent only builds, runs and records. No source edits are expected. All commands
run from the repository root in PowerShell 5.1+.

## 1. Build gates (run first, record actual exit codes and durations)

```powershell
cargo fmt --check
cargo check --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
```

Expected on this branch: all five exit 0; `cargo test --locked` reports **165 passed, 0 failed**.
Stage the release next to the pinned `libmpv-2.dll` exactly as
in the previous run (see `dist/windows-fp1-fp2-bd95013c4d03/` for the prior layout) and record
the exe SHA-256 and `--version` output.

## 2. Automated FP1/FP2 regression suite (no relay needed)

```powershell
.\bench\verify_fp_fixes.ps1 -ExePath .\target\release\yt-rs.exe
```

The script stages its own portable copy and asserts per case (logs under
`target\fp-fix-verify-<ts>\`):

| Case | What it proves | PASS criteria (asserted by the script) |
| --- | --- | --- |
| `fp2_finite_playlist` | WIN-FP2-001 primary fix | `TRACE_DISCOVERY ... videos=16 ... more=false` on the first page, exit 0, no `unrecognized continuation` |
| `fp2_finite_loadmore` | WIN-FP2-001 fallback path | after a Load More press the page ends `more=false`, no parse error, no error toast |
| `fp2_long_playlist` | legitimate pagination preserved | pages `videos=100` -> `200` -> `300`, final `more=true`, exit 0 |
| `fp2_direct_search_warmup` | WIN-FP2-003 online cache warmup | direct `Route = "search:rust language"` waits for snapshot, prints `TRACE_DISCOVERY appended=false videos>=1`, exit 0 |
| `fp2_direct_offline_search` | WIN-FP2-003 offline direct startup | relaunch via dead proxy `127.0.0.1:9` on warmed store emits `TRACE_DISCOVERY_CACHE kind=search videos>=1`, exit 0, no error banner |

The script exits 1 and prints `FAILED=<cases>` if any assertion fails. Record the summary lines
and attach the `.log` files.

## 3. Seek-recovery cases (relay required)

Start the process-local HTTPS CONNECT relay used for the previous validation (loopback, TLS
forwarded, no decryption). It must be able to, per case:

- **Fast refusal (FP1-W07 regression):** during an outage window from t=19s to t=32s, close
  existing media (`*.googlevideo.com`) tunnels immediately and refuse (RST) every new media
  CONNECT attempt. Non-media hosts keep flowing.
- **Stalled connection (FP1-W08 regression):** same window, but hold each new media CONNECT for
  9s instead of refusing.

With the relay listening on `127.0.0.1:12799`, run:

```powershell
.\bench\verify_fp_fixes.ps1 -ExePath .\target\release\yt-rs.exe -SeekCases -RelayPort 12799
```

This appends two automated cases (both open `https://youtu.be/aqz-KE-bpKQ?t=15s` through the
relay and assert on the final `TRACE t=<pos>s` samples):

| Case | Steps | PASS criteria |
| --- | --- | --- |
| `fp1_seek_fast_refusal` | seek to 440s at t=20s, close at t=50s | exit 0 and final position in `[435, 470]` — the 440s seek lands after connectivity returns instead of staying paused near 48–59s or jumping to EOF |
| `fp1_seek_paused_fast_refusal` | pause at t=18s, seek to 440s at t=20s, close at t=50s | exit 0, final position in `[435, 445]`, and `phase=Paused` |
| `fp1_seek_repeated` | seek 440s at t=20s, seek 200s at t=25s, close at t=50s | exit 0 and final position in `[195, 235]` — the latest seek target wins |

For the stalled-connection variant, repeat `fp1_seek_fast_refusal` while the relay is in
hold-each-attempt-9s mode (the same automated assertion applies; the previously observed
445.05s-style recovery must remain). Note in the results whether the relay was in fast-refusal
or stalled mode for each run.

**Manual evidence to capture for all three seek cases:** the last 20 `TRACE t=` lines, any
`BENCH_SETTLED op=seek` line, `retries=` / `refreshes=` counters from the final TRACE line, and
the UI phase shown at close. A run that ends paused at a pre-seek position (~48s) with the seek
target unreached is a FAIL even if the exit code is 0.

## 4. Regression checks (re-run of previously passing acceptance)

Repeat the locked-gate scenarios from the previous validation that interact with the changed
code paths, using the same procedures as `WINDOWS_TEST_RESULTS.md`:

1. **Playback:** manual seek via timeline drag (no outage), quality/source switch on the same
   timeline (including `WIN-FP1-006`: selecting `2160p60` on a 59.9 fps 4K source selects the stream
   cleanly; selecting an unavailable manual tier preserves active playback & previous quality with
   a transient status note), automatic resume on reopen (`?t=79s` style), queue Next/Previous navigation.
2. **Authentication:** sign-in via WebView2, fresh-process persistence, sign-out (with user
   approval), signed-in read views.
3. **Data integrity:** queue order/duplicate persistence across restart, private-session
   write suppression, storage quick checks on the native fixture, portable restart.
4. **Browse suite (broad smoke):** `.\bench\verify_phase6.ps1 -ExePath <staged exe> -Suite browse`
   — all eight cases must behave as recorded previously; `playlist.log` is the FP2 evidence.

## 5. Recording results

Append a dated section to `WINDOWS_TEST_RESULTS.md` (do not rewrite prior evidence) with: build
hash and exe SHA-256, the five gate results, the automated suite summaries (including
`RESULTS=` and `FAILED=`/`ALL_PASS` lines), the seek-case TRACE evidence, and the §4 spot checks.
Update `PROGRESS.md` and `HANDOFF.md` verdicts from the outcomes: mark FP1/FP2 **complete only
when every automated case passes and no new regression appears**; otherwise record the failing
case ID with the exact observed values.

**Expected outcome if the fixes hold:** FP2-W03 now ends `more=false` with no error on the
finite playlist while the long playlist still pages 100->200->300; FP1-W07 lands near 440s after
the fast-refusal window; repeated seeks resolve to the newest target.

## 6. Windows taskbar progress verification (Phase 7 §7 fix)

Run against a staged Windows release built at or after commit `066863d2600e`:

1. Launch with trace logging in a clean portable folder and open a non-live public video:
   ```powershell
   $env:YT_TRACE = "1"
   .\yt-rs.exe --portable-dir .\tb-verify "https://www.youtube.com/watch?v=aqz-KE-bpKQ"
   ```
2. Verify `TRACE_TASKBAR` output and visual taskbar state on the main `yt-rs` taskbar icon:
   - **Startup / Buffering:** `TRACE_TASKBAR event=attached` (plus `event=button_created` when the window button appears) with `hr_state=0x00000000 hr_val=0x00000000`; indeterminate/marquee pulse while loading (`state=1`).
   - **Active Playback:** steady green progress fill advancing monotonically (`state=2` with increasing `permille`).
   - **Paused:** amber/yellow paused indicator at the current fill (`state=8`) immediately on pause, returning to green (`state=2`) on resume.
   - **Seek:** seeking updates both UI timeline and taskbar fill fraction (`permille`).
   - **Clear conditions:** switching to Private Session, playing a `LIVE` stream, or toggling `Desktop -> Taskbar progress` off clears taskbar progress (`state=0`) and stops updates cleanly.
   - **Explorer restart resilience:** while playback is active, restarting `explorer.exe` (`Stop-Process -Name explorer -Force`) restores the taskbar progress indicator cleanly without restarting `yt-rs.exe` (`event=button_created` re-applies `desired`). Restart it while a video is actively playing (per-frame COM RPCs in flight): the 2026-12-18 lossless `TaskbarButtonCreated` latch must re-apply the indicator even when the message arrives during a COM message pump (regression: `taskbar_button_created_marked_while_state_is_borrowed_is_consumed_on_next_sync`).
   - **Clean exit:** closing `yt-rs.exe` removes progress and exits cleanly with no leftover `WinTaskbarProgress` errors in `yt-rs.log`.

Focused regression tests for this fix run inside `cargo test --locked` on every platform
(expected 175 on Windows / 174 on Linux): `taskbar_button_created_marked_while_state_is_borrowed_is_consumed_on_next_sync`,
`taskbar_button_created_before_attach_activates_deferred_tracker_on_first_sync`, and
`taskbar_receives_every_media_sync_even_when_smtc_key_is_unchanged` (taskbar position updates
are not gated by the SMTC dedup key).

## 7. Windows desktop power-state retests (WIN-DESKTOP-001/002 corrective pass)

Validates the two confirmed desktop-integration defects fixed on 2026-12-18
(commit pair after `0f96c42`): the lock/unlock state desynchronization and the
Modern Standby suspend/resume pause. Run against a Windows release built at or
after the WIN-DESKTOP-002 fix commit, staged next to the pinned `libmpv-2.dll`.

Build gates and test counts on this code: expected **179 Windows tests**
(178 Linux-equivalent + 1 pre-existing windows-only updater test) across
`cargo fmt --check`, `cargo check --locked --all-targets`,
`cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` and
`cargo build --release --locked` (CI runs them via `windows-build.yml`).

### DESK-W08 retest — lock/unlock state sync (WIN-DESKTOP-001)

1. Launch with trace logging (`YT_TRACE=1`) in a clean portable folder, open a
   non-live public video, and let it reach steady `Playing`.
2. Settings: **Pause Video on Screen Lock** ON, **Continue Audio When
   Minimized / Hidden** OFF.
3. **Lock** (Win+L). Expect: the playback position stops advancing (compare
   `TRACE` position samples across the lock window), the app phase reports
   `Paused`, and the Windows media flyout/SMTC reports **Paused**.
4. **Unlock**. Expect: decoding resumes at the held position, the app phase
   reports `Playing` (not stuck `Paused`), and Windows media reports
   **Playing** (not **Stopped**).
5. **Lock and unlock a second time** (the previously failing case). Expect the
   same pause/resume behavior: the position must freeze during the lock and
   Windows media must report Paused → Playing across the cycle. A position
   advance of ~11s behind the lock screen is a FAIL.
6. Manually pause (spacebar or media key), then lock/unlock. Expect: the player
   stays paused after unlock (a lock/unlock must never resume user-paused media).
7. Enable **Continue Audio When Minimized / Hidden** and lock again. Expect:
   playback continues (the background-playback preference is preserved).

### DESK-W09 retest — Modern Standby suspend/resume (WIN-DESKTOP-002)

1. Same setup as above, but with **Pause Video on Screen Lock** OFF and
   **Keep Display Awake During Video Playback** OFF, playing normally.
2. **Start → Power → Sleep** (Modern Standby). Do not press Play after wake.
   Keep the Kernel-Power event capture running (events 506/507 bracket the
   standby window, as in the 2026-12-18 run).
3. Expect: at entry the app pauses (trace shows the suspend pause; the last
   pre-sleep `TRACE` sample stops advancing); after Kernel-Power 507 (wake) the
   app stays **Paused** with the Windows media session reporting **Paused**,
   and no decoded-position advance until an explicit Play.
4. Press Play (Windows media controls or the app button). Expect: playback
   resumes cleanly from the held position and SMTC reports **Playing**.
5. Repeat once more from step 2 to confirm repeated sleep/wake cycles stay
   paused. Also confirm the audio device list refreshes on wake if the default
   endpoint changed during standby.

Focused regression tests for both fixes run inside `cargo test --locked` on
every platform: `lock_unlock_cycles_keep_phase_smtc_and_pause_intent_in_sync`
and `modern_standby_suspend_pauses_with_user_intent_and_wake_stays_paused_until_play`
(both negative-verified against the pre-fix behavior). Mark `WIN-DESKTOP-001` /
`WIN-DESKTOP-002` in KNOWN_ISSUES §7 closed only after DESK-W08 and DESK-W09
pass fully. DESK-W010 (notifications, `WIN-DESKTOP-003`) is out of scope for
this pass and must not block these two verdicts.

## 8. WIN-FP1-001 / WIN-FP1-005 playback corrective retests (2026-12-18)

These retests cover the second corrective pass for the two open FP1 playback defects
(`120a19e` + `dfd3d5f`): WIN-FP1-001 (probe transport refusals were reported with the
`403` marker, collapsing the bounded outage retry budget inside the 13s blackout) and
WIN-FP1-005 (a pending tail-target seek can never settle once `eof-reached` latches, so
genuine completion looped stream recovery). Run §1 gates and §3 seek cases first.

### FP1-W07R retests — fast-refusal seek recovery (WIN-FP1-001)

1. Relay in fast-refusal mode (t=19s→32s, media tunnels only). Run
   `.\bench\verify_fp_fixes.ps1 -ExePath <staged exe> -SeekCases -RelayPort 12799`.
   `fp1_seek_fast_refusal` must PASS (final position `[435, 470]`); previously it ended
   **Error at 59.08s** with the 3-attempt budget drained in ~4.6s.
2. `fp1_seek_repeated` must PASS (final position `[195, 235]`, latest target wins);
   previously a `TRACE_SEEK action=reached target=200.00` was followed by Error at 59.08s.
3. `fp1_seek_paused_fast_refusal` must stay PASS (`[435, 445]`, `phase=Paused`).
4. In the TRACE evidence, a transport-refused refresh must now log the reason
   `resolved stream URL unreachable on CDN probe (connection failed)` (no `403` marker)
   and the recovery schedule must show the spaced cadence: attempt 2 ~3.5s and attempt
   3 ~8.5s after each failed refresh, with the surviving attempt landing after t=32s.
   A run that errors before t=32s is a FAIL.
5. Stalled-connection variant (hold 9s): unchanged expectations (recover to ~445s).

### FP1-W05R retests — genuine EOF completion (WIN-FP1-005)

1. **Public near-end link (the failing case):** open
   `https://youtu.be/5C_HPTJg5ek?t=141s` in a normal (non-private) profile with
   existing watch history. Expect: playback from ~141s advances to the 148.58s
   duration and ends **`phase=Ended`** at ~148.6s with **zero**
   `TRACE_RECOVERY` lines (previously "stream interrupted before reaching target"
   retried through attempt 3) and history marked complete.
2. **Private near-end link (the passing guard):** the same URL in an isolated
   private store must still end `Ended` at ~148.59s with no recovery.
3. **Ordinary EOF:** play a short public clip to the end (e.g. `jNQXAC9IVRw`);
   expect `Ended` at the duration, no recovery, history complete.
4. **Ordinary seeks (regression):** forward and backward timeline seeks on a ~10min
   video (e.g. the §3 `aqz-KE-bpKQ` fixture without the relay) land at the requested
   position and keep rendering.
5. **Premature EOF still recovers (regression guard):** with the relay in
   fast-refusal mode, a mid-video seek (e.g. 440s on the 596s fixture) through the
   outage must still schedule recovery with the 440s target preserved — the fix must
   not turn interrupted playback into a false completion.

Focused regression tests run inside `cargo test --locked` on every platform:
`cdn_probe_separates_transport_refusal_from_http_rejection`,
`cdn_probe_transport_refusal_keeps_outage_retry_spacing`,
`expired_url_403_recovery_keeps_fast_refresh_cadence`,
`near_end_seek_at_genuine_eof_completes_without_recovery`,
`near_end_recovery_reload_terminates_at_ended_not_recovery_loop` and
`genuine_eof_settles_tail_seeks_but_preserves_mid_file_targets` (all negative-verified
against the pre-fix behavior). Mark `WIN-FP1-001` / `WIN-FP1-005` in KNOWN_ISSUES closed
only after FP1-W07R and FP1-W05R pass fully; do not start FP5 from this pass.

## 9. FP4.1 stale-frame presentation retests (2026-12-19)

The user reported that while recovering from a network interruption, seeking, or switching
to the next queued video, the player briefly displayed the video's first frame behind the
loading indicator before playback was ready. The fix (commit on `main` after `7f19112`)
opens `loadfile` directly at the intended position, holds rendering until the frame at the
latest intent position is presentable, and retains the last valid frame across recovery
reloads. Windows visual verification is **PENDING** until the local agent tests the newly
compiled EXE; do not close `WIN-FP4.1-001` on Linux test results alone.

1. **FP4.1-W01 · Seek holds the last valid frame.** Play any video, then drag the timeline
   to a distant position (e.g. from ~30s to ~440s on a 10-minute video). Expect: the video
   area keeps showing the pre-seek frame until the frame at the new position is ready, then
   switches directly to it — no flash of the video's first frame at any point. Repeat with
   rapid consecutive seeks (latest target wins).
2. **FP4.1-W02 · Recovery retains the last frame (no first-frame flash).** Play a video,
   disconnect Wi-Fi, seek while the stream stalls, then reconnect. Expect: the last valid
   frame stays presented during the outage and recovery (no thumbnail swap, no first-frame
   flash), and playback resumes at the pending seek target. The §8 relay fast-refusal
   variants (`fp1_seek_fast_refusal`, `fp1_seek_repeated`, paused case) should show the same
   retained frame with `TRACE_FRAME_HOLD action=release` appearing only after the target
   lands (set `YT_TRACE=1`).
3. **FP4.1-W03 · Video switch uses the loading presentation only.** Let a video finish with
   autoplay enabled, or click Next in the queue. Expect: the loading presentation (thumbnail
   + "Loading...") covers the viewport with no frame from the previous video and no
   premature first frame of the new video; the first video frame appears only when playback
   actually starts. Repeat with a queued video that has a resume position (partially watched
   history): the first presented frame must be at the resume position, not position 0.
4. **FP4.1-W04 · Position and pause intent preserved (regression).** Pause a video, disconnect
   Wi-Fi, seek while paused, reconnect, then Resume. Expect: playback continues from the
   pending seek target with the pause intent honored through the recovery (the §8 WIN-FP1
   expectations are unchanged). Also verify ordinary EOF completion still ends `Ended` with
   queue advancement and no recovery (§8 FP1-W05R) and that `TRACE_FIRST_FRAME` still logs
   once per video.

Focused regression tests run inside `cargo test --locked` on every platform:
`presentation_hold_waits_for_restart_and_latest_target`,
`presentation_hold_settles_only_at_genuine_completion`,
`video_texture_presentation_gates_premature_frames` and
`recovery_reload_preserves_presentation_gate_and_intent_until_target_lands`.

### Manual finding to record (user report, 2026-12-19)

The user separately reported that 4K playback maintained its resolution with approximately
500 MB RAM usage. Record this observation verbatim in the results file; the agent's
intermittent HTTP 403 fallback remains a known issue outside this phase.

## 10. FP4.2 quality fallback retests (2026-12-20)

The user reported that a previously selected 2160p quality prevented another video from
playing because that video supports a maximum resolution of 1080p. The fix (commit
`0be4c3d` on `main` after `6e2cad1`) falls back to the highest available resolution within
the preferred limit on newly opened videos, keeps the stored preference for later videos
that support it, and displays the actually selected quality. Windows runtime verification
is **PENDING** until the local agent compiles and tests the corrected EXE; do not close
`WIN-FP4.2-001` on Linux test results alone.

1. **FP4.2-W01 · 4K preferred, 1080p-max video plays.** Play a 4K60 video (e.g. the §6 4K
   fixture), select 2160p60 in the Quality menu, then open a video whose maximum is 1080p
   (e.g. the §3 `aqz-KE-bpKQ` fixture). Expect: the new video plays automatically at 1080p
   (confirm the resolution in Stats for Nerds), no playback error, and a status note
   `2160p60 unavailable on this video; playing 1080p` near the player. The Quality menu
   header and active entry must show 1080p, not 2160p.
2. **FP4.2-W02 · Preference restored on the next 4K video.** From FP4.2-W01, open another
   4K60-capable video. Expect: it plays at 2160p60 (Stats for Nerds), the Quality menu
   shows 2160p60 active, and no fallback note remains.
3. **FP4.2-W03 · Queue/playlist transition.** With 2160p60 preferred and a 1080p-max video
   queued next, let the current video finish (autoplay enabled) or press Next. Expect: the
   successor starts playing at its fallback quality with the note; the stored preference
   still applies when a 4K video follows.
4. **FP4.2-W04 · Strict explicit switch and fps variants unchanged (regression).** While a
   1080p-max video is playing, open the Quality menu and request a resolution the video
   does not have (e.g. 1440p). Expect: the existing strict WIN-FP1-006 behavior — a note
   that the request is unavailable, playback continues at the current quality, and the
   selection reverts. Separately, open a fresh video that offers 1080p30 only while
   1080p60 is preferred: it must play at 1080p30 with the fallback note.

Focused regression tests run inside `cargo test --locked` on every platform:
`manual_fallback_picks_highest_variant_within_preferred_limit`,
`manual_fallback_handles_missing_fps_variants_and_all_heights_above`,
`stale_4k_preference_falls_back_on_lower_max_video_and_restores_on_4k_video` and
`queue_transition_applies_quality_fallback_for_next_video` (all negative-verified against
the pre-fix behavior).

### Manual findings to record (user report, 2026-12-20)

Record the user's latest manual outcomes verbatim in the results file, separately from
agent results: queue transition PASS; 4K60 PASS, with buffering during poor connectivity;
rapid seeking FAIL, approximately 4/10 attempts freeze; auto quality adaptation PARTIAL
PASS; seek bar temporarily resets during buffering; quality switching causes a noticeable
temporary freeze; unavailable resolution fallback FAIL. Only the last issue is addressed
in this phase; preserve all other findings for subsequent phases.
