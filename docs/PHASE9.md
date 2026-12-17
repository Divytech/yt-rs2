# Phase 9 — Native UI, motion and Windows release certification

**2026-12-15 · In progress · Windows x64 · 0.1.0 alpha**

**2026-12-17 update:** FixPhase 4 (UI/UX, Morph Animations & Accessibility) completed the
unfinished motion system and accessibility defects on a Linux sandbox: card→watch and
mini→watch shared-element morphs, cached-thumbnail carry-over (thumbnail-delay fix),
theater/layout animation, route/fullscreen/skeleton fades, and focus-driven
scroll-into-view. See [PROGRESS.md](../PROGRESS.md) and the
[Windows handoff checklist](FIXPHASE4_WINDOWS.md). Windows-only verification items
below remain open.

The redesign is available in the standalone checkout. Public release remains on hold. This handoff summarizes the development chat, tracks what ran on Windows and lists the remaining work. The original 45-section brief is preserved in [ENHANCEMENT_PHASE.md](../ENHANCEMENT_PHASE.md).

## Chat and implementation history

1. The user asked to review the context and enhancement ledger, then proceed with Phase 9. The context snapshot ended before the desktop and packaging phases. The progress log recorded 110 passing tests and open Windows packaging checks. Work began on the UI while those checks continued.
2. Captured the original Windows client, inventoried controls, studied the reference architecture and saved a signed-out process baseline. The original header wrapped on smaller windows. The timeline shared a crowded control row and technical status competed with the video.
3. Implemented the shell, visual system, feeds, player controls, settings and queue changes. Screenshot review led to a shorter header, grouped controls and compact settings. A navigation test caught a fullscreen control placement issue.
4. A benchmark requested 1080p and rendered 4K. Asynchronous profile loading replaced launch choices. Fixed the quality override, safe-mode decode and interpolation, and private-session handling. Added regression coverage for saved preferences. The first pass reached 117 passing tests.
5. The first package smoke test exposed PowerShell output and export-directory assumptions. Updated the script and verified a trial ZIP. The first installer finished during the interruption. Its three release checksums matched and its inventory contained 580 components.
6. The user requested this handoff and asked to resume. Added settings category search, transactional playlist dragging, a shared Windows icon and opt-in live mini video. A headless click test caught the bottom panel moving during layout. Reserving its height fixed the click. The expanded suite passed all 118 tests.
7. A real unavailable-video capture showed an error while the player still said "Loading". Added a failed playback view and a retry button that keeps the current history entry. A new interaction test verifies the click, duplicate retry protection and stale-response rejection. Cached offline items can retry, and a successfully reloaded item can rejoin the queue.
8. The DLL test located the package and then tried loading from the test harness directory. It now loads that precise artifact by absolute path and resolves the same symbols and API version as production. The release loader still searches beside the executable on Windows. All 119 tests passed. The screenshot hook now honors an explicit delay on local and remote pages so thumbnails have time to arrive.

## Implementation and evidence

| Brief | Work implemented | Evidence and remaining coverage |
| --- | --- | --- |
| 1–7, 27–34 | Shared colors, typography, spacing, focus styling, original vector controls, native window decorations, System, Light, Dark and Black themes. Motion uses egui interpolation over 150 ms with an immediate reduced-motion path. | Theme round trip, old preferences, icon decoding and reduced motion tested. Full contrast, screen reader, mixed-DPI and animation review remain open. |
| 8–11 | Collapsible sidebar, separate online and device destinations, account menu, search suggestions, explicit paste, responsive virtual grids, rounded thumbnails and loading placeholders. | Tests cover named destinations at different widths, keyboard submission and cancellation of stale suggestions. Live review of every popup remains open. |
| 12–17 | Full-width timeline with real buffer ranges, chapter marks, SponsorBlock, drag, keyboard and time previews. Playback and advanced menus, theater, fullscreen and PiP controls. Mini video shares the existing texture, with a short reveal and persistent opt-in. | Tests cover timeline bounds, fullscreen, mini controls, minimize and PiP exclusion. The mini bar defaults to controls only to reduce background rendering. Storyboard image previews and continuous shared-element transitions remain open. |
| 18–22 | Shared feed styling, themed discussion, portrait sizing, queue drag, local collection drag, move buttons and destructive-action confirmation. | Tests cover duplicate queue IDs and transactional moves in both directions, including missing endpoints. Live signed-in changes, long comments, Shorts and cross-page interactions need review. |
| 23–26 | Searchable desktop categories, theme reset, storage and privacy controls, local profile and Google actions, empty and error feedback. | Category matching, private history isolation and launch settings tested. Search covers desktop category names and selected keywords. |
| 35–39 | Original control inventory below, iterative captures, PE and window icon reuse in the tray, regression tests. | Manual control-by-control sign-off and the Windows integration checklist remain open. |
| 40–45 | Windows profiling, release builds, strict audits, portable and installer packaging, checksums, CycloneDX and updated guides. | See evidence below and [benchmarks](../BENCHMARKS.md). Full release certification remains open. |

