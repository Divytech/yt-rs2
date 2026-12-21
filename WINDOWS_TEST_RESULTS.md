# Windows runtime verification for FP1 and FP2

2026-12-17 · `bd95013c4d038379bd77eefbcc0bc94b78bcc594`

| Phase | Windows acceptance | Open findings |
| --- | --- | --- |
| FP1 · Streaming, Authentication & Security | Incomplete | The fast-refusal CDN outage lost an in-flight seek. Some upstream and device cases remain open. |
| FP2 · Functional Correctness & Data Integrity | Incomplete | A finite playlist still offers a broken continuation. Some native storage and live feature cases remain open. |

FP1 had 8 PASS, 1 FAIL, 1 BLOCKED and 2 NOT TESTED cases. FP2 had 9 PASS, 1 FAIL and 2 NOT TESTED cases.

## Build and environment

- Windows x64 build `26300.10253` (26H2), PowerShell `5.1.26100.10248`, WebView2 `159.0.4402.55`, Rust and Cargo `1.100.1`, target `x86_64-pc-windows-msvc`. Native playback reported `d3d11va-copy` and WASAPI.
- `cargo build --release --locked` exited 0 in **4m 53s**. The original build output was `D:\Bot\yt-rs2\target\release\yt-rs.exe`. It was written at `2026-12-17T04:18:01Z`, after the build began at `04:13:09Z`.
- The tested [yt-rs.exe](dist/windows-fp1-fp2-bd95013c4d03/yt-rs.exe) is **17,365,504 bytes** with SHA-256 `29aedfb3d1c85bcbb78b529474f7144cd2419c684eb7fdd55e7e2818d237096e`. The staged, Cargo output and browse-suite copy hashes matched. `--version` returned `yt-rs 0.1.0 (alpha, commit bd95013c4d038379, release, x86_64-pc-windows-msvc)`.
- The staged sibling libmpv matched the documented pinned SHA-256 `0cdea144d82472c0fa7b74e6184d30cbea123d2bcad9f4f8dec9bded4fccb62a`. The stage has a `portable.txt` marker. Signed-out cases used separate portable stores and `YT_SIGNED_OUT=1` where the GUI reads it. Google sign-in used the stage's portable data and the Windows user's application credential slot. The credential target count was zero at intake.
- Network runs used the normal Windows environment after its public HTTPS preflight returned HTTP 200. The sandbox proxy refused the connection. Fault injection used only a loopback CONNECT relay for the test process, with encrypted traffic forwarded and Windows network settings intact.
- `cargo fmt --check` and `cargo clippy --locked --all-targets -- -D warnings` exited 0 with zero lint warnings. `cargo test --locked` passed **150**, failed **0**, ignored **0** (2.67s). Project source and dependencies were at the clean intake revision.

## Previous verification

FP1's Windows bridge recorded 132 passing tests after changes to hedged resolution, URL expiry and refresh, range retries, account epochs, cookie rotation and cleanup, trusted fallback execution, redirect isolation, and redaction. FP2's bridge recorded 145 after changes to playlist pagination, queue dirty-state and ordering, transactional history and resume, backup migration, portable export, profile isolation, request guards, and caption-language fallback. Both ledgers left live Windows paths open. The intervening FP4 change recorded 149 Linux tests and a Linux runtime pass with live playback and Windows verification open. These are historical observations from [PROGRESS.md](PROGRESS.md), [SECURITY.md](docs/SECURITY.md), and [the FP4 handoff](docs/FIXPHASE4_WINDOWS.md).

## FP1 results

| Case | Status | Expected and observed |
| --- | --- | --- |
| FP1-W01 · Public video and audio resolution | PASS | Both public probes resolved separate media. `aqz-KE-bpKQ` returned 22 video and 10 audio streams. `5C_HPTJg5ek` returned 22 and 45. Both video and audio range samples returned HTTP 206 with exactly 1,024 bytes in each probe. Probe processes exited 0 in 6.43s and 7.62s. |
| FP1-W02 · A/V output and manual quality/source switch | PASS | The first video decoded 1920×1080 AV1 in 4,229 ms. After the manual switch it played at 1280×720 on the same timeline, then decoded the second video at 1280×720 in 3,592 ms after opening it. The app reported Opus, `aid=1` and WASAPI. |
| FP1-W03 · Google sign-in and persistence | PASS | User completed WebView2 sign-in. The app showed Sign out before and after a fresh process using the same portable data. Matching Windows credential entries went from 0 to 2 and the temporary login profile was gone. |
| FP1-W04 · Signed-in reads and playback | PASS | Subscription, History and Watch Later views returned 102, 197 and 62 videos respectively. A public video decoded at 1920×1080 in the signed-in app in 8,415 ms. Account views were exercised through reads. |
| FP1-W05 · Sign-out and signed-out restart | PASS | The first automation request was rejected because sign-out removes the saved session. After the user explicitly approved it, the app showed Sign in immediately and on a fresh process. Matching Windows credential entries went from 2 to 0 and stayed at 0. |
| FP1-W06 · Log and portable artifact redaction | PASS | A signed-in diagnostic export exited 0 and wrote 3,076 bytes. A marker-only scan of five applicable portable database, config, log and export files found zero unredacted token or signed-media-URL pattern matches. No login-profile directory or cookie-jar filename was found in the checked locations. This scan covers the listed files and patterns. |
| FP1-W07 · Seek across a fast-refusal CDN outage | FAIL | Expected playback to recover at the requested 440s position or surface a recoverable failure. The relay closed 3 media connections, refused 181 tunnel requests over 13s, and restored connectivity. The app reached 37 reported retries, showed Seeking at 440s, then finished paused at 48.05s with zero URL refreshes. The match between UI state and player position needs investigation. |
| FP1-W08 · Seek across a stalled CDN connection | PASS | With the same 13s outage window and stalled rather than immediately closed connection attempts, the app reached 445.05s before the scheduled second seek at 43s. It continued to 454.95s and exited 0. Three media connections closed and three new media attempts were stalled. |
| FP1-W09 · Upstream CDN 403, 429 and 5xx | BLOCKED | Public media requests exercised successful HTTP 206 responses. Live 403 refresh/failover and upstream rate-limit and 5xx timing could not be observed. Existing controlled HTTP tests passed for 403 recovery/latching and 429/502 backoff. |
| FP1-W10 · Native audio-only and return to video | PASS | Native Audio produced Playing with `size=0x0`, 0 video frames and an active WASAPI/Opus track. Disabling Audio-Only Mode in Settings and returning to Watch restored 1280×720 with WASAPI audio and 59.9 render fps. |
| FP1-W11 · External fallback and expired credentials | NOT TESTED | Live `yt-dlp` fallback, live account expiry, and account switching were unexecuted. Existing tests passed for trusted-path rejection, temporary-jar cleanup, Set-Cookie handling, and stale-session prevention. |
| FP1-W12 · Additional player/device modes | NOT TESTED | Physical speaker audition, alternate audio language/device and WASAPI hotplug, 4K/HDR, live/HLS/DVR, and a sustained ABR ramp were unexecuted. |

## FP2 results

| Case | Status | Expected and observed |
| --- | --- | --- |
| FP2-W01 · Home, search, filters, channel and long playlist | PASS | Home showed 36 videos cold and warm. Live search paged 46→73 videos and returned 6 suggestions. The channel filter returned 20 channel links. The public channel returned 67 videos and 7 tabs. The long playlist paged 100→200→300. |
| FP2-W02 · Back and Forward | PASS | Native search → Home enabled Back. Clicking Back enabled Forward. Clicking Forward then disabled Forward and left Back enabled, confirming the history position advanced. The initial search returned 43 videos. Scroll-offset restoration was covered by the existing test suite. |
| FP2-W03 · Finite remote playlist | FAIL | Expected all 16 items with no continuation. The release reported `videos=16 more=true`. Load More showed `YouTube returned an unrecognized continuation`. Reproduced in the repository browse suite and with a fresh portable store. Both processes exited 0. |
| FP2-W04 · Player controls and video navigation | PASS | Playback moved to Paused at 7.88s, returned to Playing after resume, sought to 65s, applied 1.25× speed, and opened the next video. The replacement 720p stream retained an active audio track. |
| FP2-W05 · Queue order, duplicates and invalid input | PASS | A duplicate valid video ID occupied two positions. Invalid ID `invalid` created no row. The third valid item retained position 2. The same three IDs and positions were present after a fresh process. |
| FP2-W06 · Large local library, paging and restart integrity | PASS | Native Storage, History, Playlists, Favorites and Subscriptions routes opened and closed on an isolated SQLite v2 fixture. Next on the test playlist hid its first item and enabled Previous, which brought the first item back. The fixture retained 12,000 history rows, 12,000 playlist items, 1 favorite and 3,000 subscriptions. Both DB quick checks returned `ok` with zero foreign-key violations. |
| FP2-W07 · Settings, history and automatic resume | PASS | Speed 1.25×, two history rows and two resume rows survived restart. Reopening the public sample sought to the stored 79.48s position, started Playing at 79.87s and reached 97.73s before close. |
| FP2-W08 · Private playback persistence suppression | PASS | Launching private Home and then opening Watch reached 720p with zero history, resume, search, video metadata or thumbnail cache rows after close. A separate direct launch with a positional URL reached its first frame in 8,554 ms and also left zero history, resume and search rows. The profile preference stayed off after both launches. An earlier environment-route launch remained resolving through its 23s window. |
| FP2-W09 · Invalid CLI and unavailable media recovery | PASS | An unknown option printed guidance and exited 2. The unavailable video produced a handled error. Opening a valid video in the same process reached a 720p frame and exited 0. |
| FP2-W10 · Watch captions, comments and enrichment | PASS | A native Watch capture reported 26 caption cues, 20 comments and 1 SponsorBlock segment at 15s. Caption-language fallback and ordinary comment parsing passed in the suite. |
| FP2-W11 · Native storage mutations and fault edges | NOT TESTED | Full playlist/favorite editing, queue drag/repeat/EOF behavior, native backup/import/restore and OS kill/disk-full checks were unexecuted. Existing suite checks passed for duplicate-aware drag, repeat, 6,000-item queue persistence, 12,000-item cross-page reordering, v1 backup migration, lock/WAL faults, invalid imports and portable resume/search-history round trips. |
| FP2-W12 · Additional live feature edges | NOT TESTED | Signed-in mutations, comment sort/replies/pagination, translated captions, live chat, Shorts, offline cache retry, and optional RYD/DeArrow were unexecuted. |

## Reproduction and local evidence

- Run the [existing browse suite](bench/verify_phase6.ps1) with `-ExePath .\dist\windows-fp1-fp2-bd95013c4d03\yt-rs.exe -Suite browse`. Logs are in `target/phase6-verify-1797481193373/`. For FP2-W03, open `https://www.youtube.com/playlist?list=PLZHQObOWTQDPD3MizzM2xVFitgF8hE_ab` in an empty portable store and select Load More, or use `YT_BENCH=more:6,close:11`. See `playlist.log` and `finite-clean.log`.
- For FP1-W07 and FP1-W08, open `https://youtu.be/aqz-KE-bpKQ` at 1080p through a process-local HTTPS CONNECT relay. Close only its media tunnels at t≈19s, restore at t≈32s, and seek to 440s at t≈20s. For the first case close new media connections immediately. For the second hold each new attempt for 9s and attempt another seek at t≈43s. Inspect `cdn-interruption.log` and `cdn-timeout-retry.log` for the actual positions. The relay does not decrypt TLS or inspect request contents.
- The staged binary, runtime harnesses, signed-out captures and reduced logs are local. The runtime evidence directory is `target/windows-fp-runtime-bd95013c4d03/`. Public probe, playback, queue, private-session and resume logs use the corresponding case names. Google test evidence in this report is limited to state, counts and timings.
- The repository's early storage smoke script assumes SQLite schema v1. The native fixture here used the current v2 schema. The screenshot hook closes the executable after it captures a frame. Full action sequences ran without that hook.

**VERDICT: FAIL**

## Corrective build regression on Windows · 2026-12-17

| Phase | Verdict | Acceptance status |
| --- | --- | --- |
| FP1 · Streaming, Authentication & Security | FAIL | Incomplete. Fast-refusal seeks still lose the target. The stalled-connection and repeated-seek cases passed. |
| FP2 · Functional Correctness & Data Integrity | FAIL | Incomplete. The finite and long playlist criteria passed. Direct offline search failed to use a populated cache, and other acceptance edges remain open. |

### Build identity and gates

- Actual checkout was `main` at Git base `220ca9a71bf7efb31cbcdbe1803e93664f641df6` with the cloud corrections already present as working-tree edits. The build-input SHA-256 fingerprint over 77 named raw files was `8fb74436a1db4628a336f7b7b4692203defae0aeae933c4993b5185c6e93ca51`. The base commit alone does not identify the tested source.
- Windows x64 build `26300.10253`, Rust/Cargo `1.100.1`, MSVC target `x86_64-pc-windows-msvc`. `cargo build --release --locked` exited 0 in **3m 18s**. Cargo wrote `target/release/yt-rs.exe` at `2026-12-17T06:36:15Z`, after the recorded build start at `06:32:58Z`.
- Tested release [yt-rs.exe](dist/windows-fp-corrective-220ca9a71bf7/yt-rs.exe), **17,369,600 bytes**, SHA-256 `7bf48a251cccca195ad64585d034da5bffae9d50ddf755acf61c70361fff2ab5`. The staged file matched the fresh Cargo output. `--version` reported `yt-rs 0.1.0 (alpha, commit 220ca9a71bf7efb3, release, x86_64-pc-windows-msvc)`. The sibling libmpv matched the original pinned DLL SHA-256.
- `cargo fmt --check`, `cargo check --locked --all-targets`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked` exited 0. Tests passed **161**, failed **0**, ignored **0**, including the 11 corrective tests. The earlier 160-test Linux count omits one Windows-specific test.

### Required corrective cases

| Case | Outcome | Expected and observed |
| --- | --- | --- |
| WIN-FP1-001 · Fast-refusal seek | FAIL | Required 435–470s after restoration. The relay closed 4 media tunnels at ~19.5s and refused 35 attempts through ~32.5s. The app logged `BENCH_SETTLED` at 440.00s after 2,663 ms, then finished **Paused at 59.08s**, 24 retries, 0 refreshes, exit 0. No new media tunnel was established after the outage in this run. |
| WIN-FP1-001 · Stalled-connection seek | PASS | The relay closed 4 tunnels and held 3 attempts during the outage. The seek settled at 440.00s after 19,027 ms, and the final trace was **Playing at 450.83s**, 2 retries, 0 refreshes, exit 0. |
| WIN-FP1-001 · Newer seek during fast refusal | PASS | The 440s request was followed by 200s during the outage. The later request settled at 200.02s and ended **Playing at 208.53s**, within the required 195–235s window, 41 retries, 3 refreshes, exit 0. The relay closed 3 tunnels and refused 59 attempts. |
| WIN-FP1-001 · Fast refusal while paused | FAIL | The user-pause variant kept the Paused phase but lost the requested 440s position. It reported a settlement at 440.00s and ended **Paused at 59.08s**, 14 retries, 0 refreshes, exit 0. Four tunnels closed and 21 attempts were refused. |
| WIN-FP2-001 · Finite initial page | PASS | Native Windows reported `videos=16 more=false`, exit 0, with no continuation error. |
| WIN-FP2-001 · Finite Load More guard | PASS | The scheduled More action left the same 16 items and `more=false`, with no error. With no live token offered, this exercised the no-op guard. The terminal response parser path passed its Windows fixture test. |
| WIN-FP2-001 · Legitimate long playlist | PASS | Successive native pages reported `100 → 200 → 300` items, each with `more=true`, exit 0. |
| WIN-FP1-004 · yt-dlp documentation | PASS | [The release dependency matrix](docs/RELEASE.md) matches the Windows resolver and its passing test. It describes canonical validation of an absolute override or an executable sibling, and the exclusion of ambient PATH/CWD lookup. |

### Targeted playback and remaining acceptance

| Case | Outcome | Expected and observed |
| --- | --- | --- |
| Ordinary seek with an upstream recovery event · WIN-FP1-005 | FAIL | A scheduled 75s seek from 2.17s moved through Seeking and Recovering, then reported 634.57s, the source duration. No test proxy was in use. The stream recorded 2 retry attempts. One observation establishes the symptom. The cause remains unconfirmed. |
| Steady-stream forward and backward seeks, quality switch and resume | PASS | A separate uninterrupted 720p run settled at 75.03s and 35.02s in 142 ms and 79 ms. The initial playback run switched to 720p and played at 80.25s after its later seek. A new process using that store entered Seeking at 81.53s and closed at 94.62s. SQLite quick checks passed. |
| Native timeline drag and queue transport spot checks | NOT TESTED | A coordinate-based drag sent to the window did not produce a measured seek. The scheduled absolute seek and resume checks above supplied the release evidence. Native queue Next/Previous was deferred. |
| FP1-W09 · Live CDN 403, 429 and 5xx | BLOCKED | No corresponding upstream HTTP response occurred in the native HTTPS sample, which decoded 1080p and exited 0. Relay refusal and retry/refresh counts cannot identify an HTTP response. Windows controlled 403, 429 and 502 tests passed. |
| FP1-W11 · Live fallback and expired/switched Google sessions | NOT TESTED | Trusted fallback selection and cookie/session regressions passed in the suite. Live yt-dlp execution and Google account expiry or switching were unexecuted. Authentication success from the prior Windows report remains historical evidence. |
| FP1-W12 · 4K video execution | PASS | The HDR sample rendered 3840×2160, 10-bit `p010`, 59.9 source fps, with AV1 hardware decode and WASAPI/Opus. The run reached 14.86s. |
| FP1-W12 · 4K quality availability notice · WIN-FP1-006 | FAIL | The same HDR test reported `requested 2160p@60fps is unavailable for this video` while its playback telemetry showed 3840×2160 at 59.9 source fps. The reason for the notice remains unconfirmed. |
| FP1-W12 · Live HLS/DVR | BLOCKED | An HLS VOD sample stayed Loading without a frame in its 20s window. The candidate live stream returned `UNPLAYABLE: This live stream recording is not available`, so DVR behavior could not be evaluated. |
| FP1-W12 · Hardware and network ramp edges | NOT TESTED | Speaker audition, alternate audio language/device, WASAPI hotplug and sustained ABR ramp were unexecuted. |
| FP2-W11 · Native portable backup, restore, export and import | PASS | The native UI wrote 1 backup and 1 JSON export from a synthetic store. After a second marker was added, native confirmed restore returned the store to the single backup marker. Importing into a separate store reproduced that one marker. SQLite v2 quick check passed with 0 foreign-key violations after restore. |
| FP2-W11 · Additional native storage and OS fault edges | NOT TESTED | Full playlist/favorite CRUD, native queue drag/repeat/EOF and OS-level disk-full or process kill during a real write were unexecuted. The existing SQLite fault and queue tests passed. |
| FP2-W12 · Offline cache after route refresh | PASS | Two hashed search pages were saved after filter actions with storage initialized. With the proxy offline, selecting Videos recovered 20 cached cards and the captured view reported `err=None`. |
| FP2-W12 · Direct offline search startup · WIN-FP2-003 | FAIL | Direct launch of the same search with its two cached pages present rendered 0 cards and a network error after 12.6s. Selecting Videos in the companion run recovered the cached page. A first-page-only online warm-up also left 0 disk feed entries. Initialization ordering is a suspected cause. |
| FP2-W12 · Other live feature edges | NOT TESTED | Signed-in writes, comment sort/replies/pagination, translated captions, live chat, Shorts, and opt-in RYD/DeArrow were unexecuted. |

### Reproduction and evidence

- The unchanged stock command `bench/verify_fp_fixes.ps1 -ExePath <staged exe>` printed `ALL_PASS` with `RESULTS=D:\Bot\yt-rs2\target\fp-fix-verify-1797489413100`. The folder contains all three case logs and the suite copy of the executable.
- The process-local relay forwarded encrypted CONNECT traffic without decryption. The signed-out test opened `https://youtu.be/aqz-KE-bpKQ?t=15s` at 1080p, closed media connections at t≈19s, restored at t≈32s, sought at t=20s and stopped at t=50s. Each case had its own relay clock. The newer-target case added a 200s seek at t=25s, and the paused case paused before the outage. The relay logs retain the last 20 traces. The final player phase and position determined acceptance even when `BENCH_SETTLED` appeared earlier.
- Local case logs, isolated test stores and harnesses are in `target/windows-fp-corrective-220ca9a71bf7/`. See `normal-seek-switch.log`, `steady-seek.log`, `resume-reopen.log`, `hdr-2160.log`, `cache-seed-after-init.log`, `cached-direct-offline.log`, and `cache-offline-after-init.log`. Native data actions used only the synthetic portable fixtures. The targeted scope preserved the earlier unrelated authentication, browse and local-library checks as historical evidence.

