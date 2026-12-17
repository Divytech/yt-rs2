# FixPhase 4 — Windows Verification Checklist

**2026-12-17 · Linux agent handoff · branch `fixphase-4`**

FixPhase 4 (UI/UX, Morph Animations & Accessibility) was implemented and verified on a
Linux-only sandbox: headless egui interaction tests, Linux release build, and Xvfb +
software-OpenGL screenshots (see [PROGRESS.md](../PROGRESS.md)). This document lists the
Windows-specific verification a Windows agent must complete. Implemented-but-unverified
items are marked accordingly. CI compilation on `windows-latest` already covers
`fmt`/`check`/`clippy`/`test`/`build` — but CI compilation does **not** certify Windows
visual or interactive behavior.

## 1. Shared-element morphs (implemented, not Windows-verified)

| Item | Reproduction | Expected behavior | Source |
| --- | --- | --- | --- |
| Card → Watch morph | Click any feed/search/related card with a visible thumbnail | Cached thumbnail flies from the card rect into the viewport rect over ~220 ms (`cubic_out`), video texture crossfades in on top; no fresh `hqdefault.jpg` request (check `ThumbCache` hit counters in Stats for Nerds) | `src/ui/pages.rs` (`ViewportFx`, `video_viewport`), `src/ui/components.rs` (`paint_card`), `src/app/runner.rs` (seed → fx), `src/app/actions.rs` (`OpenWatchMorph`) |
| Mini → Watch morph | Play a video, browse away, click the mini-player video thumbnail | Video texture morphs from the mini rect into the watch viewport over ~220 ms | `src/ui/pages.rs` (`mini_player_bar` → `ReturnToWatchMorph`), `src/app/desktop.rs` |
| Reduced motion | Settings → Desktop → Reduced motion, then repeat both morphs | Morph disabled entirely; layout switches instantly | `src/ui/design.rs` (`MORPH_SECS` gating in runner/actions) |
| Interrupted morph | Click a card, then immediately press Back/Forward mid-morph | Morph does not fight navigation; the stale seed expires after 0.5 s | `src/app/runner.rs` (expiry) |
| Rapid video switching | Click several different cards in quick succession | Each morph starts from the latest card rect; no previous thumbnail lingers | `src/ui/pages.rs` |

## 2. Motion system (implemented, partially Windows-verified)

| Item | Reproduction | Expected behavior | Source |
| --- | --- | --- | --- |
| Theater transition | Click `Theater` on a wide Watch page | Player height animates compact → theater while the related rail slides/fades out over 150 ms (single `style.animation_time` policy); clicking again reverses smoothly | `src/ui/pages.rs` (`watch_page`) |
| Route crossfade | Navigate Home → Search → Watch → Back | Central panel content fades in over 150 ms after each navigation; no fade on unrelated state changes | `src/app/runner.rs` (`route-fade`) |
| Fullscreen fade | Toggle fullscreen on/off | Fullscreen surface fades in/out over 150 ms (keyed on `fullscreen_seq`) | `src/app/runner.rs` (`fullscreen-fade`), `src/app/actions.rs` |
| Skeleton → content fade | Open a slow feed (throttled network) | Loading placeholder grid crossfades into the first real cards | `src/ui/pages.rs` (`appear`) |
| Mini reveal | Return from Watch to a feed | Mini video thumbnail fades/scales in over 150 ms (was an instant jump) | `src/app/runner.rs` (`appear_on_change` keyed on route) |
| Repaint settle | Let any animation finish, then watch Stats for Nerds `ui_fps` | Repaint requests stop immediately after settling (no continuous repaint) | `src/ui/design.rs` (`eased_progress` repaint window) |

## 3. Accessibility (implemented, headless-verified only)

| Item | Reproduction | Expected behavior | Source |
| --- | --- | --- | --- |
| Load more comments focus | Tab through the Watch page until `Load more comments` is focused | Button scrolls into view (centered) exactly once when focus arrives | `src/ui/controls.rs`, `src/ui/design.rs` (`scroll_focused_into_view`); regression test `load_more_comments_scrolls_into_view_when_focused` |
| Focused cards scroll into view | Tab through a long feed | Focused card is scrolled into view; note: rows below the virtualized range are not allocated, so Tab cannot reach them — Windows screen-reader review should confirm acceptable navigation order | `src/ui/components.rs` |
| Screen reader output | Run Narrator/NVDA over Home, Watch, Settings | Accessible names unchanged from Phase 9 (icons expose labels, cards expose titles); verify the new morph does not announce duplicate content | `src/ui/icons.rs`, `src/ui/components.rs` |

## 4. Visual/design verification (implemented, Linux-screenshot-verified only)

- Verify System, Light, Dark, Black themes on a real display (screenshots under
  `/tmp/render` on the Linux box; capture equivalents into `dist/review/` on Windows).
- Contrast of player controls over bright/dark video content (fullscreen overlay uses
  the dark style at `alpha` with `211` black scrim — unchanged from Phase 9).
- Mixed-DPI monitor moves (main window, PiP), 125 %/150 % scaling, monitor unplug.
- The Linux pkg-config/linker shim (`shim/` outside the repo) means **Windows remains
  the only platform where `wry`/`tao` link against real GTK/webkit libraries** — the
  Windows build is authoritative for the `--login` WebView flow.

## 5. Explicitly remaining (not implemented in FixPhase 4)

- Storyboard seek previews — backend has no bounded preview data; timestamp +
  chapter previews retained (per brief).
- Queue drag-reorder animation and description expand/collapse animation — deliberate
  scope cut (documented in PROGRESS.md); egui popup/menu open animation requires
  upstream support.
- Native Windows screen-reader audit, mixed-DPI PiP transitions, taskbar progress
  (native-integration FixPhase 3 scope).

## 6. Environment notes for the Windows agent

- The Linux sandbox used a local pkg-config/linker shim (stub `webkit2gtk-4.1`,
  `javascriptcoregtk-4.1`, `soup-3.0` shared libraries) to build/test/link. No
  repository source or `Cargo.lock` changes were made for this; the Windows CI
  workflow is unchanged and remains the authoritative gate.
- One Linux-only latent warning was fixed cross-platform:
  `src/platform/instance.rs` (`let Ok(stream)` no longer spuriously `mut`), plus
  `cfg_attr(not(windows), allow(dead_code))` annotations on Windows-only platform
  items (`ShellCommand`, `PlatformEvent`, `endpoint_token`, updater staging helpers)
  so `cargo clippy -- -D warnings` is clean on both platforms.