## Visual review

The original client used a wrapped header and a dense Watch control row. After the first review, the header and compact settings fit the 540 by 490 window and the timeline had a dedicated row. The search menu, account menu, Theater toggle and Playback menu were exercised using scoped Windows UI Automation. The Theater control exposes Toggle and the Playback menu exposes Invoke. The app opened a 1080 by 1920 Short from search and rendered it at 30 fps. The test captured a separate 480 by 270 native PiP window and the close confirmation. A full-screen capture showed the controls hidden while playing.

Moving Windows accessibility focus to Load more comments left the element below the visible viewport in one test. Keyboard and screen-reader review should include scrolling to focused elements. The first remote-page captures showed loading placeholders. The unavailable-video screenshot prompted the retry fix.

## Engineering checks

The latest source passed `cargo fmt --check`, `cargo check --locked --all-targets`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked`. The test run took 2.95 seconds with 119 passed, zero failures, zero ignored and zero filtered. The Windows updater tests covered a signed loopback manifest, staging, tampering and rollback. The public update service is unconfigured.

The strict dependency audit loaded 1,650 RustSec advisories. It counted 579 lockfile packages, 512 unique names, 51 names with multiple versions and zero Git dependencies. Both cargo-audit and cargo-deny exited successfully. The project manifest now declares the existing license. The additional font allowance is scoped to epaint_default_fonts 0.37.0 and the notices include its license texts. The lockfile stayed unchanged.

Eight warnings remain in the cross-platform lockfile. Seven concern unmaintained versions of proc-macro-error, zbus_names, zvariant and zvariant_derive. The eighth concerns glib 0.18.5 VariantStrIter unsoundness (RUSTSEC-2024-0429). A Windows MSVC dependency tree check found zero matches for these five names. Review the affected dependency paths before certifying other targets. Local logs are under `target/final-audit.txt` and `target/phase9-release-tests.log`.

## Release artifacts and runtime results

The following local paths are relative to D:\\Bot\\yt-rs2. The build used fat LTO and a single codegen unit. Version 0.1.0 alpha is unsigned. The embedded revision identifies the base commit dae86f85e966. The executable also includes local working-tree changes.

| Artifact | Path | Bytes |
| --- | --- | ---: |
| Executable | dist/yt-rs.exe | 17,070,080 |
| Native runtime | dist/libmpv-2.dll | 123,267,584 |
| Portable ZIP | dist/yt-rs-0.1.0-windows-x64-portable.zip | 54,886,146 |
| Per-user installer | dist/yt-rs-0.1.0-windows-x64-setup.exe | 41,711,038 |
| CycloneDX 1.5 inventory | dist/yt-rs-0.1.0-sbom.cdx.json | 589,541 |
| Checksums | dist/SHA256SUMS.txt | 298 |
| Generated release notes | dist/RELEASE_NOTES.md | 796 |
| Separate debugging symbols | dist/symbols/yt-rs-0.1.0-windows-x64.pdb | 3,575,808 |

The main executable SHA-256 is de647a2ca7563d04477786072c84882c913d20ae89470ffcd15573e1df87ff85. The packaged files matched staging. All three checksum entries verified. The SBOM contains the 579 lockfile entries and the verified DLL hash. Inno Setup 6.7.4 built the installer. The ZIP passed all four CLI checks in a temporary Unicode path outside the repository. The test confirmed version, help, a nonempty diagnostics export in portable storage and exit code 2 for an invalid flag.

A fresh portable extraction played 1080p60 in both modes. Safe/private mode produced zero watch and resume rows with software decoding. The next ordinary launch used hardware decoding and wrote one row to each table. The staged release loaded 36 videos on the signed-out Music fallback, 46 search results, 67 channel videos across a page with seven tabs, a 16-item playlist and 20 Watch comments. The final error capture shows the unavailable message and retry action. Default playback still missed the requested 60 fps.

The [review gallery](../dist/review/README.md) includes five original screenshots, 26 redesign captures and three benchmark CSVs. It identifies the build used for each group. The [user guide](USER_GUIDE.md) covers installation and navigation. The [release guide](RELEASE.md) and [license audit](LICENSING.md) describe packaging and remaining distribution requirements.

## Remaining work in priority order

1. **Resolve distribution prerequisites.** The bundled DLL matched the publisher archive. Its tagged FFmpeg recipe enables GPL, version3, x264 and x265. Assemble corresponding sources, license texts, build instructions and attribution for the precise bundle, then review redistribution terms. Configure release signing and the update host before shipping signed updates. [Native audit](LICENSING.md)
2. **Certify playback and responsiveness.** Repeat matched tests at multiple display refresh rates and on AC and battery. Investigate frame pacing, memory growth and the zero GPU decode counter. Measure sustained playback, rapid seek, scrolling, animation interruption, mini and PiP overhead. Record frame distributions and actual resolution. [Benchmark report](../BENCHMARKS.md)
3. **Complete visual and accessibility review.** Exercise keyboard focus and Escape in each popup, screen reader output, contrast over bright video, high contrast, 100–200% scaling, monitor changes, ultrawide and narrow Watch. Check PiP resizing and focus across monitors.
4. **Finish interaction coverage.** Exercise signed-in account changes, profile switching, playlist moves across pages, recovery from network loss, restore confirmations, local import/export, tray, taskbar, media controls, protocol registration, global shortcuts, sleep and resume. Retest the delayed video-switch thumbnail and taskbar progress issues. [Known issues](../KNOWN_ISSUES.md)
5. **Review remaining design scope.** Evaluate storyboard support if the backend exposes bounded preview data. Use the current timestamp and chapter preview in the meantime. Review the mini reveal and cross-window handoff on real displays. Check the remaining channel, discussion, Shorts, menu and dialog states against the original brief.
6. **Test installation on a disposable Windows profile.** Cover clean install, upgrade, downgrade, uninstall with both data choices, protocol and startup cleanup, clean-machine portable startup, update failure and rollback. The uninstaller can change user registrations, so the developer's active profile was excluded. Record installed size and verified platform coverage.
7. **Close out the matrix.** Repeat the gates after fixes, attach final captures and measurements, resolve the audit warnings for any additional supported platform, and record an explicit release decision. Publication requires a separate user instruction.

## Original design plan

Scope is the standalone Windows client. Keep native window decorations for Snap, keyboard/system menus, resize and DPI handling. Use egui panels and the existing Glow surface. Do not duplicate the decoder, record screenshots as transitions, or introduce a polling loop. The reference separates theme and transient UI state and schedules targeted repaints. No reference source or assets enter this build.

### Audit and sequence

1. Reconcile the historical logs with the current checkout. Run the previous gates, preserve a signed-out release baseline with isolated storage, inspect actual screenshots and test the local package. Keep certification open for unresolved audits, licensing, or unavailable Windows hardware.
2. Establish theme roles, readable type, comfortable targets, focus and reduced motion before changing layout. Use the existing global settings worker with backward-compatible defaults. Use original geometry for rail and playback glyphs.
3. Keep one header with navigation history, search and account access. Move destinations to a rail that collapses with available width. Separate device collections from YouTube destinations. Handle keyboard choice and dismissal without reissuing requests on hover.
4. Stabilize virtual row geometry. Use the same dimensions for placeholders and loaded cards. Keep thumbnail requests bounded. Apply theme roles to secondary pages, feedback and menus.
5. Give video priority. Separate the seek bar from the transport row. Group advanced controls, keep time, buffering and caption placement accurate, and test compact widths. Keep mode changes independent of stream selection. Use lightweight transitions only inside compatible viewports.
6. Group settings and protect data operations. Cover account and local profile states, filters, library pagination and queue mutations. Review screenshots of light and dark surfaces at multiple widths and iterate.
7. Repeat release gates, interaction tests, isolated real routes, idle and playback measurements. Verify hashes, clean package startup, update and installer lifecycles before any release decision.

### Before and after

The baseline is inventoried by action group. The last column describes the intended destination. A source mapping alone does not certify runtime behavior.

| Baseline surface | Controls to retain | Destination |
| --- | --- | --- |
| Wrapped toolbar | Back, forward, paste, search, suggestions, profile, sign in/out, pin, hardware decode, private session | Header and account menu |
| Toolbar tabs | Home, subscriptions, music, gaming, live, podcasts, account history and watch later | YouTube rail |
| Library tab row | Local history, subscriptions, playlists, watch later, favorites, storage, desktop | Device rail |
| Discovery | Refresh, more, topic chips, filters, remote groups, recent searches, continue watching, show hidden and undo | Feed and search |
| Cards | Open, queue next/end, copy, browser, account and local lists, hide, block | Grid, related and context menus |
| Remote | Channel tabs/search, about, community, playlist paging, play, import, unavailable entries | Channel and playlist views |
| Watch | Play, pause, stop, mute, volume, seek, chapters, SponsorBlock and undo, CC, translations, subtitle style, quality, languages | Timeline and transport |
| Advanced player | Speed, step, screenshot, devices, normalization, HDR map, interpolation, buffering, power, repeat, autoplay, enrichment, statistics | Player options and diagnostics |
| Modes | Fullscreen, PiP, audio only, pin, mini return, previous and next | Watch and mini controls |
| Discussion | Metadata, links, description, votes, subscribe, save, transcript, chat, sort, comments, replies, expand and page | Below player |
| Queue | Current item, play, move, remove, clear, shuffle, repeat, autoplay, persist and restore | Queue |
| Local data | History filtering and removal, subscription groups/sort, playlist CRUD and ordering, search, pagination, import/export, cache, backup and confirmed restore | Device pages |
| Settings | Profiles, privacy, filters, startup, protocol, tray, media keys, power, notifications, Discord, shortcuts, diagnostics and updates | Storage and desktop settings |
| Desktop | Mouse buttons, wheel, drag and drop, clipboard on request, shortcut capture, close prompt | Existing native handlers |