**FP1 VERDICT: FAIL**

**FP2 VERDICT: FAIL**

## Windows Corrective Pass 2 reverification · 2026-12-17

### Source and release identity

- The clean intake checkout was `1caafead96e3a452ca4c54690163c7917497baf0`. Only `HANDOFF.md` differs between its committed tree and the cloud fix `112fc2bf0ca1f9cfa1e5411a02aa4202c297e107`. The temporary CI failure had been reverted. The handoff records a successful Windows bridge build and CI run `50042079814`, with runtime verification pending.
- On Windows x64 build `26300.10253` with Rust/Cargo `1.100.1`, `cargo build --release --locked` passed in **3m 24s**. The Cargo output timestamp `2026-12-17T12:16:07Z` is later than invocation start `12:12:43Z`. The tested [yt-rs.exe](dist/windows-fp-pass2-1caafead96e3/yt-rs.exe) is **17,395,712 bytes**, SHA-256 `b3e39c86771bf323471367ec9f2abdae26ead2f961286177bdef94fc7bd9d8db`. Its version identifies commit `1caafead96e3a452`, release and `x86_64-pc-windows-msvc`. The staged DLL matches the existing libmpv pin.
- Formatting, locked all-target check, Clippy with warnings denied, and the locked test suite passed. The local suite reported **169 passed, 0 failed, 0 ignored**. The bridge ledger states 165, while the committed source comparison shows the same corrected source.

### FP1 observations

| Case | Status | Runtime evidence |
| --- | --- | --- |
| WIN-FP1-001 · Fast refusal while playing | FAIL | The relay closed 3 existing media tunnels and reset 29 attempts in the 13s outage. All three recovery attempts targeted 440s. Final position was **59.08s**, **Error**, with zero rendering, 14 retries and 2 refreshes. The probe error listed “HTTP 403 / unreachable”; the transport test did not identify an actual HTTP 403. |
| WIN-FP1-001 · Isolated fast refusal with longer observation | PASS | A separate run closed 4 tunnels, reset 216 attempts and established 11 tunnels after restoration. The seek settled about 21.3s after the request, and the final Playing samples advanced from 459.03s to 460.03s at 59.9 render fps. The run closed at 460.70s with 142 retries and 3 refreshes. This confirms recovery can work under fast refusal without resolving the stock failures. |
| WIN-FP1-001 · Fast refusal while paused | PASS | The relay closed 4 tunnels, reset 25 attempts and opened 3 media tunnels after restoration. Recovery retained `paused=true`. After render activity at 440s, the final trace held **Paused at 440.00s**, with 14 retries and 3 refreshes. |
| WIN-FP1-001 · Repeated seeks during fast refusal | FAIL | The relay closed 4 tunnels and reset 37 attempts. The third recovery targeted the new 200s request. A `TRACE_SEEK action=reached` reported 200.00s, but playback finished **Error at 59.08s** with zero rendering, 22 retries and 1 refresh. |
| WIN-FP1-001 · Stalled connection | PASS | The relay closed 3 tunnels and held 3 new attempts for 9s each. Six new media connections opened after restoration. Final rendered Playing samples advanced from 453.17s to 454.17s at 59.9–60.0 fps. Close reported 454.37s. |
| WIN-FP1-001 · Pause intent through a held connection | PASS | Playback held Paused at 440.00s until the explicit resume at t=50s. It then rendered through 451.02s at 49.9 fps, closing at 451.98s. The relay closed 3 tunnels, held 2 attempts and opened 6 media tunnels after restoration. |
| WIN-FP1-005 · Ordinary forward and backward seeks | PASS | Rendered 1080p Playing samples advanced from 75.70s to 81.73s after the forward seek and from 35.75s to 40.77s after the backward seek. |
| WIN-FP1-005 · Genuine EOF after a near-end link | FAIL | The 141s launch seek on `5C_HPTJg5ek` settled and decoded playback advanced. At ~148.60s against a 148.58s duration the app reported “stream interrupted before reaching target” and retried through attempt 3, even though local history marked the video complete. |
| WIN-FP1-005 · Genuine EOF in Private Session | PASS | The same near-end URL in an isolated private store rendered Playing at 147.38s and 148.38s, then entered Ended at 148.59s with zero retries and refreshes. The reason for the difference from the public run is unconfirmed. |
| WIN-FP1-005 · Normal playback to genuine EOF | PASS | In Auto quality a 320×240 public clip rendered from startup through Ended at 18.92s against 18.93s duration. History marked the clip complete. The earlier manual 360p attempt reported the tier unavailable, so it supplied no completion evidence. |
| WIN-FP1-006 · 4K60 and unavailable-tier handling | PASS | The first-frame summary reported AV1 2160p60. Hardware playback reported 3840×2160 `p010`, 59.9 source fps and an active WASAPI track. The only observed availability notice was for a deliberate 4320p120 selection. The existing 4K stream remained Playing, advancing from 2.59s at the request to 13.85s at close. |
| Quality switch and playback resume | PASS | The 1080p→720p switch retained the 40.82s timeline position. The first process then saved 86.48s. A new process sought to that saved position, rendered advancing 720p frames, and closed at 94.27s. |

### FP2 observations

| Case | Status | Runtime evidence |
| --- | --- | --- |
| WIN-FP2-003 · Online startup warmup and direct offline startup | PASS | Direct online search loaded 42 videos. Reopening the same store through a dead loopback proxy emitted a non-stale cache hit for **42 videos** without a search error. The portable SQLite DB held a search-cache row. |
| WIN-FP2-003 · Filter refresh | PASS | Selecting Videos online fetched 20 results. The next offline launch loaded the 43-card unfiltered page and an explicit Videos refresh restored the separate 20-card cache entry. The DB had two hashed search-cache rows. |
| WIN-FP2-003 · Private startup | PASS | Private online search displayed 43 results and wrote zero cache or search-history rows. Private offline startup on a copy of the populated public store served no cached results and its public cache retained one row. |
| WIN-FP2-003 · Signed-in account isolation | PASS | Both processes showed the signed-in control. The online signed-in search returned results and wrote zero public cache rows. The offline signed-in search reported a request error and served zero cached pages despite a warmed public row being present. That public row remained in the test DB. |
| WIN-FP2-001 · Finite and long playlists | PASS | The finite playlist returned 16 with `more=false` in both cases, including the More hook. The long playlist returned **100 → 200 → 300** and retained its continuation. |

### Evidence

- Supplied `bench/verify_fp_fixes.ps1 -SeekCases` exited 1 with `FAILED=fp1_seek_fast_refusal,fp1_seek_repeated`. Its `RESULTS=` directory is `target/fp-fix-verify-1797509792951/`. Five discovery cases and the paused seek passed the supplied assertions. The transport relay started its clock when each portable seek fixture appeared and recorded reconnects independently of the app.
- Supplemental traces, test-only harnesses, relay counts and synthetic stores are under `target/windows-fp-pass2-1caafead96e3/`. The check used the last player phase, final position and render progression alongside the benchmark outputs. The relay changed only the test connection, with TLS forwarded intact.

### Issue and phase verdicts

| Issue | Verdict |
| --- | --- |
| WIN-FP1-001 | FAIL. Playing fast refusal and repeated seeks still failed in the supplied suite. Recovery passed in the extended fast-refusal and held-connection variants. |
| WIN-FP1-005 | FAIL. Ordinary seeking and normal EOF passed, but the non-private near-end scenario entered recovery at a genuine completion. |
| WIN-FP1-006 | PASS. 4K60 reporting and genuine unavailable-tier handling passed. |
| WIN-FP2-003 | PASS. Online warmup, offline startup and filter, private behavior and signed-in isolation passed. |

The FP2 verdict covers the requested Corrective Pass 2 scope. Unrelated historical acceptance gaps, including upstream HTTP fault coverage and OS-level storage fault tests, remain in the prior records.

**FP1 VERDICT: FAIL**

**FP2 VERDICT: PASS**

## FP4 Windows UI, motion and accessibility verification

2026-12-17 · FP4 implementation `bd95013` · tested Windows release `1caafead96e3a452ca4c54690163c7917497baf0`

The FP4 handoff records Linux visual checks and headless tests for the shared-element morphs, 150ms entrance effects, 220ms morph window, thumbnail carry-over, and focus-driven scrolling. This Windows run exercised those paths through the native application. The source is unchanged from the previously verified release, so the run reused [yt-rs.exe](dist/windows-fp-pass2-1caafead96e3/yt-rs.exe) as requested. Its SHA-256 is `b3e39c86771bf323471367ec9f2abdae26ead2f961286177bdef94fc7bd9d8db`, identical to `target/release/yt-rs.exe`. The prior locked release build passed. No new release build ran.

All runtime actions targeted an isolated signed-out test instance on Windows build `26300.10253`, one detected 1920×1200 display, and 96 DPI. Captures affected by another window overlapping the test instance were discarded. The audit archive includes reviewed evidence from the isolated instance, and omits recorded user sessions and portable databases.

| Case | Outcome | Expected and observed |
| --- | --- | --- |
| FP4-W01 · Card-to-Watch morph and cached thumbnail | FAIL | The Blender Search card expanded into the Watch viewport before decoded 720p playback. At about 40–50ms, the moving cached thumbnail and the full-size copy of the same thumbnail were both visible. The duplicate disappeared when the route settled. Stats for Nerds thumbnail-cache counters were unverified. See `card-to-watch-frames.png` and `WIN-FP4-001`. |
| FP4-W02 · Mini-player and reduced motion | PASS | The browse bar displayed the current paused video texture. Clicking its thumbnail returned to Watch with intermediate frames. With Reduce motion enabled, the same return showed one visible change across 15 captures. See `mini-to-watch-clean.gif` and `mini-reduced-motion.gif`. The card-to-Watch reduced-motion variant remains unverified. |
| FP4-W03 · Theater and sidebar | PASS | Theater expanded the viewport and removed the Related rail, then restored both. Each direction had 11 observed visual changes. The Home control in the wide sidebar changed width from 178px to 36px and back to 178px. |
| FP4-W04 · Route transitions | PASS | The captured return to Search displayed intermediate content frames and populated the results view. The Search grid responded to scroll input. |
| FP4-W05 · Timeline and controls | PASS | A real held drag moved the thumb and committed the paused position at **356.31s** of 634.57s. The preview showed a timestamp. Native playback, pause, seek, and render surface remained usable across view changes. |
| FP4-W06 · Thumbnail storyboard previews | NOT TESTED | FP4 implements timestamp and chapter labels. Storyboard thumbnails are listed as unimplemented. The sample established timestamp preview, with chapter-title preview unverified. |
| FP4-W07 · Responsive layout and scrolling | PASS | Search wheel input advanced the rendered grid. At a 540×490 outer window, the 524×451 client used an icon rail, single-column Search, and wrapped Watch controls. The captured first Watch view cuts the bottom row at its scroll boundary. |
| FP4-W08 · Theme controls | PASS | Light, Dark, Black and Follow system changed the same Settings surface. The sampled background RGB values were `249,249,251`, `19,20,23`, `0,0,0` and `19,20,23` respectively. |
| FP4-W09 · Fullscreen and PiP | PASS | Fullscreen changed the outer window from 1256×799 to 1920×1200. Escape restored the window. A separate 480×270 PiP window displayed the same paused video frame. The fullscreen fade and video-overlay contrast were not independently established. |
| FP4-W10 · Keyboard order and accessible names | FAIL | Native Tab moved from the populated Edit field through Clear search, Search, Paste and open link, Account, Home and Subscriptions. The Search Edit exposed an empty UIA Name and HelpText. See `WIN-FP4-002`. |
| FP4-W11 · Comment focus scroll | PASS | Requesting native focus for Load more comments moved it from screen y=3132 to y=513 inside the viewport. The OS focus query did not confirm that the button retained focus afterward. Keyboard activation and virtualized offscreen card traversal remain unverified. |
| FP4-W12 · Windows Narrator spoken sample | PASS | The user reported clear announcement of focused labels during the requested native sample. Exact utterances and a full Home/Watch/Settings traversal were unrecorded. The populated Search UIA naming defect remains open. |
| FP4-W13 · Mixed-DPI monitor moves | BLOCKED | The host had one detected monitor at 96 DPI. Main-window and PiP transitions between monitors could not run. |
| FP4-W14 · UI responsiveness and settled CPU | PASS | An 8.057s settled Search sample used 0.0000 process CPU seconds at the Windows counter resolution. Theater's distinct visual changes ended near 180ms entering and 160ms reversing in the sampled replay. These figures describe visible UI updates, not playback FPS. |
| FP4-W15 · Unisolated animation edges | NOT TESTED | Exact fullscreen fade timing, skeleton-to-content fade timing, and the standalone mini reveal animation were not established separately. Loading placeholders, populated results, and the functional mini bar were observed. |
| FP4-W16 · Interrupted morph and rapid card changes | NOT TESTED | Two timed sequences posted input at 0/120ms and 0/87/205ms. The displayed end routes stayed on Watch, and a later standalone Back click also left Watch visible. The harness could not establish the intended route changes or activation of each target, so latest-card selection and interruption acceptance remain unverified. |
| FP4-W17 · Single-display scaling and repaint counter | NOT TESTED | The native UI was exercised at 100% scaling. The 125% and 150% settings and the Stats for Nerds repaint counter were unverified. The idle process CPU sample is recorded separately. |

### Artifact cleanup and evidence

- Recycled the EXE and DLL payloads from the two superseded FP validation stages after checking their historical hashes and confirming they were idle. The current stage, published packaging fixtures, test logs and portable data were preserved.
- `dist/fp4-windows-audit-1caafead96e3.zip` contains these reports, the FP4 checklist, reviewed screenshots, short GIFs and sanitized runtime and gate logs.
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked` passed on Windows. The test run reported 169 passed, 0 failed and 0 ignored.
- WIN-FP1-001, WIN-FP1-005 and playback frame-pacing optimization remain deferred to FP5. No implementation code changed.

**FP4 VERDICT: FAIL**

## FP3.1 Windows taskbar playback progress (2026-12-18)

Tested the Windows x64 release from Git base `f9afd7b38ace8c1ee533f7b3d1651d481a9c8b47` plus the pre-existing taskbar corrective edits in `src/platform/events.rs` and `src/platform/win_shell.rs`. The SHA-256 over 79 build inputs was `d93dfac93e2b6c78ae2fe85c7866283f01169a1370b4c26ba9d6b21b689d2665` before and after testing. No implementation code changed during verification.

`cargo build --release --locked` exited 0 in 252.69s. The staged [yt-rs.exe](dist/windows-fp3-1-f9afd7b38ace/yt-rs.exe) is 17,406,464 bytes and matches the fresh Cargo output, SHA-256 `f680e2a60bb0081efce96c607c73b081484e45c6b6d9704bd5c9df0cf013fdb9`. `--version` returned `yt-rs 0.1.0 (alpha, commit f9afd7b38ace, release, x86_64-pc-windows-msvc)`. Format, Clippy, and locked tests passed with 175 passed, 0 failed, and 0 ignored, including all five taskbar tests.

Windows build `26300.10253` on one 1920×1200 display. The user restored the native taskbar after its initial hidden state. Windows UI Automation identified the Explorer button as `yt-rs Native YouTube Desktop Client - 1 running window`. Evidence combines button-only screenshots with playback and `TRACE_TASKBAR` observations from isolated signed-out stores. Explorer displayed normal and indeterminate progress in blue and paused progress in yellow.

| Check | Outcome | Expected and observed |
| --- | --- | --- |
| FP3.1-W01 Startup and normal playback | PASS | The matching `attached` and `button_created` events preceded successful COM updates. The visible loading stripe moved across the button with `state=1`. At 65.02s on the 634.57s video, state 2 began at 102‰ and reached 118‰ before pause. The short video later showed visible widening of its determinate fill. |
| FP3.1-W02 Pause and resume | PASS | Yellow `state=8` held at 118‰ and the player stayed at 74.68s. Resume restored blue `state=2` at the same fill and progress advanced. |
| FP3.1-W03 Forward seek | PASS | Seeking from 80.68s to 450s widened the fill to 709‰. Playback reached 450.03s with a duration of 634.57s and continued advancing. |
| FP3.1-W04 Backward seek | PASS | Seeking from 457.87s to 120s reduced the fill to 189‰. Playback reached 120.02s and continued to 122.20s before a separate buffering interval. |
| FP3.1-W05 Switch videos | PASS | Opening `jNQXAC9IVRw` cleared the previous video's indicator (`state=0`) before loading (`state=1`) and normal progress from 0‰ on the new clip. The short clip's fill then advanced with its own position and duration. |
| FP3.1-W06 Mid-playback buffering | FAIL | The plan expects indeterminate progress during buffering. At 122.20s, the app reported `Buffering` while the button held a static normal fill at 193‰. A no-seek repeat with a process-local TLS relay limited to 147,456 B/s reproduced this at 8.27s and 13‰. After the rate limit lifted, playback and ordinary progress advanced again. See `WIN-FP3.1-001`. |
| FP3.1-W07 Playback completion | FAIL | The indicator should clear at genuine completion with the window still open. The 18.94s clip reached `phase=Ended`, and Explorer showed a full yellow bar (`state=8`, 1000‰) until app close approximately 15 seconds later. See `WIN-FP3.1-002`. |
| FP3.1-W08 Clean exit | PASS | Both instances exited 0 and emitted `state=0` with successful HRESULTs. With Explorer's taskbar still visible, the final UI Automation check found no running YT-RS button. No taskbar HRESULT failures were recorded. |

Main run reproduction via the built-in harness: open `https://youtu.be/aqz-KE-bpKQ?t=65s` with `YT_TRACE=1` and `YT_BENCH=pause:22,resume:28,seek:34:450,seek:43:120,openvid:52:jNQXAC9IVRw,close:89`, in a fresh `--portable-dir`. The buffering follow-up opened `https://youtu.be/aqz-KE-bpKQ` at 1080p without a seek and lifted the process-local media cap at 34 seconds. Explorer restart, private/live suppression and the taskbar preference toggle from the broader §6 checklist were not tested in this run.

