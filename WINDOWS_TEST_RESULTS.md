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