Evidence: [button captures](target/windows-fp3-1-f9afd7b38ace/taskbar-playback-evidence.png), [filtered playback and taskbar trace](target/windows-fp3-1-f9afd7b38ace/taskbar-evidence.log), [locked release build](target/windows-fp3-1-f9afd7b38ace/release-build.log), and [Cargo gates](target/windows-fp3-1-f9afd7b38ace/gates.log).

**FP3.1 VERDICT: FAIL**

## FP3.1 Windows corrective reverification (2026-12-18)

`cargo build --release --locked` completed in 403.18s on Windows x64 build `26300.10253`. The tested Git base was `fb76b8bf67a6ccbbda8d514195ecb8b7ebadfad3` with the corrective edits already present in `src/app/desktop.rs`, `src/app/tests.rs`, `src/platform/events.rs`, and `src/platform/win_shell.rs`. The [fresh staged EXE](dist/windows-fp3-1-reverify-fb76b8bf67a6/yt-rs.exe) was 17,405,952 bytes and matched the Cargo output. Its SHA-256 is `c7df725a19a449f450318162e28c8ba6206dad3c757b3f3ad14241ad538f7377`. `--version` reported `fb76b8bf67a6`, release, `x86_64-pc-windows-msvc`. Both runs used the same pinned libmpv DLL as the previous Windows test and separate signed-out portable stores.

| Case | Outcome | Expected and observed |
| --- | --- | --- |
| `WIN-FP3.1-001` · Mid-playback buffering | PASS | Explorer showed the moving indeterminate stripe (`state=1`) while playback held in `Buffering` at 4.40s of the 634.57s video. After recovery, state 2 returned at 7‰, consistent with 4.40s. A second stall at 8.27s showed the same transition and resumed at 13‰. Decoded playback advanced to 33.10s and taskbar progress to 52‰. |
| `WIN-FP3.1-002` · Genuine playback completion | PASS | `jNQXAC9IVRw` reached `Ended` at 18.94s. Explorer cleared the progress display with `state=0` and a successful HRESULT. The button showed only its ordinary running indicator. The same main window remained visible and progress stayed cleared for about 17s until the test opened the second video. |
| Brief normal playback and pause/resume | PASS | The short clip showed an advancing determinate fill. Pause held at 10.20s and 539‰ using the yellow state 8. Resume returned to state 2 at the same position and the fill advanced. |
| Brief video switch | PASS | The same window switched to `aqz-KE-bpKQ`. Explorer showed loading state 1, then normal progress from 0‰. After a transient stream recovery on the second video, decoded playback and the taskbar advanced to 13.13s and 21‰ before close. |

Reproduction used the actual native Explorer button, identified via Windows UI Automation. For buffering, open `aqz-KE-bpKQ` at 1080p with a 147,456 B/s process-local media rate limit for 34s and let playback proceed without seeking. For completion and the brief regressions, open `https://youtu.be/jNQXAC9IVRw` in a fresh `--portable-dir` with `YT_TRACE=1` and `YT_BENCH=pause:13,resume:18,openvid:44:aqz-KE-bpKQ,close:63`. Both runs exited 0 and recorded successful taskbar HRESULTs. The broader §6 seek, Explorer-restart, private/live and taskbar-preference cases were outside this run.

`cargo fmt --check` and locked all-target Clippy exited 0. `cargo test --locked app::tests::taskbar_` ran the two corrective tests with 2 passed, 0 failed, and 175 filtered out. The 79 build-input files had the same SHA-256 fingerprint before and after this verification, `ba3f07a75e591f4f55ed8e29535d2bb28b39db5bbfbf713f9d185b6f45edab66`.

Evidence: [buffering and recovery captures](target/windows-fp3-1-reverify-fb76b8bf67a6/evidence/buffering-and-recovery.png), [completion and regression captures](target/windows-fp3-1-reverify-fb76b8bf67a6/evidence/completion-and-regressions.png), and [filtered runtime trace](target/windows-fp3-1-reverify-fb76b8bf67a6/evidence/taskbar-runtime.log).

**FP3.1 CORRECTIVE REVERIFICATION VERDICT: PASS**

## Windows native desktop integration smoke (2026-12-18)

On Windows x64 build `26300.10253`, repo HEAD `91ded600229965a326396040fab8a73f33e78c99` matched the 79 build inputs of the prior release at fingerprint `ba3f07a75e591f4f55ed8e29535d2bb28b39db5bbfbf713f9d185b6f45edab66`. Reused the [locked release](dist/windows-fp3-1-reverify-fb76b8bf67a6/yt-rs.exe), SHA-256 `c7df725a19a449f450318162e28c8ba6206dad3c757b3f3ad14241ad538f7377`, in a separate signed-out portable fixture. No release build ran. Previously verified FP3.1 taskbar cases were outside this smoke.

| Case | Outcome | Expected and observed |
| --- | --- | --- |
| DESK-W01 · Windows media controls and metadata | PASS | The live OS media session showed the playing title, later `Rust in 100 Seconds` with subtitle `Fireship`. Windows media Pause held the playback position and reported Paused. Play returned it to Playing with decoded progression. |
| DESK-W02 · Media play/pause key | PASS | With YT-RS selected as the current system media session, a native Windows Play/Pause virtual-key press paused it at about 16s. The second press resumed decoded frames and advanced to 18.05s before stream recovery. |
| DESK-W03 · Tray, close-to-tray, restore and exit | PASS | Verified the Explorer notification-area icon. With **Minimize to system tray** selected, Close hid the main HWND and left the process alive. A tray-icon double-click restored it. The native tray Exit menu belonged to PID 7140, exited 0 and removed the icon. The first context-menu restore attempt from ordinary minimization did not restore the window. |
| DESK-W04 · Background playback while minimized | PASS | With background playback enabled, Windows reported the main HWND minimized throughout the sample. The last visible position was 220.80s. At Windows restore it was already 309.57s and continued decoding. The Windows media session reported Playing while minimized. |
| DESK-W05 · Fullscreen | PASS | The main HWND expanded from 1256×799 at `(52,52)` to 1920×1200 at `(0,0)`. Escape restored the original bounds and playback continued. |
| DESK-W06 · Picture-in-picture | PASS | A separate 480×270 window displayed changing decoded video frames. Closing that viewport left the same visible main HWND at the original bounds and playback advanced. |
| DESK-W07 · Audio-device switching | PASS | With two active render endpoints, switching from OS default to Realtek speakers moved PID 7140's active Core Audio stream and nonzero signal to the speakers. Restoring OS default moved it back. The playback position advanced during the switch. |
| DESK-W08 · Lock and unlock | FAIL | With background playback off and lock pause on, the first lock paused and its unlock resumed decoding. The app phase stayed Paused and Windows media status reported Stopped. A second lock let playback advance by about 11s. Expected each lock to pause and each unlock to restore a consistent playback state. See `WIN-DESKTOP-001`. |
| DESK-W09 · Sleep and resume | FAIL | Started from Playing with lock pause and keep-display-awake off. Kernel-Power recorded Modern Standby entry and exit. The player continued in Playing with decoded frames immediately after waking, with no manual Play input. Expected it to stay paused until explicit resume. See `WIN-DESKTOP-002`. |
| DESK-W10 · Desktop error notification | FAIL | In a fresh minimized fixture with app notifications enabled, a real unavailable public video produced a playback error. The approved retry had Windows notifications on and Do Not Disturb off. No YT-RS Playback Error banner appeared during the observation window, and the native Notification Center had no matching entry. Do Not Disturb was restored to On. See `WIN-DESKTOP-003`. |
| DESK-W11 · Startup registration and launch command | PASS | The app created the expected HKCU Run command for the portable test executable. Executing that command launched a new process whose main HWND was hidden, with a notification-area icon. Both test registry entries were absent after cleanup and the startup-launched process exited 0. |
| DESK-W12 · Automatic launch at a new Windows logon | NOT TESTED | The registered command was executed directly. A full Windows sign-out/sign-in cycle was outside this smoke. |
| DESK-W13 · Windows deep link | PASS | With the test-only handler registered, Windows shell activation of `yt-rs://video/jNQXAC9IVRw` navigated the original HWND and PID to the `Me at the zoo` Watch page. |
| DESK-W14 · Single instance | PASS | A second ordinary invocation exited 0 and the original PID 7140 and HWND handled the new URL. The original player changed titles and decoded frames at the new target. |

To reproduce DESK-W08, play a video with **Pause Video on Screen Lock** on and **Continue Audio When Minimized / Hidden** off. Lock, unlock, and lock again while decoding has resumed. Compare `WTS_LOCK` and `WTS_UNLOCK` timestamps with the app trace and media session. The first lock covered about 12s while the playback position advanced only from 376.85s to 377.43s. During the next lock the position advanced from about 383s to 394s while the app still labeled its phase Paused.

To reproduce DESK-W09 on this host, play a video with **Pause Video on Screen Lock** and **Keep Display Awake During Video Playback** off. Use Start → Power → Sleep and wake without pressing Play. Kernel-Power events 506 and 507 bracketed roughly 13s of Modern Standby. After wake the trace immediately reported Playing and continued decoding. The power observer received no legacy suspend/resume broadcast in this sample.

To reproduce DESK-W10, enable app desktop notifications and background-error notifications in a fresh portable store. Launch `yt-rs.exe --minimized --portable-dir <test-store> https://youtu.be/00000000000`, with Windows notifications on and Do Not Disturb off. The hidden process reported `playabilityStatus ERROR: This video is unavailable`. Expected a `yt-rs Playback Error` notification. The retry found zero matching visible notifications during the five-second follow-up, and a separate Win+N check verified that the native Notification Center had no matching entry. The cause remains unconfirmed.

Evidence includes [media controls](target/windows-desktop-smoke-91ded6002299/evidence/media-controls.log), [media key and metadata](target/windows-desktop-smoke-91ded6002299/evidence/media-key.log), [window transitions](target/windows-desktop-smoke-91ded6002299/evidence/window-transitions.log), [fullscreen](target/windows-desktop-smoke-91ded6002299/evidence/fullscreen.png), [PiP](target/windows-desktop-smoke-91ded6002299/evidence/pip-first.png), [tray exit](target/windows-desktop-smoke-91ded6002299/evidence/tray-clean-exit.log), [audio routing](target/windows-desktop-smoke-91ded6002299/evidence/audio-switch.log), [lock and playback positions](target/windows-desktop-smoke-91ded6002299/evidence/power-evidence.log), [standby events](target/windows-desktop-smoke-91ded6002299/evidence/sleep-standby-events.log), [deep-link dispatch](target/windows-desktop-smoke-91ded6002299/evidence/registration-and-deeplink.log), [autostart cleanup](target/windows-desktop-smoke-91ded6002299/evidence/autostart-exit.log), and [notification retry](target/windows-desktop-smoke-91ded6002299/evidence/notifications-dnd-off-retry.log).

**VERDICT: FAIL** for the desktop integration smoke.

## Windows desktop power corrective reverification (2026-12-18)

Windows x64 build `26300.10253`. Tested Git base `0f96c42ec1e35b4886021ecfd82e4eda0f6e7b31` with the two desktop power fixes already present in the working tree. The 79 build inputs matched SHA-256 fingerprint `a19ccc1137807102685a584d4e73901ac0a24617880338ea827713d9fb603c66` before and after testing. No implementation source changed.

The first `cargo build --release --locked` returned a cached pre-test binary. A second locked release invocation with the project's `YT_BUILD_COMMIT` input set to the actual Git base forced compilation and exited 0 in 190.95s. The [fresh Windows EXE](dist/windows-desktop-power-0f96c42ec1e3/yt-rs.exe) is 17,410,560 bytes, SHA-256 `db85132c3f1d18085ca4e513211975c95e6525d6b839f9ecf8856f19b6b44ee5`, and matches the fresh Cargo output. Its timestamp follows the compile start. The staged EXE includes the new Modern Standby registration symbol and ran with the pinned libmpv DLL. The Windows build emitted one `unused_unsafe` warning at `src/platform/win_shell.rs:1702`. Both focused Windows tests passed with 177 unrelated cases filtered out.

| Case | Outcome | Expected and observed |
| --- | --- | --- |
| `WIN-DESKTOP-001` · First lock while playing | PASS | WTS recorded a 15.955s lock. The surrounding playback samples were 167.35s and 167.83s. Windows media reported Paused in 38 sampled points during the lock window. After unlock the app phase and SMTC both reported Playing and decoded frames advanced. |
| `WIN-DESKTOP-001` · Second consecutive lock while playing | PASS | WTS recorded an 8.774s lock. The surrounding samples were 176.58s and 177.38s. Windows media reported Paused in 20 sampled points during the lock window. After unlock the app phase and SMTC returned to Playing and decoding advanced to 179.33s at 59.9 fps. |
| `WIN-DESKTOP-001` · Lock while manually paused | PASS | After pressing the app Pause button, WTS recorded an 11.841s lock. The visible time stayed `03:23 / 10:35` and the trace held 202.70s. After unlock the app phase and SMTC remained Paused and rendering stayed at 0 fps. |
| `WIN-DESKTOP-002` · Modern Standby and explicit resume | PASS | Kernel-Power 506 and 507 confirmed 16.335s in Modern Standby. After wake the app and SMTC stayed Paused at 258.18s, with `04:18 / 10:35` unchanged across two visible reads four seconds apart. It held for about 20.7s after wake until the test pressed Play. The app and SMTC returned to Playing and decoded playback reached 262.52s at 59.9 fps. |

The user approved and performed the real lock and Sleep/wake cycles. The signed-out portable test used `aqz-KE-bpKQ`, with lock pause On and background playback Off for the lock cases. Before standby, lock pause and keep-display-awake were confirmed Off and playback was active. The app and both observers closed after testing. The additional §7 background-playback variant and second standby cycle were outside the requested checks.

Evidence includes the [first and second lock cycles](target/windows-desktop-power-0f96c42ec1e3/evidence/manual-pause-readiness.log), [manual pause preservation](target/windows-desktop-power-0f96c42ec1e3/evidence/manual-pause-and-sleep-readiness.log), [standby and explicit Play](target/windows-desktop-power-0f96c42ec1e3/evidence/modern-standby-result.log), [WTS and decoded playback trace](target/windows-desktop-power-0f96c42ec1e3/evidence/power-evidence.log), [native Windows media samples](target/windows-desktop-power-0f96c42ec1e3/evidence/media-timeline.log), [release build](target/windows-desktop-power-0f96c42ec1e3/fresh-build.log), and [focused tests](target/windows-desktop-power-0f96c42ec1e3/focused-tests.log).

**VERDICT: PASS** for the requested Windows power regressions.

## WIN-DESKTOP-003 Windows notification reverification (2026-12-18)

Windows x64 build `26300.10253`. The fresh `cargo build --release --locked` exited 0 in 333.20s with zero warnings. It compiled Git base `83e012d58af696397188e2c3a1f458328de8fb2a` plus the existing notification corrective edits. The [staged release](dist/windows-desktop-notify-83e012d58af6/yt-rs.exe) is 17,419,264 bytes and matches the fresh Cargo output at SHA-256 `13f73ecd44035fc4b152b3ab646a28965be8112ca0b33414f27137ad59218f4d`. Both test instances identified the fresh Windows MSVC release. The three focused notification tests passed, with 179 unrelated tests filtered out.

The native Notification Center had zero matching entries at baseline. Windows notifications were On and Do Not Disturb was turned Off for both runs. Each run used a separate signed-out portable store, `Background Playback Errors` enabled, and the same `--minimized https://youtu.be/00000000000` trigger. Both instances saved their expected app-notification preference and logged `This video is unavailable` while their main HWND was hidden. The disabled run went first to keep its result separate from any test notification the enabled run might leave in history.

| Check | Status | Expected and observed |
| --- | --- | --- |
| Enabled notifications · live banner | FAIL | Expected `yt-rs Playback Error`. The unavailable-video error was logged while the main window was hidden. The observer found no matching native banner during startup or the ten-second observation after the error. |
| Enabled notifications · retained entry | FAIL | Expected the error in Notification Center. Win+N opened the native center after the observation window and returned zero matching entries. |
| Disabled notifications · suppression | BLOCKED | The same hidden error produced no banner and zero Notification Center entries. Since the enabled comparison also produced no notification, this run could not establish whether disabling the preference suppressed delivery. |

The expected portable Start Menu `yt-rs.lnk` was absent before and after both runs, although the Programs directory existed. No installer shortcut was present. This is a confirmed observation, and the delivery failure's cause remains unconfirmed. Both isolated processes closed. Verified the original Windows settings afterward, with notifications On and Do Not Disturb On.

Evidence includes the [native observation and restoration log](target/windows-desktop-notify-83e012d58af6/evidence/windows-notification-test.log), [fixture and shortcut checks](target/windows-desktop-notify-83e012d58af6/evidence/fixture-verification.log), [fresh build log](target/windows-desktop-notify-83e012d58af6/build.log), and [focused test log](target/windows-desktop-notify-83e012d58af6/focused-tests.log).

**VERDICT: FAIL** for WIN-DESKTOP-003 Windows delivery.


## WIN-FP1-001 and WIN-FP1-005 Windows reverification (2026-12-19)

Windows 11 x64 26H2 build `26300.10253`, Rust and Cargo `1.100.1`, MSVC target. The test build used Git base `3656ade5e5ba5224156b2ed2a9e4edd5c0b20692` plus the existing working-tree corrective changes described as `120a19e` and `dfd3d5f` in the cloud handoff. The 79 tracked build inputs fingerprint was `c37b6cd1ad1182ad1beef0559d8b2b96eac7c86c6b998915a06014f71bb2494d`.

Fresh `cargo build --release --locked` exited 0 in 207.33s with zero warnings. The [staged Windows release](dist/windows-fp1-reverify-3656ade5e5ba/yt-rs.exe) matches `target/release/yt-rs.exe` at SHA-256 `69f9e43842ec6fdef41342360ef771913484bb369fb8705c80613f629d2fc38e`. The 17,420,288-byte output was written at `02:27:17.7679353Z` after the `02:23:51.901503Z` start. The staged DLL matches the libmpv pin. Formatting, Clippy with warnings denied, and all six focused Windows unit tests passed. The focused run filtered 182 unrelated tests. [Build log](target/windows-fp1-reverify-3656ade5e5ba/build.log) · [Clippy log](target/windows-fp1-reverify-3656ade5e5ba/clippy.log) · [Focused unit tests](target/windows-fp1-reverify-3656ade5e5ba/focused-tests.log)

Each run used a separate signed-out portable store. The test runner reused the existing benchmark seek, pause and resume actions and collected elapsed time, decoded-frame dimensions, rendered frame progression, playback phase, and final position. It checked persisted history and queue state where applicable. The relay forwarded TLS without inspecting it and interrupted only the test process's media tunnels. A benchmark settlement or clean exit alone did not qualify as a pass. [Test runner](target/windows-fp1-reverify-3656ade5e5ba/run-fp1.py)

### WIN-FP1-005 · Genuine EOF and its recovery guard

| Case | Status | Expected and observed |
| --- | --- | --- |
| Public near-end EOF, runs 1–3 | PASS | Opened `5C_HPTJg5ek?t=141s` with a seeded incomplete history row. All three advanced with decoded video from about 141s and held Ended at 148.55s of 148.58s. Each stored `completed=1` and had zero recovery schedules. [Run 1](target/windows-fp1-reverify-3656ade5e5ba/public-near-end-1/trace.log) · [Run 2](target/windows-fp1-reverify-3656ade5e5ba/public-near-end-2/trace.log) · [Run 3](target/windows-fp1-reverify-3656ade5e5ba/public-near-end-3/trace.log) |
| Private near-end control | PASS | The same link advanced with decoded video to 148.31s, then stayed Ended at 148.59s with zero recovery schedules and no history row. [Trace](target/windows-fp1-reverify-3656ade5e5ba/private-near-end/trace.log) · [Store check](target/windows-fp1-reverify-3656ade5e5ba/private-near-end/result.json) |
| Seek into the final second during playback | PASS | Sought to 148.25s while Playing at 143.04s. The app ended at 148.59s, saved completion and scheduled zero recoveries. The first timing trial issued its seek after natural EOF, so the decisive run moved that action from 10s to 5s after launch. [Before-EOF trace](target/windows-fp1-reverify-3656ade5e5ba/tail-seek-before-eof/trace.log) · [Timing trial](target/windows-fp1-reverify-3656ade5e5ba/tail-seek-eof/trace.log) |
| Ordinary EOF | PASS | `jNQXAC9IVRw` rendered through 18.67s and stayed Ended at 18.94s of 18.93s. History was complete and there were zero recovery schedules. [Trace](target/windows-fp1-reverify-3656ade5e5ba/ordinary-eof/trace.log) · [Store check](target/windows-fp1-reverify-3656ade5e5ba/ordinary-eof/result.json) |
| Genuine EOF advances the queue | PASS | With `aqz-KE-bpKQ` at queue index 0, `jNQXAC9IVRw` rendered through 18.33s of 18.93s and history recorded it complete at 18.87s. With no input, the next title opened, decoded frames from 14.13s through 29.13s, and closed at 30.03s with queue index 0 active. Zero recovery schedules. [Trace](target/windows-fp1-reverify-3656ade5e5ba/queued-eof/trace.log) · [Store check](target/windows-fp1-reverify-3656ade5e5ba/queued-eof/result.json) |
| Ordinary forward and backward seeking | PASS | At 720p, Playing samples advanced 76.02 to 83.02s after seeking to 75s and 36.05 to 44.05s after seeking back to 35s. Final position was 44.90s and there were zero recovery schedules. [Trace](target/windows-fp1-reverify-3656ade5e5ba/ordinary-seeks/trace.log) |
| Interrupted mid-file playback is eligible for recovery | PASS | The first two 440s outage runs scheduled recovery with the mid-file target preserved, resumed rendering after restoration, and remained incomplete in history. The separate WIN-FP1-001 cases below record the outage recovery failures. [Run 1](target/windows-fp1-reverify-3656ade5e5ba/fast-playing-1/trace.log) · [Run 2](target/windows-fp1-reverify-3656ade5e5ba/fast-playing-2/trace.log) |


### WIN-FP1-001 · CDN outage recovery

To reproduce, open `aqz-KE-bpKQ?t=15s` at 1080p with the process-local relay. While the stream is rendering, close active media tunnels and reject new ones at approximately 19s. Restore service at 32s. Issue a seek to 440s at test time 20s. For the repeated-seek case add a seek to 200s at 25s. For paused cases pause at 18s. The stalled mode holds incoming media tunnel attempts for nine seconds during the cutoff. The two intermittent scenarios were each run three times with fresh stores. Each of those six runs had three active media tunnels closed and normal decoded playback before the fault.

| Case | Status | Expected and observed |
| --- | --- | --- |
| Fast refusal while Playing, run 1 | PASS | Expected recovery at 440s and continued decoding. The relay reopened at 32.09s and accepted five new media tunnels. Playing samples progressed 440.93 to 455.02s, final position 455.37s. [Trace](target/windows-fp1-reverify-3656ade5e5ba/fast-playing-1/trace.log) · [Relay and store](target/windows-fp1-reverify-3656ade5e5ba/fast-playing-1/result.json) |
| Fast refusal while Playing, run 2 | PASS | The relay reopened at 32.15s and accepted five media tunnels. Playing samples progressed 440.77 to 455.80s, final position 455.95s. [Trace](target/windows-fp1-reverify-3656ade5e5ba/fast-playing-2/trace.log) · [Relay and store](target/windows-fp1-reverify-3656ade5e5ba/fast-playing-2/result.json) |
| Fast refusal while Playing, run 3 | FAIL | Logged a terminal stream interruption at 23.94s before restoration at 32.17s. Final Error at 59.08s, zero frames rendering and no new media tunnel after restoration. [Trace](target/windows-fp1-reverify-3656ade5e5ba/fast-playing-3/trace.log) · [Relay and store](target/windows-fp1-reverify-3656ade5e5ba/fast-playing-3/result.json) |
| Repeated seek, run 1 | FAIL | Expected decoded playback near the newer 200s target. Reported reaching it, then logged a terminal error at 28.99s before restoration at 32.19s. Final Error at 59.08s with no resumed rendering. [Trace](target/windows-fp1-reverify-3656ade5e5ba/repeated-1/trace.log) · [Relay and store](target/windows-fp1-reverify-3656ade5e5ba/repeated-1/result.json) |
| Repeated seek, run 2 | FAIL | Reported reaching 200s, then logged a terminal error at 27.12s before restoration at 32.32s. Final Error at 62.18s with no resumed rendering. [Trace](target/windows-fp1-reverify-3656ade5e5ba/repeated-2/trace.log) · [Relay and store](target/windows-fp1-reverify-3656ade5e5ba/repeated-2/result.json) |
| Repeated seek, run 3 | FAIL | Reported reaching 200s, then logged a terminal error at 27.03s before restoration at 32.16s. Final Error at 62.18s with no resumed rendering. [Trace](target/windows-fp1-reverify-3656ade5e5ba/repeated-3/trace.log) · [Relay and store](target/windows-fp1-reverify-3656ade5e5ba/repeated-3/result.json) |
| Fast refusal while Paused, run 1 | FAIL | Expected Paused at 440s. Recovery reported `paused=true` and briefly reached 440s. Error was logged at 25.78s while the relay was still down, and the final position was 59.08s with zero rendering. [Trace](target/windows-fp1-reverify-3656ade5e5ba/fast-paused/trace.log) · [Relay and store](target/windows-fp1-reverify-3656ade5e5ba/fast-paused/result.json) |
| Fast refusal while Paused, run 2 | FAIL | Again retained `paused=true` in recovery and briefly reached 440s. Error at 28.71s before restoration at 32.17s, final 62.18s with zero rendering. [Trace](target/windows-fp1-reverify-3656ade5e5ba/fast-paused-2/trace.log) · [Relay and store](target/windows-fp1-reverify-3656ade5e5ba/fast-paused-2/result.json) |
| Fast refusal while Paused, run 3 | FAIL | Again retained `paused=true` in recovery and briefly reached 440s. Error at 25.00s before restoration at 32.17s, final 62.18s with zero rendering. [Trace](target/windows-fp1-reverify-3656ade5e5ba/fast-paused-3/trace.log) · [Relay and store](target/windows-fp1-reverify-3656ade5e5ba/fast-paused-3/result.json) |
| Held connection while Playing | PASS | The relay held two media attempts and accepted four after reopening. Playing samples advanced from 440.05s to 453.80s after recovery, and close reported 454.32s. [Trace](target/windows-fp1-reverify-3656ade5e5ba/stalled-playing/trace.log) · [Relay and store](target/windows-fp1-reverify-3656ade5e5ba/stalled-playing/result.json) |
| Held connection while Paused, run 1 · playback and pause intent | PASS | The relay held two media attempts and accepted three after reopening. The app held at 440.00s until explicit Resume at 50s. Rendered playback then advanced through 452.02s. [Trace](target/windows-fp1-reverify-3656ade5e5ba/stalled-paused/trace.log) · [Relay and store](target/windows-fp1-reverify-3656ade5e5ba/stalled-paused/result.json) |
| Held connection while Paused, run 1 · playback phase after Resume | FAIL | Expected the reported phase to become Playing when decoding resumed. All subsequent samples reported Paused even as frames rendered and the timeline advanced from 441.02s to 452.02s. This confirms a phase discrepancy in the diagnostics. The visible play/pause control was not checked. [Trace](target/windows-fp1-reverify-3656ade5e5ba/stalled-paused/trace.log) |
| Held connection while Paused, run 2 · playback and pause intent | PASS | Again held 440.00s until explicit Resume at 50s. Decoded playback advanced through 451.83s. The relay held two media attempts and accepted three after reopening. [Trace](target/windows-fp1-reverify-3656ade5e5ba/stalled-paused-2/trace.log) · [Relay and store](target/windows-fp1-reverify-3656ade5e5ba/stalled-paused-2/result.json) |
| Held connection while Paused, run 2 · playback phase after Resume | FAIL | Confirmed the same mismatch. All post-resume samples reported Paused while the timeline advanced 440.83 to 451.83s and frames rendered. [Trace](target/windows-fp1-reverify-3656ade5e5ba/stalled-paused-2/trace.log) |

Every fast-refusal run logged the corrected transport reason `resolved stream URL unreachable on CDN probe (connection failed)`. The seven failures logged a terminal error before the 13-second outage ended. None reopened a media tunnel after restoration. The application logged a pre-outage HTTP 403 in some runs. The second and third repeated-seek failures reproduced without any such pre-outage recovery. The native traces establish the timing and symptom. The cause of the terminal failure with the corrected reason is unconfirmed. [Consolidated playback, relay and persistence evidence](target/windows-fp1-reverify-3656ade5e5ba/summary.log)

All test instances exited and all relays stopped. The staged hash and 79-input fingerprint stayed unchanged. Only the requested tests ran in the native app.

| Issue | Verdict |
| --- | --- |
| WIN-FP1-001 | **FAIL.** Fast refusal recovered in 2/3 playing runs, 0/3 repeated-seek runs and 0/3 paused runs. Held connections recovered on both playback paths. |
| WIN-FP1-005 | **PASS.** Genuine EOF finished without recovery, history completion and queue advancement worked, and a mid-file interruption could still recover with its seek target intact. |
| WIN-FP1-007 | **FAIL.** Two held-connection runs resumed decoded playback after explicit Resume while diagnostics remained Paused. |

**VERDICT: FAIL** for the combined reverification. FP1 remains incomplete.

## Manual Wi-Fi reverification (2026-12-19)

The user manually disconnected and reconnected Wi-Fi during Windows playback testing and reported the following results.

| Check | Manual result |
| --- | --- |
| Network recovery | **PASS** |
| Multiple seeks | **PASS** |
| Paused recovery | **PASS** |
| Video completion and queue advancement | **PASS** |

**VERDICT: PASS** for all four user-performed checks. The controlled CDN relay outcomes above still apply to CDN-only interruption and the diagnostic playback-phase check.

## User manual finding — 4K resolution and memory (2026-12-19)

The user reported that 4K playback maintained its resolution during manual testing, with
approximately 500 MB of RAM usage. This is consistent with the recorded 4K SDR benchmark
window (`469.5 / 491.0 MiB` mean/peak working set in
[BENCHMARKS.md](BENCHMARKS.md#windows-60-second-av1-and-vsync-comparison-2026-12-19)).
The agent's intermittent HTTP 403 fallback on 4K startup remains a known issue and is
outside the FP4.1 phase. No visual claim is made from this finding; FP4.1-W01..W04 remain
pending on a freshly compiled EXE.


## FP4.1 Windows visual runtime verification

Windows 11 26H2 x64 build 26300.10253. `git pull --ff-only` reported already up to date at `7f191122def1dc38762400f8d70e232c537e018e`. The existing FP4.1 patch was still in the working tree, so the tested build includes it. The 79 build inputs fingerprint was `1fc5087697dd32c12f14bac0a5e7c239ffe1a934c865b014191f53248831a215`.

Fresh `cargo build --release --locked` exited 0 after 277.97s with no warnings. The [Windows EXE](dist/windows-fp41-7f19112/yt-rs.exe) is 17,423,872 bytes with SHA-256 `5f8ec0b44d987e8eefe6b4b50f46f760c71d3a2f49d4d1855cea5cf440f17473`. It matches the newly written Cargo output and uses the pinned libmpv DLL. [Build log](target/windows-fp41-7f19112/build.log)

### Automated Windows runs with visual review

Fresh signed-out portable profiles were used. Recordings captured only the candidate window. Frame times are read from the accompanying CSV. The contact sheets show representative frames from those recordings, and trace positions and frame progression corroborate the visible results. The two relay modes only interrupted the test player's media connections. They did not switch off Windows Wi-Fi.

| Case | Status | Expected and observed |
| --- | --- | --- |
| 1. Normal startup | **FAIL** | Expected loading art followed by moving video. Big Buck Bunny at 1080p showed the thumbnail through about 28s, then a black player fixed at 00:13 to close at 37.39s. A no-timestamp 720p run and the short queue fixture did start. Timestamped 1080p and 4K launches displayed `mpv loadfile: invalid parameter` and did not start. [Black-start images](target/windows-fp41-7f19112/startup/timeline.png) and [timestamped launch images](target/windows-fp41-7f19112/seek-visual/invalid-load.png) |
| 2. Forward, backward and rapid seeking | **FAIL** | The spaced 720p seeks landed near 155s and 55s and showed motion after each, with the old frame visible while waiting and no first-frame flash observed. Later playback buffered at 59s until close. In the rapid 320s then 200s run, the viewport retained its prior frame and the clock stayed at 200s with zero rendering for the final 11.6s. Expected moving video at the latest target. [Spaced seeks](target/windows-fp41-7f19112/seeks-spaced/spaced.png) and [rapid-seek freeze](target/windows-fp41-7f19112/plain-seek/seeking.png) |
| 3a. Playing, seek through held connections | **PASS** | The recorded last frame remained visible through the 13s relay interruption and until the new position was ready. After restoration it moved at 440s and closed at 442.90s. No black screen or first-frame flash was observed. [Frames](target/windows-fp41-7f19112/plain-playing/outage.png) and [relay counts](target/windows-fp41-7f19112/plain-playing/result.json) |
| 3b. Playing, seek through fast refusal | **FAIL** | The recording initially retained the pre-seek image, then jumped to a different frozen image with the clock at 00:59. After three recovery attempts and media service restoration it stayed in Recovering at 59.08s with zero rendering at close. Expected 440s and decoded progression. No successful reload was established. [Frames](target/windows-fp41-7f19112/reload-visual/reload.png), [trace](target/windows-fp41-7f19112/reload-visual/trace.log) and [relay counts](target/windows-fp41-7f19112/reload-visual/result.json) |
| 4. Paused recovery and explicit Resume, held connections | **PASS** | The paused image held through the interruption and the player remained paused near 440s. After explicit Resume at test time 58s, the video moved and reached 451.00s. No black screen or first-frame flash was observed. This sample did not exercise a successful stream reload. [Frames](target/windows-fp41-7f19112/plain-paused/paused.png) and [trace](target/windows-fp41-7f19112/plain-paused/trace.log) |
| 5. Automatic queue transition and saved resume | **FAIL** | The short clip completed, queue index 0 activated automatically, and loading showed only the new thumbnail. The first visible successor frames advanced near the seeded 96s resume position. Around player time 99s the viewport returned to the loading thumbnail with `mpv loadfile: invalid parameter`; the clock continued while video rendering stayed at zero. Expected the queued video to remain visible and moving. [Frames](target/windows-fp41-7f19112/queue-confirm/saved-resume.png), [trace](target/windows-fp41-7f19112/queue-confirm/trace.log) and [store check](target/windows-fp41-7f19112/queue-confirm/result.json) |
| 6. Short 4K60 AV1 check | **FAIL** | The timestamped 4K60 launch hit the libmpv error. The no-timestamp run decoded 3840x2160 AV1 at a 59.9 FPS source cadence with `d3d11va-copy`, kept the 4K resolution, and showed changing images. It repeatedly buffered, recorded seven rebuffers totaling 12.2s, and closed at 11.29s. Expected continuous short playback. This sample does not isolate presentation changes from upstream throughput. [Frames](target/windows-fp41-7f19112/4k-plain/playback.png) and [trace](target/windows-fp41-7f19112/4k-plain/trace.log) |

**Confirmed command failure.** A test-only call to the exact pinned libmpv DLL with a local fixture returned `0 (success)` for the existing load command without a start position. The FP4.1 command form with `start=35.000` returned `-4 (invalid parameter)`. This confirms the invalid command independently of the network. A separate real-video run of the prior EXE hit `next: error sending request`, so that control did not establish a live startup timing comparison. [DLL command check](target/windows-fp41-7f19112/libmpv-command-check.log) and [prior EXE trace](target/windows-fp41-7f19112/startup-control/trace.log)

The earlier user observation about 4K and approximately 500 MB RAM remains above in its original manual record.

### User-manual verification on the FP4.1 EXE

| Check | Status | Result |
| --- | --- | --- |
| Physical Wi-Fi disconnect, seek and reconnect while playing | **UNTESTED** | No user-performed result was available for this EXE. |
| Physical Wi-Fi disconnect and seek while paused, then Resume | **UNTESTED** | No user-performed result was available for this EXE. |

For manual reproduction, launch the staged EXE and open Big Buck Bunny from the beginning at 720p. Start playback before toggling Wi-Fi. Seek to 7:20 while disconnected, reconnect, and watch the current image and timestamp until video is visibly moving. Repeat while paused and use explicit Resume only after reconnecting. For the start-position failure, open the same video with `?t=35s`. For the queue failure, first save Big Buck Bunny's resume position around 1:36, queue it after a short clip, and watch through EOF and the successor's first 20 seconds. A resolution and codec read in Stats for Nerds can distinguish a stable 4K60 result from an upstream downgrade or a buffered frame.

Four focused Windows unit tests passed with 188 unrelated cases filtered out. Formatting and Clippy with warnings denied passed. [Focused test log](target/windows-fp41-7f19112/focused-tests.log) and [gate exit codes](target/windows-fp41-7f19112/gates.log)

**VERDICT: FAIL** for FP4.1 Windows visual acceptance.


## FP4.1 corrective Windows results

The fast-forward pull reported current at `14e1021dec79ff4b8aed31c35c6cab64ba8e0d03`. The command correction was present as an existing working-tree edit in `src/mpv/player.rs`. The 79 tracked build inputs fingerprint was `954f0a14bfffa45794ae2ff2119ae8087db63daae4b33d6409bf44e2e0bc5203`. Windows x64 26H2 build 26300.10253.

Fresh `cargo build --release --locked` exited 0 in 348.53s without warnings. [Staged EXE](dist/windows-fp41-corrective-14e1021/yt-rs.exe), 17,424,384 bytes, SHA-256 `eba27e8649d010c2b601a4f951e58290ad958523ded53b1609b73ca0ebcb5ef2`. The staged executable matched the new Cargo output and the staged libmpv DLL matched the pin. [Build log](target/windows-fp41-corrective-14e1021/build.log)

Tests ran in the requested order using isolated portable stores and native window recordings. Contact sheets show representative frames with measured wall times from the recordings. The playback trace corroborates actual frame progression and timestamps. No physical Wi-Fi setting was changed.

| Order | Case | Status | Evidence |
| --- | --- | --- | --- |
| 1 | Corrected command and local fixture | **PASS** | The pinned DLL accepted the corrected command and reported 35.000s of 45.000s. No-start playback reported 0.000s. The previous command reproduced `-4 (invalid parameter)` as a negative control. [DLL log](target/windows-fp41-corrective-14e1021/libmpv-check.log) |
| 2 | YouTube launch at 35s | **PASS** | Loading art gave way to the correct 00:35 scene. Hardware-decoded 1080p60 AV1 advanced to 53.88s. No invalid-parameter error. [Visual evidence](target/windows-fp41-corrective-14e1021/timestamp/gate.png) and [trace](target/windows-fp41-corrective-14e1021/timestamp/trace.log) |
| 3 | Normal 1080p60 startup | **PASS** | The thumbnail gave way to the opening from 00:00, and frame motion advanced for about eight seconds. A subsequent HTTP 403 triggered recovery. After brief additional motion, the viewport froze and the trace ended in Recovering at 8.33s. Startup itself passed. Continuous playback after the upstream error failed. [Visual evidence](target/windows-fp41-corrective-14e1021/startup/visual.png) and [trace](target/windows-fp41-corrective-14e1021/startup/trace.log) |
| 4a | Spaced forward and backward seeks | **PASS** | The spaced seeks reached 155.00s and 55.03s and rendered moving scenes from each. No first-frame flash observed in the reviewed frames. [Visual evidence](target/windows-fp41-corrective-14e1021/seeks/visual.png) and [trace](target/windows-fp41-corrective-14e1021/seeks/trace.log) |
| 4b | Rapid forward and backward seeks | **FAIL** | After playback buffered at 59s, the test sought to 320s and then to 200s about 0.4s later. The prior image stayed frozen with the clock at 03:20 for the final 19.6s, and decoded playback never resumed in that window. [Visual evidence](target/windows-fp41-corrective-14e1021/seeks/visual.png) |
| 5 | Automatic queue advancement with saved resume | **FAIL** | The short clip completed and activated the queued successor automatically. During HTTP 403 recovery, the successor was black and showed its full duration of 10:35. It later displayed moving video near the saved 96s, buffered, and returned to the loading thumbnail. The previous invalid-parameter error did not recur. [Visual evidence](target/windows-fp41-corrective-14e1021/queue/reentry.png), [trace](target/windows-fp41-corrective-14e1021/queue/trace.log) and [queue and resume data](target/windows-fp41-corrective-14e1021/queue/result.json) |
| 6a | Network recovery and first-frame retention | **PASS** | The 13s fast-refusal relay closed five live media tunnels and refused 219 connection attempts. During recovery the window retained a valid frame, then changed to the 440s scene when the hold released with `restart_seen=true`. Playback advanced to 442.25s. No first-frame flash or black frame observed in the reviewed transition. The clock briefly showed 00:00 while the prior frame was held. [Visual evidence](target/windows-fp41-corrective-14e1021/network-reload/visual.png), [trace](target/windows-fp41-corrective-14e1021/network-reload/trace.log) and [relay](target/windows-fp41-corrective-14e1021/network-reload/result.json) |
| 6b | Supplemental paused interruption | **UNTESTED** | The watch-details request failed before any video played, so there was no valid paused starting frame. [Trace](target/windows-fp41-corrective-14e1021/network-paused/trace.log) |
| 7 | Stable 4K60 AV1 | **FAIL** | The 4K SDR native-HTTPS attempt stayed on Loading at 00:00 without a first frame. The alternate HDR run displayed hardware-decoded 3840x2160 P010 AV1 with a 59.9 FPS source cadence, but buffering occupied 22.6s across three events and media position reached only 2.72s. The network estimator was near 1.7 Mbps late in the run. This verifies decoding and shows unstable delivery under the observed conditions. [SDR visual evidence](target/windows-fp41-corrective-14e1021/4k-native/visual.png), [HDR visual evidence](target/windows-fp41-corrective-14e1021/4k-hdr/visual.png) and [HDR trace](target/windows-fp41-corrective-14e1021/4k-hdr/trace.log) |

### Manual checks still needed

- Play Big Buck Bunny, allow the buffer to settle, then seek quickly to 05:20 and back to 03:20. Confirm the second target begins moving. The automated rapid pair was issued while buffering.
- Queue Big Buck Bunny with a saved resume around 01:36 after a short clip. Watch the image and timestamp through EOF, the first queued frame, and at least the next 20 seconds. The automated successor went black and jumped to its duration before briefly returning to the correct timestamp.
- To cover actual Wi-Fi and pause intent, start moving 720p video, pause, disconnect Wi-Fi, seek to 07:20, reconnect, and explicitly Resume. The paused relay run never obtained a playable starting frame.
- Repeat the 4K HDR clip on a connection that can sustain the stream. Confirm the 2160p60 AV1 selection and steady movement in Stats for Nerds. In 1080p60, check that playback continues after any recovery instead of staying on a retained frame.

No new user-manual outcomes were reported for this executable.

Windows formatting and all three focused loadfile tests passed. [Focused test log](target/windows-fp41-corrective-14e1021/focused-tests.log)

**VERDICT: FAIL** for the full visual runtime pass. The local and timestamped loadfile gates both passed and the original invalid-parameter error did not recur in the corrected application runs.


## User manual verification round (2026-12-20)

The user reported the following outcomes from manual Windows testing. They are recorded separately from agent results and no visual or runtime claim is made from them.

| Check | Manual result |
| --- | --- |
| Queue transition | **PASS** |
| 4K60 | **PASS**, with buffering during poor connectivity |
| Rapid seeking | **FAIL**, approximately 4/10 attempts freeze |
| Auto quality adaptation | **PARTIAL PASS** |
| Seek bar temporarily resets during buffering | Observed |
| Quality switching causes a noticeable temporary freeze | Observed |
| Unavailable resolution fallback | **FAIL** |

Only the last issue (unavailable resolution fallback — a previously selected 2160p quality preventing another video whose maximum is 1080p from playing) is addressed by the FP4.2 fix in this phase. All other findings are preserved for subsequent phases. Windows runtime verification of the FP4.2 fix remains pending until the local agent compiles and tests the corrected EXE.


## FP4.2 Windows runtime verification

Windows 11 26H2 x64 build 26300.10253. The tested checkout was Git base `6e2cad193ca3d263f9ec3e3cce7138587d7059f6` plus the existing FP4.2 edits in the working tree. The 79 tracked build inputs fingerprint was `31b7b7a8f42534e208c81ede819ac84c722e5667c4e1ad680c00f58ea88b9f95`. Fresh `cargo build --release --locked` exited 0 after 230.34s with zero warnings. The [tested Windows EXE](dist/windows-fp42-6e2cad1/yt-rs.exe) is 17,427,456 bytes at SHA-256 `52bb0ffc79213340cefd0bcd02a4a365c54e6345619c9c794ae976d05df0556a`. Its bytes match the new Cargo output and it ran with the pinned libmpv DLL. [Build log](target/windows-fp42-6e2cad1/build.log)

The isolated signed-out test profiles used `aqz-KE-bpKQ` and the 4K Rick Astley remaster `dQw4w9WgXcQ` as 4K sources. The alternate Big Buck Bunny upload `YE7VzlLtp-4` advertises no tiers above 1080p and has 24 FPS at 1080p. Both the public format listing and the app's Quality menu confirmed the available tiers. The test captured the native app window and compared labels and descriptions with decoded dimensions, visible motion and persisted preference. The selector was exercised through the native menu and the existing benchmark action. An unavailable option is omitted from the menu, so the strict test used the same in-video selection action through the benchmark hook. [Fixture format evidence](target/windows-fp42-6e2cad1/fixture-modes.json)

| Case | Result | Runtime evidence |
| --- | --- | --- |
| 1. Select 2160p on a 4K-capable video | **PASS** | The 4K source first played at 1280x720. The benchmark switch selected 2160p and the native Playback > Quality menu's 2160p item was then invoked. Following the native selection reload, the video rendered at 3840x2160 and about 60 FPS and progressed through 1:30. [Frames and Stats](target/windows-fp42-6e2cad1/direct/after-menu-selection.png), [trace](target/windows-fp42-6e2cad1/direct/trace.log) |
| 2. Open a video with maximum 1080p | **PASS** | The successor opened at 1920x1080 AV1 at 24 FPS. Playback progressed without a manual change. The app displayed `2160p unavailable on this video; playing 1080p` and the menu showed 1080p as the current setting and highest available entry. [Notice and Stats](target/windows-fp42-6e2cad1/direct/direct-fallback.png), [Quality menu](target/windows-fp42-6e2cad1/direct/fallback-variants.png) |
| 3. Open the next 4K video | **PASS** | The 4K remaster immediately decoded at 3840x2160, 25 FPS, restoring the 2160p preference automatically. Playback advanced to 36.44s and there was no fallback notice. The menu showed 2160p and the profile still stored `manual:2160p`. [Menu and moving video](target/windows-fp42-6e2cad1/direct/restored-4k.png), [profile and trace outcome](target/windows-fp42-6e2cad1/direct/result.json) |
| 4. Missing frame-rate variant | **PASS** | Starting with stored 1080p60, opening the 1080p24 fixture played at 1920x1080 at 24 FPS and showed `1080p60 unavailable on this video; playing 1080p`. On the next capable video, 1080p60 resumed and advanced to 36.23s. [24 FPS fallback](target/windows-fp42-6e2cad1/fps/fallback-24fps.png), [60 FPS restoration](target/windows-fp42-6e2cad1/fps/restored-60fps.png), [trace](target/windows-fp42-6e2cad1/fps/trace.log) |
| 5a. Automatic queue fallback | **PASS** | The short starter reached genuine completion. Without interaction the 1080p successor decoded at 1920x1080, showed the fallback notice and advanced to 51.58s. The profile still stored 2160p. [Frames](target/windows-fp42-6e2cad1/queue/queue-fallback.png), [queue state](target/windows-fp42-6e2cad1/queue/result.json) |
| 5b. Automatic playlist fallback | **PASS** | Invoked the seeded local playlist's Play Playlist button. Item 1 completed and item 2 automatically started at 1920x1080. The fallback notice and Quality 1080p were visible. Playback reached 53.71s and the stored preference remained 2160p. [Playlist invocation](target/windows-fp42-6e2cad1/playlist/play.log), [successor](target/windows-fp42-6e2cad1/playlist/fallback.png), [playlist queue state](target/windows-fp42-6e2cad1/playlist/result.json) |
| 6. Explicit unavailable request preserves playback and notice | **PASS** | While the 1080p fallback was playing at 27.96s, requested 4320p120. 1920x1080 at 24 FPS kept moving and reached 44.96s before navigation. The app displayed `requested 4320p@120fps is unavailable for this video`. [Accessible notice and decoded size](target/windows-fp42-6e2cad1/direct/strict-uia.log) |
| 7. Displayed resolution matches actual playback | **FAIL** | Before the explicit request the Quality menu correctly showed 1080p. After rejecting the request, it showed 2160p although Stats and decoded playback still reported 1920x1080. The 1080p video was not interrupted. Subsequent 4K restored the actual 2160p stream. [Before](target/windows-fp42-6e2cad1/direct/fallback-menu.png), [after](target/windows-fp42-6e2cad1/direct/strict-while-playing.png), [accessible comparison](target/windows-fp42-6e2cad1/direct/strict-uia.log) |

### Manual verification still needed

Only the case 7 display mismatch needs manual confirmation. Use the staged EXE to select 2160p, open the 1080p-max upload, and keep Playback > Quality and Stats for Nerds visible. Issue the unavailable `switch:93:4320p120` through the existing benchmark action while the lower video is playing. The recorded test first used `switch:32:2160p` and `openvid:63:YE7VzlLtp-4` on the 4K clip. After the unavailable notice, both Quality and Stats should still indicate 1080p. The staged EXE instead showed Quality 2160p and decoded 1920x1080. No user-manual outcomes on this build were supplied.

Windows formatting, Clippy with warnings denied and all five focused tests passed. [Focused tests](target/windows-fp42-6e2cad1/focused-tests.log)

**VERDICT: FAIL** for full FP4.2 acceptance because the effective-quality label is incorrect after rejection. The carried-over fallback itself passed.


## FP4.3 Windows runtime results

Windows 11 26H2 x64 build 26300.10253. `git pull --ff-only` was current at `e624e500374ae0c31b81bb39e64ded343baef933`. The tested worktree included the existing FP4.3 corrections. The 79 tracked build inputs fingerprint was `74e8abd948485bf70ddcc16e873ce4b4268f2463ab2282fe75a1137bcdc1634f`.

Fresh `cargo build --release --locked` exited 0 in 242.02s with zero warnings. The [tested EXE](dist/windows-fp43-e624e50/yt-rs.exe) is 17,427,456 bytes, SHA-256 `d65eb27d7ba18fb2177ffb1aff4c24552bd7a74d0c54fb4f0f779afd9a981eb6`. It matched the fresh Cargo output and used the pinned libmpv DLL. [Build log](target/windows-fp43-e624e50/build.log)

The test used isolated signed-out profiles, the public Big Buck Bunny 60 FPS fixture and window-only recordings with wall timestamps. Seek-to-playing latency is from the final seek command to the first of two advancing Playing samples with rendered frames near the target. Samples are roughly one second apart, so this is an observed latency rather than a frame-exact measurement. Frame sheets corroborate movement. Network cases use process-local relays to throttle media or refuse connections. They do not change system Wi-Fi.

| Case | Result | Expected and observed |
| --- | --- | --- |
| 1. Ten rapid seek pairs during normal playback | **PASS** | 10/10 reached the latest target and moved. Each pair was issued about 0.4s apart. Observed latency 0.60-2.14s, median 1.54s. No freeze over 10s and no seek re-issue in these ten attempts. Per-pair figures below. [Visible progression](target/windows-fp43-e624e50/normal/moving-pairs.png), [trace](target/windows-fp43-e624e50/normal/trace.log) |
| 2. Rapid seek while buffering | **PASS** | The first setup sought before the buffer emptied. The adjusted run confirmed Buffering at 113.53s before the 175s then 130s pair. Video moved at 130.37s and 131.38s after throttle release. Observed 7.62s from the final seek; reached 150.43s by the last trace sample. [Frames](target/windows-fp43-e624e50/buffering-confirm/buffered-seek.png), [trace](target/windows-fp43-e624e50/buffering-confirm/trace.log) |
| 3. Seek while paused, then resume | **PASS** | Paused at 57.37s, then sought to 155s and 55s. The final target settled at 55.00s within 0.71s, held still for about 21s and resumed only on explicit Resume. The first confirmed Playing sample was at 56.02s, about 1.01s after Resume. Close reported 69.98s. [Frames](target/windows-fp43-e624e50/paused/paused-resume.png), [trace](target/windows-fp43-e624e50/paused/trace.log) |
| 4. Seek bar stability in buffering and recovery | **FAIL** | During buffering the seek bar held the 130s target. During fast-refusal recovery the bar reached 200s, then dropped to 79.35s before returning to 200s. The wrong thumb location persisted for about 10.0s across 320 captured frames. There was no 00:00 reset in the checked recovery interval. Playback eventually moved from 200.47s to 201.47s, with 15.90s observed seek-to-playing including the media interruption. [Frames](target/windows-fp43-e624e50/recovery/visual.png), [wrong clock](target/windows-fp43-e624e50/recovery/recovering-frame.png), [visible bar samples](target/windows-fp43-e624e50/recovery/visible-timeline.csv), [trace](target/windows-fp43-e624e50/recovery/trace.log) |
| 5. Genuine beginning and near-end seeks | **PASS** | The seek to zero displayed 00:00 and reached the real opening frames. First advancing samples were 1.18s and 2.17s, latency 1.24s. The 632.10s seek rendered the final scene, with advancing samples at 633.18s and 634.20s, latency 1.61s. Video ended at 634.57s and history saved completion. [Frames](target/windows-fp43-e624e50/edges/beginning-end.png), [trace](target/windows-fp43-e624e50/edges/trace.log), [history](target/windows-fp43-e624e50/edges/result.json) |
| 6. First-frame flash guard | **PASS** | No opening title frame was seen on the sampled rapid, paused, buffered and recovery transitions. A matching check using the intentional zero-seek title frames found zero matches in 6,271 other captured frames. The recovery did show a wrong earlier scene around 79s, tracked in test 4. The recordings cannot rule out events shorter than their roughly 32-38ms sampling interval. [Frame comparison](target/windows-fp43-e624e50/flash-check.log), [recovery frames](target/windows-fp43-e624e50/recovery/visual.png) |
| 7. Short 4K60 playback regression | **PASS** | 3840x2160 AV1 at a 60 FPS source cadence with `d3d11va-copy`. Decoded playback advanced from 35.50s to 75.77s, sustained through the 76.00s close. Zero rebuffer events. [Visual evidence](target/windows-fp43-e624e50/4k/visual.png), [trace](target/windows-fp43-e624e50/4k/trace.log) |

### Normal-playback pair results

| Pair | First target s | Latest target s | Advancing decoded positions s | Latency s | Result |
| --- | ---: | ---: | --- | ---: | --- |
| 1 | 85 | 55 | 56.00 then 57.00 | 2.143 | PASS |
| 2 | 25 | 100 | 100.37 then 101.37 | 1.365 | PASS |
| 3 | 146 | 110 | 111.00 then 112.00 | 1.548 | PASS |
| 4 | 75 | 132 | 132.42 then 133.43 | 0.604 | PASS |
| 5 | 185 | 160 | 160.45 then 161.45 | 1.729 | PASS |
| 6 | 115 | 176 | 176.13 then 177.13 | 0.951 | PASS |
| 7 | 229 | 206 | 206.55 then 207.53 | 1.300 | PASS |
| 8 | 150 | 215 | 215.92 then 216.92 | 1.541 | PASS |
| 9 | 265 | 236 | 236.17 then 237.17 | 1.802 | PASS |
| 10 | 201 | 250 | 250.98 then 252.02 | 1.922 | PASS |

### Network delivery and application state

The throttled case entered Buffering with an empty cache. The final seek resumed after bandwidth was restored, with no need for another user seek. In the fast-refusal case the relay closed four live media tunnels and refused 47 connection attempts for about 13s. Seven media connections opened after restoration. The outage explains the delay in delivery in that run. The clock and thumb still displayed an incorrect earlier position after the application had accepted the 200s target. That is a confirmed application-state symptom. Its remaining cause was not diagnosed in this testing pass. The live runs did not leave an ordinary seek latched through the bounded retry budget. The focused tests exercised the in-flight retry and timeline retention logic separately. [Throttle log](target/windows-fp43-e624e50/buffering-confirm/result.json), [refusal log](target/windows-fp43-e624e50/recovery/result.json), [focused tests](target/windows-fp43-e624e50/focused-tests.log)

### Manual verification still needed

Only the recovery timeline rollback needs manual follow-up. In the staged EXE, play Big Buck Bunny, interrupt Wi-Fi while playing, seek forward to about 07:20 and quickly back to 03:20, then reconnect. Once the clock acknowledges 03:20, watch whether the thumb or clock jumps to an earlier time before playback resumes. The relay capture showed 01:19 for about ten seconds. No user-manual result on this build was supplied.

**VERDICT: FAIL** for FP4.3 overall because the timeline rollback remains. The ten normal-playback pairs, buffering and paused recovery, edge seeks, first-frame guard and 4K60 guard passed in this run.

## FP4.3 user-manual recovery follow-up (2026-12-20)

The user reported **PASS** on the staged FP4.3 EXE (`dist/windows-fp43-e624e50/yt-rs.exe`) for the requested physical Wi-Fi recovery check: play a long video, disconnect Wi-Fi, seek to 7:20 and then quickly back to 3:20, reconnect and observe the seek bar. The user did not reproduce the earlier-position rollback. This is a user-reported result, not an independently measured trace. The agent's separate controlled relay test above did reproduce the 200s → 79.35s → 200s rollback for about 10s. WIN-FP4.3-002 remains open for that case. The agent's ten normal rapid-seek pairs passed (10/10); do not attribute that pass to a manual ten-pair run.

**VERDICT: PASS** for the requested manual scenario; **FAIL** for full agent FP4.3 acceptance (controlled rollback).

## FP4.3 + FP4.4 integration candidate (pre-verification record)

No merged-build Windows tests have been run. The FP4.3 agent results and separate user-manual follow-up above apply only to the earlier tested FP4.3 build. FP4.4's original Linux build excluded FP4.3; neither independent build proves the integrated candidate. Run the combined plan and append fresh evidence (do not overwrite the previous outcomes).

## Integrated FP4.3 and FP4.4 Windows verification (2026-12-20)

Tested both merged patches over Git base `e624e500374ae0c31b81bb39e64ded343baef933`. The working tree included six merged Rust paths and existing documentation changes. Its 79 build inputs hashed to `d67ed784041fecb5038413a75232cb8fc7527f5faccd5f4c11820eb60dd69499` using sorted Git paths, each followed by NUL and the raw SHA-256 of the file. Cargo manifests and lockfile matched the base. Formatting, locked all-target check, locked all-target Clippy with warnings denied, and all 212 Windows tests passed. Locked release compilation passed in 226.75s. The fresh staged copy is 17,428,480 bytes, matches the Cargo output, and hashes to `ebff86ac7f774ec68dd470b96b96f33e82fe295700b5588f24d845b716cc58c6`. The pinned `libmpv-2.dll` SHA-256 is `0cdea144d82472c0fa7b74e6184d30cbea123d2bcad9f4f8dec9bded4fccb62a`. [Fresh EXE](dist/windows-fp43-fp44-merged-e624e50/yt-rs.exe), [gate log](target/windows-fp43-fp44-merged-e624e50/gates.log), [staging log](target/windows-fp43-fp44-merged-e624e50/staging.log)

The agent used isolated signed-out portable profiles and public video fixtures. Interruptions and throttling applied to the test process's media tunnels. The three initial FP4.3 runners overlapped, so the recovery timings include upstream and host contention in this test. Quality comparisons and the steady measurement use serial players. No new user-manual result was supplied for the merged executable. The prior user Wi-Fi PASS remains recorded above for the FP4.3-only build.

### FP4.3 seek stability

| Test | Result | Expected and observed behavior |
| --- | --- | --- |
| Ten ordinary rapid seek pairs | FAIL | All should decode and advance from the latest target. Nine did so in 0.71–2.31s. The sixth pair, 115s then 176s, jumped to 185.07s, advanced from there and recorded zero CDN retries or rebuffering. [Trace](target/windows-fp43-fp44-merged-e624e50/normal/trace.log), [frames](target/windows-fp43-fp44-merged-e624e50/normal/wrong-seek.png) |
| Rapid seeks while actually buffering | PASS | With an empty cache and a visible stall at 37.87s, the serial repeat issued 155s then 110s, 0.449s apart. The clock held 110s until media recovered. After one automatic retry, moving samples advanced from 110.93s to 111.93s without another manual input, 9.43s after the last seek and about 7.2s after bandwidth restoration. The first attempt had an upstream HTTP 403 after the 110s request and was superseded by another pair. That run advanced from its new 130s target after throughput returned and closed cleanly. [Serial trace](target/windows-fp43-fp44-merged-e624e50/buffering-isolated/trace.log), [serial frames](target/windows-fp43-fp44-merged-e624e50/buffering-isolated/buffered-seek.png), [first trace](target/windows-fp43-fp44-merged-e624e50/buffering-confirm/trace.log) |
| Rapid paused seeks | PASS | After Pause, 155s then 55s settled at 55.00s in 3.71s and stayed there through Resume. The first confirmed moving sample came 1.00s after Resume at 56.00s, followed by 57.00s. The scene also advanced in the recording. The session had already been recovering from an upstream stream error when the pause was requested. [Trace](target/windows-fp43-fp44-merged-e624e50/paused/trace.log), [frames](target/windows-fp43-fp44-merged-e624e50/paused/pause-intent.png) |
| Fast-refusal recovery timeline | FAIL | After the 440s then 200s pair, the clock and thumb should hold 200s until playback resumes. Both instead rolled back to 68.18s (01:08) for about 14s before returning to 200s. The 13.01s refusal reset six live media tunnels and refused 34 new attempts. Playback did resume without another seek at decoded positions 200.80s then 201.80s, 26.20s after the final seek. The outage explains missing media delivery. The earlier displayed time and scene remain incorrect even though the recovery target stayed 200s. [Frames](target/windows-fp43-fp44-merged-e624e50/recovery/recovery-evidence.png), [trace](target/windows-fp43-fp44-merged-e624e50/recovery/trace.log), [relay](target/windows-fp43-fp44-merged-e624e50/recovery/result.json) |
| Genuine seek to zero and near EOF | PASS | Zero reached 0.03s with three earlier command reissues while recovering. Moving samples at 0.78s and 1.78s arrived after 9.17s. The 632.10s seek reached 632.12s, with moving samples at 632.98s then 633.98s after 6.12s. The video completed at 634.58s. [Trace](target/windows-fp43-fp44-merged-e624e50/edges/trace.log), [frames](target/windows-fp43-fp44-merged-e624e50/edges/edge-seeks.png) |

| Pair | First then latest target (s) | First two advancing positions (s) | Latency to first confirmed moving sample (s) |
| --- | --- | --- | ---: |
| 1 | 85 then 55 | 55.07, 56.07 | 0.714 |
| 2 | 25 then 100 | 100.88, 101.88 | 1.806 |
| 3 | 146 then 110 | 110.67, 111.67 | 1.005 |
| 4 | 75 then 132 | 132.95, 133.95 | 1.118 |
| 5 | 185 then 160 | 160.83, 161.85 | 2.306 |
| 6 | 115 then 176 | 185.87, 186.87 (wrong position) | 1.399 |
| 7 | 229 then 206 | 207.02, 208.02 | 1.499 |
| 8 | 150 then 215 | 216.23, 217.23 | 1.582 |
| 9 | 265 then 236 | 236.70, 237.70 | 1.802 |
| 10 | 201 then 250 | 250.45, 251.45 | 0.852 |

In the serial buffered seek repeat, playback advanced at 60 FPS to 124.98s. The trace and screen capture stopped at about 68.5s of wall time, before the scheduled close, while the process and relay were still alive. The harness terminated the process at 100.17s. The post-recovery responsiveness observation is **UNTESTED** beyond the last captured movement, with an occlusion or capture issue and an app hang both unconfirmed. The buffered seek itself had already completed. [Evidence and harness timeout](target/windows-fp43-fp44-merged-e624e50/buffering-isolated/result.json)

### FP4.4 quality switching

| Test | Result | Expected and observed behavior |
| --- | --- | --- |
| Switch down to 1080p and back to 2160p while playing | PASS | In two matched comparisons, the merged EXE returned moving video at both decoded resolutions and resumed near the selection position. The measured merged decoded positions were 39.95s and 54.97s from 39.77s and 52.77s, then 56.87s and 76.55s from 56.67s and 74.12s. [Timings and traces](BENCHMARKS.md#manual-quality-switch-latency) |
| Switch latency compared with FP4.3-only | FAIL | The plan expects both directions to be at or below the baseline. The 1080p transitions improved from 9.90s to 6.16s and from 6.86s to 4.72s. Sustained 2160p return instead rose from 10.40s to 13.91s and from 12.59s to 20.45s. Both merged 4K returns rebuffered. Live delivery varied throughout the comparisons. The second original merged attempt did not establish startup video and was replaced with the extended-startup pair. [Benchmark methodology and raw timings](BENCHMARKS.md#manual-quality-switch-latency) |
| Retained frame and timeline while switching | PASS | The merged EXE retained the last video scene through both switch pairs. The clock and thumb continued from the selection positions. The sampled merged windows showed no loading thumbnail, black viewport or opening-title frame. Both baseline runs displayed the loading thumbnail. [Baseline frames](target/windows-fp43-fp44-merged-e624e50/baseline-switch-margin/extended-switches.png), [merged frames](target/windows-fp43-fp44-merged-e624e50/merged-switch-margin/extended-switches.png) |
| Pause, switch to 1080p during recovery, and explicitly resume | FAIL | The expected behavior is a fixed position while paused and moving 1080p video after Resume. The merged EXE was recovering after an upstream HTTP 403 and held the 37.15s scene during the switch. After Resume, it remained in `Switching quality` at 37.15s, with zero decoded dimensions and no motion, for the remaining 16s. The matched baseline held at 51.17s and advanced at 1080p 1.01s after Resume. Their pre-switch recovery states differed. The original merged paused attempt had no startup video. [Merged frames](target/windows-fp43-fp44-merged-e624e50/merged-switch-paused-margin/pause-switch.png), [merged trace](target/windows-fp43-fp44-merged-e624e50/merged-switch-paused-margin/trace.log), [baseline trace](target/windows-fp43-fp44-merged-e624e50/baseline-switch-paused-margin/trace.log) |
| Pause and switch during steady playback | UNTESTED | The merged trials had no decoded startup video or had already entered recovery before Pause. The clean paused-switch case still needs a stable starting stream. |

### FP4.4 Automatic quality and fixed-quality control

| Test | Result | Expected and observed behavior |
| --- | --- | --- |
| Auto downgrade under sustained cap from moving 4K60 | UNTESTED | The timed SDR pair selected 1080p before the 4 Mbps cap began. In the HDR repeat, both EXEs decoded an initial 4K frame, then lowered quality before steady moving 4K was established. The cap trigger expired without imposing a limit. [Measured rates, buffer and tier changes](BENCHMARKS.md#auto-quality-and-controlled-media-delivery) |
| Stability on restored bandwidth | PASS | Both timed SDR runs continued at 1080p for more than 46s with about 30s of buffer after cap removal. There were no further stalls or quality changes in that interval. Upgrade hysteresis under a measured surplus from established 4K remains unproven. [Metrics](BENCHMARKS.md#auto-quality-and-controlled-media-delivery) |
| Auto downgrade shortly after a recovery reload | UNTESTED | The first merged refusal test was already stuck in startup recovery after HTTP 403 and received no media after the relay reopened. The alternate baseline established 4K, downgraded during the initial cap, and entered two recovery attempts after refusal without reaching moving video before it closed. The alternate merged run lowered quality before establishing moving 4K, so its refusal trigger never fired. These runs do not establish whether the starvation history survives a completed reload. [Baseline refusal](target/windows-fp43-fp44-merged-e624e50/baseline-abr-refusal-triggered/evaluation.json), [merged refusal](target/windows-fp43-fp44-merged-e624e50/merged-abr-refusal-triggered/result.json) |
| Manual 2160p stays outside Auto adaptation | UNTESTED | Both manual 2160p60 trials opened a 1080p H.264 HLS stream and reported ABR off. The timed SDR cap averaged 3.39 Mbps and produced 8.1s of rebuffering at 1080p. The HDR cap trigger never fired. No already-playing manual 4K stream was available for the capped control. [SDR metrics](target/windows-fp43-fp44-merged-e624e50/merged-abr-manual/evaluation.json), [HDR trace](target/windows-fp43-fp44-merged-e624e50/merged-abr-manual-triggered/trace.log) |

### Shared regression checks

| Test | Result | Expected and observed behavior |
| --- | --- | --- |
| Opening-frame flash during recovery and quality switching | PASS | In the captured 13s refusal and two matched merged switch pairs, the sampled video region showed no video-opening title frame, black viewport or loading thumbnail. The sampling interval was about 30–31ms. During the refusal, an unrelated earlier scene appeared along with the confirmed 01:08 timeline rollback. That continuity defect remains a failure above. [Recovery frames](target/windows-fp43-fp44-merged-e624e50/recovery/recovery-evidence.png), [switch frames](target/windows-fp43-fp44-merged-e624e50/merged-switch-margin/extended-switches.png) |
| Genuine EOF, automatic queue advance and saved resume | PASS | The initial `Me at the zoo` fixture completed and selected queued `Big Buck Bunny` automatically. The original chunked run recorded completion and queue index 0, but capture and trace stopped during successor loading. In the native HTTPS repeat the queued video began actual 1920x1080 AV1 decoding at the saved 96.00s and advanced past 119s. [First run](target/windows-fp43-fp44-merged-e624e50/shared-queue/result.json), [native trace](target/windows-fp43-fp44-merged-e624e50/shared-queue-native/trace.log) |
| FP4.2 playback fallback and preference restoration | PASS | The portable profile retained `manual:2160p`. Its queued 1080p-max fixture decoded at 1920x1080 AV1 and advanced from 96.25s to 151.50s. Opening the separate 4K-capable video then yielded 3840x2160 AV1 and visible advancement at the restored 2160p preference. The 4K clip is 25 FPS. It later buffered and the harness timed out before a clean close. The quality restoration had already occurred. [Native frames](target/windows-fp43-fp44-merged-e624e50/shared-queue-native/queue-resume-restore.png), [trace](target/windows-fp43-fp44-merged-e624e50/shared-queue-native/trace.log), [native result](target/windows-fp43-fp44-merged-e624e50/shared-queue-native/result.json) |
| Stable 4K60 AV1 with VSync | PASS | The initial HDR attempt started 1080p HLS. The SDR native HTTPS retry qualified on Windows 11 `26300.10253`, 1920x1200 at 60 Hz, Balanced on battery, without concurrent compilation. It advanced from 49.90s to 110.15s in a 60.26s window at 3840x2160 AV1, 59.84 render FPS, 59.88 UI FPS, 9 renderer drops and 0 decoder drops, 3.61% CPU and 463.7 MiB mean working set. There were zero in-window rebuffers. [Metrics and environment](BENCHMARKS.md#shared-60-second-4k60-check) |

### Failed or inconclusive cases for manual verification

1. Play `aqz-KE-bpKQ` at 1080p60. From around 02:50 seek to 01:55 then to 02:56 about 0.4s apart. Verify that moving video starts at the final position. The wrong-target run advanced from about 03:05.
2. Interrupt Wi-Fi while playing and seek to 07:20 then quickly back to 03:20. Reconnect. Watch for an earlier scene and thumb rollback to about 01:08 after the clock first accepts 03:20. After movement resumes, continue watching for another stall.
3. From stable 4K60, switch to 1080p and back to 2160p using both EXEs under similar network conditions. Time sustained motion at the decoded size. Repeat while paused, first from a stable stream and then during a recovery, and verify moving 1080p only after explicit Resume.
4. With confirmed moving 4K60 in Auto, apply approximately 4 Mbps for up to 90s, restore full bandwidth, and watch the decoded tier and buffer for at least 40s. Repeat with a brief refusal during starvation and with 2160p manually selected. Record the first decoded quality after recovery and any fallback notice.

**VERDICT: FAIL** for FP4.3 acceptance due to the wrong final seek position and controlled timeline rollback. **VERDICT: FAIL** for FP4.4 acceptance due to the slower 4K return, failed paused recovery switch and open Auto verification gaps.

## User manual verification round (2026-12-20, FP4.4.1 input)

The user reported the following outcomes from manual Windows testing on the integrated FP4.3+FP4.4 EXE (`dist/windows-fp43-fp44-merged-e624e50/yt-rs.exe`). They are recorded separately from agent results and no visual or runtime claim is made from them.

| Check | Manual result |
| --- | --- |
| Rapid seeking | **PASS** |
| Recovery timeline | **PASS** |
| Quality-switch latency | **UNTESTED** (poor connectivity during the round) |
| Auto quality adaptation | **PARTIAL PASS** — downgrading works; new symptom: during automatic quality downgrading on a slow connection, Stats for Nerds reports no audio and the video remains in the loading state until another downgrade selects a quality with audio |

The new missing-audio/loading symptom became the FP4.4.1 scope. Its diagnosis and correction are recorded in [PROGRESS.md](PROGRESS.md); the code fix is complete with Windows runtime verification PENDING. The agent-reported failures from the integrated run (WIN-FP4.3-002 controlled timeline rollback, WIN-FP4.3-003 wrong seek position, WIN-FP4.4-001 latency direction gap, WIN-FP4.4-002 Auto acceptance gaps, WIN-FP4.4-003 stalled paused switch, WIN-FP4.2-002 quality label) remain open and are not affected by this round. No Windows runtime verification of the FP4.4.1 EXE has been run.
## FP4.4.1 Windows runtime verification (2026-12-21)

Tested merged Git base `d633aefe9427458b541091b6d295085b9c694435` with the local FP4.4.1 source patch. Its 79 build inputs hashed to `f05aec43d37cdcbf9e659884a96c4ce5a65256c31994ca1040ec7a2339e13a53`. `cargo build --release --locked` passed in 212.75s. The fresh 17,428,480-byte EXE matches the Cargo output. SHA-256 `1d6569d30d212df0bdc14fa1a2f0f93eb6831ac48e58235acd4f41149e2bd121`. The pinned libmpv DLL matched its prior hash. Formatting, locked Clippy with warnings denied and all 214 Windows tests passed. Both new focused regressions passed. [EXE](dist/windows-fp441-d633aef/yt-rs.exe), [build log](target/windows-fp441-d633aef/build.log), [staging checks](target/windows-fp441-d633aef/staged.txt), [test log](target/windows-fp441-d633aef/test.log)

Windows 11 build `26300.10253`. Agent-controlled tests used new signed-out portable profiles and public videos. The relay throttled only this process's media connections. Audio measurement sampled the test PID's Windows render session, independent of `aid`, codec labels and `BENCH_SETTLED`. A positive session peak confirms signal reaching the Windows audio engine. Native window captures show the same timebase as the playback traces. The earlier user-manual record applies to the pre-patch build.

| Case | Result | Windows evidence |
| --- | --- | --- |
| 1. Start Auto and gradually reduce bandwidth | PASS | Big Buck Bunny (`aqz-KE-bpKQ`) began moving at 3840x2160 60 FPS AV1 with Opus before throttling. The five relay limits were 6.00, 3.80, 2.10, 1.15 and 0.48 Mbps. Measured downstream means were 5.93, 3.64, 2.05, 1.08 and 0.41 Mbps, respectively. [Relay and timestamps](target/windows-fp441-d633aef/auto/result.json), [trace](target/windows-fp441-d633aef/auto/trace.log) |
| 2. Audio after each Auto downgrade | PASS | Both observed downgrades produced moving video with `aid=1`, Opus, and positive per-process Windows audio output. The 2160p → 480p transition first advanced at 74.77s and 75.53s and showed signal in 8 of the 12 downstream meter windows, with delivery stalls during that interval. The 480p → 360p transition advanced at 85.60s and 86.60s and showed signal in all 12 downstream windows before the next upgrade. [Trace](target/windows-fp441-d633aef/auto/trace.log), [meter](target/windows-fp441-d633aef/auto/audio.jsonl), [window frames](target/windows-fp441-d633aef/auto/auto-downgrades.png) |
| 3. Stats missing-audio warning during delayed Auto loading | PASS | During the two delayed `Switching quality` windows the timeline stayed near 74.65s and 85.27s, respectively. The trace recorded `aid=0` in 3 and 7 consecutive samples. Stats displayed neutral `ao:wasapi none` while the replacement audio initialized and no red `NO AUDIO (aid=0)` marker. The waits from the downgrade decision to the first advancing sample were 10.29s and 8.21s. Both switches completed. [First pending reload](target/windows-fp441-d633aef/auto/first-reload.png), [second pending reload](target/windows-fp441-d633aef/auto/second-reload.png), [parsed samples](target/windows-fp441-d633aef/auto/analyzed.json) |
| 4. Restore bandwidth after the ramp | PASS | Full delivery returned at 75.79s wall time. Moving 360p with Opus was verified 1.85s later and Auto later resumed moving 480p with output in all 17 meter windows before the next upgrade. No added rebuffer was recorded after restoration. The window closed just after a 720p upgrade request, leaving its outcome untested. [Trace](target/windows-fp441-d633aef/auto/trace.log), [relay](target/windows-fp441-d633aef/auto/result.json) |
| 4a. Recovery reload and audio warning | PASS | From a confirmed moving 720p stream, a 10s media refusal and one seek to the uncached 380s position triggered three recovery attempts. At wall 38.50s the trace showed `Recovering`, `aid=0` and 380.00s. The matching screen showed `ao:wasapi none` without the false red warning. After delivery returned at wall 32.01s, the player advanced from 381.02s to 382.02s at 720p with Opus and measurable Windows output. It ended the observation in Playing at 410.03s. [Recovery frame](target/windows-fp441-d633aef/recovery-seek/active-recovery.png), [window sequence](target/windows-fp441-d633aef/recovery-seek/recovery-window.png), [trace](target/windows-fp441-d633aef/recovery-seek/trace.log), [meter](target/windows-fp441-d633aef/recovery-seek/audio.jsonl) |
| 5. Manual quality switch and pause intent | PASS | Paused at 77.38s and switched from 2160p to decoded 1080p. The clock held 77.38s, the frame held, and 19 meter windows during Pause showed zero signal. No false missing-audio warning appeared. After explicit Resume the first two advancing positions were 78.40s and 79.40s, and all 18 subsequent session-meter windows showed signal with Opus selected. [Frames](target/windows-fp441-d633aef/manual-native/manual-switch.png), [trace](target/windows-fp441-d633aef/manual-native/trace.log), [audio meter](target/windows-fp441-d633aef/manual-native/audio.jsonl) |
| 5a. Stats playback phase after manual Resume | FAIL | In the same run Stats displayed `[Paused]` while the pause control, clock, 1080p frame progression and audio output showed playback was active. The stale label persisted through 96.37s at close. [Full frame](target/windows-fp441-d633aef/manual-native/resumed-phase.png) |
| 6. Short 4K60 playback | PASS | Before the manual switch, the native HTTPS fixture decoded 3840x2160 60 FPS AV1 with `d3d11va-copy` and Wasapi Opus. It advanced for more than 40s with no rebuffers or decoder drops. [Trace](target/windows-fp441-d633aef/manual-native/trace.log), [samples](target/windows-fp441-d633aef/manual-native/analyzed.json) |

The first hard-refusal trial entered recovery from a live HTTP 403 before the relay began refusing connections. It reached Error during the refusal and received zero media after the relay reopened. The trace and window capture later stopped before normal close. That trial is **UNTESTED** as a controlled successful reload. In the next trial a 1080p25 stream absorbed an 8s refusal using its buffer and continued with sound for the entire interruption. The uncached-seek trial above induced the actual reload from a stable starting stream. [First refusal](target/windows-fp441-d633aef/recovery/result.json), [first trace](target/windows-fp441-d633aef/recovery/trace.log), [buffered refusal](target/windows-fp441-d633aef/recovery-clean/analyzed.json)

The two supplemental §13 W03 checks remain **UNTESTED** in the Windows UI. The focused test verified the genuine silent-video predicate, but this pass had no independently confirmed silent upload. The Audio-only control was not activated by targeted messages, and the UI automation could not focus the isolated window to click it safely. Normal video with measured audio played in that window. [Audio-only automation log](target/windows-fp441-d633aef/audio-only-uia-native/audio-control.log)

### Failed or inconclusive checks for manual verification

1. Start moving 2160p, turn on Stats, pause, switch to 1080p and Resume. Confirm that the `Playing` label returns when the position and soundtrack advance. The tested build continued to show `Paused`. [Screenshot](target/windows-fp441-d633aef/manual-native/resumed-phase.png)
2. During established playback, select **Audio** under the video. Verify that the video surface disappears, audio continues, and Stats shows the codec without a false red `NO AUDIO` marker. For the genuine silent guard, use a video verified to contain no audio stream and check for the red marker after its video begins moving.

**VERDICT: PASS** for the reported false red `NO AUDIO` symptom in the tested switches and recovery. **VERDICT: FAIL** for full FP4.4.1 Windows verification because of the stale `Paused` label after Resume. The two supplemental coverage gaps remain open.


## User manual FP4.4.1 follow-up (reported in chat, 2026-12-21)

The user reported both requested manual follow-ups passed (phase-label after Resume and Audio-only playback). The user additionally reported slight noticeable mode-switch delay, especially Audio-only to Video, with a thumbnail during loading; considered a minor UX issue. These are user-reported observations, not instrumented Windows-agent evidence. Genuine silent-video coverage was not independently confirmed. Keep the prior agent-reported stale phase-label result distinct and retest the combined candidate.

## FP4.4.1 + FP4.5A merged candidate status (2026-12-21)

No fresh combined Windows binary or runtime test was produced during the source merge. Existing reported results above describe the earlier source states only. Run §14 FP4.5A checks and §13 regression guards on a freshly compiled integrated binary; report exact outcomes separately from user manual results.
## Integrated FP4.4.1 + FP4.5A Windows verification (2026-12-21)

Windows 11 build `26300.10253`. Tested Git base `d633aefe9427458b541091b6d295085b9c694435` plus the local combined overlay. All nine changed Rust files matched the supplied ZIP, and the 79 build inputs hashed to `56c5006c5cbbcf951084b5aeef041cd40f9f87ad2487aa006c9b9c8fb92cb0cb`. The fresh locked release passed in 286.02s. The staged EXE is 17,458,688 bytes at SHA-256 `8c4a6bf309e08e0d938cefa0afe47c18533568dbb1c308bd1fe491b4f26c8070` with the pinned DLL. Formatting, locked Clippy and all 222 tests passed. [EXE](dist/windows-fp441-fp45a-d633aef/yt-rs.exe), [build and staging](target/windows-fp441-fp45a-d633aef/staged.txt), [test log](target/windows-fp441-fp45a-d633aef/test.log)

Agent runs used signed-out portable profiles seeded at 2% player volume. Audio was measured by the isolated PID’s Windows session meter, with extra precision at this volume. Input used window-targeted messages and Windows UI Automation. After a fullscreen transition the main-window capture could return an old frame. Those images were excluded from later assertions, which use the live UI Automation tree, actual playback progression and the separate native PiP captures. The earlier user-manual outcomes above remain separate.

### Section 13 FP4.4.1 regressions

| Case | Outcome | Actual result and evidence |
| --- | --- | --- |
| W01 Slow-link automatic switching and no false warning | PASS | Moving 4K60 AV1 and Opus preceded the cap. Measured means across the five steps were 5.97, 3.80, 2.10, 1.09 and 0.40 Mbps. Auto requested 2160p → 480p → 240p. The two delayed switch windows held 76.58s and 89.93s with `aid=0`. Stats showed neutral `ao:wasapi none` without red `NO AUDIO`. [First switch](target/windows-fp441-fp45a-d633aef/auto/auto-first-pending.png), [second switch](target/windows-fp441-fp45a-d633aef/auto/auto-second-pending.png), [relay data](target/windows-fp441-fp45a-d633aef/auto/result.json) |
| W02 Audio after each downgrade and bandwidth restoration | PASS | At 480p the video advanced from 77.07s to 78.07s with Opus signal in 10 of 13 meter windows before the next switch, with one delivery stall. At 240p it advanced from 90.53s to 91.53s with signal in all 14 meter windows before the later upgrade. After bandwidth restoration it advanced at 360p with positive audio and a 30s buffer. [Decoded and meter samples](target/windows-fp441-fp45a-d633aef/auto/analyzed.json) |
| W01/W02 Forced recovery and audio guard | PASS | An initial independently reported HTTP 403 resolved before the controlled trial. During a 10s refusal, seeking outside the buffer to 380s triggered three attempts. While Recovering at 380s with `aid=0`, Stats showed `ao:wasapi none` without the false red warning. After restoration 720p advanced from 380.82s to 381.53s with measurable AAC audio. [Recovery screenshot](target/windows-fp441-fp45a-d633aef/recovery-seek/recovery-pending.png), [recovery trace](target/windows-fp441-fp45a-d633aef/recovery-seek/trace.log), [audio samples](target/windows-fp441-fp45a-d633aef/recovery-seek/analyzed.json) |
| W03 Paused manual switch and actual Resume | PASS | The 2160p60 → 1080p switch held at 56.47s while paused, with zero audio output in 13 full meter windows. After Resume decoded frames advanced from 57.50s to 58.50s and the meter showed output in 11 of 12 windows. No false missing-audio warning appeared. The preceding 4K60 segment advanced for 20s with no rebuffering or decoder drops. [Switch sequence](target/windows-fp441-fp45a-d633aef/manual-native/paused-switch.png), [samples](target/windows-fp441-fp45a-d633aef/manual-native/analyzed.json) |
| W03 Stats phase after Resume | FAIL | Stats still displayed `[Paused]` at 01:02 while the Pause button, moving 1080p video and Opus audio showed actual playback. The trace retained `Paused` up to the last sample at 68.50s. This reproduces WIN-FP4.4-005 on the merged build. [Actual UI](target/windows-fp441-fp45a-d633aef/manual-native/stats-after-resume.png) |
| W03 Audio-only and Video via the browsing bar | PASS entering Audio-only, FAIL restoring Video | After enabling Audio-only and navigating Home, the old bar appeared. The play clock advanced with Opus output. Disabling Audio-only via the bar exposed the floating mini-player but left the decoder at `0x0` and 0 render FPS with audio advancing for over 100s, including after Expand. Opening a different clip restored decoded video. [Live UI Automation operations](target/windows-fp441-fp45a-d633aef/browse-native/actions.jsonl), [decoded state](target/windows-fp441-fp45a-d633aef/browse-native/trace.log), [quiet audio output](target/windows-fp441-fp45a-d633aef/browse-native/audio-precise.jsonl) |
| W03 Genuine video with no audio stream | UNTESTED | The predicate passed its Windows regression test. A live upload with an independently confirmed absent audio stream was unavailable in this pass. |

### Section 14 mini-player checks

| Case | Outcome | Actual result and evidence |
| --- | --- | --- |
| W01 Floating geometry and metadata | FAIL | A 340px-wide rounded window appeared bottom-right, away from navigation and search. In the 1120×730 client the metadata began at the bottom edge. The title was cut off and the channel was invisible. The accessible `Mute` and `Close mini player` bounds also overlapped by 26×26px. [Window screenshot](target/windows-fp441-fp45a-d633aef/browse-native/first-mini.png), [control bounds](target/windows-fp441-fp45a-d633aef/browse-native/actions.jsonl) |
| W01 Browse between pages | PASS for page navigation | Search, Home and Local Watch Later were reached with the same media advancing. Entering the library triggered no new first-frame event. A later Home interval independently confirmed audio at 2% volume. [Operations](target/windows-fp441-fp45a-d633aef/browse-native/actions.jsonl), [trace](target/windows-fp441-fp45a-d633aef/browse-native/trace.log), [meter](target/windows-fp441-fp45a-d633aef/browse-native/audio-precise.jsonl) |
| W02 Live mini-player video | PASS | The viewport showed the changing 16:9 decoded picture while filtered search remained behind it. Two settled frame crops changed by a mean of about 29 intensity levels per color component while the clock advanced. The brief fade was not timed. [Initial mini-player](target/windows-fp441-fp45a-d633aef/browse-native/first-mini.png), [later frame](target/windows-fp441-fp45a-d633aef/browse-native/mini-motion-later.png) |
| W03 I round-trips and browse state | PASS for routing, search results/filter and no fresh load. UNTESTED for scroll restoration and active captions | Five round-trips switched Watch to browse and back without a new first-frame event. Filtered `Big Buck Bunny` results reappeared in the Search run. One early sequence paused while the test app was also foreground, and the separate route repeat started with the seek stall noted below. The standalone held-I run preserved decoded progression. Physical scrolling could not be applied safely, so scroll offset restoration remains unverified. [Five round-trips](target/windows-fp441-fp45a-d633aef/modes-watch-native/five-round-trips.png), [filtered search with mini-player](target/windows-fp441-fp45a-d633aef/browse-native/first-mini.png), [guarded pointer log](target/windows-fp441-fp45a-d633aef/browse-pointer-native/actions.jsonl) |
| W04 I from fullscreen and key repeat | PASS | Invoked Fullscreen, recorded the client expanding to 1920×1200, then used I. The window returned to 1121×668 and the live Control Tree showed the floating mini-player. The trace advanced through the transition. A separate moving playback run received a key-down and 12 Windows repeat messages. The recording contained one Watch-to-browse transition with a live mini-player and no repeat-induced transitions. [Fullscreen and UI operations](target/windows-fp441-fp45a-d633aef/browse-native/actions.jsonl), [held-key frame](target/windows-fp441-fp45a-d633aef/browse-pointer-native/held-key-mini.png), [held-key operations](target/windows-fp441-fp45a-d633aef/browse-pointer-native/actions.jsonl) |
| W05 I during typing | PASS | The focused search field visibly received `i` and other text while Watch remained open. Other unfocused I events triggered their expected transitions. Win32 key and character messages both contributed to the repeated letters in the test text. [Focused typing screenshot](target/windows-fp441-fp45a-d633aef/modes-watch-native/edit-after.png), [event log](target/windows-fp441-fp45a-d633aef/modes-watch-native/actions.jsonl) |
| W06 Mini-player Play/Pause and mute | PASS via UI Automation | The labeled Play/Pause pill paused and resumed actual movement. Higher-precision WASAPI samples showed signal before mute, zero while muted and signal returning after Unmute. [Invocations](target/windows-fp441-fp45a-d633aef/browse-native/actions.jsonl), [meter](target/windows-fp441-fp45a-d633aef/browse-native/audio-precise.jsonl) |
| W06 Expand, Watch button and Close | PASS | Expand restored Watch near the current timestamp and Watch Miniplayer returned to browse. Closing the mini-player stopped playback, removed its controls, left zero audio output and put the player in Idle. [Operations](target/windows-fp441-fp45a-d633aef/browse-native/actions.jsonl), [trace](target/windows-fp441-fp45a-d633aef/browse-native/trace.log) |
| W06 Video surface click and scrubber click/drag | UNTESTED | The isolated window did not apply the targeted pointer messages. In the separate guarded check the test window was in the background, so the real pointer gestures were skipped. The live accessibility tree showed the Seek slider and the expected control set. [Guarded action log](target/windows-fp441-fp45a-d633aef/browse-pointer-native/actions.jsonl) |
| W07 Currently playing card and a different video | PASS | From Watch Later with the mini-player active, invoking the same Big Buck Bunny card reopened Watch without a new resolve or first frame and kept the clock advancing. Selecting Rick Astley then resolved the new video and played it from the start in Watch. [Operations](target/windows-fp441-fp45a-d633aef/browse-native/actions.jsonl), [trace](target/windows-fp441-fp45a-d633aef/browse-native/trace.log) |
| W08 PiP, browse bar and return | PASS | PiP opened a separate native 480×270 window. Two captured PiP images showed different frames while the browse UI exposed its compact bar. Exiting PiP returned the floating controls and ongoing video. [Native PiP frame](target/windows-fp441-fp45a-d633aef/browse-native/native-pip-1770236.png), [later frame](target/windows-fp441-fp45a-d633aef/browse-native/native-pip-later-1770236.png), [UI operations](target/windows-fp441-fp45a-d633aef/browse-native/actions.jsonl) |
| W08 Autoplay, queue and saved position | PASS | The short video played in the mini-player, recorded genuine completion and automatically selected queued Big Buck Bunny at queue index 0. The successor opened in Watch, restored 96s and played through 129.12s. [Mini-player before EOF](target/windows-fp441-fp45a-d633aef/queue-native/queue-mini.png), [queued playback](target/windows-fp441-fp45a-d633aef/queue-native/queue-next.png), [queue state](target/windows-fp441-fp45a-d633aef/queue-native/result.json) |
| W08 Audio-only fallback and direct Watch return | PASS entering Audio-only and returning from Watch, FAIL via compact bar | The browsing fallback exposed the old bar. In the separate Watch run, Audio-only correctly showed its disabled-video surface and advancing Opus playback, and the same control restored moving 720p by the final observation. In the compact-bar run, the decoder stayed at `0x0` for over 100s after returning to Video. [Audio-only in Watch](target/windows-fp441-fp45a-d633aef/modes-watch-native/watch-audio-on.png), [Watch restoration](target/windows-fp441-fp45a-d633aef/modes-watch-native/watch-video-return.png), [compact-bar trace](target/windows-fp441-fp45a-d633aef/browse-native/trace.log) |
| W08 Short rapid-seek regression | FAIL for the tested flow | From moving 720p, requested 90s then 52s 0.396s apart. The trace accepted 52s and labeled it settled. A scheduled speed change to 1.25× followed 0.318s after the settlement message. The clock remained near 52.08s until an explicit Audio-only reload about 18s later, even though the buffer exceeded 20s. The effect of the adjacent speed change is unverified. [Actual stalled frame](target/windows-fp441-fp45a-d633aef/modes-watch-native/edit-after.png), [trace](target/windows-fp441-fp45a-d633aef/modes-watch-native/trace.log) |
| Sampled unrelated UI | PASS | Compared the Watch layout with the prior FP4.4.1 screenshot and inspected the header, sidebar and search cards. The additional Watch Miniplayer button was the visible control-row change. Wider visual equivalence across all pages and settings was outside the sampled coverage. [Prior Watch frame](target/windows-fp441-d633aef/manual-native/resumed-phase.png), [merged Watch frame](target/windows-fp441-fp45a-d633aef/manual-native/stats-after-resume.png), [merged search](target/windows-fp441-fp45a-d633aef/browse-native/search-before-watch.png) |

### Failed or inconclusive retests

- Scroll a populated, filtered Search page, open a video and press I. Compare the top visible card and scroll offset. With the physical pointer, test clicking the video surface and clicking and dragging the scrubber. If an active caption track is available, check it survives a round-trip to Watch.
- Repeat 90s → 52s at about 0.4s apart while leaving speed at 1×. Wait for advancing frames at the requested time. The automated stall was followed closely by a rate change, so keep that variable isolated.
- With a video known to have no audio stream, check that the red missing-audio warning still appears once moving playback is established.

**VERDICT: FAIL** for both phases' full Windows acceptance. The false red warning passed on the merged build. The stale Stats phase, the compact-bar Video restoration, the mini-player geometry and the short combined seek/speed regression remain open.

## FP4.5A.1 hotfix — Windows verification (2026-12-21)

- **Base HEAD:** `fccfaf63edeb337d85610c29342925ef2c0b8964` + 9 modified source files (unpushed, awaiting user approval).
- **Artifact:** [dist/windows-fp45a1-fix-fccfaf6/yt-rs.exe](dist/windows-fp45a1-fix-fccfaf6/yt-rs.exe) (`17,462,272` B, SHA-256 `A59D19AA7FDEFD9BFE5470F0AE4B11887E9CC454C60DB4255E7B8763577FD36D`), pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Automated gates:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings; `cargo test --locked` **229 passed; 0 failed; 0 ignored** (3.34s); `cargo build --release --locked` passed (3m 54s).

| Check | Result | Evidence |
| --- | --- | --- |
| Baseline reproduction (`LXb3EKWsInQ` `--probe`) | REPRODUCED | `dist/windows-fp441-fp45a-d633aef`: 1/6 returned 6 streams (`299 1080p60 avc1` + `140 mp4a`); `dist/windows-fp42-6e2cad1`: 1/6 returned same `IOS_PRODUCER` 1080p-max set. |
| Post-fix `--probe` sweep | PASS | `LXb3EKWsInQ` 8/8 returned 30 streams (`701 2160p60`, `700 1440p60`, `251 opus`, HTTP 206); `aqz-KE-bpKQ` 22 streams (`401`/`400`/`251`, HTTP 206); `tO01J-M3g0U` 30 streams (`701`/`700`/`251`, HTTP 206). |
| Quality menu UIA + visual | PASS | [02_quality_menu.png](target/windows-fp45a1-fix-fccfaf6/live-ui-2/frames/02_quality_menu.png): `Auto | Best | Battery | Data Saver | 2160p | 1440p | 1080p | 720p | 480p | 360p | HLS`. |
| Live `1440p60` + paused `1080p60` + Resume | PASS | `av01 1440p60` (`2560x1440`, `d3d11va-copy`, `opus`); paused `1080p60` at `35.82s`; `Resume` reached `phase=Playing` in `9 ms` (`59.7–60.0 fps`). [stdout.log](target/windows-fp45a1-fix-fccfaf6/quality-and-paused-switch/stdout.log) |
| Live `2160p60` + paused `1080p` + Resume | PASS with noted recovery fallback | Recovered initial HTTP 403 to `av01 2160p60` (`3840x2160`, `opus`, `60.2 fps`); late recovery response during pause arrived as `IOS_PRODUCER` (`phase=Error` on pinned `2160p60`), then `switch 1080p` loaded `avc1 1080p60 + aac` at `39.75s`; `Resume` reached `phase=Playing` in `4 ms` (`59.8–60.0 fps` to `47.62s`). [stdout.log](target/windows-fp45a1-fix-fccfaf6/4k-paused-to-1080p/stdout.log) |
| Audio-only ↔ Video (no retained frame) | PASS | `live-ui-2`: `00:35 / 10:35` across all 12 return frames, neutral `"Loading..."` surface, zero thumbnail flash. [04_audio_steady.png](target/windows-fp45a1-fix-fccfaf6/live-ui-2/frames/04_audio_steady.png), [05_return_01.png](target/windows-fp45a1-fix-fccfaf6/live-ui-2/frames/05_return_01.png), [05_return_06.png](target/windows-fp45a1-fix-fccfaf6/live-ui-2/frames/05_return_06.png) |
| Audio-only ↔ Video (with retained frame) | PASS | `live-ui-retained`: `1280x720 av01` -> `Audio-Only Mode — Video stream disabled` (`0x0`, `0 kbps v / 144 kbps a`, `00:39 / 10:35`) -> retained frame shown cleanly on return (`00:39 / 10:35`, zero thumbnail flash) until `1280x720` re-initialized. [01_video_playing.png](target/windows-fp45a1-fix-fccfaf6/live-ui-retained/frames/01_video_playing.png), [02_audio_only.png](target/windows-fp45a1-fix-fccfaf6/live-ui-retained/frames/02_audio_only.png), [03_return_loading.png](target/windows-fp45a1-fix-fccfaf6/live-ui-retained/frames/03_return_loading.png), [05_video_resumed.png](target/windows-fp45a1-fix-fccfaf6/live-ui-retained/frames/05_video_resumed.png) |

### User manual verification (2026-12-21, `dist/windows-fp45a1-fix-fccfaf6/yt-rs.exe`)

| Manual test case | Result |
| --- | --- |
| 1. `1440p` & `2160p` availability and playback (SDR & HDR: `LXb3EKWsInQ`, `aqz-KE-bpKQ`) | PASS (user-verified) |
| 2. Unsupported resolutions stay hidden on 1080p-max video (`YE7VzlLtp-4`) | PASS (user-verified) |
| 3. Paused `4K` → `1080p` switch & Stats reports `[Playing]` after Resume (`WIN-FP4.4-005`) | PASS (user-verified) |
| 4. Audio-only ↔ Video (Watch page, retained frame, no thumbnail flash or `00:00` reset) | PASS (user-verified) |
| 5. Audio-only ↔ Video (no retained frame / compact bar, `WIN-FP4.5A-006`, no thumbnail flash or `00:00` reset) | PASS (user-verified) |

**VERDICT: PASS** (automated gates 229/229, automated Windows verification, and all 5 user manual verification cases passed; unpushed, awaiting approval to commit/push).

## Selective mini-player repair — Windows verification (2026-12-21)

- **Base HEAD:** `fccfaf63edeb337d85610c2925ef2c0b8964` (unpushed; mini-player changes in `src/ui/pages.rs`, `src/app/runner.rs`, `src/ui/mod.rs`).
- **Artifact:** [dist/windows-fp45a1-miniplayer-fix/yt-rs.exe](dist/windows-fp45a1-miniplayer-fix/yt-rs.exe) (`17,491,968` B, SHA-256 `09D5BD12432649DFB1AE7C17147DD96FFD80D3983A0F3547BC278B9B081C6670`), pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Automated gates:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings (`5.25s`); `cargo test --locked` **`230 passed; 0 failed; 0 ignored`** (`2.82s`); `cargo build --release --locked` passed (`5m 36s`).

| Check | Result | Evidence |
| --- | --- | --- |
| Headless egui layout, overlap & metadata clipping | PASS | `mini_player_window_click_and_controls_emit_actions` asserts `mute_bounds.x1 <= close_bounds.x0` and rendered title/channel bounds inside viewport; `mini_player_window_expand_emits_return_morph_from_stage` passed. |
| Headless egui 4-corner snap & locked-aspect resize | PASS | `mini_player_snaps_to_all_four_corners_and_resizes_locked_aspect` dragged to `TopLeft`, resized from inward bottom-right grip, verified `16:9` ratio lock and no spurious click actions. |
| Live Windows UIA bounds (`live/`, `WIN_RECT=(208,208)-(1464,1007)`) | PASS | `Expand (1111,755 28×28)`, `Mute (1369,755 28×28)`, `Close mini player (1403,755 28×28)` (**6 px gap**), `Pause (1249,818 44×44)`, `Seek (1101,924 340×12)`, title `(1127,943 300×15)`, `Blender (1127,960 40×13)` (`34 px` bottom clearance). |
| Live Windows decoded video capture (`live-video/`) | PASS | `TRACE_FIRST_FRAME elapsed_ms=4493 size=1280x720 hw=d3d11va-copy codec=av1 summary=av01 720p60`. [01_mini_live.png](target/windows-fp45a1-miniplayer-fix/live-video/01_mini_live.png), [02_mini_live_later.png](target/windows-fp45a1-miniplayer-fix/live-video/02_mini_live_later.png) show rounded top video corners, soft top scrim, crisp separated controls, unclipped truncated title/channel, and subtle bottom-left resize grip. |
| Live OS mouse drag (all 4 corners) & live mouse resize (16:9 & vertical Short) | PENDING (user manual) | Covered by headless egui test only; not executed via OS pointer injection on the live window. |

**VERDICT: PASS** (automated gates 230/230, UIA bounds, and live decoded screenshot verified; pending user manual drag/resize confirmation and approval before commit/push).

## Mini-player hover-only translucent icons — Windows verification (2026-12-21)

- **Base HEAD:** `fccfaf63edeb337d85610c2925ef2c0b8964` (unpushed; follow-up changes in `src/ui/pages.rs`, `src/ui/mod.rs`).
- **Artifact:** [dist/windows-fp45a1-miniplayer-hover/yt-rs.exe](dist/windows-fp45a1-miniplayer-hover/yt-rs.exe) (`17,491,968` B, SHA-256 `1D759E8BB7A5F95F96DC6E185762816E46C9E4081986B5D20A30F0C84B02AAC8`), pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Automated gates:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings (`5.08s`); `cargo test --locked` **`231 passed; 0 failed; 0 ignored`** (`2.90s`); `cargo build --release --locked` passed (`5m 02s`).

| Check | Result | Evidence |
| --- | --- | --- |
| Headless egui translucency & 1 s hover auto-hide | PASS | `mini_player_overlay_icons_show_on_hover_and_hide_after_one_second` verified hidden before hover, 4 filled circles with `0 < a < 160` on hover, lingering at `0.5 s`, and gone at `1.05 s`. |
| Automated live hover screenshot capture | CANCELED / NOT COMPLETED | First run reached `TRACE_FIRST_FRAME` (`14908 ms`, `1280x720 av01 720p60`) but logged `MISSING:Miniplayer`; second run with `I`-key fallback was canceled before completing. |
| User manual verification (2026-12-21) | PASS (user-verified) | User confirmed the mini-player update is working as expected on Windows. |

**VERDICT: PASS** (automated gates 231/231, fresh release EXE, and user manual verification passed; unpushed, awaiting approval before commit/push).

## Edge-docked CD audio-only mini-player, mode icons, `#FF0033` seekbar & morph (2026-12-21)

- **Artifact:** [dist/windows-fp45a1-audio-miniplayer/yt-rs.exe](dist/windows-fp45a1-audio-miniplayer/yt-rs.exe) (`17,567,232` B, SHA-256 `941D2F4007F1C8A3EB84B0BC0911507815D87F31B368CAF2588DDF611DABD2E6`), pinned `libmpv-2.dll` (`123,267,584` B, SHA-256 `0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A`).
- **Automated gates:** `cargo fmt --check` clean; `cargo clippy --locked --all-targets -- -D warnings` 0 warnings (`6.67s`); `cargo test --locked` **`234 passed; 0 failed; 0 ignored`** (`2.71s`); `cargo build --release --locked` passed (`2m 54s`).

| Check | Result | Evidence |
| --- | --- | --- |
| `#FF0033` seekbar constant | PASS | `ui::tests::seekbar_color_is_ff0033` passed; Watch timeline, video mini-player scrubber, and audio mini-player scrubber all read `design::SEEKBAR_COLOR`. |
| Video mini-player `Audio-Only` icon beside `Mute` | PASS | `ui::tests::video_mini_player_audio_only_button_sits_beside_mute_without_overlap` & updated 5-icon hover test passed. |
| Audio mini-player wall flip, hover popover & `Video` switch | PASS | `ui::tests::audio_mini_player_wall_flip_hover_popover_and_video_toggle` verified `Right` wall `[CD][metadata]`, hover popover (`Expand`, `Switch to Video mode`, `Mute`, `Close mini player`), `ToggleAudioOnly` emission, `Left` wall `[metadata][CD]` flip on drag, and 1 s auto-hide. |
| Live Windows runtime verification | PASS (user-verified, 2026-12-21) | Automated live runtime testing was skipped per user request; user manually tested `dist/windows-fp45a1-audio-miniplayer/yt-rs.exe` on Windows and marked it **PASS**. |

**VERDICT: PASS** (automated gates 234/234, fresh release EXE, and user manual verification passed; uncommitted).
